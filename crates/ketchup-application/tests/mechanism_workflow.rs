//! The equilibrium model built from the document (mechanism checks C3): joints, springs,
//! contacts, self-weights and a load case, each element traced back to the document, and
//! every item the planar check cannot represent listed.

use ketchup_analysis::mechanism::{
    Anchor, Carries, ContactCondition, Outcome, PlanarBody, PlanarContact, PlanarLoad,
    PlanarMechanism, PlanarPin, PlanarPoint, PlanarSpring, SolveSettings, solve_planar_mechanism,
};
use ketchup_application::gravity_loads::{GravityLoads, PartWeight, STANDARD_GRAVITY_DOWN};
use ketchup_application::load_cases::LoadCaseLoads;
use ketchup_application::mechanism_workflow::{
    MechanismPlane, MechanismRejection, MechanismRequest, check_mechanism,
    planar_mechanism_from_document,
};
use ketchup_application::operation_loads::{OperationRequest, operation_loads};
use ketchup_model::assembly_ground_contact::{
    AssemblyContactPoint, AssemblyContactSurface, AssemblyGroundContact, AssemblyGroundContactId,
};
use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind,
};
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
const GROUND_PART: OccurrenceId = OccurrenceId(10);
const MOVING_PART: OccurrenceId = OccurrenceId(11);
const ARM: OccurrenceId = OccurrenceId(12);
const HITCH: AssemblyJointId = AssemblyJointId(1);
const WHEEL: AssemblyGroundContactId = AssemblyGroundContactId(7);
const SPRING: AssemblySpringId = AssemblySpringId(5);
const CART_MASS_KG: f64 = 236.128;

/// The side view: x along, z up, the bodies turning about y.
const SIDE_VIEW: MechanismPlane = MechanismPlane {
    origin_mm: [0.0, 0.0, 0.0],
    along: [1.0, 0.0, 0.0],
    up: [0.0, 0.0, 1.0],
};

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

fn revolute(id: AssemblyJointId, direction: [f64; 3], pivot_mm: [f64; 3]) -> CanonicalCommand {
    CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
        id,
        GROUND_PART,
        MOVING_PART,
        AssemblyJointKind::Revolute {
            axis: AssemblyJointAxis::new(direction, pivot_mm),
            limits: None,
            position_degrees: 0.0,
        },
    ))
}

/// A foot or wheel of `radius_mm` on the level ground through the origin.
fn on_the_ground(local_point_mm: [f64; 3], radius_mm: f64, friction: f64) -> CanonicalCommand {
    CanonicalCommand::CreateAssemblyGroundContact(AssemblyGroundContact::new(
        WHEEL,
        AssemblyContactPoint::on_occurrence(MOVING_PART, local_point_mm),
        radius_mm,
        150.0,
        friction,
        AssemblyContactSurface::Ground {
            point_mm: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        },
    ))
}

fn document(names: [&str; 2], grounded: bool, more: Vec<CanonicalCommand>) -> Snapshot {
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DEFINITION,
            name: "Machine".into(),
        },
        occurrence(GROUND_PART, names[0]),
        occurrence(MOVING_PART, names[1]),
    ];
    if grounded {
        commands.push(CanonicalCommand::SetOccurrenceGrounded {
            id: GROUND_PART,
            grounded: true,
        });
    }
    commands.extend(more);
    let mut document = DocumentStore::new();
    match document.apply_batch(&CommandBatch::new(commands)) {
        Ok(_) => document.current(),
        Err(error) => panic!("the document is valid: {error}"),
    }
}

/// The towed cart of case 1.3: hitched to a grounded tractor at x = 0, 400 mm high, its
/// 200 mm wheel under the axle at x = 1500 mm.
fn cart(with_hitch: bool) -> Snapshot {
    let mut more = vec![on_the_ground([1500.0, 0.0, 200.0], 200.0, 0.0)];
    if with_hitch {
        more.push(revolute(HITCH, [0.0, 1.0, 0.0], [0.0, 0.0, 400.0]));
    }
    document(["tractor", "cart"], true, more)
}

