use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind, AssemblyMotionDriver,
    AssemblyMotionStudy, AssemblyMotionStudyId, sample_assembly_motion_study,
    solve_assembly_joint_kinematics,
};
use ketchup_model::assembly_spring::{
    AssemblySpring, AssemblySpringCharacteristic, AssemblySpringEnd, AssemblySpringId,
    AssemblySpringInstallation,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, OccurrenceId,
    Transform,
};
use ketchup_model::drive_tensioner::{
    AssemblyTensioner, AssemblyTensionerInput, IdlerSide, TensionerField, TensionerIdler,
    TensionerMotion, TensionerProblem, TensionerSpring, TensionerTravel, TravelEnd,
    tensioner_over_motion, tensioner_state_in_pose,
};
use ketchup_model::flexible_drive::{FlexibleDrive, FlexibleDriveLength, FlexibleDriveVerdict};
use ketchup_model::mechanical_coupling::{
    AssemblyMotionCoupling, AssemblyMotionCouplingId, AssemblyTransmissionKind,
};
use ketchup_model::{persistence, state_view::encode_semantic_state};
use std::f64::consts::PI;

const DEFINITION: DefinitionId = DefinitionId(1);
const DRIVER: AssemblyJointId = AssemblyJointId(101);
const DRIVEN: AssemblyJointId = AssemblyJointId(102);
const SLIDE: AssemblyJointId = AssemblyJointId(103);
const COUPLING: AssemblyMotionCouplingId = AssemblyMotionCouplingId(201);
const SPRING: AssemblySpringId = AssemblySpringId(401);
const STUDY: AssemblyMotionStudyId = AssemblyMotionStudyId(301);
/// 08B roller chain.
const PITCH_MM: f64 = 12.7;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

fn chain_18_18() -> AssemblyTransmissionKind {
    AssemblyTransmissionKind::Chain {
        input_sprocket_teeth: 18,
        output_sprocket_teeth: 18,
    }
}

/// 82 links of 08B: 1041.4 mm, 12.8 mm more than two 18-tooth sprockets 400 mm apart need.
fn chain_drive() -> FlexibleDrive {
    FlexibleDrive {
        length: FlexibleDriveLength::ChainLinks {
            pitch_mm: PITCH_MM,
            links: 82,
        },
        installed_centre_distance_mm: 400.0,
        allowed_sag_mm: 8.0,
        allowed_tension_n: 1_800.0,
    }
}

/// The pitch radius of an 18-tooth 08B sprocket, 12.7 / (2 sin 10°).
fn pitch_radius() -> f64 {
    PITCH_MM / (2.0 * (PI / 18.0).sin())
}

/// An 18-tooth idler sprocket over the middle of the slack span, sliding straight down
/// onto it: at a travel of 0 it just touches the span, which runs at the height of the
/// pitch radius r above the line of centres.
fn sliding_idler(max_travel_mm: f64, spring: Option<TensionerSpring>) -> AssemblyTensioner {
    AssemblyTensioner {
        motion: TensionerMotion::Sliding {
            start_mm: [200.0, 2.0 * pitch_radius()],
            direction: [0.0, -1.0],
        },
        idler: TensionerIdler::Sprocket { teeth: 18 },
        side: IdlerSide::Outside,
        min_travel: 0.0,
        max_travel: max_travel_mm,
        set_travel: 0.0,
        spring,
    }
}

fn locked_at(travel_mm: f64) -> AssemblyTensioner {
    AssemblyTensioner {
        set_travel: travel_mm,
        ..sliding_idler(60.0, None)
    }
}

/// 2 N/mm, 120 mm free, 110 mm long with the idler at a travel of 0 and 1 mm shorter for
/// every millimetre the idler travels: it pushes with 20 + 2 t N at a travel of t mm.
fn tensioner_spring() -> AssemblySpring {
    AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(OccurrenceId(20), [0.0, 0.0, 0.0]),
        AssemblySpringEnd::on_occurrence(OccurrenceId(24), [0.0, 0.0, 0.0]),
        AssemblySpringCharacteristic {
            stiffness_n_per_mm: 2.0,
            free_length_mm: 120.0,
            allowed_compression_mm: 80.0,
            allowed_extension_mm: 0.0,
        },
        AssemblySpringInstallation::InstalledLengthMm(110.0),
    )
}

fn spring_link() -> TensionerSpring {
    TensionerSpring {
        spring_id: SPRING,
        shortening_per_travel_mm: 1.0,
    }
}

