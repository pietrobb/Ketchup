//! Values typed as a slope, an offset or a length at an angle.

use crate::group_shapes_ui::drawn_outline;
use crate::harness;
use crate::solids_by_hand::{click, point_at, program_owns_the_document};

use eframe::egui::Key;
use harness::{BoxPart, Shell, replace_scene_with_boxes};
use ketchup_app::{AppCommand, KetchupApp};
use ketchup_interaction::Vec3;
use ketchup_model::document::{FeatureKind, ProfileSegment};

fn enter(shell: &mut Shell, value: &str) {
    shell.type_text(value);
    shell.press_key(Key::Enter);
}

/// Every open line of the model from its start to its end, in the order drawn.
pub(crate) fn lines(shell: &Shell) -> Vec<[Vec3; 2]> {
    let snapshot = shell.app().document_snapshot();
    (snapshot.occurrences())
        .filter_map(|occurrence| {
            let transform = snapshot.world_transform_for_occurrence(occurrence.id())?;
            let world = |[x, y]: [f64; 2]| {
                let [x, y, z] = transform.transform_point([x, y, 0.0]);
                Vec3::new(x, y, z)
            };
            snapshot
                .features()
                .find_map(|feature| match feature.kind() {
                    FeatureKind::Profile {
                        closed: false,
                        segments,
                    } if feature.definition_id() == occurrence.definition_id() => {
                        match segments.as_slice() {
                            [ProfileSegment::Line { start_mm, end_mm }] => {
                                Some([world(*start_mm), world(*end_mm)])
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
        })
        .collect()
}

fn assert_point(actual: Vec3, expected: Vec3) {
    let d = actual - expected;
    assert!(
        d.x.abs().max(d.y.abs()).max(d.z.abs()) < 1.0e-6,
        "{actual:?} != {expected:?}"
    );
}

fn line_from_origin() -> Shell {
    let mut shell = Shell::new();
    shell.click_command(AppCommand::Line);
    shell.click_at(shell.app().viewport_position(Vec3::ZERO).unwrap());
    shell
}

/// R1223og-MV-G3: a roof is given as its rise over its run.
#[test]
fn rotate_takes_a_slope() {
    for (value, slope) in [("3:12", 0.25), ("35%", 0.35), ("-3:12", -0.25)] {
        let mut app = KetchupApp::new();
        assert!(app.create_box());
        let mut shell = Shell::from_app(app);
        shell.click_command(AppCommand::Rotate);
        shell.press_key(Key::ArrowRight);
        enter(&mut shell, value);
        let snapshot = shell.app().document_snapshot();
        let occurrence = snapshot.occurrences().last().unwrap();
        let transform = snapshot
            .world_transform_for_occurrence(occurrence.id())
            .unwrap();
        let [x, y, z] = transform.transform_vector([0.0, 1.0, 0.0]);
        assert!(x.abs() < 1.0e-9, "{value}: {}", shell.app().action_digest());
        assert!((z / y - slope).abs() < 1.0e-9, "{value}: {}", z / y);
    }
}

/// R1223og-DR-G7: the next point of a line by a step along the axes, or a length and an
/// angle, whichever way the pointer is.
#[test]
fn a_line_ends_at_a_typed_step_or_a_length_at_an_angle() {
    let root = 500.0 * std::f64::consts::SQRT_2;
    for (value, end) in [
        ("300;400", Vec3::new(300.0, 400.0, 0.0)),
        ("1000<45", Vec3::new(root, root, 0.0)),
        ("10;20;30", Vec3::new(10.0, 20.0, 30.0)),
        ("-10;0", Vec3::new(-10.0, 0.0, 0.0)),
    ] {
        let mut shell = line_from_origin();
        let undo = shell.app().undo_step_count();
        enter(&mut shell, value);
        let drawn = lines(&shell);
        assert_eq!(drawn.len(), 1, "{value}: {}", shell.app().action_digest());
        assert_point(drawn[0][0], Vec3::ZERO);
        assert_point(drawn[0][1], end);
        assert_eq!(shell.app().undo_step_count(), undo + 1);
    }
}

#[test]
fn on_an_upright_plane_the_second_value_goes_up() {
    let mut shell = Shell::new();
    shell.click_menu_command("menu-view", AppCommand::ViewFront);
    shell.close_menu("menu-view");
    shell.click_command(AppCommand::Line);
    shell.click_at(shell.app().viewport_position(Vec3::ZERO).unwrap());
    enter(&mut shell, "100;50");
    let [start, end] = lines(&shell)[0];
    let went = end - start;
    assert!((went.z - 50.0).abs() < 1.0e-6, "{went:?}");
    assert!((went.x.abs() - 100.0).abs() < 1.0e-6, "{went:?}");
    assert!(went.y.abs() < 1.0e-6, "{went:?}");
}

#[test]
fn an_outline_typed_step_by_step_closes_with_its_area() {
    let mut shell = line_from_origin();
    for value in ["300;0", "0;200", "300<180", "0;-200"] {
        enter(&mut shell, value);
    }
    let (area, ..) = drawn_outline(&shell);
    assert!((area - 60_000.0).abs() < 1.0e-3, "{area}");
}

#[test]
fn a_step_that_cannot_be_read_draws_nothing_and_says_what_can() {
    let mut shell = line_from_origin();
    let undo = shell.app().undo_step_count();
    for value in ["300;", "100<", "1;2;3;4", "3:4"] {
        enter(&mut shell, value);
        assert_eq!(shell.app().undo_step_count(), undo, "{value}");
        let said = shell.catalog().text("digest-offset-invalid");
        assert_eq!(shell.app().action_digest(), said, "{value}");
        // Esc in the field drops the value with the line begun.
        shell = line_from_origin();
    }
    enter(&mut shell, "0;0");
    assert_eq!(shell.app().undo_step_count(), undo);
    let said = shell.catalog().text("digest-shape-too-small");
    assert_eq!(shell.app().action_digest(), said);
}

/// Two boards: a 100 x 60 x 20 one with its lowest corner at 10, 20, 30, and one 500 mm
/// further along X.
fn two_boards() -> Shell {
    let mut app = KetchupApp::new();
    let board = |name, x| BoxPart {
        name,
        size_mm: [100.0, 60.0, 20.0],
        origin_mm: [x, 20.0, 30.0],
    };
    replace_scene_with_boxes(&mut app, &[board("a", 10.0), board("b", 510.0)]);
    let mut shell = Shell::from_app(app);
    // Until their solids are there, the boards cannot be clicked.
    let ready = shell.wait_until(|shell| {
        shell.settle();
        shell.app().exact_render_body_count() == 2
    });
    assert!(ready, "both boards are shown");
    shell
}

/// The lowest corner of the part made as number `part`.
fn corner(shell: &Shell, part: usize) -> Vec3 {
    let snapshot = shell.app().document_snapshot();
    let id = snapshot.occurrences().nth(part).unwrap().id();
    let placed = snapshot.world_transform_for_occurrence(id).unwrap();
    let [x, y, z] = placed.transform_point([0.0; 3]);
    Vec3::new(x, y, z)
}

/// R1223og-MV-G5: a corner taken goes to the point typed, wherever the pointer is.
#[test]
fn a_taken_corner_goes_to_a_typed_point() {
    let mut shell = two_boards();
    let taken = Vec3::new(110.0, 20.0, 50.0);
    click(&mut shell, Vec3::new(60.0, 50.0, 50.0));
    shell.press_key(Key::M);
    click(&mut shell, taken);
    point_at(&mut shell, taken + Vec3::new(30.0, -10.0, 0.0));
    let undo = shell.app().undo_step_count();
    enter(&mut shell, "[1000;0;2800]");
    let said = shell.app().action_digest();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{said}");
    assert_point(corner(&shell, 0), Vec3::new(900.0, 0.0, 2780.0));
    assert_point(corner(&shell, 1), Vec3::new(510.0, 20.0, 30.0));
}

/// With nothing taken it is the lowest corner that goes there, each time measured from
/// where the part is, not from where the last move began.
#[test]
fn the_lowest_corner_goes_to_a_typed_point_with_nothing_taken() {
    let mut shell = two_boards();
    click(&mut shell, Vec3::new(60.0, 50.0, 50.0));
    shell.click_command(AppCommand::Move);
    let undo = shell.app().undo_step_count();
    for (step, (value, end)) in [
        ("[1000;0;2800]", Vec3::new(1000.0, 0.0, 2800.0)),
        ("[-5;7;0]", Vec3::new(-5.0, 7.0, 0.0)),
        ("[500;500]", Vec3::new(500.0, 500.0, 0.0)),
    ]
    .into_iter()
    .enumerate()
    {
        enter(&mut shell, value);
        assert_point(corner(&shell, 0), end);
        assert_eq!(shell.app().undo_step_count(), undo + step + 1, "{value}");
    }
    for (value, said) in [
        ("[500;500]", "digest-move-already-there"),
        ("[1;2", "digest-move-invalid"),
    ] {
        enter(&mut shell, value);
        assert_eq!(shell.app().action_digest(), shell.catalog().text(said));
        assert_eq!(shell.app().undo_step_count(), undo + 3, "{value}");
    }
}

/// The card of the selection shows its lowest corner, and a coordinate typed over moves
/// everything selected by as much, one Undo step.
#[test]
fn a_coordinate_typed_over_moves_the_whole_selection() {
    let mut shell = two_boards();
    shell.key(Key::A, harness::ctrl());
    let undo = shell.app().undo_step_count();
    let field = |shell: &Shell, axis: &str| {
        let axis = std::collections::BTreeMap::from([("axis", axis.to_owned())]);
        shell.catalog().format("selection-position-axis", &axis)
    };
    let label = field(&shell, "Z");
    let retype = |shell: &mut Shell, value: &str| {
        shell.focus_text_input(&label);
        shell.key(Key::A, harness::ctrl());
        shell.type_text(value);
    };
    retype(&mut shell, "1m+30");
    shell.press_key(Key::Enter);
    assert_point(corner(&shell, 0), Vec3::new(10.0, 20.0, 1030.0));
    assert_point(corner(&shell, 1), Vec3::new(510.0, 20.0, 1030.0));
    assert_eq!(shell.app().undo_step_count(), undo + 1);

    // Esc puts the old number back and keeps the selection; text that is no number moves
    // nothing and says why.
    retype(&mut shell, "7");
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().selected_occurrence_count(), 2);
    // An emptied field is no coordinate either way: the number is back.
    shell.focus_text_input(&label);
    shell.key(Key::A, harness::ctrl());
    shell.press_key(Key::Delete);
    let before = shell.app().action_digest().to_owned();
    shell.press_key(Key::Enter);
    assert_eq!(shell.app().action_digest(), before);
    retype(&mut shell, "7;8");
    shell.press_key(Key::Enter);
    assert!(shell.app().action_digest().contains("7;8"));
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_point(corner(&shell, 0), Vec3::new(10.0, 20.0, 1030.0));
}

/// Going back to an earlier field took the coordinate just typed away without a word.
#[test]
fn a_coordinate_typed_over_is_taken_whichever_field_is_next() {
    for backwards in ["click", "tab"] {
        let mut shell = two_boards();
        shell.key(Key::A, harness::ctrl());
        let field = |axis: &str| {
            let axis = std::collections::BTreeMap::from([("axis", axis.to_owned())]);
            ketchup_interaction::LocaleCatalog::english().format("selection-position-axis", &axis)
        };
        shell.focus_text_input(&field("Z"));
        shell.key(Key::A, harness::ctrl());
        shell.type_text("2800");
        if backwards == "click" {
            shell.click_text_input(&field("X"));
        } else {
            shell.key(Key::Tab, harness::shift());
        }
        assert_point(corner(&shell, 0), Vec3::new(10.0, 20.0, 2800.0));
        // The field gone to is being typed over now.
        shell.key(Key::A, harness::ctrl());
        shell.type_text("300");
        shell.press_key(Key::Enter);
        let expected = if backwards == "click" {
            Vec3::new(300.0, 20.0, 2800.0)
        } else {
            Vec3::new(10.0, 300.0, 2800.0)
        };
        assert_point(corner(&shell, 0), expected);
    }
}

/// Enter with a value the tool cannot take says so at once, not after the click it asked for.
#[test]
fn a_value_no_tool_can_take_is_told_on_enter() {
    let mut shell = crate::solids_by_hand::boxed();
    let said = |shell: &mut Shell, value: &str| {
        crate::solids_by_hand::typed(shell, value);
        shell.app().action_digest().to_owned()
    };
    let text = |shell: &Shell, key: &str| shell.catalog().text(key);
    shell.click_menu_command("menu-model", AppCommand::Hole);
    for (value, says) in [
        ("0", "digest-hole-invalid-size"),
        ("M8", "digest-hole-invalid-size"),
        ("8 10", "status-hole-face"),
    ] {
        assert_eq!(said(&mut shell, value), text(&shell, says), "{value}");
    }
    // One refused by the part says why, without the code programs get.
    said(&mut shell, "200");
    click(&mut shell, Vec3::new(30.0, 30.0, 20.0));
    crate::solids_by_hand::idle(&mut shell);
    let digest = shell.app().action_digest();
    assert!(digest.starts_with("Not applied: Hole 1:"), "{digest}");
    // An angle typed before the axis is clicked.
    let mut shell = crate::solids_by_hand::empty();
    shell.press_key(Key::R);
    click(&mut shell, Vec3::new(20.0, 0.0, 0.0));
    point_at(&mut shell, Vec3::new(50.0, 20.0, 0.0));
    crate::solids_by_hand::typed(&mut shell, "30;20");
    shell.click_menu_command("menu-model", AppCommand::Revolve);
    let axis = text(&shell, "status-revolve-axis-start");
    assert_eq!(said(&mut shell, "90"), axis);
}

/// Why a value was refused stayed in the status line after the tool had gone on.
#[test]
fn a_refusal_goes_once_the_tool_goes_on() {
    let mut shell = crate::solids_by_hand::empty();
    shell.click_command(AppCommand::Spline);
    let active = shell.app().action_digest().to_owned();
    let refused = shell.catalog().text("digest-offset-invalid");
    click(&mut shell, Vec3::new(0.0, 0.0, 0.0));
    for clicked in [false, true] {
        enter(&mut shell, "0");
        assert_eq!(shell.app().action_digest(), refused);
        if clicked {
            click(&mut shell, Vec3::new(60.0, 0.0, 0.0));
        } else {
            enter(&mut shell, "30;40");
        }
        assert_eq!(shell.app().action_digest(), active, "clicked {clicked}");
    }
}

/// A part of a program moved this way stays built by its program.
#[test]
fn a_typed_position_keeps_the_program() {
    let mut shell = crate::solids_by_hand::program_document("box(\"a\", (100, 60, 20))\n", 1);
    shell.key(Key::A, harness::ctrl());
    shell.click_command(AppCommand::Move);
    enter(&mut shell, "[1000;0;2800]");
    crate::solids_by_hand::idle(&mut shell);
    assert!(program_owns_the_document(&shell));
    assert_point(corner(&shell, 0), Vec3::new(1000.0, 0.0, 2800.0));
}
