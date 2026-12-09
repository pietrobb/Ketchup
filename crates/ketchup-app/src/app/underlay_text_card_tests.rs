//! The Text card of a text picked alone in a drawing, in a headless window (Peťo 2026-12-08,
//! bod 10): a double-click on a text picks it and fills the card; letters, height, font and
//! bold written there go to the text with Apply, one Undo step, and the card shows the text
//! as it is now; a height that is no number changes nothing.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::retext::{TextFace, TextFont};

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// What the card's letters field shows.
fn letters_shown(harness: &Harness<'_, KetchupApp>, letters: &str) -> Option<String> {
    let shown: Vec<String> = (harness.query_all_by_label(letters))
        .filter_map(|node| node.value())
        // The label beside it is named and valued by its own words.
        .filter(|value| value != letters)
        .collect();
    assert!(shown.len() <= 1, "{shown:?}");
    shown.into_iter().next()
}

/// A room label 10 high at (120, 60) and a wall line under it.
const LABEL: &str = concat!(
    "0\nLINE\n8\nwalls\n10\n100\n20\n20\n11\n300\n21\n20\n",
    "0\nTEXT\n8\nlabels\n10\n120\n20\n60\n40\n10\n1\n1.02 WC\n",
);

#[test]
fn a_double_clicked_text_is_changed_on_the_text_card_in_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(LABEL));
    let label = Vec3::new(130.0, 64.0, 0.0);
    let title = harness
        .state()
        .catalog
        .text("text-card-title")
        .to_uppercase();
    let letters = harness.state().catalog.text("text-card-letters");

    // The wall line picked: no Text card.
    click(&mut harness, Vec3::new(200.0, 20.0, 0.0));
    settle(&mut harness);
    assert_eq!(harness.state().selection.underlay_objects().len(), 1);
    assert!(harness.query_by_label(&title).is_none());
    assert!(harness.state().picked_underlay_text().is_none());

    // A double-click on the label picks it alone and fills the card.
    settle(&mut harness);
    click(&mut harness, label);
    click(&mut harness, label);
    settle(&mut harness);
    let (_, text, now) = harness
        .state()
        .picked_underlay_text()
        .unwrap_or_else(|| panic!("the label picked, {}", harness.state().digest));
    assert_eq!(now.text, "1.02 WC");
    assert!((now.height_mm - 10.0).abs() < 1e-9);
    harness.get_by_label(&title);
    assert_eq!(
        letters_shown(&harness, &letters).as_deref(),
        Some("1.02 WC")
    );
    assert_eq!(
        harness.state().digest,
        harness.state().catalog.text("digest-underlay-text-opened")
    );
    // The cursor is in the letters.
    assert!(harness.ctx.memory(|memory| memory.focused()).is_some());
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();

    // A height that is no number changes nothing.
    harness.state_mut().dock.text_draft.as_mut().unwrap().height = "vysoko".into();
    let apply = harness.state().catalog.text("text-card-apply");
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo);
    assert_eq!(harness.state().canonical_digest(), digest);
    assert_eq!(
        harness.state().digest,
        harness.state().catalog.text("digest-underlay-text-number")
    );

    // New letters, height 15 with a decimal comma, ISO 3098 and bold: one Undo step.
    {
        let draft = harness.state_mut().dock.text_draft.as_mut().unwrap();
        draft.edit.text = "1.03 Kúpeľňa".into();
        draft.height = "15,5".into();
    }
    let font_list = harness.state().catalog.text("text-card-font");
    let technical = harness.state().catalog.text("text-font-technical");
    harness
        .get_by_role_and_label(Role::ComboBox, &font_list)
        .click();
    settle(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, &technical)
        .click();
    settle(&mut harness);
    let bold = harness.state().catalog.text("text-card-bold");
    harness.get_by_role_and_label(Role::CheckBox, &bold).click();
    settle(&mut harness);
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);

    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let snapshot = state.document.current();
    let edit = (snapshot.underlays().next().unwrap().edits.retexted_objects)
        .get(&text)
        .cloned()
        .expect("the label changed");
    assert_eq!(edit.text, "1.03 Kúpeľňa");
    assert!((edit.height_mm - 15.5).abs() < 1e-9);
    assert!(edit.rotation_deg.abs() < 1e-9);
    assert_eq!(edit.font, TextFont::Technical);
    assert!(edit.bold && !edit.italic);
    // It stays picked and the card shows it as it is now.
    let (_, still, now) = state.picked_underlay_text().unwrap();
    assert_eq!(still, text);
    assert_eq!(now.text, "1.03 Kúpeľňa");
    assert_eq!(
        letters_shown(&harness, &letters).as_deref(),
        Some("1.03 Kúpeľňa")
    );

    // Undo puts it back, and the card with it.
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(harness.state().canonical_digest(), digest);
    let snapshot = harness.state().document.current();
    assert!(
        snapshot
            .underlays()
            .next()
            .unwrap()
            .edits
            .retexted_objects
            .is_empty()
    );

    // Times New Roman italic, applied: the label is drawn in it, leaning, not as before
    // (capability review 1459).
    let (face, before) = drawn_label(&harness);
    assert_eq!(face, TextFace::default());
    assert!(leans(&before).iter().all(|lean| lean.abs() < 1e-9));
    {
        let draft = harness.state_mut().dock.text_draft.as_mut().unwrap();
        draft.edit.font = TextFont::Serif;
        draft.edit.italic = true;
    }
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    let (face, after) = drawn_label(&harness);
    assert_eq!(
        face,
        TextFace {
            font: TextFont::Serif,
            bold: false,
            italic: true,
        }
    );
    assert_eq!(after.len(), before.len());
    if crate::renderer::underlay::text::has_system_face(face) {
        // The system's Times New Roman italic: its own letters, other widths than egui's.
        let width = |cells: &[[[f64; 2]; 4]]| cells.last().unwrap()[1][0] - cells[0][0][0];
        assert!((width(&after) - width(&before)).abs() > 0.1);
    } else {
        // No such face on the system: egui's font slanted forward.
        assert!(leans(&after).iter().all(|lean| *lean > 0.5), "{after:?}");
    }
}

/// The label as drawn now: its face and the cells of its letters.
fn drawn_label(harness: &Harness<'_, KetchupApp>) -> (TextFace, Vec<[[f64; 2]; 4]>) {
    let state = harness.state();
    let snapshot = state.document.current();
    let lines = state
        .cached_underlay_lines(snapshot.underlays().next().unwrap())
        .unwrap();
    let label = (lines.layers().iter())
        .flat_map(|layer| layer.texts())
        .find(|text| text.text.starts_with("1.0"))
        .cloned()
        .expect("the label drawn");
    (label.face, crate::renderer::underlay::text::cells(&label))
}

/// How far forward each letter cell's top stands of its bottom, in millimetres.
fn leans(cells: &[[[f64; 2]; 4]]) -> Vec<f64> {
    cells.iter().map(|cell| cell[3][0] - cell[0][0]).collect()
}
