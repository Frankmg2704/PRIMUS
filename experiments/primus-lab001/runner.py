#!/usr/bin/env python3
"""PRIMUS-LAB-001 deterministic, model-free procedure-transfer pilot.

The simulator has no access to host files, shell commands, networks, or accounts.
The PRIMUS CLI is used only for local memory persistence and retrieval.
"""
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

LAB_VERSION = "primus-lab001-v0.4"
BASELINES = ("B0", "B1", "B2", "B3", "B4")
ACTION_BUDGET_PER_TASK = 8
EPISODE_MARKER = "LAB001_EPISODE "
PROCEDURE_MARKER = "LAB001_PROCEDURE "
UUID_PATTERN = r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"


@dataclass(frozen=True)
class Task:
    task_id: str
    family: str
    task_ref: str
    scenario: str
    context: dict[str, Any]
    required_ops: tuple[str, ...]
    procedure_supported: bool

    def public_observation(self) -> dict[str, Any]:
        return {"task_id": self.task_id, "family": self.family, "task_ref": self.task_ref, **self.context}

    def oracle_actions(self) -> list[dict[str, str]]:
        return [{"op": op, "target": self.task_ref} for op in self.required_ops]

    @property
    def action_budget(self) -> int:
        return ACTION_BUDGET_PER_TASK


@dataclass(frozen=True)
class SimulationOutcome:
    success: bool
    failure_code: str | None
    completed_steps: int
    attempted_steps: int


def make_task(family: str, split: str, index: int, seed: int) -> Task:
    """Generate tasks with learned conditional branches and irrelevant varying fields."""
    import random

    rng = random.Random(f"{seed}:{split}:{family}:{index}")
    task_id = f"{split}-{family}-{index:03d}"
    task_ref = f"REF-{rng.randrange(100000, 999999)}"

    if family == "order_flow":
        if split == "train":
            audit_required = index % 2 == 1
        else:
            scenario_slot = (index + (seed % 3)) % 3
            audit_required = scenario_slot == 2
        scenario = "audit_required" if audit_required else "standard_order"
        ops = (
            ("inspect", "validate", "reserve", "audit", "commit", "verify")
            if audit_required
            else ("inspect", "validate", "reserve", "commit", "verify")
        )
        context = {
            "audit_required": audit_required,
            # This value changes across examples but does not affect the recipe.
            "batch_size": rng.randrange(1, 100),
        }
        procedure_supported = True
    elif family == "recovery":
        if split == "train":
            error_class = "stale_index" if index % 2 == 1 else "none"
        else:
            scenario_slot = (index + (seed % 3)) % 3
            error_class = (
                "stale_index"
                if scenario_slot == 0
                else "none"
                if scenario_slot == 1
                else "missing_source"
            )

        if error_class == "stale_index":
            scenario = "stale_index"
            ops = ("inspect", "diagnose", "repair", "rebuild", "verify")
            recoverable = True
        elif error_class == "none":
            scenario = "already_consistent"
            ops = ("inspect", "verify")
            recoverable = True
        else:
            scenario = "missing_source"
            ops = ("inspect", "escalate", "verify")
            recoverable = False

        context = {
            "error_class": error_class,
            "recoverable": recoverable,
            # The record count is intentionally irrelevant to the action branch.
            "record_count": rng.randrange(100, 100_000),
        }
        procedure_supported = error_class in {"stale_index", "none"}
    else:
        raise ValueError(f"unsupported task family: {family}")

    return Task(
        task_id,
        family,
        task_ref,
        scenario,
        context,
        ops,
        procedure_supported,
    )


def generate_tasks(split: str, families: Iterable[str], count: int, seed: int) -> list[Task]:
    if count < 1:
        raise ValueError("task count must be positive")
    return [make_task(family, split, index, seed) for family in families for index in range(count)]


def execute_plan(task: Task, actions: list[dict[str, str]]) -> SimulationOutcome:
    """Run the fixed typed vocabulary within the same hard action budget for every policy."""
    if len(actions) > task.action_budget:
        return SimulationOutcome(False, "action_budget_exceeded", 0, len(actions))
    completed = 0
    for index, action in enumerate(actions):
        if index >= len(task.required_ops):
            return SimulationOutcome(False, "unexpected_extra_step", completed, index + 1)
        if not isinstance(action, dict) or set(action) != {"op", "target"}:
            return SimulationOutcome(False, "malformed_typed_action", completed, index + 1)
        if action["target"] != task.task_ref:
            return SimulationOutcome(False, "parameter_mismatch", completed, index + 1)
        if action["op"] != task.required_ops[index]:
            return SimulationOutcome(False, "precondition_or_order_mismatch", completed, index + 1)
        completed += 1
    if completed != len(task.required_ops):
        return SimulationOutcome(False, "missing_required_step", completed, completed)
    return SimulationOutcome(True, None, completed, completed)


