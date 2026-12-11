//! The Dimension card of a dimension picked alone in a drawing, in a headless window (Peťo
//! #16414 bod 9): a text written instead of the value, the font of its text and where the
//! text sits go to the dimension with Apply, one Undo step.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::dimension::DimensionTextPlace;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::retext::TextFont;

/// Apart from the next press, so the two are not taken for a double click.
fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    settle(harness);
}

/// Picks `label` in the list `list` of the card.
fn choose(harness: &mut Harness<'_, KetchupApp>, list: &str, label: &str) {
    let [list, label] = [list, label].map(|key| harness.state().catalog.text(key));
    harness.get_by_role_and_label(Role::ComboBox, &list).click();
    settle(harness);
    harness.get_by_role_and_label(Role::Button, &label).click();
    settle(harness);
}

#[test]
fn a_picked_dimension_takes_its_text_font_and_place_from_the_dimension_card() {
    let mut harness = shell_of(imported_alone_with(""));
    // The wall's 200, drawn with the Dimension tool, its line at y = -60.
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    click_apart(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(140.0, -60.0, 0.0));
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    let title = (harness.state().catalog.text("dimension-card-title")).to_uppercase();
    assert!(harness.query_by_label(&title).is_none(), "nothing picked");

    // Its line picked alone: the card shows it.
    assert!(harness.state().picked_underlay_dimension().is_none());
    click_apart(&mut harness, Vec3::new(80.0, -60.0, 0.0));
    let (_, _, now) = (harness.state().picked_underlay_dimension())
        .unwrap_or_else(|| panic!("the dimension picked, {}", harness.state().digest));
    assert!(now.text_override.is_empty());
    harness.get_by_label(&title);
    let undo = harness.state().undo_step_count();

    // A text instead of 200, ISO 3098 and below its line: one Undo step.
    harness
        .state_mut()
        .dock
        .dimension_draft
        .as_mut()
        .unwrap()
        .edit
        .text_override = " 2 × 100 ".into();
    choose(&mut harness, "text-card-font", "text-font-technical");
    choose(
        &mut harness,
        "dimension-card-place",
        "dialog-dimension-style-below",
    );
    let apply = harness.state().catalog.text("dimension-card-apply");
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        app.digest,
        app.catalog.text("digest-underlay-dimension-changed")
    );
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let dimension = (underlay.edits.added.iter())
        .find_map(|added| match added {
            AddedObject::Dimension { dimension, .. } => Some(dimension.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(dimension.text_override, "2 × 100");
    assert_eq!(dimension.text(), "2 × 100");
    assert_eq!(dimension.style.font, TextFont::Technical);
    assert_eq!(dimension.style.text_place, DimensionTextPlace::Below);
    assert_eq!(dimension.drawing().text.face.font, TextFont::Technical);
    // It stays picked, the card showing it as it is now.
    let (_, _, shown) = harness.state().picked_underlay_dimension().unwrap();
    assert_eq!(shown, dimension);

    harness.state_mut().undo();
    settle(&mut harness);
    let (_, _, back) = harness.state().picked_underlay_dimension().unwrap();
    assert!(back.text_override.is_empty());
    assert_eq!(back.style.font, TextFont::AsRead);
}
