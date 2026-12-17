# PRIMUS changelog

This file records user-visible and architectural changes. Detailed implementation state and exact next actions live in `PROJECT_STATE.md`; verification evidence lives in `docs/PROTOTYPE_TEST_REPORT.md`.

## Unreleased — `prototype/desktop-core`

### Added
- Rust desktop core using local SQLite and FTS5, with a Windows x86-64 release build.
- Schema v2 design in [ADR-0006](docs/DECISIONS/ADR-0006-epistemic-and-provenance.md).
- Separate claim support states (`candidate`, `supported`, `corroborated`, `contested`, `refuted`), object lifecycle (`active`, `superseded`, `archived`), and evidence trust zones (`untrusted`, `curated`, `quarantined`).
- Transactional v1-to-v2 migration preserving record IDs, text, timestamps, legacy status, source notes, and supersession history.
- First-class evidence records with source family, origin, optional locator/title/hash/excerpt, observed/captured/ingested timestamps, trust-zone review, and claim/evidence relations.
- Append-oriented audit events for schema migration, claim/evidence creation, source links, evidence review, support-state transitions, supersession, and refutation.
- Deterministic source-family support policy: one curated family supports a claim; two distinct curated families may corroborate; curated contradiction makes a claim contested.
- Explicit evidence quarantine and claim refutation, retaining history.
- Separate administrative `search` and answer-safe `answer-search`. The latter only returns active `supported` or `corroborated` claims and abstains when no eligible evidence-backed match exists.
- CLI commands: `evidence-add`, `evidence-link`, `evidence-review`, `evidence-list`, `answer-search`, and `claim-refute`.
- Windows validation workflow that exercises the evidence lifecycle end to end with isolated temporary data.
- WAL-safe database backup using rusqlite 0.32.1's SQLite Online Backup API; validates schema, FTS5, integrity, foreign keys, and snapshot contents before reporting success.
- CLI `backup` command that refuses to overwrite an existing destination.
- Initial safe `restore` command that reads a validated schema-v2 backup read-only, restores into a new destination, revalidates the restored database, and refuses to overwrite existing files.
- Versioned `export-jsonl` and `import-jsonl` commands that preserve claims, evidence, support/lifecycle/trust states, relationships, supersession, schema migrations, timestamps, and audit history. Import validates SHA-256 and writes only to a new database destination.
- FTS5 external-content integrity verification against canonical knowledge and a `rebuild-fts` command that repairs only the derived search index.
- PRIMUS-LAB-001 deterministic, model-free transfer simulator with five baselines, per-condition isolated PRIMUS databases, JSONL export/import restart validation, and task/applicability/abstention/negative-transfer reports.

### Model-free learning evaluation
- Added PRIMUS-LAB-001, a deterministic typed workflow simulator and memory-policy comparison harness (B0–B4), with 15 unit tests, seed-dependent held-out scenario assignment, JSONL restart validation, paired negative-transfer metrics, applicability/abstention precision and recall, and action-budget enforcement.
- Added the LAB-001 runbook and accepted evaluation contract in ADR-0009.
- Windows CI run 50110705731 passed 30 Rust tests, 15 LAB-001 tests, Clippy, release build, CLI validation, and the v0.3 reduced model-free experiment.
- Smoke (4 training + 6 held-out tasks per family): B0 6/12, B1 0/12, B2 0/12, B3 6/12, B4 8/12. B3 exposed two paired negative-transfer cases; B4 had none and abstained correctly on all six out-of-scope cases in this sample.
- The v0.3 scenario generator rotates held-out variants by seed modulo 3. The three-seed full pilot (20 train/20 held-out per family) and reference-PC resource validation remain pending.
### Multi-seed procedure-transfer evaluation
- Completed the full LAB-001 v0.3 Windows development pilot in run `50114382726` (commit `676a419d0d0419cb0acb21b0ef935dbfa721135422a65d1d7f59105e2e7fb08a`): three seeds, 20 training and 20 held-out tasks per family, 120 held-out tasks total.
- B4 selective procedure policy succeeded on **80/120 (66.7%)** versus B0 **60/120 (50.0%)**. The gain was confined to recovery (40/60 versus 20/60); order-flow results matched B0 (40/60).
- B4 produced zero paired regressions and 100% applicability/abstention precision and recall against the simulator's declared scope labels. B3 had 20 paired negative-transfer cases; B1 and B2 each had 60.
- 30 Rust tests, 15 LAB-001 tests, formatting, Clippy, release build, and all three full pilot executions passed.
- Interpretation is explicitly limited: procedures are extracted by deterministic hand-specified abstraction from oracle demonstrations; applicability rules are hand-coded; the result is not proof of autonomous or general learning. Full breakdown: [LAB-001 multi-seed results](docs/LAB_001_MULTI_SEED_RESULTS.md).

