//! Construction guides in the window: dashed over the model, snapped to by every tool, and in
//! nothing that is made of the model (R1223og-SN-G2).
use crate::harness;
use crate::snap_points_ui::{assert_near, line_ends, scene};
use crate::solids_by_hand::{
    assert_close, at, bounds_of, click, empty, idle, placed_solids, point_at, program_document,
    solids, typed, v, worker,
};
use crate::turned_group_ui::{grouped, turn};

use eframe::egui::{Key, Pos2, Shape, Vec2};
use harness::Shell;
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_interaction::{SnapKind, Vec3};
use ketchup_model::document::{CanonicalCommand, CommandBatch, DocumentStore, Snapshot, Transform};
use ketchup_model::guide::Guide;
use ketchup_model::persistence;
use ketchup_view_format::Package;

pub(crate) fn along(through: Vec3, along: Vec3) -> Guide {
    Guide::line(through.to_array(), along.to_array()).unwrap()
}

pub(crate) fn along_x(y: f64, z: f64) -> Guide {
    along(v(0.0, y, z), Vec3::X)
}

pub(crate) fn along_y(x: f64, z: f64) -> Guide {
    along(v(x, 0.0, z), Vec3::Y)
}

/// Saves `snapshot` with `guides` to `path`.
fn save_with(snapshot: &Snapshot, guides: &[Guide], path: &std::path::Path) {
    let mut document = DocumentStore::from_snapshot(snapshot).unwrap();
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetGuides {
            guides: guides.to_vec(),
        }]))
        .unwrap();
    persistence::save_atomic(path, &document.current()).unwrap();
}

/// The document of `shell` with `guides`, opened from its file.
pub(crate) fn with_guides(mut shell: Shell, guides: &[Guide]) -> Shell {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("guides.ketchup");
    save_with(&shell.app().document_snapshot(), guides, &path);
    assert!(shell.app_mut().open_document_path(&path));
    // The window keeps saving its recovery copy beside the file.
    std::mem::forget(directory);
    idle(&mut shell);
    assert_eq!(shell.app().document_snapshot().guides(), guides);
    shell
}

/// The pointer a few pixels beside `point`, so only a mark puts the point on it.
fn beside(shell: &Shell, point: Vec3) -> Pos2 {
    at(shell, point) + Vec2::new(3.0, -2.0)
}

#[track_caller]
fn aim_at_crossing(shell: &mut Shell, point: Vec3) {
    let pointer = beside(shell, point);
    shell.move_pointer(pointer);
    shell.settle();
    let marked = shell.app().hovered_snap_position().expect("a mark");
    assert_near(marked, point, "marked");
}

#[track_caller]
fn click_crossing(shell: &mut Shell, point: Vec3) {
    aim_at_crossing(shell, point);
    let pointer = beside(shell, point);
    shell.click_at(pointer);
    idle(shell);
}

/// The dashes painted on the line on screen through `points`, as the shares of the way
/// between them where each begins and ends.
pub(crate) fn dashes(shell: &Shell, points: [Vec3; 2]) -> Vec<[f32; 2]> {
    let [from, to] = points.map(|point| shell.app().viewport_position(point).unwrap());
    let way = to - from;
    let share = |point: Pos2| {
        let share = (point - from).dot(way) / way.length_sq();
        (point.distance(from + way * share) < 0.3).then_some(share)
    };
    (shell.output_shapes().iter())
        .filter_map(|clipped| match &clipped.shape {
            Shape::LineSegment { points, .. } if points[0].distance(points[1]) <= 5.1 => {
                Some([share(points[0])?, share(points[1])?])
            }
            _ => None,
        })
        .collect()
}

