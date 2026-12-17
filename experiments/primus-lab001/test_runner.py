import unittest

from runner import (
    Task,
    apply_abstract_procedure,
    derive_procedure,
    episode_payload,
    execute_plan,
    generate_tasks,
    make_task,
    procedure_is_applicable,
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
        self.assertEqual(sum(not task.context["recoverable"] for task in recovery), 2)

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
        second_task = make_task("order_flow", "holdout", 2, 2)
        second = episode_payload(second_task)
        with self.assertRaises(ValueError):
            derive_procedure("order_flow", [first, second])

    def test_abstract_procedure_transfers_to_new_task_reference(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 88))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        heldout = make_task("recovery", "holdout", 0, 88)
        actions = apply_abstract_procedure(procedure, heldout)
        self.assertTrue(execute_plan(heldout, actions).success)
        self.assertTrue(all(action["target"] == heldout.task_ref for action in actions))

    def test_unguarded_procedure_attempts_out_of_scope_task_and_fails(self):
        training = [
            episode_payload(make_task("order_flow", "train", index, 41))
            for index in range(3)
        ]
        procedure = derive_procedure("order_flow", training)
        heldout = make_task("order_flow", "holdout", 2, 41)
        actions = apply_abstract_procedure(procedure, heldout)
        self.assertFalse(execute_plan(heldout, actions).success)

    def test_selective_procedure_abstains_on_out_of_scope_tasks(self):
        training = [
            episode_payload(make_task("recovery", "train", index, 67))
            for index in range(3)
        ]
        procedure = derive_procedure("recovery", training)
        in_scope = make_task("recovery", "holdout", 0, 67)
        out_of_scope = make_task("recovery", "holdout", 2, 67)
        self.assertTrue(procedure_is_applicable(procedure, in_scope)[0])
        applicable, reason = procedure_is_applicable(procedure, out_of_scope)
        self.assertFalse(applicable)
        self.assertIsNotNone(reason)

    def test_parent_episode_ids_are_not_fabricated(self):
        tasks = [make_task("order_flow", "train", index, 17) for index in range(2)]
        episodes = [episode_payload(task) for task in tasks]
        procedure = derive_procedure("order_flow", episodes)
        self.assertEqual(procedure["parent_episode_ids"], [])


if __name__ == "__main__":
    unittest.main()
