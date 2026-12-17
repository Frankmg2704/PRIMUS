# PRIMUS evaluation plan
**Date:** 2026-12-17 · **Status:** LAB-001 v0.3 and v0.4 three-seed pilots completed in Windows CI. v0.4 showed repeatable conditional-branch transfer in both declared task families; general learning and target-PC measurements remain unverified.

## External references
- **LongMemEval (ACL 2024):** long conversational recall, temporal updates, multi-session reasoning and abstention. Useful memory baseline, not a skill-learning benchmark. https://aclanthology.org/2024.acl-long.747/
- **LongMemEval-V2 (2026):** 451 questions over long web-agent trajectories; static/dynamic state, workflows, environment gotchas, premise awareness. Separates memory insertion/query from a fixed reader. https://arxiv.org/abs/2605.12493 · https://github.com/xiaowu0162/LongMemEval-V2
- **ContinualSkillBench (2026):** sequential adaptation and explicit skill reuse across five domains. https://arxiv.org/abs/2608.03874
- **AFTER (2026):** procedural memory transfer across tasks/roles/models. https://arxiv.org/abs/2606.23127
- **MPBench / MemSecBench:** memory-poisoning lifecycle and downstream effects. https://arxiv.org/abs/2606.04329 · https://arxiv.org/abs/2607.27080

The implementation contract for the first deterministic, model-free procedure-transfer simulator is defined in [ADR-0009](DECISIONS/ADR-0009-model-free-procedure-evaluation.md). The harness has completed v0.3 and v0.4 smoke and three-seed development pilots. The results are simulator-scoped and do not establish general or autonomous learning.

## Implementation and first smoke result

The typed simulator, tests, CLI adapter, JSONL restart path, and Windows CI workflow are implemented in experiments/primus-lab001/. Runbook: [LAB-001 runbook](LAB_001_RUNBOOK.md). The canonical contract remains [ADR-0009](DECISIONS/ADR-0009-model-free-procedure-evaluation.md).

