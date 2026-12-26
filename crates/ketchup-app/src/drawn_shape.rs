//! Push/Pull of a closed shape drawn on a face of a part. Pushed into the part
//! it mills a pocket of that shape. It works on any planar face of any part,
//! rotated or not, and the shape may run off the face. On a program part the
//! edit is written into the program as `pocket_shape()`, and pulling out writes
//! a `boss()`, so the program keeps owning the part; on any other part the
//! pocket is added to the part's definition as a tool prism and a cut, so every
//! copy of a component changes, while pulling out leaves a part of its own.
//! The drawn shape is used up in the same Undo step.
use super::*;
use crate::app::new_outline::ShapeRefusal;
use crate::program_evaluation::Lookup;
use crate::program_transform::PlannedProgramEdit;
use ketchup_geometry::linalg::{dot, dot2};
use ketchup_model::document::{
    Occurrence, RuleProgramSource, TipReplacementProposalError, is_valid_spatial_sweep_path,
};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::sweep_placement::SweepPlacement;
use ketchup_model::tolerance::{APPROXIMATION, ROUNDING};
use ketchup_program::source_edit::{
    append_lines, number_literal, point_literal, quote, written, written_point,
};
use overlap::{FlatShape, shared_area};

mod overlap;

/// Distance within which the drawn shape counts as lying on a face.
const ON_FACE_MM: f64 = APPROXIMATION;

/// Any closed profile can cut or pocket a solid; the exact evaluator decides
/// whether the result is valid.
pub(crate) fn is_closed_profile(segments: &[ProfileSegment], closed: bool) -> bool {
    closed && !segments.is_empty()
}

/// How a drawn-shape Push/Pull changes the document.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum DrawnShapeChange {
    /// A line appended to the program that owns the part, and the commands
    /// that remove the drawn shape once it is used.
    Program {
        source: RuleProgramSource,
        consumed: Vec<CanonicalCommand>,
    },
    /// Features added to the part's definition, removing the drawn shape.
    Definition {
        definition_id: DefinitionId,
        batch: CommandBatch,
    },
}

/// A Push/Pull made from a drawn shape.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DrawnShapeEdit {
    pub change: DrawnShapeChange,
    pub part: String,
    pub kind: DrawnShapeKind,
    pub amount_mm: f64,
    /// Other parts the shape lies on, which one cut leaves as they are.
    pub left_uncut: Vec<String>,
}

impl DrawnShapeEdit {
    /// What the status line says of the edit, the parts it leaves uncut included.
    fn digest(&self, catalog: &LocaleCatalog, committed: bool) -> String {
        let said = catalog.format(
            self.kind.digest_key(committed),
            &BTreeMap::from([
                ("amount", format_height(self.amount_mm)),
                ("part", self.part.clone()),
            ]),
        );
        if self.left_uncut.is_empty() {
            return said;
        }
        let uncut = catalog.format(
            "digest-drawn-shape-left-uncut",
            &BTreeMap::from([("parts", self.left_uncut.join(", "))]),
        );
        format!("{said} · {uncut}")
    }
}

/// What a drawn-shape Push/Pull makes of the shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DrawnShapeKind {
    /// Milled into the part it lies on.
    Pocket,
    /// Standing out of the part it lies on, joined to it.
    Boss,
    /// A part of its own, standing on no part.
    Part,
}

impl DrawnShapeKind {
    const fn digest_key(self, committed: bool) -> &'static str {
        match (self, committed) {
            (Self::Pocket, false) => "digest-drawn-shape-pocket-live",
            (Self::Boss, false) => "digest-drawn-shape-boss-live",
            (Self::Part, false) => "digest-drawn-shape-part-live",
            (Self::Pocket, true) => "digest-drawn-shape-pocket-committed",
            (Self::Boss, true) => "digest-drawn-shape-boss-committed",
            (Self::Part, true) => "digest-drawn-shape-part-committed",
        }
    }
}

/// A drawn-shape Push/Pull waiting for Enter. It stays valid only while the
/// document, the selection and the typed distance are what it was made from.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DrawnShapePreview {
    canonical_digest: String,
    selection: SelectionId,
    distance_mm_bits: u64,
    edit: DrawnShapeEdit,
}

impl DrawnShapePreview {
    /// The part whose shape it changes, unless a program line does it.
    pub(super) fn changed_definition(&self) -> Option<DefinitionId> {
        match self.edit.change {
            DrawnShapeChange::Definition { definition_id, .. } => Some(definition_id),
            DrawnShapeChange::Program { .. } => None,
        }
    }
}

/// One edge of the drawn loop in world coordinates; `arc` holds the centre
/// and the direction as drawn, `controls` the inner points of a cubic.
#[derive(Clone, Copy)]
struct WorldSegment {
    start: Vec3,
    end: Vec3,
    arc: Option<(Vec3, bool)>,
    controls: Option<[Vec3; 2]>,
}

/// The drawn loop placed by `transform`, or `None` when it holds a spline,
/// which a program profile cannot express.
fn world_segments(transform: Transform, segments: &[ProfileSegment]) -> Option<Vec<WorldSegment>> {
    let to_world =
        |value: [f64; 2]| transform_model_point(transform, Vec3::new(value[0], value[1], 0.0));
    segments
        .iter()
        .map(|segment| {
            let (start, end, arc, controls) = match segment {
                ProfileSegment::Line { start_mm, end_mm } => (start_mm, end_mm, None, None),
                ProfileSegment::CircularArc {
                    start_mm,
                    end_mm,
                    center_mm,
                    clockwise,
                } => (
                    start_mm,
                    end_mm,
                    Some((to_world(*center_mm), *clockwise)),
                    None,
                ),
                ProfileSegment::CubicBezier {
                    start_mm,
                    control_1_mm,
                    control_2_mm,
                    end_mm,
                } => (
                    start_mm,
                    end_mm,
                    None,
                    Some([to_world(*control_1_mm), to_world(*control_2_mm)]),
                ),
                ProfileSegment::Spline { .. } => return None,
            };
            Some(WorldSegment {
                start: to_world(*start),
                end: to_world(*end),
                arc,
                controls,
            })
        })
        .collect()
}

