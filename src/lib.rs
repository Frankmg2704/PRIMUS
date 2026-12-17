use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeRecord {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub status: String,
    pub source: String,
    pub created_at: i64,
    pub supersedes_id: Option<String>,
}

pub fn open_database(path: impl AsRef<Path>) -> Result<Connection> {
    let path = path.as_ref();
    ensure_database_parent(path)?;
    let conn = Connection::open(path).context("opening PRIMUS database")?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn ensure_database_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating database directory {}", parent.display()))?;
    }
    Ok(())
}

fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;

    // journal_mode returns a row, so it must be read with query_row rather than
    // passed to pragma_update (which is intended for pragmas that return no rows).
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .context("enabling SQLite WAL mode")?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        return Err(anyhow!(
            "SQLite refused WAL mode; active mode is {journal_mode}"
        ));
    }

    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current > SCHEMA_VERSION {
        return Err(anyhow!(
            "database schema {current} is newer than supported {SCHEMA_VERSION}"
        ));
    }
    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE knowledge (
                rowid INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                kind TEXT NOT NULL CHECK(kind IN ('fact','episode','procedure','question')),
                text TEXT NOT NULL CHECK(length(trim(text)) > 0),
                status TEXT NOT NULL CHECK(status IN ('verified','corroborated','provisional','hypothesis','disputed','obsolete','unknown')),
                source TEXT NOT NULL CHECK(length(trim(source)) > 0),
                created_at INTEGER NOT NULL,
                supersedes_id TEXT REFERENCES knowledge(id)
            );

            CREATE VIRTUAL TABLE knowledge_fts USING fts5(
                text, source, content='knowledge', content_rowid='rowid',
                tokenize='unicode61'
            );

            CREATE TRIGGER knowledge_ai AFTER INSERT ON knowledge BEGIN
                INSERT INTO knowledge_fts(rowid, text, source)
                VALUES (new.rowid, new.text, new.source);
            END;
            CREATE TRIGGER knowledge_ad AFTER DELETE ON knowledge BEGIN
                INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                VALUES ('delete', old.rowid, old.text, old.source);
            END;
            CREATE TRIGGER knowledge_au AFTER UPDATE ON knowledge BEGIN
                INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                VALUES ('delete', old.rowid, old.text, old.source);
                INSERT INTO knowledge_fts(rowid, text, source)
                VALUES (new.rowid, new.text, new.source);
            END;"
        )?;
        tx.execute(
            "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
            params![1, now_unix()?],
        )?;
        tx.commit()?;
    }
    // Fail early if this SQLite build does not include FTS5.
    conn.query_row("SELECT count(*) FROM knowledge_fts", [], |row| {
        row.get::<_, i64>(0)
    })
    .context("SQLite FTS5 is unavailable or its index cannot be queried")?;
    Ok(())
}

pub fn add_record(
    conn: &Connection,
    kind: &str,
    text: &str,
    status: &str,
    source: &str,
    supersedes_id: Option<&str>,
) -> Result<KnowledgeRecord> {
    validate_kind(kind)?;
    validate_status(status)?;
    if text.trim().is_empty() {
        return Err(anyhow!("knowledge text cannot be empty"));
    }
    if source.trim().is_empty() {
        return Err(anyhow!("knowledge source cannot be empty"));
    }
    let created_at = now_unix()?;
    let record = KnowledgeRecord {
        id: Uuid::new_v4().to_string(),
        kind: kind.to_owned(),
        text: text.trim().to_owned(),
        status: status.to_owned(),
        source: source.trim().to_owned(),
        created_at,
        supersedes_id: supersedes_id.map(str::to_owned),
    };
    conn.execute(
        "INSERT INTO knowledge(id, kind, text, status, source, created_at, supersedes_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            record.id,
            record.kind,
            record.text,
            record.status,
            record.source,
            record.created_at,
            record.supersedes_id
        ],
    )
    .context("inserting knowledge record")?;
    Ok(record)
}

pub fn get_record(conn: &Connection, id: &str) -> Result<Option<KnowledgeRecord>> {
    conn.query_row(
        "SELECT id, kind, text, status, source, created_at, supersedes_id
         FROM knowledge WHERE id = ?1",
        [id],
        row_to_record,
    )
    .optional()
    .context("reading knowledge record")
}

pub fn search_records(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Vec<KnowledgeRecord>> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT k.id, k.kind, k.text, k.status, k.source, k.created_at, k.supersedes_id
         FROM knowledge_fts f JOIN knowledge k ON k.rowid = f.rowid
         WHERE knowledge_fts MATCH ?1
         ORDER BY bm25(knowledge_fts), k.created_at DESC, k.id ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![fts_query, limit.min(100) as i64], row_to_record)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("searching knowledge")
}

fn build_fts_query(query: &str) -> Option<String> {
    // FTS5 syntax is generated by PRIMUS, never passed through from user input.
    // Splitting on punctuation also treats words such as AND/OR as ordinary terms.
    let terms = query
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{term}\""))
        .collect::<Vec<_>>();

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

