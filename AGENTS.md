# Instructions for contributors and AI agents

## First read

Before researching, designing, coding, testing, or changing project direction, read these files in order:

1. `PROJECT_STATE.md` — authoritative current checkpoint and active checklist.
2. `docs/RESEARCH_LOG.md` — evidence, sources, findings, and unresolved questions.
3. The relevant design or decision document under `docs/`.

Do not rely on conversational memory as the project's source of truth. The repository is the durable record.

## Project mission

PRIMUS explores a lightweight, local-first, model-independent system that accumulates useful knowledge and improves its future decisions from evidence and evaluated experience. It is not merely a chat-history store or a wrapper around one model.

The project must distinguish:
- persistence from learning;
- retrieval accuracy from capability improvement;
- facts from hypotheses and unknowns;
- model-generated claims from independently supported evidence;
- useful curiosity from uncontrolled background activity.

## Working rules

- Before implementation, read and apply the project-local skills in `.agents/skills/`: `primus-design-first`, `primus-tdd`, `primus-systematic-debugging`, `primus-branch-isolation`, `primus-code-review`, and `primus-verification`. These are versioned contributor/agent procedures, not permission to bypass project policy.
- Curiosity is request-only: it may formulate a research request for the user/host, but must never search, browse, call HTTP, invoke tools, or launch a research worker itself. Only user/host-supplied material may enter the evidence review path.

- Keep `main` stable. Perform research, experiments, and implementation on named branches.
- Never force-push, rewrite public history, delete user work, or change repository settings.
- Prefer small, reviewable commits with descriptive messages.
- Do not copy code from reference projects without checking the exact license and attribution obligations. Prefer learning from documented patterns and implementing PRIMUS independently.
- Do not introduce mandatory cloud services, paid APIs, large embedding models, or fine-tuning as core requirements.
- No autonomous external side effects by default. Network access, file mutation, shell execution, and other tools must pass explicit policy and budget checks.
- Keep heavy model inference behind replaceable adapters. The core must remain testable with deterministic fake models.
- Do not claim a learning capability is implemented until an automated test demonstrates it.
- Do not invent benchmark results, device performance, resource ceilings, or source findings.

## Required checkpoint discipline

At the end of every meaningful research or development task:

1. Update `PROJECT_STATE.md` with the actual current branch, latest verified commit, completed work, blockers, and next action.
2. Update `docs/RESEARCH_LOG.md` when new evidence, sources, or research conclusions appear.
3. Update the relevant design document and roadmap checkboxes.
4. Record material architectural choices in an ADR under `docs/DECISIONS/`.
5. Include source URLs and the date reviewed. Separate source claims from PRIMUS conclusions.
6. Run the available validation checks and record exactly what passed and what was not run.

If a conclusion changes, do not silently erase the old one. Explain why and supersede the old decision.

## Definition of done

A research task is done when its findings, source links, confidence/limitations, implications for PRIMUS, and next verification step are in the repository.

An implementation task is done when the change is tested, the result is recorded, and the branch/commit can be independently inspected.


## Desktop implementation constraints

- Initial target is Windows on the H81M-CT / Intel i3-4170 / 8 GB RAM reference PC.
- CPU-only inference; do not spend effort on Radeon GPU inference or Android/mobile.
- Keep the first vertical slice model-free and small. Do not add Qwen/llama.cpp until SQLite/FTS5 persistence and tests pass.
- Never report tests as passing unless a CI or local execution result is available. Update PROJECT_STATE.md and docs/ROADMAP.md with measured evidence, not assumptions.
