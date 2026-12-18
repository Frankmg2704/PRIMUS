pub mod curiosity;
pub mod reflection;
pub mod research;
// PRIMUS persistent-memory core, split by responsibility without changing its API.
include!("memory/01_types_and_hash.rs");
include!("memory/09_jsonl_types.rs");
include!("memory/10_jsonl_curiosity_validation.rs");
include!("memory/11_jsonl_research_requests.rs");
include!("memory/02_database_schema.rs");
include!("memory/03_knowledge_records.rs");
include!("memory/04_evidence_lifecycle.rs");
include!("memory/05_backup_helpers.rs");
include!("memory/06_jsonl_export_validation.rs");
include!("memory/07_jsonl_reader.rs");
include!("memory/08_import_integrity.rs");

#[cfg(test)]
mod tests {
    use super::*;
    include!("memory/tests_basic.rs");
    include!("memory/tests_evidence.rs");
    include!("memory/tests_backup.rs");
    include!("memory/tests_jsonl_roundtrip.rs");
    include!("memory/tests_jsonl_rejection.rs");
    include!("memory/tests_jsonl_legacy.rs");
}
