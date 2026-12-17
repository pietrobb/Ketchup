//! Review 2026-11-26 R1126ac §6.4: the window runs PDM on a thread and stops it
//! through a cancel. A release stopped at any point before it is written leaves
//! no file in the repository; one stopped too late is whole and is returned.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use ketchup_model::document::{CanonicalCommand, CommandBatch, DefinitionId, DocumentStore};
use ketchup_model::persistence::ContainerData;
use ketchup_pdm::local::{
    LocalPdmError, ReleaseAudit, ReleaseCancel, ReleaseDependencyInput,
    create_release_with_container, open_release, open_release_until, release_catalog,
};

fn files_under(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_under(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn a_release_cancelled_at_any_point_leaves_no_file_or_is_whole() {
    let directory = tempfile::tempdir().unwrap();
    // Several chunks, so the cancel also lands inside reading and writing it.
    let supplier = directory.path().join("supplier.step");
    fs::write(&supplier, vec![b'x'; 3 * 1024 * 1024 + 17]).unwrap();
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Released bracket".to_owned(),
            },
        ]))
        .unwrap();
    let snapshot = document.current();
    let digest = snapshot.canonical_digest();
    let dependencies = [ReleaseDependencyInput::new("supplier/part.step", &supplier)];

    let mut cancelled_at = Vec::new();
    for allowed in 0..1_000_u32 {
        let repository = directory.path().join(format!("pdm-{allowed}"));
        let looks = Cell::new(0_u32);
        let stop = || {
            looks.set(looks.get() + 1);
            looks.get() > allowed
        };
        match create_release_with_container(
            &repository,
            (&snapshot, &ContainerData::default()),
            (snapshot.revision_id(), &digest),
            &dependencies,
            ReleaseAudit::new("local-user", 1_789_321_000_000, "Cancelled release"),
            // Claiming the release is the last look: a cancel there too
            // leaves no file.
            ReleaseCancel {
                stop: &stop,
                write: &|| !stop(),
            },
        ) {
            Err(LocalPdmError::Cancelled) => {
                assert_eq!(
                    files_under(&repository),
                    Vec::<PathBuf>::new(),
                    "a release cancelled at look {allowed} left files"
                );
                assert!(release_catalog(&repository).unwrap().is_empty());
                cancelled_at.push(allowed);
            }
            Ok(manifest) => {
                let release = open_release(&repository, &manifest.release_id).unwrap();
                assert_eq!(release.dependency_objects.len(), 1);
                // Cancelled before reading, while reading the supplier file in
                // chunks, and while writing its copy in chunks.
                assert!(cancelled_at.len() > 8, "{cancelled_at:?}");
                return;
            }
            Err(error) => panic!("look {allowed}: {error:?}"),
        }
    }
    panic!("the release never finished: {cancelled_at:?}");
}

#[test]
fn opening_a_release_stops_when_cancelled() {
    let directory = tempfile::tempdir().unwrap();
    let repository = directory.path().join("pdm");
    let supplier = directory.path().join("supplier.step");
    fs::write(&supplier, vec![b'y'; 2 * 1024 * 1024]).unwrap();
    let document = DocumentStore::new();
    let snapshot = document.current();
    let manifest = create_release_with_container(
        &repository,
        (&snapshot, &ContainerData::default()),
        (snapshot.revision_id(), &snapshot.canonical_digest()),
        &[ReleaseDependencyInput::new("supplier/part.step", &supplier)],
        ReleaseAudit::new("local-user", 1_789_321_000_000, "Opened release"),
        ReleaseCancel::NEVER,
    )
    .unwrap();

    let looks = Cell::new(0_u32);
    let result = open_release_until(&repository, &manifest.release_id, &|| {
        looks.set(looks.get() + 1);
        looks.get() > 3
    });
    assert!(matches!(result, Err(LocalPdmError::Cancelled)));
    assert!(open_release(&repository, &manifest.release_id).is_ok());
}
