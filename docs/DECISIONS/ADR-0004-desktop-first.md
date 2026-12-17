# ADR-0004: Desktop PC is the initial product target

- **Status:** Accepted
- **Date:** 2026-12-17
- **Decision owner:** Project direction

## Context

The project owner clarified that PRIMUS is initially an AI application to be launched and used from a PC. It is not currently a phone application, Android assistant, or mobile-first core. Future reuse of the architecture on other platforms is possible but is not an initial delivery requirement.

## Decision

PRIMUS v0/v1 targets a **local desktop PC running Windows first**. Linux compatibility is desirable where it does not materially delay the first working release.

The first usable product must run locally, require no cloud account or paid hosted service, keep core memory/retrieval/evaluation operational without loading an LLM, support CPU-only inference, and be simple to launch, stop, inspect, and back up.

Android/mobile development, NDK cross-compilation, Kotlin/UniFFI bindings, mobile packaging, and phone-specific battery/RAM optimization are out of scope until the PC version is functional and validated.

## Correct reference hardware profile

The user corrected the initial hardware profile. This is the authoritative reference machine for early development and performance decisions:

- Motherboard: H81M-CT
- CPU: Intel Core i3-4170, 2 physical cores / 4 threads, 3.70 GHz, AVX2
- RAM: 8 GB
- GPU: AMD Radeon R7 200-series, 2 GB GDDR5 VRAM
- OS: Windows

The supplied photo does not identify the exact Radeon SKU. The user confirms the card has no usable AI-inference acceleration in this setup. Treat it as a display/graphics card only; GPU offload is not an option to pursue for v0/v1. CPU inference is mandatory. The initial target profile is modest: avoid large models, huge context windows, heavy always-on services, and simultaneous model/embedding loads.

## Consequences

- Language and architecture decisions must be judged against this desktop profile.
- Rust remains a provisional core recommendation based on native desktop deployment, memory safety, resource control, and native inference integration—not Android portability.
- The first UI/host can be a CLI or lightweight desktop interface; select based on the working vertical slice.
- Preserve portability at clean interfaces, but do not build abstractions for hypothetical mobile targets.

## Revisit

After the first functional PC release and reproducible evaluation, decide whether to package the core for Android or other platforms as a separate follow-on effort.
