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

## Run 50086114087 — schema v2 and evidence-gated CLI success

Commit: `12a1d7e6790040885d23ef7336ec1dbdea9fbd21e2cc4b31d9aae37a2a57ae67`

- Strict formatting check passed.
- Unit tests: **15 passed, 0 failed**.
- Clippy passed with `-D warnings`.
- Windows x86-64 release build passed.
- The end-to-end PowerShell validation script passed:
  - verified default `LOCALAPPDATA` and explicit database paths;
  - inserted and retrieved 10 Spanish/English-style benchmark records;
  - confirmed a new candidate claim causes `answer-search` to abstain;
  - confirmed merely linking untrusted evidence does not make the claim answerable;
  - reviewed one source family as curated and confirmed answer retrieval then succeeds;
  - added curated contradictory evidence and confirmed the claim becomes contested and answer retrieval abstains again;
  - explicitly refuted the claim and confirmed the record remains inspectable;
  - `doctor` confirmed schema v2, two evidence records, and `sqlite_integrity=ok`.
- Validation report artifact: `primus-windows-validation-report`; executable artifact: `primus-windows-x86_64`.
- Runner environment: Windows Server 2025, AMD EPYC 7763, 15.99 GB visible RAM, Microsoft Hyper-V Video. **This is a GitHub-hosted runner, not the reference PC.**
- Executable size: **2,651,136 bytes** (about 2.53 MiB).
- Temporary database: **86,016 bytes** after the 10-record benchmark plus evidence workflow.
- Script timings on the GitHub runner: default database initialization 90.56 ms; average add 48.44 ms; average search 11.90 ms; SQLite integrity `ok`.
- Per-process peak working set and CPU utilization are not sampled by this script. These timings are smoke measurements only, not reference-PC performance claims.

### Earlier test-harness correction

Run `50086030143` had already passed format, 15 tests, Clippy, and release compilation. Its final script assertion expected a Rust debug-field name instead of the CLI's public `support=refuted` format. The assertion was corrected, and run `50086114087` passed the complete workflow.

## Run 50088596675 — WAL-safe backup success

Commit: `9256561d36c5c4e603e14ce7de2da5d85b60483c15f29a3ccdce317ae58830e3`

- Strict formatting check passed.
- Unit tests: **17 passed, 0 failed**.
- Clippy passed with `-D warnings`.
- Windows x86-64 release build passed.
- Full PowerShell validation passed, including the evidence-gated workflow and the new online backup checks.
- Backup operation used rusqlite 0.32.1's SQLite online backup API against the live WAL database.
- Created a verified standalone backup of **86,016 bytes**. The test opened the snapshot, checked schema v2, SQLite integrity, FTS5, and foreign keys, and recovered the refuted claim with its evidence state.
- Snapshot test wrote another record to the live source after backup and confirmed that the later record was absent from the earlier backup.
- Existing-destination test confirmed that a refused backup attempt left the pre-existing file unchanged.
- Validation report: 10 benchmark records; average add **56.27 ms**; average search **8.56 ms**; SQLite integrity `ok`; explicit database size **94,208 bytes**.
- Windows executable size: **2,704,384 bytes** (about 2.58 MiB).
- Runner: Windows Server 2025, AMD EPYC 9V74, 15.99 GB visible RAM, Microsoft Hyper-V Video. This is not the reference H81M-CT / i3-4170 PC.
- Per-process peak working set and CPU utilization are not measured by the current validation script.

### What the backup result proves

The backup file is a consistent, self-contained point-in-time snapshot produced through SQLite, not a direct copy of the main database file. Schema, FTS5 availability, SQLite integrity, foreign keys, claim state, evidence links, and the snapshot boundary were validated.

Restore and portable JSONL export/import are **not implemented yet**; they remain separate gates.

## Run 50093615151 — validated restore-to-new-path success

Commit: `95b8a21bfa88af4d11c71c851e50da6997f2bbb46a1083774b767a12d70f25bb`

