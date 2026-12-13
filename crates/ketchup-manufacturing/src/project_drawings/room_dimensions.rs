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
//!
//! The lines run along the walls, not along the sheet: once along and once
//! across each direction the wall faces take, so a building turned on its site or
//! a wing set at an angle measures its rooms between their walls. A room the
//! walls close all round that no direction measures (no two of its walls face
//! one another) is named, by a point inside it, instead of left out unsaid.

use super::{DIMENSION_TEXT_MM, tick, whole_mm};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use serde::Serialize;
use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;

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
/// The most wall directions a plan is read along, those of the most wall face
/// first (not a tolerance: a bound on the work of a plan of many angles).
const MOST_DIRECTIONS: usize = 8;
/// The side of the squares a plan is laid on to find the rooms its walls close,
/// in view millimetres: half the thinnest partition, so none lets a room out
/// (not a tolerance: a sampling step).
const ROOM_GRID_MM: f64 = 50.0;
/// The most squares along either side of that grid; a larger plan takes larger
/// squares (not a tolerance: a bound on the work).
const MOST_GRID_SQUARES: f64 = 2000.0;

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

/// What a plan reads of its rooms.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Rooms {
    pub dimensions: Vec<RoomDimension>,
    /// A point inside each room the walls close that no dimension measures,
    /// view millimetres.
    pub not_dimensioned: Vec<[f64; 2]>,
}

/// The clear dimensions of the rooms the cut `walls` (closed loops, view mm)
/// enclose, along and across each direction of their faces; a gap that passes
/// one of the `openings` (their plan outlines) is no room's.
pub(super) fn room_dimensions(walls: &[Vec<[f64; 2]>], openings: &[Vec<[f64; 2]>]) -> Rooms {
    let mut dimensions = Vec::new();
    for angle in directions(walls) {
        let turn = |loops: &[Vec<[f64; 2]>]| {
            loops
                .iter()
                .map(|points| points.iter().map(|point| turned(*point, -angle)).collect())
                .collect::<Vec<Vec<_>>>()
        };
        let (walls, openings) = (turn(walls), turn(openings));
        dimensions.extend(
            [0, 1]
                .into_iter()
                .flat_map(|along| along_axis(&walls, &openings, along))
                .map(|dimension| RoomDimension {
                    from: turned(dimension.from, angle),
                    to: turned(dimension.to, angle),
                }),
        );
    }
    let blocking = walls.iter().chain(openings).cloned().collect::<Vec<_>>();
    let not_dimensioned = rooms_not_measured(&blocking, &dimensions);
    Rooms {
        dimensions,
        not_dimensioned,
    }
}

