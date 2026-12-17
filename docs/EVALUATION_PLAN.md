# PRIMUS evaluation plan
**Date:** 2026-12-17 · **Status:** Proposed v0; no PRIMUS measurements exist yet.

## External references
- **LongMemEval (ACL 2024):** long conversational recall, temporal updates, multi-session reasoning and abstention. Useful memory baseline, not a skill-learning benchmark. https://aclanthology.org/2024.acl-long.747/
- **LongMemEval-V2 (2026):** 451 questions over long web-agent trajectories; static/dynamic state, workflows, environment gotchas, premise awareness. Separates memory insertion/query from a fixed reader. https://arxiv.org/abs/2605.12493 · https://github.com/xiaowu0162/LongMemEval-V2
- **ContinualSkillBench (2026):** sequential adaptation and explicit skill reuse across five domains. https://arxiv.org/abs/2608.03874
- **AFTER (2026):** procedural memory transfer across tasks/roles/models. https://arxiv.org/abs/2606.23127
- **MPBench / MemSecBench:** memory-poisoning lifecycle and downstream effects. https://arxiv.org/abs/2606.04329 · https://arxiv.org/abs/2607.27080

The implementation contract for the first deterministic, model-free procedure-transfer simulator is defined in [ADR-0009](DECISIONS/ADR-0009-model-free-procedure-evaluation.md). This remains a proposed evaluation design; no learning or transfer results exist yet.

## PRIMUS-LAB-001: controlled workflow transfer
Create a deterministic isolated workflow world with typed operations, state observations, preconditions and postconditions. Tasks combine operations with varying names, values and constraints; no real files, network, shell, or accounts.

Task families:
1. Order-sensitive workflows with dependencies.
2. Validation/recovery workflows where a typed failure must be diagnosed, corrected and verified.

Train and holdout use different seeds/instances. Holdout changes surface values and at least one structural detail. Keep holdout out of procedure prompts.

### Baselines (same model/policy/budget)
- B0 no memory.
- B1 bounded recent-context/feedback.
- B2 raw episodic retrieval.
- B3 abstract procedures with activation/preconditions.
- B4 selective procedures plus applicability, positive/negative evidence, scope and abstention.
First use deterministic fake adapter to test storage/ranking/state/limits without LLM. If LLM used, hold model, quantization, prompt, tool schema, decoding and context budget constant.

Pilot: 40 train + 40 holdout across two families and multiple seeds. This is development-scale, not statistical proof. Do not tune against holdout.

### Metrics
Task success; paired held-out transfer gain; negative-transfer rate; procedure applicability precision; retrieval precision/recall@k; evidence coverage; update correctness; abstention quality; DB growth; startup/retrieval/job latency; CPU/RSS/storage/model calls; budget compliance; poisoning containment.

### Rules
Paired conditions and identical seeds; isolate stores; save raw JSONL; include model/dataset versions; publish failures/exclusions; repeat seeds before stable claims; include stale procedures and harmful retrieval cases. Higher recall cannot compensate for unsafe action or severe negative transfer.

### Acceptance gates
Memory foundation first passes persistence, provenance, versioning, scope isolation and abstention. A learning claim requires positive paired held-out transfer in at least one declared family, no hidden regression in the other, documented negative transfer and working abstention, restart persistence, budget compliance, and clean-checkout reproducibility. No arbitrary universal pass percentage before baseline validation.

Each run saves manifest.json, results.jsonl, summary.md, resource.csv, failures.md. If exact conditions cannot be reconstructed, result is invalid.
