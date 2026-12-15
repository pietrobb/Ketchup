//! Folding marks (permit roadmap WP-1.9): short ticks at the sheet's edges where it is
//! folded down to A4 for filing, after DIN 824 form A. The width zigzags so that the
//! leaf at the left, whose 20 mm filing margin is punched, lies at the back and the
//! 190 mm right of the sheet with its title block in front; the height then folds up
//! in 297 mm leaves from the bottom, and from A2 up the top left corner folds back so
//! the margin is punched through one layer.

use ketchup_model::sheet_pdf::{Page, Stroke};

use crate::title_block::SheetFormat;

/// The folded packet's height: A4 upright.
const PACKET_HEIGHT_MM: f64 = 297.0;
/// Where the corner fold leaves the top edge, from the left.
const CORNER_FOLD_MM: f64 = 105.0;
/// How far a tick reaches in from the sheet's edge, short of the frame.
const TICK_MM: f64 = 5.0;
// not a tolerance: the pen width of a tick.
const TICK_STROKE_MM: f64 = 0.25;

/// The widths of the leaves a `format` sheet folds into, left to right, as DIN 824
/// form A dimensions them.
fn leaves(format: SheetFormat) -> &'static [f64] {
    match format {
        SheetFormat::A3 => &[125.0, 105.0, 190.0],
        SheetFormat::A2 => &[210.0, 192.0, 192.0],
        SheetFormat::A1 => &[210.0, 190.0, 125.5, 125.5, 190.0],
        SheetFormat::A0 => &[210.0, 109.5, 109.5, 190.0, 190.0, 190.0, 190.0],
    }
}

/// The format a page of `size_mm` is drawn on, if any.
fn format_of(size_mm: [f64; 2]) -> Option<SheetFormat> {
    SheetFormat::ALL
        .into_iter()
        .find(|format| format.size_mm() == size_mm)
}

/// Where a `format` sheet folds: the distances of the vertical folds from its left
/// edge and of the horizontal folds from its top edge.
pub(super) fn fold_lines(format: SheetFormat) -> (Vec<f64>, Vec<f64>) {
    let leaves = leaves(format);
    let across = leaves[..leaves.len() - 1]
        .iter()
        .scan(0.0, |edge, leaf| {
            *edge += leaf;
            Some(*edge)
        })
        .collect();
    let height = format.size_mm()[1];
    let mut down = Vec::new();
    let mut fold = height - PACKET_HEIGHT_MM;
    while fold > 0.0 {
        down.push(fold);
        fold -= PACKET_HEIGHT_MM;
    }
    down.reverse();
    (across, down)
}

