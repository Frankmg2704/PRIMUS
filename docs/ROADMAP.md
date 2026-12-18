# PRIMUS roadmap

**Updated:** 2026-12-18

**Initial product target:** local desktop PC application (Windows first; Linux where practical). Android/mobile is explicitly deferred until after a functional PC release.

**Reference PC:** H81M-CT, i3-4170, 8 GB RAM, Radeon R7 200 2 GB GDDR5, approximately 90 GB/s bandwidth (user-reported), no usable AI inference acceleration; CPU-only inference. **Initial LLM candidate:** Qwen3.5-0.8B GGUF Q4_K_M, CPU-only. An integrated test-candidate chat path now exists on `feature/qwen35-llama-integration`; actual GGUF inference and reference-PC resource validation remain open.  
**Rule:** A phase advances only when its exit criteria have evidence in the repository. Dates are not commitments; quality gates matter more than calendar estimates.

## Phase 0 — Research and foundations
**Status:** Foundation documented; implementation branch opened

- [x] Create repository identity and initial README.
- [x] Create persistent project state and instructions for future agents.
- [x] Review five relevant memory/agent projects at README/design level.
- [x] Review first scientific references for curiosity and long-term memory.
- [x] Compare Rust, Python, Kotlin, Go, C++, and TypeScript.
- [x] Record provisional core-language recommendation.
- [x] Draft modular architecture and evaluation principles.
- [x] Inspect selected source implementations, tests, and exact licenses in depth.
- [x] Expand study to continual learning, active learning, provenance, skill acquisition, and memory security.
- [x] Define first controlled PRIMUS learning task, baselines, metrics, and pilot holdout protocol.

**Exit criteria:** research log contains comparable evidence, limitations, license notes, and explicit choices; core domain model and safety requirements are reviewable.

## Phase 1 — Feasibility spike
**Status:** Strict Windows CI and CLI smoke test are green; only reference-PC measurements remain in this phase.

- [x] Rust desktop CLI builds in release mode on Windows CI.
- [x] SQLite create/open/migrate/query works without loading any model in Windows CI.
- [x] FTS5 lexical retrieval passes Spanish and English tests, including operator/punctuation inputs.
- [x] Persistence across database close/reopen passes in Windows CI.
- [x] Cargo.lock is committed and Rust checks use `--locked`.
- [x] Strict CI checks committed files without rewriting them and runs the CLI smoke test.
- [ ] Run the CLI on the reference PC and capture release size, startup, idle RSS, query latency, CPU, and storage growth.

**Exit criteria:** Rust recommendation either confirmed or replaced by a documented ADR backed by Windows desktop measurements.

## Phase 2 — Memory foundation
**Status:** Memory foundation, recovery, portability, FTS5 repair, and the three-seed model-free LAB-001 evaluation are validated in Windows CI; advanced memory auditing and broader learning research remain.

- [x] Implement schema v2 migration with conservative v1 state mapping and rollback tests.
- [x] Add first-class evidence records and claim/evidence relations.
- [x] Define claim support, object lifecycle, and evidence trust separately, including observed/captured/ingested timestamps.
- [x] Specify episodic, semantic, procedural, and working-memory contracts; implement the first tested evidence-backed claim slice.
- [x] FTS5 administrative retrieval and separate evidence-gated answer retrieval with bounded result count.
- [x] Contradiction, explicit refutation, and supersession workflow.
- [x] Pass Windows CI for WAL-safe online backup, snapshot consistency, integrity checks, and overwrite refusal.
- [x] Pass Windows CI for validated restore into a new staging path, including history preservation and overwrite refusal.
- [x] Implement and validate versioned JSONL export/import from [ADR-0008](DECISIONS/ADR-0008-portable-jsonl.md), preserving provenance, lifecycle, supersession, and audit history.
- [x] Add FTS5 external-content integrity verification to `doctor`, backup, and JSONL import; add tested `rebuild-fts` repair command.
- [x] Implement PRIMUS-LAB-001 deterministic, model-free simulator and CI smoke evaluation (see [ADR-0009](DECISIONS/ADR-0009-model-free-procedure-evaluation.md)); verify five baselines, JSONL restart persistence, applicability, abstention, and negative transfer.
- [x] Run the full 20-training/20-held-out tasks per-family pilot over seeds `4201`, `20261217`, and `8675309`; record paired transfer, per-family results and negative transfer in [LAB-001 results](LAB_001_MULTI_SEED_RESULTS.md).
- [ ] Define audit inspection/export beyond the portable JSONL archive.
- [ ] Add property-based and adversarial memory-poisoning tests.

