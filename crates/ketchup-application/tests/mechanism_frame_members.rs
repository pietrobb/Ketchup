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
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for (half, inward) in [(20.0, false), (17.0, true)] {
        let base = points.len();
        for index in 0..8_usize {
            let pick =
                |bit: usize, low: f64, high: f64| if index >> bit & 1 == 1 { high } else { low };
            points.push([
                pick(0, 0.0, LENGTH),
                pick(1, -half, half),
                pick(2, -half, half),
            ]);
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

/// A member is held by its ends only: a spring on it and a member ending on another
/// member are listed, and no model is built.
#[test]
fn a_spring_on_a_member_and_a_member_ending_on_a_member_are_rejected() {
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
    let brace = FrameMember {
        part: InstancePath::root(BRACE),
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
            MechanismRejection::MemberEndOnMember {
                member: InstancePath::root(BRACE),
                held_by: InstancePath::root(TUBE),
            },
        ]
    );
    let text = error.to_string();
    assert!(text.contains("held by its ends"), "{text}");
    assert!(text.contains("node"), "{text}");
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
