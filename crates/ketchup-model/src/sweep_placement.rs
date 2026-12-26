//! Where a section drawn somewhere in the model stands on the path it is swept along: the end
//! or the place of the path it is square to, and its outline in the coordinates a sweep reads
//! it in.
use crate::document::{ProfileSegment, SpatialPathSegment};
use crate::mitred_path::{
    MitreRefusal, SelfOverlap, SweepPath, SweepPathRefusal, reach_across, section_pieces, toward_up,
};
use crate::path_chain::{PathChain, PlaneAxes, directions_of, length_of, middle_of, split_at};
use crate::tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING, limits,
};
use ketchup_geometry::linalg::{add, cross, distance, dot, length, normalize, scale, sub};
use std::f64::consts::PI;

type Point = [f64; 3];

/// A closed flat outline in the coordinates of the path.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepSection {
    pub outline: Vec<SpatialPathSegment>,
    /// Square to its plane, to either side.
    pub normal: Point,
    /// About its middle; of two places on the path the nearer one is taken.
    pub middle: Point,
}

/// What a sweep is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepPlacement {
    /// The section in the plane square to the path where it starts.
    pub profile: Vec<ProfileSegment>,
    pub path: Vec<SpatialPathSegment>,
    /// The direction the section keeps along a flat path that bends.
    pub up: Option<Point>,
}

/// Why a section cannot be swept along a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SweepPlacementRefusal {
    /// The path is square to the section at none of its ends, or nowhere when it is closed.
    NotSquare,
    /// The path turns sharply where no mitre is made: at an arc, by more than
    /// [`limits::MITRE_TURN_DEGREES`] or in a path that is not flat.
    Corner {
        at_mm: Point,
        degrees: f64,
    },
    /// A straight side of the path is shorter than what the mitres beside it take from the
    /// inner side of the section.
    ShortSide {
        length_mm: f64,
        needed_mm: f64,
    },
    /// The solid would lie in itself: a bend is tighter than the section, or a later part of
    /// the path comes back into an earlier one.
    RunsIntoItself(SelfOverlap),
    /// A piece of the path is neither a line nor an arc.
    CurvedPath,
    TooLong {
        pieces: usize,
    },
}

/// Stands `section` on the path: at the end square to it that it was drawn beside of an open
/// one, on the side square to it that it was drawn beside of a closed one. It keeps its place across the path, and is
/// mitred at the sharp corners of a flat one.
///
/// # Errors
/// When the path is not square to the section, cannot be mitred or is too tight for it.
pub fn place_section(
    section: &SweepSection,
    chain: &PathChain,
) -> Result<SweepPlacement, SweepPlacementRefusal> {
    let chain = &chain.clone().smoothed();
    let is_curve = |piece: &SpatialPathSegment| {
        matches!(piece, SpatialPathSegment::CubicBezier { .. }) || directions_of(piece).is_none()
    };
    if chain.pieces.iter().any(is_curve) {
        return Err(SweepPlacementRefusal::CurvedPath);
    }
    let normal = normalize(section.normal).ok_or(SweepPlacementRefusal::NotSquare)?;
    let square = SquareTo::new(section, normal);
    let started = if chain.closed {
        start_within(chain, &square)
    } else {
        start_at_end(chain, &square)
    };
    let path = started
        .ok_or(SweepPlacementRefusal::NotSquare)?
        .into_iter()
        .flat_map(short_arcs)
        .collect::<Vec<_>>();
    if path.len() > limits::PATH_SEGMENTS {
        return Err(SweepPlacementRefusal::TooLong { pieces: path.len() });
    }
    let up = bend_normal(&path);
    let frame = path.first().and_then(|first| section_plane(first, up));
    let frame = frame.ok_or(SweepPlacementRefusal::NotSquare)?;
    let profile = (section.outline.iter())
        .map(|piece| frame.flattened(piece))
        .collect::<Vec<_>>();
    refuse_what_no_sweep_makes(&path, up, &profile)?;
    Ok(SweepPlacement { profile, path, up })
}

