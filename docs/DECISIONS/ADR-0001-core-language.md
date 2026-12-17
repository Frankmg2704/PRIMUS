# ADR-0001: Core implementation language

- **Status:** Accepted for feasibility spike; provisional for production.
- **Date:** 2026-12-17
- **Decision owners:** PRIMUS project maintainers
- **Related:** [Language evaluation](../LANGUAGE_EVALUATION.md), [Architecture](../ARCHITECTURE.md)

## Context

PRIMUS needs a lightweight, local-first runtime that owns structured memory, provenance, learning/curiosity scheduling, task budgets, and safety boundaries. Model inference is delegated to replaceable backends. Future Android integration is desirable, but the project is initially independent of any specific application.

Python has the strongest general AI research ecosystem and enables rapid experimentation. Kotlin has excellent Android integration and multiplatform business-logic options. C++ has mature native inference integration. Go offers a simple compiled runtime but uses a tracing garbage collector in the standard toolchain. Rust offers native compilation, ownership-based memory safety without a tracing GC, Android cross-compilation targets, C FFI, and Kotlin/Python bindings through UniFFI.

## Decision

Use **Rust as the primary language for the PRIMUS core prototype**, pending a feasibility spike.

Use Python only for optional research/evaluation tools where its ecosystem gives a clear advantage. Use Kotlin for Android host/application integration if needed. Use C/C++ through narrow adapters when an inference engine requires it. Avoid a multi-language runtime until there is a measured need.

## Rationale

- The core's persistent and concurrent state benefits from explicit ownership and memory-safety guarantees.
- Rust can target Android with the NDK toolchain and can be exposed to Kotlin/Python through UniFFI.
- Model inference remains outside the core, so PRIMUS does not need to adopt the language of any one model runtime.
- A deterministic Rust core can be tested without loading an LLM.
- This approach supports one domain implementation across host and possible mobile targets.

## Consequences and risks

Positive:
- Clear control of data ownership, resource lifetime, and native deployment.
- A path to Android and desktop without forcing core logic into the UI layer.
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
3. Compile an Android target with the NDK.
4. Exercise a generated Kotlin binding, including error propagation and cancellation.
5. Measure binary size, startup, idle/peak RSS, latency, and storage growth.
6. Compare against a minimal Kotlin and/or Python baseline if the Rust path is operationally expensive.

## Revisit triggers

Revisit this ADR if Android bindings are brittle, native packaging is too costly, performance is not materially better for the target profile, or the language slows delivery enough to damage test coverage and research velocity.
