//! Shift keeps a move on one axis, also when the pointer snaps to a point (R1223og-MV-5).
use crate::harness;

use eframe::egui::{Key, Modifiers, Pos2, Vec2};
use harness::{BoxPart, Shell, replace_scene_with_boxes, shift};
use ketchup_interaction::Vec3;

fn at(shell: &Shell, point: Vec3) -> Pos2 {
    let screen = shell.app().viewport_position(point).unwrap();
    assert!(
        shell.viewport_rect().contains(screen),
        "{point:?} is at {screen:?}, outside {:?}",
        shell.viewport_rect()
    );
    screen
}

/// Moves A from its top corner by two clicks, the second on the corner of B at
/// (300, 50, `height`), with `modifiers` held and `pin` pressed.
fn moved(ortho: bool, modifiers: Modifiers, pin: Option<Key>, height: f64) -> Vec3 {
    let mut shell = Shell::new();
    let part = |name, size_mm, origin_mm| BoxPart {
        name,
        size_mm,
        origin_mm,
    };
    replace_scene_with_boxes(
        shell.app_mut(),
        &[
            part("A", [100.0, 60.0, 40.0], [0.0; 3]),
            part("B", [80.0, 60.0, height], [300.0, 50.0, 0.0]),
        ],
    );
    shell.show_exact_parts(3);
    if ortho {
        shell.press_key(Key::F8);
    }
    let id = shell
        .app()
        .document_snapshot()
        .occurrences()
        .next()
        .unwrap()
        .id()
        .0;
    shell.press_key(Key::M);
    let base = at(&shell, Vec3::new(0.0, 0.0, 40.0));
    shell.move_pointer(base);
    shell.click_at(base);
    if let Some(pin) = pin {
        shell.press_key(pin);
    }
    let corner = Vec3::new(300.0, 50.0, height);
    let target = at(&shell, corner);
    shell.move_pointer(target - Vec2::new(20.0, 3.0));
    shell.set_modifiers(modifiers);
    shell.move_pointer(target);
    shell.settle();
    let snap = shell.app().hovered_snap_position().expect("a snap");
    assert!((snap - corner).length() < 1e-3, "{snap:?}");
    shell.click_at_with(target, modifiers);
    shell.set_modifiers(Modifiers::NONE);
    shell.app().occurrence_box_geometry(id).unwrap().0
}

#[test]
fn shift_stops_level_with_the_corner_it_snaps_to_as_ortho_does() {
    let level = Vec3::new(300.0, 0.0, 0.0);
    let free = moved(false, Modifiers::NONE, None, 40.0);
    assert!(
        (free - Vec3::new(300.0, 50.0, 0.0)).length() < 1e-3,
        "{free:?}"
    );
    for (ortho, modifiers) in [(false, shift()), (true, Modifiers::NONE), (true, shift())] {
        let origin = moved(ortho, modifiers, None, 40.0);
        assert!(
            (origin - level).length() < 1e-3,
            "ortho {ortho}: {origin:?}"
        );
    }
}

/// An axis pinned with an arrow key wins over Shift: the travel stays on Y, though X is
/// the longer way to the corner.
#[test]
fn a_pinned_axis_wins_over_shift() {
    let plain = moved(false, Modifiers::NONE, Some(Key::ArrowLeft), 40.0);
    let shifted = moved(false, shift(), Some(Key::ArrowLeft), 40.0);
    assert_eq!((shifted.x, shifted.z), (0.0, 0.0), "{shifted:?}");
    assert!(shifted.y.abs() > 1.0, "{shifted:?}");
    assert!((shifted - plain).length() < 1e-3, "{shifted:?} {plain:?}");
}
