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


