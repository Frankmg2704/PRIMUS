import unittest

from baseline_comparison import evaluate_baseline, fit_baselines, run_comparison
from graph_lab import (
    derive_candidate,
    is_task_in_scope,
    make_incident_task,
    make_task,
)


class BaselineComparisonTests(unittest.TestCase):
    def test_b0_and_b1_are_explicit_sanity_bounds(self):
        training = [make_task("train", i, 1101) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        candidate = derive_candidate([
            task for task, label in zip(training, labels) if label
        ][:8])
        holdout = [make_task("holdout", i, 1102) for i in range(40)]
        models = fit_baselines(training, labels)

        abstain = evaluate_baseline("B0", models["B0_abstain_all"], candidate, holdout)
        always = evaluate_baseline("B1", models["B1_always_apply"], candidate, holdout)
        self.assertEqual(abstain["predicted_applicable"], 0)
        self.assertEqual(abstain["abstentions"], 40)
        self.assertEqual(always["predicted_applicable"], 40)
        self.assertEqual(always["holdout_used_for_updates"], False)

    def test_b3_abstains_on_unseen_feature_vectors(self):
        training = [make_incident_task("train", i, 2201) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        models = fit_baselines(training, labels)
        self.assertIsNone(models["B3_exact_feature_lookup"]({
            "severity": 99, "environment": "unknown"
        }))

    def test_all_five_baselines_report_without_holdout_updates(self):
        report = run_comparison("incident_flow", 3301, count=100)
        self.assertEqual(len(report["reports"]), 5)
        self.assertEqual(report["holdout_tasks"], 200)
        self.assertFalse(report["holdout_used_for_updates"])
        self.assertTrue(all(
            not item["holdout_used_for_updates"]
            for item in report["reports"]
        ))
        names = [item["baseline"] for item in report["reports"]]
        self.assertEqual(names, [
            "B0_abstain_all",
            "B1_always_apply",
            "B2_majority_class",
            "B3_exact_feature_lookup",
            "B4_conservative_decision_tree",
        ])


if __name__ == "__main__":
    unittest.main()
