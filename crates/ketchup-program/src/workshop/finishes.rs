//! What a part's chamfered and rounded edges take away, as prisms along those
//! edges, and the walls between them and machining. `Part::material_test`
//! leaves edge finishes out, so a wall read in it reaches the edge as it was
//! before its finish (review run 1723: 0.7 mm beside a bevel went unsaid).
//!
//! The exact kernel carries a finish on through every smooth joint of an edge,
//! so one named side of a rounded outline is finished all round (review run
//! 1724). A corner is also smooth once an earlier finish has rounded it.

use super::walls::Gap;
use super::{CORNER_SINE, PROBE_MM, travel};
use crate::contact::polygon::{Point, Rings, contains, edges};
use crate::faces::profile_outline;
use crate::frame::closest_points;
use crate::model::{
    Part, ProgramArc, ProgramEdgeFillet, ProgramEdgeFinishKind, ProgramOperation, ProgramPartBody,
    ProgramProfileSegment,
};
use ketchup_geometry::linalg::{
    add, cross2, dot, dot2, length, nearest_point_on_segment2, point_segment_distance2, scale, sub,
    sub2,
};
use ketchup_model::tolerance::CONTACT_FIT_MM;

/// Straight pieces a rounded edge's section is drawn with: 0.003 mm off at a
/// radius of 10 mm.
// not a tolerance: a sampling count.
const ROUND_PIECES: u32 = 32;
/// How near `CORNER_SINE` a turn is not told from a smooth joint.
// not a tolerance: the kernel's limit was measured between 5.7 and 5.8 degrees.
const CORNER_SINE_UNSURE: f64 = 0.002;

/// A section drawn along `axes[0]` and `axes[1]` and pulled along `axes[2]`.
pub(super) struct Prism {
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

/// What one finished edge takes away: a prism for each straight piece of it.
pub(super) struct Taken<'a> {
    pub name: &'a str,
    pieces: Vec<(Prism, [[f64; 3]; 2])>,
}

impl Taken<'_> {
    /// The walls from `machined` to this finish that are thinner than `least`;
    /// none when the two meet and are one shape.
    pub fn walls(&self, machined: &Prism, least: f64) -> Vec<Gap> {
        let around = machined.bounds();
        let mut walls = Vec::new();
        for (piece, bounds) in &self.pieces {
            let near = (0..3).all(|i| {
                bounds[0][i] - around[1][i] < least && around[0][i] - bounds[1][i] < least
            });
            if !near {
                continue;
            }
            let (ours, theirs) = (machined.sides(), piece.sides());
            if ours.iter().any(|side| piece.holds(*side))
                || theirs.iter().any(|side| machined.holds(*side))
            {
                return Vec::new();
            }
            // Two solids apart are nearest at a corner of one or at two sides.
            let pairs = (machined.corners().into_iter())
                .map(|corner| (corner, piece.nearest(corner)))
                .chain(
                    (piece.corners().into_iter()).map(|corner| (machined.nearest(corner), corner)),
                )
                .chain(ours.iter().flat_map(|a| {
                    (theirs.iter()).map(move |b| closest_points(a.0, a.1, b.0, b.1))
                }));
            for (from, to) in pairs {
                let wall = length(sub(to, from));
                if wall <= PROBE_MM {
                    return Vec::new();
                }
                if wall < least - CONTACT_FIT_MM {
                    walls.push((wall, from, to));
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

/// The sides one finish along an end or a floor runs over.
struct Run {
    segments: Vec<ProgramProfileSegment>,
    /// The turns before the first side and after the last one; none all round.
    ends: Option<[[f64; 2]; 2]>,
    /// The names of the sides and of the two they stop at.
    touched: Vec<String>,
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
        let mut outline = self.segments.to_vec();
        let mut corners = Vec::new();
        for (_, finish, faces) in before(part, index) {
            let [Face::Side(a), Face::Side(b)] = faces else {
                continue;
            };
            if a.cut != self.cut || b.cut != self.cut {
                continue;
            }
            let (this, next) = a.joint(&b)?;
            let [sine, cosine] = turn(this.segment(), next.segment());
            if !this.segment().is_line()
                || !next.segment().is_line()
                || smooth([sine, cosine]) != Some(false)
            {
                return None;
            }
            let size = finish.radius_mm;
            let reach = match finish.kind {
                ProgramEdgeFinishKind::Chamfer => size,
                ProgramEdgeFinishKind::Fillet => size * (sine.abs().atan2(cosine) / 2.0).tan(),
            };
            let corner = this.segment().end_mm;
            let (along, on) = (travel(this.segment(), 1.0), travel(next.segment(), 0.0));
            let from = [corner[0] - along[0] * reach, corner[1] - along[1] * reach];
            let to = [corner[0] + on[0] * reach, corner[1] + on[1] * reach];
            let mut eased = ProgramProfileSegment::line("", from, to);
            if finish.kind == ProgramEdgeFinishKind::Fillet {
                let toward = size * sine.signum();
                eased.arc = Some(ProgramArc {
                    center_mm: [from[0] - along[1] * toward, from[1] + along[0] * toward],
                    clockwise: sine < 0.0,
                });
            }
            outline[this.index].end_mm = from;
            outline[next.index].start_mm = to;
            corners.push((this.index, eased));
        }
        let kept = |(was, now): (&ProgramProfileSegment, &ProgramProfileSegment)| {
            let [was, now] = [was, now].map(|segment| sub2(segment.end_mm, segment.start_mm));
            was == now || dot2(was, now) > 0.0
        };
        if !self.segments.iter().zip(&outline).all(kept) {
            return None;
        }
        corners.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
        for (index, eased) in corners {
            outline.insert(index + 1, eased);
        }
        Some(outline)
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
        (z, inward): (f64, f64),
        (index, finish): (usize, &ProgramEdgeFillet),
    ) -> Option<Vec<Prism>> {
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
        Some(pieces.collect())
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

fn edge(
    part: &Part,
    (index, finish): (usize, &ProgramEdgeFillet),
    names: &[String; 2],
) -> Option<Vec<Prism>> {
    let stays = |side: &Side, across: &dyn Fn(&Face) -> bool, touched: &[String]| {
        runs_off(part, index, side, across, touched).filter(|off| !off)
    };
    match (face(part, &names[0])?, face(part, &names[1])?) {
        (Face::End { z, inward }, Face::Side(side))
        | (Face::Side(side), Face::End { z, inward }) => {
            let same =
                |face: &Face| matches!(face, Face::End { inward: other, .. } if *other == inward);
            stays(&side, &same, &side.run(part, index)?.touched)?;
            side.end_edge(part, (z, inward), (index, finish))
        }
        (Face::Side(a), Face::Side(b)) => {
            let touched = [&a, &b].map(|side| side.segment().name.clone());
            stays(&a, &|_| true, &touched)?;
            a.upright(part, &b, finish)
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
            let pieces = edge(part, finish, names)?.into_iter();
            Some(Taken {
                name: &finish.1.name,
                pieces: pieces
                    .map(|prism| {
                        let bounds = prism.bounds();
                        (prism, bounds)
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The finishes of `part` with an edge whose place is not worked out here: one
/// between a side and a curve, or one that runs on round an earlier finish.
pub(super) fn unplaced(part: &Part) -> impl Iterator<Item = &ProgramEdgeFillet> {
    finishes(part)
        .filter(|finish| (finish.1.edges.iter()).any(|names| edge(part, *finish, names).is_none()))
        .map(|(_, finish)| finish)
}
