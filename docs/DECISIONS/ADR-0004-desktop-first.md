# ADR-0004: Desktop PC is the initial product target

- **Status:** Accepted
- **Date:** 2026-12-17
- **Decision owner:** Project direction

## Context

The project owner clarified that PRIMUS is initially an AI application to be launched and used from a PC. It is not currently a phone application, Android assistant, or mobile-first core. Future reuse of the architecture on other platforms is possible but not an initial delivery requirement.

## Decision

PRIMUS v0/v1 targets a **local desktop PC**, initially Windows. Linux compatibility is desirable where it does not materially delay the first working release.

The first usable product must:
- run locally on the PC;
- work without a cloud account or paid hosted service;
- keep core memory, retrieval, evaluation, and learning functions operational without loading an LLM;
- support CPU-only local inference, with GPU acceleration optional;
- be straightforward to launch, stop, inspect, and back up.

Android/mobile development, NDK cross-compilation, Kotlin/UniFFI bindings, mobile packaging, and phone-specific battery/RAM optimization are explicitly out of scope until the PC version is functional and validated.

## Hardware reference

User-reported development PC:
- Intel Core i3-12100 (4 cores / 8 threads)
- 16 GB RAM
- Radeon R7 200-series GPU, 2 GB VRAM
- Windows

This is an initial test profile, not a universal minimum requirement. Do not assume modern GPU features or sufficient VRAM for large local models.

## Consequences

- Language and architecture decisions must be justified against desktop operation.
- Rust remains a provisional core recommendation based on native desktop deployment, memory safety, resource control, and native inference integration—not Android portability.
- Python remains useful for research and experiments, but its runtime/dependency footprint must be measured if considered for deployment.
- The first UI/host can be a CLI or lightweight desktop interface; choose based on a working vertical slice, not aesthetics.
- Preserve portability at clean interfaces, but do not build abstractions for hypothetical mobile targets.

## Revisit

After the first functional PC release and reproducible evaluation, decide whether to package the core for Android or other platforms as a separate follow-on effort.
