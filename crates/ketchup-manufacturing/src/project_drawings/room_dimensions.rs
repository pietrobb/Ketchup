//! The clear dimensions inside the rooms of a plan (permit roadmap WP-1.3):
//! across each room, from wall face to wall face, once along the plan and once
//! across it.
//!
//! A room is read off the walls the plan cuts, not off named regions: a line
//! across the plan passes from wall to wall, and each gap between two walls
//! that walls also close above and below is the clear width of a room there.
//! A window or a door closes a room like its wall, but a gap it bounds would
//! measure its frame and is left out. The same gap on many parallel lines is
//! one room's width. Where a room is wider in one part
//! than in another (an L), each part gets its own dimension.

use super::{DIMENSION_TEXT_MM, tick, whole_mm};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use serde::Serialize;

/// The step between the parallel lines a plan is read along, in view
/// millimetres (not a tolerance: the finest room part measured on its own).
const LINE_STEP_MM: f64 = 50.0;
/// Positions closer than this along a line are one.
const SAME_MM: f64 = 1.0;
/// The narrowest room, both ways: a narrower gap is a cavity in a wall (not a
/// tolerance: a clear width).
const NARROWEST_ROOM_MM: f64 = 300.0;
/// The gap between a dimension's text and its line, in page millimetres.
const TEXT_GAP_MM: f64 = 1.0;

/// One clear dimension inside a room, from wall face to wall face, in view
/// millimetres.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomDimension {
    pub from: [f64; 2],
    pub to: [f64; 2],
}

impl RoomDimension {
    /// The clear width it measures.
    pub fn length(&self) -> f64 {
        (self.to[0] - self.from[0]).hypot(self.to[1] - self.from[1])
    }
}

/// The clear dimensions of the rooms the cut `walls` (closed loops, view mm)
/// enclose, along the plan's `x` and then its `y`; a gap that passes one of the
/// `openings` (plan rectangles, least and greatest corner) is no room's.
pub(super) fn room_dimensions(
    walls: &[Vec<[f64; 2]>],
    openings: &[[[f64; 2]; 2]],
) -> Vec<RoomDimension> {
    [0, 1]
        .into_iter()
        .flat_map(|along| along_axis(walls, openings, along))
        .collect()
}

/// A gap between two walls, where it starts and ends along the lines, and the
/// lines it lies on.
type Gap = ([f64; 2], Vec<f64>);

