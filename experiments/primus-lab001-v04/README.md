# PRIMUS-LAB-001 v0.4 — typed graph and persistent procedure experiment

**Status:** Simulator slice passed 13 Python tests and its development pilot. The Windows CI persistent integration now runs independently over seeds 4201, 20261217, and 8675309.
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

Use a separate empty output directory for each additional seed. Windows CI runs the complete persistence lifecycle for three independent seeds and preserves each report and JSONL profile as an artifact.

Each integration uses a temporary SQLite database. It stores training episodes and a procedure candidate, checks candidate abstention, adds reviewed task-outcome evidence, tests contradiction/refutation, creates a separately validated revision, and checks JSONL export/import plus doctor integrity.

Each output directory contains `integration-report.json` and `primus-lab001-v04.jsonl`. No default user database is read or modified.

## Safety and interpretation

The simulator and procedure executor have no access to host files, shell, processes, networks, accounts, or real-world actions. All tasks run in a closed typed in-memory world.

This experiment checks persistence of the procedure lifecycle in PRIMUS's real memory store. It does not establish general autonomous learning: task semantics and ground-truth applicability labels remain explicit simulator definitions, and procedure candidates are derived by deterministic abstraction. Three-seed CI is a reproducibility check, not evidence of broad real-world generalization.
