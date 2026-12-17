use ketchup_model::assembly_spring::{
    AssemblySpring, AssemblySpringCharacteristic, AssemblySpringEnd, AssemblySpringId,
    AssemblySpringInstallation,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, OccurrenceId,
    Transform,
};
use ketchup_model::{persistence, state_view::encode_semantic_state};

const DEFINITION: DefinitionId = DefinitionId(1);
const FRAME: OccurrenceId = OccurrenceId(10);
const ARM: OccurrenceId = OccurrenceId(11);
const SPRING: AssemblySpringId = AssemblySpringId(500);

fn occurrence(id: OccurrenceId) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id: DEFINITION,
        name: format!("part-{}", id.0),
        transform: Transform::from_translation(id.0 as f64 * 10.0, 0.0, 0.0).unwrap(),
        parent: None,
        tags: Default::default(),
        visible: true,
    }
}

fn two_parts() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Frame and arm".into(),
            },
            occurrence(FRAME),
            occurrence(ARM),
        ]))
        .unwrap();
    document
}

fn characteristic(
    stiffness_n_per_mm: f64,
    free_length_mm: f64,
    allowed_compression_mm: f64,
    allowed_extension_mm: f64,
) -> AssemblySpringCharacteristic {
    AssemblySpringCharacteristic {
        stiffness_n_per_mm,
        free_length_mm,
        allowed_compression_mm,
        allowed_extension_mm,
    }
}

/// 25 N/mm, 120 mm free, pushing with 200 N where it is installed, 40 mm of
/// compression and no extension allowed: the spring a sand spreader's frame needs.
fn spreader_spring(installation: AssemblySpringInstallation) -> AssemblySpring {
    AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(FRAME, [0.0, 0.0, 50.0]),
        AssemblySpringEnd::on_occurrence(ARM, [5.0, 0.0, -20.0]),
        characteristic(25.0, 120.0, 40.0, 0.0),
        installation,
    )
}

fn create(document: &mut DocumentStore, spring: AssemblySpring) -> Result<(), CanonicalError> {
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateAssemblySpring(spring),
        ]))
        .map(|_| ())
}

#[test]
fn a_spring_between_two_parts_round_trips_with_its_preload_and_installed_length() {
    let mut document = two_parts();
    let without_spring = document.current().canonical_digest();
    create(
        &mut document,
        spreader_spring(AssemblySpringInstallation::PreloadN(200.0))
            .with_catalogue_reference("Gutekunst D-311"),
    )
    .unwrap();

    let committed = document.current();
    assert_ne!(committed.canonical_digest(), without_spring);
    let spring = committed.assembly_spring(SPRING).expect("spring stored");
    assert_eq!(spring.end_a().instance_path().root_occurrence(), FRAME);
    assert_eq!(spring.end_b().local_point_mm(), [5.0, 0.0, -20.0]);
    assert_eq!(spring.preload_n(), 200.0);
    assert_eq!(spring.installed_length_mm(), 112.0);
    assert_eq!(spring.min_length_mm(), 80.0);
    assert_eq!(spring.max_length_mm(), 120.0);
    assert_eq!(spring.force_n_at_length(80.0), 1000.0);
    assert_eq!(spring.catalogue_reference(), Some("Gutekunst D-311"));

    let saved = persistence::save(&committed);
    // A Kečup that writes 133 would drop the spring, so it must refuse the file instead.
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 134);
    let reopened = persistence::load(&saved).unwrap();
    assert_eq!(
        reopened.snapshot().canonical_digest(),
        committed.canonical_digest()
    );
    assert_eq!(
        encode_semantic_state(&reopened.snapshot()).complete(),
        encode_semantic_state(&committed).complete()
    );
    assert_eq!(reopened.snapshot().assembly_spring(SPRING), Some(spring));

    document.undo().unwrap();
    assert_eq!(document.current().assembly_springs().count(), 0);
    assert_eq!(document.current().canonical_digest(), without_spring);
}

#[test]
fn installing_by_length_gives_the_same_preload() {
    let by_length = spreader_spring(AssemblySpringInstallation::InstalledLengthMm(112.0));
    assert!(by_length.has_valid_shape());
    assert_eq!(by_length.preload_n(), 200.0);
    assert_eq!(by_length.installed_length_mm(), 112.0);
}

#[test]
fn a_document_without_springs_saves_no_spring_field() {
    let document = two_parts();
    let bytes = persistence::save(&document.current());
    assert!(u16::from_le_bytes([bytes[10], bytes[11]]) < 134);
    assert!(
        !bytes
            .windows(b"assembly_springs".len())
            .any(|window| window == b"assembly_springs")
    );
}

