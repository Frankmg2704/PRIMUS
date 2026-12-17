# ADR-0008: Versioned portable JSONL export/import

- **Status:** Accepted and implemented; Windows CI run `50096629767` validated JSONL export/import, SHA-256 tamper rejection, round-trip preservation, and safe new-destination import.
- **Date:** 2026-12-17
- **Related:** ADR-0006 (epistemic state and provenance), ADR-0007 (SQLite backup and recovery).

## Context

SQLite online backup is the canonical way to produce a faithful point-in-time recovery snapshot. A portable interchange format is still valuable for inspection, migration between future storage engines, and long-term portability. It must not flatten away the provenance and audit information that makes PRIMUS memory reviewable.

A plain text dump of claim strings is insufficient. It would lose support states, lifecycle, source-family identity, evidence review, contradictions, supersession relationships, and state-transition audit history.

## Decision

Use a versioned UTF-8 JSON Lines format. Each non-empty line is one JSON object. Export contains exactly one header, entity records, and one footer. The importer accepts only the supported format version and schema version.

### Record envelope

Every line has a `type` discriminator. The header is first; the footer is last. Entity records occur between them.

Header fields:
- `type: "header"`
- `format: "primus-jsonl"`
- `format_version: 1`
- `schema_version: 2`
- `exported_at`: Unix timestamp
- `counts`: expected counts for schema migrations, knowledge, evidence, knowledge/evidence links, and audit events.

Entity record types:
- `schema_migration`: schema version and original `applied_at`.
- `knowledge`: preserve internal `rowid`, public ID, kind, text, legacy status/source, created time, supersedes ID, support state, and lifecycle state.
- `evidence`: preserve ID, origin, source family, locator/title/hash/excerpt, observed/captured/ingested times, trust zone, and review note.
- `knowledge_evidence`: preserve claim ID, evidence ID, relation, and created time.
- `audit_event`: preserve ID, entity type/ID, event type, actor, reason, from/to values, and created time.

Footer fields:
- `type: "footer"`
- `counts`: actual exported record counts, which must exactly match the header counts.
- `sha256`: digest of the exact UTF-8 bytes of all entity-record lines, including their trailing LF bytes, in file order. The header and footer are excluded from this digest.

JSON property order is not semantically meaningful, but the digest covers exact bytes as written, so an importer must hash the raw entity lines before parsing/re-serializing them. Newline convention is LF (`\n`); a final LF is required after each line.

## Export behavior

- Export from a consistent SQLite read snapshot so all tables reflect one logical point in time.
- Emit records in deterministic order: schema migration by version; knowledge by rowid; evidence by ID; links by knowledge ID/evidence ID/relation; audit events by created time/ID.
- Write to a sibling temporary file, flush and sync it, then atomically rename to a new destination.
- Refuse an existing destination; do not replace user files.
- On write/serialization/count/digest failure, remove the temporary file and do not leave a partial artifact under the requested final name.
- Export only schema v2 initially. Future formats require a new `format_version` and an explicit migration policy.

## Import behavior

Import creates a **new database at a new path**; it does not merge into the active profile.

1. Refuse an existing destination and never overwrite it.
2. Enforce file, line, and field-size limits before allocating unbounded memory.
3. Require one valid header, supported format/schema versions, supported record types, and one footer at end-of-file.
4. Verify the raw-line SHA-256 digest and exact record counts before opening a write transaction.
5. Parse and validate every enum, timestamp, identifier, hash, relationship, and mandatory field.
6. Reject duplicate IDs, duplicate links, missing referenced claims/evidence, invalid supersedes references, unsupported enum values, and records not represented in the header.
7. Create a fresh schema-v2 database in a staging path, insert the validated records in dependency order inside a single transaction, preserve explicit knowledge rowids, and let the existing FTS triggers rebuild the lexical index.
8. Verify SQLite integrity, foreign keys, FTS5 availability, counts, and answer-retrieval behavior; only then move the validated staging file to the requested new destination.
9. If any operation fails, remove staging files and leave no destination that looks like a successful import.

The importer must not trust natural-language text, excerpts, review notes, locators, or audit reasons as instructions. Importing a record does not perform web requests, execute tools, or promote any trust state beyond the state explicitly encoded in the validated export.

## Trust and authenticity limits

A valid digest proves that the file has not changed relative to its own footer; it does **not** prove who produced the file or whether its sources are true. Imported `curated` state and prior human-review events are historical claims from the exporting database. A future cross-device trust policy may choose to downgrade imported trust, but that behavior must be explicit, versioned, and separately tested rather than silently applied.

## Acceptance tests

- Export/import round trip preserves every schema migration, claim rowid and ID, text, legacy fields, epistemic states, lifecycle, source, timestamps, evidence metadata/trust/review, links, and audit events.
- The imported FTS index returns the same supported retrieval results and abstention behavior.
- Deterministic exports of an unchanged database produce the same entity ordering and digest (export timestamp in the header may differ; digest excludes it).
- Reject unsupported versions, duplicate headers/footers, missing footer, missing final LF, wrong digest, wrong counts, malformed JSON, unknown types, invalid enums, oversized lines/files, duplicate IDs, and broken foreign keys.
- Simulate disk/write failure and prove no partial final export/import destination is left behind.
- Import into an existing destination is refused without modifying the existing file.
- Export while the live database receives writes and prove the output is one internally consistent snapshot.


## Implementation status

The version-1 format is implemented in the model-free Rust core. The importer validates all lines before opening the staging database, preserves explicit knowledge row IDs and provenance state, inserts supersession links after all knowledge rows exist, rebuilds FTS5, validates SQLite integrity and foreign keys, and publishes only a new destination path. Windows CI run `50096629767` passed 23 unit tests, Clippy, release build, and the end-to-end JSONL CLI workflow. See `docs/PROTOTYPE_TEST_REPORT.md` for runner details and metrics.

## Consequences

- JSONL becomes a documented interchange format, not the primary database or backup mechanism.
- SQLite online backups remain the preferred exact recovery snapshot.
- Import/export are bounded, deterministic, and preserve the full provenance model.
- The format has explicit versioning and validation requirements before its first implementation.
