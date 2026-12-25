//! What the mark shows is what the tool takes: a point beside a locked axis counts by how far
//! along it lies (R1223og-SN-6, MV-4), a turn goes exactly to a marked point (MV-6), a hole
//! to the end of a drawn line (PP-10), Measure to the face pointed at (SN-1).
use crate::harness;
use crate::solids_by_hand::{
    at, bounds_of, boxed_with, click, idle, placed_solids, point_at, typed, v,
};

use eframe::egui::{Key, Vec2};
use harness::{BoxPart, Shell, replace_scene_with_boxes};
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_interaction::{SnapKind, Vec3};
use ketchup_model::document::{FeatureKind, OccurrenceId};

/// A 100 x 60 x 40 box at the origin and 80 x 60 ones of the heights at the places given.
pub(crate) fn scene(others: &[([f64; 3], f64)]) -> (Shell, OccurrenceId) {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    let mut parts = vec![BoxPart {
        name: "A",
        size_mm: [100.0, 60.0, 40.0],
        origin_mm: [0.0; 3],
    }];
    parts.extend(others.iter().map(|(origin_mm, height)| BoxPart {
        name: "B",
        size_mm: [80.0, 60.0, *height],
        origin_mm: *origin_mm,
    }));
    replace_scene_with_boxes(shell.app_mut(), &parts);
    idle(&mut shell);
    shell.key(Key::Z, harness::shift());
    shell.settle();
    let snapshot = shell.app().document_snapshot();
    let first = snapshot.occurrences().next().unwrap().id();
    (shell, first)
}

#[track_caller]
pub(crate) fn assert_near(actual: Vec3, expected: Vec3, what: &str) {
    let away = (actual - expected).length();
    assert!(away < 1e-6, "{what}: {actual:?} instead of {expected:?}");
}

/// Points at `corner` from a few pixels away, so only the mark puts the point on it.
fn aim_near(shell: &mut Shell, corner: Vec3) {
    let near = at(shell, corner) + Vec2::new(3.0, -2.0);
    shell.move_pointer(near);
    shell.settle();
    let marked = shell.app().hovered_snap_position();
    assert_near(marked.expect("a mark"), corner, "marked");
    assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Endpoint));
}

/// At most the face under the pointer is marked, which leaves the point to the pointer.
#[track_caller]
fn assert_no_point_marked(shell: &Shell) {
    let marked = shell.app().hovered_snap_kind();
    assert!(matches!(marked, None | Some(SnapKind::Face)), "{marked:?}");
}

fn click_near(shell: &mut Shell, corner: Vec3) {
    aim_near(shell, corner);
    let near = at(shell, corner) + Vec2::new(3.0, -2.0);
    shell.click_at(near);
    idle(shell);
}

/// Both ends of the one line drawn.
pub(crate) fn line_ends(shell: &Shell) -> [Vec3; 2] {
    let snapshot = shell.app().document_snapshot();
    snapshot
        .occurrences()
        .find_map(|occurrence| {
            let [feature] = snapshot
                .definition(occurrence.definition_id())?
                .feature_ids()
            else {
                return None;
            };
            let FeatureKind::Profile { segments, .. } = snapshot.feature(*feature)?.kind() else {
                return None;
            };
            let world = snapshot.world_transform_for_occurrence(occurrence.id())?;
            let segment = segments.first()?;
            Some(
                [segment.start_mm(), segment.end_mm()]
                    .map(|[x, y]| Vec3::from(world.transform_point([x, y, 0.0]))),
            )
        })
        .expect("a line")
}

#[test]
fn a_line_locked_to_an_axis_goes_as_far_as_the_marked_corner_beside_it() {
    let corner = v(200.0, 50.0, 70.0);
    for (key, end) in [
        (Key::ArrowRight, v(200.0, 0.0, 40.0)),
        (Key::ArrowLeft, v(0.0, 50.0, 40.0)),
        (Key::ArrowUp, v(0.0, 0.0, 70.0)),
    ] {
        let (mut shell, _) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
        shell.press_key(Key::L);
        click(&mut shell, v(0.0, 0.0, 40.0));
        shell.press_key(key);
        click_near(&mut shell, corner);
        let [from, to] = line_ends(&shell);
        assert_near(from, v(0.0, 0.0, 40.0), "start");
        assert_near(to, end, "end");
    }
}

#[test]
fn a_part_moved_along_a_locked_axis_stops_level_with_the_marked_corner() {
    let corner = v(200.0, 50.0, 70.0);
    for (key, way) in [
        (Key::ArrowRight, v(200.0, 0.0, 0.0)),
        (Key::ArrowLeft, v(0.0, 50.0, 0.0)),
        (Key::ArrowUp, v(0.0, 0.0, 30.0)),
    ] {
        let (mut shell, id) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
        shell.press_key(Key::M);
        click(&mut shell, v(0.0, 0.0, 40.0));
        shell.press_key(key);
        // On the way there, the part goes with the pointer.
        point_at(&mut shell, v(60.0, -40.0, 0.0));
        click_near(&mut shell, corner);
        let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
        assert_near(origin, way, &format!("{key:?}"));
    }
}

