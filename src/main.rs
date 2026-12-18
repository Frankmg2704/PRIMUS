use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use primus::research::{run_local_research, LocalResearchPolicy};
use primus::{
    add_evidence, add_record, backup_database, export_jsonl_database, get_record,
    import_jsonl_database, integrity_check, link_evidence, list_evidence_for_claim, open_database,
    rebuild_fts_index, restore_database, review_evidence, schema_version,
    search_answerable_records, search_records, set_claim_refuted, verify_fts_index, ClaimSupport,
    EvidenceInput, EvidenceOrigin, EvidenceRelation, EvidenceTrustZone,
};
mod llm;
mod research_requests_cli;

use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "primus",
    version,
    about = "Local-first learning and persistent memory core"
)]
struct Cli {
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Init,
    Add {
        #[arg(long, default_value = "fact")]
        kind: String,
        #[arg(
            long = "legacy-status",
            alias = "status",
            default_value = "provisional",
            help = "Legacy compatibility label only; it does not establish evidence support."
        )]
        legacy_status: String,
        #[arg(long, default_value = "unspecified")]
        source: String,
        #[arg(long)]
        supersedes: Option<String>,
        text: String,
    },
    /// Search active records for administrative inspection, including candidates and disputes.
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Retrieve only active claims backed by curated evidence and safe for answer context.
    AnswerSearch {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    Show {
        id: String,
    },
    EvidenceAdd {
        #[arg(long)]
        origin: String,
        #[arg(long)]
        source_family: String,
        #[arg(long)]
        locator: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        sha256: Option<String>,
        #[arg(long)]
        excerpt: Option<String>,
        #[arg(long)]
        observed_at: Option<i64>,
    },
    EvidenceLink {
        knowledge_id: String,
        evidence_id: String,
        #[arg(long)]
        relation: String,
    },
    EvidenceReview {
        evidence_id: String,
        #[arg(long)]
        trust_zone: String,
        #[arg(long)]
        reason: String,
    },
    EvidenceList {
        knowledge_id: String,
    },
    Backup {
        destination: PathBuf,
    },
    Restore {
        source_backup: PathBuf,
        destination: PathBuf,
    },
    /// Export all memory, evidence, relationships, and audit history to versioned JSONL.
    ExportJsonl {
        destination: PathBuf,
    },
    /// Validate and import a JSONL export into a new database file.
    ImportJsonl {
        source: PathBuf,
        destination: PathBuf,
    },
    ClaimRefute {
        knowledge_id: String,
        #[arg(long)]
        reason: String,
    },
    /// Rebuild the derived FTS5 index without modifying canonical memory.
    RebuildFts,
    /// Chat with a local model. PRIMUS manages the llama.cpp CPU server lifecycle.
    Chat {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        llama_server: Option<PathBuf>,
        #[arg(long, default_value_t = 2)]
        threads: usize,
        #[arg(long, default_value_t = 2048)]
        context: usize,
        #[arg(long, default_value_t = 384)]
        max_tokens: usize,
        #[arg(long, default_value_t = 180)]
        timeout_secs: u64,
        #[arg(long, default_value_t = 400)]
        delivery_words: usize,
        #[arg(long, default_value_t = 1_200)]
        max_response_words: usize,
    },
    /// Manage user-mediated curiosity requests; supplied text remains untrusted.
    ResearchRequests {
        #[command(subcommand)]
        command: research_requests_cli::ResearchRequestsCommand,
    },
    /// Inspect bounded local evidence only; this command never accesses the network or writes memory.
    ResearchLocal {
        question: String,
        #[arg(long, default_value_t = 10)]
        max_results: usize,
    },
    Doctor,
}

fn default_database_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data)
            .join("PRIMUS")
            .join("primus.db");
    }

    if let Some(xdg_data_home) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg_data_home)
            .join("primus")
            .join("primus.db");
    }

    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("primus")
            .join("primus.db");
    }

    PathBuf::from("data").join("primus.db")
}

fn parse_origin(value: &str) -> Result<EvidenceOrigin> {
    match value {
        "user_input" => Ok(EvidenceOrigin::UserInput),
        "document" => Ok(EvidenceOrigin::Document),
        "web" => Ok(EvidenceOrigin::Web),
        "tool_output" => Ok(EvidenceOrigin::ToolOutput),
        "model_output" => Ok(EvidenceOrigin::ModelOutput),
        "task_outcome" => Ok(EvidenceOrigin::TaskOutcome),
        "system_generated" => Ok(EvidenceOrigin::SystemGenerated),
        other => Err(anyhow!("invalid evidence origin '{other}'")),
    }
}

