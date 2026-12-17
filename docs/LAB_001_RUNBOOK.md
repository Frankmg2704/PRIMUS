# PRIMUS-LAB-001 runbook

**Status:** Initial deterministic harness implemented; Windows CI smoke validation pending. No learning/transfer result is established by the smoke test.

## Purpose

PRIMUS-LAB-001 checks whether structured experience stored by the Rust/SQLite memory core can be selected and reused on later simulator tasks. The harness has no LLM, does not call the network, and exposes no real files, shell, processes, accounts, or external tools to the simulated agent.

Python 3.12 is optional research orchestration only. It is not a PRIMUS runtime dependency. All durable experiment memories are written through the PRIMUS CLI and SQLite, exported as JSONL, imported into a fresh database, and retrieved after that restart.

## Run it

Build the normal release CLI, then use a new, empty output folder:

```powershell
cargo build --release --locked
python .\scripts\primus_lab_001.py --primus-exe .\target\release\primus.exe --output .\out\primus-lab-001 --train-per-family 20 --eval-per-family 20 --seed 20261217
```

The full development pilot contains 40 training tasks and 40 held-out tasks (20 per family). It is a development experiment, not statistical proof. CI deliberately runs a smaller smoke configuration with 6 training and 6 held-out tasks per family to validate the harness and CLI integration quickly.

The output folder must be empty or new. The runner refuses to overwrite existing results.

## Task families and scope

- **Order-sensitive workflow:** typed operations have prerequisite order. Training includes two known dependency profiles; held-out tasks use new IDs and values and add a third profile with a changed dependency.
- **Validation/recovery workflow:** typed inspection, invalidation or manifest creation, rebuild, validation, publication, and verification. The held-out set includes a profile whose validation requirements were not present in training.

Every task has a unique nonce. The action simulator rejects mismatched task scope, unknown actions, and actions whose preconditions are not met. Rejected actions do not change the simulated state. All policies have the same per-task action budget.

## Compared conditions

| Condition | Memory policy |
|---|---|
| B0 | No memory; one fixed default recipe per family. |
| B1 | Bounded recent context; five recent episodes per family, without profile filtering. |
| B2 | Raw episodic retrieval; only an episode matching both family and profile is selected. |
| B3 | Abstract procedure; latest family procedure is used without a profile/applicability check. |
| B4 | Selective procedure; exact family/profile and validated scope must match, otherwise the policy abstains and uses the safe default baseline. |

Training episodes are deterministic successful demonstrations produced by a simulator oracle. Procedure records are extracted only from consistent training demonstrations and linked to curated task-outcome evidence. The evaluation tasks are never used to create or revise memory.

## Persistence and reproducibility

Each condition receives an isolated database. Before evaluation the runner:
1. exports that database to a versioned JSONL snapshot;
2. imports the snapshot into a new database file;
3. runs doctor and checks SQLite and FTS5 integrity;
4. retrieves the stored memories from the restarted database.

The runner records the seed, task IDs, CLI version, commit, condition, memory snapshot digest, database/export sizes, raw outcomes, failures, and elapsed time.

## Artifacts

- manifest.json: protocol, seeds, split IDs, environment, executable version, commit, conditions, and per-condition snapshot metadata.
- results.jsonl: one result per task and condition, including selected memory, planned action sequence, typed errors, abstention, and success.
- summary.md: aggregate comparison of the five conditions.
- resource.csv: per-condition database/export sizes and setup time.
- failures.md: every failed held-out task and its selected policy.
- memory-b0.jsonl through memory-b4.jsonl: exact portable memory snapshots used after restart.

## Interpretation limits

A green CI run proves only that the harness, CLI, persistence, and result accounting work. It does not prove learning. The simulator's training oracle supplies successful demonstrations; the experiment measures whether memory policies persist, retrieve, scope, and transfer those procedures to new task IDs/values. The third profile measures out-of-scope rejection and fallback.

A learning claim requires repeatable paired held-out benefit, per-family reporting, no concealed regression, correct scope/abstention, retained provenance after restart, and budget compliance. The initial simulator result applies only to these declared task families. It is not evidence of general intelligence or broad real-world autonomy.

The reference H81M-CT / i3-4170 PC has not been measured by GitHub-hosted CI. Run the full pilot and the separate hardware-validation script on that PC only when the local build and power situation permit.