/// A corner level with the start says nothing about how far to go, so the line follows the
/// pointer there instead of shrinking to nothing.
#[test]
fn a_corner_level_with_the_start_does_not_hold_a_locked_line() {
    let (mut shell, _) = scene(&[([200.0, 50.0, 0.0], 40.0)]);
    shell.press_key(Key::L);
    click(&mut shell, v(0.0, 0.0, 40.0));
    shell.press_key(Key::ArrowUp);
    point_at(&mut shell, v(200.0, 50.0, 40.0));
    assert_ne!(shell.app().hovered_snap_kind(), Some(SnapKind::Endpoint));
}

#[test]
fn a_part_is_turned_exactly_to_the_marked_corner() {
    let target = v(180.0, 110.0, 40.0);
    let (mut shell, id) = scene(&[([180.0, 110.0, 0.0], 40.0)]);
    assert!(shell.app_mut().headless_select_occurrence(id));
    shell.press_key(Key::Q);
    click(&mut shell, v(0.0, 0.0, 40.0));
    click_near(&mut shell, v(100.0, 0.0, 40.0));
    click_near(&mut shell, target);
    let snapshot = shell.app().document_snapshot();
    let world = snapshot.world_transform_for_occurrence(id).unwrap();
    let [from, to] = [[0.0; 3], [1.0, 0.0, 0.0]].map(|p| Vec3::from(world.transform_point(p)));
    let way = target - v(0.0, 0.0, 40.0);
    assert_near(
        to - from,
        way * (1.0 / way.length()),
        "turned to the corner",
    );
}

/// A typed 22.25 turned the part right and was reported as 22.3 (R1223og-MV-11).
#[test]
fn a_typed_angle_is_said_as_it_was_typed() {
    let (mut shell, id) = scene(&[]);
    assert!(shell.app_mut().headless_select_occurrence(id));
    shell.press_key(Key::Q);
    click(&mut shell, v(0.0, 0.0, 40.0));
    typed(&mut shell, "22.25");
    let digest = shell.app().action_digest();
    assert!(digest.contains("22.25"), "{digest}");
    let snapshot = shell.app().document_snapshot();
    let world = snapshot.world_transform_for_occurrence(id).unwrap();
    let [x, y, _] = world.transform_vector([1.0, 0.0, 0.0]);
    let angle = y.atan2(x).to_degrees();
    assert!((angle - 22.25).abs() < 1e-9, "{angle}");
}

/// Beside every mark a turn still keeps to its steps, over an edge too.
#[test]
fn a_turn_beside_a_marked_point_keeps_to_whole_steps() {
    let (mut shell, id) = scene(&[([180.0, 110.0, 0.0], 40.0)]);
    assert!(shell.app_mut().headless_select_occurrence(id));
    shell.press_key(Key::Q);
    click(&mut shell, v(0.0, 0.0, 40.0));
    click_near(&mut shell, v(100.0, 0.0, 40.0));
    // On the near edge of the other box, a third along it: 26.9 degrees.
    let on_edge = v(207.0, 110.0, 40.0);
    point_at(&mut shell, on_edge);
    assert_no_point_marked(&shell);
    click(&mut shell, on_edge);
    idle(&mut shell);
    let snapshot = shell.app().document_snapshot();
    let world = snapshot.world_transform_for_occurrence(id).unwrap();
    let [from, to] = [[0.0; 3], [1.0, 0.0, 0.0]].map(|p| Vec3::from(world.transform_point(p)));
    let angle = (to - from).y.atan2((to - from).x).to_degrees();
    assert!((angle - 30.0).abs() < 1e-6, "{angle}");
}

#[test]
fn a_hole_is_drilled_at_the_marked_end_of_a_line_on_the_face() {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    shell.press_key(Key::L);
    click(&mut shell, v(20.0, 15.0, 20.0));
    click(&mut shell, v(57.0, 33.0, 20.0));
    shell.press_key(Key::Escape);
    let [_, end] = line_ends(&shell);
    shell.click_menu_command("menu-model", AppCommand::Hole);
    shell.close_menu("menu-model");
    click_near(&mut shell, end);
    let drilled = shell.wait_until(|shell| {
        shell.settle();
        placed_solids(&shell.app().document_snapshot())
            .is_ok_and(|solids| solids.iter().any(|solid| solid.volume_mm3 < 119_900.0))
    });
    assert!(drilled, "{}", shell.app().action_digest());
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let rim = solids[0]
        .points
        .iter()
        .filter(|[x, y, z]| {
            (z - 20.0).abs() < 1e-6 && (1.0..99.0).contains(x) && (1.0..59.0).contains(y)
        })
        .copied()
        .collect::<Vec<_>>();
    let [low, high] = bounds_of(&rim).expect("the rim of the hole");
    let middle = [0, 1].map(|axis| (low[axis] + high[axis]) / 2.0);
    // The rim is drawn by chords.
    assert!(
        (middle[0] - end.x).abs() < 0.05 && (middle[1] - end.y).abs() < 0.05,
        "{middle:?} instead of {end:?}"
    );
}

