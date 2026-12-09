//! Linetype of lines picked in a drawing, in a headless window (Peťo 2026-12-08, bod 7b):
//! the right-click menu's Linetype gives the line picked a dashed pattern, one Undo step,
//! and it is drawn dashed; the Linetype window sets the scale, reads a `.LIN` file and
//! makes an own pattern.
use super::underlay_linetypes::{PendingLinetype, own_linetype};
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn right_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    let screen = point(harness, world);
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(screen));
    harness.step();
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: screen,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
}

/// The dash pattern, in millimetres, each polyline of object `id` of the only drawing is
/// drawn with.
fn drawn_patterns(app: &KetchupApp, id: u32) -> Vec<Vec<f64>> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut patterns = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let mut start = 0;
        for (end, style) in layer.polyline_ends().iter().zip(layer.polyline_styles()) {
            if start >= usize::try_from(part.points.start).unwrap()
                && *end <= usize::try_from(part.points.end).unwrap()
            {
                patterns.push(lines.style(*style).pattern_mm.clone());
            }
            start = *end;
        }
    }
    patterns
}

/// Two lines at x 300 to 400, y 0 and 100.
const TWO_LINES: &str = "0\nLINE\n5\n40\n8\nwalls\n10\n300\n20\n0\n11\n400\n21\n0\n\
    0\nLINE\n5\n41\n8\nwalls\n10\n300\n20\n100\n11\n400\n21\n100\n";

/// Picks the line at y 0 of [`TWO_LINES`]; returns its id.
fn pick_low_line(harness: &mut Harness<'_, KetchupApp>) -> u32 {
    click(harness, Vec3::new(350.0, 0.0, 0.0));
    settle(harness);
    let picked: Vec<u32> = (harness.state().selection.underlay_objects().iter())
        .copied()
        .collect();
    assert_eq!(picked.len(), 1, "{}", harness.state().digest);
    picked[0]
}

fn linetype_of(app: &KetchupApp, id: u32) -> Option<(Option<String>, f64)> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.linetyped_objects.get(&id)).map(|given| (given.name.clone(), given.scale))
}

#[test]
fn the_right_click_menu_gives_a_picked_line_a_dashed_linetype_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let undo = harness.state().undo_step_count();
    let line = pick_low_line(&mut harness);
    let before = drawn_patterns(harness.state(), line);
    assert!(before.iter().all(Vec::is_empty), "{before:?}");

    right_click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    // A submenu's button reads its name with an arrow after it.
    harness.get_by_label("Linetype \u{23F5}").click();
    settle(&mut harness);
    harness.get_by_label("Dashed").click();
    settle(&mut harness);

    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    assert_eq!(
        linetype_of(state, line),
        Some((Some("DASHED".to_owned()), 1.0))
    );
    // acadiso.lin's DASHED, in millimetres.
    assert_eq!(drawn_patterns(state, line), vec![vec![12.7, -6.35]]);
    assert!(state.digest.contains("DASHED"), "{}", state.digest);
    assert!(state.selection.underlay_objects().contains(&line));

    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(drawn_patterns(harness.state(), line), before);
}

#[test]
fn the_linetype_window_scales_the_pattern_and_gives_an_own_one() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let line = pick_low_line(&mut harness);
    right_click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    harness.get_by_label("Linetype \u{23F5}").click();
    settle(&mut harness);
    harness.get_by_label("Dashed").click();
    settle(&mut harness);

    harness.state_mut().modal.open(PendingLinetype {
        scale: "2".to_owned(),
        ..PendingLinetype::default()
    });
    settle(&mut harness);
    harness
        .get_by_label("Give the picked lines this scale")
        .click();
    settle(&mut harness);
    assert_eq!(
        linetype_of(harness.state(), line),
        Some((Some("DASHED".to_owned()), 2.0)),
        "{}",
        harness.state().digest
    );
    assert_eq!(
        drawn_patterns(harness.state(), line),
        vec![vec![25.4, -12.7]]
    );

    if let Some(pending) = harness.state_mut().modal.get_mut::<PendingLinetype>() {
        pending.name = "plot".to_owned();
        pending.pattern = "10; -5; 0; -5".to_owned();
    }
    settle(&mut harness);
    harness
        .get_by_label("Give the picked lines this linetype")
        .click();
    settle(&mut harness);
    // The own linetype keeps the scale the line had.
    assert_eq!(
        linetype_of(harness.state(), line),
        Some((Some("PLOT".to_owned()), 2.0)),
        "{}",
        harness.state().digest
    );
    assert_eq!(
        drawn_patterns(harness.state(), line),
        vec![vec![20.0, -10.0, 0.0, -10.0]]
    );
}