/// The dimensions along axis `along` (0 for `x`): lines at every step across.
fn along_axis(
    walls: &[Vec<[f64; 2]>],
    openings: &[[[f64; 2]; 2]],
    along: usize,
) -> Vec<RoomDimension> {
    let across = 1 - along;
    let points = walls.iter().flatten();
    let (low, high) = points.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
        (low.min(point[across]), high.max(point[across]))
    });
    if !low.is_finite() {
        return Vec::new();
    }
    // A window or a door closes a room as its wall does.
    let blocking = walls
        .iter()
        .cloned()
        .chain(
            openings
                .iter()
                .map(|[low, high]| vec![*low, [high[0], low[1]], *high, [low[0], high[1]]]),
        )
        .collect::<Vec<_>>();
    // Every gap with the lines it lies on, in their order; one that an opening
    // bounds is measured to its frame, not the wall.
    let mut gaps: Vec<Gap> = Vec::new();
    let lines = std::iter::successors(Some(low + LINE_STEP_MM / 2.0), |at| Some(at + LINE_STEP_MM))
        .take_while(|at| *at < high);
    for at in lines {
        let pieces = material(&blocking, along, at);
        for pair in pieces.windows(2) {
            let [from, to] = [pair[0][1], pair[1][0]];
            let middle = f64::midpoint(from, to);
            let through_opening = openings.iter().any(|rect| {
                rect[0][across] <= at
                    && at <= rect[1][across]
                    && rect[0][along] <= to + SAME_MM
                    && from - SAME_MM <= rect[1][along]
            });
            let closed = || {
                let crossing = material(&blocking, across, middle);
                crossing.iter().any(|piece| piece[1] <= at)
                    && crossing.iter().any(|piece| piece[0] >= at)
            };
            if to - from < NARROWEST_ROOM_MM || through_opening || !closed() {
                continue;
            }
            let same = |range: &&mut Gap| {
                (range.0[0] - from).abs() < SAME_MM && (range.0[1] - to).abs() < SAME_MM
            };
            match gaps.iter_mut().find(same) {
                Some(gap) => gap.1.push(at),
                None => gaps.push(([from, to], vec![at])),
            }
        }
    }
    // A gap on lines apart is one room's when nothing stands between them on
    // the line through its middle.
    let mut runs: Vec<Gap> = Vec::new();
    for (range, lines) in gaps {
        let between = material(&blocking, across, f64::midpoint(range[0], range[1]));
        let mut run: Vec<f64> = Vec::new();
        for at in lines {
            let apart = run.last().is_some_and(|last| {
                at - last > LINE_STEP_MM * 1.5
                    && between
                        .iter()
                        .any(|piece| piece[0] < at && *last < piece[1])
            });
            if apart {
                runs.push((range, std::mem::take(&mut run)));
            }
            run.push(at);
        }
        runs.push((range, run));
    }
    // The gap on the most lines first; one that shares lines and positions
    // with a gap already taken is that room's, read past a cupboard or a pier.
    let mut ranked = runs
        .into_iter()
        .filter(|(_, lines)| {
            lines.len() > 1 && lines[lines.len() - 1] - lines[0] + LINE_STEP_MM >= NARROWEST_ROOM_MM
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|one, other| {
        other
            .1
            .len()
            .cmp(&one.1.len())
            .then((other.0[1] - other.0[0]).total_cmp(&(one.0[1] - one.0[0])))
    });
    let mut taken: Vec<Gap> = Vec::new();
    for ([from, to], lines) in ranked {
        let span = [lines[0], lines[lines.len() - 1]];
        let overlaps = taken.iter().any(|(range, others)| {
            range[0] < to
                && from < range[1]
                && others[0] <= span[1]
                && span[0] <= others[others.len() - 1]
        });
        if !overlaps {
            taken.push(([from, to], lines));
        }
    }
    // On a line a third of the way across the room, clear of a label in its
    // middle.
    taken
        .into_iter()
        .map(|([from, to], lines)| {
            let at = lines[lines.len() / 3];
            let point = |position: f64| {
                let mut point = [0.0; 2];
                point[along] = position;
                point[across] = at;
                point
            };
            RoomDimension {
                from: point(from),
                to: point(to),
            }
        })
        .collect()
}

