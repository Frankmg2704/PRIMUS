# PRIMUS-LAB-001 runbook

**Status:** The deterministic harness and Windows CI smoke validation passed in run `50107914680`. This is a small one-seed simulator result, not proof of general learning or autonomous capability.

## Purpose

PRIMUS-LAB-001 checks whether structured experience stored by the Rust/SQLite memory core can be selected and reused on later simulator tasks. The harness has no LLM, does not call the network, and exposes no real files, shell, processes, accounts, or external tools to the simulated agent.

Python 3.12 is optional research orchestration only. It is not a PRIMUS runtime dependency. All durable experiment memories are written through the PRIMUS CLI and SQLite, exported as JSONL, imported into a fresh database, and retrieved after that restart.

## Run it

Build the normal release CLI, then use a new, empty output folder:

```powershell
cargo build --release --locked
python -m unittest discover -s experiments/primus-lab001 -p "test_*.py"
python .\experiments\primus-lab001\runner.py --exe .\target\release\primus.exe --output .\out\primus-lab-001 --train-per-family 20 --holdout-per-family 20 --seed 20261217
```

The full development pilot contains 40 training tasks and 40 held-out tasks (20 per family), repeated over multiple seeds. It is development-scale, not statistical proof. CI runs a smaller smoke configuration with 4 training and 6 held-out tasks per family (8 training and 12 held-out tasks overall).

The output folder must be empty or new. The runner refuses to overwrite existing results.

## Task families and scope

- **Order-sensitive workflow:** typed operations have prerequisite order. Training includes two known dependency profiles; held-out tasks use new IDs and values and add a third profile with a changed dependency.
- **Validation/recovery workflow:** typed inspection, invalidation or manifest creation, rebuild, validation, publication, and verification. The held-out set includes a profile whose validation requirements were not present in training.

Every task has a unique nonce. The action simulator rejects mismatched task scope, unknown actions, and actions whose preconditions are not met. Rejected actions do not change the simulated state. All policies have the same per-task action budget.

## Compared conditions

| Condition | Memory policy |
|---|---|
| B0 | No memory; one fixed default recipe per family. |
| B1 | Bounded recent context; the four most recent interleaved training episodes (two per family), without profile/variant filtering. |
| B2 | Raw episodic retrieval; FTS5 retrieves an episode for the matching family, without exact variant filtering. Its original task reference makes direct reuse fail the simulator's scope check. |
| B3 | Abstract procedure; the family procedure is reused without checking its variant/applicability conditions. |
| B4 | Selective procedure; activation/scope conditions must match. Otherwise it abstains from that procedure and uses the fixed generic fallback. |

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

## Latest CI smoke result

Windows CI run [50107914680](https://github.com/Frankmg2704/PRIMUS/actions/runs/50107914680) passed the full Rust pipeline and LAB-001 smoke. For seed 4201 (4 training and 6 held-out tasks per family), B0 scored 6/12, B1 0/12, B2 0/12, B3 6/12, and B4 8/12. B4 had 100% applicability and abstention precision/recall in this small split and zero negative transfer; B3 had two negative-transfer cases. These results only validate the harness and demonstrate policy differences in this simulator. They are not a general learning claim.
