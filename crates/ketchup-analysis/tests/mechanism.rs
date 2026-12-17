use ketchup_analysis::mechanism::{
    Anchor, Carries, Change, ContactCondition, InputProblem, LoadStep, MechanismSolution, Outcome,
    PlanarBody, PlanarContact, PlanarLoad, PlanarMechanism, PlanarPin, PlanarPoint, PlanarSpring,
    SolveSettings, StateChange, solve_planar_mechanism,
};

const G: f64 = 9.80665;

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

fn body(name: &str, centre_mm: [f64; 2]) -> PlanarBody {
    PlanarBody {
        name: name.to_owned(),
        centre_mm,
    }
}

fn spring(name: &str, ends: [PlanarPoint; 2], stiffness: f64, free_length: f64) -> PlanarSpring {
    PlanarSpring {
        name: name.to_owned(),
        ends,
        stiffness_n_per_mm: stiffness,
        free_length_mm: free_length,
        carries: Carries::PushAndPull,
    }
}

fn rest(name: &str, point: PlanarPoint, friction: f64) -> PlanarContact {
    PlanarContact {
        name: name.to_owned(),
        point,
        surface: ground(point.at_mm),
        normal: [0.0, 1.0],
        friction_coefficient: friction,
    }
}

fn force(body: usize, at_mm: [f64; 2], force_n: [f64; 2]) -> PlanarLoad {
    PlanarLoad::Force {
        body,
        at_mm,
        force_n,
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

fn last(solution: &MechanismSolution) -> &LoadStep {
    match solution.steps.last() {
        Some(step) => step,
        None => panic!("at least one load step converges"),
    }
}

fn step_at(solution: &MechanismSolution, fraction: f64) -> &LoadStep {
    match solution
        .steps
        .iter()
        .find(|step| (step.load_fraction - fraction).abs() < 1e-9)
    {
        Some(step) => step,
        None => panic!("no converged step at {fraction}"),
    }
}

#[track_caller]
fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not within {relative} of {expected}"
    );
}

fn change(element: &str, load_fraction: f64, change: Change) -> StateChange {
    StateChange {
        element: element.to_owned(),
        load_fraction,
        change,
    }
}

fn has_change(solution: &MechanismSolution, expected: &StateChange) -> bool {
    solution.changes.iter().any(|found| {
        found.element == expected.element
            && found.change == expected.change
            && (found.load_fraction - expected.load_fraction).abs() < 1e-9
    })
}

/// A rigid beam 1000 mm long on a 50 N/mm spring at its left end and a 100 N/mm spring at
/// its right end, held sideways by a stiff spring, with 1000 N down 300 mm from the left.
/// The closed form ignores the sway of the tilted springs; a stiff guide keeps it under
/// 0.05 % (with a 10 N/mm guide the beam sways 1 mm and the right end sinks 3.003 mm).
fn beam_on_springs() -> PlanarMechanism {
    let mut model = empty(vec![body("beam", [500.0, 0.0])]);
    model.springs = vec![
        spring(
            "left",
            [ground([0.0, -200.0]), on(0, [0.0, 0.0])],
            50.0,
            200.0,
        ),
        spring(
            "right",
            [ground([1000.0, -200.0]), on(0, [1000.0, 0.0])],
            100.0,
            200.0,
        ),
        spring(
            "guide",
            [ground([-200.0, 0.0]), on(0, [0.0, 0.0])],
            1000.0,
            200.0,
        ),
    ];
    model.ramped_loads = vec![force(0, [300.0, 0.0], [0.0, -1000.0])];
    model
}

#[test]
fn a_beam_on_two_springs_settles_where_the_closed_form_puts_it() {
    let solution = solve(&beam_on_springs());
    assert_eq!(solution.outcome, Outcome::Settled);
    // R1 = 1000·700/1000 = 700 N → 14 mm; R2 = 300 N → 3 mm.
    let full = last(&solution);
    close(full.poses[0].position_of([0.0, 0.0])[1], -14.0, 1e-3);
    close(full.poses[0].position_of([1000.0, 0.0])[1], -3.0, 1e-3);
    close(full.springs[0].tension_n, -700.0, 1e-3);
    close(full.springs[1].tension_n, -300.0, 1e-3);
    let half = step_at(&solution, 0.5);
    close(half.poses[0].position_of([0.0, 0.0])[1], -7.0, 1e-3);
    assert_eq!(solution.steps.len(), 11);
    assert!(full.residual_n < 1e-3, "{}", full.residual_n);
}

