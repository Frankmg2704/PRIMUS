# PRIMUS-LAB-001 runbook

**Status:** LAB-001 v0.4 conditional-procedure simulator and three-seed Windows development pilot completed in run 50118999695. Results show conditional transfer in this simulator only, not proof of general intelligence.

## Purpose and safety boundary

PRIMUS-LAB-001 compares five model-free memory policies on two deterministic task families. The simulated agent can only submit typed operations to an in-memory state machine. It has no access to host files, shell commands, processes, network, accounts, or real-world actions.

Python 3.12 is optional experiment orchestration, not a PRIMUS runtime dependency. Durable memory uses the real Rust/SQLite CLI. Before holdout evaluation, each isolated profile is exported to JSONL, imported into a fresh database, checked with doctor, and queried from the restored profile.

## Run it

Build the Windows release CLI and use a new, empty output directory:

    cargo build --release --locked
    python experiments/primus-lab001/runner.py --exe target/release/primus.exe --output .\lab001-results --train-per-family 20 --holdout-per-family 20 --seed 4201

The full development pilot contains 20 training and 20 held-out tasks per family (40 in each split). Repeat it with multiple predeclared seeds before making a substantive transfer claim. The repository's manual Windows workflow can run three predeclared seeds (`4201`, `20261217`, and `8675309`) by dispatching `Rust CI` with `run_full_lab001=true`; the result is uploaded as `primus-lab001-full-multiseed`. CI runs a smaller smoke configuration of 4 training and 6 held-out tasks per family.

For a local three-seed run, use a separate output folder for each seed:

```powershell
$seeds = @(4201, 20261217, 8675309)
foreach ($seed in $seeds) {
    $out = ".\lab001-results\seed-$seed"
    python .\experiments\primus-lab001\runner.py --exe .\target\release\primus.exe --output $out --train-per-family 20 --holdout-per-family 20 --seed $seed
    if ($LASTEXITCODE -ne 0) { throw "LAB-001 failed for seed $seed" }
}
```

The runner refuses to overwrite a non-empty output directory. In v0.3, held-out scenario assignment rotates with seed modulo 3; this varies which task indices receive harder structures, not merely their generated task references.

## Task families

- **Order flow:** typed inspection, validation, reservation, commit, and verification. A held-out variant requires an additional audit operation.
- **Recovery:** stale-index repair, an already-consistent state that should not be unnecessarily repaired, and a missing-source case requiring escalation.

Every task has a unique task reference. Procedures abstract that reference into a parameter slot. The executor validates operation order, target reference, required steps, and a shared eight-action budget. Invalid operations stop execution before later transitions.

## Compared policies

| Baseline | Policy |
|---|---|
| B0 | No memory; fixed generic baseline plan per family. |
| B1 | Bounded recent-context episodes held in process memory; no procedure abstraction. |
| B2 | Raw episodes retrieved from PRIMUS FTS5; task-specific action references remain unchanged. |
| B3 | Abstract typed procedure retrieved through evidence-gated answer-search, without checking applicability. |
| B4 | Abstract procedure with activation and negative-applicability checks. Out-of-scope procedures are rejected and the fixed safe baseline is used. |

B2–B4 have isolated PRIMUS databases. B2 stores raw episodes. B3 and B4 additionally derive typed procedures from consistent successful training episodes, replace task references with a parameter slot, and link each procedure to curated simulator-outcome evidence. Holdout tasks are never used to create or revise memory.

## Persistence and output

Before evaluation, every condition's profile is exported and imported into a new database. The runner checks SQLite and FTS5 integrity and verifies episode/procedure retrieval after restart.

The output directory contains:

- manifest.json: seed, task counts and IDs, executable SHA-256, commit, per-profile export sizes and digests, and restart verification.
- results.jsonl: one result per baseline/task pair, including decision, failure, success, and negative transfer.
- summary.json and summary.md: overall and per-family comparisons, paired deltas, applicability, abstention, budget, and latency metrics.
- failures.md: failed, abstained, and negative-transfer attempts.
- resource.csv: profile export sizes and policy latency.
- profiles/B0.jsonl through profiles/B4.jsonl: portable snapshots used for the restored profiles.

