"""Shared evaluation and reporting logic for LAB-001 v0.3."""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable

from runner_core import *

def decide_with_procedure(
    procedure: dict[str, Any] | None,
    task: Task,
    selective: bool,
) -> tuple[str, list[dict[str, str]] | None, str | None]:
    if procedure is None:
        return "abstain", None, "procedure_not_retrieved"
    if selective:
        applicable, reason = procedure_is_applicable(procedure, task)
        if not applicable:
            return "abstain", None, reason
    return "attempt", apply_abstract_procedure(procedure, task), None


def run_policy(
    baseline: str,
    task: Task,
    profiles: dict[str, PrimusProfile],
    recent_context: list[dict[str, Any]],
) -> tuple[str, list[dict[str, str]] | None, str | None]:
    if baseline == "B0":
        return "attempt", generic_plan(task), "no_memory"
    if baseline == "B1":
        episode = next((item for item in reversed(recent_context) if item["family"] == task.family), None)
        if episode is None:
            return "abstain", None, "no_recent_episode"
        return "attempt", episode["actions"], "bounded_recent_context"
    if baseline == "B2":
        episode = profiles["B2"].find_episode(task.family)
        if episode is None:
            return "abstain", None, "episode_not_retrieved"
        return "attempt", episode["actions"], "raw_episode_retrieval"
    if baseline in ("B3", "B4"):
        procedure = profiles[baseline].find_procedure(task.family)
        decision, actions, reason = decide_with_procedure(
            procedure, task, selective=(baseline == "B4")
        )
        if baseline == "B4" and decision == "abstain":
            # Abstain from the out-of-scope procedure, then use the declared
            # fixed safe baseline. The fallback is not counted as memory use.
            return "abstain", generic_plan(task), reason
        return decision, actions, reason
    raise ValueError(f"unknown baseline: {baseline}")