/// The two-wheel towed cart of case 1.3: hitch at x = 0, 400 mm high; the axle's wheel on
/// the ground at x = 1500 mm; 236.128 kg at the given centre of gravity.
fn cart(centre_of_gravity_x_mm: f64) -> PlanarMechanism {
    let mut model = empty(vec![body("cart", [1200.0, 500.0])]);
    model.pins = vec![PlanarPin {
        name: "hitch".to_owned(),
        ends: [ground([0.0, 400.0]), on(0, [0.0, 400.0])],
    }];
    model.contacts = vec![rest("wheel", on(0, [1500.0, 0.0]), 0.0)];
    model.ramped_loads = vec![PlanarLoad::Weight {
        body: 0,
        centre_of_mass_mm: [centre_of_gravity_x_mm, 500.0],
        mass_kg: 236.128,
        gravity_m_per_s2: [0.0, -G],
    }];
    model
}

#[test]
fn the_towed_cart_splits_its_weight_between_axle_and_hitch_by_the_moment_balance() {
    let weight = 236.128 * G;
    let solution = solve(&cart(1200.0));
    assert_eq!(solution.outcome, Outcome::Settled);
    let full = last(&solution);
    close(
        full.pins[0].force_on_second_n[1],
        weight * 300.0 / 1500.0,
        1e-3,
    );
    close(full.contacts[0].normal_n, weight * 1200.0 / 1500.0, 1e-3);
    assert!(full.pins[0].force_on_second_n[0].abs() < 1e-6 * weight);
    assert_eq!(full.contacts[0].condition, ContactCondition::Holds);
}

#[test]
fn a_centre_of_gravity_behind_the_axle_gives_a_negative_hitch_load() {
    let weight = 236.128 * G;
    let full_solution = solve(&cart(1700.0));
    let full = last(&full_solution);
    close(
        full.pins[0].force_on_second_n[1],
        -weight * 200.0 / 1500.0,
        1e-3,
    );
    close(full.contacts[0].normal_n, weight * 1700.0 / 1500.0, 1e-3);
}

/// A beam pinned at its left end, resting at its right end on the ground, with a permanent
/// 1000 N weight at its middle and a lift of 0 → 900 N at its tip. Optionally a 10 N/mm
/// spring under the tip holds it down.
fn lifted_beam(with_spring: bool) -> PlanarMechanism {
    let mut model = empty(vec![body("beam", [500.0, 0.0])]);
    model.pins = vec![PlanarPin {
        name: "pivot".to_owned(),
        ends: [ground([0.0, 0.0]), on(0, [0.0, 0.0])],
    }];
    model.contacts = vec![rest("tip rest", on(0, [1000.0, 0.0]), 0.0)];
    if with_spring {
        model.springs = vec![spring(
            "hold-down",
            [ground([1000.0, -300.0]), on(0, [1000.0, 0.0])],
            10.0,
            300.0,
        )];
    }
    model.permanent_loads = vec![force(0, [500.0, 0.0], [0.0, -1000.0])];
    model.ramped_loads = vec![force(0, [1000.0, 0.0], [0.0, 900.0])];
    model
}

#[test]
fn a_contact_lifts_off_at_the_load_where_its_reaction_reaches_zero() {
    let solution = solve(&lifted_beam(true));
    assert_eq!(solution.outcome, Outcome::Settled);
    // Tip reaction 500 − 900·f: still 50 N at f = 0.5, gone at f = 0.6 (540 N lift).
    close(step_at(&solution, 0.5).contacts[0].normal_n, 50.0, 1e-3);
    assert!(has_change(
        &solution,
        &change("tip rest", 0.6, Change::LiftsOff)
    ));
    let full = last(&solution);
    assert_eq!(full.contacts[0].condition, ContactCondition::Lifted);
    assert_eq!(full.contacts[0].normal_n, 0.0);
    // The spring alone takes the 400 N left over at the tip: 40 mm up.
    close(full.poses[0].position_of([1000.0, 0.0])[1], 40.0, 5e-3);
}

