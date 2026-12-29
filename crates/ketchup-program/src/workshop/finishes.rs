//! What a part's chamfered and rounded edges take away, as prisms along those
//! edges, and the walls between them and machining. `Part::material_test`
//! leaves edge finishes out, so a wall read in it reaches the edge as it was
//! before its finish (review run 1723: 0.7 mm beside a bevel went unsaid).
//!
//! The exact kernel carries a finish on through every smooth joint of an edge,
//! so one named side of a rounded outline is finished all round (review run
//! 1724). A corner is also smooth once an earlier finish has rounded it.
//!
//! A finish of an inner corner leaves material there. It is drawn into the
//! outline (`drawn`), so that corners, widths and walls are read as if the
//! profile had it (review run 1798: a corner rounded to the cutter's radius was
//! told as sharp).

use super::walls::Gap;
use super::{CORNER_SINE, PROBE_MM, travel};
use crate::contact::polygon::{Point, Rings, contains, edges};
use crate::faces::profile_outline;
use crate::frame::closest_points;
use crate::model::{
    Part, ProgramArc, ProgramBooleanKind, ProgramEdgeFillet, ProgramEdgeFinishKind,
    ProgramOperation, ProgramPartBody, ProgramProfileSegment,
};
use ketchup_geometry::linalg::{
    add, cross2, dot, dot2, length, nearest_point_on_segment2, point_segment_distance2, scale, sub,
    sub2,
};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Straight pieces a rounded edge's section is drawn with: 0.003 mm off at a
/// radius of 10 mm.
// not a tolerance: a sampling count.
const ROUND_PIECES: u32 = 32;
/// How near `CORNER_SINE` a turn is not told from a smooth joint.
// not a tolerance: the kernel's limit was measured between 5.7 and 5.8 degrees.
const CORNER_SINE_UNSURE: f64 = 0.002;
/// Pieces a finish that machining meets is read in, for each `min_wall` along it.
// not a tolerance: a sampling count.
const SLICES: f64 = 8.0;
/// How far the line across a gap may lean along the edge: below the first sine
/// the gap is a wall, above the second it only opens out from where the
/// machining meets the finish.
// not a tolerance: about 6 and 30 degrees.
const LEANS: [f64; 2] = [0.1, 0.5];

/// A section drawn along `axes[0]` and `axes[1]` and pulled along `axes[2]`.
pub(crate) struct Prism {
    pub origin: [f64; 3],
    /// Unit directions square to each other.
    pub axes: [[f64; 3]; 3],
    pub height: f64,
    pub section: Rings,
}

impl Prism {
    fn place(&self, at: Point, height: f64) -> [f64; 3] {
        let [u, v, w] = self.axes;
        let across = add(scale(u, at[0]), scale(v, at[1]));
        add(self.origin, add(across, scale(w, height)))
    }

    fn local(&self, point: [f64; 3]) -> (Point, f64) {
        let [a, b, height] = self.axes.map(|axis| dot(sub(point, self.origin), axis));
        ([a, b], height)
    }

    /// Whether a point of the finished part's frame is in it.
    pub fn covers(&self, point: [f64; 3]) -> bool {
        let (at, height) = self.local(point);
        (0.0..=self.height).contains(&height) && contains(&self.section, at)
    }

    /// The point of the prism nearest `point`.
    fn nearest(&self, point: [f64; 3]) -> [f64; 3] {
        let (at, height) = self.local(point);
        let foot = if contains(&self.section, at) {
            at
        } else {
            edges(&self.section)
                .min_by(|a, b| {
                    let off = |edge: &(Point, Point)| point_segment_distance2(at, edge.0, edge.1);
                    off(a).total_cmp(&off(b))
                })
                .map_or(at, |(start, end)| nearest_point_on_segment2(at, start, end))
        };
        self.place(foot, height.clamp(0.0, self.height))
    }

    /// The edge it lies along, at its start or its `far` end.
    pub fn end(&self, far: bool) -> [f64; 3] {
        self.place([0.0; 2], if far { self.height } else { 0.0 })
    }

    /// Whether `point` lies across that end.
    pub fn ends_at(&self, point: [f64; 3], far: bool) -> bool {
        let end = if far { self.height } else { 0.0 };
        (self.local(point).1 - end).abs() <= PROBE_MM
    }

    fn corners(&self) -> Vec<[f64; 3]> {
        (self.section.iter().flatten())
            .flat_map(|at| [0.0, self.height].map(|height| self.place(*at, height)))
            .collect()
    }

