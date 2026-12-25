//! Values typed as a slope, an offset or a length at an angle.

use crate::group_shapes_ui::drawn_outline;
use crate::harness;

use eframe::egui::Key;
use harness::Shell;
use ketchup_app::{AppCommand, KetchupApp};
use ketchup_interaction::Vec3;
use ketchup_model::document::{FeatureKind, ProfileSegment};

fn enter(shell: &mut Shell, value: &str) {
    shell.type_text(value);
    shell.press_key(Key::Enter);
}

/// Every open line of the model from its start to its end, in the order drawn.
fn lines(shell: &Shell) -> Vec<[Vec3; 2]> {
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
