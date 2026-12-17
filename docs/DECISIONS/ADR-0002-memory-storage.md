# ADR-0002: Canonical persistence and search baseline
- **Status:** Accepted for prototype; pending measurements.
- **Date:** 2026-12-17

## Context
PRIMUS needs atomic structured state across claims, evidence and version history, plus low operational complexity and human inspection. Agent-memory demonstrates Markdown-first storage with a derived index; Atomic Agent and simpler memory projects demonstrate SQLite-centered designs.

## Decision
Use one SQLite database as canonical operational source for the first prototype. Use explicit versioned migrations and transactions for claims/evidence/version/audit writes. FTS5 is a rebuildable search index, not authoritative knowledge. Export Markdown/JSONL snapshots for inspection, backup and portability. Do not require embeddings or a vector database initially; add semantic indexing only if a benchmark proves material benefit.

## Rationale
SQLite is embedded, transactional, single-file, and avoids a separate service. FTS5 enables local lexical recall without an embedding model. One write authority avoids divergence between writable Markdown and DB copies.

## Caveats
FTS5 must be enabled in the exact SQLite build; verify on the Windows host build. Start graph relations as relational edge tables. Backups must account for WAL state; never copy only the main DB while live. Markdown-first is easier to diff and may be reconsidered if human file editing becomes central.

## Validation
Create/open/migrate; query FTS5; crash-safe transaction/recovery; export/import round trip; index rebuild consistency; measure DB growth and retrieval cost.

## Revisit
If locking, backup, FTS5 availability, DB size, or human-editing needs become bottlenecks.
