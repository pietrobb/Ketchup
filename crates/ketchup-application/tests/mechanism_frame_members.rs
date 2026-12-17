//! Frame members in the equilibrium model built from the document (mechanism checks C2):
//! a part declared as a member bends between the parts that hold its ends, with the
//! section read from its surface — the deflections hand-calculated here.

use ketchup_analysis::mechanism::{Outcome, SolveSettings};
use ketchup_application::frame_member::{MemberSection, member_section};
use ketchup_application::gravity_loads::{GravityLoads, PartWeight};
use ketchup_application::mechanism_workflow::{
    FrameMember, MechanismPlane, MechanismRejection, MechanismRequest, MemberModulusError,
    check_mechanism, member_modulus, planar_mechanism_from_document,
};
use ketchup_application::validation_rules::ValidationRules;
use ketchup_model::assembly_spring::{
    AssemblySpring, AssemblySpringCharacteristic, AssemblySpringEnd, AssemblySpringId,
    AssemblySpringInstallation,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, InstancePath, OccurrenceId,
    Snapshot, Transform,
};

const G: f64 = 9.80665;
const DEFINITION: DefinitionId = DefinitionId(1);
const POST: OccurrenceId = OccurrenceId(10);
const TIP: OccurrenceId = OccurrenceId(11);
const TUBE: OccurrenceId = OccurrenceId(12);
const BRACE: OccurrenceId = OccurrenceId(13);
/// Structural steel, N/mm².
const STEEL_E: f64 = 210_000.0;
/// 40×40×3 tube: A = 40² − 34² mm², I = (40⁴ − 34⁴)/12 mm⁴.
const AREA: f64 = 444.0;
const SECOND_MOMENT: f64 = 1_223_664.0 / 12.0;
const LENGTH: f64 = 1000.0;
/// 444 mm² × 1000 mm of steel at 7850 kg/m³.
const TUBE_MASS_KG: f64 = 3.4854;

const SIDE_VIEW: MechanismPlane = MechanismPlane {
    origin_mm: [0.0, 0.0, 0.0],
    along: [1.0, 0.0, 0.0],
    up: [0.0, 0.0, 1.0],
};

/// The closed surface of the tube along x from 0 to 1000 mm: an outer box and an inner
/// box wound inward.
fn tube_section() -> MemberSection {
    tube_along([0.0, 0.0, 0.0], 0, LENGTH)
}

/// A 40×40×3 tube from `from_mm` along the world axis `axis` (0 = x, 2 = z, either sign
/// of `length_mm`).
fn tube_along(from_mm: [f64; 3], axis: usize, length_mm: f64) -> MemberSection {
    let across = [(axis + 1) % 3, (axis + 2) % 3];
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for (half, inward) in [(20.0, false), (17.0, true)] {
        let base = points.len();
        for index in 0..8_usize {
            let pick =
                |bit: usize, low: f64, high: f64| if index >> bit & 1 == 1 { high } else { low };
            let mut point = from_mm;
            point[axis] += pick(0, 0.0, length_mm);
            point[across[0]] += pick(1, -half, half);
            point[across[1]] += pick(2, -half, half);
            points.push(point);
        }
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        for [a, b, c, d] in quads {
            for [first, second, third] in [[a, b, c], [a, c, d]] {
                let triangle = if inward {
                    [first, third, second]
                } else {
                    [first, second, third]
                };
                triangles.push(triangle.map(|corner| base + corner));
            }
        }
    }
    match member_section(&points, &triangles, SIDE_VIEW) {
        Ok(section) => section,
        Err(error) => panic!("the tube is a straight member: {error}"),
    }
}

fn occurrence(id: OccurrenceId, name: &str) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id: DEFINITION,
        name: name.to_owned(),
        transform: Transform::identity(),
        parent: None,
        tags: Default::default(),
        visible: true,
    }
}

/// A grounded post, the tube built into it at x = 0 and a tip part at x = 1000 mm.
fn cantilever(more: Vec<CanonicalCommand>) -> Snapshot {
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DEFINITION,
            name: "Frame".into(),
        },
        occurrence(POST, "post"),
        occurrence(TIP, "tip"),
        occurrence(TUBE, "tube"),
        CanonicalCommand::SetOccurrenceGrounded {
            id: POST,
            grounded: true,
        },
    ];
    commands.extend(more);
    let mut document = DocumentStore::new();
    match document.apply_batch(&CommandBatch::new(commands)) {
        Ok(_) => document.current(),
        Err(error) => panic!("the document is valid: {error}"),
    }
}

