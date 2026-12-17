use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind, AssemblyMotionDriver,
    AssemblyMotionStudy, AssemblyMotionStudyId, sample_assembly_motion_study,
    solve_assembly_joint_kinematics, solve_assembly_joint_kinematics_with_drivers,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, OccurrenceId,
    Transform,
};
use ketchup_model::flexible_drive::{
    FlexibleDrive, FlexibleDriveField, FlexibleDriveInput, FlexibleDriveLength,
    FlexibleDrivePoseError, FlexibleDriveProblem, FlexibleDriveVerdict, flexible_drive_over_motion,
    flexible_drive_state_in_pose,
};
use ketchup_model::mechanical_coupling::{
    AssemblyMotionCoupling, AssemblyMotionCouplingId, AssemblyTransmissionKind, GearMeshKind,
};
use ketchup_model::mechanism_catalogue::MechanismCatalogue;
use ketchup_model::{persistence, state_view::encode_semantic_state};
use std::f64::consts::PI;

const DEFINITION: DefinitionId = DefinitionId(1);
const ROOT: OccurrenceId = OccurrenceId(10);
const DRIVER: AssemblyJointId = AssemblyJointId(101);
const DRIVEN: AssemblyJointId = AssemblyJointId(102);
const COUPLING: AssemblyMotionCouplingId = AssemblyMotionCouplingId(201);
/// 08B roller chain.
const PITCH_MM: f64 = 12.7;

fn chain(input_sprocket_teeth: u32, output_sprocket_teeth: u32) -> AssemblyTransmissionKind {
    AssemblyTransmissionKind::Chain {
        input_sprocket_teeth,
        output_sprocket_teeth,
    }
}

fn chain_drive(links: u32, centre_distance_mm: f64) -> FlexibleDrive {
    FlexibleDrive {
        length: FlexibleDriveLength::ChainLinks {
            pitch_mm: PITCH_MM,
            links,
        },
        installed_centre_distance_mm: centre_distance_mm,
        allowed_sag_mm: 8.0,
        allowed_tension_n: 1_800.0,
    }
}

fn belt(input: f64, output: f64, crossed: bool) -> AssemblyTransmissionKind {
    AssemblyTransmissionKind::Belt {
        input_pitch_diameter_mm: input,
        output_pitch_diameter_mm: output,
        crossed,
    }
}

