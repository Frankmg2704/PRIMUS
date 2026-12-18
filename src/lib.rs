// Memory core implementation is split into bounded, same-module source fragments.
include!("memory/00_types.rs");
include!("memory/01_database.rs");
include!("memory/02_evidence.rs");
include!("memory/03_backup_export.rs");
include!("memory/04_jsonl_validation.rs");
include!("memory/05_import_integrity.rs");

#[cfg(test)]
mod tests {
    use super::*;
    include!("memory/tests/00_helpers.rs");
    include!("memory/tests/01_core.rs");
    include!("memory/tests/02_evidence.rs");
    include!("memory/tests/03_backup.rs");
    include!("memory/tests/04_jsonl_roundtrip.rs");
    include!("memory/tests/05_jsonl_rejection.rs");
    include!("memory/tests/06_integrity.rs");
}