/// Edges and corners of the part, or of one flush with it, take no hole: half of it would
/// be outside and it would be refused.
#[test]
fn a_hole_beside_an_edge_is_drilled_where_it_is_pointed_at() {
    let (mut shell, _) = scene(&[([100.0, 0.0, 0.0], 40.0)]);
    shell.click_menu_command("menu-model", AppCommand::Hole);
    shell.close_menu("menu-model");
    for (edge, inside) in [
        (v(0.0, 0.0, 40.0), v(50.0, 30.0, 40.0)),
        (v(100.0, 20.0, 40.0), v(50.0, 20.0, 40.0)),
        (v(100.0, 20.0, 40.0), v(150.0, 20.0, 40.0)),
        (v(100.0, 30.0, 40.0), v(150.0, 30.0, 40.0)),
    ] {
        let from = at(&shell, edge);
        let way = (at(&shell, inside) - from).normalized();
        shell.move_pointer(from + way * 6.0);
        shell.settle();
        assert_no_point_marked(&shell);
    }
}

/// Pinned in the middle of a move the part starts from the pin, but once it went to a mark
/// it keeps level with the pointer and does not leap back beside it.
#[test]
fn a_part_pinned_in_the_middle_of_a_move_does_not_leap_back_after_a_mark() {
    let (mut shell, id) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
    shell.press_key(Key::M);
    click(&mut shell, v(0.0, 0.0, 40.0));
    point_at(&mut shell, v(120.0, 0.0, 40.0));
    shell.press_key(Key::ArrowRight);
    point_at(&mut shell, v(130.0, 0.0, 40.0));
    aim_near(&mut shell, v(200.0, 50.0, 70.0));
    let beside = v(230.0, 0.0, 40.0);
    point_at(&mut shell, beside);
    assert_no_point_marked(&shell);
    click(&mut shell, beside);
    idle(&mut shell);
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert!((origin - v(230.0, 0.0, 0.0)).length() < 0.5, "{origin:?}");
}

/// Seen from straight above, the blue axis points into the view: only a marked corner says
/// how far along it to go.
#[test]
fn a_locked_axis_pointing_into_the_view_takes_the_marked_corner() {
    let corner = v(200.0, 50.0, 70.0);
    for key in [Key::L, Key::M] {
        let (mut shell, id) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
        shell.click_menu_command("menu-view", AppCommand::ViewTop);
        shell.close_menu("menu-view");
        idle(&mut shell);
        shell.press_key(key);
        click(&mut shell, v(0.0, 0.0, 40.0));
        shell.press_key(Key::ArrowUp);
        click_near(&mut shell, corner);
        if key == Key::L {
            assert_near(line_ends(&shell)[1], v(0.0, 0.0, 70.0), "line");
        } else {
            let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
            assert_near(origin, v(0.0, 0.0, 30.0), "move");
        }
    }
}

/// The pointer going up along the blue axis crosses edges far behind it; none of them pulls
/// the end of the line away from the pointer.
#[test]
fn edges_behind_a_locked_axis_do_not_throw_the_line_about() {
    let (mut shell, _) = scene(&[([-60.0, 200.0, 0.0], 70.0), ([-90.0, 320.0, 0.0], 25.0)]);
    let start = v(0.0, 0.0, 40.0);
    shell.press_key(Key::L);
    click(&mut shell, start);
    shell.press_key(Key::ArrowUp);
    let mut edges = 0;
    for step in 4..90 {
        let up = v(0.0, 0.0, 40.0 + f64::from(step) * 3.0);
        point_at(&mut shell, up);
        let marked = shell.app().hovered_snap_position();
        if shell.app().hovered_snap_kind() == Some(SnapKind::Edge) {
            edges += 1;
            let end = v(0.0, 0.0, marked.expect("an edge").z);
            let away = at(&shell, end).distance(at(&shell, up));
            assert!(away <= 17.0, "at {up:?} the line ends {away} px away");
        }
    }
    assert!(edges < 80, "{edges}");
}

