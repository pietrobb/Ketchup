use super::*;
use ketchup_model::assembly_spring::AssemblySpringId;

fn two_parts() -> DocumentStore {
    let mut document = DocumentStore::new();
    let batch = plan(
        &document,
        &BTreeSet::new(),
        &ExactResultRegistry::default(),
        &program(vec![part(), part()]),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    document
}

fn occurrence_ids(document: &DocumentStore) -> Vec<u64> {
    document
        .current()
        .occurrences()
        .map(|occurrence| occurrence.id().0)
        .collect()
}

/// A program from its wire JSON, as an AI client sends it.
fn spring_program(a: u64, b: u64, installation: serde_json::Value) -> AssistantCadEditProgram {
    serde_json::from_value(serde_json::json!({"operations": [{
        "operation": "create_assembly_spring",
        "end_a": {"instance_path": {"root_occurrence_id": a, "steps": []}, "local_point_mm": [0.0, 0.0, 30.0]},
        "end_b": {"instance_path": {"root_occurrence_id": b, "steps": []}, "local_point_mm": [0.0, 0.0, 0.0]},
        "stiffness_n_per_mm": 2.0,
        "free_length_mm": 50.0,
        "allowed_compression_mm": 20.0,
        "allowed_extension_mm": 10.0,
        "installation": installation,
        "catalogue_reference": "SP-2-50"
    }]}))
    .unwrap()
}

fn plan_on(
    document: &DocumentStore,
    input: &AssistantCadEditProgram,
) -> Result<CommandBatch, Box<AssistantRejectionDiagnostic>> {
    plan(
        document,
        &BTreeSet::new(),
        &ExactResultRegistry::default(),
        input,
    )
}

#[test]
fn create_assembly_spring_plans_springs_with_the_next_ids_and_one_undo_step() {
    let mut document = two_parts();
    let [a, b] = occurrence_ids(&document)[..] else {
        panic!("two parts")
    };
    let preload = spring_program(
        a,
        b,
        serde_json::json!({"type": "preload", "force_n": 10.0}),
    );
    let installed = spring_program(
        b,
        a,
        serde_json::json!({"type": "installed_length", "length_mm": 55.0}),
    );
    let both = program([preload.operations, installed.operations].concat());
    let before = document.current().canonical_digest();
    let undo = document.visible_undo_steps();
    let batch = plan_on(&document, &both).unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(document.current().canonical_digest(), before);
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.visible_undo_steps(), undo + 1);

    let snapshot = document.current();
    let first = snapshot.assembly_spring(AssemblySpringId(1)).unwrap();
    assert_eq!(
        first.end_a().instance_path(),
        &InstancePath::root(OccurrenceId(a))
    );
    assert_eq!(first.end_a().local_point_mm(), [0.0, 0.0, 30.0]);
    assert_eq!(first.installed_length_mm(), 45.0);
    assert_eq!(first.catalogue_reference(), Some("SP-2-50"));
    let second = snapshot.assembly_spring(AssemblySpringId(2)).unwrap();
    assert_eq!(
        second.end_a().instance_path(),
        &InstancePath::root(OccurrenceId(b))
    );
    assert_eq!(second.preload_n(), -10.0);
}

#[test]
fn create_assembly_spring_refuses_a_spring_outside_its_travel_or_on_a_missing_part() {
    let document = two_parts();
    let [a, b] = occurrence_ids(&document)[..] else {
        panic!("two parts")
    };
    let before = document.current().canonical_digest();
    let stretched = spring_program(
        a,
        b,
        serde_json::json!({"type": "installed_length", "length_mm": 65.0}),
    );
    let refused = plan_on(&document, &stretched).unwrap_err();
    assert!(
        format!("{refused:?}").contains("canonical.invalid_assembly_spring"),
        "{refused:?}"
    );
    let missing = spring_program(
        a,
        99,
        serde_json::json!({"type": "preload", "force_n": 0.0}),
    );
    let refused = plan_on(&document, &missing).unwrap_err();
    assert_eq!(refused.code, "planning.assembly_spring_part_not_found");
    let same_part = spring_program(a, a, serde_json::json!({"type": "preload", "force_n": 0.0}));
    assert!(plan_on(&document, &same_part).is_err());
    assert_eq!(document.current().canonical_digest(), before);
}

#[test]
fn deleting_a_part_a_spring_hangs_on_is_refused_or_takes_the_spring_along() {
    let mut document = two_parts();
    let [a, b] = occurrence_ids(&document)[..] else {
        panic!("two parts")
    };
    let batch = plan_on(
        &document,
        &spring_program(a, b, serde_json::json!({"type": "preload", "force_n": 0.0})),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let delete = |dependency_policy| {
        program(vec![AssistantCadEditOperation::Delete {
            selector: AssistantCadEntitySelector::Occurrences {
                occurrence_ids: vec![b],
            },
            dependency_policy,
        }])
    };

    let refused = plan_on(
        &document,
        &delete(AssistantCadDeletePolicy::RejectIfReferenced),
    )
    .unwrap_err();
    assert_eq!(refused.code, "planning.cad_delete_referenced");
    assert!(
        format!("{refused:?}").contains("assembly_spring:1"),
        "{refused:?}"
    );

    let batch = plan_on(
        &document,
        &delete(AssistantCadDeletePolicy::RemoveReferences),
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    document
        .apply_batch(&batch)
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(document.current().assembly_springs().count(), 0);
    assert_eq!(occurrence_ids(&document), vec![a]);
}
