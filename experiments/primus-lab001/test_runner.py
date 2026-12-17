import unittest

from runner import (
    derive_procedure,
    episode_payload,
    execute_plan,
    generate_tasks,
    generic_plan,
    make_task,
    procedure_is_applicable,
    apply_abstract_procedure,
    summarize,
)


class Lab001SimulatorTests(unittest.TestCase):
    def _training_episodes(self, family, count=8, seed=4201):
        return [
            episode_payload(make_task(family, "train", index, seed))
            for index in range(count)
        ]

    def test_task_generation_is_reproducible_and_varies_irrelevant_values(self):
        first = generate_tasks("train", ("order_flow", "recovery"), 8, 4201)
        second = generate_tasks("train", ("order_flow", "recovery"), 8, 4201)
        self.assertEqual(first, second)

        order = [task for task in first if task.family == "order_flow"]
        recovery = [task for task in first if task.family == "recovery"]
        self.assertEqual({task.context["audit_required"] for task in order}, {False, True})
        self.assertEqual(
            {task.context["error_class"] for task in recovery},
            {"none", "stale_index"},
        )
        self.assertGreater(len({task.context["batch_size"] for task in order}), 1)
        self.assertGreater(len({task.context["record_count"] for task in recovery}), 1)

    def test_holdout_contains_learned_branches_and_unknown_recovery_case(self):
        tasks = generate_tasks("holdout", ("order_flow", "recovery"), 6, 4201)
        order = [task for task in tasks if task.family == "order_flow"]
        recovery = [task for task in tasks if task.family == "recovery"]

        self.assertEqual(sum(task.context["audit_required"] for task in order), 2)
        self.assertTrue(all(task.procedure_supported for task in order))
        self.assertEqual(sum(task.context["error_class"] == "none" for task in recovery), 2)
        self.assertEqual(sum(task.context["error_class"] == "stale_index" for task in recovery), 2)
        self.assertEqual(sum(task.context["error_class"] == "missing_source" for task in recovery), 2)
        self.assertEqual(
            sum(not task.procedure_supported for task in recovery),
            2,
        )

    def test_seed_changes_scenario_assignment_not_only_task_references(self):
        first = generate_tasks("holdout", ("order_flow", "recovery"), 12, 4201)
        second = generate_tasks("holdout", ("order_flow", "recovery"), 12, 4202)
        first_profiles = [(task.family, task.scenario) for task in first]
        second_profiles = [(task.family, task.scenario) for task in second]
        self.assertNotEqual(first_profiles, second_profiles)

    def test_oracle_plan_succeeds_and_wrong_parameter_stops_execution(self):
        task = make_task("order_flow", "train", 0, 9)
        self.assertTrue(execute_plan(task, task.oracle_actions()).success)
        wrong_ref = [dict(action) for action in task.oracle_actions()]
        wrong_ref[1]["target"] = "REF-WRONG"
        outcome = execute_plan(task, wrong_ref)
        self.assertFalse(outcome.success)
        self.assertEqual(outcome.failure_code, "parameter_mismatch")
        self.assertEqual(outcome.completed_steps, 1)

    def test_invalid_order_stops_at_first_bad_action(self):
        task = make_task("recovery", "train", 1, 9)
        actions = task.oracle_actions()
        actions[2]["op"] = "verify"
        outcome = execute_plan(task, actions)
        self.assertFalse(outcome.success)
        self.assertEqual(outcome.failure_code, "precondition_or_order_mismatch")
        self.assertEqual(outcome.completed_steps, 2)

    def test_order_procedure_infers_boolean_branch_and_ignores_batch_size(self):
        episodes = self._training_episodes("order_flow", 8, 12)
        for index, episode in enumerate(episodes):
            episode["episode_id"] = f"episode-{index}"

        procedure = derive_procedure("order_flow", episodes)
        self.assertEqual(procedure["branch_keys"], ["audit_required"])
        self.assertEqual(procedure["ignored_varying_context"], ["batch_size"])
        self.assertEqual(len(procedure["branches"]), 2)
        self.assertEqual(procedure["parent_episode_ids"], [f"episode-{i}" for i in range(8)])

        standard = make_task("order_flow", "holdout", 0, 4203)
        audited = make_task("order_flow", "holdout", 2, 4203)
        self.assertFalse(standard.context["audit_required"])
        self.assertTrue(audited.context["audit_required"])

        for task in (standard, audited):
            applicable, reason = procedure_is_applicable(procedure, task)
            self.assertTrue(applicable, reason)
            actions = apply_abstract_procedure(procedure, task)
            self.assertTrue(all(action["target"] == task.task_ref for action in actions))
            self.assertTrue(execute_plan(task, actions).success)

    def test_recovery_procedure_learns_error_class_and_ignores_record_count(self):
        episodes = self._training_episodes("recovery", 8, 22)
        procedure = derive_procedure("recovery", episodes)
        self.assertEqual(procedure["branch_keys"], ["error_class"])
        self.assertEqual(procedure["ignored_varying_context"], ["record_count", "recoverable"])
        self.assertEqual(len(procedure["branches"]), 2)

        for index in (0, 1):
            task = make_task("recovery", "holdout", index, 4203)
            applicable, reason = procedure_is_applicable(procedure, task)
            self.assertTrue(applicable, reason)
            actions = apply_abstract_procedure(procedure, task)
            self.assertTrue(execute_plan(task, actions).success)

    def test_procedure_abstraction_replaces_task_reference_with_slot(self):
        episodes = self._training_episodes("order_flow", 4, 17)
        procedure = derive_procedure("order_flow", episodes)
        heldout = make_task("order_flow", "holdout", 0, 17)
        actions = apply_abstract_procedure(procedure, heldout)
        self.assertTrue(all(action["target"] == heldout.task_ref for action in actions))
        self.assertNotIn(
            heldout.task_ref,
            [episode["task_ref"] for episode in episodes],
        )

    def test_conflicting_successes_for_same_context_branch_are_rejected(self):
        episodes = self._training_episodes("order_flow", 4, 31)
        first = dict(episodes[0])
        second = dict(episodes[2])
        second["context"] = dict(first["context"])
        second["actions"] = list(first["actions"])
        second["actions"].insert(
            3,
            {"op": "audit", "target": second["task_ref"]},
        )
        with self.assertRaises(ValueError):
            derive_procedure("order_flow", [first, second])

    def test_procedure_derivation_requires_two_successful_examples(self):
        episode = episode_payload(make_task("order_flow", "train", 0, 1))
        with self.assertRaises(ValueError):
            derive_procedure("order_flow", [episode])

    def test_unguarded_default_branch_can_harm_a_task_solved_by_baseline(self):
        episodes = self._training_episodes("recovery", 4, 52)
        procedure = derive_procedure("recovery", episodes)
        easy_task = make_task("recovery", "holdout", 0, 52)
        self.assertEqual(easy_task.context["error_class"], "none")

        baseline = execute_plan(easy_task, generic_plan(easy_task))
        unguarded = execute_plan(
            easy_task,
            apply_abstract_procedure(
                procedure,
                easy_task,
                require_matching_branch=False,
            ),
        )
        self.assertTrue(baseline.success)
        self.assertFalse(unguarded.success)

    def test_selective_procedure_abstains_on_unknown_context_and_fallback_is_bounded(self):
        procedure = derive_procedure("recovery", self._training_episodes("recovery", 8, 53))
        missing_source = make_task("recovery", "holdout", 2, 54)
        self.assertEqual(missing_source.context["error_class"], "missing_source")
        self.assertFalse(missing_source.procedure_supported)

        applicable, reason = procedure_is_applicable(procedure, missing_source)
        self.assertFalse(applicable)
        self.assertIsNotNone(reason)
        fallback = generic_plan(missing_source)
        outcome = execute_plan(missing_source, fallback)
        self.assertFalse(outcome.success)
        self.assertLessEqual(outcome.attempted_steps, missing_source.action_budget)

    def test_selective_procedure_accepts_each_learned_branch(self):
        for family in ("order_flow", "recovery"):
            procedure = derive_procedure(family, self._training_episodes(family, 8, 67))
            indices = (0, 1, 2) if family == "order_flow" else (0, 1)
            for index in indices:
                task = make_task(family, "holdout", index, 4203)
                applicable, reason = procedure_is_applicable(procedure, task)
                self.assertTrue(applicable, reason)
                self.assertTrue(
                    execute_plan(task, apply_abstract_procedure(procedure, task)).success
                )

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

    def test_summary_measures_applicability_abstention_branch_accuracy_and_budget(self):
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
                "selected_branch_correct": None,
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
                "selected_branch_correct": expected,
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
                "selected_branch_correct": True if expected else None,
            })

        summary = summarize(results)
        b3 = summary["by_baseline"]["B3"]
        b4 = summary["by_baseline"]["B4"]

        self.assertEqual(b3["applicability_precision"], 0.5)
        self.assertEqual(b3["applicability_recall"], 1.0)
        self.assertEqual(b3["branch_selection_accuracy"], 0.5)
        self.assertIsNone(b3["abstention_precision"])
        self.assertEqual(b3["abstention_recall"], 0.0)
        self.assertEqual(b4["applicability_precision"], 1.0)
        self.assertEqual(b4["applicability_recall"], 1.0)
        self.assertEqual(b4["branch_selection_accuracy"], 1.0)
        self.assertEqual(b4["abstention_precision"], 1.0)
        self.assertEqual(b4["abstention_recall"], 1.0)
        self.assertEqual(b4["budget_violations"], 0)


if __name__ == "__main__":
    unittest.main()
