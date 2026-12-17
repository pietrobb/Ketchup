//! Mechanism checks B3: what slope, curve, towing and a bump add to the
//! self-weight of the towed cart of roadmap case 1.3, checked by hand, and a
//! refusal that lists every missing input instead of reading it as zero.

use super::program_access::apply_source;
use super::self_weight::{CART, loads};
use super::*;
use ketchup_application::gravity_loads::{
    GravityLoads, PartWeight, STANDARD_GRAVITY_DOWN, STANDARD_GRAVITY_M_S2,
};
use ketchup_application::operation_loads::{
    Curve, OperationInputProblem, OperationLoads, OperationRequest, Towing, Turn, operation_loads,
};
use ketchup_model::document::{InstancePath, OccurrenceId};

/// The cart's hitch is at the front end of its frame, which points to −X.
const FORWARD: [f64; 3] = [-1.0, 0.0, 0.0];
const CART_KG: f64 = 236.128;

fn level(forward: [f64; 3]) -> OperationRequest {
    OperationRequest {
        forward,
        slope_along_percent: 0.0,
        slope_across_percent: 0.0,
        speed_km_h: None,
        curve: None,
        towing: None,
        dynamic_factor: None,
    }
}

fn cart_weights() -> GravityLoads {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply_source(CART), false).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let (weights, _) = loads(&app);
    weights.unwrap_or_else(|error| panic!("{error}"))
}

fn computed(weights: &GravityLoads, request: &OperationRequest) -> OperationLoads {
    operation_loads(weights, request).unwrap_or_else(|error| panic!("{error}"))
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= 1.0e-9 * expected.abs().max(1.0)
}

/// Climbing a 10 % slope on a bump with a dynamic factor of 2 while pulled
/// with 500 N: each part's weight along the slope is m·g·sin α, the load onto
/// the ground 2·m·g·cos α, and the pull acts forward at the hitch.
#[test]
fn a_slope_a_bump_and_a_pull_on_the_cart_match_the_hand_calculation() {
    let weights = cart_weights();
    let hitch_mm = [-200.0, 300.0, 320.0];
    let request = OperationRequest {
        slope_along_percent: 10.0,
        towing: Some(Towing {
            hitch_mm,
            pull_n: Some(500.0),
        }),
        dynamic_factor: Some(2.0),
        ..level(FORWARD)
    };
    let loads = computed(&weights, &request);

    let g = STANDARD_GRAVITY_M_S2;
    let alpha = 0.1_f64.atan();
    assert!(close(loads.gravity_m_s2, g));
    assert!(close(loads.slope_along_deg, alpha.to_degrees()));
    assert_eq!(loads.axes.forward, FORWARD);
    assert_eq!(loads.axes.left, [0.0, -1.0, 0.0]);
    assert_eq!(loads.axes.up, [0.0, 0.0, 1.0]);
    assert_eq!(loads.parts.len(), 4, "{loads:?}");
    for part in &loads.parts {
        let m = part.mass_kg;
        assert!(close(part.slope_along_n, -m * g * alpha.sin()), "{part:?}");
        assert!(close(part.normal_n, -2.0 * m * g * alpha.cos()), "{part:?}");
        assert_eq!(part.slope_across_n, 0.0, "{part:?}");
        assert_eq!(part.centrifugal_n, 0.0, "{part:?}");
    }
    let frame = loads
        .parts
        .iter()
        .find(|part| part.name == "rám")
        .unwrap_or_else(|| panic!("{loads:?}"));
    assert!(close(
        frame.slope_along_n,
        -188.4 * g * 0.1 / 1.01_f64.sqrt()
    ));

    let hitch = loads.hitch.unwrap_or_else(|| panic!("{loads:?}"));
    assert_eq!(hitch.point_mm, hitch_mm);
    assert_eq!(hitch.force_n, [-500.0, 0.0, 0.0]);

    // In model axes: downhill is +X (backward), the pull −X, the ground −Z.
    let force = loads.force_n();
    assert!(
        close(force[0], CART_KG * g * alpha.sin() - 500.0),
        "{force:?}"
    );
    assert_eq!(force[1], 0.0);
    assert!(
        close(force[2], -2.0 * CART_KG * g * alpha.cos()),
        "{force:?}"
    );
    assert!(
        loads
            .assumptions
            .iter()
            .any(|line| line.contains("dynamic factor 2")),
        "{:?}",
        loads.assumptions
    );
}