fn weight(
    occurrence: OccurrenceId,
    mass_kg: f64,
    point_mm: [f64; 3],
    gravity: [f64; 3],
) -> PartWeight {
    PartWeight {
        instance_path: InstancePath::root(occurrence),
        name: format!("occurrence {}", occurrence.0),
        mass_kg,
        point_mm,
        force_n: gravity.map(|component| mass_kg * component),
    }
}

/// The tip's mass at the tube's free end and the tube's own mass at its middle.
fn weights(tip_mass_kg: f64, gravity: [f64; 3]) -> GravityLoads {
    GravityLoads {
        gravity_m_s2: gravity,
        parts: vec![
            weight(TIP, tip_mass_kg, [LENGTH, 0.0, 0.0], gravity),
            weight(TUBE, TUBE_MASS_KG, [LENGTH / 2.0, 0.0, 0.0], gravity),
        ],
    }
}

fn tube(held_by: [OccurrenceId; 2]) -> FrameMember {
    FrameMember {
        part: InstancePath::root(TUBE),
        section: tube_section(),
        youngs_modulus_n_per_mm2: STEEL_E,
        held_by: held_by.map(InstancePath::root),
    }
}

fn request<'a>(weights: &'a GravityLoads, members: &'a [FrameMember]) -> MechanismRequest<'a> {
    MechanismRequest {
        plane: SIDE_VIEW,
        weights,
        case: None,
        members,
        settings: SolveSettings::default(),
    }
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-3 * expected.abs(),
        "{actual} is not within 0.1 % of {expected}"
    );
}

/// The tip carries its 10 kg and half the tube (the lever rule), P = (10 + 3.4854/2)·g:
/// it sinks by P·L³/3EI and turns by P·L²/2EI.
#[test]
fn a_tube_built_into_a_post_bends_as_the_cantilever_of_its_hand_calculation() {
    let snapshot = cantilever(Vec::new());
    let down = [0.0, 0.0, -G];
    let weights = weights(10.0, down);
    let members = [tube([POST, TIP])];
    let check = match check_mechanism(&snapshot, &request(&weights, &members)) {
        Ok(check) => check,
        Err(error) => panic!("the frame is a planar mechanism: {error}"),
    };
    assert_eq!(check.solution.outcome, Outcome::Settled);
    assert_eq!(check.model.frame_members, vec![InstancePath::root(TUBE)]);
    assert_eq!(
        check.model.body_members,
        vec![vec![InstancePath::root(TIP)]]
    );
    assert!(
        check
            .model
            .assumptions
            .iter()
            .any(|assumption| assumption.contains("lever rule")),
        "{:?}",
        check.model.assumptions
    );
    let Some(last) = check.solution.steps.last() else {
        panic!("a settled check has steps");
    };
    let load = (10.0 + TUBE_MASS_KG / 2.0) * G;
    let stiffness = STEEL_E * SECOND_MOMENT;
    let tip = last.poses[0].position_of([LENGTH, 0.0]);
    close(-tip[1], load * LENGTH.powi(3) / (3.0 * stiffness));
    close(
        -last.poses[0].rotation_rad,
        load * LENGTH.powi(2) / (2.0 * stiffness),
    );
    let force = last.members[0];
    close(force.end_moments_nmm[0].abs(), load * LENGTH);
}

/// Gravity along the tube pulls the tip away from the post: the tube carries
/// N = (100 + 3.4854/2)·g in tension and stretches by N·L/EA.
#[test]
fn a_tube_pulled_along_its_length_carries_the_pull_and_stretches_by_its_area() {
    let snapshot = cantilever(Vec::new());
    let along = [G, 0.0, 0.0];
    let weights = weights(100.0, along);
    let members = [tube([POST, TIP])];
    let check = match check_mechanism(&snapshot, &request(&weights, &members)) {
        Ok(check) => check,
        Err(error) => panic!("the frame is a planar mechanism: {error}"),
    };
    assert_eq!(check.solution.outcome, Outcome::Settled);
    let Some(last) = check.solution.steps.last() else {
        panic!("a settled check has steps");
    };
    let pull = (100.0 + TUBE_MASS_KG / 2.0) * G;
    close(last.members[0].axial_n, pull);
    let tip = last.poses[0].position_of([LENGTH, 0.0]);
    close(tip[0] - LENGTH, pull * LENGTH / (STEEL_E * AREA));
    assert!(tip[1].abs() < 1e-9, "{tip:?}");
}