    fn sides(&self) -> Vec<([f64; 3], [f64; 3])> {
        edges(&self.section)
            .flat_map(|(start, end)| {
                let [a, b] = [0.0, self.height].map(|height| self.place(start, height));
                let [c, d] = [0.0, self.height].map(|height| self.place(end, height));
                [(a, c), (b, d), (a, b)]
            })
            .collect()
    }

    fn bounds(&self) -> [[f64; 3]; 2] {
        self.corners().into_iter().fold(
            [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
            |[min, max], at| {
                [
                    std::array::from_fn(|i| min[i].min(at[i])),
                    std::array::from_fn(|i| max[i].max(at[i])),
                ]
            },
        )
    }

    /// Between two of its heights.
    fn slice(&self, from: f64, to: f64) -> Self {
        Self {
            origin: self.place([0.0; 2], from),
            axes: self.axes,
            height: to - from,
            section: self.section.clone(),
        }
    }

    /// The gaps to `other`, the smallest one among them; `None` when the two
    /// meet.
    fn gaps(&self, other: &Self, reach: f64) -> Option<Vec<Gap>> {
        let around = other.bounds();
        let mut ours = self.sides();
        ours.retain(|(a, b)| {
            let side = [
                std::array::from_fn(|i| a[i].min(b[i])),
                std::array::from_fn(|i| a[i].max(b[i])),
            ];
            near(side, around, reach)
        });
        let theirs = other.sides();
        if ours.iter().any(|side| other.holds(*side)) || theirs.iter().any(|side| self.holds(*side))
        {
            return None;
        }
        // Two solids apart are nearest at a corner of one or at two sides.
        (self.corners().into_iter())
            .map(|corner| (corner, other.nearest(corner)))
            .chain((other.corners().into_iter()).map(|corner| (self.nearest(corner), corner)))
            .chain((ours.iter()).flat_map(|a| {
                theirs
                    .iter()
                    .map(move |b| closest_points(a.0, a.1, b.0, b.1))
            }))
            .map(|(from, to)| (length(sub(to, from)), from, to))
            .map(|gap| (gap.0 > PROBE_MM).then_some(gap))
            .collect()
    }

    /// Whether the line from `start` to `end` runs through the prism.
    fn holds(&self, (start, end): ([f64; 3], [f64; 3])) -> bool {
        let ((a, low), (b, high)) = (self.local(start), self.local(end));
        let (step, rise) = (sub2(b, a), high - low);
        let mut breaks: Vec<f64> = (edges(&self.section))
            .map(|(p, q)| {
                let side = sub2(q, p);
                cross2(sub2(p, a), side) / cross2(step, side)
            })
            .chain([-low / rise, (self.height - low) / rise])
            .filter(|t| (0.0..=1.0).contains(t))
            .chain([0.0, 1.0])
            .collect();
        breaks.sort_by(f64::total_cmp);
        breaks.windows(2).any(|pair| {
            let t = (pair[0] + pair[1]) / 2.0;
            (0.0..=self.height).contains(&(low + t * rise))
                && contains(&self.section, [a[0] + t * step[0], a[1] + t * step[1]])
        })
    }
}

/// Whether two boxes come nearer than `reach` along every axis.
fn near(a: [[f64; 3]; 2], b: [[f64; 3]; 2], reach: f64) -> bool {
    (0..3).all(|i| a[0][i] - b[1][i] < reach && b[0][i] - a[1][i] < reach)
}

/// What a straight piece of a finished edge takes away.
pub(super) struct Piece {
    pub prism: Prism,
    /// The two faces the edge lies between there, as `chamfer()` names them.
    pub edge: String,
    bounds: [[f64; 3]; 2],
}

/// What one finished edge takes away: a prism for each straight piece of it,
/// in their order along the edge.
pub(super) struct Taken<'a> {
    pub name: &'a str,
    pub pieces: Vec<Piece>,
    /// Whether the last piece runs into the first.
    closed: bool,
}

/// The gaps between machining and a finish that are thinner than asked for.
#[derive(Default)]
pub(super) struct Walls {
    /// Each with the piece of the finish it is to.
    pub thin: Vec<(usize, Gap)>,
    /// Those not told from the gap opening out where the two meet.
    pub unsure: Vec<Gap>,
}

