# PRIMUS

**Autonomous Learning Intelligence**

*Persistent memory · Curiosity · Self-improvement*

PRIMUS is an open-source research and development project exploring a lightweight, local-first AI architecture designed to accumulate and use knowledge over time.

**Initial target: desktop PC (Windows first).** The first usable PRIMUS application will run locally on the user's PC. Android and mobile integration are explicitly out of scope for the initial product; portability may be explored later.

**Initial reference hardware:** H81M-CT motherboard, Intel Core i3-4170, 8 GB RAM, AMD Radeon R7 200-series with 2 GB GDDR5 and approximately 90 GB/s memory bandwidth (user-reported), Windows. The user confirms there is no usable AI-inference acceleration on this card in this setup; PRIMUS will run inference on CPU only.

## Vision

Build an adaptable intelligence system that can:

- Maintain persistent, structured memory beyond individual conversations.
- Identify meaningful knowledge gaps and investigate them through controlled curiosity.
- Learn from evidence, experience, and evaluated outcomes without requiring model fine-tuning.
- Reflect on previous conclusions, detect contradictions, and revise outdated knowledge.
- Work with different AI models through replaceable adapters.
- Operate within explicit resource, safety, and autonomy limits.

## Core principles

- **Local-first:** prioritize privacy, offline operation, and user control.
- **Model-independent:** do not tie the architecture to a single model or provider.
- **Evidence-aware:** distinguish verified knowledge, hypotheses, uncertainty, and unknowns.
- **Measurable learning:** evaluate retention, retrieval, correction, and transfer with reproducible tests.
- **Resource-conscious:** keep memory, CPU, RAM, storage, and background activity bounded.
- **Modular:** make components independently testable and replaceable.

## Project status

