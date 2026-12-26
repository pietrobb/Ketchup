//! The plane shapes, moves, turns and dimensions work in: the flat face pointed at, or the
//! upright plane facing the view where the ground is seen from its edge (R1223og-DR-5,
//! DR-6, DR-7, MV-3, MV-9, SN-4). Driven like a user does; the document says what came out.
use crate::group_shapes_ui::{BOX_MM3, INNER, boards, drawn_outline, moved, placed};
use crate::harness;
use crate::solids_by_hand::{
    assert_close, at, boxed_with, click, idle, placed_solids, point_at, program_document, typed, v,
};
use crate::turned_group_ui::{mirror_x, turn};

use eframe::egui::{Key, Vec2};
use harness::Shell;
use ketchup_app::{AppCommand, ProjectionMode, dialogs::ScriptedFileDialogs};
use ketchup_application::transforms::world_axis_rotation_transform;
use ketchup_geometry::linalg;
use ketchup_interaction::Vec3;
use ketchup_model::annotation::AnnotationMark;
use ketchup_model::document::Transform;

/// The window with the default 100 x 60 x 20 box, seen from `view`.
fn seen_from(view: AppCommand, parallel: bool) -> Shell {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    let wanted = if parallel {
        ProjectionMode::Parallel
    } else {
        ProjectionMode::Perspective
    };
    if shell.app().projection_mode() != wanted {
        shell.click_menu_command("menu-view", AppCommand::ViewProjection);
        shell.close_menu("menu-view");
    }
    shell.click_menu_command("menu-view", view);
    shell.close_menu("menu-view");
    idle(&mut shell);
    shell
}

#[track_caller]
fn assert_near(actual: Vec3, expected: Vec3, tolerance: f64, what: &str) {
    let away = (actual - expected).length();
    assert!(
        away <= tolerance,
        "{what}: {actual:?} instead of {expected:?}"
    );
}

/// Draws the shape of `tool` between two points of a plane.
fn draw_between(shell: &mut Shell, tool: Key, from: Vec3, to: Vec3) {
    shell.press_key(tool);
    click(shell, from);
    click(shell, to);
    idle(shell);
}

/// DR-5: beside the part a shape stands in the plane facing the view.
#[test]
fn a_shape_drawn_in_a_side_view_stands_in_the_plane_facing_it() {
    for (view, across) in [
        (AppCommand::ViewFront, v(1.0, 0.0, 0.0)),
        (AppCommand::ViewBack, v(1.0, 0.0, 0.0)),
        (AppCommand::ViewLeft, v(0.0, 1.0, 0.0)),
        (AppCommand::ViewRight, v(0.0, 1.0, 0.0)),
    ] {
        for parallel in [false, true] {
            for tool in [Key::R, Key::C, Key::L] {
                let what = format!("{view:?} parallel={parallel} {tool:?}");
                let mut shell = seen_from(view, parallel);
                let at = |u: f64, w: f64| across * u + v(0.0, 0.0, w);
                let (from, to) = (at(5.0, 40.0), at(35.0, 56.0));
                draw_between(&mut shell, tool, from, to);
                if tool == Key::L {
                    click(&mut shell, at(5.0, 56.0));
                    click(&mut shell, from);
                    idle(&mut shell);
                }
                let (area, [low, high], _) = drawn_outline(&shell);
                let depth = |point: [f64; 3]| point[0] + point[1] - reach_along(point, across);
                assert!(
                    depth(low).abs() + depth(high).abs() < 1e-6,
                    "{what}: {low:?} {high:?}"
                );
                let (width, height) = (
                    reach_along(high, across) - reach_along(low, across),
                    high[2] - low[2],
                );
                let expected = match tool {
                    Key::R => [30.0 * 16.0, 30.0, 16.0],
                    Key::L => [30.0 * 16.0 / 2.0, 30.0, 16.0],
                    _ => {
                        let radius = 30.0_f64.hypot(16.0);
                        [
                            std::f64::consts::PI * radius * radius,
                            2.0 * radius,
                            2.0 * radius,
                        ]
                    }
                };
                for (actual, expected) in [area, width, height].into_iter().zip(expected) {
                    // The pointer stands on whole pixels.
                    assert!(
                        (actual - expected).abs() < expected * 0.03,
                        "{what}: {actual} {expected}"
                    );
                }
            }
        }
    }
}

