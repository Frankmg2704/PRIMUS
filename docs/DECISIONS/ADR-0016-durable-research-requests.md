# ADR-0016: Durable user-mediated research requests

**Status:** Accepted for implementation on `feature/research-request-ledger`.  
**Date:** 2026-12-18  
**Depends on:** ADR-0014 request-only curiosity, ADR-0012 durable curiosity sessions/jobs, ADR-0006 epistemic/provenance model.

## Context

ADR-0014 introduced an in-memory `ResearchRequest` handoff. It can ask the user/host to supply information, but it does not search, browse, call HTTP, invoke tools, or launch workers. Because the object is currently in memory only, requests and user decisions disappear when PRIMUS closes. Existing curiosity jobs and sessions already have SQLite persistence, backup/restore, and portable JSONL support; the research handoff must meet the same durability standard without being converted into an executable job.

## Decision

Add a dedicated SQLite request table and a separate append-only event table, with a schema-v4 migration.

A research request stores:
- stable request ID and originating candidate ID;
- question and rationale;
- requested and expiry timestamps;
- current status (`pending`, `supplied`, `declined`, `expired`);
- update timestamp and monotonic version.

Each creation, supply, decline, or expiry transition also inserts an immutable event containing event ID, request ID, event type, actor, timestamp, and bounded JSON details. Event rows cannot be updated or deleted. Request identity, candidate, question, rationale, request time, and expiry are immutable after insertion. Only a single transition from `pending` to a terminal state is allowed.

The persistence API is model-independent and receives time from its caller; it does not create timers, workers, or network activity. Read/list operations first materialize due expirations as auditable state transitions. Marking a request supplied/declined after its expiry records `expired` instead and returns no successful transition.

The SQLite backup/restore path naturally includes the new tables. Portable JSONL advances from format v2/schema v3 to format v3/schema v4 and includes request rows and request events. Imports must continue accepting legacy format v1/schema v2 and format v2/schema v3; legacy exports contain no request records.

## Explicit non-goals

- No autonomous external research, browser, HTTP, search, or external-tool execution.
- No worker/job conversion and no coupling to curiosity job leases/budgets.
- No acceptance, parsing, or trust promotion of supplied documents in this slice; a supplied response remains an untrusted user handoff until a separate evidence-intake stage.
- No desktop UI or CLI commands in this slice. This change exposes typed core APIs; presentation is a separate step.
- No automatic deletion or pruning of request/event history.

## Required validation

- Create, close, reopen, and reload a pending request.
- Persist supplied, declined, and expired transitions and their event order.
- Reject second transitions and attempts to decide after expiry.
- Materialize expiry exactly at the boundary (`now_ms >= expires_at_ms`).
- Enforce immutable request identity/content and append-only events at the SQLite layer.
- Verify backup/restore retains request states and the complete event history.
- Verify JSONL v3 export/import round-trips requests/events, while legacy v1/v2 imports still migrate to the current schema.
- Confirm no browser/network/search/tool execution path is added.
