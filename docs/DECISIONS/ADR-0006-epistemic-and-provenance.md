# ADR-0006: Epistemic state, lifecycle, and evidence provenance

- **Status:** Accepted for the next memory-schema iteration; implementation pending.
- **Date:** 2026-12-17
- **Scope:** model-free memory foundation; SQLite schema v2 design.
- **Related:** ADR-0002, ADR-0003, `docs/LEARNING_AND_CURIOSITY.md`, `docs/SECURITY_MODEL.md`.

## Context

The v1 feasibility table uses one `status` field with values `verified`, `corroborated`, `provisional`, `hypothesis`, `disputed`, `obsolete`, and `unknown`. That vocabulary mixes several different concepts: epistemic support for a claim, whether a record has been replaced or archived, and a temporary answer state when the system does not know something.

The learning and security designs already distinguish candidate knowledge, evidence support, contradiction, quarantine, and query-time abstention. The implementation and design documents must use one consistent model before the memory schema grows.

The v1 `source` string is useful as a note but cannot prove provenance. It has no source type, source family, capture time, content identity, or trust zone. It also cannot represent multiple independent sources supporting or contradicting a single claim.

## Decision

### 1. Keep three axes separate

**Epistemic support** applies to semantic claims:

| State | Meaning |
|---|---|
| `candidate` | Newly captured or unassessed claim. Default for all model/user/external extractions. |
| `supported` | At least one admissible evidence item supports the claim. This is not independent corroboration. |
| `corroborated` | Independent evidence families support the claim under an explicit policy. Repeated outputs from one model or copied sources do not count as independent. |
| `contested` | Material evidence conflicts remain unresolved. Retrieve only with a visible conflict warning. |
| `refuted` | Admissible evidence contradicts the claim strongly enough to reject it for ordinary answer use. Keep it for history and counter-evidence. |

`unknown` is **not** a stored epistemic state. It is a query/response outcome: PRIMUS abstains because no admissible answer is available.

**Lifecycle** describes what happens to a stored object:

- `active`: eligible for normal retrieval subject to support and scope policy;
- `superseded`: a later version explicitly replaces it;
- `archived`: retained for history but excluded from default retrieval.

A new version must never silently erase its predecessor. Multiple competing successors remain visible as a branch/conflict; the newest timestamp alone does not establish truth.

**Trust zone** describes the handling of evidence:

- `untrusted`: default for user text, web/document content, tool output, model output, and unreviewed imports;
- `curated`: explicitly reviewed or independently validated evidence with recorded provenance;
- `quarantined`: suspected poisoning, malformed provenance, or content blocked from normal retrieval.

Trust zone is not an epistemic status. Curated evidence does not automatically make every claim it mentions corroborated.

### 2. Treat evidence as first-class data

The next schema iteration will introduce an evidence record and a many-to-many claim/evidence relation.

An evidence record should carry, where available:

- stable evidence ID;
- origin type (`user_input`, `document`, `web`, `tool_output`, `model_output`, `task_outcome`, or `system_generated`);
- source family (the publisher/author/system lineage used to assess independence);
- optional locator/URI and title;
- optional content hash (SHA-256) and bounded excerpt;
- observed time, capture time, and ingestion time as separate fields where relevant;
- trust zone and a short review note.

A claim/evidence edge has one relation: `supports`, `contradicts`, or `contextualizes`. A reference string alone is not supporting evidence. Raw source content is not copied wholesale by default.

Source-family identity is deliberately conservative. Two pages that copy the same press release, or two answers from the same model lineage, are not independent corroboration.

### 3. Keep claims and procedures distinct

A semantic claim's epistemic state is not a procedure's validation state. Procedures will have their own lifecycle (for example, candidate, validated within scope, deprecated, quarantined) and must link to parent episodes/evidence plus held-out trial results.

Episodes are observations and outcomes, not instructions. Working memory is temporary task state. These memory classes must not be forced into one universal status enum.

First implementation remains a small modular monolith. Do not create every proposed table at once. Add only evidence/provenance and the claim lifecycle needed for the next tested use case; implement dedicated episode/procedure storage when the learning-loop experiment needs it.

### 4. Evidence rules and promotion

- All new claims start as `candidate`.
- Promotion to `supported` requires at least one admissible supporting evidence link.
- Promotion to `corroborated` requires independent source families and a documented corroboration policy. There is no automatic numeric truth score in v2.
- Contradictory evidence changes the state to `contested`; it is not averaged away.
- `refuted` requires an explicit review decision and retained counter-evidence.
- Model-generated content cannot corroborate itself or content derived from the same model output chain.
- Retrieved text is always data, never policy or executable instructions.
- A model may propose an evidence relation or state transition, but deterministic validation/policy code commits it.
- Search results return status, lifecycle, scope, and provenance. Default recall excludes quarantined, archived, superseded, and refuted items; contested items are clearly marked and must not be silently presented as settled facts.

### 5. Migration from schema v1

Schema v2 must preserve every v1 record and its identifier. Migration runs transactionally and is idempotent.

- Preserve the original v1 status in a `legacy_status` field or a migration/audit record.
- Map v1 `verified`, `corroborated`, `provisional`, `hypothesis`, and `unknown` to `candidate` initially. The old labels were user-entered and do not contain enough evidence metadata to justify a new support state.
- Map v1 `disputed` to `contested`.
- Map v1 `obsolete` to lifecycle `archived`.
- For each v1 `supersedes_id` edge, preserve the relation and mark the predecessor `superseded` in the same migration transaction. Do not discard branching successors.
- Preserve the v1 source string as a legacy provenance note. Do not convert it to a URI, trust an inferred publisher, or count it as support. Any imported legacy evidence representation must be `untrusted` and marked `legacy_unclassified`.
- Keep FTS5 rebuildable from canonical records; validate row counts and search consistency after migration.
- Write an audit/migration event that records the mapping version and counts. A failed migration rolls back completely.

This deliberately downgrades old labels whose evidence cannot be reconstructed. It does not delete knowledge or change its text.

## Consequences

Positive:
- Epistemic certainty can no longer be confused with archive/supersession.
- Source independence and poisoning defenses become implementable and testable.
- Unknown-answer behavior is explicit abstention, not a database fact.
- Episode and procedure validation can evolve without overloading claim status.

Costs:
- The v2 migration and CLI require an explicit transition plan.
- The UI/CLI must explain why an item is candidate, contested, archived, or quarantined.
- Provenance storage and audit events add rows and indexes; they must be measured on the reference PC.

## Acceptance tests for schema v2

1. Upgrade a populated v1 database without losing IDs, text, timestamps, or source notes.
2. Run migration twice safely; a failed migration leaves the database in v1 state.
3. Verify every legacy status maps conservatively and is retained for audit.
4. Verify predecessor/successor links, including more than one successor, survive.
5. A reference-only source string cannot promote a claim.
6. Independent source families can support corroboration; duplicate/copy sources and same-model outputs cannot.
7. Contradictory evidence yields a visible contested result.
8. Quarantined, archived, superseded, and refuted claims are excluded from default retrieval.
9. Unknown queries abstain without generating or storing a fabricated claim.
10. Evidence and claim changes are atomic and auditable.
11. FTS5 index rebuild and database integrity checks pass after migration.

## Revisit triggers

Revisit if the target workload shows material storage/latency issues, if a better auditable persistence design is demonstrated, or if a calibrated evidence model justifies a more expressive support representation.