/// How far `point` reaches along the unit vector `axis`.
fn reach_along(point: [f64; 3], axis: Vec3) -> f64 {
    linalg::dot(point, axis.to_array())
}

fn lean(angle: f64) -> Transform {
    world_axis_rotation_transform(v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), angle).unwrap()
}

/// DR-6 and the proposal to draw on any flat face: a shape begun on a face lies on it,
/// square to its edges, and pushing it cuts straight in.
#[test]
fn a_shape_begun_on_a_face_lies_on_it_square_to_its_edges() {
    // (name, placement of the boards, a point of the face, the face's two edges)
    let front = [v(40.0, 0.0, 10.0), v(1.0, 0.0, 0.0), v(0.0, 0.0, 1.0)];
    let top = [v(40.0, 25.0, 20.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)];
    for (case, world, [middle, along, up]) in [
        ("front", moved(0.0, 0.0, 0.0), front),
        ("turned top", turn(30.0), top),
        ("turned front", turn(30.0), front),
        ("mirrored front", mirror_x(), front),
        ("sloped top", lean(35.0), top),
        ("sloped front", lean(-20.0), front),
        ("mirrored and turned", turn(20.0).compose(mirror_x()), front),
        ("turned slope", turn(-25.0).compose(lean(35.0)), top),
    ] {
        for tool in [Key::R, Key::C, Key::L] {
            let what = format!("{case} {tool:?}");
            let inside = [([0.0, 0.0], INNER)];
            let (_directory, mut shell, world) = boards(world, Transform::identity(), &inside);
            let at = |u: f64, w: f64| {
                let point = middle + along * u + up * w;
                placed(world, point.x, point.y, point.z)
            };
            let from = if tool == Key::C {
                at(0.0, 0.0)
            } else {
                at(-7.0, -5.0)
            };
            draw_between(&mut shell, tool, from, at(7.0, 5.0));
            if tool == Key::L {
                click(&mut shell, at(-7.0, 5.0));
                click(&mut shell, at(-7.0, -5.0));
                idle(&mut shell);
            }
            let (area, _, id) = drawn_outline(&shell);
            let snapshot = shell.app().document_snapshot();
            let drawn = snapshot.world_transform_for_occurrence(id).unwrap();
            // Every corner is on the face, and out of the part is the way out of the shape.
            let vector = |transform: Transform, way: [f64; 3]| {
                let [from, to] = [[0.0; 3], way].map(|p| Vec3::from(transform.transform_point(p)));
                to - from
            };
            let out = vector(drawn, [0.0, 0.0, 1.0]);
            let edges = [along, up].map(|edge| vector(world, edge.to_array()));
            for edge in edges {
                assert!(
                    reach_along(edge.to_array(), out).abs() < 1e-6,
                    "{what}: {out:?} {edge:?}"
                );
            }
            let origin = Vec3::from(drawn.transform_point([0.0; 3])) - at(0.0, 0.0);
            assert!(
                reach_along(origin.to_array(), out).abs() < 1e-6,
                "{what}: {origin:?}"
            );
            if tool == Key::R {
                let x = vector(drawn, [1.0, 0.0, 0.0]);
                let square = edges
                    .iter()
                    .any(|edge| reach_along(edge.to_array(), x).abs() > 1.0 - 1e-9);
                assert!(square, "{what}: {x:?} is not along {edges:?}");
                assert!((area - 140.0).abs() < 8.0, "{what}: {area}");
            }
            shell.press_key(Key::P);
            typed(&mut shell, "-5");
            assert_cut(&shell, area, &what);
        }
    }
}

/// The one board lost 5 mm under `area`.
#[track_caller]
fn assert_cut(shell: &Shell, area: f64, what: &str) {
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let [board] = &solids[..] else {
        panic!(
            "{what}: {} parts, {}",
            solids.len(),
            shell.app().action_digest()
        );
    };
    assert_close(board.volume_mm3, BOX_MM3 - area * 5.0, 1e-6, what);
}

