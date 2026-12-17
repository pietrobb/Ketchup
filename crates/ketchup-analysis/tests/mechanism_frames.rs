//! Flexible members in the planar mechanism (roadmap C1, frame deflections): each case is
//! checked against its Euler–Bernoulli hand calculation to 0.1 %.

use ketchup_analysis::mechanism::{
    Anchor, Carries, Change, ContactCondition, InputProblem, LoadStep, MechanismSolution, Outcome,
    PlanarBody, PlanarContact, PlanarLoad, PlanarMechanism, PlanarMember, PlanarPin, PlanarPoint,
    PlanarSpring, SolveSettings, solve_planar_mechanism,
};

/// Steel.
const E: f64 = 210_000.0;
const AREA: f64 = 1000.0;
const SECOND_MOMENT: f64 = 1.0e6;
const P: f64 = 1000.0;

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

fn node(name: &str, centre_mm: [f64; 2]) -> PlanarBody {
    PlanarBody {
        name: name.to_owned(),
        centre_mm,
    }
}

fn member(name: &str, ends: [PlanarPoint; 2]) -> PlanarMember {
    PlanarMember {
        name: name.to_owned(),
        ends,
        youngs_modulus_n_per_mm2: E,
        area_mm2: AREA,
        second_moment_mm4: SECOND_MOMENT,
    }
}

fn pin(name: &str, ends: [PlanarPoint; 2]) -> PlanarPin {
    PlanarPin {
        name: name.to_owned(),
        ends,
    }
}

/// A frictionless support under `point`, pushing up.
fn roller(name: &str, point: PlanarPoint) -> PlanarContact {
    PlanarContact {
        name: name.to_owned(),
        point,
        surface: ground(point.at_mm),
        normal: [0.0, 1.0],
        friction_coefficient: 0.0,
    }
}

fn down(body: usize, at_mm: [f64; 2], newtons: f64) -> PlanarLoad {
    PlanarLoad::Force {
        body,
        at_mm,
        force_n: [0.0, -newtons],
    }
}

fn empty(bodies: Vec<PlanarBody>) -> PlanarMechanism {
    PlanarMechanism {
        bodies,
        springs: Vec::new(),
        pins: Vec::new(),
        contacts: Vec::new(),
        members: Vec::new(),
        permanent_loads: Vec::new(),
        ramped_loads: Vec::new(),
    }
}

fn solve(model: &PlanarMechanism) -> MechanismSolution {
    match solve_planar_mechanism(model, &SolveSettings::default()) {
        Ok(solution) => solution,
        Err(error) => panic!("the model is valid: {error}"),
    }
}

fn settled(solution: &MechanismSolution) -> &LoadStep {
    assert_eq!(solution.outcome, Outcome::Settled, "{:?}", solution.outcome);
    match solution.steps.last() {
        Some(step) => step,
        None => panic!("at least one load step settles"),
    }
}

#[track_caller]
fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not within {relative} of {expected}"
    );
}

/// A 1000 mm cantilever built into the ground with 1000 N down at its tip:
/// δ = PL³/3EI, θ = PL²/2EI, and the built-in end carries M = PL.
#[test]
fn a_cantilever_bends_at_its_tip_as_pl3_over_3ei() {
    let length = 1000.0;
    let mut model = empty(vec![node("tip", [length, 0.0])]);
    model.members = vec![member("arm", [ground([0.0, 0.0]), on(0, [length, 0.0])])];
    model.ramped_loads = vec![down(0, [length, 0.0], P)];
    let solution = solve(&model);
    let step = settled(&solution);
    let tip = step.poses[0];
    close(
        tip.displacement_mm[1],
        -P * length.powi(3) / (3.0 * E * SECOND_MOMENT),
        1e-3,
    );
    close(
        tip.rotation_rad,
        -P * length.powi(2) / (2.0 * E * SECOND_MOMENT),
        1e-3,
    );
    let arm = step.members[0];
    // The beam twists the ground clockwise and lifts its tip end with the load.
    close(arm.end_moments_nmm[0], -P * length, 1e-3);
    assert!(arm.end_moments_nmm[1].abs() < 1e-3 * P * length, "{arm:?}");
    close(arm.shear_n, P, 1e-3);
    // The bent chord tilts by δ/L, so the load pulls along it by P·δ/L ≈ 1.6 N.
    assert!(arm.axial_n.abs() < 1e-2 * P, "{arm:?}");
}

