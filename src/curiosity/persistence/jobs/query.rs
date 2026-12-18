use super::super::shared::load_job;
use super::super::super::persistence_types::PersistedCuriosityJob;
use anyhow::Result;
use rusqlite::Connection;

pub fn get_curiosity_job(
    conn: &Connection,
    job_id: &str,
) -> Result<Option<PersistedCuriosityJob>> {
    load_job(conn, job_id)
}

pub fn list_curiosity_jobs(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<PersistedCuriosityJob>> {
    let ids: Vec<String> = {
        let mut statement = conn.prepare(
            "SELECT id FROM curiosity_jobs WHERE session_id = ?1 ORDER BY created_at_ms ASC, id ASC",
        )?;
        statement
            .query_map([session_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    ids.iter()
        .filter_map(|id| load_job(conn, id).transpose())
        .collect()
}
