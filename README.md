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

PRIMUS has a working Windows desktop memory prototype on the `prototype/desktop-core` branch. The Rust + SQLite/FTS5 core includes schema-v2 migration, evidence provenance, claim support states, answer-safe retrieval, WAL-safe backup, restore-to-new-path, versioned JSONL interchange, and FTS5 integrity/repair. The deterministic, model-free PRIMUS-LAB-001 v0.4 conditional-procedure experiment completed its three-seed Windows CI pilot in run [50118999695](https://github.com/Frankmg2704/PRIMUS/actions/runs/50118999695).

Across 120 held-out tasks, the conditional selective policy B4 achieved 100/120 successes (83.3%) versus 60/120 (50.0%) for no-memory B0. It added 20 order-flow and 20 recovery successes, with no paired regressions. The extractor inferred two branches per family, generalized new task references, and ignored three irrelevant changing fields. This is evidence within a hand-designed simulator, not a claim of autonomous or general intelligence. See [the v0.4 results and limitations](docs/LAB_001_V04_MULTI_SEED_RESULTS.md).

Rust remains provisional until the executable is measured on the reference PC. The prototype has **not yet been tested on the H81M-CT / i3-4170 machine**. GitHub-hosted Windows CI does not replace that hardware validation.

This is a model-free persistent-memory foundation, **not yet an autonomous learning AI**. Qwen, llama.cpp, embeddings, episodic/procedural skill acquisition, autonomous curiosity, and reflection remain unimplemented and will be added only through measured, reproducible stages.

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
- [LAB-001 v0.4 conditional-branch results](docs/LAB_001_V04_MULTI_SEED_RESULTS.md)
- [LAB-001 experiment runbook](docs/LAB_001_RUNBOOK.md)
- [Epistemic state and evidence provenance decision](docs/DECISIONS/ADR-0006-epistemic-and-provenance.md)
- [WAL-safe backup and recovery policy](docs/DECISIONS/ADR-0007-backup-recovery.md)
- [Portable JSONL export/import format](docs/DECISIONS/ADR-0008-portable-jsonl.md)
- [Feasibility spike specification](docs/FEASIBILITY_SPIKE.md)
- [Rust CI workflow](.github/workflows/ci.yml)
