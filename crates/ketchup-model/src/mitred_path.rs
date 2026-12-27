//! Spatial paths a section is swept along: connected pieces, each going on in the direction
//! the one before it ends in. A flat one may also turn sharply where two lines meet; a
//! section kept upright to it is mitred there ([`ketchup_geometry::mitre`]).
use crate::document::{ProfileSegment, SpatialPathSegment, spatial_segment_metrics};
use crate::tolerance::{MAX_COORDINATE_MM, ROUNDING, limits};
use ketchup_geometry::linalg::{CubicBezier, cross, distance, dot, normalize, scale, sub};
pub use ketchup_geometry::mitre::{Corner, MitreRefusal, Reach};
use ketchup_geometry::mitre::{MitrePiece, check_lengths, corners, goes_on};
use ketchup_geometry::self_overlap::self_overlap;
pub use ketchup_geometry::self_overlap::{SectionPiece, SelfOverlap, reach_across};
use std::f64::consts::{PI, TAU};
use std::fmt;

/// A path that connects, and where it turns sharply.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepPath {
    pieces: Vec<MitrePiece>,
    closed: bool,
    corners: Vec<Corner>,
}

/// Why pieces are no path to sweep along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SweepPathRefusal {
    /// None, or more than [`limits::PATH_SEGMENTS`].
    Count {
        pieces: usize,
    },
    /// The piece has no length or direction, is an arc whose ends are on no circle, or a curve
    /// that turns back on its way.
    NoLength {
        piece: usize,
    },
    /// The piece after `piece` does not begin where it ends.
    Gap {
        piece: usize,
    },
    /// The path is shorter or longer than one can be.
    Length {
        length_mm: f64,
    },
    /// `piece` or the one after it reaches back past the point where the two meet.
    DoublesBack {
        piece: usize,
    },
    /// The path turns sharply after `piece`, counted from 0, and no direction is given to
    /// keep the section upright to; `up` is one that would do.
    Unmitred {
        piece: usize,
        degrees: f64,
        up: Option<[f64; 3]>,
    },
    Mitre(MitreRefusal),
}

// The lengths and angles come from finite points only.
impl Eq for SweepPathRefusal {}

impl fmt::Display for SweepPathRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count { pieces } => write!(
                formatter,
                "a sweep path has 1 to {} segments, not {pieces}; an arc of half a turn or more counts as two",
                limits::PATH_SEGMENTS
            ),
            Self::NoLength { piece } => write!(
                formatter,
                "segment {} of the path has no length or direction, the ends of its arc are on no circle about its centre, or its curve turns back on its way",
                piece + 1
            ),
            Self::Gap { piece } => write!(
                formatter,
                "segment {} of the path does not begin where segment {} ends",
                piece + 2,
                piece + 1
            ),
            Self::Length { length_mm } => write!(
                formatter,
                "the path is {length_mm} mm long; it can be from {} to {MAX_COORDINATE_MM} mm long",
                limits::MIN_LENGTH_MM
            ),
            Self::DoublesBack { piece } => write!(
                formatter,
                "the path doubles back where segment {} ends; give an arc or a curve that comes back past that point in shorter pieces",
                piece + 1
            ),
            Self::Unmitred { piece, degrees, .. } => write!(
                formatter,
                "the path turns by {degrees} degrees after segment {}; a corner is mitred only when up is given",
                piece + 1
            ),
            Self::Mitre(refusal) => refusal.fmt(formatter),
        }
    }
}

impl std::error::Error for SweepPathRefusal {}

