import unittest
from dataclasses import replace

from graph_lab import (
    ConservativeDecisionTree,
    ProcedureRecord,
    ProcedureStatus,
    bind_procedure,
    build_applicability_model,
    create_revision,
    derive_candidate,
    evaluate_blind_holdout,
    execute_plan,
    graph_signature,
    is_procedure_in_scope,
    is_incident_procedure_in_scope,
    make_incident_task,
    make_task,
    mark_contested,
    promote_candidate,
    run_development_pilot,
    topological_order,
    validate_candidate,
)


class GraphLabV04Tests(unittest.TestCase):
    def test_generation_is_deterministic_and_uses_multiple_typed_parameters(self):
        a = make_task("train", 3, 4201)
        b = make_task("train", 3, 4201)
        c = make_task("train", 3, 4202)
        self.assertEqual(a, b)
        self.assertNotEqual(a, c)
        self.assertEqual(
            {value.type_name for value in a.parameters.values()},
            {"order_id", "customer_id", "warehouse_id", "integer"},
        )

    def test_dependency_graph_allows_independent_branches_in_either_order(self):
        task = make_task("train", 2, 17, risk_score=3, region="standard")
        self.assertTrue(is_procedure_in_scope(task))
        nodes = task.node_map()
        self.assertEqual(nodes["validate_customer"].after, ("inspect",))
        self.assertEqual(nodes["check_stock"].after, ("inspect",))

        order_a = topological_order(task)
        order_b = ["inspect", "check_stock", "validate_customer", "allocate", "reserve", "commit", "verify"]
        by_id = {node.node_id: node for node in task.nodes}
        plan_b = [
            type("Plan", (), {
                "node_id": node_id,
                "action": by_id[node_id].action,
                "parameters": by_id[node_id].parameters,
            })()
            for node_id in order_b
        ]
        self.assertTrue(execute_plan(task, [type("Plan", (), {
            "node_id": node_id,
            "action": by_id[node_id].action,
            "parameters": by_id[node_id].parameters,
        })() for node_id in order_a]).success)
        self.assertTrue(execute_plan(task, plan_b).success)

    def test_executor_rejects_unsatisfied_dependency_before_state_progress(self):
        task = make_task("train", 4, 19, risk_score=2, region="standard")
        by_id = {node.node_id: node for node in task.nodes}
        wrong = ["inspect", "allocate", "validate_customer", "check_stock", "reserve", "commit", "verify"]
        plan = [
            type("Plan", (), {
                "node_id": node_id,
                "action": by_id[node_id].action,
                "parameters": by_id[node_id].parameters,
            })()
            for node_id in wrong
        ]
        result = execute_plan(task, plan)
        self.assertFalse(result.success)
        self.assertEqual(result.failure_code, "dependency_not_satisfied")
        self.assertEqual(result.completed_steps, 1)

    def test_graph_contains_conditional_audit_branch_from_public_features(self):
        low = make_task("train", 1, 11, risk_score=2, region="standard")
        high = make_task("train", 2, 17, risk_score=9, region="standard")
        self.assertTrue(is_procedure_in_scope(low))
        self.assertNotIn("compliance_review", low.node_map())
        audited = [
            make_task("train", index, 88)
            for index in range(30)
            if not is_procedure_in_scope(make_task("train", index, 88))
        ]
        self.assertTrue(any("compliance_review" in task.node_map() for task in audited))
        self.assertEqual(graph_signature(low), graph_signature(low))

    def test_candidate_extracts_multiple_parameter_slots_without_training_ids(self):
        training = [
            make_task("train", index, 4201)
            for index in range(80)
            if is_procedure_in_scope(make_task("train", index, 4201))
        ][:6]
        candidate = derive_candidate(training)
        patterns = {
            key: pattern
            for node in candidate.nodes
            for key, pattern in node.parameters.items()
        }
        slot_names = {
            pattern.name
            for pattern in patterns.values()
            if hasattr(pattern, "name")
        }
        self.assertTrue({"order_id", "customer_id", "warehouse_id", "quantity"}.issubset(slot_names))

        train_identifiers = {
            value.value
            for task in training
            for value in task.parameters.values()
            if value.type_name != "integer"
        }
        pattern_literals = {
            pattern.value.value
            for pattern in patterns.values()
            if hasattr(pattern, "value")
        }
        self.assertTrue(train_identifiers.isdisjoint(pattern_literals))

        fresh = make_task("validation", 8, 20261217, risk_score=3, region="standard")
        self.assertTrue(is_procedure_in_scope(fresh))
        plan = bind_procedure(candidate, fresh)
        self.assertTrue(execute_plan(fresh, plan).success)

    def test_candidate_rejects_inconsistent_graph_or_parameter_types(self):
        low = make_task("train", 1, 11, risk_score=2, region="standard")
        high = make_task("train", 2, 17, risk_score=9, region="standard")
        with self.assertRaises(ValueError):
            derive_candidate([low, high])

        first = make_task("train", 1, 11, risk_score=2, region="standard")
        first_node = first.nodes[0]
        altered_node = replace(
            first_node,
            parameters={"order_id": type(first_node.parameters["order_id"])("wrong", "customer_id")},
        )
        altered = replace(
            first,
            nodes=(altered_node,) + first.nodes[1:],
        )
        with self.assertRaises(ValueError):
            derive_candidate([first, altered])

    def test_decision_tree_learns_numeric_and_categorical_scope_and_abstains(self):
        examples = [
            ({"risk_score": risk, "region": region},
             risk < 7 and region == "standard")
            for risk in range(1, 11)
            for region in ("standard", "restricted")
        ]
        model = ConservativeDecisionTree.fit(examples)
        self.assertIs(model.predict({"risk_score": 2, "region": "standard"}), True)
        self.assertIs(model.predict({"risk_score": 9, "region": "standard"}), False)
        self.assertIs(model.predict({"risk_score": 2, "region": "restricted"}), False)
        self.assertIsNone(model.predict({"risk_score": 2}))
        self.assertIsNone(model.predict({"risk_score": 2, "region": "new-region"}))

    def test_conflicting_indistinguishable_examples_force_abstention(self):
        model = ConservativeDecisionTree.fit([
            ({"risk_score": 4}, True),
            ({"risk_score": 4}, False),
        ])
        self.assertIsNone(model.predict({"risk_score": 4}))

    def test_candidate_must_validate_before_promotion_and_contestation_removes_retrieval(self):
        training = [make_task("train", index, 4201) for index in range(100)]
        eligible = [task for task in training if is_procedure_in_scope(task)]
        candidate = derive_candidate(eligible)
        record = ProcedureRecord(candidate)
        model = build_applicability_model(training)
        validation = [make_task("validation", index, 4202) for index in range(80)]
        report = validate_candidate(record, model, validation)
        self.assertTrue(report.passed, report)
        self.assertEqual(record.status, ProcedureStatus.VALIDATED)
        with self.assertRaises(ValueError):
            promote_candidate(ProcedureRecord(candidate))
        promote_candidate(record)
        self.assertTrue(record.answer_search_eligible)
        mark_contested(record, "evidence-counterexample-1")
        self.assertFalse(record.answer_search_eligible)
        self.assertEqual(record.contradiction_evidence, ["evidence-counterexample-1"])

    def test_revision_preserves_old_version_and_requires_new_validation(self):
        training = [make_task("train", index, 4201) for index in range(80)]
        candidate = derive_candidate([task for task in training if is_procedure_in_scope(task)])
        old = ProcedureRecord(candidate, version=1, status=ProcedureStatus.PROMOTED)
        new = create_revision(old, candidate)
        self.assertEqual(old.status, ProcedureStatus.SUPERSEDED)
        self.assertEqual(new.version, 2)
        self.assertEqual(new.parent_version, 1)
        self.assertEqual(new.status, ProcedureStatus.CANDIDATE)
        self.assertFalse(new.answer_search_eligible)

    def test_stale_schema_version_is_rejected(self):
        training = [make_task("train", index, 4201) for index in range(60)]
        candidate = derive_candidate([task for task in training if is_procedure_in_scope(task)])
        stale_task = make_task("validation", 10, 4202, schema_version=2)
        with self.assertRaisesRegex(ValueError, "schema version is stale"):
            bind_procedure(candidate, stale_task)

    def test_holdout_is_read_only_after_promotion(self):
        result = run_development_pilot(seed=4201, count=100)
        self.assertEqual(result["candidate_status"], "promoted")
        self.assertFalse(result["blind_holdout"]["holdout_used_for_updates"])
        self.assertEqual(result["blind_holdout"]["procedure_status_after_evaluation"], "promoted")

    def test_holdout_evaluation_refuses_unpromoted_candidate(self):
        training = [make_task("train", index, 4201) for index in range(40)]
        candidate = derive_candidate([task for task in training if is_procedure_in_scope(task)])
        record = ProcedureRecord(candidate)
        model = build_applicability_model(training)
        with self.assertRaisesRegex(ValueError, "only a promoted"):
            evaluate_blind_holdout(record, model, [make_task("holdout", 1, 4203)])


    def test_second_family_has_distinct_graph_and_typed_parameter_transfer(self):
        training = [
            make_incident_task("train", index, 9127, severity=2, environment="sandbox")
            for index in range(4)
        ]
        candidate = derive_candidate(training)
        fresh = make_incident_task(
            "validation", 91, 20261218, severity=3, environment="sandbox"
        )
        self.assertTrue(is_incident_procedure_in_scope(fresh))
        plan = bind_procedure(candidate, fresh)
        self.assertTrue(execute_plan(fresh, plan).success)

        order_task = make_task(
            "train", 4, 9127, risk_score=2, region="standard"
        )
        self.assertNotEqual(graph_signature(training[0]), graph_signature(order_task))
        self.assertNotEqual(training[0].family, order_task.family)
        with self.assertRaisesRegex(ValueError, "family mismatch"):
            bind_procedure(candidate, order_task)

    def test_incident_forensic_branch_is_state_derived_and_out_of_scope(self):
        routine = make_incident_task(
            "train", 1, 77, severity=2, environment="sandbox"
        )
        severe = make_incident_task(
            "train", 2, 77, severity=5, environment="sandbox"
        )
        production = make_incident_task(
            "train", 3, 77, severity=2, environment="production"
        )
        self.assertNotIn("preserve_evidence", routine.node_map())
        self.assertIn("preserve_evidence", severe.node_map())
        self.assertIn("preserve_evidence", production.node_map())
        self.assertTrue(is_incident_procedure_in_scope(routine))
        self.assertFalse(is_incident_procedure_in_scope(severe))
        self.assertFalse(is_incident_procedure_in_scope(production))
        self.assertEqual(
            routine.node_map()["contain"].after,
            routine.node_map()["snapshot"].after,
        )


    def test_second_family_uses_shared_applicability_and_validation_pipeline(self):
        training = [make_incident_task("train", index, 4401) for index in range(100)]
        eligible = [task for task in training if is_incident_procedure_in_scope(task)]
        self.assertGreaterEqual(len(eligible), 8)
        candidate = derive_candidate(eligible[:8])
        record = ProcedureRecord(candidate)
        model = build_applicability_model(training)
        self.assertIs(model.predict({"severity": 2, "environment": "sandbox"}), True)
        self.assertIs(model.predict({"severity": 5, "environment": "sandbox"}), False)
        self.assertIs(model.predict({"severity": 2, "environment": "production"}), False)
        validation = [
            make_incident_task("validation", index, 4402)
            for index in range(80)
        ]
        report = validate_candidate(record, model, validation)
        self.assertTrue(report.passed, report)
        promote_candidate(record)
        self.assertTrue(record.answer_search_eligible)


if __name__ == "__main__":
    unittest.main()