#[test]
fn measure_takes_the_face_pointed_at_not_the_ground_behind_it() {
    let (mut shell, _) = scene(&[]);
    shell.press_key(Key::T);
    click(&mut shell, v(100.0, 0.0, 0.0));
    click(&mut shell, v(40.0, 25.0, 40.0));
    let (from, to) = shell.app().measured_points().unwrap();
    assert_near(from, v(100.0, 0.0, 0.0), "from the corner");
    assert!((to.z - 40.0).abs() < 1e-6, "{to:?}");
    assert!((to - v(40.0, 25.0, 40.0)).length() < 0.5, "{to:?}");
}

/// With the blue axis locked, the top of a part says its height and its side does not.
#[test]
fn measure_along_a_locked_axis_takes_a_face_square_to_it() {
    let (mut shell, _) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
    shell.press_key(Key::T);
    click(&mut shell, v(100.0, 0.0, 0.0));
    shell.press_key(Key::ArrowUp);
    click(&mut shell, v(240.0, 80.0, 70.0));
    let distance = shell.app().measured_distance_mm().unwrap();
    assert!((distance - 70.0).abs() < 1e-6, "{distance}");
}

/// The top the measuring starts from says no height: over it the end goes along the axis
/// with the pointer.
#[test]
fn measure_along_a_locked_axis_does_not_stay_on_the_face_it_starts_from() {
    let (mut shell, _) = scene(&[]);
    shell.press_key(Key::T);
    let start = v(100.0, 0.0, 40.0);
    click(&mut shell, start);
    shell.press_key(Key::ArrowUp);
    click(&mut shell, start + v(0.0, 0.0, 20.0));
    let distance = shell.app().measured_distance_mm().unwrap();
    assert!((distance - 20.0).abs() < 0.5, "{distance}");
}

/// The floor behind the axis is not what the pointer going up along it points at.
#[test]
fn measure_along_a_locked_axis_is_not_pulled_down_to_the_floor_behind_it() {
    let (mut shell, _) = scene(&[]);
    let floor = BoxPart {
        name: "Floor",
        size_mm: [800.0, 800.0, 10.0],
        origin_mm: [-300.0, -300.0, -10.0],
    };
    let part = BoxPart {
        name: "A",
        size_mm: [100.0, 60.0, 40.0],
        origin_mm: [0.0; 3],
    };
    replace_scene_with_boxes(shell.app_mut(), &[part, floor]);
    idle(&mut shell);
    shell.press_key(Key::T);
    let start = v(0.0, 0.0, 40.0);
    click(&mut shell, start);
    shell.press_key(Key::ArrowUp);
    click(&mut shell, start + v(0.0, 0.0, 90.0));
    let distance = shell.app().measured_distance_mm().unwrap();
    assert!((distance - 90.0).abs() < 1.0, "{distance}");
}

/// Where the axis meets the floor, the floor gives the exact height, a few pixels off the
/// axis too.
#[test]
fn measure_down_a_locked_axis_ends_exactly_on_the_floor_it_meets() {
    for (x, y) in [(0.0, 0.0), (5.0, 3.0), (-6.0, 4.0), (10.0, 6.0)] {
        let (mut shell, _) = scene(&[]);
        let part = |name, size_mm, origin_mm| BoxPart {
            name,
            size_mm,
            origin_mm,
        };
        let parts = [
            part("Floor", [800.0, 800.0, 10.0], [-300.0, -300.0, -10.0]),
            part("Shelf", [200.0, 100.0, 18.0], [100.0, 0.0, 60.0]),
        ];
        replace_scene_with_boxes(shell.app_mut(), &parts);
        idle(&mut shell);
        shell.press_key(Key::T);
        click(&mut shell, v(100.0, 0.0, 60.0));
        shell.press_key(Key::ArrowUp);
        let foot = at(&shell, v(100.0, 0.0, 0.0)) + Vec2::new(x, y);
        shell.move_pointer(foot);
        shell.settle();
        shell.click_at(foot);
        idle(&mut shell);
        let distance = shell.app().measured_distance_mm().unwrap();
        assert!((distance - 60.0).abs() < 1e-6, "{x} {y}: {distance}");
    }
}

/// Pointed at beside the axis, a level edge says its height.
#[test]
fn a_locked_line_goes_level_with_the_edge_pointed_at() {
    let (mut shell, _) = scene(&[([200.0, 50.0, 0.0], 70.0)]);
    shell.press_key(Key::L);
    click(&mut shell, v(0.0, 0.0, 40.0));
    shell.press_key(Key::ArrowUp);
    let edge = v(222.0, 50.0, 70.0);
    point_at(&mut shell, edge);
    assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Edge));
    click(&mut shell, edge);
    idle(&mut shell);
    assert_near(line_ends(&shell)[1], v(0.0, 0.0, 70.0), "end");
}
