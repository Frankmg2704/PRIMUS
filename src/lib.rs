use anyhow::{anyhow, Context, Result};
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeRecord {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub status: String,
    pub source: String,
    pub created_at: i64,
    pub supersedes_id: Option<String>,
    pub support_state: ClaimSupport,
    pub lifecycle_state: MemoryLifecycle,
    pub legacy_status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimSupport {
    Candidate,
    Supported,
    Corroborated,
    Contested,
    Refuted,
}

impl ClaimSupport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Candidate => "candidate",
            Self::Supported => "supported",
            Self::Corroborated => "corroborated",
            Self::Contested => "contested",
            Self::Refuted => "refuted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryLifecycle {
    Active,
    Superseded,
    Archived,
}

impl MemoryLifecycle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Superseded => "superseded",
            Self::Archived => "archived",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceOrigin {
    UserInput,
    Document,
    Web,
    ToolOutput,
    ModelOutput,
    TaskOutcome,
    SystemGenerated,
}

impl EvidenceOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserInput => "user_input",
            Self::Document => "document",
            Self::Web => "web",
            Self::ToolOutput => "tool_output",
            Self::ModelOutput => "model_output",
            Self::TaskOutcome => "task_outcome",
            Self::SystemGenerated => "system_generated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceTrustZone {
    Untrusted,
    Curated,
    Quarantined,
}

impl EvidenceTrustZone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untrusted => "untrusted",
            Self::Curated => "curated",
            Self::Quarantined => "quarantined",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceRelation {
    Supports,
    Contradicts,
    Contextualizes,
}

impl EvidenceRelation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supports => "supports",
            Self::Contradicts => "contradicts",
            Self::Contextualizes => "contextualizes",
        }
    }
}

macro_rules! impl_text_enum {
    ($type:ty, {$($value:literal => $variant:ident),+ $(,)?}) => {
        impl rusqlite::types::FromSql for $type {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                match value.as_str()? {
                    $($value => Ok(Self::$variant),)+
                    other => Err(rusqlite::types::FromSqlError::Other(Box::new(
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("invalid {} value: {other}", stringify!($type)),
                        ),
                    ))),
                }
            }
        }
    };
}

impl_text_enum!(ClaimSupport, {
    "candidate" => Candidate,
    "supported" => Supported,
    "corroborated" => Corroborated,
    "contested" => Contested,
    "refuted" => Refuted,
});
impl_text_enum!(MemoryLifecycle, {
    "active" => Active,
    "superseded" => Superseded,
    "archived" => Archived,
});
impl_text_enum!(EvidenceOrigin, {
    "user_input" => UserInput,
    "document" => Document,
    "web" => Web,
    "tool_output" => ToolOutput,
    "model_output" => ModelOutput,
    "task_outcome" => TaskOutcome,
    "system_generated" => SystemGenerated,
});
impl_text_enum!(EvidenceTrustZone, {
    "untrusted" => Untrusted,
    "curated" => Curated,
    "quarantined" => Quarantined,
});
impl_text_enum!(EvidenceRelation, {
    "supports" => Supports,
    "contradicts" => Contradicts,
    "contextualizes" => Contextualizes,
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceInput {
    pub origin_type: EvidenceOrigin,
    pub source_family: String,
    pub locator: Option<String>,
    pub title: Option<String>,
    pub content_sha256: Option<String>,
    pub excerpt: Option<String>,
    pub observed_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceRecord {
    pub id: String,
    pub origin_type: EvidenceOrigin,
    pub source_family: String,
    pub locator: Option<String>,
    pub title: Option<String>,
    pub content_sha256: Option<String>,
    pub excerpt: Option<String>,
    pub observed_at: Option<i64>,
    pub captured_at: i64,
    pub ingested_at: i64,
    pub trust_zone: EvidenceTrustZone,
    pub review_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedEvidence {
    pub evidence: EvidenceRecord,
    pub relation: EvidenceRelation,
}

const JSONL_FORMAT_VERSION: u32 = 1;
const MAX_JSONL_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_JSONL_LINE_BYTES: usize = 2 * 1024 * 1024;
const MAX_JSONL_RECORDS: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlCounts {
    schema_migrations: u64,
    knowledge: u64,
    evidence: u64,
    knowledge_evidence: u64,
    audit_events: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlHeader {
    format: String,
    format_version: u32,
    schema_version: i64,
    exported_at: i64,
    counts: JsonlCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlSchemaMigration {
    version: i64,
    applied_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlKnowledge {
    rowid: i64,
    id: String,
    kind: String,
    text: String,
    status: String,
    source: String,
    created_at: i64,
    supersedes_id: Option<String>,
    legacy_status: String,
    support_state: String,
    lifecycle_state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlEvidence {
    id: String,
    origin_type: String,
    source_family: String,
    locator: Option<String>,
    title: Option<String>,
    content_sha256: Option<String>,
    excerpt: Option<String>,
    observed_at: Option<i64>,
    captured_at: i64,
    ingested_at: i64,
    trust_zone: String,
    review_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlKnowledgeEvidence {
    knowledge_id: String,
    evidence_id: String,
    relation: String,
    created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlAuditEvent {
    id: String,
    entity_type: String,
    entity_id: String,
    event_type: String,
    actor: String,
    reason: String,
    from_value: Option<String>,
    to_value: Option<String>,
    created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlFooter {
    counts: JsonlCounts,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum JsonlLine {
    Header(JsonlHeader),
    SchemaMigration(JsonlSchemaMigration),
    Knowledge(JsonlKnowledge),
    Evidence(JsonlEvidence),
    KnowledgeEvidence(JsonlKnowledgeEvidence),
    AuditEvent(JsonlAuditEvent),
    Footer(JsonlFooter),
}

struct ValidatedJsonl {
    header: JsonlHeader,
    schema_migrations: Vec<JsonlSchemaMigration>,
    knowledge: Vec<JsonlKnowledge>,
    evidence: Vec<JsonlEvidence>,
    links: Vec<JsonlKnowledgeEvidence>,
    audit_events: Vec<JsonlAuditEvent>,
}

#[derive(Clone)]
struct Sha256State {
    state: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    total_bits: u64,
}

impl Sha256State {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0; 64],
            buffered: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        self.total_bits = self
            .total_bits
            .wrapping_add((input.len() as u64).wrapping_mul(8));

        if self.buffered > 0 {
            let needed = 64 - self.buffered;
            if input.len() < needed {
                self.buffer[self.buffered..self.buffered + input.len()].copy_from_slice(input);
                self.buffered += input.len();
                return;
            }

            self.buffer[self.buffered..].copy_from_slice(&input[..needed]);
            let block = self.buffer;
            self.compress(&block);
            self.buffered = 0;
            input = &input[needed..];
        }

        while input.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&input[..64]);
            self.compress(&block);
            input = &input[64..];
        }

        if !input.is_empty() {
            self.buffer[..input.len()].copy_from_slice(input);
            self.buffered = input.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];

        let mut words = [0u32; 64];
        for (index, word) in words.iter_mut().take(16).enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                block[offset],
                block[offset + 1],
                block[offset + 2],
                block[offset + 3],
            ]);
        }
        for index in 16..64 {
            let x = words[index - 15];
            let y = words[index - 2];
            let sigma0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let sigma1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            words[index] = words[index - 16]
                .wrapping_add(sigma0)
                .wrapping_add(words[index - 7])
                .wrapping_add(sigma1);
        }

        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];

        for index in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(sum1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);

            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = sum0.wrapping_add(majority);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn finish_hex(mut self) -> String {
        let original_bits = self.total_bits;
        self.buffer[self.buffered] = 0x80;
        self.buffered += 1;

        if self.buffered > 56 {
            self.buffer[self.buffered..].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.buffer = [0; 64];
            self.buffered = 0;
        }

        self.buffer[self.buffered..56].fill(0);
        self.buffer[56..64].copy_from_slice(&original_bits.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);

        let mut output = String::with_capacity(64);
        for word in self.state {
            output.push_str(&format!("{word:08x}"));
        }
        output
    }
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
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current < 2 {
        migrate_v2(conn)?;
    }

    // Fail early if this SQLite build does not include FTS5.
    conn.query_row("SELECT count(*) FROM knowledge_fts", [], |row| {
        row.get::<_, i64>(0)
    })
    .context("SQLite FTS5 is unavailable or its index cannot be queried")?;
    Ok(())
}

fn migrate_v2(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "ALTER TABLE knowledge ADD COLUMN legacy_status TEXT NOT NULL DEFAULT '';
         ALTER TABLE knowledge ADD COLUMN support_state TEXT NOT NULL DEFAULT 'candidate'
             CHECK(support_state IN ('candidate','supported','corroborated','contested','refuted'));
         ALTER TABLE knowledge ADD COLUMN lifecycle_state TEXT NOT NULL DEFAULT 'active'
             CHECK(lifecycle_state IN ('active','superseded','archived'));

         UPDATE knowledge
         SET legacy_status = status,
             support_state = CASE WHEN status = 'disputed' THEN 'contested' ELSE 'candidate' END,
             lifecycle_state = CASE WHEN status = 'obsolete' THEN 'archived' ELSE 'active' END;

         UPDATE knowledge
         SET lifecycle_state = 'superseded'
         WHERE id IN (SELECT supersedes_id FROM knowledge WHERE supersedes_id IS NOT NULL);

         CREATE TABLE evidence (
             id TEXT PRIMARY KEY,
             origin_type TEXT NOT NULL CHECK(origin_type IN (
                 'user_input','document','web','tool_output','model_output','task_outcome','system_generated'
             )),
             source_family TEXT NOT NULL CHECK(length(trim(source_family)) > 0),
             locator TEXT,
             title TEXT,
             content_sha256 TEXT CHECK(content_sha256 IS NULL OR length(content_sha256) = 64),
             excerpt TEXT CHECK(excerpt IS NULL OR length(excerpt) <= 4000),
             observed_at INTEGER,
             captured_at INTEGER NOT NULL,
             ingested_at INTEGER NOT NULL,
             trust_zone TEXT NOT NULL DEFAULT 'untrusted'
                 CHECK(trust_zone IN ('untrusted','curated','quarantined')),
             review_note TEXT
         );

         CREATE TABLE knowledge_evidence (
             knowledge_id TEXT NOT NULL REFERENCES knowledge(id),
             evidence_id TEXT NOT NULL REFERENCES evidence(id),
             relation TEXT NOT NULL
                 CHECK(relation IN ('supports','contradicts','contextualizes')),
             created_at INTEGER NOT NULL,
             PRIMARY KEY(knowledge_id, evidence_id, relation)
         );

         CREATE TABLE audit_events (
             id TEXT PRIMARY KEY,
             entity_type TEXT NOT NULL,
             entity_id TEXT NOT NULL,
             event_type TEXT NOT NULL,
             actor TEXT NOT NULL,
             reason TEXT NOT NULL,
             from_value TEXT,
             to_value TEXT,
             created_at INTEGER NOT NULL
         );

         CREATE INDEX idx_knowledge_lifecycle_support
             ON knowledge(lifecycle_state, support_state);
         CREATE INDEX idx_evidence_trust_family
             ON evidence(trust_zone, source_family);
         CREATE INDEX idx_knowledge_evidence_evidence
             ON knowledge_evidence(evidence_id);
         CREATE INDEX idx_audit_entity_created
             ON audit_events(entity_type, entity_id, created_at);"
    )?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "schema",
            entity_id: "2",
            event_type: "schema_migrated",
            actor: "migration",
            reason: "Migrated schema v1 to v2 using conservative epistemic mapping.",
            from_value: Some("1"),
            to_value: Some("2"),
        },
    )?;
    tx.execute(
        "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
        params![2, now_unix()?],
    )?;
    tx.commit()?;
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
    if text.trim().chars().count() > 100_000 {
        return Err(anyhow!("knowledge text exceeds 100000 characters"));
    }
    if source.trim().is_empty() {
        return Err(anyhow!("knowledge source cannot be empty"));
    }
    if source.trim().chars().count() > 4_096 {
        return Err(anyhow!("knowledge source exceeds 4096 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let created_at = now_unix()?;
    let record = KnowledgeRecord {
        id: Uuid::new_v4().to_string(),
        kind: kind.to_owned(),
        text: text.trim().to_owned(),
        status: status.to_owned(),
        source: source.trim().to_owned(),
        created_at,
        supersedes_id: supersedes_id.map(str::to_owned),
        support_state: ClaimSupport::Candidate,
        lifecycle_state: MemoryLifecycle::Active,
        legacy_status: status.to_owned(),
    };

    tx.execute(
        "INSERT INTO knowledge(
            id, kind, text, status, source, created_at, supersedes_id,
            legacy_status, support_state, lifecycle_state
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            record.id,
            record.kind,
            record.text,
            record.status,
            record.source,
            record.created_at,
            record.supersedes_id,
            record.legacy_status,
            record.support_state.as_str(),
            record.lifecycle_state.as_str()
        ],
    )
    .context("inserting knowledge record")?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: &record.id,
            event_type: "knowledge_created",
            actor: "user_or_host",
            reason: "Created a new candidate memory record.",
            from_value: None,
            to_value: Some(ClaimSupport::Candidate.as_str()),
        },
    )?;

    if let Some(previous_id) = supersedes_id {
        tx.execute(
            "UPDATE knowledge SET lifecycle_state = 'superseded' WHERE id = ?1",
            [previous_id],
        )
        .context("marking predecessor as superseded")?;
        insert_audit_event(
            &tx,
            AuditEvent {
                entity_type: "knowledge",
                entity_id: previous_id,
                event_type: "knowledge_superseded",
                actor: "user_or_host",
                reason: "A newer record explicitly superseded this record.",
                from_value: Some(MemoryLifecycle::Active.as_str()),
                to_value: Some(MemoryLifecycle::Superseded.as_str()),
            },
        )?;
    }

    tx.commit()?;
    Ok(record)
}

pub fn get_record(conn: &Connection, id: &str) -> Result<Option<KnowledgeRecord>> {
    conn.query_row(
        "SELECT id, kind, text, status, source, created_at, supersedes_id,
                support_state, lifecycle_state, legacy_status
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
        "SELECT k.id, k.kind, k.text, k.status, k.source, k.created_at, k.supersedes_id,
                k.support_state, k.lifecycle_state, k.legacy_status
         FROM knowledge_fts f JOIN knowledge k ON k.rowid = f.rowid
         WHERE knowledge_fts MATCH ?1
           AND k.lifecycle_state = 'active'
           AND k.support_state <> 'refuted'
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

pub fn add_evidence(conn: &Connection, input: &EvidenceInput) -> Result<EvidenceRecord> {
    let source_family = input.source_family.trim().to_lowercase();
    if source_family.is_empty() {
        return Err(anyhow!("evidence source_family cannot be empty"));
    }
    if source_family.chars().count() > 4_096 {
        return Err(anyhow!("evidence source_family exceeds 4096 characters"));
    }
    if input
        .title
        .as_ref()
        .is_some_and(|title| title.chars().count() > 8_192)
        || input
            .locator
            .as_ref()
            .is_some_and(|locator| locator.chars().count() > 16_384)
    {
        return Err(anyhow!("evidence title or locator exceeds its size limit"));
    }
    if input
        .excerpt
        .as_ref()
        .is_some_and(|excerpt| excerpt.chars().count() > 4000)
    {
        return Err(anyhow!("evidence excerpt exceeds 4000 characters"));
    }
    if let Some(hash) = &input.content_sha256 {
        if hash.len() != 64 || !hash.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err(anyhow!(
                "content_sha256 must be exactly 64 hexadecimal characters"
            ));
        }
    }

    let now = now_unix()?;
    let record = EvidenceRecord {
        id: Uuid::new_v4().to_string(),
        origin_type: input.origin_type,
        source_family,
        locator: input.locator.clone(),
        title: input.title.clone(),
        content_sha256: input
            .content_sha256
            .as_ref()
            .map(|hash| hash.to_lowercase()),
        excerpt: input.excerpt.clone(),
        observed_at: input.observed_at,
        captured_at: now,
        ingested_at: now,
        trust_zone: EvidenceTrustZone::Untrusted,
        review_note: None,
    };

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO evidence(
            id, origin_type, source_family, locator, title, content_sha256, excerpt,
            observed_at, captured_at, ingested_at, trust_zone, review_note
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            record.id,
            record.origin_type.as_str(),
            record.source_family,
            record.locator,
            record.title,
            record.content_sha256,
            record.excerpt,
            record.observed_at,
            record.captured_at,
            record.ingested_at,
            record.trust_zone.as_str(),
            record.review_note
        ],
    )
    .context("inserting evidence record")?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "evidence",
            entity_id: &record.id,
            event_type: "evidence_created",
            actor: "user_or_host",
            reason: "Evidence is untrusted until explicitly reviewed.",
            from_value: None,
            to_value: Some(EvidenceTrustZone::Untrusted.as_str()),
        },
    )?;
    tx.commit()?;
    Ok(record)
}