/// A member is held by its ends only: a spring on it and a member ending away from the
/// member said to hold it are listed, and no model is built.
#[test]
fn a_spring_on_a_member_and_a_member_ending_away_from_its_holder_are_rejected() {
    let spring = AssemblySpring::new(
        AssemblySpringId(5),
        AssemblySpringEnd::on_occurrence(POST, [0.0, 0.0, -200.0]),
        AssemblySpringEnd::on_occurrence(TUBE, [500.0, 0.0, 0.0]),
        AssemblySpringCharacteristic {
            stiffness_n_per_mm: 10.0,
            free_length_mm: 200.0,
            allowed_compression_mm: 50.0,
            allowed_extension_mm: 50.0,
        },
        AssemblySpringInstallation::InstalledLengthMm(200.0),
    );
    let snapshot = cantilever(vec![
        occurrence(BRACE, "brace"),
        CanonicalCommand::CreateAssemblySpring(spring),
    ]);
    let weights = weights(10.0, [0.0, 0.0, -G]);
    // The brace lies 300 mm below the tube, so neither of its ends meets the tube.
    let brace = FrameMember {
        part: InstancePath::root(BRACE),
        section: tube_along([0.0, 0.0, -300.0], 0, LENGTH),
        ..tube([POST, TUBE])
    };
    let members = [tube([POST, TIP]), brace];
    let error = match planar_mechanism_from_document(&snapshot, &request(&weights, &members)) {
        Ok(model) => panic!("a member held by a spring is not a model: {model:?}"),
        Err(error) => error,
    };
    assert_eq!(
        error.rejections,
        vec![
            MechanismRejection::OnMember {
                item: "spring 5".into(),
                member: InstancePath::root(TUBE),
            },
            MechanismRejection::MemberEndOffMember {
                member: InstancePath::root(BRACE),
                held_by: InstancePath::root(TUBE),
                distance_mm: 300.0,
            },
        ]
    );
    let text = error.to_string();
    assert!(text.contains("held by its ends"), "{text}");
    assert!(text.contains("300 mm"), "{text}");
}

const ARM: OccurrenceId = OccurrenceId(14);
const LEG: OccurrenceId = OccurrenceId(15);
const WEIGHT: OccurrenceId = OccurrenceId(16);

/// `section` with `held_by` given for the end nearer `first_at_mm` first.
fn member(
    part: OccurrenceId,
    section: MemberSection,
    first_at_mm: [f64; 3],
    held_by: [OccurrenceId; 2],
) -> FrameMember {
    let near = |end: [f64; 3]| {
        end.iter()
            .zip(first_at_mm)
            .map(|(value, at)| (value - at).abs())
            .sum::<f64>()
            < 1e-6
    };
    let held_by = if near(section.ends_mm[0]) {
        held_by
    } else {
        assert!(near(section.ends_mm[1]), "{:?}", section.ends_mm);
        [held_by[1], held_by[0]]
    };
    FrameMember {
        part: InstancePath::root(part),
        section,
        youngs_modulus_n_per_mm2: STEEL_E,
        held_by: held_by.map(InstancePath::root),
    }
}

fn frame(occurrences: &[(OccurrenceId, &str)]) -> Snapshot {
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DEFINITION,
            name: "Frame".into(),
        },
        CanonicalCommand::SetOccurrenceGrounded {
            id: POST,
            grounded: true,
        },
    ];
    commands.splice(
        1..1,
        occurrences.iter().map(|(id, name)| occurrence(*id, name)),
    );
    let mut document = DocumentStore::new();
    match document.apply_batch(&CommandBatch::new(commands)) {
        Ok(_) => document.current(),
        Err(error) => panic!("the document is valid: {error}"),
    }
}