/// Checks that `profile` can be mitred at each sharp corner of the path and does not run into
/// itself.
fn refuse_what_no_sweep_makes(
    path: &[SpatialPathSegment],
    up: Option<Point>,
    profile: &[ProfileSegment],
) -> Result<(), SweepPlacementRefusal> {
    let corner = |piece: usize, degrees| SweepPlacementRefusal::Corner {
        at_mm: path[piece].end_mm(),
        degrees,
    };
    let refused = |refusal| match refusal {
        MitreRefusal::Curve { piece, degrees }
        | MitreRefusal::Turn { piece, degrees }
        | MitreRefusal::NotFlat { piece, degrees } => corner(piece, degrees),
        MitreRefusal::Short {
            length_mm,
            needed_mm,
            ..
        } => SweepPlacementRefusal::ShortSide {
            length_mm,
            needed_mm,
        },
    };
    match SweepPath::swept(path, up, DEFAULT_LINEAR_TOLERANCE_MM) {
        Ok(swept) => {
            let section = section_pieces(profile);
            (swept.check_section(reach_across(&section))).map_err(refused)?;
            (swept.self_overlap(up, &section)).map_or(Ok(()), |overlap| {
                Err(SweepPlacementRefusal::RunsIntoItself(overlap))
            })
        }
        Err(SweepPathRefusal::Unmitred { piece, degrees, .. }) => Err(corner(piece, degrees)),
        Err(SweepPathRefusal::Mitre(refusal)) => Err(refused(refusal)),
        // The document says what else a path must not do.
        Err(SweepPathRefusal::NoPath) => Ok(()),
    }
}

/// What a path has to be square to.
struct SquareTo {
    normal: Point,
    middle: Point,
    /// How far the section reaches from its middle.
    reach_mm: f64,
}

impl SquareTo {
    fn new(section: &SweepSection, normal: Point) -> Self {
        let reach_mm = (section.outline.iter())
            .map(|piece| distance(piece.start_mm(), section.middle))
            .fold(0.0, f64::max);
        Self {
            normal,
            middle: section.middle,
            reach_mm,
        }
    }

    /// Whether a sine this large leaves the section where it was drawn: the end of an arc
    /// typed to two or three decimals is a hair off the plane drawn for it.
    fn is_none(&self, sine: f64) -> bool {
        sine * self.reach_mm <= limits::MIN_LENGTH_MM
    }

    fn is_along(&self, direction: Point) -> bool {
        self.is_none(length(cross(direction, self.normal)))
    }
}

/// A place on a path a section may start at, reached with `start`.
struct StartingPlace<T> {
    /// How far the section is from the side or end of the path it would start on.
    beside_mm: f64,
    /// How far it is from the place itself, which it is moved to.
    away_mm: f64,
    start: T,
}

/// The place on the side nearest to the section, however far along that side: the section
/// moves along the path anyway, but keeps its distance from it all the way round.
fn nearest<T>(places: Vec<StartingPlace<T>>) -> Option<T> {
    let nearest = (places.iter())
        .map(|place| place.beside_mm)
        .fold(f64::INFINITY, f64::min);
    (places.into_iter())
        .filter(|place| place.beside_mm <= nearest + limits::MIN_LENGTH_MM)
        .min_by(|a, b| a.away_mm.total_cmp(&b.away_mm))
        .map(|place| place.start)
}

/// How far `point` is from a line or an arc.
fn distance_to(piece: &SpatialPathSegment, point: Point) -> f64 {
    let to_ends = distance(piece.start_mm(), point).min(distance(piece.end_mm(), point));
    match *piece {
        SpatialPathSegment::Line { start_mm, end_mm } => {
            let along = sub(end_mm, start_mm);
            let share = dot(sub(point, start_mm), along) / dot(along, along);
            distance(add(start_mm, scale(along, share.clamp(0.0, 1.0))), point)
        }
        SpatialPathSegment::CircularArc {
            start_mm,
            center_mm,
            normal,
            ..
        } => {
            let out = sub(point, center_mm);
            let in_plane = sub(out, scale(normal, dot(out, normal)));
            normalize(in_plane)
                .map(|out| add(center_mm, scale(out, distance(start_mm, center_mm))))
                .filter(|nearest| is_on_arc(piece, *nearest))
                .map_or(to_ends, |nearest| distance(nearest, point))
        }
        SpatialPathSegment::CubicBezier { .. } => to_ends,
    }
}

