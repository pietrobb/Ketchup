//! Mechanism checks B4: named load cases of the towed cart of roadmap case 1.3
//! carrying a bin of wheat, the resultant of every case checked by hand, and a
//! refusal that lists every missing input of every case instead of reading it as zero.

use super::program_access::apply_source;
use super::self_weight::{CART, loads};
use super::*;
use ketchup_application::contents::{ContentsReason, ContentsRequest, FillLevel, WallSurface};
use ketchup_application::gravity_loads::{GravityLoads, STANDARD_GRAVITY_M_S2};
use ketchup_application::load_cases::{
    CaseProblem, LoadCase, LoadCaseLoads, LoadCaseProblem, LoadCasesError, NOT_INCLUDED, load_cases,
};
use ketchup_application::operation_loads::{
    Curve, OperationInputProblem, OperationRequest, Towing, Turn,
};
use ketchup_model::document::InstancePath;
use ketchup_model::mechanism_catalogue::MechanismCatalogue;

/// An open steel bin standing on the cart's frame (top at z = 340): its hollow
/// 800 × 550 mm and 400 mm deep over a 5 mm floor.
const BIN_ON_CART: &str = "b = box(\"zásobník\", (808, 558, 405), at = (-100, 21, 340), material = \"steel\")\n\
    i = box(\"dutina\", (800, 550, 401), at = (-96, 25, 345), tool = True)\n\
    subtract(b, i)\n";
const FORWARD: [f64; 3] = [-1.0, 0.0, 0.0];
const CART_KG: f64 = 236.128;
/// The bin's steel: (808 · 558 · 405 − 800 · 550 · 400) mm³ at 7850 kg/m³.
const BIN_KG: f64 = 6_599_920.0e-9 * 7850.0;
/// Wheat to the brim: 0.8 · 0.55 · 0.4 m³ at the upper unit weight 9 kN/m³.
const WHEAT_N: f64 = 0.176 * 9000.0;

struct CartWithBin {
    app: KetchupApp,
    weights: GravityLoads,
    bin: InstancePath,
}

fn cart_with_bin() -> CartWithBin {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(
            &mut app,
            apply_source(&format!("{CART}{BIN_ON_CART}")),
            false,
        )
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let (weights, _) = loads(&app);
    let weights = weights.unwrap_or_else(|error| panic!("{error}"));
    let bin = weights
        .parts
        .iter()
        .find(|part| part.name == "zásobník")
        .unwrap_or_else(|| panic!("the bin is weighed: {weights:?}"))
        .instance_path
        .clone();
    CartWithBin { app, weights, bin }
}

fn run(
    cart: &CartWithBin,
    weights: &GravityLoads,
    cases: &[LoadCase<'_>],
) -> Result<Vec<LoadCaseLoads>, LoadCasesError> {
    let snapshot = cart.app.document.current();
    let exact = cart.app.exact_results_for_snapshot(&snapshot);
    load_cases(
        &snapshot,
        exact,
        &MechanismCatalogue::standard().unwrap(),
        weights,
        cases,
    )
}

fn level() -> OperationRequest {
    OperationRequest {
        forward: FORWARD,
        slope_along_percent: 0.0,
        slope_across_percent: 0.0,
        speed_km_h: None,
        curve: None,
        towing: None,
        dynamic_factor: None,
    }
}

fn wheat(bin: &InstancePath) -> ContentsRequest<'_> {
    ContentsRequest {
        container: bin,
        material: "wheat",
        fill: FillLevel::Brim,
        wall: WallSurface::Slippery,
    }
}

fn close(actual: f64, expected: f64, scale: f64) -> bool {
    (actual - expected).abs() <= 1.0e-9 * scale
}

