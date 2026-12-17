use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, OccurrenceId,
    Transform,
};
use ketchup_model::joint_bearing::{BearingDuty, BearingFinding, BearingKind, JointBearing};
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

/// A UCP 205 pillow block, values typed in by hand from the maker's sheet: C = 14 kN,
/// C0 = 7.88 kN, ±2° of tilt; Y = 1.6 and Y0 = 0.5 for an axial load.
fn ucp205() -> JointBearing {
    JointBearing {
        designation: "UCP 205".into(),
        kind: BearingKind::Ball,
        dynamic_load_rating_n: 14_000.0,
        static_load_rating_n: 7_880.0,
        permissible_tilt_deg: 2.0,
        axial_factor: 1.6,
        static_axial_factor: 0.5,
    }
}

fn duty(radial_n: f64, axial_n: f64, speed_rpm: Option<f64>, tilt_deg: f64) -> BearingDuty {
    BearingDuty {
        radial_n,
        axial_n,
        speed_rpm,
        tilt_deg,
    }
}

/// A frame with a brush on a revolute joint and a gate on a slide.
fn spreader(bearing: Option<JointBearing>) -> DocumentStore {
    let mut shaft = AssemblyJoint::new(BRUSH_SHAFT, FRAME, BRUSH, revolute());
    if let Some(bearing) = bearing {
        shaft = shaft.with_bearing(bearing);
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
    bearing: Option<JointBearing>,
) -> Result<(), CanonicalError> {
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetAssemblyJointBearing { id, bearing },
        ]))
        .map(|_| ())
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1.0e-9 * left.abs().max(right.abs()).max(1.0)
}

#[test]
fn a_pillow_block_under_2_kn_at_100_rpm_has_s0_3_94_and_57_000_hours() {
    let document = spreader(Some(ucp205()));
    let shaft = document
        .current()
        .assembly_joint(BRUSH_SHAFT)
        .unwrap()
        .clone();
    let check = (shaft.bearing().unwrap())
        .check(shaft.kind(), &duty(2_000.0, 0.0, Some(100.0), 0.5))
        .unwrap();
    // s0 = C0 / P0 = 7880 / 2000 = 3.94.
    assert!(close(check.static_safety, 3.94), "{check:?}");
    // L10 = (C / P)^3 = 7^3 = 343 million revolutions = 343e6 / (100 · 60) h.
    let life = check.life.unwrap();
    assert!(close(life.million_revolutions, 343.0), "{life:?}");
    assert!(close(life.hours, 343.0e6 / 6_000.0), "{life:?}");
    assert!(check.findings.is_empty(), "{check:?}");

    // Without a speed there is no life, only the static safety.
    let standing = (ucp205().check(revolute(), &duty(2_000.0, 0.0, None, 0.0))).unwrap();
    assert!(close(standing.static_safety, 3.94));
    assert_eq!(standing.life, None);
}

#[test]
fn an_axial_load_counts_with_the_bearing_s_factors() {
    // P0 = 1000 + 0.5 · 500 = 1250 N, s0 = 7880 / 1250 = 6.304;
    // P = 1000 + 1.6 · 500 = 1800 N, L10 = (14000 / 1800)^3 ≈ 470.48 million revolutions.
    let check = (ucp205().check(revolute(), &duty(-1_000.0, -500.0, Some(-60.0), 0.0))).unwrap();
    assert!(close(check.static_safety, 6.304), "{check:?}");
    let life = check.life.unwrap();
    assert!(close(
        life.million_revolutions,
        (14_000.0_f64 / 1_800.0).powi(3)
    ));
    assert!(close(
        life.hours,
        life.million_revolutions * 1.0e6 / 3_600.0
    ));
}

#[test]
fn a_roller_bearing_lives_by_the_ten_thirds_power() {
    let roller = JointBearing {
        designation: "22208 E".into(),
        kind: BearingKind::Roller,
        dynamic_load_rating_n: 50_000.0,
        static_load_rating_n: 60_000.0,
        permissible_tilt_deg: 1.5,
        axial_factor: 0.0,
        static_axial_factor: 0.0,
    };
    // L10 = 10^(10/3) ≈ 2154.43 million revolutions; s0 = 60000 / 5000 = 12.
    let check = (roller.check(revolute(), &duty(5_000.0, 0.0, Some(1_000.0), 0.0))).unwrap();
    assert!(close(check.static_safety, 12.0));
    let life = check.life.unwrap();
    assert!(close(life.million_revolutions, 10.0_f64.powf(10.0 / 3.0)));
    assert!((life.million_revolutions - 2_154.43).abs() < 0.01);
}

