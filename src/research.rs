//! Bounded, read-only research over PRIMUS's local knowledge and evidence store.
//!
//! This module never performs external research, model inference, or memory writes.
//! Every returned match preserves its epistemic state and evidence provenance.

use crate::{search_records, EvidenceOrigin, EvidenceRelation, EvidenceTrustZone, KnowledgeRecord};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalResearchPolicy {
    pub max_query_terms: usize,
    pub max_records: usize,
    pub max_evidence_per_record: usize,
    pub max_record_chars: usize,
    pub max_excerpt_chars: usize,
}

impl Default for LocalResearchPolicy {
    fn default() -> Self {
        Self {
            max_query_terms: 8,
            max_records: 10,
            max_evidence_per_record: 3,
            max_record_chars: 800,
            max_excerpt_chars: 400,
        }
    }
}

impl LocalResearchPolicy {
    pub fn validate(&self) -> Result<()> {
        if !(1..=12).contains(&self.max_query_terms) {
            return Err(anyhow!(
                "local research query terms must be between 1 and 12"
            ));
        }
        if !(1..=20).contains(&self.max_records) {
            return Err(anyhow!("local research records must be between 1 and 20"));
        }
        if !(1..=5).contains(&self.max_evidence_per_record) {
            return Err(anyhow!(
                "local research evidence limit must be between 1 and 5"
            ));
        }
        if !(1..=4_000).contains(&self.max_record_chars) {
            return Err(anyhow!(
                "local research record text limit must be between 1 and 4000"
            ));
        }
        if !(1..=1_000).contains(&self.max_excerpt_chars) {
            return Err(anyhow!(
                "local research excerpt limit must be between 1 and 1000"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalEvidenceMatch {
    pub id: String,
    pub origin_type: String,
    pub source_family: String,
    pub relation: String,
    pub trust_zone: String,
    pub title: Option<String>,
    pub locator: Option<String>,
    pub excerpt: Option<String>,
    pub observed_at: Option<i64>,
    pub captured_at: i64,
    pub ingested_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalKnowledgeMatch {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub support_state: String,
    pub lifecycle_state: String,
    pub source: String,
    pub created_at: i64,
    pub matched_terms: Vec<String>,
    pub evidence: Vec<LocalEvidenceMatch>,
    pub evidence_truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalResearchReport {
    pub question: String,
    pub focus: String,
    pub query_terms: Vec<String>,
    pub records_examined: usize,
    pub records: Vec<LocalKnowledgeMatch>,
    pub records_truncated: bool,
    pub truncated: bool,
    pub queries_executed: usize,
    pub cancelled: bool,
}

/// Searches only active, non-refuted local knowledge and returns linked provenance.
///
/// Search is performed once per bounded term to avoid requiring every word in a
/// natural-language question to occur in the same record. Results are ranked by
/// term overlap, then recency and stable ID. This is retrieval, not fact verification.
pub fn run_local_research(
    conn: &Connection,
    question: &str,
    policy: &LocalResearchPolicy,
) -> Result<LocalResearchReport> {
    run_local_research_cancellable(conn, question, policy, || Ok(false))
}

/// Variant used by a leased worker to observe persisted cancellation at bounded
/// checkpoints between FTS queries and evidence batches.
pub fn run_local_research_cancellable<F>(
    conn: &Connection,
    question: &str,
    policy: &LocalResearchPolicy,
    mut is_cancelled: F,
) -> Result<LocalResearchReport>
where
    F: FnMut() -> Result<bool>,
{
    policy.validate()?;
    let question = question.trim();
    if question.is_empty() || question.chars().count() > 2_000 {
        return Err(anyhow!(
            "local research question must contain 1 to 2000 characters"
        ));
    }

    let focus = truncate_chars(&extract_focus(question), 600);
    let query_terms = extract_terms(&focus, policy.max_query_terms);
    let mut matches = BTreeMap::<String, (KnowledgeRecord, BTreeSet<String>)>::new();
    let mut queries_executed = 0;
    let mut cancelled = false;

    for term in &query_terms {
        if is_cancelled()? {
            cancelled = true;
            break;
        }
        let found = search_records(conn, term, policy.max_records + 1)?;
        queries_executed += 1;
        for record in found {
            matches
                .entry(record.id.clone())
                .and_modify(|(_, terms)| {
                    terms.insert(term.clone());
                })
                .or_insert_with(|| {
                    let mut terms = BTreeSet::new();
                    terms.insert(term.clone());
                    (record, terms)
                });
        }
    }

    let records_examined = matches.len();
    let records_truncated = records_examined > policy.max_records;
    let mut ranked = matches.into_values().collect::<Vec<_>>();
    ranked.sort_by(|(left_record, left_terms), (right_record, right_terms)| {
        right_terms
            .len()
            .cmp(&left_terms.len())
            .then_with(|| right_record.created_at.cmp(&left_record.created_at))
            .then_with(|| left_record.id.cmp(&right_record.id))
    });

    let mut truncated = records_truncated;
    let mut records = Vec::new();
    for (record, terms) in ranked.into_iter().take(policy.max_records) {
        if is_cancelled()? {
            cancelled = true;
            break;
        }
        let (linked_evidence, evidence_truncated) =
            list_evidence_bounded(conn, &record.id, policy.max_evidence_per_record)?;
        truncated |= evidence_truncated;
        records.push(LocalKnowledgeMatch {
            id: record.id,
            kind: record.kind,
            text: truncate_chars(&record.text, policy.max_record_chars),
            support_state: record.support_state.as_str().to_owned(),
            lifecycle_state: record.lifecycle_state.as_str().to_owned(),
            source: record.source,
            created_at: record.created_at,
            matched_terms: terms.into_iter().collect(),
            evidence: linked_evidence
                .into_iter()
                .map(|linked| LocalEvidenceMatch {
                    id: linked.evidence.id,
                    origin_type: linked.evidence.origin_type.as_str().to_owned(),
                    source_family: linked.evidence.source_family,
                    relation: linked.relation.as_str().to_owned(),
                    trust_zone: linked.evidence.trust_zone.as_str().to_owned(),
                    title: linked.evidence.title,
                    locator: linked.evidence.locator,
                    excerpt: linked
                        .evidence
                        .excerpt
                        .map(|value| truncate_chars(&value, policy.max_excerpt_chars)),
                    observed_at: linked.evidence.observed_at,
                    captured_at: linked.evidence.captured_at,
                    ingested_at: linked.evidence.ingested_at,
                })
                .collect(),
            evidence_truncated,
        });
    }

    Ok(LocalResearchReport {
        question: question.to_owned(),
        focus,
        query_terms,
        records_examined,
        records,
        records_truncated,
        truncated,
        queries_executed,
        cancelled,
    })
}

#[derive(Clone)]
struct BoundedLinkedEvidence {
    evidence: crate::EvidenceRecord,
    relation: EvidenceRelation,
}

fn list_evidence_bounded(
    conn: &Connection,
    knowledge_id: &str,
    limit: usize,
) -> Result<(Vec<BoundedLinkedEvidence>, bool)> {
    let mut statement = conn.prepare(
        "SELECT e.id, e.origin_type, e.source_family, e.locator, e.title,
                e.content_sha256, e.excerpt, e.observed_at, e.captured_at,
                e.ingested_at, e.trust_zone, e.review_note, ke.relation
         FROM knowledge_evidence ke
         JOIN evidence e ON e.id = ke.evidence_id
         WHERE ke.knowledge_id = ?1
         ORDER BY e.ingested_at ASC, e.id ASC
         LIMIT ?2",
    )?;
    let rows = statement.query_map(params![knowledge_id, i64::try_from(limit + 1)?], |row| {
        Ok(BoundedLinkedEvidence {
            evidence: crate::EvidenceRecord {
                id: row.get(0)?,
                origin_type: row.get::<_, EvidenceOrigin>(1)?,
                source_family: row.get(2)?,
                locator: row.get(3)?,
                title: row.get(4)?,
                content_sha256: row.get(5)?,
                excerpt: row.get(6)?,
                observed_at: row.get(7)?,
                captured_at: row.get(8)?,
                ingested_at: row.get(9)?,
                trust_zone: row.get::<_, EvidenceTrustZone>(10)?,
                review_note: row.get(11)?,
            },
            relation: row.get::<_, EvidenceRelation>(12)?,
        })
    })?;
    let mut values = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let truncated = values.len() > limit;
    values.truncate(limit);
    Ok((values, truncated))
}

fn extract_focus(question: &str) -> String {
    for (open, close) in [("«", "»"), ("“", "”"), ("\"", "\"")] {
        if let Some(start) = question.find(open) {
            let after_open = start + open.len();
            if let Some(end) = question[after_open..].find(close) {
                let focus = question[after_open..after_open + end].trim();
                if !focus.is_empty() {
                    return focus.to_owned();
                }
            }
        }
    }
    question.to_owned()
}

fn extract_terms(focus: &str, maximum: usize) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "about", "after", "also", "and", "are", "como", "con", "cuando", "cual", "cuales", "de",
        "del", "desde", "donde", "dos", "el", "ella", "ello", "en", "entre", "era", "es", "esa",
        "ese", "esta", "este", "esto", "for", "from", "has", "have", "how", "in", "into", "is",
        "la", "las", "le", "les", "los", "mas", "más", "me", "mi", "mis", "necesita", "no", "of",
        "on", "or", "para", "pero", "por", "que", "qué", "quien", "quién", "se", "sin", "sobre",
        "su", "sus", "the", "this", "to", "un", "una", "uno", "what", "when", "which", "who",
        "why", "with", "y",
    ];
    let mut seen = BTreeSet::new();
    let mut terms = Vec::new();
    for token in focus.split(|character: char| !character.is_alphanumeric()) {
        let term = token.to_lowercase();
        if term.chars().count() < 3
            || STOP_WORDS.contains(&term.as_str())
            || !seen.insert(term.clone())
        {
            continue;
        }
        terms.push(term);
        if terms.len() == maximum {
            break;
        }
    }
    terms
}

fn truncate_chars(value: &str, maximum: usize) -> String {
    let mut output = value.chars().take(maximum).collect::<String>();
    if value.chars().count() > maximum {
        output.push('…');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("research/tests.rs");
}