impl Taken<'_> {
    /// The walls from `machined` to this finish that are thinner than `least`.
    pub fn walls(&self, machined: &Prism, least: f64) -> Walls {
        let around = machined.bounds();
        let thinner = |gaps: Vec<Gap>| {
            (gaps.into_iter()).filter(move |(wall, ..)| *wall < least - CONTACT_FIT_MM)
        };
        let apart: Option<Vec<_>> = (self.pieces.iter().enumerate())
            .filter(|(_, piece)| near(piece.bounds, around, least))
            .map(|(index, piece)| Some((index, machined.gaps(&piece.prism, least)?)))
            .collect();
        if let Some(gaps) = apart {
            return Walls {
                thin: (gaps.into_iter())
                    .flat_map(|(index, gaps)| thinner(gaps).map(move |gap| (index, gap)))
                    .collect(),
                unsure: Vec::new(),
            };
        }
        // The two meet, and are one shape there. The rest of the edge can still
        // come near the machining (review run 1725): it is read piece by piece.
        let mut walls = Walls::default();
        for (index, piece) in self.pieces.iter().enumerate() {
            if !near(piece.bounds, around, least) {
                continue;
            }
            let piece = &piece.prism;
            let mut to = 0.0;
            while to < piece.height {
                let from = to;
                to += least / SLICES;
                // The last one takes what is left with it.
                if piece.height - to < least / SLICES {
                    to = piece.height;
                }
                let slice = piece.slice(from, to);
                if !near(slice.bounds(), around, least) {
                    continue;
                }
                let Some(gaps) = machined.gaps(&slice, least) else {
                    continue;
                };
                let Some(nearest) = (gaps.iter().copied()).min_by(|a, b| a.0.total_cmp(&b.0))
                else {
                    continue;
                };
                // Where the line across leans along the edge, a neighbouring
                // piece is nearer yet, unless the edge ends here.
                let lean = |(wall, start, end): &Gap| dot(sub(*end, *start), slice.axes[2]) / wall;
                let first = index == 0 && from <= 0.0;
                let last = index + 1 == self.pieces.len() && to >= piece.height;
                let across = |gap: &Gap| {
                    let lean = lean(gap);
                    let ends = !self.closed && (first && lean > 0.0 || last && lean < 0.0);
                    ends || lean.abs() <= LEANS[0]
                };
                if across(&nearest) {
                    // Not those along the edge from another side of the machining.
                    let gaps = thinner(gaps).filter(across);
                    walls.thin.extend(gaps.map(|gap| (index, gap)));
                } else if lean(&nearest).abs() < LEANS[1] {
                    walls.unsure.extend(thinner(gaps));
                }
            }
        }
        walls
    }
}

/// A face an edge of an extrusion is named by.
enum Face<'a> {
    /// An end across z: its height, and 1 or -1 for the way into the part.
    End { z: f64, inward: f64 },
    /// A side of the body or of a cut.
    Side(Side<'a>),
    /// The floor of a cut.
    Floor(&'a str),
}

struct Side<'a> {
    segments: &'a [ProgramProfileSegment],
    index: usize,
    /// The cut it is a side of; empty for the body.
    cut: &'a str,
    /// 1 when the material is on the left of the segments, -1 on the right.
    sense: f64,
    /// Its heights before the mirrors from operation `first` on.
    z: [f64; 2],
    first: usize,
}

fn side<'a>(
    segments: &'a [ProgramProfileSegment],
    name: &str,
    (cut, z, first): (&'a str, [f64; 2], usize),
) -> Option<Face<'a>> {
    let turn = ProgramProfileSegment::doubled_signed_area(segments).signum();
    Some(Face::Side(Side {
        segments,
        index: segments.iter().position(|segment| segment.name == name)?,
        cut,
        sense: if cut.is_empty() { turn } else { -turn },
        z,
        first,
    }))
}

fn face<'a>(part: &'a Part, name: &str) -> Option<Face<'a>> {
    let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        caps,
    } = &part.body
    else {
        return None;
    };
    if let Some(index) = caps.iter().position(|cap| cap == name) {
        let [z, other] = [index, 1 - index].map(|end| {
            let at = [0.0, 0.0, if end == 0 { 0.0 } else { *distance_mm }];
            part.bounds_after(0, (at, at)).0[2]
        });
        return Some(Face::End {
            z,
            inward: (other - z).signum(),
        });
    }
    let mut z = [distance_mm.min(0.0), distance_mm.max(0.0)];
    let Some((operation, wall)) = name.split_once('.') else {
        return side(segments, name, ("", z, 0));
    };
    for (index, step) in part.operations.iter().enumerate() {
        match step {
            ProgramOperation::Mirror(mirror) if mirror.axis == 2 => {
                z = [2.0 * mirror.center_mm - z[1], 2.0 * mirror.center_mm - z[0]];
            }
            ProgramOperation::Cut(cut) if cut.name == operation => {
                if wall == "start" || wall == "end" {
                    return Some(Face::Floor(&cut.name));
                }
                let floor = cut.depth_mm.map_or(z[0], |depth| (z[1] - depth).max(z[0]));
                return side(&cut.segments, wall, (&cut.name, [floor, z[1]], index + 1));
            }
            _ => {}
        }
    }
    None
}

