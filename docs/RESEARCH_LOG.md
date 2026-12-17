# PRIMUS research log

**Last reviewed:** 2026-12-17  
**Status:** Initial research pass; conclusions are provisional.  
**Purpose:** A dated record of evidence and implications. This file must be updated after each meaningful research batch.

## How to use this log

For each research entry, record:
1. the question;
2. sources and date reviewed;
3. what the sources actually demonstrate;
4. what PRIMUS can learn from them;
5. limitations, possible conflicts, and next verification.

Do not treat repository README claims as independently reproduced benchmark results. Do not infer implementation behavior from a project's marketing summary when source code or tests are needed.

## 2026-12-17 — initial research pass

### A. Open-source implementations reviewed

#### 1. oxgeneral/agentmem
Source: https://github.com/oxgeneral/agentmem (README reviewed 2026-12-17; MIT license stated by repository).

What it provides, according to its README:
- One SQLite database with FTS5 keyword retrieval and optional vector retrieval.
- Multiple memory tiers: core, learned, episodic, working, and procedural.
- Namespaces, temporal version chains, entity links, importance scoring, consolidation, and maintenance commands.
- A dependency-light mode, with optional small embedding dependencies.

PRIMUS implications:
- Start from a single durable local database and lexical search, not a multi-service vector stack.
- Separate memory kinds and lifetimes; short-term working state must expire independently from durable knowledge.
- Version facts with explicit supersession rather than destructive in-place overwrites.
- Treat entity extraction and consolidation as separate modules with tests.

Caveats:
- Latency, install size, throughput, and quality figures in the README are project-reported. They have not been reproduced by PRIMUS.
- The repository is a memory implementation, not proof of autonomous curiosity or generalized learning.

#### 2. OpenAgentHQ/localmem-mcp
Source: https://github.com/OpenAgentHQ/localmem-mcp (README reviewed 2026-12-17; MIT license stated by repository).

What it provides, according to its README:
- A small Python library and MCP wrapper around a single SQLite file.
- FTS5 lexical search combined with local embedding similarity.
- Recall is described as avoiding LLM calls; embeddings are generated locally.
- It documents an approximately 90 MB one-time embedding-model download for its default setup.

PRIMUS implications:
- A deterministic local recall path can avoid spending model tokens on every memory lookup.
- Exact keyword retrieval matters for identifiers, errors, names, and technical strings; semantic search should augment rather than replace it.
- Optional embeddings can improve paraphrase retrieval but impose download, storage, startup, and memory costs.

Caveats:
- The default model download makes the first-run path not immediately offline unless the model is bundled or already present.
- Memory search alone does not generate validated new knowledge or improve a procedure.

#### 3. tigerless-labs/agent-memory
Source: https://github.com/tigerless-labs/agent-memory (README and memory design notes reviewed 2026-12-17; repository reports Python 3.12+).

What it provides, according to the README:
- Plain Markdown files as source of truth, with a rebuildable SQLite index.
- Local ranked retrieval that returns file paths/pointers.
- Boundary-triggered durable writes and a separate sleep-time Manage/consolidation layer.
- Value-based forgetting, proposal/decision records, and bounded sleep processing.

PRIMUS implications:
- Preserve human-inspectable memory and make indexes rebuildable.
- Treat consolidation as a separate, auditable maintenance operation.
- Record consolidation proposals and decisions; do not silently mutate long-term knowledge.
- A job must be resumable and idempotent after interruption.

Caveats:
- Its lifecycle is shaped around supported coding-agent hosts and their session hooks. PRIMUS should not assume that those host events exist.
- Markdown-as-source-of-truth versus SQLite-as-source-of-truth remains an architecture decision to test. A hybrid export/inspection format may be sufficient for PRIMUS's first version.

#### 4. AtomicBot-ai/atomic-agent
Sources:
- https://github.com/AtomicBot-ai/atomic-agent
- https://github.com/AtomicBot-ai/atomic-agent/blob/main/src/memory/README.md
- https://github.com/AtomicBot-ai/atomic-agent/blob/main/package.json