def write_json(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def summarize(results: list[dict[str, Any]]) -> dict[str, Any]:
    """Aggregate paired success, applicability, abstention, and budget metrics."""
    summary: dict[str, Any] = {"by_baseline": {}, "paired_vs_B0": {}}

    def scope_metrics(items: list[dict[str, Any]]) -> dict[str, float | int | None]:
        procedure_items = [
            item for item in items
            if item["expected_procedure_applicable"] is not None
        ]
        attempts = [item for item in procedure_items if item["procedure_attempted"]]
        eligible = sum(item["expected_procedure_applicable"] for item in procedure_items)
        correctly_applied = sum(
            item["procedure_attempted"] and item["expected_procedure_applicable"]
            for item in procedure_items
        )
        abstentions = [
            item for item in procedure_items if item["decision"] == "abstain"
        ]
        out_of_scope = sum(
            not item["expected_procedure_applicable"] for item in procedure_items
        )
        correct_abstentions = sum(
            item["decision"] == "abstain" and not item["expected_procedure_applicable"]
            for item in procedure_items
        )
        return {
            "procedure_attempts": len(attempts),
            "applicable_tasks": eligible,
            "applicability_precision": (
                correctly_applied / len(attempts) if attempts else None
            ),
            "applicability_recall": (
                correctly_applied / eligible if eligible else None
            ),
            "abstentions": len(abstentions),
            "out_of_scope_tasks": out_of_scope,
            "abstention_precision": (
                correct_abstentions / len(abstentions) if abstentions else None
            ),
            "abstention_recall": (
                correct_abstentions / out_of_scope if out_of_scope else None
            ),
        }

    for baseline in BASELINES:
        own = [item for item in results if item["baseline"] == baseline]
        overall_scope = scope_metrics(own)
        summary["by_baseline"][baseline] = {
            "tasks": len(own),
            "successes": sum(item["success"] for item in own),
            "success_rate": round(sum(item["success"] for item in own) / len(own), 4) if own else 0.0,
            "negative_transfer": sum(item["negative_transfer"] for item in own),
            "budget_violations": sum(not item["budget_respected"] for item in own),
            "avg_latency_ms": round(sum(item["latency_ms"] for item in own) / len(own), 3) if own else 0.0,
            **overall_scope,
            "by_family": {},
        }
        for family in ("order_flow", "recovery"):
            items = [item for item in own if item["family"] == family]
            summary["by_baseline"][baseline]["by_family"][family] = {
                "tasks": len(items),
                "successes": sum(item["success"] for item in items),
                "success_rate": round(sum(item["success"] for item in items) / len(items), 4) if items else 0.0,
                "negative_transfer": sum(item["negative_transfer"] for item in items),
                "budget_violations": sum(not item["budget_respected"] for item in items),
                **scope_metrics(items),
            }

    b0 = {item["task_id"]: item["success"] for item in results if item["baseline"] == "B0"}
    for baseline in BASELINES:
        if baseline == "B0":
            continue
        summary["paired_vs_B0"][baseline] = {}
        for family in ("order_flow", "recovery"):
            items = [item for item in results if item["baseline"] == baseline and item["family"] == family]
            gains = [int(item["success"]) - int(b0[item["task_id"]]) for item in items]
            summary["paired_vs_B0"][baseline][family] = {
                "mean_paired_success_delta": round(sum(gains) / len(gains), 4) if gains else 0.0,
                "improved_tasks": sum(value > 0 for value in gains),
                "regressed_tasks": sum(value < 0 for value in gains),
            }
    return summary


def validate_pilot(summary: dict[str, Any], holdout_tasks: list[Task], results: list[dict[str, Any]]) -> None:
    selective = summary["by_baseline"]["B4"]["by_family"]
    baseline = summary["by_baseline"]["B0"]["by_family"]
    if selective["recovery"]["successes"] <= baseline["recovery"]["successes"]:
        raise RuntimeError("B4 did not improve held-out recovery success over B0")
    for family in ("order_flow", "recovery"):
        if selective[family]["successes"] < baseline[family]["successes"]:
            raise RuntimeError(f"B4 regressed on {family}")
    if summary["by_baseline"]["B4"]["negative_transfer"] != 0:
        raise RuntimeError("B4 caused negative transfer despite applicability checks")
    if summary["by_baseline"]["B3"]["negative_transfer"] <= 0:
        raise RuntimeError("pilot did not expose the expected unguarded-procedure negative transfer")
    b3_metrics = summary["by_baseline"]["B3"]
    b4_metrics = summary["by_baseline"]["B4"]
    if not (b3_metrics["applicability_precision"] or 0) < 1.0:
        raise RuntimeError("B3 did not demonstrate the cost of ignoring applicability")
    if b4_metrics["applicability_precision"] != 1.0:
        raise RuntimeError("B4 applied a procedure outside its declared applicability scope")
    if b4_metrics["abstention_precision"] != 1.0 or b4_metrics["abstention_recall"] != 1.0:
        raise RuntimeError("B4 did not precisely reject every out-of-scope procedure")
    if any(item["budget_violations"] for item in summary["by_baseline"].values()):
        raise RuntimeError("a policy exceeded the shared per-task action budget")

    expected_abstentions = {
        task.task_id for task in holdout_tasks
        if (task.family == "order_flow" and task.context["audit_required"])
        or (
            task.family == "recovery"
            and task.context["error_class"] != "stale_index"
        )
    }
    actual_abstentions = {
        item["task_id"] for item in results
        if item["baseline"] == "B4" and item["decision"] == "abstain"
    }
    if actual_abstentions != expected_abstentions:
        raise RuntimeError("B4 did not abstain exactly on the declared out-of-scope tasks")


def _format_pair(precision: float | None, recall: float | None) -> str:
    if precision is None and recall is None:
        return "n/a"
    p = "n/a" if precision is None else f"{precision:.0%}"
    r = "n/a" if recall is None else f"{recall:.0%}"
    return f"{p}/{r}"


def render_summary(manifest: dict[str, Any], summary: dict[str, Any]) -> str:
    lines = [
        "# PRIMUS-LAB-001 pilot report",
        "",
        f"- Pilot version: {manifest['lab_version']}",
        f"- Seed: {manifest['seed']} (scenario offset mod 3: {manifest['seed_scenario_offset_mod3']})",
        f"- Training tasks per family: {manifest['train_per_family']}",
        f"- Held-out tasks per family: {manifest['holdout_per_family']}",
        "- Scope: deterministic simulator only; no model, network, shell, or real-world actions.",
        "- Interpretation: development smoke pilot, not statistical proof or evidence of general intelligence.",
        "",
        "## Results by baseline",
        "",
        "| Baseline | Success | Rate | Applicability P/R | Abstention P/R | Negative transfer | Budget violations | Avg latency (ms) |",
        "|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for baseline, values in summary["by_baseline"].items():
        lines.append(
            f"| {baseline} | {values['successes']}/{values['tasks']} | "
            f"{values['success_rate']:.1%} | "
            f"{_format_pair(values['applicability_precision'], values['applicability_recall'])} | "
            f"{_format_pair(values['abstention_precision'], values['abstention_recall'])} | "
            f"{values['negative_transfer']} | {values['budget_violations']} | "
            f"{values['avg_latency_ms']:.3f} |"
        )
    lines.extend(["", "## Paired held-out success delta versus B0", ""])
    lines.extend(["| Baseline | Family | Mean paired delta | Improved | Regressed |", "|---|---|---:|---:|---:|"])
    for baseline, families in summary["paired_vs_B0"].items():
        for family, values in families.items():
            lines.append(
                f"| {baseline} | {family} | {values['mean_paired_success_delta']:+.3f} | "
                f"{values['improved_tasks']} | {values['regressed_tasks']} |"
            )
    lines.extend([
        "",
        "## Comparison rules",
        "",
        "- B0 uses fixed no-memory plans.",
        "- B1 reuses bounded recent raw episodes held in process memory.",
        "- B2 retrieves raw episodes through PRIMUS FTS5.",
        "- B3 retrieves evidence-supported abstract procedures but ignores applicability conditions.",
        "- B4 checks explicit activation conditions before applying a procedure.",
        "- Raw episodes contain task-specific references; abstract procedures replace them with a parameter slot.",
        "- This small smoke pilot is not statistical proof. A larger multi-seed 40/40 pilot is required before making a substantive transfer claim.",
        "",
    ])
    return "\n".join(lines)


