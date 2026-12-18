use super::super::super::persistence_types::PersistedCuriosityJob;
use super::super::shared::load_job;
use anyhow::Result;
use rusqlite::Connection;

pub fn get_curiosity_job(conn: &Connection, job_id: &str) -> Result<Option<PersistedCuriosityJob>> {
    load_job(conn, job_id)
}

/// Lists a bounded newest-first window for reflection/question-generation inputs.
pub fn list_recent_curiosity_jobs(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<PersistedCuriosityJob>> {
    if !(1..=1_000).contains(&limit) {
        return Err(anyhow::anyhow!(
            "recent curiosity job limit must be between 1 and 1000"
        ));
    }
    let ids: Vec<String> = {
        let mut statement = conn.prepare(
            "SELECT id FROM curiosity_jobs WHERE session_id = ?1
             ORDER BY updated_at_ms DESC, created_at_ms DESC, id DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(
            rusqlite::params![session_id, i64::try_from(limit)?],
            |row| row.get(0),
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    ids.iter()
        .filter_map(|id| load_job(conn, id).transpose())
        .collect()
}

pub fn list_curiosity_jobs(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<PersistedCuriosityJob>> {
    let ids: Vec<String> = {
        let mut statement = conn.prepare(
            "SELECT id FROM curiosity_jobs WHERE session_id = ?1 ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = statement.query_map([session_id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    ids.iter()
        .filter_map(|id| load_job(conn, id).transpose())
        .collect()
}
