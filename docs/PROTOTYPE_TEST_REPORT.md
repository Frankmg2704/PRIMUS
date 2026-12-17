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

### Run 50079376240 — strict CI success
Commit: `06e305677a736451c1cb07170b63f998f85d93a0e013cddb01be53b1029d80e5`

- Strict formatting check passed against committed source; CI did not rewrite files.
- Unit tests: **9 passed, 0 failed**, using committed `Cargo.lock` and `--locked`.
- Clippy passed with `-D warnings`.
- Windows release build passed.
- End-to-end CLI smoke passed:
  - default database created under `%LOCALAPPDATA%\PRIMUS\primus.db`;
  - explicit database path opened successfully;
  - a Spanish fact was added and retrieved by FTS5 search;
  - `doctor` reported `sqlite_integrity=ok`.
- Windows x86-64 executable uploaded as `primus-windows-x86_64`; extracted file size: 2,433,536 bytes (about 2.32 MiB).

## Defect found and corrected

The first real test run compiled the crate but seven database tests failed during connection setup. The common error was rusqlite's `ExecuteReturnedResults`: `PRAGMA journal_mode = WAL` returns a row, while `pragma_update` uses the execute path. The implementation now reads the resulting journal mode through `query_row` and explicitly verifies that SQLite selected WAL. A test also verifies foreign-key enforcement.

The first test pass after this correction was 9/9.

## What these results prove

- The Rust crate compiles for Windows MSVC.
- SQLite with FTS5 initializes and performs the tested lexical operations.
- Records can be added, retrieved, corrected through supersession, and recovered after closing and reopening the database.
- The search query builder treats user input as terms rather than forwarding raw FTS5 syntax.
- Clippy and release compilation succeed in a clean GitHub-hosted Windows environment.

## Schema v2 validation — run 50086030143

- Rust formatting check passed.
- Unit tests: **15 passed, 0 failed**. This includes the v1→v2 migration, transaction rollback, evidence source-family independence, contradiction handling, quarantine, and answer-safe retrieval tests.
- Clippy passed with `-D warnings`.
- Windows release build passed.
- The end-to-end PowerShell smoke test reached the final refutation-history assertion and failed because the script expected a Rust debug-field label (`support_state: Refuted`) while the CLI deliberately prints its public normalized state (`support=refuted`). This was a test expectation mismatch, not a failed memory-state transition.
- Corrected the script to assert the CLI's actual output format in commit `12a1d7e`.
- Re-run `50086114087` uses that corrected script; the latest branch-head run `50086360888` also includes the current documentation and validation script. Their final results must be recorded after Actions completes.

## What remains unverified

- The executable has not yet been run on the user's physical H81M-CT / i3-4170 PC.
- CPU usage, resident memory, startup time, query latency, and database growth have not been measured on that machine.
- The strict Windows CI smoke test verifies the default `LOCALAPPDATA` path and common commands. This has not yet been repeated on the user's physical PC.
- Qwen3.5-0.8B, llama.cpp, embeddings, curiosity scheduling, and autonomous learning are not part of this spike and have not been benchmarked.

### Run 50081361807 — validation-script CI success
Commit: `bf460fd606254d4ddb019a9c0dcd785d6a12a176923a3bccd35d5d249f6270d2`

- Strict formatting, 9 unit tests, Clippy, release build, and the reusable PowerShell validation script all passed.
- The report artifact identified the runner as GitHub-hosted Windows Server 2025 with AMD EPYC 9V74, 15.99 GB visible RAM, and a Hyper-V display adapter. **This is not the reference PC.**
- The script inserted 10 records; average add time was 26.76 ms, average search time 8.08 ms, database size 36,864 bytes, and SQLite integrity was `ok`.
- Release executable size was 2,433,536 bytes (about 2.32 MiB).
- Artifacts: `primus-windows-validation-report` and `primus-windows-x86_64`.

The reusable local validation script is available at `scripts/validate-windows.ps1`. It captures system identifiers, executable/database sizes, add/search latency, and SQLite integrity while keeping test data in a temporary directory. It does **not** sample per-process peak working set or CPU utilization yet.

A green GitHub-hosted build is a necessary gate, not a substitute for testing on the reference PC.
