//! Bounded, model-independent curiosity candidate scheduling.
//!
//! This module ranks and leases proposed investigations. It never performs
//! research, invokes a model, accesses the network, or mutates durable memory.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuriosityCost {
    pub compute_units: u64,
    pub wall_time_ms: u64,
    pub model_calls: u32,
    pub evidence_items: u32,
}

impl CuriosityCost {
    fn add(self, other: Self) -> Self {
        Self {
            compute_units: self.compute_units.saturating_add(other.compute_units),
            wall_time_ms: self.wall_time_ms.saturating_add(other.wall_time_ms),
            model_calls: self.model_calls.saturating_add(other.model_calls),
            evidence_items: self.evidence_items.saturating_add(other.evidence_items),
        }
    }

    fn subtract(self, other: Self) -> Self {
        Self {
            compute_units: self.compute_units.saturating_sub(other.compute_units),
            wall_time_ms: self.wall_time_ms.saturating_sub(other.wall_time_ms),
            model_calls: self.model_calls.saturating_sub(other.model_calls),
            evidence_items: self.evidence_items.saturating_sub(other.evidence_items),
        }
    }

    fn fits_within(self, limit: Self) -> bool {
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

    fn can_ever_fit(&self, cost: CuriosityCost) -> bool {
        cost.fits_within(self.limit)
    }

    fn reserve(&mut self, cost: CuriosityCost) {
        self.used = self.used.add(cost);
    }

    fn settle(&mut self, reserved: CuriosityCost, actual: CuriosityCost) {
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
            ("expected_learning_progress", self.expected_learning_progress),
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
    pub completed_at_ms: u64,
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

#[derive(Clone, Debug)]
struct ActiveJob {
    candidate: CuriosityCandidate,
    score: f64,
    cancellation: CancellationToken,
    reserved_cost: CuriosityCost,
}

#[derive(Debug)]
pub struct CuriosityScheduler {
    policy: CuriosityPolicy,
    budget: CuriosityBudget,
    queue: Vec<CuriosityCandidate>,
    active: Option<ActiveJob>,
    cooldown_until: HashMap<String, u64>,
    dispatched_jobs: usize,
    paused: bool,
    last_result: Option<CuriosityResult>,
}

impl CuriosityScheduler {
    pub fn new(policy: CuriosityPolicy, budget: CuriosityBudget) -> Result<Self, String> {
        policy.validate()?;
        if budget.limit.wall_time_ms == 0 {
            return Err("session wall-time budget must be greater than zero".into());
        }
        Ok(Self {
            policy,
            budget,
            queue: Vec::new(),
            active: None,
            cooldown_until: HashMap::new(),
            dispatched_jobs: 0,
            paused: false,
            last_result: None,
        })
    }

    pub fn enqueue(
        &mut self,
        candidate: CuriosityCandidate,
        now_ms: u64,
    ) -> Result<EnqueueDecision, String> {
        candidate.validate(self.policy.max_depth)?;
        if candidate.created_at_ms > now_ms || candidate.deadline_ms <= now_ms {
            return Ok(EnqueueDecision::Expired);
        }
        if self.queue.iter().any(|item| {
            item.id == candidate.id || item.dedupe_key == candidate.dedupe_key
        }) || self.active.as_ref().is_some_and(|active| {
            active.candidate.id == candidate.id
                || active.candidate.dedupe_key == candidate.dedupe_key
        }) {
            return Ok(EnqueueDecision::Duplicate);
        }
        if self.cooldown_until
            .get(&candidate.dedupe_key)
            .is_some_and(|until| *until > now_ms)
        {
            return Ok(EnqueueDecision::Cooldown);
        }
        if self.queue.len() >= self.policy.max_queue {
            return Ok(EnqueueDecision::QueueFull);
        }
        if !self.budget.can_ever_fit(candidate.estimated_cost) {
            return Ok(EnqueueDecision::Unaffordable);
        }
        if self.policy.score(&candidate, &self.budget) <= self.policy.minimum_score {
            return Ok(EnqueueDecision::BelowThreshold);
        }
        self.queue.push(candidate);
        Ok(EnqueueDecision::Queued)
    }

    pub fn next_job(&mut self, now_ms: u64) -> Option<JobLease> {
        if self.paused
            || self.active.is_some()
            || self.dispatched_jobs >= self.policy.max_jobs_per_session
        {
            return None;
        }

        self.queue.retain(|candidate| candidate.deadline_ms > now_ms);
        let best_index = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                candidate.deadline_ms > now_ms
                    && self.budget.can_reserve(candidate.estimated_cost)
            })
            .max_by(|(_, left), (_, right)| {
                let left_score = self.policy.score(left, &self.budget);
                let right_score = self.policy.score(right, &self.budget);
                left_score
                    .total_cmp(&right_score)
                    .then_with(|| right.dedupe_key.cmp(&left.dedupe_key))
            })
            .map(|(index, _)| index)?;

        let candidate = self.queue.remove(best_index);
        let score = self.policy.score(&candidate, &self.budget);
        if score <= self.policy.minimum_score {
            return None;
        }
        self.budget.reserve(candidate.estimated_cost);
        self.dispatched_jobs += 1;
        let cancellation = CancellationToken::default();
        let lease = JobLease {
            id: candidate.id.clone(),
            question: candidate.question.clone(),
            score,
            deadline_ms: candidate.deadline_ms,
            estimated_cost: candidate.estimated_cost,
            cancellation: cancellation.clone(),
        };
        self.active = Some(ActiveJob {
            candidate,
            score,
            cancellation,
            reserved_cost: lease.estimated_cost,
        });
        Some(lease)
    }

    pub fn finish(
        &mut self,
        job_id: &str,
        outcome: CuriosityOutcome,
        actual_cost: CuriosityCost,
        completed_at_ms: u64,
    ) -> Result<CuriosityResult, String> {
        let active = self
            .active
            .take()
            .filter(|active| active.candidate.id == job_id)
            .ok_or_else(|| "job is not the active curiosity lease".to_string())?;

        self.budget.settle(active.reserved_cost, actual_cost);
        let result = CuriosityResult {
            job_id: active.candidate.id,
            dedupe_key: active.candidate.dedupe_key.clone(),
            outcome,
            score: active.score,
            actual_cost,
            over_budget: !self.budget.is_within_limit(),
            completed_at_ms,
        };
        self.cooldown_until.insert(
            active.candidate.dedupe_key,
            completed_at_ms.saturating_add(self.policy.cooldown_ms),
        );
        self.last_result = Some(result.clone());
        Ok(result)
    }

    pub fn cancel(&mut self, job_id: &str, now_ms: u64) -> bool {
        if let Some(index) = self.queue.iter().position(|candidate| candidate.id == job_id) {
            let candidate = self.queue.remove(index);
            self.cooldown_until.insert(
                candidate.dedupe_key,
                now_ms.saturating_add(self.policy.cooldown_ms),
            );
            return true;
        }

        if self
            .active
            .as_ref()
            .is_some_and(|active| active.candidate.id == job_id)
        {
            if let Some(active) = self.active.take() {
                active.cancellation.cancel();
                self.cooldown_until.insert(
                    active.candidate.dedupe_key,
                    now_ms.saturating_add(self.policy.cooldown_ms),
                );
            }
            return true;
        }
        false
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn has_active_job(&self) -> bool {
        self.active.is_some()
    }

    pub fn queued_count(&self) -> usize {
        self.queue.len()
    }

    pub fn remaining_budget(&self) -> CuriosityCost {
        self.budget.remaining()
    }

    pub fn last_result(&self) -> Option<&CuriosityResult> {
        self.last_result.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("curiosity/tests.rs");
}
