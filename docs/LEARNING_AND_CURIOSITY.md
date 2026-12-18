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

## 2026-12-18 — request-only research handoff and conversational recall

The request-only boundary is represented by a durable `ResearchRequest` model. It converts a curiosity candidate into a bounded user handoff with an expiry and pending/supplied/declined/expired states. PR #11 merged SQLite schema v4 persistence, versioned terminal transitions, append-only decision events, immutable request fields, backup/restore coverage and portable JSONL v3 export/import. Legacy JSONL v1/schema2 and v2/schema3 remain importable and migrate forward with audit entries. The core API is model-independent and receives time from the caller; it adds no timer, browser, network, search, shell, external tool or research worker. See [ADR-0014](DECISIONS/ADR-0014-curiosity-request-only-research.md) and the durable persistence decision in the PR #11 implementation history.

**Remaining boundary:** `supplied` records the user's decision that information was provided; this slice does not yet store the supplied text as an untrusted content object, parse it, or promote it to evidence. CLI/desktop queue and response intake remain separate work.

The Qwen chat adapter now has a tested conversational-recall path:
- Every user/assistant exchange is persisted as a provisional, unverified `episode` in SQLite by the Rust backend. The model does not write to SQLite directly; retrieved episodes are supplied in its context.
- Leading explicit remember commands such as “recuerda”, “memoriza”, “no olvides”, “ten presente”, “acuérdate”, “registra”, “anota” and “apunta” are handled deterministically before model inference: Rust extracts the user-supplied value, writes the full exchange as a provisional episode, and confirms the exact value only after SQLite returns success. A failed insert produces an explicit failure message; Qwen cannot falsely claim it saved something. File-operation requests such as “guarda el archivo” are deliberately not treated as memory commands.
- Recall questions (“¿Recuerdas...?”) are not treated as save commands. Qwen remains responsible for interpreting retrieved prior discussions and answering semantic follow-ups.
- Retrieval searches prior episodes through FTS5, prioritizes exact alphanumeric identifiers, and searches meaningful terms individually so one unhelpful word does not hide an older matching topic.
- Explicit referential questions such as “¿Eso ya lo hablamos?” receive up to the three most recent episodes.
- If lexical retrieval finds no matching episode for an ordinary question, the backend provides at most two recent episodes labelled as **low-confidence candidates**. Qwen is instructed to use them only when the meaning really fits and not to force a relationship.
- When lexical retrieval does find an older relevant topic, unrelated recent candidates are not added.
- The system prompt explains that PRIMUS's backend saves every chat turn and retrieves prior episodes; Qwen must not confuse the lack of direct SQLite access with absence of persistent memory. It must also distinguish remembering what was said from verifying whether it is true.

Regression tests cover same-session retrieval, prior-session retrieval, referential follow-up, older-topic retrieval after an unrelated later exchange, SQLite reopen, and paraphrase fallback without shared lexical terms. The Windows CI model-backed test launches a first Qwen process to memorize `NARANJA-731`, exits it, launches a **fresh second process** using the same database, and asks “¿Cómo bautizamos esa pieza?”—without repeating the original search terms. Qwen returned the exact identifier; SQLite doctor reported `schema_version=3`, `sqlite_integrity=ok`, and `fts5_integrity=ok`.

**Known limit:** this is bounded conversational recall, not full semantic search over the entire archive. The fallback only exposes the two most recent episodes when lexical retrieval misses; an older discussion phrased with completely different words can still be missed if it is not among those candidates. A future optional model-independent embedding/topic index needs its own measured CPU/RAM/storage/quality gate; it is not a mandatory dependency for the current lightweight baseline.

## 2026-12-18 — backend-enforced provenance for recalled identifiers

The real Qwen integration test exposed a remaining reliability gap: the model could return the exact identifier from a prior episode but omit its source attribution or add unsupported claims such as “verified” or “unique”. A prompt-only instruction was insufficient for the small local model.

A narrow Rust response safeguard was implemented on `fix/conversation-provenance-attribution` and merged into `develop` through PR #9 (see accepted [ADR-0015](DECISIONS/ADR-0015-episodic-recall-provenance.md)):
- It activates only when a retrieved episodic-context section is present.
- It looks for an identifier containing letters and digits in the model answer, then requires an exact match in the retrieved episode text.
- For an exact match, it replaces the free-form answer with a deterministic attribution that says the identifier appeared in the prior conversation episode and explicitly does not establish truth, verification, or uniqueness.
- It leaves ordinary answers unchanged, does not invent identifiers absent from the episode, and does not relabel identifiers that appear only in approved factual memory.
- It does not promote the episode to a fact or change its provisional lifecycle.

Regression tests cover exact episode match, replacing unsupported certainty claims, absent identifiers, approved-fact-only context, and ordinary answers. Rust CI runs 50337419236 (push) and 50337490766 (PR) passed. Windows workflow 50337490679 passed both the installer and real Qwen inference jobs. The fresh second process returned the deterministic provenance response: «En el episodio de conversación anterior aparece el identificador NARANJA-731. Este recuerdo refleja lo que se dijo; no confirma que el dato sea verdadero, esté verificado o sea único.» The uploaded Qwen transcript is artifact 17243549869; the Windows installer is artifact 17245660512.

