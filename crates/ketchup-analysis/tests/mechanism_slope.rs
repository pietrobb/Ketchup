//! Tip-over and sliding on a slope (mechanism checks, roadmap D6 and case 1.3): the ground
//! leans by the slope angle, so the weights lean the other way, and the check reports the
//! steepest slope the machine stands on and what happens beyond it.

use ketchup_analysis::mechanism::{
    Anchor, Carries, InputProblem, PlanarBody, PlanarContact, PlanarLoad, PlanarMechanism,
    PlanarPoint, PlanarSpring, SlopeCheck, SlopeFailure, SlopeLimit, SlopeSettings, SolveSettings,
    slope_limits,
};

const G: f64 = 9.80665;
const RESOLUTION_RAD: f64 = 1e-5;

fn ground(at_mm: [f64; 2]) -> PlanarPoint {
    PlanarPoint {
        on: Anchor::Ground,
        at_mm,
    }
}

fn on(body: usize, at_mm: [f64; 2]) -> PlanarPoint {
    PlanarPoint {
        on: Anchor::Body(body),
        at_mm,
    }
}

fn wheel(name: &str, body: usize, x_mm: f64, friction: f64) -> PlanarContact {
    PlanarContact {
        name: name.to_owned(),
        point: on(body, [x_mm, 0.0]),
        surface: ground([x_mm, 0.0]),
        normal: [0.0, 1.0],
        friction_coefficient: friction,
    }
}

fn weight(body: usize, centre_of_mass_mm: [f64; 2], mass_kg: f64) -> PlanarLoad {
    PlanarLoad::Weight {
        body,
        centre_of_mass_mm,
        mass_kg,
        gravity_m_per_s2: [0.0, -G],
    }
}

/// A cart seen from behind: its two wheels 1200 mm apart (or `track_mm`), gripping the
/// ground sideways with `friction`, and 500 kg at the given centre of gravity.
fn cart(track_mm: f64, centre_of_gravity_mm: [f64; 2], friction: f64) -> PlanarMechanism {
    PlanarMechanism {
        bodies: vec![PlanarBody {
            name: "cart".to_owned(),
            centre_mm: [0.0, centre_of_gravity_mm[1]],
        }],
        springs: Vec::new(),
        pins: Vec::new(),
        contacts: vec![
            wheel("left wheel", 0, -track_mm / 2.0, friction),
            wheel("right wheel", 0, track_mm / 2.0, friction),
        ],
        members: Vec::new(),
        permanent_loads: vec![weight(0, centre_of_gravity_mm, 500.0)],
        ramped_loads: Vec::new(),
    }
}

fn settings(steepest_deg: f64) -> SlopeSettings {
    SlopeSettings {
        steepest_rad: steepest_deg.to_radians(),
        resolution_rad: RESOLUTION_RAD,
        solve: SolveSettings::default(),
    }
}

fn check(model: &PlanarMechanism, steepest_deg: f64) -> SlopeCheck {
    match slope_limits(model, &settings(steepest_deg)) {
        Ok(check) => check,
        Err(error) => panic!("the model is valid: {error}"),
    }
}

#[track_caller]
fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not within {relative} of {expected}"
    );
}

/// The limit of a failing direction: the steepest slope it holds, the slope it fails at,
/// the load fraction and how it fails.
#[track_caller]
fn fails(limit: &SlopeLimit) -> (f64, f64, f64, &SlopeFailure) {
    match limit {
        SlopeLimit::Fails {
            holds_up_to_rad,
            fails_at_rad,
            load_fraction,
            failure,
        } => (*holds_up_to_rad, *fails_at_rad, *load_fraction, failure),
        SlopeLimit::Holds { .. } => panic!("expected a failure, got {limit:?}"),
    }
}

