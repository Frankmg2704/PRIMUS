# PRIMUS — persistent project state

**Tagline:** Autonomous Learning Intelligence  
**Subheading:** Persistent memory · Curiosity · Self-improvement  
**Repository:** https://github.com/Frankmg2704/PRIMUS  
**State last updated:** 2026-12-18  
**Current work branch:** `feature/curiosity-cycle-orchestration`  
**Validated memory-core baseline:** `stable/v0.1.0-memory-core`  
**Memory implementation branch:** `prototype/desktop-core`  
**Integration branch:** `develop` (staged consolidation; only validated work is merged here)  
**Main branch:** `main` (release-only; keep stable)

> This file is the project's durable working memory. Read it at the start of every new work session. Update it before ending a meaningful task. Conversation history is not the source of truth.

## 0. Current integration checkpoint — 2026-12-18

**Integrated branch:** `develop` contains desktop controls/installer, deterministic backend memory capture, conversational recall/provenance, durable request-only curiosity, bounded progressive chat responses (PR #17), deterministic curiosity-question generation (PR #18), bounded local evidence retrieval (PR #19), and a persistent local research worker with cancellation/budget reconciliation (PR #20). `main` remains untouched and release-only.

### Conversational memory / retrieval

- Each user/assistant exchange is persisted by the Rust backend as a provisional, unverified SQLite episode. Qwen does not write to SQLite; the backend retrieves relevant episodes and supplies them in the model context.
- Retrieval prioritizes exact alphanumeric identifiers and searches meaningful terms individually through FTS5.
- Explicit referential questions such as “¿Eso ya lo hablamos?” receive up to three recent episodes.
- When there is no lexical match, at most two recent episodes are supplied as low-confidence candidates; Qwen is instructed not to force a relationship.
- Explicit remember commands are deterministic backend operations. Rust extracts the user value, persists the full exchange and confirms only after SQLite succeeds. Recall questions are not misclassified as save commands.
- When Qwen repeats an exact identifier found in retrieved episodic context, the backend attributes it to the prior conversation and says that recall does not establish truth, verification or uniqueness.
- This is bounded lexical/temporal recall, not a semantic index over the full archive. Older discussions with no lexical overlap and outside the recent-candidate window may still be missed.

### Curiosity and durable user handoff

- Curiosity generates bounded deterministic question candidates from reflection signals and repeated explicit failures (PR #18), can search local SQLite/FTS5 evidence with provenance (PR #19), and can execute one persisted local research job per worker call with lease ownership, cancellation checkpoints, budget reconciliation and append-only job events (PR #20). Reports remain untrusted retrieval output and explicitly ineligible for knowledge promotion. No external browser, HTTP, web search, shell, or plugin capability is enabled.
- \`ResearchRequest\` is now durable in SQLite schema v4 through PR #11 (squash merge commit \`de08cbc5c5804e2bed033af0bca64184c1b73cc3ddd5515b4bccd6f287de2115\`).
- Each request stores its candidate, question, rationale, creation/expiry, current status, update timestamp and version.
- State transitions are terminal and auditable: \`pending -> supplied | declined | expired\`. Request identity/content cannot be rewritten, request/event rows cannot be deleted, and decision events cannot be updated.
- Expiry is materialized at the inclusive boundary \`now_ms >= expires_at_ms\`; time is supplied by the caller, not by a background timer.
- Identical creation retries are idempotent; reusing an ID with different content is rejected.
- SQLite backup/restore includes request rows and their append-only event history.
- Portable JSONL is now format v3/schema v4. Imports of legacy JSONL v1/schema2 and v2/schema3 remain supported and are upgraded with audited migrations.
- JSONL import checks request/event state, actor provenance and ordering, and rejects forged state/actor changes even if the digest is recomputed.
- A \`supplied\` status records that the user says they supplied information; it does **not** accept a document, parse it, promote it to trusted evidence, or make its content factually approved.

### Desktop / installer

- **Detener modelo** requests graceful CLI shutdown, waits a bounded interval and falls back to process-tree termination only if needed.
- Threads, context and model selection are re-enabled after stopping the model.
- Windows GUI and Inno Setup package the PRIMUS core and pinned CPU llama.cpp runtime; CI performs GUI smoke and silent install/launch/uninstall.

### Validation evidence

- **PR #8** integrated desktop stop/restart, installer, episodic recall and deterministic memory capture into \`develop\`.
- **PR #9** integrated deterministic provenance attribution for recalled identifiers into \`develop\`.
- **PR #11** integrated durable ResearchRequest persistence, schema v4 and JSONL v3.
- PR #11 Rust CI run [50348193152](https://github.com/Frankmg2704/PRIMUS/actions/runs/50348193152) passed formatting, the full Rust test suite, Clippy, release build, Windows CLI smoke/benchmark, LAB-001 simulator and model-free smoke pilot. The optional full multi-seed pilot was skipped.
- PR #11 Windows installer run [50348193067](https://github.com/Frankmg2704/PRIMUS/actions/runs/50348193067) passed its Rust gate, GUI build/smoke, llama.cpp payload, Inno Setup compile, install/launch/uninstall and artifact upload. Qwen inference was skipped on this PR because it changed curiosity persistence, not the chat adapter.
- PR #11 installer artifact: \`primus-windows-desktop-installer\`, artifact [17250945292](https://github.com/Frankmg2704/PRIMUS/actions/runs/50347154240/artifacts/17250945292), approximately 14.24 MB.
- Post-merge Rust and Windows workflows were triggered for merge commit \`de08cbc5...\`; refresh workflow runs before claiming the post-merge rerun is complete.

### Remaining work and manual acceptance

- ResearchRequest has model-independent durable persistence, CLI list/show/supply/decline commands, and a Windows desktop queue. Supplied responses are capped at 8,000 bytes/5,000 characters and retained in append-only request history as untrusted text; they are not parsed, promoted, or added to answerable memory.
- The CLI tests verify that a supplied response is visible in request history with `trust_state=untrusted` and that no knowledge row is created. Manual interactive desktop acceptance remains pending.
- No background expiry worker exists by design; requests become expired when a read/list or explicit expiry call materializes the deadline.
- Manual PC tests remain: stop/restart and change context/threads, stop during/after generation, use the request queue/response handoff, close/reopen packaged PRIMUS and recall episodes, and measure CPU/RAM on the reference H81M-CT / i3-4170 / 8 GB system.
- Next: implement a host-controlled curiosity cycle that runs read-only reflection → bounded question generation → idempotent enqueue → at most one local worker execution. Do not add background polling or external capabilities. External research remains disabled unless separately authorized. Do not promote to `main` without explicit release approval.


### Latest verified integration — PR #20 (2026-12-18)

- PR #17 progressive long-form response delivery, PR #18 deterministic curiosity question generation, PR #19 bounded local evidence retrieval, and PR #20 persisted local research worker are integrated into `develop`; `main` remains untouched.
- PR #18 merge commit: `7dae77cb1aa4f4c038e29788963b8666f86541fbe6cf2a804d87a82553f0c659`.
- PR #19 local research engine merge commit: `3cafd985d8f02426621d82b009db9b0d0cf0712ddec8dad539bf497ef09e376c`.
- PR #20 persistent worker merge commit: `2361a26b78188a85a24e08941a7397a9749b9b2fc35cabc2121683122f313dc3`.
- PR #19 validation: Windows Rust format/tests/Clippy/release/CLI smoke and installer workflows passed.
- PR #20 validation on head `372c1b3c133b08f80bae5d16052a374b4e3cd1f7a9f36ad3f0ba06a0b863ceeb`: Windows Rust format/full tests/Clippy/release/CLI smoke/benchmark/LAB-001 simulator/model-free smoke passed; installer GUI/package/install/launch/uninstall passed; real Qwen inference and cross-session recall passed.
- The optional full multi-seed LAB-001 run was skipped. Manual visual acceptance and reference-PC resource measurements remain pending; CI results are not target-PC performance measurements.
- ADR-0019–ADR-0021 record the integrated curiosity pipeline components. The local worker is bounded and read-only with respect to knowledge/evidence; it only persists the job report and scheduler events. It does not invoke models or external capabilities, and it cannot promote retrieved content.

## 1. Mission

Build an open-source, lightweight, local-first and model-independent architecture that can accumulate knowledge and improve its future behavior from evidence and evaluated experience, without requiring model fine-tuning.

PRIMUS must go beyond saving conversations. It should:
- retain useful facts, episodes, skills/procedures, provenance, and unresolved questions;
- notice meaningful gaps, uncertainty, contradictions, and opportunities to improve;
- investigate within explicit time, compute, storage, and permission budgets;
- turn reliable observations and task outcomes into reusable knowledge or procedures;
- test whether that knowledge is retained, retrieved, corrected, and transferred to new situations;
- revise or retire outdated knowledge without silently erasing its history;
- use replaceable model and inference backends, including small local models.

PRIMUS must not claim human-like consciousness, feelings, or desires. "Curiosity" means a measurable computational policy for selecting worthwhile information-gathering actions.

## 2. Initial product target — desktop PC only

**This is a binding scope decision (2026-12-17): PRIMUS v0/v1 is a local desktop-PC application.** It is intended to be launched and used from the user's PC, initially on Windows, with Linux compatibility considered where practical. It is not currently an Android app, phone assistant, or mobile-first library. Do not spend implementation effort on Android NDK, Kotlin bindings, mobile packaging, phone RAM limits, or battery optimization during the initial PC release. Keep interfaces portable where that costs little, but do not let hypothetical future platforms complicate the working PC product. Revisit Android/other platforms only after the desktop version is functional and validated.

Reference development machine reported by the user: H81M-CT motherboard, Intel Core i3-4170 (2 physical cores / 4 threads, 3.70 GHz, AVX2), 8 GB RAM, AMD Radeon R7 200-series, 2 GB GDDR5 VRAM, approximately 90 GB/s memory bandwidth (user-reported), and no usable AI-inference acceleration in this setup; Windows. Treat this as a useful initial test profile, not the only supported hardware. The first and only planned inference path for this PC is CPU-only; do not depend on or spend development effort on GPU acceleration. The exact Radeon R7 200 SKU is not identified from the reference photo; the user has confirmed that this card is not available for AI inference acceleration in this PC. Treat it as a display/graphics card only. Do not implement or benchmark GPU offload in v0/v1. Core memory, retrieval, budgets, and evaluation must also work without loading a model.

## 3. Non-negotiable principles

1. **Local-first and private by default.** Offline operation should remain possible for core memory and learning functions.
2. **Model-independent.** Do not bind core state or logic to a single model, vendor, prompt format, or inference runtime.
3. **Evidence-aware.** Store provenance and distinguish verified/corroborated claims, provisional claims, hypotheses, disputed claims, obsolete claims, and unknowns.
4. **Learning is measurable.** Saving or retrieving a fact is not sufficient proof of learning. Use holdout tasks to test whether prior experience improves later performance.
5. **Resource-bounded.** No infinite loops, unbounded memory growth, or always-on expensive inference. Idle CPU should approach zero unless a user has enabled a bounded maintenance task.
6. **Safe autonomy.** Reading, proposing, and learning are separate from external actions. Side effects require policy authorization and, when appropriate, user approval.
7. **Modular, testable, inspectable.** A component should be replaceable without migrating the entire project.
8. **No mandatory fine-tuning.** Accumulation through external memory, procedures, retrieval, and policy adaptation is the initial learning path. Weight updates may be researched later as optional work.

## 4. Current verified repository state

- Public repository: `Frankmg2704/PRIMUS`.
- `main` contains the initial `README.md`.
- Initial README commit: `3ba62cc004b934f2d0652012f0ce841ff7d9876a8cd2fbc7fc559c46bb27ab5d`.
- Research branch created: `research/foundation`, based on that README commit.
- `research/foundation` contains research and architecture decisions. `prototype/desktop-core` is the active implementation branch.
- `prototype/desktop-core` contains the first Rust library/CLI feasibility implementation using SQLite and FTS5, plus a Windows GitHub Actions workflow.
- The first CI run (`50074083015`, commit `e3dbab5`) failed during checkout before any Rust checks. The workflow now checks out the event branch ref explicitly and fetches complete history.
- The first test execution exposed a shared SQLite initialization bug: `journal_mode=WAL` returns a row, so `pragma_update` raised `ExecuteReturnedResults`. It was corrected to read the pragma with `query_row`; a dedicated WAL/foreign-key test was added.
- Windows CI run `50077720177` completed successfully: Rust formatting, 9 unit tests, Clippy with `-D warnings`, and the release build all passed.
- Windows CI run `50078345734` repeated the green checks, generated the lockfile, and built a Windows x86-64 release executable. Its successful post-build step committed the canonical rustfmt output and `Cargo.lock` as `0bd1aa1`; the Windows executable was uploaded as the `primus-windows-x86_64` artifact.
- `Cargo.lock` is now tracked. Rust checks use `--locked`.
- Strict, non-mutating Windows CI run `50079376240` passed on commit `06e3056`: format check, 9/9 tests, Clippy with `-D warnings`, release build, and CLI smoke test.
- The CLI smoke test verified the default Windows path under `%LOCALAPPDATA%\PRIMUS\primus.db`, explicit database paths, init, add, Spanish FTS5 search, and `doctor` integrity.
- The run uploaded the Windows x86-64 executable artifact `primus-windows-x86_64`. The extracted executable is 2,433,536 bytes (about 2.32 MiB).
- The current CI workflow is read-only and checks already-formatted source with a committed `Cargo.lock`; it does not rewrite or commit source files.
- Windows CI run `50081361807` passed the reusable validation script, captured a JSON report, and uploaded a fresh executable. It ran on a GitHub-hosted AMD EPYC runner, not the reference PC: 10 records inserted, average add 26.76 ms, average search 8.08 ms, database 36,864 bytes, integrity `ok`, executable 2,433,536 bytes. These are CI smoke measurements only, not target-hardware benchmarks.
- The script validated the workflow but explicitly does not sample per-process peak working set or CPU utilization. Reference-PC profiling remains an owner-run step.
- ADR-0006 reconciles the inconsistent v1 status vocabulary and defines the safe v2 evidence/provenance migration.
- Schema-v2 implementation is now present on the branch: transactional v1→v2 migration; separate claim support/lifecycle and evidence trust enums; evidence records and claim/evidence links; audit events; source-family-based support/corroboration; explicit contest/refute and quarantine recomputation.
- The CLI now exposes `evidence-add`, `evidence-link`, `evidence-review`, `evidence-list`, `claim-refute`, and `answer-search`. Administrative `search` displays candidate/conflict warnings; `answer-search` only returns active supported/corroborated claims and abstains otherwise.
- The Rust library now contains 15 unit tests, including conservative migration, source-family independence, contradiction, quarantine, evidence-gated retrieval, and forced migration rollback. Windows CI run `50086114087` completed successfully: formatting, 15/15 tests, Clippy with `-D warnings`, release build, full evidence-gated CLI smoke test, validation report upload, and Windows executable upload all passed.
- The end-to-end test confirmed the full policy sequence: candidate abstains; untrusted evidence does not promote; reviewed curated support enables retrieval; curated contradiction makes the claim contested and blocks retrieval; explicit refutation remains inspectable. SQLite integrity passed.
- The validation artifact reports 2,651,136-byte executable, 86,016-byte test database, 48.44 ms average add, and 11.90 ms average search on a GitHub-hosted AMD EPYC 7763 runner with 15.99 GB RAM. These are not measurements of the reference i3-4170 PC. Per-process peak memory and CPU utilization remain unmeasured.
- The Windows validation script now exercises candidate → abstain → reviewed support → answer → contradiction → abstain → refutation/history, using temporary data.
- The WAL-safe `backup` CLI command is now validated in Windows CI run `50088596675`: 17/17 Rust tests, Clippy, release build, and the extended PowerShell smoke test all passed. It created an 86,016-byte standalone snapshot, verified schema/FTS/integrity/foreign keys, preserved evidence and refutation history, excluded writes made after the snapshot, and refused to overwrite an existing destination. Runner metrics are GitHub-hosted AMD EPYC measurements, not reference-PC performance.
- The first safe `restore` command is now validated in Windows CI run `50093615151`: 19/19 unit tests, Clippy, release build, full PowerShell smoke test, and artifact uploads all passed. Restore reads a v2 backup read-only, validates it, writes to a new destination through SQLite online backup, verifies the restored database, preserves refuted claim/evidence history, excludes post-snapshot writes, and refuses existing destinations. The final PowerShell script also verifies that `--db` is rejected with `restore` rather than silently ignored.
- Versioned JSONL export/import is now validated in Windows CI run `50096629767`: formatting, 23/23 tests, Clippy, release build, full Windows CLI smoke test, and both artifacts passed. The workflow exported 13,209 bytes and imported to a new 94,208-byte database, preserving claim IDs/rowids, evidence, support and lifecycle states, supersession, and audit history. It rebuilt FTS5, preserved refuted-history and abstention behavior, rejected a text-tampered JSONL file with a SHA-256 mismatch, refused existing destinations, and rejected `--db` with import.
- PRIMUS-LAB-001 three-seed development pilot completed in Windows CI run `50114382726` on commit `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`: three seeds, 20 training and 20 held-out tasks per family per seed (120 holdout total), 30 Rust tests, 15 Python tests, formatting, Clippy, release build, and all three pilots passed. B0=60/120; B3=60/120 with 20 paired negative-transfer cases; B4=80/120 with zero paired regressions. B4's entire 20-task gain was in synthetic recovery; order flow matched B0. B4 scored 100% applicability/abstention precision and recall against hand-coded simulator scope labels. This is bounded simulator evidence, not autonomous discovery or general intelligence; full results are in `docs/LAB_001_MULTI_SEED_RESULTS.md`.
- The README on `main` remains the original project overview; implementation work stays on `prototype/desktop-core`.

## 5. Working technical direction (provisional, not a final implementation commitment)

- **Core language candidate:** Rust, pending desktop feasibility measurements.
- **Initial local model candidate:** Qwen3.5-0.8B, GGUF Q4_K_M, served locally through llama.cpp; CPU-first, model-independent adapter.
- **Research/evaluation tooling:** Python may be used for datasets, notebooks, baselines, and analysis, but must not become a mandatory runtime dependency.
- **Desktop application:** first interface should be a local PC CLI or lightweight desktop host; choose the simplest reliable route after the core spike. Avoid requiring a browser/cloud service. GUI can follow after the core works.
- **Inference:** model adapters; investigate llama.cpp for GGUF/local LLMs and ONNX Runtime for ONNX tasks. Neither inference engine is the PRIMUS core.
- **Persistence candidate:** SQLite as the initial local store; FTS5 for lexical search; relational edge tables for knowledge relations; vector search optional and replaceable.
- **Knowledge shape:** episodic, semantic/factual, procedural, and short-lived working memory, all with provenance and lifecycle state.
- **Learning loop:** observe → identify candidate → evaluate evidence/outcome → update versioned knowledge → test on later tasks → measure transfer and correction.
- **Curiosity policy:** rank candidate investigations by expected uncertainty reduction/learning progress and relevance, minus compute, time, risk, and interruption cost. Always apply budgets and stop rules.

See `docs/LANGUAGE_EVALUATION.md`, `docs/ARCHITECTURE.md`, and `docs/DECISIONS/ADR-0001-core-language.md`.

## 6. Current checklist

### Foundation and research
- [x] Verify GitHub read/write access by creating and reading back README.
- [x] Create a persistent project-state document and agent instructions.
- [x] Create first comparative review of relevant memory/agent projects.
- [x] Create initial language evaluation and record a provisional choice.
- [x] Create initial architecture and staged roadmap.
- [ ] Expand research into continual/lifelong learning methods beyond conversational memory.
- [ ] Compare memory, knowledge-graph, and skill-learning approaches using source code and reproducible tests.
- [ ] Review license, dependency, maintenance, and offline constraints for every candidate before borrowing any implementation.
- [ ] Define a repeatable curiosity/learning evaluation suite.
- [x] Create the Windows feasibility branch and first Rust/SQLite/FTS5 CLI implementation.
- [x] Inspect the first CI failure and identify that it stopped before compilation at checkout.
- [x] Harden FTS query construction against operator/quote/punctuation input and add restart-persistence tests.
- [x] Pass Windows CI formatting, all 9 unit tests, Clippy, and release build.
- [x] Retrieve and commit the generated Cargo.lock.
- [x] Build and upload a Windows x86-64 release executable.
- [x] Pass strict CI against committed source and `Cargo.lock`, including the Windows CLI smoke test.
- [ ] Run the executable on the reference PC and collect resource measurements. This hardware-validation lane can proceed alongside schema design; model integration remains gated on it. Android cross-compilation and bindings are out of scope.

### Architecture gates before implementation
- [x] Define initial epistemic support, lifecycle, and evidence trust vocabulary in ADR-0006.
- [x] Define conservative schema-v1 to v2 migration rules in ADR-0006.
- [x] Pass strict Windows CI for the schema-v2 evidence/provenance and answer-safe retrieval implementation (15 tests plus end-to-end CLI workflow).
- [ ] Define model adapter interface and deterministic fake adapter.
- [ ] Define tool permission model, budget controls, stop conditions, and audit trail.
- [x] Define the initial reference hardware profile and CPU-only inference constraint.
- [ ] Approve ADRs for storage, model boundary, and safety policy.
- [ ] Define measurable acceptance criteria for the first vertical slice.

### Prototype and validation
- [x] Create a minimal Rust CLI/core for the feasibility spike; keep scope deliberately narrow.
- [x] Add and pass the automated persistence test across database close/reopen in Windows CI.
- [ ] Verify persistence on the reference PC using the downloadable Windows CLI.
- [x] Pass CI end-to-end tests for source-backed recall and explicit abstention on unsupported claims.
- [x] Pass CI tests proving contradictory knowledge becomes contested and is excluded from answer retrieval.
- [ ] Prove experience can create a candidate procedure and improve a held-out task.
- [ ] Prove curiosity obeys time/compute/action budgets and terminates.
- [ ] Measure CPU, resident memory, storage growth, startup, and task latency on reference hardware.

## 7. Research conclusions so far

1. Several current open-source projects demonstrate useful pieces of persistent memory, but their claims do not by themselves demonstrate general learning.
2. SQLite with lexical search is a strong simple baseline. Embeddings and graph expansion should be optional additions justified by measured retrieval gains.
3. Memory must retain provenance, timestamps, version history, and epistemic status; a flat text blob is not enough for contradiction handling or reliable learning.
4. Sleep-time or idle consolidation is promising, but PRIMUS must implement it as a bounded, resumable job, not an always-running loop.
5. LongMemEval and LoCoMo can test long-term conversational memory; LongMemEval-V2 adds environment/workflow experience questions. These benchmarks are useful but do not replace PRIMUS-specific tests for skill transfer, curiosity, and safe action.
6. Rust is the provisional runtime-core choice because it provides native desktop binaries, memory safety without a tracing garbage collector, predictable resource control, and straightforward native integration. Its key risk remains the steeper development curve and smaller AI research ecosystem compared with Python.
7. Qwen3.5-0.8B Q4_K_M is a plausible initial model for the 8 GB PC, but not yet benchmarked on the target machine. Use it as a bounded language component, not as the authority for memory integrity, safety, or deterministic reasoning.

## 8. Open questions to resolve

- Is PRIMUS primarily a persistent personal learner, a general agent runtime, or a reusable learning layer embedded in other agents? The first prototype should target a narrow use case without blocking broader reuse.
- Which learning operations can be deterministic and model-free, and where is an LLM genuinely necessary?
- How should source reliability be represented without pretending to have a universal truth score?
- What minimal graph relations are needed before a dedicated graph database becomes justified?
- How can procedures be tested in a simulator or safe sandbox before they are promoted?
- What memory/CPU/storage envelope is realistic on the initial desktop PC reference profile?
- Which small embedding model, if any, provides enough benefit to justify its download and resident memory?
- What response speed and task quality does Qwen3.5-0.8B deliver on the i3-4170 at 2/4 inference threads and 2K/4K context?

## 9. Next concrete action

The memory foundation and the first three-seed LAB-001 evaluation are green in Windows CI. The full pilot demonstrates a narrow gain for a hand-specified selective procedure in the synthetic recovery family (40/60 vs 20/60 for B0) and no order-flow gain; raw episodes and unguarded procedures expose negative-transfer risks. The next technical gate is LAB-001 v0.4: broaden task structures, variable parameter slots, multi-branch dependencies, stale/contradictory procedure versions, and applicability tests that are not simple equality checks; require an explicit learned/proposed update path rather than only hand-coded abstraction. Preserve fixed baselines and multi-seed paired scoring. Separately, when the user can run a short local session, collect CPU/RAM/startup/query/storage measurements on H81M-CT / i3-4170 using `scripts/validate-windows.ps1`. Keep Qwen, embeddings, autonomous curiosity, GUI, Android, and GPU inference gated until those resource measurements and broader transfer tests are reviewed.


## 11. 2026-12-17 — integrated Qwen3.5 CPU chat candidate

- Created `feature/qwen35-llama-integration` from the validated desktop memory core.
- Added `primus chat --model <GGUF>` and an integrated local-chat adapter. PRIMUS launches and supervises the pinned `llama-server.exe` companion runtime, binds it only to `127.0.0.1`, uses CPU-only inference (`--n-gpu-layers 0)), and stops the process when the chat session exits.
- The Qwen3.5 chat request uses the GGUF's Jinja chat template. The initial test defaults are 2 CPU threads, 2,048 context tokens, 128 output tokens, with 4 CPU threads available as a comparison.
- The adapter retrieves only evidence-supported/corroborated facts through `answer-search`. Conversation turns are persisted as provisional, explicitly unverified episodes; model output is never auto-promoted to trusted knowledge.
- Pinned llama.cpp Windows x64 CPU runtime release b13418. Bundle artifact: `primus-qwen35-windows-x64-cpu`, 30,639,832 bytes, SHA-256 `1112ea511531bd00ab0f9c4409bd3842418e0e534560987a24707eb6e2d6bbca`. Generated by Windows CI run [50120350181](https://github.com/Frankmg2704/PRIMUS/actions/runs/50120350181), tested commit `44b6f4ab28191f349a30f43851f1de5ab1cff7ecfab7445398ebb8069a36ee90`.
- CI passed formatting, all Rust tests, Clippy with warnings denied, release build, llama.cpp `--version` smoke test, and `primus chat --help`; bundle upload completed successfully.
- The GGUF file is separate from the application bundle. The tested download script uses `axteam/Qwen3.5-0.8B-GGUF` and `Qwen3.5-0.8B-Q4_K_M.gguf` (approximately 542 MB).
- **Not yet verified:** loading the actual GGUF and generating a response on the H81M-CT / i3-4170 / 8 GB reference PC; memory/RAM, startup, token speed and thermal behaviour. GitHub CI validated the runtime binary and CLI entry point, not an actual model inference session.
- **Release status:** test candidate only. Do not create `stable/v0.2.0-qwen35-cpu` or merge this feature branch into `main` until actual local model startup, Spanish response, restart persistence, and resource measurements are reviewed.
- Next: the user tests the bundled app on the reference PC; then fix any runtime issues and continue LAB-001 v0.4 on its separate research/implementation lane.


## 9. Curiosity scheduler development checkpoint — 2026-12-18

- The bounded scheduler was merged from `feature/curiosity-engine` into `integration/next` through PR #2 (squash merge). The feature branch remains as development history.
- Branching and integration policy: `docs/BRANCHING_AND_INTEGRATION.md` on `integration/next`. Feature work is isolated and enters `integration/next) only through reviewed PRs; `main` remains release-only.
- ADR-0011 defines the first bounded curiosity scheduler slice.
- Implemented deterministic candidate scoring, normalized signal validation, stable tie-breaking, deduplication, cooldowns, queue limits, deadlines, depth limits, one active lease, session job caps, multi-dimensional budget reservation/reconciliation, pause/resume, and cooperative cancellation.
- Scheduler core is in-memory only. It does not generate questions, call a model, access the network, execute tools, persist jobs, or update durable knowledge.
- Unit tests cover ranking, duplicate/cooldown, budget reservation, cancellation, pause/resume, expiry, session limits, overrun accounting, invalid candidates, queue thresholds, and mismatched completion handling.
- CI workflow: `.github/workflows/curiosity-engine.yml`; [run 50284274424](https://github.com/Frankmg2704/PRIMUS/actions/runs/50284274424) passed the 500-line gate, formatting, all Rust tests, Clippy, release build, 100-seed ranking benchmark, and artifact upload.
- Ranking evaluation: the actual scheduler beat FIFO, deterministic-random, uncertainty-only, and user-priority-first on all 100 synthetic seeds; aggregate mean hidden utility was 0.067688 versus 0.025843 for the strongest baseline. This is simulator-only evidence.
- Next: connect the existing read-only reflection engine and deterministic question generator to persisted session enqueue and the PR #20 local worker through a host-controlled cycle. Keep execution one-job-at-a-time, bounded, and without a background loop.
