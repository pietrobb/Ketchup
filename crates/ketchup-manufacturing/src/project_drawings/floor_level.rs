//! The floor-level mark of a plan (WP-1.4): the height of the storey's floor
//! against ±0,000, written inside the plan where the cut walls enclose it, as
//! the sections and elevations write their levels beside them.

use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};

const TEXT_MM: f64 = 2.5;
// Page millimetres: the radius of the symbol, the gap to its text, the room
// kept free around the mark and the step the places tried are apart.
const RADIUS_MM: f64 = 1.5;
const GAP_MM: f64 = 1.0;
const CLEAR_MM: f64 = 1.0;
const STEP_MM: f64 = 2.0;
// not a tolerance: the pen width of a level mark on the sheet.
const STROKE_MM: f64 = 0.25;

/// Draws `text` after a level symbol (a circle, two opposite quarters filled)
/// at the free place nearest the middle of `extent` (page mm, the solids) that
/// the `cuts` (page loops) enclose on all four sides and no cut crosses.
/// Returns whether a place was found: a plan with no enclosed room gets none.
pub(super) fn draw_floor_level(
    page: &mut Page,
    cuts: &[Vec<[f64; 2]>],
    extent: [[f64; 2]; 2],
    text: &str,
) -> bool {
    let width = SheetFont::standard().width_mm(text, TEXT_MM);
    let Some(at) = free_place(
        cuts,
        extent,
        [RADIUS_MM * 2.0 + GAP_MM + width, RADIUS_MM * 2.0],
    ) else {
        return false;
    };
    let stroke = Stroke::solid(STROKE_MM);
    let center = [at[0] + RADIUS_MM, at[1]];
    let point = |degrees: f64| {
        let radians = degrees.to_radians();
        [
            center[0] + RADIUS_MM * radians.cos(),
            center[1] - RADIUS_MM * radians.sin(),
        ]
    };
    for quarter in [0.0, 180.0] {
        let mut loop_ = vec![center];
        loop_.extend((0..=6).map(|step| point(quarter + 15.0 * f64::from(step))));
        page.marks.push(Mark::Fill {
            loops: vec![loop_],
            color: [0, 0, 0],
            outline: None,
        });
    }
    page.marks.push(Mark::Line {
        points: (0..24).map(|step| point(15.0 * f64::from(step))).collect(),
        closed: true,
        stroke,
    });
    page.text(
        [at[0] + RADIUS_MM * 2.0 + GAP_MM, at[1] + TEXT_MM / 2.0],
        text,
        TEXT_MM,
        Anchor::Start,
    );
    true
}

/// The left middle of a `size` box nearest the middle of `extent` that clears
/// every cut by [`CLEAR_MM`], lies in none and has a cut on each of its sides.
fn free_place(cuts: &[Vec<[f64; 2]>], extent: [[f64; 2]; 2], size: [f64; 2]) -> Option<[f64; 2]> {
    // The page runs y down: either corner may be the lower.
    let min = [0, 1].map(|axis| extent[0][axis].min(extent[1][axis]));
    let max = [0, 1].map(|axis| extent[0][axis].max(extent[1][axis]));
    let middle = [f64::midpoint(min[0], max[0]), f64::midpoint(min[1], max[1])];
    let segments = cuts
        .iter()
        .flat_map(|points| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| [*a, *b])
        })
        .collect::<Vec<_>>();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = [0, 1].map(|axis| ((max[axis] - min[axis]) / STEP_MM).ceil().max(0.0) as usize);
    let mut places = (0..=steps[0])
        .flat_map(|column| (0..=steps[1]).map(move |row| (column, row)))
        .map(|(column, row)| {
            #[allow(clippy::cast_precision_loss)]
            let place = [
                min[0] + column as f64 * STEP_MM,
                min[1] + row as f64 * STEP_MM,
            ];
            place
        })
        .collect::<Vec<_>>();
    let centre_of = |place: [f64; 2]| [place[0] + size[0] / 2.0, place[1]];
    let distance = |place: [f64; 2]| {
        let centre = centre_of(place);
        (centre[0] - middle[0]).hypot(centre[1] - middle[1])
    };
    places.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
    places.into_iter().find(|place| {
        let low = [place[0] - CLEAR_MM, place[1] - size[1] / 2.0 - CLEAR_MM];
        let high = [
            place[0] + size[0] + CLEAR_MM,
            place[1] + size[1] / 2.0 + CLEAR_MM,
        ];
        let centre = centre_of(*place);
        !segments
            .iter()
            .any(|[a, b]| super::clip_to_box(*a, *b, low, high).is_some())
            && !cuts.iter().any(|points| inside(points, centre))
            && enclosed(&segments, centre)
    })
}

