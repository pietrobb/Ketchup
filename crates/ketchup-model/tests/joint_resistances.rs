use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, OccurrenceId,
    Transform,
};
use ketchup_model::joint_resistance::{JointResistance, JointRestState};
use ketchup_model::{persistence, state_view::encode_semantic_state};

const DEFINITION: DefinitionId = DefinitionId(1);
const FRAME: OccurrenceId = OccurrenceId(10);
const BRUSH: OccurrenceId = OccurrenceId(11);
const GATE: OccurrenceId = OccurrenceId(12);
const BRUSH_SHAFT: AssemblyJointId = AssemblyJointId(800);
const GATE_SLIDE: AssemblyJointId = AssemblyJointId(801);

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

fn revolute() -> AssemblyJointKind {
    AssemblyJointKind::Revolute {
        axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        limits: None,
        position_degrees: 0.0,
    }
}

fn prismatic() -> AssemblyJointKind {
    AssemblyJointKind::Prismatic {
        axis: AssemblyJointAxis::new([0.0, 1.0, 0.0], [0.0, 0.0, 0.0]),
        limits: None,
        position_mm: 0.0,
    }
}

fn helical() -> AssemblyJointKind {
    AssemblyJointKind::Helical {
        axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        limits: None,
        lead_mm_per_revolution: 5.0,
        position_degrees: 0.0,
    }
}

/// The spreader's brush: 25 N·m of drag in sand per metre of brush, 1400 mm long.
fn brush_drag() -> JointResistance {
    JointResistance::Library {
        reference: "brush drag in wet sand, Ø300 nylon".into(),
        source: "test catalogue, mechanism roadmap A4 example".into(),
        load_per_metre: 25.0,
        length_mm: 1400.0,
    }
}

/// A frame with a brush on a revolute joint and a gate on a slide.
fn spreader(brush: Option<JointResistance>) -> DocumentStore {
    let mut shaft = AssemblyJoint::new(BRUSH_SHAFT, FRAME, BRUSH, revolute());
    if let Some(resistance) = brush {
        shaft = shaft.with_resistance(resistance);
    }
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Spreader".into(),
            },
            occurrence(FRAME),
            occurrence(BRUSH),
            occurrence(GATE),
            CanonicalCommand::CreateAssemblyJoint(shaft),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                GATE_SLIDE,
                FRAME,
                GATE,
                prismatic(),
            )),
        ]))
        .unwrap();
    document
}

fn set(
    document: &mut DocumentStore,
    id: AssemblyJointId,
    resistance: Option<JointResistance>,
) -> Result<(), CanonicalError> {
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetAssemblyJointResistance { id, resistance },
        ]))
        .map(|_| ())
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1.0e-9 * left.abs().max(right.abs()).max(1.0)
}

#[test]
fn a_brush_shaft_declares_it_needs_35_newton_metres_to_turn() {
    let document = spreader(Some(brush_drag()));
    let shaft = document
        .current()
        .assembly_joint(BRUSH_SHAFT)
        .unwrap()
        .clone();
    let drag = shaft.resistance().unwrap();
    // At 120 rpm (720 °/s) and at a crawl it takes the same 35 N·m.
    for speed in [720.0, 1.0, -720.0] {
        assert!(close(drag.load_to_move(shaft.kind(), speed).unwrap(), 35.0));
    }
    assert!(close(
        drag.resisting_load(shaft.kind(), 720.0).unwrap(),
        -35.0
    ));
    assert!(close(
        drag.resisting_load(shaft.kind(), -720.0).unwrap(),
        35.0
    ));
    // At rest it holds up to 35 N·m; 50 N·m leaves 15 N·m to start the brush.
    assert_eq!(
        drag.at_rest(shaft.kind(), 30.0),
        Some(JointRestState::Holds)
    );
    assert_eq!(
        drag.at_rest(shaft.kind(), -35.0),
        Some(JointRestState::Holds)
    );
    match drag.at_rest(shaft.kind(), -50.0) {
        Some(JointRestState::Moves { net_load }) => assert!(close(net_load, -15.0)),
        other => panic!("50 N·m must start the brush, got {other:?}"),
    }
}

