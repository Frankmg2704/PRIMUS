# PRIMUS roadmap

**Updated:** 2026-12-17

**Initial product target:** local desktop PC application (Windows first; Linux where practical). Android/mobile is explicitly deferred until after a functional PC release.

**Reference PC:** H81M-CT, i3-4170, 8 GB RAM, Radeon R7 200 2 GB GDDR5, approximately 90 GB/s bandwidth (user-reported), no usable AI inference acceleration; CPU-only inference. **Initial LLM candidate:** Qwen3.5-0.8B GGUF Q4_K_M, CPU-first.  
**Rule:** A phase advances only when its exit criteria have evidence in the repository. Dates are not commitments; quality gates matter more than calendar estimates.

## Phase 0 — Research and foundations
**Status:** In progress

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
**Status:** Not started

- [ ] Rust desktop CLI builds in release mode on Windows.
- [ ] SQLite create/open/migrate/query works without loading any model.
- [ ] FTS5 exact/lexical retrieval works on representative Spanish/English data.
- [ ] Android target builds with NDK.
- [ ] Kotlin binding round-trip and cancellation are tested on an Android host or emulator.
- [ ] Release size, startup, idle RSS, query latency, and storage growth are captured.
- [ ] CI reproduces the build and automated tests.

**Exit criteria:** Rust recommendation either confirmed or replaced by a documented ADR backed by measurements.

## Phase 2 — Memory foundation
**Status:** Not started

- [ ] Versioned local schema and migrations.
- [ ] Episodic, semantic, procedural, and working memory semantics.
- [ ] Evidence provenance and epistemic state.
- [ ] FTS5 retrieval plus bounded ranking.
- [ ] Contradiction and supersession workflow.
- [ ] Export/backup/restore and database integrity checks.
- [ ] Deterministic test adapter and property-based tests where useful.

**Exit criteria:** persistence, recall, abstention, update, and contradiction tests pass.

## Phase 3 — First measurable learning loop
**Status:** Not started

- [ ] Select a small safe task environment.
- [ ] Record episodes, actions, and outcomes.
- [ ] Extract candidate procedures from repeated successful/failed attempts.
- [ ] Version and test procedure candidates.
- [ ] Compare performance with and without retained experience.
- [ ] Test held-out transfer and regression.
- [ ] Reject candidates that do not improve performance or reliability.

**Exit criteria:** reproducible evidence that retained experience improves at least one held-out task family without unacceptable regressions.

## Phase 4 — Curiosity and reflection
**Status:** Not started

- [ ] Create question/contradiction/failure candidate queue.
- [ ] Implement bounded expected-value scoring.
- [ ] Add budgets, cooldowns, duplicate suppression, and cancellation.
- [ ] Implement resumable reflection/consolidation job.
- [ ] Compare curiosity against simple baselines.
- [ ] Measure useful discoveries per CPU-second and per model call.
- [ ] Prove no runaway loop under adversarial/no-progress conditions.

**Exit criteria:** curiosity leads to measurable learning progress under enforced limits; reflection is auditable and idempotent.

## Phase 5 — Model adapters and applications
**Status:** Not started

- [ ] Stable model adapter interface and capability negotiation.
- [ ] Local inference adapter(s), beginning with Qwen3.5-0.8B through llama.cpp on CPU only.
- [ ] Benchmark 2K vs 4K context and 2 vs 4 CPU threads on reference hardware; verify Spanish quality and termination. No GPU-offload tasks for the reference PC.
- [ ] Optional embedding adapter with no mandatory download.
- [ ] CLI/debug interface.
- [ ] Consider Android or other platform reuse only after desktop release.
- [ ] Document model, storage, and memory requirements for users.

**Exit criteria:** at least two model backends can be substituted without migrating core memory or changing the learning domain model.

## Phase 6 — Hardening and public release
**Status:** Not started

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
