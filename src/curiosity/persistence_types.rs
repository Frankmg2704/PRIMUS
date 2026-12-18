use super::{CuriosityBudget, CuriosityCandidate, CuriosityCost, CuriosityPolicy};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistedSessionState {
    Active,
    Paused,
    Completed,
    Cancelled,
}

impl PersistedSessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "active" => Ok(Self::Active),
            "paused" => Ok(Self::Paused),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(format!("invalid curiosity session state: {value}")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistedJobState {
    Queued,
    Running,
    Completed,
    Cancelled,
    Failed,
    Expired,
    Rejected,
    Interrupted,
}

impl PersistedJobState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Expired => "expired",
            Self::Rejected => "rejected",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            "failed" => Ok(Self::Failed),
            "expired" => Ok(Self::Expired),
            "rejected" => Ok(Self::Rejected),
            "interrupted" => Ok(Self::Interrupted),
            _ => Err(format!("invalid curiosity job state: {value}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CuriositySessionConfig {
    pub id: String,
    pub created_at_ms: u64,
    pub budget: CuriosityBudget,
    pub policy: CuriosityPolicy,
    pub policy_version: u32,
    pub max_queue: usize,
    pub max_jobs: usize,
    pub max_depth: u8,
}

impl CuriositySessionConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.id.len() > 128 {
            return Err("curiosity session ID is required and must be at most 128 bytes".into());
        }
        if self.policy_version != 1 {
            return Err("unsupported curiosity scoring policy version".into());
        }
        if self.budget.used != CuriosityCost::default() {
            return Err("new curiosity sessions must start with an unused budget".into());
        }
        if self.max_queue == 0 || self.max_jobs == 0 {
            return Err("curiosity session queue and job limits must be positive".into());
        }
        if self.budget.limit.wall_time_ms == 0 {
            return Err("curiosity session wall-time budget must be positive".into());
        }
        if self.max_queue != self.policy.max_queue
            || self.max_jobs != self.policy.max_jobs_per_session
            || self.max_depth != self.policy.max_depth
        {
            return Err("session limits must match the persisted scoring policy".into());
        }
        self.policy.validate()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PersistedCuriositySession {
    pub id: String,
    pub state: PersistedSessionState,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub budget: CuriosityBudget,
    pub policy: CuriosityPolicy,
    pub policy_version: u32,
    pub max_queue: usize,
    pub max_jobs: usize,
    pub dispatched_jobs: usize,
    pub max_depth: u8,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PersistedCuriosityJob {
    pub id: String,
    pub session_id: String,
    pub parent_job_id: Option<String>,
    pub idempotency_key: String,
    pub candidate: CuriosityCandidate,
    pub score: f64,
    pub state: PersistedJobState,
    pub estimated_cost: CuriosityCost,
    pub actual_cost: Option<CuriosityCost>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub deadline_ms: u64,
    pub lease_token: Option<String>,
    pub lease_expires_at_ms: Option<u64>,
    pub cancel_requested: bool,
    pub result_json: Option<String>,
    pub error_code: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistentEnqueueStatus {
    Created,
    ExistingIdempotencyKey,
    Duplicate,
    Cooldown,
    BelowThreshold,
    QueueFull,
    Expired,
    Unaffordable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PersistentEnqueueResult {
    pub status: PersistentEnqueueStatus,
    pub job: Option<PersistedCuriosityJob>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersistentCompletion {
    pub state: PersistedJobState,
    pub over_budget: bool,
    pub deadline_exceeded: bool,
    pub eligible_for_commit: bool,
}
