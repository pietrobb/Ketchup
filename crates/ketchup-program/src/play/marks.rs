//! Where the room between two parts can change across a wall: beside the planes
//! and corners of both solids and in the middle of their round faces. Between
//! those the distance of two flat faces is linear, so a rib on a part of a wall
//! is not passed by (capability review 1946). Where that does not hold, as for
//! two round faces that are not concentric, it is said.

use crate::faces::profile_outline;
use crate::model::{Part, ProgramOperation, ProgramPartBody, ProgramProfileSegment};
use crate::relations::GAP_LIMIT_MM;
use crate::workshop::{Effect, effects};
use ketchup_geometry::linalg::{add, cross, dot, length, scale, sub};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};

type Point = [f64; 3];

/// How far beside a corner the solids are sampled: past what counts as contact.
const BESIDE_MM: f64 = 2.0 * CONTACT_FIT_MM;

/// Stations across one axis; more are left out and said to be.
// not a tolerance: a bound of the work.
const MOST_STATIONS: usize = 48;

/// Further than any part reaches: a cut through all of it has no end.
// not a tolerance: stands for no end.
const FAR_MM: f64 = 1.0e5;

/// A round face: a line along its axis, the centres of its ends and its radii.
struct Round {
    axis: [Point; 2],
    centres: Vec<Point>,
    radii: Vec<f64>,
}

/// One face, or a few that lie together, of what an operation made. All of it is
/// held as points, so that a mirror or the frame of a tool carries it on.
struct Face {
    /// The operation it is of; the sides of one outline meet only at corners.
    feature: usize,
    corners: Vec<Point>,
    /// A point of each plane and one off it along its normal.
    planes: Vec<[Point; 2]>,
    round: Option<Round>,
    freeform: bool,
    /// Points whose box holds the face.
    reach: Vec<Point>,
}

impl Face {
    fn carry(&mut self, to: &dyn Fn(Point) -> Point) {
        let round = self.round.iter_mut();
        let of_round = round.flat_map(|round| round.axis.iter_mut().chain(&mut round.centres));
        (self.corners.iter_mut())
            .chain(self.planes.iter_mut().flatten())
            .chain(&mut self.reach)
            .chain(of_round)
            .for_each(|point| *point = to(*point));
    }

    /// Whether the box of the face along `axes` reaches into `region`.
    fn reaches(&self, axes: &[Point; 3], region: &[[f64; 2]; 3]) -> bool {
        axes.iter().zip(region).all(|(axis, [low, high])| {
            let along = || self.reach.iter().map(|at| dot(*at, *axis));
            along().fold(f64::INFINITY, f64::min) < high - CONTACT_FIT_MM
                && along().fold(f64::NEG_INFINITY, f64::max) > low + CONTACT_FIT_MM
        })
    }
}

/// A finished edge: how wide, between which faces, and what that does.
type Finished<'a> = (f64, &'a [String; 2], Effect<'a>);

/// The faces of a part where [`Part::solid_test`] follows it, in the world.
pub(super) struct Marks(Vec<Face>);

impl Marks {
    pub(super) fn new(part: &Part) -> Self {
        let mut faces = Vec::new();
        let finished: Vec<Finished<'_>> = effects(part)
            .map(|(finish, names, effect)| (finish.radius_mm, names, effect))
            .collect();
        collect(part, Some(&finished), &mut 0, &mut faces);
        for face in &mut faces {
            face.carry(&|at| part.to_world(at));
        }
        Self(faces)
    }

    /// Where along `axes[across]` a line in `region` can go in or out of the
    /// part, in order; `None` where that is not the same all over a face.
    fn levels(&self, axes: &[Point; 3], region: &[[f64; 2]; 3], across: usize) -> Option<Vec<f64>> {
        let axis = axes[across];
        let region = region.map(|[low, high]| [low - BESIDE_MM, high + BESIDE_MM]);
        let mut levels = Vec::new();
        for face in self.0.iter().filter(|face| face.reaches(axes, &region)) {
            if face.freeform {
                return None;
            }
            if let Some(round) = &face.round {
                // A bore along the line is passed beside or gone through.
                if round.radii.len() != 1 || !parallel(sub(round.axis[1], round.axis[0]), axis) {
                    return None;
                }
                levels.extend(round.centres.iter().map(|centre| dot(*centre, axis)));
            }
            for [from, to] in &face.planes {
                let normal = sub(*to, *from);
                if parallel(normal, axis) {
                    levels.push(dot(*from, axis));
                } else if dot(normal, axis).abs() > ROUNDING * length(normal) {
                    return None;
                }
            }
        }
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|next, last| *next - *last <= ROUNDING);
        Some(levels)
    }
}

