use crate::*;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

const SOURCE: &str =
    "box(\"stena\", (3000, 160, 2500), material = \"drevo\", tags = [\"konštrukcia\"])\n";

fn harness() -> egui_kittest::Harness<'static, KetchupApp> {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "house.star".into(),
            source: SOURCE.into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run_steps(3);
    harness
}

/// The glyph literal of every `icon_button(...)` call in the app sources.
fn icon_glyphs() -> Vec<(String, String)> {
    let mut pending = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app")];
    let mut glyphs = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.to_string_lossy().ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in text.split("icon_button(").skip(1) {
                let Some(arguments) = call.split(';').next() else {
                    continue;
                };
                if let Some(glyph) = arguments.split('"').nth(1) {
                    let file = path.file_name().unwrap().to_string_lossy().into_owned();
                    glyphs.push((file, glyph.to_owned()));
                }
            }
        }
    }
    glyphs
}

/// Every icon is drawn by the proportional UI font; a glyph it lacks paints
/// as an empty box that tells the user nothing.
#[test]
fn every_icon_button_glyph_exists_in_the_ui_font() {
    let harness = harness();
    let glyphs = icon_glyphs();
    // The scan finds the calls: a layer's actions left its row for a menu (Peťo Brieda
    // 2026-12-08), so fewer than the 20 of before.
    assert!(glyphs.len() >= 12, "{glyphs:?}");
    let font = egui::FontId::proportional(14.0);
    let missing: Vec<_> = glyphs
        .iter()
        .filter(|(_, glyph)| !harness.ctx.fonts(|fonts| fonts.has_glyphs(&font, glyph)))
        .collect();
    assert!(missing.is_empty(), "glyphs without a font: {missing:?}");
    assert!(
        !harness.ctx.fonts(|fonts| fonts.has_glyphs(&font, "丁")),
        "the check must be able to see a missing glyph"
    );
}

/// The arrows and the ▸ of the hints were empty boxes (R1223og-DR-11).
#[test]
fn every_character_of_the_texts_exists_in_the_ui_font() {
    let harness = harness();
    let font = egui::FontId::proportional(14.0);
    let locales = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    let mut read = 0;
    let mut missing = BTreeSet::new();
    for entry in std::fs::read_dir(locales).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "ftl") {
            continue;
        }
        read += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let visible = text.chars().filter(|c| !c.is_whitespace());
        missing.extend(visible.filter(|c| !harness.ctx.fonts(|fonts| fonts.has_glyph(&font, *c))));
    }
    assert_eq!(read, 5);
    assert!(missing.is_empty(), "characters without a font: {missing:?}");
}

/// A button that shows only a symbol ("+", "↻") goes through `icon_button`,
/// which gives it a hover hint; a bare `ui.button` leaves the user guessing.
#[test]
fn no_symbol_only_button_bypasses_icon_button() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bare = Vec::new();
    let mut pending = vec![dir];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in text.split("ui.button(\"").skip(1) {
                let label = call.split('"').next().unwrap_or_default();
                if !label.is_empty() && !label.chars().any(char::is_alphanumeric) {
                    bare.push(format!("{}: {label}", path.display()));
                }
            }
        }
    }
    assert!(
        bare.is_empty(),
        "symbol-only buttons without a hint: {bare:?}"
    );
}

/// Hovering an icon-only button shows what it does, also when the button is
/// disabled.
#[test]
fn layer_icon_buttons_explain_themselves_on_hover() {
    let mut harness = harness();
    crate::tests::shell::open_dock_tab(&mut harness, crate::DockTab::Layers);
    for key in ["tags-hide-all", "tags-select-untagged", "scenes-add"] {
        let name = harness.state().catalog.text(key);
        harness.get_by_role_and_label(Role::Button, &name).hover();
        harness.run_steps(60);
        let shown = harness.query_all_by_label(&name).count();
        assert!(shown >= 2, "{key}: no hover hint (found {shown} nodes)");
    }
}
