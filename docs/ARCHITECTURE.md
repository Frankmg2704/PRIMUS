# PRIMUS preliminary architecture

**Status:** Research design, not implementation contract.  
**Last reviewed:** 2026-12-17

## 1. Initial deployment target

PRIMUS v0/v1 is a **local desktop-PC application**, initially targeting Windows. Linux support is desirable where it does not complicate the first release. The application is launched and used on the PC; no phone or Android app is part of the current scope. Do not introduce Android NDK, Kotlin/UniFFI, mobile packaging, or battery-specific engineering into the first implementation. Keep core interfaces portable where inexpensive so future reuse remains possible, but prioritize a complete, reliable PC application.

Initial reference hardware reported by the user: H81M-CT motherboard, Intel Core i3-4170 (2 physical cores / 4 threads, 3.70 GHz, AVX2), 8 GB RAM, AMD Radeon R7 200-series with 2 GB GDDR5 and approximately 90 GB/s memory bandwidth (user-reported), Windows. The user confirms there is no usable AI-inference acceleration in this setup. The exact SKU is not identifiable from the supplied reference photo; treat the card as display/graphics only. Inference is CPU-only; GPU offload is out of scope for v0/v1. PRIMUS core functions must work without loading a model.

## 2. Architectural objective

Keep the learning system independent of any one language model, inference engine, user interface, or host agent. PRIMUS owns durable knowledge, evidence, learning policy, curiosity scheduling, evaluation, and safety boundaries. Models are replaceable reasoning/generation services.

The initial architecture should be a modular monolith with explicit interfaces, not microservices. One process and one local database are easier to ship, inspect, test, back up, and run offline.

## 3. High-level layers

```text
 User / Host App / External Agent
             |
       PRIMUS API boundary
             |
      Safety & Budget Gate
             |
       PRIMUS Coordinator
       /       |        \
      /        |         \
 Memory     Learning   Curiosity
 Engine     Engine     Engine
   |           |          |
   +----- Knowledge ------+
         & Evidence
             |
      Reflection / Review
             |
    Model Adapter Interface
      /        |         \
 local LLM   embedder   optional tools
 llama.cpp   ONNX       approved connectors
```

The diagram is conceptual. The adapter can be called by more than one engine, but no engine may assume that a particular model exists.

## 4. Proposed modules

### 3.1 Core coordinator
Owns the bounded state machine and dispatches work. It does not contain business rules for every subsystem. Every job receives a deadline, cancellation token, resource budget, and audit context.

### 3.2 Memory engine
Stores and retrieves:
- **Episodic memory:** what happened, when, in which environment, and with what outcome.
- **Semantic memory:** claims, concepts, entities, relations, and supporting evidence.
- **Procedural memory:** candidate and validated methods, workflows, rules, and skills.
- **Working memory:** temporary state for the active task, with expiry and recovery rules.

Memory records are inspectable and versioned. The first implementation should use a local SQLite database. FTS5 is the baseline lexical index. Relations can start as normal relational tables. Vector indexing is optional and can be added only if benchmarks justify it.

### 3.3 Evidence and epistemic layer
Every durable claim should point to its provenance. A claim should carry:
- a stable identifier and normalized statement;
- kind/type and epistemic status;
- source/evidence references and capture time;
- observed/valid time where relevant;
- confidence or support level with explanation;
- links to related or contradicting claims;
- supersession/history metadata;
- review state and expiry policy, if applicable.

The accepted vocabulary is defined in [ADR-0006](DECISIONS/ADR-0006-epistemic-and-provenance.md). Claim support (`candidate`, `supported`, `corroborated`, `contested`, `refuted`), object lifecycle (`active`, `superseded`, `archived`), and evidence trust zone (`untrusted`, `curated`, `quarantined`) are separate axes. `unknown` is a query-time abstention, not a stored claim status.

These labels do not create truth automatically. Source credibility, independent corroboration, and calibrated abstention require explicit policies and tests. Never collapse model confidence into evidence quality.

### 3.4 Learning engine
Learning is an explicit pipeline, not a side effect of storing text:

1. Capture observation, feedback, task result, or external evidence.
2. Extract one or more candidate claims, relations, or procedure changes.
3. Check novelty, source, relevance, contradictions, and whether evidence is sufficient.
4. Add a versioned candidate to the knowledge store.
5. Run a validation step appropriate to its type.
6. Promote, retain as provisional, reject, or supersede the candidate.
7. Measure later retrieval and performance on new/held-out tasks.

A stored fact can improve recall without improving task capability. A learned procedure should be evaluated on a task family or safe simulator, not merely repeated verbatim.

### 3.5 Curiosity engine
Curiosity creates a ranked queue of investigation candidates from:
- unresolved questions that block a task;
- contradictions or stale claims;
- high-impact, low-confidence knowledge;
- recurring failures or repeated corrections;
- promising areas where a small experiment may improve performance.

Initial scoring hypothesis:

`priority = expected_learning_progress × relevance × success_probability
            − compute_cost − time_cost − risk_cost − interruption_cost`

This is a starting heuristic, not a scientifically settled formula. It must be tested against baselines such as FIFO, random, highest-uncertainty, and user-priority-first.

The first implementation slice is an isolated deterministic scheduler (ADR-0011), not a question generator or worker. It accepts candidate proposals from trusted internal producers, scores and leases one bounded job, and exposes a cooperative cancellation token. Persistent jobs, worker adapters, and autonomous research remain deferred.

The engine must have:
- per-job and per-session budgets;
- maximum search/experiment depth;
- cooldowns and duplicate-question detection;
- deadlines and cancellation;
- a hard stop when expected value falls below cost;
- no default always-on web access or inference.

### 3.6 Reflection and consolidation
Runs as a separate, resumable, idempotent maintenance job. It may:
- merge exact/near duplicates while preserving provenance;
- identify contradictions and stale claims;
- propose links and summaries;
- review low-value memories for archival;
- extract candidate procedures from repeated episodes;
- create a report of what changed and why.

It must not silently delete or rewrite authoritative knowledge. Consolidation outputs a decision ledger. Idle processing is optional and bounded; default idle CPU target is effectively zero.

### 3.7 Model adapter
A stable interface for text generation, structured extraction, embeddings, and optional scoring. Capability discovery must be explicit: an adapter may support generation but not embeddings or tool calling. Tests must use a deterministic fake adapter so core correctness does not require a model download.

Initial desktop model candidate: Qwen3.5-0.8B in GGUF Q4_K_M, run via llama.cpp on CPU. Start with a bounded 2K context and compare only safe CPU configurations (2 vs 4 threads) if useful; test 4K only after measuring available RAM. Do not enable the model's thinking mode in the first profile; the upstream model card warns that 0.8B may enter thinking loops. Do not implement GPU offload for the reference PC. These are initial test settings, not established performance results.

Candidate adapters to investigate:
- llama.cpp for local GGUF inference;
- ONNX Runtime for specific ONNX models and embedding/classification tasks;
- optional remote providers only as opt-in adapters, never required for core operation.

### 3.8 Safety and tool gateway
All tool or environment access passes a common policy gate. Separate permission classes for read, propose, write, execute, network, and irreversible actions. Record the request, policy decision, resource use, and outcome. Deny by default when the permission or budget is unclear.

## 5. Main task cycle

```text
IDLE
  -> OBSERVE
  -> CLASSIFY (question / feedback / evidence / task outcome)
  -> RETRIEVE (bounded, evidence-aware)
  -> PLAN (model-independent plan representation)
  -> POLICY CHECK
  -> ACT (only permitted actions)
  -> EVALUATE (outcome, evidence, cost)
  -> LEARN (candidate update and validation)
  -> COMMIT KNOWLEDGE + AUDIT
  -> RESPOND / QUEUE OPTIONAL CURIOSITY JOB
  -> IDLE
```

Not every user request needs every stage. A simple factual retrieval should not trigger web research, model inference, reflection, or a background learning cycle unnecessarily.

## 6. Storage direction

Initial candidate: one SQLite database, with migrations and explicit schema version. Suggested logical tables (names provisional):

- `memory_items`: content, type, status, timestamps, importance, lifecycle.
- `evidence`: source URI/identifier, source type, capture time, excerpt/hash, trust metadata.
- `memory_evidence`: many-to-many provenance links.
- `entities` and `relations`: typed edges and relation provenance.
- `episodes`: observations, task context, actions, outcomes, environment identifiers.
- `procedures`: versioned steps, preconditions, expected results, evidence, status.
- `procedure_trials`: validation runs, outcomes, metrics, failure details.
- `jobs`: durable bounded learning/reflection/curiosity tasks and checkpoints.
- `audit_events`: append-oriented record of state transitions and policy decisions.

