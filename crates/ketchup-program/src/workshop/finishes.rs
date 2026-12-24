//! What a part's chamfered and rounded edges take away, as prisms along those
//! edges, and the walls between them and machining. `Part::material_test`
//! leaves edge finishes out, so a wall read in it reaches the edge as it was
//! before its finish (review run 1723: 0.7 mm beside a bevel went unsaid).

use super::walls::Gap;
use super::{CORNER_SINE, PROBE_MM};
use crate::contact::polygon::{Point, Rings, contains, edges};
use crate::faces::profile_outline;
use crate::frame::closest_points;
use crate::model::{
    FULL_CIRCLE, Part, ProgramEdgeFillet, ProgramEdgeFinishKind, ProgramOperation, ProgramPartBody,
    ProgramProfileSegment, segment_label,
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

impl Side<'_> {
    fn segment(&self) -> &ProgramProfileSegment {
        &self.segments[self.index]
    }

    /// The sine and cosine of the turn to `next` at this segment's end, the
    /// sine positive where the material has a corner; `None` beside a curve.
    fn turn(&self, next: &ProgramProfileSegment) -> Option<[f64; 2]> {
        let this = self.segment();
        if !this.is_line() || !next.is_line() {
            return None;
        }
        let [a, b] = [this, next].map(|segment| {
            let step = sub2(segment.end_mm, segment.start_mm);
            let size = step[0].hypot(step[1]);
            [step[0] / size, step[1] / size]
        });
        Some([cross2(a, b) * self.sense, dot2(a, b)])
    }

    fn beside(&self, steps: usize) -> Self {
        Self {
            index: (self.index + steps) % self.segments.len(),
            ..*self
        }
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
        finish: &ProgramEdgeFillet,
    ) -> Option<Vec<Prism>> {
        let reaches = self.z.iter().any(|own| {
            (self.carried(part, [0.0; 2], *own, [0.0; 2]).0[2] - z).abs() <= CONTACT_FIT_MM
        });
        if !reaches {
            return None;
        }
        // Past an obtuse corner the finish runs on to the next side.
        let past = |turn: Option<[f64; 2]>| match turn {
            Some([sine, cosine]) if sine > CORNER_SINE => {
                (finish.radius_mm * cosine / sine).max(0.0)
            }
            _ => 0.0,
        };
        let before = self.beside(self.segments.len() - 1);
        let ends = [
            past(before.turn(self.segment())),
            past(self.turn(self.beside(1).segment())),
        ];
        // Both halves of a full circle are one face, finished all round.
        let drawn = if segment_label(self.segments, self.index) == FULL_CIRCLE {
            self.segments
        } else {
            std::slice::from_ref(self.segment())
        };
        let mut points = profile_outline(drawn);
        points.push(drawn[drawn.len() - 1].end_mm);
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
        let count = self.segments.len();
        let (this, next) = if (self.index + 1) % count == other.index {
            (self, other)
        } else if (other.index + 1) % count == self.index {
            (other, self)
        } else {
            return None;
        };
        let [sine, cosine] = this.turn(next.segment())?;
        if count < 3 || sine.abs() <= CORNER_SINE {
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

fn edge(part: &Part, finish: &ProgramEdgeFillet, names: &[String; 2]) -> Option<Vec<Prism>> {
    match (face(part, &names[0])?, face(part, &names[1])?) {
        (Face::End { z, inward }, Face::Side(side))
        | (Face::Side(side), Face::End { z, inward }) => side.end_edge(part, (z, inward), finish),
        (Face::Side(a), Face::Side(b)) if a.cut == b.cut => a.upright(part, &b, finish),
        // Along the floor of a cut a finish adds material.
        (Face::Floor(floor), Face::Side(side)) | (Face::Side(side), Face::Floor(floor))
            if side.cut == floor =>
        {
            Some(Vec::new())
        }
        _ => None,
    }
}

/// What each finished edge of `part` takes away, where that is worked out.
pub(super) fn taken(part: &Part) -> Vec<Taken<'_>> {
    (part.finishes())
        .flat_map(|finish| finish.edges.iter().map(move |names| (finish, names)))
        .filter_map(|(finish, names)| {
            let pieces = edge(part, finish, names)?.into_iter();
            Some(Taken {
                name: &finish.name,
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

/// The finishes of `part` with an edge whose place is not worked out here, as
/// one between a side and a curve.
pub(super) fn unplaced(part: &Part) -> impl Iterator<Item = &ProgramEdgeFillet> {
    (part.finishes())
        .filter(|finish| (finish.edges.iter()).any(|names| edge(part, finish, names).is_none()))
}
