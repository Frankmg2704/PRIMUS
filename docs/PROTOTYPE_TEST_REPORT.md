# Windows desktop feasibility — test report

**Date:** 2026-12-17  
**Branch:** `prototype/desktop-core`  
**Reference hardware:** H81M-CT / Intel i3-4170 / 8 GB RAM / Radeon R7 200 2 GB (display-only for PRIMUS inference)  
**Model:** not loaded; this spike is intentionally model-free.

## Verified on GitHub-hosted Windows

### Run 50077720177 — success
Commit: `4060c657c4ddd82b9ac29b90fd1cd480ea540ee6ee7b366f535cf55d045ab329`

- Rust formatting check passed after canonical rustfmt formatting.
- Unit tests: **9 passed, 0 failed**.
- Clippy: passed with `-D warnings`.
- Windows release build: passed.

### Run 50078345734 — success
Commit: `3ae198a6e13b389e8ae964c3fe7821d75f7f0e0154fb41dfeefb842f7c6b4764`

- Repeated formatting, 9 unit tests, Clippy, and release build successfully.
- Generated and committed `Cargo.lock`.
- Committed canonical rustfmt output as `0bd1aa1`.
- Uploaded `primus-windows-x86_64` release executable artifact.

## Defect found and corrected

The first real test run compiled the crate but seven database tests failed during connection setup. The common error was rusqlite's `ExecuteReturnedResults`: `PRAGMA journal_mode = WAL` returns a row, while `pragma_update` uses the execute path. The implementation now reads the resulting journal mode through `query_row` and explicitly verifies that SQLite selected WAL. A test also verifies foreign-key enforcement.

The first test pass after this correction was 9/9.

## What these results prove

- The Rust crate compiles for Windows MSVC.
- SQLite with FTS5 initializes and performs the tested lexical operations.
- Records can be added, retrieved, corrected through supersession, and recovered after closing and reopening the database.
- The search query builder treats user input as terms rather than forwarding raw FTS5 syntax.
- Clippy and release compilation succeed in a clean GitHub-hosted Windows environment.

## What remains unverified

- The executable has not yet been run on the user's physical H81M-CT / i3-4170 PC.
- CPU usage, resident memory, startup time, query latency, and database growth have not been measured on that machine.
- The next strict CI run adds a command-line end-to-end smoke test and verifies the Windows `LOCALAPPDATA` default path.
- Qwen3.5-0.8B, llama.cpp, embeddings, curiosity scheduling, and autonomous learning are not part of this spike and have not been benchmarked.

A green GitHub-hosted build is a necessary gate, not a substitute for testing on the reference PC.