#[test]
fn a_joint_tilted_beyond_what_the_bearing_allows_is_reported() {
    // „Ložisko je preklopené nad dovolený náklon“: 2.5° on a ±2° pillow block.
    let check = (ucp205().check(revolute(), &duty(2_000.0, 0.0, Some(100.0), -2.5))).unwrap();
    assert_eq!(
        check.findings,
        vec![BearingFinding::TiltedBeyondPermissible {
            tilt_deg: 2.5,
            permissible_deg: 2.0,
        }]
    );
    assert_eq!(
        check.findings[0].to_string(),
        "the bearing is tilted 2.5° beyond its permissible 2°"
    );
    // Exactly at the limit is still allowed; a deep groove ball bearing allows only 0.1°.
    let at_limit = (ucp205().check(revolute(), &duty(2_000.0, 0.0, None, 2.0))).unwrap();
    assert!(at_limit.findings.is_empty());
    let deep_groove = JointBearing {
        designation: "6205".into(),
        permissible_tilt_deg: 0.1,
        ..ucp205()
    };
    let tilted = (deep_groove.check(revolute(), &duty(2_000.0, 0.0, None, 0.5))).unwrap();
    assert_eq!(tilted.findings.len(), 1);
}

#[test]
fn a_joint_with_a_bearing_round_trips_in_format_134() {
    let without = spreader(None);
    let mut document = spreader(None);
    set(&mut document, BRUSH_SHAFT, Some(ucp205())).unwrap();
    let committed = document.current();
    assert_ne!(
        committed.canonical_digest(),
        without.current().canonical_digest()
    );

    let saved = persistence::save(&committed);
    // A Kečup that writes 133 would drop the bearing, so it must refuse the file.
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 134);
    let reopened = persistence::load(&saved).unwrap().snapshot();
    assert_eq!(reopened.canonical_digest(), committed.canonical_digest());
    assert_eq!(
        encode_semantic_state(&reopened).complete(),
        encode_semantic_state(&committed).complete()
    );
    assert_eq!(
        reopened.assembly_joint(BRUSH_SHAFT).unwrap().bearing(),
        Some(&ucp205())
    );

    // Removing it gives back the joint without it and the older format; undo restores it.
    set(&mut document, BRUSH_SHAFT, None).unwrap();
    assert_eq!(
        document.current().assembly_joint(BRUSH_SHAFT),
        without.current().assembly_joint(BRUSH_SHAFT)
    );
    assert_eq!(
        persistence::save(&document.current())[10..12],
        persistence::save(&without.current())[10..12]
    );
    document.undo().unwrap();
    assert_eq!(
        document
            .current()
            .assembly_joint(BRUSH_SHAFT)
            .unwrap()
            .bearing(),
        Some(&ucp205())
    );
}

#[test]
fn a_document_without_bearings_saves_as_before() {
    let bytes = persistence::save(&spreader(None).current());
    assert!(u16::from_le_bytes([bytes[10], bytes[11]]) < 134);
    let field = b"bearing";
    assert!(!bytes.windows(field.len()).any(|window| window == field));
}

#[test]
fn impossible_bearings_are_refused() {
    let invalid = [
        JointBearing {
            designation: " ".into(),
            ..ucp205()
        },
        JointBearing {
            dynamic_load_rating_n: 0.0,
            ..ucp205()
        },
        JointBearing {
            static_load_rating_n: f64::NAN,
            ..ucp205()
        },
        JointBearing {
            permissible_tilt_deg: -1.0,
            ..ucp205()
        },
        JointBearing {
            permissible_tilt_deg: 91.0,
            ..ucp205()
        },
        JointBearing {
            axial_factor: f64::INFINITY,
            ..ucp205()
        },
        JointBearing {
            static_axial_factor: -0.5,
            ..ucp205()
        },
    ];
    for bearing in invalid {
        let mut document = spreader(None);
        assert_eq!(
            set(&mut document, BRUSH_SHAFT, Some(bearing.clone())),
            Err(CanonicalError::InvalidAssemblyJoint(BRUSH_SHAFT)),
            "{bearing:?}"
        );
    }
    // Only a revolute joint takes a bearing: not the gate's slide.
    let mut document = spreader(None);
    assert_eq!(
        set(&mut document, GATE_SLIDE, Some(ucp205())),
        Err(CanonicalError::InvalidAssemblyJoint(GATE_SLIDE))
    );
    assert_eq!(
        ucp205().check(prismatic(), &duty(1.0, 0.0, None, 0.0)),
        None
    );
    // A brush shaft with a bearing cannot become a slide.
    let mut document = spreader(Some(ucp205()));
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
    // A duty that is not a number gives no answer.
    assert_eq!(
        ucp205().check(revolute(), &duty(f64::NAN, 0.0, None, 0.0)),
        None
    );
    assert_eq!(
        set(&mut document, AssemblyJointId(999), None),
        Err(CanonicalError::AssemblyJointNotFound(AssemblyJointId(999)))
    );
}