README, memory module note, and package metadata reviewed 2026-12-17. The repository declares MIT license and a Node.js 25.7+ engine in the inspected package metadata.

What it provides, according to its README and memory module documentation:
- A local-first desktop agent built in TypeScript/Node, with llama.cpp used as an inference backend.
- SQLite/FTS5 notes and optional embeddings, profile facts, links, lessons, procedures, voting, reflection, and scheduled consolidation.
- Memory responsibilities are split across stores, context provider, reflection runner, and consolidator.
- It includes dedicated memory-evaluation scripts and references LoCoMo and LongMemEval.

PRIMUS implications:
- Separate memory formation from memory retrieval and prompt/context rendering.
- Distill reusable lessons and procedures from repeated episodes, rather than saving only facts.
- Use explicit tests/evaluations for memory behavior.
- Keep reflection off the critical response path and give it a bounded lifecycle.

Caveats:
- It is a broad desktop/operator agent, not a minimal learning kernel.
- Its Node dependency tree and desktop/tooling scope are not a useful target for PRIMUS's low-resource core without selective benchmarking.
- Its own architecture must be studied more deeply before borrowing specific behavior.

#### 5. mem0ai/mem0
Sources:
- https://github.com/mem0ai/mem0
- https://arxiv.org/abs/2504.19413

README and paper abstract reviewed 2026-12-17. Repository states Apache-2.0 for the open-source project.

What it contributes:
- A memory-centric approach that extracts, consolidates, and retrieves salient information.
- User/session/agent memory levels, with graph-enhanced relationships in some configurations.
- Research reports improvements on conversational memory benchmarks and reduced token/latency overhead compared with full-context baselines.
- The current README distinguishes the managed platform from the open-source SDK and says some reported benchmark optimizations are proprietary to the managed offering.

PRIMUS implications:
- Memory extraction, update policy, graph relations, and retrieval should be evaluated as distinct stages.
- Compare token/context cost against recall quality, not accuracy alone.
- Be explicit about which results are available in open source and which depend on hosted/proprietary components.

Caveats:
- Mem0 is a memory layer for LLM systems, not a complete autonomous-learning architecture.
- A service or LLM-dependent extraction pipeline must not become a mandatory PRIMUS dependency.

### B. Scientific and evaluation foundations

#### Curiosity and learning progress
Source: Poli et al., “Curiosity and the dynamics of optimal exploration,” Trends in Cognitive Sciences, May 2024: https://doi.org/10.1016/j.tics.2024.02.001

The review describes curiosity as more than novelty seeking. It discusses the relationship between exploration, uncertainty, and perceived learning progress.

PRIMUS implication:
- Do not select investigations solely because a subject is new or surprising.
- Prefer questions where exploration is expected to reduce uncertainty or improve future capability.
- Score candidate investigations against relevance, expected progress, probability of success, cost, and risk.
- Measure whether an investigation actually changes later performance; otherwise the curiosity policy can reward busywork.

Limitation:
- This is a cognitive-science review, not a validated recipe for an LLM agent. PRIMUS must operationalize and test its own scoring policy.

#### LongMemEval
Sources:
- Wu et al., “LongMemEval: Benchmarking Chat Assistants on Long-Term Interactive Memory,” https://arxiv.org/abs/2410.10813
- Project and dataset: https://github.com/xiaowu0162/LongMemEval

LongMemEval provides 500 questions covering information extraction, multi-session reasoning, temporal reasoning, knowledge updates, and abstention.

PRIMUS implication:
- Include temporal updates and the ability to say “not known” in the acceptance suite.
- Test whether a retrieved answer is grounded in supporting evidence, not merely plausible.
- Treat this as a conversational-memory benchmark, not a complete learning benchmark.

#### LongMemEval-V2
Source: https://arxiv.org/abs/2605.12493

