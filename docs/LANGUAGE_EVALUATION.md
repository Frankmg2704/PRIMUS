# Programming language evaluation

**Review date:** 2026-12-17  
**Status:** Rust recommended for the desktop core prototype; not yet frozen for production. Evaluation target is local desktop PC, initially Windows.

## 1. What the language must optimize for

PRIMUS is not primarily an inference engine. Model inference is delegated to pluggable runtimes. The core spends much of its time on orchestration, state transitions, structured memory, indexing, scheduling, policy checks, and evaluation.

The core language therefore needs to balance:

1. Low and predictable runtime overhead on modest hardware.
2. Strong data integrity and safe concurrency for long-lived memory/state.
3. Practical compilation and packaging for desktop PC, initially Windows and optionally Linux.
4. Interoperability with local C/C++ inference engines and desktop host/UI options.
5. Mature storage, testing, serialization, and async/task libraries.
6. Maintainability by a small team (initially one primary maintainer plus AI assistance).
7. Ability to run core memory operations without loading a large model or a large ML framework.

A language that makes research easy but imposes a large runtime on every deployed device is not automatically the right core language. Conversely, a fast native language is not useful if it makes iteration and validation prohibitively difficult.

## 2. Comparison

| Language | Strengths for PRIMUS | Risks / costs | Best role |
|---|---|---|---|
| **Rust** | Native compilation; ownership-based memory safety without a tracing GC; strong control over allocations and lifetimes; native desktop binaries; C FFI; strong control over allocations and deployment. | Steeper learning curve; slower early development; ML/agent experimentation ecosystem is smaller than Python's; native dependencies and Android build chain need careful setup. | **Primary desktop runtime/core candidate.** |
| **Python** | Fastest research iteration; broad ML, data science, evaluation, and AI ecosystem; straightforward dataset and benchmark tooling; asyncio supports structured asynchronous I/O. | Interpreter/runtime and dependency costs; packaging native AI stacks can grow quickly; packaging as a standalone desktop application requires environment/dependency management; dynamic interfaces need additional discipline. | Optional research harness, data preparation, benchmark runner, and prototype scripts—not a required deployed runtime. |
| **Kotlin** | Excellent Android integration; familiar JVM tooling; Kotlin Multiplatform allows sharing selected business logic and targets native binaries where applicable; strong application/service ecosystem. | JVM runtime and packaging footprint may be larger than a small native core; not the strongest fit for a minimal low-overhead core. | Android app/host layer and potentially shared UI/application logic. |
| **Go** | Simple compiled deployment, strong standard library and concurrency model, good server/CLI ergonomics. | Standard Go runtime uses a garbage collector; official guidance explains the CPU-versus-memory trade-off. runtime/GC and binary deployment characteristics need benchmarking against Rust for a low-overhead desktop core. | Viable alternative for a server/CLI-first product, but not the leading mobile-ready core. |
| **C++** | Best-established low-level access to many inference runtimes; Android NDK and JNI are mature; broad native library ecosystem. | Manual lifetime complexity and memory-safety risk are significant for a project with persistent, mutable state; safe abstractions are possible but demand discipline. | External inference/runtime adapter where the underlying engine is already C/C++; avoid making all PRIMUS logic C++. |
| **TypeScript / Node.js** | Strong agent/tool ecosystem; rapid cross-platform CLI and desktop development; Atomic Agent demonstrates a substantial memory/reflection/evaluation architecture in TypeScript. | Node runtime and ecosystem dependency surface are not ideal assumptions for low-resource Android deployment; package/runtime version requirements can move quickly. | Useful reference implementation language; not selected for the small portable core. |

## 3. Recommendation

### Primary language: Rust

Use Rust for the PRIMUS runtime core and the first production implementation, subject to the feasibility gate below.

Why:
- The core needs explicit control over memory growth, background jobs, and data lifetimes. Rust's ownership model provides memory-safety guarantees without requiring a tracing garbage collector.
- Rust produces native desktop executables and libraries, with direct C ABI integration for local inference engines.
- Rust can expose a stable C ABI or local IPC boundary to a desktop UI/host; keep the first interface small and avoid unnecessary multi-language bindings.
- C/C++ inference engines can remain adapters behind a narrow FFI boundary.
- A small Rust binary can own SQLite, lexical retrieval, knowledge versioning, budgets, and scheduling without loading any LLM or embedding model.

This is an architectural fit, not a claim that Rust automatically produces a smaller or faster app in every workload. Actual RSS, binary size, startup, query latency, and battery impact must be measured.

### Supporting languages

- **Python:** optional tooling for data preparation, scientific experiments, benchmark orchestration, plotting, and comparison with research baselines. Do not make Python mandatory for runtime or persistence.
- **Kotlin:** Android application/UI/service integration. Call the core through UniFFI or a minimal JNI layer after a spike confirms lifecycle, coroutine, serialization, and packaging behavior.
- **C/C++:** use behind adapters when required by llama.cpp, ONNX Runtime, or another inference backend. Do not duplicate PRIMUS's domain logic in C++.

Do not introduce a second runtime language merely for fashion. Every language boundary needs a documented contract and integration test.

## 4. Why not Python as the core?

Python is probably the easiest path to a research demo and has the strongest general AI experimentation ecosystem. That is a real advantage. It is not automatically the strongest deployment choice for the intended low-resource, local-first, and potentially Android-capable system.

PRIMUS can use Python to run experiments without requiring every deployed PRIMUS installation to ship Python, a broad package tree, or a particular ML framework. The model adapter can call an inference runtime independently.

If Rust slows research excessively, compare a Python prototype and Rust core using the same tests. The decision must respond to measured development and runtime costs, not language ideology.

## 5. Desktop feasibility gate before freezing the decision

Build a tiny spike—not the full application—with the following checks:

1. Compile a Rust CLI on a standard desktop host.
2. Create, reopen, migrate, and query a SQLite database.
3. Run exact lexical search (FTS5) and a deterministic scoring path.
4. Build the library for `aarch64-linux-android` using the Android NDK.
5. Generate or test a Kotlin binding with UniFFI on a minimal Android host.
6. Pass structured data across the language boundary, including errors and cancellation.
7. Measure release binary size, startup time, idle RSS, query latency, and database growth.
8. Confirm a clean build is reproducible in CI.

### Reversal criteria

Reconsider Rust if the spike shows:
- Android integration is unreliable or creates an unacceptable packaging burden;
- bindings make cancellation, error handling, or lifecycle ownership brittle;
- real memory/startup/size measurements provide no meaningful advantage over Kotlin or Go;
- the maintainer cost makes iteration and test coverage materially worse.

The fallback should be selected using the same spike and acceptance tests, not by intuition.

## 6. Decision status

**Recommended:** Rust desktop core + optional Python research tooling + a lightweight PC host/UI + native inference adapters.

**Status:** Provisional, pending feasibility spike.  
**Related decision record:** [ADR-0001 — Core language](DECISIONS/ADR-0001-core-language.md).