#[track_caller]
fn tips_at(limit: &SlopeLimit, expected_rad: f64, lifted_contact: &str) {
    let (holds, fails_at, _, failure) = fails(limit);
    close(holds, expected_rad, 1e-3);
    assert!(holds < fails_at && fails_at - holds <= RESOLUTION_RAD);
    match failure {
        SlopeFailure::TipsOver { lifted } => assert_eq!(lifted, &vec![lifted_contact.to_owned()]),
        other => panic!("expected a tip-over, got {other:?}"),
    }
}

#[test]
fn a_cart_across_a_slope_tips_where_the_resultant_leaves_the_wheel_track() {
    // Half the track over the height of the centre of gravity: tan θ = 600 / 800.
    let check = check(&cart(1200.0, [0.0, 800.0], 1.0), 60.0);
    let expected = (600.0_f64 / 800.0).atan();
    // Uphill towards +x: the right wheel is the uphill one and lifts.
    tips_at(&check.rising_towards_plus_x, expected, "right wheel");
    tips_at(&check.rising_towards_minus_x, expected, "left wheel");
}

#[test]
fn a_centre_of_gravity_off_the_middle_tips_sooner_towards_its_side() {
    // 100 mm right of the middle: 700 mm to the left wheel, 500 mm to the right one.
    let check = check(&cart(1200.0, [100.0, 800.0], 1.0), 60.0);
    tips_at(
        &check.rising_towards_plus_x,
        (700.0_f64 / 800.0).atan(),
        "right wheel",
    );
    tips_at(
        &check.rising_towards_minus_x,
        (500.0_f64 / 800.0).atan(),
        "left wheel",
    );
}

#[test]
fn a_cart_on_slippery_ground_slides_before_it_tips() {
    // μ = 0.5 holds up to tan θ = 0.5, below the tip-over at tan θ = 0.75.
    let check = check(&cart(1200.0, [0.0, 800.0], 0.5), 60.0);
    for limit in [&check.rising_towards_plus_x, &check.rising_towards_minus_x] {
        let (holds, fails_at, _, failure) = fails(limit);
        close(holds, 0.5_f64.atan(), 1e-3);
        assert!(fails_at - holds <= RESOLUTION_RAD);
        match failure {
            SlopeFailure::Slides { slipping } => {
                let mut slipping = slipping.clone();
                slipping.sort();
                assert_eq!(slipping, vec!["left wheel", "right wheel"]);
            }
            other => panic!("expected sliding, got {other:?}"),
        }
    }
}

#[test]
fn the_contents_raise_the_centre_of_gravity_and_lower_the_tip_angle() {
    // A 600 mm track; 200 kg of cart at 400 mm and 300 kg of contents at 1000 mm: together
    // at 760 mm. μ = 1 slides at 45°, above both tip-over angles.
    let mut model = cart(600.0, [0.0, 400.0], 1.0);
    model.permanent_loads = vec![weight(0, [0.0, 400.0], 200.0)];
    let empty = check(&model, 60.0);
    tips_at(
        &empty.rising_towards_plus_x,
        (300.0_f64 / 400.0).atan(),
        "right wheel",
    );
    model.ramped_loads = vec![weight(0, [0.0, 1000.0], 300.0)];
    let full = check(&model, 60.0);
    tips_at(
        &full.rising_towards_plus_x,
        (300.0_f64 / 760.0).atan(),
        "right wheel",
    );
    let (_, _, load_fraction, _) = fails(&full.rising_towards_plus_x);
    assert_eq!(load_fraction, 1.0);
}

#[test]
fn a_wide_low_machine_holds_up_to_the_steepest_slope_checked() {
    // Tips at atan(1000 / 300) ≈ 73°, slides at 45°: nothing happens up to 30°.
    let check = check(&cart(2000.0, [0.0, 300.0], 1.0), 30.0);
    for limit in [&check.rising_towards_plus_x, &check.rising_towards_minus_x] {
        match limit {
            SlopeLimit::Holds { steepest_rad } => close(*steepest_rad, 30_f64.to_radians(), 1e-12),
            other => panic!("expected it to hold, got {other:?}"),
        }
    }
}

