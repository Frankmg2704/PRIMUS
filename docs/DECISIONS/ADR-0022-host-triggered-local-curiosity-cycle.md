# ADR-0022: Host-triggered local curiosity cycle

**Status:** Proposed implementation slice on `feature/curiosity-cycle-orchestration`; awaiting Windows CI.  
**Date:** 2026-12-18  
**Depends on:** ADR-0012 durable curiosity sessions/jobs, ADR-0013 read-only reflection, ADR-0019 deterministic question generation, ADR-0020 local evidence retrieval, ADR-0021 persistent local research worker.

## Context

PRIMUS has the components to reflect on memory, generate bounded curiosity questions, persist/lease jobs, and execute one local research job. They are still separate APIs. A host needs one safe operation to connect them without introducing a background loop or external capability.

## Decision

Add a host-triggered `run_local_curiosity_cycle` operation for an existing active session:
1. inspect a bounded reflection snapshot using the existing read-only proposal engine;
2. load only a bounded newest-first window of recent jobs for recurring-failure signals;
3. generate deterministic questions with a model-free cost profile;
4. enqueue candidates using their stable IDs as per-session idempotency keys;
5. execute at most one queued job using the ADR-0021 local worker;
6. return a structured cycle report with reflection/question counts, enqueue outcomes, and the optional worker result.

The caller controls invocation frequency. The cycle does not create sessions, start background polling, automatically retry interrupted jobs, or run more than one job per call.

## Resource and safety boundary

- Reflection records/proposals, recent jobs, candidates, queue capacity, worker query terms, matches, evidence and report size are all bounded by existing validated policies.
- The local worker cost estimate reserves zero model calls. The cycle rejects a policy that estimates model inference or underestimates its configured query/evidence bounds.
- Candidate IDs are stable idempotency keys, so repeating the same memory snapshot does not create duplicate jobs.
- Reports retain provenance and trust labels and remain explicitly ineligible for knowledge promotion.
- Only local SQLite/FTS5 is available. No network, HTTP, browser, model, shell, filesystem crawling, or external plugin capability is added.

## Validation

- A complete cycle turns evidence-gap reflection proposals into persisted jobs and executes at most one job per call.
- Repeating the same cycle snapshot is idempotent and drains at most one additional job per subsequent explicit call.
- No knowledge or evidence rows are created or changed by reflection, generation, or local worker execution.
- Paused/non-active sessions and model-enabled or under-estimated worker policies are rejected.
- Recent job history retrieval has a hard 1,000-job limit and returns newest-first records.
- Windows CI passes format, full tests, Clippy, release build, CLI smoke and installer regression.

## Non-goals

This ADR does not add a desktop scheduler UI, automatic session creation, recurring background execution, user approval prompts, external-source research, model calls, or automatic knowledge consolidation. Those remain separate decisions.
