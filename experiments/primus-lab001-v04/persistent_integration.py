#!/usr/bin/env python3
"""Validate LAB-001 v0.4 procedure lifecycle against the real PRIMUS SQLite CLI."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import tempfile
from dataclasses import replace
from pathlib import Path
from typing import Any

from graph_lab import (
    ProcedureRecord, ProcedureStatus, build_applicability_model,
    create_revision, derive_candidate, evaluate_blind_holdout,
    is_task_in_scope, make_incident_task, make_task, mark_contested, promote_candidate,
    validate_candidate,
)

MARKER = "PRIMUSLAB001V04PROCEDURE"
UUID = r"([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})"


class PrimusCli:
    def __init__(self, exe: Path, db: Path):
        self.exe = exe.resolve()
        self.db = db.resolve()
        if not self.exe.is_file():
            raise FileNotFoundError(self.exe)

    def run(self, *args: str, database: Path | None = None) -> str:
        db = (database or self.db).resolve()
        command = [str(self.exe), "--db", str(db), *map(str, args)]
        result = subprocess.run(
            command, capture_output=True, check=False, text=True,
            encoding="utf-8", errors="replace",
        )
        output = (result.stdout or "") + (result.stderr or "")
        if result.returncode:
            raise RuntimeError(f"PRIMUS command failed {result.returncode}: {command!r}\n{output}")
        return output

    @staticmethod
    def parse_id(output: str, prefix: str) -> str:
        match = re.search(prefix + UUID, output, re.IGNORECASE)
        if not match:
            raise RuntimeError(f"Could not parse record ID from output:\n{output}")
        return match.group(1)

    def add(self, kind: str, source: str, text: str, supersedes: str | None = None) -> str:
        args = ["add", "--kind", kind, "--source", source]
        if supersedes:
            args += ["--supersedes", supersedes]
        args.append(text)
        return self.parse_id(self.run(*args), r"Saved\s+")

    def evidence(
        self, source_family: str, locator: str, title: str, excerpt: str
    ) -> str:
        output = self.run(
            "evidence-add", "--origin", "task_outcome",
            "--source-family", source_family, "--locator", locator,
            "--title", title, "--excerpt", excerpt[:3900],
        )
        return self.parse_id(output, r"Evidence saved:\s+")

    def link_review(
        self, claim_id: str, evidence_id: str, relation: str, reason: str
    ) -> None:
        self.run("evidence-link", claim_id, evidence_id, "--relation", relation)
        self.run(
            "evidence-review", evidence_id, "--trust-zone", "curated",
            "--reason", reason,
        )


def serialize_episode(task: Any) -> str:
    value = {
        "marker": "PRIMUSLAB001V04EPISODE",
        "task_id": task.task_id,
        "family": task.family,
        "schema_version": task.schema_version,
        "features": dict(task.features),
        "parameters": {
            key: {"value": item.value, "type": item.type_name}
            for key, item in task.parameters.items()
        },
        "nodes": [
            {
                "node_id": node.node_id,
                "action": node.action,
                "after": list(node.after),
                "parameters": {
                    key: {"value": item.value, "type": item.type_name}
                    for key, item in node.parameters.items()
                },
            }
            for node in task.nodes
        ],
        "outcome": "success",
    }
    return "PRIMUSLAB001V04EPISODE\n" + json.dumps(
        value, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    )


def serialize_candidate(
    candidate: Any, version: int, parent_version: int | None,
    supersedes: str | None, validation: Any,
) -> str:
    nodes = []
    for node in candidate.nodes:
        parameters = {}
        for name, pattern in node.parameters.items():
            if hasattr(pattern, "name") and hasattr(pattern, "type_name"):
                parameters[name] = {
                    "kind": "slot", "name": pattern.name, "type": pattern.type_name
                }
            else:
                value = pattern.value
                parameters[name] = {
                    "kind": "literal", "type": value.type_name, "value": value.value
                }
        nodes.append({
            "node_id": node.node_id, "action": node.action,
            "after": list(node.after), "parameters": parameters,
        })
    value = {
        "marker": MARKER,
        "schema": 1,
        "family": candidate.family,
        "task_schema_version": candidate.schema_version,
        "procedure_version": version,
        "parent_version": parent_version,
        "supersedes_knowledge_id": supersedes,
        "nodes": nodes,
        "parent_episode_ids": list(candidate.parent_episode_ids),
        "validation": {
            "tasks": validation.tasks,
            "predicted_applicable": validation.predicted_applicable,
            "true_applicable": validation.true_applicable,
            "applicability_precision": validation.applicability_precision,
            "applicability_recall": validation.applicability_recall,
            "abstention_precision": validation.abstention_precision,
            "abstention_recall": validation.abstention_recall,
            "execution_successes": validation.execution_successes,
            "budget_violations": validation.budget_violations,
            "passed": validation.passed,
        },
        "scope": "PRIMUS-LAB-001 v0.4 deterministic simulator only",
    }
    return MARKER + "\n" + json.dumps(
        value, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    )


def assert_abstain(cli: PrimusCli, stage: str) -> None:
    output = cli.run("answer-search", MARKER)
    if "ABSTAIN" not in output:
        raise AssertionError(f"Expected abstention at {stage}:\n{output}")


def assert_answerable(cli: PrimusCli, claim_id: str, stage: str) -> None:
    output = cli.run("answer-search", MARKER)
    if claim_id not in output or "support=supported" not in output:
        raise AssertionError(f"Expected active supported procedure at {stage}:\n{output}")


def execute(exe: Path, output_dir: Path, seed: int, family: str = "order_flow") -> dict[str, Any]:
    output_dir = output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    if any(output_dir.iterdir()):
        raise FileExistsError(f"output directory must be empty: {output_dir}")

    if family not in {"order_flow", "incident_flow"}:
        raise ValueError(f"Unsupported LAB-001 task family: {family}")
    task_factory = make_task if family == "order_flow" else make_incident_task
    report: dict[str, Any] = {
        "experiment": "PRIMUS-LAB-001-v0.4-persistence",
        "family": family,
        "seed": seed,
        "model_calls": 0,
        "network_calls": 0,
        "real_world_actions": 0,
        "steps": [],
    }

    with tempfile.TemporaryDirectory(prefix="primus-lab001-v04-") as temp:
        root = Path(temp)
        db = root / "working.db"
        cli = PrimusCli(exe, db)
        cli.run("init")

        training = [task_factory("train", i, seed) for i in range(100)]
        eligible = [task for task in training if is_task_in_scope(task)]
        if len(eligible) < 8:
            raise RuntimeError("Insufficient in-scope training episodes")

        parents = eligible[:8]
        episode_ids = [
            cli.add("episode", "lab001-v04-training", serialize_episode(task))
            for task in parents
        ]
        candidate = replace(
            derive_candidate(parents), parent_episode_ids=tuple(episode_ids)
        )

        applicability = build_applicability_model(training)
        validation_tasks = [
            task_factory("validation", i, seed + 1) for i in range(80)
        ]
        python_v1 = ProcedureRecord(candidate, version=1)
        validation_v1 = validate_candidate(
            python_v1, applicability, validation_tasks
        )
        if not validation_v1.passed:
            raise RuntimeError(f"v1 validation gate failed: {validation_v1!r}")
        promote_candidate(python_v1)

        v1_text = serialize_candidate(
            candidate, 1, None, None, validation_v1
        )
        v1_id = cli.add("procedure", "lab001-v04-candidate", v1_text)
        assert_abstain(cli, "candidate before evidence review")

        support_id = cli.evidence(
            f"primus-lab001-v04-validation-seed-{seed}",
            f"simulator:lab001-v04/{seed}/validation",
            "LAB-001 v0.4 independent validation outcome",
            (
                f"passed={validation_v1.passed}; tasks={validation_v1.tasks}; "
                f"precision={validation_v1.applicability_precision}; "
                f"recall={validation_v1.applicability_recall}; "
                f"abstention_recall={validation_v1.abstention_recall}; "
                f"executions={validation_v1.execution_successes}; "
                f"budget_violations={validation_v1.budget_violations}"
            ),
        )
        cli.link_review(
            v1_id, support_id, "supports",
            "Predeclared independent validation split passed all promotion gates.",
        )
        assert_answerable(cli, v1_id, "validated v1")

        holdout = [task_factory("holdout", i, seed + 2) for i in range(100)]
        holdout_report = evaluate_blind_holdout(python_v1, applicability, holdout)
        if holdout_report["holdout_used_for_updates"]:
            raise AssertionError("Blind holdout must remain read-only.")
        report["holdout"] = holdout_report
        report["steps"].append({
            "name": "v1_candidate_reviewed_and_retrievable",
            "knowledge_id": v1_id,
            "support_evidence_id": support_id,
        })

        contradiction_id = cli.evidence(
            f"primus-lab001-v04-counterexample-seed-{seed}",
            f"simulator:lab001-v04/{seed}/contradiction",
            "LAB-001 v0.4 curated counterexample",
            "A separate counterexample disproves unconditional applicability of this procedure version.",
        )
        cli.link_review(
            v1_id, contradiction_id, "contradicts",
            "Independent counterexample invalidates automatic reuse of this procedure version.",
        )
        mark_contested(python_v1, contradiction_id)
        assert_abstain(cli, "v1 after curated contradiction")
        contested = cli.run("show", v1_id)
        if "support=contested" not in contested:
            raise AssertionError(f"Expected contested v1:\n{contested}")

        cli.run(
            "claim-refute", v1_id, "--reason",
            "The curated counterexample disproved the v1 applicability claim.",
        )
        refuted = cli.run("show", v1_id)
        if "support=refuted" not in refuted:
            raise AssertionError(f"Expected refuted v1:\n{refuted}")

        python_v2 = create_revision(python_v1, candidate)
        validation_v2 = validate_candidate(
            python_v2,
            applicability,
            [task_factory("revision-validation", i, seed + 3) for i in range(80)],
        )
        if not validation_v2.passed:
            raise RuntimeError(f"v2 validation gate failed: {validation_v2!r}")
        promote_candidate(python_v2)
        v2_text = serialize_candidate(
            candidate, python_v2.version, python_v2.parent_version,
            v1_id, validation_v2,
        )
        v2_id = cli.add(
            "procedure", "lab001-v04-revision-candidate", v2_text,
            supersedes=v1_id,
        )
        assert_abstain(cli, "v2 candidate before its own evidence review")

        revision_evidence_id = cli.evidence(
            f"primus-lab001-v04-revision-validation-seed-{seed}",
            f"simulator:lab001-v04/{seed}/revision-validation",
            "LAB-001 v0.4 independent v2 validation outcome",
            (
                f"version=2; passed={validation_v2.passed}; tasks={validation_v2.tasks}; "
                f"precision={validation_v2.applicability_precision}; "
                f"recall={validation_v2.applicability_recall}; "
                f"abstention_recall={validation_v2.abstention_recall}; "
                f"executions={validation_v2.execution_successes}; "
                f"budget_violations={validation_v2.budget_violations}"
            ),
        )
        cli.link_review(
            v2_id, revision_evidence_id, "supports",
            "New version passed its own independent validation; no approval was inherited.",
        )
        assert_answerable(cli, v2_id, "validated v2")

        old_after_revision = cli.run("show", v1_id)
        if "support=refuted" not in old_after_revision or "lifecycle=superseded" not in old_after_revision:
            raise AssertionError(
                "Expected predecessor to remain refuted and superseded:\n"
                + old_after_revision
            )
        report["steps"].append({
            "name": "v1_refuted_and_v2_revised",
            "v1_id": v1_id,
            "v2_id": v2_id,
            "v2_evidence_id": revision_evidence_id,
        })

        export_path = output_dir / "primus-lab001-v04.jsonl"
        cli.run("export-jsonl", str(export_path))
        export_hash = hashlib.sha256(export_path.read_bytes()).hexdigest()
        restored_db = root / "restored.db"
        imported = subprocess.run(
            [str(exe.resolve()), "import-jsonl", str(export_path), str(restored_db)],
            capture_output=True, check=False, text=True,
            encoding="utf-8", errors="replace",
        )
        import_output = (imported.stdout or "") + (imported.stderr or "")
        if imported.returncode:
            raise RuntimeError(f"JSONL import failed:\n{import_output}")

        restored = PrimusCli(exe, restored_db)
        doctor = restored.run("doctor")
        if "sqlite_integrity=ok" not in doctor or "fts5_integrity=ok" not in doctor:
            raise AssertionError(f"Restored database failed integrity checks:\n{doctor}")

        answer = restored.run("answer-search", MARKER)
        v1_result_prefix = f"{v1_id} [procedure "
        v2_result_prefix = f"{v2_id} [procedure "
        if v2_result_prefix not in answer or v1_result_prefix in answer:
            raise AssertionError(
                "Only the active v2 record should be returned; the old ID may remain "
                f"inside the supersedes history field. Output:\n{answer}"
            )

        v1_history = restored.run("show", v1_id)
        v2_history = restored.run("show", v2_id)
        if "support=refuted" not in v1_history or "lifecycle=superseded" not in v1_history:
            raise AssertionError(f"v1 history lost after JSONL import:\n{v1_history}")
        if "support=supported" not in v2_history or "lifecycle=active" not in v2_history:
            raise AssertionError(f"v2 status lost after JSONL import:\n{v2_history}")

        v1_evidence = restored.run("evidence-list", v1_id)
        v2_evidence = restored.run("evidence-list", v2_id)
        if support_id not in v1_evidence or contradiction_id not in v1_evidence:
            raise AssertionError("v1 evidence history was not preserved after JSONL import")
        if revision_evidence_id not in v2_evidence:
            raise AssertionError("v2 validation evidence was not preserved after JSONL import")

        report["steps"].append({
            "name": "jsonl_import_restart_and_integrity_verified",
            "export_bytes": export_path.stat().st_size,
            "export_sha256": export_hash,
            "restored_answer_search_id": v2_id,
            "doctor": doctor.strip().splitlines(),
        })

    report["status"] = "passed"
    report_path = output_dir / "integration-report.json"
    report_path.write_text(
        json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    print(f"PRIMUS-LAB-001 v0.4 PERSISTENCE PASSED: {report_path}")
    return report


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Exercise LAB-001 v0.4 through the real PRIMUS SQLite CLI."
    )
    parser.add_argument("--exe", required=True, help="Built PRIMUS executable.")
    parser.add_argument("--output", required=True, help="Empty output directory.")
    parser.add_argument("--seed", type=int, default=4201)
    parser.add_argument("--family", choices=("order_flow", "incident_flow"), default="order_flow")
    args = parser.parse_args()
    try:
        execute(Path(args.exe), Path(args.output), args.seed, args.family)
    except Exception as exc:
        print(f"PRIMUS-LAB-001 v0.4 PERSISTENCE FAILED: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