/// A first point on a corner is on three faces: the shape goes onto the one the pointer
/// moves over next.
#[test]
fn a_shape_begun_on_a_corner_goes_onto_the_face_pointed_at_next() {
    for (to, area) in [
        (v(30.0, 0.0, 8.0), 30.0 * 12.0),
        (v(30.0, 25.0, 20.0), 30.0 * 25.0),
    ] {
        let mut shell = boxed_with(ScriptedFileDialogs::new());
        shell.press_key(Key::R);
        click(&mut shell, v(0.0, 0.0, 20.0));
        point_at(&mut shell, to);
        click(&mut shell, to);
        idle(&mut shell);
        let (drawn, [low, high], _) = drawn_outline(&shell);
        assert!((drawn - area).abs() < area * 0.05, "{to:?}: {drawn}");
        let flat = if to.y > 0.0 { 2 } else { 1 };
        assert!(
            (high[flat] - low[flat]).abs() < 1e-9,
            "{to:?}: {low:?} {high:?}"
        );
    }
}

/// Begun on the foot or the top edge of a part and drawn out over the ground, a shape lies
/// level as before; drawn up to the other corner of the face, it stays on that face.
#[test]
fn a_shape_begun_on_an_edge_lies_level_beside_the_part() {
    for tool in [Key::R, Key::L] {
        for (from, to, level) in [
            (v(50.0, 0.0, 0.0), v(80.0, -30.0, 0.0), true),
            (v(0.0, 0.0, 0.0), v(30.0, -25.0, 0.0), true),
            (v(50.0, 0.0, 20.0), v(80.0, -30.0, 20.0), true),
            (v(0.0, 0.0, 0.0), v(100.0, 0.0, 20.0), false),
        ] {
            let what = format!("{tool:?} {from:?}");
            let mut shell = boxed_with(ScriptedFileDialogs::new());
            shell.press_key(tool);
            // Three pixels up the front face, within reach of the edge.
            let near = at(&shell, from) - Vec2::new(0.0, 3.0);
            shell.move_pointer(near);
            shell.click_at(near);
            // On the way over the front face, or out over the ground.
            point_at(&mut shell, from + (to - from) * 0.6);
            click(&mut shell, to);
            if tool == Key::L {
                click(
                    &mut shell,
                    if level {
                        v(from.x, to.y, to.z)
                    } else {
                        v(0.0, 0.0, 20.0)
                    },
                );
                click(&mut shell, from);
            }
            idle(&mut shell);
            let (_, [low, high], _) = drawn_outline(&shell);
            assert_near(
                Vec3::from(low),
                v(from.x, from.y.min(to.y), from.z.min(to.z)),
                0.5,
                &what,
            );
            assert_near(
                Vec3::from(high),
                v(to.x, from.y.max(to.y), from.z.max(to.z)),
                0.5,
                &what,
            );
        }
    }
}

/// The corner of a turned board clicked dead on may be a hair beside it; the rectangle is
/// square to the board all the same. So is one on a board that is no rectangle, wherever on
/// it the shape begins.
#[test]
fn a_rectangle_on_a_turned_board_is_square_to_it_wherever_it_begins() {
    let square = |shell: &Shell, what: &str| {
        let (_, _, id) = drawn_outline(shell);
        let snapshot = shell.app().document_snapshot();
        let world = snapshot.world_transform_for_occurrence(id).unwrap();
        let [from, to] = [[0.0; 3], [1.0, 0.0, 0.0]].map(|p| Vec3::from(world.transform_point(p)));
        let [x, y] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
            .map(|way| Vec3::from(turn(30.0).transform_point(way)));
        let along = [x, y].map(|way| reach_along((to - from).to_array(), way).abs());
        assert!(
            along.into_iter().any(|along| along > 1.0 - 1e-9),
            "{what}: {along:?}"
        );
    };
    let inside = [([0.0, 0.0], INNER)];
    for corner in [
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 60.0],
        [0.0, 60.0],
        [50.0, 60.0],
    ] {
        let (_directory, mut shell, world) = boards(turn(30.0), Transform::identity(), &inside);
        let on_top = |x: f64, y: f64| placed(world, x, y, 20.0);
        draw_between(
            &mut shell,
            Key::R,
            on_top(corner[0], corner[1]),
            on_top(40.0, 25.0),
        );
        square(&shell, &format!("{corner:?}"));
    }
    for from in [
        [25.0, 12.0],
        [31.0, 17.0],
        [40.0, 9.0],
        [48.0, 21.0],
        [62.0, 14.0],
        [70.0, 25.0],
    ] {
        let mut shell = program_document(
            "place(extrude(\"wedge\", profile=[(0, 0), (100, 0), (80, 60), (0, 60)], distance=20), \
             origin=(0, 0, 0), z=(0, 0, 1), x=(0.8660254037844387, 0.5, 0))\n",
            1,
        );
        let world = turn(30.0);
        let on_top = |x: f64, y: f64| placed(world, x, y, 20.0);
        draw_between(
            &mut shell,
            Key::R,
            on_top(from[0], from[1]),
            on_top(from[0] + 9.0, from[1] + 13.0),
        );
        square(&shell, &format!("wedge {from:?}"));
    }
}

