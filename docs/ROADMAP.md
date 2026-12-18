# PRIMUS roadmap

**Updated:** 2026-12-18

**Initial product target:** local desktop PC application (Windows first; Linux where practical). Android/mobile is explicitly deferred until after a functional PC release.

**Reference PC:** H81M-CT, i3-4170, 8 GB RAM, Radeon R7 200 2 GB GDDR5, approximately 90 GB/s bandwidth (user-reported), no usable AI inference acceleration; CPU-only inference. **Initial LLM candidate:** Qwen3.5-0.8B GGUF Q4_K_M, CPU-only; a managed llama.cpp chat candidate is implemented and CI-packaged, but real inference on the reference PC is not yet measured.  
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
**Status:** Three-seed model-free evaluation completed. B4 showed repeatable scoped improvement in recovery with no regression in order flow; autonomous learning is not established.

- [x] Select a small isolated typed task environment with two workflow families.
- [x] Record training episodes and outcomes through the PRIMUS memory CLI.
- [x] Derive scoped procedure candidates from repeated consistent successful training demonstrations.
- [x] Test procedure abstraction, task-reference parameterization, applicability and negative conditions.
- [x] Compare no-memory, recent-context, raw-episode, unguarded-procedure, and selective-procedure baselines.
- [x] Pass the reduced held-out smoke comparison and measure paired negative transfer.
- [x] Run the predeclared 20-train/20-held-out-per-family evaluation over three seeds and publish per-family paired results.
- [ ] Reject or revise procedure candidates that fail held-out acceptance criteria.

**Scoped simulator exit criterion met:** retained experience improved recovery in all three seeds with no paired regression in order flow. This does not establish generalization beyond the declared simulator or autonomous procedure discovery.
### LAB-001 v0.4 — typed graphs and persistent procedures

**Status:** Implemented as an isolated simulator experiment and integrated with the real Rust/SQLite memory CLI. Both `order_flow` and the structurally distinct `incident_flow` family passed the full Rust/SQLite persistent lifecycle across three seeds each in Windows CI run [50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005). The next evaluation layer adds separate C0–C4 classifier controls and adversarial tests; these controls do not redefine the original v0.3 B0–B4 baselines.

- [x] Replace linear task recipes with typed dependency graphs and observable branch conditions.
- [x] Test multiple typed parameter slots and unseen values.
- [x] Train a deterministic applicability tree on positive and negative examples; abstain on missing, unseen, and conflicting inputs.
- [x] Separate candidate proposal, validation, promotion, and read-only blind holdout evaluation.
- [x] Exercise stale, contradictory, revised, and superseded procedure versions through the real memory CLI.
- [x] Verify JSONL export/import, restart retrieval, evidence history, and SQLite/FTS5 integrity.
- [x] Complete three-seed persistent integration and inspect per-seed reports (run 50275322002; see [CI artifact](https://github.com/Frankmg2704/PRIMUS/actions/runs/50275322002)).
- [x] Add the first simulator-level slice of a second structurally distinct task family (`incident_flow`), with distinct dependency structure, typed parameters, and observable forensic branch; persistent integration and broader variants remain open.
- [x] Complete persistent integration for both task families across seeds `4201`, `20261217`, and `8675309` (six independent runs; [CI run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005)).
- [x] Complete the predeclared C0–C4 classifier-control comparison across six blind holdouts (1,200 tasks total; [run 50281299148](https://github.com/Frankmg2704/PRIMUS/actions/runs/50281299148)); original v0.3 B0–B4 definitions remain unchanged.
- [x] Pass simulator-level noisy, incomplete, contradictory, missing-field, stale-schema, and out-of-distribution tests in the same CI run.
- [ ] Extend adversarial poisoning and recovery checks into the persistent evidence lifecycle.

## Phase 4 — Curiosity and reflection
**Status:** Not implemented; the v0.4 procedure lifecycle now supplies a base for later bounded learning.

- [ ] Create question/contradiction/failure candidate queue.
- [ ] Implement bounded expected-value scoring.
- [ ] Add budgets, cooldowns, duplicate suppression, and cancellation.
- [ ] Implement resumable reflection/consolidation job.
- [ ] Compare curiosity against simple baselines.
- [ ] Measure useful discoveries per CPU-second and per model call.
- [ ] Prove no runaway loop under adversarial/no-progress conditions.

**Exit criteria:** curiosity leads to measurable learning progress under enforced limits; reflection is auditable and idempotent.

## Phase 5 — Model adapters and applications
**Status:** First Qwen3.5/llama.cpp Windows CPU chat candidate is CI-validated; reference-PC model inference and a replaceable adapter contract remain open.

- [ ] Verify actual Qwen3.5-0.8B Q4_K_M model loading and Spanish generation on the reference PC.
- [ ] Measure startup, tokens/second, peak RAM, CPU responsiveness, thermal behavior, 2K vs 4K context, and 2 vs 4 CPU threads. No GPU offload.
- [ ] Define a stable model-independent adapter interface and capability negotiation; current Qwen path is a first backend-specific implementation.
- [ ] Add and validate a second replaceable local model backend without changing the memory domain model.
- [ ] Optional embedding adapter with no mandatory download.
- [ ] CLI/debug interface.
- [ ] Consider Android or other platform reuse only after desktop release.
- [ ] Document model, storage, and memory requirements for users.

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


## LAB-001 v0.4 implementation checkpoint

**Branch:** `feature/lab001-v04-typed-graph`  
**Status:** Typed-graph simulator and Rust/SQLite evidence-lifecycle integration passed three-seed Windows CI run [50275322002](https://github.com/Frankmg2704/PRIMUS/actions/runs/50275322002). Per-seed reports were inspected; see the run artifact. A second simulator-level task family (`incident_flow`) has since been added and is covered by unit tests, but its persistent integration and baseline comparison are not yet complete.

- [x] Typed task graphs with independent branches and observable conditional audit branch.
- [x] Multi-slot typed parameter abstraction and rebinding to unseen identifiers/values.
- [x] Generic deterministic applicability tree trained on positive and negative examples.
- [x] Conservative abstention on missing, unseen, and contradictory feature examples.
- [x] Candidate → validation → promotion gate and read-only blind holdout measurement.
- [x] Persist candidate procedures and validation evidence through the real Rust/SQLite CLI.
- [x] Verify candidate abstention, curated validation evidence, contradiction/refutation, revision and supersession through the real CLI.
- [x] Verify JSONL export/import, restart persistence, evidence history, and SQLite/FTS5 integrity.
- [x] Complete the three-seed persistent integration run and review all archived reports (run 50275322002).
- [x] Add an initial second structurally distinct simulator family (`incident_flow`); extend it with persistent integration and further structural variants.
- [ ] Compare against preserved B0–B4 baselines over predeclared multi-seed blind holdouts.
- [ ] Test candidate rejection/revision under noisy, incomplete, contradictory and out-of-distribution training sets.
