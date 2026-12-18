# ADR-0017: Bounded hybrid retrieval for conversation episodes

- Status: Proposed
- Date: 2026-12-18
- Scope: local conversation-memory retrieval

## Context

PRIMUS already stores each chat turn as a durable conversation episode and can search
the full history with SQLite FTS5. The first retrieval implementation also supplied
a very small recent-history window when lexical search returned no match. This left
a gap: an older, relevant episode could be missed when it was no longer among the
last few turns and the user's wording differed from the original wording.

PRIMUS targets small, CPU-only computers. Adding a separate embedding model would
increase disk, RAM, installation, and inference costs, so it is not the default for
this phase.

## Decision

Keep retrieval model-independent and combine three bounded signals:

1. Existing SQLite FTS5 search remains the full-history exact/lexical path.
2. A BM25-style ranker scans at most 256 active chat episodes and scores query-term
   frequency, inverse document frequency, and document length.
3. When lexical ranking cannot find a candidate, a short recent-episode window is
   supplied so the chat model can resolve references such as "eso", "aquella
   decisión", or "esa pieza".

Spanish diacritics are folded for ranking. The response context is capped to a
small number of episodes and short excerpts to protect the configured model context.

The ranker is only a candidate generator. It does not claim semantic certainty.
The chat model must judge relevance, avoid forcing unrelated memories into an answer,
and explicitly attribute any recalled episode to the prior conversation.

Conversation episodes remain testimony about what was said. They are not proof,
verified evidence, or approved factual memory. Retrieval must not promote an episode
into a supported knowledge claim.

## Consequences

- No embedding model, network access, or additional inference process is required.
- Older episodes inside the bounded scan can outrank newer but weakly matching turns.
- Exact FTS search can still find matching episodes outside the bounded scan.
- A paraphrase with no shared lexical signal and outside the recent window can still
  be missed. A later semantic-retrieval phase may add compact embeddings or a
  model-assisted reranker after measuring real Qwen quality and resource costs.
- Tests cover accent folding, multi-term ranking over newer distractors, bounded
  output, and returning no ranked result when query terms do not overlap.

## Validation

The implementation must pass formatting, all Rust tests, Clippy with warnings denied,
Windows release build, installer smoke tests, and the real-Qwen cross-session memory
test before it is merged.