fn belt_drive(pitch_length_mm: f64, centre_distance_mm: f64) -> FlexibleDrive {
    FlexibleDrive {
        length: FlexibleDriveLength::BeltLength { pitch_length_mm },
        installed_centre_distance_mm: centre_distance_mm,
        allowed_sag_mm: 10.0,
        allowed_tension_n: 500.0,
    }
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

#[test]
fn a_chain_needs_the_catalogue_number_of_links_for_its_centre_distance() {
    // Unequal sprockets: the catalogue formula for the links a centre distance C needs,
    // L/p = 2C/p + (z1 + z2)/2 + ((z2 - z1)/2π)² · p/C.
    let (small, large, centre) = (15.0, 30.0, 400.0);
    let catalogue = 2.0 * centre / PITCH_MM
        + (small + large) / 2.0
        + ((large - small) / (2.0 * PI)).powi(2) * PITCH_MM / centre;
    let state = chain_drive(86, centre)
        .state_at(chain(15, 30), centre)
        .unwrap();
    close(state.required_length_mm / PITCH_MM, catalogue, 0.01);

    // Equal sprockets: two straight spans of C and half of each sprocket's z · p.
    let state = chain_drive(81, centre)
        .installed_state(chain(18, 18))
        .unwrap();
    close(
        state.required_length_mm,
        2.0 * centre + 18.0 * PITCH_MM,
        1.0e-9,
    );
    close(state.span_mm, centre, 1.0e-9);
}

#[test]
fn a_catalogue_chain_needs_the_hand_counted_links_between_two_sprockets() {
    // 08B-1 (ISO 606) from the mechanism catalogue on sprockets of 18 and 36 teeth, 500 mm
    // apart. By hand: pitch radii 12.7 / (2 sin 10°) = 36.568 mm and 12.7 / (2 sin 5°) =
    // 72.858 mm, wrap angle offset asin(36.290 / 500) = 0.072644 rad, span
    // √(500² − 36.290²) = 498.681 mm, so the loop is 2 · 498.681 + 36 · 12.7 · 0.523123 +
    // 18 · 12.7 · 0.476877 = 1345.549 mm = 105.949 links. 106 links then leave 0.651 mm,
    // which sags √(3 · 498.681 · 0.651 / 8) = 11.04 mm.
    let catalogue = MechanismCatalogue::standard().unwrap();
    let chain_08b = catalogue.roller_chain("08B-1").unwrap();
    let drive = FlexibleDrive {
        length: FlexibleDriveLength::catalogue_chain(chain_08b, 106),
        installed_centre_distance_mm: 500.0,
        allowed_sag_mm: 10.0,
        allowed_tension_n: 1_800.0,
    };
    assert_eq!(
        drive.length,
        FlexibleDriveLength::ChainLinks {
            pitch_mm: 12.7,
            links: 106
        }
    );
    let state = drive.installed_state(chain(18, 36)).unwrap();
    close(state.required_length_mm, 1345.549, 1.0e-3);
    close(state.required_length_mm / PITCH_MM, 105.949, 1.0e-3);
    close(state.span_mm, 498.681, 1.0e-3);
    close(state.excess_length_mm, 0.651, 1.0e-3);
    close(state.sag_mm, 11.04, 1.0e-2);
    // 2 % of the span is about 10 mm: one link too many.
    assert_eq!(state.verdict, FlexibleDriveVerdict::TooSlack);
    let looser_limit = FlexibleDrive {
        allowed_sag_mm: 12.0,
        ..drive
    };
    assert_eq!(
        looser_limit.installed_state(chain(18, 36)).unwrap().verdict,
        FlexibleDriveVerdict::Fits
    );
}

#[test]
fn a_drive_with_values_missing_names_every_one_of_them() {
    use FlexibleDriveField::{AllowedSag, AllowedTension, InstalledCentreDistance, Length};
    use FlexibleDriveProblem::{DoesNotMatchTransmission, Invalid, Missing, WheelsOverlap};

    let error = FlexibleDriveInput::default()
        .build(chain(18, 18))
        .unwrap_err();
    assert_eq!(
        error.problems,
        [
            Missing(Length),
            Missing(InstalledCentreDistance),
            Missing(AllowedSag),
            Missing(AllowedTension)
        ]
    );
    assert_eq!(
        error.to_string(),
        "the belt or chain drive cannot be built: the chain pitch and links or the belt \
         length is missing; the installed centre distance is missing; the allowed sag is \
         missing; the allowed tension is missing"
    );

    // A chain on a belt coupling with a zero sag and no centre distance or tension.
    let error = FlexibleDriveInput {
        length: Some(FlexibleDriveLength::ChainLinks {
            pitch_mm: PITCH_MM,
            links: 81,
        }),
        allowed_sag_mm: Some(0.0),
        ..FlexibleDriveInput::default()
    }
    .build(belt(100.0, 50.0, false))
    .unwrap_err();
    assert_eq!(
        error.problems,
        [
            Missing(InstalledCentreDistance),
            Invalid(AllowedSag),
            Missing(AllowedTension),
            DoesNotMatchTransmission
        ]
    );

    // Sprockets of 73 mm 50 mm apart overlap.
    let overlapping = FlexibleDriveInput::from(chain_drive(81, 50.0));
    assert_eq!(
        overlapping.build(chain(18, 18)).unwrap_err().problems,
        [WheelsOverlap]
    );
    assert_eq!(
        chain_drive(81, 50.0).problems_for(chain(18, 18)),
        [WheelsOverlap]
    );

    // Everything given builds the drive.
    assert_eq!(
        FlexibleDriveInput::from(chain_drive(81, 400.0)).build(chain(18, 18)),
        Ok(chain_drive(81, 400.0))
    );
}

#[test]
fn the_slack_span_sags_by_the_excess_length_and_a_longer_centre_distance_takes_it_up() {
    let transmission = chain(18, 18);
    // 81 links are 0.1 mm longer than the 1028.6 mm the sprockets need at 400 mm: the
    // slack span of 400 mm sags √(3 · 400 · 0.1 / 8) = √15 mm.
    let fitted = chain_drive(81, 400.0)
        .installed_state(transmission)
        .unwrap();
    close(fitted.excess_length_mm, 0.1, 1.0e-9);
    close(fitted.sag_mm, 15.0_f64.sqrt(), 1.0e-6);
    assert_eq!(fitted.verdict, FlexibleDriveVerdict::Fits);

    // One link fewer is 12.6 mm too short.
    let short = chain_drive(80, 400.0)
        .installed_state(transmission)
        .unwrap();
    close(short.excess_length_mm, -12.6, 1.0e-9);
    assert_eq!(short.sag_mm, 0.0);
    assert_eq!(short.verdict, FlexibleDriveVerdict::TooShort);

    // One link more sags √1920 ≈ 43.8 mm, more than the 8 mm allowed.
    let slack = chain_drive(82, 400.0);
    let loose = slack.installed_state(transmission).unwrap();
    close(loose.sag_mm, 1920.0_f64.sqrt(), 1.0e-6);
    assert_eq!(loose.verdict, FlexibleDriveVerdict::TooSlack);

    // Moving the shafts 6.4 mm apart takes up the whole extra link.
    let tensioned = slack.state_at(transmission, 406.4).unwrap();
    close(tensioned.excess_length_mm, 0.0, 1.0e-9);
    assert_eq!(tensioned.verdict, FlexibleDriveVerdict::Fits);
    let between = slack.state_at(transmission, 405.0).unwrap();
    assert!(between.sag_mm < loose.sag_mm && between.sag_mm > tensioned.sag_mm);
}

#[test]
fn a_belt_needs_the_textbook_length_open_and_crossed() {
    let (large, small, centre) = (100.0_f64, 50.0_f64, 300.0_f64);
    let open_angle = ((large - small) / (2.0 * centre)).asin();
    let open = 2.0 * (centre.powi(2) - ((large - small) / 2.0).powi(2)).sqrt()
        + PI * (large + small) / 2.0
        + open_angle * (large - small);
    let state = belt_drive(840.0, centre)
        .installed_state(belt(small, large, false))
        .unwrap();
    close(state.required_length_mm, open, 1.0e-9);
    close(state.excess_length_mm, 840.0 - open, 1.0e-9);

    let crossed_angle = ((large + small) / (2.0 * centre)).asin();
    let crossed = 2.0 * (centre.powi(2) - ((large + small) / 2.0).powi(2)).sqrt()
        + (large + small) * (PI / 2.0 + crossed_angle);
    let state = belt_drive(900.0, centre)
        .installed_state(belt(large, small, true))
        .unwrap();
    close(state.required_length_mm, crossed, 1.0e-9);

    // Pulleys that would overlap have no state.
    assert!(
        belt_drive(900.0, centre)
            .state_at(belt(large, small, false), 75.0)
            .is_none()
    );
}

fn document_with(transmission: AssemblyTransmissionKind) -> DocumentStore {
    let revolute = || AssemblyJointKind::Revolute {
        axis: AssemblyJointAxis::new([0.0, 0.0, 1.0], [0.0, 0.0, 0.0]),
        limits: None,
        position_degrees: 0.0,
    };
    let occurrence = |id: u64| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DEFINITION,
        name: format!("shaft-{id}"),
        transform: Transform::from_translation(id as f64 * 10.0, 0.0, 0.0).unwrap(),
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
            occurrence(ROOT.0),
            occurrence(11),
            occurrence(12),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                DRIVER,
                ROOT,
                OccurrenceId(11),
                revolute(),
            )),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                DRIVEN,
                ROOT,
                OccurrenceId(12),
                revolute(),
            )),
            CanonicalCommand::CreateAssemblyMotionCoupling(AssemblyMotionCoupling::new(
                COUPLING,
                DRIVER,
                DRIVEN,
                0.0,
                0.0,
                transmission,
            )),
        ]))
        .unwrap();
    document
}