/// Where to look for walls along one axis of a piece.
pub(super) struct Stations {
    /// Along each of the two other axes.
    pub(super) at: [Vec<f64>; 2],
    /// Whether no wall between them can be nearer than on them.
    pub(super) whole: bool,
    /// Where along the axis the faces of the host and of the guest lie, if each
    /// is flat across it.
    pub(super) levels: [Option<Vec<f64>>; 2],
}

/// The stations for the walls of `host` around `guest` along `axes[across]`,
/// over the shared region `spans`.
pub(super) fn stations(
    host: &Marks,
    guest: &Marks,
    axes: &[Point; 3],
    spans: &[[f64; 2]; 3],
    across: usize,
) -> Stations {
    let others = [(across + 1) % 3, (across + 2) % 3];
    let mut walls = *spans;
    walls[across][0] -= GAP_LIMIT_MM;
    walls[across][1] += GAP_LIMIT_MM;
    let near = |marks: &'_ Marks, region: [[f64; 2]; 3]| -> Vec<usize> {
        (0..marks.0.len())
            .filter(|face| marks.0[*face].reaches(axes, &region))
            .collect()
    };
    let sides = [(host, near(host, walls)), (guest, near(guest, *spans))].map(|(marks, near)| {
        near.into_iter()
            .map(|face| &marks.0[face])
            .collect::<Vec<_>>()
    });
    let mut whole = follows(&sides, axes, others);
    let at = others.map(|axis| {
        let [low, high] = spans[axis];
        let end = BESIDE_MM.min((high - low) / 4.0);
        let mut at = vec![(low + high) / 2.0, low + end, high - end];
        let inside = |mm: &f64| (low + end..=high - end).contains(mm);
        for face in sides.iter().flatten() {
            let corners = face.corners.iter().map(|corner| dot(*corner, axes[axis]));
            let planes = (face.planes.iter())
                .filter(|[from, to]| parallel(sub(*to, *from), axes[axis]))
                .map(|[from, _]| dot(*from, axes[axis]));
            // Seen along its own axis a round face has no rim.
            let round = (face.round.as_ref())
                .filter(|round| !parallel(sub(round.axis[1], round.axis[0]), axes[axis]));
            let rims = round.iter().flat_map(|round| {
                (round.centres.iter())
                    .flat_map(|centre| round.radii.iter().map(move |radius| (centre, radius)))
                    .flat_map(|(centre, radius)| [-1.0, 1.0].map(|side| (centre, side * radius)))
                    .map(|(centre, aside)| dot(*centre, axes[axis]) + aside)
            });
            let beside = (corners.chain(planes).chain(rims))
                .filter(|mark| (low + CONTACT_FIT_MM..=high - CONTACT_FIT_MM).contains(mark))
                .flat_map(|mark| [mark - BESIDE_MM, mark + BESIDE_MM]);
            at.extend(beside.filter(inside));
            let middles = round.iter().flat_map(|round| &round.centres);
            at.extend(
                middles
                    .map(|centre| dot(*centre, axes[axis]))
                    .filter(inside),
            );
        }
        at.sort_by(f64::total_cmp);
        at.dedup_by(|next, last| *next - *last <= ROUNDING);
        whole &= at.len() <= MOST_STATIONS;
        at.truncate(MOST_STATIONS);
        at
    });
    let levels = [(host, &walls), (guest, spans)];
    Stations {
        at,
        whole,
        levels: levels.map(|(marks, region)| marks.levels(axes, region, across)),
    }
}