/// "Empty", "full", "full in a 6 m left curve at 12 km/h" and "full on a 10 %
/// slope pulled with 500 N" in one run: each resultant is the hand calculation.
#[test]
fn four_named_cases_of_the_cart_with_a_bin_of_wheat_add_up_to_the_hand_calculation() {
    let cart = cart_with_bin();
    let g = STANDARD_GRAVITY_M_S2;
    let cart_kg: f64 = cart
        .weights
        .parts
        .iter()
        .filter(|part| part.name != "zásobník")
        .map(|part| part.mass_kg)
        .sum();
    assert!(close(cart_kg, CART_KG, CART_KG), "{:?}", cart.weights);
    let empty_kg = CART_KG + BIN_KG;
    assert!(close(cart.weights.mass_kg(), empty_kg, empty_kg));

    let hitch_mm = [-200.0, 300.0, 320.0];
    let in_curve = OperationRequest {
        speed_km_h: Some(12.0),
        curve: Some(Curve {
            radius_m: Some(6.0),
            turn: Turn::Left,
        }),
        ..level()
    };
    let on_slope = OperationRequest {
        slope_along_percent: 10.0,
        towing: Some(Towing {
            hitch_mm,
            pull_n: Some(500.0),
        }),
        ..level()
    };
    let full = || vec![wheat(&cart.bin)];
    let cases = [
        LoadCase {
            name: "prázdny",
            fills: Vec::new(),
            operation: level(),
        },
        LoadCase {
            name: "plný",
            fills: full(),
            operation: level(),
        },
        LoadCase {
            name: "plný v zákrute",
            fills: full(),
            operation: in_curve,
        },
        LoadCase {
            name: "plný na svahu s ťahom",
            fills: full(),
            operation: on_slope,
        },
    ];
    let computed = run(&cart, &cart.weights, &cases).unwrap_or_else(|error| panic!("{error}"));
    let names: Vec<&str> = computed.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(
        names,
        ["prázdny", "plný", "plný v zákrute", "plný na svahu s ťahom"]
    );

    let empty_n = empty_kg * g;
    let full_kg = empty_kg + WHEAT_N / g;
    let full_n = empty_n + WHEAT_N;
    let v = 12.0 / 3.6;
    let alpha = 0.1_f64.atan();
    // Model axes: forward and the pull −X, right +Y, the ground −Z.
    let expected = [
        [0.0, 0.0, -empty_n],
        [0.0, 0.0, -full_n],
        [0.0, full_kg * v * v / 6.0, -full_n],
        [full_n * alpha.sin() - 500.0, 0.0, -full_n * alpha.cos()],
    ];
    for (case, want) in computed.iter().zip(expected) {
        let force = case.force_n();
        for (got, want) in force.iter().zip(want) {
            assert!(
                close(*got, want, full_n),
                "{}: {force:?}, by hand {want:?}",
                case.name
            );
        }
        assert!(
            case.inputs.iter().any(|line| line == NOT_INCLUDED),
            "{}: {:?}",
            case.name,
            case.inputs
        );
    }

    let empty = &computed[0];
    assert!(empty.contents.is_empty());
    assert_eq!(empty.loads.parts.len(), 5);
    assert!(empty.inputs.iter().any(|line| line == "empty: no contents"));

    let in_curve = &computed[2];
    assert_eq!(in_curve.loads.parts.len(), 6);
    assert!(close(in_curve.mass_kg(), full_kg, full_kg));
    let wheat = in_curve
        .loads
        .parts
        .last()
        .unwrap_or_else(|| panic!("{in_curve:?}"));
    assert_eq!(wheat.name, "contents of zásobník");
    assert!(close(wheat.mass_kg, WHEAT_N / g, full_kg), "{wheat:?}");
    for (got, want) in wheat.point_mm.iter().zip([304.0, 300.0, 545.0]) {
        assert!(close(*got, want, 1000.0), "{wheat:?}");
    }
    assert!(close(
        wheat.centrifugal_n,
        -WHEAT_N / g * v * v / 6.0,
        full_n
    ));
    assert!(
        in_curve
            .inputs
            .iter()
            .any(|line| line.starts_with("contents of \"zásobník\": Wheat, 400 mm deep")),
        "{:?}",
        in_curve.inputs
    );
    assert!(
        in_curve
            .inputs
            .iter()
            .any(|line| line == "left curve of 6 m")
    );
    assert!(
        computed[3]
            .inputs
            .iter()
            .any(|line| line == "pull 500 N at the hitch (-200, 300, 320) mm"),
        "{:?}",
        computed[3].inputs
    );
}

/// An unknown bulk solid, a curve with no radius, a repeated name, a bin filled
/// twice, a bin whose own weight is missing and no case at all: every problem
/// is listed with its case and nothing is computed.
#[test]
fn missing_inputs_of_every_case_are_listed_and_no_case_is_computed() {
    let cart = cart_with_bin();
    let cases = [
        LoadCase {
            name: "plný",
            fills: vec![ContentsRequest {
                material: "piesok",
                ..wheat(&cart.bin)
            }],
            operation: level(),
        },
        LoadCase {
            name: "plný v zákrute",
            fills: vec![wheat(&cart.bin)],
            operation: OperationRequest {
                speed_km_h: Some(12.0),
                curve: Some(Curve {
                    radius_m: None,
                    turn: Turn::Right,
                }),
                ..level()
            },
        },
        LoadCase {
            name: "plný",
            fills: vec![wheat(&cart.bin), wheat(&cart.bin)],
            operation: level(),
        },
    ];
    let error = run(&cart, &cart.weights, &cases).expect_err("four problems");
    let found: Vec<(&str, &LoadCaseProblem)> = error
        .problems
        .iter()
        .map(|CaseProblem { case, problem }| (case.as_str(), problem))
        .collect();
    assert_eq!(found.len(), 4, "{error}");
    assert!(
        matches!(
            found[0],
            ("plný", LoadCaseProblem::Contents(ContentsReason::UnknownMaterial { material, .. }))
                if *material == "piesok"
        ),
        "{error}"
    );
    assert_eq!(
        found[1..],
        [
            (
                "plný v zákrute",
                &LoadCaseProblem::Operation(OperationInputProblem::CurveWithoutRadius)
            ),
            ("plný", &LoadCaseProblem::DuplicateName),
            (
                "plný",
                &LoadCaseProblem::FilledTwice {
                    container: "\"zásobník\"".to_owned()
                }
            ),
        ]
    );
    let message = error.to_string();
    for expected in [
        "\"plný\": the mechanism catalogue has no bulk material \"piesok\"",
        "\"plný v zákrute\": a curve needs its radius",
        "\"plný\": another case has the same name",
        "\"plný\": \"zásobník\" is filled twice in the case",
    ] {
        assert!(message.contains(expected), "{message}");
    }

    // The bin's contents without the bin's own weight would look like the whole.
    let mut without_bin = cart.weights.clone();
    without_bin.parts.retain(|part| part.name != "zásobník");
    let error = run(
        &cart,
        &without_bin,
        &[LoadCase {
            name: "plný",
            fills: vec![wheat(&cart.bin)],
            operation: level(),
        }],
    )
    .expect_err("the bin is not weighed");
    assert!(
        matches!(
            error.problems.as_slice(),
            [CaseProblem {
                problem: LoadCaseProblem::ContainerNotWeighed { .. },
                ..
            }]
        ),
        "{error}"
    );

    let error = run(&cart, &cart.weights, &[]).expect_err("no case");
    assert!(error.problems.is_empty());
    assert_eq!(
        error.to_string(),
        "load cases not computed: no case is given"
    );
}