fn update(transmission: AssemblyTransmissionKind, drive: FlexibleDrive) -> CommandBatch {
    CommandBatch::new(vec![CanonicalCommand::UpdateAssemblyMotionCoupling(
        AssemblyMotionCoupling::new(COUPLING, DRIVER, DRIVEN, 0.0, 0.0, transmission)
            .with_flexible_drive(drive),
    )])
}

#[test]
fn a_chain_drive_round_trips_in_the_new_format_and_changes_the_digest() {
    let mut document = document_with(chain(15, 30));
    let ideal = document.current();
    let ideal_bytes = persistence::save(&ideal);
    assert_eq!(
        persistence::load(&ideal_bytes).unwrap().source_schema(),
        persistence::OLDEST_WRITTEN_SCHEMA
    );

    document
        .apply_batch(&update(chain(15, 30), chain_drive(86, 400.0)))
        .unwrap();
    let committed = document.current();
    assert_ne!(committed.canonical_digest(), ideal.canonical_digest());
    let state = encode_semantic_state(&committed);
    assert!(state.complete().contains("flexible_drive"));

    let reopened = persistence::load(&persistence::save(&committed)).unwrap();
    assert_eq!(reopened.source_schema(), persistence::CURRENT_SCHEMA);
    assert_eq!(
        reopened.snapshot().canonical_digest(),
        committed.canonical_digest()
    );
    assert_eq!(
        encode_semantic_state(&reopened.snapshot()).complete(),
        state.complete()
    );
    let coupling = reopened
        .snapshot()
        .assembly_motion_coupling(COUPLING)
        .unwrap()
        .clone();
    assert_eq!(coupling.flexible_drive(), Some(chain_drive(86, 400.0)));
}