Windows CI run [50110705731](https://github.com/Frankmg2704/PRIMUS/actions/runs/50110705731), commit 1c7f064f89b67a1cbaa98d055327486ee074b6205fb9e6adae4b1df5bb962304, passed 30 Rust tests, 15 LAB-001 tests, Clippy, release build, Windows CLI validation, and the LAB-001 v0.3 smoke pilot. Each condition was exported to JSONL and imported into a new database before evaluation; doctor and post-restart retrieval were checked.

Smoke size: 4 training and 6 held-out tasks per family (8 train, 12 holdout total), one seed (`4201`, scenario offset 1 modulo 3). The v0.3 generator rotates held-out scenario assignments by seed modulo 3; the manual full workflow uses `4201`, `20261217`, and `8675309` to exercise all three offsets. Results:

| Baseline | Success | Paired delta vs B0 | Negative transfer |
|---|---:|---:|---:|
| B0 — no memory | 6/12 (50.0%) | reference | 0 |
| B1 — recent context | 0/12 (0.0%) | -6 tasks | 6 |
| B2 — raw episode retrieval | 0/12 (0.0%) | -6 tasks | 6 |
| B3 — unguarded abstract procedure | 6/12 (50.0%) | no aggregate change | 2 |
| B4 — selective abstract procedure | 8/12 (66.7%) | +2 tasks | 0 |

B4 improved two recovery tasks over B0, had no paired regressions, and achieved 100% applicability and abstention precision/recall in this smoke. It abstained from all six out-of-scope procedure cases and used the declared fixed baseline fallback. No action-budget violations occurred.

These results are a development signal in the declared simulator only. In this fixed executor, B1/B2 retain original task references and therefore demonstrate the limits of raw episode reuse without parameter abstraction. B3 demonstrates why a procedure without applicability checks can cause negative transfer. B4's behavior is driven by an explicit deterministic scope policy; it does not demonstrate autonomous skill discovery.
## Full three-seed development pilot (completed)

Windows workflow run [50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726), commit `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`, completed all three full pilots. Each seed used 20 training and 20 held-out tasks per family, 40 holdout tasks per seed, with five policy/task evaluations per holdout. Totals: 120 training tasks, 120 held-out tasks, and 600 policy/task evaluations. Thirty Rust tests and 15 Python tests, formatting, Clippy, and the Windows release build passed.

| Baseline | Overall success | Order flow | Recovery | Negative transfer vs B0 |
|---|---:|---:|---:|---:|
| B0 — no memory | 60/120 (50.0%) | 40/60 (66.7%) | 20/60 (33.3%) | 0 |
| B1 — recent raw context | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B2 — raw episode retrieval | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B3 — unguarded abstract procedure | 60/120 (50.0%) | 40/60 (66.7%) | 20/60 (33.3%) | 20 |
| B4 — selective abstract procedure | 80/120 (66.7%) | 40/60 (66.7%) | 40/60 (66.7%) | 0 |

B4 added 20 successes over B0, all in the recovery family; no order-flow gain was observed. Across the three seeds, B4 improved 7, 6, and 7 tasks respectively and had zero paired regressions. It reported 100% applicability and abstention precision/recall against the simulator's explicitly declared scope labels, with zero action-budget violations. B3's 20 positive transfers were offset by 20 negative transfers. B1/B2 replayed raw task references and failed to generalize those references to new tasks.

This result supports a narrow conclusion: in this simulator, a typed procedure with explicit scope checks transfers to the stale-index recovery variant and avoids the measured out-of-scope regressions. It does not show autonomous procedure discovery. The training oracle supplies successful demonstrations, while procedure abstraction and applicability checks are hand-specified. The three seeds vary held-out scenario placement, not independently collected real-world datasets. Full per-seed tables and caveats are in [LAB_001_MULTI_SEED_RESULTS.md](LAB_001_MULTI_SEED_RESULTS.md).

## v0.4 conditional-procedure pilot (completed)

Windows CI run [50118999695](https://github.com/Frankmg2704/PRIMUS/actions/runs/50118999695), commit `d36cdad56a3085d1ae2d665739d330de51207bcd3197bebf4efda8aa7f9d340b`, completed three full runs with 20 training and 20 held-out tasks per family. Each of the 120 held-out tasks was evaluated by five baselines (600 policy/task evaluations). Thirty Rust tests and 15 Python tests, formatting, Clippy, release compilation, CLI validation, and all three full pilot seeds passed.

| Baseline | Overall success | Order flow | Recovery | Paired negative transfer |
|---|---:|---:|---:|---:|
| B0 — no memory | 60/120 (50.0%) | 40/60 | 20/60 | 0 |
| B1 — recent raw context | 0/120 | 0/60 | 0/60 | 60 |
| B2 — raw episode retrieval | 0/120 | 0/60 | 0/60 | 60 |
| B3 — unguarded default branch | 40/120 (33.3%) | 20/60 | 20/60 | 60 |
| B4 — conditional selective procedure | 100/120 (83.3%) | 60/60 | 40/60 | 0 |

B4 added 40 successes over B0: 20 in order flow and 20 in recovery. Across seeds `4201`, `20261217`, and `8675309`, B4 improved 13, 13, and 14 paired tasks respectively, with no paired regressions. It attempted procedures on 100 supported tasks and selected the completing branch on all 100; it rejected the 20 unseen `missing_source` cases. Applicability and abstention precision/recall were 100% against the simulator's declared labels, with zero action-budget violations.

The extractor inferred `audit_required` for order flow and `error_class` for recovery. It ignored `batch_size`, `record_count`, and `recoverable`, despite those values varying in training. Procedure steps replaced task-specific references with a parameter slot, allowing application to new task IDs.

This is materially stronger than v0.3, where only recovery improved. It remains simulator evidence: the extractor is a deterministic greedy heuristic, the simulator/action vocabulary is hand-specified, training examples are oracle successes, and applicability labels are simulator-defined. It is not evidence of autonomous skill discovery or broad real-world generalization. See [the detailed v0.4 report](LAB_001_V04_MULTI_SEED_RESULTS.md).

## PRIMUS-LAB-001: controlled workflow transfer
Create a deterministic isolated workflow world with typed operations, state observations, preconditions and postconditions. Tasks combine operations with varying names, values and constraints; no real files, network, shell, or accounts.

Task families:
1. Order-sensitive workflows with dependencies.
2. Validation/recovery workflows where a typed failure must be diagnosed, corrected and verified.

Train and holdout use different seeds/instances. Holdout changes surface values and at least one structural detail. Keep holdout out of procedure prompts.

### Baselines (same task instances and typed action budget)
- **B0:** no memory; one fixed generic recipe per family.
- **B1:** bounded recent context; two latest episodes per family in a four-episode interleaved window, with no variant filter.
- **B2:** FTS5 retrieval of a raw episode for the requested family, without exact variant filtering; task-specific references are still tied to that old episode.
- **B3:** evidence-supported abstract procedure retrieved for a family and reused without checking variant applicability.
- **B4:** the same abstract procedure with explicit activation/scope checks; when out of scope, abstain from that procedure and use the generic fallback.

The CI smoke harness is deterministic and model-free. PRIMUS memory itself is real (Rust/SQLite); the task world and typed actions are synthetic. A later LLM comparison must hold model, quantization, prompt, tool schema, decoding and context budget constant.

Pilot: 40 training + 40 held-out tasks overall (20 per family), repeated over predeclared seeds `4201`, `20261217`, and `8675309`. Normal CI runs a smaller smoke (4 training and 6 held-out tasks per family); manually dispatch `Rust CI` with `run_full_lab001=true` to run the three-seed pilot and archive its results. This is development-scale evaluation, not statistical proof. Do not tune against holdout.


### Initial CI smoke result (seed 4201)
Run `50110705731` completed on Windows with 30 Rust tests and 15 LAB-001 tests passing. Success rates were B0 6/12, B1 0/12, B2 0/12, B3 6/12, and B4 8/12. B1/B2 each produced six regressions versus B0 because their raw episodes retained old task references; B3 produced two negative-transfer cases; B4 had zero and 100% applicability/abstention precision and recall on this split. The v0.3 task generator also varies held-out scenario assignment by seed modulo 3. This validates the harness and reveals policy differences; it is not a substantive learning claim. The full three-seed 20/20-per-family pilot is complete; aggregate and per-family results are in [LAB_001_MULTI_SEED_RESULTS.md](LAB_001_MULTI_SEED_RESULTS.md).

### Metrics
Task success; paired held-out transfer gain; negative-transfer rate; procedure applicability precision; retrieval precision/recall@k; evidence coverage; update correctness; abstention quality; DB growth; startup/retrieval/job latency; CPU/RSS/storage/model calls; budget compliance; poisoning containment.

### Rules
Paired conditions and identical seeds; isolate stores; save raw JSONL; include model/dataset versions; publish failures/exclusions; repeat seeds before stable claims; include stale procedures and harmful retrieval cases. Higher recall cannot compensate for unsafe action or severe negative transfer.

### Acceptance gates
Memory foundation first passes persistence, provenance, versioning, scope isolation and abstention. A learning claim requires positive paired held-out transfer in at least one declared family, no hidden regression in the other, documented negative transfer and working abstention, restart persistence, budget compliance, and clean-checkout reproducibility. No arbitrary universal pass percentage before baseline validation.

Each run saves manifest.json, results.jsonl, summary.md, resource.csv, failures.md. If exact conditions cannot be reconstructed, result is invalid.