/// A left curve of 6 m at 12 km/h on a 20 % side slope with the left side up:
/// the centrifugal force m·v²/r and the weight across the slope m·g·sin β both
/// push to the right, and with no bump the slope parts add up to the weight.
#[test]
fn a_curve_on_a_side_slope_pushes_every_part_out_by_m_v2_over_r() {
    let weights = cart_weights();
    let request = OperationRequest {
        slope_across_percent: 20.0,
        speed_km_h: Some(12.0),
        curve: Some(Curve {
            radius_m: Some(6.0),
            turn: Turn::Left,
        }),
        ..level(FORWARD)
    };
    let loads = computed(&weights, &request);

    let g = STANDARD_GRAVITY_M_S2;
    let beta = 0.2_f64.atan();
    let v = 12.0 / 3.6;
    assert!(close(loads.slope_across_deg, beta.to_degrees()));
    assert_eq!(loads.dynamic_factor, 1.0);
    for part in &loads.parts {
        let m = part.mass_kg;
        assert!(close(part.centrifugal_n, -m * v * v / 6.0), "{part:?}");
        assert!(close(part.slope_across_n, -m * g * beta.sin()), "{part:?}");
        assert!(close(part.normal_n, -m * g * beta.cos()), "{part:?}");
        assert_eq!(part.slope_along_n, 0.0, "{part:?}");
        let weight =
            (part.slope_along_n.powi(2) + part.slope_across_n.powi(2) + part.normal_n.powi(2))
                .sqrt();
        assert!(close(weight, m * g), "{part:?}");
    }
    // Right is +Y in model axes.
    let force = loads.force_n();
    assert!(
        close(force[1], CART_KG * (v * v / 6.0 + g * beta.sin())),
        "{force:?}"
    );
    assert!(loads.hitch.is_none());
}

/// Inputs that are missing or impossible stop the computation and are all
/// listed; none of them is read as zero.
#[test]
fn missing_operation_inputs_are_listed_and_nothing_is_computed() {
    let weights = GravityLoads {
        gravity_m_s2: STANDARD_GRAVITY_DOWN,
        parts: vec![PartWeight {
            instance_path: InstancePath::root(OccurrenceId(1)),
            name: "rám".to_owned(),
            mass_kg: 100.0,
            point_mm: [0.0; 3],
            force_n: [0.0, 0.0, -100.0 * STANDARD_GRAVITY_M_S2],
        }],
    };

    // A speed but no curve radius: the curve is refused, not taken as straight.
    let request = OperationRequest {
        speed_km_h: Some(10.0),
        curve: Some(Curve {
            radius_m: None,
            turn: Turn::Right,
        }),
        ..level(FORWARD)
    };
    let error = operation_loads(&weights, &request).expect_err("no curve radius");
    assert_eq!(error.problems, [OperationInputProblem::CurveWithoutRadius]);
    assert_eq!(
        error.to_string(),
        "operation loads not computed: a curve needs its radius"
    );

    let request = OperationRequest {
        curve: Some(Curve {
            radius_m: None,
            turn: Turn::Left,
        }),
        towing: Some(Towing {
            hitch_mm: [0.0; 3],
            pull_n: None,
        }),
        dynamic_factor: Some(0.8),
        ..level([0.0, 0.0, 1.0])
    };
    let error = operation_loads(&weights, &request).expect_err("five missing inputs");
    assert_eq!(
        error.problems,
        [
            OperationInputProblem::TravelDirectionNotLevel,
            OperationInputProblem::CurveWithoutSpeed,
            OperationInputProblem::CurveWithoutRadius,
            OperationInputProblem::TowingWithoutPull,
            OperationInputProblem::DynamicFactorBelowOne(0.8),
        ]
    );
    let message = error.to_string();
    for expected in [
        "the travel direction has no level part",
        "a curve needs the travel speed",
        "a curve needs its radius",
        "towing needs the pull at the hitch",
        "the dynamic factor 0.8 is not 1 or more",
    ] {
        assert!(message.contains(expected), "{message}");
    }

    // Straight travel at a speed is a valid input and adds no load.
    let request = OperationRequest {
        speed_km_h: Some(10.0),
        ..level(FORWARD)
    };
    let loads = operation_loads(&weights, &request).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(loads.parts[0].centrifugal_n, 0.0);
    assert!(close(
        loads.parts[0].normal_n,
        -100.0 * STANDARD_GRAVITY_M_S2
    ));
}
