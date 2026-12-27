//! Edges drawn on their own as the view paints them.

use super::*;

fn view() -> (Rect, Vec3) {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    (rect, Vec3::new(0.0, 0.0, -1.0))
}

/// An empty model seen from above with `segments` drawn as one open profile.
fn drawn(segments: Vec<ProfileSegment>) -> KetchupApp {
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false);
    app.dispatch_command(AppCommand::ViewTop);
    let at = Transform::identity();
    let keys = ["model-default-line-definition", "model-line-profile"];
    assert!(app.create_segment_profile_at(at, segments, false, keys[0], keys[1]));
    app
}

fn painted(app: &KetchupApp) -> Vec<ProjectedEdge> {
    let none = BTreeMap::new();
    let edges = open_edges(&app.document.current());
    app.projected_open_edges(&edges, view(), &none, &none)
}

fn arc(center: [f64; 2], radius: f64) -> ProfileSegment {
    ProfileSegment::CircularArc {
        start_mm: [center[0] + radius, center[1]],
        end_mm: [center[0] - radius, center[1]],
        center_mm: center,
        clockwise: false,
    }
}

#[test]
fn every_edge_of_a_long_open_profile_is_one_of_its_own() {
    let at = |index: usize| [index as f64, f64::from(u8::from(index % 2 == 1))];
    let zigzag = (0..300)
        .map(|index| ProfileSegment::Line {
            start_mm: at(index),
            end_mm: at(index + 1),
        })
        .collect();
    let app = drawn(zigzag);
    let elements = (app.open_profile_edges().into_iter())
        .map(|(selection, _)| selection.element)
        .collect::<BTreeSet<_>>();
    assert_eq!(elements.len(), 300);
}

/// Thousands of small arcs cost what is seen of them.
#[test]
fn a_curve_is_painted_in_as_many_pieces_as_can_be_told_apart() {
    let pieces = |center, radius| painted(&drawn(vec![arc(center, radius)])).len();
    assert_eq!(pieces([0.0, 0.0], 60.0), PROFILE_CURVE_STEPS);
    let small = pieces([0.0, 0.0], 2.0);
    assert!((2..12).contains(&small), "{small}");
    assert_eq!(pieces([90_000.0, 0.0], 60.0), 0, "outside the view");

    // The pieces of a small one still run through its ends.
    let app = drawn(vec![arc([0.0, 0.0], 2.0)]);
    let pieces = painted(&app);
    let (rect, _) = view();
    for (at, end) in [
        (pieces[0].points[0], 2.0),
        (pieces[pieces.len() - 1].points[1], -2.0),
    ] {
        assert!(at.distance(app.project(Vec3::new(end, 0.0, 0.0), rect)) < 0.01);
    }
}

#[test]
fn a_pattern_in_preview_shows_the_edges_of_every_copy() {
    let mut app = drawn(vec![arc([0.0, 0.0], 20.0)]);
    let one = painted(&app).len();
    let part = app.document.current().occurrences().next().unwrap().id();
    assert!(app.preview_linear_pattern(part, Axis::X, 50.0, 3));
    let edges = painted(&app);
    assert_eq!(edges.len(), 3 * one);
    let (rect, _) = view();
    let last = app.project(Vec3::new(100.0 - 20.0, 0.0, 0.0), rect);
    assert!(edges[edges.len() - 1].points[1].distance(last) < 0.01);
}