#[test]
fn a_pivot_with_nothing_holding_it_is_reported_as_a_free_motion() {
    let solution = solve(&lifted_beam(false));
    assert!(has_change(
        &solution,
        &change("tip rest", 0.6, Change::LiftsOff)
    ));
    let Outcome::Moves(motion) = &solution.outcome else {
        panic!("the beam swings about its pivot: {:?}", solution.outcome);
    };
    close(motion.load_fraction, 0.6, 1e-9);
    assert_eq!(motion.bodies.len(), 1);
    assert_eq!(motion.bodies[0].body, "beam");
    assert!(motion.slipping.is_empty());
    let at_pivot = motion.bodies[0].motion_of([0.0, 0.0]);
    let at_tip = motion.bodies[0].motion_of([1000.0, 0.0]);
    assert!(
        at_pivot[0].abs() < 1e-4 && at_pivot[1].abs() < 1e-4,
        "{at_pivot:?}"
    );
    assert!(at_tip[1].abs() > 0.5, "{at_tip:?}");
    assert_eq!(solution.steps.len(), 6, "fractions 0 to 0.5 settle");
}

/// A 100 kg block on two feet with friction 0.3, pulled sideways at ground level by
/// 0 → 400 N. It can hold μ·N = 294.2 N.
fn pulled_block() -> PlanarMechanism {
    let mut model = empty(vec![body("block", [0.0, 0.0])]);
    model.contacts = vec![
        rest("left foot", on(0, [-100.0, 0.0]), 0.3),
        rest("right foot", on(0, [100.0, 0.0]), 0.3),
    ];
    model.permanent_loads = vec![PlanarLoad::Weight {
        body: 0,
        centre_of_mass_mm: [0.0, 50.0],
        mass_kg: 100.0,
        gravity_m_per_s2: [0.0, -G],
    }];
    model.ramped_loads = vec![force(0, [0.0, 0.0], [400.0, 0.0])];
    model
}

#[test]
fn a_block_holds_by_friction_up_to_mu_n_and_slides_beyond_it() {
    let solution = solve(&pulled_block());
    let held = step_at(&solution, 0.7);
    let friction: f64 = held.contacts.iter().map(|contact| contact.friction_n).sum();
    close(friction, -280.0, 1e-6);
    assert!(
        held.contacts
            .iter()
            .all(|contact| contact.condition == ContactCondition::Holds)
    );
    let Outcome::Moves(motion) = &solution.outcome else {
        panic!("320 N is more than μ·N: {:?}", solution.outcome);
    };
    close(motion.load_fraction, 0.8, 1e-9);
    assert_eq!(motion.slipping, vec!["left foot", "right foot"]);
    let slide = motion.bodies[0].motion_of([0.0, 0.0]);
    close(slide[0].abs(), 1.0, 1e-6);
    assert!(slide[1].abs() < 1e-6 && motion.bodies[0].rotation_rad.abs() < 1e-9);
    assert!(has_change(
        &solution,
        &change("right foot", 0.8, Change::StartsSlipping)
    ));
}

/// A body hung on a chain (1000 N/mm, 1 mm stretched when built) above a 10 N/mm spring,
/// guided sideways by two soft springs, and lifted by 0 → 95 N.
fn chain_and_spring() -> PlanarMechanism {
    let mut model = empty(vec![body("weight", [0.0, 0.0])]);
    let mut chain = spring(
        "chain",
        [ground([0.0, 1000.0]), on(0, [0.0, 0.0])],
        1000.0,
        999.0,
    );
    chain.carries = Carries::PullOnly;
    model.springs = vec![
        chain,
        spring(
            "spring",
            [ground([0.0, -200.0]), on(0, [0.0, 0.0])],
            10.0,
            200.0,
        ),
        spring(
            "upper guide",
            [ground([-1000.0, 50.0]), on(0, [0.0, 50.0])],
            10.0,
            1000.0,
        ),
        spring(
            "lower guide",
            [ground([-1000.0, -50.0]), on(0, [0.0, -50.0])],
            10.0,
            1000.0,
        ),
    ];
    model.ramped_loads = vec![force(0, [0.0, 0.0], [0.0, 95.0])];
    model
}

#[test]
fn a_chain_goes_slack_instead_of_pushing() {
    let solution = solve(&chain_and_spring());
    assert_eq!(solution.outcome, Outcome::Settled);
    // Taut while F + 1000·(1 − u) = 10·u has u ≤ 1, i.e. F ≤ 10 N: 9.5 N holds, 19 N not.
    close(step_at(&solution, 0.1).springs[0].tension_n, 0.495, 1e-2);
    assert!(has_change(
        &solution,
        &change("chain", 0.2, Change::GoesSlack)
    ));
    let full = last(&solution);
    assert!(full.springs[0].slack);
    assert_eq!(full.springs[0].tension_n, 0.0);
    close(full.springs[1].tension_n, 95.0, 1e-3);
    close(full.poses[0].position_of([0.0, 0.0])[1], 9.5, 1e-3);
}

