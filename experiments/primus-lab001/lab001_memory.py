from lab001_model import *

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