fn weight(occurrence: OccurrenceId, name: &str, mass_kg: f64, point_mm: [f64; 3]) -> PartWeight {
    PartWeight {
        instance_path: InstancePath::root(occurrence),
        name: name.to_owned(),
        mass_kg,
        point_mm,
        force_n: [0.0, 0.0, -mass_kg * G],
    }
}

fn cart_weight(centre_of_gravity_x_mm: f64) -> GravityLoads {
    GravityLoads {
        gravity_m_s2: STANDARD_GRAVITY_DOWN,
        parts: vec![weight(
            MOVING_PART,
            "cart",
            CART_MASS_KG,
            [centre_of_gravity_x_mm, 0.0, 500.0],
        )],
    }
}

fn request<'a>(weights: &'a GravityLoads, case: Option<&'a LoadCaseLoads>) -> MechanismRequest<'a> {
    MechanismRequest {
        plane: SIDE_VIEW,
        weights,
        case,
        members: &[],
        settings: SolveSettings::default(),
    }
}

fn case(weights: &GravityLoads, name: &str, operation: OperationRequest) -> LoadCaseLoads {
    match operation_loads(weights, &operation) {
        Ok(loads) => LoadCaseLoads {
            name: name.to_owned(),
            inputs: Vec::new(),
            contents: Vec::new(),
            loads,
        },
        Err(error) => panic!("the operation is complete: {error}"),
    }
}

fn travel(slope_across_percent: f64, dynamic_factor: f64) -> OperationRequest {
    OperationRequest {
        forward: [1.0, 0.0, 0.0],
        slope_along_percent: 0.0,
        slope_across_percent,
        speed_km_h: None,
        curve: None,
        towing: None,
        dynamic_factor: Some(dynamic_factor),
    }
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-3 * expected.abs(),
        "{actual} is not within 0.1 % of {expected}"
    );
}

#[test]
fn the_towed_cart_from_the_document_splits_its_weight_as_the_hand_calculation() {
    let snapshot = cart(true);
    for (centre_of_gravity_x_mm, hitch_share) in [(1200.0, 0.2), (1700.0, -200.0 / 1500.0)] {
        let weights = cart_weight(centre_of_gravity_x_mm);
        let check = match check_mechanism(&snapshot, &request(&weights, None)) {
            Ok(check) => check,
            Err(error) => panic!("the cart is a planar mechanism: {error}"),
        };
        assert_eq!(check.solution.outcome, Outcome::Settled);
        assert_eq!(check.model.pin_joints, vec![HITCH]);
        assert_eq!(check.model.contacts, vec![WHEEL]);
        assert_eq!(
            check.model.body_members,
            vec![vec![InstancePath::root(MOVING_PART)]]
        );
        let full = match check.solution.steps.last() {
            Some(step) => step,
            None => panic!("the cart settles"),
        };
        let cart_weight = CART_MASS_KG * G;
        // The hitch carries W·(1500 − x)/1500 up on the cart, the wheel the rest.
        close(full.pins[0].force_on_second_n[1], cart_weight * hitch_share);
        close(full.contacts[0].normal_n, cart_weight * (1.0 - hitch_share));
        assert_eq!(full.contacts[0].condition, ContactCondition::Holds);
    }
}

#[test]
fn a_bump_in_the_load_case_doubles_the_loads_on_hitch_and_wheel() {
    let snapshot = cart(true);
    let weights = cart_weight(1200.0);
    let bump = case(&weights, "bump", travel(0.0, 2.0));
    let check = match check_mechanism(&snapshot, &request(&weights, Some(&bump))) {
        Ok(check) => check,
        Err(error) => panic!("the bump stays in the plane: {error}"),
    };
    // The bump adds one more weight down at the centre of gravity, raised over the steps.
    assert_eq!(
        check.model.mechanism.ramped_loads,
        vec![PlanarLoad::Force {
            body: 0,
            at_mm: [1200.0, 500.0],
            force_n: [0.0, -CART_MASS_KG * G],
        }]
    );
    let full = match check.solution.steps.last() {
        Some(step) => step,
        None => panic!("the cart settles"),
    };
    close(
        full.pins[0].force_on_second_n[1],
        2.0 * 0.2 * CART_MASS_KG * G,
    );
    close(full.contacts[0].normal_n, 2.0 * 0.8 * CART_MASS_KG * G);
}

