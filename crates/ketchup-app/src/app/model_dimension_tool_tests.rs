//! The Dimension tool on a program's model in a headless window (CENTAURY 16438): three
//! clicks put a dimension of the document between two corners of a part, one Undo step,
//! with no drawing made for it, and the program keeps driving the model.
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::annotation::AnnotationMark;
use ketchup_model::document::RuleProgramSource;

fn program(source: &str) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "kitchen.star".into(),
        source: source.into(),
        overrides: BTreeMap::new(),
    }
}

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn three_clicks_on_a_programs_part_dimension_it_and_keep_the_program() {
    let mut app = KetchupApp::new();
    app.apply_program_source(program("box('carcass', (300, 300, 20))"), true)
        .unwrap();
    // The clicks snap to the part's corners, which come from its exact solid.
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayDimension,
        "{}",
        app.digest
    );
    assert!(app.dimensions_the_model());
    assert_eq!(
        app.document.current().underlays().count(),
        0,
        "no drawing made"
    );
    assert!(app.document.current_rule_program().is_some());
    let undo = app.undo_step_count();

    click(&mut harness, Vec3::new(0.0, 0.0, 20.0));
    settle(&mut harness);
    click(&mut harness, Vec3::new(300.0, 0.0, 20.0));
    settle(&mut harness);
    // The preview follows the pointer before the third click.
    point(&mut harness, Vec3::new(150.0, -80.0, 20.0));
    assert_eq!(harness.state().undo_step_count(), undo, "two points only");
    click(&mut harness, Vec3::new(150.0, -80.0, 20.0));
    settle(&mut harness);

    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("300"), "{}", app.digest);
    assert!(
        app.document.current_rule_program().is_some(),
        "the program stays"
    );
    let snapshot = app.document.current();
    assert_eq!(snapshot.underlays().count(), 0);
    let [dimension] = snapshot.annotations() else {
        panic!("{:?}", snapshot.annotations());
    };
    let dimension = dimension.clone();
    let AnnotationMark::Dimension {
        from_mm,
        to_mm,
        offset_mm,
        ..
    } = dimension.mark
    else {
        panic!("{dimension:?}");
    };
    let length = (0..3)
        .map(|axis| (to_mm[axis] - from_mm[axis]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((length - 300.0).abs() < 1e-6, "{dimension:?}");
    // Its line below the part, where the third click went.
    assert!((offset_mm.abs() - 80.0).abs() < 3.0, "{dimension:?}");
    assert!(
        app.gesture.underlay_dimension.is_empty(),
        "ready for the next"
    );

    // The program applied again with other sizes keeps the dimension by hand.
    harness
        .state_mut()
        .apply_program_source(program("box('carcass', (400, 300, 20))"), false)
        .unwrap();
    let app = harness.state();
    assert!(app.document.current_rule_program().is_some());
    assert_eq!(app.document.current().annotations(), [dimension]);

    // Undo the apply, then the dimension's own single step.
    harness.state_mut().undo();
    harness.state_mut().undo();
    settle(&mut harness);
    assert!(harness.state().document.current().annotations().is_empty());
}
