# ADR-0013: Deterministic reflection and review proposals

**Status:** Read-only engine implemented and Windows CI-validated on `feature/reflection-engine`; integration into `integration/next` is pending.  
**Date:** 2026-12-18  
**Depends on:** ADR-0006 epistemic/provenance model, ADR-0011 bounded curiosity, ADR-0012 durable curiosity jobs

## Context

PRIMUS needs a reflection stage that can inspect accumulated memory, find items deserving review, and suggest useful maintenance work. Reflection must not turn model-generated text or a heuristic score into trusted knowledge. It must also be bounded, deterministic where possible, model-independent, and safe to run on the reference PC.

The current memory store already distinguishes candidate/supported/corroborated/contested/refuted claims, active/superseded/archived lifecycle, evidence relations, and evidence trust zones. Reflection should use these fields instead of inventing a parallel trust model.

## Decision

Start with a deterministic, read-only proposal engine. It reads a bounded snapshot of active knowledge and linked evidence and returns review proposals. It does not write to SQLite, change claim state, merge records, archive content, invoke a model, access the network, or call external tools.

### Initial proposal detectors

1. **Evidence gap:** an active candidate fact/question has no curated evidence linked with the `supports` relation. Untrusted, quarantined, or merely contextual evidence does not count as curated support.
2. **Contested claim:** a record is already marked contested or has linked contradictory evidence. The proposal asks for review of both sides; it does not choose a winner.
3. **Procedure validation:** an active candidate procedure needs precondition, scope, failure-mode, and held-out validation review.
4. **Aged evidence review:** a supported/corroborated claim has curated supporting evidence older than a configured threshold. Age is only a review trigger; it does not prove that the claim is stale or false.
5. **Exact duplicate:** multiple active records of the same kind have identical normalized text. The proposal groups all matching IDs; provenance must be reviewed before any merge.

### Bounds and determinism

- Inspect at most 500 active records per run.
- Emit at most 1,000 proposals per run.
- Require at least 8 normalized characters before suggesting exact duplicates.
- Allow the evidence-age trigger to be disabled or configured explicitly.
- Sort proposals deterministically by priority, kind, and stable proposal key.
- Stable keys derive from proposal kind and sorted subject IDs. A future persistence layer must also bind the key to a snapshot/version so changed evidence can produce a new review.
- Priority and confidence are deterministic ranking hints, not calibrated probabilities.

### Epistemic and safety boundary

- Reflection output is a proposal, never a fact or procedure.
- No proposal automatically changes `support_state`, `lifecycle_state`, evidence trust, or provenance.
- Exact duplicates are not automatically merged.
- Aged evidence is not automatically discarded or downgraded.
- Contested/refuted claims remain visible to review but excluded from answer-safe retrieval as defined by the memory layer.
- Reflection is read-only and uses no model, network, browser, shell, or background worker.

## Implementation boundary

The first slice is in `src/reflection.rs` and exposes a bounded read-only scan. The next stages remain separate:
1. Persist reflection runs, proposal snapshots, and append-only decision events.
2. Add idempotent resume/checkpoint behavior through the durable job system.
3. Add explicit accept/reject/revise decisions and evidence requirements.
4. Add model-assisted extraction only behind the existing adapter and permission gates, with deterministic fake-adapter tests.
5. Permit a separately approved knowledge write only after validation; never auto-promote from reflection.

## Required validation

- Deterministic output and stable proposal keys for an unchanged snapshot.
- Evidence-gap detection counts only curated supporting evidence.
- Contradictions create review proposals without resolving the conflict.
- Candidate procedures are flagged for validation without promotion.
- Aged curated evidence is flagged only when the configured threshold is crossed.
- Exact duplicates are grouped and provenance remains untouched.
- Archived/superseded records are excluded by the bounded active-record scan.
- Record/proposal limits and truncation are enforced.
- Read-only behavior: records, support states, evidence, and audit counts remain unchanged.
- 500-line file gate, formatting, all Rust tests, Clippy, and Windows release build.

## Validation record

Windows CI run [50304311913](https://github.com/Frankmg2704/PRIMUS/actions/runs/50304311913) passed:
- 500-line source-file gate and Rust formatting;
- 63 library tests and 5 additional target tests, with no failures;
- Clippy with warnings denied;
- Windows release CLI build.

Coverage includes deterministic duplicate grouping, curated-evidence requirements, contradiction review, candidate-procedure review, aged-evidence review, lifecycle filtering, scan/proposal limits, and read-only audit invariance.

The prototype is validated but remains isolated on `feature/reflection-engine`; it has not yet been merged into `integration/next`.
## Non-goals

This ADR does not implement autonomous question generation, external research, LLM-based reflection, automatic consolidation, automatic archival/deletion, or automatic knowledge promotion.
