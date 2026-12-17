# PRIMUS-LAB-001 — controlled procedure transfer

This experiment compares five model-free memory policies in a deterministic typed workflow simulator. It is an evaluation tool, not a production action engine. The simulator cannot access host files, invoke shell commands, use a network, or interact with accounts.

## Compared baselines

- **B0 — no memory:** fixed safe baseline plans.
- **B1 — bounded recent context:** reuses the latest episode for the task family from the four most recent interleaved training episodes (two per family), without variant filtering.
- **B2 — raw episode retrieval:** retrieves an episode for the task family through PRIMUS FTS5 administrative search, without exact variant filtering. Its task-specific reference remains bound to the original episode.
- **B3 — abstract procedure:** retrieves the curated procedure for the family through evidence-gated answer search but ignores its variant/applicability conditions.
- **B4 — selective procedure:** checks the procedure's activation/scope conditions before applying it; if out of scope, it abstains from that procedure and uses the declared generic fallback.

Each condition has its own isolated PRIMUS database. B2–B4 store training episodes. B3–B4 derive an abstract typed action skeleton from repeated training episodes, replace task-specific identifiers with a parameter slot, and store it as a procedure supported by a curated simulator outcome. The final profile for every condition is exported to JSONL.

## Task families

1. **Order-sensitive workflow:** a standard order path and a held-out variant that requires an additional audit operation.
2. **Validation/recovery:** a stale-index recovery path and a held-out missing-source case that is outside the learned procedure's scope.

Task references and values change between training and held-out tasks. The environment exposes only typed observations and operation results; the required action sequence remains internal to the simulator. Invalid operations stop at the first failure. Held-out structural variants are assigned using seed modulo 3, so predeclared seeds change which task indices carry the harder cases, not only their generated references.

## Run locally

Build PRIMUS first, then run:

```powershell
python -m unittest discover -s experiments/primus-lab001 -p "test_*.py"
python experiments/primus-lab001/runner.py --exe target/release/primus.exe --output .\lab001-results --train-per-family 4 --holdout-per-family 6 --seed 4201
```

Output includes:
- `manifest.json`: seed, task counts, executable hash, and commit;
- `results.jsonl`: one row per baseline/task pair;
- `summary.md` and `summary.json`: success, paired delta, abstention, and negative-transfer metrics;
- `failures.md`: all failures and abstentions;
- `resource.csv`: profile export sizes and measured policy latency;
- `profiles/*.jsonl`: isolated, portable PRIMUS profile snapshots for each baseline.

The runner refuses to overwrite a non-empty output directory.

## Completed three-seed development pilot

Windows CI workflow run [50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726) completed the full v0.3 pilot with seeds `4201`, `20261217`, and `8675309` (20 training and 20 held-out tasks per family per seed).

| Baseline | Success |
|---|---:|
| B0 | 60/120 (50.0%) |
| B1 | 0/120 |
| B2 | 0/120 |
| B3 | 60/120 (50.0%) |
| B4 | 80/120 (66.7%) |

B4's 20 additional successes were all in recovery; order-flow success matched B0. B4 showed no paired regression across the three runs. B3 produced 20 negative-transfer cases; B1/B2 each produced 60. Full per-family tables, per-seed values, and interpretation limits are in [docs/LAB_001_MULTI_SEED_RESULTS.md](../../docs/LAB_001_MULTI_SEED_RESULTS.md).

## Interpretation limits

The v0.3 CI smoke run uses 4 training and 6 held-out tasks per family (8 training and 12 held-out tasks overall, seed 4201; scenario offset 1 modulo 3). The three-seed development pilot is complete. It validates reproducibility, persistence, retrieval, and scoped policy differences. It is still not statistically conclusive because it uses a small, hand-designed simulator.

A successful simulator result is evidence of transfer only within this declared toy environment. It is not proof of generalized learning, autonomous intelligence, or real-world procedure safety. No model is used. The executable PRIMUS memory engine is real; the task world and action vocabulary are synthetic and isolated.
