---
name: primus-tdd
description: Implement PRIMUS changes using a failing-test-first workflow.
---
# Test-driven development

1. Add the smallest test that reproduces the requested behavior or prohibited behavior.
2. Confirm the test would fail for the intended reason when execution is available.
3. Implement the minimum production change.
4. Run the focused test, then the complete relevant suite.
5. Add boundary, invalid-input, restart, and regression tests where applicable.
6. Never report a test as passing unless CI or a local execution result proves it.
