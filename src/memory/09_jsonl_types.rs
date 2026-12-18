const JSONL_FORMAT_VERSION: u32 = 3;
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
    #[serde(default)]
    curiosity_research_requests: u64,
    #[serde(default)]
    curiosity_research_request_events: u64,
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
    policy_version: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
struct JsonlResearchRequest {
    id: String,
    candidate_id: String,
    question: String,
    rationale: String,
    requested_at_ms: i64,
    expires_at_ms: i64,
    updated_at_ms: i64,
    version: i64,
    status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonlResearchRequestEvent {
    event_id: String,
    request_id: String,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    ResearchRequest(JsonlResearchRequest),
    ResearchRequestEvent(JsonlResearchRequestEvent),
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
    research_requests: Vec<JsonlResearchRequest>,
    research_request_events: Vec<JsonlResearchRequestEvent>,
}

