# PRIMUS desktop CLI — quickstart

**Build:** Windows x86-64  
**Branch:** \`prototype/desktop-core\`  
**Status:** model-free desktop memory prototype; not yet an autonomous AI assistant.  
**Schema:** v2

## 1. Run PRIMUS

Download the \`primus-windows-x86_64\` artifact from the latest successful [Windows CI run](https://github.com/Frankmg2704/PRIMUS/actions/workflows/ci.yml?query=branch%3Aprototype%2Fdesktop-core), extract \`primus.exe\`, and open PowerShell in that folder.

No Rust installation is needed to run the prebuilt executable.

Initialize the default database:

\`\`\`powershell
.\primus.exe init
\`\`\`

On Windows, the default database is:

\`\`\`text
%LOCALAPPDATA%\PRIMUS\primus.db
\`\`\`

You can choose another database file with the global \`--db\` option:

\`\`\`powershell
.\primus.exe --db "D:\PRIMUS\test.db" init
\`\`\`

Opening a v1 database runs the v2 migration automatically. The migration preserves record IDs, text, timestamps, source notes, and supersession links. Legacy statuses without recoverable evidence are mapped conservatively to \`candidate\`; the original value is retained for audit.

## 2. Create a candidate claim

\`\`\`powershell
.\primus.exe add --kind fact --source "manual:note" "PRIMUS stores knowledge across sessions."
\`\`\`

The command prints the new claim ID. New records always begin as \`candidate\`. The old \`--status\` option is accepted as a compatibility alias for \`--legacy-status\`; it records an old label only and **never** makes a claim verified or answerable.

Supported kinds in this prototype: \`fact\`, \`episode\`, \`procedure\`, and \`question\`.

## 3. Add and link evidence

Each source is stored independently. Use a stable \`source-family\` for the publisher/author lineage; copied pages or multiple outputs from the same model family must not be given different family names merely to simulate independent corroboration.

\`\`\`powershell
.\primus.exe evidence-add --origin document --source-family "official-manual" --locator "file:manual.pdf" --title "Official manual" --excerpt "The relevant passage."
\`\`\`

The command prints an evidence ID. Evidence always starts as \`untrusted\`.

Link it to the claim:

\`\`\`powershell
.\primus.exe evidence-link <CLAIM_ID> <EVIDENCE_ID> --relation supports
\`\`\`

Allowed origins: \`user_input\`, \`document\`, \`web\`, \`tool_output\`, \`model_output\`, \`task_outcome\`, \`system_generated\`.

Allowed relations: \`supports\`, \`contradicts\`, and \`contextualizes\`.

## 4. Review evidence and retrieve safely

Evidence becomes admissible only after an explicit review:

\`\`\`powershell
.\primus.exe evidence-review <EVIDENCE_ID> --trust-zone curated --reason "Checked against the original source."
\`\`\`

Trust zones are \`untrusted\`, \`curated\`, and \`quarantined\`. Reviewing evidence does not automatically corroborate a claim. One curated source family can make a claim \`supported\`; two independent curated source families can make it \`corroborated\`. Curated contradictory evidence changes it to \`contested\`.

There are two deliberately different search commands:

\`\`\`powershell
.\primus.exe search "official manual"
.\primus.exe answer-search "official manual"
\`\`\`

- \`search\` is for inspection. It can show candidates and contested claims with warnings.
- \`answer-search\` is the only retrieval path intended for future automatic answer context. It returns only active \`supported\` or \`corroborated\` claims. It abstains on candidates, contested claims, refuted claims, archived records, or no match.

Do not feed administrative \`search\` output directly into a language model as trusted knowledge.

List all evidence attached to a claim:

\`\`\`powershell
.\primus.exe evidence-list <CLAIM_ID>
\`\`\`

## 5. Contradiction and correction history

A claim with unresolved curated contradictory evidence becomes \`contested\`, and \`answer-search\` stops returning it. After explicit review, it can be marked refuted:

\`\`\`powershell
.\primus.exe claim-refute <CLAIM_ID> --reason "The curated counter-evidence disproves the claim."
\`\`\`

Refutation requires curated contradictory evidence. The original claim and its evidence remain inspectable with \`show\` and \`evidence-list\`.

To correct a statement, create a new record and explicitly supersede the old one:

\`\`\`powershell
.\primus.exe add --kind fact --source "manual:correction" --supersedes <PREVIOUS_CLAIM_ID> "The corrected statement."
\`\`\`

The predecessor is preserved and marked \`superseded\`.

## 6. Create a verified database backup

```powershell
.\primus.exe backup "D:\PRIMUS-Backups\primus-before-experiment.db"
```

The backup command uses SQLite online backup, so it can take a consistent snapshot while the live database uses WAL. It refuses to overwrite an existing destination and verifies the snapshot schema version, FTS5 index, SQLite integrity, foreign keys, and table counts before reporting success.

Use a different destination path from the live database. Do not manually copy only the main database file while PRIMUS is running. Automatic replacement of an existing database remains unsupported; JSONL export/import creates a portable copy at a new path.

## 7. Restore a backup to a new database file

```powershell
.\primus.exe restore "D:\PRIMUS-Backups\primus-before-experiment.db" "D:\PRIMUS-Restored\primus.db"
.\primus.exe --db "D:\PRIMUS-Restored\primus.db" doctor
```

Restore opens the backup read-only, validates its schema, SQLite integrity, FTS5, and foreign keys, then creates a separately validated database using SQLite online backup. It refuses to overwrite an existing destination and does not modify or replace the current default database. This first restore version deliberately uses a new path; automatic replacement of the active database is not supported.

## 8. Export and import portable JSONL

Export the selected database (the default database, or the database passed through `--db`) to a new UTF-8 JSONL file:

```powershell
.\primus.exe export-jsonl "D:\PRIMUS-Exports\primus-memory.jsonl"
.\primus.exe --db "D:\PRIMUS\test.db" export-jsonl "D:\PRIMUS-Exports\test-memory.jsonl"
```

Import the export into a **new database path**:

```powershell
.\primus.exe import-jsonl "D:\PRIMUS-Exports\primus-memory.jsonl" "D:\PRIMUS-Imported\primus.db"
.\primus.exe --db "D:\PRIMUS-Imported\primus.db" doctor
```

JSONL preserves knowledge IDs and row IDs, legacy labels, evidence provenance and trust, support/lifecycle states, relationships, supersession links, schema migrations, timestamps, and audit history. The header/footer contain record counts and a SHA-256 checksum over the exact entity lines. Import validates the entire file before creating a new staging database, rebuilds FTS5, checks SQLite integrity and foreign keys, then publishes the new database.

Import refuses an existing destination; it never merges into or replaces the default profile. Do not pass `--db` to `import-jsonl`; the destination is the second positional argument. A digest detects file modification relative to its footer, but it does **not** authenticate the exporter or prove the truth of imported sources. JSONL files are not encrypted; protect them like the database itself.

## 9. Inspect database health

\`\`\`powershell
.\primus.exe show <CLAIM_ID>
.\primus.exe doctor
\`\`\`

\`doctor\` reports schema version, SQLite integrity, FTS5 availability and external-content integrity, record counts, and the number of evidence-supported records eligible for automatic retrieval. It fails when the FTS index does not match canonical knowledge content.

Repair the derived full-text index without changing canonical claims or evidence:

```powershell
.\primus.exe rebuild-fts
.\primus.exe doctor
```

`rebuild-fts` reconstructs the FTS5 index from the `knowledge` table and verifies the result. Backups and JSONL imports also verify FTS5 consistency; JSONL import rebuilds the index before publishing the new database.

## 10. Validate the reference PC

Run this from a PowerShell window in the repository folder:

\`\`\`powershell
powershell -ExecutionPolicy Bypass -File .\scripts\validate-windows.ps1 -ExePath "C:\path\to\primus.exe"
\`\`\`

The script uses temporary databases, leaves your main PRIMUS database untouched, and writes \`primus-local-validation.json\`. It records CPU, RAM, GPU names when available, executable/database sizes, add/search timings, evidence-gated abstention/retrieval/conflict/refutation, backup/restore, JSONL round-trip and tamper rejection, and SQLite integrity. It does not yet sample per-process peak RAM or CPU utilization.

## 11. Important limitations

- This is a model-free memory foundation, **not the complete PRIMUS learning system**.
- Qwen3.5-0.8B, llama.cpp, embeddings, curiosity scheduling, reflection, and autonomous action are not included.
- Evidence review is explicit human/host input at this stage; PRIMUS does not independently browse, authenticate sources, or decide whether a source family is truly independent.
- The database is ordinary SQLite and is **not encrypted**. Do not store passwords, API keys, or other secrets in it.
- The executable is built for 64-bit Windows. GitHub-hosted CI results are not a substitute for measurements on the H81M-CT / i3-4170 reference PC.
- Back up the database before experimenting with important information.

See [ADR-0006](DECISIONS/ADR-0006-epistemic-and-provenance.md) and [the test report](PROTOTYPE_TEST_REPORT.md) for the state model and verified results.