/// The outline of `points` in the plan, the tightest convex loop around them,
/// counter-clockwise: what a window or a door closes of a room, along its wall
/// whichever way the wall runs.
pub(super) fn outline(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turns_left = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0
    };
    let mut hull: Vec<[f64; 2]> = Vec::new();
    for pass in [points.clone(), points.into_iter().rev().collect()] {
        let start = hull.len();
        for point in pass {
            while hull.len() >= start + 2
                && !turns_left(hull[hull.len() - 2], hull[hull.len() - 1], point)
            {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    hull
}

/// `point` turned by `angle` (radians, counter-clockwise) about the origin.
fn turned(point: [f64; 2], angle: f64) -> [f64; 2] {
    let (sin, cos) = angle.sin_cos();
    [
        point[0] * cos - point[1] * sin,
        point[0] * sin + point[1] * cos,
    ]
}

/// The directions the faces of the `walls` take, a quarter turn apart counted
/// as one (radians from the plan's `x`, under a quarter turn), those of the
/// most wall face first. A face shorter than the narrowest room is a wall's
/// end or a facet of a curve and sets none.
fn directions(walls: &[Vec<[f64; 2]>]) -> Vec<f64> {
    // Two directions closer than this part a face by less than SAME_MM from
    // one line to the next, so the lines of either read it.
    let same_direction = (SAME_MM / LINE_STEP_MM).atan();
    let mut found: Vec<(f64, f64)> = Vec::new();
    for points in walls {
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            if length < NARROWEST_ROOM_MM {
                continue;
            }
            let angle = (b[1] - a[1]).atan2(b[0] - a[0]).rem_euclid(FRAC_PI_2);
            let apart = |other: f64| {
                let turn = (angle - other).rem_euclid(FRAC_PI_2);
                turn.min(FRAC_PI_2 - turn)
            };
            match found
                .iter_mut()
                .find(|(other, _)| apart(*other) < same_direction)
            {
                Some(direction) => direction.1 += length,
                None => found.push((angle, length)),
            }
        }
    }
    found.sort_by(|one, other| other.1.total_cmp(&one.1));
    found
        .into_iter()
        .take(MOST_DIRECTIONS)
        .map(|(angle, _)| angle)
        .collect()
}

/// A point inside each room the `blocking` outlines close all round, broad
/// enough to be a room, that none of the `dimensions` lies in: the plan laid on
/// a grid, the space outside flooded from its edge, what stays dry parted into
/// rooms.
fn rooms_not_measured(blocking: &[Vec<[f64; 2]>], dimensions: &[RoomDimension]) -> Vec<[f64; 2]> {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for point in blocking.iter().flatten() {
        for axis in 0..2 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    if !low[0].is_finite() {
        return Vec::new();
    }
    let cell = ROOM_GRID_MM.max((high[0] - low[0]).max(high[1] - low[1]) / MOST_GRID_SQUARES);
    // Where each column and each row of squares starts, one square of open
    // space all round, which the outside floods from.
    let feet = [0, 1].map(|axis| {
        std::iter::successors(Some(low[axis] - cell), |foot| Some(foot + cell))
            .take_while(|foot| *foot <= high[axis] + cell)
            .collect::<Vec<_>>()
    });
    let size = [feet[0].len(), feet[1].len()];
    let square = |value: f64, axis: usize| {
        feet[axis]
            .partition_point(|foot| *foot <= value)
            .saturating_sub(1)
    };
    let index = |column: usize, row: usize| row * size[0] + column;
    // A square any wall reaches into is wall: read at its foot, middle and top.
    let mut wall = vec![false; size[0] * size[1]];
    for (row, foot) in feet[1].iter().enumerate() {
        for at in [foot + cell * 0.01, foot + cell * 0.5, foot + cell * 0.99] {
            for piece in material(blocking, 0, at) {
                for column in square(piece[0], 0)..=square(piece[1], 0) {
                    wall[index(column, row)] = true;
                }
            }
        }
    }
    let neighbours = |at: usize| {
        let (column, row) = (at % size[0], at / size[0]);
        [
            (column > 0).then(|| at - 1),
            (column + 1 < size[0]).then(|| at + 1),
            (row > 0).then(|| at - size[0]),
            (row + 1 < size[1]).then(|| at + size[0]),
        ]
        .into_iter()
        .flatten()
    };
    // Each open square's room, 0 outside; walls none.
    let mut room = vec![None::<usize>; size[0] * size[1]];
    let mut rooms = 0;
    for start in 0..wall.len() {
        if wall[start] || room[start].is_some() {
            continue;
        }
        let number = rooms;
        rooms += 1;
        room[start] = Some(number);
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            for next in neighbours(at) {
                if !wall[next] && room[next].is_none() {
                    room[next] = Some(number);
                    queue.push_back(next);
                }
            }
        }
    }
    // How far each square lies from a wall, in squares, a step either way or
    // aslant: a room is one deeper than half the narrowest.
    let mut depth = vec![usize::MAX; wall.len()];
    let mut queue = VecDeque::new();
    for (at, is_wall) in wall.iter().enumerate() {
        if *is_wall {
            depth[at] = 0;
            queue.push_back(at);
        }
    }
    while let Some(at) = queue.pop_front() {
        let (column, row) = (at % size[0], at / size[0]);
        for (dc, dr) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            let (Some(c), Some(r)) = (column.checked_add_signed(dc), row.checked_add_signed(dr))
            else {
                continue;
            };
            if c < size[0] && r < size[1] && depth[index(c, r)] == usize::MAX {
                depth[index(c, r)] = depth[at] + 1;
                queue.push_back(index(c, r));
            }
        }
    }
    let deep_enough = std::iter::successors(Some(cell), |depth| Some(depth + cell))
        .take_while(|depth| *depth < NARROWEST_ROOM_MM / 2.0)
        .count()
        + 1;
    // The outside is the room of the corner square, which no wall reaches.
    let outside = room[0];
    let mut deepest: Vec<Option<usize>> = vec![None; rooms];
    for (at, number) in room.iter().enumerate() {
        if let Some(number) = *number
            && Some(number) != outside
            && depth[at] >= deep_enough
            && deepest[number].is_none_or(|best| depth[at] > depth[best])
        {
            deepest[number] = Some(at);
        }
    }
    let measured = dimensions
        .iter()
        .filter_map(|dimension| {
            let middle = [0, 1].map(|axis| f64::midpoint(dimension.from[axis], dimension.to[axis]));
            room[index(square(middle[0], 0), square(middle[1], 1))]
        })
        .collect::<Vec<_>>();
    deepest
        .into_iter()
        .enumerate()
        .filter(|(number, _)| !measured.contains(number))
        .filter_map(|(_, at)| at)
        .map(|at| {
            let (column, row) = (at % size[0], at / size[0]);
            [feet[0][column] + cell / 2.0, feet[1][row] + cell / 2.0]
        })
        .collect()
}