/// A guide is painted dashed from one side of the drawing area to the other, also the end that
/// runs past the eye, and no dash is painted outside.
#[test]
fn a_guide_is_dashed_across_the_whole_view_and_hides_with_its_switch() {
    let guide = [along_x(90.0, 0.0)];
    let (shell, _) = scene(&[]);
    let mut shell = with_guides(shell, &guide);
    for perspective in [false, true] {
        let on_guide = [v(0.0, 90.0, 0.0), v(100.0, 90.0, 0.0)];
        let shown = dashes(&shell, on_guide);
        assert!(shown.len() > 20, "{perspective}: {} dashes", shown.len());
        assert!(shown.len() < 400, "{perspective}: {} dashes", shown.len());
        let rect = shell.viewport_rect();
        let [from, to] = on_guide.map(|point| shell.app().viewport_position(point).unwrap());
        let ends = [
            shown
                .iter()
                .map(|dash| dash[0])
                .fold(f32::INFINITY, f32::min),
            shown
                .iter()
                .map(|dash| dash[1])
                .fold(f32::NEG_INFINITY, f32::max),
        ];
        for end in ends {
            let end = from + (to - from) * end;
            assert!(rect.expand(1.0).contains(end), "{end:?} in {rect:?}");
            assert!(!rect.shrink(12.0).contains(end), "{end:?} in {rect:?}");
        }
        shell.app_mut().toggle_projection_mode();
        shell.settle();
    }
    shell.click_submenu_command("menu-view", "menu-display", view_guides());
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-guides-hidden")
    );
    shell.close_menu("menu-view");
    let on_guide = [v(0.0, 90.0, 0.0), v(100.0, 90.0, 0.0)];
    assert!(dashes(&shell, on_guide).is_empty());
    assert_eq!(shell.app().document_snapshot().guides(), guide);
}

fn view_guides() -> AppCommand {
    AppCommand::View(ketchup_app::ViewFlag::Guides)
}

#[test]
fn a_line_starts_exactly_where_two_guides_cross_and_runs_on_to_a_guide() {
    let guides = [
        along_x(50.0, 0.0),
        along(v(30.0, 50.0, 0.0), v(1.0, 2.0, 0.0)),
        Guide::Point {
            at_mm: [70.0, 25.0, 0.0],
        },
    ];
    let mut shell = with_guides(empty(), &guides);
    shell.press_key(Key::L);
    click_crossing(&mut shell, v(30.0, 50.0, 0.0));
    click_crossing(&mut shell, v(70.0, 25.0, 0.0));
    let [from, to] = line_ends(&shell);
    assert_near(from, v(30.0, 50.0, 0.0), "start");
    assert_near(to, v(70.0, 25.0, 0.0), "end");
    // Anywhere on a guide the point is on it.
    shell.press_key(Key::Escape);
    let pointer = beside(&shell, v(80.0, 50.0, 0.0));
    shell.move_pointer(pointer);
    shell.settle();
    assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Edge));
    let marked = shell.app().hovered_snap_position().unwrap();
    assert!((marked.y - 50.0).abs() < 1e-9 && marked.z.abs() < 1e-9);
    assert!((marked.x - 80.0).abs() < 8.0, "{marked:?}");
}

/// A line drawn from elsewhere runs exactly parallel to the guide pointed at last.
#[test]
fn a_line_runs_parallel_to_a_guide() {
    let guide = along(v(0.0, 40.0, 0.0), v(3.0, 1.0, 0.0));
    let mut shell = with_guides(empty(), &[guide]);
    let on_guide = v(30.0, 50.0, 0.0);
    shell.press_key(Key::L);
    click(&mut shell, v(10.0, 10.0, 0.0));
    point_at(&mut shell, on_guide);
    let near = at(&shell, v(85.0, 35.0, 0.0)) + Vec2::new(0.0, 3.0);
    shell.move_pointer(near);
    shell.settle();
    shell.click_at(near);
    idle(&mut shell);
    let [from, to] = line_ends(&shell);
    let way = to - from;
    assert!((way.x - 3.0 * way.y).abs() < 1e-6, "{way:?}");
    assert!(way.length() > 60.0, "{way:?}");
}