/// A round side is no plane to draw in: the shape lies level at the point clicked.
#[test]
fn a_shape_begun_on_a_round_side_lies_level() {
    for angle in [-125.0, -112.0, -97.0, -80.0, -61.0, -34.0_f64] {
        let mut shell = boxed_with(ScriptedFileDialogs::new());
        let post = v(60.0, -45.0, 0.0);
        shell.press_key(Key::C);
        click(&mut shell, post);
        point_at(&mut shell, post + v(10.0, 0.0, 0.0));
        typed(&mut shell, "30");
        shell.press_key(Key::P);
        typed(&mut shell, "60");
        let (sin, cos) = angle.to_radians().sin_cos();
        let way = v(cos, sin, 0.0);
        let from = post + way * 30.0 + v(0.0, 0.0, 30.0);
        shell.press_key(Key::C);
        click(&mut shell, from);
        typed(&mut shell, "12");
        let (_, [low, high], _) = drawn_outline(&shell);
        assert!((high[2] - low[2]).abs() < 1e-9, "{angle}: {low:?} {high:?}");
        assert!((low[2] - 30.0).abs() < 1.0, "{angle}: {low:?}");
    }
}

/// On the underside of a part every tool's shape faces out of it, so pushing cuts.
#[test]
fn a_shape_on_the_underside_is_cut_into_the_part() {
    for tool in [Key::R, Key::C, Key::L] {
        let mut shell = seen_from(AppCommand::ViewBottom, true);
        let from = if tool == Key::C {
            v(50.0, 30.0, 0.0)
        } else {
            v(40.0, 20.0, 0.0)
        };
        draw_between(&mut shell, tool, from, v(58.0, 38.0, 0.0));
        if tool == Key::L {
            click(&mut shell, v(40.0, 38.0, 0.0));
            click(&mut shell, from);
            idle(&mut shell);
        }
        let (area, ..) = drawn_outline(&shell);
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        assert_cut(&shell, area, &format!("{tool:?}"));
    }
}

/// An axis hidden behind the face pointed at takes no point: the shape used to begin on it,
/// far behind the part.
#[test]
fn an_axis_behind_the_face_pointed_at_takes_no_point() {
    for [x, z] in [
        [11.0, 3.0],
        [32.0, 7.0],
        [46.0, 10.0],
        [20.0, 5.0],
        [60.0, 13.0],
    ] {
        let mut shell = seen_from(AppCommand::ViewFront, false);
        draw_between(&mut shell, Key::R, v(x, 0.0, z), v(x + 20.0, 0.0, z + 4.0));
        let (_, [low, high], _) = drawn_outline(&shell);
        assert!(
            low[1].abs() + high[1].abs() < 1e-6,
            "{x} {z}: {low:?} {high:?}"
        );
    }
}

/// Where the one part stands before and after Rotate is clicked at `at` and 90 typed.
fn turned_about(shell: &mut Shell, at: Vec3) -> [Transform; 2] {
    let part = |shell: &Shell| {
        let snapshot = shell.app().document_snapshot();
        let occurrence = snapshot.occurrences().next().unwrap().id();
        (
            occurrence,
            snapshot.world_transform_for_occurrence(occurrence),
        )
    };
    let (occurrence, before) = part(shell);
    assert!(shell.app_mut().headless_select_occurrence(occurrence));
    shell.press_key(Key::Q);
    click(shell, at);
    typed(shell, "90");
    [before.unwrap(), part(shell).1.unwrap()]
}