/// The program profile of `world` in the face coordinates `uv`: a point
/// list for a polygon, named segments when it holds arcs or cubics. A
/// `mirrored` frame turns arcs the other way.
fn program_profile(
    world: &[WorldSegment],
    uv: impl Fn(Vec3) -> [f64; 2],
    mirrored: bool,
) -> String {
    let pair = |p: Vec3| {
        let [u, v] = uv(p);
        format!("[{}, {}]", number(u), number(v))
    };
    if world
        .iter()
        .all(|segment| segment.arc.is_none() && segment.controls.is_none())
    {
        let points = world.iter().map(|segment| pair(segment.start));
        return format!("[{}]", points.collect::<Vec<_>>().join(", "));
    }
    let items = world.iter().enumerate().map(|(index, segment)| {
        let name = quote(&format!("edge{}", index + 1));
        let (start, end) = (pair(segment.start), pair(segment.end));
        match (segment.arc, segment.controls) {
            (Some((center, clockwise)), _) => {
                let [cu, cv] = uv(center);
                let clockwise = if clockwise != mirrored { "True" } else { "False" };
                format!(
                    "[{name}, {start}, {end}, {{\"center\": ({}, {}), \"clockwise\": {clockwise}}}]",
                    number(cu),
                    number(cv)
                )
            }
            (None, Some([first, second])) => format!(
                "[{name}, {start}, {end}, {{\"controls\": [{}, {}]}}]",
                pair(first),
                pair(second)
            ),
            (None, None) => format!("[{name}, {start}, {end}]"),
        }
    });
    format!("[{}]", items.collect::<Vec<_>>().join(", "))
}

/// A program part face the drawn shape lies on.
#[derive(Clone)]
struct Candidate {
    part: String,
    face: &'static str,
    /// The Push/Pull distance along the face's outward normal.
    along: f64,
    /// The area of the shape on the part's own material there.
    area_mm2: f64,
    mirrored: bool,
    at: Vec3,
    u: Vec3,
    v: Vec3,
    min: [f64; 2],
}

impl Candidate {
    /// Face coordinates of a world point on the face.
    fn uv(&self, p: Vec3) -> [f64; 2] {
        [
            dot(p - self.at, self.u) - self.min[0],
            dot(p - self.at, self.v) - self.min[1],
        ]
    }
}

fn point(value: [f64; 3]) -> Vec3 {
    Vec3::new(value[0], value[1], value[2])
}

/// `value` rounded to a micrometre, without trailing zeros.
fn number(value: f64) -> String {
    number_literal(written(value))
}

/// The drawn loop of a definition holding a single closed profile, in the
/// definition's own coordinates.
fn drawn_loop(snapshot: &Snapshot, definition_id: DefinitionId) -> Option<Vec<ProfileSegment>> {
    let definition = snapshot.definition(definition_id)?;
    let [feature_id] = definition.feature_ids() else {
        return None;
    };
    match snapshot.feature(*feature_id)?.kind() {
        FeatureKind::Profile { segments, closed } if is_closed_profile(segments, *closed) => {
            Some(segments.clone())
        }
        _ => None,
    }
}

/// The inverse of a placement, which may scale or skew what it places.
fn inverse_of(placement: Transform) -> Option<Transform> {
    placement.rigid_inverse().or_else(|| placement.inverse())
}

/// `placement` without its scale, and the scale it had in every direction; `None` when it
/// scales the axes unevenly or skews them.
pub(crate) fn without_scale(placement: Transform) -> Option<(Transform, f64)> {
    if placement.is_rigid() {
        return Some((placement, 1.0));
    }
    let [x, y, z] = placement.transform_vector([1.0, 0.0, 0.0]);
    let scale = length(Vec3::new(x, y, z));
    let mut matrix = *placement.matrix();
    for row in 0..3 {
        for column in 0..3 {
            matrix[row * 4 + column] /= scale;
        }
    }
    (Transform::from_matrix(matrix).ok())
        .filter(|placed| placed.is_rigid())
        .map(|rigid| (rigid, scale))
}

/// The drawn loop `scale` times as large.
fn scaled_segments(segments: &[ProfileSegment], scale: f64) -> Vec<ProfileSegment> {
    let scaled = |point: &[f64; 2]| point.map(|value| value * scale);
    segments
        .iter()
        .map(|segment| match segment {
            ProfileSegment::Line { start_mm, end_mm } => ProfileSegment::Line {
                start_mm: scaled(start_mm),
                end_mm: scaled(end_mm),
            },
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => ProfileSegment::CircularArc {
                start_mm: scaled(start_mm),
                end_mm: scaled(end_mm),
                center_mm: scaled(center_mm),
                clockwise: *clockwise,
            },
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => ProfileSegment::CubicBezier {
                start_mm: scaled(start_mm),
                control_1_mm: scaled(control_1_mm),
                control_2_mm: scaled(control_2_mm),
                end_mm: scaled(end_mm),
            },
            ProfileSegment::Spline { points_mm } => ProfileSegment::Spline {
                points_mm: points_mm.iter().map(scaled).collect(),
            },
        })
        .collect()
}

/// Commands that remove the drawn shapes `used`, with the definitions nothing else shows.
pub(crate) fn consumed(
    snapshot: &Snapshot,
    used: &BTreeSet<OccurrenceId>,
) -> Vec<CanonicalCommand> {
    let placed = snapshot
        .occurrences()
        .filter(|part| used.contains(&part.id()));
    let mut definitions = placed
        .map(Occurrence::definition_id)
        .collect::<BTreeSet<_>>();
    for kept in snapshot
        .occurrences()
        .filter(|part| !used.contains(&part.id()))
    {
        definitions.remove(&kept.definition_id());
    }
    for kept in snapshot.local_occurrences() {
        definitions.remove(&kept.definition_id());
    }
    let parts = used
        .iter()
        .map(|id| CanonicalCommand::DeleteOccurrence { id: *id });
    parts
        .chain((definitions.into_iter()).map(|id| CanonicalCommand::DeleteDefinition { id }))
        .collect()
}

