//! Bounded, model-independent curiosity candidate scheduling.
//!
//! This module ranks and leases proposed investigations. It never performs
//! research, invokes a model, accesses the network, or mutates durable memory.

use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CandidateOrigin {
    BlockingUnknown,
    Contradiction,
    StaleClaim,
    RecurringFailure,
    ProcedureUncertainty,
    DiscriminatingExperiment,
    UserRequested,
}

impl CandidateOrigin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::BlockingUnknown => "blocking_unknown",
            Self::Contradiction => "contradiction",
            Self::StaleClaim => "stale_claim",
            Self::RecurringFailure => "recurring_failure",
            Self::ProcedureUncertainty => "procedure_uncertainty",
            Self::DiscriminatingExperiment => "discriminating_experiment",
            Self::UserRequested => "user_requested",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuriosityCost {
    pub compute_units: u64,
    pub wall_time_ms: u64,
    pub model_calls: u32,
    pub evidence_items: u32,
}

impl CuriosityCost {
    pub(super) fn add(self, other: Self) -> Self {
        Self {
            compute_units: self.compute_units.saturating_add(other.compute_units),
            wall_time_ms: self.wall_time_ms.saturating_add(other.wall_time_ms),
            model_calls: self.model_calls.saturating_add(other.model_calls),
            evidence_items: self.evidence_items.saturating_add(other.evidence_items),
        }
    }

    pub(super) fn subtract(self, other: Self) -> Self {
        Self {
            compute_units: self.compute_units.saturating_sub(other.compute_units),
            wall_time_ms: self.wall_time_ms.saturating_sub(other.wall_time_ms),
            model_calls: self.model_calls.saturating_sub(other.model_calls),
            evidence_items: self.evidence_items.saturating_sub(other.evidence_items),
        }
    }

    pub(super) fn fits_within(self, limit: Self) -> bool {
        self.compute_units <= limit.compute_units
            && self.wall_time_ms <= limit.wall_time_ms
            && self.model_calls <= limit.model_calls
            && self.evidence_items <= limit.evidence_items
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuriosityBudget {
    pub limit: CuriosityCost,
    pub used: CuriosityCost,
}

impl CuriosityBudget {
    pub fn new(limit: CuriosityCost) -> Self {
        Self {
            limit,
            used: CuriosityCost::default(),
        }
    }

    pub fn remaining(&self) -> CuriosityCost {
        self.limit.subtract(self.used)
    }

    pub fn can_reserve(&self, cost: CuriosityCost) -> bool {
        self.used.add(cost).fits_within(self.limit)
    }

    pub(super) fn can_ever_fit(&self, cost: CuriosityCost) -> bool {
        cost.fits_within(self.limit)
    }

    pub(super) fn reserve(&mut self, cost: CuriosityCost) {
        self.used = self.used.add(cost);
    }

    pub(super) fn settle(&mut self, reserved: CuriosityCost, actual: CuriosityCost) {
        self.used = self.used.subtract(reserved).add(actual);
    }

    pub fn is_within_limit(&self) -> bool {
        self.used.fits_within(self.limit)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuriosityCandidate {
    pub id: String,
    pub dedupe_key: String,
    pub question: String,
    pub origin: CandidateOrigin,
    pub relevance: f64,
    pub uncertainty: f64,
    pub expected_learning_progress: f64,
    pub success_probability: f64,
    pub risk: f64,
    pub interruption_cost: f64,
    pub user_priority: u8,
    pub depth: u8,
    pub created_at_ms: u64,
    pub deadline_ms: u64,
    pub estimated_cost: CuriosityCost,
}

impl CuriosityCandidate {
    pub fn validate(&self, max_depth: u8) -> Result<(), String> {
        if self.id.trim().is_empty()
            || self.dedupe_key.trim().is_empty()
            || self.question.trim().is_empty()
        {
            return Err("candidate ID, deduplication key, and question are required".into());
        }
        if self.id.len() > 128 || self.dedupe_key.len() > 256 || self.question.len() > 2_000 {
            return Err("candidate text exceeds its configured length limit".into());
        }
        if self.deadline_ms <= self.created_at_ms {
            return Err("candidate deadline must follow its creation time".into());
        }
        if self.depth > max_depth {
            return Err("candidate exceeds the configured investigation depth".into());
        }
        if self.user_priority > 5 {
            return Err("user priority must be between 0 and 5".into());
        }
        for (name, value) in [
            ("relevance", self.relevance),
            ("uncertainty", self.uncertainty),
            (
                "expected_learning_progress",
                self.expected_learning_progress,
            ),
            ("success_probability", self.success_probability),
            ("risk", self.risk),
            ("interruption_cost", self.interruption_cost),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(format!("{name} must be finite and normalized to [0,1]"));
            }
        }
        if self.estimated_cost.wall_time_ms == 0 {
            return Err("estimated wall time must be greater than zero".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuriosityPolicy {
    pub minimum_score: f64,
    pub cooldown_ms: u64,
    pub max_queue: usize,
    pub max_jobs_per_session: usize,
    pub max_depth: u8,
}

impl CuriosityPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if !self.minimum_score.is_finite() {
            return Err("minimum score must be finite".into());
        }
        if self.max_queue == 0 || self.max_jobs_per_session == 0 {
            return Err("queue and session job limits must be positive".into());
        }
        Ok(())
    }

    pub fn score(&self, candidate: &CuriosityCandidate, budget: &CuriosityBudget) -> f64 {
        let compute_ratio = ratio(
            candidate.estimated_cost.compute_units,
            budget.limit.compute_units,
        );
        let time_ratio = ratio(
            candidate.estimated_cost.wall_time_ms,
            budget.limit.wall_time_ms,
        );
        let expected_value = candidate.uncertainty
            * candidate.relevance
            * candidate.expected_learning_progress
            * candidate.success_probability;

        expected_value
            - 0.15 * compute_ratio
            - 0.10 * time_ratio
            - 0.35 * candidate.risk
            - 0.15 * candidate.interruption_cost
            + 0.05 * f64::from(candidate.user_priority)
    }
}

fn ratio(value: u64, maximum: u64) -> f64 {
    if maximum == 0 {
        1.0
    } else {
        value as f64 / maximum as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnqueueDecision {
    Queued,
    Duplicate,
    Cooldown,
    BelowThreshold,
    QueueFull,
    Expired,
    Unaffordable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CuriosityOutcome {
    UsefulResult,
    NoProgress,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuriosityResult {
    pub job_id: String,
    pub dedupe_key: String,
    pub outcome: CuriosityOutcome,
    pub score: f64,
    pub actual_cost: CuriosityCost,
    pub over_budget: bool,
    pub deadline_exceeded: bool,
    pub completed_at_ms: u64,
}

impl CuriosityResult {
    /// Only a useful, in-budget, on-time result may be considered for knowledge commit.
    pub fn is_eligible_for_commit(&self) -> bool {
        self.outcome == CuriosityOutcome::UsefulResult
            && !self.over_budget
            && !self.deadline_exceeded
    }
}

#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug)]
pub struct JobLease {
    pub id: String,
    pub question: String,
    pub score: f64,
    pub deadline_ms: u64,
    pub estimated_cost: CuriosityCost,
    pub cancellation: CancellationToken,
}

impl JobLease {
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}
