# ADR-0011: Bounded curiosity scheduling

**Status:** First deterministic scheduler slice implemented; synthetic ranking comparison passed  
**Date:** 2026-12-18  
**Scope:** Candidate scoring, deduplication, cooldown, budget reservation, scheduling, and cancellation. Persistent job storage and autonomous research adapters are explicitly deferred.

## Context

PRIMUS must identify useful unknowns and learning opportunities without running an unbounded background agent. The reference PC has limited CPU/RAM capacity, and the core must remain useful without a model or network connection.

The curiosity policy in `docs/LEARNING_AND_CURIOSITY.md` proposes ranking questions by expected learning value minus compute, time, risk, and interruption cost. This ADR turns that policy into a deterministic, testable scheduler contract.

## Decision

Implement a model-independent scheduler that accepts already-proposed candidates. It does not generate questions, call an LLM, access the web, execute tools, or mutate durable knowledge.

A candidate contains:
- stable job ID and deduplication key;
- question and origin category;
- relevance, uncertainty, expected learning progress, success probability, risk, and interruption cost (all normalized to [0,1]);
- user priority (0–5), depth, creation time, deadline, and estimated resource cost.

The initial score is:

`score = uncertainty × relevance × expected_progress × success_probability
         − 0.15 × compute_ratio − 0.10 × time_ratio
         − 0.35 × risk − 0.15 × interruption_cost
         + 0.05 × user_priority`

Compute/time ratios are estimated job costs divided by the configured session maxima. The coefficients are provisional policy constants, not calibrated probabilities. They must be compared against FIFO, random, uncertainty-only, and user-priority baselines before being treated as an effective curiosity policy.

## Hard constraints

- No candidate runs unless its score exceeds the configured minimum.
- One active job at a time in the first implementation.
- Queue length, jobs per session, depth, deadline, and all resource dimensions are bounded.
- Budget is reserved before a job is handed to a worker.
- Actual usage is reconciled at completion; overruns exhaust the relevant budget rather than being hidden. A result completed after its deadline is explicitly flagged.
- Only a useful result that is within budget and completed before its deadline is eligible for consideration by a future knowledge-commit stage; the scheduler itself never commits knowledge.
- Duplicate keys are suppressed while queued/running and during cooldown after completion, failure, or cancellation.
- Cancellation is cooperative through a thread-safe token. The worker must check it at bounded checkpoints.
- Pausing prevents new dispatch; it does not interrupt an already running job.
- An expired candidate is discarded before dispatch.
- A cancelled or failed job is not immediately re-enqueued; cooldown prevents retry loops.
- The scheduler never performs the work itself. Any worker must separately enforce the lease's deadline and resource limits.

## Persistence boundary

This first slice is deterministic and in-memory. It does not create a second database or silently change the canonical memory schema. A later ADR must define a SQLite-backed `jobs`/checkpoint store, idempotency keys, crash recovery, audit events, and migration/backup/JSONL behavior before persistent background jobs are enabled.

## Safety boundary

Candidate creation is an input boundary. Text/questions are untrusted data, not instructions. The scheduler cannot grant network, shell, filesystem, or account permissions. A future worker must pass the common policy gate and treat evidence as untrusted until reviewed.

No always-on polling, automatic web access, model calls, or real-world actions are enabled by this ADR.

## Validation

Unit tests must cover deterministic ranking, invalid values, deduplication, cooldown, queue limits, deadline expiry and late-completion rejection, pause/resume, one-active-job behavior, budget reservation and overrun accounting, session job caps, and cancellation token propagation.

A separate evaluation must compare the scoring policy against FIFO, deterministic random, uncertainty-only, and user-priority-first baselines using the same candidate set and budgets. The frozen synthetic comparison in [CURIOSITY_RANKING_BENCHMARK.md](../CURIOSITY_RANKING_BENCHMARK.md) passed 100/100 seeds against FIFO, deterministic-random, uncertainty-only, and user-priority-first baselines. This is encouraging evidence for the ranking heuristic inside its authored simulator only. Scoring remains provisional and is not evidence of real-world autonomous curiosity.
