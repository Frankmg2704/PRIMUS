#!/usr/bin/env python3
"""Predeclared C0-C4 applicability controls on untouched holdout tasks."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any, Callable, Mapping, Sequence

from graph_lab import (
    bind_procedure,
    build_applicability_model,
    derive_candidate,
    execute_plan,
    is_task_in_scope,
    make_incident_task,
    make_task,
)

Predictor = Callable[[Mapping[str, Any]], bool | None]


def _feature_key(features: Mapping[str, Any]) -> tuple[tuple[str, Any], ...]:
    return tuple(sorted(features.items()))


def fit_baselines(
    training: Sequence[Any], labels: Sequence[bool]
) -> dict[str, Predictor]:
    """Fit simple, fixed baselines plus the current conservative decision tree."""
    if not training or len(training) != len(labels):
        raise ValueError("training tasks and labels must be non-empty and aligned")

    positives = sum(labels)
    majority: bool | None = (
        True if positives > len(labels) / 2 else
        False if positives < len(labels) / 2 else None
    )
    exact: dict[tuple[tuple[str, Any], ...], bool | None] = {}
    for task, label in zip(training, labels):
        key = _feature_key(task.features)
        if key in exact and exact[key] is not label:
            exact[key] = None
        else:
            exact.setdefault(key, label)

    tree = build_applicability_model(training)

    return {
        "C0_abstain_all": lambda _features: None,
        "C1_always_apply": lambda _features: True,
        "C2_majority_class": lambda _features: majority,
        "C3_exact_feature_lookup": lambda features: exact.get(
            _feature_key(features)
        ),
        "C4_conservative_decision_tree": tree.predict,
    }


def evaluate_baseline(
    name: str,
    predict: Predictor,
    candidate: Any,
    holdout: Sequence[Any],
) -> dict[str, Any]:
    if not holdout:
        raise ValueError("holdout cannot be empty")

    tp = fp = tn = fn = abstentions = attempts = successes = binding_failures = 0
    for task in holdout:
        expected = is_task_in_scope(task)
        decision = predict(task.features)
        if decision is None:
            abstentions += 1
            if not expected:
                tn += 1
            else:
                fn += 1
            continue
        if decision:
            attempts += 1
            if expected:
                tp += 1
            else:
                fp += 1
            try:
                plan = bind_procedure(candidate, task)
                if execute_plan(task, plan).success:
                    successes += 1
                else:
                    binding_failures += 1
            except (TypeError, ValueError):
                binding_failures += 1
        elif expected:
            fn += 1
        else:
            tn += 1

    negatives = tn + fp
    positives = tp + fn
    return {
        "baseline": name,
        "tasks": len(holdout),
        "predicted_applicable": attempts,
        "coverage": attempts / len(holdout),
        "true_positive": tp,
        "false_positive": fp,
        "true_negative": tn,
        "false_negative": fn,
        "abstentions": abstentions,
        "precision": tp / attempts if attempts else None,
        "recall": tp / positives if positives else None,
        "false_positive_rate": fp / negatives if negatives else None,
        "negative_abstention_recall": tn / negatives if negatives else None,
        "execution_successes": successes,
        "binding_or_execution_failures": binding_failures,
        "execution_success_rate": successes / attempts if attempts else None,
        "holdout_used_for_updates": False,
    }


def run_comparison(family: str, seed: int, count: int = 100) -> dict[str, Any]:
    if family not in {"order_flow", "incident_flow"}:
        raise ValueError(f"Unsupported family: {family}")
    factory = make_task if family == "order_flow" else make_incident_task
    training = [factory("baseline-train", i, seed) for i in range(count)]
    labels = [is_task_in_scope(task) for task in training]
    eligible = [task for task, label in zip(training, labels) if label]
    if len(eligible) < 8:
        raise RuntimeError("Not enough eligible training tasks to derive a candidate")
    candidate = derive_candidate(eligible[:8])

    # Holdout seed and split are fixed before evaluation; no tuning or updates occur.
    holdout = [factory("blind-holdout", i, seed + 100_003) for i in range(count * 2)]
    predictors = fit_baselines(training, labels)
    reports = [
        evaluate_baseline(name, predictor, candidate, holdout)
        for name, predictor in predictors.items()
    ]
    return {
        "experiment": "PRIMUS-LAB-001-v0.4-classifier-controls",
        "family": family,
        "seed": seed,
        "training_tasks": len(training),
        "training_eligible": len(eligible),
        "holdout_tasks": len(holdout),
        "holdout_seed": seed + 100_003,
        "classifier_control_protocol": {
            "C0": "always abstain",
            "C1": "always attempt procedure",
            "C2": "predict training majority class; abstain on tie",
            "C3": "exact observed feature-vector lookup; abstain on unseen/conflicting vectors",
            "C4": "current conservative decision tree",
        },
        "reports": reports,
        "holdout_used_for_updates": False,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--family", choices=("order_flow", "incident_flow"), required=True)
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--output", required=True)
    args = parser.parse_args()
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    report = run_comparison(args.family, args.seed)
    output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({
        "family": args.family,
        "seed": args.seed,
        "output": str(output),
        "baselines": [
            {
                "name": item["baseline"],
                "precision": item["precision"],
                "recall": item["recall"],
                "false_positive_rate": item["false_positive_rate"],
                "execution_successes": item["execution_successes"],
                "attempts": item["predicted_applicable"],
            }
            for item in report["reports"]
        ],
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