**Exit criteria:** v1 data migrates without loss; claim support, lifecycle, and evidence trust remain separate; provenance and state transitions are auditable; default answer retrieval abstains on unsupported or conflicting claims; backup/restore/export/import round trips preserve history; FTS rebuild and integrity checks pass.

## Phase 3 — First measurable learning loop
**Status:** v0.3's original B0–B4 comparison remains intact. v0.4's two-family typed-graph lifecycle and separate C0–C4 classifier controls passed six family/seed persistent integrations and six 200-task blind holdouts in Windows CI; this is synthetic evidence only.

- [x] Select a small isolated typed task environment with two workflow families.
- [x] Record training episodes and outcomes through the PRIMUS memory CLI.
- [x] Derive scoped procedure candidates from repeated consistent successful training demonstrations.
- [x] Test procedure abstraction, task-reference parameterization, applicability and negative conditions.
- [x] Compare no-memory, recent-context, raw-episode, unguarded-procedure, and selective-procedure baselines.
- [x] Pass the reduced held-out smoke comparison and measure paired negative transfer.
- [x] Run the predeclared 20-train/20-held-out-per-family evaluation over three seeds and publish per-family paired results.
- [ ] Reject or revise procedure candidates that fail held-out acceptance criteria.
- [x] Extend v0.4 to a structurally distinct `incident_flow` family and validate the complete Rust/SQLite candidate, contradiction, revision, JSONL restart, and integrity lifecycle over three seeds per family.
- [x] Compare separate C0–C4 classifier controls over six 200-task blind holdouts; C4 achieved 100% precision/recall with zero false positives. Preserve the original v0.3 B0–B4 definitions unchanged.
- [ ] Extend adversarial memory-poisoning tests through persisted evidence, restart, retrieval, and selective repair.