/// The sine and cosine of the turn from `this` to `next` where they join.
fn turn(this: &ProgramProfileSegment, next: &ProgramProfileSegment) -> [f64; 2] {
    let (a, b) = (travel(this, 1.0), travel(next, 0.0));
    [cross2(a, b), dot2(a, b)]
}

/// Whether the kernel carries a finish on through a joint; `None` when that is
/// not certain.
fn smooth([sine, cosine]: [f64; 2]) -> Option<bool> {
    let over = sine.abs() - CORNER_SINE;
    if over > CORNER_SINE_UNSURE {
        return Some(false);
    }
    (cosine > 0.0 && over < -CORNER_SINE_UNSURE).then_some(true)
}

/// The outline `segments` with the corner after each side given finished;
/// `None` when that is not worked out.
fn eased(
    segments: &[ProgramProfileSegment],
    corners: &[(usize, &ProgramEdgeFillet)],
) -> Option<Vec<ProgramProfileSegment>> {
    let mut outline = segments.to_vec();
    let mut added = Vec::new();
    for (index, finish) in corners {
        let on_index = (index + 1) % segments.len();
        let (this, next) = (&segments[*index], &segments[on_index]);
        let [sine, cosine] = turn(this, next);
        if !this.is_line() || !next.is_line() || smooth([sine, cosine]) != Some(false) {
            return None;
        }
        let size = finish.radius_mm;
        let reach = match finish.kind {
            ProgramEdgeFinishKind::Chamfer => size,
            ProgramEdgeFinishKind::Fillet => size * (sine.abs().atan2(cosine) / 2.0).tan(),
        };
        let corner = this.end_mm;
        let (along, on) = (travel(this, 1.0), travel(next, 0.0));
        let from = [corner[0] - along[0] * reach, corner[1] - along[1] * reach];
        let to = [corner[0] + on[0] * reach, corner[1] + on[1] * reach];
        let mut side = ProgramProfileSegment::line("", from, to);
        if finish.kind == ProgramEdgeFinishKind::Fillet {
            let toward = size * sine.signum();
            side.arc = Some(ProgramArc {
                center_mm: [from[0] - along[1] * toward, from[1] + along[0] * toward],
                clockwise: sine < 0.0,
            });
        }
        outline[*index].end_mm = from;
        outline[on_index].start_mm = to;
        added.push((*index, side));
    }
    let kept = |(was, now): (&ProgramProfileSegment, &ProgramProfileSegment)| {
        let [was, now] = [was, now].map(|segment| sub2(segment.end_mm, segment.start_mm));
        was == now || dot2(was, now) > 0.0
    };
    if !segments.iter().zip(&outline).all(kept) {
        return None;
    }
    added.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
    for (index, side) in added {
        outline.insert(index + 1, side);
    }
    Some(outline)
}

/// A part with the finishes of its inner corners drawn into its outlines.
pub(crate) struct Drawn<'a> {
    pub part: Cow<'a, Part>,
    /// The finished inner corners not worked out, which stay sharp in `part`:
    /// the cut each is in, empty for the body, and its place in the profile.
    open: Vec<(&'a str, Point)>,
}

impl Drawn<'_> {
    pub fn open(&self, cut: &str) -> Vec<Point> {
        (self.open.iter())
            .filter(|(of, _)| *of == cut)
            .map(|(_, at)| *at)
            .collect()
    }

    pub fn all_open(&self) -> impl Iterator<Item = (&str, Point)> {
        self.open.iter().copied()
    }

    pub fn all_known(&self) -> bool {
        self.open.is_empty()
    }
}

