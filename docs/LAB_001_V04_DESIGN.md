# PRIMUS-LAB-001 v0.4 — design brief

**Status:** Original design brief; a first implementation slice now exists on `feature/lab001-v04-typed-graph`. This document remains the target specification, not a claim that every goal below is complete.  
**Implementation branch:** `feature/lab001-v04-typed-graph`  
**Baseline:** `prototype/desktop-core`, LAB-001 v0.3  
**Date:** 2026-12-18

### Implementation checkpoint (2026-12-18)

Implemented: one synthetic `order_flow` family with typed DAG nodes, independent branches, an observable conditional audit branch, multi-slot parameter abstraction, deterministic conservative decision-tree applicability, candidate/validation/promotion/holdout stages, contradiction/refutation/revision, and persistence through the Rust/SQLite CLI with JSONL round-trip checks. The simulator now has two structurally distinct families: `order_flow` and `incident_flow`. Both passed the full Rust/SQLite lifecycle over seeds 4201, 20261217, and 8675309 (six independent family/seed runs) in [Windows CI run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005), including candidate review, contradiction/refutation, revision, JSONL round-trip, restart retrieval, and integrity checks. The new C0–C4 classifier-control protocol passed six 200-task blind holdouts in [run 50281299148](https://github.com/Frankmg2704/PRIMUS/actions/runs/50281299148), with C4 at 100% precision/recall and zero false positives in every synthetic run; C3 exact lookup abstained on all holdouts. C0–C4 are separate from and do not redefine the original v0.3 B0–B4 baselines.

Still incomplete: direct persistent adversarial-evidence tests, richer graph state transitions/preconditions/postconditions, explicit learned-rule/support-count reporting, and real-domain transfer evaluation. The current simulator defines its own ground truth and does not establish general autonomous learning.

## 1. Why v0.4 is needed

LAB-001 v0.3 is a valid first controlled experiment, but its learning mechanism is still heavily specified by the experiment author:

- It has two hand-authored task families and a small set of scenarios.
- Each task is represented by one required linear action sequence. It does not model a genuine dependency graph with independent branches.
- Procedure abstraction replaces only the task reference with the single `$task_ref` slot.
- Procedure applicability is derived from exact context equality and family-specific negative conditions.
- Successful simulator-oracle demonstrations are converted directly into supported procedures. There is no separate proposal, validation, promotion, and revision lifecycle.
- The pilot does not exercise stale procedure versions or contradictory procedure evidence.

Consequently, v0.3 demonstrates a narrow result about the benefit of explicit scope checks in its own synthetic recovery family. It does **not** demonstrate autonomous procedure discovery or general learning. v0.4 must address these limitations before any broader claim is considered.

## 2. Goals

1. Test reusable experience across tasks with different identifiers, values, parameter types, and dependency structures.
2. Represent tasks as typed state-transition graphs rather than only fixed linear sequences.
3. Derive parameterized procedure candidates from multiple successful episodes through a reusable algorithm, not family-specific string replacement.
4. Learn conservative applicability conditions from positive and negative training examples. Avoid a policy whose only test is exact equality against a hand-written context dictionary.
5. Require a distinct validation stage before a candidate procedure becomes eligible for answer retrieval.
6. Preserve and correctly handle stale, contradicted, rejected, revised, and superseded procedure versions.
7. Keep the existing five baseline comparisons, paired task identities, deterministic seeds, isolated memory profiles, and restart checks.
8. Remain model-free, local, deterministic, bounded, and unable to perform real-world actions.

## 3. Non-goals and safety boundary

- Do not add Qwen, llama.cpp, embeddings, network access, shell tools, host-file access, account access, or real-world action execution to this lab.
- Do not change the Rust production memory schema unless a concrete requirement cannot be represented by the existing claim/evidence/lifecycle model and an ADR justifies the migration.
- Do not use held-out tasks to create, select, tune, repair, or promote a procedure.
- Do not call successful storage or retrieval "learning" without a paired held-out capability result.
- Do not infer source truth from a model-generated statement or from repeated copies of one source family.
- Do not relax action budgets or hide negative transfer to obtain a higher aggregate score.

All simulated operations must remain a closed typed vocabulary over in-memory simulator state. Invalid actions must fail before state mutation.

## 4. Proposed task representation

### 4.1 Task graph

Represent each task as a deterministic directed graph containing:

- typed entities and task parameters;
- observable state and version markers;
- typed action nodes;
- prerequisite edges between action nodes;
- explicit preconditions and postconditions;
- branch predicates and terminal success/failure conditions;
- a per-task action and compute budget.

The executor must validate dependencies, parameter types, state transitions, and postconditions. It must support at least two valid execution orders where branches are independent, while rejecting an action whose prerequisite is not satisfied. A required branch must be derived from the current task state, not from the task ID or a hidden scenario label.

### 4.2 Parameterization

Use multiple independently generated typed values in one task (for example, an order reference, a manifest reference, and a resource key). Repeated successful episodes may contain different concrete values for the same semantic parameter.

The abstraction step must identify stable parameter roles from the typed task/action records and replace concrete values with typed slots. It must reject inconsistent bindings rather than guessing. Holdout generation must use unseen values and identifiers. Tests must prove that all parameter slots are rebound to the new task and that no training identifier leaks into a generated procedure.

The procedure format should record slot name, type, and binding source. Do not special-case only `task_ref`.

## 5. Candidate procedure learning and promotion

Separate these stages:

1. **Observe:** persist successful and failed episodes with task schema version, context, actions, outcome, and provenance.
2. **Propose:** derive a versioned candidate procedure from training episodes. It begins as a candidate and is not available through evidence-gated answer retrieval.
3. **Validate:** run the candidate against a separate predeclared validation split that is not used to fit its parameters or scope conditions. Record every attempt, failure, abstention, and budget result as evidence.
4. **Promote or reject:** promote only when predeclared validation thresholds are met. Otherwise retain the candidate as rejected/quarantined or propose a new version with an explicit parent link.
5. **Evaluate:** freeze the promoted procedure before opening the blind holdout split. Holdout results are measurement only; they cannot trigger in-run updates.

The proposal/validation implementation must use the existing evidence trust and support lifecycle. A procedure that has not passed validation must remain untrusted/candidate and must not appear in `answer-search`.

The exact threshold and validation-split policy remain open design items. They must be decided and recorded before any v0.4 full run, not selected after inspecting holdout results.

## 6. Applicability learning

Applicability must be tested on structural and value variations that are not simply exact dictionary matches.

The v0.4 implementation should compare at least two generic, inspectable approaches before choosing one:

- typed feature constraints inferred from positive and negative examples;
- a small deterministic rule learner (for example, a shallow decision tree with explicit minimum-support and abstention rules).

Any chosen approach must expose its learned predicates, support counts, and counterexamples in the report. It must abstain when examples are insufficient, contradictory, out of distribution, or inconsistent with the task schema.

A family-specific simulator may define the task semantics, but the generic parameter-binding and applicability engine must not contain one-off branches for each scenario. Tests must include new category values, numeric ranges, missing attributes, conflicting examples, and unseen combinations.

## 7. Stale and contradictory procedure versions

Add cases that exercise the full knowledge lifecycle:

- A procedure learned against schema/state version N is presented with an incompatible version N+1 task and must abstain.
- A previously supported procedure receives curated contradictory task-outcome evidence. Automatic retrieval must stop returning it while it is contested or quarantined.
- A corrected procedure is stored as a new version and explicitly supersedes the prior version after validation.
- The old procedure, its evidence, failures, and audit history remain inspectable after restart and JSONL round-trip.
- A rejected or stale procedure must not be silently reactivated by a later import or search.

These cases must be verified against the real Rust CLI and SQLite memory store, not only Python dictionaries.

## 8. Comparison protocol

Retain B0–B4 as comparable reference policies:

- B0: no-memory safe baseline.
- B1: bounded recent episode context.
- B2: raw episodic retrieval.
- B3: unguarded procedure use.
- B4: conservative applicability-gated procedure use.

Preserve the original v0.3 B0–B4 definitions unchanged. Additional classifier-only controls in v0.4 use a separate C0–C4 namespace and do not replace the v0.3 baselines. A validation-gated proposal condition may be added only if training, validation, and blind holdout remain strictly separated.

Every baseline must receive the same task instances, executor, action budget, and declared compute limits. Each memory condition uses an isolated database and must pass export/import/restart checks before holdout evaluation.

Use predeclared seeds and publish results by family **and** structural variant. Report paired gains and regressions against B0 and B1; never rely only on an aggregate success rate.

## 9. Required metrics

In addition to the v0.3 metrics, report:

- parameter-slot extraction and binding accuracy;
- dependency-edge and branch-condition correctness;
- procedure candidate count, validation attempts, promotion rate, and false-promotion rate;
- applicability precision/recall by structural variant;
- abstention precision/recall for stale, contradictory, incomplete, and out-of-distribution tasks;
- stale-version rejection and contradiction response correctness;
- procedure revision/supersession correctness;
- paired negative transfer and per-family success;
- action, compute, time, memory, and storage budget compliance;
- persistence of procedure/evidence/audit state after process restart and JSONL round-trip.

A metric with no suitable ground-truth label must be marked unavailable, not estimated from the expected outcome.

## 10. Test matrix and acceptance gates

The v0.4 test suite must cover:

1. deterministic task generation from a manifest and fixed seed;
2. independent branch execution in multiple valid orders;
3. rejection of missing dependencies and malformed typed actions without partial mutation;
4. multi-slot parameter extraction and rebinding to unseen values;
5. rejection of inconsistent or ambiguous training examples;
6. applicability on unseen combinations, missing fields, numeric boundaries, and contradictory examples;
7. candidate abstention before validation and promotion only after the declared validation gate;
8. stale-version and contradictory-evidence rejection;
9. revision and supersession with preserved history;
10. no holdout access during proposal, validation, or promotion;
11. equal budgets and paired task identity across baselines;
12. real CLI persistence/restart/JSONL round-trip for all relevant states.

No v0.4 result should be described as autonomous learning unless the learning/proposal algorithm is independent of task-family-specific scenario labels, the blind holdout demonstrates repeatable positive transfer over both B0 and B1, negative transfer is disclosed and controlled, and all lifecycle and budget tests pass.

## 11. Implementation sequence

- **Design review:** settle task schema, split protocol, candidate lifecycle, applicability learner, and thresholds in a versioned ADR.
- **Simulator-only slice:** implement graph tasks, typed multi-slot parameters, and executor tests without touching Rust.
- **Memory integration:** store proposals and validation evidence through the existing CLI; add stale/contradiction/supersession cases.
- **Pilot:** run smoke tests first, then predeclared multi-seed validation and blind holdout.
- **Review:** publish per-family/per-variant results, negative cases, limitations, artifact hashes, and exact tested commit.

Keep reference-PC hardware validation as a parallel, separate gate. LAB-001 CI timing is not evidence of performance on the H81M-CT / i3-4170. Do not integrate the local language model until the core's resource use and the broader model-free learning evidence are reviewed.

## 12. Open decisions before implementation

- Which task domain can express multiple independent branches and state-version changes without creating a toy world tailored to one procedure?
- Which generic applicability learner performs best under limited positive/negative examples while preserving conservative abstention?
- What validation-set size and promotion thresholds provide enough evidence without leaking holdout information?
- Should a procedure version be modeled as a new knowledge record with `supersedes`, or as a new record linked through an explicit procedure-version relation? Prefer the existing schema unless tests prove it insufficient.
- What is the smallest meaningful validation-gated baseline that can be compared fairly with B0–B4?

No open decision in this section is considered approved by the existence of this design brief.
