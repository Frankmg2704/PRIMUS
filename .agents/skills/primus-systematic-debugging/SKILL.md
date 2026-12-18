---
name: primus-systematic-debugging
description: Diagnose PRIMUS defects using evidence before changing code.
---
# Systematic debugging

1. Reproduce the failure and preserve the exact command, inputs, logs, and commit.
2. Trace the failing path from entry point through state transitions and persistence.
3. Form one falsifiable hypothesis at a time and add instrumentation or a focused test.
4. Identify the root cause before changing production code.
5. Make the smallest correction and add a regression test.
6. Re-run the reproducer and broader validation; document unresolved uncertainty.
