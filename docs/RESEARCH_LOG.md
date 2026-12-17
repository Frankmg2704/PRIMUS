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


## 2026-12-17 — deeper research and source-code inspection

### Continual learning and experience transfer
- **When Continual Learning Moves to Memory** (Hu, Long, Wang, 2026): https://arxiv.org/abs/2604.27003. The paper separates experience representation from memory organization/retrieval. It reports abstract procedures transferring better than detailed trajectories in tested sequential ALFWorld/BabyAI settings, while negative transfer harms difficult cases. Implication: keep episodes as evidence, selectively distill procedures, encode scope, test harmful reuse.
- **ContinualSkillBench** (Guan et al., 2026): https://arxiv.org/abs/2608.03874. Five domains with 100 interconnected subtasks each. In-context adaptation is comparable to explicit skills on average; explicit skills help selectively. Implication: compare skills with a same-policy bounded recent-context baseline.
- **AFTER** (Belikova et al., 2026): https://arxiv.org/abs/2606.23127. 382 tasks, six roles, 22 procedural skills, with local/cross-task/cross-role/cross-model evaluation. Implication: procedures need scope and transfer validation.
- **Reflexion** (NeurIPS 2023): https://proceedings.neurips.cc/paper/2023/hash/1b44b878bb782e6954cd888628510e90-Abstract-Conference.html — feedback-derived reflections; treat as candidate knowledge.
- **ExpeL** (2023): https://arxiv.org/abs/2308.10144 — extracts and selectively recalls experience insights.
- **Voyager** (TMLR 2024): https://arxiv.org/abs/2305.16291 — curriculum and iterative skill library; executable skills deferred due risk.

### Curiosity
Poli et al. (2024), *Curiosity and the dynamics of optimal exploration*: https://doi.org/10.1016/j.tics.2024.02.001. Supports studying uncertainty reduction and learning progress rather than novelty count alone. PRIMUS will compare its bounded curiosity heuristic against FIFO, random, uncertainty-only, and user-priority baselines.

### Memory security
OWASP 2026 identifies Memory & Context Poisoning: https://genai.owasp.org/agentic-applications-2026/asi06-memory-context-poisoning/
Research: MPBench https://arxiv.org/abs/2606.04329; MemPoison https://arxiv.org/abs/2607.14651; MemSecBench https://arxiv.org/abs/2607.27080.
Implication: security is a core memory-write/retrieval design concern. Add trust zones, provenance, quarantine, namespace isolation, no self-corroboration, and a permission gate independent of model/memory.

### Source code, tests, and licenses inspected
All four repositories below had their exact LICENSE files read; each declares MIT. Code/tree and selected tests were inspected on 2026-12-17.

- **oxgeneral/agentmem** — https://github.com/oxgeneral/agentmem. Inspected its ~130KB core.py and tests/test_core.py. Tests include FTS-only store with no embedder and deterministic HashEmbedding; coverage includes CRUD, namespaces, versioning, consolidation, procedures, migrations, import/export. Useful feature reference; central monolithic module is a maintainability caution.
- **OpenAgentHQ/localmem-mcp** — https://github.com/OpenAgentHQ/localmem-mcp. Inspected store/search/tests. Hybrid retrieval blends FTS5 and cosine; query terms are quoted to avoid accidental FTS operators. update() mutates row in place; delete() removes it, so no temporal assertion history. Embedding model download is not acceptable as mandatory baseline.
- **tigerless-labs/agent-memory** — https://github.com/tigerless-labs/agent-memory. Inspected Store, Manage.sleep(), dreaming.py, and tests. Markdown is canonical; SQLite derived index. Single write path; bounded proposal menu; decision ledger; reports; resumable/event-driven claims and locks. Strong auditability patterns, but substantial Python 3.12+ and host integration.
- **AtomicBot-ai/atomic-agent** — https://github.com/AtomicBot-ai/atomic-agent. Inspected MemoryStore, lesson store, formation/retrieval docs, consolidator, lesson-application e2e test, bounded-growth note. FTS5 baseline, optional embeddings with fallback/scan ceiling; immutable lessons with activation and parent episodes; bounded candidate pages, leases, backoff and separate reflection path. The inspected e2e verifies lesson creation and later mention, not broad held-out transfer. Its E15 bounded-growth note is explicitly a scaffold without runner; not measured evidence.

