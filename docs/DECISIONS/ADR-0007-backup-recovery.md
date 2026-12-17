# ADR-0007: WAL-safe database backup and recovery policy

- **Status:** Online backup and restore-to-new-path validated on Windows CI (run 50093615151); active-database replacement remains deferred.
- **Date:** 2026-12-17
- **Related:** ADR-0002, ADR-0006, `docs/PROTOTYPE_TEST_REPORT.md`.

## Context

PRIMUS uses SQLite in WAL mode. A live WAL database is not safely backed up by copying only the main database file: recent committed data may still reside in the WAL sidecar. A backup must be a consistent database snapshot and must preserve schema, evidence, audit history, FTS5, and foreign-key relationships.

The pinned dependency is rusqlite 0.32.1. Its online backup API is available behind the explicit Cargo feature `backup`; `bundled-full` alone does not enable it. The API requires separate source and destination connections and supports a bounded page-by-page completion loop.

References:
- [rusqlite 0.32.1 backup module](https://docs.rs/rusqlite/0.32.1/rusqlite/backup/index.html)
- [rusqlite 0.32.1 Backup::new and run_to_completion](https://docs.rs/rusqlite/0.32.1/rusqlite/backup/struct.Backup.html)
- [SQLite Online Backup API](https://www.sqlite.org/backup.html)

## Decision

Use SQLite's Online Backup API via `rusqlite::backup::Backup`, not direct file copying and not a manually assembled copy of `primus.db`, `-wal`, and `-shm`.

The current `backup` CLI operation:

1. Refuses an existing destination and refuses the source path.
2. Resolves the destination directory and creates a separate destination connection.
3. Runs the online backup in 64-page chunks, yielding briefly between steps.
4. Verifies SQLite `integrity_check`, schema version, FTS5 availability, foreign-key consistency, and counts for knowledge/evidence/links/audit rows.
5. Closes the destination connection and flushes the completed file.
6. Removes an incomplete or failed backup rather than reporting success.

Backups are point-in-time snapshots. Later writes to the live database must not appear in an earlier backup.

## Restore policy — initial safe mode implemented

The validated first restore operation is deliberately non-destructive:

- Open the source backup read-only.
- Validate its schema version, SQLite integrity, FTS5 availability, and foreign keys.
- Restore into a new destination file using the same SQLite Online Backup API.
- Validate the destination snapshot before reporting success.
- Refuse to overwrite any existing destination.
- Do not open or change the current default database as part of the restore operation.

The user can inspect the restored file with `doctor` and launch PRIMUS against it with `--db`. This is a verified recovery copy, not an automatic replacement of the active database.

### Future in-place replacement

Replacing the active/default path remains out of scope until a separate implementation can prove that all PRIMUS connections are closed, WAL/SHM state is handled safely, a pre-restore copy is preserved, and the staged file can be atomically swapped and reopened.

## Portable export/import — planned

A versioned JSONL representation will be a separate portability layer, not a substitute for SQLite backup. It must include schema/format metadata and preserve IDs, evidence provenance, support/lifecycle/trust states, relations, supersession links, timestamps, and audit history. Imports must validate format and enum values, use one transaction, and never silently merge conflicting IDs into an existing profile.

## Acceptance tests

1. Backup a WAL-mode database with knowledge, evidence, links, and audit entries.
2. Write additional data after backup and prove it does not appear in the earlier snapshot.
3. Open the backup without the original WAL/SHM files and pass schema, FTS5, integrity, and foreign-key checks.
4. Verify content counts and evidence relations match the source snapshot.
5. Refuse source-as-destination and existing destinations without modifying them.
6. Simulate backup failure and verify no partial destination is reported as successful.
7. Restore only from a validated snapshot into a new path; reject an existing destination and verify the restored database after reopening.
8. JSONL export/import round trip preserves the full history and abstention behavior.

## Consequences

- Backup is safe for the active WAL database and preserves an internally consistent snapshot.
- Backup destinations are new files; overwrite is deliberately refused.
- Restore, JSONL export/import, encryption, and backup scheduling remain separate work items.