/// The finished inner corners of one outline.
struct Inner<'a> {
    cut: &'a str,
    segments: &'a [ProgramProfileSegment],
    /// The side before each corner, and what finishes it.
    corners: Vec<(usize, &'a ProgramEdgeFillet)>,
    /// The edges they are named by, with the finish's place among the operations.
    edges: Vec<(usize, &'a [String; 2])>,
    known: bool,
}

fn inner_corners(part: &Part) -> Vec<Inner<'_>> {
    let mut all: Vec<Inner<'_>> = Vec::new();
    for (at, finish) in finishes(part) {
        for names in &finish.edges {
            // `a#2` is one piece of the side `a`, so maybe not the whole corner.
            let whole = names.each_ref().map(|name| {
                (name.rsplit_once('#'))
                    .filter(|(_, piece)| piece.bytes().all(|byte| byte.is_ascii_digit()))
                    .map_or(name.as_str(), |(side, _)| side)
            });
            let [Some(Face::Side(a)), Some(Face::Side(b))] = whole.map(|name| face(part, name))
            else {
                continue;
            };
            if a.cut != b.cut {
                continue;
            }
            let count = a.segments.len();
            let joints = match a.joint(&b) {
                Some((this, _)) => vec![this.index],
                // Two sides meet twice.
                None if count < 3 => (0..count).collect(),
                None => continue,
            };
            for joint in joints {
                let [sine, _] = turn(&a.segments[joint], &a.segments[(joint + 1) % count]);
                if sine * a.sense > CORNER_SINE_UNSURE - CORNER_SINE {
                    continue;
                }
                let index =
                    (all.iter().position(|inner| inner.cut == a.cut)).unwrap_or_else(|| {
                        all.push(Inner {
                            cut: a.cut,
                            segments: a.segments,
                            corners: Vec::new(),
                            edges: Vec::new(),
                            known: true,
                        });
                        all.len() - 1
                    });
                let inner = &mut all[index];
                inner.corners.push((joint, finish));
                inner.edges.push((at, names));
                inner.known &= count >= 3 && whole == names.each_ref().map(String::as_str);
            }
        }
    }
    all
}

pub(crate) fn drawn(part: &Part) -> Drawn<'_> {
    let mut drawn = Drawn {
        part: Cow::Borrowed(part),
        open: Vec::new(),
    };
    for inner in inner_corners(part) {
        let outline = (inner.known).then(|| eased(inner.segments, &inner.corners));
        let Some(outline) = outline.flatten() else {
            let at = |(index, _): &(usize, _)| (inner.cut, inner.segments[*index].end_mm);
            drawn.open.extend(inner.corners.iter().map(at));
            continue;
        };
        let part = drawn.part.to_mut();
        for (at, names) in inner.edges {
            if let ProgramOperation::Finish(finish) = &mut part.operations[at] {
                finish.edges.retain(|edge| edge != names);
            }
        }
        if inner.cut.is_empty() {
            if let ProgramPartBody::Extrusion { segments, .. } = &mut part.body {
                *segments = outline;
            }
            continue;
        }
        for operation in &mut part.operations {
            match operation {
                ProgramOperation::Cut(cut) if cut.name == inner.cut => {
                    cut.segments.clone_from(&outline);
                }
                _ => {}
            }
        }
    }
    drawn
}

/// What finishing an edge does to a part as [`drawn`] leaves it.
pub(crate) enum Effect<'a> {
    /// Takes material off, no further than the finish is wide under each of
    /// `faces`: `prisms` where that is worked out.
    Takes {
        faces: Vec<&'a str>,
        prisms: Option<Vec<Prism>>,
    },
    /// Leaves material along the floor of this cut.
    Floor(&'a str),
    /// Leaves material in the corner of an outline at this point of it: that of
    /// a cut, or of the body when empty.
    Corner(&'a str, Point),
    Unknown,
}

/// Each edge `part` has finished, with what that does.
pub(crate) fn effects(
    part: &Part,
) -> impl Iterator<Item = (&ProgramEdgeFillet, &[String; 2], Effect<'_>)> {
    finishes(part).flat_map(move |finish| {
        (finish.1.edges.iter()).map(move |names| (finish.1, names, effect(part, finish, names)))
    })
}

fn effect<'a>(
    part: &'a Part,
    finish: (usize, &ProgramEdgeFillet),
    names: &'a [String; 2],
) -> Effect<'a> {
    let takes = |faces| Effect::Takes {
        faces,
        prisms: edge(part, finish, names)
            .map(|pieces| pieces.into_iter().map(|(prism, _)| prism).collect()),
    };
    let [a, b] = names.each_ref().map(String::as_str);
    // Only what is joined on can stand up from an end of the body.
    let joined = || (part.booleans()).any(|boolean| boolean.kind == ProgramBooleanKind::Union);
    match (face(part, a), face(part, b)) {
        (Some(Face::End { .. }), Some(Face::Side(_))) => takes(vec![a]),
        (Some(Face::Side(_)), Some(Face::End { .. })) => takes(vec![b]),
        (Some(Face::End { .. }), None) if !joined() => takes(vec![a]),
        (None, Some(Face::End { .. })) if !joined() => takes(vec![b]),
        (Some(Face::Floor(floor)), Some(Face::Side(side)))
        | (Some(Face::Side(side)), Some(Face::Floor(floor)))
            if side.cut == floor =>
        {
            Effect::Floor(floor)
        }
        (Some(Face::Side(one)), Some(Face::Side(other))) => match one.joint(&other) {
            Some((this, next)) if turn(this.segment(), next.segment())[0] * this.sense > 0.0 => {
                takes(vec![a, b])
            }
            Some((this, _)) => Effect::Corner(one.cut, this.segment().end_mm),
            None => Effect::Unknown,
        },
        _ => Effect::Unknown,
    }
}

