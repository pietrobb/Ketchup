//! The orthophotos of a printed set cut to what each view shows: an orthophoto of
//! 8 192 × 8 192 px beneath a model of 20 × 20 m went whole into every PDF, though
//! the plan's clip showed a hundredth of it (review 2026-11-27 R1127-IMG-1).

use crate::renderer::underlay::raster::{cropped_sheet_image, sheet_jpeg};
use ketchup_manufacturing::project_drawings::DrawingSet;
use ketchup_model::sheet_pdf::{Mark, SheetImage};
use std::sync::Arc;

/// Pixels kept beyond the clip on each side, so the edge of the clip is never
/// the edge of the image.
const MARGIN_PX: f64 = 1.0;

/// What of an image a clip shows.
#[derive(Debug, PartialEq)]
enum Shown {
    All,
    Nothing,
    /// The pixels as first column, first row, end column and end row, and the corners
    /// of that part.
    Part([u32; 4], [[f64; 2]; 3]),
}

/// Cuts each clipped image of the set's painted pages to the pixels its clip shows,
/// its corners moved with them; views showing the same part share one cut. An image
/// its clip shows nothing of leaves the page: a view beside a turned orthophoto put
/// all of it under an empty clip (R1202ac §4).
pub(super) fn crop_to_clips(set: &mut DrawingSet) {
    let mut cut: Vec<(Arc<SheetImage>, [u32; 4], Arc<SheetImage>)> = Vec::new();
    for sheet in &mut set.sheets {
        sheet.page.marks.retain(|mark| match mark {
            Mark::Image {
                image,
                corners,
                clip: Some(clip),
            } => shown_pixels(image, corners, clip) != Shown::Nothing,
            _ => true,
        });
        for mark in &mut sheet.page.marks {
            let Mark::Image {
                image,
                corners,
                clip: Some(clip),
            } = mark
            else {
                continue;
            };
            let Shown::Part(window, shown_corners) = shown_pixels(image, corners, clip) else {
                continue;
            };
            let part = match cut
                .iter()
                .find(|(whole, at, _)| Arc::ptr_eq(whole, image) && *at == window)
            {
                Some((_, _, part)) => Arc::clone(part),
                None => {
                    let [column, row, end_column, end_row] = window;
                    let Some(part) = cropped_sheet_image(
                        image,
                        [column, row],
                        [end_column - column, end_row - row],
                    ) else {
                        continue;
                    };
                    let part = Arc::new(part);
                    cut.push((Arc::clone(image), window, Arc::clone(&part)));
                    part
                }
            };
            *image = part;
            *corners = shown_corners;
        }
    }
}

/// Gives each image of the set's pages the JPEG a PDF embeds, encoded once for the
/// image views share: after [`crop_to_clips`], of only the pixels they show.
pub(super) fn encode_jpegs(set: &mut DrawingSet) {
    let mut encoded: Vec<(Arc<SheetImage>, Arc<SheetImage>)> = Vec::new();
    for sheet in &mut set.sheets {
        for mark in &mut sheet.page.marks {
            let Mark::Image { image, .. } = mark else {
                continue;
            };
            if image.jpeg.is_some() {
                continue;
            }
            let with_jpeg = match encoded.iter().find(|(plain, _)| Arc::ptr_eq(plain, image)) {
                Some((_, with_jpeg)) => Arc::clone(with_jpeg),
                None => {
                    let with_jpeg = Arc::new(SheetImage {
                        jpeg: sheet_jpeg(image),
                        ..SheetImage::clone(image)
                    });
                    encoded.push((Arc::clone(image), Arc::clone(&with_jpeg)));
                    with_jpeg
                }
            };
            *image = with_jpeg;
        }
    }
}

