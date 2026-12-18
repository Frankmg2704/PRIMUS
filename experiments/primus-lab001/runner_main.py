"""Command-line orchestration for the LAB-001 v0.3 pilot."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

from runner_core import *
from runner_eval import *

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
                    (
                        task.family == "order_flow"
                        and not task.context["audit_required"]
                    )
                    or (
                        task.family == "recovery"
                        and task.context["error_class"] == "stale_index"
                    )
                ) if baseline in ("B3", "B4") else None
                procedure_attempted = (
                    baseline in ("B3", "B4") and decision == "attempt"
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
