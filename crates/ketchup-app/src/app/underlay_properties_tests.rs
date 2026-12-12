//! The Properties card of objects picked in a drawing, in a headless window (Peťo
//! 2026-12-08, bod 8): it shows how many are picked, their layer and length; its lists
//! move them to another layer and give them a color, linetype and lineweight, one Undo
//! step each; where they differ it says so; the right-click menu's Properties opens the
//! folded dock to it.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::colors::ObjectColor;
use ketchup_model::underlay::weights::BY_LAYER;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// Opens the card's list `list` and chooses `option` of it.
fn choose(harness: &mut Harness<'_, KetchupApp>, list: &str, option: &str) {
    let list = harness.state().catalog.text(list);
    harness.get_by_role_and_label(Role::ComboBox, &list).click();
    settle(harness);
    harness.get_by_role_and_label(Role::Button, option).click();
    settle(harness);
}

/// The id of the top-level object of handle `handle` of the only drawing.
fn id_of(app: &KetchupApp, handle: u64) -> u32 {
    let snapshot = app.document.current();
    let lines = app
        .cached_underlay_lines(snapshot.underlays().next().unwrap())
        .unwrap();
    let at = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(at).unwrap()
}

/// Two lines at x 300 to 400, y 0 and 100, on layer walls.
const TWO_LINES: &str = "0\nLINE\n5\n40\n8\nwalls\n10\n300\n20\n0\n11\n400\n21\n0\n\
    0\nLINE\n5\n41\n8\nwalls\n10\n300\n20\n100\n11\n400\n21\n100\n";

#[test]
fn the_properties_card_shows_and_changes_what_is_picked_in_a_drawing_one_undo_step_each() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let low = Vec3::new(350.0, 0.0, 0.0);
    let title = harness
        .state()
        .catalog
        .text("properties-title")
        .to_uppercase();
    assert!(harness.query_by_label(&title).is_none());

    click(&mut harness, low);
    settle(&mut harness);
    let picked: Vec<u32> = (harness.state().selection.underlay_objects().iter())
        .copied()
        .collect();
    assert_eq!(picked.len(), 1, "{}", harness.state().digest);
    let line = picked[0];
    harness.get_by_label(&title);
    let properties = harness.state().picked_underlay_properties().unwrap();
    assert_eq!(properties.count, 1);
    assert_eq!(
        properties.layer,
        super::underlay_properties::Shared::One("walls".into())
    );
    assert!((properties.length_mm - 100.0).abs() < 1e-6);
    let length = format!("{} mm", harness.state().user_decimal("100.00".into()));
    harness.get_by_label(&length);
    let undo = harness.state().undo_step_count();

    // Each list changes the line, one Undo step each, and it stays picked.
    let green = harness.state().catalog.text("color-index-3");
    let dashed = harness.state().catalog.text("linetype-dashed");
    let half = harness.state().lineweight_label(50);
    let lists = [
        ("properties-layer", "axes".to_owned()),
        ("properties-color", green.clone()),
        ("properties-linetype", dashed),
        ("properties-lineweight", half),
    ];
    for (step, (list, option)) in (1..).zip(lists) {
        choose(&mut harness, list, &option);
        let state = harness.state();
        assert_eq!(
            state.undo_step_count(),
            undo + step,
            "{list}: {}",
            state.digest
        );
    }
    let state = harness.state();
    let snapshot = state.document.current();
    let edits = &snapshot.underlays().next().unwrap().edits;
    assert_eq!(
        edits.layered_objects.get(&line).map(String::as_str),
        Some("axes")
    );
    assert_eq!(
        edits.colored_objects.get(&line),
        Some(&ObjectColor::Index(3))
    );
    assert_eq!(
        (edits.linetyped_objects.get(&line)).and_then(|given| given.name.as_deref()),
        Some("DASHED")
    );
    assert_eq!(edits.weighted_objects.get(&line), Some(&50));
    assert!(state.selection.underlay_objects().contains(&line));
    let properties = state.picked_underlay_properties().unwrap();
    assert_eq!(
        properties.layer,
        super::underlay_properties::Shared::One("axes".into())
    );
    assert_eq!(
        properties.color,
        super::underlay_properties::Shared::One(Some(ObjectColor::Index(3)))
    );
    let color_list = state.catalog.text("properties-color");
    let shown = harness
        .get_by_role_and_label(Role::ComboBox, &color_list)
        .value();
    assert_eq!(shown.as_deref(), Some(green.as_str()));

    // With the other line picked too, the card says where they differ.
    let other = id_of(harness.state(), 0x41);
    assert_ne!(other, line);
    harness
        .state_mut()
        .selection
        .pick_underlay_objects(&[other], true);
    settle(&mut harness);
    let properties = harness.state().picked_underlay_properties().unwrap();
    assert_eq!(properties.count, 2);
    assert_eq!(properties.layer, super::underlay_properties::Shared::Varies);
    assert!((properties.length_mm - 200.0).abs() < 1e-6);
    let varies = harness.state().catalog.text("properties-varies");
    let varied = (harness.get_all_by_role(Role::ComboBox))
        .filter(|list| list.value().as_deref() == Some(varies.as_str()))
        .count();
    assert_eq!(varied, 4, "layer, color, linetype and lineweight differ");

    // Undone, the line is back on walls.
    for _ in 0..4 {
        harness.state_mut().undo();
    }
    settle(&mut harness);
    let snapshot = harness.state().document.current();
    assert!(
        snapshot
            .underlays()
            .next()
            .unwrap()
            .edits
            .layered_objects
            .is_empty()
    );
}