**Scoped simulator exit criterion met:** retained experience improved recovery in all three seeds with no paired regression in order flow. This does not establish generalization beyond the declared simulator or autonomous procedure discovery.
## Phase 4 — Curiosity and reflection
**Status:** The bounded scheduler, durable curiosity sessions/jobs, read-only reflection proposals, deterministic question generation (PR #18), bounded local evidence retrieval (PR #19), and persistent local research worker (PR #20) are integrated into `develop`. PR #11 added SQLite schema v4, append-only decision events, backup/restore and JSONL v3 compatibility. The worker leases at most one job per call, enforces resource caps, polls persisted cancellation, preserves evidence provenance, and stores reports as explicitly ineligible for knowledge promotion. External research, model calls, background polling, and automatic retries remain disabled. Manual desktop acceptance remains open.

- [x] Add a bounded candidate queue, expected-value scoring, duplicate suppression, cooldowns, queue/depth/deadline/session limits, multi-dimensional budget reservation, pause/resume and cooperative cancellation.
- [x] Compare the scheduler against FIFO, deterministic-random, uncertainty-only and user-priority-first over 100 synthetic seeds; it beat the strongest baseline in 100/100 seeds. See [benchmark protocol and results](CURIOSITY_RANKING_BENCHMARK.md).
- [x] Add SQLite-backed job checkpoints, idempotency, crash recovery, audit, backup and JSONL support.
- [x] Add a user-mediated ResearchRequest handoff with pending/supplied/declined/expired states and expiry.
- [x] Persist request state and append-only decisions in SQLite schema v4; preserve them in JSONL v3, backup and restore; validate legacy imports and tamper resistance.
- [x] Prototype deterministic read-only reflection proposals for evidence gaps, contradictions, candidate procedures, aged curated evidence and exact duplicates.
- [x] Add a CLI/desktop queue for pending user requests and a bounded response-intake action. Supplied text remains explicitly untrusted and separate from curated evidence until reviewed.
- [ ] Complete manual interactive Windows acceptance of the request queue and response handoff.
- [x] Generate bounded deterministic candidate questions from evidence gaps, contradictions, stale claims, procedure uncertainty and repeated explicit failures (PR #18; integrated into `develop`).
- [x] Implement bounded local evidence retrieval over SQLite/FTS5 with provenance, trust-zone preservation, output limits and truncation reporting (PR #19).
- [x] Execute persisted local research jobs with atomic leases, cancellation checkpoints, budget reconciliation and reports explicitly ineligible for knowledge promotion (PR #20).
- [ ] Orchestrate reflection → deterministic question generation → idempotent enqueue → one local worker execution under an explicit host/session trigger; no background loop by default.
- [ ] Design optional external-source adapters behind explicit capability/permission gates; network and model access remain disabled by default.
- [ ] Implement resumable reflection/consolidation with evidence-gated proposals.
- [ ] Measure useful discoveries per CPU-second and per model call, and test no-progress/runaway conditions.

**Exit criteria:** curiosity leads to measurable learning progress under enforced limits; user decisions and their provenance are auditable and idempotent; reflection is evidence-gated.
## Phase 5 — Model adapters and applications
**Status:** First Qwen3.5 CLI integration, Windows desktop shell, and bounded multi-delivery long-form responses are implemented and Windows CI-validated; reference-PC inference and interactive desktop acceptance remain open.

- [x] Add an initial `primus chat --model` path that manages a pinned llama.cpp CPU companion process.
- [x] Enforce CPU-only runtime settings and loopback-only server binding.
- [x] Persist chat turns as unverified episodes and use only evidence-approved claims as trusted memory context.
- [x] Implement model-independent long-form response delivery: approximately 400 words per delivery, 1,200 words total by default, configurable limits, continuation without repetition, reliable completion detection, progressive display, and cancellation. Use compact continuation state rather than resending the full transcript (PR #17; squash commit `fbead5d`).
- [ ] Define a stable, replaceable model adapter contract and capability negotiation.
- [ ] Load Qwen3.5-0.8B Q4_K_M and verify a real response on H81M-CT / i3-4170 / 8 GB.
- [ ] Benchmark 2K vs 4K context and 2 vs 4 CPU threads on reference hardware; record startup, token speed, CPU/RAM and thermal behaviour. No GPU offload.
- [ ] Add automated model-backed integration smoke tests when a reproducible, size-bounded test fixture is available.
- [ ] Optional embedding adapter with no mandatory download.
- [ ] Desktop GUI after the CLI/model path is validated.
- [ ] Consider Android or other platform reuse only after desktop release.
- [ ] Document stable model, storage, and memory requirements for users.

**Exit criteria:** at least two model backends can be substituted without migrating core memory or changing the learning domain model.

## Phase 6 — Hardening and public release
**Status:** Planned after the first working vertical slice

- [ ] Threat model and permission boundaries.
- [ ] Fuzz/property tests and failure recovery.
- [ ] Migration, backup, restore, and data export documentation.
- [ ] Offline verification and dependency audit.
- [ ] Hardware/resource matrix.
- [ ] License selection and contribution policy.
- [ ] Reproducible release build and versioned evaluation report.

**Exit criteria:** a user can install, run, inspect, back up, stop, and verify PRIMUS without a paid service or a mandatory cloud account.

## Always-on quality gates

- Every behavior claim has a test.
- Every persistent knowledge item has traceable provenance or is explicitly marked as unsupported/provisional.
- A failure or unknown must not be silently converted into a confident answer.
- No uncontrolled background work, network action, or unbounded model calls.
- Keep main branch stable and maintain a current `PROJECT_STATE.md`.
