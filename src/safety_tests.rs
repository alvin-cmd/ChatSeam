mod independent {
    use crate::{files, native, store::*};

    #[test]
    fn credentials_in_realistic_formats_are_blocked() {
        let cases = [
            r#"{"password":"synthetic-password-value"}"#,
            r#"{"api_key":"synthetic-api-value"}"#,
            "OPENAI_API_KEY=synthetic-api-value",
            "AWS_SECRET_ACCESS_KEY=synthetic-api-value",
            "DATABASE_URL=postgres://user:synthetic-password@localhost/database",
            "Authorization: Bearer synthetic-access-token",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nsynthetic-private-key\n-----END OPENSSH PRIVATE KEY-----",
        ];
        for s in cases {
            assert_ne!(native::redact(s), s, "unredacted input: {s}");
            assert!(
                !files::inspect(s.as_bytes()),
                "allowed secret-bearing file: {s}"
            );
        }
        assert!(files::inspect(b"fn add(a: u32, b: u32) -> u32 { a + b }"));
    }

    #[test]
    fn file_paths_are_confined() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        for path in [
            "../outside",
            "/absolute",
            "a/../../outside",
            "D:/elsewhere",
            "C:relative",
            "a\\b",
            "a/CON.txt",
            ".env",
            ".git/config",
            "src/.ssh/key",
            "file.txt:stream",
            "aux ",
            "a//b",
        ] {
            assert!(files::destination(&root, path, &[]).is_err(), "{path}");
        }
        assert!(files::destination(&root, "src/main.rs", &[]).is_ok());
    }

    #[test]
    fn remote_writes_cannot_replace_unseen_local_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault(tmp.path().join("vault"));
        let mut index = Index::default();
        index.local("f", vault.store(b"original").unwrap(), &hash("device-a"));
        let mut r = index.records.remove("f").unwrap();
        r.head.blob = vault.store(b"remote").unwrap();
        std::fs::write(root.join("file.txt"), b"unsaved local edit").unwrap();
        assert!(files::apply(&vault, &mut r, &root, "file.txt", &[]).is_err());
        assert_eq!(
            std::fs::read(root.join("file.txt")).unwrap(),
            b"unsaved local edit"
        );
        std::fs::remove_file(root.join("file.txt")).unwrap();
        assert!(files::apply(&vault, &mut r, &root, "file.txt", &[]).is_err());
        assert!(!root.join("file.txt").exists());
    }

    #[test]
    fn excluded_files_never_written_or_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join(".gitignore"), "*.private\n").unwrap();
        assert!(files::destination(&root, "data.private", &[]).is_err());
        assert!(files::destination(&root, "nested/data.txt", &["*.txt".into()]).is_err());
        assert!(files::validate_rules(&["!include".into()]).is_err());
    }

    #[test]
    fn future_index_is_preserved_and_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vault(tmp.path().into());
        let index = Index {
            schema: SCHEMA + 1,
            ..Index::default()
        };
        let path = tmp.path().join("index.json");
        let body = serde_json::to_string(&index).unwrap();
        let bytes = format!("{}\n{}", hash(&body), body);
        std::fs::write(&path, &bytes).unwrap();
        assert!(v.load().is_err());
        assert!(v.save(&Index::default()).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), bytes);
    }

    #[test]
    fn hard_links_cannot_publish_outside_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let protected = tmp.path().join("outside");
        std::fs::write(&protected, "unrelated document").unwrap();
        std::fs::hard_link(&protected, root.join("copy.txt")).unwrap();
        assert!(files::destination(&root, "copy.txt", &[]).is_err());
    }

    #[test]
    fn malformed_blocks_never_validate() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vault(tmp.path().into());
        let mut blob = v.store(b"hello").unwrap();
        blob.blocks[0] = "../outside".into();
        assert!(v.read(&blob).is_err());
        let mut blob = v.store(b"hello").unwrap();
        blob.len = LIMIT + 1;
        assert!(v.read(&blob).is_err());
    }
}