/// A beam pinned to a grounded frame at the origin, resting with its tip on the ground and
/// held down there by a 10 N/mm spring from the frame.
fn sprung_beam() -> Snapshot {
    document(
        ["frame", "beam"],
        true,
        vec![
            revolute(HITCH, [0.0, -1.0, 0.0], [0.0, 0.0, 0.0]),
            on_the_ground([1000.0, 0.0, 0.0], 0.0, 0.3),
            CanonicalCommand::CreateAssemblySpring(AssemblySpring::new(
                SPRING,
                AssemblySpringEnd::on_occurrence(GROUND_PART, [1000.0, 0.0, -200.0]),
                AssemblySpringEnd::on_occurrence(MOVING_PART, [1000.0, 0.0, 0.0]),
                AssemblySpringCharacteristic {
                    stiffness_n_per_mm: 10.0,
                    free_length_mm: 200.0,
                    allowed_compression_mm: 50.0,
                    allowed_extension_mm: 50.0,
                },
                AssemblySpringInstallation::InstalledLengthMm(200.0),
            )),
        ],
    )
}

#[test]
fn a_spring_a_pin_and_a_contact_from_the_document_are_the_model_the_solver_is_given() {
    let snapshot = sprung_beam();
    let weights = GravityLoads {
        gravity_m_s2: STANDARD_GRAVITY_DOWN,
        parts: vec![weight(MOVING_PART, "beam", 50.0, [500.0, 0.0, 0.0])],
    };
    let ground = |at_mm| PlanarPoint {
        on: Anchor::Ground,
        at_mm,
    };
    let beam = |at_mm| PlanarPoint {
        on: Anchor::Body(0),
        at_mm,
    };
    let expected = PlanarMechanism {
        bodies: vec![PlanarBody {
            name: "beam".to_owned(),
            centre_mm: [500.0, 0.0],
        }],
        springs: vec![PlanarSpring {
            name: "spring 5".to_owned(),
            ends: [ground([1000.0, -200.0]), beam([1000.0, 0.0])],
            stiffness_n_per_mm: 10.0,
            free_length_mm: 200.0,
            carries: Carries::PushAndPull,
        }],
        pins: vec![PlanarPin {
            name: "joint 1".to_owned(),
            ends: [ground([0.0, 0.0]), beam([0.0, 0.0])],
        }],
        contacts: vec![PlanarContact {
            name: "contact 7".to_owned(),
            point: beam([1000.0, 0.0]),
            surface: ground([0.0, 0.0]),
            normal: [0.0, 1.0],
            friction_coefficient: 0.3,
        }],
        members: Vec::new(),
        permanent_loads: vec![PlanarLoad::Weight {
            body: 0,
            centre_of_mass_mm: [500.0, 0.0],
            mass_kg: 50.0,
            gravity_m_per_s2: [0.0, -G],
        }],
        ramped_loads: Vec::new(),
    };
    let check = match check_mechanism(&snapshot, &request(&weights, None)) {
        Ok(check) => check,
        Err(error) => panic!("the beam is a planar mechanism: {error}"),
    };
    assert_eq!(check.model.mechanism, expected);
    assert_eq!(check.model.springs, vec![SPRING]);
    assert_eq!(check.model.pin_joints, vec![HITCH]);
    assert_eq!(check.model.contacts, vec![WHEEL]);
    assert!(
        check
            .model
            .assumptions
            .iter()
            .any(|assumption| assumption.contains("contact 7") && assumption.contains("150")),
        "{:?}",
        check.model.assumptions
    );
    let direct = match solve_planar_mechanism(&expected, &SolveSettings::default()) {
        Ok(solution) => solution,
        Err(error) => panic!("the model is valid: {error}"),
    };
    assert_eq!(check.solution, direct);
}