/// The sides one finish along an end or a floor runs over.
struct Run {
    segments: Vec<ProgramProfileSegment>,
    /// The turns before the first side and after the last one; none all round.
    ends: Option<[[f64; 2]; 2]>,
    /// The names of the sides and of the two they stop at.
    touched: Vec<String>,
}

impl Run {
    /// What each of the sides is called; one an earlier finish put in a corner
    /// has no name of its own.
    fn names(&self) -> Vec<String> {
        let first = usize::from(self.ends.is_some());
        let count = self.touched.len();
        (first..first + self.segments.len())
            .map(|index| {
                if self.touched[index].is_empty() {
                    format!("corner after {}", self.touched[(index + count - 1) % count])
                } else {
                    self.touched[index].clone()
                }
            })
            .collect()
    }
}

impl Side<'_> {
    fn segment(&self) -> &ProgramProfileSegment {
        &self.segments[self.index]
    }

    /// The two sides in their order along the outline, when they join.
    fn joint<'s>(&'s self, other: &'s Self) -> Option<(&'s Self, &'s Self)> {
        let count = self.segments.len();
        if count < 3 || self.cut != other.cut {
            None
        } else if (self.index + 1) % count == other.index {
            Some((self, other))
        } else if (other.index + 1) % count == self.index {
            Some((other, self))
        } else {
            None
        }
    }

    /// The outline as the finishes before operation `index` left its corners;
    /// `None` when one of them is not worked out.
    fn outline(&self, part: &Part, index: usize) -> Option<Vec<ProgramProfileSegment>> {
        let mut corners = Vec::new();
        for (_, finish, faces) in before(part, index) {
            let [Face::Side(a), Face::Side(b)] = faces else {
                continue;
            };
            if a.cut != self.cut || b.cut != self.cut {
                continue;
            }
            corners.push((a.joint(&b)?.0.index, finish));
        }
        eased(self.segments, &corners)
    }

    /// What a finish along this side, made as operation `index`, runs over.
    fn run(&self, part: &Part, index: usize) -> Option<Run> {
        let outline = self.outline(part, index)?;
        let count = outline.len();
        let named = (outline.iter()).position(|segment| segment.name == self.segment().name)?;
        let side = |steps: usize| &outline[(named + steps) % count];
        let joint = |steps: usize| turn(side(steps), side(steps + 1));
        let mut ahead = 0;
        while ahead < count && smooth(joint(ahead))? {
            ahead += 1;
        }
        if ahead == count {
            return Some(Run {
                touched: outline.iter().map(|side| side.name.clone()).collect(),
                segments: outline,
                ends: None,
            });
        }
        // Steps are counted on from the named side, so back is round the loop.
        let mut first = count;
        while smooth(joint(first - 1))? {
            first -= 1;
        }
        let last = count + ahead;
        Some(Run {
            segments: (first..=last).map(|steps| side(steps).clone()).collect(),
            ends: Some([joint(first - 1), joint(last)]),
            touched: (first - 1..=last + 1)
                .map(|steps| side(steps).name.clone())
                .collect(),
        })
    }

    /// `at` of the segments' plane on the finished part, and a direction there.
    fn carried(&self, part: &Part, at: Point, z: f64, along: Point) -> ([f64; 3], [f64; 3]) {
        let put = |at: Point| {
            let at = [at[0], at[1], z];
            part.bounds_after(self.first, (at, at)).0
        };
        let from = put(at);
        let to = put([at[0] + along[0], at[1] + along[1]]);
        (from, sub(to, from))
    }

    /// Along the edge with an end of the part at the height `z`.
    fn end_edge(
        &self,
        part: &Part,
        (z, inward, end): (f64, f64, &str),
        (index, finish): (usize, &ProgramEdgeFillet),
    ) -> Option<Vec<(Prism, String)>> {
        let reaches = self.z.iter().any(|own| {
            (self.carried(part, [0.0; 2], *own, [0.0; 2]).0[2] - z).abs() <= CONTACT_FIT_MM
        });
        if !reaches {
            return None;
        }
        let run = self.run(part, index)?;
        // Past an obtuse corner the finish runs on to the next side.
        let ends = run.ends.map_or([0.0; 2], |ends| {
            ends.map(|[sine, cosine]| {
                if sine * self.sense > CORNER_SINE {
                    (finish.radius_mm * cosine / sine.abs()).max(0.0)
                } else {
                    0.0
                }
            })
        });
        let mut points = profile_outline(&run.segments);
        points.extend(run.segments.last().map(|segment| segment.end_mm));
        let last = points.len() - 2;
        let cut = if self.cut.is_empty() { "" } else { "." };
        let names = (run.names().into_iter().zip(&run.segments)).flat_map(|(name, segment)| {
            let pieces = profile_outline(std::slice::from_ref(segment)).len();
            std::iter::repeat_n(format!("{end}/{}{cut}{name}", self.cut), pieces)
        });
        let pieces = points.windows(2).enumerate().map(|(index, pair)| {
            let step = sub2(pair[1], pair[0]);
            let size = step[0].hypot(step[1]);
            let along = [step[0] / size, step[1] / size];
            let into = [-along[1] * self.sense, along[0] * self.sense];
            let early = if index == 0 { ends[0] } else { 0.0 };
            let late = if index == last { ends[1] } else { 0.0 };
            let start = [pair[0][0] - along[0] * early, pair[0][1] - along[1] * early];
            let (origin, across) = self.carried(part, start, self.z[0], into);
            let (_, along) = self.carried(part, start, self.z[0], along);
            Prism {
                origin: [origin[0], origin[1], z],
                axes: [across, [0.0, 0.0, inward], along],
                height: early + size + late,
                section: section(finish, std::f64::consts::FRAC_PI_2),
            }
        });
        Some(pieces.zip(names).collect())
    }

    /// Along the edge with `other` of the same outline.
    fn upright(&self, part: &Part, other: &Self, finish: &ProgramEdgeFillet) -> Option<Vec<Prism>> {
        let (this, next) = self.joint(other)?;
        if !this.segment().is_line() || !next.segment().is_line() {
            return None;
        }
        let [sine, cosine] = turn(this.segment(), next.segment());
        let sine = sine * this.sense;
        if sine.abs() <= CORNER_SINE {
            return None;
        }
        if sine < 0.0 {
            // In an inner corner a finish adds material.
            return Some(Vec::new());
        }
        let segment = this.segment();
        let step = sub2(segment.start_mm, segment.end_mm);
        let size = step[0].hypot(step[1]);
        let back = [step[0] / size, step[1] / size];
        let into = [back[1] * this.sense, -back[0] * this.sense];
        let (origin, back) = this.carried(part, segment.end_mm, this.z[0], back);
        let (_, into) = this.carried(part, segment.end_mm, this.z[0], into);
        let top = this.carried(part, segment.end_mm, this.z[1], [0.0; 2]).0;
        let rise = sub(top, origin);
        Some(vec![Prism {
            origin,
            axes: [back, into, scale(rise, 1.0 / length(rise))],
            height: length(rise),
            section: section(finish, sine.atan2(-cosine)),
        }])
    }
}

