# ADR-0020: Bounded local evidence research

**Status:** Implemented and integrated into `develop` through PR #19; Windows CI-validated.  
**Date:** 2026-12-18  
**Depends on:** ADR-0006 epistemic/provenance model, ADR-0012 durable curiosity jobs, ADR-0013 read-only reflection, ADR-0014 request-only external research, ADR-0019 deterministic question generation.

## Context

PRIMUS can now generate deterministic curiosity questions and persist bounded jobs, but it has no executor that gathers relevant evidence. External browsing/search must remain disabled by default. The first executor should prove that PRIMUS can investigate what it already knows without a network, model call, or memory mutation.

## Decision

Add a deterministic local-evidence research engine. It accepts a bounded question and inspects only the existing SQLite knowledge/evidence store.

- Extract a bounded focus phrase from generated guillemet-quoted subjects; otherwise use the supplied question.
- Derive a small set of normalized search terms and query the existing FTS5 index one term at a time.
- Return active, non-refuted knowledge matches with explicit support state, source, creation time, matched terms, and linked evidence provenance.
- Preserve evidence trust zone and relation exactly. Untrusted and quarantined content may be shown as leads, never treated as approved support.
- Bound query terms, records, evidence per record, and excerpt length; expose truncation in the report.
- Keep output as a structured report with source IDs so a later worker orchestrator can persist it against a leased curiosity job.

## Capability and safety boundary

This first slice:
- reads local SQLite only;
- performs no model inference, network/HTTP, browser, shell, file-system crawling, or external-tool calls;
- writes no memory, evidence, job, or audit rows;
- does not resolve contradictions, promote evidence, create claims, or commit learned knowledge;
- treats question text and stored content as untrusted data.

External research remains a separate capability requiring explicit host/user authorization and its own policy gate. The local engine must not silently gain that capability.

## Initial bounds

Defaults: at most 8 query terms, 10 knowledge matches, 3 linked evidence items per match, and 400 excerpt characters per evidence item. Hard limits: 12 terms, 20 matches, 5 evidence items, and 1,000 excerpt characters. The executor uses bounded per-term FTS queries and bounded SQL evidence retrieval.

## Validation

- Spanish and English questions retrieve relevant local records.
- A quoted subject in generated curiosity questions is extracted without including template filler.
- Results retain candidate/supported/contested status and evidence trust/relation metadata.
- Refuted and inactive records are excluded by the existing FTS retrieval contract.
- Query, record, evidence, and excerpt limits are enforced and truncation is explicit.
- Empty/oversized questions and invalid policies are rejected.
- A read-only audit verifies no knowledge, evidence, or audit rows change.
- Windows CI runs format, tests, Clippy, release build, CLI smoke and installer gates.

## Validation record

PR #19 passed Windows Rust format, full tests, Clippy, release build, CLI smoke, and installer workflows. The engine's tests verify bounded query/record/evidence/excerpt output, quoted Spanish question focus, provenance preservation, and no writes to knowledge, evidence, or memory audit tables. Physical-PC acceptance remains separate.

## Follow-on work (separate slices)

1. Connect the local engine to the durable curiosity job lease/finish lifecycle with cancellation and session budgets.
2. Add persisted reflection snapshots and explicit user review decisions.
3. Only after local-only execution is validated, design optional external-source adapters behind explicit capabilities; never enable network access by default.
