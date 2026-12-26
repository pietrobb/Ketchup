//! Where the line of a new dimension goes in a headless window (R1223og-AN-G4): at a typed
//! distance from the points measured, and a step farther out for each dimension measured
//! from one base.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::annotation::AnnotationMark;
use ketchup_model::underlay::dimension::LinearDimension;
use ketchup_model::underlay::drawn::AddedObject;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    // Apart from the next press, so the two are not taken for a double click.
    for _ in 0..40 {
        harness.step();
    }
}

fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: [f64; 2]) {
    click(harness, Vec3::new(at[0], at[1], 0.0));
    settle(harness);
}

/// Points at `at` and types `value` with Enter.
fn type_at(harness: &mut Harness<'_, KetchupApp>, at: [f64; 2], value: &str) {
    point(harness, Vec3::new(at[0], at[1], 0.0));
    harness
        .input_mut()
        .events
        .push(egui::Event::Text(value.to_owned()));
    harness.step();
    press(harness, egui::Key::Enter);
    settle(harness);
}

fn tool(harness: &mut Harness<'_, KetchupApp>, command: AppCommand) {
    harness.state_mut().dispatch_command(command);
}

fn dimensions(app: &KetchupApp) -> Vec<LinearDimension> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Dimension { dimension, .. } => Some(dimension.clone()),
            _ => None,
        })
        .collect()
}

/// Where the ends of the line of the last dimension drawn lie in the document.
fn line_of_last(app: &KetchupApp) -> [[f64; 2]; 2] {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let last = dimensions(app).pop().unwrap();
    last.ends()
        .map(|end| underlay.to_document(end))
        .map(|end| end.map(|value| (value * 1e6).round() / 1e6))
}

#[test]
fn a_typed_distance_places_the_line_of_a_dimension_on_the_side_of_the_pointer() {
    let mut harness = shell_of(imported_alone_with(""));
    click_apart(&mut harness, [140.0, 20.0]);
    tool(&mut harness, AppCommand::DimensionIntoUnderlay);
    let undo = harness.state().undo_step_count();
    let wall = |harness: &mut Harness<'_, KetchupApp>| {
        click_apart(harness, [40.0, 20.0]);
        assert!(!harness.state().places_dimension_line());
        click_apart(harness, [240.0, 20.0]);
        assert_eq!(harness.state().value_label_key(), "value-label-distance");
    };
    wall(&mut harness);

    // Zero says nothing of where the line goes: refused, and the points stay chosen.
    type_at(&mut harness, [140.0, -60.0], "0");
    let app = harness.state();
    let refused = app.catalog.text("digest-underlay-dimension-line-distance");
    assert_eq!(app.digest, refused);
    assert_eq!(app.undo_step_count(), undo);
    assert_eq!(app.gesture.underlay_dimension.len(), 2);
    harness.state_mut().value_box.input.clear();

    type_at(&mut harness, [140.0, -60.0], "500");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(line_of_last(app), [[40.0, -480.0], [240.0, -480.0]]);
    wall(&mut harness);
    type_at(&mut harness, [140.0, -60.0], "-500");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert_eq!(line_of_last(app), [[40.0, 520.0], [240.0, 520.0]]);

    // Of points at two heights it lies that far from the nearer one: the ends of the two
    // axes, one 150 and one 120 up, with the line above.
    click_apart(&mut harness, [60.0, 150.0]);
    click_apart(&mut harness, [240.0, 120.0]);
    type_at(&mut harness, [150.0, 200.0], "25");
    assert_eq!(
        line_of_last(harness.state()),
        [[60.0, 175.0], [240.0, 175.0]]
    );
}

/// Millimetres of the document, not of the drawing's lines, and across an aligned one.
#[test]
fn a_typed_distance_is_that_of_the_model_in_a_scaled_and_turned_drawing() {
    let mut app = imported_alone_with("");
    let id = app.document.current().underlays().next().unwrap().id;
    // The wall, 200 long, as the 3-4-5 slope from (40, 20) to (100, 100), half as long.
    let slope = [[40.0, 20.0], [100.0, 100.0]];
    app.fit_underlay(id, [[40.0, 20.0], [240.0, 20.0]], slope, true)
        .unwrap();
    let mut harness = shell_of(app);
    click_apart(&mut harness, [70.0, 60.0]);
    tool(&mut harness, AppCommand::AlignedDimensionIntoUnderlay);
    for at in slope {
        click_apart(&mut harness, at);
    }
    type_at(&mut harness, [110.0, 40.0], "50");
    let app = harness.state();
    assert_eq!(dimensions(app)[0].text(), "100", "{}", app.digest);
    assert_eq!(line_of_last(app), [[80.0, -10.0], [140.0, 70.0]]);
}

