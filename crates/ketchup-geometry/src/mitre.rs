//! Sharp corners of a sweep path. A flat path may turn where two straight pieces meet: the
//! section is carried on past the corner on both sides and the two runs are cut on the plane
//! that halves the turn, as a picture frame is mitred. Runs and cuts are flat along straight
//! pieces, so such a sweep has an exact volume and never twists. Everything else about a
//! path (that its pieces connect, and are lines, arcs or curves in order) is checked by
//! whoever owns the path.
use crate::linalg::{CubicBezier, cross, dot, length, normalize, sub};
use ketchup_tolerance::{ACCUMULATED_ROUNDING, ROUNDING, limits};
use std::f64::consts::{PI, TAU};
use std::fmt;

type Point = [f64; 3];

/// What the corners of a path depend on in one of its pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct MitrePiece {
    pub straight: bool,
    pub length_mm: f64,
    /// Unit directions the piece sets off and arrives in.
    pub directions: [Point; 2],
    /// Points the piece is flat with: its ends, the centre of an arc, the controls of a
    /// curve.
    pub spans: Vec<Point>,
    /// What an arc turns about.
    pub axis: Option<Point>,
}

/// A corner a section is mitred at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// The piece the path arrives by; the next one, or the first after the last, leaves.
    pub piece: usize,
    /// In radians, positive to the left as seen against `up`.
    pub turn: f64,
}

/// How far a section reaches along `direction × up`, to the right of its path as seen
/// against `up`: the smallest and the largest first coordinate of its outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach([f64; 2]);

impl Default for Reach {
    fn default() -> Self {
        Self([f64::INFINITY, f64::NEG_INFINITY])
    }
}

impl Reach {
    pub fn include(&mut self, [across, _]: [f64; 2]) {
        self.0 = [self.0[0].min(across), self.0[1].max(across)];
    }

    pub fn include_arc(
        &mut self,
        start: [f64; 2],
        end: [f64; 2],
        center: [f64; 2],
        clockwise: bool,
    ) {
        self.include(start);
        self.include(end);
        let angle = |point: [f64; 2]| (point[1] - center[1]).atan2(point[0] - center[0]);
        let along =
            |from: f64, to: f64| if clockwise { from - to } else { to - from }.rem_euclid(TAU);
        let radius = (start[0] - center[0]).hypot(start[1] - center[1]);
        for (at, side) in [(0.0, radius), (PI, -radius)] {
            if along(angle(start), at) < along(angle(start), angle(end)) {
                self.include([center[0] + side, center[1]]);
            }
        }
    }

    pub fn include_curve(&mut self, curve: &CubicBezier<2>) {
        self.include(curve.eval(0.0));
        self.include(curve.eval(1.0));
        // Where it runs neither to the left nor to the right.
        let [_, b, c, d] = curve.power_coefficients(0);
        let root = (c * c - 3.0 * d * b).sqrt();
        for t in [
            (-c - root) / (3.0 * d),
            (-c + root) / (3.0 * d),
            -b / (2.0 * c),
        ] {
            if t > 0.0 && t < 1.0 {
                self.include(curve.eval(t));
            }
        }
    }
}

/// Why a section cannot be mitred at a corner of its path. Pieces count from 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MitreRefusal {
    /// One of the pieces that meet after `piece` is not straight.
    Curve { piece: usize, degrees: f64 },
    /// The path turns by more than [`limits::MITRE_TURN_DEGREES`] after `piece`.
    Turn { piece: usize, degrees: f64 },
    /// The path has a corner after `piece` and is not flat, or not square to `up`.
    NotFlat { piece: usize, degrees: f64 },
    /// The straight run that begins with `piece` is shorter than what the mitres take from
    /// it on the inner side of its corners.
    Short {
        piece: usize,
        length_mm: f64,
        needed_mm: f64,
    },
}

impl MitreRefusal {
    /// The piece before the refused corner and the turn there in degrees; `None` for a short
    /// run between corners.
    #[must_use]
    pub const fn corner(self) -> Option<(usize, f64)> {
        match self {
            Self::Curve { piece, degrees }
            | Self::Turn { piece, degrees }
            | Self::NotFlat { piece, degrees } => Some((piece, degrees)),
            Self::Short { .. } => None,
        }
    }
}

impl fmt::Display for MitreRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Curve { piece, degrees } => write!(
                formatter,
                "the path turns by {degrees} degrees after segment {} beside a curve; only two lines can be mitred",
                piece + 1
            ),
            Self::Turn { piece, degrees } => write!(
                formatter,
                "the path turns by {degrees} degrees after segment {}; a corner is mitred up to {} degrees",
                piece + 1,
                limits::MITRE_TURN_DEGREES
            ),
            Self::NotFlat { piece, degrees } => write!(
                formatter,
                "the path turns by {degrees} degrees after segment {}; a corner needs a flat path square to up",
                piece + 1
            ),
            Self::Short {
                piece,
                length_mm,
                needed_mm,
            } => write!(
                formatter,
                "the straight run from segment {} is {length_mm} mm long; the mitred corners beside it take {needed_mm} mm from the inner side of the section",
                piece + 1
            ),
        }
    }
}

