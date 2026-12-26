//! A point drawn into a plan lies where the pointer meets the plan, whatever stands over it.
use super::underlay_transform_tests::{point, shell};
use crate::*;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};

/// Seen slanted, the level of a part's top corner is not that of the plan below it.
#[test]
fn a_corner_over_the_plan_gives_no_level_to_what_is_drawn_into_it() {
    let mut harness = shell();
    for command in [
        AppCommand::DrawIntoUnderlay,
        AppCommand::Line,
        AppCommand::ViewIso,
    ] {
        harness.state_mut().dispatch_command(command);
        harness.step();
    }
    let app = harness.state();
    assert!(app.underlay_draw_target().is_some());
    let (low, high) = app.shown_part_bounds(&app.document.current())[0];
    assert!(high.z > 10.0, "a part stands on the plan: {high:?}");
    let corner = Vec3::new(low.x, low.y, high.z);
    point(&mut harness, corner);
    assert_eq!(harness.state().marked_point(), Some(corner));
    let ends = [40.0, 90.0].map(|along| corner - Vec3::X * along);
    let mut expected = Vec::new();
    for end in ends {
        let at = point(&mut harness, end);
        let app = harness.state();
        let rect = app.camera.viewport_rect.unwrap();
        expected.push(app.screen_to_plane(at, rect, 0.0).unwrap());
        super::underlay_transform_tests::click(&mut harness, end);
    }
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let drawn = (underlay.edits.added.iter()).find_map(|added| match added {
        AddedObject::Drawn {
            shape: DrawnShape::Polyline { points_mm, .. },
            ..
        } => Some(points_mm.clone()),
        _ => None,
    });
    let first = drawn.expect("a line was drawn")[0];
    let away = (first[0] - expected[0].x).hypot(first[1] - expected[0].y);
    assert!(away < 1e-3, "{first:?} instead of {:?}", expected[0]);
}
