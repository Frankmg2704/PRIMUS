use anyhow::{anyhow, Result};
use clap::Subcommand;
use primus::curiosity::{
    decline_research_request, get_research_request, list_research_request_events,
    list_research_requests, submit_research_request_response, ResearchRequestStatus,
};
use rusqlite::Connection;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Subcommand)]
pub enum ResearchRequestsCommand {
    /// List requests and their current state.
    List {
        /// Optional state filter: pending, supplied, declined, expired.
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Show a request and its immutable decision history.
    Show { id: String },
    /// Store the user's response as bounded, untrusted text.
    Supply { id: String, response: String },
    /// Decline a pending request.
    Decline { id: String },
}

fn now_ms() -> Result<u64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| anyhow!("system clock is before UNIX epoch: {error}"))?;
    u64::try_from(elapsed.as_millis())
        .map_err(|_| anyhow!("current timestamp does not fit the request time field"))
}

pub fn run(conn: &Connection, command: ResearchRequestsCommand) -> Result<()> {
    let now = now_ms()?;
    match command {
        ResearchRequestsCommand::List { status, limit } => {
            let status = status
                .as_deref()
                .map(ResearchRequestStatus::parse)
                .transpose()
                .map_err(|error| anyhow!(error))?;
            let requests = list_research_requests(conn, status, now, limit)?;
            if requests.is_empty() {
                println!("No research requests found.");
            }
            for request in requests {
                println!(
                    "{} [{} | version={}] candidate={}",
                    request.id,
                    request.status.as_str(),
                    request.version,
                    request.candidate_id
                );
                println!("  question: {}", request.question);
                println!("  expires_at_ms: {}", request.expires_at_ms);
            }
        }
        ResearchRequestsCommand::Show { id } => {
            let Some(request) = get_research_request(conn, &id, now)? else {
                println!("Unknown research request: {id}");
                return Ok(());
            };
            println!(
                "{} [{} | version={}]",
                request.id,
                request.status.as_str(),
                request.version
            );
            println!("candidate_id: {}", request.candidate_id);
            println!("question: {}", request.question);
            println!("rationale: {}", request.rationale);
            println!("requested_at_ms: {}", request.requested_at_ms);
            println!("expires_at_ms: {}", request.expires_at_ms);
            println!("updated_at_ms: {}", request.updated_at_ms);

            for event in list_research_request_events(conn, &request.id)? {
                println!(
                    "event {} [{} by {} at {}]",
                    event.event_id, event.event_type, event.actor, event.occurred_at_ms
                );
                let details: serde_json::Value = serde_json::from_str(&event.details_json)?;
                if let Some(response) = details
                    .get("response_text")
                    .and_then(serde_json::Value::as_str)
                {
                    println!("  USER-SUPPLIED RESPONSE — UNTRUSTED, NOT APPROVED EVIDENCE:");
                    println!("  {response}");
                }
            }
        }
        ResearchRequestsCommand::Supply { id, response } => {
            if submit_research_request_response(conn, &id, &response, now)? {
                println!(
                    "Response stored in the append-only request history as UNTRUSTED user content."
                );
                println!("It was not parsed, promoted to evidence, or added to answerable memory.");
            } else {
                let state = get_research_request(conn, &id, now)?
                    .map(|request| request.status.as_str().to_owned())
                    .unwrap_or_else(|| "unknown".to_owned());
                println!(
                    "Response not accepted; request is not pending or has expired (state={state})."
                );
            }
        }
        ResearchRequestsCommand::Decline { id } => {
            if decline_research_request(conn, &id, now)? {
                println!("Request declined. The decision was retained in its append-only history.");
            } else {
                let state = get_research_request(conn, &id, now)?
                    .map(|request| request.status.as_str().to_owned())
                    .unwrap_or_else(|| "unknown".to_owned());
                println!("Request was not changed (state={state}).");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::Cli;
    use clap::Parser;

    fn test_now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }

    #[test]
    fn research_request_cli_parses_all_user_handoff_commands() {
        let cases: [&[&str]; 4] = [
            &["primus", "research-requests", "list", "--status", "pending"],
            &["primus", "research-requests", "show", "request-123"],
            &[
                "primus",
                "research-requests",
                "supply",
                "request-123",
                "The supplied answer remains untrusted.",
            ],
            &["primus", "research-requests", "decline", "request-123"],
        ];

        for arguments in cases {
            Cli::try_parse_from(arguments.iter().copied()).unwrap();
        }
    }

    #[test]
    fn cli_supply_persists_an_untrusted_response_and_show_lists_it() {
        use super::{run, ResearchRequestsCommand};
        use primus::curiosity::{
            create_research_request, get_research_request, list_research_request_events,
            ResearchRequest, ResearchRequestStatus,
        };

        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("research-request-cli.db");
        let conn = primus::open_database(&database).unwrap();
        let now = test_now_ms();
        let request = ResearchRequest {
            id: "cli-request-1".to_owned(),
            candidate_id: "cli-candidate-1".to_owned(),
            question: "What version did the user observe?".to_owned(),
            rationale: "The value is required to complete a local diagnostic.".to_owned(),
            requested_at_ms: now.saturating_sub(1),
            expires_at_ms: now + 60_000,
            updated_at_ms: now.saturating_sub(1),
            version: 1,
            status: ResearchRequestStatus::Pending,
        };
        create_research_request(&conn, &request).unwrap();

        run(
            &conn,
            ResearchRequestsCommand::Supply {
                id: request.id.clone(),
                response: "The observed version was 4.2.1.".to_owned(),
            },
        )
        .unwrap();
        run(
            &conn,
            ResearchRequestsCommand::Show {
                id: request.id.clone(),
            },
        )
        .unwrap();
        run(
            &conn,
            ResearchRequestsCommand::List {
                status: Some("supplied".to_owned()),
                limit: 10,
            },
        )
        .unwrap();

        let restored = get_research_request(&conn, &request.id, test_now_ms())
            .unwrap()
            .unwrap();
        assert_eq!(restored.status, ResearchRequestStatus::Supplied);
        let events = list_research_request_events(&conn, &request.id).unwrap();
        let details: serde_json::Value = serde_json::from_str(&events[1].details_json).unwrap();
        assert_eq!(details["response_text"], "The observed version was 4.2.1.");
        assert_eq!(details["trust_state"], "untrusted");

        let knowledge_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))
            .unwrap();
        assert_eq!(knowledge_count, 0);
    }
}