- Strict formatting check passed.
- Unit tests: **19 passed, 0 failed**.
- Clippy passed with `-D warnings`.
- Windows x86-64 release build passed.
- Full PowerShell validation passed, including evidence-gated retrieval, WAL-safe backup, restore to a new database path, restored-database `doctor`, history preservation, snapshot boundary, and refusal to overwrite existing backup/restore destinations.
- The restore operation opened the backup read-only, validated schema v2, SQLite integrity, FTS5, and foreign keys, then created and verified a new standalone database.
- The restored database preserved the claim in `refuted` state and its evidence history; a record written to the live database after the backup was absent from both backup and restored database.
- Verified backup size: **86,016 bytes**. Restored database size: **86,016 bytes**. Live validation database size: **94,208 bytes**. SQLite integrity: `ok`.
- Validation report: 10 benchmark records; average add **39.03 ms**; average search **7.40 ms** (range 6.68–8.74 ms); doctor duration 8.01 ms; default-path initialization 78.79 ms.
- Windows executable size: **2,737,664 bytes** (about 2.61 MiB).
- Runner: Windows Server 2025, AMD EPYC 9V45 (runner exposes 2 cores / 4 logical processors), 15.99 GB visible RAM, Microsoft Hyper-V Video. **This is a GitHub-hosted runner, not the reference H81M-CT / i3-4170 PC.**
- Per-process peak working set and CPU utilization were not sampled.

### Restore scope

This release restores only to a **new path**. It does not replace the active/default database. That restriction is intentional until PRIMUS can guarantee every connection is closed, WAL/SHM state is handled, and a pre-restore recovery copy is preserved.

## Run 50096629767 — portable JSONL export/import success

Commit: `93158ef8f8df9594f16bb2553a5a24577a355c015f46f705ce89716f5a5b13a0`

- Strict formatting check passed.
- Unit tests: **23 passed, 0 failed**, including SHA-256 standard test vectors, full JSONL round-trip, tamper detection, and destination overwrite refusal.
- Clippy passed with `-D warnings`.
- Windows x86-64 release build passed.
- Full PowerShell validation passed: evidence lifecycle; WAL-safe backup; restore to a new database; JSONL export/import; imported-state checks; tampered-file rejection; existing-destination refusal; and rejection of global `--db` with import.
- JSONL export size: **13,209 bytes**.
- Imported database size: **94,208 bytes**; SQLite integrity: `ok`.
- Imported claim remained `refuted`; answer-safe search continued to abstain; evidence records and the post-backup live record were preserved by JSONL export/import.
- Modified entity text with unchanged footer digest was rejected; no database was created from the tampered file.
- The runner report also confirms: 10 benchmark records; average add **31.05 ms**; average search **7.45 ms** (range 7.28–8.06 ms); doctor **7.69 ms**; default-path initialization **65.56 ms**; main validation database **94,208 bytes**.
- Executable size: **3,115,008 bytes** (about 2.97 MiB).
- Runner: Windows Server 2025, AMD EPYC 9V45 (2 cores / 4 logical processors visible), 15.99 GB RAM, Microsoft Hyper-V Video. **This is a GitHub-hosted runner, not the reference H81M-CT / i3-4170 PC.**
- Per-process peak working set and CPU utilization remain unmeasured.

### Portable JSONL scope

The import/export format preserves schema migrations, knowledge row IDs and IDs, legacy fields, support/lifecycle states, evidence metadata and trust, claim/evidence links, supersession relationships, timestamps, and audit history. Import validates format version, exact record counts, raw-line SHA-256, supported enums, duplicate IDs, reference integrity, supersession cycles, and claim/evidence-state consistency before the transaction. It rebuilds FTS5 and verifies SQLite integrity and foreign keys before publishing a new database.

The checksum detects accidental or unsophisticated file modification; it does **not** authenticate the exporter or prove that imported sources are true. Import always creates a new database path and refuses to overwrite an existing destination.

## Run 50101805796 — FTS5 integrity and repair success

Commit: `06ee9e11ff46fdd141e79b61a0645aff22d33a353cf98c1aa39d79405db9f9b9`

