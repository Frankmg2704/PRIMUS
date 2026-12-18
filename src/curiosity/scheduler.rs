use super::types::*;
use std::collections::HashMap;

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
        if self
            .queue
            .iter()
            .any(|item| item.id == candidate.id || item.dedupe_key == candidate.dedupe_key)
            || self.active.as_ref().is_some_and(|active| {
                active.candidate.id == candidate.id
                    || active.candidate.dedupe_key == candidate.dedupe_key
            })
        {
            return Ok(EnqueueDecision::Duplicate);
        }
        if self
            .cooldown_until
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

        self.queue
            .retain(|candidate| candidate.deadline_ms > now_ms);
        let best_index = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                candidate.deadline_ms > now_ms && self.budget.can_reserve(candidate.estimated_cost)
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
        if !self
            .active
            .as_ref()
            .is_some_and(|active| active.candidate.id == job_id)
        {
            return Err("job is not the active curiosity lease".into());
        }
        let active = self.active.take().expect("active lease was checked above");

        self.budget.settle(active.reserved_cost, actual_cost);
        let result = CuriosityResult {
            job_id: active.candidate.id,
            dedupe_key: active.candidate.dedupe_key.clone(),
            outcome,
            score: active.score,
            actual_cost,
            over_budget: !self.budget.is_within_limit(),
            deadline_exceeded: completed_at_ms > active.candidate.deadline_ms,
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
        if let Some(index) = self
            .queue
            .iter()
            .position(|candidate| candidate.id == job_id)
        {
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
