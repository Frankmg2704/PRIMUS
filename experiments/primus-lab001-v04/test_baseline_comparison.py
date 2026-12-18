import unittest

from applicability import ConservativeDecisionTree
from baseline_comparison import evaluate_baseline, fit_baselines, run_comparison
from graph_lab import (
    derive_candidate,
    is_task_in_scope,
    make_incident_task,
    make_task,
)


class BaselineComparisonTests(unittest.TestCase):
    def test_c0_and_c1_are_explicit_sanity_bounds(self):
        training = [make_task("train", i, 1101) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        candidate = derive_candidate([
            task for task, label in zip(training, labels) if label
        ][:8])
        holdout = [make_task("holdout", i, 1102) for i in range(40)]
        models = fit_baselines(training, labels)

        abstain = evaluate_baseline("C0", models["C0_abstain_all"], candidate, holdout)
        always = evaluate_baseline("C1", models["C1_always_apply"], candidate, holdout)
        self.assertEqual(abstain["predicted_applicable"], 0)
        self.assertEqual(abstain["abstentions"], 40)
        self.assertEqual(always["predicted_applicable"], 40)
        self.assertEqual(always["holdout_used_for_updates"], False)

    def test_c3_abstains_on_unseen_feature_vectors(self):
        training = [make_incident_task("train", i, 2201) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        models = fit_baselines(training, labels)
        self.assertIsNone(models["C3_exact_feature_lookup"]({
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
            "C0_abstain_all",
            "C1_always_apply",
            "C2_majority_class",
            "C3_exact_feature_lookup",
            "C4_conservative_decision_tree",
        ])


    def test_conflicting_noisy_labels_force_abstention(self):
        model = ConservativeDecisionTree.fit([
            ({"risk_score": 4, "region": "standard"}, True),
            ({"risk_score": 4, "region": "standard"}, False),
            ({"risk_score": 9, "region": "standard"}, False),
            ({"risk_score": 9, "region": "standard"}, False),
        ])
        self.assertIsNone(model.predict({"risk_score": 4, "region": "standard"}))

    def test_incomplete_training_and_missing_query_features_are_not_guessed(self):
        model = ConservativeDecisionTree.fit([
            ({"risk_score": 1, "region": "standard"}, True),
            ({"risk_score": 2, "region": "standard"}, True),
            ({"risk_score": 8}, False),
            ({"risk_score": 9, "region": "restricted"}, False),
        ])
        self.assertIsNone(model.predict({"region": "standard"}))

    def test_out_of_distribution_categories_and_schema_versions_are_rejected(self):
        examples = [
            ({"environment": "sandbox", "severity": 1}, True),
            ({"environment": "sandbox", "severity": 2}, True),
            ({"environment": "production", "severity": 1}, False),
            ({"environment": "production", "severity": 2}, False),
        ]
        model = ConservativeDecisionTree.fit(examples)
        self.assertIsNone(model.predict({"environment": "unseen-region", "severity": 1}))
        stale = make_incident_task(
            "holdout", 1, 9901, schema_version=2,
            severity=2, environment="sandbox",
        )
        training = [make_incident_task("train", i, 9900) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        candidate = derive_candidate([
            task for task, label in zip(training, labels) if label
        ][:8])
        with self.assertRaisesRegex(ValueError, "schema version is stale"):
            from graph_lab import bind_procedure
            bind_procedure(candidate, stale)


    def test_tree_generalizes_while_exact_lookup_abstains_on_new_context_nonce(self):
        training = [make_task("train", i, 5501) for i in range(100)]
        labels = [is_task_in_scope(task) for task in training]
        models = fit_baselines(training, labels)
        holdout = make_task(
            "blind-holdout", 1, 5502, risk_score=2, region="standard"
        )
        self.assertNotIn(
            holdout.features["context_nonce"],
            {task.features["context_nonce"] for task in training},
        )
        self.assertIsNone(models["C3_exact_feature_lookup"](holdout.features))
        self.assertIs(models["C4_conservative_decision_tree"](holdout.features), True)


if __name__ == "__main__":
    unittest.main()
