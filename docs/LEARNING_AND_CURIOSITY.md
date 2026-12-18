# Learning and curiosity model
**Date:** 2026-12-17 · **Status:** Proposed; requires experiments.

## What counts as learning?
PRIMUS begins with system-level, non-parametric adaptation: retain, select, test, and reuse external knowledge/procedures without changing model weights. Distinguish persistence, recall, correction, adaptation, transfer, generalization, and sustained self-improvement. Saving a fact is not proof of learning; retrieval is not proof of capability gain.

## Research findings
- **When Continual Learning Moves to Memory** (Hu, Long, Wang, 2026): external memory relocates the stability/plasticity problem into representation and retrieval. Abstract procedures transferred better than detailed trajectories in tested ALFWorld/BabyAI settings, but negative transfer harmed difficult cases. https://arxiv.org/abs/2604.27003
- **ContinualSkillBench** (2026): sequential experience often helps, but explicit skill maintenance is not uniformly better than in-context adaptation; gains vary by model/domain. https://arxiv.org/abs/2608.03874
- **AFTER** (2026): evaluates procedural skill reuse across tasks, roles, and models; specialization can limit transfer. https://arxiv.org/abs/2606.23127
- **Reflexion** (NeurIPS 2023) uses feedback-derived verbal reflections in episodic memory. https://proceedings.neurips.cc/paper/2023/hash/1b44b878bb782e6954cd888628510e90-Abstract-Conference.html
- **ExpeL** (2023) extracts and selectively recalls insights from experience. https://arxiv.org/abs/2308.10144
- **Voyager** (TMLR 2024) uses curriculum, skill library, and iterative feedback. https://arxiv.org/abs/2305.16291
- **Curiosity and the dynamics of optimal exploration** (2024) reviews uncertainty reduction and learning progress as curiosity mechanisms. https://doi.org/10.1016/j.tics.2024.02.001

## Memory classes
- **Episodic:** task/environment version, observations, actions, outcome, feedback, cost, provenance. Evidence, not instructions.
- **Semantic:** scoped claim, temporal validity, status, evidence, conflicts, version/supersession chain.
- **Procedural:** activation condition, preconditions, parameter slots, abstract steps, expected postconditions, verification, stop/failure/rollback, scope, non-applicability, parent episodes, validation report.
- **Working:** short-lived task/job state with expiry, size limits, and crash recovery.

## Epistemic status
Use [ADR-0006](DECISIONS/ADR-0006-epistemic-and-provenance.md) as the canonical definition. Claim support: `candidate`, `supported`, `corroborated`, `contested`, `refuted`. Object lifecycle: `active`, `superseded`, `archived`. Evidence trust zone: `untrusted`, `curated`, `quarantined`. "Unknown" is a query/response abstention, not a stored claim. A model's own repeated output is not independent corroboration. Record source families and observed time separately from ingestion time.

## Curiosity policy
Candidates arise from blocking unknowns, weak/stale high-impact claims, contradictions, recurring failures, uncertain procedure applicability, and discriminating experiments.

Provisional ranking:
`expected utility = P(useful result) × relevance × expected learning progress − compute − time − risk − interruption cost`

This is a testable heuristic, not a scientific law. Bound every job by deadline, compute/model-call budget, evidence depth, action count, duplicate suppression, cooldown, cancellation, and stop conditions. Compare against FIFO, random, uncertainty-only, and user-priority baselines. No always-on inference or web access by default.

### Implementation checkpoint — bounded scheduler slice

A deterministic, model-independent scheduler prototype is integrated in `integration/next` under [ADR-0011](DECISIONS/ADR-0011-bounded-curiosity-scheduler.md), merged from `feature/curiosity-engine` through PR #2. It accepts externally proposed candidates, validates normalized signals, ranks by expected value minus bounded cost/risk, suppresses duplicates, applies cooldowns, reserves multi-dimensional session budgets, enforces deadlines/queue/session/depth limits, supports pause/resume, and propagates cooperative cancellation tokens. It records actual resource overruns instead of hiding them.

This is **not yet autonomous curiosity**: it still does not generate questions, call a model, access the web, execute tools, or update knowledge. Durable sessions/jobs, idempotency, leases, budgets, cooldowns, cancellation, crash recovery, audit, SQLite backup, and JSONL interchange were added through ADR-0012 and merged into `integration/next` by PR #3. The frozen 100-seed synthetic ranking comparison passed against FIFO, deterministic-random, uncertainty-only, and user-priority-first baselines (100/100 seeds; see [benchmark protocol and results](CURIOSITY_RANKING_BENCHMARK.md)). Question generation and bounded research workers remain separate acceptance gates.

## Reflection implementation checkpoint

A first deterministic, read-only proposal engine is under development on `feature/reflection-engine` (ADR-0013). It flags candidate claims without curated support, contested claims, candidate procedures needing validation, old curated evidence, and exact duplicate records. It does not write memory, merge records, archive knowledge, invoke a model, or perform research. The engine passed Windows CI run [50304311913](https://github.com/Frankmg2704/PRIMUS/actions/runs/50304311913); it remains on its feature branch. Persistence of reflection runs/proposals and explicit human/host decisions remain separate stages.

## Consolidation and promotion
Consolidation is manual/event-triggered by default: select a small page; exclude quarantined/private/leased records; propose changes; validate against evidence/conflicts; write new versions; preserve parents and decision ledger; record cost/outcome; make jobs resumable and idempotent with backoff. Never silently delete or overwrite durable knowledge.

A procedure is candidate until tested on held-out tasks. If it helps one scope but harms another, narrow/split it. Retrieval uses relevance AND applicability, not semantic similarity alone. Failed application becomes counter-evidence. Archive from default recall while retaining history; deletion is a separate retention action.


## Request-only handoff implementation checkpoint

The initial `ResearchRequest` domain type is integrated as a bounded, in-memory handoff: it records a question, rationale, source candidate, expiry, and pending/supplied/declined/expired state. It contains no search, browser, HTTP, shell, or tool executor. It is not yet persisted in SQLite or exposed in the desktop interface. See [ADR-0014](DECISIONS/ADR-0014-curiosity-request-only-research.md).

## Conversational memory retrieval gate

Saving chat turns as episodic records is persistence, not proof of recall. The desktop candidate adds exact-identifier and topic-oriented retrieval tests, previous-conversation references, and a process-restart test. The retrieval layer must rank topic matches above generic word hits, handle Spanish inflection conservatively, and bring recent episodes into context for vague references such as "¿Ya hablamos de eso?". Actual Qwen answer correctness remains a separate end-to-end acceptance gate.
