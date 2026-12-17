# ADR-0001: Core implementation language

- **Status:** Accepted for feasibility spike; provisional for production.
- **Date:** 2026-12-17
- **Decision owners:** PRIMUS project maintainers
- **Related:** [Language evaluation](../LANGUAGE_EVALUATION.md), [Architecture](../ARCHITECTURE.md)

## Context

PRIMUS needs a lightweight, local-first runtime that owns structured memory, provenance, learning/curiosity scheduling, task budgets, and safety boundaries. Model inference is delegated to replaceable backends. The initial product is a local Windows desktop application. Other-platform reuse may be considered only after a working desktop release.

Python has the strongest general AI research ecosystem and enables rapid experimentation. Kotlin has desktop UI options but is not required for the initial core. C++ has mature native inference integration. Go offers a simple compiled runtime but uses a tracing garbage collector in the standard toolchain. Rust offers native Windows compilation, ownership-based memory safety without a tracing GC, C FFI, and straightforward integration with local native inference runtimes.

## Decision

Use **Rust as the primary language for the PRIMUS core prototype**, pending a feasibility spike.

Use Python only for optional research/evaluation tools where its ecosystem gives a clear advantage. Use C/C++ through narrow adapters when an inference engine requires it. Avoid a multi-language runtime until there is a measured need.

## Rationale

- The core's persistent and concurrent state benefits from explicit ownership and memory-safety guarantees.
- Rust can produce a native Windows executable and can integrate with SQLite and local inference engines without forcing the core to adopt their implementation language.
- Model inference remains outside the core, so PRIMUS does not need to adopt the language of any one model runtime.
- A deterministic Rust core can be tested without loading an LLM.
- This approach supports one domain implementation across host and possible mobile targets.

## Consequences and risks

Positive:
- Clear control of data ownership, resource lifetime, and native deployment.
- A compact native desktop core without forcing business logic into the UI layer.
- Reduced need to package Python or Node.js as part of the deployed runtime.

Negative:
- Rust has a steeper learning curve and can slow early prototyping.
- AI/agent experiment libraries are more plentiful in Python.
- Android native builds, FFI, and third-party inference integrations add build complexity.
- Rust does not guarantee lower RSS, smaller artifacts, or better battery life; those must be measured.

## Validation required

Before treating this ADR as final:
1. Build a host release CLI.
2. Use SQLite and FTS5 for durable storage and retrieval.
3. Run Windows integration tests for persistence, cancellation, and process restart.
4. Measure binary size, startup, idle/peak RSS, latency, and storage growth on the reference PC.
5. Compare against a minimal Go or Python baseline only if Rust causes material delivery or runtime problems.

## Revisit triggers

Revisit this ADR if Windows packaging is brittle, performance/resource use is not suitable for the target PC, or the language slows delivery enough to damage test coverage and research velocity.