#[test]
fn a_box_drawn_between_guides_has_their_exact_size() {
    let guides = [
        along_x(20.25, 0.0),
        along_x(80.5, 0.0),
        along_y(10.125, 0.0),
        along_y(130.0, 0.0),
    ];
    let mut shell = with_guides(empty(), &guides);
    shell.press_key(Key::R);
    click_crossing(&mut shell, v(10.125, 20.25, 0.0));
    click_crossing(&mut shell, v(130.0, 80.5, 0.0));
    shell.press_key(Key::P);
    click(&mut shell, v(70.0, 50.0, 0.0));
    point_at(&mut shell, v(70.0, 50.0, 30.0));
    typed(&mut shell, "40");
    let [(volume, _)] = solids(&shell).unwrap()[..] else {
        panic!("one box: {}", shell.app().action_digest())
    };
    assert_close(volume, 119.875 * 60.25 * 40.0, 1e-9, "volume");
}

#[test]
fn a_hole_is_drilled_where_guides_cross_on_the_face() {
    let (shell, _) = scene(&[]);
    let mut shell = with_guides(shell, &[along_x(22.0, 40.0), along_y(64.0, 40.0)]);
    shell.click_menu_command("menu-model", AppCommand::Hole);
    shell.close_menu("menu-model");
    click_crossing(&mut shell, v(64.0, 22.0, 40.0));
    let drilled = shell.wait_until(|shell| {
        shell.settle();
        placed_solids(&shell.app().document_snapshot())
            .is_ok_and(|solids| solids.iter().any(|solid| solid.volume_mm3 < 239_900.0))
    });
    assert!(drilled, "{}", shell.app().action_digest());
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let rim = (solids[0].points.iter())
        .filter(|[x, y, z]| {
            (z - 40.0).abs() < 1e-6 && (1.0..99.0).contains(x) && (1.0..59.0).contains(y)
        })
        .copied()
        .collect::<Vec<_>>();
    let [low, high] = bounds_of(&rim).expect("the rim of the hole");
    let middle = [0, 1].map(|axis| (low[axis] + high[axis]) / 2.0);
    // The rim is drawn by chords.
    assert!(
        (middle[0] - 64.0).abs() < 0.05 && (middle[1] - 22.0).abs() < 0.05,
        "{middle:?}"
    );
}

/// The part under the pointer is taken by the point of the guide, which stays; and it goes to a
/// crossing.
#[test]
fn a_part_taken_where_guides_cross_it_moves_and_the_guides_stay() {
    let guides = [
        along_x(22.0, 40.0),
        along_y(64.0, 40.0),
        along_y(164.0, 40.0),
    ];
    let (shell, id) = scene(&[]);
    let mut shell = with_guides(shell, &guides);
    shell.press_key(Key::M);
    click_crossing(&mut shell, v(64.0, 22.0, 40.0));
    click_crossing(&mut shell, v(164.0, 22.0, 40.0));
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert_near(origin, v(100.0, 0.0, 0.0), "moved");
    assert_eq!(shell.app().document_snapshot().guides(), guides);
}

/// The corner of a part drawn from guides is the part's, and so is a point of its edge: Move takes the part by it with the
/// pointer beside the part, and a dimension from there follows the part.
#[test]
fn the_corner_of_a_part_where_guides_cross_is_the_parts() {
    let corner = v(0.0, 0.0, 40.0);
    let guides = [
        along_x(0.0, 40.0),
        along_y(35.0, 40.0),
        Guide::Point {
            at_mm: corner.to_array(),
        },
    ];
    let (shell, id) = scene(&[]);
    let mut shell = with_guides(shell, &guides);
    shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
    click_crossing(&mut shell, corner);
    click_crossing(&mut shell, v(35.0, 0.0, 40.0));
    click(&mut shell, v(50.0, -40.0, 40.0));
    let snapshot = shell.app().document_snapshot();
    let anchored = snapshot.annotations()[0].anchored_ends().count();
    assert_eq!(anchored, 2, "{}", shell.app().action_digest());

    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    shell.press_key(Key::M);
    let outside = at(&shell, corner) + Vec2::new(0.0, 5.0);
    shell.move_pointer(outside);
    shell.settle();
    assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Endpoint));
    shell.click_at(outside);
    point_at(&mut shell, v(0.0, 30.0, 40.0));
    typed(&mut shell, "0;70");
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert_near(origin, v(0.0, 70.0, 0.0), "moved");
}