/// Whether the least distance of the faces, of the host and of the guest, lies
/// on a station: every edge runs along an axis as seen along the walls, and what
/// is sloped or round meets no other such face but at its own corners.
fn follows(sides: &[Vec<&Face>; 2], axes: &[Point; 3], others: [usize; 2]) -> bool {
    let sloped = |face: &Face| {
        (face.planes.iter())
            .any(|[from, to]| !axes.iter().any(|axis| parallel(sub(*to, *from), *axis)))
    };
    let turned = |face: &Face| {
        face.planes.iter().any(|[from, to]| {
            let normal = sub(*to, *from);
            others
                .iter()
                .all(|axis| dot(normal, axes[*axis]).abs() > ROUNDING)
        })
    };
    let all = || sides.iter().flatten();
    if all().any(|face| face.freeform || turned(face)) {
        return false;
    }
    let rounds: Vec<&Round> = all().filter_map(|face| face.round.as_ref()).collect();
    let along = |round: &Round| {
        let axis = sub(round.axis[1], round.axis[0]);
        axes.iter().any(|one| parallel(axis, *one))
    };
    if !rounds.iter().all(|round| along(round)) {
        return false;
    }
    let bent =
        |side: usize| (sides[side].iter()).filter(|face| face.round.is_some() || sloped(face));
    // Round against sloped or round of the other part.
    let across_parts = bent(0).all(|a| {
        bent(1).all(|b| match (&a.round, &b.round) {
            (Some(a), Some(b)) => concentric(a, b),
            (None, None) => true,
            _ => false,
        })
    });
    // Two operations of one part, whose faces may meet anywhere.
    let within = (0..2).all(|side| {
        bent(side).all(|a| {
            bent(side).all(|b| {
                a.feature == b.feature
                    || (a.round.as_ref().zip(b.round.as_ref()))
                        .is_some_and(|(a, b)| concentric(a, b))
            })
        })
    });
    across_parts && within
}

/// Whether two directions, of any length but none, are parallel.
fn parallel(a: Point, b: Point) -> bool {
    length(cross(a, b)) <= ROUNDING * length(a) * length(b)
}

fn concentric(a: &Round, b: &Round) -> bool {
    let [along, other] = [a, b].map(|round| sub(round.axis[1], round.axis[0]));
    let apart = sub(b.axis[0], a.axis[0]);
    parallel(along, other) && length(cross(apart, along)) <= CONTACT_FIT_MM * length(along)
}