This 2026 extension studies long-term agent memory from histories of specialized web-agent environments. Its tasks include static state recall, dynamic state tracking, workflows, environment-specific pitfalls, and awareness of task premises.

PRIMUS implication:
- This is closer to reusable experience than conversational personalization alone.
- PRIMUS should test whether an agent can convert interaction histories into procedural knowledge and then use that knowledge in a new task.

#### LoCoMo
Source: Maharana et al., ACL 2024, “Evaluating Very Long-Term Conversational Memory of LLM Agents”: https://aclanthology.org/2024.acl-long.747/
Dataset/code: https://github.com/snap-research/LoCoMo

LoCoMo studies long conversational histories and includes question answering, event summarization, and multimodal dialogue tasks.

PRIMUS implication:
- Use LoCoMo as one external memory baseline, with explicit awareness of its conversational focus.
- Add PRIMUS-specific tests for skill acquisition, correction, and transfer.

### C. Language and runtime evidence

- Rust ownership rules are designed to provide memory-safety guarantees without requiring a garbage collector: https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html
- rustup documents cross-compilation targets, including Android targets, and notes the need for an Android NDK/linker toolchain: https://rust-lang.github.io/rustup/cross-compilation.html
- Mozilla UniFFI can compile Rust components as shared libraries and generate bindings for Kotlin, Swift, Python, and other languages: https://github.com/mozilla/uniffi-rs
- Google's Android NDK supports native C/C++ libraries callable from Java/Kotlin through JNI: https://developer.android.com/ndk/guides
- ONNX Runtime documents mobile inference on Android and iOS, with Android Java/C/C++ packages and CPU/NNAPI/XNNPACK execution options: https://onnxruntime.ai/docs/get-started/with-mobile.html
- Kotlin Multiplatform is documented as a production-ready way to share selected business logic across supported targets: https://kotlinlang.org/docs/multiplatform/kmp-overview.html
- Go's official GC guide explains the runtime CPU/memory trade-off controlled by collection frequency and heap goals: https://go.dev/doc/gc-guide
- PyO3 supports Rust extensions for Python and embedding Python in Rust binaries: https://github.com/PyO3/pyo3

PRIMUS implication:
Rust is a credible cross-platform runtime candidate; Kotlin integration is technically plausible; inference can remain behind native adapters. A feasibility spike is still required before freezing the choice.

### D. Preliminary conclusions

1. A compact relational store plus FTS5 is the lowest-complexity baseline. Add semantic embeddings only if a measured benchmark demonstrates meaningful gains for the target corpus and device.
2. Preserve provenance, time, epistemic state, and version relationships as first-class data, not prompt decorations.
3. Use separate memory formation, retrieval, learning, reflection, and action-policy components.
4. Treat procedures/skills as testable objects. A candidate procedure is not learned knowledge until it passes held-out tests.
5. Curiosity must optimize expected learning progress under an explicit budget, not maximize the number of searches or stored memories.
6. Keep the runtime model-independent and make model calls optional for deterministic memory operations.
7. Rust is the leading core-language candidate, but it must pass host, Android, SQLite, and binding feasibility tests.

## Research backlog

- [ ] Inspect implementation and test suites, not just READMEs, for candidate memory repositories.
- [ ] Review continual-learning methods: replay, regularization, parameter isolation, external memory, and hybrid methods.
- [ ] Review knowledge provenance, temporal databases, truth-maintenance, confidence calibration, and contradiction resolution.
- [ ] Review active learning, value of information, novelty, uncertainty reduction, and learning-progress reward.
- [ ] Define a PRIMUS benchmark with task outcomes and held-out transfer.
- [ ] Compare Rust SQLite/FTS5/vector options and Android bindings with a working prototype.
- [ ] Review license and dependency transitivity before any code reuse.

## Source review policy

Repository metrics, stars, README benchmark claims, and package-size claims are snapshots, not proof. Recheck source files, commit history, license, dependencies, and tests before basing architecture on an external project.