/// The loop with the idler centred `idler_height` above the middle of the line of centres
/// of two equal sprockets `centre_distance` apart, worked out by hand: by symmetry the
/// loop is the lower span, two equal spans from each sprocket to the idler and three arcs.
/// The span from the output sprocket to the idler is the inner tangent of two circles of
/// radius r whose centres are D apart: √(D² − (2r)²). Its tangent point on the sprocket
/// lies at the angle φ − acos(2r / D) from the sprocket's centre, φ being the direction
/// from the sprocket to the idler; the chain wraps the sprocket from straight down (−90°)
/// round to that angle, and the idler between the two mirror-image tangent points.
fn hand_loop(centre_distance: f64, idler_height: f64) -> (f64, f64) {
    let r = pitch_radius();
    let half = centre_distance / 2.0;
    let d = half.hypot(idler_height);
    let span = (d * d - 4.0 * r * r).sqrt();
    let phi = idler_height.atan2(-half);
    let leave = phi - (2.0 * r / d).acos();
    let sprocket_wrap = leave + PI / 2.0;
    // The chain meets the idler at leave + 180° and leaves it at the mirror image about
    // straight down (270°).
    let idler_wrap = 2.0 * (leave - PI / 2.0);
    let turn = 18.0 * PITCH_MM;
    let length = centre_distance
        + 2.0 * span
        + 2.0 * turn * sprocket_wrap / (2.0 * PI)
        + turn * idler_wrap / (2.0 * PI);
    (length, span)
}

#[test]
fn a_locked_idler_lengthens_the_slack_span_by_the_hand_worked_loop() {
    // With the idler pressed down by its own pitch radius (its centre at the span's
    // height r = 36.568 mm): D = √(200² + r²) = 203.316 mm, each span to the idler
    // √(D² − (2r)²) = 189.706 mm, the sprockets wrap 190.721° each and the idler 21.443°,
    // so the loop is 400 + 2 · 189.706 + 2 · 228.6 · 190.721/360 + 228.6 · 21.443/360 =
    // 1035.244 mm. 82 links leave 6.156 mm, which sags √(3 · 189.706 · 6.156 / 8) = 20.93 mm
    // over the longer span beside the idler.
    let r = pitch_radius();
    let (hand, span) = hand_loop(400.0, r);
    close(hand, 1035.244, 1.0e-3);
    close(span, 189.706, 1.0e-3);

    let state = locked_at(r)
        .state_at(&chain_drive(), chain_18_18(), 400.0, None)
        .unwrap();
    assert!(state.idler_in_contact);
    close(state.travel, r, 1.0e-12);
    close(state.drive.required_length_mm, hand, 1.0e-9);
    close(state.drive.excess_length_mm, 1041.4 - hand, 1.0e-9);
    close(state.drive.span_mm, span, 1.0e-9);
    close(state.drive.sag_mm, 20.93, 1.0e-2);
    assert_eq!(state.drive.verdict, FlexibleDriveVerdict::TooSlack);
    assert_eq!(state.stop, None);
    assert_eq!(state.spring, None);

    // A pivoting arm of 60 mm from (140, r) at 0° puts the idler in the same place.
    let pivoting = AssemblyTensioner {
        motion: TensionerMotion::Pivoting {
            pivot_mm: [140.0, r],
            arm_mm: 60.0,
        },
        min_travel: -30.0,
        max_travel: 30.0,
        ..locked_at(0.0)
    };
    let state = pivoting
        .state_at(&chain_drive(), chain_18_18(), 400.0, None)
        .unwrap();
    close(state.drive.required_length_mm, hand, 1.0e-9);

    // Clear of the span the idler changes nothing: the two-sprocket loop of 1028.6 mm.
    let clear = locked_at(0.0)
        .state_at(&chain_drive(), chain_18_18(), 400.0, None)
        .unwrap();
    assert!(!clear.idler_in_contact);
    close(clear.drive.required_length_mm, 1028.6, 1.0e-9);
}