fn parse_relation(value: &str) -> Result<EvidenceRelation> {
    match value {
        "supports" => Ok(EvidenceRelation::Supports),
        "contradicts" => Ok(EvidenceRelation::Contradicts),
        "contextualizes" => Ok(EvidenceRelation::Contextualizes),
        other => Err(anyhow!("invalid evidence relation '{other}'")),
    }
}

fn parse_trust_zone(value: &str) -> Result<EvidenceTrustZone> {
    match value {
        "untrusted" => Ok(EvidenceTrustZone::Untrusted),
        "curated" => Ok(EvidenceTrustZone::Curated),
        "quarantined" => Ok(EvidenceTrustZone::Quarantined),
        other => Err(anyhow!("invalid evidence trust zone '{other}'")),
    }
}

fn print_record(record: &primus::KnowledgeRecord) {
    println!(
        "{} [{} | support={} | lifecycle={}] {}",
        record.id,
        record.kind,
        record.support_state.as_str(),
        record.lifecycle_state.as_str(),
        record.text
    );
    println!("  legacy_status: {}", record.legacy_status);
    println!("  legacy_source: {}", record.source);

    match record.support_state {
        ClaimSupport::Candidate => {
            println!("  warning: candidate only; no admissible curated evidence yet")
        }
        ClaimSupport::Contested => {
            println!("  warning: conflicting evidence; do not treat as a settled answer")
        }
        ClaimSupport::Refuted => println!("  note: explicitly refuted; retained for history"),
        ClaimSupport::Supported | ClaimSupport::Corroborated => {}
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let db_path = cli.db.clone().unwrap_or_else(default_database_path);
    let command = match cli.command {
        Command::Restore {
            source_backup,
            destination,
        } => {
            if cli.db.is_some() {
                return Err(anyhow!(
                    "--db is not used with restore; provide the destination as the second positional argument"
                ));
            }
            let restored_path = restore_database(&source_backup, &destination)?;
            println!(
                "Verified backup restored to new database: {}",
                restored_path.display()
            );
            return Ok(());
        }
        Command::ImportJsonl {
            source,
            destination,
        } => {
            if cli.db.is_some() {
                return Err(anyhow!(
                    "--db is not used with import-jsonl; provide the destination as the second positional argument"
                ));
            }
            let imported_path = import_jsonl_database(&source, &destination)?;
            println!(
                "Validated JSONL export imported into new database: {}",
                imported_path.display()
            );
            return Ok(());
        }
        Command::Chat {
            model,
            llama_server,
            threads,
            context,
            max_tokens,
            timeout_secs,
            delivery_words,
            max_response_words,
        } => {
            let conn = open_database(&db_path)
                .with_context(|| format!("database: {}", db_path.display()))?;
            llm::run_chat(
                &conn,
                &model,
                llama_server.as_deref(),
                llm::ChatOptions {
                    threads,
                    context,
                    max_tokens,
                    timeout_secs,
                    delivery_words,
                    max_response_words,
                },
            )?;
            return Ok(());
        }
        other => other,
    };
    let conn =
        open_database(&db_path).with_context(|| format!("database: {}", db_path.display()))?;

    match command {
        Command::Init => println!(
            "PRIMUS database ready (schema v{}): {}",
            schema_version(&conn)?,
            db_path.display()
        ),
        Command::Add {
            kind,
            legacy_status,
            source,
            supersedes,
            text,
        } => {
            let record = add_record(
                &conn,
                &kind,
                &text,
                &legacy_status,
                &source,
                supersedes.as_deref(),
            )?;
            println!(
                "Saved {} [{} | support={} | lifecycle={} | legacy_status={}]",
                record.id,
                record.kind,
                record.support_state.as_str(),
                record.lifecycle_state.as_str(),
                record.legacy_status
            );
            println!("The record remains a candidate until evidence is reviewed.");
        }
        Command::Search { query, limit } => {
            let records = search_records(&conn, &query, limit)?;
            if records.is_empty() {
                println!("No active matching records found.");
            }
            for record in &records {
                print_record(record);
            }
        }
        Command::AnswerSearch { query, limit } => {
            let records = search_answerable_records(&conn, &query, limit)?;
            if records.is_empty() {
                println!("ABSTAIN: no active claim with admissible curated evidence matched.");
            }
            for record in &records {
                print_record(record);
            }
        }
        Command::Show { id } => match get_record(&conn, &id)? {
            Some(record) => print_record(&record),
            None => println!("Unknown record: {id}"),
        },
        Command::EvidenceAdd {
            origin,
            source_family,
            locator,
            title,
            sha256,
            excerpt,
            observed_at,
        } => {
            let evidence = add_evidence(
                &conn,
                &EvidenceInput {
                    origin_type: parse_origin(&origin)?,
                    source_family,
                    locator,
                    title,
                    content_sha256: sha256,
                    excerpt,
                    observed_at,
                },
            )?;
            println!(
                "Evidence saved: {} [origin={} | source_family={} | trust={}]",
                evidence.id,
                evidence.origin_type.as_str(),
                evidence.source_family,
                evidence.trust_zone.as_str()
            );
            println!("Evidence starts untrusted; link it and review it explicitly.");
        }
        Command::EvidenceLink {
            knowledge_id,
            evidence_id,
            relation,
        } => {
            let relation = parse_relation(&relation)?;
            link_evidence(&conn, &knowledge_id, &evidence_id, relation)?;
            let record = get_record(&conn, &knowledge_id)?
                .ok_or_else(|| anyhow!("unknown knowledge id: {knowledge_id}"))?;
            println!(
                "Evidence linked. claim_support={} (untrusted evidence does not promote a claim).",
                record.support_state.as_str()
            );
        }
        Command::EvidenceReview {
            evidence_id,
            trust_zone,
            reason,
        } => {
            let trust_zone = parse_trust_zone(&trust_zone)?;
            review_evidence(&conn, &evidence_id, trust_zone, &reason)?;
            println!(
                "Evidence {} reviewed: trust_zone={}",
                evidence_id,
                trust_zone.as_str()
            );
        }
        Command::EvidenceList { knowledge_id } => {
            let evidence = list_evidence_for_claim(&conn, &knowledge_id)?;
            if evidence.is_empty() {
                println!("No evidence linked to claim {knowledge_id}.");
            }
            for linked in evidence {
                let item = linked.evidence;
                println!(
                    "{} [{} | trust={} | relation={}] {}",
                    item.id,
                    item.origin_type.as_str(),
                    item.trust_zone.as_str(),
                    linked.relation.as_str(),
                    item.title.as_deref().unwrap_or("(untitled)")
                );
                println!("  source_family: {}", item.source_family);
                if let Some(locator) = item.locator {
                    println!("  locator: {locator}");
                }
                if let Some(note) = item.review_note {
                    println!("  review_note: {note}");
                }
            }
        }
        Command::Backup { destination } => {
            let backup_path = backup_database(&conn, destination)?;
            println!("Verified SQLite backup created: {}", backup_path.display());
        }
        Command::Restore { .. } | Command::ImportJsonl { .. } => {
            unreachable!("restore and import are handled before opening the default database")
        }
        Command::Chat { .. } => {
            unreachable!("chat is handled before entering the normal CLI command dispatcher")
        }
        Command::ExportJsonl { destination } => {
            let export_path = export_jsonl_database(&conn, destination)?;
            println!(
                "Validated PRIMUS JSONL export created: {}",
                export_path.display()
            );
        }
        Command::ClaimRefute {
            knowledge_id,
            reason,
        } => {
            set_claim_refuted(&conn, &knowledge_id, &reason)?;
            println!("Claim {knowledge_id} was marked refuted; its history is preserved.");
        }
        Command::RebuildFts => {
            rebuild_fts_index(&conn)?;
            println!("FTS5 index rebuilt and verified; canonical knowledge was not modified.");
        }
        Command::ResearchRequests { command } => {
            research_requests_cli::run(&conn, command)?;
        }
        Command::ResearchLocal {
            question,
            max_results,
        } => {
            let policy = LocalResearchPolicy {
                max_records: max_results,
                ..LocalResearchPolicy::default()
            };
            let report = run_local_research(&conn, &question, &policy)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::Doctor => {
            verify_fts_index(&conn)?;
            let total_records: i64 =
                conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?;
            let active_records: i64 = conn.query_row(
                "SELECT COUNT(*) FROM knowledge WHERE lifecycle_state = 'active'",
                [],
                |row| row.get(0),
            )?;
            let answerable_records: i64 = conn.query_row(
                "SELECT COUNT(*) FROM knowledge
                 WHERE lifecycle_state = 'active'
                   AND support_state IN ('supported','corroborated')",
                [],
                |row| row.get(0),
            )?;
            let evidence_records: i64 =
                conn.query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))?;

            println!("schema_version={}", schema_version(&conn)?);
            println!("sqlite_integrity={}", integrity_check(&conn)?);
            println!("fts5=available");
            println!("fts5_integrity=ok");
            println!("knowledge_records={total_records}");
            println!("active_records={active_records}");
            println!("answerable_records={answerable_records}");
            println!("evidence_records={evidence_records}");
        }
    }
    Ok(())
}