/// An arm built into the post along x, welded at the knee (1000, 0, 0) to a leg hanging
/// 1000 mm down; the weight at the leg's foot is pulled along x by H = 0.5·g. The knee
/// turns by the arm's end moment H·L, so the foot moves by H·L/EA (the arm stretches) +
/// H·L³/EI (the knee turns) + H·L³/3EI (the leg bends) along x, and by H·L³/2EI
/// across it. The loads here are light: the solver turns the parts in full, and a
/// heavier pull would lift the foot by leg·θ²/2, beyond the linear hand calculation.
#[test]
fn two_members_welded_at_a_knee_bend_as_the_hand_calculation_of_the_l() {
    let snapshot = frame(&[
        (POST, "post"),
        (ARM, "arm"),
        (LEG, "leg"),
        (WEIGHT, "weight"),
    ]);
    let knee = [LENGTH, 0.0, 0.0];
    let foot = [LENGTH, 0.0, -LENGTH];
    let members = [
        member(
            ARM,
            tube_along([0.0, 0.0, 0.0], 0, LENGTH),
            [0.0, 0.0, 0.0],
            [POST, LEG],
        ),
        member(LEG, tube_along(foot, 2, LENGTH), knee, [ARM, WEIGHT]),
    ];
    let along = [G, 0.0, 0.0];
    let weights = GravityLoads {
        gravity_m_s2: along,
        parts: vec![weight(WEIGHT, 0.5, foot, along)],
    };
    let check = match check_mechanism(&snapshot, &request(&weights, &members)) {
        Ok(check) => check,
        Err(error) => panic!("the L is a planar frame: {error}"),
    };
    assert_eq!(check.solution.outcome, Outcome::Settled);
    assert_eq!(
        check.model.frame_members,
        vec![InstancePath::root(ARM), InstancePath::root(LEG)]
    );
    let Some(last) = check.solution.steps.last() else {
        panic!("a settled check has steps");
    };
    let Some(foot_body) = check
        .model
        .body_members
        .iter()
        .position(|parts| parts == &vec![InstancePath::root(WEIGHT)])
    else {
        panic!("the weight is a body: {:?}", check.model.body_members);
    };
    let pull = 0.5 * G;
    let stiffness = STEEL_E * SECOND_MOMENT;
    let moved = last.poses[foot_body].position_of([foot[0], foot[2]]);
    close(
        moved[0] - foot[0],
        pull * LENGTH / (STEEL_E * AREA) + 4.0 * pull * LENGTH.powi(3) / (3.0 * stiffness),
    );
    close(
        (moved[1] - foot[2]).abs(),
        pull * LENGTH.powi(3) / (2.0 * stiffness),
    );
    close(last.members[0].end_moments_nmm[0].abs(), pull * LENGTH);
}

/// A hanger welded under the middle of the cantilevered tube carries the weight W = 2·g
/// at its foot: the tube is one member in two parts meeting at the hanger, so the foot
/// sinks by W·a³/3EI (the tube at a = 500 mm) + W·h/EA (the hanger stretches) and the
/// tube's free end by W·a²(3L − a)/6EI.
#[test]
fn a_member_ending_on_the_middle_of_another_splits_it_at_a_shared_node() {
    let snapshot = frame(&[
        (POST, "post"),
        (TIP, "tip"),
        (TUBE, "tube"),
        (LEG, "hanger"),
        (WEIGHT, "weight"),
    ]);
    let middle = [LENGTH / 2.0, 0.0, -20.0];
    let foot = [LENGTH / 2.0, 0.0, -520.0];
    let members = [
        tube([POST, TIP]),
        member(LEG, tube_along(foot, 2, 500.0), middle, [TUBE, WEIGHT]),
    ];
    let down = [0.0, 0.0, -G];
    let weights = GravityLoads {
        gravity_m_s2: down,
        parts: vec![weight(WEIGHT, 2.0, foot, down)],
    };
    let check = match check_mechanism(&snapshot, &request(&weights, &members)) {
        Ok(check) => check,
        Err(error) => panic!("the hanger meets the tube: {error}"),
    };
    assert_eq!(check.solution.outcome, Outcome::Settled);
    assert_eq!(
        check.model.frame_members,
        vec![
            InstancePath::root(TUBE),
            InstancePath::root(TUBE),
            InstancePath::root(LEG)
        ]
    );
    assert!(
        check
            .model
            .assumptions
            .iter()
            .any(|assumption| assumption.contains("rigid") && assumption.contains("hanger")),
        "{:?}",
        check.model.assumptions
    );
    let Some(last) = check.solution.steps.last() else {
        panic!("a settled check has steps");
    };
    let body = |part: OccurrenceId| {
        check
            .model
            .body_members
            .iter()
            .position(|parts| parts == &vec![InstancePath::root(part)])
            .unwrap_or_else(|| panic!("{part:?} is a body: {:?}", check.model.body_members))
    };
    let load = 2.0 * G;
    let stiffness = STEEL_E * SECOND_MOMENT;
    let a = LENGTH / 2.0;
    let sunk = last.poses[body(WEIGHT)].position_of([foot[0], foot[2]]);
    close(
        foot[2] - sunk[1],
        load * a.powi(3) / (3.0 * stiffness) + load * 500.0 / (STEEL_E * AREA),
    );
    let end = last.poses[body(TIP)].position_of([LENGTH, 0.0]);
    close(
        -end[1],
        load * a.powi(2) * (3.0 * LENGTH - a) / (6.0 * stiffness),
    );
}

/// A member's stiffness is never assumed: a part without a material has no modulus.
#[test]
fn a_member_without_a_material_has_no_modulus() {
    let snapshot = cantilever(Vec::new());
    assert_eq!(
        member_modulus(
            &snapshot,
            ValidationRules::library(),
            &InstancePath::root(TUBE)
        ),
        Err(MemberModulusError::NoMaterial)
    );
}