#[test]
fn a_drive_that_does_not_fit_its_transmission_is_refused_atomically() {
    let mut document = document_with(chain(15, 30));
    let before = document.current().canonical_digest();
    let gears = AssemblyTransmissionKind::GearPair {
        input_teeth: 15,
        output_teeth: 30,
        mesh: GearMeshKind::External,
    };
    let refused = [
        // A belt length on a chain, and a chain on gears.
        update(chain(15, 30), belt_drive(1_000.0, 400.0)),
        update(gears, chain_drive(86, 400.0)),
        // Sprockets of 61 and 121.5 mm overlap 80 mm apart.
        update(chain(15, 30), chain_drive(86, 80.0)),
        update(
            chain(15, 30),
            FlexibleDrive {
                allowed_sag_mm: 0.0,
                ..chain_drive(86, 400.0)
            },
        ),
        update(
            chain(15, 30),
            FlexibleDrive {
                allowed_tension_n: f64::NAN,
                ..chain_drive(86, 400.0)
            },
        ),
        update(chain(15, 30), chain_drive(1, 400.0)),
    ];
    for batch in refused {
        assert!(matches!(
            document.apply_batch(&batch),
            Err(CanonicalError::InvalidAssemblyMotionCoupling(COUPLING))
        ));
        assert_eq!(document.current().canonical_digest(), before);
    }
}

const SLIDE: AssemblyJointId = AssemblyJointId(103);

/// A frame with the driving sprocket and a motor plate on a slide along x; the driven
/// sprocket's shaft sits on the plate 400 mm from the driving shaft. The coupling's drive
/// says nothing about the slide: its installed centre distance stays 400 mm.
fn slide_mounted_chain_drive(driven_shaft_direction: [f64; 3]) -> DocumentStore {
    let revolute = |direction, pivot| AssemblyJointKind::Revolute {
        axis: AssemblyJointAxis::new(direction, pivot),
        limits: None,
        position_degrees: 0.0,
    };
    let placed = Transform::from_translation(50.0, 20.0, 0.0).unwrap();
    let occurrence = |id: u64, name: &str| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DEFINITION,
        name: name.into(),
        transform: placed,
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
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                DRIVER,
                OccurrenceId(20),
                OccurrenceId(21),
                revolute([0.0, 0.0, 1.0], [0.0, 0.0, 0.0]),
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
                revolute(driven_shaft_direction, [400.0, 0.0, 0.0]),
            )),
            CanonicalCommand::CreateAssemblyMotionCoupling(
                AssemblyMotionCoupling::new(COUPLING, DRIVER, DRIVEN, 0.0, 0.0, chain(18, 18))
                    .with_flexible_drive(chain_drive(82, 400.0)),
            ),
        ]))
        .unwrap();
    document
}