#[test]
fn a_typed_distance_places_a_dimension_of_the_model_and_a_quick_one() {
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "kitchen.star".into(),
        source:
            "box('left', (20, 40, 30), at=(-60, 0, 0))\nbox('right', (20, 40, 30), at=(40, 0, 0))"
                .into(),
        overrides: BTreeMap::new(),
    };
    let mut app = KetchupApp::startup_window(LocaleCatalog::english());
    app.apply_program_source(program, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    settle(&mut harness);
    let offsets = |app: &KetchupApp| {
        (app.document.current().annotations().iter())
            .map(|annotation| match annotation.mark {
                AnnotationMark::Dimension { offset_mm, .. } => offset_mm,
                _ => f64::NAN,
            })
            .collect::<Vec<_>>()
    };
    tool(&mut harness, AppCommand::DimensionIntoUnderlay);
    let in_front = Vec3::new(0.0, -25.0, 30.0);
    for typed in [None, Some("300"), Some("-300")] {
        for x in [-40.0, 40.0] {
            click(&mut harness, Vec3::new(x, 0.0, 30.0));
            settle(&mut harness);
        }
        if let Some(typed) = typed {
            point(&mut harness, in_front);
            let text = egui::Event::Text(typed.to_owned());
            harness.input_mut().events.push(text);
            harness.step();
            press(&mut harness, egui::Key::Enter);
        } else {
            click(&mut harness, in_front);
        }
        settle(&mut harness);
    }
    let [clicked, front, behind] = offsets(harness.state())[..] else {
        panic!("{}", harness.state().digest);
    };
    assert!((front - 300.0 * clicked.signum()).abs() < 1e-6, "{front}");
    assert!((front + behind).abs() < 1e-6, "{behind}");

    // The wall and the axis across it, measured along X with the line 100 below both.
    let mut harness = shell_of(imported_alone_with(""));
    click_apart(&mut harness, [140.0, 20.0]);
    tool(&mut harness, AppCommand::QuickDimensionIntoUnderlay);
    assert_eq!(harness.state().value_label_key(), "value-label-distance");
    type_at(&mut harness, [140.0, -60.0], "100");
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::Select, "{}", app.digest);
    assert_eq!(line_of_last(app), [[40.0, -80.0], [240.0, -80.0]]);
}

/// Each click measures from the first point of the last dimension, its line a step of three
/// text heights farther from it, in one Undo step; so does one from a dimension picked.
#[test]
fn baseline_dimensions_measure_from_one_point_on_lines_a_step_apart() {
    let mut harness = shell_of(imported_alone_with(""));
    click_apart(&mut harness, [140.0, 20.0]);
    let app = harness.state();
    assert!(!app.command_is_enabled(AppCommand::BaselineDimensionIntoUnderlay));
    tool(&mut harness, AppCommand::DimensionIntoUnderlay);
    // From the wall's end to the axis across it, 20 on, the line below.
    for at in [[40.0, 20.0], [60.0, 150.0]] {
        click_apart(&mut harness, at);
    }
    type_at(&mut harness, [50.0, -200.0], "100");
    let base = dimensions(harness.state())[0].clone();
    assert_eq!(base.text(), "20", "{}", harness.state().digest);

    tool(&mut harness, AppCommand::BaselineDimensionIntoUnderlay);
    let undo = harness.state().undo_step_count();
    click_apart(&mut harness, [240.0, 20.0]);
    click_apart(&mut harness, [240.0, 120.0]);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let drawn = dimensions(app);
    let step = 3.0 * base.style.text_height_mm;
    for (dimension, steps) in drawn[1..].iter().zip([1.0, 2.0]) {
        assert_eq!(dimension.text(), "200");
        assert_eq!(dimension.first_mm, base.first_mm);
        let line = dimension.ends()[0];
        assert!(
            (line[1] - (base.ends()[0][1] - steps * step)).abs() < 1e-9,
            "{steps}: {line:?}"
        );
    }

    // The first one picked is the base again.
    tool(&mut harness, AppCommand::Select);
    let app = harness.state_mut();
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let object = (lines.objects().objects.iter()).position(|object| object.added_by == Some(0));
    let id = underlay.id;
    app.select_underlay(id);
    app.selection
        .pick_underlay_object(u32::try_from(object.unwrap()).unwrap(), true);
    tool(&mut harness, AppCommand::BaselineDimensionIntoUnderlay);
    click_apart(&mut harness, [240.0, 20.0]);
    let app = harness.state_mut();
    assert_eq!(app.undo_step_count(), undo + 3, "{}", app.digest);
    let drawn = dimensions(app);
    assert_eq!(drawn[3].ends(), drawn[1].ends());
    app.undo();
    assert_eq!(dimensions(app).len(), 3);
}
