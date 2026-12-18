---
name: primus-design-first
description: Design a bounded, testable PRIMUS change before implementation.
---
# Design before coding

1. Read `PROJECT_STATE.md`, `docs/RESEARCH_LOG.md`, and the relevant ADR/design document.
2. State the problem, constraints, non-goals, affected modules, data flow, failure modes, and resource bounds.
3. Prefer the smallest model-independent vertical slice.
4. Separate proposing information work from executing external actions.
5. Record material decisions in an ADR before or with implementation.
6. Do not start implementation while critical interfaces or safety boundaries remain ambiguous.