/// R1223og-DR-4: Rotate too turned about a point of an axis hidden behind the face clicked.
#[test]
fn a_part_is_turned_about_the_point_clicked_not_about_an_axis_behind_it() {
    for [x, z] in [[32.0, 7.0], [46.0, 10.0], [60.0, 13.0]] {
        let mut shell = seen_from(AppCommand::ViewFront, false);
        let at = v(x, 0.0, z);
        let [before, world] = turned_about(&mut shell, at);
        assert_eq!(before, Transform::identity());
        assert_ne!(world, before);
        assert_near(
            world.transform_point(at.into()).into(),
            at,
            0.8,
            "the centre",
        );
    }
}

/// An axis lying on the face clicked is still taken.
#[test]
fn a_part_is_turned_about_an_axis_that_lies_on_its_face() {
    let mut shell = program_document("box(\"slab\", (100, 60, 20), at=(-50, -30, -20))\n", 1);
    let [[ax, ay, _], [bx, by, _]] =
        turned_about(&mut shell, v(30.0, 0.2, 0.0)).map(|world| world.transform_point([0.0; 3]));
    // The point in place while a quarter turn takes a to b.
    let centre = [(ax + bx + ay - by) / 2.0, (ay + by + bx - ax) / 2.0];
    assert!((centre[0] - 30.0).abs() < 0.8, "{centre:?}");
    assert!(centre[1].abs() < 1e-9, "{centre:?}");
}

/// DR-7: an upright shape begun on the ground stands where it was clicked.
#[test]
fn an_upright_shape_begun_beside_the_axes_stands_on_the_point_clicked() {
    for at in [
        v(60.0, -25.0, 0.0),
        v(140.0, 20.0, 0.0),
        v(130.0, 60.0, 0.0),
    ] {
        let mut shell = boxed_with(ScriptedFileDialogs::new());
        shell.press_key(Key::R);
        shell.press_key(Key::ArrowLeft);
        click(&mut shell, at);
        point_at(&mut shell, at + v(10.0, 0.0, 10.0));
        typed(&mut shell, "25;20");
        let (area, [low, high], _) = drawn_outline(&shell);
        assert!((area - 500.0).abs() < 1e-6, "{at:?}: {area}");
        assert_near(low.into(), at, 0.5, "low corner");
        assert_near(high.into(), at + v(25.0, 0.0, 20.0), 0.5, "high corner");
        assert!((low[1] - high[1]).abs() < 1e-9 && low[2].abs() < 1e-9);
    }
}

/// A plane pinned with an arrow key and seen from its edge takes no point; the window says
/// so, and ↓ lets the plane follow the view again.
#[test]
fn a_pinned_plane_seen_from_its_edge_is_said() {
    let mut shell = seen_from(AppCommand::ViewFront, true);
    shell.press_key(Key::R);
    shell.press_key(Key::ArrowUp);
    click(&mut shell, v(20.0, 0.0, 45.0));
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-plane-edge-on")
    );
    shell.press_key(Key::ArrowDown);
    click(&mut shell, v(20.0, 0.0, 45.0));
    click(&mut shell, v(50.0, 0.0, 60.0));
    let (area, ..) = drawn_outline(&shell);
    assert!((area - 450.0).abs() < 15.0, "{area}");

    // The same with the first point already placed.
    let mut shell = seen_from(AppCommand::ViewFront, true);
    shell.press_key(Key::R);
    click(&mut shell, v(20.0, 0.0, 45.0));
    shell.press_key(Key::ArrowUp);
    shell.press_key(Key::ArrowDown);
    click(&mut shell, v(50.0, 0.0, 60.0));
    let (area, ..) = drawn_outline(&shell);
    assert!((area - 450.0).abs() < 15.0, "{area}");
}

/// MV-3: in a side view a part goes where the pointer takes it, not into the depth.
#[test]
fn a_part_moved_in_a_side_view_follows_the_pointer() {
    for (view, grab, across) in [
        (AppCommand::ViewFront, v(45.0, 0.0, 9.0), v(1.0, 0.0, 0.0)),
        (AppCommand::ViewBack, v(45.0, 60.0, 9.0), v(1.0, 0.0, 0.0)),
        (AppCommand::ViewLeft, v(0.0, 25.0, 9.0), v(0.0, 1.0, 0.0)),
        (AppCommand::ViewRight, v(100.0, 25.0, 9.0), v(0.0, 1.0, 0.0)),
    ] {
        for parallel in [false, true] {
            for way in [v(0.0, 0.0, 30.0), across * 25.0 + v(0.0, 0.0, 30.0)] {
                let what = format!("{view:?} parallel={parallel} {way:?}");
                let mut shell = seen_from(view, parallel);
                let id = shell
                    .app()
                    .document_snapshot()
                    .occurrences()
                    .next()
                    .unwrap()
                    .id();
                shell.press_key(Key::M);
                click(&mut shell, grab);
                click(&mut shell, grab + way);
                idle(&mut shell);
                let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
                assert_near(origin, way, 1.0, &what);
                let depth = origin - across * reach_along(origin.to_array(), across);
                assert!(depth.x.abs() + depth.y.abs() < 1e-6, "{what}: {origin:?}");
            }
        }
    }
}