#[test]
fn moving_a_shaft_on_its_slide_changes_how_the_chain_fits() {
    let snapshot = slide_mounted_chain_drive([0.0, 0.0, 1.0]).current();
    let at_slide = |position_mm: f64| {
        let pose = solve_assembly_joint_kinematics_with_drivers(
            &snapshot,
            &[AssemblyMotionDriver::new(SLIDE, position_mm)],
        )
        .unwrap();
        flexible_drive_state_in_pose(&snapshot, &pose, COUPLING)
    };

    // As placed, the shafts are 400 mm apart and 82 links sag √1920 ≈ 43.8 mm.
    let pose = solve_assembly_joint_kinematics(&snapshot).unwrap();
    let placed = flexible_drive_state_in_pose(&snapshot, &pose, COUPLING).unwrap();
    close(placed.centre_distance_mm, 400.0, 1.0e-9);
    close(placed.sag_mm, 1920.0_f64.sqrt(), 1.0e-6);
    assert_eq!(placed.verdict, FlexibleDriveVerdict::TooSlack);

    // Sliding the motor plate 6.4 mm out takes up the extra link.
    let tensioned = at_slide(6.4).unwrap();
    close(tensioned.centre_distance_mm, 406.4, 1.0e-9);
    close(tensioned.excess_length_mm, 0.0, 1.0e-9);
    assert_eq!(tensioned.verdict, FlexibleDriveVerdict::Fits);

    // 10 mm out the chain no longer reaches round the sprockets.
    let stretched = at_slide(10.0).unwrap();
    close(stretched.centre_distance_mm, 410.0, 1.0e-9);
    assert_eq!(stretched.verdict, FlexibleDriveVerdict::TooShort);

    // 350 mm in, the two 73 mm sprockets would overlap.
    assert!(matches!(
        at_slide(-350.0),
        Err(FlexibleDrivePoseError::WheelsOverlap { centre_distance_mm })
            if (centre_distance_mm - 50.0).abs() < 1.0e-9
    ));
}

#[test]
fn a_chain_between_shafts_out_of_parallel_has_no_centre_distance() {
    // 0.057° off parallel is within what a chain takes.
    let snapshot = slide_mounted_chain_drive([0.001, 0.0, 1.0]).current();
    let pose = solve_assembly_joint_kinematics(&snapshot).unwrap();
    let state = flexible_drive_state_in_pose(&snapshot, &pose, COUPLING).unwrap();
    close(state.centre_distance_mm, 400.0, 1.0e-3);

    // 0.57° is not.
    let snapshot = slide_mounted_chain_drive([0.01, 0.0, 1.0]).current();
    let pose = solve_assembly_joint_kinematics(&snapshot).unwrap();
    assert!(matches!(
        flexible_drive_state_in_pose(&snapshot, &pose, COUPLING),
        Err(FlexibleDrivePoseError::ShaftsNotParallel { angle_degrees })
            if (angle_degrees - 0.01_f64.atan().to_degrees()).abs() < 1.0e-6
    ));

    // A pose of an earlier revision is refused, not measured.
    let mut document = slide_mounted_chain_drive([0.0, 0.0, 1.0]);
    let stale = solve_assembly_joint_kinematics(&document.current()).unwrap();
    document
        .apply_batch(&update(chain(18, 18), chain_drive(81, 400.0)))
        .unwrap();
    assert_eq!(
        flexible_drive_state_in_pose(&document.current(), &stale, COUPLING),
        Err(FlexibleDrivePoseError::StalePose)
    );
}