#[test]
fn a_spring_loaded_idler_takes_up_the_slack_and_reports_its_spring_force() {
    // The idler moves down until the 82 links are taut: 50.586 mm, where the hand-worked
    // loop with the idler centred 2r − 50.586 = 22.550 mm high is 1041.4 mm. The spring is
    // then 110 − 50.586 = 59.414 mm long and pushes with 2 · (120 − 59.414) = 121.17 N.
    let spring = tensioner_spring();
    let state = sliding_idler(60.0, Some(spring_link()))
        .state_at(&chain_drive(), chain_18_18(), 400.0, Some(&spring))
        .unwrap();
    close(state.travel, 50.586, 1.0e-3);
    close(
        hand_loop(400.0, 2.0 * pitch_radius() - state.travel).0,
        1041.4,
        1.0e-6,
    );
    close(state.drive.excess_length_mm, 0.0, 1.0e-6);
    assert_eq!(state.drive.verdict, FlexibleDriveVerdict::Fits);
    assert_eq!(state.stop, None);
    let force = state.spring.unwrap();
    close(force.length_mm, 110.0 - state.travel, 1.0e-12);
    close(force.force_n, 20.0 + 2.0 * state.travel, 1.0e-9);
    close(force.force_n, 121.17, 1.0e-2);
    assert!(force.within_allowed_travel);

    // With only 40 mm of travel the idler stops short: at 40 mm the hand-worked loop leaves
    // the slack it cannot take up, and it lacks 10.586 mm of travel.
    let state = sliding_idler(40.0, Some(spring_link()))
        .state_at(&chain_drive(), chain_18_18(), 400.0, Some(&spring))
        .unwrap();
    close(state.travel, 40.0, 1.0e-12);
    let left = 1041.4 - hand_loop(400.0, 2.0 * pitch_radius() - 40.0).0;
    close(state.drive.excess_length_mm, left, 1.0e-9);
    let stop = state.stop.unwrap();
    assert_eq!(stop.end, TravelEnd::Max);
    close(stop.excess_length_mm, left, 1.0e-9);
    let Some(TensionerTravel::Millimetres(missing)) = stop.missing_travel else {
        panic!("a sliding idler lacks millimetres: {stop:?}");
    };
    close(missing, 10.586, 1.0e-3);
    assert!(
        stop.to_string().starts_with(
            "the tensioner is at its stop: it lacks 10.586 mm of travel to take up the last"
        ),
        "{stop}"
    );
    close(state.spring.unwrap().force_n, 100.0, 1.0e-9);
}

#[test]
fn a_tensioner_with_values_missing_names_every_one_of_them() {
    use TensionerField::{Idler, MaxTravel, MinTravel, Motion, SetTravel, Side, Spring};
    use TensionerProblem::{
        IdlerDoesNotMatchTransmission, Invalid, Missing, SetTravelOutsideTravel, TravelOutOfOrder,
    };

    let error = AssemblyTensionerInput::default()
        .build(chain_18_18())
        .unwrap_err();
    assert_eq!(
        error.problems,
        [
            Missing(Motion),
            Missing(Idler),
            Missing(Side),
            Missing(MinTravel),
            Missing(MaxTravel),
            Missing(SetTravel)
        ]
    );
    assert_eq!(
        error.to_string(),
        "the tensioner cannot be built: the idler's slide or pivot is missing; the idler \
         wheel is missing; the side of the loop the idler runs on is missing; the shortest \
         travel is missing; the longest travel is missing; the set travel is missing"
    );

    // A pulley on a chain, a travel backwards and a spring that does not shorten.
    let error = AssemblyTensionerInput {
        idler: Some(TensionerIdler::Pulley {
            pitch_diameter_mm: 60.0,
        }),
        min_travel: Some(20.0),
        max_travel: Some(10.0),
        set_travel: Some(15.0),
        spring: Some(TensionerSpring {
            shortening_per_travel_mm: 0.0,
            ..spring_link()
        }),
        ..AssemblyTensionerInput::from(sliding_idler(60.0, None))
    }
    .build(chain_18_18())
    .unwrap_err();
    assert_eq!(
        error.problems,
        [
            Invalid(Spring),
            TravelOutOfOrder,
            IdlerDoesNotMatchTransmission
        ]
    );

    // The set travel outside the travel.
    let error = AssemblyTensionerInput {
        set_travel: Some(70.0),
        ..AssemblyTensionerInput::from(sliding_idler(60.0, None))
    }
    .build(chain_18_18())
    .unwrap_err();
    assert_eq!(error.problems, [SetTravelOutsideTravel]);

    // Everything given builds the tensioner.
    assert_eq!(
        AssemblyTensionerInput::from(sliding_idler(60.0, Some(spring_link()))).build(chain_18_18()),
        Ok(sliding_idler(60.0, Some(spring_link())))
    );
}

