# ADR-0009: Deterministic model-free procedure-transfer evaluation

- **Status:** Accepted and implemented for the declared simulator; v0.3 and v0.4 three-seed pilots are complete. v0.4 demonstrates conditional-branch transfer in both declared families; general learning remains unproven.
- **Date:** 2026-12-17
- **Related:** `docs/EVALUATION_PLAN.md`, `docs/LEARNING_AND_CURIOSITY.md`, ADR-0006.

## Context

PRIMUS must not call persistence or retrieval alone "learning". The first model-free experiment must test whether experience can produce a reusable procedure that improves a later, structurally changed task. It must also expose harmful transfer and abstention. No live host, shell, network, account, or real-world action is allowed in this lab.

## Decision

Create **PRIMUS-LAB-001**, a deterministic typed workflow simulator and evaluation adapter. The adapter is research tooling, not a mandatory PRIMUS runtime dependency. A Python runner may orchestrate tasks and CLI calls, while canonical memory and retrieval remain in the Rust/SQLite core.

### Sandbox families

1. **Order-sensitive workflow:** typed operations with prerequisite edges, validation, reservation/commit, and final verification. Task instances vary IDs, values, optional stages, and one held-out structural dependency.
2. **Validation/recovery workflow:** inspect manifest, detect a typed failure, choose an allowed correction, rebuild/verify a derived artifact, and stop on non-recoverable or out-of-scope conditions.

Every action has a typed input, explicit preconditions, state transition, and postcondition. The environment is deterministic for a declared seed. Invalid operations return typed errors and do not mutate state. No operation maps to a real file, process, network request, shell command, or user account.

### Procedure representation

A procedure is versioned structured data, not an unconstrained paragraph. It includes:
- stable procedure ID and version;
- task family and activation conditions;
- explicit preconditions and required observations;
- ordered typed actions and expected postconditions;
- scope constraints and negative applicability conditions;
- provenance episode IDs and evidence links;
- validation-trial IDs, outcomes, and known failure modes.

The initial executor recognizes only the fixed action vocabulary. It never executes arbitrary text from memory. Unknown actions, failed preconditions, stale environment markers, and missing evidence lead to abstention or a safe diagnostic, not improvisation.

### Compared conditions

All conditions use identical task instances, executor, action budget, and resource limits:

- **B0 — no memory:** solve from the current task only.
- **B1 — bounded recent context:** use the latest family episode from a four-episode interleaved window (two per family), without variant filtering.
- **B2 — raw episode retrieval:** use the FTS5-retrieved raw episode for the requested family, without exact variant filtering. The episode's task-specific reference remains bound to the original task and should fail the new task's scope validation.
- **B3 — abstract procedure:** retrieve the family procedure and apply it without checking its variant/applicability conditions.
- **B4 — selective procedure:** check the family procedure's activation and scope conditions; if they do not match, abstain from that procedure and use the declared generic fallback.

Use isolated database files per condition. Restart each condition between training and evaluation to prove persistence is real and to prevent in-process state leakage. The held-out task set is never used to tune retrieval or applicability rules.

### Pilot protocol

- Begin with a small smoke set to validate simulator transitions and result accounting.
- The development pilot specified in `docs/EVALUATION_PLAN.md` uses 40 training and 40 held-out tasks overall (20 per family), repeated over predeclared seeds `4201`, `20261217`, and `8675309`. The pilot completed in Windows CI run `50114382726`.
- Surface values and identifiers must differ between train and holdout. Holdout also changes at least one dependency or validation requirement.
- Persist the exact manifest, task seeds, condition, software commit, memory snapshot/export digest, and resource limits for every run.
- Keep raw task outcomes, failed actions, abstentions, retrieval decisions, and procedure versions. Do not exclude failures without documenting the reason.

### Metrics

Report, per family and overall: task success, paired held-out success delta, action count, invalid-action count, negative-transfer rate, applicability precision, abstention precision/recall, retrieval precision/recall, evidence coverage, update correctness, restart persistence, database growth, elapsed time, peak memory when measurable, and budget compliance.

A procedure may improve efficiency without changing success; report those outcomes separately. Do not hide a regression in one family behind an aggregate average.

### Acceptance gate

Do not claim procedure learning until:
1. at least one predeclared held-out family shows a repeatable paired benefit over B0 and B1;
2. no undisclosed regression or unsafe negative transfer is present in the other family;
3. applicability and abstention correctly reject out-of-scope/stale cases;
4. procedure provenance and failures remain inspectable after restart;
5. every run is reproducible from a clean checkout and manifest;
6. time, action, memory, and storage budgets are respected.

This is evidence of transfer in the declared simulator only, not proof of general intelligence or broad autonomous learning.


## Implementation and smoke validation