- Strict formatting passed.
- Unit tests: **30 passed, 0 failed**.
- Clippy passed with `-D warnings`.
- Windows x86-64 release build passed.
- Full PowerShell validation passed, including evidence lifecycle, backup/restore, JSONL export/import, tamper rejection, and the new `rebuild-fts` CLI command followed by `doctor`.
- FTS5 external-content integrity verification compared the index to canonical `knowledge` content. A dedicated unit test deliberately ran the FTS5 `delete-all` command, verified that the stale index was detected, rebuilt it, and confirmed the original claim became searchable again.
- `doctor`, backup verification, and JSONL-import verification now check FTS5 consistency. JSONL import rebuilds the derived index before publishing the destination.
- Executable size: **3,133,952 bytes** (about 2.99 MiB).
- Runner metrics: default-path initialization **99.29 ms**; average add **50.77 ms**; average search **14.84 ms** (range 12.43–19.50 ms); `doctor` **13.15 ms**; temporary database **94,208 bytes**.
- Backup: 86,016 bytes. JSONL export: 13,209 bytes. Imported database: 94,208 bytes. SQLite integrity: `ok`.
- Runner: Windows Server 2025, AMD EPYC 7763 (2 cores / 4 logical processors visible), 15.99 GB RAM, Microsoft Hyper-V Video. **This is a GitHub-hosted runner, not the H81M-CT / i3-4170 reference PC.**
- Per-process peak working set and CPU utilization were not sampled.

## Run 50107914680 — PRIMUS-LAB-001 model-free transfer smoke

Commit: `b4fd1f57259b10f3412b0a22486c7853eee6c76f61a1c6a330558cc3bbc3bd5c`

- Strict Rust formatting passed.
- Rust unit tests: **30 passed, 0 failed**.
- LAB-001 Python simulator tests: **14 passed, 0 failed**.
- Clippy passed with `-D warnings`; Windows x86-64 release build passed.
- Full PowerShell validation passed; the LAB-001 smoke runner completed and uploaded its result artifact.
- Each of the five policy profiles was isolated, exported to JSONL, imported into a fresh database, checked with `doctor`, and queried after restart.
- Smoke split: 4 training and 6 held-out tasks per family (8 training, 12 held-out total), one seed (`4201`).
- Held-out success: B0 no-memory **6/12**; B1 recent context **0/12**; B2 raw episode retrieval **0/12**; B3 unguarded abstract procedure **6/12**; B4 selective procedure **8/12**.
- Paired negative transfer: B1 **6**; B2 **6**; B3 **2**; B4 **0**. The raw episode controls retained task-specific references and did not parameterize them for new tasks. The unguarded B3 procedure caused two regressions; B4 rejected out-of-scope use.
- B4 achieved **100% applicability precision/recall** and **100% abstention precision/recall** in this declared smoke set, with six out-of-scope cases rejected and zero action-budget violations.
- B4 improved two recovery tasks over B0 and had no paired regression. This is a small simulator-only signal, not statistical proof or evidence of general autonomous learning.
- CI ran on a GitHub-hosted Windows runner, not the H81M-CT / i3-4170 reference PC.

The full 20-training/20-held-out-per-family pilot across multiple seeds remains pending. See `docs/LAB_001_RUNBOOK.md` and `docs/EVALUATION_PLAN.md` for protocol and interpretation limits.
## Run 50110705731 — PRIMUS-LAB-001 v0.3 seed-sensitive smoke

Commit: `1c7f064f89b67a1cbaa98d055327486ee074b6205fb9e6adae4b1df5bb962304`

- Strict Rust formatting passed; Rust unit tests: **30 passed, 0 failed**.
- LAB-001 Python simulator tests: **15 passed, 0 failed**.
- Clippy, Windows x86-64 release build, full PowerShell validation, and the model-free five-policy smoke all passed.
- Seed 4201 generated an explicit scenario offset of 1 modulo 3. The generator now varies the held-out scenario assignment by seed, not only task-reference values.
- The smoke result remained B0 **6/12**, B1 **0/12**, B2 **0/12**, B3 **6/12**, and B4 **8/12**. B3 had two paired negative-transfer cases; B4 had none, and retained 100% applicability/abstention precision and recall in this 12-task split.
- Every profile was exported to JSONL, imported into a fresh database, checked with `doctor`, and queried after restart.
- The run used a GitHub-hosted Windows runner, not the H81M-CT / i3-4170 reference PC.

The workflow has an opt-in full pilot: 20 training and 20 held-out tasks per family across seeds `4201`, `20261217`, and `8675309`. It is triggered through the `workflow_dispatch` input `run_full_lab001=true`; this full experiment has not yet been executed.
## Run 50114382726 — LAB-001 three-seed full pilot