pub fn link_evidence(
    conn: &Connection,
    knowledge_id: &str,
    evidence_id: &str,
    relation: EvidenceRelation,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO knowledge_evidence(knowledge_id, evidence_id, relation, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![knowledge_id, evidence_id, relation.as_str(), now_unix()?],
    )
    .context("linking evidence to knowledge")?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: knowledge_id,
            event_type: "evidence_linked",
            actor: "user_or_host",
            reason:
                "Linked a provenance record; untrusted evidence does not promote claim support.",
            from_value: None,
            to_value: Some(relation.as_str()),
        },
    )?;
    recompute_claim_support(&tx, knowledge_id)?;
    tx.commit()?;
    Ok(())
}

pub fn review_evidence(
    conn: &Connection,
    evidence_id: &str,
    trust_zone: EvidenceTrustZone,
    reason: &str,
) -> Result<()> {
    if reason.trim().is_empty() {
        return Err(anyhow!("evidence review reason cannot be empty"));
    }
    if reason.trim().chars().count() > 8_192 {
        return Err(anyhow!("evidence review reason exceeds 8192 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let previous: EvidenceTrustZone = tx
        .query_row(
            "SELECT trust_zone FROM evidence WHERE id = ?1",
            [evidence_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown evidence id: {evidence_id}"))?;

    tx.execute(
        "UPDATE evidence SET trust_zone = ?1, review_note = ?2 WHERE id = ?3",
        params![trust_zone.as_str(), reason.trim(), evidence_id],
    )?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "evidence",
            entity_id: evidence_id,
            event_type: "evidence_trust_reviewed",
            actor: "user_review",
            reason: reason.trim(),
            from_value: Some(previous.as_str()),
            to_value: Some(trust_zone.as_str()),
        },
    )?;

    let mut statement =
        tx.prepare("SELECT DISTINCT knowledge_id FROM knowledge_evidence WHERE evidence_id = ?1")?;
    let claims = statement
        .query_map([evidence_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);

    for claim_id in claims {
        recompute_claim_support(&tx, &claim_id)?;
    }

    tx.commit()?;
    Ok(())
}

pub fn list_evidence_for_claim(
    conn: &Connection,
    knowledge_id: &str,
) -> Result<Vec<LinkedEvidence>> {
    let mut statement = conn.prepare(
        "SELECT e.id, e.origin_type, e.source_family, e.locator, e.title,
                e.content_sha256, e.excerpt, e.observed_at, e.captured_at,
                e.ingested_at, e.trust_zone, e.review_note, ke.relation
         FROM knowledge_evidence ke
         JOIN evidence e ON e.id = ke.evidence_id
         WHERE ke.knowledge_id = ?1
         ORDER BY e.ingested_at ASC, e.id ASC",
    )?;
    let rows = statement.query_map([knowledge_id], |row| {
        Ok(LinkedEvidence {
            evidence: row_to_evidence(row)?,
            relation: row.get(12)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("listing claim evidence")
}

pub fn set_claim_refuted(conn: &Connection, knowledge_id: &str, reason: &str) -> Result<()> {
    if reason.trim().is_empty() {
        return Err(anyhow!("refutation reason cannot be empty"));
    }
    if reason.trim().chars().count() > 16_384 {
        return Err(anyhow!("refutation reason exceeds 16384 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let has_curated_counter_evidence: bool = tx.query_row(
        "SELECT EXISTS(
            SELECT 1
            FROM knowledge_evidence ke
            JOIN evidence e ON e.id = ke.evidence_id
            WHERE ke.knowledge_id = ?1
              AND ke.relation = 'contradicts'
              AND e.trust_zone = 'curated'
         )",
        [knowledge_id],
        |row| row.get(0),
    )?;
    if !has_curated_counter_evidence {
        return Err(anyhow!(
            "refuting a claim requires curated contradictory evidence"
        ));
    }

    let previous: ClaimSupport = tx
        .query_row(
            "SELECT support_state FROM knowledge WHERE id = ?1",
            [knowledge_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown knowledge id: {knowledge_id}"))?;
    tx.execute(
        "UPDATE knowledge SET support_state = 'refuted' WHERE id = ?1",
        [knowledge_id],
    )?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: knowledge_id,
            event_type: "claim_refuted",
            actor: "user_review",
            reason: reason.trim(),
            from_value: Some(previous.as_str()),
            to_value: Some(ClaimSupport::Refuted.as_str()),
        },
    )?;
    tx.commit()?;
    Ok(())
}

fn recompute_claim_support(conn: &Connection, knowledge_id: &str) -> Result<()> {
    let previous: ClaimSupport = conn
        .query_row(
            "SELECT support_state FROM knowledge WHERE id = ?1",
            [knowledge_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown knowledge id: {knowledge_id}"))?;

    // Refutation is an explicit review decision and cannot be silently undone
    // by attaching more evidence. A reviewer must create a new version instead.
    if previous == ClaimSupport::Refuted {
        return Ok(());
    }

    let (supporting_families, contradicting_families): (i64, i64) = conn.query_row(
        "SELECT
             COUNT(DISTINCT CASE WHEN ke.relation = 'supports' THEN e.source_family END),
             COUNT(DISTINCT CASE WHEN ke.relation = 'contradicts' THEN e.source_family END)
         FROM knowledge_evidence ke
         JOIN evidence e ON e.id = ke.evidence_id
         WHERE ke.knowledge_id = ?1
           AND e.trust_zone = 'curated'",
        [knowledge_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    let next = if contradicting_families > 0 {
        ClaimSupport::Contested
    } else if supporting_families >= 2 {
        ClaimSupport::Corroborated
    } else if supporting_families == 1 {
        ClaimSupport::Supported
    } else {
        ClaimSupport::Candidate
    };

    if next != previous {
        conn.execute(
            "UPDATE knowledge SET support_state = ?1 WHERE id = ?2",
            params![next.as_str(), knowledge_id],
        )?;
        insert_audit_event(
            conn,
            AuditEvent {
                entity_type: "knowledge",
                entity_id: knowledge_id,
                event_type: "claim_support_changed",
                actor: "deterministic_evidence_policy",
                reason:
                    "Recomputed claim support from curated evidence and distinct source families.",
                from_value: Some(previous.as_str()),
                to_value: Some(next.as_str()),
            },
        )?;
    }
    Ok(())
}

struct AuditEvent<'a> {
    entity_type: &'a str,
    entity_id: &'a str,
    event_type: &'a str,
    actor: &'a str,
    reason: &'a str,
    from_value: Option<&'a str>,
    to_value: Option<&'a str>,
}

fn insert_audit_event(conn: &Connection, event: AuditEvent<'_>) -> Result<()> {
    conn.execute(
        "INSERT INTO audit_events(
            id, entity_type, entity_id, event_type, actor, reason,
            from_value, to_value, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            Uuid::new_v4().to_string(),
            event.entity_type,
            event.entity_id,
            event.event_type,
            event.actor,
            event.reason,
            event.from_value,
            event.to_value,
            now_unix()?
        ],
    )?;
    Ok(())
}

/// Return only active claims that have admissible evidence support.
/// Candidate, contested, refuted, superseded, and archived claims are never
/// eligible for automatic answer generation.
pub fn search_answerable_records(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Vec<KnowledgeRecord>> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT k.id, k.kind, k.text, k.status, k.source, k.created_at, k.supersedes_id,
                k.support_state, k.lifecycle_state, k.legacy_status
         FROM knowledge_fts f JOIN knowledge k ON k.rowid = f.rowid
         WHERE knowledge_fts MATCH ?1
           AND k.lifecycle_state = 'active'
           AND k.support_state IN ('supported','corroborated')
         ORDER BY bm25(knowledge_fts), k.created_at DESC, k.id ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![fts_query, limit.min(100) as i64], row_to_record)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("searching answerable knowledge")
}

pub fn schema_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?)
}

/// Create a self-contained, integrity-checked snapshot using SQLite's online
/// backup API. This is safe for a live WAL database. Do not copy only the
/// database file with a filesystem copy while SQLite is running.
pub fn backup_database(conn: &Connection, destination: impl AsRef<Path>) -> Result<PathBuf> {
    let destination = destination.as_ref();
    if destination.exists() {
        return Err(anyhow!(
            "backup destination already exists: {}",
            destination.display()
        ));
    }
    ensure_database_parent(destination)?;

    let source_path: String = conn
        .query_row(
            "SELECT file FROM pragma_database_list WHERE name = 'main'",
            [],
            |row| row.get(0),
        )
        .context("reading source database path for backup")?;
    if source_path.is_empty() {
        return Err(anyhow!("backups of in-memory databases are not supported"));
    }

    let canonical_source = fs::canonicalize(&source_path)
        .with_context(|| format!("resolving source database {}", source_path))?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = fs::canonicalize(parent)
        .with_context(|| format!("resolving backup directory {}", parent.display()))?;
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("backup destination must name a file"))?;
    let canonical_destination = canonical_parent.join(file_name);

    #[cfg(windows)]
    let same_file = canonical_source
        .to_string_lossy()
        .eq_ignore_ascii_case(&canonical_destination.to_string_lossy());
    #[cfg(not(windows))]
    let same_file = canonical_source == canonical_destination;

    if same_file {
        return Err(anyhow!(
            "backup destination must differ from the source database"
        ));
    }

    let mut destination_connection = Connection::open(&canonical_destination)
        .with_context(|| format!("creating backup {}", canonical_destination.display()))?;
    destination_connection.busy_timeout(std::time::Duration::from_secs(5))?;

    let backup_result = (|| -> Result<()> {
        let backup = Backup::new(conn, &mut destination_connection)
            .context("starting SQLite online backup")?;
        backup
            .run_to_completion(64, std::time::Duration::from_millis(5), None)
            .context("copying SQLite database snapshot")
    })();

    if let Err(error) = backup_result {
        drop(destination_connection);
        let _ = fs::remove_file(&canonical_destination);
        return Err(error);
    }

    let verification = (|| -> Result<()> {
        let integrity = integrity_check(&destination_connection)?;
        if integrity != "ok" {
            return Err(anyhow!("backup failed SQLite integrity_check: {integrity}"));
        }
        let version = schema_version(&destination_connection)?;
        if version != SCHEMA_VERSION {
            return Err(anyhow!(
                "backup schema version {version} does not match expected {SCHEMA_VERSION}"
            ));
        }
        verify_fts_index(&destination_connection).context("verifying FTS5 index in backup")?;
        let foreign_key_violations: i64 = destination_connection.query_row(
            "SELECT COUNT(*) FROM pragma_foreign_key_check",
            [],
            |row| row.get(0),
        )?;
        if foreign_key_violations != 0 {
            return Err(anyhow!(
                "backup contains {foreign_key_violations} foreign-key violations"
            ));
        }

        let source_counts = database_content_counts(conn)?;
        let backup_counts = database_content_counts(&destination_connection)?;
        if source_counts != backup_counts {
            return Err(anyhow!(
                "backup count mismatch: source={source_counts:?}, backup={backup_counts:?}"
            ));
        }
        Ok(())
    })();

    drop(destination_connection);

    if let Err(error) = verification {
        let _ = fs::remove_file(&canonical_destination);
        return Err(error);
    }

    if let Err(error) = fs::OpenOptions::new()
        .write(true)
        .open(&canonical_destination)
        .and_then(|file| file.sync_all())
    {
        let _ = fs::remove_file(&canonical_destination);
        return Err(error)
            .with_context(|| format!("flushing backup file {}", canonical_destination.display()));
    }

    Ok(canonical_destination)
}

/// Restore a validated v2 backup into a new destination file.
/// Existing files are never replaced; callers must explicitly choose a new path.
pub fn restore_database(
    source_backup: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<PathBuf> {
    let source_backup = source_backup.as_ref();
    if !source_backup.is_file() {
        return Err(anyhow!(
            "backup source does not exist or is not a file: {}",
            source_backup.display()
        ));
    }
    if destination.as_ref().exists() {
        return Err(anyhow!(
            "restore destination already exists: {}",
            destination.as_ref().display()
        ));
    }

    let source = Connection::open_with_flags(source_backup, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening backup source {}", source_backup.display()))?;
    source.busy_timeout(std::time::Duration::from_secs(5))?;

    let integrity = integrity_check(&source)?;
    if integrity != "ok" {
        return Err(anyhow!(
            "restore source failed SQLite integrity_check: {integrity}"
        ));
    }
    let version = schema_version(&source)?;
    if version != SCHEMA_VERSION {
        return Err(anyhow!(
            "restore requires schema v{SCHEMA_VERSION}; source backup is schema v{version}"
        ));
    }

    source
        .query_row("SELECT COUNT(*) FROM knowledge_fts", [], |row| {
            row.get::<_, i64>(0)
        })
        .context("checking FTS5 index in restore source")?;
    let foreign_key_violations: i64 =
        source.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if foreign_key_violations != 0 {
        return Err(anyhow!(
            "restore source contains {foreign_key_violations} foreign-key violations"
        ));
    }

    // Reuse the verified online backup path. It creates a new file and repeats
    // schema, FTS5, integrity, foreign-key, and content-table checks.
    backup_database(&source, destination)
        .context("restoring validated backup into a new destination")
}

fn database_content_counts(conn: &Connection) -> Result<(i64, i64, i64, i64)> {
    let knowledge: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?;
    let evidence: i64 = conn.query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))?;
    let links: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge_evidence", [], |row| {
        row.get(0)
    })?;
    let audit: i64 = conn.query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))?;
    Ok((knowledge, evidence, links, audit))
}

fn jsonl_counts(conn: &Connection) -> Result<JsonlCounts> {
    let schema_migrations: i64 =
        conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    let (knowledge, evidence, knowledge_evidence, audit_events) = database_content_counts(conn)?;
    Ok(JsonlCounts {
        schema_migrations: schema_migrations as u64,
        knowledge: knowledge as u64,
        evidence: evidence as u64,
        knowledge_evidence: knowledge_evidence as u64,
        audit_events: audit_events as u64,
    })
}

fn write_jsonl_line<W: Write>(
    writer: &mut W,
    line: &JsonlLine,
    digest: Option<&mut Sha256State>,
) -> Result<()> {
    let encoded = serde_json::to_vec(line).context("serializing JSONL record")?;
    if encoded.len().saturating_add(1) > MAX_JSONL_LINE_BYTES {
        return Err(anyhow!("JSONL record exceeds the 2 MiB line limit"));
    }
    writer.write_all(&encoded).context("writing JSONL record")?;
    writer
        .write_all(b"\n")
        .context("writing JSONL line ending")?;

    if let Some(digest) = digest {
        digest.update(&encoded);
        digest.update(b"\n");
    }
    Ok(())
}

fn publish_new_file(temporary_path: &Path, destination: &Path) -> Result<()> {
    if destination.exists() {
        return Err(anyhow!(
            "destination already exists: {}",
            destination.display()
        ));
    }

    // Both paths are siblings, so a hard link is an atomic, no-overwrite
    // publication on the target Windows NTFS filesystem and common local FSes.
    fs::hard_link(temporary_path, destination).with_context(|| {
        format!(
            "publishing new file {} without overwriting an existing destination",
            destination.display()
        )
    })?;
    let _ = fs::remove_file(temporary_path);
    Ok(())
}

fn remove_temporary_database(path: &Path) {
    let _ = fs::remove_file(path);
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    let _ = fs::remove_file(PathBuf::from(wal));
    let mut shm = path.as_os_str().to_os_string();
    shm.push("-shm");
    let _ = fs::remove_file(PathBuf::from(shm));
}

pub fn export_jsonl_database(conn: &Connection, destination: impl AsRef<Path>) -> Result<PathBuf> {
    let destination = destination.as_ref();
    if destination.exists() {
        return Err(anyhow!(
            "JSONL export destination already exists: {}",
            destination.display()
        ));
    }
    ensure_database_parent(destination)?;
    if schema_version(conn)? != SCHEMA_VERSION {
        return Err(anyhow!("JSONL export requires schema v{SCHEMA_VERSION}"));
    }

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("JSONL export destination must name a file"))?;
    let temporary_path = parent.join(format!(
        ".{}.{}.tmp",
        file_name.to_string_lossy(),
        Uuid::new_v4()
    ));

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .with_context(|| format!("creating temporary export {}", temporary_path.display()))?;

    let export_result = (|| -> Result<()> {
        // Establish one SQLite read snapshot before collecting any table data.
        let tx = conn.unchecked_transaction()?;
        let integrity = integrity_check(&tx)?;
        if integrity != "ok" {
            return Err(anyhow!(
                "JSONL source failed SQLite integrity_check: {integrity}"
            ));
        }
        let foreign_key_violations: i64 =
            tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if foreign_key_violations != 0 {
            return Err(anyhow!(
                "JSONL source contains {foreign_key_violations} foreign-key violations"
            ));
        }
        let counts = jsonl_counts(&tx)?;
        let header = JsonlHeader {
            format: "primus-jsonl".to_owned(),
            format_version: JSONL_FORMAT_VERSION,
            schema_version: SCHEMA_VERSION,
            exported_at: now_unix()?,
            counts: counts.clone(),
        };

        let mut writer = BufWriter::new(file);
        write_jsonl_line(&mut writer, &JsonlLine::Header(header), None)?;
        let mut digest = Sha256State::new();

        {
            let mut statement = tx.prepare(
                "SELECT version, applied_at
                 FROM schema_migrations
                 ORDER BY version ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlSchemaMigration {
                    version: row.get(0)?,
                    applied_at: row.get(1)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::SchemaMigration(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT rowid, id, kind, text, status, source, created_at,
                        supersedes_id, legacy_status, support_state, lifecycle_state
                 FROM knowledge
                 ORDER BY rowid ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlKnowledge {
                    rowid: row.get(0)?,
                    id: row.get(1)?,
                    kind: row.get(2)?,
                    text: row.get(3)?,
                    status: row.get(4)?,
                    source: row.get(5)?,
                    created_at: row.get(6)?,
                    supersedes_id: row.get(7)?,
                    legacy_status: row.get(8)?,
                    support_state: row.get(9)?,
                    lifecycle_state: row.get(10)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::Knowledge(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, origin_type, source_family, locator, title,
                        content_sha256, excerpt, observed_at, captured_at,
                        ingested_at, trust_zone, review_note
                 FROM evidence
                 ORDER BY id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlEvidence {
                    id: row.get(0)?,
                    origin_type: row.get(1)?,
                    source_family: row.get(2)?,
                    locator: row.get(3)?,
                    title: row.get(4)?,
                    content_sha256: row.get(5)?,
                    excerpt: row.get(6)?,
                    observed_at: row.get(7)?,
                    captured_at: row.get(8)?,
                    ingested_at: row.get(9)?,
                    trust_zone: row.get(10)?,
                    review_note: row.get(11)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::Evidence(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT knowledge_id, evidence_id, relation, created_at
                 FROM knowledge_evidence
                 ORDER BY knowledge_id ASC, evidence_id ASC, relation ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlKnowledgeEvidence {
                    knowledge_id: row.get(0)?,
                    evidence_id: row.get(1)?,
                    relation: row.get(2)?,
                    created_at: row.get(3)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::KnowledgeEvidence(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, entity_type, entity_id, event_type, actor, reason,
                        from_value, to_value, created_at
                 FROM audit_events
                 ORDER BY created_at ASC, id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlAuditEvent {
                    id: row.get(0)?,
                    entity_type: row.get(1)?,
                    entity_id: row.get(2)?,
                    event_type: row.get(3)?,
                    actor: row.get(4)?,
                    reason: row.get(5)?,
                    from_value: row.get(6)?,
                    to_value: row.get(7)?,
                    created_at: row.get(8)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::AuditEvent(record),
                    Some(&mut digest),
                )?;
            }
        }

        let footer = JsonlFooter {
            counts,
            sha256: digest.finish_hex(),
        };
        write_jsonl_line(&mut writer, &JsonlLine::Footer(footer), None)?;
        writer.flush().context("flushing JSONL export")?;
        writer
            .get_ref()
            .sync_all()
            .context("syncing JSONL export to disk")?;
        let export_size = writer.get_ref().metadata()?.len();
        if export_size > MAX_JSONL_FILE_BYTES {
            return Err(anyhow!(
                "JSONL export exceeds the {} MiB file limit",
                MAX_JSONL_FILE_BYTES / (1024 * 1024)
            ));
        }
        drop(writer);
        tx.commit().context("closing JSONL export read snapshot")?;
        // Validate the finished interchange file before publishing it. This
        // checks its checksum, referential graph, support states, and limits.
        read_validated_jsonl(&temporary_path).context("validating completed JSONL export")?;
        publish_new_file(&temporary_path, destination)?;
        Ok(())
    })();

    if let Err(error) = export_result {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }

    Ok(destination.to_path_buf())
}

fn jsonl_record_order(line: &JsonlLine) -> u8 {
    match line {
        JsonlLine::Header(_) => 0,
        JsonlLine::SchemaMigration(_) => 1,
        JsonlLine::Knowledge(_) => 2,
        JsonlLine::Evidence(_) => 3,
        JsonlLine::KnowledgeEvidence(_) => 4,
        JsonlLine::AuditEvent(_) => 5,
        JsonlLine::Footer(_) => 6,
    }
}

fn valid_claim_support(value: &str) -> bool {
    matches!(
        value,
        "candidate" | "supported" | "corroborated" | "contested" | "refuted"
    )
}

fn valid_lifecycle(value: &str) -> bool {
    matches!(value, "active" | "superseded" | "archived")
}

fn valid_evidence_origin(value: &str) -> bool {
    matches!(
        value,
        "user_input"
            | "document"
            | "web"
            | "tool_output"
            | "model_output"
            | "task_outcome"
            | "system_generated"
    )
}

fn valid_trust_zone(value: &str) -> bool {
    matches!(value, "untrusted" | "curated" | "quarantined")
}

fn valid_evidence_relation(value: &str) -> bool {
    matches!(value, "supports" | "contradicts" | "contextualizes")
}

fn validate_jsonl_text(value: &str, field: &str, max_chars: usize) -> Result<()> {
    if value.trim().is_empty() {
        return Err(anyhow!("JSONL field '{field}' cannot be empty"));
    }
    if value.chars().count() > max_chars {
        return Err(anyhow!(
            "JSONL field '{field}' exceeds {max_chars} characters"
        ));
    }
    Ok(())
}

fn validate_jsonl_hash(value: &str) -> Result<()> {
    if value.len() != 64 || !value.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(anyhow!(
            "JSONL content_sha256 must contain 64 hexadecimal characters"
        ));
    }
    Ok(())
}

fn read_jsonl_line<R: BufRead>(reader: &mut R, buffer: &mut Vec<u8>) -> Result<bool> {
    buffer.clear();
    loop {
        let available = reader.fill_buf().context("reading JSONL input buffer")?;
        if available.is_empty() {
            if buffer.is_empty() {
                return Ok(false);
            }
            return Err(anyhow!("JSONL file must end every record with LF"));
        }

        let newline_position = available.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline_position.map_or(available.len(), |position| position + 1);
        if buffer
            .len()
            .checked_add(chunk_len)
            .is_none_or(|length| length > MAX_JSONL_LINE_BYTES)
        {
            return Err(anyhow!("JSONL line exceeds the 2 MiB limit"));
        }

        buffer.extend_from_slice(&available[..chunk_len]);
        reader.consume(chunk_len);
        if newline_position.is_some() {
            return Ok(true);
        }
    }
}

fn read_validated_jsonl(path: &Path) -> Result<ValidatedJsonl> {
    let metadata = fs::metadata(path)
        .with_context(|| format!("reading JSONL metadata from {}", path.display()))?;
    if !metadata.is_file() {
        return Err(anyhow!("JSONL source is not a regular file"));
    }
    if metadata.len() > MAX_JSONL_FILE_BYTES {
        return Err(anyhow!(
            "JSONL file exceeds the {} MiB import limit",
            MAX_JSONL_FILE_BYTES / (1024 * 1024)
        ));
    }

    let file =
        File::open(path).with_context(|| format!("opening JSONL source {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut raw_line = Vec::new();
    let mut total_bytes = 0u64;
    let mut records_seen = 0usize;
    let mut last_order = 0u8;
    let mut header: Option<JsonlHeader> = None;
    let mut footer: Option<JsonlFooter> = None;
    let mut actual_counts = JsonlCounts {
        schema_migrations: 0,
        knowledge: 0,
        evidence: 0,
        knowledge_evidence: 0,
        audit_events: 0,
    };
    let mut digest = Sha256State::new();

    let mut schema_migrations = Vec::new();
    let mut knowledge = Vec::new();
    let mut evidence = Vec::new();
    let mut links = Vec::new();
    let mut audit_events = Vec::new();

    let mut migration_versions = HashSet::new();
    let mut knowledge_ids = HashSet::new();
    let mut knowledge_rowids = HashSet::new();
    let mut evidence_ids = HashSet::new();
    let mut audit_ids = HashSet::new();
    let mut link_keys = HashSet::new();
    let mut supersedes = HashMap::<String, Option<String>>::new();
    let mut lifecycle_by_knowledge = HashMap::<String, String>::new();
    let mut curated_support_families = HashMap::<String, HashSet<String>>::new();
    let mut curated_contradictions = HashSet::<String>::new();

    loop {
        if !read_jsonl_line(&mut reader, &mut raw_line)? {
            break;
        }
        let bytes_read = raw_line.len();

        total_bytes = total_bytes.saturating_add(bytes_read as u64);
        if total_bytes > MAX_JSONL_FILE_BYTES {
            return Err(anyhow!("JSONL file exceeds the import size limit"));
        }

        let line_bytes = &raw_line[..raw_line.len() - 1];
        if line_bytes.is_empty() || line_bytes.contains(&b'\r') {
            return Err(anyhow!("JSONL lines must be non-empty and use LF newlines"));
        }

        let line: JsonlLine = serde_json::from_slice(line_bytes).context("parsing JSONL record")?;

        if header.is_none() {
            match line {
                JsonlLine::Header(value) => {
                    if value.format != "primus-jsonl"
                        || value.format_version != JSONL_FORMAT_VERSION
                        || value.schema_version != SCHEMA_VERSION
                    {
                        return Err(anyhow!("unsupported JSONL format or schema version"));
                    }
                    header = Some(value);
                    continue;
                }
                _ => return Err(anyhow!("JSONL file must begin with one header record")),
            }
        }

        if footer.is_some() {
            return Err(anyhow!("JSONL footer must be the final record"));
        }

        let order = jsonl_record_order(&line);
        if order == 0 {
            return Err(anyhow!("JSONL file contains more than one header"));
        }
        if order < last_order {
            return Err(anyhow!("JSONL entity records are not in canonical order"));
        }
        last_order = order;

        match line {
            JsonlLine::Header(_) => {
                return Err(anyhow!("JSONL file contains more than one header"));
            }
            JsonlLine::Footer(value) => {
                footer = Some(value);
            }
            JsonlLine::SchemaMigration(record) => {
                if record.version <= 0 || record.version > SCHEMA_VERSION {
                    return Err(anyhow!("unsupported schema migration version"));
                }
                if !migration_versions.insert(record.version) {
                    return Err(anyhow!("duplicate JSONL schema migration version"));
                }
                actual_counts.schema_migrations += 1;
                schema_migrations.push(record);
            }
            JsonlLine::Knowledge(record) => {
                if record.rowid <= 0 || !knowledge_rowids.insert(record.rowid) {
                    return Err(anyhow!("invalid or duplicate JSONL knowledge rowid"));
                }
                validate_jsonl_text(&record.id, "knowledge.id", 256)?;
                validate_kind(&record.kind)?;
                validate_status(&record.status)?;
                validate_status(&record.legacy_status)?;
                validate_jsonl_text(&record.text, "knowledge.text", 100_000)?;
                validate_jsonl_text(&record.source, "knowledge.source", 4_096)?;
                if !valid_claim_support(&record.support_state)
                    || !valid_lifecycle(&record.lifecycle_state)
                {
                    return Err(anyhow!("invalid JSONL claim support or lifecycle state"));
                }
                if let Some(previous) = &record.supersedes_id {
                    validate_jsonl_text(previous, "knowledge.supersedes_id", 256)?;
                }
                if !knowledge_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL knowledge ID"));
                }
                supersedes.insert(record.id.clone(), record.supersedes_id.clone());
                lifecycle_by_knowledge.insert(record.id.clone(), record.lifecycle_state.clone());
                actual_counts.knowledge += 1;
                knowledge.push(record);
            }
            JsonlLine::Evidence(record) => {
                validate_jsonl_text(&record.id, "evidence.id", 256)?;
                validate_jsonl_text(&record.source_family, "evidence.source_family", 4_096)?;
                if record.source_family != record.source_family.trim().to_lowercase() {
                    return Err(anyhow!(
                        "JSONL evidence source_family must be trimmed and lowercase"
                    ));
                }
                if !valid_evidence_origin(&record.origin_type)
                    || !valid_trust_zone(&record.trust_zone)
                {
                    return Err(anyhow!("invalid JSONL evidence origin or trust zone"));
                }
                if let Some(hash) = &record.content_sha256 {
                    validate_jsonl_hash(hash)?;
                }
                if record
                    .excerpt
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 4_000)
                {
                    return Err(anyhow!("JSONL evidence excerpt exceeds 4000 characters"));
                }
                if record
                    .title
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 8_192)
                    || record
                        .locator
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 16_384)
                    || record
                        .review_note
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 8_192)
                {
                    return Err(anyhow!("JSONL evidence metadata exceeds its size limit"));
                }
                if !evidence_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL evidence ID"));
                }
                actual_counts.evidence += 1;
                evidence.push(record);
            }
            JsonlLine::KnowledgeEvidence(record) => {
                validate_jsonl_text(&record.knowledge_id, "link.knowledge_id", 256)?;
                validate_jsonl_text(&record.evidence_id, "link.evidence_id", 256)?;
                if !valid_evidence_relation(&record.relation) {
                    return Err(anyhow!("invalid JSONL evidence relation"));
                }
                let key = (
                    record.knowledge_id.clone(),
                    record.evidence_id.clone(),
                    record.relation.clone(),
                );
                if !link_keys.insert(key) {
                    return Err(anyhow!("duplicate JSONL knowledge/evidence link"));
                }
                actual_counts.knowledge_evidence += 1;
                links.push(record);
            }
            JsonlLine::AuditEvent(record) => {
                validate_jsonl_text(&record.id, "audit.id", 256)?;
                validate_jsonl_text(&record.entity_type, "audit.entity_type", 128)?;
                validate_jsonl_text(&record.entity_id, "audit.entity_id", 256)?;
                validate_jsonl_text(&record.event_type, "audit.event_type", 128)?;
                validate_jsonl_text(&record.actor, "audit.actor", 256)?;
                validate_jsonl_text(&record.reason, "audit.reason", 16_384)?;
                if record
                    .from_value
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 16_384)
                    || record
                        .to_value
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 16_384)
                {
                    return Err(anyhow!("JSONL audit value exceeds its size limit"));
                }
                if !audit_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL audit event ID"));
                }
                actual_counts.audit_events += 1;
                audit_events.push(record);
            }
        }

        records_seen += 1;
        if records_seen > MAX_JSONL_RECORDS {
            return Err(anyhow!("JSONL file exceeds the record-count limit"));
        }
        if order != 6 {
            digest.update(&raw_line);
        }
    }

    let header = header.ok_or_else(|| anyhow!("JSONL header is missing"))?;
    let footer = footer.ok_or_else(|| anyhow!("JSONL footer is missing"))?;
    if header.counts != actual_counts || footer.counts != actual_counts {
        return Err(anyhow!(
            "JSONL header/footer counts do not match actual records"
        ));
    }
    if footer.sha256.len() != 64
        || !footer
            .sha256
            .chars()
            .all(|character| character.is_ascii_hexdigit())
        || !footer.sha256.eq_ignore_ascii_case(&digest.finish_hex())
    {
        return Err(anyhow!("JSONL SHA-256 digest mismatch"));
    }
    if migration_versions != HashSet::from([1, 2]) {
        return Err(anyhow!(
            "JSONL export must include schema migrations 1 and 2"
        ));
    }

    let mut superseded_ids = HashSet::new();
    for (knowledge_id, previous_id) in &supersedes {
        if let Some(previous_id) = previous_id {
            if previous_id == knowledge_id || !knowledge_ids.contains(previous_id) {
                return Err(anyhow!(
                    "JSONL supersession link references an invalid knowledge ID"
                ));
            }
            superseded_ids.insert(previous_id.clone());
            if lifecycle_by_knowledge.get(previous_id).map(String::as_str) != Some("superseded") {
                return Err(anyhow!(
                    "JSONL predecessor lifecycle must be superseded when a successor references it"
                ));
            }
        }
    }
    for (knowledge_id, lifecycle) in &lifecycle_by_knowledge {
        if lifecycle == "superseded" && !superseded_ids.contains(knowledge_id) {
            return Err(anyhow!(
                "JSONL superseded knowledge must have at least one successor"
            ));
        }
    }

    // Refuse cycles in the supersession chain instead of importing an invalid
    // correction graph that could later confuse lifecycle and retrieval logic.
    for start in supersedes.keys() {
        let mut visited = HashSet::new();
        let mut current = Some(start.as_str());
        while let Some(id) = current {
            if !visited.insert(id.to_owned()) {
                return Err(anyhow!("JSONL contains a supersession cycle"));
            }
            current = supersedes.get(id).and_then(|previous| previous.as_deref());
        }
    }

    let evidence_by_id: HashMap<&str, &JsonlEvidence> = evidence
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();

    for link in &links {
        if !knowledge_ids.contains(&link.knowledge_id) || !evidence_ids.contains(&link.evidence_id)
        {
            return Err(anyhow!(
                "JSONL evidence link references a missing claim or evidence record"
            ));
        }
        let source = evidence_by_id
            .get(link.evidence_id.as_str())
            .ok_or_else(|| anyhow!("JSONL evidence link references missing evidence"))?;
        if source.trust_zone == "curated" {
            match link.relation.as_str() {
                "supports" => {
                    curated_support_families
                        .entry(link.knowledge_id.clone())
                        .or_default()
                        .insert(source.source_family.clone());
                }
                "contradicts" => {
                    curated_contradictions.insert(link.knowledge_id.clone());
                }
                _ => {}
            }
        }
    }

    for record in &knowledge {
        let support_families = curated_support_families
            .get(&record.id)
            .map(HashSet::len)
            .unwrap_or(0);
        let has_contradiction = curated_contradictions.contains(&record.id);
        match record.support_state.as_str() {
            "candidate" if support_families > 0 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL candidate claim conflicts with curated supporting or contradictory evidence"
                ));
            }
            "supported" if support_families != 1 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL supported claim requires exactly one curated supporting family and no contradiction"
                ));
            }
            "corroborated" if support_families < 2 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL corroborated claim requires at least two independent curated supporting families and no contradiction"
                ));
            }
            "contested" if !has_contradiction => {
                return Err(anyhow!(
                    "JSONL contested claim requires curated contradictory evidence"
                ));
            }
            "refuted" if !has_contradiction => {
                return Err(anyhow!(
                    "JSONL refuted claim requires curated contradictory evidence"
                ));
            }
            _ => {}
        }
    }

    for event in &audit_events {
        match event.entity_type.as_str() {
            "knowledge" if !knowledge_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing knowledge"));
            }
            "evidence" if !evidence_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing evidence"));
            }
            "schema" if event.entity_id != "1" && event.entity_id != "2" => {
                return Err(anyhow!(
                    "JSONL audit event references an unknown schema version"
                ));
            }
            "schema" | "knowledge" | "evidence" => {}
            _ => return Err(anyhow!("JSONL audit event has an unsupported entity type")),
        }
    }

    Ok(ValidatedJsonl {
        header,
        schema_migrations,
        knowledge,
        evidence,
        links,
        audit_events,
    })
}

