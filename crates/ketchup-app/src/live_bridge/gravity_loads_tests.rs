//! Mechanism checks B1: the self-weight of an assembly with no input, from the
//! same masses as the mass report, or a refusal naming the parts it cannot weigh.

use super::program_access::apply_source;
use super::*;
use ketchup_application::gravity_loads::{
    GravityLoads, GravityLoadsError, STANDARD_GRAVITY_M_S2, gravity_loads,
};
use ketchup_application::validation_rules::ValidationRules;

/// The towed cart of roadmap case 1.3 in steel (7850 kg/m³ from the rules):
/// a frame reaching 200 mm forward of the axle, the axle and two wheels.
pub(super) const CART: &str = "box(\"rám\", (1000, 600, 40), at = (-200, 0, 300), material = \"steel\")\n\
    box(\"os\", (40, 800, 40), at = (480, -100, 250), material = \"steel\")\n\
    box(\"koleso ľavé\", (200, 60, 200), at = (400, -160, 170), material = \"steel\")\n\
    box(\"koleso pravé\", (200, 60, 200), at = (400, 640, 170), material = \"steel\")\n";

pub(super) fn loads(app: &KetchupApp) -> (Result<GravityLoads, GravityLoadsError>, Value) {
    app.wait_for_program_evaluation();
    let snapshot = app.document.current();
    let evaluation = app.document.current_rule_program().and_then(|program| {
        match app.program_evaluations.try_get(program) {
            crate::program_evaluation::Lookup::Ready(evaluation) => Some(evaluation),
            crate::program_evaluation::Lookup::Pending => None,
        }
    });
    let model = evaluation
        .as_ref()
        .and_then(|evaluation| evaluation.as_ref().ok())
        .map(|evaluated| &evaluated.model);
    let exact = app.exact_results_for_snapshot(&snapshot);
    let rules = ValidationRules::library();
    (
        gravity_loads(&snapshot, exact, model, rules, None),
        ketchup_application::mass_properties::mass_report(&snapshot, exact, model, rules, None),
    )
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= 1.0e-9 * expected.abs().max(1.0)
}

#[test]
fn every_part_of_the_cart_weighs_m_g_at_its_centre_of_mass() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply_source(CART), false).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let (loads, report) = loads(&app);
    let loads = loads.unwrap_or_else(|error| panic!("{error}"));

    // By hand: volume × 7850 kg/m³, centre of each box.
    let expected = [
        ("rám", 188.4, [300.0, 300.0, 320.0]),
        ("os", 10.048, [500.0, 300.0, 270.0]),
        ("koleso ľavé", 18.84, [500.0, -130.0, 270.0]),
        ("koleso pravé", 18.84, [500.0, 670.0, 270.0]),
    ];
    assert_eq!(loads.gravity_m_s2, [0.0, 0.0, -STANDARD_GRAVITY_M_S2]);
    assert_eq!(loads.parts.len(), expected.len(), "{loads:?}");
    for (name, kg, point) in expected {
        let part = loads
            .parts
            .iter()
            .find(|part| part.name == name)
            .unwrap_or_else(|| panic!("{name} in {loads:?}"));
        assert!(close(part.mass_kg, kg), "{part:?}");
        for (got, want) in part.point_mm.iter().zip(point) {
            assert!(close(*got, want), "{part:?}");
        }
        assert_eq!(part.force_n[0], 0.0);
        assert_eq!(part.force_n[1], 0.0);
        assert!(
            close(part.force_n[2], -kg * STANDARD_GRAVITY_M_S2),
            "{part:?}"
        );
    }

    // The resultant is the whole weight, at the centre of gravity the mass
    // report gives for the whole cart.
    let total_kg = 236.128;
    assert!(close(loads.mass_kg(), total_kg));
    assert_eq!(report["assembly"]["status"], "complete", "{report}");
    assert!(close(
        report["assembly"]["mass_kg"].as_f64().unwrap(),
        loads.mass_kg()
    ));
    let force = loads.force_n();
    assert!(
        close(force[2], -total_kg * STANDARD_GRAVITY_M_S2),
        "{force:?}"
    );
    let centre = loads.centre_mm();
    let reported = &report["assembly"]["centroid_mm"];
    for axis in 0..3 {
        assert!(
            close(centre[axis], reported[axis].as_f64().unwrap()),
            "{centre:?} vs {reported}"
        );
    }
    assert!(close(
        centre[0],
        (188.4 * 300.0 + 47.728 * 500.0) / total_kg
    ));
    assert!(close(
        centre[2],
        (188.4 * 320.0 + 47.728 * 270.0) / total_kg
    ));
}

/// A part with no material and one whose sources disagree stop the check:
/// both are named, and no load of the other parts is returned.
#[test]
fn a_part_without_a_density_stops_the_check_and_is_named() {
    let (mut app, mut bridge) = setup();
    let source = format!(
        "{CART}material_weight(\"aluminium\", kg_m3 = 2800, source = \"guess\")\n\
         box(\"oje\", (500, 40, 40), at = (-700, 280, 300))\n\
         box(\"blatník\", (200, 10, 10), at = (400, -170, 400), material = \"aluminium\")\n"
    );
    bridge
        .execute(&mut app, apply_source(&source), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let (loads, _) = loads(&app);
    let error = loads.expect_err("two parts cannot be weighed");
    let names: Vec<_> = error
        .unweighed
        .iter()
        .map(|part| part.name.as_str())
        .collect();
    assert_eq!(names.len(), 2, "{error}");
    assert!(
        names.contains(&"oje") && names.contains(&"blatník"),
        "{error}"
    );
    let message = error.to_string();
    assert!(message.contains("\"oje\""), "{message}");
    assert!(message.contains("the part has no material"), "{message}");
    assert!(
        message.contains("different densities for material \"aluminium\""),
        "{message}"
    );
    assert!(!message.contains("rám"), "{message}");
}