/// The pixels of `image` lying at upper-left, upper-right and lower-left `corners`
/// that `clip` shows; [`Shown::All`] too when that cannot be told.
fn shown_pixels(
    image: &SheetImage,
    corners: &[[f64; 2]; 3],
    [least, greatest]: &[[f64; 2]; 2],
) -> Shown {
    let [upper_left, upper_right, lower_left] = *corners;
    let across = [0, 1].map(|axis| upper_right[axis] - upper_left[axis]);
    let down = [0, 1].map(|axis| lower_left[axis] - upper_left[axis]);
    let det = across[0] * down[1] - across[1] * down[0];
    if !det.is_finite() || det.abs() < f64::EPSILON {
        return Shown::All;
    }
    let size = [image.width_px, image.height_px].map(f64::from);
    // A page point in pixels across and down the image.
    let pixel = |point: [f64; 2]| {
        let from = [0, 1].map(|axis| point[axis] - upper_left[axis]);
        [
            (from[0] * down[1] - from[1] * down[0]) / det * size[0],
            (across[0] * from[1] - across[1] * from[0]) / det * size[1],
        ]
    };
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for point in [
        *least,
        [greatest[0], least[1]],
        [least[0], greatest[1]],
        *greatest,
    ] {
        let at = pixel(point);
        for axis in 0..2 {
            low[axis] = low[axis].min(at[axis]);
            high[axis] = high[axis].max(at[axis]);
        }
    }
    let first = [0, 1].map(|axis| (low[axis] - MARGIN_PX).floor().clamp(0.0, size[axis]));
    let end = [0, 1].map(|axis| (high[axis] + MARGIN_PX).ceil().clamp(0.0, size[axis]));
    if (0..2).any(|axis| !(end[axis] - first[axis]).is_finite()) {
        return Shown::All;
    }
    if (0..2).any(|axis| end[axis] <= first[axis]) {
        return Shown::Nothing;
    }
    if first == [0.0; 2] && end == size {
        return Shown::All;
    }
    let point = |[column, row]: [f64; 2]| {
        let [u, v] = [column / size[0], row / size[1]];
        [0, 1].map(|axis| upper_left[axis] + u * across[axis] + v * down[axis])
    };
    // Whole pixels from 0 to the image's size, so written without a decimal they read back.
    let whole = |value: f64| format!("{:.0}", value + 0.0).parse::<u32>().ok();
    let window = [first[0], first[1], end[0], end[1]].map(whole);
    let [Some(column), Some(row), Some(end_column), Some(end_row)] = window else {
        return Shown::All;
    };
    Shown::Part(
        [column, row, end_column, end_row],
        [
            point(first),
            point([end[0], first[1]]),
            point([first[0], end[1]]),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 × 4 px image, each pixel's red its column and green its row.
    fn image() -> SheetImage {
        let rgb = (0..4_u8)
            .flat_map(|row| (0..10_u8).flat_map(move |column| [column, row, 0]))
            .collect();
        SheetImage {
            width_px: 10,
            height_px: 4,
            rgb,
            jpeg: None,
        }
    }

    /// The image laid 1 mm a pixel from (100, 50), rotated a quarter turn: across
    /// runs down the page and down runs left, so the crop has to invert the corners.
    #[test]
    fn a_clip_keeps_the_pixels_it_shows_and_their_place() {
        let corners = [[100.0, 50.0], [100.0, 60.0], [96.0, 50.0]];
        // Within columns 3..5 (page y 53..55) and row 1 (page x 98..99).
        let clip = [[98.2, 53.2], [98.8, 54.8]];
        let Shown::Part(window, shown) = shown_pixels(&image(), &corners, &clip) else {
            panic!("a part");
        };
        assert_eq!(window, [2, 0, 6, 3], "a pixel of margin, inside the image");
        let wanted = [[100.0, 52.0], [100.0, 56.0], [97.0, 52.0]];
        for (at, wanted) in shown.iter().zip(wanted) {
            assert!(
                (0..2).all(|axis| (at[axis] - wanted[axis]).abs() < 1e-9),
                "{shown:?}"
            );
        }
        let part = cropped_sheet_image(&image(), [2, 0], [4, 3]).unwrap();
        assert_eq!([part.width_px, part.height_px], [4, 3]);
        assert_eq!(&part.rgb[..3], &[2, 0, 0]);
        assert_eq!(&part.rgb[part.rgb.len() - 3..], &[5, 2, 0]);
        assert!(part.jpeg.is_none(), "encoded only for a PDF");
        let jpeg = sheet_jpeg(&part).expect("a JPEG of the part");
        let decoded = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)
            .unwrap()
            .into_rgb8();
        assert_eq!(decoded.dimensions(), (4, 3));
    }

    /// R1202ac §4: a clip beside a turned orthophoto showed none of it, yet the whole
    /// image went under it, as for a clip showing all of it.
    #[test]
    fn a_clip_showing_the_whole_image_keeps_it_and_one_showing_none_drops_it() {
        let corners = [[0.0, 0.0], [10.0, 0.0], [0.0, 4.0]];
        assert_eq!(
            shown_pixels(&image(), &corners, &[[-1.0, -1.0], [11.0, 5.0]]),
            Shown::All
        );
        assert_eq!(
            shown_pixels(&image(), &corners, &[[20.0, 20.0], [30.0, 30.0]]),
            Shown::Nothing
        );
        let turned = [[0.0, 0.0], [7.0, 7.0], [2.0, -2.0]];
        assert_eq!(
            shown_pixels(&image(), &turned, &[[-10.0, 5.0], [-5.0, 10.0]]),
            Shown::Nothing,
            "beside the turned image"
        );
    }
}
