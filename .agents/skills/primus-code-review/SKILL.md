---
name: primus-code-review
description: Review PRIMUS changes for correctness, safety, coupling, and maintainability.
---
# Code review

Review the complete diff, not only the summary.

- Check permission boundaries, network access, file/process side effects, and hidden execution paths.
- Check persistence invariants, idempotency, cancellation, recovery, and audit behavior.
- Check resource limits, unbounded loops, input validation, and denial-of-service risks.
- Check epistemic status and provenance; model output must not silently become trusted knowledge.
- Check compatibility, migration/rollback behavior, source-file line limits, and unrelated changes.
- Report findings by severity with file/line references; do not approve unresolved critical/high findings.