/// A 2000 mm beam on a pin and a roller, in two members meeting under the load at
/// mid-span: δ = PL³/48EI and each support carries P/2.
#[test]
fn a_simply_supported_beam_sags_at_mid_span_as_pl3_over_48ei() {
    let span = 2000.0;
    let mut model = empty(vec![
        node("left end", [0.0, 0.0]),
        node("middle", [span / 2.0, 0.0]),
        node("right end", [span, 0.0]),
    ]);
    model.members = vec![
        member("left half", [on(0, [0.0, 0.0]), on(1, [span / 2.0, 0.0])]),
        member("right half", [on(1, [span / 2.0, 0.0]), on(2, [span, 0.0])]),
    ];
    model.pins = vec![pin("bearing", [ground([0.0, 0.0]), on(0, [0.0, 0.0])])];
    model.contacts = vec![roller("roller", on(2, [span, 0.0]))];
    model.ramped_loads = vec![down(1, [span / 2.0, 0.0], P)];
    let solution = solve(&model);
    let step = settled(&solution);
    close(
        step.poses[1].displacement_mm[1],
        -P * span.powi(3) / (48.0 * E * SECOND_MOMENT),
        1e-3,
    );
    close(step.pins[0].force_on_second_n[1], P / 2.0, 1e-3);
    close(step.contacts[0].normal_n, P / 2.0, 1e-3);
    // The largest moment, PL/4, is under the load.
    close(
        step.members[0].end_moments_nmm[1].abs(),
        P * span / 4.0,
        1e-3,
    );
}

/// A beam over three supports with two 2000 mm spans and the load in the middle of the
/// first: a rigid model cannot split it, the bending one gives 13P/32, 11P/16 and −3P/32.
fn continuous_beam(far_end_pinned: bool) -> PlanarMechanism {
    let span = 2000.0;
    let mut model = empty(vec![
        node("A", [0.0, 0.0]),
        node("load", [span / 2.0, 0.0]),
        node("B", [span, 0.0]),
        node("C", [2.0 * span, 0.0]),
    ]);
    model.members = vec![
        member("A-load", [on(0, [0.0, 0.0]), on(1, [span / 2.0, 0.0])]),
        member("load-B", [on(1, [span / 2.0, 0.0]), on(2, [span, 0.0])]),
        member("B-C", [on(2, [span, 0.0]), on(3, [2.0 * span, 0.0])]),
    ];
    model.pins = vec![pin("A", [ground([0.0, 0.0]), on(0, [0.0, 0.0])])];
    model.contacts = vec![roller("B", on(2, [span, 0.0]))];
    let far_end = on(3, [2.0 * span, 0.0]);
    if far_end_pinned {
        model.pins.push(pin("C", [ground(far_end.at_mm), far_end]));
    } else {
        model.contacts.push(roller("C", far_end));
    }
    model.ramped_loads = vec![down(1, [span / 2.0, 0.0], P)];
    model
}

#[test]
fn a_beam_over_three_supports_pulls_on_the_far_one_by_three_32nds_of_the_load() {
    let solution = solve(&continuous_beam(true));
    let step = settled(&solution);
    close(step.pins[0].force_on_second_n[1], 13.0 * P / 32.0, 1e-3);
    close(step.contacts[0].normal_n, 11.0 * P / 16.0, 1e-3);
    close(step.pins[1].force_on_second_n[1], -3.0 * P / 32.0, 1e-3);
}

#[test]
fn a_far_end_that_only_rests_lifts_and_the_load_splits_in_half() {
    let solution = solve(&continuous_beam(false));
    let step = settled(&solution);
    close(step.pins[0].force_on_second_n[1], P / 2.0, 1e-3);
    close(step.contacts[0].normal_n, P / 2.0, 1e-3);
    assert_eq!(step.contacts[1].condition, ContactCondition::Lifted);
    assert!(
        step.poses[3].displacement_mm[1] > 0.0,
        "{:?}",
        step.poses[3]
    );
    assert!(
        solution
            .changes
            .iter()
            .any(|change| change.element == "C" && change.change == Change::LiftsOff),
        "{:?}",
        solution.changes
    );
}

