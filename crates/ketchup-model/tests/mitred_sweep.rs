//! Which sweeps along a path with a sharp corner a document holds.
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, FeatureId,
    FeatureKind, LoftContinuity, LoftSection, SpatialPathSegment,
};
use ketchup_model::exact_brep_graph::ExactBRepGraph;

const DEFINITION: DefinitionId = DefinitionId(1);
const PROFILE: FeatureId = FeatureId(1);
const PATH: FeatureId = FeatureId(2);
const SWEEP: FeatureId = FeatureId(3);

fn lines(points: &[[f64; 3]]) -> Vec<SpatialPathSegment> {
    (points.windows(2))
        .map(|ends| SpatialPathSegment::Line {
            start_mm: ends[0],
            end_mm: ends[1],
        })
        .collect()
}

fn features(kinds: Vec<FeatureKind>) -> Result<DocumentStore, CanonicalError> {
    let mut commands = vec![CanonicalCommand::CreateDefinition {
        id: DEFINITION,
        name: "Moulding".into(),
    }];
    commands.extend(
        (1..)
            .zip(kinds)
            .map(|(id, kind)| CanonicalCommand::CreateFeature {
                id: FeatureId(id),
                definition_id: DEFINITION,
                name: format!("Feature {id}"),
                kind,
            }),
    );
    let mut document = DocumentStore::new();
    document.apply_batch(&CommandBatch::new(commands))?;
    Ok(document)
}

/// A strip 20 wide and 10 high whose left side lies `at` to the right of the path.
fn sweep(
    at: f64,
    segments: Vec<SpatialPathSegment>,
    up: Option<[f64; 3]>,
) -> Result<DocumentStore, CanonicalError> {
    let corners = [[at, 0.0], [at + 20.0, 0.0], [at + 20.0, 10.0], [at, 10.0]];
    features(vec![
        FeatureKind::polygon(&corners),
        FeatureKind::SpatialPath { segments },
        FeatureKind::Sweep {
            profile: PROFILE,
            path: PATH,
            up,
        },
    ])
}

const UP: Option<[f64; 3]> = Some([0.0, 0.0, 1.0]);

fn bent() -> Vec<SpatialPathSegment> {
    lines(&[[0.0; 3], [200.0, 0.0, 0.0], [200.0, 100.0, 0.0]])
}

#[test]
fn a_flat_path_turns_sharply_only_with_up_square_to_it() {
    let document = sweep(0.0, bent(), UP).unwrap();
    let graph = ExactBRepGraph::from_snapshot(&document.current(), DEFINITION, SWEEP).unwrap();
    let bytes = graph.to_bytes().unwrap();
    assert_eq!(ExactBRepGraph::from_bytes(&bytes).unwrap(), graph);
    // The tip of the mitre lies 20 beyond the corner to both sides.
    let [low, high] = graph.producer_bounds_mm().unwrap().unwrap();
    assert!(low[1] <= -20.0 && high[0] >= 220.0, "{low:?} {high:?}");

    for up in [None, Some([0.0, 1.0, 0.0]), Some([0.0, 0.6, 0.8])] {
        assert_eq!(
            sweep(0.0, bent(), up).err(),
            Some(CanonicalError::InvalidSweep)
        );
    }
    let risen = lines(&[
        [0.0; 3],
        [200.0, 0.0, 0.0],
        [200.0, 100.0, 0.0],
        [200.0, 200.0, 50.0],
    ]);
    assert_eq!(
        sweep(0.0, risen, UP).err(),
        Some(CanonicalError::InvalidSweep)
    );
}

#[test]
fn a_side_shorter_than_its_mitres_is_no_sweep() {
    let step = |side: f64| {
        lines(&[
            [0.0; 3],
            [200.0, 0.0, 0.0],
            [200.0, side, 0.0],
            [0.0, side, 0.0],
        ])
    };
    // On the inner side each corner takes the 20 mm the strip reaches.
    assert!(sweep(-20.0, step(41.0), UP).is_ok());
    assert!(sweep(-20.0, step(39.0), UP).is_err());
    assert!(sweep(0.0, step(5.0), UP).is_ok());
}

#[test]
fn a_loft_guide_still_has_to_be_smooth() {
    let square = |half: f64| {
        FeatureKind::closed_spline(&[[-half, -half], [half, -half], [half, half], [-half, half]])
    };
    let loft = |guide: Vec<SpatialPathSegment>| {
        features(vec![
            square(10.0),
            square(5.0),
            FeatureKind::SpatialPath { segments: guide },
            FeatureKind::Loft {
                sections: vec![
                    LoftSection {
                        profile: FeatureId(1),
                        elevation_mm: 0.0,
                    },
                    LoftSection {
                        profile: FeatureId(2),
                        elevation_mm: 40.0,
                    },
                ],
                guide: Some(FeatureId(3)),
                continuity: LoftContinuity::Position,
                rail: None,
            },
        ])
    };
    loft(lines(&[[0.0; 3], [0.0, 0.0, 40.0]])).unwrap();
    let refused = loft(lines(&[[0.0; 3], [5.0, 0.0, 20.0], [0.0, 0.0, 40.0]])).err();
    let refused = refused.unwrap().to_string();
    assert!(refused.contains("without sharp corners"), "{refused}");
}