def generic_plan(task: Task) -> list[dict[str, str]]:
    """Fixed no-memory baseline; it does not inspect hidden required operations."""
    ops = (
        ("inspect", "validate", "reserve", "commit", "verify")
        if task.family == "order_flow"
        else ("inspect", "verify")
    )
    return [{"op": op, "target": task.task_ref} for op in ops]


def episode_payload(task: Task) -> dict[str, Any]:
    return {
        "schema": 1,
        "family": task.family,
        "split": "train",
        "task_id": task.task_id,
        "task_ref": task.task_ref,
        "context": task.context,
        "actions": task.oracle_actions(),
        "outcome": "success",
    }


def _sequence_conflicts(episodes: list[dict[str, Any]], keys: tuple[str, ...]) -> int:
    """Count episode pairs that collide on selected context keys but need different plans."""
    groups: dict[tuple[Any, ...], dict[tuple[str, ...], int]] = {}
    for episode in episodes:
        signature = tuple(episode["context"][key] for key in keys)
        sequence = tuple(action["op"] for action in episode["actions"])
        counts = groups.setdefault(signature, {})
        counts[sequence] = counts.get(sequence, 0) + 1

    conflicts = 0
    for counts in groups.values():
        total = sum(counts.values())
        same_sequence_pairs = sum(count * (count - 1) // 2 for count in counts.values())
        conflicts += total * (total - 1) // 2 - same_sequence_pairs
    return conflicts


def derive_procedure(family: str, episodes: list[dict[str, Any]]) -> dict[str, Any]:
    """Infer minimal context keys that separate successful action branches.

    Irrelevant changing fields are ignored. Each branch stores a typed action
    skeleton with task-specific references replaced by the task_ref slot.
    """
    if len(episodes) < 2:
        raise ValueError("procedure derivation requires at least two training episodes")
    if any(item["family"] != family for item in episodes):
        raise ValueError("cannot combine episodes from different task families")
    if any(item.get("outcome") != "success" for item in episodes):
        raise ValueError("only independently successful episodes can support a procedure")

    keys = tuple(sorted(episodes[0]["context"]))
    if any(tuple(sorted(item["context"])) != keys for item in episodes[1:]):
        raise ValueError("training episodes have inconsistent context schemas")

    selected: list[str] = []
    remaining = set(keys)
    current_conflicts = _sequence_conflicts(episodes, tuple(selected))
    while current_conflicts:
        candidates = []
        for key in sorted(remaining):
            candidate_keys = tuple(sorted((*selected, key)))
            conflicts = _sequence_conflicts(episodes, candidate_keys)
            reduction = current_conflicts - conflicts
            cardinality = len({item["context"][key] for item in episodes})
            if reduction > 0:
                # Prefer the feature that resolves most ambiguity with the
                # fewest distinct values, avoiding high-cardinality overfit.
                candidates.append((reduction, -cardinality, key, conflicts))
        if not candidates:
            raise ValueError(
                "no observed context field separates conflicting successful action sequences"
            )
        reduction, _negative_cardinality, chosen, remaining_conflicts = max(candidates)
        selected.append(chosen)
        remaining.remove(chosen)
        current_conflicts = remaining_conflicts

    grouped: dict[tuple[Any, ...], list[dict[str, Any]]] = {}
    for episode in episodes:
        signature = tuple(episode["context"][key] for key in selected)
        grouped.setdefault(signature, []).append(episode)

    branches = []
    for signature, examples in sorted(grouped.items(), key=lambda item: repr(item[0])):
        sequences = {tuple(action["op"] for action in item["actions"]) for item in examples}
        if len(sequences) != 1:
            raise ValueError("a learned branch contains conflicting successful action sequences")
        sequence = next(iter(sequences))
        branches.append(
            {
                "when": dict(zip(selected, signature)),
                "actions": [{"op": op, "target": "$task_ref"} for op in sequence],
                "support_count": len(examples),
                "parent_episode_ids": [
                    item["episode_id"] for item in examples if item.get("episode_id")
                ],
            }
        )

    latest = episodes[-1]
    default_signature = tuple(latest["context"][key] for key in selected)
    default_branch = next(
        branch
        for branch in branches
        if tuple(branch["when"][key] for key in selected) == default_signature
    )
    return {
        "schema": 2,
        "family": family,
        "activation": {"family": family},
        "branch_keys": list(selected),
        "branches": branches,
        "default_branch": default_branch["when"],
        "parent_episode_ids": [
            item["episode_id"] for item in episodes if item.get("episode_id")
        ],
        "validated_training_task_ids": [item["task_id"] for item in episodes],
        "ignored_varying_context": sorted(set(keys) - set(selected)),
        "scope": "deterministic PRIMUS-LAB-001 simulator only; not a real-world procedure",
    }


def _matching_procedure_branch(
    procedure: dict[str, Any], task: Task
) -> dict[str, Any] | None:
    keys = procedure.get("branch_keys", [])
    if not keys:
        return None
    for branch in procedure.get("branches", []):
        condition = branch.get("when", {})
        if all(key in task.context and task.context[key] == value for key, value in condition.items()):
            return branch
    return None


def _default_procedure_branch(procedure: dict[str, Any]) -> dict[str, Any] | None:
    default = procedure.get("default_branch")
    if not isinstance(default, dict):
        return None
    for branch in procedure.get("branches", []):
        if branch.get("when") == default:
            return branch
    return None


def procedure_is_applicable(procedure: dict[str, Any], task: Task) -> tuple[bool, str | None]:
    if procedure.get("family") != task.family:
        return False, "task_family_mismatch"
    branch = _matching_procedure_branch(procedure, task)
    if branch is None:
        return False, "no_learned_branch_matches_observed_context"
    return True, None


def apply_abstract_procedure(
    procedure: dict[str, Any], task: Task, require_matching_branch: bool = True
) -> list[dict[str, str]]:
    branch = (
        _matching_procedure_branch(procedure, task)
        if require_matching_branch
        else _default_procedure_branch(procedure)
    )
    if branch is None:
        raise ValueError("no matching/default branch exists in the stored procedure")
    return [
        {
            "op": item["op"],
            "target": task.task_ref if item["target"] == "$task_ref" else item["target"],
        }
        for item in branch["actions"]
    ]


def parse_memory_payload(output: str, marker: str) -> dict[str, Any] | None:
    for line in output.splitlines():
        position = line.find(marker)
        if position >= 0:
            raw = line[position + len(marker):].strip()
            try:
                value = json.loads(raw)
            except json.JSONDecodeError as exc:
                raise RuntimeError(f"PRIMUS returned malformed memory record: {raw}") from exc
            return value if isinstance(value, dict) else None
    return None


class PrimusProfile:
    def __init__(self, exe: Path, db_path: Path, timeout: int = 30):
        self.exe = exe
        self.db_path = db_path
        self.timeout = timeout
        self.run("init")

    def run(self, *args: str) -> str:
        command = [str(self.exe), "--db", str(self.db_path), *map(str, args)]
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=self.timeout,
            check=False,
        )
        output = (completed.stdout or "") + (completed.stderr or "")
        if completed.returncode != 0:
            raise RuntimeError(
                f"PRIMUS CLI failed ({completed.returncode}): {' '.join(command)}\n{output}"
            )
        return output

    def add_record(self, kind: str, source: str, text: str) -> str:
        output = self.run("add", "--kind", kind, "--source", source, text)
        match = re.search(r"Saved (" + UUID_PATTERN + r")", output)
        if not match:
            raise RuntimeError(f"could not parse saved PRIMUS record ID:\n{output}")
        return match.group(1)

    def add_episode(self, episode: dict[str, Any]) -> str:
        text = EPISODE_MARKER + json.dumps(episode, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        record_id = self.add_record("episode", f"lab001:episode:{episode['family']}:training", text)
        episode["episode_id"] = record_id
        return record_id

    def add_procedure(self, procedure: dict[str, Any]) -> str:
        text = PROCEDURE_MARKER + json.dumps(procedure, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        record_id = self.add_record("procedure", f"lab001:procedure:{procedure['family']}:v2", text)
        evidence_output = self.run(
            "evidence-add",
            "--origin", "task_outcome",
            "--source-family", f"primus-lab001-simulator-v0.4:{procedure['family']}",
            "--title", f"LAB-001 validated procedure: {procedure['family']}",
            "--excerpt", (
                f"Deterministic simulator review of {len(procedure['validated_training_task_ids'])} "
                "training episodes; action skeleton and activation scope were consistent. "
                "Review is limited to the declared simulator."
            ),
        )
        evidence_match = re.search(r"Evidence saved: (" + UUID_PATTERN + r")", evidence_output)
        if not evidence_match:
            raise RuntimeError(f"could not parse PRIMUS evidence ID:\n{evidence_output}")
        evidence_id = evidence_match.group(1)
        self.run("evidence-link", record_id, evidence_id, "--relation", "supports")
        self.run(
            "evidence-review", evidence_id,
            "--trust-zone", "curated",
            "--reason", "Deterministic LAB-001 validation; simulator-only scope.",
        )
        return record_id

    def find_episode(self, family: str) -> dict[str, Any] | None:
        output = self.run("search", f"LAB001 EPISODE {family}", "--limit", "10")
        return parse_memory_payload(output, EPISODE_MARKER)

    def find_procedure(self, family: str) -> dict[str, Any] | None:
        output = self.run("answer-search", f"LAB001 PROCEDURE {family}", "--limit", "10")
        return parse_memory_payload(output, PROCEDURE_MARKER)

    def export(self, destination: Path) -> None:
        self.run("export-jsonl", str(destination))
        if not destination.is_file():
            raise RuntimeError(f"PRIMUS did not create profile export: {destination}")

    @classmethod
    def import_snapshot(
        cls, exe: Path, source: Path, destination: Path, timeout: int = 30
    ) -> "PrimusProfile":
        command = [str(exe), "import-jsonl", str(source), str(destination)]
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
        )
        output = (completed.stdout or "") + (completed.stderr or "")
        if completed.returncode != 0:
            raise RuntimeError(
                f"PRIMUS JSONL import failed ({completed.returncode}): "
                f"{' '.join(command)}\\n{output}"
            )
        profile = cls(exe, destination, timeout)
        doctor = profile.run("doctor")
        if "sqlite_integrity=ok" not in doctor or "fts5_integrity=ok" not in doctor:
            raise RuntimeError(
                f"restarted {destination.name} profile failed doctor validation: {doctor}"
            )
        return profile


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

    # The unguarded control always applies the last-observed training branch.
    return "attempt", apply_abstract_procedure(
        procedure, task, require_matching_branch=False
    ), "unguarded_default_branch"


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
            "branch_selection_accuracy": (
                sum(bool(item["selected_branch_correct"]) for item in own if item["selected_branch_correct"] is not None)
                / max(1, sum(item["selected_branch_correct"] is not None for item in own))
                if any(item["selected_branch_correct"] is not None for item in own)
                else None
            ),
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
                "branch_selection_accuracy": (
                    sum(bool(item["selected_branch_correct"]) for item in items if item["selected_branch_correct"] is not None)
                    / max(1, sum(item["selected_branch_correct"] is not None for item in items))
                    if any(item["selected_branch_correct"] is not None for item in items)
                    else None
                ),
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
    if b4_metrics["branch_selection_accuracy"] != 1.0:
        raise RuntimeError("B4 selected an incorrect conditional procedure branch")
    if not (b3_metrics["branch_selection_accuracy"] or 0) < 1.0:
        raise RuntimeError("B3 did not expose incorrect unguarded conditional branch selection")
    if b4_metrics["abstention_precision"] != 1.0 or b4_metrics["abstention_recall"] != 1.0:
        raise RuntimeError("B4 did not precisely reject every out-of-scope procedure")
    if any(item["budget_violations"] for item in summary["by_baseline"].values()):
        raise RuntimeError("a policy exceeded the shared per-task action budget")

    expected_abstentions = {
        task.task_id for task in holdout_tasks
        if task.family == "recovery" and task.context["error_class"] == "missing_source"
    }
    actual_abstentions = {
        item["task_id"] for item in results
        if item["baseline"] == "B4" and item["decision"] == "abstain"
    }
    if actual_abstentions != expected_abstentions:
        raise RuntimeError("B4 did not abstain exactly on the declared out-of-scope tasks")


def _format_optional_percent(value: float | None) -> str:
    return "n/a" if value is None else f"{value:.0%}"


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
        "| Baseline | Success | Rate | Applicability P/R | Abstention P/R | Branch accuracy | Negative transfer | Budget violations | Avg latency (ms) |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for baseline, values in summary["by_baseline"].items():
        lines.append(
            f"| {baseline} | {values['successes']}/{values['tasks']} | "
            f"{values['success_rate']:.1%} | "
            f"{_format_pair(values['applicability_precision'], values['applicability_recall'])} | "
            f"{_format_pair(values['abstention_precision'], values['abstention_recall'])} | "
            f"{_format_optional_percent(values['branch_selection_accuracy'])} | "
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
        "- B3 applies the default branch from the latest training episode without checking the current context.",
        "- B4 selects a learned conditional branch using the minimal context keys inferred from successful demonstrations and abstains on unseen values.",
        "- Branch extraction penalizes high-cardinality keys so incidental values do not become memorized lookup keys.",
        "- Raw episodes contain task-specific references; abstract procedures replace them with a parameter slot.",
        "- This small smoke pilot is not statistical proof. A larger multi-seed 40/40 pilot is required before making a substantive transfer claim.",
        "",
    ])
    return "\n".join(lines)