impl std::error::Error for MitreRefusal {}

/// Whether a path that arrives in one unit direction goes on in the other.
#[must_use]
pub fn goes_on(out: Point, into: Point) -> bool {
    dot(out, into) >= 1.0 - ROUNDING && length(cross(out, into)) <= ROUNDING
}

/// The corners of a path, none for a smooth one. `up` is what the path has to be square to;
/// without it the path only has to be flat.
///
/// # Errors
/// When a section cannot be mitred at one of them, however small it is.
pub fn corners(
    pieces: &[MitrePiece],
    closed: bool,
    up: Option<Point>,
) -> Result<Vec<Corner>, MitreRefusal> {
    let joins = (0..pieces.len())
        .zip((1..pieces.len()).chain(closed.then_some(0)))
        .map(|(piece, next)| (piece, &pieces[piece], &pieces[next]))
        .filter(|(_, from, to)| !goes_on(from.directions[1], to.directions[0]))
        .map(|(piece, from, to)| {
            let [out, into] = [from.directions[1], to.directions[0]];
            let across = cross(out, into);
            let turn = length(across).atan2(dot(out, into));
            (piece, from.straight && to.straight, across, turn)
        })
        .collect::<Vec<_>>();
    for (piece, straight, _, turn) in &joins {
        let (piece, degrees) = (*piece, turn.to_degrees());
        if !straight {
            return Err(MitreRefusal::Curve { piece, degrees });
        }
        if degrees > limits::MITRE_TURN_DEGREES + ROUNDING {
            return Err(MitreRefusal::Turn { piece, degrees });
        }
    }
    // The corner that says most clearly which way the path is flat.
    let Some((piece, _, across, turn)) =
        (joins.iter()).max_by(|a, b| length(a.2).total_cmp(&length(b.2)))
    else {
        return Ok(Vec::new());
    };
    let up = up
        .or_else(|| normalize(*across))
        .filter(|up| is_flat(pieces, *up))
        .ok_or(MitreRefusal::NotFlat {
            piece: *piece,
            degrees: turn.to_degrees(),
        })?;
    Ok((joins.iter())
        .map(|(piece, _, across, turn)| Corner {
            piece: *piece,
            turn: turn.copysign(dot(*across, up)),
        })
        .collect())
}

/// Checks that every straight run beside a corner is longer than what its mitres take from
/// it.
///
/// # Errors
/// [`MitreRefusal::Short`] for the first run that is not.
pub fn check_lengths(
    pieces: &[MitrePiece],
    closed: bool,
    corners: &[Corner],
    Reach(reach): Reach,
) -> Result<(), MitreRefusal> {
    let count = pieces.len();
    let turn_after = |piece: usize| {
        (corners.iter())
            .find(|corner| corner.piece == piece)
            .map(|corner| corner.turn)
    };
    // A closed path is gone round from a corner, so that no run is cut in two.
    let Some(first) = corners.first() else {
        return Ok(());
    };
    let start = if closed { first.piece + 1 } else { 0 };
    let mut before = closed.then_some(first.turn);
    let mut run: Option<(usize, f64)> = None;
    for step in 0..count {
        let piece = (start + step) % count;
        if !pieces[piece].straight {
            (run, before) = (None, None);
            continue;
        }
        let (begins, so_far) = run.unwrap_or((piece, 0.0));
        let length_mm = so_far + pieces[piece].length_mm;
        run = Some((begins, length_mm));
        let after = turn_after(piece);
        let ends = after.is_some() || step + 1 == count || !pieces[(piece + 1) % count].straight;
        if !ends {
            continue;
        }
        // Outside of a corner the run gets longer, inside shorter.
        let slope = [before, after]
            .into_iter()
            .flatten()
            .map(|turn| (turn * 0.5).tan())
            .sum::<f64>();
        let needed_mm = (reach.map(|reach| -reach * slope).into_iter()).fold(0.0, f64::max)
            + limits::MIN_LENGTH_MM;
        if needed_mm > limits::MIN_LENGTH_MM && length_mm < needed_mm {
            return Err(MitreRefusal::Short {
                piece: begins,
                length_mm,
                needed_mm,
            });
        }
        (run, before) = (None, after);
    }
    Ok(())
}

