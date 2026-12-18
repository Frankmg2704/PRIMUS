# ADR-0018: Bounded multi-delivery conversation responses

**Status:** Accepted for implementation on feature/conversation-delivery.
**Date:** 2026-12-18
**Depends on:** ADR-0010 managed llama.cpp runtime, ADR-0015 episodic recall provenance, ADR-0017 bounded conversation retrieval.

## Context

The initial chat path performs one blocking completion and returns its entire answer only after generation finishes. Long responses are constrained by the per-call token budget, and the desktop UI cannot distinguish a deliberate continuation from a completed answer. Repeating the full conversation in each follow-up call would waste context and can cause repeated content.

## Decision

Add a model-independent conversation-delivery controller above the model adapter. The controller owns a bounded response session and treats model tokens as the underlying unit; word counts are approximate user-facing limits because token-to-word ratios vary by language and model.

Default policy:
- target approximately 400 words per delivery;
- stop after approximately 1,200 words per user request;
- allow both limits to be configured, with hard safety bounds;
- deliver completed segments progressively instead of waiting for the entire long answer;
- continue only when the adapter reports a length-limited/incomplete completion, not merely because the segment is short;
- detect normal model completion explicitly and never fabricate a continuation after a completed answer;
- expose cancellation and stop any further model calls immediately after cancellation is observed;
- persist the complete delivered answer as one conversation episode, not each continuation prompt as a separate user turn.

Continuation state is compact and bounded. Each next call preserves only the base assistant policy (excluding retrieved text), the original user request, completed section headings or IDs when present, and a bounded tail of the last delivered segment as the current continuation point. The policy remains in a system message; the original request and previous model output remain in a separate user message, with prior output explicitly labelled as quoted reference data rather than instructions. This avoids promoting untrusted recalled or generated text into system instructions. Each next call receives this compact state, not the entire prior conversation or generated transcript. The controller instructs the model to continue from the next unfinished point and not repeat completed material.

The model adapter reports content plus a typed finish reason: stop, length, or unknown. stop is authoritative completion. length permits continuation while the configured total budget remains. unknown is conservative: end the response with a clear truncation notice rather than risk an infinite loop.

The UI receives explicit events for response start, each delivered segment, continuation, completion, cancellation, and limit reached. The existing Stop control must cancel the active response and prevent subsequent continuation calls; it must not require closing the application.

## Safety and resource limits

- Bound the number of continuation calls as well as total output tokens and approximate words.
- Apply a per-call timeout and an overall response deadline.
- Never continue after an error, cancellation, or unknown finish reason.
- Never treat model output as verified memory. Persist only the final assembled user/assistant turn as the existing unverified conversation episode.
- Do not perform background continuation after the user has moved to another prompt or reset the session.
- Defaults should remain suitable for low-resource CPU-only systems; no parallel generations.

## Validation

- Unit-test the response state machine: normal completion, length continuation, exact word budget, maximum calls, cancellation, timeout/error, unknown finish reason, and empty output.
- Test that continuation prompts do not contain the entire previous transcript and that completed content is not duplicated in the next segment.
- Test Spanish word counting and Unicode/punctuation boundaries.
- Test one user request creates one persisted episode containing only the assembled delivered answer.
- Test desktop event ordering and cancellation behavior.
- Keep model-backed latency/resource acceptance separate from deterministic controller tests.