# PRIMUS-LAB-001 v0.4 — three-seed conditional-procedure evaluation

**Status:** Completed successfully in Windows GitHub Actions. The results support conditional procedure transfer inside this deterministic simulator only; they do not establish general autonomous learning.

## Reproduction record

- Workflow: [50118999695](https://github.com/Frankmg2704/PRIMUS/actions/runs/50118999695)
- Tested commit: \`d36cdad56a3085d1ae2d665739d330de51207bcd3197bebf4efda8aa7f9d340b\`
- Lab version: \`primus-lab001-v0.4\`
- Seeds: \`4201\`, \`20261217\`, \`8675309\` (scenario offsets 1, 0, and 2 modulo 3).
- Per seed: 20 training and 20 held-out tasks in each family.
- Totals: 120 training tasks, 120 held-out tasks, and 600 baseline/task evaluations across five policies.
- Validation: 30 Rust tests, 15 Python tests, formatting, Clippy, release build, Windows CLI validation, smoke pilot, and all three full pilots passed.
- All five memory profiles for every seed were exported to JSONL, imported into fresh databases, checked with \`doctor\`, and queried after restart.
- Model calls: 0. Network calls: 0. Real-world actions: 0.

The \`primus-lab001-full-multiseed\` Actions artifact contains the per-seed manifests, raw \`results.jsonl\`, summaries, failures, resource CSV files, and five memory-profile snapshots per seed.

## Aggregate held-out results

| Baseline | Overall success | Order flow | Recovery | Negative transfer vs B0 |
|---|---:|---:|---:|---:|
| B0 — no memory | 60/120 (50.0%) | 40/60 (66.7%) | 20/60 (33.3%) | 0 |
| B1 — recent raw context | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B2 — raw episode retrieval | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B3 — unguarded default procedure branch | 40/120 (33.3%) | 20/60 (33.3%) | 20/60 (33.3%) | 60 |
| **B4 — conditional, selective procedure** | **100/120 (83.3%)** | **60/60 (100%)** | **40/60 (66.7%)** | **0** |

B4 produced **40 additional successes** over B0: 20 in order flow and 20 in recovery. This is a 33.3 percentage-point increase in the aggregate held-out success rate (83.3% vs 50.0%).

The paired comparison for B4 had 20 improved and zero regressed order-flow tasks, plus 20 improved and zero regressed recovery tasks. Forty other tasks had the same outcome as B0. The gains repeated in each seed.

## Results by seed

| Seed | B0 | B1 | B2 | B3 | B4 | B4 paired gain vs B0 |
|---|---:|---:|---:|---:|---:|---:|
| 4201 | 20/40 | 0/40 | 0/40 | 13/40 | 33/40 | +13 |
| 20261217 | 21/40 | 0/40 | 0/40 | 13/40 | 34/40 | +13 |
| 8675309 | 19/40 | 0/40 | 0/40 | 14/40 | 33/40 | +14 |
| **Total** | **60/120** | **0/120** | **0/120** | **40/120** | **100/120** | **+40** |

Per-family success by seed:

| Seed | B0 order | B4 order | B0 recovery | B4 recovery |
|---|---:|---:|---:|---:|
| 4201 | 13/20 | 20/20 | 7/20 | 13/20 |
| 20261217 | 14/20 | 20/20 | 7/20 | 14/20 |
| 8675309 | 13/20 | 20/20 | 6/20 | 13/20 |
| **Total** | **40/60** | **60/60** | **20/60** | **40/60** |

## What the procedure extractor inferred

The extractor receives successful typed episodes from the training split. It searches for a small set of context keys that separates episodes requiring different action sequences, penalizing high-cardinality fields so incidental values are less likely to become lookup keys. It then stores separate conditional branches and replaces each old task reference with a \`$task_ref\` parameter slot.

Across all three seeds the extracted procedures were identical in structure:

| Family | Inferred branch key | Learned branches | Ignored changing context |
|---|---|---|---|
| Order flow | \`audit_required\` | \`false\` and \`true\` | \`batch_size\` |
| Recovery | \`error_class\` | \`none\` and \`stale_index\` | \`record_count\`, \`recoverable\` |

Each profile stored two branches per family. The same procedure applied to new task references and changed irrelevant field values. The held-out \`missing_source\` recovery condition was absent from training, so B4 rejected it rather than inventing a third branch.

## Branch, applicability, abstention, and negative-transfer metrics

| Metric | B3 — unguarded | B4 — selective |
|---|---:|---:|
| Procedure branch accuracy | 40/120 (33.3%) | 100/100 attempted (100%) |
| Applicability precision | 100/120 (83.3%) | 100/100 (100%) |
| Applicability recall | 100/100 (100%) | 100/100 (100%) |
| Out-of-scope tasks abstained | 0/20 | 20/20 |
| Abstention precision/recall | n/a / 0% recall | 100% / 100% |
| Paired negative-transfer cases | 60 | 0 |
| Action-budget violations | 0 | 0 |

B3 always applied the default branch from the latest training episode. It therefore sometimes used the audit-required order sequence on standard orders and the stale-index recovery sequence on already-consistent or missing-source cases. Its 40 successes did not offset 60 regressions against B0.

B4 selected a matching branch on the 100 tasks whose conditions were represented in training. It abstained from using the procedure on the 20 unseen \`missing_source\` tasks and then tried the fixed generic fallback. Those 20 fallback outcomes did not improve over B0, but they also did not create a regression.

B1 and B2 each had 60 paired regressions because their raw episodes retained task-specific references and did not parameterize those references for new tasks.

## Interpretation boundaries

This result is a clear improvement over v0.3 inside the declared simulator, but important limits remain:

- The training examples are successful demonstrations supplied by a deterministic simulator oracle.
- The extractor is a deterministic heuristic over a fixed schema, not an LLM or an autonomous researcher.
- Task families, available observations, action vocabulary, and success rules are hand-designed.
- Applicability labels come from the simulator's hidden task metadata. The 100% result is measured against those declared labels, not against an independent real-world judgment.
- The branch-selection metric is operationalized by whether the selected procedure completes the simulator's required sequence.
- The three seeds rotate task structures and identifiers; they are not three independently collected real-world datasets.
- B1 is an intentionally weak recent-episode replay control, and B2 is raw FTS retrieval without reference binding. Their poor score shows that those specific replay policies do not adapt old task references in this executor; it does not show that episodic memory is universally ineffective.
- A successful run is not statistical proof of generalized learning, broad autonomy, or real-world safety.
- GitHub-hosted Windows measurements do not characterize the H81M-CT / i3-4170 PC, its 8 GB RAM limit, or its CPU performance.

## Decision and next work

The v0.4 result justifies continuing with conditional procedural memory as a research direction. The next experiment should make the procedure representation harder to overfit: multi-stage and nested conditions, missing or partially observed fields, categorical and numeric parameters, more than two branches, contradictory and stale procedure versions, and training examples containing failures as well as successes. Applicability should be tested on combinations and structures not represented by a simple field-equality rule. Procedure updates must remain versioned, evidence-backed, auditable, and reversible.

Do not integrate a model or real-world tools yet. First test whether the extractor can infer useful conditions from less regular examples and safely revise a procedure after an observed failure. Measure the actual reference-PC resource envelope separately before choosing an inference runtime.