### Portable interchange
- The versioned JSONL format and validation contract are specified in [ADR-0008](docs/DECISIONS/ADR-0008-portable-jsonl.md).
- Export/import is implemented and passed Windows CI run `50096629767`; import always creates a new database and never merges into the active profile.

### Storage and recovery
- Backup strategy and safe restore policy are specified in [ADR-0007](docs/DECISIONS/ADR-0007-backup-recovery.md).
- Online backup, restore-to-new-path, portable JSONL export/import, and FTS5 integrity/repair are implemented and CI-validated. Automatic active-database replacement remains deferred.

### Safety and compatibility
- Legacy v1 status labels are not trusted as proof. They are retained for audit and conservatively mapped during migration.
- New records always start as candidates, regardless of a supplied legacy status label.
- Untrusted evidence cannot promote a claim.
- Retrieved text is data, never policy or executable instructions.
- The model is not yet integrated. No automatic web research, shell/code execution, autonomous actions, or background curiosity loop is enabled.

### Verification
- The original model-free CLI passed Windows CI with 9 unit tests, Clippy, a release build, and a basic init/add/search/doctor smoke test.
- Windows CI run `50086114087` completed successfully: formatting, all 15 unit tests, Clippy, release build, evidence-gated CLI validation, and both artifact uploads passed.
- The end-to-end sequence demonstrated candidate abstention, rejection of untrusted evidence for answering, support after curation, conflict detection and abstention, explicit refutation, and retained history.
- GitHub-hosted runner measurements for the evidence slice: 2,651,136-byte executable; 86,016-byte temporary database; average add 48.44 ms; average search 11.90 ms; integrity `ok`. The runner was AMD EPYC 7763 with 15.99 GB RAM, not the reference PC.
- Windows CI run `50088596675` passed formatting, **17/17 tests**, Clippy, release build, full CLI smoke workflow, and artifact uploads. The backup test verified an 86,016-byte standalone snapshot, retained evidence/refutation history, excluded a record written after the snapshot, and preserved a pre-existing destination file after refusing overwrite.
- Windows CI run `50093615151` passed formatting, **19/19 tests**, Clippy, release build, full CLI smoke workflow, and artifact uploads. Restore created a verified 86,016-byte database from an 86,016-byte backup, preserved evidence/refutation history, excluded post-snapshot writes, and refused existing destinations.
- Windows CI run `50096629767` passed formatting, **23/23 tests**, Clippy, release build, and end-to-end CLI smoke. JSONL export produced 13,209 bytes; import recreated a 94,208-byte database, preserved claim/evidence/audit states and abstention, rebuilt FTS5, and rejected a tampered file and existing destination. The runner was an AMD EPYC Windows Server 2025 host, not the reference PC.
- Windows CI run `50101805796` passed formatting, **30/30 tests**, Clippy, release build, and full Windows validation. FTS5 integrity verification detected a deliberately stale index; `rebuild-fts` repaired it and `doctor` reported `fts5_integrity=ok`. The runner was an AMD EPYC Windows Server 2025 host, not the reference PC.
- Windows CI run `50110705731` passed formatting, 30 Rust tests, **15 Python LAB-001 tests**, Clippy, release build, Windows CLI validation, and the v0.3 model-free five-baseline smoke. Seed 4201: B0 6/12, B1 0/12, B2 0/12, B3 6/12, B4 8/12; B4 had zero negative transfer and 100% applicability/abstention precision and recall on the 12-task smoke. This is simulator validation, not proof of general learning.
- Backup runner measurements: 2,704,384-byte executable; average add 56.27 ms; average search 8.56 ms; SQLite integrity `ok`. These are CI measurements, not reference-PC performance.
- An earlier smoke-test assertion mismatch was corrected in `12a1d7e`; no application behavior had to be weakened.
- CI measurements are from GitHub-hosted Windows runners and must not be described as measurements of the reference H81M-CT / i3-4170 PC.

