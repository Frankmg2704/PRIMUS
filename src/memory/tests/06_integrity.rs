    #[test]
    fn jsonl_import_rejects_malformed_json_before_creating_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("malformed.jsonl");
        let destination = dir.path().join("must-not-exist.db");
        fs::write(&source, b"{not valid json}\\n").unwrap();

        assert!(import_jsonl_database(&source, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_rejects_tampering_before_creating_destination() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("original.jsonl");
        let tampered_path = export_dir.path().join("tampered.jsonl");
        let destination = import_dir.path().join("must-not-exist.db");

        let source = open_database(&source_path).unwrap();
        add_record(
            &source,
            "fact",
            "A tamper-evident JSONL test record",
            "provisional",
            "test:jsonl-tamper",
            None,
        )
        .unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        let original = fs::read_to_string(&export_path).unwrap();
        let tampered = original.replace("tamper-evident", "tamper-evldent");
        assert_ne!(tampered, original);
        fs::write(&tampered_path, tampered).unwrap();

        assert!(import_jsonl_database(&tampered_path, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_refuses_existing_destination_without_modifying_it() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("source.jsonl");
        let destination = import_dir.path().join("existing.db");

        let source = open_database(&source_path).unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        fs::write(&destination, b"preserve-existing-import-target").unwrap();
        assert!(import_jsonl_database(&export_path, &destination).is_err());
        assert_eq!(
            fs::read(destination).unwrap(),
            b"preserve-existing-import-target"
        );
    }

    #[test]
    fn integrity_check_passes() {
        let (_dir, conn) = db();
        assert_eq!(integrity_check(&conn).unwrap(), "ok");
    }
}