Do not create all tables before the first use case is specified. This is a candidate domain map, not a final schema.

### Search strategy

Keep administrative inspection separate from answer retrieval:

1. Administrative search may expose active candidates and contested claims for human review, always showing support state, lifecycle, and provenance warnings.
2. Answer retrieval is a separate API. It returns only active claims in `supported` or `corroborated` state; it excludes candidates, contested/refuted claims, superseded/archived records, and evidence quarantined from support.
3. Both paths use SQLite filters before FTS5/BM25 ranking. Do not retrieve broadly and ask the LLM to decide which evidence is trustworthy.
4. Optional embeddings may improve candidate discovery, but they cannot promote epistemic state or bypass the evidence gate.
5. A bounded reranking stage is allowed only if it improves evidence coverage without weakening the deterministic eligibility filter.

The database must remain useful without any embedding model. FTS5 and derived indexes should be rebuildable where possible. See ADR-0006 for the claim/evidence state model.

## 7. Learning proof and acceptance tests

The first evaluation suite must measure at least:

- **Persistence:** knowledge survives process termination/restart and schema migration.
- **Recall:** correct information is retrieved with its evidence and timestamp.
- **Abstention:** unknown information is not invented.
- **Update:** newer supported knowledge supersedes an outdated claim while history remains inspectable.
- **Contradiction:** incompatible claims are surfaced, not merged into a false consensus.
- **Procedure acquisition:** repeated episodes create a candidate procedure with explicit preconditions.
- **Transfer:** the procedure improves a held-out task not copied from the training episodes.
- **Curiosity:** selected investigations produce measurable uncertainty reduction or performance gain.
- **Budget compliance:** curiosity/reflection stops at deadline, memory, CPU, model-call, or action limits.
- **Resource cost:** startup, idle RSS, peak RSS, CPU time, storage growth, and latency are recorded.

LongMemEval and LoCoMo can be external conversational-memory baselines. LongMemEval-V2 can inform environment/workflow memory tests. None alone demonstrates general autonomous learning.

## 8. Resource and autonomy policy

Do not freeze numeric budgets based on guesses. Establish desktop PC reference profiles, then benchmark them. Initial principle:
- no loaded model for a pure memory read;
- lazy-load optional embedding/model runtimes;
- no perpetual polling loop;
- no autonomous network research unless an explicit policy grants it;
- persist job checkpoints before risky/long work;
- use bounded queues and deduplication;
- expose a clear pause/stop control;
- record resource use and explain why a job ran.

## 9. Open design gates

- Choose a narrow first environment/task for genuine skill learning.
- Finalize epistemic status semantics and how evidence confidence is represented.
- Decide whether SQLite is canonical source-of-truth or whether a human-readable Markdown layer is canonical.
- Specify model adapter error, timeout, cancellation, and structured-output contracts.
- Specify tool permission policy and audit schema.
- Determine the simplest reliable Windows desktop host and packaging approach.
- Validate Qwen3.5-0.8B quality and latency for Spanish/English tasks on the reference PC.
- Select test datasets and create a holdout set that is never used to tune the curiosity score.


## 10. Research-driven constraints
- Raw episodes are evidence, not automatically reusable instruction.
- Candidate procedures include activation conditions, preconditions, scope, failure modes, parent episodes, and validation results.
- Explicit procedure memory is compared with a same-policy bounded recent-context baseline.
- Record negative transfer: memory can harm tasks even when retrieved content is semantically similar.
- Memory formation is a trust boundary: model-generated text and external content remain untrusted until provenance/safety checks.
- Memory poisoning tests span write, persistence, later retrieval, downstream decision, and selective repair.
- Consolidation is manual/event-triggered by default; bounded, resumable, idempotent, and auditable.
- SQLite is provisional canonical storage; FTS5 must be verified on each target.
- See docs/LEARNING_AND_CURIOSITY.md, docs/SECURITY_MODEL.md, docs/EVALUATION_PLAN.md, and ADR-0002/0003.