/// Whether every piece lies in one plane square to `up`.
fn is_flat(pieces: &[MitrePiece], up: Point) -> bool {
    let points = || pieces.iter().flat_map(|piece| piece.spans.iter().copied());
    let Some(origin) = points().next() else {
        return true;
    };
    let size = (points().flatten()).fold(1.0, |size: f64, value| size.max(value.abs()));
    points().all(|point| dot(sub(point, origin), up).abs() <= size * ACCUMULATED_ROUNDING)
        && (pieces.iter().filter_map(|piece| piece.axis))
            .all(|axis| length(cross(axis, up)) <= ACCUMULATED_ROUNDING)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linalg::{distance, scale};

    const UP: Point = [0.0, 0.0, 1.0];

    fn path(points: &[Point]) -> Vec<MitrePiece> {
        (points.windows(2))
            .map(|ends| {
                let length_mm = distance(ends[0], ends[1]);
                MitrePiece {
                    straight: true,
                    length_mm,
                    directions: [scale(sub(ends[1], ends[0]), 1.0 / length_mm); 2],
                    spans: ends.to_vec(),
                    axis: None,
                }
            })
            .collect()
    }

    fn flat(points: &[[f64; 2]]) -> Vec<MitrePiece> {
        path(
            &points
                .iter()
                .map(|[x, y]| [*x, *y, 5.0])
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn corners_turn_left_or_right_about_up() {
        let bends = flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [200.0, 50.0]]);
        let turns = |up| {
            (corners(&bends, false, up).unwrap().iter())
                .map(|corner| (corner.piece, corner.turn.to_degrees().round()))
                .collect::<Vec<_>>()
        };
        assert_eq!(turns(Some(UP)), [(0, 90.0), (1, -90.0)]);
        assert_eq!(turns(Some(scale(UP, -1.0))), [(0, -90.0), (1, 90.0)]);
        // A straight joint is no corner, the one that closes the path is.
        let ring = flat(&[
            [50.0, 0.0],
            [100.0, 0.0],
            [100.0, 90.0],
            [0.0, 0.0],
            [50.0, 0.0],
        ]);
        let pieces = (corners(&ring, true, None).unwrap().iter())
            .map(|corner| corner.piece)
            .collect::<Vec<_>>();
        assert_eq!(pieces, [0, 1, 2]);
    }

    #[test]
    fn a_corner_that_leaves_the_plane_or_turns_back_is_refused() {
        let risen = path(&[
            [0.0; 3],
            [100.0, 0.0, 0.0],
            [100.0, 50.0, 0.0],
            [100.0, 90.0, 9.0],
        ]);
        assert!(matches!(
            corners(&risen, false, None),
            Err(MitreRefusal::NotFlat { piece: 0, .. })
        ));
        let level = flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]]);
        assert!(matches!(
            corners(&level, false, Some([1.0, 0.0, 0.0])),
            Err(MitreRefusal::NotFlat { piece: 0, .. })
        ));
        let back = flat(&[[0.0, 0.0], [100.0, 0.0], [0.0, 10.0]]);
        assert!(matches!(
            corners(&back, false, None),
            Err(MitreRefusal::Turn { piece: 0, degrees }) if degrees > 170.0
        ));
    }

    #[test]
    fn a_run_has_to_be_longer_than_its_mitres() {
        let ring = |start: f64| {
            flat(&[
                [start, 0.0],
                [400.0, 0.0],
                [400.0, 300.0],
                [0.0, 300.0],
                [0.0, 0.0],
                [start, 0.0],
            ])
        };
        // Where the path begins on a side does not matter: its two parts are one run.
        for start in [10.0, 200.0, 390.0] {
            let ring = ring(start);
            let bends = corners(&ring, true, Some(UP)).unwrap();
            assert_eq!(
                check_lengths(&ring, true, &bends, Reach([-149.0, 500.0])),
                Ok(())
            );
            let Err(MitreRefusal::Short {
                piece,
                length_mm,
                needed_mm,
            }) = check_lengths(&ring, true, &bends, Reach([-151.0, 0.0]))
            else {
                panic!("151 mm on each side of 300 mm");
            };
            assert_eq!((piece, length_mm), (1, 300.0));
            assert!((needed_mm - 302.01).abs() < 1.0e-9);
        }
        // Between a left and a right turn the run only leans over.
        let step = flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 5.0], [200.0, 5.0]]);
        let bends = corners(&step, false, Some(UP)).unwrap();
        assert_eq!(
            check_lengths(&step, false, &bends, Reach([-50.0, 50.0])),
            Ok(())
        );
        assert!(check_lengths(&step, false, &bends, Reach([-101.0, 0.0])).is_err());
    }

    #[test]
    fn an_arc_and_a_curve_reach_as_far_as_they_bulge() {
        let mut quarter = Reach::default();
        // From the top to the left about [10, 0]: never farther right than its centre.
        quarter.include_arc([10.0, 5.0], [5.0, 0.0], [10.0, 0.0], false);
        assert_eq!(quarter, Reach([5.0, 10.0]));
        quarter.include_arc([10.0, 5.0], [5.0, 0.0], [10.0, 0.0], true);
        assert_eq!(quarter, Reach([5.0, 15.0]));
        for across in [40.0, -40.0] {
            let mut curve = Reach::default();
            let points = [[0.0, 0.0], [across, 0.0], [across, 10.0], [0.0, 10.0]];
            curve.include_curve(&CubicBezier::new(points));
            let bulge = across * 0.75;
            assert_eq!(curve, Reach([bulge.min(0.0), bulge.max(0.0)]));
        }
    }
}