/// Ticks on all four edges of `page` at its folds, and on its top edge at the corner
/// fold. A page of no sheet format, an A4 one, has none.
pub(super) fn draw_folding_marks(page: &mut Page) {
    let Some(format) = format_of(page.size_mm) else {
        return;
    };
    let [width, height] = page.size_mm;
    let stroke = Stroke::solid(TICK_STROKE_MM);
    let (across, down) = fold_lines(format);
    if !down.is_empty() {
        page.line(
            vec![[CORNER_FOLD_MM, 0.0], [CORNER_FOLD_MM, TICK_MM]],
            stroke.clone(),
        );
    }
    for x in across {
        page.line(vec![[x, 0.0], [x, TICK_MM]], stroke.clone());
        page.line(vec![[x, height], [x, height - TICK_MM]], stroke.clone());
    }
    for y in down {
        page.line(vec![[0.0, y], [TICK_MM, y]], stroke.clone());
        page.line(vec![[width, y], [width - TICK_MM, y]], stroke.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_model::sheet_pdf::Mark;

    /// The widths between consecutive folds, edge to edge.
    fn leaves(folds: &[f64], length: f64) -> Vec<f64> {
        let mut edges = vec![0.0];
        edges.extend_from_slice(folds);
        edges.push(length);
        edges
            .windows(2)
            .map(|pair| ((pair[1] - pair[0]) * 100.0).round() / 100.0)
            .collect()
    }

    /// The leaves of DIN 824 form A (folding to A4 with a filing margin), as its
    /// figures dimension them: A3 125/105/190, A2 210/192/192, A1 210/190, an
    /// intermediate fold halving the rest, 190, and A0 210, the rest halved, 4 × 190.
    #[test]
    fn each_format_folds_to_an_a4_packet_with_the_filing_strip_and_the_title_block_out() {
        for (format, widths, heights) in [
            (SheetFormat::A3, vec![125.0, 105.0, 190.0], vec![297.0]),
            (
                SheetFormat::A2,
                vec![210.0, 192.0, 192.0],
                vec![123.0, 297.0],
            ),
            (
                SheetFormat::A1,
                vec![210.0, 190.0, 125.5, 125.5, 190.0],
                vec![297.0, 297.0],
            ),
            (
                SheetFormat::A0,
                vec![210.0, 109.5, 109.5, 190.0, 190.0, 190.0, 190.0],
                vec![247.0, 297.0, 297.0],
            ),
        ] {
            let size = format.size_mm();
            let (across, down) = fold_lines(format);
            assert_eq!(leaves(&across, size[0]), widths, "{format:?} width");
            assert_eq!(leaves(&down, size[1]), heights, "{format:?} height");
            // Zigzag: the strip lies the same way up as the front leaf only after an
            // even number of folds between them, so its margin stays on the left.
            assert_eq!(across.len() % 2, 0, "{format:?}");
        }
    }

    /// Folded, a permit sheet shows the title block and the authorised person's
    /// stamp frame beside it on the front leaf, where the office files and reads it.
    #[test]
    fn the_title_block_and_its_stamp_frame_lie_on_the_front_leaf() {
        use crate::title_block::{FRAME_MM, SheetLanguage, TitleBlockTemplate};
        for language in SheetLanguage::ALL {
            let template = TitleBlockTemplate::standard(language).expect("standard");
            for format in SheetFormat::ALL {
                let (across, _) = fold_lines(format);
                let front = across.last().copied().expect("a fold");
                let left = format.size_mm()[0] - FRAME_MM - template.footprint_width_mm();
                assert!(
                    left >= front - 1e-9,
                    "{language:?} {format:?}: the stamp frame starts at {left} mm, the front leaf at {front} mm"
                );
            }
        }
    }

    #[test]
    fn the_folds_are_ticked_on_the_edges_outside_the_frame() {
        let mut page = Page {
            size_mm: SheetFormat::A2.size_mm(),
            marks: Vec::new(),
        };
        draw_folding_marks(&mut page);
        let tick = |points: Vec<[f64; 2]>| Mark::Line {
            points,
            closed: false,
            stroke: Stroke::solid(0.25),
        };
        for mark in [
            tick(vec![[210.0, 0.0], [210.0, 5.0]]),
            tick(vec![[210.0, 420.0], [210.0, 415.0]]),
            tick(vec![[402.0, 0.0], [402.0, 5.0]]),
            tick(vec![[402.0, 420.0], [402.0, 415.0]]),
            tick(vec![[0.0, 123.0], [5.0, 123.0]]),
            tick(vec![[594.0, 123.0], [589.0, 123.0]]),
            // The corner fold, from 105 mm along the top edge down to the left edge
            // where the bottom leaf ends, so the filing margin is punched single.
            tick(vec![[105.0, 0.0], [105.0, 5.0]]),
        ] {
            assert!(page.marks.contains(&mark), "{mark:?} in {:?}", page.marks);
        }
        // Two vertical folds and one horizontal, each ticked at both ends, and the
        // corner fold at the top.
        assert_eq!(page.marks.len(), 7);
    }

    #[test]
    fn an_a3_sheet_has_no_corner_fold() {
        let mut page = Page {
            size_mm: SheetFormat::A3.size_mm(),
            marks: Vec::new(),
        };
        draw_folding_marks(&mut page);
        assert_eq!(page.marks.len(), 4);
    }

    #[test]
    fn an_a4_sheet_has_nothing_to_fold() {
        let mut page = Page {
            size_mm: [210.0, 297.0],
            marks: Vec::new(),
        };
        draw_folding_marks(&mut page);
        assert!(page.marks.is_empty());
    }
}