/// A frame with the driving sprocket, a motor plate on a slide along x carrying the
/// driven sprocket 400 mm away, and a tensioner arm on the frame held by a spring. The
/// study moves the plate `slide_end_mm` out.
fn slide_study(slide_end_mm: f64, tensioner: AssemblyTensioner) -> DocumentStore {
    let revolute = |pivot| AssemblyJointKind::Revolute {
        axis: AssemblyJointAxis::new([0.0, 0.0, 1.0], pivot),
        limits: None,
        position_degrees: 0.0,
    };
    let occurrence = |id: u64, name: &str| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DEFINITION,
        name: name.into(),
        transform: Transform::from_translation(50.0, 20.0, 0.0).unwrap(),
        parent: None,
        tags: Default::default(),
        visible: true,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Chain drive".into(),
            },
            occurrence(20, "frame"),
            occurrence(21, "driving sprocket"),
            occurrence(22, "motor plate"),
            occurrence(23, "driven sprocket"),
            occurrence(24, "tensioner arm"),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                DRIVER,
                OccurrenceId(20),
                OccurrenceId(21),
                revolute([0.0, 0.0, 0.0]),
            )),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                SLIDE,
                OccurrenceId(20),
                OccurrenceId(22),
                AssemblyJointKind::Prismatic {
                    axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
                    limits: None,
                    position_mm: 0.0,
                },
            )),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                DRIVEN,
                OccurrenceId(22),
                OccurrenceId(23),
                revolute([400.0, 0.0, 0.0]),
            )),
            CanonicalCommand::CreateAssemblySpring(tensioner_spring()),
            CanonicalCommand::CreateAssemblyMotionCoupling(
                AssemblyMotionCoupling::new(COUPLING, DRIVER, DRIVEN, 0.0, 0.0, chain_18_18())
                    .with_flexible_drive(chain_drive())
                    .with_tensioner(tensioner),
            ),
            CanonicalCommand::CreateAssemblyMotionStudy(AssemblyMotionStudy::new(
                STUDY,
                "move the motor plate",
                vec![AssemblyMotionDriver::new(SLIDE, slide_end_mm)],
            )),
        ]))
        .unwrap();
    document
}

#[test]
fn the_tensioner_is_checked_in_every_pose_of_a_motion_study() {
    // The plate slides 10 mm out in 0.2 mm steps, which shortens the slack by 2x mm at a
    // slide of x mm. The spring-loaded idler follows: from 50.586 mm at the start back to
    // 0 at 6.4 mm, where the chain is taut without it. Beyond that the idler sits on its
    // stop clear of the chain and the chain is too short.
    let tensioner = sliding_idler(60.0, Some(spring_link()));
    let snapshot = slide_study(10.0, tensioner).current();
    let spring = tensioner_spring();
    let path = sample_assembly_motion_study(&snapshot, STUDY, 50).unwrap();
    let motion = tensioner_over_motion(&snapshot, &path, COUPLING).unwrap();
    assert_eq!(motion.samples().len(), 51);
    let mut previous_travel = f64::INFINITY;
    for (index, sample) in motion.samples().iter().enumerate() {
        let slide = 0.2 * index as f64;
        let centre = 400.0 + slide;
        let measured = sample.state.drive.centre_distance_mm;
        close(measured, centre, 1.0e-9);
        // The pose gives the same state as the tensioner at that centre distance.
        assert_eq!(
            Some(sample.state),
            tensioner.state_at(&chain_drive(), chain_18_18(), measured, Some(&spring)),
            "at a slide of {slide} mm"
        );
        let force = sample.state.spring.unwrap();
        close(force.force_n, 20.0 + 2.0 * sample.state.travel, 1.0e-9);
        match index {
            0..=31 => {
                assert!(sample.state.travel < previous_travel);
                assert!(sample.state.travel > 0.0);
                close(sample.state.drive.excess_length_mm, 0.0, 1.0e-6);
                assert_eq!(sample.state.drive.verdict, FlexibleDriveVerdict::Fits);
                assert_eq!(sample.state.stop, None);
            }
            32 => {
                assert_eq!(sample.state.travel, 0.0);
                assert_eq!(sample.state.stop, None);
            }
            _ => {
                assert_eq!(sample.state.travel, 0.0);
                let stop = sample.state.stop.unwrap();
                assert_eq!(stop.end, TravelEnd::Min);
                close(stop.excess_length_mm, 12.8 - 2.0 * slide, 1.0e-9);
                assert_eq!(stop.missing_travel, None);
                assert_eq!(sample.state.drive.verdict, FlexibleDriveVerdict::TooShort);
            }
        }
        previous_travel = sample.state.travel;
    }
    close(motion.samples()[0].state.travel, 50.586, 1.0e-3);
    assert_eq!(motion.verdict(), FlexibleDriveVerdict::TooShort);
    close(motion.first_stop().unwrap().progress, 33.0 / 50.0, 1.0e-12);

    // One pose on its own gives the same answer.
    let pose = solve_assembly_joint_kinematics(&snapshot).unwrap();
    assert_eq!(
        tensioner_state_in_pose(&snapshot, &pose, COUPLING).unwrap(),
        motion.samples()[0].state
    );

    // A locked idler does not follow: set at 50 mm it leaves 0.297 mm slack at the start
    // and is too short once the plate has moved 0.2 mm.
    let snapshot = slide_study(10.0, locked_at(50.0)).current();
    let path = sample_assembly_motion_study(&snapshot, STUDY, 50).unwrap();
    let motion = tensioner_over_motion(&snapshot, &path, COUPLING).unwrap();
    close(
        motion.samples()[0].state.drive.excess_length_mm,
        0.297,
        1.0e-3,
    );
    assert_eq!(
        motion.samples()[0].state.drive.verdict,
        FlexibleDriveVerdict::Fits
    );
    assert!(motion.samples()[1..].iter().all(|sample| {
        sample.state.travel == 50.0
            && sample.state.drive.verdict == FlexibleDriveVerdict::TooShort
            && sample.state.spring.is_none()
    }));
}