The deterministic typed simulator is implemented in `experiments/primus-lab001/runner.py`, with unit tests in `test_runner.py`. Windows CI run `50110705731` passed Rust formatting/tests/Clippy/release, the CLI validation, 15 Python simulator tests, the PRIMUS-backed five-condition v0.3 pilot, and artifact uploads. The seed-4201 smoke pilot scored B0 6/12, B1 0/12, B2 0/12, B3 6/12, and B4 8/12; B4 showed zero negative transfer and 100% applicability/abstention precision and recall on this 12-task split. This is a harness validation result only, not a general learning claim. See `docs/LAB_001_RUNBOOK.md` for exact conditions and interpretation boundaries.

## Implementation status

The implementation is in experiments/primus-lab001/ with a runbook at [docs/LAB_001_RUNBOOK.md](../LAB_001_RUNBOOK.md). It includes two deterministic task families, typed action validation, five policy baselines, training-only procedure abstraction, applicability/negative-scope checks, paired negative-transfer calculation, and action-budget enforcement.

Each baseline uses an isolated PRIMUS database. Before evaluation, all profiles are exported to JSONL and imported into fresh database files. The runner executes doctor, verifies SQLite/FTS5 integrity, and checks that stored episodes and supported procedures can be retrieved after restart.

Windows CI run 50110705731 passed 30 Rust tests, 15 LAB-001 tests, Clippy, release build, CLI validation, and the 4-training/6-held-out-per-family v0.3 smoke. Its 12 held-out tasks produced B0 6/12, B1 0/12, B2 0/12, B3 6/12, and B4 8/12. B3 exposed two paired negative-transfer cases; B4 had none, improved two recovery cases over B0, and achieved 100% applicability/abstention precision and recall in that small test.

This is a simulator-only smoke result, not statistical proof or evidence of general autonomous learning. The v0.3 generator rotates held-out scenario assignment by seed modulo 3. The full protocol completed across all three predeclared seeds. Aggregate results and interpretation are recorded in [LAB-001 multi-seed results](../LAB_001_MULTI_SEED_RESULTS.md).
## Three-seed result (simulator-scoped)\n\nAcross 120 held-out task instances, B0 succeeded on 60 (50.0%), B3 on 60 (50.0%), and B4 on 80 (66.7%). B4 added 20 successes, all in validation/recovery (20/60 to 40/60); order-flow success was unchanged at 40/60. B4 had no paired regressions across the three seeds, with 100% applicability/abstention precision and recall against the simulator's own scope labels. B3 produced 20 negative-transfer cases, offset by 20 gains. B1 and B2 each had 60 regressions versus B0 because raw episodic references were not parameterized. See [the complete report](../LAB_001_MULTI_SEED_RESULTS.md).\n\nThis does not establish statistical significance, general procedure discovery, or broad intelligence: the action vocabulary, simulator, procedure abstraction and applicability rules are deterministic and hand-specified.\n\n## v0.4 decision and validation

v0.4 extends the procedure extractor from one sequence per family to conditional branches. It groups successful training episodes by context, greedily selects low-cardinality context fields that resolve conflicts between required action sequences, and stores a separate typed action skeleton for each observed branch. Task-specific references are abstracted into the `$task_ref` parameter slot. Fields that vary without explaining sequence differences are excluded from the branch key.

In all three seeds, the extractor selected `audit_required` for order flow and `error_class` for recovery. It ignored `batch_size`, `record_count`, and `recoverable`. Each procedure retained two supported branches. The unseen `missing_source` recovery state had no matching branch and was rejected by B4.

Windows CI run [50118999695](https://github.com/Frankmg2704/PRIMUS/actions/runs/50118999695), commit `d36cdad56a3085d1ae2d665739d330de51207bcd3197bebf4efda8aa7f9d340b`, passed 30 Rust tests, 15 LAB-001 tests, formatting, Clippy, release build, CLI validation, smoke, and the full three-seed v0.4 pilot. Across 120 held-out task instances, B0 achieved 60/120 (50.0%) and B4 achieved 100/120 (83.3%). B4 added 20 order-flow and 20 recovery successes, with zero paired regressions. It correctly selected all 100 applicable branches and abstained on all 20 unseen recovery cases. B3, which always applied the latest/default branch, achieved 40/120 and caused 60 paired regressions. B1 and B2 each caused 60 paired regressions due to raw task-specific replay.

See [LAB-001 v0.4 multi-seed results](../LAB_001_V04_MULTI_SEED_RESULTS.md) for per-seed data, limitations, and interpretation.

The extractor is still a deterministic greedy heuristic over a hand-designed context schema. Demonstrations come from a simulator oracle; no LLM or autonomous procedure discovery is involved. The evidence supports conditional transfer only within the current simulator.

## Consequences

- The first learning claims will be falsifiable and scoped.
- The lab can compare memory policies without an LLM and without spending model RAM on the reference PC.
- Structured procedures can be refined before any future LLM is allowed to propose or execute them.
- The simulator and adapter remain isolated from production action surfaces.