fn validate_imported_database(conn: &Connection, expected: &JsonlCounts) -> Result<()> {
    if schema_version(conn)? != SCHEMA_VERSION {
        return Err(anyhow!(
            "imported database has an unexpected schema version"
        ));
    }
    if integrity_check(conn)? != "ok" {
        return Err(anyhow!("imported database failed SQLite integrity_check"));
    }

    let actual_counts = jsonl_counts(conn)?;
    if actual_counts != *expected {
        return Err(anyhow!(
            "imported database counts do not match the JSONL manifest"
        ));
    }
    verify_fts_index(conn).context("verifying rebuilt FTS5 index after JSONL import")?;

    let foreign_key_violations: i64 =
        conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if foreign_key_violations != 0 {
        return Err(anyhow!(
            "imported database contains {foreign_key_violations} foreign-key violations"
        ));
    }
    Ok(())
}

pub fn import_jsonl_database(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<PathBuf> {
    let source = source.as_ref();
    let destination = destination.as_ref();

    if destination.exists() {
        return Err(anyhow!(
            "JSONL import destination already exists: {}",
            destination.display()
        ));
    }

    let validated = read_validated_jsonl(source)?;
    ensure_database_parent(destination)?;

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("JSONL import destination must name a file"))?;
    let staging_path = parent.join(format!(
        ".{}.{}.staging.db",
        file_name.to_string_lossy(),
        Uuid::new_v4()
    ));

    let import_result = (|| -> Result<()> {
        let conn = open_database(&staging_path)?;
        {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(
                "DELETE FROM knowledge_evidence;
                 DELETE FROM evidence;
                 DELETE FROM knowledge;
                 DELETE FROM audit_events;
                 DELETE FROM schema_migrations;",
            )?;

            for record in &validated.schema_migrations {
                tx.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![record.version, record.applied_at],
                )?;
            }

            for record in &validated.knowledge {
                tx.execute(
                    "INSERT INTO knowledge(
                        rowid, id, kind, text, status, source, created_at,
                        supersedes_id, legacy_status, support_state, lifecycle_state
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10)",
                    params![
                        record.rowid,
                        record.id,
                        record.kind,
                        record.text,
                        record.status,
                        record.source,
                        record.created_at,
                        record.legacy_status,
                        record.support_state,
                        record.lifecycle_state
                    ],
                )?;
            }
            for record in &validated.knowledge {
                if let Some(previous_id) = &record.supersedes_id {
                    tx.execute(
                        "UPDATE knowledge SET supersedes_id = ?1 WHERE id = ?2",
                        params![previous_id, record.id],
                    )?;
                }
            }

            for record in &validated.evidence {
                tx.execute(
                    "INSERT INTO evidence(
                        id, origin_type, source_family, locator, title, content_sha256,
                        excerpt, observed_at, captured_at, ingested_at, trust_zone, review_note
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        record.id,
                        record.origin_type,
                        record.source_family,
                        record.locator,
                        record.title,
                        record.content_sha256,
                        record.excerpt,
                        record.observed_at,
                        record.captured_at,
                        record.ingested_at,
                        record.trust_zone,
                        record.review_note
                    ],
                )?;
            }

            for record in &validated.links {
                tx.execute(
                    "INSERT INTO knowledge_evidence(
                        knowledge_id, evidence_id, relation, created_at
                     ) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        record.knowledge_id,
                        record.evidence_id,
                        record.relation,
                        record.created_at
                    ],
                )?;
            }

            for record in &validated.audit_events {
                tx.execute(
                    "INSERT INTO audit_events(
                        id, entity_type, entity_id, event_type, actor, reason,
                        from_value, to_value, created_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        record.id,
                        record.entity_type,
                        record.entity_id,
                        record.event_type,
                        record.actor,
                        record.reason,
                        record.from_value,
                        record.to_value,
                        record.created_at
                    ],
                )?;
            }
            tx.commit().context("committing JSONL import transaction")?;
        }

        // Rebuild the derived lexical index from canonical knowledge rows.
        conn.execute(
            "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('rebuild')",
            [],
        )
        .context("rebuilding FTS5 index after JSONL import")?;
        validate_imported_database(&conn, &validated.header.counts)?;

        let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(anyhow!("imported database could not checkpoint its WAL"));
        }
        drop(conn);

        publish_new_file(&staging_path, destination)?;
        Ok(())
    })();

    if let Err(error) = import_result {
        remove_temporary_database(&staging_path);
        return Err(error);
    }

    Ok(destination.to_path_buf())
}

