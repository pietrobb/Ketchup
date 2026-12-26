//! Guides set out from a line of an imported drawing, and the most a document holds
//! (R1223og-SN-G2).
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::shell_of;
use crate::*;
use egui_kittest::Harness;
use ketchup_model::guide::{Guide, MAX_GUIDES};

/// A line of 80 mm at y = 160.
const LINE: &str = "0\nLINE\n8\naxes\n10\n270\n20\n160\n11\n350\n21\n160\n";

fn measuring() -> Harness<'static, KetchupApp> {
    let mut harness = shell_of(imported_alone_with(LINE));
    harness.state_mut().dispatch_command(AppCommand::Measure);
    harness.step();
    harness
}

fn drag_from_the_line(harness: &mut Harness<'_, KetchupApp>) {
    drag(
        harness,
        Vec3::new(290.0, 160.0, 0.0),
        Vec3::new(300.0, 195.0, 0.0),
    );
}

fn along_x(y: f64) -> Guide {
    Guide::line([0.0, y, 0.0], [1.0, 0.0, 0.0]).unwrap()
}

#[test]
fn a_drag_from_a_line_of_a_drawing_leaves_a_guide_parallel_to_it() {
    let mut harness = measuring();
    let undo = harness.state().undo_step_count();
    let drawing = harness.state().document.current().underlays().count();
    drag_from_the_line(&mut harness);
    let app = harness.state_mut();
    assert_eq!(app.shown_guides().len(), 1, "{}", app.digest);
    app.value_box.input = "600".to_owned();
    assert!(app.apply_value_input(), "{}", app.digest);
    let guides = app.shown_guides();
    assert_eq!(guides.len(), 1);
    assert!(guides[0].same_place(&along_x(760.0)), "{guides:?}");
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_eq!(app.document.current().underlays().count(), drawing);
}

#[test]
fn a_guide_past_the_most_a_document_holds_is_refused_with_the_command_that_makes_room() {
    let mut harness = measuring();
    let guides = (0_u32..).take(MAX_GUIDES);
    let guides = guides.map(|index| along_x(-1_000.0 - f64::from(index)));
    let full = CanonicalCommand::SetGuides {
        guides: guides.collect(),
    };
    assert!(
        harness
            .state_mut()
            .commit_batch(&CommandBatch::new(vec![full]))
    );
    let undo = harness.state().undo_step_count();
    drag_from_the_line(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo);
    assert_eq!(app.shown_guides().len(), MAX_GUIDES);
    assert_eq!(
        app.digest,
        app.catalog.format(
            "digest-guides-too-many",
            &BTreeMap::from([("limit", MAX_GUIDES.to_string())])
        )
    );
    assert!(app.measure_anchor().is_some());
}