/// The faces of `part` in its own frame, as its operations leave them. What an
/// edge `finished` leaves in a corner is not followed; of a tool, whose finishes
/// are not looked into, nothing is where it has any.
fn collect(
    part: &Part,
    finished: Option<&[Finished<'_>]>,
    feature: &mut usize,
    faces: &mut Vec<Face>,
) {
    let first = faces.len();
    let (min, max) = part.body_bounds();
    let mut top = max[2];
    let mut bottom = min[2];
    let walls = part
        .operations
        .iter()
        .find_map(|operation| match operation {
            ProgramOperation::Shell(shell) => Some(shell.thickness_mm),
            _ => None,
        });
    match &part.body {
        ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } => {
            let (profile, span, _) = part.pulled_profile(segments, *distance_mm, caps);
            [bottom, top] = [span[0].min(span[1]), span[0].max(span[1])];
            outline(
                &profile,
                [bottom, top],
                [bottom, top],
                walls,
                *feature,
                faces,
            );
        }
        ProgramPartBody::Revolve {
            segments,
            axis_start_mm: start,
            axis_end_mm: end,
            angle_degrees,
        } if *angle_degrees >= 360.0 => {
            let axis = [[start[0], start[1], 0.0], [end[0], end[1], 0.0]];
            revolved(segments, axis, (min, max), *feature, faces);
            // As the solid test has it for a body without a flat top.
            [bottom, top] = [0.0; 2];
        }
        // Not followed: only its box is known.
        _ => faces.push(block(corners_of(min, max), *feature)),
    }
    let finished_edges = finished.unwrap_or_default();
    let in_pocket = |names: &[String; 2], id: &str| {
        (names.iter()).any(|name| name.split_once('.').is_some_and(|(of, _)| of == id))
    };
    let of_a_pocket =
        |names: &[String; 2]| (part.pockets()).any(|pocket| in_pocket(names, &pocket.id));
    for (_, names, effect) in finished_edges {
        match effect {
            Effect::Corner("", at) => {
                if let ProgramPartBody::Extrusion { segments, .. } = &part.body {
                    faces.push(corner(segments, *at, [bottom, top], *feature));
                }
            }
            Effect::Unknown if !of_a_pocket(names) => {
                faces.push(unfollowed(corners_of(min, max).to_vec(), *feature));
            }
            _ => {}
        }
    }
    for operation in &part.operations {
        *feature += 1;
        match operation {
            ProgramOperation::Mirror(mirror) => {
                for face in &mut faces[first..] {
                    face.carry(&|mut at| {
                        at[mirror.axis] = 2.0 * mirror.center_mm - at[mirror.axis];
                        at
                    });
                }
                if mirror.axis == 2 {
                    [bottom, top] = [top, bottom].map(|z| 2.0 * mirror.center_mm - z);
                }
            }
            ProgramOperation::Cut(cut) => {
                let floor = cut.depth_mm.map_or(-FAR_MM, |depth| top - depth);
                let span = [floor, FAR_MM];
                outline(&cut.segments, span, [floor, floor], None, *feature, faces);
                for (size, _, effect) in finished_edges {
                    match effect {
                        Effect::Corner(of, at) if *of == cut.name => {
                            faces.push(corner(&cut.segments, *at, span, *feature));
                        }
                        Effect::Floor(of) if *of == cut.name => {
                            let points = profile_outline(&cut.segments);
                            let points = (points.iter())
                                .flat_map(|at| [floor, floor + size].map(|z| [at[0], at[1], z]));
                            faces.push(unfollowed(points.collect(), *feature));
                        }
                        _ => {}
                    }
                }
            }
            ProgramOperation::Pocket(pocket) => {
                faces.push(block(pocket.corners(), *feature));
                let unknown = |(_, names, effect): &Finished<'_>| {
                    matches!(effect, Effect::Unknown) && in_pocket(names, &pocket.id)
                };
                if finished_edges.iter().any(unknown) {
                    faces.push(unfollowed(pocket.corners().to_vec(), *feature));
                }
            }
            ProgramOperation::Hole(hole) => {
                let inward = scale(hole.inward, 1.0 / length(hole.inward));
                let depth = if hole.through { FAR_MM } else { hole.depth_mm };
                let end = add(hole.entry_mm, scale(inward, depth));
                let radius = hole.diameter_mm / 2.0;
                let ends = [hole.entry_mm, end];
                faces.push(Face {
                    feature: *feature,
                    corners: Vec::new(),
                    planes: if hole.through {
                        Vec::new()
                    } else {
                        vec![[end, add(end, inward)]]
                    },
                    round: Some(Round {
                        axis: [hole.entry_mm, add(hole.entry_mm, inward)],
                        centres: vec![hole.entry_mm],
                        radii: vec![radius],
                    }),
                    freeform: false,
                    reach: (ends.iter())
                        .flat_map(|at| corners_of(at.map(|v| v - radius), at.map(|v| v + radius)))
                        .collect(),
                });
            }
            ProgramOperation::Boolean(boolean) => {
                let from = faces.len();
                collect(&boolean.tool, None, feature, faces);
                for face in &mut faces[from..] {
                    face.carry(&|at| part.to_local(boolean.tool.to_world(at)));
                }
            }
            ProgramOperation::Shell(_)
            | ProgramOperation::FaceOffset(_)
            | ProgramOperation::Finish(_) => {}
        }
    }
    if finished.is_none() && effects(part).next().is_some() {
        let (min, max) = part.local_bounds();
        faces.push(unfollowed(corners_of(min, max).to_vec(), *feature));
    }
}

/// A face somewhere in the box of `reach` whose place is not worked out.
fn unfollowed(reach: Vec<Point>, feature: usize) -> Face {
    Face {
        feature,
        corners: Vec::new(),
        planes: Vec::new(),
        round: None,
        freeform: true,
        reach,
    }
}

/// What is left in the corner `at` of an outline, no further than its two sides go.
fn corner(
    segments: &[ProgramProfileSegment],
    at: [f64; 2],
    span: [f64; 2],
    feature: usize,
) -> Face {
    let reach = (segments.iter())
        .filter(|segment| segment.start_mm == at || segment.end_mm == at)
        .flat_map(|segment| {
            let mut points = profile_outline(std::slice::from_ref(segment));
            points.push(segment.end_mm);
            points
        })
        .flat_map(|at| span.map(|z| [at[0], at[1], z]))
        .collect();
    unfollowed(reach, feature)
}