/// Along the edge of a part drawn between guides, anywhere on it, the point is the part's:
/// a dimension from there follows the part, and Move takes the part from beside it.
#[test]
fn anywhere_along_an_edge_a_guide_runs_on_the_point_is_the_parts() {
    let (shell, _) = scene(&[]);
    let mut shell = with_guides(shell, &[along_x(0.0, 40.0), along_x(60.0, 40.0)]);
    for perspective in [false, true] {
        for x in [13.7, 21.3, 31.9, 63.1, 71.7, 84.9] {
            shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
            for y in [0.0, 60.0] {
                let near = at(&shell, v(x, y, 40.0)) + Vec2::new(0.0, 1.3);
                shell.move_pointer(near);
                shell.settle();
                assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Edge));
                shell.click_at(near);
            }
            click(&mut shell, v(50.0, 20.0, 40.0));
            let snapshot = shell.app().document_snapshot();
            let dimension = snapshot.annotations().last().expect("a dimension");
            assert_eq!(
                dimension.anchored_ends().count(),
                2,
                "{perspective} {x}: {}",
                shell.app().action_digest()
            );
            shell.press_key(Key::Escape);
            shell.press_key(Key::Escape);
            shell.press_key(Key::M);
            let outside = at(&shell, v(x, 0.0, 40.0)) + Vec2::new(0.0, 5.0);
            let undo = shell.app().undo_step_count();
            shell.move_pointer(outside);
            shell.settle();
            shell.click_at(outside);
            point_at(&mut shell, v(x, 30.0, 40.0));
            typed(&mut shell, "0;0;5");
            assert_eq!(
                shell.app().undo_step_count(),
                undo + 1,
                "{perspective} {x}: {}",
                shell.app().action_digest()
            );
            shell.key(Key::Z, harness::ctrl());
            idle(&mut shell);
            shell.press_key(Key::Escape);
        }
        shell.app_mut().toggle_projection_mode();
        shell.settle();
    }
}

/// The point behind `front`, seen at the same place on screen, whose y is `y`.
fn behind(shell: &Shell, front: Vec3, y: f64) -> Vec3 {
    let target = at(shell, front);
    let seen = |x: f64, z: f64| {
        let at = shell.app().viewport_position(v(x, y, z)).unwrap();
        [f64::from(at.x - target.x), f64::from(at.y - target.y)]
    };
    let (mut x, mut z) = (front.x, front.z);
    for _ in 0..20 {
        let [here, right, up] = [seen(x, z), seen(x + 10.0, z), seen(x, z + 10.0)];
        let [a, c] = [0, 1].map(|i| (right[i] - here[i]) / 10.0);
        let [b, d] = [0, 1].map(|i| (up[i] - here[i]) / 10.0);
        let determinant = a * d - b * c;
        x -= (here[0] * d - here[1] * b) / determinant;
        z -= (here[1] * a - here[0] * c) / determinant;
    }
    v(x, y, z)
}