/// A gap between two walls, where it starts and ends along the lines, and the
/// lines it lies on.
type Gap = ([f64; 2], Vec<f64>);

/// The dimensions along axis `along` (0 for `x`): lines at every step across.
fn along_axis(
    walls: &[Vec<[f64; 2]>],
    openings: &[Vec<[f64; 2]>],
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
    let blocking = walls.iter().chain(openings).cloned().collect::<Vec<_>>();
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
            let through_opening = openings.iter().any(|outline| {
                material(std::slice::from_ref(outline), along, at)
                    .iter()
                    .any(|piece| piece[0] <= to + SAME_MM && from - SAME_MM <= piece[1])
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
    // the line through its middle, and the walls draw no farther apart on the
    // lines between (a cupboard may narrow it there; two slanted walls the same
    // distance apart on two lines are no one room's width).
    let mut runs: Vec<Gap> = Vec::new();
    for (range, lines) in gaps {
        let middle = f64::midpoint(range[0], range[1]);
        let between = material(&blocking, across, middle);
        let wider = |line: f64| {
            let pieces = material(&blocking, along, line);
            let from = pieces
                .iter()
                .rev()
                .find(|piece| piece[1] <= middle)
                .map_or(f64::NEG_INFINITY, |piece| piece[1]);
            let to = pieces
                .iter()
                .find(|piece| piece[0] >= middle)
                .map_or(f64::INFINITY, |piece| piece[0]);
            // A window's or a door's reveal widens it as the line through the
            // opening, which no room is read from.
            let by_opening = material(openings, along, line)
                .iter()
                .any(|piece| piece[0] <= to + SAME_MM && from - SAME_MM <= piece[1]);
            !by_opening && (from < range[0] - SAME_MM || to > range[1] + SAME_MM)
        };
        let mut run: Vec<f64> = Vec::new();
        for at in lines {
            let apart = run.last().is_some_and(|last| {
                at - last > LINE_STEP_MM * 1.5
                    && (between
                        .iter()
                        .any(|piece| piece[0] < at && *last < piece[1])
                        || std::iter::successors(Some(last + LINE_STEP_MM), |line| {
                            Some(line + LINE_STEP_MM)
                        })
                        .take_while(|line| *line < at - LINE_STEP_MM / 2.0)
                        .any(wider))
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
        // Along the line, read from below or from the right, above it (the
        // page's y runs down).
        let angle_deg =
            90.0 - (90.0 - (a[1] - b[1]).atan2(b[0] - a[0]).to_degrees()).rem_euclid(180.0);
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        page.marks.push(Mark::Text {
            at: [middle[0] - TEXT_GAP_MM * sin, middle[1] - TEXT_GAP_MM * cos],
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
    type Loops = Vec<Vec<[f64; 2]>>;

    fn house() -> (Loops, Loops) {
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
            rect([1000.0, 100.0], [2200.0, 200.0]),
            rect([3000.0, 1000.0], [3100.0, 1900.0]),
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
        let rooms = room_dimensions(&walls, &openings);
        let dimensions = &rooms.dimensions;
        assert_eq!(lengths(dimensions, 0), [2600.0, 2700.0], "{dimensions:?}");
        assert_eq!(lengths(dimensions, 1), [3400.0, 3400.0], "{dimensions:?}");
        let west = dimensions
            .iter()
            .find(|dimension| dimension.from[1] == dimension.to[1] && dimension.from[0] < 3000.0)
            .unwrap();
        assert_eq!([west.from[0], west.to[0]], [300.0, 3000.0]);
        // Not through the door, which stands from 1 m to 1.9 m.
        assert!(!(1000.0..=1900.0).contains(&west.from[1]), "{west:?}");
        assert!(rooms.not_dimensioned.is_empty(), "{rooms:?}");
    }

    fn turned_by(loops: &[Vec<[f64; 2]>], degrees: f64) -> Loops {
        loops
            .iter()
            .map(|points| {
                points
                    .iter()
                    .map(|point| turned(*point, degrees.to_radians()))
                    .collect()
            })
            .collect()
    }

    /// The house turned on its site by 30° and by 2°, its window and door
    /// turned with it: each room still measures its clear width and depth,
    /// along its own walls (capability review 2026-12-13, run 1633: they read
    /// along the sheet alone, and a turned house had none).
    #[test]
    fn a_turned_house_measures_its_rooms_along_its_walls() {
        for degrees in [30.0, 2.0, -45.0] {
            let (walls, openings) = house();
            let rooms =
                room_dimensions(&turned_by(&walls, degrees), &turned_by(&openings, degrees));
            let mut lengths = rooms
                .dimensions
                .iter()
                .map(|dimension| (dimension.length() * 10.0).round() / 10.0)
                .collect::<Vec<_>>();
            lengths.sort_by(f64::total_cmp);
            assert_eq!(
                lengths,
                [2600.0, 2700.0, 3400.0, 3400.0],
                "{degrees}°: {rooms:?}"
            );
            for dimension in &rooms.dimensions {
                let back = [dimension.from, dimension.to]
                    .map(|point| turned(point, -degrees.to_radians()));
                let along = [0, 1].map(|axis| (back[1][axis] - back[0][axis]).abs());
                assert!(
                    along[0] < 1e-6 || along[1] < 1e-6,
                    "{degrees}°: {dimension:?} is not along a wall"
                );
            }
            assert!(rooms.not_dimensioned.is_empty(), "{degrees}°: {rooms:?}");
        }
    }

    /// A triangular room has no two walls facing one another: no dimension
    /// measures it, and it is named by a point inside it instead of left out.
    #[test]
    fn a_room_no_direction_measures_is_named() {
        let wall = |from: [f64; 2], to: [f64; 2]| {
            let length = (to[0] - from[0]).hypot(to[1] - from[1]);
            let out = [
                (to[1] - from[1]) / length * 300.0,
                (from[0] - to[0]) / length * 300.0,
            ];
            let past = [
                (to[0] - from[0]) / length * 600.0,
                (to[1] - from[1]) / length * 600.0,
            ];
            vec![
                [from[0] - past[0], from[1] - past[1]],
                [to[0] + past[0], to[1] + past[1]],
                [to[0] + past[0] + out[0], to[1] + past[1] + out[1]],
                [from[0] - past[0] + out[0], from[1] - past[1] + out[1]],
            ]
        };
        let corners = [[0.0, 0.0], [5000.0, 1000.0], [1500.0, 4000.0]];
        let walls = (0..3)
            .map(|i| wall(corners[i], corners[(i + 1) % 3]))
            .collect::<Vec<_>>();
        let rooms = room_dimensions(&walls, &[]);
        assert!(rooms.dimensions.is_empty(), "{rooms:?}");
        assert_eq!(rooms.not_dimensioned.len(), 1, "{rooms:?}");
        let [x, y] = rooms.not_dimensioned[0];
        assert!(
            (500.0..4500.0).contains(&x) && (500.0..3500.0).contains(&y),
            "{rooms:?}"
        );
    }

    /// A U open to the north encloses nothing: its gap has no wall above it.
    #[test]
    fn a_courtyard_open_on_one_side_is_no_room() {
        let walls = vec![
            rect([0.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 300.0], [300.0, 4000.0]),
            rect([5700.0, 300.0], [6000.0, 4000.0]),
        ];
        assert!(room_dimensions(&walls, &[]).dimensions.is_empty());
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
        let dimensions = room_dimensions(&walls, &[]).dimensions;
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
