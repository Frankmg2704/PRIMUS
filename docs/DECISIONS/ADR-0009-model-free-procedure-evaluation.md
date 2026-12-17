# ADR-0009: Deterministic model-free procedure-transfer evaluation

- **Status:** Implemented as a deterministic CI smoke harness with an opt-in three-seed Windows development pilot; substantive transfer conclusions remain pending.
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
- Then run the development pilot specified in `docs/EVALUATION_PLAN.md`: 40 training and 40 held-out tasks overall (20 per family), repeated over predeclared seeds `4201`, `20261217`, and `8675309`.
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

This is a simulator-only smoke result, not statistical proof or evidence of general autonomous learning. The v0.3 generator rotates held-out scenario assignment by seed modulo 3. The full protocol remains 20 training and 20 held-out tasks per family across the three predeclared seeds `4201`, `20261217`, and `8675309`.
## Consequences

- The first learning claims will be falsifiable and scoped.
- The lab can compare memory policies without an LLM and without spending model RAM on the reference PC.
- Structured procedures can be refined before any future LLM is allowed to propose or execute them.
- The simulator and adapter remain isolated from production action surfaces.
