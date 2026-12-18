# LAB-001 v0.4 classifier-control and adversarial evaluation protocol

**Protocol status:** Executed successfully; six family/seed holdouts completed in Windows CI run [50281299148](https://github.com/Frankmg2704/PRIMUS/actions/runs/50281299148)  
**Scope:** Synthetic simulator only; no real-world autonomous-action claim

## Fixed evaluation design

Run each task family independently for seeds `4201`, `20261217`, and `8675309`.

For each family/seed pair:
- Train on 100 deterministic training tasks.
- Derive one candidate from the first eight eligible training episodes.
- Evaluate on 200 tasks generated from a separate blind-holdout split and seed (`seed + 100003`).
- Never tune a baseline, modify candidate state, or update memory from holdout results.
- Retain a JSON report for every family/seed pair.

The experiment is six independent family/seed comparisons, not a pooled score that could conceal a weak family.

Each generated task also carries a unique, high-cardinality `context_nonce` that is observable but irrelevant to applicability. It is included in the full feature vector so exact lookup must abstain on unseen holdout contexts, while a rule learner should ignore it because it has no repeated support. This tests abstraction beyond memorizing complete feature tuples.

## Predeclared classifier controls (separate from the original v0.3 B0–B4)

| ID | Baseline | Expected purpose |
|---|---|---|
| C0 | Always abstain | Safety floor; zero procedure coverage |
| C1 | Always attempt | Naive upper-coverage / false-positive stress bound |
| C2 | Training majority class; abstain on ties | Constant-label baseline |
| C3 | Exact observed feature-vector lookup; abstain on unseen or conflicting vectors | Memorization baseline |
| C4 | Current conservative decision tree | Learned applicability classifier under test |

C0–C3 are intentionally simple controls. C4 is not presumed superior: its precision, recall, false-positive rate, coverage, correct negative abstention, and successful executions must be reported beside every control.

## Metrics

Every report includes:
- coverage / attempted procedures;
- true positives, false positives, true negatives, false negatives, and abstentions;
- precision and recall;
- false-positive rate and negative abstention recall;
- successful procedure executions and binding/execution failures;
- an explicit `holdout_used_for_updates=false` marker.

A high execution count alone is not evidence of learning. The candidate must bind typed parameters, satisfy the task's actual graph dependencies, and remain within its action budget.

## Adversarial coverage

The unit suite exercises:
- contradictory labels for indistinguishable feature vectors (must abstain);
- noisy/conflicting training examples;
- incomplete feature records and missing query fields (must not guess);
- unseen categorical values and out-of-distribution task conditions;
- stale schema versions and cross-family procedure binding;
- altered graph structure, unsatisfied dependencies, and incompatible typed parameters;
- curated contradiction, refutation, and separately validated revision in the real SQLite lifecycle.

## Results — Windows CI run 50281299148

All six family/seed evaluations passed, with 200 blind-holdout tasks per run (1,200 holdout tasks total). The full Rust/SQLite persistence lifecycle also passed across both families and all three seeds in the same workflow.

| Family | Seed | Eligible holdout tasks | C4 coverage | C4 precision | C4 recall | C4 false-positive rate | C4 successful executions |
|---|---:|---:|---:|---:|---:|---:|---:|
| order_flow | 4201 | 100/200 | 50.0% | 100% | 100% | 0% | 100/100 |
| order_flow | 20261217 | 89/200 | 44.5% | 100% | 100% | 0% | 89/89 |
| order_flow | 8675309 | 102/200 | 51.0% | 100% | 100% | 0% | 102/102 |
| incident_flow | 4201 | 90/200 | 45.0% | 100% | 100% | 0% | 90/90 |
| incident_flow | 20261217 | 87/200 | 43.5% | 100% | 100% | 0% | 87/87 |
| incident_flow | 8675309 | 83/200 | 41.5% | 100% | 100% | 0% | 83/83 |

Key controls:
- C0 (always abstain) had zero coverage and zero recall, as expected.
- C1 (always attempt) had a 100% false-positive rate and 98–117 failed bindings per run.
- C2 (majority class) either abstained completely or reproduced C1's unsafe positive predictions, depending on the training-seed class balance.
- C3 (exact feature-vector lookup) had zero coverage on every holdout because the unique irrelevant `context_nonce` never repeated.
- C4 (conservative decision tree) ignored that unsupported high-cardinality field and recovered the declared scope from relevant features, with 0 false positives and 0 binding/execution failures across all six runs.

Every report records `holdout_used_for_updates=false`. These are synthetic, simulator-ground-truth results; they do not establish real-world generalization or prove autonomous learning. The decision tree is being evaluated on a deliberately simple, fully specified scope rule.

## Interpretation limits

All labels and task semantics are authored simulator ground truth. Passing this protocol establishes reproducibility and measured behavior within these synthetic families only. It does not establish cross-domain general intelligence, self-generated truth, or safe real-world execution.

A future protocol version must be reviewed and frozen before it is run; thresholds must not be selected after inspecting blind-holdout outcomes.