/// What `finish` takes off a corner of `angle`, drawn from the corner with the
/// first face along x.
fn section(finish: &ProgramEdgeFillet, angle: f64) -> Rings {
    let size = finish.radius_mm;
    let mut ring = vec![[0.0; 2]];
    match finish.kind {
        ProgramEdgeFinishKind::Chamfer => {
            ring.extend([[size, 0.0], [size * angle.cos(), size * angle.sin()]]);
        }
        ProgramEdgeFinishKind::Fillet => {
            let foot = size / (angle / 2.0).tan();
            ring.extend((0..=ROUND_PIECES).map(|piece| {
                let turned =
                    (std::f64::consts::PI - angle) * f64::from(piece) / f64::from(ROUND_PIECES);
                let at = -std::f64::consts::FRAC_PI_2 - turned;
                [foot + size * at.cos(), size + size * at.sin()]
            }));
        }
    }
    vec![ring]
}

/// The finishes of `part` with their places among its operations.
fn finishes(part: &Part) -> impl Iterator<Item = (usize, &ProgramEdgeFillet)> {
    (part.operations.iter().enumerate()).filter_map(|(index, operation)| match operation {
        ProgramOperation::Finish(finish) => Some((index, finish)),
        _ => None,
    })
}

/// The edges finished before operation `index`, by the faces they are named
/// with.
fn before(
    part: &Part,
    index: usize,
) -> impl Iterator<Item = (usize, &ProgramEdgeFillet, [Face<'_>; 2])> {
    (finishes(part).take_while(move |(at, _)| *at < index)).flat_map(move |(at, finish)| {
        (finish.edges.iter()).filter_map(move |[a, b]| {
            let faces = [face(part, a)?, face(part, b)?];
            Some((at, finish, faces))
        })
    })
}

/// Whether an edge finished before operation `index` along an end or a floor
/// `across` the outline of `side` ran over one of the sides named `touched`.
/// The new edge then ends at that finish and runs on round it, off its own
/// two faces. `None` when that is not worked out.
fn runs_off(
    part: &Part,
    index: usize,
    side: &Side,
    across: impl Fn(&Face) -> bool,
    touched: &[String],
) -> Option<bool> {
    for (at, _, faces) in before(part, index) {
        let ((Face::Side(other), end) | (end, Face::Side(other))) = faces.into() else {
            continue;
        };
        if matches!(end, Face::Side(_)) || other.cut != side.cut || !across(&end) {
            continue;
        }
        let run = other.run(part, at)?;
        // The outermost two names are the sides it stopped at.
        let over = match run.ends {
            Some(_) => &run.touched[1..run.touched.len() - 1],
            None => &run.touched[..],
        };
        if (over.iter()).any(|name| !name.is_empty() && touched.contains(name)) {
            return Some(true);
        }
    }
    Some(false)
}

/// What `finish` takes along the edge between two faces, by the faces each
/// piece of it lies between.
fn edge(
    part: &Part,
    (index, finish): (usize, &ProgramEdgeFillet),
    names: &[String; 2],
) -> Option<Vec<(Prism, String)>> {
    let stays = |side: &Side, across: &dyn Fn(&Face) -> bool, touched: &[String]| {
        runs_off(part, index, side, across, touched).filter(|off| !off)
    };
    match (face(part, &names[0])?, face(part, &names[1])?) {
        (Face::End { z, inward }, Face::Side(side))
        | (Face::Side(side), Face::End { z, inward }) => {
            let same =
                |face: &Face| matches!(face, Face::End { inward: other, .. } if *other == inward);
            stays(&side, &same, &side.run(part, index)?.touched)?;
            let end = usize::from(matches!(face(part, &names[1])?, Face::End { .. }));
            side.end_edge(part, (z, inward, &names[end]), (index, finish))
        }
        (Face::Side(a), Face::Side(b)) => {
            let touched = [&a, &b].map(|side| side.segment().name.clone());
            stays(&a, &|_| true, &touched)?;
            let pieces = a.upright(part, &b, finish)?.into_iter();
            Some(pieces.map(|piece| (piece, names.join("/"))).collect())
        }
        // Along the floor of a cut a finish adds material.
        (Face::Floor(floor), Face::Side(side)) | (Face::Side(side), Face::Floor(floor))
            if side.cut == floor =>
        {
            let same = |face: &Face| matches!(face, Face::Floor(_));
            stays(&side, &same, &side.run(part, index)?.touched)?;
            Some(Vec::new())
        }
        _ => None,
    }
}

/// What each finished edge of `part` takes away, where that is worked out.
pub(super) fn taken(part: &Part) -> Vec<Taken<'_>> {
    finishes(part)
        .flat_map(|(index, finish)| {
            (finish.edges.iter()).map(move |names| ((index, finish), names))
        })
        .filter_map(|(finish, names)| {
            let pieces = edge(part, finish, names)?;
            let closed =
                (pieces.first().zip(pieces.last())).is_some_and(|((first, _), (last, _))| {
                    length(sub(last.end(true), first.origin)) <= CONTACT_FIT_MM
                });
            Some(Taken {
                name: &finish.1.name,
                closed,
                pieces: (pieces.into_iter())
                    .map(|(prism, edge)| Piece {
                        bounds: prism.bounds(),
                        prism,
                        edge,
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The finishes of `part` the walls are not all measured to: those named in
/// `unsure`, and those with an edge whose place is not worked out here, one
/// between a side and a curve, or one that runs on round an earlier finish.
pub(super) fn unmeasured<'a>(
    part: &'a Part,
    unsure: &BTreeSet<&str>,
) -> impl Iterator<Item = &'a ProgramEdgeFillet> {
    finishes(part)
        .filter(|finish| {
            unsure.contains(finish.1.name.as_str())
                || (finish.1.edges.iter()).any(|names| edge(part, *finish, names).is_none())
        })
        .map(|(_, finish)| finish)
}
