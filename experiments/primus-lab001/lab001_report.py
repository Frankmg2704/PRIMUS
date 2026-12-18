from lab001_model import *
from lab001_memory import *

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


