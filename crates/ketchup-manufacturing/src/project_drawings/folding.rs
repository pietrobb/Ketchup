//! Folding marks (permit roadmap WP-1.9): short ticks at the sheet's edges where it is
//! folded down to A4 for filing. The folds leave a 210 mm strip at the left, whose 20 mm
//! filing margin is punched, on the back, and the 190 mm right of the sheet with its
//! title block in front; the width between folds zigzag in equal leaves no wider than
//! the front, then the height folds up in 297 mm leaves from the bottom.

use ketchup_model::sheet_pdf::{Page, Stroke};

/// The folded packet: A4 upright.
const PACKET_MM: [f64; 2] = [210.0, 297.0];
/// The part of the packet's width the front leaf covers, right of the filing margin.
const FRONT_MM: f64 = 190.0;
/// How far a tick reaches in from the sheet's edge, short of the frame.
const TICK_MM: f64 = 5.0;
// not a tolerance: the pen width of a tick.
const TICK_STROKE_MM: f64 = 0.25;

/// Where a sheet of `size_mm` (width, height) folds: the distances of the vertical
/// folds from its left edge and of the horizontal folds from its top edge.
pub(super) fn fold_lines([width, height]: [f64; 2]) -> (Vec<f64>, Vec<f64>) {
    let mut across = Vec::new();
    if width > PACKET_MM[0] {
        let front = width - FRONT_MM;
        let between = front - PACKET_MM[0];
        // An odd count of leaves between strip and front, so the folds come in pairs.
        let mut count = 1_u32;
        while between / f64::from(count) > FRONT_MM {
            count += 2;
        }
        let leaf = between / f64::from(count);
        across.extend((0..count).map(|index| PACKET_MM[0] + leaf * f64::from(index)));
        across.push(front);
    }
    let mut down = Vec::new();
    let mut fold = height - PACKET_MM[1];
    while fold > 0.0 {
        down.push(fold);
        fold -= PACKET_MM[1];
    }
    down.reverse();
    (across, down)
}

/// Ticks on all four edges of `page` at its folds.
pub(super) fn draw_folding_marks(page: &mut Page) {
    let [width, height] = page.size_mm;
    let stroke = Stroke::solid(TICK_STROKE_MM);
    let (across, down) = fold_lines(page.size_mm);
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
    use crate::title_block::SheetFormat;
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

    #[test]
    fn each_format_folds_to_an_a4_packet_with_the_filing_strip_and_the_title_block_out() {
        for (format, widths, heights) in [
            (SheetFormat::A3, vec![210.0, 20.0, 190.0], vec![297.0]),
            (
                SheetFormat::A2,
                vec![210.0, 64.67, 64.67, 64.67, 190.0],
                vec![123.0, 297.0],
            ),
            (
                SheetFormat::A1,
                vec![210.0, 147.0, 147.0, 147.0, 190.0],
                vec![297.0, 297.0],
            ),
            (
                SheetFormat::A0,
                vec![210.0, 157.8, 157.8, 157.8, 157.8, 157.8, 190.0],
                vec![247.0, 297.0, 297.0],
            ),
        ] {
            let size = format.size_mm();
            let (across, down) = fold_lines(size);
            assert_eq!(leaves(&across, size[0]), widths, "{format:?} width");
            assert_eq!(leaves(&down, size[1]), heights, "{format:?} height");
            // Zigzag: the strip lies the same way up as the front leaf only after an
            // even number of folds between them, so its margin stays on the left.
            assert_eq!(across.len() % 2, 0, "{format:?}");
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
            tick(vec![[404.0, 0.0], [404.0, 5.0]]),
            tick(vec![[404.0, 420.0], [404.0, 415.0]]),
            tick(vec![[0.0, 123.0], [5.0, 123.0]]),
            tick(vec![[594.0, 123.0], [589.0, 123.0]]),
        ] {
            assert!(page.marks.contains(&mark), "{mark:?} in {:?}", page.marks);
        }
        // Four vertical folds and one horizontal, each ticked at both ends.
        assert_eq!(page.marks.len(), 10);
    }

    #[test]
    fn an_a4_sheet_has_nothing_to_fold() {
        assert_eq!(fold_lines(PACKET_MM), (Vec::new(), Vec::new()));
    }
}