/// Whether `point` is inside the closed `polygon` (even-odd).
fn inside(polygon: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut inside = false;
    for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        if (a[1] > point[1]) != (b[1] > point[1]) {
            let x = a[0] + (point[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > point[0] {
                inside = !inside;
            }
        }
    }
    inside
}

/// Whether a segment lies right, left, above and below `point`, each crossing
/// the line through it: walls stand around it, so it is inside the building.
fn enclosed(segments: &[[[f64; 2]; 2]], point: [f64; 2]) -> bool {
    let mut sides = [false; 4];
    for [a, b] in segments {
        for axis in 0..2 {
            let other = 1 - axis;
            if (a[other] > point[other]) != (b[other] > point[other]) {
                let at = a[axis]
                    + (point[other] - a[other]) / (b[other] - a[other]) * (b[axis] - a[axis]);
                sides[axis * 2 + usize::from(at > point[axis])] = true;
            }
        }
    }
    sides.iter().all(|side| *side)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square room of walls 3 mm thick, outer 0..40, as page loops.
    fn room() -> Vec<Vec<[f64; 2]>> {
        let wall =
            |min: [f64; 2], max: [f64; 2]| vec![min, [max[0], min[1]], max, [min[0], max[1]]];
        vec![
            wall([0.0, 0.0], [40.0, 3.0]),
            wall([0.0, 37.0], [40.0, 40.0]),
            wall([0.0, 3.0], [3.0, 37.0]),
            wall([37.0, 3.0], [40.0, 37.0]),
        ]
    }

    #[test]
    fn the_mark_stands_inside_the_room_clear_of_its_walls() {
        let cuts = room();
        let at = free_place(&cuts, [[0.0, 0.0], [40.0, 40.0]], [12.0, 3.0])
            .expect("the room has space for the mark");
        // Corners as a view gives them, its bottom lower on the page.
        assert_eq!(
            free_place(&cuts, [[0.0, 40.0], [40.0, 0.0]], [12.0, 3.0]),
            Some(at)
        );
        assert!(at[0] >= 3.0 + CLEAR_MM && at[0] + 12.0 <= 37.0 - CLEAR_MM);
        assert!(at[1] - 1.5 >= 3.0 + CLEAR_MM && at[1] + 1.5 <= 37.0 - CLEAR_MM);
        // Near the middle: its centre within a step of the room's.
        assert!((at[0] + 6.0 - 20.0).abs() <= STEP_MM && (at[1] - 20.0).abs() <= STEP_MM);
    }

    #[test]
    fn a_plan_without_an_enclosed_room_gets_no_mark() {
        let mut cuts = room();
        cuts.truncate(2);
        assert_eq!(
            free_place(&cuts, [[0.0, 0.0], [40.0, 40.0]], [12.0, 3.0]),
            None
        );
        let mut page = Page::default();
        assert!(!draw_floor_level(
            &mut page,
            &cuts,
            [[0.0, 0.0], [40.0, 40.0]],
            "+2,850"
        ));
        assert!(page.marks.is_empty());
    }

    #[test]
    fn a_room_too_small_for_the_mark_gets_none() {
        assert_eq!(
            free_place(&room(), [[0.0, 0.0], [40.0, 40.0]], [40.0, 3.0]),
            None
        );
    }

    #[test]
    fn the_mark_writes_its_level() {
        let mut page = Page::default();
        assert!(draw_floor_level(
            &mut page,
            &room(),
            [[0.0, 0.0], [40.0, 40.0]],
            "+2,850"
        ));
        assert_eq!(page.texts().collect::<Vec<_>>(), ["+2,850"]);
    }
}
