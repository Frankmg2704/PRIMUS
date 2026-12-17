# ADR-0005: Initial local model — Qwen3.5-0.8B

- **Status:** Accepted as the first benchmark candidate; not a permanent model lock.
- **Date:** 2026-12-17
- **Related:** ADR-0004 desktop-first, model adapter interface, evaluation plan.

## Context

The reference PC has an Intel Core i3-4170 (2C/4T, AVX2), 8 GB RAM, and an AMD Radeon R7 200-series GPU with 2 GB GDDR5. The user confirms that the Radeon has no usable AI-inference acceleration in this setup. The supplied product-style photo does not reveal its exact GPU SKU. This is a CPU-only, memory-constrained desktop target.

The upstream Qwen model repository lists Qwen3.5-0.8B as a 0.8-billion-parameter conversational model. A GGUF Q4_K_M derivative is listed at approximately 542 MB, with Q8_0 at approximately 834 MB. These are model-file sizes, not the complete process memory footprint.

Sources reviewed 2026-12-17:
- Official model: https://huggingface.co/Qwen/Qwen3.5-0.8B
- GGUF quantization details: https://huggingface.co/axteam/Qwen3.5-0.8B-GGUF
- llama.cpp integration and quantization: https://huggingface.co/ggml-org/Qwen3.5-0.8B-GGUF

## Decision

Use **Qwen3.5-0.8B GGUF Q4_K_M** as the initial local inference candidate, served through **llama.cpp**, with CPU inference as the required path.

The model remains behind a replaceable adapter. It is not the source of truth for memory, provenance, safety, scheduling, budgets, or deterministic validation.

## Why this is a sensible starting point

- The model is small enough to justify a real test on an 8 GB PC.
- GGUF enables local inference through llama.cpp without a mandatory Python/Transformers runtime.
- The model-file footprint leaves more RAM available than larger models, though the full runtime and context must still be measured.
- A compact model provides a practical baseline for evaluating whether PRIMUS's external memory and deterministic logic compensate for limited model capacity.

## Initial runtime profile to test

- Quantization: Q4_K_M (about 542 MB in the inspected conversion).
- Context: begin at 2,048 tokens; compare 4,096 only after checking free RAM and latency. Do not use the model's advertised 262K context by default.
- CPU threads: compare 2 and 4; use a responsive configuration that does not monopolize the desktop.
- Thinking: keep disabled initially. The upstream model card says 0.8B operates in non-thinking mode by default and warns that thinking mode may enter loops.
- Output: impose a finite maximum token count, a wall-clock timeout, cancellation, and explicit stop handling.
- GPU: CPU-only. Do not spend time trying to enable Radeon offload for this reference machine.
- Inference engine: use a llama.cpp build that supports the Qwen3.5 architecture and the MTP tensor layout in the selected GGUF. The inspected quantization card specifies b9180 or newer for that file family; use a current compatible build and confirm model load at runtime.

## Important limitations

- A 0.8B model is not expected to perform reliably as a broad, autonomous reasoning engine. It may be useful for language understanding, extraction, classification, candidate generation, short summaries, and constrained dialogue; each capability needs task-specific tests.
- Do not delegate truth decisions, trust assignment, permission checks, memory mutation policy, or budget enforcement to the model.
- The Q4_K_M quantization page reports small GPU perplexity measurements on a high-end NVIDIA B200. Those measurements do not predict speed or quality on this PC and are not treated as PRIMUS validation.
- The Q4_K_M GGUF inspected is text-only; its vision encoder is not included. PRIMUS v0/v1 does not require vision.
- Context length, RAM consumption, throughput, Spanish response quality, repetition, and termination behavior remain unmeasured on the target machine.

## Acceptance tests before calling it the default model

1. Load and unload reliably on Windows with CPU backend.
2. Complete a fixed Spanish/English instruction set without malformed chat-template behavior.
3. Compare 2K and 4K context; record peak RAM and latency.
4. Compare 2 vs 4 threads; record tokens/sec and desktop responsiveness.
5. Test finite output caps, cancellation, timeout, and repetition/loop detection.
6. Test structured JSON extraction on fixed examples with schema validation outside the model.
7. Verify all PRIMUS core tests pass with no model loaded.

If it fails quality or runtime acceptance, evaluate alternatives using the same CPU-only harness; do not weaken the acceptance tests to justify the choice.
