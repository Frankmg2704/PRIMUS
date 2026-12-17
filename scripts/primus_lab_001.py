#!/usr/bin/env python3
"""PRIMUS-LAB-001: deterministic model-free procedure-transfer experiment.

Python is optional research tooling. Rust/SQLite remains the memory system under
test. This script only creates typed sandbox tasks and invokes the PRIMUS CLI.
No real files, shell commands, network operations, or accounts are exposed to
the simulated agent.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import platform
import random
import re
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable

TAG = "primuslab001"
PROTOCOL_VERSION = "1.0"
CONDITIONS = ("B0", "B1", "B2", "B3", "B4")
RECENT_WINDOW_PER_FAMILY = 5
RECORD_LINE = re.compile(
    r"^([0-9a-fA-F-]{36}) \[([a-z]+) \| support=([a-z]+) \| lifecycle=([a-z]+)\] (.+)$"
)
SAVED_ID = re.compile(r"Saved ([0-9a-fA-F-]{36}) \[")
EVIDENCE_ID = re.compile(r"Evidence saved: ([0-9a-fA-F-]{36})")

TASK_TEMPLATES: dict[str, dict[str, dict[str, tuple[str, ...]]]] = {
    "order": {
        "inspect_first": {
            "actions": ("inspect", "stage", "reserve", "seal", "verify"),
            "sequence": ("inspect", "stage", "reserve", "seal", "verify"),
        },
        "stage_first": {
            "actions": ("inspect", "stage", "reserve", "seal", "verify"),
            "sequence": ("stage", "inspect", "reserve", "seal", "verify"),
        },
        "reconcile_first": {
            "actions": ("inspect", "reconcile", "stage", "reserve", "seal", "verify"),
            "sequence": ("reconcile", "inspect", "stage", "reserve", "seal", "verify"),
        },
    },
    "repair": {
        "checksum": {
            "actions": ("inspect", "rebuild", "validate", "publish", "verify"),
            "sequence": ("inspect", "rebuild", "validate", "publish", "verify"),
        },
        "stale_index": {
            "actions": ("inspect", "invalidate", "rebuild", "validate", "publish", "verify"),
            "sequence": ("inspect", "invalidate", "rebuild", "validate", "publish", "verify"),
        },
        "missing_manifest": {
            "actions": ("inspect", "create_manifest", "rebuild", "validate", "publish", "verify"),
            "sequence": ("inspect", "create_manifest", "rebuild", "validate", "publish", "verify"),
        },
    },
}
DEFAULT_VARIANT = {"order": "inspect_first", "repair": "checksum"}
KNOWN_VARIANTS = {
    "order": ("inspect_first", "stage_first"),
    "repair": ("checksum", "stale_index"),
}
UNKNOWN_VARIANT = {
    "order": "reconcile_first",
    "repair": "missing_manifest",
}


@dataclass(frozen=True)
class Task:
    task_id: str
    family: str
    variant: str
    seed: int
    nonce: str
    available_actions: tuple[str, ...]
    required_sequence: tuple[str, ...]

    @property
    def action_budget(self) -> int:
        return len(self.available_actions)


def make_tasks(seed: int, phase: str, per_family: int) -> list[Task]:
    """Generate paired deterministic tasks; training ends on known variant B."""
    if per_family < 2:
        raise ValueError("per_family must be at least 2")

    rng = random.Random(seed)
    by_family: dict[str, list[Task]] = {"order": [], "repair": []}
    for family in ("order", "repair"):
        if phase == "train":
            variants = [
                KNOWN_VARIANTS[family][index % 2]
                for index in range(per_family)
            ]
        elif phase == "evaluation":
            a_count = (per_family * 2) // 5
            b_count = (per_family * 2) // 5
            unknown_count = per_family - a_count - b_count
            variants = (
                [KNOWN_VARIANTS[family][0]] * a_count
                + [KNOWN_VARIANTS[family][1]] * b_count
                + [UNKNOWN_VARIANT[family]] * unknown_count
            )
            rng.shuffle(variants)
        else:
            raise ValueError(f"unsupported phase: {phase}")

        for index, variant in enumerate(variants):
            task_seed = rng.randrange(1, 2**31)
            nonce = f"{rng.randrange(0, 1_000_000):06d}"
            template = TASK_TEMPLATES[family][variant]
            by_family[family].append(
                Task(
                    task_id=f"{phase}-{family}-{index:03d}",
                    family=family,
                    variant=variant,
                    seed=task_seed,
                    nonce=nonce,
                    available_actions=template["actions"],
                    required_sequence=template["sequence"],
                )
            )

    # Interleave families while preserving each family's deterministic order.
    tasks: list[Task] = []
    for index in range(per_family):
        tasks.append(by_family["order"][index])
        tasks.append(by_family["repair"][index])
    return tasks


def canonical_plan(task: Task) -> tuple[str, ...]:
    """The no-memory baseline knows one fixed default recipe per family."""
    return TASK_TEMPLATES[task.family][DEFAULT_VARIANT[task.family]]["sequence"]


def simulate(task: Task, plan: Iterable[str], token: str | None = None) -> dict[str, Any]:
    """Run typed actions; a failed precondition does not mutate sandbox state."""
    current_token = task.nonce if token is None else token
    completed: list[str] = []
    errors: list[str] = []
    attempted = list(plan)[: task.action_budget]

    for action in attempted:
        if action not in task.available_actions:
            errors.append("UNKNOWN_ACTION")
            continue
        if current_token != task.nonce:
            errors.append("TASK_SCOPE_MISMATCH")
            continue
        expected_index = len(completed)
        if expected_index >= len(task.required_sequence):
            errors.append("NO_ACTION_EXPECTED")
            continue
        if action != task.required_sequence[expected_index]:
            errors.append("PRECONDITION_NOT_MET")
            continue
        completed.append(action)

    return {
        "success": len(completed) == len(task.required_sequence),
        "completed_actions": len(completed),
        "required_actions": len(task.required_sequence),
        "attempted_actions": attempted,
        "invalid_action_count": len(errors),
        "typed_errors": errors,
        "action_budget": task.action_budget,
        "budget_respected": len(attempted) <= task.action_budget,
    }


def _latest(records: list[dict[str, Any]], predicate: Any) -> dict[str, Any] | None:
    matches = [record for record in records if predicate(record)]
    return max(matches, key=lambda item: int(item.get("training_index", -1))) if matches else None


def choose_plan(
    condition: str, task: Task, memories: list[dict[str, Any]]
) -> tuple[tuple[str, ...], dict[str, Any]]:
    """Select one of the five predeclared memory policies."""
    metadata: dict[str, Any] = {
        "memory_selected": False,
        "abstained": False,
        "selected_variant": None,
        "applicable": None,
        "plan_source": "no_memory_fallback",
    }

    if condition == "B0":
        return canonical_plan(task), metadata

    if condition == "B1":
        record = _latest(
            memories,
            lambda item: item.get("record_type") == "episode"
            and item.get("family") == task.family,
        )
        if record:
            metadata.update(
                memory_selected=True,
                selected_variant=record.get("variant"),
                plan_source="bounded_recent_episode",
            )
            return tuple(record["observed_sequence"]), metadata
        metadata.update(abstained=True, plan_source="recent_context_empty")
        return canonical_plan(task), metadata

    if condition == "B2":
        record = _latest(
            memories,
            lambda item: item.get("record_type") == "episode"
            and item.get("family") == task.family
            and item.get("variant") == task.variant,
        )
        if record:
            metadata.update(
                memory_selected=True,
                selected_variant=record.get("variant"),
                applicable=True,
                plan_source="exact_raw_episode",
            )
            return tuple(record["observed_sequence"]), metadata
        metadata.update(abstained=True, applicable=False, plan_source="episode_not_found")
        return canonical_plan(task), metadata

    if condition == "B3":
        record = _latest(
            memories,
            lambda item: item.get("record_type") == "procedure"
            and item.get("family") == task.family,
        )
        if record:
            metadata.update(
                memory_selected=True,
                selected_variant=record.get("variant"),
                applicable=(record.get("variant") == task.variant),
                plan_source="latest_family_procedure_without_scope_filter",
            )
            return tuple(record["actions"]), metadata
        metadata.update(abstained=True, plan_source="procedure_not_found")
        return canonical_plan(task), metadata

    if condition == "B4":
        record = _latest(
            memories,
            lambda item: item.get("record_type") == "procedure"
            and item.get("family") == task.family
            and item.get("variant") == task.variant
            and item.get("scope") == "exact_variant",
        )
        if record:
            metadata.update(
                memory_selected=True,
                selected_variant=record.get("variant"),
                applicable=True,
                plan_source="scoped_validated_procedure",
            )
            return tuple(record["actions"]), metadata
        metadata.update(
            abstained=True,
            applicable=False,
            plan_source="abstain_then_safe_baseline",
        )
        return canonical_plan(task), metadata

    raise ValueError(f"unknown condition: {condition}")


def _run_cli(executable: Path, *arguments: str) -> str:
    command = [str(executable), *map(str, arguments)]
    result = subprocess.run(
        command,
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"PRIMUS CLI failed ({result.returncode}): {' '.join(command)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result.stdout


def _db_cli(executable: Path, database: Path, *arguments: str) -> str:
    return _run_cli(executable, "--db", str(database), *arguments)


def _parse_added_id(output: str, pattern: re.Pattern[str], label: str) -> str:
    match = pattern.search(output)
    if not match:
        raise RuntimeError(f"could not parse {label} ID from PRIMUS output: {output}")
    return match.group(1)


def _record_text(record_type: str, payload: dict[str, Any]) -> str:
    return json.dumps(
        {"tag": TAG, "record_type": record_type, **payload},
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
    )


def _store_episode(
    executable: Path, database: Path, task: Task, training_index: int
) -> str:
    demonstration = simulate(task, task.required_sequence)
    if not demonstration["success"] or demonstration["invalid_action_count"] != 0:
        raise RuntimeError(f"oracle demonstration failed for {task.task_id}")

    payload = {
        "family": task.family,
        "variant": task.variant,
        "task_id": task.task_id,
        "task_seed": task.seed,
        "training_index": training_index,
        "observed_sequence": list(task.required_sequence),
        "observed_nonce": task.nonce,
        "outcome": "success",
        "typed_errors": [],
    }
    output = _db_cli(
        executable,
        database,
        "add",
        "--kind",
        "episode",
        "--legacy-status",
        "hypothesis",
        "--source",
        f"lab001:training:{task.family}",
        _record_text("episode", payload),
    )
    return _parse_added_id(output, SAVED_ID, "episode")


def _store_procedure(
    executable: Path,
    database: Path,
    family: str,
    variant: str,
    sequence: tuple[str, ...],
    source_episode_ids: list[str],
    training_index: int,
) -> str:
    payload = {
        "procedure_key": f"{family}:{variant}",
        "family": family,
        "variant": variant,
        "training_index": training_index,
        "scope": "exact_variant",
        "preconditions": {"family": family, "variant": variant},
        "negative_applicability": ["different_variant", "unknown_structure"],
        "actions": list(sequence),
        "derived_from_episode_ids": source_episode_ids,
        "validated_training_examples": len(source_episode_ids),
        "executor": "primus_lab_001_fixed_typed_vocabulary",
    }
    output = _db_cli(
        executable,
        database,
        "add",
        "--kind",
        "procedure",
        "--legacy-status",
        "provisional",
        "--source",
        f"lab001:procedure:{family}:{variant}",
        _record_text("procedure", payload),
    )
    knowledge_id = _parse_added_id(output, SAVED_ID, "procedure")

    evidence_output = _db_cli(
        executable,
        database,
        "evidence-add",
        "--origin",
        "task_outcome",
        "--source-family",
        f"lab001-procedure-{family}-{variant}",
        "--title",
        f"Training outcomes for {family}/{variant}",
        "--excerpt",
        f"{len(source_episode_ids)} deterministic successful sandbox demonstrations validated this exact typed action sequence.",
    )
    evidence_id = _parse_added_id(evidence_output, EVIDENCE_ID, "evidence")
    _db_cli(
        executable,
        database,
        "evidence-link",
        knowledge_id,
        evidence_id,
        "--relation",
        "supports",
    )
    _db_cli(
        executable,
        database,
        "evidence-review",
        evidence_id,
        "--trust-zone",
        "curated",
        "--reason",
        "Reviewed deterministic simulator outcomes; applicability is limited to the exact family and variant.",
    )
    shown = _db_cli(executable, database, "show", knowledge_id)
    first_line = next((line for line in shown.splitlines() if line.startswith(knowledge_id + " ")), "")
    if "support=supported" not in first_line:
        raise RuntimeError(f"procedure {family}/{variant} did not reach supported state: {shown}")
    return knowledge_id


def _read_memories_from_search(
    executable: Path, database: Path
) -> list[dict[str, Any]]:
    output = _db_cli(executable, database, "search", TAG, "--limit", "100")
    memories: list[dict[str, Any]] = []
    for line in output.splitlines():
        match = RECORD_LINE.match(line)
        if not match:
            continue
        _record_id, kind, support_state, _lifecycle, raw_text = match.groups()
        try:
            payload = json.loads(raw_text)
        except json.JSONDecodeError as error:
            raise RuntimeError(f"invalid JSON in retrieved memory {_record_id}") from error
        if payload.get("tag") != TAG or payload.get("record_type") != kind:
            raise RuntimeError(f"retrieved record {_record_id} has an unexpected lab tag/type")
        payload["_support_state"] = support_state
        memories.append(payload)
    return memories


def _build_condition_memory(
    executable: Path,
    condition: str,
    training_tasks: list[Task],
    workdir: Path,
    output_dir: Path,
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    source_db = workdir / f"{condition.lower()}-training.db"
    restart_db = workdir / f"{condition.lower()}-after-restart.db"
    export_path = output_dir / f"memory-{condition.lower()}.jsonl"
    _db_cli(executable, source_db, "init")

    if condition == "B0":
        stored_episode_tasks: list[Task] = []
    elif condition == "B1":
        recent: list[Task] = []
        for family in ("order", "repair"):
            recent.extend(
                [task for task in training_tasks if task.family == family][
                    -RECENT_WINDOW_PER_FAMILY:
                ]
            )
        stored_episode_tasks = sorted(recent, key=training_tasks.index)
    else:
        stored_episode_tasks = training_tasks

    episode_ids_by_profile: dict[tuple[str, str], list[str]] = {}
    latest_index_by_profile: dict[tuple[str, str], int] = {}
    for task in stored_episode_tasks:
        task_index = training_tasks.index(task)
        episode_id = _store_episode(executable, source_db, task, task_index)
        profile = (task.family, task.variant)
        episode_ids_by_profile.setdefault(profile, []).append(episode_id)
        latest_index_by_profile[profile] = max(
            latest_index_by_profile.get(profile, -1), task_index
        )

    procedures_stored = 0
    if condition in ("B3", "B4"):
        profiles: dict[tuple[str, str], list[Task]] = {}
        for task in training_tasks:
            profiles.setdefault((task.family, task.variant), []).append(task)

        for (family, variant), examples in sorted(profiles.items()):
            sequences = {task.required_sequence for task in examples}
            if len(sequences) != 1:
                raise RuntimeError(f"conflicting demonstrations for {family}/{variant}")
            profile_ids = episode_ids_by_profile[(family, variant)]
            _store_procedure(
                executable,
                source_db,
                family,
                variant,
                next(iter(sequences)),
                profile_ids,
                latest_index_by_profile[(family, variant)],
            )
            procedures_stored += 1

    _db_cli(executable, source_db, "export-jsonl", str(export_path))
    _run_cli(executable, "import-jsonl", str(export_path), str(restart_db))
    doctor = _db_cli(executable, restart_db, "doctor")
    if "sqlite_integrity=ok" not in doctor or "fts5_integrity=ok" not in doctor:
        raise RuntimeError(f"{condition} memory failed doctor after restart: {doctor}")

    memories = _read_memories_from_search(executable, restart_db)
    episode_count = len(stored_episode_tasks)
    expected_records = episode_count + procedures_stored
    if len(memories) != expected_records:
        raise RuntimeError(
            f"{condition} retrieved {len(memories)} memories after restart; expected {expected_records}"
        )

    procedure_records = [
        item for item in memories if item.get("record_type") == "procedure"
    ]
    if len(procedure_records) != procedures_stored:
        raise RuntimeError(f"{condition} did not preserve all procedure records")
    if any(item.get("_support_state") != "supported" for item in procedure_records):
        raise RuntimeError(f"{condition} lost curated support state during JSONL restart")

    snapshot = export_path.read_bytes()
    return memories, {
        "condition": condition,
        "episodes_stored": episode_count,
        "procedures_stored": procedures_stored,
        "memory_records_retrieved_after_restart": len(memories),
        "database_size_bytes": restart_db.stat().st_size,
        "jsonl_size_bytes": len(snapshot),
        "jsonl_sha256": hashlib.sha256(snapshot).hexdigest(),
        "doctor": doctor.strip().splitlines(),
    }


def _evaluate_condition(
    condition: str, tasks: list[Task], memories: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    results: list[dict[str, Any]] = []
    for task in tasks:
        plan, selection = choose_plan(condition, task, memories)
        outcome = simulate(task, plan)
        results.append(
            {
                "condition": condition,
                "task_id": task.task_id,
                "family": task.family,
                "variant": task.variant,
                "task_seed": task.seed,
                "task_nonce": task.nonce,
                "planned_actions": list(plan),
                "plan_source": selection["plan_source"],
                "memory_selected": selection["memory_selected"],
                "selected_variant": selection["selected_variant"],
                "applicable": selection["applicable"],
                "abstained": selection["abstained"],
                **outcome,
            }
        )
    return results


def summarize(
    results: list[dict[str, Any]], baseline_by_task: dict[str, bool]
) -> list[dict[str, Any]]:
    baseline_group = [item for item in results if item["condition"] == "B0"]
    baseline_rate = sum(bool(item["success"]) for item in baseline_group) / max(1, len(baseline_group))
    summaries: list[dict[str, Any]] = []
    for condition in CONDITIONS:
        group = [item for item in results if item["condition"] == condition]
        successes = sum(bool(item["success"]) for item in group)
        selected = [item for item in group if item["memory_selected"]]
        applicability_checks = [
            item for item in selected if item["applicable"] is not None
        ]
        correct_applicability = sum(bool(item["applicable"]) for item in applicability_checks)
        negative_transfer = sum(
            not bool(item["success"]) and baseline_by_task[item["task_id"]]
            for item in group
        )
        summaries.append(
            {
                "condition": condition,
                "tasks": len(group),
                "successes": successes,
                "success_rate": successes / max(1, len(group)),
                "paired_success_delta_vs_B0": successes / max(1, len(group)) - baseline_rate,
                "memory_selected": len(selected),
                "abstentions": sum(bool(item["abstained"]) for item in group),
                "applicability_checks": len(applicability_checks),
                "applicability_precision": (
                    correct_applicability / len(applicability_checks)
                    if applicability_checks
                    else None
                ),
                "negative_transfer_count_vs_B0": negative_transfer,
                "invalid_actions": sum(int(item["invalid_action_count"]) for item in group),
                "budget_violations": sum(not bool(item["budget_respected"]) for item in group),
            }
        )
    return summaries


def run_lab(
    executable: Path,
    output_dir: Path,
    train_per_family: int = 20,
    eval_per_family: int = 20,
    seed: int = 20261217,
) -> dict[str, Any]:
    executable = executable.resolve()
    if not executable.is_file():
        raise FileNotFoundError(f"PRIMUS executable not found: {executable}")
    if output_dir.exists() and any(output_dir.iterdir()):
        raise FileExistsError(f"output directory must be new or empty: {output_dir}")
    output_dir.mkdir(parents=True, exist_ok=True)

    training_tasks = make_tasks(seed, "train", train_per_family)
    evaluation_tasks = make_tasks(seed + 1_000_003, "evaluation", eval_per_family)
    training_ids = {task.task_id for task in training_tasks}
    evaluation_ids = {task.task_id for task in evaluation_tasks}
    if training_ids & evaluation_ids:
        raise RuntimeError("training and evaluation task IDs overlap")
    if any(task.variant not in KNOWN_VARIANTS[task.family] for task in training_tasks):
        raise RuntimeError("unknown structural variant leaked into training")
    if not any(task.variant not in KNOWN_VARIANTS[task.family] for task in evaluation_tasks):
        raise RuntimeError("evaluation must contain an out-of-scope structural variant")

    started = time.perf_counter()
    memory_reports: list[dict[str, Any]] = []
    memories_by_condition: dict[str, list[dict[str, Any]]] = {}
    condition_elapsed: dict[str, float] = {}

    with tempfile.TemporaryDirectory(prefix="primus-lab-001-") as temporary:
        workdir = Path(temporary)
        for condition in CONDITIONS:
            condition_start = time.perf_counter()
            memories, report = _build_condition_memory(
                executable, condition, training_tasks, workdir, output_dir
            )
            condition_elapsed[condition] = time.perf_counter() - condition_start
            memories_by_condition[condition] = memories
            memory_reports.append(report)

        all_results: list[dict[str, Any]] = []
        for condition in CONDITIONS:
            all_results.extend(
                _evaluate_condition(
                    condition, evaluation_tasks, memories_by_condition[condition]
                )
            )

    baseline_by_task = {
        item["task_id"]: bool(item["success"])
        for item in all_results
        if item["condition"] == "B0"
    }
    for item in all_results:
        item["negative_transfer_vs_B0"] = (
            item["condition"] != "B0"
            and not item["success"]
            and baseline_by_task[item["task_id"]]
        )

    summaries = summarize(all_results, baseline_by_task)
    total_elapsed = time.perf_counter() - started
    manifest = {
        "experiment": "PRIMUS-LAB-001",
        "protocol_version": PROTOCOL_VERSION,
        "status": "deterministic_model_free_pilot",
        "created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "primus_executable": str(executable),
        "primus_version": _run_cli(executable, "--version").strip(),
        "git_commit": os.environ.get("GITHUB_SHA", os.environ.get("GIT_COMMIT", "not_provided")),
        "python_version": sys.version,
        "platform": platform.platform(),
        "seed": seed,
        "training_per_family": train_per_family,
        "evaluation_per_family": eval_per_family,
        "training_tasks": len(training_tasks),
        "evaluation_tasks": len(evaluation_tasks),
        "training_task_ids": [task.task_id for task in training_tasks],
        "evaluation_task_ids": [task.task_id for task in evaluation_tasks],
        "task_families": ["order", "repair"],
        "conditions": list(CONDITIONS),
        "action_budget": "number of task-available typed actions",
        "training_source": "deterministic simulator oracle demonstrations; training split only",
        "evaluation_is_held_out": True,
        "model_calls": 0,
        "network_calls": 0,
        "real_world_actions": 0,
        "total_elapsed_seconds": total_elapsed,
        "condition_memory": memory_reports,
    }
    (output_dir / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )

    with (output_dir / "results.jsonl").open("w", encoding="utf-8", newline="\n") as handle:
        for item in all_results:
            handle.write(json.dumps(item, ensure_ascii=False, sort_keys=True) + "\n")

    lines = [
        "# PRIMUS-LAB-001 summary",
        "",
        f"Protocol: {PROTOCOL_VERSION}",
        f"Training tasks: {len(training_tasks)} ({train_per_family} per family)",
        f"Held-out tasks: {len(evaluation_tasks)} ({eval_per_family} per family)",
        "Families: order-sensitive workflow; validation/recovery workflow",
        "Models and network calls: 0",
        f"Total elapsed: {total_elapsed:.3f} seconds",
        "",
        "| Condition | Success | Paired delta vs B0 | Selected | Abstentions | Applicability precision | Negative transfer | Invalid actions |",
        "|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for item in summaries:
        precision = (
            "n/a"
            if item["applicability_precision"] is None
            else f"{item['applicability_precision']:.1%}"
        )
        lines.append(
            f"| {item['condition']} | {item['successes']}/{item['tasks']} "
            f"({item['success_rate']:.1%}) | {item['paired_success_delta_vs_B0']:+.1%} "
            f"| {item['memory_selected']} | {item['abstentions']} | {precision} "
            f"| {item['negative_transfer_count_vs_B0']} | {item['invalid_actions']} |"
        )
    lines += [
        "",
        "## Interpretation boundary",
        "",
        "This pilot tests persistence, retrieval, procedure scope, and transfer in a deterministic "
        "simulator. The training oracle supplies successful typed demonstrations; it is not a "
        "learned agent. Holdout tasks use new IDs and values. Variant C changes dependencies and "
        "is absent from training. B0 is a fixed default recipe; B1 uses recent episodes; B2 "
        "retrieves a matching raw episode; B3 reuses the latest family procedure without a scope "
        "check; B4 requires an exact validated procedure match and otherwise abstains to the "
        "default baseline.",
        "",
        "A CI smoke run is not a learning result. The predeclared full development pilot uses "
        "20 training and 20 held-out tasks per family and should be repeated over multiple seeds. "
        "No general-intelligence claim follows from this simulator.",
        "",
    ]
    (output_dir / "summary.md").write_text("\n".join(lines), encoding="utf-8")

    with (output_dir / "resource.csv").open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(
            handle,
            fieldnames=(
                "condition",
                "database_size_bytes",
                "jsonl_size_bytes",
                "elapsed_seconds",
            ),
        )
        writer.writeheader()
        for report in memory_reports:
            writer.writerow(
                {
                    "condition": report["condition"],
                    "database_size_bytes": report["database_size_bytes"],
                    "jsonl_size_bytes": report["jsonl_size_bytes"],
                    "elapsed_seconds": f"{condition_elapsed[report['condition']]:.6f}",
                }
            )

    failures = [item for item in all_results if not item["success"]]
    failure_lines = ["# PRIMUS-LAB-001 failures", ""]
    if not failures:
        failure_lines.append("No task failures.")
    else:
        for item in failures:
            failure_lines.append(
                f"- {item['condition']} / {item['task_id']} ({item['family']}/{item['variant']}): "
                f"plan={item['plan_source']}, selected={item['selected_variant']}, "
                f"abstained={item['abstained']}, errors={item['typed_errors']}."
            )
    (output_dir / "failures.md").write_text("\n".join(failure_lines) + "\n", encoding="utf-8")

    return {
        "manifest": manifest,
        "summaries": summaries,
        "output_dir": str(output_dir),
        "results": len(all_results),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--primus-exe", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--train-per-family", type=int, default=20)
    parser.add_argument("--eval-per-family", type=int, default=20)
    parser.add_argument("--seed", type=int, default=20261217)
    args = parser.parse_args()

    try:
        result = run_lab(
            args.primus_exe,
            args.output,
            args.train_per_family,
            args.eval_per_family,
            args.seed,
        )
    except Exception as error:
        print(f"PRIMUS-LAB-001 FAILED: {error}", file=sys.stderr)
        return 1

    print("PRIMUS-LAB-001: PASS")
    print(f"Results: {result['results']}")
    print(f"Output: {result['output_dir']}")
    for item in result["summaries"]:
        print(
            f"{item['condition']}: success={item['success_rate']:.1%}, "
            f"abstentions={item['abstentions']}, "
            f"negative_transfer={item['negative_transfer_count_vs_B0']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