### Rust/Android and SQLite caveats
- Rust Android targets support std but are Tier 2 and require NDK cross-compilation: https://doc.rust-lang.org/rustc/platform-support/android.html
- UniFFI generates Kotlin bindings but does not package the native library; lifecycle/threading must be tested: https://mozilla.github.io/uniffi-rs/ and https://mozilla.github.io/application-services/book/android-faqs.html
- FTS5 must be enabled in the exact SQLite build: https://www.sqlite.org/fts5.html and https://www.sqlite.org/compile.html
- rusqlite bundled SQLite option: https://github.com/rusqlite/rusqlite

### Decisions updated
1. Separate episodes, semantic claims, and procedural memory.
2. Candidate procedures carry activation/preconditions/scope/failure modes/parent evidence/validation.
3. Record negative transfer and compare explicit skills with recent-context baseline.
4. Memory poisoning is a first-release architecture threat.
5. SQLite remains a prototype candidate; verify FTS5 on every target.
6. Consolidation is bounded, resumable, idempotent, and event-triggered by default.


## 2026-12-17 — corrected reference PC and initial local model

The user corrected the target machine. The previous i3-12100/16 GB specification was wrong and must not be used.

**Authoritative reference PC:**
- H81M-CT motherboard
- Intel Core i3-4170, 2 cores / 4 threads, 3.70 GHz, AVX2
- 8 GB RAM
- AMD Radeon R7 200-series with 2 GB GDDR5
- Windows

Intel's specification page confirms 2 cores, 4 threads, 3.70 GHz, and AVX2:
https://www.intel.com/content/www/us/en/products/sku/77490/intel-core-i34170-processor-3m-cache-3-70-ghz/specifications.html

The exact Radeon submodel is not yet known. No GPU inference backend should be treated as supported until the exact board, driver, and llama.cpp backend are tested. CPU is mandatory baseline.

### Qwen3.5-0.8B evaluation

Official model: https://huggingface.co/Qwen/Qwen3.5-0.8B

The official model card identifies Qwen3.5-0.8B as a 0.8B-parameter model and says it defaults to non-thinking mode. It specifically warns that thinking mode can cause loops on this smallest variant. PRIMUS should keep thinking disabled initially and enforce output limits, timeouts, cancellation, and repetition/loop checks.

GGUF quantization source inspected:
https://huggingface.co/axteam/Qwen3.5-0.8B-GGUF

The inspected Q4_K_M derivative is listed at 542 MB, Q8_0 at 834 MB. The GGUF includes the text model/chat template but not the vision encoder. The quantization card says the MTP layer in these files requires llama.cpp b9180 or newer; use a current compatible build. Its reported quality check used an NVIDIA B200 GPU, so it is not predictive of target-PC speed or quality.

**PRIMUS conclusion:** Qwen3.5-0.8B Q4_K_M is a reasonable first benchmark candidate for the 8 GB PC, not a proven default yet. Start CPU-only, compare 2K/4K context and 2/4 threads, measure peak RSS/latency, test Spanish quality/structured extraction, and keep model weights out of deterministic core responsibilities.

### Desktop profile correction
The desktop-first ADR and all active technical documents now use the corrected PC profile. Android and mobile remain deferred; the first release is a Windows desktop application.


### GPU inference clarification from the project owner

The user supplied a reference image of the AMD Radeon R7 200-series board and confirmed the actual configuration has 2 GB GDDR5, approximately 90 GB/s memory bandwidth (user-reported), and no usable AI-inference acceleration. The photo alone does not establish the precise GPU SKU. Therefore PRIMUS v0/v1 must treat the card as a display/graphics device and use CPU-only inference. Do not spend implementation effort on ROCm, OpenCL, Vulkan GPU offload, or other Radeon inference backends for this machine unless the project owner later explicitly revises this constraint.
