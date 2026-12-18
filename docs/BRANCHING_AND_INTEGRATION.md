# PRIMUS Branching and Integration Policy

**Status:** Active development policy  
**Integration branch:** `integration/next`  
**Stable branch:** `main`

## Goals

Develop subsystems in isolated branches, validate them independently, and integrate only reviewed changes into one coherent candidate. `main` is release-only and must not be used as a working branch.

## Branch roles

| Branch pattern | Responsibility | Destination |
|---|---|---|
| `main` | Accepted stable releases only | None; release-only |
| `integration/next` | Shared next-release candidate | `main`, after acceptance |
| `feature/memory-*` | Persistent memory, retrieval, evidence, consolidation | `integration/next` |
| `feature/learning-*` | Procedure learning, applicability, generalization | `integration/next` |
| `feature/curiosity-*` | Unknown detection, question generation, research budgets | `integration/next` |
| `feature/reflection-*` | Self-evaluation, error detection, revision proposals | `integration/next` |
| `feature/models-*` | Model adapters and local inference backends | `integration/next` |
| `feature/security-*` | Threat model, audit, resource limits, storage protection | `integration/next` |
| `feature/windows-*` | Desktop application, installer, Windows lifecycle | `integration/next` |
| `experiment/*` | Research prototypes and controlled experiments | Never merge directly; promote reviewed work into a feature branch |

Existing feature branches may have different historical bases. Do not rebase or force-push them merely to make their history look uniform. Compare changes with the integration base and resolve conflicts through reviewed pull requests.

## Required workflow

1. Create or continue a narrowly scoped feature branch. Keep unrelated subsystems out.
2. Add tests and documentation with the implementation. Preserve the repository-wide limit of 500 lines per source file.
3. Run local checks where possible and require the relevant GitHub Actions workflow to pass.
4. Open a pull request into `integration/next`; describe scope, design decisions, test evidence, known limitations, and rollback strategy.
5. Review the diff for accidental coupling, secrets, unsafe defaults, unbounded resource use, and unrelated changes.
6. Merge only when required checks pass. Prefer small, reversible PRs.
7. Run integration tests against the combined candidate after each meaningful merge. A feature passing alone does not prove compatibility with the whole application.
8. Promote `integration/next` to `main` only after release acceptance, regression tests, and explicit project-owner approval.

## Integration gates

- Source-file line limit: no source file over 500 lines.
- Formatting, unit tests, static analysis, and release build pass.
- Feature-specific tests and reproducible test reports are retained.
- Cross-component tests pass on the combined integration branch.
- Persistent data migrations have upgrade, rollback/recovery, and integrity coverage.
- No feature may silently promote unverified experience into trusted knowledge.
- Offline-first operation and model-provider independence remain architectural constraints.
- Windows candidate must pass installer, startup, model discovery, shutdown, offline, persistence, and uninstall acceptance tests.
- Hardware performance must be measured on the target PC; CI success is not a substitute for real-device acceptance.

## Current branch inventory

| Branch | Current purpose | Disposition |
|---|---|---|
| `main` | Stable baseline | Untouched by development |
| `integration/next` | Consolidation point | Based on the complete Windows desktop candidate; curiosity scheduler and LAB-001 learning work remain isolated; no research feature branch merged yet |
| `feature/lab001-v04-typed-graph` | Typed procedure-learning experiment | Two task families × three SQLite seeds passed; C0–C4 classifier-control and adversarial tests are under validation |
| `feature/curiosity-engine` | Bounded curiosity scheduler | Isolated scheduler prototype; Windows CI and policy-baseline evaluation pending |
| `feature/windows-desktop-installer` | Windows GUI and installer candidate | CI validated; manual target-PC acceptance remains |
| `feature/qwen35-llama-integration` | Qwen 3.5 / llama.cpp integration | Included in the Windows candidate lineage; target-PC inference/performance remains |

## Important distinction

A green CI run proves only the checks in that workflow. It does not certify general intelligence, unrestricted autonomous learning, production security, or performance on the user's PC. Research claims must remain proportional to the tested scope.
