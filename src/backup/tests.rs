use super::*;

#[test]
fn failed_staging_never_publishes_even_after_writing_partial_data() {
    for error in ["storage_full", "interrupted"] {
        let parent = tempfile::tempdir().unwrap();
        let out = parent.path().join("save");
        let result = transaction(&out, |stage| {
            fs::write(stage.join("partial"), b"unfinished").unwrap();
            Err(error)
        });
        assert_eq!(result, Err(error));
        assert!(!out.exists());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    }
}

#[test]
fn a_new_destination_appearing_during_staging_is_never_replaced() {
    let parent = tempfile::tempdir().unwrap();
    let out = parent.path().join("save");
    let result = transaction(&out, |stage| {
        fs::write(stage.join("unexpected"), b"data").unwrap();
        fs::create_dir(&out).unwrap();
        Ok(())
    });
    assert_eq!(result, Err("destination_exists"));
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
}

#[test]
fn same_size_source_edit_or_staged_file_tampering_prevents_publication() {
    for edit_source in [true, false] {
        let parent = tempfile::tempdir().unwrap();
        let out = parent.path().join("save");
        let source = parent.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), b"initial").unwrap();
        let files = integrity::snapshot(&source, None).unwrap();
        let result = transaction(&out, |stage| {
            let copy = stage.join("files");
            let entries = integrity::snapshot(&source, Some(&copy))?;
            assert_eq!(files, entries);
            let dir = if edit_source { &source } else { &copy };
            fs::write(dir.join("SKILL.md"), b"changed").unwrap();
            integrity::verify(&source, &files)?;
            integrity::verify(&copy, &files)
        });
        assert_eq!(result, Err("verification_failed"));
        assert!(!out.exists());
        assert!(source.is_dir());
    }
}