const STUDY: AssemblyMotionStudyId = AssemblyMotionStudyId(301);

/// The slide-mounted chain drive with a motion study that moves the motor plate from 0 to
/// `slide_end_mm`.
fn slide_study(slide_end_mm: f64) -> DocumentStore {
    let mut document = slide_mounted_chain_drive([0.0, 0.0, 1.0]);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateAssemblyMotionStudy(AssemblyMotionStudy::new(
                STUDY,
                "tension the chain",
                vec![AssemblyMotionDriver::new(SLIDE, slide_end_mm)],
            )),
        ]))
        .unwrap();
    document
}

#[test]
fn the_chain_is_checked_in_every_pose_of_a_motion_study() {
    // The plate slides 10 mm out in 0.2 mm steps. 82 links on 18/18 sprockets leave
    // 12.8 − 2x mm at a slide of x mm: up to 6.0 mm the slack span sags more than the 8 mm
    // allowed (√(3 · 406 · 0.8 / 8) = 11.04 mm at 6.0), at 6.2 mm it sags 7.81 mm, at 6.4 mm
    // the chain is taut, and beyond it the chain is too short.
    let snapshot = slide_study(10.0).current();
    let path = sample_assembly_motion_study(&snapshot, STUDY, 50).unwrap();
    let motion = flexible_drive_over_motion(&snapshot, &path, COUPLING).unwrap();
    assert_eq!(motion.samples().len(), 51);
    for (index, sample) in motion.samples().iter().enumerate() {
        let slide = 0.2 * index as f64;
        close(sample.progress, index as f64 / 50.0, 1.0e-12);
        close(sample.state.centre_distance_mm, 400.0 + slide, 1.0e-9);
        close(sample.state.excess_length_mm, 12.8 - 2.0 * slide, 1.0e-9);
        let expected = match index {
            0..=30 => FlexibleDriveVerdict::TooSlack,
            31 | 32 => FlexibleDriveVerdict::Fits,
            _ => FlexibleDriveVerdict::TooShort,
        };
        assert_eq!(sample.state.verdict, expected, "at a slide of {slide} mm");
    }
    close(motion.samples()[31].state.sag_mm, 7.806, 1.0e-3);
    assert_eq!(motion.verdict(), FlexibleDriveVerdict::TooShort);
    let tightest = motion.tightest().unwrap();
    assert_eq!(tightest.progress, 1.0);
    close(tightest.state.excess_length_mm, -7.2, 1.0e-9);
    let loosest = motion.loosest().unwrap();
    assert_eq!(loosest.progress, 0.0);
    close(loosest.state.sag_mm, 1920.0_f64.sqrt(), 1.0e-6);

    // Stopping at 6.4 mm never makes the chain too short, but it starts too slack.
    let snapshot = slide_study(6.4).current();
    let path = sample_assembly_motion_study(&snapshot, STUDY, 32).unwrap();
    let motion = flexible_drive_over_motion(&snapshot, &path, COUPLING).unwrap();
    assert_eq!(motion.verdict(), FlexibleDriveVerdict::TooSlack);
    assert_eq!(
        motion.samples().last().unwrap().state.verdict,
        FlexibleDriveVerdict::Fits
    );
}

#[test]
fn a_motion_that_runs_the_sprockets_into_each_other_says_where() {
    // Sliding 350 mm in, the sprockets meet at the end of the study, not at its start.
    let snapshot = slide_study(-350.0).current();
    let path = sample_assembly_motion_study(&snapshot, STUDY, 4).unwrap();
    let error = flexible_drive_over_motion(&snapshot, &path, COUPLING).unwrap_err();
    assert_eq!(error.progress, 1.0);
    assert!(matches!(
        error.cause,
        FlexibleDrivePoseError::WheelsOverlap { centre_distance_mm }
            if (centre_distance_mm - 50.0).abs() < 1.0e-9
    ));
    assert!(error.to_string().starts_with("at 100.0 % of the motion: "));
}
