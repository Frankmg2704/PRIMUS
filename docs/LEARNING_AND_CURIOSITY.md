# Learning and curiosity model

**Date:** 2026-12-18 · **Status:** Active design; capability claims require tests.

## What counts as learning?

PRIMUS begins with system-level, non-parametric adaptation: retain, select, test, and reuse external knowledge/procedures without changing model weights. Distinguish persistence, recall, correction, adaptation, transfer, generalization, and sustained self-improvement. Saving a fact is not proof of learning; retrieval is not proof of capability gain.

## Memory classes

- **Episodic:** task/environment version, observations, actions, outcome, feedback, cost, provenance. Evidence, not instructions.
- **Semantic:** scoped claim, temporal validity, status, evidence, conflicts, version/supersession chain.
- **Procedural:** activation condition, preconditions, parameter slots, abstract steps, expected postconditions, verification, stop/failure/rollback, scope, non-applicability, parent episodes, validation report.
- **Working:** short-lived task/job state with expiry, size limits, and crash recovery.

## Epistemic status

Use [ADR-0006](DECISIONS/ADR-0006-epistemic-and-provenance.md) as canonical definition. Claim support: `candidate`, `supported`, `corroborated`, `contested`, `refuted`. Object lifecycle: `active`, `superseded`, `archived`. Evidence trust zone: `untrusted`, `curated`, `quarantined`. A model's own repeated output is not independent corroboration.

## Curiosity policy

Candidates arise from blocking unknowns, weak/stale high-impact claims, contradictions, recurring failures, uncertain procedure applicability, and discriminating experiments. Rank them by expected learning progress/relevance minus bounded compute, time, risk, and interruption costs.

The scheduler and durable session/job machinery are integrated in `integration/next` through PRs #2 and #3. They rank and persist proposed work; they do not themselves perform external research.

### Non-negotiable research boundary

**Curiosity is request-only.** When PRIMUS detects that it needs external information, it may:
1. identify the precise unknown;
2. formulate a short research request and explain why it matters;
3. present that request to the user/host and wait;
4. process information only after it is supplied.

It must not independently open websites, call search engines, browse, issue HTTP requests, invoke external tools, or start a research worker. A curiosity candidate or queued job is never authorization for a network action. See [ADR-0014](DECISIONS/ADR-0014-curiosity-request-only-research.md).

Supplied information begins untrusted and must pass provenance/evidence review before it can support an answer. No reply or an expired request is not evidence.

## Consolidation and promotion

Consolidation is bounded and evidence-gated. Preserve source provenance and prior versions. Never silently promote a model output or an unverified experience into trusted knowledge.
