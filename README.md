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

PRIMUS has a Windows desktop Rust + SQLite/FTS5 memory core on `prototype/desktop-core`, with a pinned stable memory baseline on `stable/v0.1.0-memory-core`. It includes schema-v2 migration, evidence provenance, support/lifecycle states, answer-safe retrieval, WAL-safe backup, restore-to-new-path, versioned JSONL interchange, and FTS5 integrity/repair. The initial Qwen3.5-0.8B Q4_K_M chat path is implemented as a test candidate on `feature/qwen35-llama-integration`: PRIMUS starts/stops a bundled llama.cpp CPU companion and stores unverified chat episodes separately from reviewed knowledge. The actual GGUF has not yet been run or benchmarked on the reference PC.

Across 120 held-out tasks, selective procedure policy B4 achieved 80/120 successes (66.7%) versus 60/120 (50.0%) for no-memory B0. The entire gain came from the synthetic recovery family; order-flow results were unchanged, and B4 had no paired regressions in these runs. This is simulator-scoped evidence, not a claim of general learning or intelligence. See [the full results and limitations](docs/LAB_001_MULTI_SEED_RESULTS.md).

Rust remains provisional until the executable is measured on the reference PC. The prototype has **not yet been tested on the H81M-CT / i3-4170 machine**. GitHub-hosted Windows CI does not replace that hardware validation.

PRIMUS is **not yet a complete autonomous learning AI**. The Qwen chat candidate exists but needs real hardware validation. LAB-001 v0.4 now tests typed procedure candidates, validation gates, contradiction/revision and persistence through the real SQLite CLI in two structurally distinct synthetic task families. Six family/seed integrations passed in [Windows CI run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005). This does not prove general real-world learning. Autonomous curiosity, bounded reflection/consolidation, multi-domain transfer, a replaceable multi-model adapter contract, embeddings, GUI, and security hardening remain future work.

## Roadmap

1. Research related projects, methods, and scientific foundations.
2. Compare implementation languages and runtime options.
3. Define the architecture, data model, safety boundaries, and resource budgets.
4. Build a measurable prototype with automated tests.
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


## LAB-001 v0.4 experiment

The branch [`feature/lab001-v04-typed-graph`](https://github.com/Frankmg2704/PRIMUS/tree/feature/lab001-v04-typed-graph) contains the v0.4 typed-graph experiment: dependency graphs with independent branches, typed parameter slots, conservative applicability learning, candidate validation gates, contradiction handling, and revision lifecycle.

- [v0.4 design brief](docs/LAB_001_V04_DESIGN.md)
- [v0.4 simulator and tests](experiments/primus-lab001-v04/README.md)
- [Original single-seed integration CI](https://github.com/Frankmg2704/PRIMUS/actions/runs/50124940801)
- [Six persistent family/seed integrations](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005)
- [C0–C4 classifier-control and adversarial protocol](docs/LAB001_V04_BASELINE_PROTOCOL.md)

The simulator's typed graph and shared procedure lifecycle passed six independent Rust/SQLite integrations across `order_flow` and `incident_flow` in [Windows CI run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005), including evidence review, contradiction/refutation, revision, JSONL export/import, restart retrieval, and SQLite/FTS5 integrity. C0–C4 classifier-control comparisons and expanded adversarial checks are in progress. This remains synthetic evaluation, not proof of general autonomous learning. It is separate from the Qwen3.5 chat candidate and stable v0.1.0 memory branch.


## Current development branches

- Stable memory baseline: [`stable/v0.1.0-memory-core`](https://github.com/Frankmg2704/PRIMUS/tree/stable/v0.1.0-memory-core).
- Qwen3.5 chat candidate: [`feature/qwen35-llama-integration`](https://github.com/Frankmg2704/PRIMUS/tree/feature/qwen35-llama-integration). Download the Windows CPU bundle from [CI run 50120350181](https://github.com/Frankmg2704/PRIMUS/actions/runs/50120350181); validate actual GGUF inference on the reference PC before declaring a stable Qwen release.
- LAB-001 v0.4: [`feature/lab001-v04-typed-graph`](https://github.com/Frankmg2704/PRIMUS/tree/feature/lab001-v04-typed-graph). Its simulator and single-seed persistent lifecycle passed [Windows CI run 50124940801](https://github.com/Frankmg2704/PRIMUS/actions/runs/50124940801). Six persistent integrations across two families passed in [run 50279834005](https://github.com/Frankmg2704/PRIMUS/actions/runs/50279834005). C0–C4 classifier controls passed six blind holdouts in [run 50281299148](https://github.com/Frankmg2704/PRIMUS/actions/runs/50281299148), with simulator-level adversarial tests passing. Persistent memory-poisoning tests remain open. It remains a synthetic experiment, not proof of general autonomous learning.
