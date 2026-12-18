use anyhow::{anyhow, Context, Result};
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 3;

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

const JSONL_FORMAT_VERSION: u32 = 2;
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
    #[serde(default)]
    curiosity_sessions: u64,
    #[serde(default)]
    curiosity_jobs: u64,
    #[serde(default)]
    curiosity_cooldowns: u64,
    #[serde(default)]
    curiosity_job_events: u64,
    #[serde(default)]
    curiosity_session_events: u64,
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
struct JsonlCuriositySession {
    id: String,
    status: String,
    created_at_ms: i64,
    updated_at_ms: i64,
    max_compute_units: i64,
    max_wall_time_ms: i64,
    max_model_calls: i64,
    max_evidence_items: i64,
    used_compute_units: i64,
    used_wall_time_ms: i64,
    used_model_calls: i64,
    used_evidence_items: i64,
    max_queue: i64,
    max_jobs: i64,
    dispatched_jobs: i64,
    max_depth: i64,
    version: i64,
    policy_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlCuriosityJob {
    id: String,
    session_id: String,
    parent_job_id: Option<String>,
    idempotency_key: String,
    dedupe_key: String,
    question: String,
    origin: String,
    candidate_json: String,
    score: f64,
    state: String,
    estimated_compute_units: i64,
    estimated_wall_time_ms: i64,
    estimated_model_calls: i64,
    estimated_evidence_items: i64,
    actual_compute_units: Option<i64>,
    actual_wall_time_ms: Option<i64>,
    actual_model_calls: Option<i64>,
    actual_evidence_items: Option<i64>,
    created_at_ms: i64,
    updated_at_ms: i64,
    deadline_ms: i64,
    lease_token: Option<String>,
    lease_expires_at_ms: Option<i64>,
    cancel_requested: i64,
    result_json: Option<String>,
    error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlCuriosityCooldown {
    session_id: String,
    dedupe_key: String,
    expires_at_ms: i64,
    reason: String,
    last_job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlCuriosityJobEvent {
    event_id: String,
    job_id: String,
    event_type: String,
    actor: String,
    occurred_at_ms: i64,
    details_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlCuriositySessionEvent {
    event_id: String,
    session_id: String,
    event_type: String,
    actor: String,
    occurred_at_ms: i64,
    details_json: String,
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
    CuriositySession(JsonlCuriositySession),
    CuriosityJob(JsonlCuriosityJob),
    CuriosityCooldown(JsonlCuriosityCooldown),
    CuriosityJobEvent(JsonlCuriosityJobEvent),
    CuriositySessionEvent(JsonlCuriositySessionEvent),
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
    curiosity_sessions: Vec<JsonlCuriositySession>,
    curiosity_jobs: Vec<JsonlCuriosityJob>,
    curiosity_cooldowns: Vec<JsonlCuriosityCooldown>,
    curiosity_job_events: Vec<JsonlCuriosityJobEvent>,
    curiosity_session_events: Vec<JsonlCuriositySessionEvent>,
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

