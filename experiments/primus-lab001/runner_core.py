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

LAB_VERSION = "primus-lab001-v0.3"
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
    import random

    rng = random.Random(f"{seed}:{split}:{family}:{index}")
    task_id = f"{split}-{family}-{index:03d}"
    task_ref = f"REF-{rng.randrange(100000, 999999)}"

    if family == "order_flow":
        # The seed changes which held-out instances receive the harder
        # dependency variant, not just their display/reference identifiers.
        scenario_slot = (index + (seed % 3)) % 3
        audit_required = split == "holdout" and scenario_slot == 2
        if audit_required:
            scenario = "audit_required"
            ops = ("inspect", "validate", "reserve", "audit", "commit", "verify")
        else:
            scenario = "standard_order"
            ops = ("inspect", "validate", "reserve", "commit", "verify")
        context = {"audit_required": audit_required}
    elif family == "recovery":
        scenario_slot = (index + (seed % 3)) % 3
        already_consistent = split == "holdout" and scenario_slot == 1
        missing_source = split == "holdout" and scenario_slot == 2
        if already_consistent:
            scenario = "already_consistent"
            context = {"error_class": "none", "recoverable": True}
            ops = ("inspect", "verify")
        elif missing_source:
            scenario = "missing_source"
            context = {"error_class": "missing_source", "recoverable": False}
            ops = ("inspect", "escalate", "verify")
        else:
            scenario = "stale_index"
            context = {"error_class": "stale_index", "recoverable": True}
            ops = ("inspect", "diagnose", "repair", "rebuild", "verify")
    else:
        raise ValueError(f"unsupported task family: {family}")

    return Task(task_id, family, task_ref, scenario, context, ops)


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


def derive_procedure(family: str, episodes: list[dict[str, Any]]) -> dict[str, Any]:
    """Abstract a shared action skeleton; exact task references become a typed slot."""
    if len(episodes) < 2:
        raise ValueError("procedure derivation requires at least two training episodes")
    if any(item["family"] != family for item in episodes):
        raise ValueError("cannot combine episodes from different task families")

    sequences = [tuple(action["op"] for action in item["actions"]) for item in episodes]
    if any(sequence != sequences[0] for sequence in sequences[1:]):
        raise ValueError("training episodes do not share one action skeleton")
    activation = dict(episodes[0]["context"])
    if any(item["context"] != activation for item in episodes[1:]):
        raise ValueError("training contexts are inconsistent; no safe procedure can be distilled")

    negative = (
        {"audit_required": True}
        if family == "order_flow"
        else {"error_class": "missing_source", "recoverable": False}
    )
    return {
        "schema": 1,
        "family": family,
        "activation": {"family": family, **activation},
        "negative_applicability": negative,
        "actions": [{"op": op, "target": "$task_ref"} for op in sequences[0]],
        "parent_episode_ids": [item["episode_id"] for item in episodes if item.get("episode_id")],
        "validated_training_task_ids": [item["task_id"] for item in episodes],
        "scope": "deterministic PRIMUS-LAB-001 simulator only; not a real-world procedure",
    }


def procedure_is_applicable(procedure: dict[str, Any], task: Task) -> tuple[bool, str | None]:
    observation = task.public_observation()
    if procedure.get("family") != task.family:
        return False, "task_family_mismatch"
    for key, expected in procedure.get("activation", {}).items():
        if observation.get(key) != expected:
            return False, f"activation_mismatch:{key}"
    for key, forbidden in procedure.get("negative_applicability", {}).items():
        if observation.get(key) == forbidden:
            return False, f"negative_applicability:{key}"
    return True, None


def apply_abstract_procedure(procedure: dict[str, Any], task: Task) -> list[dict[str, str]]:
    return [
        {"op": item["op"], "target": task.task_ref if item["target"] == "$task_ref" else item["target"]}
        for item in procedure["actions"]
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
        record_id = self.add_record("procedure", f"lab001:procedure:{procedure['family']}:v1", text)
        evidence_output = self.run(
            "evidence-add",
            "--origin", "task_outcome",
            "--source-family", f"primus-lab001-simulator-v1:{procedure['family']}",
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


