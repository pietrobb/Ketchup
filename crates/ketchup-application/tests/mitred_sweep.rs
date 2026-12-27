//! Sections carried round the sharp corners of a flat path, asked for by a rule program and by
//! a connected assistant, measured on the exact solids.
use crate::operations_support::{assert_volume, face_count, volume, worker};
use ketchup_application::plan_assistant_cad_edit_program as plan;
use ketchup_assistant::sidecar::{
    AssistantCadBodyFeature, AssistantCadEditOperation, AssistantCadEditProgram,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, FeatureId, FeatureKind,
    SpatialPathSegment,
};
use ketchup_model::exact_brep_graph::ExactBRepGraph;
use ketchup_model::exact_product::ExactResultRegistry;
use std::collections::BTreeSet;

/// A strip 20 wide and 15 high, its near side `at` to the right of the path.
fn strip(at: f64, path: &str) -> String {
    format!(
        "sweep(\"strip\", profile = [({at}, 0), ({}, 0), ({}, 15), ({at}, 15)], \
         path = [{path}], up = (0, 0, 1))\n",
        at + 20.0,
        at + 20.0
    )
}

#[test]
fn a_program_mitres_a_strip_round_a_rectangle_and_along_a_bent_line() {
    let mut worker = worker();
    let ring = "(0, 0, 0), (400, 0, 0), (400, 300, 0), (0, 300, 0), (0, 0, 0)";
    // Outside, on the path and inside: the middle of the strip goes 8 times as far out as it
    // lies beside the path.
    for middle in [30.0, 0.0, -30.0] {
        let program = strip(middle - 10.0, ring);
        assert_volume(
            volume(&mut worker, &program, "strip"),
            300.0 * (1400.0 + 8.0 * middle),
        );
        assert_eq!(face_count(&mut worker, &program, "strip"), 10);
    }
    // One turn of 60 degrees to the left.
    let bent = "(0, 0, 0), (400, 0, 0), (500, 173.20508075688772, 0)";
    let expected = 300.0 * (600.0 + 2.0 * 10.0 * 30.0_f64.to_radians().tan());
    let program = strip(0.0, bent);
    assert_volume(volume(&mut worker, &program, "strip"), expected);
    // A pocket and a rounded edge are cut into a mitred strip as into any other.
    let drilled = format!(
        "{program}subtract(\"strip\", box(\"cutter\", (10, 100, 5), at = (100, -50, 0), tool = True))\n"
    );
    assert_volume(volume(&mut worker, &drilled, "strip"), expected - 1000.0);
}

#[test]
fn an_assistant_sweeps_along_a_bent_path_with_up() {
    let definition = DefinitionId(1);
    let [profile, path] = [FeatureId(1), FeatureId(2)];
    let line = |start_mm, end_mm| SpatialPathSegment::Line { start_mm, end_mm };
    let feature = |id, name: &str, kind| CanonicalCommand::CreateFeature {
        id,
        definition_id: definition,
        name: name.to_owned(),
        kind,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: definition,
                name: "Strip".into(),
            },
            feature(
                profile,
                "Section",
                FeatureKind::polygon(&[[0.0, 0.0], [20.0, 0.0], [20.0, 15.0], [0.0, 15.0]]),
            ),
            feature(
                path,
                "Path",
                FeatureKind::SpatialPath {
                    segments: vec![
                        line([0.0; 3], [400.0, 0.0, 0.0]),
                        line([400.0, 0.0, 0.0], [400.0, 300.0, 0.0]),
                    ],
                },
            ),
        ]))
        .unwrap();
    let ask = |up| {
        let program = AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::AppendFeature {
                definition_id: definition.0.into(),
                name: "Strip".into(),
                feature: AssistantCadBodyFeature::Sweep {
                    profile_feature_id: profile.0,
                    path_feature_id: path.0,
                    up,
                },
            }],
        };
        let registry = ExactResultRegistry::default();
        plan(&document, &BTreeSet::new(), &registry, &program)
    };
    let refused = ask(None).unwrap_err();
    assert_eq!(refused.code, "canonical.invalid_sweep");
    assert!(
        refused.failed_invariant.contains("up"),
        "{}",
        refused.failed_invariant
    );

    let preview = document
        .preview_batch(&ask(Some([0.0, 0.0, 1.0])).unwrap())
        .unwrap();
    let graph = ExactBRepGraph::from_snapshot(&preview, definition, FeatureId(3)).unwrap();
    let package = worker().evaluate_exact_brep_graph(&graph).unwrap();
    assert_volume(package.volume_mm3, 300.0 * (700.0 + 20.0));
}
