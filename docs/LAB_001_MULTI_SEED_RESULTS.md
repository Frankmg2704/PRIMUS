# PRIMUS-LAB-001 — three-seed development pilot

**Status:** Completed successfully in Windows GitHub Actions; results are scoped to this deterministic simulator and are not statistical proof of generalized learning.

## Reproduction record

- Workflow run: [50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726)
- Tested commit: `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`
- Lab version: `primus-lab001-v0.3`
- Seeds: `4201`, `20261217`, and `8675309`
- Per seed: 20 training tasks and 20 held-out tasks in each of two task families.
- Totals: 120 training tasks, 120 held-out tasks; every held-out task was evaluated by all five baselines (600 policy/task evaluations).
- Rust tests: 30 passed. LAB-001 Python tests: 15 passed. Rust formatting, Clippy, release build, and all three full pilot executions passed.
- Model calls: 0. Network calls: 0. Real-world actions: 0.
- All five memory profiles per seed were exported to JSONL, imported into new databases, checked with `doctor`, and queried after restart.

The downloaded CI artifact is `primus-lab001-full-multiseed`; each seed folder contains `manifest.json`, `results.jsonl`, `summary.json`, `summary.md`, `failures.md`, `resource.csv`, and the five profile exports. The workflow artifact is retained by GitHub for a limited period; the aggregate results below are the durable summary.

## Aggregate results

| Baseline | Overall success | Order flow | Recovery | Paired negative transfer vs B0 |
|---|---:|---:|---:|---:|
| B0 — no memory | 60/120 (50.0%) | 40/60 (66.7%) | 20/60 (33.3%) | 0 |
| B1 — recent raw context | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B2 — raw episode retrieval | 0/120 (0.0%) | 0/60 | 0/60 | 60 |
| B3 — unguarded abstract procedure | 60/120 (50.0%) | 40/60 (66.7%) | 20/60 (33.3%) | 20 |
| **B4 — selective abstract procedure** | **80/120 (66.7%)** | **40/60 (66.7%)** | **40/60 (66.7%)** | **0** |

B4 produced 20 more successes than B0, an aggregate increase of 16.7 percentage points. All 20 additional successes were in the recovery family: success rose from 20/60 (33.3%) to 40/60 (66.7%). Order-flow success was unchanged at 40/60 (66.7%).

Across the three seeds, B4 improved 7, 6, and 7 paired tasks respectively, with **zero paired regressions**. The recovery-family gain repeated in every seed. The same result did not appear in order flow, where B4 matched B0.

## Per-seed results

| Seed | B0 | B1 | B2 | B3 | B4 | B4 paired gain vs B0 |
|---|---:|---:|---:|---:|---:|---:|
| 4201 | 20/40 | 0/40 | 0/40 | 19/40 | 26/40 | +6 tasks |
| 20261217 | 21/40 | 0/40 | 0/40 | 21/40 | 28/40 | +7 tasks |
| 8675309 | 19/40 | 0/40 | 0/40 | 20/40 | 26/40 | +7 tasks |
| **Total** | **60/120** | **0/120** | **0/120** | **60/120** | **80/120** | **+20 tasks** |

The seed-dependent scenario offset rotates which held-out task indices contain the additional audit, already-consistent, and missing-source structures. It does not turn the simulator into a broad or independently collected benchmark.

## What the comparison shows

**Raw episodes were not enough.** B1 and B2 replayed task-specific action references from earlier tasks. Those references did not match new task IDs, so both policies failed all 120 held-out tasks. This demonstrates a limitation of unabstracted replay in this particular executor; it does not show that episodic memory is universally ineffective.

**An abstract procedure without scope checks was brittle.** B3 improved 20 recovery tasks where the stale-index procedure was appropriate, but it also caused 20 paired regressions on tasks where that same procedure should not have been used. Those gains and regressions cancelled, leaving B3 with the same aggregate success as B0.

**Scope checks prevented the measured regressions.** B4 applied procedures only to tasks matching the declared activation conditions. It used a fixed generic fallback when the procedure was out of scope. Across all 120 held-out tasks, the simulator reported 100% applicability precision/recall, 100% abstention precision/recall for out-of-scope procedure use, and zero action-budget violations. These are exact results against the simulator's own declared labels and policy—not independent evidence of general-purpose applicability understanding.

B4 abstained from procedure use on 60/120 held-out tasks. An abstention here means rejecting the stored procedure; B4 then used the fixed generic fallback. It does not mean that the whole task was necessarily abandoned.

## Important controls and limitations

- B1 is a bounded recent-context control held in process memory; its PRIMUS database snapshot is intentionally empty. B0 is also a no-memory empty-profile control.
- B2 stores/retrieves raw episodes through PRIMUS FTS5, but deliberately does not parameterize task-specific references.
- B3/B4 procedures are derived by deterministic, hand-specified abstraction from repeated successful training demonstrations supplied by a simulator oracle. The procedure extractor is not an autonomous discovery algorithm.
- B4's applicability and negative-condition checks are explicit deterministic rules, not an inferred concept learned by a model.
- The task world has two synthetic families and a narrow set of known/held-out structures. The three seeds vary task references and rotate scenario placement; they do not provide three independent real-world datasets.
- The three-seed sample is useful development evidence, but too small and too synthetic for a statistical claim about general learning or deployment safety.
- The Windows runner is GitHub-hosted. This run does not measure the H81M-CT / i3-4170 reference PC, its 8 GB RAM ceiling, or its CPU resource envelope.
- No Qwen model, embeddings, curiosity scheduler, autonomous reflection, or real-world tool execution was used.

## Decision and next work

The result supports continuing with a scoped, model-free procedure-memory path. It does **not** justify calling PRIMUS an autonomous learning AI or adding real-world actions.

Next evaluation should broaden the task generator beyond the current hand-coded variants; include more branching dependencies, parameter types, stale and contradictory procedures, harmful or incomplete demonstrations, and procedure revision after failure. Procedure applicability should be tested on structures not encoded as direct equality checks. The same evaluation must preserve paired baselines, JSONL restart validation, per-family reporting, and explicit negative-transfer accounting.

The user's physical reference PC remains untested. Hardware validation must be recorded separately from this cloud-runner experiment.
