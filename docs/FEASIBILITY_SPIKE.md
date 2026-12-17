# Desktop feasibility spike — Windows v0

**Branch:** prototype/desktop-core  
**Status:** Windows CI validated; reference-PC measurements pending  
**Target:** Windows desktop, CPU-only, no model required

## Purpose

Prove that the proposed Rust + SQLite + FTS5 foundation is practical on the reference PC before adding an LLM, autonomous loops, embeddings, or a GUI.

Reference PC: H81M-CT, Intel i3-4170 (2C/4T, AVX2), 8 GB RAM, Radeon R7 200 2 GB GDDR5 (display-only for PRIMUS inference), Windows.

## Scope of the spike

Build a small native Rust command-line application and a reusable core library. It must:
1. create/open a local SQLite database in the Windows `%LOCALAPPDATA%\\PRIMUS\\primus.db` directory by default (or a user-specified path);
2. apply a versioned schema migration transactionally;
3. store a minimal knowledge record with ID, kind, text, epistemic status, source/provenance, created time, and optional superseded record ID;
4. retrieve records by exact ID and lexical FTS5 query;
5. preserve data across process restarts;
6. expose a deterministic CLI for init, add, search, show, and doctor;
7. run tests without downloading or loading any LLM, embedding model, or network resource.

## Explicit non-goals

- No Qwen or llama.cpp integration in this spike.
- No GPU inference or Radeon backend work.
- No Android, NDK, Kotlin, or mobile work.
- No embeddings, vector database, graph database, web search, browser, autonomous tool execution, or background scheduler.
- No GUI until the core vertical slice is proven.

## Initial domain contract

Knowledge kinds: fact, episode, procedure, question.

Epistemic states: verified, corroborated, provisional, hypothesis, disputed, obsolete, unknown.

A record is never silently overwritten. A correction creates a new record/version and an explicit supersession link. Search results must show epistemic status and provenance. Missing evidence must not be upgraded to verified.

These labels do not create truth automatically. Source credibility and corroboration require explicit policies and tests. The first schema is intentionally small; it is not the final PRIMUS knowledge ontology.

## Acceptance tests

- Fresh database initializes successfully and reports schema version.
- Re-running initialization is safe and does not duplicate schema.
- Add/read/search work for Spanish and English sample records.
- FTS5 search treats user-supplied operators as ordinary terms; quote-only and punctuation-only queries return no results without parser errors.
- Data remains after closing and reopening the database/process.
- A simple relative database filename (for example, `primus.db`) does not attempt to create an empty parent directory.
- Empty knowledge text and empty provenance are rejected.
- A correction creates a new record and retains the prior record with a supersession relation.
- Unknown query returns an explicit empty/unknown result, not a fabricated answer.
- Database integrity check succeeds.
- WAL mode and foreign-key enforcement are confirmed after opening the database.
- Tests run deterministically offline.
- Release binary builds on Windows CI.
- CLI smoke test executes init, add, Spanish search, and doctor against a temporary Windows database.
- Windows default database path is verified under `%LOCALAPPDATA%\\PRIMUS\\primus.db`.
- Resource report captures binary size, startup, peak working set/RSS where measurable, CPU, and query latency on the reference PC. No performance target is claimed before measurement.

## Implementation rules

- Prefer a small modular monolith: primus-core library + primus-cli binary.
- Use SQLite with FTS5 enabled in the exact build; add a test that fails if FTS5 is absent.
- Keep DB access behind a repository interface; do not leak SQL rows into domain logic.
- Use parameterized SQL only.
- Use explicit transactions for record creation and supersession.
- Do not store model-generated text as trusted knowledge by default.
- Add a deterministic fake model adapter only when the core actually needs a model boundary; the initial storage spike does not.
- Commit `Cargo.lock` and use `--locked` for tests, lint, and release builds.
- CI must run format check, tests, Clippy, release build, and a real CLI smoke test on a clean Windows checkout.