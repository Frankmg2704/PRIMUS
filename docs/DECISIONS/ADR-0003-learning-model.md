# ADR-0003: System-level experience adaptation before weight training
- **Status:** Accepted for initial learning prototype.
- **Date:** 2026-12-17

## Context
PRIMUS must learn from experience without mandatory fine-tuning. External memory and feedback can improve later behavior, but retrieval competition, over-specialized skills, and negative transfer remain risks.

## Decision
First learning loop is system-level non-parametric adaptation: record episode and independently observable outcome; generate candidate claim/procedure; preserve provenance/scope; validate on held-out tasks; promote only within validated scope; retrieve with applicability checks; record later success/failure and revise/deprecate. Model weights remain unchanged. Deterministic storage, ranking and policy must work without inference. Fine-tuning is out of scope for first release.

## Consequences
External knowledge is inspectable/versionable and model backends remain replaceable. Retrieval becomes critical. More memory can harm performance. Compare with bounded recent-context baseline. Qualify learning claims as system-level behavioral adaptation until stronger evidence exists.

## Revisit
Research optional parameter-efficient/online fine-tuning only after external-memory baseline is reproducible and memory-only limits are measured.