/// The pieces of the `walls` on the line where the axis other than `along` is
/// `at`, ascending along it, pieces that touch or overlap one.
fn material(walls: &[Vec<[f64; 2]>], along: usize, at: f64) -> Vec<[f64; 2]> {
    let across = 1 - along;
    let mut pieces = Vec::new();
    for points in walls {
        let mut crossings = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .filter(|(a, b)| (a[across] <= at) != (b[across] <= at))
            .map(|(a, b)| {
                a[along] + (b[along] - a[along]) * (at - a[across]) / (b[across] - a[across])
            })
            .collect::<Vec<_>>();
        crossings.sort_by(f64::total_cmp);
        pieces.extend(crossings.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
    }
    pieces.sort_by(|one, other| one[0].total_cmp(&other[0]));
    let mut merged: Vec<[f64; 2]> = Vec::new();
    for piece in pieces {
        match merged.last_mut() {
            Some(last) if piece[0] <= last[1] + SAME_MM => last[1] = last[1].max(piece[1]),
            _ => merged.push(piece),
        }
    }
    merged
}

/// Draws each of `dimensions` where `to_page` puts it (view millimetres to page
/// millimetres, y down), ticks at the wall faces and its length above it, with
/// the `thin` pen; one whose text is longer than it is left out.
pub(super) fn draw_room_dimensions(
    page: &mut Page,
    dimensions: &[RoomDimension],
    to_page: impl Fn([f64; 2]) -> [f64; 2],
    thin: &Stroke,
) {
    for dimension in dimensions {
        let [a, b] = [to_page(dimension.from), to_page(dimension.to)];
        let text = whole_mm(dimension.length());
        let room = (b[0] - a[0]).hypot(b[1] - a[1]);
        if SheetFont::standard().width_mm(&text, DIMENSION_TEXT_MM) > room {
            continue;
        }
        page.line(vec![a, b], thin.clone());
        tick(page, a);
        tick(page, b);
        let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let upright = (b[0] - a[0]).abs() < (b[1] - a[1]).abs();
        let (at, angle_deg) = if upright {
            ([middle[0] - TEXT_GAP_MM, middle[1]], 90.0)
        } else {
            ([middle[0], middle[1] - TEXT_GAP_MM], 0.0)
        };
        page.marks.push(Mark::Text {
            at,
            text,
            height_mm: DIMENSION_TEXT_MM,
            anchor: Anchor::Middle,
            angle_deg,
            bold: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    /// A 6 × 4 m house of 300 mm walls, a 100 mm partition at 3 m with a door
    /// 900 mm wide from 1 m, a window in the south wall.
    type Rects = Vec<[[f64; 2]; 2]>;

    fn house() -> (Vec<Vec<[f64; 2]>>, Rects) {
        let walls = vec![
            rect([0.0, 0.0], [1000.0, 300.0]),
            rect([2200.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 3700.0], [6000.0, 4000.0]),
            rect([0.0, 300.0], [300.0, 3700.0]),
            rect([5700.0, 300.0], [6000.0, 3700.0]),
            rect([3000.0, 300.0], [3100.0, 1000.0]),
            rect([3000.0, 1900.0], [3100.0, 3700.0]),
        ];
        let openings = vec![
            [[1000.0, 100.0], [2200.0, 200.0]],
            [[3000.0, 1000.0], [3100.0, 1900.0]],
        ];
        (walls, openings)
    }

    fn lengths(dimensions: &[RoomDimension], along: usize) -> Vec<f64> {
        let mut lengths = dimensions
            .iter()
            .filter(|dimension| (dimension.to[along] - dimension.from[along]).abs() > 0.0)
            .map(|dimension| (dimension.length() * 10.0).round() / 10.0)
            .collect::<Vec<_>>();
        lengths.sort_by(f64::total_cmp);
        lengths
    }

    /// Each room gets its clear width and depth between the faces of its walls;
    /// the line through the door, which spans both rooms, is no room's.
    #[test]
    fn each_room_measures_its_clear_width_and_depth() {
        let (walls, openings) = house();
        let dimensions = room_dimensions(&walls, &openings);
        assert_eq!(lengths(&dimensions, 0), [2600.0, 2700.0], "{dimensions:?}");
        assert_eq!(lengths(&dimensions, 1), [3400.0, 3400.0], "{dimensions:?}");
        let west = dimensions
            .iter()
            .find(|dimension| dimension.from[1] == dimension.to[1] && dimension.from[0] < 3000.0)
            .unwrap();
        assert_eq!([west.from[0], west.to[0]], [300.0, 3000.0]);
        // Not through the door, which stands from 1 m to 1.9 m.
        assert!(!(1000.0..=1900.0).contains(&west.from[1]), "{west:?}");
    }

    /// A U open to the north encloses nothing: its gap has no wall above it.
    #[test]
    fn a_courtyard_open_on_one_side_is_no_room() {
        let walls = vec![
            rect([0.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 300.0], [300.0, 4000.0]),
            rect([5700.0, 300.0], [6000.0, 4000.0]),
        ];
        assert!(room_dimensions(&walls, &[]).is_empty());
    }

    /// An L-shaped room has a dimension for each of its parts.
    #[test]
    fn an_l_shaped_room_measures_each_part() {
        let walls = vec![
            rect([0.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 3700.0], [6000.0, 4000.0]),
            rect([0.0, 300.0], [300.0, 3700.0]),
            rect([5700.0, 300.0], [6000.0, 3700.0]),
            rect([3000.0, 2000.0], [5700.0, 3700.0]),
        ];
        let dimensions = room_dimensions(&walls, &[]);
        assert_eq!(lengths(&dimensions, 0), [2700.0, 5400.0], "{dimensions:?}");
        assert_eq!(lengths(&dimensions, 1), [1700.0, 3400.0], "{dimensions:?}");
    }

    #[test]
    fn a_room_dimension_writes_its_length_between_ticks() {
        let mut page = Page::default();
        let dimension = RoomDimension {
            from: [300.0, 1000.0],
            to: [3000.0, 1000.0],
        };
        draw_room_dimensions(
            &mut page,
            &[dimension],
            |[x, y]| [x / 50.0, -y / 50.0],
            &Stroke::solid(0.18),
        );
        assert_eq!(page.texts().collect::<Vec<_>>(), ["2700"]);
        // Too short at 1:1000 for its text: left out.
        let mut page = Page::default();
        draw_room_dimensions(
            &mut page,
            &[RoomDimension {
                from: [0.0, 0.0],
                to: [400.0, 0.0],
            }],
            |[x, y]| [x / 1000.0, -y / 1000.0],
            &Stroke::solid(0.18),
        );
        assert!(page.marks.is_empty());
    }
}
