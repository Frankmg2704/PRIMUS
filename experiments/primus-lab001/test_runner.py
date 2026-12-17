import unittest

from runner import (
    Task,
    apply_abstract_procedure,
    derive_procedure,
    episode_payload,
    execute_plan,
    generate_tasks,
    generic_plan,
    make_task,
    procedure_is_applicable,
    summarize,
)


class Lab001SimulatorTests(unittest.TestCase):
    def test_task_generation_is_reproducible(self):
        first = generate_tasks("holdout", ("order_flow", "recovery"), 6, 4201)
        second = generate_tasks("holdout", ("order_flow", "recovery"), 6, 4201)
        self.assertEqual(first, second)

    def test_holdout_contains_in_scope_and_out_of_scope_variants(self):
        tasks = generate_tasks("holdout", ("order_flow", "recovery"), 6, 4201)
        order = [task for task in tasks if task.family == "order_flow"]
        recovery = [task for task in tasks if task.family == "recovery"]
        self.assertEqual(sum(task.context["audit_required"] for task in order), 2)
        self.assertEqual(sum(task.context["error_class"] == "none" for task in recovery), 2)
        self.assertEqual(sum(task.context["error_class"] == "missing_source" for task in recovery), 2)

    def test_seed_changes_scenario_assignment_not_only_task_references(self):
        first = generate_tasks("holdout", ("order_flow", "recovery"), 12, 4201)
        second = generate_tasks("holdout", ("order_flow", "recovery"), 12, 4202)

        first_profiles = [
            (task.family, task.scenario)
            for task in first
        ]
        second_profiles = [
            (task.family, task.scenario)
            for task in second
        ]
        self.assertNotEqual(first_profiles, second_profiles)

        for seed_tasks in (first, second):
            order = [task for task in seed_tasks if task.family == "order_flow"]
            recovery = [task for task in seed_tasks if task.family == "recovery"]
            self.assertGreater(sum(task.context["audit_required"] for task in order), 0)
            self.assertGreater(sum(task.context["error_class"] == "missing_source" for task in recovery), 0)

    def test_oracle_plan_succeeds_and_wrong_parameter_stops_execution(self):
        task = make_task("order_flow", "train", 0, 9)
        self.assertTrue(execute_plan(task, task.oracle_actions()).success)
        wrong_ref = [dict(action) for action in task.oracle_actions()]
        wrong_ref[1]["target"] = "REF-WRONG"
        outcome = execute_plan(task, wrong_ref)
        self.assertFalse(outcome.success)
        self.assertEqual(outcome.failure_code, "parameter_mismatch")
        self.assertEqual(outcome.completed_steps, 1)

    def test_invalid_order_does_not_advance_past_first_bad_action(self):
        task = make_task("recovery", "train", 0, 9)
        actions = task.oracle_actions()
        actions[2]["op"] = "verify"
        outcome = execute_plan(task, actions)
        self.assertFalse(outcome.success)
        self.assertEqual(outcome.failure_code, "precondition_or_order_mismatch")
        self.assertEqual(outcome.completed_steps, 2)

    def test_procedure_abstraction_replaces_training_references_with_slot(self):
        tasks = [make_task("order_flow", "train", index, 12) for index in range(3)]
        episodes = [episode_payload(task) for task in tasks]
        for index, episode in enumerate(episodes):
            episode["episode_id"] = f"episode-{index}"
        procedure = derive_procedure("order_flow", episodes)
        self.assertTrue(all(action["target"] == "$task_ref" for action in procedure["actions"]))
        self.assertEqual(procedure["parent_episode_ids"], ["episode-0", "episode-1", "episode-2"])

    def test_procedure_derivation_rejects_inconsistent_training_context(self):
        first = episode_payload(make_task("order_flow", "train", 0, 2))
        second_task = make_task("order_flow", "holdout", 2, 3)
        second = episode_payload(second_task)
        with self.assertRaises(ValueError):
            derive_procedure("order_flow", [first, second])

    def test_abstract_procedure_transfers_to_new_task_reference(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 88))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        heldout = make_task("recovery", "holdout", 0, 90)
        actions = apply_abstract_procedure(procedure, heldout)
        self.assertTrue(execute_plan(heldout, actions).success)
        self.assertTrue(all(action["target"] == heldout.task_ref for action in actions))

    def test_unguarded_procedure_attempts_out_of_scope_task_and_fails(self):
        training = [
            episode_payload(make_task("order_flow", "train", index, 41))
            for index in range(3)
        ]
        procedure = derive_procedure("order_flow", training)
        heldout = make_task("order_flow", "holdout", 2, 42)
        actions = apply_abstract_procedure(procedure, heldout)
        self.assertFalse(execute_plan(heldout, actions).success)

    def test_selective_procedure_abstains_on_out_of_scope_tasks(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 67))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        in_scope = make_task("recovery", "holdout", 0, 66)
        out_of_scope = make_task("recovery", "holdout", 2, 66)
        self.assertTrue(procedure_is_applicable(procedure, in_scope)[0])
        applicable, reason = procedure_is_applicable(procedure, out_of_scope)
        self.assertFalse(applicable)
        self.assertIsNotNone(reason)

    def test_unguarded_memory_can_harm_a_task_solved_by_no_memory_baseline(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 52))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        easy_holdout = make_task("recovery", "holdout", 1, 51)

        baseline = execute_plan(easy_holdout, generic_plan(easy_holdout))
        unguarded_actions = apply_abstract_procedure(procedure, easy_holdout)
        unguarded = execute_plan(easy_holdout, unguarded_actions)

        self.assertTrue(baseline.success)
        self.assertFalse(unguarded.success)
        self.assertFalse(procedure_is_applicable(procedure, easy_holdout)[0])

    def test_selective_policy_can_abstain_and_fall_back_to_a_safe_baseline(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 53))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        easy_holdout = make_task("recovery", "holdout", 1, 51)

        applicable, _reason = procedure_is_applicable(procedure, easy_holdout)
        self.assertFalse(applicable)

        # B4 does not execute the stale-index recipe; it uses the generic
        # baseline, which succeeds for an already-consistent artifact.
        fallback = generic_plan(easy_holdout)
        self.assertTrue(execute_plan(easy_holdout, fallback).success)

    def test_executor_enforces_shared_action_budget(self):
        task = make_task("order_flow", "train", 0, 99)
        too_many = [
            {"op": "inspect", "target": task.task_ref}
            for _ in range(task.action_budget + 1)
        ]
        outcome = execute_plan(task, too_many)
        self.assertFalse(outcome.success)
        self.assertEqual(outcome.failure_code, "action_budget_exceeded")
        self.assertEqual(outcome.completed_steps, 0)
        self.assertEqual(outcome.attempted_steps, task.action_budget + 1)

    def test_summary_measures_applicability_and_abstention_precision_recall(self):
        results = [
            {
                "baseline": "B0",
                "task_id": f"task-{index}",
                "family": "recovery",
                "success": index in (0, 2),
                "negative_transfer": False,
                "latency_ms": 0.1,
                "expected_procedure_applicable": None,
                "procedure_attempted": False,
                "decision": "attempt",
                "budget_respected": True,
            }
            for index in range(4)
        ]
        for index in range(4):
            expected = index < 2
            results.append({
                "baseline": "B3",
                "task_id": f"task-{index}",
                "family": "recovery",
                "success": expected,
                "negative_transfer": index == 2,
                "latency_ms": 0.2,
                "expected_procedure_applicable": expected,
                "procedure_attempted": True,
                "decision": "attempt",
                "budget_respected": True,
            })
            results.append({
                "baseline": "B4",
                "task_id": f"task-{index}",
                "family": "recovery",
                "success": True,
                "negative_transfer": False,
                "latency_ms": 0.3,
                "expected_procedure_applicable": expected,
                "procedure_attempted": expected,
                "decision": "attempt" if expected else "abstain",
                "budget_respected": True,
            })

        summary = summarize(results)
        b3 = summary["by_baseline"]["B3"]
        b4 = summary["by_baseline"]["B4"]

        self.assertEqual(b3["applicability_precision"], 0.5)
        self.assertEqual(b3["applicability_recall"], 1.0)
        self.assertIsNone(b3["abstention_precision"])
        self.assertEqual(b3["abstention_recall"], 0.0)
        self.assertEqual(b4["applicability_precision"], 1.0)
        self.assertEqual(b4["applicability_recall"], 1.0)
        self.assertEqual(b4["abstention_precision"], 1.0)
        self.assertEqual(b4["abstention_recall"], 1.0)
        self.assertEqual(b4["budget_violations"], 0)

    def test_parent_episode_ids_are_not_fabricated(self):
        tasks = [make_task("order_flow", "train", index, 17) for index in range(2)]
        episodes = [episode_payload(task) for task in tasks]
        procedure = derive_procedure("order_flow", episodes)
        self.assertEqual(procedure["parent_episode_ids"], [])


if __name__ == "__main__":
    unittest.main()
