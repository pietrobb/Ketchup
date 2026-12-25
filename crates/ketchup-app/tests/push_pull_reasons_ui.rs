//! Push/Pull says how far a face goes and, when it cannot go, the real reason
//! (R1223og-PP-12).

use crate::harness::{Shell, shift};
use crate::solids_by_hand::{at, boxed_with, click, idle, point_at, solids, typed, v};
use eframe::egui::Key;
use ketchup_app::dialogs::ScriptedFileDialogs;
use std::collections::BTreeMap;

fn boxed() -> Shell {
    boxed_with(ScriptedFileDialogs::new())
}

/// The default box with a round pocket in its top, which leaves the top an exact face.
fn pocketed() -> Shell {
    let mut shell = boxed();
    shell.press_key(Key::C);
    click(&mut shell, v(30.0, 30.0, 20.0));
    point_at(&mut shell, v(40.0, 30.0, 20.0));
    typed(&mut shell, "10");
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    idle(&mut shell);
    shell
}

fn text(shell: &Shell, key: &str, arguments: &[(&str, &str)]) -> String {
    let arguments = arguments
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect::<BTreeMap<_, _>>();
    shell.catalog().format(key, &arguments)
}

#[test]
fn a_pushed_exact_face_names_only_the_distance_it_goes() {
    let mut shell = pocketed();
    shell.press_key(Key::P);
    let beside = v(80.0, 30.0, 20.0);
    click(&mut shell, beside);
    // At the start no reason is claimed that is not true.
    assert_ne!(
        shell.app().action_digest(),
        text(
            &shell,
            "digest-push-pull-not-possible",
            &[("distance", "0 mm")]
        )
    );
    point_at(&mut shell, v(80.0, 30.0, 30.0));
    let live = shell.app().action_digest().to_owned();
    let before = text(
        &shell,
        "digest-push-pull-face-live",
        &[("distance", "\u{1}")],
    );
    let (start, end) = before.split_once('\u{1}').unwrap();
    assert!(live.starts_with(start) && live.ends_with(end), "{live}");
    typed(&mut shell, "10");
    let [(_, bounds)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert!((bounds[1][2] - 30.0).abs() < 1e-6, "{bounds:?}");
}

#[test]
fn an_outline_pushed_down_names_its_height_without_a_sign() {
    let mut shell = boxed();
    shell.press_key(Key::R);
    click(&mut shell, v(10.0, -40.0, 0.0));
    click(&mut shell, v(60.0, -20.0, 0.0));
    shell.press_key(Key::P);
    click(&mut shell, v(35.0, -30.0, 0.0));
    point_at(&mut shell, v(35.0, -30.0, -20.0));
    let digest = shell.app().action_digest();
    assert!(
        digest.contains("-") && digest.contains("height"),
        "{digest}"
    );
    assert!(!digest.contains("height -"), "{digest}");
}

#[test]
fn two_faces_and_a_push_through_the_part_give_different_reasons_and_change_nothing() {
    let mut said = Vec::new();
    for (faces, value) in [(1, "0"), (2, "5"), (1, "-150")] {
        let mut shell = boxed();
        shell.press_key(Key::Space);
        click(&mut shell, v(50.0, 30.0, 20.0));
        if faces == 2 {
            let front = v(50.0, 0.0, 10.0);
            point_at(&mut shell, front);
            let front = at(&shell, front);
            shell.click_at_with(front, shift());
            // Over the part the tool takes the face pointed at.
            point_at(&mut shell, v(-30.0, -30.0, 0.0));
        }
        shell.press_key(Key::P);
        let state = |shell: &Shell| {
            let app = shell.app();
            (solids(shell).unwrap(), app.undo_step_count())
        };
        let before = state(&shell);
        typed(&mut shell, value);
        assert_eq!(state(&shell), before);
        if faces == 2 {
            assert_eq!(
                shell.app().action_digest(),
                text(&shell, "error-push-pull-several-faces", &[])
            );
        }
        said.push(shell.app().action_digest().to_owned());
    }
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 3, "{said:?}");
}