/// A shape begun on a face is on it, and a part is grabbed by its face, though the dashes of
/// a guide behind the part cross there.
#[test]
fn a_guide_behind_the_face_pressed_does_not_take_the_first_point() {
    let front = v(63.0, 0.0, 17.0);
    for perspective in [false, true] {
        let drawn = |guided: bool| {
            let seen = |shell: Shell| {
                let mut shell = shell;
                if perspective {
                    shell.app_mut().toggle_projection_mode();
                }
                shell.key(Key::Z, harness::shift());
                shell.settle();
                shell
            };
            let (shell, id) = scene(&[]);
            let mut shell = seen(shell);
            let hidden = behind(&shell, front, 200.0);
            let near = at(&shell, front);
            if guided {
                let back = [along_x(200.0, hidden.z), along(hidden, Vec3::Z)];
                shell = seen(with_guides(scene(&[]).0, &back));
                assert!(at(&shell, front).distance(near) < 0.01, "the same view");
                assert!(at(&shell, hidden).distance(near) < 0.1, "crosses there");
            }
            shell.press_key(Key::M);
            shell.click_at(near);
            let target = near + Vec2::new(90.0, 40.0);
            shell.move_pointer(target);
            shell.settle();
            shell.click_at(target);
            idle(&mut shell);
            let (moved, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
            shell.press_key(Key::Escape);
            shell.key(Key::Z, harness::ctrl());
            idle(&mut shell);
            shell.press_key(Key::R);
            shell.click_at(near);
            let other = at(&shell, v(80.0, 0.0, 30.0));
            shell.move_pointer(other);
            shell.settle();
            shell.click_at(other);
            idle(&mut shell);
            let snapshot = shell.app().document_snapshot();
            let shape = snapshot.occurrences().last().unwrap();
            assert_ne!(shape.id(), id, "{}", shell.app().action_digest());
            (moved, shape.transform().transform_point([0.0; 3]))
        };
        let (plain, plain_shape) = drawn(false);
        let (guided, shape) = drawn(true);
        assert!(
            (guided - plain).length() < 1e-3,
            "{guided:?}, not {plain:?}"
        );
        assert!(plain_shape[1].abs() < 1e-9, "{plain_shape:?}");
        assert!(shape[1].abs() < 1e-9, "{shape:?} is off the face");
    }
}

/// Where a guide goes through the ground, a face or the plane drawn in is a point of its own.
#[test]
fn a_guide_is_marked_where_it_goes_through_a_face_the_ground_and_the_plane_drawn_in() {
    let upright = |x, y| along(v(x, y, 0.0), Vec3::Z);
    let (shell, _) = scene(&[]);
    let guides = [
        upright(108.0, 20.0),
        upright(35.0, 22.0),
        upright(128.0, 50.0),
    ];
    let mut shell = with_guides(shell, &guides);
    shell.press_key(Key::L);
    for point in [v(108.0, 20.0, 0.0), v(35.0, 22.0, 40.0)] {
        aim_at_crossing(&mut shell, point);
        assert_eq!(
            shell.app().hovered_snap_kind(),
            Some(SnapKind::Intersection)
        );
    }
    shell.press_key(Key::Escape);
    shell.press_key(Key::R);
    click_crossing(&mut shell, v(108.0, 20.0, 0.0));
    click_crossing(&mut shell, v(128.0, 50.0, 0.0));
    shell.press_key(Key::P);
    click(&mut shell, v(118.0, 35.0, 0.0));
    point_at(&mut shell, v(118.0, 35.0, 20.0));
    typed(&mut shell, "25");
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let [low, high] = bounds_of(&solids.last().unwrap().points).unwrap();
    assert_near(low.into(), v(108.0, 20.0, 0.0), "low");
    assert_near(high.into(), v(128.0, 50.0, 25.0), "high");
}

/// Seen end-on, a guide is a cross with one place on screen: every tool marks and takes it,
/// level with where the tool works.
#[test]
fn a_guide_seen_end_on_is_marked() {
    let upright = |x, y| along(v(x, y, 0.0), Vec3::Z);
    let (shell, id) = scene(&[]);
    let guides = [
        upright(108.0, 20.0),
        upright(35.0, 22.0),
        upright(128.0, 50.0),
    ];
    let mut shell = with_guides(shell, &guides);
    shell.click_menu_command("menu-view", AppCommand::ViewTop);
    shell.close_menu("menu-view");
    shell.press_key(Key::R);
    click_crossing(&mut shell, v(108.0, 20.0, 0.0));
    click_crossing(&mut shell, v(128.0, 50.0, 0.0));
    let snapshot = shell.app().document_snapshot();
    let shape = snapshot.occurrences().last().unwrap();
    assert_ne!(shape.id(), id);
    shell.key(Key::Z, harness::ctrl());
    // On the face of the part, and level from there on.
    shell.press_key(Key::T);
    click_crossing(&mut shell, v(35.0, 22.0, 40.0));
    click_crossing(&mut shell, v(108.0, 20.0, 40.0));
    let (from, to) = shell.app().measured_points().unwrap();
    assert_near(from, v(35.0, 22.0, 40.0), "from");
    assert_near(to, v(108.0, 20.0, 40.0), "to");
    shell.press_key(Key::Escape);
    shell.press_key(Key::M);
    click_crossing(&mut shell, v(35.0, 22.0, 40.0));
    click_crossing(&mut shell, v(128.0, 50.0, 40.0));
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert_near(origin, v(93.0, 28.0, 0.0), "moved");
}

#[test]
fn a_guide_crossing_an_edge_is_marked_there_unless_the_edge_is_hidden() {
    // Through the box, crossing its front upper edge and its back lower one.
    let guides = [along(v(35.0, 0.0, 40.0), v(0.0, 60.0, -40.0))];
    let (shell, _) = scene(&[]);
    let mut shell = with_guides(shell, &guides);
    shell.press_key(Key::L);
    aim_at_crossing(&mut shell, v(35.0, 0.0, 40.0));
    assert_eq!(
        shell.app().hovered_snap_kind(),
        Some(SnapKind::Intersection)
    );
    // A line begun at the front goes on to the guide behind, not to the edge nobody sees.
    click_crossing(&mut shell, v(35.0, 0.0, 40.0));
    let pointer = beside(&shell, v(35.0, 60.0, 0.0));
    shell.move_pointer(pointer);
    shell.settle();
    assert_eq!(shell.app().hovered_snap_kind(), Some(SnapKind::Edge));
}

/// Guides are in the coordinates of the document, whichever group is open.
#[test]
fn guides_stay_where_they_are_in_an_opened_turned_group() {
    let (_directory, shell, [first, ..]) = grouped(turn(30.0), Transform::identity());
    let guides = [along_x(25.0, 40.0), along_y(5.0, 40.0), along_y(-8.0, 40.0)];
    let mut shell = with_guides(shell, &guides);
    shell.show_exact_parts(1);
    let (origin, size) = shell.app().occurrence_box_geometry(first.0).unwrap();
    let top = at(&shell, origin + v(size.x * 0.5, size.y * 0.5, size.z));
    for depth in 1..=2 {
        shell.double_click_at(top);
        assert_eq!(shell.app().edit_context_depth(), depth);
    }
    shell.press_key(Key::L);
    click_crossing(&mut shell, v(5.0, 25.0, 40.0));
    click_crossing(&mut shell, v(-8.0, 25.0, 40.0));
    let [from, to] = line_ends(&shell);
    assert_near(from, v(5.0, 25.0, 40.0), "start");
    assert_near(to, v(-8.0, 25.0, 40.0), "end");
    assert_eq!(shell.app().document_snapshot().guides(), guides);
}

#[test]
fn a_hidden_guide_is_not_snapped_to() {
    let (shell, _) = scene(&[]);
    let mut shell = with_guides(shell, &[along_x(22.0, 40.0), along_y(64.0, 40.0)]);
    shell.click_submenu_command("menu-view", "menu-display", view_guides());
    shell.close_menu("menu-view");
    shell.press_key(Key::L);
    let pointer = beside(&shell, v(64.0, 22.0, 40.0));
    shell.move_pointer(pointer);
    shell.settle();
    let marked = shell.app().hovered_snap_kind();
    assert!(matches!(marked, None | Some(SnapKind::Face)), "{marked:?}");
}

/// What a Viewer package holds.
fn package_content(file: &[u8]) -> Vec<u8> {
    let package = Package::read(file).unwrap();
    let mut content = format!("{:?}", package.manifest).into_bytes();
    content.extend(package.glb);
    content
}

/// The rows of a bill of materials but for the digest of the document in their keys.
fn bom_rows(file: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(file.to_vec()).unwrap();
    let rows = (text.lines())
        .filter_map(|line| Some(line.split_once(";position=")?.1))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2, "{text}");
    rows.join("\n").into_bytes()
}