#[test]
fn a_solve_that_runs_out_of_iterations_is_unknown_never_settled() {
    let settings = SolveSettings {
        load_steps: 10,
        max_iterations: 1,
    };
    let solution = match solve_planar_mechanism(&beam_on_springs(), &settings) {
        Ok(solution) => solution,
        Err(error) => panic!("the model is valid: {error}"),
    };
    let Outcome::Unknown(unknown) = &solution.outcome else {
        panic!(
            "one iteration cannot settle the springs: {:?}",
            solution.outcome
        );
    };
    close(unknown.load_fraction, 0.1, 1e-9);
    assert_eq!(unknown.iterations, 1);
    assert!(unknown.residual_n > 0.0);
    assert_eq!(solution.steps.len(), 1, "only the unloaded state settles");
}

/// A contact that touches the plate in its drawn pose, on a ground surface through that point.
fn touching(name: &str, at_mm: [f64; 2], normal: [f64; 2], friction: f64) -> PlanarContact {
    PlanarContact {
        name: name.to_owned(),
        point: on(0, at_mm),
        surface: ground(at_mm),
        normal,
        friction_coefficient: friction,
    }
}

/// A 200 mm plate on three long springs, under a lid at the middle of its top edge and
/// against a stop at its bottom-left corner, both with friction 1, pushed to the right at
/// the middle of its right edge. Under the full push the stop's active set keeps flipping
/// within the step: whatever state it is given, the settled pose asks for another.
fn plate_under_a_lid() -> PlanarMechanism {
    let mut model = empty(vec![body("plate", [0.0, 0.0])]);
    model.springs = vec![
        spring(
            "guide",
            [ground([-1000.0, 0.0]), on(0, [0.0, 0.0])],
            1000.0,
            1000.0,
        ),
        spring(
            "left",
            [ground([-100.0, -1000.0]), on(0, [-100.0, 0.0])],
            10000.0,
            1000.0,
        ),
        spring(
            "right",
            [ground([100.0, -1000.0]), on(0, [100.0, 0.0])],
            10000.0,
            1000.0,
        ),
    ];
    model.contacts = vec![
        touching("lid", [0.0, 100.0], [0.0, -1.0], 1.0),
        touching("stop", [-100.0, -100.0], [-1.0, 0.0], 1.0),
    ];
    model.ramped_loads = vec![force(0, [100.0, 0.0], [100.0, 0.0])];
    model
}

#[test]
fn contacts_that_keep_switching_are_unknown_and_named_never_settled() {
    let settings = SolveSettings {
        load_steps: 1,
        ..SolveSettings::default()
    };
    let solution = match solve_planar_mechanism(&plate_under_a_lid(), &settings) {
        Ok(solution) => solution,
        Err(error) => panic!("the model is valid: {error}"),
    };
    let Outcome::Unknown(unknown) = &solution.outcome else {
        panic!("the stop keeps switching: {:?}", solution.outcome);
    };
    close(unknown.load_fraction, 1.0, 1e-9);
    assert_eq!(unknown.switching, ["stop"]);
    assert!(unknown.iterations > 0);
    assert!(unknown.residual_n.is_finite());
    assert_eq!(solution.steps.len(), 1, "only the unloaded state settles");
}

#[test]
fn every_input_problem_is_listed_at_once() {
    let mut model = empty(vec![body("beam", [0.0, 0.0])]);
    model.springs = vec![spring(
        "ghost",
        [ground([0.0, 0.0]), on(3, [0.0, 1.0])],
        10.0,
        1.0,
    )];
    model.contacts = vec![PlanarContact {
        name: "foot".to_owned(),
        point: on(0, [0.0, 0.0]),
        surface: ground([0.0, 0.0]),
        normal: [0.0, 0.0],
        friction_coefficient: -0.2,
    }];
    model.pins = vec![PlanarPin {
        name: "nowhere".to_owned(),
        ends: [ground([0.0, 0.0]), ground([1.0, 0.0])],
    }];
    let Err(error) = solve_planar_mechanism(&model, &SolveSettings::default()) else {
        panic!("the model has four problems");
    };
    assert_eq!(
        error.problems,
        vec![
            InputProblem::UnknownBody {
                element: "ghost".to_owned(),
                body: 3
            },
            InputProblem::GroundToGround {
                element: "nowhere".to_owned()
            },
            InputProblem::NoNormal {
                element: "foot".to_owned()
            },
            InputProblem::NegativeFriction {
                element: "foot".to_owned(),
                value: -0.2
            },
        ]
    );
    assert!(error.to_string().contains("ghost"), "{error}");
}
