# PRIMUS-LAB-001 v0.4 — typed graph and persistent procedure experiment

**Status:** Both `order_flow` and `incident_flow` passed the complete Rust/SQLite persistent lifecycle across three seeds each in [Windows CI run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005). C0–C4 classifier-control comparisons passed six blind holdouts in [run 50281299148](https://github.com/Frankmg2704/PRIMUS/actions/runs/50281299148); simulator-level adversarial tests passed. Persistent memory-poisoning tests remain open.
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

Use a separate empty output directory for each additional seed. Windows CI run 50279834005 completed six independent family/seed integrations (two families × three seeds) and preserved all reports and JSONL profiles as an artifact.

Each integration uses a temporary SQLite database. It stores training episodes and a procedure candidate, checks candidate abstention, adds reviewed task-outcome evidence, tests contradiction/refutation, creates a separately validated revision, and checks JSONL export/import plus doctor integrity.

Each output directory contains `integration-report.json` and `primus-lab001-v04.jsonl`. No default user database is read or modified.

## Safety and interpretation

The simulator and procedure executor have no access to host files, shell, processes, networks, accounts, or real-world actions. All tasks run in a closed typed in-memory world.

This experiment checks persistence of the procedure lifecycle in PRIMUS's real memory store. The six family/seed integrations establish reproducibility of the generic proposal/applicability and persistence pipeline in these synthetic families; they do not establish broad real-world generalization. The new C0–C4 classifier controls measure the applicability layer and remain distinct from the original v0.3 B0–B4 baselines. Across six 200-task holdouts, C4 achieved 100% precision/recall with zero false positives; C3 exact lookup abstained on all holdouts because of the unique irrelevant context nonce. This is a synthetic result, not evidence of real-world general intelligence. Task semantics and ground-truth applicability labels remain explicit simulator definitions, and candidates are derived by deterministic abstraction.