/// The beam of the simply supported case on a 50 N/mm spring instead of the roller: the
/// spring takes P/2 and sinks 10 mm, the middle sinks half of that plus PL³/48EI. A soft
/// spring under a stiff frame is a support, not a free motion.
#[test]
fn a_frame_on_a_soft_spring_sinks_by_the_spring_plus_its_bending() {
    let span = 2000.0;
    let stiffness = 50.0;
    let mut model = empty(vec![
        node("left end", [0.0, 0.0]),
        node("middle", [span / 2.0, 0.0]),
        node("right end", [span, 0.0]),
    ]);
    model.members = vec![
        member("left half", [on(0, [0.0, 0.0]), on(1, [span / 2.0, 0.0])]),
        member("right half", [on(1, [span / 2.0, 0.0]), on(2, [span, 0.0])]),
    ];
    model.pins = vec![pin("bearing", [ground([0.0, 0.0]), on(0, [0.0, 0.0])])];
    model.springs = vec![PlanarSpring {
        name: "spring".to_owned(),
        ends: [ground([span, -200.0]), on(2, [span, 0.0])],
        stiffness_n_per_mm: stiffness,
        free_length_mm: 200.0,
        carries: Carries::PushAndPull,
    }];
    model.ramped_loads = vec![down(1, [span / 2.0, 0.0], P)];
    let solution = solve(&model);
    let step = settled(&solution);
    let spring_sink = P / 2.0 / stiffness;
    close(step.poses[2].displacement_mm[1], -spring_sink, 1e-3);
    close(
        step.poses[1].displacement_mm[1],
        -(spring_sink / 2.0 + P * span.powi(3) / (48.0 * E * SECOND_MOMENT)),
        1e-3,
    );
    close(step.springs[0].tension_n, -P / 2.0, 1e-3);
}

/// A 1000 mm lever on a pin, drawn level, pulled round by a 10 N/mm spring from 1000 mm
/// below the pin, which reaches its free length only with the lever 60° down. There the
/// spring is free, so the member, turned whole through 60°, is neither bent nor stretched
/// (a member that did not turn with its chord would carry about 4·E·I/L per radian).
#[test]
fn a_member_turned_through_60_degrees_carries_nothing() {
    let length = 1000.0;
    let anchor = [0.0, -length];
    let turn = (-60.0_f64).to_radians();
    let tip = [length, 0.0];
    let settled_tip = [length * turn.cos(), length * turn.sin()];
    let mut model = empty(vec![node("eye", [0.0, 0.0]), node("tip", tip)]);
    model.pins = vec![pin("pivot", [ground([0.0, 0.0]), on(0, [0.0, 0.0])])];
    model.members = vec![member("lever", [on(0, [0.0, 0.0]), on(1, tip)])];
    model.springs = vec![PlanarSpring {
        name: "puller".to_owned(),
        ends: [ground(anchor), on(1, tip)],
        stiffness_n_per_mm: 10.0,
        free_length_mm: (settled_tip[0] - anchor[0]).hypot(settled_tip[1] - anchor[1]),
        carries: Carries::PushAndPull,
    }];
    let solution = solve(&model);
    let step = settled(&solution);
    let moved = step.poses[1].position_of(tip);
    close(moved[0], settled_tip[0], 1e-3);
    close(moved[1], settled_tip[1], 1e-3);
    close(step.poses[1].rotation_rad, turn, 1e-3);
    let lever = step.members[0];
    assert!(lever.axial_n.abs() < 1e-2, "{lever:?}");
    assert!(lever.shear_n.abs() < 1e-2, "{lever:?}");
    for moment in lever.end_moments_nmm {
        assert!(moment.abs() < 1.0, "{lever:?}");
    }
}

#[test]
fn every_problem_of_a_member_is_listed_at_once() {
    let mut model = empty(vec![node("part", [0.0, 0.0])]);
    let mut weak = member("weak", [ground([0.0, 0.0]), on(0, [500.0, 0.0])]);
    weak.youngs_modulus_n_per_mm2 = 0.0;
    weak.second_moment_mm4 = f64::NAN;
    model.members = vec![
        weak,
        member("stub", [ground([100.0, 0.0]), on(0, [100.0, 0.0])]),
        member("inside", [on(0, [0.0, 0.0]), on(0, [300.0, 0.0])]),
    ];
    let Err(error) = solve_planar_mechanism(&model, &SolveSettings::default()) else {
        panic!("the members cannot be solved");
    };
    let expected = [
        InputProblem::NotPositive {
            element: "weak".to_owned(),
            quantity: "Young's modulus",
            value: 0.0,
        },
        InputProblem::NotFinite {
            element: "weak".to_owned(),
            quantity: "second moment of area",
        },
        InputProblem::NotPositive {
            element: "stub".to_owned(),
            quantity: "length",
            value: 0.0,
        },
        InputProblem::OneBody {
            element: "inside".to_owned(),
        },
    ];
    for problem in &expected {
        assert!(error.problems.contains(problem), "{problem:?} in {error:?}");
    }
}
