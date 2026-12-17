# PRIMUS v0.1.0 — stable memory core

**Release branch:** `stable/v0.1.0-memory-core`  
**Source implementation commit:** `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`  
**Windows CI:** [run 50114382581](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382581) — passed  
**Scope:** Windows x64 model-free memory core.

## Included

- Rust CLI and SQLite/FTS5 local persistence.
- Schema-v2 evidence provenance and claim support/lifecycle separation.
- Candidate abstention, evidence-reviewed retrieval, contradiction/refutation history.
- WAL-safe backup and restore to a new path.
- Versioned JSONL export/import with integrity verification and FTS5 repair.
- Controlled model-free LAB-001 v0.3 simulator and its three-seed CI pilot.

## Verification

The referenced Windows CI run passed the Rust formatting check, 30 unit tests, Clippy with warnings denied, release build, Windows CLI validation, the LAB-001 simulator tests, and the small CI pilot. The separate full three-seed LAB-001 evaluation passed in [run 50114382726](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382726).

These are GitHub-hosted Windows runner results. The user's H81M-CT / i3-4170 / 8 GB reference PC has not yet been measured; local startup, CPU, RAM, and latency validation remain open.

## Not included

- Qwen or any other LLM.
- llama.cpp or GPU inference.
- Autonomous curiosity, reflection, general procedure discovery, GUI, or tool execution.
- Database encryption.

## Download and run

Open [Windows CI run 50114382581](https://github.com/Frankmg2704/PRIMUS/actions/runs/50114382581), download the `primus-windows-x86_64` artifact, extract `primus.exe`, and follow [the CLI quickstart](../docs/CLI_QUICKSTART.md).

This branch is a pinned, CI-validated memory-core baseline. Future model integration and experimental work belong on separate branches and receive their own stable release branch only after their acceptance checks pass.