The Rust + SQLite/FTS5 memory core is implemented, with schema-v2 migration, evidence provenance, claim support states, answer-safe retrieval, WAL-safe backup, restore-to-new-path, versioned JSONL interchange, and FTS5 integrity/repair. The stable memory baseline is [stable/v0.1.0-memory-core](https://github.com/Frankmg2704/PRIMUS/tree/stable/v0.1.0-memory-core). The deterministic, model-free PRIMUS-LAB-001 simulator has completed its three-seed development pilot in Windows CI run [50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726). LAB-001 v0.4 then passed the complete persistent lifecycle in two task families × three seeds and six 200-task blind holdouts; see [v0.4 baseline protocol and results](docs/LAB001_V04_BASELINE_PROTOCOL.md).

Across 120 held-out tasks, selective procedure policy B4 achieved 80/120 successes (66.7%) versus 60/120 (50.0%) for no-memory B0. The entire gain came from the synthetic recovery family; order-flow results were unchanged, and B4 had no paired regressions in these runs. This is simulator-scoped evidence, not a claim of general learning or intelligence. See [the full results and limitations](docs/LAB_001_MULTI_SEED_RESULTS.md).

Rust remains provisional until the executable is measured on the reference PC. The prototype has **not yet been tested on the H81M-CT / i3-4170 machine**. GitHub-hosted Windows CI does not replace that hardware validation.

This is a persistent-memory foundation with an experimental local-chat integration, **not yet an autonomous learning AI**. A bounded, model-independent curiosity scheduler and its durable sessions/jobs, idempotency, recovery, audit, SQLite backup, and JSONL interchange are integrated into `integration/next` through PR #3. Windows CI run [50301645728](https://github.com/Frankmg2704/PRIMUS/actions/runs/50301645728) passed 55 library tests, 5 additional target tests, Clippy, formatting, and the release build; the PR integration workflows also passed. A deterministic, read-only reflection proposal engine is implemented and Windows CI-validated on `feature/reflection-engine` (63 library tests and 5 additional target tests passed in run [50304311913](https://github.com/Frankmg2704/PRIMUS/actions/runs/50304311913)); it identifies review candidates but does not mutate memory or promote knowledge, and remains unmerged. Reflection persistence/decisions, autonomous question generation, and bounded research workers remain future stages. The Qwen3.5-0.8B + llama.cpp CPU path exists, but real GGUF inference, memory continuity, and performance have not yet been validated on the reference PC. Embeddings, broader procedural transfer, and security hardening also remain open.

## Roadmap

1. Research related projects, methods, and scientific foundations.
2. Compare implementation languages and runtime options.
3. Define the architecture, data model, safety boundaries, and resource budgets.
4. Validate the local model and Windows installer through automated and reference-PC tests.
5. Evaluate persistence, learning, curiosity, reflection, and model portability.

## License

License to be selected before the first public software release.


## Initial local model candidate

Qwen3.5-0.8B (0.8 billion parameters), GGUF Q4_K_M, through llama.cpp. This is a starting point to benchmark on the reference PC, not a permanent model lock. PRIMUS keeps the model replaceable and must run its core memory functions without an LLM.

## Research and design records
- [Persistent project state](PROJECT_STATE.md)
- [Changelog and verification history](CHANGELOG.md)
- [AI contributor instructions](AGENTS.md)
- [Research log](docs/RESEARCH_LOG.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Language evaluation](docs/LANGUAGE_EVALUATION.md)
- [Learning and curiosity](docs/LEARNING_AND_CURIOSITY.md)
- [ADR-0011 bounded curiosity scheduler](docs/DECISIONS/ADR-0011-bounded-curiosity-scheduler.md)
- [ADR-0012 durable curiosity persistence](docs/DECISIONS/ADR-0012-curiosity-persistence-and-recovery.md)
- [ADR-0013 deterministic reflection proposals](docs/DECISIONS/ADR-0013-deterministic-reflection-proposals.md)
- [Curiosity ranking benchmark protocol](docs/CURIOSITY_RANKING_BENCHMARK.md)
- [Branching and integration policy](docs/BRANCHING_AND_INTEGRATION.md)
- [Security model](docs/SECURITY_MODEL.md)
- [Evaluation plan](docs/EVALUATION_PLAN.md)
- [Roadmap](docs/ROADMAP.md)


## First desktop prototype

The `prototype/desktop-core` branch contains the initial Rust CLI and SQLite/FTS5 memory spike. It is intentionally model-free: Qwen integration comes only after this foundation has been measured on the reference PC.

- [CLI quickstart](docs/CLI_QUICKSTART.md)
- [Windows feasibility and schema-v2 test report](docs/PROTOTYPE_TEST_REPORT.md)
- [LAB-001 three-seed procedure-transfer results](docs/LAB_001_MULTI_SEED_RESULTS.md)
- [LAB-001 experiment runbook](docs/LAB_001_RUNBOOK.md)
- [Epistemic state and evidence provenance decision](docs/DECISIONS/ADR-0006-epistemic-and-provenance.md)
- [WAL-safe backup and recovery policy](docs/DECISIONS/ADR-0007-backup-recovery.md)
- [Portable JSONL export/import format](docs/DECISIONS/ADR-0008-portable-jsonl.md)
- [Feasibility spike specification](docs/FEASIBILITY_SPIKE.md)
- [Rust CI workflow](.github/workflows/ci.yml)


## Current Qwen3.5 integration candidate

The experimental branch [`feature/qwen35-llama-integration`](https://github.com/Frankmg2704/PRIMUS/tree/feature/qwen35-llama-integration) adds the first managed local chat path:

```powershell
.\primus.exe chat --model ".\models\Qwen3.5-0.8B-Q4_K_M.gguf"
```

PRIMUS starts/stops the included llama.cpp CPU runtime, retrieves evidence-approved memories, and stores unverified chat episodes for continuity. The Windows x64 test bundle is available from [CI run 50120350181](https://github.com/Frankmg2704/PRIMUS/actions/runs/50120350181) as `primus-qwen35-windows-x64-cpu`.

This remains a **test candidate**, not a stable Qwen release: the actual GGUF must still be loaded and benchmarked on the H81M-CT / i3-4170 / 8 GB reference PC. The stable memory-only baseline remains [`stable/v0.1.0-memory-core`](https://github.com/Frankmg2704/PRIMUS/tree/stable/v0.1.0-memory-core).


## Experimental Windows desktop application

The branch [feature/windows-desktop-installer](https://github.com/Frankmg2704/PRIMUS/tree/feature/windows-desktop-installer) adds a minimal native Windows GUI around the Rust chat engine. The intended installer packages the application and llama.cpp CPU runtime; the GGUF model remains a separate file in `%LOCALAPPDATA%\PRIMUS\models`. The GUI exposes model selection, CPU thread count, context size, and a basic chat window.

This branch is still under validation. Windows CI is being extended to compile the GUI, smoke-test its initialization, build the Inno Setup installer, and verify silent installation and uninstallation. It is not a stable release and must not be merged into `main` until CI and reference-PC tests pass. See [Windows desktop notes](docs/WINDOWS_DESKTOP.md).


## Windows desktop installer candidate

The branch [feature/windows-desktop-installer](https://github.com/Frankmg2704/PRIMUS/tree/feature/windows-desktop-installer) now contains a minimal WinForms desktop shell and an Inno Setup installer. Windows CI run [50164192246](https://github.com/Frankmg2704/PRIMUS/actions/runs/50164192246) passed Rust checks, GUI compilation and initialization, installer compilation, silent installation, installed core/runtime checks, and silent uninstall. Its artifact is `primus-windows-desktop-installer` (about 13.5 MiB; SHA-256 `bf908906d393563a1419d4d25cc2f301e28fd4fd82d7eaa305a195cf8006aea5`).

The installer contains the GUI, `primus-core.exe`, llama.cpp CPU runtime, and DLLs. It does **not** bundle the Qwen GGUF model. Place a compatible `.gguf` model in `%LOCALAPPDATA%\\PRIMUS\\models`; the desktop app discovers it there. Real Qwen inference, model performance on the i3-4170 reference PC, and manual GUI testing on that PC remain outstanding. This branch is a test candidate and has not been merged into `main` or the stable memory baseline.