/// An open path from the end square to `section` that it was drawn beside, or the nearer one.
fn start_at_end(chain: &PathChain, section: &SquareTo) -> Option<Vec<SpatialPathSegment>> {
    let places = [chain.clone(), chain.reversed()]
        .into_iter()
        .filter_map(|chain| {
            let first = chain.pieces.first()?;
            let [direction, _] = directions_of(first)?;
            // A straight end may be drawn in several lines.
            let ahead = (chain.pieces.iter().skip(1)).take_while(|piece| {
                matches!(first, SpatialPathSegment::Line { .. })
                    && matches!(piece, SpatialPathSegment::Line { .. })
                    && directions_of(piece)
                        .is_some_and(|[next, _]| length(cross(direction, next)) <= APPROXIMATION)
            });
            let beside_mm = (ahead.chain([first]))
                .map(|piece| distance_to(piece, section.middle))
                .fold(f64::INFINITY, f64::min);
            let away_mm = distance(first.start_mm(), section.middle);
            section.is_along(direction).then_some(StartingPlace {
                beside_mm,
                away_mm,
                start: chain.pieces,
            })
        })
        .collect();
    nearest(places)
}

/// A closed path from the place square to `section` on the side it was drawn beside.
fn start_within(chain: &PathChain, section: &SquareTo) -> Option<Vec<SpatialPathSegment>> {
    let places = (chain.pieces.iter().enumerate())
        .flat_map(|(index, piece)| {
            let beside_mm = distance_to(piece, section.middle);
            let places = places_square_to(piece, section).into_iter();
            places.map(move |place| StartingPlace {
                beside_mm,
                away_mm: distance(place, section.middle),
                start: (index, place),
            })
        })
        .collect();
    let (index, start) = nearest(places)?;
    let mut pieces = chain.pieces.clone();
    pieces.rotate_left(index);
    let first = pieces.first()?;
    let near = |point| distance(start, point) <= DEFAULT_LINEAR_TOLERANCE_MM;
    if near(first.end_mm()) {
        pieces.rotate_left(1);
    } else if !near(first.start_mm()) {
        let [before, after] = split_at(first, start)?;
        pieces[0] = after;
        pieces.push(before);
    }
    Some(pieces)
}

/// The places of a piece the section may start at.
fn places_square_to(piece: &SpatialPathSegment, section: &SquareTo) -> Vec<Point> {
    match *piece {
        SpatialPathSegment::Line { start_mm, .. } => {
            let Some(([direction, _], along)) = directions_of(piece).zip(length_of(piece)) else {
                return Vec::new();
            };
            if !section.is_along(direction) {
                return Vec::new();
            }
            let at = dot(sub(section.middle, start_mm), direction);
            let inside = at >= limits::MIN_LENGTH_MM && at <= along - limits::MIN_LENGTH_MM;
            vec![add(
                start_mm,
                scale(direction, if inside { at } else { along * 0.5 }),
            )]
        }
        SpatialPathSegment::CircularArc {
            start_mm,
            center_mm,
            normal: axis,
            ..
        } => {
            let Some(across) = normalize(cross(axis, section.normal))
                .filter(|_| section.is_none(dot(axis, section.normal).abs()))
            else {
                return Vec::new();
            };
            let radius = distance(start_mm, center_mm);
            [radius, -radius]
                .map(|radius| add(center_mm, scale(across, radius)))
                .into_iter()
                .filter(|place| is_on_arc(piece, *place))
                .collect()
        }
        SpatialPathSegment::CubicBezier { .. } => Vec::new(),
    }
}

/// Whether a point of the circle of an arc is on the arc.
fn is_on_arc(arc: &SpatialPathSegment, point: Point) -> bool {
    let at_end = [arc.start_mm(), arc.end_mm()]
        .into_iter()
        .any(|end| distance(end, point) <= DEFAULT_LINEAR_TOLERANCE_MM);
    at_end || {
        let whole = length_of(arc).unwrap_or(0.0);
        // Cut at a point beside it the first part goes on past the end of the arc.
        split_at(arc, point)
            .and_then(|[before, _]| length_of(&before))
            .is_some_and(|before| before < whole)
    }
}