/// A red dashed line of 0.50 mm on walls, a line ByLayer on slabs, blue and 0.35 mm, and
/// one across, with the linetype and layer the drawing's tables define (capability review
/// run 1450).
const STYLED_LINES: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n",
    "0\nTABLE\n2\nLTYPE\n0\nLTYPE\n2\nDASHED\n73\n2\n49\n12.7\n49\n-6.35\n0\nENDTAB\n",
    "0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nslabs\n62\n5\n370\n35\n0\nENDTAB\n",
    "0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\n40\n8\nwalls\n62\n1\n6\nDASHED\n370\n50\n",
    "10\n300\n20\n0\n11\n400\n21\n0\n",
    "0\nLINE\n5\n41\n8\nslabs\n10\n300\n20\n100\n11\n400\n21\n100\n",
    // Across the points the shell brings into view.
    "0\nLINE\n5\n42\n8\nframe\n10\n0\n20\n-180\n11\n300\n21\n300\n",
    "0\nENDSEC\n0\nEOF\n",
);

/// Before any change, the card tells the color, linetype and lineweight a line of the
/// drawing is drawn with: its own, or ByLayer where it takes them from its layer, as
/// AutoCAD tells them (capability review run 1452).
#[test]
fn the_properties_card_tells_how_a_line_not_changed_is_drawn() {
    let app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false);
    let mut harness = shell_of(super::underlay_snapping_tests::imported_dxf_into(
        app,
        STYLED_LINES,
    ));
    let shown = |harness: &Harness<'_, KetchupApp>, list: &str| {
        let list = harness.state().catalog.text(list);
        harness
            .get_by_role_and_label(Role::ComboBox, &list)
            .value()
            .unwrap_or_default()
    };
    let cases = [
        (0x40, 0.0, ObjectColor::Index(1), "linetype-dashed", 50),
        (
            0x41,
            100.0,
            ObjectColor::ByLayer,
            "linetype-by-layer",
            BY_LAYER,
        ),
    ];
    for (handle, y, color, linetype, weight) in cases {
        harness.state_mut().selection.clear();
        click(&mut harness, Vec3::new(350.0, y, 0.0));
        settle(&mut harness);
        let picked: Vec<u32> = (harness.state().selection.underlay_objects().iter())
            .copied()
            .collect();
        assert_eq!(picked, [id_of(harness.state(), handle)], "{handle:x}");
        let properties = harness.state().picked_underlay_properties().unwrap();
        assert_eq!(properties.count, 1, "{handle:x}");
        assert_eq!(
            properties.color,
            super::underlay_properties::Shared::One(Some(color)),
            "{handle:x}"
        );
        assert_eq!(
            properties.weight,
            super::underlay_properties::Shared::One(Some(weight))
        );
        let state = harness.state();
        let expected = [
            ("properties-color", state.color_label(color)),
            ("properties-linetype", state.catalog.text(linetype)),
            ("properties-lineweight", state.lineweight_label(weight)),
        ];
        for (list, value) in expected {
            assert_eq!(shown(&harness, list), value, "{handle:x} {list}");
        }
    }
    let snapshot = harness.state().document.current();
    assert!(snapshot.underlays().next().unwrap().edits.is_empty());
}

