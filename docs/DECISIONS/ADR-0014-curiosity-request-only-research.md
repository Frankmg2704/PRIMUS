# ADR-0014: Curiosity requests information; it does not search

**Status:** Request-domain prototype implemented on `feature/curiosity-research-requests`; integration and runtime UI remain pending.  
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

## Next stages

1. Persist requests and append-only decision events in SQLite.
2. Expose pending requests in the desktop UI/CLI without adding a search action.
3. Accept user-provided material as untrusted evidence, with source metadata.
4. Add adversarial tests proving model-generated requests cannot invoke tools or bypass host permissions.
5. Consider any external research integration only as a separate, explicitly user-authorized host capability; never enable it implicitly from curiosity.