#[test]
fn a_tensioner_round_trips_and_keeps_its_spring_from_being_deleted() {
    let mut document = slide_study(10.0, sliding_idler(60.0, Some(spring_link())));
    let committed = document.current();
    let state = encode_semantic_state(&committed);
    assert!(state.complete().contains("tensioner"));
    let reopened = persistence::load(&persistence::save(&committed)).unwrap();
    assert_eq!(reopened.source_schema(), persistence::CURRENT_SCHEMA);
    assert_eq!(
        reopened.snapshot().canonical_digest(),
        committed.canonical_digest()
    );
    assert_eq!(
        reopened
            .snapshot()
            .assembly_motion_coupling(COUPLING)
            .unwrap()
            .tensioner(),
        Some(sliding_idler(60.0, Some(spring_link())))
    );

    let coupling = || {
        AssemblyMotionCoupling::new(COUPLING, DRIVER, DRIVEN, 0.0, 0.0, chain_18_18())
            .with_flexible_drive(chain_drive())
    };
    // Without the tensioner the digest differs.
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpdateAssemblyMotionCoupling(coupling()),
        ]))
        .unwrap();
    assert_ne!(
        document.current().canonical_digest(),
        committed.canonical_digest()
    );
    let before = document.current().canonical_digest();

    let refused = [
        // A tensioner without a belt or chain loop.
        (
            AssemblyMotionCoupling::new(COUPLING, DRIVER, DRIVEN, 0.0, 0.0, chain_18_18())
                .with_tensioner(sliding_idler(60.0, None)),
            CanonicalError::InvalidAssemblyMotionCoupling(COUPLING),
        ),
        // A pulley on a chain.
        (
            coupling().with_tensioner(AssemblyTensioner {
                idler: TensionerIdler::Pulley {
                    pitch_diameter_mm: 60.0,
                },
                ..sliding_idler(60.0, None)
            }),
            CanonicalError::InvalidAssemblyMotionCoupling(COUPLING),
        ),
        // A spring that is not in the document.
        (
            coupling().with_tensioner(sliding_idler(
                60.0,
                Some(TensionerSpring {
                    spring_id: AssemblySpringId(999),
                    ..spring_link()
                }),
            )),
            CanonicalError::AssemblySpringNotFound(AssemblySpringId(999)),
        ),
    ];
    for (coupling, error) in refused {
        assert_eq!(
            document
                .apply_batch(&CommandBatch::new(vec![
                    CanonicalCommand::UpdateAssemblyMotionCoupling(coupling),
                ]))
                .map(|_| ()),
            Err(error)
        );
        assert_eq!(document.current().canonical_digest(), before);
    }

    // The spring the tensioner uses cannot be deleted on its own.
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpdateAssemblyMotionCoupling(
                coupling().with_tensioner(sliding_idler(60.0, Some(spring_link()))),
            ),
        ]))
        .unwrap();
    assert_eq!(
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::DeleteAssemblySpring { id: SPRING },
            ]))
            .map(|_| ()),
        Err(CanonicalError::AssemblySpringNotFound(SPRING))
    );
}
