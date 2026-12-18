# ADR-0012: Durable curiosity sessions, jobs, and recovery

**Status:** Implemented and Windows CI-validated on `feature/curiosity-persistence`; integration into `integration/next` is pending  
**Date:** 2026-12-18  
**Depends on:** ADR-0011 bounded scheduler, ADR-0007 SQLite backup/recovery, ADR-0008 portable JSONL

## Context

ADR-0011 supplies a deterministic in-memory scheduler. A process restart currently loses its queue, session budgets, cooldowns, active lease, and cancellation state. Persistent curiosity must survive restarts without replaying work blindly, duplicating jobs, or silently promoting unreviewed results.

The canonical store is the existing local SQLite database. A second database would complicate backup, restore, JSONL portability, and consistency with evidence/knowledge records.

## Decision

Add SQLite schema v3 in the same database. Keep job scheduling and execution separate: SQLite stores durable state and audit; the Rust scheduler remains the policy engine; a future worker performs bounded read-only research only after a separate capability/permission gate.

### Tables

1. `curiosity_sessions`
   - session ID, lifecycle state (`active`, `paused`, `completed`, `cancelled`);
   - creation/update timestamps;
   - maximum and consumed compute units, wall-time milliseconds, model calls, and evidence items;
   - maximum queue size, maximum jobs per session, dispatched count, maximum investigation depth;
   - serialized scoring policy/version so session ranking is reproducible;
   - optimistic version for compare-and-swap updates.

2. `curiosity_jobs`
   - job ID, session ID, optional parent/interrupted job ID, stable idempotency key, deduplication key;
   - bounded question, origin, normalized candidate payload, and scheduler score;
   - state (`queued`, `running`, `completed`, `cancelled`, `failed`, `expired`, `rejected`, `interrupted`);
   - estimated and actual resource costs;
   - creation/update/deadline timestamps;
   - lease token, lease expiry, cancellation-request flag; retry lineage is represented by `parent_job_id`, so attempt history is derived from the linked job chain;
   - result metadata and bounded error code.

3. `curiosity_cooldowns`
   - deduplication key, expiry, reason, and last job ID.
   - Upserted transactionally when a job reaches a terminal state or is cancelled.

4. `curiosity_job_events` and `curiosity_session_events`
   - append-only audit records with actor, event type, timestamp, and bounded JSON details.
   - State changes and budget changes must have corresponding events in the same transaction.

### Idempotency and deduplication

- `idempotency_key` is unique within a session and prevents duplicate insertion on retry.
- Only one queued/running job may own a deduplication key; enforce this with a partial unique index.
- Cooldown is checked in the same transaction as enqueue.
- Repeated submission of an existing idempotency key returns the existing job, not a new row.

### Atomic dispatch and budgets

Dispatch runs in one immediate SQLite write transaction, serializing competing workers before they inspect queue state:
1. Verify the session is active and not paused.
2. Verify the job is queued, unexpired, within depth, and not cancelled.
3. Verify every resource dimension has remaining budget.
4. Reserve estimated cost in the session row.
5. Change job to running, create a random lease token and lease expiry.
6. Append a `job_leased` event and commit.

Completion verifies the lease token and current state, reconciles estimated cost with actual usage, records the result and outcome, applies cooldown, clears the lease, and appends an event atomically. Resource overruns exhaust the affected session budget; they are never hidden.

### Cancellation and crash recovery

- Cancelling a queued job moves it directly to cancelled and applies cooldown.
- Cancelling a running job persists `cancel_requested=1`; the worker must poll at bounded checkpoints and stop cooperatively.
- A worker can complete only with the current lease token. A stale worker cannot overwrite a newer state.
- On startup, expired running leases become `interrupted` (or `expired` if the deadline passed). They are **not automatically requeued or rerun**.
- Retry is an explicit host/user action that creates a **new child job** linked to the interrupted job, with a new idempotency key. It must revalidate remaining budget, deadline, cooldown, and worker retry safety. The interrupted job and its original budget reservation remain immutable/auditable; a retry is a new cost.
- If a process dies while running, reserved cost is retained conservatively until recovery reconciles known usage. No silent budget refund.

### Knowledge and evidence boundary

A completed job is not trusted knowledge. Result metadata may reference evidence IDs, but raw external content is stored through the existing evidence pipeline and begins untrusted. Curiosity jobs cannot update claim support, promote procedures, or alter model weights. A separate reflection/review stage must propose any knowledge change, which follows the existing evidence review lifecycle.

### Backup and JSONL compatibility

- SQLite online backup naturally includes schema v3 tables and remains the canonical recovery mechanism.
- Extend portable JSONL to format v2/schema v3 with records for sessions, jobs, cooldowns, and job/session events.
- Continue accepting existing format v1/schema v2 files. Import them into a new schema-v3 staging database, migrate the schema, and default curiosity record counts to zero.
- Export always emits format v2/schema v3. Validate foreign keys, unique idempotency/dedupe constraints, state enums, timestamps, budgets, event references, counts, and digest before atomically publishing the imported database.
- Preserve original v1/v2 JSONL round-trip tests and add v1-to-v3 compatibility tests.

### Privacy and resource boundary

The database is local-only and currently does not provide SQLCipher encryption. Curiosity payloads must not contain credentials, secrets, or unnecessary raw private content. Store bounded question text and metadata; store evidence through the existing provenance model. No background polling, network access, model invocation, or worker execution is enabled by this ADR.

## Required tests

- Fresh schema v3 creation and v1/v2-to-v3 migrations, including rollback on injected failure.
- Idempotent enqueue, duplicate key rejection, cooldown expiry, and concurrent enqueue races.
- Atomic budget reservation, per-dimension exhaustion, overrun reconciliation, and no double-spend.
- Legal/illegal state transitions, lease-token ownership, stale completion rejection, cancellation request persistence, and cancellation after restart.
- Crash recovery of running jobs to interrupted/expired without automatic replay.
- Explicit child-job retry, parent linkage, idempotency, and budget accounting.
- Append-only event history and audit completeness for every state transition.
- SQLite backup/restore and JSONL v2 export/import, plus backward import of v1/schema-v2 JSONL.
- 500-line source-file limit, formatting, unit tests, Clippy, and Windows release build.

## Validation record

Windows CI run [50301645728](https://github.com/Frankmg2704/PRIMUS/actions/runs/50301645728) passed:
- 500-line source-file gate and `cargo fmt --all -- --check`;
- 55 Rust library tests and 5 additional target tests, with no failures;
- Clippy with warnings denied;
- Windows release CLI build.

The test suite covers concurrent enqueue deduplication, idempotency, cooldowns, atomic single-worker leases, budget overruns, deadline boundaries, session/job cancellation, stale lease rejection, crash recovery, explicit child retries, append-only event triggers, SQLite backup/restore, JSONL v2 round-trip, legacy v1/schema-v2 import, and rollback of a failed schema-v3 migration.

The branch is independently validated but has not yet been merged into `integration/next`. The autonomous research worker, question generation, external capabilities, and reflection remain separate future work.
## Non-goals

This ADR does not implement question generation, internet research, model calls, shell/browser tools, autonomous external actions, or automatic knowledge promotion. Those require separate worker and permission design.