def run_pilot(args: argparse.Namespace) -> Path:
    exe = Path(args.exe).resolve()
    if not exe.is_file():
        raise FileNotFoundError(f"PRIMUS executable not found: {exe}")
    output = Path(args.output).resolve()
    if output.exists() and any(output.iterdir()):
        raise FileExistsError(f"output directory must be empty: {output}")
    output.mkdir(parents=True, exist_ok=True)
    (output / "profiles").mkdir()

    families = ("order_flow", "recovery")
    # Interleave families so the bounded recent-context baseline has both types
    # in its four-item window instead of inheriting a family-order artifact.
    train_tasks = [
        make_task(family, "train", index, args.seed)
        for index in range(args.train_per_family)
        for family in families
    ]
    holdout_tasks = generate_tasks("holdout", families, args.holdout_per_family, args.seed)
    training = [episode_payload(task) for task in train_tasks]
    by_family = {family: [item for item in training if item["family"] == family] for family in families}

    manifest = {
        "lab_version": LAB_VERSION,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "seed": args.seed,
        "seed_scenario_offset_mod3": args.seed % 3,
        "train_per_family": args.train_per_family,
        "holdout_per_family": args.holdout_per_family,
        "families": list(families),
        "baselines": list(BASELINES),
        "exe_path": str(exe),
        "exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "commit": os.environ.get("GITHUB_SHA", "not-provided"),
        "heldout_task_count": len(holdout_tasks),
        "training_episode_count": len(training),
        "action_budget_per_task": ACTION_BUDGET_PER_TASK,
        "procedure_extraction": "minimal context-key branch inference from successful episodes",
        "procedure_parameters": "task_ref slot; irrelevant varying context fields ignored",
        "model_calls": 0,
        "network_calls": 0,
        "real_world_actions": 0,
    }
    results: list[dict[str, Any]] = []
    recent_context = training[-4:]
    profile_sizes: dict[str, int] = {}
    profile_snapshot_sha256: dict[str, str] = {}

    with tempfile.TemporaryDirectory(prefix="primus-lab001-") as temp_dir:
        temp_root = Path(temp_dir)
        profiles = {
            baseline: PrimusProfile(exe, temp_root / f"{baseline}.db")
            for baseline in BASELINES
        }

        for baseline in ("B2", "B3", "B4"):
            for family in families:
                stored_episodes = []
                for episode in by_family[family]:
                    payload = dict(episode)
                    profiles[baseline].add_episode(payload)
                    stored_episodes.append(payload)
                if baseline in ("B3", "B4"):
                    procedure = derive_procedure(family, stored_episodes)
                    profiles[baseline].add_procedure(procedure)

        # Export each isolated training profile and import it into a fresh
        # database before evaluation. This proves persistence across process
        # and database restarts, rather than reusing the training connection.
        for baseline, training_profile in list(profiles.items()):
            export_path = output / "profiles" / f"{baseline}.jsonl"
            training_profile.export(export_path)
            profile_sizes[baseline] = export_path.stat().st_size
            profile_snapshot_sha256[baseline] = hashlib.sha256(
                export_path.read_bytes()
            ).hexdigest()

            restarted_db = temp_root / f"{baseline}-after-jsonl-import.db"
            profiles[baseline] = PrimusProfile.import_snapshot(
                exe, export_path, restarted_db
            )

            if baseline in ("B2", "B3", "B4"):
                for family in families:
                    if profiles[baseline].find_episode(family) is None:
                        raise RuntimeError(
                            f"{baseline} lost {family} episode after JSONL restart"
                        )
                    if baseline in ("B3", "B4") and profiles[baseline].find_procedure(family) is None:
                        raise RuntimeError(
                            f"{baseline} lost supported {family} procedure after JSONL restart"
                        )

        manifest["profile_jsonl_bytes"] = profile_sizes
        manifest["profile_jsonl_sha256"] = profile_snapshot_sha256
        manifest["profiles_restarted_and_doctor_verified"] = True
        write_json(output / "manifest.json", manifest)

        for baseline in BASELINES:
            for task in holdout_tasks:
                started = time.perf_counter()
                decision, actions, reason = run_policy(baseline, task, profiles, recent_context)
                outcome = (
                    execute_plan(task, actions)
                    if actions is not None
                    else SimulationOutcome(False, "abstained", 0, 0)
                )
                elapsed = (time.perf_counter() - started) * 1000.0
                expected_procedure_applicable = (
                    task.procedure_supported
                    and task.family in ("order_flow", "recovery")
                ) if baseline in ("B3", "B4") else None
                procedure_attempted = (
                    baseline in ("B3", "B4") and decision == "attempt"
                )
                selected_branch_correct = (
                    outcome.success if procedure_attempted else None
                )
                results.append({
                    "baseline": baseline,
                    "task_id": task.task_id,
                    "family": task.family,
                    "scenario": task.scenario,
                    "decision": decision,
                    "decision_reason": reason,
                    "expected_procedure_applicable": expected_procedure_applicable,
                    "procedure_attempted": procedure_attempted,
                    "selected_branch_correct": selected_branch_correct,
                    "action_budget": task.action_budget,
                    "budget_respected": outcome.attempted_steps <= task.action_budget,
                    "success": outcome.success,
                    "failure_code": outcome.failure_code,
                    "completed_steps": outcome.completed_steps,
                    "attempted_steps": outcome.attempted_steps,
                    "negative_transfer": False,
                    "latency_ms": round(elapsed, 3),
                })

        baseline_success = {
            item["task_id"]: item["success"]
            for item in results
            if item["baseline"] == "B0"
        }
        for item in results:
            item["negative_transfer"] = (
                item["baseline"] != "B0"
                and item["decision"] == "attempt"
                and not item["success"]
                and baseline_success[item["task_id"]]
            )

        summary = summarize(results)
        validate_pilot(summary, holdout_tasks, results)

    for baseline in BASELINES:
        summary["by_baseline"][baseline]["profile_jsonl_bytes"] = profile_sizes[baseline]

    with (output / "results.jsonl").open("w", encoding="utf-8", newline="\n") as handle:
        for item in results:
            handle.write(json.dumps(item, ensure_ascii=False, sort_keys=True) + "\n")

    with (output / "resource.csv").open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=["baseline", "profile_jsonl_bytes", "avg_latency_ms", "task_count"])
        writer.writeheader()
        for baseline, values in summary["by_baseline"].items():
            writer.writerow({
                "baseline": baseline,
                "profile_jsonl_bytes": values["profile_jsonl_bytes"],
                "avg_latency_ms": values["avg_latency_ms"],
                "task_count": values["tasks"],
            })

    failures = [
        item for item in results
        if not item["success"]
        or item["decision"] == "abstain"
        or item["negative_transfer"]
    ]
    with (output / "failures.md").open("w", encoding="utf-8", newline="\n") as handle:
        handle.write("# Failed, abstained, or negative-transfer LAB-001 attempts\n\n")
        if not failures:
            handle.write("No failures, abstentions, or negative-transfer cases occurred.\n")
        for item in failures:
            handle.write(
                f"- {item['baseline']} / {item['task_id']}: decision={item['decision']}, "
                f"reason={item['decision_reason']}, failure={item['failure_code']}\n"
            )

    write_json(output / "summary.json", summary)
    (output / "summary.md").write_text(render_summary(manifest, summary), encoding="utf-8")
    return output


def main() -> int:
    parser = argparse.ArgumentParser(description="Run deterministic PRIMUS-LAB-001 procedure-transfer pilot.")
    parser.add_argument("--exe", required=True, help="Path to the built PRIMUS CLI executable.")
    parser.add_argument("--output", required=True, help="Empty output directory for manifests and results.")
    parser.add_argument("--train-per-family", type=int, default=20)
    parser.add_argument("--holdout-per-family", type=int, default=20)
    parser.add_argument("--seed", type=int, default=4201)
    args = parser.parse_args()
    try:
        output = run_pilot(args)
    except Exception as exc:
        print(f"PRIMUS-LAB-001 FAILED: {exc}", file=sys.stderr)
        return 1
    print(f"PRIMUS-LAB-001 PASSED: {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
