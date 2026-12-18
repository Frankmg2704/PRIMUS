---
name: primus-verification
description: Verify PRIMUS changes and report only evidence-backed completion.
---
# Verification before completion

1. Run formatting, the 500-line source gate, all Rust tests, Clippy with warnings denied, and release build.
2. Run feature-specific tests and integration tests against the combined candidate.
3. Inspect CI results for the exact commit; a green unrelated workflow is not evidence.
4. Distinguish CI validation from real target-PC validation.
5. Record exact commands, run URLs, counts, and checks not executed.
6. Update `PROJECT_STATE.md`, roadmap, ADRs, and the PR description with factual results.