impl SweepPath {
    /// The path `segments` make. A sharp corner needs it flat, and square to `up` when that
    /// is given.
    ///
    /// # Errors
    /// The first rule the segments break.
    pub fn new(
        segments: &[SpatialPathSegment],
        up: Option<[f64; 3]>,
        tolerance_mm: f64,
    ) -> Result<Self, SweepPathRefusal> {
        let (Some((first, last)), true) = (
            segments.first().zip(segments.last()),
            segments.len() <= limits::PATH_SEGMENTS,
        ) else {
            return Err(SweepPathRefusal::Count {
                pieces: segments.len(),
            });
        };
        let pieces = (segments.iter().enumerate())
            .map(|(piece, segment)| {
                mitre_piece(segment, tolerance_mm).ok_or(SweepPathRefusal::NoLength { piece })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let gap = (segments.windows(2)).position(|pair| pair[0].end_mm() != pair[1].start_mm());
        if let Some(piece) = gap {
            return Err(SweepPathRefusal::Gap { piece });
        }
        let length_mm = pieces.iter().map(|piece| piece.length_mm).sum::<f64>();
        if !(limits::MIN_LENGTH_MM..=MAX_COORDINATE_MM).contains(&length_mm) {
            return Err(SweepPathRefusal::Length { length_mm });
        }
        let closed = first.start_mm() == last.end_mm();
        let corners = corners(&pieces, closed, up).map_err(SweepPathRefusal::Mitre)?;
        // Overlapping world-axis bounds are no proof that two pieces of a path cross: helices
        // overlap in all three and stay apart. The exact worker measures the distance between
        // the pieces before any sweep.
        let mut joints = (0..pieces.len()).zip((1..pieces.len()).chain(closed.then_some(0)));
        let doubles_back = joints.find(|(from, to)| {
            let (from, to) = (*from, *to);
            goes_on(pieces[from].directions[1], pieces[to].directions[0])
                && !(is_separated(
                    [&segments[from], &segments[to]],
                    [&pieces[from], &pieces[to]],
                ))
        });
        if let Some((piece, _)) = doubles_back {
            return Err(SweepPathRefusal::DoublesBack { piece });
        }
        Ok(Self {
            pieces,
            closed,
            corners,
        })
    }

    /// The path a section is swept along, kept upright to `up` when that is given; only then
    /// may the path turn sharply.
    ///
    /// # Errors
    /// The first rule the segments break.
    pub fn swept(
        segments: &[SpatialPathSegment],
        up: Option<[f64; 3]>,
        tolerance_mm: f64,
    ) -> Result<Self, SweepPathRefusal> {
        let path = Self::new(segments, up, tolerance_mm)?;
        match (up, path.corners.first()) {
            (None, Some(corner)) => Err(SweepPathRefusal::Unmitred {
                piece: corner.piece,
                degrees: corner.turn.abs().to_degrees(),
                up: path.upright(),
            }),
            _ => Ok(path),
        }
    }

    #[must_use]
    pub fn is_smooth(&self) -> bool {
        self.corners.is_empty()
    }

    #[must_use]
    pub fn corners(&self) -> &[Corner] {
        &self.corners
    }

    /// The direction square to a path that turns sharply, on the side most people call up.
    fn upright(&self) -> Option<[f64; 3]> {
        let corner = self.corners.first()?;
        let next = (corner.piece + 1) % self.pieces.len();
        let [out, into] = [
            self.pieces[corner.piece].directions[1],
            self.pieces[next].directions[0],
        ];
        normalize(cross(out, into)).map(toward_up)
    }

    /// Where the path turns sharply, and by how much in radians.
    pub fn sharp_corners(&self) -> impl Iterator<Item = ([f64; 3], f64)> + '_ {
        (self.corners.iter()).filter_map(|corner| {
            let at = *self.pieces.get(corner.piece)?.spans.last()?;
            Some((at, corner.turn.abs()))
        })
    }

    /// Checks that each straight run is longer than what the mitres beside it take from a
    /// section that reaches so far.
    ///
    /// # Errors
    /// [`MitreRefusal::Short`] for the first run that is not.
    pub fn check_section(&self, reach: Reach) -> Result<(), MitreRefusal> {
        check_lengths(&self.pieces, self.closed, &self.corners, reach)
    }

    /// Where the solid `section` makes along the path would lie in itself. What the runs
    /// between sharp corners do to each other is left to the exact worker.
    #[must_use]
    pub fn self_overlap(
        &self,
        up: Option<[f64; 3]>,
        section: &[SectionPiece],
    ) -> Option<SelfOverlap> {
        self_overlap(&self.pieces, up, section)
    }
}

/// Whether `segments` are one path without a sharp corner.
#[must_use]
pub fn is_valid_spatial_sweep_path(segments: &[SpatialPathSegment], tolerance_mm: f64) -> bool {
    SweepPath::swept(segments, None, tolerance_mm).is_ok()
}

/// The lines and curves of a section; a spline counts with the points it goes through.
#[must_use]
pub fn section_pieces(profile: &[ProfileSegment]) -> Vec<SectionPiece> {
    let piece = |segment: &ProfileSegment| match *segment {
        ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => vec![SectionPiece::Arc {
            start: start_mm,
            end: end_mm,
            center: center_mm,
            clockwise,
        }],
        ProfileSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => vec![SectionPiece::Curve(CubicBezier::new([
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        ]))],
        ProfileSegment::Line { start_mm, end_mm } => vec![SectionPiece::Line([start_mm, end_mm])],
        ProfileSegment::Spline { ref points_mm } => (points_mm.windows(2))
            .map(|ends| SectionPiece::Line([ends[0], ends[1]]))
            .collect(),
    };
    profile.iter().flat_map(piece).collect()
}

/// `direction` or its opposite, whichever has its largest coordinate positive.
#[must_use]
pub(crate) fn toward_up(direction: [f64; 3]) -> [f64; 3] {
    let largest = direction.into_iter().fold(0.0, |most: f64, value| {
        if value.abs() > most.abs() {
            value
        } else {
            most
        }
    });
    scale(direction, largest.signum()).map(|value| value + 0.0)
}

fn mitre_piece(segment: &SpatialPathSegment, tolerance_mm: f64) -> Option<MitrePiece> {
    let (length_mm, start, end) = spatial_segment_metrics(segment, tolerance_mm)?;
    let ends = [segment.start_mm(), segment.end_mm()];
    let (between, axis) = match *segment {
        SpatialPathSegment::Line { .. } => (Vec::new(), None),
        SpatialPathSegment::CircularArc {
            center_mm, normal, ..
        } => (vec![center_mm], Some(normal)),
        SpatialPathSegment::CubicBezier {
            control_1_mm,
            control_2_mm,
            ..
        } => (vec![control_1_mm, control_2_mm], None),
    };
    Some(MitrePiece {
        straight: matches!(segment, SpatialPathSegment::Line { .. }),
        length_mm,
        directions: [start, end],
        spans: [vec![ends[0]], between, vec![ends[1]]].concat(),
        axis,
    })
}

/// Whether two pieces that go on smoothly from one to the other stay on their own sides of
/// the point they meet in, and two arcs of one circle do not close it.
fn is_separated(
    [left, right]: [&SpatialPathSegment; 2],
    [arriving, leaving]: [&MitrePiece; 2],
) -> bool {
    let join = left.end_mm();
    let ahead = |point: [f64; 3]| dot(sub(point, join), arriving.directions[1]);
    let apart =
        |piece: &MitrePiece, segment: &SpatialPathSegment, side: f64, points: &[[f64; 3]]| {
            match *segment {
                SpatialPathSegment::CircularArc {
                    start_mm,
                    center_mm,
                    ..
                } => piece.length_mm / distance(start_mm, center_mm) < PI - ROUNDING,
                _ => points.iter().all(|point| ahead(*point) * side > ROUNDING),
            }
        };
    let one_circle = matches!(
        (left, right),
        (
            SpatialPathSegment::CircularArc { start_mm, center_mm, .. },
            SpatialPathSegment::CircularArc { center_mm: other, .. },
        ) if center_mm == other
            && arriving.length_mm + leaving.length_mm
                >= TAU * distance(*start_mm, *center_mm) - ROUNDING
    );
    let [before, after] = [&arriving.spans, &leaving.spans];
    !one_circle
        && apart(arriving, left, -1.0, &before[..before.len() - 1])
        && apart(leaving, right, 1.0, &after[1..])
}