/// The cart with its body on two stiff springs 800 mm apart above an axle that carries the
/// wheels, held sideways by a stiff rod: 100 kg of axle at 150 mm and 400 kg of body at
/// 800 mm.
fn sprung_cart() -> PlanarMechanism {
    let spring =
        |name: &str, ends: [PlanarPoint; 2], stiffness: f64, free_length: f64| PlanarSpring {
            name: name.to_owned(),
            ends,
            stiffness_n_per_mm: stiffness,
            free_length_mm: free_length,
            carries: Carries::PushAndPull,
        };
    PlanarMechanism {
        bodies: vec![
            PlanarBody {
                name: "axle".to_owned(),
                centre_mm: [0.0, 150.0],
            },
            PlanarBody {
                name: "body".to_owned(),
                centre_mm: [0.0, 800.0],
            },
        ],
        springs: vec![
            spring(
                "left spring",
                [on(0, [-400.0, 300.0]), on(1, [-400.0, 500.0])],
                1_000_000.0,
                200.0,
            ),
            spring(
                "right spring",
                [on(0, [400.0, 300.0]), on(1, [400.0, 500.0])],
                1_000_000.0,
                200.0,
            ),
            spring(
                "side rod",
                [on(0, [-400.0, 400.0]), on(1, [400.0, 400.0])],
                100_000.0,
                800.0,
            ),
        ],
        pins: Vec::new(),
        contacts: vec![
            wheel("left wheel", 0, -600.0, 1.0),
            wheel("right wheel", 0, 600.0, 1.0),
        ],
        members: Vec::new(),
        permanent_loads: vec![
            weight(0, [0.0, 150.0], 100.0),
            weight(1, [0.0, 800.0], 400.0),
        ],
        ramped_loads: Vec::new(),
    }
}

#[test]
fn two_bodies_on_stiff_springs_tip_about_their_common_centre_of_gravity() {
    // (100 · 150 + 400 · 800) / 500 = 670 mm: tan θ = 600 / 670.
    let check = check(&sprung_cart(), 60.0);
    let expected = (600.0_f64 / 670.0).atan();
    tips_at(&check.rising_towards_plus_x, expected, "right wheel");
    tips_at(&check.rising_towards_minus_x, expected, "left wheel");
}

#[test]
fn a_slope_check_with_a_bad_range_lists_every_problem() {
    let model = cart(1200.0, [0.0, 800.0], 1.0);
    for (steepest_deg, resolution_rad) in [(0.0, RESOLUTION_RAD), (90.0, RESOLUTION_RAD)] {
        let bad = SlopeSettings {
            resolution_rad,
            ..settings(steepest_deg)
        };
        match slope_limits(&model, &bad) {
            Err(error) => assert!(
                error
                    .problems
                    .iter()
                    .any(|problem| matches!(problem, InputProblem::SteepestSlope { .. })),
                "{error}"
            ),
            Ok(check) => panic!("a slope of {steepest_deg}° is refused, got {check:?}"),
        }
    }
    let mut broken = model;
    broken.bodies.clear();
    let bad = SlopeSettings {
        resolution_rad: f64::NAN,
        ..settings(f64::NAN)
    };
    match slope_limits(&broken, &bad) {
        Err(error) => {
            assert!(error.problems.contains(&InputProblem::NoBodies), "{error}");
            assert!(
                error
                    .problems
                    .iter()
                    .any(|problem| matches!(problem, InputProblem::SteepestSlope { .. })),
                "{error}"
            );
            assert!(
                error.problems.iter().any(|problem| matches!(
                    problem,
                    InputProblem::NotFinite { quantity, .. } if *quantity == "resolution"
                )),
                "{error}"
            );
            assert!(error.to_string().contains("steepest slope"), "{error}");
        }
        Ok(check) => panic!("a broken model is refused, got {check:?}"),
    }
}