/// The drawn loop as a polygon in its own plane, fine enough to tell which
/// side of it a point lies on; `None` for a spline.
fn loop_polygon(segments: &[ProfileSegment]) -> Option<Vec<[f64; 2]>> {
    use std::f64::consts::TAU;
    let mut polygon = Vec::new();
    for segment in segments {
        match segment {
            ProfileSegment::Line { start_mm, .. } => polygon.push(*start_mm),
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => {
                let angle = |p: [f64; 2]| (p[1] - center_mm[1]).atan2(p[0] - center_mm[0]);
                let radius = (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                let from = angle(*start_mm);
                let ccw = (angle(*end_mm) - from).rem_euclid(TAU);
                // An arc ending where it starts is the whole circle.
                let full = ccw < APPROXIMATION || TAU - ccw < APPROXIMATION;
                let sweep = match (full, *clockwise) {
                    (true, false) => TAU,
                    (true, true) => -TAU,
                    (false, false) => ccw,
                    (false, true) => ccw - TAU,
                };
                // At most 1024 chords for the whole circle, at least one.
                let steps = (1..=1024_u32)
                    .find(|steps| f64::from(*steps) >= sweep.abs() / TAU * 1024.0)
                    .unwrap_or(1024);
                polygon.extend((0..steps).map(|step| {
                    let at = from + sweep * f64::from(step) / f64::from(steps);
                    [
                        center_mm[0] + radius * at.cos(),
                        center_mm[1] + radius * at.sin(),
                    ]
                }));
            }
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => polygon.extend((0..64).map(|step| {
                let t = f64::from(step) / 64.0;
                let s = 1.0 - t;
                let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
                let points = [start_mm, control_1_mm, control_2_mm, end_mm];
                [0, 1].map(|axis| (0..4).map(|i| weights[i] * points[i][axis]).sum())
            })),
            ProfileSegment::Spline { .. } => return None,
        }
    }
    (polygon.len() >= 3).then_some(polygon)
}

/// The one of `faces` with most of the shape on it, the first of equal ones, and the others.
fn most_covered<T>(mut faces: Vec<T>, area: impl Fn(&T) -> f64) -> Option<(T, Vec<T>)> {
    let most = (0..faces.len()).reduce(|most, next| {
        if area(&faces[next]) > area(&faces[most]) {
            next
        } else {
            most
        }
    })?;
    Some((faces.remove(most), faces))
}

/// Whether `area_mm2` is more of `shape` than a strip `touch_mm` wide along it, which
/// shapes that only touch share.
fn covers(shape: &[[f64; 2]], area_mm2: f64, touch_mm: f64) -> bool {
    let reach = (0..2)
        .map(|i| {
            let along = || shape.iter().map(|p| p[i]);
            along().fold(f64::NEG_INFINITY, f64::max) - along().fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max);
    area_mm2 > touch_mm * reach
}

/// Whether `p` lies inside `polygon` or within `tolerance` of its boundary.
fn within_loop(polygon: &[[f64; 2]], p: [f64; 2], tolerance: f64) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &next in polygon {
        let edge = [next[0] - previous[0], next[1] - previous[1]];
        let to_p = [p[0] - previous[0], p[1] - previous[1]];
        let length_squared = dot2(edge, edge);
        let t = if length_squared > 0.0 {
            (dot2(to_p, edge) / length_squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (to_p[0] - t * edge[0]).hypot(to_p[1] - t * edge[1]) <= tolerance {
            return true;
        }
        if (next[1] > p[1]) != (previous[1] > p[1])
            && p[0] < previous[0] + edge[0] * (p[1] - previous[1]) / edge[1]
        {
            inside = !inside;
        }
        previous = next;
    }
    inside
}

/// The bounds of a drawn loop in its own plane; an arc counts with its
/// whole circle.
fn loop_bounds(segments: &[ProfileSegment]) -> ([f64; 2], [f64; 2]) {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut include = |p: [f64; 2], reach: f64| {
        for i in 0..2 {
            low[i] = low[i].min(p[i] - reach);
            high[i] = high[i].max(p[i] + reach);
        }
    };
    for segment in segments {
        match segment {
            ProfileSegment::Line { start_mm, end_mm } => {
                include(*start_mm, 0.0);
                include(*end_mm, 0.0);
            }
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                ..
            } => {
                include(*start_mm, 0.0);
                include(*end_mm, 0.0);
                let radius = (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                include(*center_mm, radius);
            }
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => {
                for p in [start_mm, control_1_mm, control_2_mm, end_mm] {
                    include(*p, 0.0);
                }
            }
            ProfileSegment::Spline { points_mm } => {
                for p in points_mm {
                    include(*p, 0.0);
                }
            }
        }
    }
    (low, high)
}

/// A name for a part drawn into `program` that it does not use yet.
fn free_part_name(evaluated: &ketchup_program::Evaluated, program: &RuleProgramSource) -> String {
    let mut index = 1_u64;
    loop {
        let name = format!("shape {index}");
        if !evaluated.part_sources.contains_key(&name) && !program.source.contains(&quote(&name)) {
            return name;
        }
        index += 1;
    }
}

/// Drawn in a group of the program, the part belongs to that group (R1223og-MV-16).
fn join_program_group(
    program: &mut RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    group: Option<GroupId>,
    part: &str,
) {
    let group = group.and_then(|id| snapshot.group(id)).filter(|group| {
        let made = &evaluated.model.groups;
        made.iter().any(|made| made.name == group.name())
    });
    if let Some(group) = group {
        let line = format!("add_to_group({}, [{}])\n", quote(group.name()), quote(part));
        append_lines(&mut program.source, &line);
    }
}

/// `program` with the line that carries a drawn outline along a path as a part of its own
/// in `group`, and the name of the part; `None` for an outline no program can hold.
pub(crate) fn sweep_line(
    mut program: RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    group: Option<GroupId>,
    placement: &SweepPlacement,
) -> Option<(RuleProgramSource, String)> {
    let section = world_segments(Transform::identity(), &placement.profile)?;
    let profile = program_profile(&section, |point| [point.x, point.y], false);
    let origin = placement.path.first()?.start_mm();
    // Seen from its start. Six decimals are easier to read; where they would break the
    // touch of an arc and a line, which the kernel takes exactly, every digit is kept.
    let from_start = |tidy: bool| {
        let point = |point: [f64; 3]| {
            let point = [0, 1, 2].map(|axis| point[axis] - origin[axis]);
            if tidy { written_point(point) } else { point }
        };
        let turned = |piece: &SpatialPathSegment| match *piece {
            SpatialPathSegment::Line { start_mm, end_mm } => Some(SpatialPathSegment::Line {
                start_mm: point(start_mm),
                end_mm: point(end_mm),
            }),
            // The arcs of a program run anticlockwise about their normal.
            SpatialPathSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                normal,
                clockwise,
            } => {
                let normal = normal.map(|value| if clockwise { -value } else { value });
                Some(SpatialPathSegment::CircularArc {
                    start_mm: point(start_mm),
                    end_mm: point(end_mm),
                    center_mm: point(center_mm),
                    normal: if tidy { written_point(normal) } else { normal },
                    clockwise: false,
                })
            }
            SpatialPathSegment::CubicBezier { .. } => None,
        };
        placement
            .path
            .iter()
            .map(turned)
            .collect::<Option<Vec<_>>>()
    };
    let tolerance_mm = snapshot.tolerance().linear_mm();
    let path = from_start(true)
        .filter(|path| is_valid_spatial_sweep_path(path, tolerance_mm))
        .or_else(|| from_start(false))?;
    let pieces = path.iter().map(|piece| {
        let [start, end] = [piece.start_mm(), piece.end_mm()].map(point_literal);
        match *piece {
            SpatialPathSegment::CircularArc {
                center_mm, normal, ..
            } => format!(
                "[{start}, {end}, {{\"center\": {}, \"normal\": {}}}]",
                point_literal(center_mm),
                point_literal(normal)
            ),
            _ => format!("[{start}, {end}]"),
        }
    });
    let pieces = pieces.collect::<Vec<_>>().join(", ");
    let up = placement.up.map_or_else(String::new, |up| {
        let tidy = written_point(up);
        let kept = (0..3).all(|axis| (tidy[axis] - up[axis]).abs() <= f64::EPSILON);
        format!(", up = {}", point_literal(if kept { tidy } else { up }))
    });
    let name = free_part_name(evaluated, &program);
    let line = format!(
        "place(sweep({}, profile = {profile}, path = [{pieces}]{up}), origin = {}, \
         z = (0, 0, 1), x = (1, 0, 0))\n",
        quote(&name),
        point_literal(written_point(origin)),
    );
    append_lines(&mut program.source, &line);
    join_program_group(&mut program, evaluated, snapshot, group, &name);
    Some((program, name))
}

/// The program line that extrudes a drawn shape lying on no part into a part
/// of its own, `distance_mm` along the drawing's normal.
fn free_shape_program_edit(
    mut program: RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    drawn: &Occurrence,
    transform: Transform,
    segments: &[ProfileSegment],
    distance_mm: f64,
) -> Result<DrawnShapeEdit, DrawnShapeRefusal> {
    let world = world_segments(transform, segments).ok_or(DrawnShapeRefusal::Spline)?;
    let at = |x, y, z| transform_model_point(transform, Vec3::new(x, y, z));
    let origin = at(0.0, 0.0, 0.0);
    let unit = |v: Vec3| v * (1.0 / length(v));
    let (x, y, z) = (
        at(1.0, 0.0, 0.0) - origin,
        at(0.0, 1.0, 0.0) - origin,
        at(0.0, 0.0, 1.0) - origin,
    );
    let mirrored = dot(cross(x, y), z) < 0.0;
    let (x, z) = (unit(x), unit(z));
    let y = cross(z, x);
    let profile = program_profile(
        &world,
        |p| [dot(p - origin, x), dot(p - origin, y)],
        mirrored,
    );
    // The part rises from the drawing along its normal, or sinks below it.
    let amount_mm = distance_mm.abs();
    let base = origin + z * distance_mm.min(0.0);
    let name = free_part_name(evaluated, &program);
    let triple = |v: Vec3| point_literal(written_point([v.x, v.y, v.z]));
    let line = format!(
        "place(extrude({}, profile = {profile}, distance = {}), origin = {}, z = {}, x = {})\n",
        quote(&name),
        number(amount_mm),
        triple(base),
        triple(z),
        triple(x),
    );
    append_lines(&mut program.source, &line);
    join_program_group(&mut program, evaluated, snapshot, drawn.parent(), &name);
    Ok(DrawnShapeEdit {
        change: DrawnShapeChange::Program {
            source: program,
            consumed: consumed(snapshot, &BTreeSet::from([drawn.id()])),
        },
        part: name,
        kind: DrawnShapeKind::Part,
        amount_mm,
        left_uncut: Vec::new(),
    })
}

/// Why a drawn shape cannot be pushed or pulled into the part it lies on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DrawnShapeRefusal {
    /// The shape is a spline from an older file, which no solid can be made from.
    Spline,
    /// The tool the distance asks for has no valid height.
    ToolLength { length_mm: f64 },
    /// The exact evaluator cannot build the cut into this part.
    NotBuildable { part: String },
    /// The document's program is still being evaluated in the background.
    ProgramPlanning,
    /// The exact solid of a part the shape may lie on is still being evaluated.
    ExactPending,
    /// The document's program does not evaluate.
    ProgramFails(String),
    /// The shape lies only on a part outside the opened group.
    PartOutsideContext { part: String },
    /// The part is placed with a different scale along different axes, or skewed.
    PartStretched { part: String },
}

impl DrawnShapeRefusal {
    /// The refusal in the user's language; its code is the catalog key.
    pub(crate) fn rejection(&self, catalog: &LocaleCatalog) -> Rejection {
        match self {
            Self::Spline => catalog.refusal("error-drawn-shape-spline"),
            Self::ToolLength { length_mm } => catalog.refusal_with(
                "error-drawn-shape-tool-length",
                &BTreeMap::from([("length", format_height(*length_mm))]),
            ),
            Self::NotBuildable { part } => catalog.refusal_with(
                "error-drawn-shape-not-buildable",
                &BTreeMap::from([("part", part.clone())]),
            ),
            Self::ProgramPlanning => catalog.refusal("status-program-planning"),
            Self::ExactPending => catalog.refusal("status-exact-pending"),
            Self::ProgramFails(reason) => catalog.refusal_with(
                "error-drawn-shape-program-fails",
                &BTreeMap::from([("reason", reason.clone())]),
            ),
            Self::PartOutsideContext { part } => catalog.refusal_with(
                "error-drawn-shape-part-outside-context",
                &BTreeMap::from([("part", part.clone())]),
            ),
            Self::PartStretched { part } => catalog.refusal_with(
                "error-drawn-shape-part-stretched",
                &BTreeMap::from([("part", part.clone())]),
            ),
        }
    }
}

impl KetchupApp {
    /// Commits a batch that only adds a drawn shape, in place of the last step while a typed
    /// size corrects the shape that step drew. With `keeps_program` a program that owns the
    /// document keeps owning it: the shape is construction, not a part, and
    /// is used up by the Push/Pull that writes it into the program.
    pub(super) fn apply_drawing_batch(
        &mut self,
        batch: &CommandBatch,
        keeps_program: bool,
    ) -> bool {
        let replaces_last = self.gesture.sketch.replaces_last;
        let applied = self.complete_mutation_with_work_recovery(|document| {
            if replaces_last {
                document.tip_replacement_parent()?;
                document.undo();
            }
            let program = document.current_rule_program().filter(|_| keeps_program);
            let program = program.cloned();
            (document.apply_batch(batch)).map_err(TipReplacementProposalError::Canonical)?;
            if let Some(program) = program {
                (document.bind_rule_program(program))
                    .map_err(TipReplacementProposalError::Canonical)?;
            }
            Ok(())
        });
        match applied {
            Ok(()) => true,
            // The window already says that the recovery copy could not be written.
            Err(WorkRecoveryMutationError::Recovery(_)) => false,
            Err(WorkRecoveryMutationError::Mutation(TipReplacementProposalError::Canonical(
                CanonicalError::InvalidProfile,
            ))) => self.refuse_shape(ShapeRefusal::Crosses),
            Err(refused) => {
                self.digest = failed("drawing.shape", refused).reason_text().to_owned();
                false
            }
        }
    }

    /// What `program` makes, once it was evaluated in the background.
    pub(crate) fn evaluated_program(
        &self,
        program: &RuleProgramSource,
    ) -> Result<Arc<ketchup_program::Evaluated>, DrawnShapeRefusal> {
        match self.program_evaluations.try_get(program) {
            Lookup::Pending => Err(DrawnShapeRefusal::ProgramPlanning),
            Lookup::Ready(Err(error)) => Err(DrawnShapeRefusal::ProgramFails(error.to_string())),
            Lookup::Ready(Ok(evaluated)) => Ok(evaluated),
        }
    }

    /// The edit a Push/Pull of `distance_mm` on the drawn shape `selection`
    /// makes, or `None` when `selection` is not a closed shape drawn on a
    /// planar face of a part. Errors name what cannot be done.
    pub(super) fn drawn_shape_edit(
        &self,
        selection: &SelectionId,
        distance_mm: f64,
    ) -> Option<Result<DrawnShapeEdit, DrawnShapeRefusal>> {
        if !selection.instance_path.is_root() || distance_mm.abs() < 0.01 {
            return None;
        }
        // A typed correction of the last Push/Pull replans from the document
        // as it was before that step.
        let snapshot = self.push_pull_planning_snapshot();
        let correcting = matches!(
            self.push_pull.smart_planning,
            Some(SmartPushPullPlanning::TipReplacement(_))
        );
        let occurrence = snapshot.occurrence(selection.instance_path.root_occurrence())?;
        let segments = drawn_loop(&snapshot, occurrence.definition_id())?;
        if crate::app::profile_source::holds_spline(&segments) {
            return Some(Err(DrawnShapeRefusal::Spline));
        }
        if let Some(program) = self.document.current_rule_program().filter(|_| !correcting) {
            // A Push/Pull drag asks on every pointer move and a house program
            // takes a second: until the background evaluation is ready the
            // tool says it is planning, and a failing program says why.
            let evaluated = match self.evaluated_program(program) {
                Ok(evaluated) => evaluated,
                Err(refusal) => return Some(Err(refusal)),
            };
            if evaluated.part_sources.contains_key(occurrence.name()) {
                return None;
            }
            if let Some(edit) = self.program_shape_edit(
                program.clone(),
                &evaluated,
                &snapshot,
                occurrence,
                &segments,
                distance_mm,
            ) {
                return Some(edit);
            }
            // A shape on no part becomes a part of the program, which keeps
            // owning the document.
            return self
                .definition_shape_edit(&snapshot, occurrence, &segments, distance_mm)
                .or_else(|| {
                    let world = snapshot.world_transform_for_occurrence(occurrence.id())?;
                    Some(free_shape_program_edit(
                        program.clone(),
                        &evaluated,
                        &snapshot,
                        occurrence,
                        world,
                        &segments,
                        distance_mm,
                    ))
                });
        }
        self.definition_shape_edit(&snapshot, occurrence, &segments, distance_mm)
    }

    /// The program line a Push/Pull on a face of a program part writes, or
    /// `None` when the shape lies on no program part.
    fn program_shape_edit(
        &self,
        program: RuleProgramSource,
        evaluated: &ketchup_program::Evaluated,
        snapshot: &Snapshot,
        occurrence: &Occurrence,
        segments: &[ProfileSegment],
        distance_mm: f64,
    ) -> Option<Result<DrawnShapeEdit, DrawnShapeRefusal>> {
        let owned = &evaluated.part_sources;
        let transform = snapshot.world_transform_for_occurrence(occurrence.id())?;
        let Some(world) = world_segments(transform, segments) else {
            return Some(Err(DrawnShapeRefusal::Spline));
        };
        let origin = transform_model_point(transform, Vec3::new(0.0, 0.0, 0.0));
        let drawn_normal = transform_model_point(transform, Vec3::new(0.0, 0.0, 1.0)) - origin;
        let drawn_normal = drawn_normal * (1.0 / length(drawn_normal));
        let model = &evaluated.model;
        let shape = FlatShape::new(segments, snapshot.tolerance().linear_mm())?;
        let polygon = shape.polygon.iter();
        let polygon = polygon
            .map(|[x, y]| transform_model_point(transform, Vec3::new(*x, *y, 0.0)))
            .collect::<Vec<_>>();
        let reach = self.push_pull_reach(snapshot);
        // Parts of components are named as the program names them: an instance's copy of
        // `a` is another part than the component's own `a`.
        let scene = snapshot
            .scene_query()
            .into_iter()
            .filter_map(|item| {
                let name =
                    ketchup_application::rule_program_part_name(snapshot, &item.instance_path)?;
                Some((name, item))
            })
            .collect::<BTreeMap<_, _>>();
        let rendered = self.exact.topology_results.render_by_definition(snapshot);
        let mut outside = None;

        // Every program part face the shape lies on, with the distance
        // turned into a move along that face's outward normal.
        let mut candidates: Vec<Candidate> = Vec::new();
        for part in &model.parts {
            let placed = scene.get(&part.name);
            if !owned.contains_key(&part.name) || placed.is_some_and(|item| !item.visible) {
                continue;
            }
            let at = point(part.at_mm);
            let axes =
                [0, 1, 2].map(|axis| point(ketchup_program::frame::axis(&part.rotation, axis)));
            let (min, max) = part.local_bounds();
            // The part's own faces, once it is evaluated; its box stands in until then.
            let own_faces = std::cell::OnceCell::new();
            let own_faces = || {
                *own_faces.get_or_init(|| {
                    let item = placed?;
                    let package = rendered.get(&item.definition_id)?;
                    let to_shape = inverse_of(transform)?.compose(item.transform);
                    Some(shape.shared_with(package, to_shape))
                })
            };
            for (face, normal_axis, u_axis, v_axis) in [
                (["x+", "x-"], 0, 1, 2),
                (["y+", "y-"], 1, 0, 2),
                (["z+", "z-"], 2, 0, 1),
            ] {
                let cosine = dot(drawn_normal, axes[normal_axis]);
                if cosine.abs() < 1.0 - ROUNDING {
                    continue;
                }
                for (face, outward, level) in [
                    (face[0], 1.0, max[normal_axis]),
                    (face[1], -1.0, min[normal_axis]),
                ] {
                    if (dot(origin - at, axes[normal_axis]) - level).abs() > ON_FACE_MM {
                        continue;
                    }
                    let mut candidate = Candidate {
                        part: part.name.clone(),
                        face,
                        along: distance_mm * cosine * outward,
                        area_mm2: 0.0,
                        // The drawn loop turns the other way in face
                        // coordinates (u, v) when u x v points against the
                        // drawing's normal; u x v is -y on y faces.
                        mirrored: cosine * if normal_axis == 1 { -1.0 } else { 1.0 } < 0.0,
                        at,
                        u: axes[u_axis],
                        v: axes[v_axis],
                        min: [min[u_axis], min[v_axis]],
                    };
                    candidate.area_mm2 = match own_faces() {
                        Some(shared) => shared[usize::from(cosine * outward < 0.0)],
                        None => {
                            let size = [max[u_axis] - min[u_axis], max[v_axis] - min[v_axis]];
                            let face = [[0.0, 0.0], [size[0], 0.0], size, [0.0, size[1]]];
                            let drawn = polygon.iter().map(|p| candidate.uv(*p));
                            let drawn = drawn.collect::<Vec<_>>();
                            let area = shared_area(&drawn, &face);
                            if covers(&drawn, area, ON_FACE_MM) {
                                area
                            } else {
                                0.0
                            }
                        }
                    };
                    if candidate.area_mm2 <= 0.0 {
                        continue;
                    }
                    if placed.is_none_or(|item| reach.holds(&item.instance_path)) {
                        candidates.push(candidate);
                    } else {
                        outside.get_or_insert(part.name.clone());
                    }
                }
            }
        }
        // Pushing into a part mills it; otherwise the shape stands out of the
        // part it lies on. Of several parts it is the one with most of the shape.
        let pushes = candidates.iter().any(|candidate| candidate.along < 0.0);
        candidates.retain(|candidate| candidate.along < 0.0 || !pushes);
        let Some((chosen, others)) = most_covered(candidates, |candidate| candidate.area_mm2)
        else {
            return outside.map(|part| Err(DrawnShapeRefusal::PartOutsideContext { part }));
        };
        let (part, face, along, mirrored) = (
            chosen.part.clone(),
            chosen.face,
            chosen.along,
            chosen.mirrored,
        );
        let profile = program_profile(&world, |p| chosen.uv(p), mirrored);
        let kind = if along < 0.0 {
            DrawnShapeKind::Pocket
        } else {
            DrawnShapeKind::Boss
        };
        let (call, prefix) = if kind == DrawnShapeKind::Pocket {
            ("pocket_shape", "pocket")
        } else {
            ("boss", "boss")
        };
        let taken = |name: &str| program.source.contains(&format!("name={}", quote(name)));
        let name = (1..)
            .map(|index| format!("{prefix} {index}"))
            .find(|name| !taken(name))
            .expect("some name is free");
        let amount_mm = along.abs();
        let line = format!(
            "{call}({}, {}, {profile}, {}, name={})\n",
            quote(&part),
            quote(face),
            number(amount_mm),
            quote(&name)
        );
        let mut rewritten = program;
        append_lines(&mut rewritten.source, &line);
        Some(Ok(DrawnShapeEdit {
            change: DrawnShapeChange::Program {
                source: rewritten,
                consumed: consumed(snapshot, &BTreeSet::from([occurrence.id()])),
            },
            part,
            kind,
            amount_mm,
            left_uncut: (others.into_iter())
                .filter(|_| pushes)
                .map(|other| other.part)
                .collect(),
        }))
    }

    /// A tool prism of the shape and a boolean added to the definition of the
    /// part whose planar face the shape lies on, or `None` when it lies on no
    /// evaluated part. A component's definition is shared, so all its copies
    /// change.
    fn definition_shape_edit(
        &self,
        snapshot: &Snapshot,
        drawn: &Occurrence,
        segments: &[ProfileSegment],
        distance_mm: f64,
    ) -> Option<Result<DrawnShapeEdit, DrawnShapeRefusal>> {
        let plane_mm = snapshot.tolerance().linear_mm();
        let shape = FlatShape::new(segments, plane_mm)?;
        // Hosts with a face in the drawing plane that the shape is pushed into, with the
        // area it covers there.
        let mut hosts = Vec::new();
        // That face looks against the push: along the drawing's normal or against it.
        let facing = -distance_mm.signum();
        let reach = self.push_pull_reach(snapshot);
        let mut pending = false;
        let current = self.document.current();
        // Looked up per host, so indexed once rather than scanned per host.
        let rendered = self.exact.topology_results.render_by_definition(snapshot);
        let rendered_current = self.exact.topology_results.render_by_definition(&current);
        let drawn_world = snapshot.world_transform_for_occurrence(drawn.id())?;
        let to_drawing = inverse_of(drawn_world)?;
        // The push measured in the drawing, which a scaled group scales.
        let [x, y, z] = drawn_world.transform_vector([0.0, 0.0, 1.0]);
        let drawn_distance = distance_mm / length(Vec3::new(x, y, z));
        // Parts of groups and components stand where these put them, so the
        // placements compared are those in the model (review R1223og-PP-3).
        for host in snapshot.scene_query() {
            let definition_id = host.definition_id;
            if definition_id == drawn.definition_id() || !host.visible {
                continue;
            }
            // A correction plans against an earlier revision: the host the last step
            // cut is taken as it was before, and one that step left alone keeps the
            // solid evaluated for the current one.
            let Some(package) = rendered.get(&definition_id).copied().or_else(|| {
                if let Some(package) = self.uncut_solid(definition_id) {
                    return Some(package);
                }
                let package = *rendered_current.get(&definition_id)?;
                let producer = package.producer_feature_id();
                let input = |snapshot: &Snapshot| {
                    snapshot
                        .exact_brep_graph(definition_id, producer)
                        .map(|graph| graph.canonical_input_digest.clone())
                };
                (input(snapshot)? == input(&current)?).then_some(package)
            }) else {
                // Its solid may still be on its way; without it the shape
                // would wrongly become a part of its own.
                pending |= self.exact.task.is_some();
                continue;
            };
            let to_shape = to_drawing.compose(host.transform);
            let area_mm2 = shape.shared_with(package, to_shape)[usize::from(facing < 0.0)];
            if area_mm2 <= 0.0 {
                continue;
            }
            // A shape around the whole part pushed through all of it would
            // mill the part away: it was drawn around the part, not on it.
            let depth = [drawn_distance.min(0.0), drawn_distance.max(0.0)];
            let milled_away = package.vertices().iter().all(|vertex| {
                let [x, y, along] = to_shape.transform_point(vertex.position_mm);
                along >= depth[0] - plane_mm
                    && along <= depth[1] + plane_mm
                    && within_loop(&shape.polygon, [x, y], plane_mm)
            });
            if !milled_away {
                hosts.push((host, area_mm2, package.producer_feature_id()));
            }
        }
        // Pushing into a part mills it. Pulled out of a plain part the shape
        // stays a part of its own (the other Push/Pull paths make it), as
        // assembled parts are separate bodies, not bosses on each other.
        // While a group is open, only its parts are worked on.
        let (inside, outside): (Vec<_>, Vec<_>) = hosts
            .into_iter()
            .partition(|(host, ..)| reach.holds(&host.instance_path));
        let Some(((host, _, target), others)) = most_covered(inside, |(_, area, _)| *area) else {
            return match outside.first() {
                _ if pending => Some(Err(DrawnShapeRefusal::ExactPending)),
                Some((host, ..)) => Some(Err(DrawnShapeRefusal::PartOutsideContext {
                    part: host.occurrence_name.clone(),
                })),
                None => None,
            };
        };
        let Some((to_host, scale)) = inverse_of(host.transform)
            .and_then(|inverse| without_scale(inverse.compose(drawn_world)))
        else {
            return Some(Err(DrawnShapeRefusal::PartStretched {
                part: host.occurrence_name.clone(),
            }));
        };
        let amount_mm = distance_mm.abs();
        // The tool covers [start, start + length] along the face's outward
        // normal: into the part and a millimetre out of it, at the part's own scale.
        let depth_mm = drawn_distance.abs() * scale;
        let (start, length) = (-depth_mm, depth_mm + 1.0);
        let offset = if facing > 0.0 {
            start
        } else {
            -(start + length)
        };
        let definition_id = host.definition_id;
        let definition = snapshot.definition(definition_id)?;
        let tool_body = BodyId(
            definition
                .bodies()
                .map(|body| body.id().0)
                .max()
                .unwrap_or(0)
                + 1,
        );
        let first = snapshot
            .features()
            .map(|feature| feature.id().0)
            .max()
            .unwrap_or(0)
            + 1;
        let [profile, prism, placed, boolean] = [0, 1, 2, 3].map(|index| FeatureId(first + index));
        let Ok(height) = Dimension::new(format_height(length), length) else {
            return Some(Err(DrawnShapeRefusal::ToolLength { length_mm: length }));
        };
        let placement = Transform::from_translation(0.0, 0.0, offset)
            .ok()
            .map(|lift| to_host.compose(lift))?;
        let name = self.catalog.text("feature-pocket");
        let tool_name = self.catalog.text("model-drawn-shape-tool");
        let feature = |id, name: String, kind| CanonicalCommand::CreateFeature {
            id,
            definition_id,
            name,
            kind,
        };
        let mut commands = vec![
            CanonicalCommand::CreateBody {
                definition_id,
                id: tool_body,
                name: tool_name.clone(),
                visible: false,
            },
            CanonicalCommand::SetActiveBody {
                definition_id,
                id: tool_body,
            },
            feature(
                profile,
                tool_name.clone(),
                FeatureKind::Profile {
                    segments: scaled_segments(segments, scale),
                    closed: true,
                },
            ),
            feature(
                prism,
                tool_name.clone(),
                FeatureKind::extrusion(profile, height),
            ),
            feature(
                placed,
                tool_name,
                FeatureKind::RigidTransform {
                    target: prism,
                    transform: placement,
                },
            ),
            CanonicalCommand::SetActiveBody {
                definition_id,
                id: definition.active_body_id(),
            },
            feature(
                boolean,
                name,
                FeatureKind::Boolean {
                    operation: BooleanOperation::Cut,
                    target,
                    tool: placed,
                },
            ),
            CanonicalCommand::ConsumeBody {
                definition_id,
                id: tool_body,
                by_feature_id: boolean,
            },
        ];
        commands.extend(consumed(snapshot, &BTreeSet::from([drawn.id()])));
        let batch = CommandBatch::new(commands);
        // The result must be one the exact evaluator can build.
        let buildable = self
            .prepare_manual_push_pull_proposal(batch.clone())
            .is_ok_and(|proposal| {
                proposal.preview(&self.document).is_some_and(|preview| {
                    ExactBRepGraph::from_snapshot(&preview, definition_id, boolean).is_ok()
                })
            });
        if !buildable {
            return Some(Err(DrawnShapeRefusal::NotBuildable {
                part: host.occurrence_name.clone(),
            }));
        }
        Some(Ok(DrawnShapeEdit {
            change: DrawnShapeChange::Definition {
                definition_id,
                batch,
            },
            part: host.occurrence_name.clone(),
            kind: DrawnShapeKind::Pocket,
            amount_mm,
            left_uncut: (others.into_iter())
                .map(|(other, ..)| other.occurrence_name)
                .collect(),
        }))
    }

    /// While a typed value corrects a cut made with a drawn outline, the solid of the cut
    /// part `definition_id` before that cut.
    fn uncut_solid(&self, definition_id: DefinitionId) -> Option<&Arc<ExactBodyPackage>> {
        if !matches!(
            self.push_pull.smart_planning,
            Some(SmartPushPullPlanning::TipReplacement(_))
        ) {
            return None;
        }
        let uncut = self.current_last_push_pull()?.uncut.as_ref()?;
        (uncut.definition_id() == definition_id).then_some(uncut)
    }

    /// Commits `edit` once the exact worker has built the part it changes; the
    /// outer error is the worker's refusal, and then nothing was committed.
    fn commit_drawn_shape(
        &mut self,
        edit: &DrawnShapeEdit,
    ) -> Result<Result<(), Rejection>, Rejection> {
        match &edit.change {
            DrawnShapeChange::Program { source, consumed } => {
                self.publish_program_line(source, &edit.part, consumed.clone())
            }
            DrawnShapeChange::Definition {
                definition_id,
                batch,
            } => {
                let proposal = match self.prepare_manual_push_pull_proposal(batch.clone()) {
                    Ok(proposal) => proposal,
                    Err(refusal) => return Ok(Err(refusal.rejection(&self.catalog))),
                };
                let Some(snapshot) = proposal.preview(&self.document) else {
                    return Ok(Err(self.catalog.refusal("error-preview-stale")));
                };
                let candidate = self.evaluate_candidate(snapshot.clone(), *definition_id)?;
                Ok(self
                    .commit_candidate(&snapshot, candidate.as_deref(), |document| {
                        proposal
                            .commit(document)
                            .map_err(|error| failed("drawn_shape.commit", error))
                    })
                    .map_err(|error| self.catalog.refusal_because("error-preview-stale", error)))
            }
        }
    }

    /// Publishes `source`, the document's program with a line that makes or changes `part`,
    /// once the exact worker has built that part, and uses up the drawn shapes `consumed`.
    /// The outer refusal is the worker's or that it still builds the part.
    pub(crate) fn publish_program_line(
        &mut self,
        source: &RuleProgramSource,
        part: &str,
        consumed: Vec<CanonicalCommand>,
    ) -> Result<Result<(), Rejection>, Rejection> {
        let calculated =
            (self.exact.confirmed_plan.take()).filter(|planned| planned.source == *source);
        let planned = match calculated {
            Some(planned) => planned,
            None => match ketchup_application::plan_rule_program(&self.document, source) {
                Ok(plan) => PlannedProgramEdit {
                    changes: Vec::new(),
                    source: source.clone(),
                    plan,
                },
                Err(error) => return Ok(Err(self.program_refusal(error.rejection()))),
            },
        };
        let planned = self.check_program_part(planned, part)?;
        Ok(self.publish_planned(planned, consumed))
    }

    /// Starts the Push/Pull of a drawn shape into or out of a part. `None`
    /// when the selection is not such a shape, so the other Push/Pull paths
    /// run.
    pub(super) fn prepare_drawn_shape_preview(
        &mut self,
        selection: &SelectionId,
        distance_mm: f64,
    ) -> Option<bool> {
        let edit = match self.drawn_shape_edit(selection, distance_mm)? {
            Ok(edit) => edit,
            Err(DrawnShapeRefusal::ProgramPlanning) => {
                // The held drag asks again every frame and the finished
                // evaluation repaints the window.
                self.clear_push_pull_preview();
                self.status_key = "status-program-planning";
                self.digest = self.catalog.text("status-program-planning");
                return Some(false);
            }
            Err(DrawnShapeRefusal::ExactPending) => {
                // Enter waits for the solid; the published result repaints.
                self.clear_push_pull_preview();
                self.status_key = "status-exact-pending";
                self.digest = self.catalog.text("status-exact-pending");
                return Some(false);
            }
            Err(error) => {
                self.clear_push_pull_preview();
                self.status_key = "error-preview-stale";
                self.digest = error.rejection(&self.catalog).reason_text().to_owned();
                return Some(false);
            }
        };
        let planning = self.push_pull.smart_planning.take();
        self.clear_push_pull_preview();
        self.push_pull.smart_planning = planning;
        self.status_key = "status-preview";
        self.digest = edit.digest(&self.catalog, false);
        self.tool_preview.open(DrawnShapePreview {
            canonical_digest: self.canonical_digest(),
            selection: selection.clone(),
            distance_mm_bits: distance_mm.to_bits(),
            edit,
        });
        Some(true)
    }

    #[must_use]
    pub fn has_drawn_shape_preview(&self) -> bool {
        self.tool_preview.get::<DrawnShapePreview>().is_some()
    }

    /// Commits the previewed drawn-shape Push/Pull and removes the drawn shape,
    /// as one Undo step. `None` when no such preview is open.
    pub(super) fn confirm_drawn_shape_preview(&mut self) -> Option<bool> {
        let preview = self.tool_preview.remove::<DrawnShapePreview>()?;
        let current = self.canonical_digest() == preview.canonical_digest
            && self.selection.primary.as_ref() == Some(&preview.selection)
            && parse_distance_mm(&self.push_pull.distance_input, self.window.decimal)
                .map(f64::to_bits)
                == Some(preview.distance_mm_bits);
        let fresh = self
            .drawn_shape_edit(&preview.selection, f64::from_bits(preview.distance_mm_bits))
            .and_then(Result::ok);
        if !current || fresh.as_ref() != Some(&preview.edit) {
            self.status_key = "error-preview-stale";
            self.digest = self.catalog.text("error-preview-stale");
            return Some(false);
        }
        let uncut = match &preview.edit.change {
            DrawnShapeChange::Definition { definition_id, .. } => {
                self.uncut_solid(*definition_id).cloned().or_else(|| {
                    let current = self.document.current();
                    let results = &self.exact.topology_results;
                    results.get_render(&current, *definition_id).cloned()
                })
            }
            DrawnShapeChange::Program { .. } => None,
        };
        let applied = match self.commit_drawn_shape(&preview.edit) {
            Ok(applied) => applied,
            Err(refusal) => {
                // The tool and its value stay, so another depth can be typed.
                self.report_exact_refusal(&refusal);
                self.tool_preview.open(preview);
                return Some(false);
            }
        };
        let edit = preview.edit;
        if let Err(error) = applied {
            self.status_key = "error-preview-stale";
            self.digest = error.reason_text().to_owned();
            return Some(false);
        }
        self.push_pull.smart_planning = None;
        let distance_mm = f64::from_bits(preview.distance_mm_bits);
        self.push_pull.repeats_mm = Some(distance_mm);
        // The shape is used up; a value typed next plans it again from the step before.
        // A program's line is edited in the program.
        if matches!(edit.change, DrawnShapeChange::Definition { .. }) {
            self.remember_push_pull(preview.selection, None, distance_mm);
            if let Some(last) = self.push_pull.last.as_mut() {
                last.uncut = uncut;
            }
        }
        self.status_key = "status-ready";
        self.digest = edit.digest(&self.catalog, true);
        if let DrawnShapeChange::Definition { definition_id, .. } = edit.change {
            self.note_changed_copies_of([&definition_id]);
        }
        Some(true)
    }
}

#[cfg(test)]
#[path = "drawn_shape_tests.rs"]
pub(crate) mod tests;