## First validated smoke result

Windows CI run 50110705731, commit 1c7f064f89b67a1cbaa98d055327486ee074b6205fb9e6adae4b1df5bb962304, passed 30 Rust tests, 15 simulator tests, Clippy, release build, Windows CLI validation, and the LAB-001 v0.3 smoke pilot.

The smoke used 4 training and 6 held-out tasks per family (8 training and 12 held-out total):

| Baseline | Held-out success | Negative transfer | Interpretation |
|---|---:|---:|---|
| B0 | 6/12 (50.0%) | 0 | Reference policy. |
| B1 | 0/12 (0.0%) | 6 | Raw recent episodes carried task-specific references. |
| B2 | 0/12 (0.0%) | 6 | Retrieved raw episodes retained their original task references. |
| B3 | 6/12 (50.0%) | 2 | The unguarded procedure caused two paired regressions. |
| B4 | 8/12 (66.7%) | 0 | Two more recovery tasks succeeded; no B0 success regressed. |

B4 reported 100% applicability precision/recall and 100% abstention precision/recall in this small declared set. It rejected all six out-of-scope procedure uses. No baseline exceeded the eight-action budget.

Interpretation: this smoke demonstrates that raw episode storage/retrieval alone did not adapt task-specific parameters in this fixed executor, and that procedure scope checks prevented the negative-transfer cases exposed by B3. It is not a claim that PRIMUS has learned a general skill; the simulator's training oracle supplies successful demonstrations, and the policy logic is deterministic.

## Three-seed development result

The full pilot completed in Windows CI run [50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726), commit `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`. Each of three seeds used 20 training and 20 held-out tasks per family.

- B0: 60/120 successes (50.0%).
- B1: 0/120; B2: 0/120.
- B3: 60/120 (50.0%) with 20 paired negative-transfer cases.
- B4: 80/120 (66.7%) with zero paired regressions.
- The 20-task B4 gain was entirely in recovery (40/60 vs 20/60); order-flow success was unchanged at 40/60.
- B4 achieved 100% applicability and abstention precision/recall against the simulator's declared labels, with zero action-budget violations.

The result supports only the narrow conclusion that explicit procedure scope checks helped the synthetic recovery task family. It does not establish autonomous procedure discovery: the simulator, oracle demonstrations, abstraction, and applicability conditions are hand-specified. See [the detailed report](LAB_001_MULTI_SEED_RESULTS.md) for per-seed and per-family values.

## v0.4 conditional-branch result

Windows CI run [50118999695](https://github.com/Frankmg2704/PRIMUS/actions/runs/50118999695) passed 30 Rust tests, 15 Python tests, Clippy, release, CLI validation, smoke, and the three-seed full pilot (20 training/20 held-out per family).

- B0: 60/120 successes (50.0%).
- B1 and B2: 0/120 each.
- B3: 40/120 (33.3%) with 60 paired negative-transfer cases.
- B4: 100/120 (83.3%) with zero paired regressions.
- B4's improvement was 20 order-flow and 20 recovery tasks. It selected the correct branch on all 100 supported tasks and abstained on all 20 unseen recovery conditions.
- Learned order-flow key: `audit_required`; ignored `batch_size`.
- Learned recovery key: `error_class`; ignored `record_count` and `recoverable`.

See [LAB_001_V04_MULTI_SEED_RESULTS.md](LAB_001_V04_MULTI_SEED_RESULTS.md) for exact per-seed results and limitations.

## Limitations and next evaluation

- One small smoke seed is not statistically conclusive.
- B1 and B2 are deliberately non-abstracting controls; they do not rewrite old task references.
- The executor and applicability policy are hand-specified. This test evaluates memory persistence, retrieval, abstraction, scope, and policy behavior—not autonomous procedure discovery.
- Broaden the task generator and repeat evaluation on structures not encoded as direct equality checks; keep per-family paired results and adversarial procedures.
- CI performance measurements come from GitHub-hosted Windows runners, not the H81M-CT / i3-4170 reference PC.
- Do not integrate Qwen, embeddings, curiosity scheduling, or real-world tools until the model-free results and target-PC resource envelope have been reviewed.