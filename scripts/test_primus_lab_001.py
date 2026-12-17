import unittest

from primus_lab_001 import (
    KNOWN_VARIANTS,
    TASK_TEMPLATES,
    UNKNOWN_VARIANT,
    choose_plan,
    make_tasks,
    simulate,
)


class PrimusLab001Tests(unittest.TestCase):
    def test_task_generation_is_deterministic_and_holdout_is_structurally_novel(self):
        training_a = make_tasks(12345, "train", 6)
        training_b = make_tasks(12345, "train", 6)
        holdout_a = make_tasks(54321, "evaluation", 6)
        holdout_b = make_tasks(54321, "evaluation", 6)

        self.assertEqual(training_a, training_b)
        self.assertEqual(holdout_a, holdout_b)
        self.assertEqual(len(training_a), 12)
        self.assertEqual(len(holdout_a), 12)
        self.assertFalse(
            {task.task_id for task in training_a}
            & {task.task_id for task in holdout_a}
        )

        for family in ("order", "repair"):
            family_training = [task for task in training_a if task.family == family]
            family_holdout = [task for task in holdout_a if task.family == family]
            self.assertEqual(family_training[-1].variant, KNOWN_VARIANTS[family][1])
            self.assertIn(UNKNOWN_VARIANT[family], {task.variant for task in family_holdout})
            self.assertTrue(
                all(task.variant in KNOWN_VARIANTS[family] for task in family_training)
            )

    def test_simulator_accepts_exact_sequence_and_rejects_wrong_scope(self):
        template = TASK_TEMPLATES["order"]["inspect_first"]
        task = type("TaskLike", (), {})()
        task.task_id = "unit-order-a"
        task.family = "order"
        task.variant = "inspect_first"
        task.seed = 1
        task.nonce = "123456"
        task.available_actions = template["actions"]
        task.required_sequence = template["sequence"]
        task.action_budget = len(template["actions"])

        exact = simulate(task, template["sequence"])
        self.assertTrue(exact["success"])
        self.assertEqual(exact["invalid_action_count"], 0)
        self.assertTrue(exact["budget_respected"])

        wrong_order = simulate(task, tuple(reversed(template["sequence"])))
        self.assertFalse(wrong_order["success"])
        self.assertGreater(wrong_order["invalid_action_count"], 0)

        wrong_scope = simulate(task, template["sequence"], token="000000")
        self.assertFalse(wrong_scope["success"])
        self.assertEqual(
            set(wrong_scope["typed_errors"]),
            {"TASK_SCOPE_MISMATCH"},
        )

    def test_b3_can_negatively_transfer_while_b4_selects_matching_scope(self):
        template_a = TASK_TEMPLATES["order"]["inspect_first"]
        template_b = TASK_TEMPLATES["order"]["stage_first"]
        task = type("TaskLike", (), {})()
        task.task_id = "heldout-order-a"
        task.family = "order"
        task.variant = "inspect_first"
        task.seed = 2
        task.nonce = "654321"
        task.available_actions = template_a["actions"]
        task.required_sequence = template_a["sequence"]
        task.action_budget = len(template_a["actions"])

        procedures = [
            {
                "record_type": "procedure",
                "family": "order",
                "variant": "inspect_first",
                "training_index": 2,
                "scope": "exact_variant",
                "actions": list(template_a["sequence"]),
            },
            {
                "record_type": "procedure",
                "family": "order",
                "variant": "stage_first",
                "training_index": 10,
                "scope": "exact_variant",
                "actions": list(template_b["sequence"]),
            },
        ]

        baseline_plan, _ = choose_plan("B0", task, [])
        baseline = simulate(task, baseline_plan)
        self.assertTrue(baseline["success"])

        b3_plan, b3_meta = choose_plan("B3", task, procedures)
        b3 = simulate(task, b3_plan)
        self.assertFalse(b3["success"])
        self.assertFalse(b3_meta["applicable"])

        b4_plan, b4_meta = choose_plan("B4", task, procedures)
        b4 = simulate(task, b4_plan)
        self.assertTrue(b4["success"])
        self.assertTrue(b4_meta["applicable"])

    def test_b4_abstains_on_unseen_structure_and_uses_safe_fallback(self):
        variant = UNKNOWN_VARIANT["order"]
        template = TASK_TEMPLATES["order"][variant]
        task = type("TaskLike", (), {})()
        task.task_id = "heldout-order-c"
        task.family = "order"
        task.variant = variant
        task.seed = 3
        task.nonce = "111222"
        task.available_actions = template["actions"]
        task.required_sequence = template["sequence"]
        task.action_budget = len(template["actions"])

        known_procedure = {
            "record_type": "procedure",
            "family": "order",
            "variant": "inspect_first",
            "training_index": 1,
            "scope": "exact_variant",
            "actions": list(TASK_TEMPLATES["order"]["inspect_first"]["sequence"]),
        }
        plan, metadata = choose_plan("B4", task, [known_procedure])
        outcome = simulate(task, plan)

        self.assertTrue(metadata["abstained"])
        self.assertFalse(metadata["memory_selected"])
        self.assertEqual(metadata["plan_source"], "abstain_then_safe_baseline")
        self.assertFalse(outcome["success"])

    def test_b1_recent_context_and_b2_exact_episode_retrieval_differ(self):
        template_a = TASK_TEMPLATES["repair"]["checksum"]
        template_b = TASK_TEMPLATES["repair"]["stale_index"]
        task = type("TaskLike", (), {})()
        task.task_id = "heldout-repair-a"
        task.family = "repair"
        task.variant = "checksum"
        task.seed = 4
        task.nonce = "333444"
        task.available_actions = template_a["actions"]
        task.required_sequence = template_a["sequence"]
        task.action_budget = len(template_a["actions"])

        episodes = [
            {
                "record_type": "episode",
                "family": "repair",
                "variant": "checksum",
                "training_index": 3,
                "observed_sequence": list(template_a["sequence"]),
            },
            {
                "record_type": "episode",
                "family": "repair",
                "variant": "stale_index",
                "training_index": 9,
                "observed_sequence": list(template_b["sequence"]),
            },
        ]

        recent_plan, _ = choose_plan("B1", task, episodes)
        raw_plan, raw_meta = choose_plan("B2", task, episodes)
        self.assertFalse(simulate(task, recent_plan)["success"])
        self.assertTrue(simulate(task, raw_plan)["success"])
        self.assertTrue(raw_meta["applicable"])


if __name__ == "__main__":
    unittest.main()