Commit: `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`

- Strict Rust formatting passed.
- Rust unit tests: **30 passed, 0 failed**.
- LAB-001 Python simulator tests: **15 passed, 0 failed**.
- Clippy, Windows x86-64 release build, and the full three-seed pilot passed.
- Seeds: `4201`, `20261217`, and `8675309`; each used 20 training and 20 held-out tasks per family.
- Totals: 120 training tasks, 120 held-out tasks, 600 baseline/task evaluations (five baselines for each held-out task).
- All five isolated profiles for each seed were exported, imported into new databases, checked with `doctor`, and queried after restart.
- Aggregate success: B0 **60/120 (50.0%)**; B1 **0/120**; B2 **0/120**; B3 **60/120 (50.0%)**; B4 **80/120 (66.7%)**.
- Per-family: B0 order flow **40/60**, recovery **20/60**; B4 order flow **40/60**, recovery **40/60**. All 20 additional B4 successes were recovery tasks.
- B4 improved 7, 6, and 7 tasks over B0 in the three seeds, with **zero paired regressions**. Its applicability and abstention precision/recall were each **100%** against the simulator's hand-coded scope labels; action-budget violations were zero.
- B3 produced 20 paired negative-transfer cases, balanced by 20 gains; B1 and B2 each produced 60 paired regressions because raw task references were not parameterized to new tasks.
- The runner used deterministic oracle demonstrations and hand-specified procedure abstraction/applicability rules. This is not proof of autonomous procedure discovery or generalized learning. The scenario generator varies held-out placement by seed; the three seeds are not independent real-world datasets.
- GitHub-hosted Windows runner only. This does not measure the H81M-CT / i3-4170 reference PC.

Full seed-level summaries, paired changes, profile hashes, and interpretation boundaries are documented in `docs/LAB_001_MULTI_SEED_RESULTS.md`.

## Run 50118999695 — LAB-001 v0.4 conditional-branch multi-seed pilot

Commit: `d36cdad56a3085d1ae2d665739d330de51207bcd3197bebf4efda8aa7f9d340b`

- Strict Rust formatting passed.
- Rust unit tests: **30 passed, 0 failed**.
- LAB-001 Python tests: **15 passed, 0 failed**.
- Clippy passed with `-D warnings`; Windows x86-64 release build passed.
- Full Windows CLI validation, v0.4 smoke pilot, and the three-seed full development pilot all passed.
- Seeds: `4201`, `20261217`, `8675309`; each used 20 training and 20 held-out tasks per family.
- Totals: 120 training, 120 held-out, and 600 baseline/task evaluations.
- Every isolated profile was exported to JSONL, imported into a fresh database, checked with `doctor`, and queried after restart.
- Aggregate held-out success: B0 **60/120 (50.0%)**; B1 **0/120**; B2 **0/120**; B3 **40/120 (33.3%)**; B4 **100/120 (83.3%)**.
- Per-family: B0 order flow **40/60**, recovery **20/60**; B4 order flow **60/60**, recovery **40/60**. B4 added 20 successes in each family.
- B4 improved 13, 13, and 14 paired tasks over B0 across the three seeds, with **zero paired regressions**. All 100 supported procedure attempts selected a sequence that completed the simulator task; B4 abstained on all 20 unseen `missing_source` cases. Action-budget violations: zero.
- B3's latest/default branch succeeded on only 40/120 and created **60 paired negative-transfer cases**. B1/B2 each created 60 regressions because raw episodes retained old task references.
- Extracted branch keys were stable across all seeds: order flow `audit_required` (two branches; ignored `batch_size`); recovery `error_class` (two branches; ignored `record_count` and `recoverable`).
- Branch selection and applicability are evaluated against simulator-defined state/required actions. The extractor is a deterministic greedy heuristic; training uses oracle-generated successful demonstrations. This is not evidence of autonomous discovery or general real-world intelligence.
- Runner was GitHub-hosted Windows; it did not measure the H81M-CT / i3-4170 PC.

Complete seed-level tables, resource exports, profile digests, and interpretation limits are in `docs/LAB_001_V04_MULTI_SEED_RESULTS.md`.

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
