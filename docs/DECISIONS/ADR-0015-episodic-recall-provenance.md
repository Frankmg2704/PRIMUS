# ADR-0015: Preserve provenance when recalling conversation episodes

**Status:** Accepted — merged into develop via PR #9 (2026-12-18).  
**Date:** 2026-12-18  
**Depends on:** ADR-0006 epistemic/provenance model, ADR-0010 conversational episode storage, ADR-0014 request-only curiosity

## Context

PRIMUS stores every chat exchange as a provisional SQLite episode. These records provide continuity, but they are not approved facts. A small local model can retrieve an exact identifier from an episode and still describe it as verified, unique, or present as a factual database record. That incorrectly promotes a conversation transcript into factual knowledge.

The end-to-end Qwen test exposed this: the model returned the correct marker from a fresh process, but added unsupported certainty claims. A prompt-only rule was not reliable enough.

## Decision

Keep episodic retrieval model-assisted, but enforce a narrow provenance safeguard in the Rust backend.

1. The backend continues to retrieve episodes and supply them to the model as context.
2. After generation, the backend looks for an identifier in the model's answer that also appears verbatim in a retrieved episodic-context section.
3. For that exact overlap only, replace the answer with a deterministic attribution: the identifier appeared in a prior conversation episode, and that recall does not establish truth, verification, approval, or uniqueness.
4. Do not apply this transformation to ordinary answers, identifiers absent from retrieved episodes, or identifiers appearing only in approved factual-memory context.
5. Continue to retain and persist the final attributed answer as a provisional episode. Do not promote it to an approved fact.

This is deliberately narrow. It does not claim semantic provenance for arbitrary natural-language paraphrases or decide whether the conversation's original statement was true.

## Required tests

- An exact alphanumeric identifier returned by the model and present in episodic context receives an explicit conversational attribution.
- Unsupported model claims of verification or uniqueness are removed when the exact identifier is sourced from an episode.
- An identifier absent from retrieved episodes is not attributed or invented.
- Approved factual-memory context alone is not relabelled as a conversation episode.
- Ordinary answers remain unchanged when no episodic identifier is echoed.
- The real Qwen cross-session test returned the marker from a fresh process and satisfied the provenance wording and no-overclaim assertions in Windows workflow run [50337490679](https://github.com/Frankmg2704/PRIMUS/actions/runs/50337490679).

## Consequences and limitations

- Provenance of exact identifiers is deterministic even when a small model omits attribution.
- The safeguard does not certify facts, validate model explanations, or provide full semantic provenance for arbitrary text.
- Future semantic memory retrieval must retain source IDs and epistemic state through retrieval and response rendering; it must not silently collapse episodes into facts.


## Validation evidence

The model-backed Windows test used two separate PRIMUS processes sharing one SQLite database:
- Session one received the explicit remember command and returned the backend acknowledgement only after saving the episode.
- Session two reopened the same DB and asked “¿Cómo bautizamos esa pieza?” without repeating the original terms.
- The final response was: “En el episodio de conversación anterior aparece el identificador «NARANJA-731». Este recuerdo refleja lo que se dijo; no confirma que el dato sea verdadero, esté verificado o sea único.”
- The run also passed SQLite integrity and the full Windows installer workflow.