#[test]
fn every_item_the_plane_cannot_carry_is_listed_and_no_model_is_built() {
    let sideways_spring = AssemblySpring::new(
        SPRING,
        AssemblySpringEnd::on_occurrence(GROUND_PART, [0.0, 0.0, 0.0]),
        AssemblySpringEnd::on_occurrence(MOVING_PART, [0.0, 200.0, 0.0]),
        AssemblySpringCharacteristic {
            stiffness_n_per_mm: 10.0,
            free_length_mm: 200.0,
            allowed_compression_mm: 50.0,
            allowed_extension_mm: 50.0,
        },
        AssemblySpringInstallation::InstalledLengthMm(200.0),
    );
    let snapshot = document(
        ["frame", "slide"],
        true,
        vec![
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                AssemblyJointId(2),
                GROUND_PART,
                MOVING_PART,
                AssemblyJointKind::Prismatic {
                    axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0; 3]),
                    limits: None,
                    position_mm: 0.0,
                },
            )),
            occurrence(ARM, "arm"),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                AssemblyJointId(3),
                GROUND_PART,
                ARM,
                AssemblyJointKind::Revolute {
                    axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0; 3]),
                    limits: None,
                    position_degrees: 0.0,
                },
            )),
            CanonicalCommand::CreateAssemblySpring(sideways_spring),
        ],
    );
    let weights = cart_weight(1200.0);
    let across = case(&weights, "side slope", travel(5.0, 1.0));
    let error = match check_mechanism(&snapshot, &request(&weights, Some(&across))) {
        Ok(check) => panic!("nothing may be dropped: {check:?}"),
        Err(error) => error,
    };
    for expected in [
        MechanismRejection::SlidingJoint(AssemblyJointId(2)),
        MechanismRejection::AxisAcrossPlane(AssemblyJointId(3)),
        MechanismRejection::SpringAcrossPlane(SPRING),
        MechanismRejection::LoadAcrossPlane {
            case: "side slope".to_owned(),
            part: "\"cart\"".to_owned(),
        },
    ] {
        assert!(error.rejections.contains(&expected), "{error}");
    }
    assert_eq!(error.rejections.len(), 4, "{error}");
    assert!(error.to_string().contains("joint 2 slides"), "{error}");
}

#[test]
fn a_cart_with_nothing_at_its_hitch_is_reported_as_moving() {
    let snapshot = cart(false);
    let weights = cart_weight(1200.0);
    let check = match check_mechanism(&snapshot, &request(&weights, None)) {
        Ok(check) => check,
        Err(error) => panic!("the cart is a planar mechanism: {error}"),
    };
    match check.solution.outcome {
        Outcome::Moves(motion) => {
            assert!(
                motion.bodies.iter().any(|body| body.body == "cart"),
                "{motion:?}"
            );
        }
        outcome => panic!("a cart on one wheel cannot stand: {outcome:?}"),
    }
}

#[test]
fn the_inputs_digest_follows_the_document_and_the_loads() {
    let snapshot = cart(true);
    let digest = |snapshot: &Snapshot, weights: &GravityLoads, case: Option<&LoadCaseLoads>| {
        match planar_mechanism_from_document(snapshot, &request(weights, case)) {
            Ok(model) => model.inputs_digest,
            Err(error) => panic!("the cart is a planar mechanism: {error}"),
        }
    };
    let weights = cart_weight(1200.0);
    let first = digest(&snapshot, &weights, None);
    assert_eq!(first.len(), 64);
    assert_eq!(digest(&snapshot, &weights, None), first);
    assert_ne!(digest(&snapshot, &cart_weight(1250.0), None), first);
    let bump = case(&weights, "bump", travel(0.0, 2.0));
    assert_ne!(digest(&snapshot, &weights, Some(&bump)), first);
    let rougher_tyre = document(
        ["tractor", "cart"],
        true,
        vec![
            on_the_ground([1500.0, 0.0, 200.0], 200.0, 0.1),
            revolute(HITCH, [0.0, 1.0, 0.0], [0.0, 0.0, 400.0]),
        ],
    );
    assert_ne!(digest(&rougher_tyre, &weights, None), first);
}
