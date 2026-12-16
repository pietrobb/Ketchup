use super::*;
use eframe::egui;

/// iPhone 17 portrait: 402 × 874 points at 3 pixels per point.
fn phone_input() -> egui::RawInput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(402.0, 874.0),
        )),
        ..Default::default()
    };
    if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
        viewport.native_pixels_per_point = Some(3.0);
    }
    input
}

/// Where the first top panel shown after the insets are reserved is laid out.
fn menu_rect(insets_px: [f32; 4]) -> egui::Rect {
    let ctx = egui::Context::default();
    let mut menu = egui::Rect::NOTHING;
    let output = ctx.run(phone_input(), |ctx| {
        reserve_safe_area(ctx, insets_px);
        menu = egui::TopBottomPanel::top("menu")
            .show(ctx, |ui| ui.label("Celý model"))
            .response
            .rect;
    });
    drop(output);
    menu
}

#[test]
fn the_menu_starts_below_the_status_bar_and_dynamic_island() {
    // 62 points of status bar and Dynamic Island, 34 of home indicator.
    let menu = menu_rect([0.0, 186.0, 0.0, 102.0]);
    assert!(
        menu.top() >= 62.0,
        "the menu starts at {} points, under the Dynamic Island",
        menu.top()
    );
}

#[test]
fn the_side_insets_of_a_landscape_phone_leave_the_menu_clear() {
    let menu = menu_rect([186.0, 0.0, 186.0, 63.0]);
    assert!(menu.left() >= 62.0, "menu starts at x {}", menu.left());
    assert!(
        menu.right() <= 402.0 - 62.0,
        "menu ends at x {}",
        menu.right()
    );
}

#[test]
fn a_screen_without_insets_keeps_the_whole_window() {
    let menu = menu_rect([0.0; 4]);
    assert_eq!(menu.left_top(), egui::Pos2::ZERO);
}
