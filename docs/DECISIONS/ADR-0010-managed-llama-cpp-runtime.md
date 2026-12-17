# ADR-0010: Managed local llama.cpp runtime for first Qwen chat integration

- **Status:** Implemented as a Windows x64 test candidate; reference-PC inference validation remains open.
- **Date:** 2026-12-17
- **Related:** ADR-0004 (desktop-first), ADR-0005 (initial local model), ADR-0006 (evidence and provenance), ADR-0009 (model-free learning evaluation).

## Context

The first PRIMUS memory core is a model-independent Rust/SQLite application. The next useful test is a real conversational path where the language model can use approved persistent memory without becoming the authority for memory integrity.

The reference PC is an Intel Core i3-4170 (2 cores / 4 threads), 8 GB RAM, and a Radeon R7 200 that is not used for inference. Therefore the first inference path must be CPU-only and bounded.

## Decision

The first integrated chat path uses Qwen3.5-0.8B GGUF Q4_K_M through a pinned llama.cpp Windows x64 CPU runtime.

- The user-facing entry point is `primus chat --model <GGUF>`.
- `llama-server.exe` and its required DLLs are packaged beside `primus.exe`. The GGUF model is a separate file and can be replaced without rebuilding PRIMUS.
- PRIMUS owns the companion process lifecycle: choose a local port, bind only to `127.0.0.1`, wait for the health endpoint, send local chat-completion requests, and terminate the server when the session exits.
- Pin the initial llama.cpp Windows CPU bundle to release b13418. GPU offload is explicitly disabled (`--n-gpu-layers 0`).
- Apply the GGUF chat template with `--jinja`.
- Initial defaults: 2 CPU threads, 2,048 context tokens, 128 maximum generated tokens, finite request timeout. The CLI permits up to 4 CPU threads for comparison.
- Do not use the model's maximum advertised context on the 8 GB reference PC. Start at 2K; consider 4K only after measurements.

## Memory and trust boundary

- Qwen responses and user/assistant exchanges are stored as `episode` records under a dedicated chat source and remain candidates/unverified.
- The adapter does not promote any model output into trusted facts.
- Only active, supported/corroborated claims returned by the Rust `answer-search` path may be inserted as approved knowledge context.
- Retrieved chat episodes can be used only as continuity context and are explicitly labeled unverified.
- This initial version has no web browsing, shell execution, account access, or external tool actions.

## Verification

Windows CI run [50120350181](https://github.com/Frankmg2704/PRIMUS/actions/runs/50120350181), commit `44b6f4ab28191f349a30f43851f1de5ab1cff7ecfab7445398ebb8069a36ee90`, passed:

- `cargo fmt --all -- --check`;
- `cargo test --all-targets --locked`;
- `cargo clippy --all-targets --locked -- -D warnings`;
- `cargo build --release --locked`;
- `llama-server.exe --version` from the assembled bundle;
- `primus.exe chat --help`;
- upload of artifact `primus-qwen35-windows-x64-cpu` (30,639,832 bytes; SHA-256 `1112ea511531bd00ab0f9c4409bd3842418e0e534560987a24707eb6e2d6bbca`).

CI does not load the 542 MB model or perform real inference. The reference PC has not yet been measured. Required owner test: model load, Spanish generation, session history, restart recall, approved memory retrieval, process shutdown, startup latency, token speed, CPU/RAM and thermal profile.

## Consequences

- Users can run one PRIMUS command and do not need to install or configure a separate Ollama/LM Studio server.
- The llama.cpp implementation remains a replaceable companion runtime, not the PRIMUS memory core.
- The bundle is a test candidate until the actual model load and reference-PC acceptance checks pass. Only then may it be promoted to a stable Qwen release branch.
