# ADR-0014: Curiosity requests information; it does not search

**Status:** Durable request-only handoff, CLI commands, Windows desktop request queue, and bounded untrusted text response intake are implemented in `develop`. Manual interactive Windows acceptance remains pending. External research execution remains disabled.  
**Date:** 2026-12-18  
**Depends on:** ADR-0006 epistemic/provenance model, ADR-0011 bounded curiosity scheduler, ADR-0012 durable curiosity persistence

## Context

PRIMUS needs to notice knowledge gaps without gaining unrestricted authority to browse, search, or collect external information. Curiosity must not be interpreted as permission to perform research.

## Decision

Curiosity may formulate a bounded, explainable research request and hand it to the user/host. It must not execute the search itself.

- A request contains a question, rationale, originating curiosity candidate, creation time, expiry, and a pending/supplied/declined/expired state.
- The request is a proposal/handoff, not an executable job.
- PRIMUS core does not open a browser, call a search engine, make HTTP requests, invoke external tools, or spawn a research worker as a result of curiosity.
- The user or a separately authorized host may obtain information and supply it back to PRIMUS.
- Supplied information remains untrusted until provenance review and the existing evidence workflow accepts it.
- No response, timeout, or refusal must not be treated as a negative answer or as evidence.
- Autonomous external research remains disabled by default and is not implemented by this ADR.

## Required tests

- A candidate can be converted into a bounded request with a clear user handoff.
- Invalid, empty, oversized, zero-lifetime, and overflowing inputs are rejected.
- A request can be supplied or declined only once and only before expiry.
- Expired requests cannot be marked supplied.
- Chat instructions explicitly tell the model to ask the user for external information and prohibit autonomous browsing/search/tool use.
- No network/browser/search executor is introduced by the curiosity request module.

## Durable persistence implementation — 2026-12-18

Implemented in `develop` through PR #11 (squash commit `de08cbc5c5804e2bed033af0bca64184c1b73cc3ddd5515b4bccd6f287de2115`):

- SQLite schema v4 persists requests with immutable identity/question/rationale/candidate/timestamps, status, update time and version.
- A separate append-only event table records creation, supplied, declined and expired decisions, including actor and timestamp. SQLite triggers prevent request deletion, request-content mutation, and event edits/deletes.
- Only one transition from pending to a terminal state is allowed. Expiry is inclusive (`now_ms >= expires_at_ms`) and materialized during reads/list operations or explicitly by the caller.
- Create is idempotent for an identical ID/payload; conflicting reuse is rejected.
- SQLite backup/restore preserves requests and all decision events.
- JSONL v3/schema v4 exports/imports both tables. Legacy JSONL v1/schema2 and v2/schema3 remain importable and are upgraded to v4 with audit events.
- JSONL validation checks state/event correspondence and decision-actor provenance; forged state or actor changes are rejected even if the digest is recomputed.
- This persistence layer does not create timers, workers, search, HTTP, browser or external-tool execution.

## Remaining stages

1. Expose pending requests in desktop UI/CLI without adding a search action.
2. Accept a bounded user response as a separate **untrusted** content object with source metadata and append-only provenance. A `supplied` status alone does not mean that content has been ingested or accepted as evidence.
3. Add adversarial tests proving model-generated requests cannot invoke tools or bypass host permissions.
4. Consider any external research integration only as a separate, explicitly user-authorized host capability; never enable it implicitly from curiosity.