pub fn schema_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?)
}

pub fn integrity_check(conn: &Connection) -> Result<String> {
    Ok(conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?)
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeRecord> {
    Ok(KnowledgeRecord {
        id: row.get(0)?,
        kind: row.get(1)?,
        text: row.get(2)?,
        status: row.get(3)?,
        source: row.get(4)?,
        created_at: row.get(5)?,
        supersedes_id: row.get(6)?,
    })
}

fn validate_kind(value: &str) -> Result<()> {
    if ["fact", "episode", "procedure", "question"].contains(&value) {
        Ok(())
    } else {
        Err(anyhow!("invalid knowledge kind: {value}"))
    }
}
fn validate_status(value: &str) -> Result<()> {
    if [
        "verified",
        "corroborated",
        "provisional",
        "hypothesis",
        "disputed",
        "obsolete",
        "unknown",
    ]
    .contains(&value)
    {
        Ok(())
    } else {
        Err(anyhow!("invalid epistemic status: {value}"))
    }
}
fn now_unix() -> Result<i64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(dir.path().join("primus.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn migration_is_idempotent_and_fts5_is_available() {
        let (_dir, conn) = db();
        assert_eq!(schema_version(&conn).unwrap(), 1);
        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 1);
    }

    #[test]
    fn configures_foreign_keys_and_write_ahead_log() {
        let (_dir, conn) = db();
        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();

        assert_eq!(foreign_keys, 1);
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
    }

    #[test]
    fn stores_and_searches_spanish_and_english() {
        let (_dir, conn) = db();
        add_record(
            &conn,
            "fact",
            "La memoria persistente conserva conocimientos",
            "provisional",
            "test:es",
            None,
        )
        .unwrap();
        add_record(
            &conn,
            "fact",
            "Persistent memory stores useful knowledge",
            "corroborated",
            "test:en",
            None,
        )
        .unwrap();
        let es = search_records(&conn, "memoria persistente", 10).unwrap();
        let en = search_records(&conn, "persistent memory", 10).unwrap();
        assert_eq!(es.len(), 1);
        assert_eq!(en.len(), 1);
        assert_eq!(es[0].status, "provisional");
    }

    #[test]
    fn correction_preserves_old_record_and_links_new_one() {
        let (_dir, conn) = db();
        let old = add_record(
            &conn,
            "fact",
            "La capital es una ciudad antigua",
            "provisional",
            "user",
            None,
        )
        .unwrap();
        let new = add_record(
            &conn,
            "fact",
            "La capital es la ciudad actual",
            "corroborated",
            "user-correction",
            Some(&old.id),
        )
        .unwrap();
        assert!(get_record(&conn, &old.id).unwrap().is_some());
        assert_eq!(
            get_record(&conn, &new.id)
                .unwrap()
                .unwrap()
                .supersedes_id
                .as_deref(),
            Some(old.id.as_str())
        );
    }

    #[test]
    fn rejects_empty_and_invalid_records() {
        let (_dir, conn) = db();
        assert!(add_record(&conn, "unknown-kind", "text", "unknown", "test", None).is_err());
        assert!(add_record(&conn, "fact", " ", "unknown", "test", None).is_err());
        assert!(add_record(&conn, "fact", "valid text", "unknown", "  ", None).is_err());
    }

    #[test]
    fn relative_filename_does_not_create_an_empty_parent_directory() {
        ensure_database_parent(Path::new("primus.db")).unwrap();
    }

    #[test]
    fn search_treats_fts_operators_as_plain_terms_and_ignores_punctuation() {
        let (_dir, conn) = db();
        add_record(
            &conn,
            "fact",
            "The OR operator is ordinary text in this sentence",
            "provisional",
            "test:fts-safety",
            None,
        )
        .unwrap();

        let results = search_records(&conn, "OR operator", 10).unwrap();
        assert_eq!(results.len(), 1);
        assert!(search_records(&conn, "\\\"", 10).unwrap().is_empty());
        assert!(search_records(&conn, "!!! + ()", 10).unwrap().is_empty());
    }

    #[test]
    fn knowledge_survives_closing_and_reopening_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("persistent.db");
        let saved_id = {
            let conn = open_database(&path).unwrap();
            add_record(
                &conn,
                "procedure",
                "Persist knowledge before closing the process",
                "provisional",
                "test:restart",
                None,
            )
            .unwrap()
            .id
        };

        let reopened = open_database(&path).unwrap();
        let restored = get_record(&reopened, &saved_id).unwrap().unwrap();
        assert_eq!(
            restored.text,
            "Persist knowledge before closing the process"
        );
        assert_eq!(restored.kind, "procedure");
    }

    #[test]
    fn integrity_check_passes() {
        let (_dir, conn) = db();
        assert_eq!(integrity_check(&conn).unwrap(), "ok");
    }
}
