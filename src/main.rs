use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use primus::{
    add_record, get_record, integrity_check, open_database, schema_version, search_records,
};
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
        #[arg(long, default_value = "provisional")]
        status: String,
        #[arg(long, default_value = "unspecified")]
        source: String,
        #[arg(long)]
        supersedes: Option<String>,
        text: String,
    },
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    Show {
        id: String,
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

fn main() -> Result<()> {
    let cli = Cli::parse();
    let db_path = cli.db.unwrap_or_else(default_database_path);
    let conn = open_database(&db_path)
        .with_context(|| format!("database: {}", db_path.display()))?;
    match cli.command {
        Command::Init => println!(
            "PRIMUS database ready (schema v{}): {}",
            schema_version(&conn)?,
            db_path.display()
        ),
        Command::Add {
            kind,
            status,
            source,
            supersedes,
            text,
        } => {
            let r = add_record(&conn, &kind, &text, &status, &source, supersedes.as_deref())?;
            println!("Saved {} [{} / {}]", r.id, r.kind, r.status);
        }
        Command::Search { query, limit } => {
            let results = search_records(&conn, &query, limit)?;
            if results.is_empty() {
                println!("No matching knowledge found.");
            }
            for r in results {
                println!("{} [{} / {}] {}", r.id, r.kind, r.status, r.text);
                println!("  source: {}", r.source);
            }
        }
        Command::Show { id } => match get_record(&conn, &id)? {
            Some(r) => println!("{:#?}", r),
            None => println!("Unknown record: {id}"),
        },
        Command::Doctor => {
            println!("schema_version={}", schema_version(&conn)?);
            println!("sqlite_integrity={}", integrity_check(&conn)?);
            println!("fts5=available");
        }
    }
    Ok(())
}
