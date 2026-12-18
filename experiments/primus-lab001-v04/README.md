# PRIMUS-LAB-001 v0.4 — typed graph and persistent procedure experiment

**Status:** The `order_flow` simulator and three-seed Rust/SQLite persistent integration passed Windows CI run [50275322002](https://github.com/Frankmg2704/PRIMUS/actions/runs/50275322002). An initial second simulator family, `incident_flow`, now has structural and typed-parameter transfer tests; its persistent integration and cross-family baselines are pending.
**Scope:** deterministic, model-free, in-memory simulator plus isolated local SQLite profiles.

## Run simulator tests

```powershell
python -m unittest discover -s experiments/primus-lab001-v04 -p "test_*.py" -v
python experiments/primus-lab001-v04/graph_lab.py
```

## Run persistent integration locally

Build PRIMUS first:

```powershell
cargo build --release --locked
python experiments/primus-lab001-v04/persistent_integration.py --exe .\target\release\primus.exe --output .\lab001-v04-persistence --seed 4201
```

Use a separate empty output directory for each additional seed. Windows CI run 50275322002 completed the full persistence lifecycle for three independent seeds and preserved each report and JSONL profile as an artifact.

Each integration uses a temporary SQLite database. It stores training episodes and a procedure candidate, checks candidate abstention, adds reviewed task-outcome evidence, tests contradiction/refutation, creates a separately validated revision, and checks JSONL export/import plus doctor integrity.

Each output directory contains `integration-report.json` and `primus-lab001-v04.jsonl`. No default user database is read or modified.

## Safety and interpretation

The simulator and procedure executor have no access to host files, shell, processes, networks, accounts, or real-world actions. All tasks run in a closed typed in-memory world.

This experiment checks persistence of the procedure lifecycle in PRIMUS's real memory store. The three-seed `order_flow` CI result is a reproducibility check, not evidence of broad generalization. `incident_flow` is currently simulator-only; no cross-family learning claim is justified until both families share the same generic proposal/applicability pipeline and pass predeclared B0–B4 blind-holdout comparisons. Task semantics and ground-truth applicability labels remain explicit simulator definitions, and candidates are derived by deterministic abstraction.
