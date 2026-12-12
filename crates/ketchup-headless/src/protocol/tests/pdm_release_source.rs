use super::*;

// A client could copy any file it names, a private key too, into a
// repository it chooses (review 2026-11-26 R1126ac P3 PDM). A release's
// files now come from the document's folder only.
#[test]
fn a_release_copies_files_only_from_the_documents_folder() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir_all(project.join("supplier")).unwrap();
    std::fs::write(
        project.join("supplier/bearing.step"),
        b"ISO-10303-21; bearing",
    )
    .unwrap();
    let secret = directory.path().join("id_ed25519");
    std::fs::write(&secret, b"PRIVATE KEY").unwrap();
    let repository = directory.path().join("repository");
    let mut server = Server::new(SessionSettings::default());
    let release = |server: &mut Server, source_path: Value| {
        let state = server.state();
        request(
            server,
            "pdm_release_create",
            json!({
                "expected_revision":state["revision"],
                "expected_digest":state["canonical_digest"],
                "repository":repository,
                "parent_release_id":null,
                "dependencies":[{"logical_path":"supplier/part.step","source_path":source_path}],
                "audit":{"actor":"designer","created_unix_ms":1700000000000_u64,"note":"root"},
                "confirmed":true,
            }),
        )
    };

    // Unsaved, the document has no folder to read from.
    let unsaved = release(&mut server, json!("supplier/bearing.step"));
    assert_eq!(
        unsaved["error"]["code"], "pdm_dependency_outside_folder",
        "{unsaved}"
    );

    let state = server.state();
    let saved = request(
        &mut server,
        "save",
        json!({"expected_revision":state["revision"],"expected_digest":state["canonical_digest"],
            "path":project.join("bracket.ketchup")}),
    );
    assert!(saved.get("error").is_none(), "{saved}");
    let refused = [
        json!(secret),
        json!("../id_ed25519"),
        json!(project.join("supplier/../../id_ed25519")),
        json!(""),
        #[cfg(windows)]
        json!("\\\\attacker\\share\\part.step"),
        #[cfg(windows)]
        json!("C:id_ed25519"),
    ];
    for source_path in refused {
        let answer = release(&mut server, source_path.clone());
        assert_eq!(
            answer["error"]["code"], "pdm_dependency_outside_folder",
            "{source_path}: {answer}"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret, project.join("key.step")).unwrap();
        let answer = release(&mut server, json!("key.step"));
        assert_eq!(
            answer["error"]["code"], "pdm_dependency_outside_folder",
            "{answer}"
        );
    }
    assert!(!repository.exists());

    let inside = release(&mut server, json!("supplier/bearing.step"));
    assert!(inside.get("error").is_none(), "{inside}");
}
