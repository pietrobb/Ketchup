//! Keeps the Viewer out of the parts of a phone screen the system draws over:
//! the status bar, the notch or Dynamic Island and the home indicator.

use eframe::egui;

/// Reserves the system insets, in physical pixels as [left, top, right,
/// bottom], as empty strips, so everything the Viewer shows after this is
/// laid out inside the rest of the screen.
pub fn reserve_safe_area(ctx: &egui::Context, insets_px: [f32; 4]) {
    let pixels_per_point = ctx.pixels_per_point();
    let [left, top, right, bottom] = insets_px.map(|px| px.max(0.0) / pixels_per_point);
    // The window's background, which the Viewer's side areas share.
    let fill = egui::Frame::NONE.fill(ctx.style().visuals.window_fill);
    if top > 0.0 {
        egui::TopBottomPanel::top("safe_area_top")
            .exact_height(top)
            .frame(fill)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
    if bottom > 0.0 {
        egui::TopBottomPanel::bottom("safe_area_bottom")
            .exact_height(bottom)
            .frame(fill)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
    if left > 0.0 {
        egui::SidePanel::left("safe_area_left")
            .exact_width(left)
            .resizable(false)
            .frame(fill)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
    if right > 0.0 {
        egui::SidePanel::right("safe_area_right")
            .exact_width(right)
            .resizable(false)
            .frame(fill)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
}

#[cfg(test)]
mod tests;