#[test]
fn a_lin_file_is_read_into_the_window_and_its_complex_linetypes_are_named() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let line = pick_low_line(&mut harness);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("own.lin");
    std::fs::write(
        &path,
        ";; Own linetypes\n*BORDER,Border __ __ . __ __ .\nA,12.7,-6.35,12.7,-6.35,0,-6.35\n\
         *GAS_LINE,Gas line ----GAS----\nA,12.7,-5.08,[\"GAS\",STANDARD,S=2.54,R=0.0,X=-2.54,Y=-1.27],-6.35\n",
    )
    .unwrap();

    assert!(harness.state_mut().load_linetype_file(&path));
    settle(&mut harness);
    let digest = harness.state().digest.clone();
    assert!(digest.contains("GAS_LINE"), "{digest}");
    harness.get_by_label("BORDER").click();
    settle(&mut harness);
    assert_eq!(
        linetype_of(harness.state(), line),
        Some((Some("BORDER".to_owned()), 1.0)),
        "{}",
        harness.state().digest
    );
    assert_eq!(
        drawn_patterns(harness.state(), line),
        vec![vec![12.7, -6.35, 12.7, -6.35, 0.0, -6.35]]
    );
}

/// Bod 8 a 11: a linetype made in one document is in the user's library, offered in the
/// Linetype menu of another and defined in its drawing when given, so its file carries it.
#[test]
fn an_own_linetype_is_kept_in_the_library_and_offered_in_another_document() {
    let folder = tempfile::tempdir().unwrap();
    let library =
        crate::recent_files::user_settings::SettingsFile::at(folder.path().join("styles.txt"));
    let mut first = shell_of(imported_alone_with(TWO_LINES));
    first.state_mut().keep_style_library_in(library.clone());
    pick_low_line(&mut first);
    first.state_mut().modal.open(PendingLinetype {
        scale: "1".to_owned(),
        name: "plot".to_owned(),
        pattern: "10; -5; 0; -5".to_owned(),
        ..PendingLinetype::default()
    });
    settle(&mut first);
    first
        .get_by_label("Give the picked lines this linetype")
        .click();
    settle(&mut first);
    first.state_mut().poll_style_library_saving(true);
    assert_eq!(
        library.values("linetype"),
        ["PLOT;A,10,-5,0,-5;10; -5; 0; -5"],
        "{}",
        first.state().digest
    );
    assert!(first.query_by_label("Remove PLOT").is_some());

    let mut second = shell_of(imported_alone_with(TWO_LINES));
    second.state_mut().keep_style_library_in(library.clone());
    let line = pick_low_line(&mut second);
    right_click(&mut second, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut second);
    second.get_by_label("Linetype \u{23F5}").click();
    settle(&mut second);
    second.get_by_label("PLOT").click();
    settle(&mut second);
    let state = second.state();
    assert_eq!(
        linetype_of(state, line),
        Some((Some("PLOT".to_owned()), 1.0)),
        "{}",
        state.digest
    );
    assert_eq!(
        drawn_patterns(state, line),
        vec![vec![10.0, -5.0, 0.0, -5.0]]
    );
    let snapshot = state.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    assert_eq!(
        underlay
            .edits
            .linetypes
            .get("PLOT")
            .map(|defined| &defined.pattern),
        Some(&vec![10.0, -5.0, 0.0, -5.0]),
        "the drawing defines it, so its file carries it to another computer"
    );

    // Removed from the library, the document keeps it.
    second.state_mut().modal.open(PendingLinetype::default());
    settle(&mut second);
    second.get_by_label("Remove PLOT").click();
    settle(&mut second);
    second.state_mut().poll_style_library_saving(true);
    assert!(library.values("linetype").is_empty());
    assert!(second.state().window.styles.linetypes.is_empty());
    assert_eq!(
        linetype_of(second.state(), line),
        Some((Some("PLOT".to_owned()), 1.0))
    );
}

#[test]
fn an_own_pattern_is_read_with_a_decimal_comma_or_point() {
    let (name, linetype) = own_linetype(" plot ", "12,7; -6,35; 0; -6,35").unwrap();
    assert_eq!(name, "PLOT");
    assert_eq!(linetype.pattern, vec![12.7, -6.35, 0.0, -6.35]);
    let (_, linetype) = own_linetype("PLOT", "12.7, -6.35").unwrap();
    assert_eq!(linetype.pattern, vec![12.7, -6.35]);
    assert!(own_linetype("PLOT", "12,7; x").is_none());
    assert!(own_linetype("", "12,7; -6,35").is_none());
    assert!(own_linetype("BYLAYER", "12,7; -6,35").is_none());
}