/// An arc of half a turn or more in two: a path goes on ahead of where two pieces meet.
fn short_arcs(piece: SpatialPathSegment) -> Vec<SpatialPathSegment> {
    if let SpatialPathSegment::CircularArc {
        start_mm,
        center_mm,
        ..
    } = &piece
        && let Some(along) = length_of(&piece)
        && along >= (PI - ACCUMULATED_ROUNDING) * distance(*start_mm, *center_mm)
        && let Some(halves) = middle_of(&piece).and_then(|middle| split_at(&piece, middle))
    {
        return halves.to_vec();
    }
    vec![piece]
}

/// Square to the plane of a flat path that bends; `None` for a straight one and one that
/// leaves its plane.
fn bend_normal(path: &[SpatialPathSegment]) -> Option<Point> {
    let first = path.first()?;
    let [ahead, _] = directions_of(first)?;
    // Of the turns the clearest: a drawn path may be a hair off straight.
    let (_, normal) = (path.iter())
        .filter_map(|piece| match piece {
            SpatialPathSegment::CircularArc { normal, .. } => {
                normalize(*normal).map(|normal| (1.0, normal))
            }
            _ => {
                let across = cross(ahead, directions_of(piece)?[0]);
                let sine = length(across);
                (sine > APPROXIMATION)
                    .then(|| scale(across, sine.recip()))
                    .map(|normal| (sine, normal))
            }
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let points = || (path.iter()).flat_map(|piece| [piece.start_mm(), piece.end_mm()]);
    let reach = (points().flatten()).fold(1.0, |reach: f64, value| reach.max(value.abs()));
    let start = first.start_mm();
    let flat = points()
        .all(|point| dot(sub(point, start), normal).abs() <= reach * ACCUMULATED_ROUNDING)
        && path.iter().all(|piece| match piece {
            SpatialPathSegment::CircularArc { normal: axis, .. } => {
                length(cross(*axis, normal)) <= ACCUMULATED_ROUNDING
            }
            _ => true,
        });
    flat.then(|| toward_up(normal))
}

/// The plane a sweep reads its section in: square to the path where it starts, seen against
/// the direction of the path.
fn section_plane(first: &SpatialPathSegment, up: Option<Point>) -> Option<PlaneAxes> {
    let [along, _] = directions_of(first)?;
    let (x_axis, y_axis) = if let Some(up) = up {
        (normalize(cross(along, up))?, up)
    } else {
        let level = cross(along, [0.0, 0.0, 1.0]);
        let level = if length(level) <= ROUNDING {
            cross(along, [0.0, 1.0, 0.0])
        } else {
            level
        };
        let u = normalize(level)?;
        (u, normalize(cross(u, along))?)
    };
    Some(PlaneAxes {
        origin_mm: first.start_mm(),
        x_axis,
        y_axis,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path_chain::{order_chain, reversed};

    fn line(start_mm: Point, end_mm: Point) -> SpatialPathSegment {
        SpatialPathSegment::Line { start_mm, end_mm }
    }

    fn arc(start_mm: Point, end_mm: Point, center_mm: Point) -> SpatialPathSegment {
        SpatialPathSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            normal: [0.0, 0.0, 1.0],
            clockwise: false,
        }
    }

    /// 300 along x, then a quarter turn of radius 100 to the left.
    fn bend() -> PathChain {
        let pieces = [
            line([0.0, 0.0, 0.0], [300.0, 0.0, 0.0]),
            arc([300.0, 0.0, 0.0], [400.0, 100.0, 0.0], [300.0, 100.0, 0.0]),
        ];
        order_chain(&pieces, 0.001).unwrap()
    }

    fn circle() -> PathChain {
        let [right, left] = [[100.0, 0.0, 0.0], [-100.0, 0.0, 0.0]];
        let halves = [arc(right, left, [0.0; 3]), arc(left, right, [0.0; 3])];
        order_chain(&halves, 0.001).unwrap()
    }

    /// An L with one round corner in the upright plane through `at` and the horizontal
    /// direction `across`, seen from either side.
    fn section(at: Point, across: Point, normal: Point) -> SweepSection {
        let point = |a: f64, z: f64| add(add(at, scale(across, a)), [0.0, 0.0, z]);
        let round = SpatialPathSegment::CircularArc {
            start_mm: point(10.0, 5.0),
            end_mm: point(5.0, 10.0),
            center_mm: point(5.0, 5.0),
            normal: cross(across, [0.0, 0.0, 1.0]),
            clockwise: false,
        };
        let outline = vec![
            line(point(0.0, 0.0), point(10.0, 0.0)),
            line(point(10.0, 0.0), point(10.0, 5.0)),
            round,
            line(point(5.0, 10.0), point(5.0, 20.0)),
            line(point(5.0, 20.0), point(0.0, 20.0)),
            line(point(0.0, 20.0), point(0.0, 0.0)),
        ];
        SweepSection {
            outline,
            normal,
            middle: point(4.0, 8.0),
        }
    }

    /// Where the kernel puts a point of the profile.
    fn stands_at(placement: &SweepPlacement, [u, v]: [f64; 2]) -> Point {
        let [along, _] = directions_of(&placement.path[0]).unwrap();
        let up = placement.up.unwrap_or([0.0, 0.0, 1.0]);
        let across = normalize(cross(along, up)).unwrap();
        let start = placement.path[0].start_mm();
        add(start, add(scale(across, u), scale(up, v)))
    }

    fn assert_stands(placement: &SweepPlacement, expected: &SweepSection) {
        for (piece, drawn) in placement.profile.iter().zip(&expected.outline) {
            let start = stands_at(placement, piece.start_mm());
            assert!(distance(start, drawn.start_mm()) < 1.0e-9, "{start:?}");
        }
        let ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } = placement.profile[2]
        else {
            panic!("the third piece is round");
        };
        // The round corner stays a quarter of a turn, not three.
        let [from, to] =
            [start_mm, end_mm].map(|end| [end[0] - center_mm[0], end[1] - center_mm[1]]);
        assert_eq!(from[0] * to[1] - from[1] * to[0] < 0.0, clockwise);
        let path = SweepPath::new(&placement.path, placement.up, DEFAULT_LINEAR_TOLERANCE_MM);
        assert!(path.is_ok(), "{path:?}");
    }

    const Y: Point = [0.0, 1.0, 0.0];

    #[test]
    fn a_section_stands_at_the_end_of_the_path_it_is_square_to() {
        for normal in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]] {
            // Drawn before the path begins: it keeps its place across the path.
            let placement = place_section(&section([-40.0, 3.0, 2.0], Y, normal), &bend()).unwrap();
            assert_eq!(placement.path[0].start_mm(), [0.0; 3]);
            assert_eq!(placement.up, Some([0.0, 0.0, 1.0]));
            assert_stands(&placement, &section([0.0, 3.0, 2.0], Y, normal));
        }
        let across = [1.0, 0.0, 0.0];
        for normal in [Y, [0.0, -1.0, 0.0]] {
            let at_far_end = section([405.0, 100.0, 0.0], across, normal);
            let placement = place_section(&at_far_end, &bend()).unwrap();
            assert_eq!(placement.path[0].start_mm(), [400.0, 100.0, 0.0]);
            assert_eq!(placement.path[1].end_mm(), [0.0; 3]);
            assert_stands(&placement, &at_far_end);
        }
    }

    #[test]
    fn of_two_ends_of_a_line_the_nearer_one_is_taken() {
        let single = PathChain {
            pieces: vec![line([0.0; 3], [300.0, 0.0, 0.0])],
            closed: false,
        };
        let near = section([290.0, 0.0, 0.0], Y, [1.0, 0.0, 0.0]);
        let placement = place_section(&near, &single).unwrap();
        assert_eq!(placement.path[0].start_mm(), [300.0, 0.0, 0.0]);
        assert_eq!(placement.up, None);
        assert_stands(&placement, &section([300.0, 0.0, 0.0], Y, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_circle_starts_where_the_section_is_and_has_no_half_turns() {
        let normal = [0.0, 1.0, 0.0];
        let radial = [1.0, 0.0, 0.0];
        for at in [95.0, -105.0] {
            let drawn = section([at, 0.0, 0.0], radial, normal);
            let placement = place_section(&drawn, &circle()).unwrap();
            assert_eq!(placement.path.len(), 4);
            assert_stands(&placement, &drawn);
        }
        // Off the point where the two halves of the circle meet.
        let turned = [0.6, 0.8, 0.0];
        let drawn = section(scale(turned, 90.0), turned, [-0.8, 0.6, 0.0]);
        let placement = place_section(&drawn, &circle()).unwrap();
        assert!(distance(placement.path[0].start_mm(), [60.0, 80.0, 0.0]) < 1.0e-9);
        assert_stands(&placement, &drawn);
    }

    #[test]
    fn a_closed_path_starts_where_it_comes_nearest_to_the_section() {
        let square = |x: f64, y: f64| [x, y, 0.0];
        // A stadium: two sides of 200 joined by half circles of radius 50.
        let pieces = [
            line(square(0.0, 0.0), square(200.0, 0.0)),
            arc(
                square(200.0, 0.0),
                square(200.0, 100.0),
                square(200.0, 50.0),
            ),
            line(square(200.0, 100.0), square(0.0, 100.0)),
            arc(square(0.0, 100.0), square(0.0, 0.0), square(0.0, 50.0)),
        ];
        let stadium = order_chain(&pieces, 0.001).unwrap();
        let normal = [1.0, 0.0, 0.0];
        let beside = place_section(&section([30.0, -5.0, 0.0], Y, normal), &stadium).unwrap();
        assert_eq!(beside.path[0].start_mm(), [30.0, 0.0, 0.0]);
        assert_eq!(beside.path.last().unwrap().end_mm(), [30.0, 0.0, 0.0]);
        assert_stands(&beside, &section([30.0, -5.0, 0.0], Y, normal));
        let away = place_section(&section([900.0, 95.0, 0.0], Y, normal), &stadium).unwrap();
        assert_eq!(away.path[0].start_mm(), [200.0, 100.0, 0.0]);
        assert_stands(&away, &section([200.0, 95.0, 0.0], Y, normal));
    }

    fn polygon(corners: &[[f64; 2]]) -> PathChain {
        let sides = (corners.iter().zip(corners.iter().cycle().skip(1)))
            .map(|([a, b], [c, d])| line([*a, *b, 0.0], [*c, *d, 0.0]))
            .collect::<Vec<_>>();
        order_chain(&sides, 0.001).unwrap()
    }

    #[test]
    fn a_section_at_the_end_of_a_side_goes_along_that_side_and_not_a_parallel_one() {
        // A table top with its front side at y = 0 and a part set back to y = 200, and one in
        // the shape of an L. The section stands in the plane of a corner of the front side.
        let notched = [
            [1000.0, 0.0],
            [4000.0, 0.0],
            [4000.0, 900.0],
            [0.0, 900.0],
            [0.0, 200.0],
            [1000.0, 200.0],
        ];
        let angled = [
            [0.0, 0.0],
            [4000.0, 0.0],
            [4000.0, 700.0],
            [1000.0, 700.0],
            [1000.0, 1000.0],
            [0.0, 1000.0],
        ];
        for (outline, x) in [(notched, 1000.0), (angled, 0.0)] {
            let drawn = section([x, -14.0, 0.0], Y, [1.0, 0.0, 0.0]);
            let placement = place_section(&drawn, &polygon(&outline)).unwrap();
            let [start, y, _] = placement.path[0].start_mm();
            assert_eq!(y, 0.0);
            assert_stands(
                &placement,
                &section([start, -14.0, 0.0], Y, [1.0, 0.0, 0.0]),
            );
        }
    }

    #[test]
    fn a_section_across_the_first_line_of_a_path_starts_there_however_near_the_other_end_is() {
        let at = |x: f64, y: f64| [x, y, 0.0];
        let steps = [
            line(at(0.0, 0.0), at(1000.0, 0.0)),
            line(at(1000.0, 0.0), at(1000.0, 500.0)),
            line(at(1000.0, 500.0), at(1200.0, 500.0)),
        ];
        let path = order_chain(&steps, 0.001).unwrap();
        let drawn = section([900.0, -4.0, 0.0], Y, [1.0, 0.0, 0.0]);
        let placement = place_section(&drawn, &path).unwrap();
        assert_eq!(placement.path[0].start_mm(), [0.0; 3]);
        assert_stands(&placement, &section([0.0, -4.0, 0.0], Y, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_section_that_would_run_into_itself_is_refused() {
        let along = [1.0, 0.0, 0.0];
        let tight = [
            line([0.0; 3], [300.0, 0.0, 0.0]),
            arc([300.0, 0.0, 0.0], [305.0, 5.0, 0.0], [300.0, 5.0, 0.0]),
        ];
        let tight = order_chain(&tight, 0.001).unwrap();
        // It reaches from 2 to 12 mm to the inner side of the bend.
        let inside = section([0.0, 2.0, 0.0], Y, along);
        let Err(SweepPlacementRefusal::RunsIntoItself(SelfOverlap::TightBend {
            radius_mm,
            reach_mm,
            ..
        })) = place_section(&inside, &tight)
        else {
            panic!("the bend is tighter than the section");
        };
        assert!((radius_mm - 5.0).abs() < 1.0e-9 && (reach_mm - 12.0).abs() < 1.0e-9);
        assert!(place_section(&section([0.0, -12.0, 0.0], Y, along), &tight).is_ok());
    }

    #[test]
    fn a_section_goes_round_a_rectangle_and_is_mitred_at_its_corners() {
        let ring = |width: f64| polygon(&[[0.0, 0.0], [width, 0.0], [width, 300.0], [0.0, 300.0]]);
        let along = [1.0, 0.0, 0.0];
        for across in [-15.0, 5.0] {
            let drawn = section([30.0, across, 0.0], Y, along);
            let placement = place_section(&drawn, &ring(400.0)).unwrap();
            assert_eq!(placement.path.len(), 5);
            assert_eq!(placement.up, Some([0.0, 0.0, 1.0]));
            assert_stands(&placement, &drawn);
        }
        // Inside, the far side of the section takes 15 mm at each end of a side.
        let inside = section([5.0, 100.0, 0.0], along, Y);
        assert!(place_section(&inside, &ring(31.0)).is_ok());
        let refused = place_section(&inside, &ring(29.0)).unwrap_err();
        let SweepPlacementRefusal::ShortSide {
            length_mm,
            needed_mm,
        } = refused
        else {
            panic!("{refused:?}");
        };
        assert!((length_mm - 29.0).abs() < 1.0e-9 && (30.0..30.1).contains(&needed_mm));
    }

    #[test]
    fn corners_and_sections_square_to_no_end_are_refused() {
        let slanted = section([0.0; 3], Y, [0.8, 0.6, 0.0]);
        assert_eq!(
            place_section(&slanted, &bend()),
            Err(SweepPlacementRefusal::NotSquare)
        );
        let square = section([0.0; 3], Y, [1.0, 0.0, 0.0]);
        let ahead = line([0.0; 3], [300.0, 0.0, 0.0]);
        let up_and_away = [
            line([300.0, 0.0, 0.0], [300.0, 100.0, 0.0]),
            line([300.0, 100.0, 0.0], [300.0, 100.0, 100.0]),
        ];
        let arc_after = arc([300.0, 0.0, 0.0], [500.0, 0.0, 0.0], [400.0, 0.0, 0.0]);
        for (after, y) in [(&up_and_away[..], 100.0), (&[arc_after], 0.0)] {
            let path = [std::slice::from_ref(&ahead), after].concat();
            assert_eq!(
                place_section(&square, &order_chain(&path, 0.001).unwrap()),
                Err(SweepPlacementRefusal::Corner {
                    at_mm: [300.0, y, 0.0],
                    degrees: 90.0
                })
            );
        }
        let long = (0_u32..=64)
            .map(|step| line([f64::from(step), 0.0, 0.0], [f64::from(step + 1), 0.0, 0.0]))
            .map(|piece| reversed(&piece))
            .collect::<Vec<_>>();
        assert_eq!(
            place_section(&square, &order_chain(&long, 0.001).unwrap()),
            Err(SweepPlacementRefusal::TooLong { pieces: 65 })
        );
    }
}