/// Types `text` into the card's field `label` in place of what it shows, then Enter.
fn retype(harness: &mut Harness<'_, KetchupApp>, label: &str, text: &str) {
    let field = harness.get_by_role_and_label(Role::TextInput, label);
    field.focus();
    settle(harness);
    let shown = (harness
        .get_by_role_and_label(Role::TextInput, label)
        .value())
    .unwrap_or_default();
    for _ in shown.chars() {
        super::underlay_transform_tests::press(harness, egui::Key::Backspace);
    }
    harness
        .get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    settle(harness);
    super::underlay_transform_tests::press(harness, egui::Key::Enter);
    settle(harness);
}

/// A line's dash pattern is fitted to the drawing's scale on the Properties card, as a
/// hatch's, one Undo step; a number not above zero changes nothing and a continuous line
/// has no scale to give (Peťo #16414 bod 7b).
#[test]
fn the_properties_card_gives_a_dashed_line_its_linetype_scale() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    let line = id_of(harness.state(), 0x40);
    assert_eq!(
        (harness.state().selection.underlay_objects().iter())
            .copied()
            .collect::<Vec<_>>(),
        [line]
    );
    let dashed = harness.state().catalog.text("linetype-dashed");
    choose(&mut harness, "properties-linetype", &dashed);
    let scale = harness.state().catalog.text("dialog-linetype-scale");
    let shown = |harness: &Harness<'_, KetchupApp>| {
        (harness
            .get_by_role_and_label(Role::TextInput, &scale)
            .value())
        .unwrap_or_default()
    };
    assert_eq!(shown(&harness), "1");
    let given = |harness: &Harness<'_, KetchupApp>| {
        let snapshot = harness.state().document.current();
        let edits = &snapshot.underlays().next().unwrap().edits;
        edits.linetyped_objects.get(&line).cloned().unwrap()
    };
    let undo = harness.state().undo_step_count();

    retype(&mut harness, &scale, "2,5");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let linetype = given(&harness);
    assert_eq!(
        linetype.name.as_deref(),
        Some("DASHED"),
        "the linetype stays"
    );
    assert!((linetype.scale - 2.5).abs() < 1e-12, "{linetype:?}");
    assert_eq!(
        harness
            .state()
            .picked_underlay_properties()
            .unwrap()
            .linetype_scale,
        super::underlay_properties::Shared::One(2.5)
    );
    assert_eq!(shown(&harness), harness.state().user_decimal("2.5".into()));

    // Zero is no scale: the digest says so and nothing changes.
    retype(&mut harness, &scale, "0");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_eq!(
        app.digest,
        app.catalog.text("digest-underlay-linetype-scale-number")
    );
    assert!((given(&harness).scale - 2.5).abs() < 1e-12);

    // A continuous line has no pattern to fit.
    let continuous = harness.state().catalog.text("linetype-continuous");
    choose(&mut harness, "properties-linetype", &continuous);
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, &scale)
            .is_none()
    );
}

/// The right-click menu's Properties opens the folded dock, whose top shows them.
#[test]
fn the_right_click_menu_opens_the_folded_dock_to_the_properties() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let low = Vec3::new(350.0, 0.0, 0.0);
    click(&mut harness, low);
    settle(&mut harness);
    harness.state_mut().window.panes.dock_collapsed = true;
    settle(&mut harness);
    let title = harness
        .state()
        .catalog
        .text("properties-title")
        .to_uppercase();
    assert!(harness.query_by_label(&title).is_none());

    super::underlay_weights_tests::right_click(&mut harness, low);
    settle(&mut harness);
    let properties = harness.state().catalog.text("context-properties");
    harness
        .get_by_role_and_label(Role::Button, &properties)
        .click();
    settle(&mut harness);
    assert!(!harness.state().window.panes.dock_collapsed);
    harness.get_by_label(&title);
}
