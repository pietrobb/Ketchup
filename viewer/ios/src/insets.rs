//! The safe area UIKit reports, turned into the Viewer's order and pixels.

/// `safeAreaInsets` of the app's view, which UIKit gives in points as
/// [top, left, bottom, right], as physical pixels [left, top, right, bottom].
pub(crate) fn insets_px(uikit: [f64; 4], native_pixels_per_point: f32) -> [f32; 4] {
    use num_traits::ToPrimitive;
    let [top, left, bottom, right] =
        uikit.map(|points| points.to_f32().unwrap_or(0.0) * native_pixels_per_point);
    [left, top, right, bottom]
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
}