/// What a 3MF file, which is stored unpacked, describes but for the digest of the document.
fn printed(file: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(file);
    let (_, model) = text.split_once("<resources>").unwrap();
    let (model, _) = model.split_once("</model>").unwrap();
    assert_eq!(model.matches("<mesh>").count(), 2);
    model.as_bytes().to_vec()
}

/// Zoom to fit, the parts and every file made of the model are the same with guides and
/// without.
#[test]
fn guides_are_in_nothing_made_of_the_model() {
    let exports = [
        ("export", AppCommand::ExportMeshStl, "stl"),
        ("export", AppCommand::ExportExactStep, "step"),
        ("export", AppCommand::ExportPrintThreeMf, "3mf"),
        ("viewer", AppCommand::ExportViewer, "ketchup-view"),
        ("manufacturing", AppCommand::ExportGeneralFabrication, "csv"),
    ];
    let shell = program_document(
        "board('a', (100, 18, 60))\nboard('b', (80, 25, 70), at = (200, 50, 0))\n",
        2,
    );
    let model = shell.app().document_snapshot();
    let written = |guides: &[Guide]| {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("model.ketchup");
        save_with(&model, guides, &path);
        let mut dialogs = ScriptedFileDialogs::new().always_discard();
        for (_, _, extension) in exports {
            let file = directory.path().join("made").with_extension(extension);
            dialogs = dialogs.queue_export(&file);
        }
        let mut shell = Shell::with_dialogs(dialogs.always_confirm_high_risk_as(7));
        shell.app_mut().connect_exact_worker(worker()).unwrap();
        assert!(shell.app_mut().open_document_path(&path));
        idle(&mut shell);
        shell.key(Key::Z, harness::shift());
        shell.settle();
        let framed = [Vec3::ZERO, v(280.0, 110.0, 70.0)].map(|point| at(&shell, point));
        // The Viewer gets the saved scenes.
        shell.app_mut().save_view("Scene").unwrap();
        idle(&mut shell);
        let files = exports.map(|(menu, command, extension)| {
            let file = directory.path().join("made").with_extension(extension);
            shell.click_submenu_command("menu-file", &format!("menu-file-{menu}"), command);
            assert!(
                shell.wait_until(|shell| {
                    shell.settle();
                    file.exists()
                }),
                "{extension}: {}",
                shell.app().action_digest()
            );
            idle(&mut shell);
            let made = std::fs::read(&file).unwrap();
            match command {
                AppCommand::ExportViewer => package_content(&made),
                AppCommand::ExportGeneralFabrication => bom_rows(&made),
                AppCommand::ExportPrintThreeMf => printed(&made),
                _ => made,
            }
        });
        (framed, files)
    };
    let guides = [
        along_x(9_000.0, 0.0),
        along(Vec3::ZERO, v(1.0, 1.0, 1.0)),
        Guide::Point {
            at_mm: [-5_000.0, 0.0, 900.0],
        },
    ];
    let (framed, files) = written(&[]);
    let (framed_with, files_with) = written(&guides);
    assert_eq!(framed_with, framed);
    for ((_, _, extension), (with, without)) in
        exports.into_iter().zip(files_with.iter().zip(&files))
    {
        assert!(with == without, "{extension} files differ");
    }
}