fn verify_fts_index_in_transaction(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT INTO knowledge_fts(knowledge_fts, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .context("checking FTS5 index against canonical knowledge content")?;

    let knowledge_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?;
    let fts_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM knowledge_fts", [], |row| row.get(0))?;
    if fts_count != knowledge_count {
        return Err(anyhow!(
            "FTS5 row count mismatch: index={fts_count}, knowledge={knowledge_count}"
        ));
    }
    Ok(())
}

/// Verify that the FTS5 index matches the canonical knowledge table.
pub fn verify_fts_index(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    verify_fts_index_in_transaction(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Rebuild only the derived FTS5 index; canonical claims and evidence are untouched.
pub fn rebuild_fts_index(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('rebuild')",
        [],
    )
    .context("rebuilding FTS5 index from canonical knowledge content")?;
    verify_fts_index_in_transaction(&tx)?;
    tx.commit()?;
    Ok(())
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
        support_state: row.get(7)?,
        lifecycle_state: row.get(8)?,
        legacy_status: row.get(9)?,
    })
}

fn row_to_evidence(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvidenceRecord> {
    Ok(EvidenceRecord {
        id: row.get(0)?,
        origin_type: row.get(1)?,
        source_family: row.get(2)?,
        locator: row.get(3)?,
        title: row.get(4)?,
        content_sha256: row.get(5)?,
        excerpt: row.get(6)?,
        observed_at: row.get(7)?,
        captured_at: row.get(8)?,
        ingested_at: row.get(9)?,
        trust_zone: row.get(10)?,
        review_note: row.get(11)?,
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

    fn rewrite_jsonl_entity_field(
        source: &Path,
        destination: &Path,
        record_type: &str,
        occurrence: usize,
        field: &str,
        value: &str,
    ) {
        let contents = fs::read_to_string(source).unwrap();
        let mut records = contents
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert!(records.len() >= 2, "JSONL must include a header and footer");

        let entity_count = records.len() - 2;
        let mut remaining = occurrence;
        let mut changed = false;
        for record in records.iter_mut().skip(1).take(entity_count) {
            if record.get("type").and_then(serde_json::Value::as_str) == Some(record_type) {
                if remaining == 0 {
                    record[field] = serde_json::Value::String(value.to_owned());
                    changed = true;
                    break;
                }
                remaining -= 1;
            }
        }
        assert!(changed, "requested JSONL record field was not found");

        let mut digest = Sha256State::new();
        for record in records.iter().skip(1).take(entity_count) {
            let encoded = serde_json::to_vec(record).unwrap();
            digest.update(&encoded);
            digest.update(b"\n");
        }
        records.last_mut().unwrap()["sha256"] = serde_json::Value::String(digest.finish_hex());

        let mut rewritten = Vec::new();
        for record in &records {
            rewritten.extend_from_slice(&serde_json::to_vec(record).unwrap());
            rewritten.push(b'\n');
        }
        fs::write(destination, rewritten).unwrap();
    }

    #[test]
    fn migration_is_idempotent_and_fts5_is_available() {
        let (_dir, conn) = db();
        assert_eq!(schema_version(&conn).unwrap(), 2);
        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 2);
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
    fn v1_migration_preserves_records_and_maps_legacy_statuses_conservatively() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy-v1.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at INTEGER NOT NULL
                );
                INSERT INTO schema_migrations(version, applied_at) VALUES (1, 100);

                CREATE TABLE knowledge (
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
                END;

                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('old','fact','Old memory','provisional','manual:legacy',100);
                INSERT INTO knowledge(id,kind,text,status,source,created_at,supersedes_id)
                    VALUES ('new','fact','New memory','verified','manual:legacy',200,'old');
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('disputed','fact','Disputed memory','disputed','legacy-note',300);
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('obsolete','fact','Obsolete memory','obsolete','legacy-note',400);"
            )
            .unwrap();
        }

        let conn = open_database(&path).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 2);

        let old = get_record(&conn, "old").unwrap().unwrap();
        assert_eq!(old.text, "Old memory");
        assert_eq!(old.legacy_status, "provisional");
        assert_eq!(old.support_state, ClaimSupport::Candidate);
        assert_eq!(old.lifecycle_state, MemoryLifecycle::Superseded);

        let new = get_record(&conn, "new").unwrap().unwrap();
        assert_eq!(new.text, "New memory");
        assert_eq!(new.legacy_status, "verified");
        assert_eq!(new.support_state, ClaimSupport::Candidate);

        let disputed = get_record(&conn, "disputed").unwrap().unwrap();
        assert_eq!(disputed.support_state, ClaimSupport::Contested);

        let obsolete = get_record(&conn, "obsolete").unwrap().unwrap();
        assert_eq!(obsolete.lifecycle_state, MemoryLifecycle::Archived);
        assert_eq!(integrity_check(&conn).unwrap(), "ok");

        let migration_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_events WHERE event_type = 'schema_migrated'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(migration_events, 1);
    }

    #[test]
    fn answerable_search_requires_curated_support_and_excludes_conflicts() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "The controlled answerable retrieval test",
            "verified",
            "legacy:manual",
            None,
        )
        .unwrap();

        assert!(
            search_answerable_records(&conn, "controlled answerable", 10)
                .unwrap()
                .is_empty()
        );

        let supporting = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "primary-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed source content.",
        )
        .unwrap();

        let answerable = search_answerable_records(&conn, "controlled answerable", 10).unwrap();
        assert_eq!(answerable.len(), 1);
        assert_eq!(answerable[0].support_state, ClaimSupport::Supported);

        let conflicting = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "independent-counter-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &conflicting.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &conn,
            &conflicting.id,
            EvidenceTrustZone::Curated,
            "Reviewed contradictory source.",
        )
        .unwrap();

        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert!(
            search_answerable_records(&conn, "controlled answerable", 10)
                .unwrap()
                .is_empty(),
            "contested claims must not enter automatic answer context"
        );
        assert_eq!(
            search_records(&conn, "controlled answerable", 10)
                .unwrap()
                .len(),
            1,
            "administrative search should still expose the contested record for review"
        );
    }

    #[test]
    fn failed_v2_migration_rolls_back_all_schema_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-rollback.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at INTEGER NOT NULL
                );
                INSERT INTO schema_migrations(version, applied_at) VALUES (1, 100);

                CREATE TABLE knowledge (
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
                END;
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('preserved','fact','Must survive rollback','provisional','legacy',100);

                -- Force a deterministic migration failure after the ALTER TABLE steps.
                CREATE TABLE evidence (conflicting_column TEXT);"
            )
            .unwrap();
        }

        assert!(open_database(&path).is_err());

        let conn = Connection::open(&path).unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 1);

        let columns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge')
                 WHERE name IN ('legacy_status','support_state','lifecycle_state')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(columns, 0, "partial ALTER TABLE changes must roll back");

        let text: String = conn
            .query_row(
                "SELECT text FROM knowledge WHERE id = 'preserved'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(text, "Must survive rollback");
    }

    #[test]
    fn reference_strings_do_not_promote_a_claim_without_evidence() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A claim with an old verified label",
            "verified",
            "publisher:example",
            None,
        )
        .unwrap();

        assert_eq!(record.legacy_status, "verified");
        assert_eq!(record.support_state, ClaimSupport::Candidate);
        assert!(list_evidence_for_claim(&conn, &record.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn independent_curated_evidence_controls_claim_support() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A testable claim",
            "provisional",
            "manual:note",
            None,
        )
        .unwrap();

        let evidence_a = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "Publisher-A".to_owned(),
                locator: Some("https://example.test/a".to_owned()),
                title: Some("Source A".to_owned()),
                content_sha256: None,
                excerpt: Some("Supporting excerpt A".to_owned()),
                observed_at: Some(1_000),
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &evidence_a.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );

        review_evidence(
            &conn,
            &evidence_a.id,
            EvidenceTrustZone::Curated,
            "Reviewed against the original publication.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );

        let copied_source = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-a".to_owned(),
                locator: Some("local:copied-article".to_owned()),
                title: Some("Copied Source A".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &copied_source.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &copied_source.id,
            EvidenceTrustZone::Curated,
            "Confirmed to reproduce the same publisher source.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported,
            "two records from the same source family are not independent"
        );

        let evidence_b = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "publisher-b".to_owned(),
                locator: Some("https://example.test/b".to_owned()),
                title: Some("Independent Source B".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &evidence_b.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &evidence_b.id,
            EvidenceTrustZone::Curated,
            "Independently reviewed source family.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Corroborated
        );

        let counter_evidence = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-c".to_owned(),
                locator: Some("https://example.test/c".to_owned()),
                title: Some("Contradictory Source".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &counter_evidence.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &conn,
            &counter_evidence.id,
            EvidenceTrustZone::Curated,
            "Contains material contradictory evidence.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert_eq!(list_evidence_for_claim(&conn, &record.id).unwrap().len(), 4);

        set_claim_refuted(
            &conn,
            &record.id,
            "Human review accepted the counter-evidence.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Refuted
        );
        assert!(search_records(&conn, "testable claim", 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn quarantining_supporting_evidence_removes_its_support() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A possibly poisoned claim",
            "provisional",
            "legacy-note",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "suspicious-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(&conn, &record.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &conn,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Initially reviewed as admissible.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );

        review_evidence(
            &conn,
            &evidence.id,
            EvidenceTrustZone::Quarantined,
            "Later flagged for provenance manipulation.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );
        assert_eq!(
            list_evidence_for_claim(&conn, &record.id).unwrap()[0]
                .evidence
                .trust_zone,
            EvidenceTrustZone::Quarantined
        );
    }

    #[test]
    fn online_backup_is_a_verified_standalone_snapshot() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("primus-backup.db");

        let source = open_database(&source_path).unwrap();
        let claim = add_record(
            &source,
            "fact",
            "The backup snapshot preserves reviewed evidence",
            "provisional",
            "manual:backup-test",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "backup-test-source".to_owned(),
                locator: Some("local:backup-test".to_owned()),
                title: Some("Backup test source".to_owned()),
                content_sha256: None,
                excerpt: Some("Evidence copied into the snapshot.".to_owned()),
                observed_at: Some(123),
            },
        )
        .unwrap();
        link_evidence(&source, &claim.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &source,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Curated for backup snapshot test.",
        )
        .unwrap();

        backup_database(&source, &backup_path).unwrap();

        // Prove this is a snapshot: later writes to the live source are absent.
        let later = add_record(
            &source,
            "fact",
            "This later record must not be in the earlier backup snapshot",
            "provisional",
            "manual:after-backup",
            None,
        )
        .unwrap();

        drop(source);
        let restored = open_database(&backup_path).unwrap();
        assert_eq!(schema_version(&restored).unwrap(), 2);
        assert_eq!(integrity_check(&restored).unwrap(), "ok");
        assert!(get_record(&restored, &claim.id).unwrap().is_some());
        assert!(get_record(&restored, &later.id).unwrap().is_none());
        assert_eq!(
            get_record(&restored, &claim.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        let linked = list_evidence_for_claim(&restored, &claim.id).unwrap();
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].evidence.trust_zone, EvidenceTrustZone::Curated);

        let foreign_key_violations: i64 = restored
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(foreign_key_violations, 0);
    }

    #[test]
    fn restore_creates_a_valid_new_database_and_preserves_snapshot_boundary() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let restore_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("backup.db");
        let restored_path = restore_dir.path().join("restored.db");

        let source = open_database(&source_path).unwrap();
        let claim = add_record(
            &source,
            "fact",
            "Restoration preserves claim and curated evidence",
            "provisional",
            "manual:restore-test",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "restore-test-source".to_owned(),
                locator: Some("local:restore-test".to_owned()),
                title: Some("Restore test evidence".to_owned()),
                content_sha256: None,
                excerpt: Some("Curated evidence preserved by restore.".to_owned()),
                observed_at: Some(456),
            },
        )
        .unwrap();
        link_evidence(&source, &claim.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &source,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Reviewed for restore test.",
        )
        .unwrap();
        backup_database(&source, &backup_path).unwrap();
        drop(source);

        restore_database(&backup_path, &restored_path).unwrap();

        let restored = open_database(&restored_path).unwrap();
        assert_eq!(schema_version(&restored).unwrap(), 2);
        assert_eq!(integrity_check(&restored).unwrap(), "ok");
        let restored_claim = get_record(&restored, &claim.id).unwrap().unwrap();
        assert_eq!(restored_claim.support_state, ClaimSupport::Supported);
        assert_eq!(
            list_evidence_for_claim(&restored, &claim.id).unwrap().len(),
            1
        );
    }

    #[test]
    fn restore_refuses_existing_destination_without_modifying_it() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("backup.db");
        let existing_path = backup_dir.path().join("existing.db");

        let source = open_database(&source_path).unwrap();
        backup_database(&source, &backup_path).unwrap();
        drop(source);

        fs::write(&existing_path, b"preserve-existing-destination").unwrap();
        assert!(restore_database(&backup_path, &existing_path).is_err());
        assert_eq!(
            fs::read(existing_path).unwrap(),
            b"preserve-existing-destination"
        );
    }

    #[test]
    fn online_backup_refuses_source_and_existing_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("primus.db");
        let conn = open_database(&path).unwrap();

        assert!(backup_database(&conn, &path).is_err());

        let existing = dir.path().join("already-exists.db");
        fs::write(&existing, b"do not overwrite").unwrap();
        assert!(backup_database(&conn, &existing).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"do not overwrite");
    }

    #[test]
    fn sha256_matches_standard_vectors_and_incremental_updates() {
        let empty = Sha256State::new().finish_hex();
        assert_eq!(
            empty,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let mut abc = Sha256State::new();
        abc.update(b"a");
        abc.update(b"bc");
        assert_eq!(
            abc.finish_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let mut multi_block = Sha256State::new();
        multi_block.update(&vec![b'a'; 1_000_000]);
        assert_eq!(
            multi_block.finish_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn fts5_integrity_detects_stale_index_and_rebuild_repairs_it() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A canonical memory entry for FTS repair testing",
            "provisional",
            "test:fts-rebuild",
            None,
        )
        .unwrap();

        verify_fts_index(&conn).unwrap();
        conn.execute(
            "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('delete-all')",
            [],
        )
        .unwrap();
        assert!(
            verify_fts_index(&conn).is_err(),
            "FTS5 verification must compare the index to canonical content"
        );

        rebuild_fts_index(&conn).unwrap();
        verify_fts_index(&conn).unwrap();
        let matches = search_records(&conn, "canonical memory FTS repair", 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, record.id);
    }

    #[test]
    fn jsonl_line_reader_enforces_limit_before_extending_buffer() {
        let oversized = vec![b'x'; MAX_JSONL_LINE_BYTES + 1];
        let mut reader = std::io::Cursor::new(oversized);
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("2 MiB limit"));
        assert!(buffer.is_empty());
    }

    #[test]
    fn jsonl_line_reader_rejects_missing_final_lf() {
        let mut reader = std::io::Cursor::new(b"{\"type\":\"footer\"}".to_vec());
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("end every record with LF"));
    }

    #[test]
    fn jsonl_round_trip_preserves_claims_evidence_audit_and_retrieval() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("primus-export.jsonl");
        let imported_path = import_dir.path().join("primus-imported.db");

        let source = open_database(&source_path).unwrap();

        let supported = add_record(
            &source,
            "fact",
            "JSONL supported citrus claim is preserved",
            "verified",
            "legacy:jsonl-supported",
            None,
        )
        .unwrap();
        let supporting = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "jsonl-primary-source".to_owned(),
                locator: Some("local:jsonl-primary".to_owned()),
                title: Some("JSONL primary source".to_owned()),
                content_sha256: Some(
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned(),
                ),
                excerpt: Some("A source excerpt for export/import.".to_owned()),
                observed_at: Some(1_700_000_000),
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &supported.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &source,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed before JSONL export.",
        )
        .unwrap();

        let corroborated = add_record(
            &source,
            "fact",
            "JSONL corroborated mango claim is preserved",
            "provisional",
            "legacy:jsonl-corroborated",
            None,
        )
        .unwrap();
        for (family, relation) in [
            ("jsonl-family-a", EvidenceRelation::Supports),
            ("jsonl-family-b", EvidenceRelation::Supports),
        ] {
            let item = add_evidence(
                &source,
                &EvidenceInput {
                    origin_type: EvidenceOrigin::Web,
                    source_family: family.to_owned(),
                    locator: None,
                    title: Some(family.to_owned()),
                    content_sha256: None,
                    excerpt: None,
                    observed_at: None,
                },
            )
            .unwrap();
            link_evidence(&source, &corroborated.id, &item.id, relation).unwrap();
            review_evidence(
                &source,
                &item.id,
                EvidenceTrustZone::Curated,
                "Reviewed as an independent source family.",
            )
            .unwrap();
        }

        let contested = add_record(
            &source,
            "fact",
            "JSONL contested papaya claim is preserved",
            "provisional",
            "legacy:jsonl-contested",
            None,
        )
        .unwrap();
        for (family, relation) in [
            ("jsonl-contested-support", EvidenceRelation::Supports),
            ("jsonl-contested-counter", EvidenceRelation::Contradicts),
        ] {
            let item = add_evidence(
                &source,
                &EvidenceInput {
                    origin_type: EvidenceOrigin::Document,
                    source_family: family.to_owned(),
                    locator: None,
                    title: None,
                    content_sha256: None,
                    excerpt: None,
                    observed_at: None,
                },
            )
            .unwrap();
            link_evidence(&source, &contested.id, &item.id, relation).unwrap();
            review_evidence(
                &source,
                &item.id,
                EvidenceTrustZone::Curated,
                "Reviewed for the contested JSONL claim.",
            )
            .unwrap();
        }

        let refuted = add_record(
            &source,
            "fact",
            "JSONL refuted guava claim is preserved",
            "provisional",
            "legacy:jsonl-refuted",
            None,
        )
        .unwrap();
        let counter = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "jsonl-refutation-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &refuted.id,
            &counter.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &source,
            &counter.id,
            EvidenceTrustZone::Curated,
            "Reviewed counter-evidence.",
        )
        .unwrap();
        set_claim_refuted(&source, &refuted.id, "Accepted counter-evidence.").unwrap();

        let predecessor = add_record(
            &source,
            "fact",
            "JSONL predecessor fact",
            "provisional",
            "legacy:jsonl-predecessor",
            None,
        )
        .unwrap();
        let successor = add_record(
            &source,
            "fact",
            "JSONL successor fact",
            "verified",
            "legacy:jsonl-successor",
            Some(&predecessor.id),
        )
        .unwrap();

        let candidate = add_record(
            &source,
            "question",
            "JSONL unsupported candidate question",
            "hypothesis",
            "legacy:jsonl-candidate",
            None,
        )
        .unwrap();

        let before_counts = jsonl_counts(&source).unwrap();
        let before_rowid: i64 = source
            .query_row(
                "SELECT rowid FROM knowledge WHERE id = ?1",
                [&supported.id],
                |row| row.get(0),
            )
            .unwrap();

        export_jsonl_database(&source, &export_path).unwrap();
        assert!(export_path.is_file());
        assert!(export_jsonl_database(&source, &export_path).is_err());
        drop(source);

        import_jsonl_database(&export_path, &imported_path).unwrap();
        let imported = open_database(&imported_path).unwrap();

        assert_eq!(jsonl_counts(&imported).unwrap(), before_counts);
        assert_eq!(schema_version(&imported).unwrap(), 2);
        assert_eq!(integrity_check(&imported).unwrap(), "ok");

        assert_eq!(
            get_record(&imported, &supported.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        assert_eq!(
            get_record(&imported, &corroborated.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Corroborated
        );
        assert_eq!(
            get_record(&imported, &contested.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert_eq!(
            get_record(&imported, &refuted.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Refuted
        );
        assert_eq!(
            get_record(&imported, &predecessor.id)
                .unwrap()
                .unwrap()
                .lifecycle_state,
            MemoryLifecycle::Superseded
        );
        assert_eq!(
            get_record(&imported, &successor.id)
                .unwrap()
                .unwrap()
                .supersedes_id
                .as_deref(),
            Some(predecessor.id.as_str())
        );
        assert_eq!(
            get_record(&imported, &candidate.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );

        let imported_rowid: i64 = imported
            .query_row(
                "SELECT rowid FROM knowledge WHERE id = ?1",
                [&supported.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(imported_rowid, before_rowid);

        let linked = list_evidence_for_claim(&imported, &supported.id).unwrap();
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].evidence.trust_zone, EvidenceTrustZone::Curated);
        assert_eq!(
            linked[0].evidence.content_sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );

        assert_eq!(
            search_answerable_records(&imported, "supported citrus claim", 10)
                .unwrap()
                .len(),
            1
        );
        assert!(
            search_answerable_records(&imported, "contested papaya claim", 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            search_answerable_records(&imported, "refuted guava claim", 10)
                .unwrap()
                .is_empty()
        );
        let audit_count: i64 = imported
            .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(audit_count as u64, before_counts.audit_events);
    }

    #[test]
    fn jsonl_export_refuses_source_with_foreign_key_violations() {
        let (dir, conn) = db();
        conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        conn.execute(
            "INSERT INTO knowledge_evidence(
                knowledge_id, evidence_id, relation, created_at
             ) VALUES ('missing-claim', 'missing-evidence', 'supports', 1)",
            [],
        )
        .unwrap();

        let destination = dir.path().join("must-not-export-invalid-db.jsonl");
        assert!(export_jsonl_database(&conn, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_export_refuses_inconsistent_source_epistemic_state() {
        let (dir, conn) = db();
        let candidate = add_record(
            &conn,
            "fact",
            "An unsubstantiated source claim",
            "provisional",
            "test:invalid-source-state",
            None,
        )
        .unwrap();
        conn.execute(
            "UPDATE knowledge SET support_state = 'supported' WHERE id = ?1",
            [&candidate.id],
        )
        .unwrap();

        let destination = dir.path().join("must-not-export-invalid-state.jsonl");
        assert!(export_jsonl_database(&conn, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_rejects_semantic_tampering_even_with_recomputed_digest() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let tampered_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("source.jsonl");

        let source = open_database(&source_path).unwrap();
        let candidate = add_record(
            &source,
            "fact",
            "A candidate without evidence",
            "provisional",
            "test:jsonl-candidate",
            None,
        )
        .unwrap();
        let supported = add_record(
            &source,
            "fact",
            "A supported claim with curated evidence",
            "provisional",
            "test:jsonl-supported",
            None,
        )
        .unwrap();
        let supporting = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-a".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &supported.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &source,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed original source.",
        )
        .unwrap();

        let unused = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-b".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        assert_eq!(
            get_record(&source, &supported.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        export_jsonl_database(&source, &export_path).unwrap();
        drop(source);

        let cases = [
            ("knowledge", 0usize, "support_state", "supported"),
            ("knowledge", 1usize, "support_state", "candidate"),
            ("knowledge", 1usize, "support_state", "contested"),
            ("evidence", 0usize, "source_family", "Publisher-A"),
            (
                "knowledge_evidence",
                0usize,
                "knowledge_id",
                "missing-claim-id",
            ),
        ];
        let exported_records = fs::read_to_string(&export_path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let first_evidence_id = exported_records
            .iter()
            .find(|record| {
                record.get("type").and_then(serde_json::Value::as_str) == Some("evidence")
            })
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();

        for (index, (record_type, occurrence, field, value)) in cases.iter().enumerate() {
            let tampered_path = tampered_dir.path().join(format!("tampered-{index}.jsonl"));
            let destination = tampered_dir
                .path()
                .join(format!("must-not-import-{index}.db"));
            rewrite_jsonl_entity_field(
                &export_path,
                &tampered_path,
                record_type,
                *occurrence,
                field,
                value,
            );
            assert!(
                import_jsonl_database(&tampered_path, &destination).is_err(),
                "semantic tampering case {index} must be rejected"
            );
            assert!(
                !destination.exists(),
                "rejected semantic tampering case {index} must not create a database"
            );
        }

        let duplicate_path = tampered_dir
            .path()
            .join("tampered-duplicate-evidence.jsonl");
        let duplicate_destination = tampered_dir.path().join("must-not-import-duplicate.db");
        rewrite_jsonl_entity_field(
            &export_path,
            &duplicate_path,
            "evidence",
            1,
            "id",
            &first_evidence_id,
        );
        assert!(import_jsonl_database(&duplicate_path, &duplicate_destination).is_err());
        assert!(!duplicate_destination.exists());

        assert_ne!(candidate.id, supported.id);
        assert_ne!(unused.id, supporting.id);
    }

    #[test]
    fn jsonl_import_rejects_malformed_json_before_creating_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("malformed.jsonl");
        let destination = dir.path().join("must-not-exist.db");
        fs::write(&source, b"{not valid json}\\n").unwrap();

        assert!(import_jsonl_database(&source, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_rejects_tampering_before_creating_destination() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("original.jsonl");
        let tampered_path = export_dir.path().join("tampered.jsonl");
        let destination = import_dir.path().join("must-not-exist.db");

        let source = open_database(&source_path).unwrap();
        add_record(
            &source,
            "fact",
            "A tamper-evident JSONL test record",
            "provisional",
            "test:jsonl-tamper",
            None,
        )
        .unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        let original = fs::read_to_string(&export_path).unwrap();
        let tampered = original.replace("tamper-evident", "tamper-evldent");
        assert_ne!(tampered, original);
        fs::write(&tampered_path, tampered).unwrap();

        assert!(import_jsonl_database(&tampered_path, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_refuses_existing_destination_without_modifying_it() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("source.jsonl");
        let destination = import_dir.path().join("existing.db");

        let source = open_database(&source_path).unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        fs::write(&destination, b"preserve-existing-import-target").unwrap();
        assert!(import_jsonl_database(&export_path, &destination).is_err());
        assert_eq!(
            fs::read(destination).unwrap(),
            b"preserve-existing-import-target"
        );
    }

    #[test]
    fn integrity_check_passes() {
        let (_dir, conn) = db();
        assert_eq!(integrity_check(&conn).unwrap(), "ok");
    }
}
