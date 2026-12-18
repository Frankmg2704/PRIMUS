# ADR-0021: Persistent local research worker execution

**Status:** Implemented and integrated into `develop` through PR #20; Windows CI-validated.  
**Date:** 2026-12-18  
**Depends on:** ADR-0011 bounded scheduler, ADR-0012 durable curiosity jobs, ADR-0019 deterministic question generation, ADR-0020 bounded local evidence research.

## Context

The local evidence engine can answer a bounded question, and the SQLite curiosity queue can persist, lease, cancel, recover, and finish jobs. The missing link is a worker that executes a leased job and stores its report without turning retrieved material into trusted memory.

## Decision

Add a one-job-at-a-time local research worker that:
1. leases the next queued job from an active persisted session using the existing atomic lease and budget reservation;
2. executes the ADR-0020 SQLite/FTS5 retrieval engine with a stricter worker profile (at most 8 query terms, 3 knowledge records, 1 evidence item per record, 800 record characters, 400 excerpt characters);
3. checks persisted cancellation between each FTS query and each result/evidence batch;
4. calculates actual resource use (queries, elapsed wall time, linked evidence; zero model calls);
5. stores a versioned JSON report in the leased job using the existing lease-token completion path;
6. applies the existing deadline, cancellation, cooldown, and budget reconciliation rules.

## Knowledge safety

A local retrieval report is not newly verified knowledge. Every report includes `commit_eligible: false`; completion must honor an explicit false value in result metadata. The worker never creates/updates knowledge, evidence, audit rows, claim support, or model weights. Existing candidate, untrusted, curated, and quarantined labels are preserved. No source is promoted or treated as authoritative merely because it matched FTS.

## Cancellation and failure behavior

- Cancellation is checked at bounded checkpoints; a cancellation request observed by the worker results in the persisted job finishing as cancelled.
- A stale lease token cannot complete a recovered or superseded job.
- Local retrieval errors finish the job as failed with a bounded error code; raw error text is not persisted.
- A report exceeding the existing 65,536-byte persistence limit is rejected and the job is failed.
- One worker call processes at most one job. No background polling or automatic retry is introduced.

## Capability boundary

Only local SQLite/FTS5 is accessible. No HTTP, browser, web search, model inference, shell, filesystem crawling, or external plugins. External research remains a separate capability requiring explicit user/host authorization.

## Validation

- A persisted queued job is leased, executed, and completed with a bounded report.
- The report retains evidence IDs, trust zone, and support state.
- Cancellation stops at query/result checkpoints and uses the durable cancellation state.
- No knowledge, evidence, or memory audit rows are created or modified.
- Local retrieval completion is never eligible for automatic knowledge commit.
- Empty queue and invalid worker limits are handled safely.
- Windows CI: format, full tests, Clippy, release build, CLI/desktop smoke, installer, and Qwen inference regression.

## Validation record

PR #20 passed Windows Rust format, full tests, Clippy, release build, CLI smoke/benchmark and LAB-001 model-free smoke; the installer GUI/package/install/launch/uninstall workflow and real Qwen inference/cross-session recall also passed. Worker tests verify lease execution, report persistence, cancellation checkpoints, resource caps, provenance retention, and unchanged knowledge/evidence/memory-audit row counts. No physical-PC test is claimed.

## Non-goals

This worker does not yet generate reflection snapshots, enqueue generated questions automatically, create a recurring background loop, request user approval, or use external sources. Session creation and candidate generation remain host-controlled until a separate orchestration/UI slice.
