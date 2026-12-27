//! The fonts of the window's texts.
use eframe::egui;

/// Lets the proportional font draw what only the bundled monospace font has, such as the
/// arrows ← ↑ → ↓ and ▸ of the hints (review R1223og-DR-11). It comes last, so no other
/// character changes.
pub(crate) fn install_ui_fonts(context: &egui::Context) {
    let installed = egui::Id::new("ketchup-ui-fonts");
    if context
        .data(|data| data.get_temp::<bool>(installed))
        .is_some()
    {
        return;
    }
    context.data_mut(|data| data.insert_temp(installed, true));
    let mut fonts = egui::FontDefinitions::default();
    let monospace = fonts.families.get(&egui::FontFamily::Monospace).cloned();
    if let Some(proportional) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        for font in monospace.into_iter().flatten() {
            if !proportional.contains(&font) {
                proportional.push(font);
            }
        }
    }
    context.set_fonts(fonts);
}