fn corners_of(min: Point, max: Point) -> [Point; 8] {
    std::array::from_fn(|corner| {
        std::array::from_fn(|i| if corner >> i & 1 == 0 { min[i] } else { max[i] })
    })
}

/// A box by its corners, each bit of the index one side of it.
fn block(corners: [Point; 8], feature: usize) -> Face {
    let planes = [1, 2, 4].into_iter().flat_map(|bit| {
        let normal = sub(corners[bit], corners[0]);
        [0, bit].map(|at| [corners[at], add(corners[at], normal)])
    });
    Face {
        feature,
        planes: planes.collect(),
        reach: corners.to_vec(),
        corners: corners.to_vec(),
        round: None,
        freeform: false,
    }
}

/// The sides of an outline along z over `span` and its flat ends at `ends`,
/// with the walls of a shell of them.
fn outline(
    segments: &[ProgramProfileSegment],
    span: [f64; 2],
    ends: [f64; 2],
    walls: Option<f64>,
    feature: usize,
    faces: &mut Vec<Face>,
) {
    let inner = |at: Point| {
        let walls = walls.into_iter().flat_map(|mm| [mm, -mm]);
        std::iter::once(at).chain(walls.map(move |mm| at.map(|v| v + mm)))
    };
    let high = |at: [f64; 2]| span.map(|z| [at[0], at[1], z]);
    let mut all = Vec::new();
    for segment in segments {
        let mut points = profile_outline(std::slice::from_ref(segment));
        points.push(segment.end_mm);
        points.extend(segment.bezier.into_iter().flatten());
        all.extend_from_slice(&points);
        let (start, end) = (segment.start_mm, segment.end_mm);
        let straight = segment.arc.is_none() && segment.bezier.is_none();
        let normal = [end[1] - start[1], start[0] - end[0], 0.0];
        faces.push(Face {
            feature,
            corners: ([start, end].into_iter().flat_map(high))
                .flat_map(inner)
                .collect(),
            planes: if straight {
                let from = [start[0], start[1], 0.0];
                vec![[from, add(from, normal)]]
            } else {
                Vec::new()
            },
            round: segment.arc.map(|arc| {
                let [x, y] = arc.center_mm;
                let radius = (start[0] - x).hypot(start[1] - y);
                let walls = walls.into_iter().flat_map(|mm| [radius + mm, radius - mm]);
                Round {
                    axis: [[x, y, 0.0], [x, y, 1.0]],
                    centres: vec![[x, y, span[0]]],
                    radii: std::iter::once(radius).chain(walls).collect(),
                }
            }),
            freeform: segment.bezier.is_some(),
            reach: points.into_iter().flat_map(high).flat_map(inner).collect(),
        });
    }
    faces.push(Face {
        feature,
        corners: Vec::new(),
        planes: (ends.into_iter())
            .flat_map(|z| inner([0.0, 0.0, z]))
            .map(|at| [at, [at[0], at[1], at[2] + 1.0]])
            .collect(),
        round: None,
        freeform: false,
        reach: (all.into_iter())
            .flat_map(|at| ends.map(|z| [at[0], at[1], z]))
            .flat_map(inner)
            .collect(),
    });
}

/// The faces of a profile fully turned about `axis`, each in the box `bounds`.
fn revolved(
    segments: &[ProgramProfileSegment],
    axis: [Point; 2],
    (min, max): (Point, Point),
    feature: usize,
    faces: &mut Vec<Face>,
) {
    let along = sub(axis[1], axis[0]);
    let along = scale(along, 1.0 / length(along));
    for segment in segments {
        let ends = [segment.start_mm, segment.end_mm].map(|at| {
            let from = sub([at[0], at[1], 0.0], axis[0]);
            let foot = add(axis[0], scale(along, dot(from, along)));
            (foot, length(sub([at[0], at[1], 0.0], foot)))
        });
        faces.push(Face {
            feature,
            corners: Vec::new(),
            planes: ends.map(|(foot, _)| [foot, add(foot, along)]).to_vec(),
            round: Some(Round {
                axis,
                centres: vec![ends[0].0],
                radii: ends.map(|(_, radius)| radius).to_vec(),
            }),
            freeform: segment.arc.is_some() || segment.bezier.is_some(),
            reach: corners_of(min, max).to_vec(),
        });
    }
}
