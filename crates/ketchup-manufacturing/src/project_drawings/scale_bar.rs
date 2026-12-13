//! The graphic scale of a plan (permit roadmap WP-1.6): a bar of black and white parts
//! beside the plan's title with its metres written over it, so a sheet printed at another
//! size than its own still measures.

use ketchup_model::annotation::DecimalMark;
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, Stroke};

/// The lengths a bar may measure, in metres, each with the parts it is split into.
const BARS: [(f64, u32); 10] = [
    (0.5, 5),
    (1.0, 5),
    (2.0, 4),
    (5.0, 5),
    (10.0, 5),
    (20.0, 4),
    (50.0, 5),
    (100.0, 5),
    (200.0, 4),
    (500.0, 5),
];
// Page millimetres: the longest and the shortest bar, its height, the least length of a
// part whose end is written, and the height of the metres over it.
const LONGEST_MM: f64 = 60.0;
const SHORTEST_MM: f64 = 15.0;
const BAR_MM: f64 = 1.5;
const WRITTEN_PART_MM: f64 = 8.0;
const TEXT_MM: f64 = 2.5;
const TEXT_GAP_MM: f64 = 1.0;

/// The bar a plan drawn at 1:`scale` takes when `room_mm` of paper is free for it: the
/// longest of [`BARS`] no longer than [`LONGEST_MM`] and the room, in metres with its
/// parts; none when even the shortest such bar would be shorter than [`SHORTEST_MM`].
pub(super) fn bar_for(scale: f64, room_mm: f64) -> Option<(f64, u32)> {
    let longest = room_mm.min(LONGEST_MM);
    BARS.into_iter().rev().find(|(metres, _)| {
        let paper_mm = metres * 1000.0 / scale;
        (SHORTEST_MM..=longest).contains(&paper_mm)
    })
}

/// A length in metres as the bar writes it: no more decimals than it has.
fn metres_text(metres: f64, separator: DecimalMark) -> String {
    let text = format!("{metres:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    separator.written(text)
}

/// Draws the bar of `metres` in `parts` at 1:`scale` from `start` (page mm, its lower
/// left corner): the parts alternately black and white, the bar outlined with `stroke`,
/// the ends of the parts written over them when a part is long enough to hold the
/// number, the first and the last always, the last with its unit.
pub(super) fn draw_scale_bar(
    page: &mut Page,
    start: [f64; 2],
    (metres, parts): (f64, u32),
    scale: f64,
    separator: DecimalMark,
    stroke: &Stroke,
) {
    let part_mm = metres * 1000.0 / scale / f64::from(parts);
    let [left, bottom] = start;
    let top = bottom - BAR_MM;
    let rectangle = |from: f64, to: f64| vec![[from, bottom], [to, bottom], [to, top], [from, top]];
    // The black parts filled, the white ones the paper inside the bar's outline.
    for part in (0..parts).step_by(2) {
        let from = left + part_mm * f64::from(part);
        page.marks.push(Mark::Fill {
            loops: vec![rectangle(from, from + part_mm)],
            color: [0, 0, 0],
            outline: None,
        });
    }
    page.marks.push(Mark::Line {
        points: rectangle(left, left + part_mm * f64::from(parts)),
        closed: true,
        stroke: stroke.clone(),
    });
    for end in 0..=parts {
        if end != 0 && end != parts && part_mm < WRITTEN_PART_MM {
            continue;
        }
        let value = metres * f64::from(end) / f64::from(parts);
        let mut text = metres_text(value, separator);
        if end == parts {
            text.push_str(" m");
        }
        page.text(
            [left + part_mm * f64::from(end), top - TEXT_GAP_MM],
            &text,
            TEXT_MM,
            Anchor::Middle,
        );
    }
}