/// MV-9: with no axis pinned, Rotate turns in the plane of the view.
#[test]
fn a_part_is_turned_by_three_clicks_in_the_plane_of_the_view() {
    for (view, across, turned_axis) in [
        (AppCommand::ViewFront, v(1.0, 0.0, 0.0), 0),
        (AppCommand::ViewRight, v(0.0, 1.0, 0.0), 1),
    ] {
        for parallel in [false, true] {
            let what = format!("{view:?} parallel={parallel}");
            let mut shell = seen_from(view, parallel);
            let id = shell
                .app()
                .document_snapshot()
                .occurrences()
                .next()
                .unwrap()
                .id();
            assert!(shell.app_mut().headless_select_occurrence(id));
            shell.press_key(Key::Q);
            let near_face = if turned_axis == 0 {
                v(0.0, 0.0, 0.0)
            } else {
                v(100.0, 0.0, 0.0)
            };
            click(&mut shell, near_face);
            click(&mut shell, near_face + across * 45.0);
            click(&mut shell, near_face + v(0.0, 0.0, 45.0));
            idle(&mut shell);
            // The edge across the view now goes straight up.
            let snapshot = shell.app().document_snapshot();
            let world = snapshot.world_transform_for_occurrence(id).unwrap();
            let [from, to] =
                [[0.0; 3], across.to_array()].map(|p| Vec3::from(world.transform_point(p)));
            assert_near(to - from, v(0.0, 0.0, 1.0), 1e-6, &what);
        }
    }
}

/// SN-4: a dimension drawn in a side view has its line where the third click goes.
#[test]
fn a_dimension_in_a_side_view_has_its_line_at_the_third_click() {
    for (view, corner, along) in [
        (AppCommand::ViewFront, v(0.0, 0.0, 20.0), v(100.0, 0.0, 0.0)),
        (AppCommand::ViewFront, v(0.0, 0.0, 0.0), v(0.0, 0.0, 20.0)),
        (
            AppCommand::ViewRight,
            v(100.0, 0.0, 20.0),
            v(0.0, 60.0, 0.0),
        ),
        (AppCommand::ViewRight, v(100.0, 0.0, 0.0), v(0.0, 0.0, 20.0)),
    ] {
        for parallel in [false, true] {
            let what = format!("{view:?} parallel={parallel} {along:?}");
            let mut shell = seen_from(view, parallel);
            let undo_steps = shell.app().undo_step_count();
            shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
            shell.close_menu("menu-tools");
            shell.settle();
            click(&mut shell, corner);
            click(&mut shell, corner + along);
            // Over a width, beside a height, in the plane of the view.
            let aside = if along.z > 0.0 {
                let side = if corner.x > 0.0 {
                    v(0.0, 1.0, 0.0)
                } else {
                    v(1.0, 0.0, 0.0)
                };
                side * -14.0
            } else {
                v(0.0, 0.0, 15.0)
            };
            let line = corner + along * 0.5 + aside;
            click(&mut shell, line);
            idle(&mut shell);
            assert_eq!(
                shell.app().undo_step_count(),
                undo_steps + 1,
                "{what}: {}",
                shell.app().action_digest()
            );
            let snapshot = shell.app().document_snapshot();
            let [dimension] = snapshot.annotations() else {
                panic!("{what}: {:?}", snapshot.annotations());
            };
            assert!(matches!(dimension.mark, AnnotationMark::Dimension { .. }));
            let layout = dimension.dimension().unwrap();
            assert!((layout.value_mm - along.length()).abs() < 1e-6, "{what}");
            assert_near(layout.middle().into(), line, 1.0, &what);
        }
    }
}
