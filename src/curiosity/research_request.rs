//! Curiosity can request externally supplied information, but cannot fetch it.
//!
//! This module intentionally contains no browser, HTTP, search, shell, or tool
//! adapter. A request is a hand-off to the user/host, never an execution job.

use super::CuriosityCandidate;

pub const AUTONOMOUS_EXTERNAL_RESEARCH_ENABLED: bool = false;
pub const MAX_RESEARCH_REQUEST_LIFETIME_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResearchRequestStatus {
    Pending,
    Supplied,
    Declined,
    Expired,
}

impl ResearchRequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Supplied => "supplied",
            Self::Declined => "declined",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "pending" => Ok(Self::Pending),
            "supplied" => Ok(Self::Supplied),
            "declined" => Ok(Self::Declined),
            "expired" => Ok(Self::Expired),
            _ => Err(format!("invalid research request status: {value}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchRequest {
    pub id: String,
    pub candidate_id: String,
    pub question: String,
    pub rationale: String,
    pub requested_at_ms: u64,
    pub expires_at_ms: u64,
    pub updated_at_ms: u64,
    pub version: u64,
    pub status: ResearchRequestStatus,
}

impl ResearchRequest {
    pub fn from_candidate(
        id: impl Into<String>,
        candidate: &CuriosityCandidate,
        rationale: impl Into<String>,
        requested_at_ms: u64,
        lifetime_ms: u64,
    ) -> Result<Self, String> {
        let id = id.into();
        let rationale = rationale.into();
        if id.trim().is_empty() || id.len() > 128 {
            return Err("research request ID is required and must be at most 128 bytes".into());
        }
        if candidate.id.trim().is_empty() || candidate.id.len() > 128 {
            return Err(
                "source curiosity candidate ID is required and must be at most 128 bytes".into(),
            );
        }
        if rationale.trim().is_empty() || rationale.len() > 2_000 {
            return Err(
                "research request rationale is required and must be at most 2000 bytes".into(),
            );
        }
        if candidate.question.trim().is_empty() || candidate.question.len() > 2_000 {
            return Err("research question is required and must be at most 2000 bytes".into());
        }
        if lifetime_ms == 0 || lifetime_ms > MAX_RESEARCH_REQUEST_LIFETIME_MS {
            return Err("research request lifetime must be between 1 ms and 30 days".into());
        }
        let expires_at_ms = requested_at_ms
            .checked_add(lifetime_ms)
            .ok_or_else(|| "research request expiry overflows the clock".to_owned())?;

        Ok(Self {
            id,
            candidate_id: candidate.id.clone(),
            question: candidate.question.clone(),
            rationale,
            requested_at_ms,
            expires_at_ms,
            updated_at_ms: requested_at_ms,
            version: 1,
            status: ResearchRequestStatus::Pending,
        })
    }

    /// Human-readable hand-off; it asks for information and does not perform a search.
    pub fn user_prompt(&self) -> String {
        format!(
            "PRIMUS necesita información externa. ¿Puedes buscar o proporcionar lo siguiente?\n             Pregunta: {}\n             Motivo: {}",
            self.question, self.rationale
        )
    }

    pub fn mark_supplied(&mut self, now_ms: u64) -> Result<(), String> {
        self.ensure_pending(now_ms)?;
        self.status = ResearchRequestStatus::Supplied;
        self.updated_at_ms = now_ms;
        self.version = self.version.saturating_add(1);
        Ok(())
    }

    pub fn decline(&mut self, now_ms: u64) -> Result<(), String> {
        self.ensure_pending(now_ms)?;
        self.status = ResearchRequestStatus::Declined;
        self.updated_at_ms = now_ms;
        self.version = self.version.saturating_add(1);
        Ok(())
    }

    fn ensure_pending(&mut self, now_ms: u64) -> Result<(), String> {
        if self.status != ResearchRequestStatus::Pending {
            return Err("research request is no longer pending".into());
        }
        if now_ms < self.requested_at_ms {
            return Err("research request decision time precedes its creation".into());
        }
        if now_ms >= self.expires_at_ms {
            self.status = ResearchRequestStatus::Expired;
            self.updated_at_ms = now_ms;
            self.version = self.version.saturating_add(1);
            return Err("research request has expired".into());
        }
        Ok(())
    }
}
