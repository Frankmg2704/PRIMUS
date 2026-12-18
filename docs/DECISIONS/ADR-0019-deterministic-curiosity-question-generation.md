# ADR-0019: Deterministic curiosity question generation

**Status:** Implemented and integrated into `develop` through PR #18 (squash commit `7dae77c`). Windows Rust CI, CLI/LAB-001 model-free smoke pilot, Qwen inference, and Windows installer workflows passed. Manual desktop acceptance remains pending.  
**Date:** 2026-12-18  
**Depends on:** ADR-0011 bounded curiosity scheduler, ADR-0012 durable curiosity jobs, ADR-0013 deterministic reflection proposals.

## Context

The curiosity scheduler accepts externally supplied candidates, and the reflection engine identifies review-worthy memory states. PRIMUS still needs a deterministic bridge that converts those signals into concrete, traceable investigation questions. Repeated failures in durable curiosity jobs are another signal, but one failure is not a pattern.

## Decision

Add a bounded, model-independent question generator that converts:
- evidence gaps into blocking-unknown questions;
- contested claims into contradiction-resolution questions;
- aged curated evidence into stale-claim review questions;
- candidate procedures into applicability and validation questions;
- repeated explicit failed jobs sharing a deduplication key into recurring-failure questions.

Exact-duplicate proposals remain a human review task and do not automatically become research jobs.

The generator:
- reads referenced active memory records but never writes to SQLite;
- treats stored claim text and prior candidate questions as untrusted quoted data;
- counts only jobs in the explicit `failed` state; cancelled, interrupted, expired, and no-progress jobs are excluded;
- requires at least two failures by default before emitting a recurring-failure question;
- uses deterministic identifiers and deduplication keys;
- applies a default seven-day candidate lifetime, a maximum of 50 candidates, and bounded estimated costs;
- emits ordinary `CuriosityCandidate` values for the existing scheduler to score, deduplicate, budget, and persist.

No model, network, browser, shell, research worker, evidence promotion, or memory mutation is invoked.

## Consequences

- Candidate generation can be tested without loading Qwen or changing model adapters.
- Reflection and job history become actionable inputs to the existing scheduler.
- The first version uses fixed conservative score priors; they are ranking hints, not calibrated probabilities.
- The caller supplies a bounded job-history slice. A later orchestrator may collect recent failed jobs across sessions under an explicit scan limit.
- This is question generation, not autonomous research or autonomous knowledge acquisition.

## Validation

- Unit coverage verifies mapping for evidence gaps, contradictions, stale evidence, and procedure uncertainty.
- Recurring-failure questions require repeated `failed` jobs with the same dedupe key; cancellation and interruption do not count.
- Deterministic output, stable IDs, TTL, candidate validation, truncation, and read-only audit invariance are tested.
- PR #18 Windows CI passed formatting, all Rust tests, Clippy with warnings denied, release build, CLI smoke/benchmark, LAB-001 simulator and model-free smoke pilot.
- Qwen inference and Windows installer workflows passed. Full multi-seed LAB-001 was skipped as optional; manual desktop visual acceptance remains pending.

## Non-goals

This ADR does not create research workers, make network requests, call a language model, decide truth, promote evidence, or automatically commit knowledge.
