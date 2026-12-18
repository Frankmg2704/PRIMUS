//! Deterministic, model-independent reflection proposals.
//!
//! This module only reads memory and emits review proposals. It never mutates
//! knowledge, changes epistemic status, invokes a model, or performs research.

use crate::{
    list_evidence_for_claim, list_records_for_review, ClaimSupport, EvidenceRelation,
    EvidenceTrustZone, KnowledgeRecord, LinkedEvidence,
};
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectionPolicy {
    pub max_records: usize,
    pub max_proposals: usize,
    pub minimum_duplicate_chars: usize,
    pub evidence_age_review_after_secs: Option<i64>,
    pub include_evidence_gaps: bool,
    pub include_procedure_validation: bool,
    pub include_exact_duplicates: bool,
    pub include_aged_evidence: bool,
}

impl Default for ReflectionPolicy {
    fn default() -> Self {
        Self {
            max_records: 200,
            max_proposals: 100,
            minimum_duplicate_chars: 24,
            evidence_age_review_after_secs: Some(180 * 24 * 60 * 60),
            include_evidence_gaps: true,
            include_procedure_validation: true,
            include_exact_duplicates: true,
            include_aged_evidence: true,
        }
    }
}

impl ReflectionPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=500).contains(&self.max_records) {
            return Err("reflection max_records must be between 1 and 500".into());
        }
        if !(1..=1_000).contains(&self.max_proposals) {
            return Err("reflection max_proposals must be between 1 and 1000".into());
        }
        if !(8..=512).contains(&self.minimum_duplicate_chars) {
            return Err("minimum_duplicate_chars must be between 8 and 512".into());
        }
        if self
            .evidence_age_review_after_secs
            .is_some_and(|age| age <= 0)
        {
            return Err("evidence age review threshold must be positive".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReflectionProposalKind {
    EvidenceGap,
    ContestedClaim,
    ProcedureValidation,
    AgedEvidenceReview,
    ExactDuplicate,
}

impl ReflectionProposalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EvidenceGap => "evidence_gap",
            Self::ContestedClaim => "contested_claim",
            Self::ProcedureValidation => "procedure_validation",
            Self::AgedEvidenceReview => "aged_evidence_review",
            Self::ExactDuplicate => "exact_duplicate",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReflectionProposal {
    /// Stable within the same memory snapshot; suitable as a future idempotency key.
    pub key: String,
    pub kind: ReflectionProposalKind,
    pub subject_ids: Vec<String>,
    pub evidence_ids: Vec<String>,
    pub priority: u8,
    pub confidence: f64,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReflectionReport {
    pub records_inspected: usize,
    pub proposals: Vec<ReflectionProposal>,
    pub truncated: bool,
}

/// Inspects a bounded memory snapshot and returns proposals without writing.
pub fn propose_reflections(
    conn: &Connection,
    policy: &ReflectionPolicy,
    now_unix_seconds: i64,
) -> Result<ReflectionReport> {
    policy.validate().map_err(anyhow::Error::msg)?;
    if now_unix_seconds < 0 {
        return Err(anyhow::anyhow!("reflection time cannot be negative"));
    }

    let mut records = list_records_for_review(conn, policy.max_records + 1)?;
    let mut truncated = records.len() > policy.max_records;
    records.truncate(policy.max_records);

    let mut evidence_by_record: HashMap<String, Vec<LinkedEvidence>> = HashMap::new();
    for record in &records {
        evidence_by_record.insert(
            record.id.clone(),
            list_evidence_for_claim(conn, &record.id)?,
        );
    }

    let mut proposals = Vec::new();
    let mut keys = HashSet::new();
    for record in &records {
        let evidence = evidence_by_record
            .get(&record.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        collect_record_proposals(
            record,
            evidence,
            policy,
            now_unix_seconds,
            &mut proposals,
            &mut keys,
        );
    }

    if policy.include_exact_duplicates {
        collect_duplicate_proposals(&records, policy, &mut proposals, &mut keys);
    }

    proposals.sort_by(|left, right| {
        right
            .priority
            .cmp(&left.priority)
            .then_with(|| left.kind.as_str().cmp(right.kind.as_str()))
            .then_with(|| left.key.cmp(&right.key))
    });
    if proposals.len() > policy.max_proposals {
        proposals.truncate(policy.max_proposals);
        truncated = true;
    }

    Ok(ReflectionReport {
        records_inspected: records.len(),
        proposals,
        truncated,
    })
}

fn collect_record_proposals(
    record: &KnowledgeRecord,
    evidence: &[LinkedEvidence],
    policy: &ReflectionPolicy,
    now: i64,
    proposals: &mut Vec<ReflectionProposal>,
    keys: &mut HashSet<String>,
) {
    let contradictory_ids = evidence
        .iter()
        .filter(|linked| linked.relation == EvidenceRelation::Contradicts)
        .map(|linked| linked.evidence.id.clone())
        .collect::<Vec<_>>();

    if record.support_state == ClaimSupport::Contested || !contradictory_ids.is_empty() {
        push_proposal(
            proposals,
            keys,
            proposal(
                ReflectionProposalKind::ContestedClaim,
                vec![record.id.clone()],
                contradictory_ids,
                5,
                0.99,
                "Claim has contested support or explicitly contradictory evidence; review both sides before reuse.",
            ),
        );
    }

    if policy.include_evidence_gaps
        && record.kind != "episode"
        && record.support_state == ClaimSupport::Candidate
        && !evidence.iter().any(|linked| {
            linked.relation == EvidenceRelation::Supports
                && linked.evidence.trust_zone == EvidenceTrustZone::Curated
        })
    {
        push_proposal(
            proposals,
            keys,
            proposal(
                ReflectionProposalKind::EvidenceGap,
                vec![record.id.clone()],
                Vec::new(),
                4,
                0.90,
                "Active candidate has no linked evidence; collect provenance or keep it out of answer-safe retrieval.",
            ),
        );
    }

    if policy.include_procedure_validation
        && record.kind == "procedure"
        && record.support_state == ClaimSupport::Candidate
    {
        push_proposal(
            proposals,
            keys,
            proposal(
                ReflectionProposalKind::ProcedureValidation,
                vec![record.id.clone()],
                evidence.iter().map(|item| item.evidence.id.clone()).collect(),
                4,
                0.85,
                "Candidate procedure needs precondition, scope, failure-mode, and held-out validation review.",
            ),
        );
    }

    if policy.include_aged_evidence {
        if let Some(threshold) = policy.evidence_age_review_after_secs {
            if matches!(
                record.support_state,
                ClaimSupport::Supported | ClaimSupport::Corroborated
            ) {
                let aged = evidence
                    .iter()
                    .filter(|linked| linked.evidence.trust_zone == EvidenceTrustZone::Curated)
                    .filter(|linked| {
                        let observed = linked
                            .evidence
                            .observed_at
                            .unwrap_or(linked.evidence.captured_at);
                        now.saturating_sub(observed) >= threshold
                    })
                    .map(|linked| linked.evidence.id.clone())
                    .collect::<Vec<_>>();
                if !aged.is_empty() {
                    push_proposal(
                        proposals,
                        keys,
                        proposal(
                            ReflectionProposalKind::AgedEvidenceReview,
                            vec![record.id.clone()],
                            aged,
                            2,
                            0.65,
                            "Curated supporting evidence is old relative to the configured review window; verify whether the claim still applies.",
                        ),
                    );
                }
            }
        }
    }
}

fn collect_duplicate_proposals(
    records: &[KnowledgeRecord],
    policy: &ReflectionPolicy,
    proposals: &mut Vec<ReflectionProposal>,
    keys: &mut HashSet<String>,
) {
    let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for record in records {
        let normalized = normalize_text(&record.text);
        if normalized.chars().count() < policy.minimum_duplicate_chars {
            continue;
        }
        groups
            .entry((record.kind.clone(), normalized))
            .or_default()
            .push(record.id.clone());
    }

    for ((kind, _), mut ids) in groups {
        if ids.len() < 2 {
            continue;
        }
        ids.sort();
        push_proposal(
            proposals,
            keys,
            proposal(
                ReflectionProposalKind::ExactDuplicate,
                ids,
                Vec::new(),
                3,
                0.95,
                &format!("Multiple active {kind} records have identical normalized text; review provenance before merging."),
            ),
        );
        if proposals.len() > policy.max_proposals {
            return;
        }
    }
}

fn normalize_text(text: &str) -> String {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn proposal(
    kind: ReflectionProposalKind,
    mut subject_ids: Vec<String>,
    mut evidence_ids: Vec<String>,
    priority: u8,
    confidence: f64,
    rationale: &str,
) -> ReflectionProposal {
    subject_ids.sort();
    subject_ids.dedup();
    evidence_ids.sort();
    evidence_ids.dedup();
    let key = format!("{}:{}", kind.as_str(), subject_ids.join(":"));
    ReflectionProposal {
        key,
        kind,
        subject_ids,
        evidence_ids,
        priority,
        confidence,
        rationale: rationale.to_owned(),
    }
}

fn push_proposal(
    proposals: &mut Vec<ReflectionProposal>,
    keys: &mut HashSet<String>,
    proposal: ReflectionProposal,
) {
    if keys.insert(proposal.key.clone()) {
        proposals.push(proposal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        add_evidence, add_record, get_record, link_evidence, open_database, review_evidence,
        EvidenceInput, EvidenceOrigin, EvidenceRelation, EvidenceTrustZone,
    };
    use tempfile::tempdir;

    include!("reflection/tests.rs");
}
