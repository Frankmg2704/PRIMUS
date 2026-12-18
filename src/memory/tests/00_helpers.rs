    fn db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(dir.path().join("primus.db")).unwrap();
        (dir, conn)
    }

    fn rewrite_jsonl_entity_field(
        source: &Path,
        destination: &Path,
        record_type: &str,
        occurrence: usize,
        field: &str,
        value: &str,
    ) {
        let contents = fs::read_to_string(source).unwrap();
        let mut records = contents
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert!(records.len() >= 2, "JSONL must include a header and footer");

        let entity_count = records.len() - 2;
        let mut remaining = occurrence;
        let mut changed = false;
        for record in records.iter_mut().skip(1).take(entity_count) {
            if record.get("type").and_then(serde_json::Value::as_str) == Some(record_type) {
                if remaining == 0 {
                    record[field] = serde_json::Value::String(value.to_owned());
                    changed = true;
                    break;
                }
                remaining -= 1;
            }
        }
        assert!(changed, "requested JSONL record field was not found");

        let mut digest = Sha256State::new();
        for record in records.iter().skip(1).take(entity_count) {
            let encoded = serde_json::to_vec(record).unwrap();
            digest.update(&encoded);
            digest.update(b"\n");
        }
        records.last_mut().unwrap()["sha256"] = serde_json::Value::String(digest.finish_hex());

        let mut rewritten = Vec::new();
        for record in &records {
            rewritten.extend_from_slice(&serde_json::to_vec(record).unwrap());
            rewritten.push(b'\n');
        }
        fs::write(destination, rewritten).unwrap();
    }