#[test]
fn impossible_springs_are_refused_without_changing_the_document() {
    let mut document = two_parts();
    let before = document.current().canonical_digest();
    let installed = AssemblySpringInstallation::InstalledLengthMm(112.0);
    let mut cases = vec![
        // No stiffness.
        AssemblySpring::new(
            SPRING,
            AssemblySpringEnd::on_occurrence(FRAME, [0.0; 3]),
            AssemblySpringEnd::on_occurrence(ARM, [0.0; 3]),
            characteristic(0.0, 120.0, 40.0, 0.0),
            installed,
        ),
        // Compressed to nothing.
        AssemblySpring::new(
            SPRING,
            AssemblySpringEnd::on_occurrence(FRAME, [0.0; 3]),
            AssemblySpringEnd::on_occurrence(ARM, [0.0; 3]),
            characteristic(25.0, 120.0, 120.0, 0.0),
            installed,
        ),
        // Both ends on one part.
        AssemblySpring::new(
            SPRING,
            AssemblySpringEnd::on_occurrence(FRAME, [0.0; 3]),
            AssemblySpringEnd::on_occurrence(FRAME, [0.0, 0.0, 100.0]),
            characteristic(25.0, 120.0, 40.0, 0.0),
            installed,
        ),
        // Installed beyond the allowed compression: 2000 N at 25 N/mm is 80 mm.
        spreader_spring(AssemblySpringInstallation::PreloadN(2000.0)),
        // Stretched although no extension is allowed.
        spreader_spring(AssemblySpringInstallation::InstalledLengthMm(121.0)),
        spreader_spring(AssemblySpringInstallation::PreloadN(f64::NAN)),
        spreader_spring(installed).with_catalogue_reference(" "),
    ];
    cases.push(AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(FRAME, [f64::INFINITY, 0.0, 0.0]),
        AssemblySpringEnd::on_occurrence(ARM, [0.0; 3]),
        characteristic(25.0, 120.0, 40.0, 0.0),
        installed,
    ));
    for spring in cases {
        assert_eq!(
            create(&mut document, spring.clone()),
            Err(CanonicalError::InvalidAssemblySpring(SPRING)),
            "{spring:?}"
        );
        assert_eq!(document.current().canonical_digest(), before);
    }

    let on_missing_part = AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(FRAME, [0.0; 3]),
        AssemblySpringEnd::on_occurrence(OccurrenceId(99), [0.0; 3]),
        characteristic(25.0, 120.0, 40.0, 0.0),
        installed,
    );
    assert_eq!(
        create(&mut document, on_missing_part),
        Err(CanonicalError::InvalidInstancePath)
    );
    assert_eq!(document.current().canonical_digest(), before);
}

#[test]
fn a_spring_is_updated_and_deleted_and_keeps_its_part_from_being_deleted() {
    let mut document = two_parts();
    create(
        &mut document,
        spreader_spring(AssemblySpringInstallation::PreloadN(200.0)),
    )
    .unwrap();

    let duplicate = create(
        &mut document,
        spreader_spring(AssemblySpringInstallation::PreloadN(100.0)),
    );
    assert_eq!(
        duplicate,
        Err(CanonicalError::AssemblySpringAlreadyExists(SPRING))
    );

    let stiffer = AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(FRAME, [0.0, 0.0, 50.0]),
        AssemblySpringEnd::on_occurrence(ARM, [5.0, 0.0, -20.0]),
        characteristic(40.0, 120.0, 40.0, 0.0),
        AssemblySpringInstallation::PreloadN(200.0),
    );
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpdateAssemblySpring(stiffer),
        ]))
        .unwrap();
    let spring = document.current().assembly_spring(SPRING).cloned().unwrap();
    assert_eq!(spring.stiffness_n_per_mm(), 40.0);
    assert_eq!(spring.installed_length_mm(), 115.0);

    let before = document.current().canonical_digest();
    assert!(
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::DeleteOccurrence { id: ARM }
            ]))
            .is_err()
    );
    assert_eq!(document.current().canonical_digest(), before);

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteAssemblySpring { id: SPRING },
            CanonicalCommand::DeleteOccurrence { id: ARM },
        ]))
        .unwrap();
    assert_eq!(document.current().assembly_springs().count(), 0);
    assert_eq!(
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::DeleteAssemblySpring { id: SPRING }
            ]))
            .map(|_| ()),
        Err(CanonicalError::AssemblySpringNotFound(SPRING))
    );
}
