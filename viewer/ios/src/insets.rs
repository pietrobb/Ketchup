//! The safe area UIKit reports, turned into the Viewer's order and pixels.

/// `safeAreaInsets` of the app's view, which UIKit gives in points as
/// [top, left, bottom, right], as physical pixels [left, top, right, bottom].
pub(crate) fn insets_px(uikit: [f64; 4], native_pixels_per_point: f32) -> [f32; 4] {
    use num_traits::ToPrimitive;
    let [top, left, bottom, right] =
        uikit.map(|points| points.to_f32().unwrap_or(0.0) * native_pixels_per_point);
    [left, top, right, bottom]
}

/// The safe area `safe`, UIKit's [top, left, bottom, right] in points, with
/// its bottom raised to the top of the on-screen keyboard, `keyboard_top`
/// points down a view `view_height` high; and how many points the keyboard
/// rises above the safe area. UIKit's keyboard layout guide, which gives the
/// top, sits at the safe area's bottom while the keyboard is down.
pub(crate) fn over_keyboard(
    safe: [f64; 4],
    view_height: f64,
    keyboard_top: f64,
) -> ([f64; 4], f64) {
    let [top, left, bottom, right] = safe;
    let above = view_height - keyboard_top - bottom;
    // Less than a point is rounding, not a keyboard.
    if above < 1.0 {
        return (safe, 0.0);
    }
    ([top, left, bottom + above, right], above)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portrait_iphone_keeps_the_dynamic_island_on_top_and_the_home_bar_below() {
        // iPhone 17: 62 points of status bar and island, 34 of home indicator.
        assert_eq!(
            insets_px([62.0, 0.0, 34.0, 0.0], 3.0),
            [0.0, 186.0, 0.0, 102.0]
        );
    }

    #[test]
    fn a_landscape_iphone_keeps_the_island_side_left_and_the_other_side_right() {
        assert_eq!(
            insets_px([0.0, 62.0, 21.0, 59.0], 3.0),
            [186.0, 0.0, 177.0, 63.0]
        );
    }

    #[test]
    fn the_viewer_keeps_the_safe_area_while_the_keyboard_is_down() {
        // iPhone 17 portrait, 874 points high: the guide sits on the home bar.
        assert_eq!(
            over_keyboard([62.0, 0.0, 34.0, 0.0], 874.0, 840.0),
            ([62.0, 0.0, 34.0, 0.0], 0.0)
        );
        assert_eq!(
            over_keyboard([62.0, 0.0, 34.0, 0.0], 874.0, 840.2),
            ([62.0, 0.0, 34.0, 0.0], 0.0)
        );
    }

    #[test]
    fn the_viewer_rises_over_the_keyboard_while_it_is_up() {
        // The keyboard is 336 points high in portrait, home bar included.
        assert_eq!(
            over_keyboard([62.0, 0.0, 34.0, 0.0], 874.0, 538.0),
            ([62.0, 0.0, 336.0, 0.0], 302.0)
        );
        // Landscape, 402 points high, with a 209 point keyboard.
        assert_eq!(
            over_keyboard([0.0, 62.0, 21.0, 62.0], 402.0, 193.0),
            ([0.0, 62.0, 209.0, 62.0], 188.0)
        );
    }
}