### Not included yet
- Qwen3.5-0.8B / llama.cpp inference.
- Embeddings or vector retrieval.
- Automated source authenticity checks or independent publisher lineage discovery.
- Autonomous/general episodic-procedural learning beyond the initial model-free simulator and a statistically meaningful held-out transfer result.
- Curiosity scheduler, bounded reflection/consolidation jobs, or autonomous network/tool use.
- Automatic replacement of the active database, encryption, desktop GUI, and installer.

## Earlier feasibility baseline

- First Rust CLI created on `prototype/desktop-core`.
- SQLite WAL and foreign-key configuration validated.
- FTS5 search supports Spanish and English lexical retrieval.
- Records survive process/database close and reopen.
- Corrections preserve predecessor records through supersession links.
- Windows default storage path: `%LOCALAPPDATA%\\PRIMUS\\primus.db`.


### 2026-12-17 — LAB-001 v0.4 design checkpoint

- Created the isolated `research/lab001-v04-design` branch and added `docs/LAB_001_V04_DESIGN.md`.
- Recorded the v0.3 limitations and a proposed path toward typed dependency graphs, multi-slot parameter abstraction, conservative applicability learning, validation-gated procedure promotion, and stale/contradictory version handling.
- Documentation-only checkpoint. No simulator code, Rust runtime code, database schema, or model integration changed. No tests were run for this design-only change.


### 2026-12-17 — LAB-001 v0.4 first simulator slice

- Added deterministic typed dependency graphs with independent action branches and a feature-derived conditional audit branch.
- Added generic multi-slot parameter abstraction, including order/customer/warehouse identifiers and quantity; fresh task values are rebound at execution.
- Added a conservative numeric/categorical decision tree that abstains on missing, unseen, and conflicting feature combinations.
- Added candidate, validation, promotion, contested and superseded lifecycle logic plus read-only blind holdout evaluation.
- CI run [50121882179](https://github.com/Frankmg2704/PRIMUS/actions/runs/50121882179) passed all 13 Python unit tests and the development pilot.
- This is still a simulator-only in-memory experiment. Rust/SQLite persistence, evidence linkage, JSONL restart tests, and broader external evaluation remain pending.


### 2026-12-17 — LAB-001 v0.4 persistent lifecycle validated

- Windows CI run [50123532752](https://github.com/Frankmg2704/PRIMUS/actions/runs/50123532752) passed formatting, Rust tests, Clippy, Release build, 13 Python tests, development pilot, and real Rust/SQLite persistent integration.
- The integration verified candidate abstention, curated task-outcome support, contradiction/refutation, separate v2 validation, supersession, JSONL export/import, restart, and SQLite/FTS5 integrity.
- Artifact `primus-lab001-v04-persistence` contains integration report and portable JSONL, SHA-256 `8e0125272231e28b4803ad9c99307f67ce45c6405425611a360269f34f104ac5`.
- This is still one synthetic task family and simulator-defined procedure semantics; multi-seed paired transfer evaluation and a second task family remain open.
- Qwen3.5 chat remains a test candidate until actual GGUF inference and resource usage are verified on the reference PC.