#[test]
fn a_constant_and_a_speed_proportional_resistance_on_a_slide() {
    let slide = prismatic();
    // 40 N of seal friction: the same at any speed, holds 40 N at rest.
    let friction = JointResistance::Constant { load: 40.0 };
    assert!(close(friction.load_to_move(slide, 250.0).unwrap(), 40.0));
    assert_eq!(friction.at_rest(slide, 39.0), Some(JointRestState::Holds));
    // A damper of 2000 N per m/s: 100 N at 50 mm/s, nothing at rest.
    let damper = JointResistance::PerUnitSpeed {
        load_per_unit_speed: 2000.0,
    };
    assert!(close(damper.load_to_move(slide, 50.0).unwrap(), 100.0));
    assert!(close(damper.resisting_load(slide, -50.0).unwrap(), 100.0));
    assert!(close(damper.load_to_move(slide, 0.0).unwrap(), 0.0));
    match damper.at_rest(slide, 1.0) {
        Some(JointRestState::Moves { net_load }) => assert!(close(net_load, 1.0)),
        other => panic!("a damper holds nothing at rest, got {other:?}"),
    }
    // On a shaft the coefficient is per rad/s: 0.5 N·m·s/rad at 180 °/s is π/2 N·m.
    let viscous = JointResistance::PerUnitSpeed {
        load_per_unit_speed: 0.5,
    };
    assert!(close(
        viscous.load_to_move(revolute(), 180.0).unwrap(),
        std::f64::consts::FRAC_PI_2
    ));
}

#[test]
fn a_joint_with_a_resistance_round_trips_in_format_134() {
    let without = spreader(None);
    let mut document = spreader(None);
    set(&mut document, BRUSH_SHAFT, Some(brush_drag())).unwrap();
    set(
        &mut document,
        GATE_SLIDE,
        Some(JointResistance::PerUnitSpeed {
            load_per_unit_speed: 2000.0,
        }),
    )
    .unwrap();
    let committed = document.current();
    assert_ne!(
        committed.canonical_digest(),
        without.current().canonical_digest()
    );

    let saved = persistence::save(&committed);
    // A Kečup that writes 133 would drop the resistance, so it must refuse the file.
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 134);
    let reopened = persistence::load(&saved).unwrap().snapshot();
    assert_eq!(reopened.canonical_digest(), committed.canonical_digest());
    assert_eq!(
        encode_semantic_state(&reopened).complete(),
        encode_semantic_state(&committed).complete()
    );
    assert_eq!(
        reopened.assembly_joint(BRUSH_SHAFT).unwrap().resistance(),
        Some(&brush_drag())
    );

    // Removing both resistances gives back the joints without them and the older format.
    set(&mut document, BRUSH_SHAFT, None).unwrap();
    set(&mut document, GATE_SLIDE, None).unwrap();
    for id in [BRUSH_SHAFT, GATE_SLIDE] {
        assert_eq!(
            document.current().assembly_joint(id),
            without.current().assembly_joint(id)
        );
    }
    assert_eq!(
        persistence::save(&document.current())[10..12],
        persistence::save(&without.current())[10..12]
    );
    document.undo().unwrap();
    assert!(
        (document
            .current()
            .assembly_joint(GATE_SLIDE)
            .unwrap()
            .resistance())
        .is_some()
    );
}

#[test]
fn a_document_without_resistances_saves_as_before() {
    let bytes = persistence::save(&spreader(None).current());
    assert!(u16::from_le_bytes([bytes[10], bytes[11]]) < 134);
    let field = b"resistance";
    assert!(!bytes.windows(field.len()).any(|window| window == field));
}

#[test]
fn impossible_resistances_are_refused() {
    let invalid = [
        JointResistance::Constant { load: -1.0 },
        JointResistance::Constant { load: f64::NAN },
        JointResistance::PerUnitSpeed {
            load_per_unit_speed: f64::INFINITY,
        },
        JointResistance::Library {
            reference: " ".into(),
            source: "catalogue".into(),
            load_per_metre: 25.0,
            length_mm: 1400.0,
        },
        JointResistance::Library {
            reference: "brush".into(),
            source: String::new(),
            load_per_metre: 25.0,
            length_mm: 1400.0,
        },
        JointResistance::Library {
            reference: "brush".into(),
            source: "catalogue".into(),
            load_per_metre: 25.0,
            length_mm: 0.0,
        },
    ];
    for resistance in invalid {
        let mut document = spreader(None);
        assert_eq!(
            set(&mut document, BRUSH_SHAFT, Some(resistance.clone())),
            Err(CanonicalError::InvalidAssemblyJoint(BRUSH_SHAFT)),
            "{resistance:?}"
        );
    }
    // Only revolute and prismatic joints take one.
    for kind in [AssemblyJointKind::Fixed, helical()] {
        assert!(!brush_drag().is_valid_for(kind));
        assert_eq!(brush_drag().load_to_move(kind, 1.0), None);
    }
    // A brush shaft that becomes a slide would read N·m as N: refused.
    let mut document = spreader(Some(brush_drag()));
    assert_eq!(
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetAssemblyJointKind {
                    id: BRUSH_SHAFT,
                    kind: prismatic(),
                }
            ]))
            .map(|_| ()),
        Err(CanonicalError::InvalidAssemblyJoint(BRUSH_SHAFT))
    );
    assert_eq!(
        set(&mut document, AssemblyJointId(999), None),
        Err(CanonicalError::AssemblyJointNotFound(AssemblyJointId(999)))
    );
}
