//! Generic checks over an evaluated model. They report issues; they never
//! reject the model. Production export decides whether issues block.

use crate::certain_overlap::{certain_overlap_mm3, facing_mm2};
use crate::connectivity::{join, root};
use crate::contact::ContactFaces;
use crate::exact::{ExactShapes, box_is_solid};
use crate::expect::{Comparison, MEASURE_THE_SOLIDS};
use crate::faces::FaceKind;
use crate::frame::{self, Obb};
use crate::load_path::{doubted_floor, on_floor};
use crate::measured::{Bound, Measured, Required};
use crate::model::{
    Param, Part, ProgramBooleanKind, ProgramModel, ProgramOperation, ProgramPartBody,
    ProgramProfileSegment,
};
use crate::near_pairs::near_pairs;
use crate::workshop::{Exceptions, Miss};
use ketchup_geometry::linalg::dot;
use ketchup_model::tolerance::{APPROXIMATION, CONTACT_FIT_MM};
use serde::{Deserialize, Serialize};
use std::ops::ControlFlow;

#[cfg(test)]
#[path = "validate_joint_tests.rs"]
mod joint_tests;

/// Issue kind of two parts whose solids overlap.
pub(crate) const COLLISION: &str = "collision";
/// Issue kind of a part that nothing anchored holds.
pub(crate) const FLOATING_PART: &str = "floating_part";
/// Issue kind of a parameter whose value its range does not take.
pub(crate) const PARAM_OUT_OF_RANGE: &str = "param_out_of_range";
/// Issue kind for a box overlap that only the exact solids can decide.
pub const COLLISION_UNVERIFIED: &str = "collision_unverified";
/// Issue kind of two parts of one bought assembly file whose solids overlap
/// where the file's maker placed them (a fitting on its mounting plate): told,
/// but no collision ([`crate::imported::same_assembly_placement`]).
pub const PURCHASED_ASSEMBLY_CONTACT: &str = "purchased_assembly_contact";

/// Issue kind of a report whose checks did not finish within the program
/// worker's limits: nothing was checked, and nothing was found to pass.
pub const CHECKS_UNVERIFIED: &str = "checks_unverified";

/// Issue kind of a bought part whose STEP file is not read yet: until it is,
/// the part is a point, so what it touches and where it collides are not
/// checked (review 2026-11-24 R1124og-STEP-902).
pub const IMPORT_UNREAD: &str = "import_unread";

/// Issue kind of a report that lists only its first issues and relations:
/// the whole one did not fit the program worker's reply.
pub const REPORT_TRUNCATED: &str = "report_truncated";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// Issue kind of a failed `check()`: the only issue a program model carries.
pub const PROGRAM_CONDITION_FAILED: &str = "program_condition_failed";
/// Issue kind of `alternatives()` of which more than one is made.
pub const ALTERNATIVES_COUNTED: &str = "production_counts_alternatives";
/// Issue kind of a tag of `production()` that no part carries.
pub const PRODUCTION_TAG_UNUSED: &str = "production_tag_unused";

/// An issue as a program worker sends it: only a program's own issue kind is accepted.
#[derive(Deserialize)]
struct DeclaredIssue {
    severity: Severity,
    kind: String,
    parts: Vec<String>,
    message: String,
    #[serde(default)]
    where_mm: Option<([f64; 3], [f64; 3])>,
    hint: String,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    measured: Option<Measured>,
    #[serde(default)]
    source_lines: Vec<crate::SourceLines>,
}

// By hand: a derived reader would tie `kind: &'static str` to the input's lifetime.
impl<'de> Deserialize<'de> for Issue {
    fn deserialize<D: serde::Deserializer<'de>>(reader: D) -> Result<Self, D::Error> {
        let issue = DeclaredIssue::deserialize(reader)?;
        if issue.kind != PROGRAM_CONDITION_FAILED {
            return Err(serde::de::Error::custom(format!(
                "issue kind {:?} is not declared by a program",
                issue.kind
            )));
        }
        Ok(Self {
            severity: issue.severity,
            kind: PROGRAM_CONDITION_FAILED,
            parts: issue.parts,
            message: issue.message,
            where_mm: issue.where_mm,
            hint: issue.hint,
            subject: issue.subject,
            measured: issue.measured,
            source_lines: issue.source_lines,
        })
    }
}

/// The issues of a report from the program worker, of every kind the checks use.
pub(crate) fn report_issues<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Vec<Issue>, D::Error> {
    Vec::<DeclaredIssue>::deserialize(reader)?
        .into_iter()
        .map(|issue| {
            Ok(Issue {
                measured: issue.measured,
                severity: issue.severity,
                kind: crate::wire_names::known(issue.kind)?,
                parts: issue.parts,
                message: issue.message,
                where_mm: issue.where_mm,
                hint: issue.hint,
                subject: issue.subject,
                source_lines: issue.source_lines,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Issue {
    pub severity: Severity,
    pub kind: &'static str,
    pub parts: Vec<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub where_mm: Option<([f64; 3], [f64; 3])>,
    pub hint: String,
    /// The name of the condition, joint, motion or free space the issue is about, the
    /// same whether its check found something or was left open; or the
    /// operations of the part it is about, whatever was measured there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The number the check judged and what it has to be; none where nothing was
    /// measured or no one number tells it, so an open check never looks like one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<Measured>,
    /// The program lines that define the issue's parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_lines: Vec<crate::SourceLines>,
}

/// Bounds of `b` in the frame of `a` when both share one orientation.
pub(crate) fn in_frame_of(a: &Part, b: &Part) -> Option<([f64; 3], [f64; 3])> {
    if !frame::same_orientation(&a.rotation, &b.rotation) {
        return None;
    }
    let origin = a.to_local(b.at_mm);
    let (min, max) = b.local_bounds();
    Some((
        std::array::from_fn(|axis| origin[axis] + min[axis]),
        std::array::from_fn(|axis| origin[axis] + max[axis]),
    ))
}

/// World bounds of the region where the two parts' boxes overlap.
pub(crate) fn overlap(a: &Part, b: &Part) -> Option<([f64; 3], [f64; 3])> {
    let intersect = |(a_min, a_max): ([f64; 3], [f64; 3]), (b_min, b_max): ([f64; 3], [f64; 3])| {
        let min: [f64; 3] = std::array::from_fn(|axis| f64::max(a_min[axis], b_min[axis]));
        let max: [f64; 3] = std::array::from_fn(|axis| f64::min(a_max[axis], b_max[axis]));
        (0..3)
            .all(|axis| max[axis] - min[axis] > CONTACT_FIT_MM)
            .then_some((min, max))
    };
    if let Some(b_local) = in_frame_of(a, b) {
        let (min, max) = intersect(a.local_bounds(), b_local)?;
        return Some(Obb::new(a.at_mm, &a.rotation, min, max).world_bounds());
    }
    if a.obb().separation(&b.obb()) >= -CONTACT_FIT_MM {
        return None;
    }
    frame::common_region(&[a.obb(), b.obb()], CONTACT_FIT_MM)
}

/// Smallest distance between two boxes (0 when they touch or overlap).
pub(crate) fn gap(a: &Part, b: &Part) -> f64 {
    let Some((b_min, b_max)) = in_frame_of(a, b) else {
        let (a, b) = (a.obb(), b.obb());
        let separation = a.separation(&b).max(0.0);
        // The separation is along one axis: past the contact fit two corners
        // may be further apart than it says.
        return if separation > CONTACT_FIT_MM {
            a.distance(&b)
        } else {
            separation
        };
    };
    let (a_min, a_max) = a.local_bounds();
    (0..3)
        .map(|axis| {
            (b_min[axis] - a_max[axis])
                .max(a_min[axis] - b_max[axis])
                .max(0.0)
        })
        .map(|distance| distance * distance)
        .sum::<f64>()
        .sqrt()
}

pub(crate) fn contains(outer: ([f64; 3], [f64; 3]), inner: ([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|axis| {
        inner.0[axis] >= outer.0[axis] - CONTACT_FIT_MM
            && inner.1[axis] <= outer.1[axis] + CONTACT_FIT_MM
    })
}

/// Whether the overlap `region` of `a` and `b` is a threaded fastener
/// screwed into a hole tapped with its own thread: one part has the `thread`
/// attribute (library bolts and threaded rods, the axis their local z) and
/// `thread_from_mm`/`thread_to_mm` (where the thread runs along that z), the
/// other a hole tapped with that size on that axis, and the region runs
/// along the axis from the hole's entry no deeper than the tapped thread and
/// within the fastener's own thread. A fastener of another size, thicker
/// along its thread than the size it names, off the axis, reaching past the
/// thread or with its head sunk into the tapped part still collides.
pub(crate) fn threaded_into(a: &Part, b: &Part, region: ([f64; 3], [f64; 3])) -> bool {
    engages(a, b, region) || engages(b, a, region)
}

fn engages(fastener: &Part, tapped: &Part, (min, max): ([f64; 3], [f64; 3])) -> bool {
    let Some(size) = fastener.attributes.get("thread") else {
        return false;
    };
    let bound = |key: &str| {
        fastener
            .attributes
            .get(key)
            .and_then(|value| value.parse::<f64>().ok())
    };
    let (Some(thread_from), Some(thread_to)) = (bound("thread_from_mm"), bound("thread_to_mm"))
    else {
        return false;
    };
    let axis = frame::apply(&fastener.rotation, [0.0, 0.0, 1.0]);
    let corners: Vec<[f64; 3]> = (0..8)
        .map(|corner| std::array::from_fn(|i| if corner >> i & 1 == 0 { min[i] } else { max[i] }))
        .collect();
    let span = |origin: [f64; 3], direction: [f64; 3]| {
        corners
            .iter()
            .map(|point| dot(*point, direction) - dot(origin, direction))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), depth| {
                (low.min(depth), high.max(depth))
            })
    };
    let (own_low, own_high) = span(fastener.at_mm, axis);
    if own_low < thread_from - CONTACT_FIT_MM || own_high > thread_to + CONTACT_FIT_MM {
        return false;
    }
    // The attributes name the size; along its thread the body must also be no
    // thicker than it (a bolt's head lies outside the thread).
    let Some(nominal_mm) = ketchup_model::document::metric_nominal_diameter(size) else {
        return false;
    };
    let radial_mm = fastener
        .piece_bounds()
        .filter(|(min, max)| {
            max[2] > thread_from + CONTACT_FIT_MM && min[2] < thread_to - CONTACT_FIT_MM
        })
        .flat_map(|(min, max)| [min[0], max[0], min[1], max[1]])
        .fold(0.0_f64, |reach, value| reach.max(value.abs()));
    if radial_mm > nominal_mm / 2.0 + CONTACT_FIT_MM {
        return false;
    }
    tapped
        .finished_holes()
        .any(|(hole, (local_entry, local_inward))| {
            let Some(thread) = hole.thread.as_ref().filter(|thread| &thread.size == size) else {
                return false;
            };
            let entry = tapped.to_world(local_entry);
            let inward = frame::apply(&tapped.rotation, local_inward);
            let offset: [f64; 3] = std::array::from_fn(|i| entry[i] - fastener.at_mm[i]);
            let along = dot(offset, axis);
            let off_axis = (0..3)
                .map(|i| (offset[i] - along * axis[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            if (dot(axis, inward).abs() - 1.0).abs() > ketchup_model::tolerance::ROUNDING
                || off_axis > CONTACT_FIT_MM
            {
                return false;
            }
            let (low, high) = span(entry, inward);
            low >= -CONTACT_FIT_MM && high <= thread.depth_mm + CONTACT_FIT_MM
        })
}

/// True when the volume `a` and `b`'s boxes share lies in a pocket of either,
/// tested in that part's own frame: the pocket of a turned part is a turned
/// box, not its larger world bounds (review PRG-4). The shared volume is
/// convex, so its vertices inside the pocket put all of it there.
pub(crate) fn seated_in_pocket(a: &Part, b: &Part) -> bool {
    let shared = frame::intersection_vertices(&[a.obb(), b.obb()], CONTACT_FIT_MM);
    !shared.is_empty()
        && [a, b].into_iter().any(|part| {
            part.finished_pockets().any(|(_, corners)| {
                let (min, max) = corners.iter().fold(
                    ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
                    |(min, max), corner| {
                        (
                            std::array::from_fn(|i| min[i].min(corner[i])),
                            std::array::from_fn(|i| max[i].max(corner[i])),
                        )
                    },
                );
                shared.iter().all(|vertex| {
                    let local = part.to_local(*vertex);
                    (0..3).all(|i| {
                        local[i] >= min[i] - CONTACT_FIT_MM && local[i] <= max[i] + CONTACT_FIT_MM
                    })
                })
            })
        })
}

/// False when `a`'s booleans certainly removed the volume it shares with `b`:
/// `a` had `b` itself subtracted, or one subtracted plain box tool covers the
/// whole shared volume, or an intersect tool leaves none of it. Each tool
/// stands where it is on the finished part.
pub(crate) fn booleans_leave_overlap(a: &Part, b: &Part) -> bool {
    if a.subtracts(b) {
        return false;
    }
    let shared = [a.obb(), b.obb()];
    let corners = frame::intersection_vertices(&shared, CONTACT_FIT_MM);
    a.finished_booleans().all(|(boolean, finished)| {
        let tool = &boolean.tool;
        match boolean.kind {
            // Only a plain box is exactly its bounding box; anything else
            // removes less, so it cannot prove the overlap gone.
            ProgramBooleanKind::Subtract => {
                !(is_box(tool)
                    && tool.booleans().next().is_none()
                    && !corners.is_empty()
                    && corners
                        .iter()
                        .all(|corner| finished.contains(*corner, CONTACT_FIT_MM)))
            }
            // The tool's box holds the whole tool, so no common volume with
            // the box means none with the tool.
            ProgramBooleanKind::Intersect => {
                frame::common_region(&[shared[0], shared[1], finished], CONTACT_FIT_MM).is_some()
            }
            // Joining adds volume; it removes none.
            ProgramBooleanKind::Union => true,
        }
    })
}

/// Half-spaces `normal · x <= offset` that `part` keeps after a plain box
/// subtracted from it crosses its box through one face only (a trim): the
/// box then removes exactly everything beyond that face.
fn kept_half_spaces(part: &Part) -> Vec<([f64; 3], f64)> {
    let corners = frame::intersection_vertices(&[part.obb()], CONTACT_FIT_MM);
    part.finished_booleans()
        .filter(|(boolean, _)| {
            boolean.kind == ProgramBooleanKind::Subtract
                && is_box(&boolean.tool)
                && boolean.tool.booleans().next().is_none()
        })
        .filter_map(|(_, finished)| {
            let mut crossing = finished.planes().into_iter().filter(|(normal, offset)| {
                corners
                    .iter()
                    .any(|corner| dot(*normal, *corner) > offset + CONTACT_FIT_MM)
            });
            match (crossing.next(), crossing.next()) {
                (Some((normal, offset)), None) => Some((normal.map(|value| -value), -offset)),
                _ => None,
            }
        })
        .collect()
}

/// Whether trims leave `a` and `b` no common volume, as the two halves of a
/// split: their boxes and kept half-spaces share at most a face.
pub(crate) fn trims_separate(a: &Part, b: &Part) -> bool {
    let trims: Vec<_> = kept_half_spaces(a)
        .into_iter()
        .chain(kept_half_spaces(b))
        .collect();
    if trims.is_empty() {
        return false;
    }
    let planes: Vec<_> = a
        .obb()
        .planes()
        .into_iter()
        .chain(b.obb().planes())
        .chain(trims)
        .collect();
    let vertices = frame::polytope_vertices(&planes, CONTACT_FIT_MM);
    vertices.is_empty()
        || planes.iter().any(|(normal, _)| {
            let along = vertices.iter().map(|vertex| dot(*normal, *vertex));
            let (low, high) = along
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                    (low.min(value), high.max(value))
                });
            high - low <= CONTACT_FIT_MM
        })
}

/// Whether the solid of `part`, before booleans, is exactly its box: an
/// extrusion of an axis-aligned rectangle, with no cut, finish or moved face.
pub(crate) fn is_box(part: &Part) -> bool {
    let plain = !part.has_shaping();
    plain
        && match &part.body {
            ProgramPartBody::Extrusion { segments, .. }
                if segments.iter().all(ProgramProfileSegment::is_line) =>
            {
                let (min, max) = part.local_bounds();
                let (width, depth) = (max[0] - min[0], max[1] - min[1]);
                let doubled_area: f64 = segments
                    .iter()
                    .map(|s| s.start_mm[0] * s.end_mm[1] - s.end_mm[0] * s.start_mm[1])
                    .sum();
                (doubled_area.abs() / 2.0 - width * depth).abs() <= CONTACT_FIT_MM * (width + depth)
            }
            ProgramPartBody::Profile { .. }
            | ProgramPartBody::Extrusion { .. }
            | ProgramPartBody::Revolve { .. }
            | ProgramPartBody::Sweep { .. }
            | ProgramPartBody::Loft { .. }
            | ProgramPartBody::Imported(_) => false,
        }
}

/// Whether boxes alone cannot decide if the solids of `a` and `b` overlap.
/// Two boxes overlap by a convex volume; one box tool subtracted from it or
/// intersected with it leaves a decidable convex question, which
/// `booleans_leave_overlap` already answered. Profile bodies, and two or more
/// tools reaching into the shared volume, need the exact solids.
pub(crate) fn needs_exact_shapes(a: &Part, b: &Part) -> bool {
    if [a, b].iter().any(|part| {
        !is_box(part) || part.holes().next().is_some() || part.pockets().next().is_some()
    }) {
        return true;
    }
    let shared = [a.obb(), b.obb()];
    let mut reaching =
        a.finished_booleans()
            .chain(b.finished_booleans())
            .filter(|(_, finished)| {
                frame::common_region(&[shared[0], shared[1], *finished], CONTACT_FIT_MM).is_some()
            });
    match (reaching.next(), reaching.next()) {
        (None, _) => false,
        (Some((boolean, _)), None) => {
            !is_box(&boolean.tool) || boolean.tool.booleans().next().is_some()
        }
        (Some(_), Some(_)) => true,
    }
}

/// `+ 0.0` folds `-0.0` into `0.0`: a coordinate a hair below zero (which side
/// depends on the platform's sin/cos) must print the same everywhere.
fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// How many overlapping pairs of parts [`collisions`] lists before it stops
/// looking: a loop placing every part at the same spot overlaps each with
/// every other, and checking each pair took minutes (review 2026-11-22
/// R1122ac-PG-1102: 1 000 parts at the origin, 28 s and 499 500 issues).
const MAX_COLLISIONS: usize = 100;

/// How many pairs whose boxes overlap but whose solids only the exact shapes
/// settle [`collisions`] lists before it stops looking. Counted apart from
/// [`MAX_COLLISIONS`]: a model of many turned members seated on others has hundreds,
/// none of them a collision once the window measures the solids.
const MAX_UNVERIFIED_COLLISIONS: usize = 2_000;

/// The issue in place of overlapping pairs past `limit` of kind `kind`.
fn too_many_collisions(kind: &'static str, limit: usize) -> Issue {
    let (severity, what, rest) = if kind == COLLISION_UNVERIFIED {
        (
            Severity::Warning,
            "pairs of parts whose bounding boxes overlap",
            "the rest not, though the search for collisions went on past them",
        )
    } else {
        (
            Severity::Error,
            "pairs of parts overlap",
            "the rest of the pairs not checked",
        )
    };
    Issue {
        measured: None,
        source_lines: Vec::new(),
        subject: None,
        severity,
        kind,
        parts: Vec::new(),
        message: format!("more than {limit} {what}; the first {limit} are listed and {rest}"),
        where_mm: None,
        hint: "Parts placed in a loop that does not move them lie on top of each other: give \
               each its own place, then check again."
            .to_owned(),
    }
}

fn collisions(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    let bounds: Vec<_> = model.parts.iter().map(Part::world_bounds).collect();
    let solids = (0..model.parts.len())
        .filter(|i| model.parts[*i].is_solid())
        .collect();
    let (mut collided, mut unverified) = (0, 0);
    // Solids whose bounds do not meet on some axis do not overlap.
    near_pairs(&bounds, solids, 0.0, |left, right| {
        if bounds[right].0[0] >= bounds[left].1[0] - CONTACT_FIT_MM {
            return ControlFlow::Continue(());
        }
        let before = issues.len();
        // Past the listed unverified pairs the search goes on without listing
        // them: a collision further on must still fail the program (review
        // 2026-11-24 R1124og-PG-903, a loop of drilled parts hid one).
        let list_unverified = unverified < MAX_UNVERIFIED_COLLISIONS;
        let pair = (&model.parts[left], &model.parts[right]);
        // Once more are known than are listed, a pair only the exact solids
        // settle, without their answer, is a collision only when the boxes
        // prove it (R1126og-PG-1101): skip the rest of the cost.
        if unverified > MAX_UNVERIFIED_COLLISIONS
            && needs_exact_shapes(pair.0, pair.1)
            && exact.between(pair.0, pair.1).is_none()
            && crate::certain_overlap::certain_overlap_mm3(pair.0, pair.1).is_none()
        {
            return ControlFlow::Continue(());
        }
        if collision(model, exact, pair, list_unverified, issues) {
            unverified += 1;
        }
        let Some(found) = issues.get(before) else {
            return ControlFlow::Continue(());
        };
        if found.kind == COLLISION_UNVERIFIED {
            unverified += 1;
            return ControlFlow::Continue(());
        }
        collided += 1;
        if collided <= MAX_COLLISIONS {
            return ControlFlow::Continue(());
        }
        issues.truncate(before);
        issues.push(too_many_collisions("collision", MAX_COLLISIONS));
        ControlFlow::Break(())
    });
    if unverified > MAX_UNVERIFIED_COLLISIONS {
        issues.push(too_many_collisions(
            COLLISION_UNVERIFIED,
            MAX_UNVERIFIED_COLLISIONS,
        ));
    }
}

/// Reports the overlap of parts `a` and `b` that nothing allows; one only the
/// exact solids settle just when `list_unverified`, and whether it left such
/// an overlap out.
fn collision(
    model: &ProgramModel,
    exact: &ExactShapes,
    (a, b): (&Part, &Part),
    list_unverified: bool,
    issues: &mut Vec<Issue>,
) -> bool {
    if model.are_alternatives(a, b) {
        return false;
    }
    let Some(region) = overlap(a, b) else {
        return false;
    };
    if !booleans_leave_overlap(a, b) || !booleans_leave_overlap(b, a) || trims_separate(a, b) {
        return false;
    }
    let seated = seated_in_pocket(a, b);
    let declared = model.joints.iter().any(|joint| {
        joint.parts.contains(&a.name)
            && joint.parts.contains(&b.name)
            && joint
                .volume_mm
                .is_some_and(|volume| contains(volume, region))
    });
    if seated || declared || threaded_into(a, b, region) {
        return false;
    }
    let (min, max) = region;
    if crate::imported::same_part_twice(a, b) {
        issues.push(Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: None,
            severity: Severity::Error,
            kind: COLLISION,
            parts: vec![a.name.clone(), b.name.clone()],
            message: format!(
                "{} and {} are the same part of {:?} placed twice in one place: their \
                 solids overlap whole, and the hardware list counts the part once",
                a.name,
                b.name,
                a.imported().map_or("", |import| import.file.as_str())
            ),
            where_mm: Some((min.map(round), max.map(round))),
            hint: "Keep one of them; two `part=` names may name one part of the file \
                   (by its product and by its placement)."
                .to_owned(),
        });
        return false;
    }
    if needs_exact_shapes(a, b) {
        match exact.between(a, b) {
            Some(pair) if pair.penetrating() && crate::imported::same_assembly_placement(a, b) => {
                issues.push(Issue {
                    measured: Some(Measured::of(pair.common_volume_mm3, "mm³")),
                    source_lines: Vec::new(),
                    subject: None,
                    severity: Severity::Warning,
                    kind: PURCHASED_ASSEMBLY_CONTACT,
                    parts: vec![a.name.clone(), b.name.clone()],
                    message: format!(
                        "the solids of {} and {} overlap ({} mm³) where their assembly file \
                         places them: a contact in the bought assembly, not a collision",
                        a.name,
                        b.name,
                        (pair.common_volume_mm3 * 10.0).round() / 10.0
                    ),
                    where_mm: Some((min.map(round), max.map(round))),
                    hint: "Nothing to fix in the program: the file's maker assembled them so."
                        .to_owned(),
                });
                return false;
            }
            Some(pair) if pair.penetrating() => {
                issues.push(Issue {
                    measured: Some(Measured::of(pair.common_volume_mm3, "mm³")),
                    source_lines: Vec::new(),
                    subject: None,
                    severity: Severity::Error,
                    kind: COLLISION,
                    parts: vec![a.name.clone(), b.name.clone()],
                    message: format!(
                        "the solids of {} and {} overlap ({} mm³)",
                        a.name,
                        b.name,
                        (pair.common_volume_mm3 * 10.0).round() / 10.0
                    ),
                    where_mm: Some((min.map(round), max.map(round))),
                    hint: "Move or resize one part so they only touch, or subtract one \
                           from the other, or declare a joint with a volume."
                        .to_owned(),
                });
                return false;
            }
            Some(_) => return false,
            None => {}
        }
        if let Some(volume) = crate::certain_overlap::certain_overlap_mm3(a, b) {
            issues.push(Issue {
                measured: Some(Measured::of(volume, "mm³").bounded(Some(Bound::AtLeast))),
                source_lines: Vec::new(),
                subject: None,
                severity: Severity::Error,
                kind: COLLISION,
                parts: vec![a.name.clone(), b.name.clone()],
                message: format!(
                    "the solids of {} and {} overlap by at least {} mm³: their boxes share \
                     more than their holes, pockets and subtracted tools can remove",
                    a.name,
                    b.name,
                    volume.round()
                ),
                where_mm: Some((min.map(round), max.map(round))),
                hint: "Move or resize one part so they only touch, or cut a pocket/groove \
                       for the other part, or declare a joint with a volume."
                    .to_owned(),
            });
            return false;
        }
        if !list_unverified {
            return true;
        }
        issues.push(Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: None,
            severity: Severity::Warning,
            kind: COLLISION_UNVERIFIED,
            parts: vec![a.name.clone(), b.name.clone()],
            message: format!(
                "the bounding boxes of {} and {} overlap by {} x {} x {} mm; \
                 whether the solids themselves overlap needs the exact shapes",
                a.name,
                b.name,
                round(max[0] - min[0]),
                round(max[1] - min[1]),
                round(max[2] - min[2]),
            ),
            where_mm: Some((min.map(round), max.map(round))),
            hint: "The Kečup window (program apply) settles this on the exact solids; \
                   a box-only check cannot."
                .to_owned(),
        });
        return false;
    }
    issues.push(Issue {
        measured: None,
        source_lines: Vec::new(),
        subject: None,
        severity: Severity::Error,
        kind: COLLISION,
        parts: vec![a.name.clone(), b.name.clone()],
        message: format!(
            "{} and {} overlap by {} x {} x {} mm",
            a.name,
            b.name,
            round(max[0] - min[0]),
            round(max[1] - min[1]),
            round(max[2] - min[2]),
        ),
        where_mm: Some((min.map(round), max.map(round))),
        hint: "Move or resize one part so they only touch, or cut a pocket/groove \
               for the other part, or declare a joint with a volume."
            .to_owned(),
    });
    false
}

fn holes(model: &ProgramModel, exceptions: &mut Exceptions<'_>, issues: &mut Vec<Issue>) {
    for part in &model.parts {
        let least = crate::workshop::wall_kept(model, part);
        part_holes(part, least, exceptions, issues);
    }
}

/// The hole checks of `part`, keeping `least` mm behind a blind hole and
/// between holes from opposite sides, but for what `exceptions` accept.
pub(crate) fn part_holes(
    part: &Part,
    least: f64,
    exceptions: &mut Exceptions<'_>,
    issues: &mut Vec<Issue>,
) {
    crate::opposing_holes::issues(part, least, exceptions, issues);
    // Only the faces' spans are read; trimming every hole out of every
    // face first made a part with n holes cost O(n²) polygon booleans.
    let faces = part.holes().next().map(|_| part.face_spans());
    // A rounded inner corner has material behind a hole that a sharp one lacks.
    let finished = crate::workshop::drawn(part).part;
    let mut unverified: Vec<(&str, [f64; 3])> = Vec::new();
    for (hole, (local_entry, local_inward)) in part.finished_holes() {
        let radius = hole.diameter_mm / 2.0;
        let entry = part.to_world(local_entry);
        let inward = frame::apply(&part.rotation, local_inward);
        let span = part.reach(inward) - dot(entry, inward);
        // The hole's circle, in face coordinates, must lie on the face.
        let fit = faces
            .as_ref()
            .and_then(|faces| faces.iter().find(|face| face.name == hole.face))
            .map(|face| {
                let at = face.coordinates(local_entry);
                let reach = match face.kind {
                    FaceKind::Planar => [radius, radius],
                    FaceKind::Cylindrical { radius_mm } => {
                        [(radius / radius_mm).to_degrees(), radius]
                    }
                };
                // How far the rim goes past the end of the face it goes past most.
                let past = |i: usize, at: f64| {
                    (face.min[i] - at + reach[i]).max(at + reach[i] - face.max[i])
                };
                let around = match face.kind {
                    FaceKind::Planar => past(0, at[0]),
                    // All the way round it has no end.
                    FaceKind::Cylindrical { .. }
                        if face.max[0] - face.min[0] >= 360.0 - APPROXIMATION =>
                    {
                        f64::NEG_INFINITY
                    }
                    // An angle just before the first one is read as a whole turn later.
                    FaceKind::Cylindrical { radius_mm } => {
                        past(0, at[0]).min(past(0, at[0] - 360.0)).to_radians() * radius_mm
                    }
                };
                (around.max(past(1, at[1])), at, face)
            });
        let off_face = matches!(fit, Some((past, ..)) if past > CONTACT_FIT_MM);
        // The hole ends in the material on its axis and rim, which a cut,
        // pocket or boolean behind it can cut short (reviews PG-4, PG-11, run
        // 1754). Only up to a wall past a blind hole's end matters to the
        // checks below. A rim already off the face is reported as such, not
        // again as missing material; one that a round face falls away from
        // past the hole's end meets none.
        let falls_away = matches!(fit, Some((_, _, face)) if matches!(
            face.kind,
            FaceKind::Cylindrical { radius_mm } if radius < radius_mm
                && radius_mm - (radius_mm * radius_mm - radius * radius).sqrt() >= hole.depth_mm
        ));
        let rim = if off_face || falls_away { 0.0 } else { radius };
        let depth = hole.depth_mm;
        // What is not followed has at most the body's thickness, which can
        // settle a hole on its own.
        let mut bound = None;
        let thickness = if !hole.through {
            let limit = span.min(depth + least + 1.0);
            finished
                .behind_blind(local_entry, local_inward, rim, depth, limit)
                .map(|(material, _)| material)
                .or_else(|| {
                    bound = Some(Bound::AtMost);
                    (span - depth < least - CONTACT_FIT_MM).then_some(span)
                })
        } else if depth >= span - CONTACT_FIT_MM {
            Some(span)
        } else {
            finished.last_material(local_entry, local_inward, rim, depth, span)
        };
        if let Some((past, at, face)) = fit.filter(|_| off_face) {
            issues.push(Issue {
                measured: Some(Measured::of(past, "mm").required(Comparison::AtMost, 0.0)),
                source_lines: Vec::new(),
                subject: Some(hole.id.clone()),
                severity: Severity::Error,
                kind: "hole_outside_face",
                parts: vec![part.name.clone()],
                message: format!(
                    "hole {} (d{}) at ({}, {}) on face {} of {} does not fit on the face, which spans {} x {}: it goes {} mm past its edge",
                    hole.id,
                    hole.diameter_mm,
                    round(at[0]),
                    round(at[1]),
                    hole.face,
                    part.name,
                    round(face.max[0] - face.min[0]),
                    round(face.max[1] - face.min[1]),
                    round(past),
                ),
                where_mm: Some((entry.map(round), entry.map(round))),
                hint: "Move the hole inside the face or enlarge the part.".to_owned(),
            });
        }
        let Some(thickness) = thickness else {
            unverified.push((&hole.id, entry));
            continue;
        };
        // The wall behind a blind hole; negative: how far it goes past the material.
        let wall_left = |thickness: f64| {
            Measured::of(thickness - hole.depth_mm, "mm")
                .bounded(bound)
                .required(Comparison::AtLeast, least)
        };
        if hole.through && hole.depth_mm < thickness - CONTACT_FIT_MM {
            issues.push(Issue {
                measured: Some(
                    Measured::of(hole.depth_mm, "mm").required(Comparison::AtLeast, thickness),
                ),
                source_lines: Vec::new(),
                subject: Some(hole.id.clone()),
                severity: Severity::Error,
                kind: "through_hole_too_shallow",
                parts: vec![part.name.clone()],
                message: format!(
                    "through hole {} is {} mm deep but {} spans {} mm along the drilling direction",
                    hole.id,
                    round(hole.depth_mm),
                    part.name,
                    round(thickness),
                ),
                where_mm: Some((entry.map(round), entry.map(round))),
                hint: "Increase depth to cross the part, or use through=False for a blind hole."
                    .to_owned(),
            });
        } else if !hole.through && hole.depth_mm >= thickness - CONTACT_FIT_MM {
            issues.push(Issue {
                measured: Some(wall_left(thickness)),
                source_lines: Vec::new(),
                subject: Some(hole.id.clone()),
                severity: Severity::Error,
                kind: "hole_breaks_through",
                parts: vec![part.name.clone()],
                message: format!(
                    "hole {} is {} mm deep but {} is only {} mm thick there",
                    hole.id,
                    round(hole.depth_mm),
                    part.name,
                    round(thickness),
                ),
                where_mm: Some((entry.map(round), entry.map(round))),
                hint:
                    "Reduce depth or increase thickness; use through=True only for an intentional through hole."
                        .to_owned(),
            });
        } else if !hole.through && thickness - hole.depth_mm < least - CONTACT_FIT_MM {
            let miss = Miss {
                kind: HOLE_WALL_TOO_THIN,
                operations: vec![hole.id.clone()],
                side: None,
                face: None,
                measured_mm: thickness - hole.depth_mm,
                bound,
                limit_mm: Some(least),
                assumes: None,
            };
            let Some(note) = exceptions.missed(&part.name, &miss, None) else {
                continue;
            };
            issues.push(Issue {
                measured: Some(miss.measured()),
                source_lines: Vec::new(),
                subject: Some(miss.subject()),
                severity: Severity::Warning,
                kind: HOLE_WALL_TOO_THIN,
                parts: vec![part.name.clone()],
                message: format!(
                    "hole {} is {} mm deep in {} mm of {}, leaving {} mm; keep at least {} mm{note}",
                    hole.id,
                    round(hole.depth_mm),
                    round(thickness),
                    part.name,
                    round(thickness - hole.depth_mm),
                    round(least),
                ),
                where_mm: Some((entry.map(round), entry.map(round))),
                hint: "Drill shallower (dowels() splits a dowel so a board's face keeps a third of its thickness) or use a thicker part."
                    .to_owned()
                    + &miss.offer(&part.name),
            });
        }
    }
    if let Some((_, first)) = unverified.first() {
        issues.push(Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: None,
            severity: Severity::Warning,
            kind: HOLE_UNVERIFIED,
            parts: vec![part.name.clone()],
            message: format!(
                "how thick {} is at {} is not known, so neither whether a blind hole breaks through or leaves {} mm, nor whether a through hole crosses it",
                part.name,
                first_named(unverified.iter().map(|(id, _)| *id)),
                round(least),
            ),
            where_mm: Some((first.map(round), first.map(round))),
            hint: "No finding against the holes: do not move or redrill them for this. Not followed are shell(), a push_pull() of a curved or already cut face, and swept, lofted, partly revolved and imported bodies and tools; trim(), split(), cut(), pocket() and booleans with boxes, extrusions and full revolves are."
                .to_owned(),
        });
    }
}

/// `names` as a list that ends after the first eight.
fn first_named<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
    const MOST: usize = 8;
    let more = names.len().saturating_sub(MOST);
    let named = names.take(MOST).collect::<Vec<_>>().join(", ");
    if more == 0 {
        named
    } else {
        format!("{named} and {more} more")
    }
}

/// The least material a blind hole must leave behind it before the far
/// side shows or breaks out (a 13 mm hinge cup in a 16 mm door leaves 3 mm),
/// unless the part's workshop keeps more.
pub(crate) const THIN_WALL_MM: f64 = 3.0;
/// How thick a part is at a hole is not known.
pub const HOLE_UNVERIFIED: &str = "hole_unverified";
/// Less than that is left behind a blind hole.
pub(crate) const HOLE_WALL_TOO_THIN: &str = "hole_wall_too_thin";

/// A joint whose parts' solids were not measured, and whose boxes do not tell
/// whether it reaches from one to the other.
pub const JOINT_UNVERIFIED: &str = "joint_unverified";

/// Issue kind of a part of a `load_path()` that does not pass its weight down.
pub(crate) const MEMBER_NOT_CARRIED: &str = "member_not_carried";

/// Issue kind of a joint whose parts are further apart than it allows.
pub(crate) const JOINT_WITHOUT_CONTACT: &str = "joint_without_contact";

/// Whether the solids of `a` and `b` are known to be as far apart as their
/// boxes, or to overlap, without measuring them.
pub(crate) fn boxes_settle(a: &Part, b: &Part) -> bool {
    box_is_solid(a) && box_is_solid(b)
        || facing_mm2(a, b).is_some()
        || certain_overlap_mm3(a, b).is_some()
}

/// Whether the faces of `part` bound its finished solid: they follow its body
/// and its holes.
pub(crate) fn only_drilled(part: &Part) -> bool {
    (part.operations.iter()).all(|operation| matches!(operation, ProgramOperation::Hole(_)))
}

fn joints<'a>(
    model: &'a ProgramModel,
    exact: &ExactShapes,
    issues: &mut Vec<Issue>,
    faces: &mut ContactFaces<'a>,
) {
    for joint in &model.joints {
        let (Some(a), Some(b)) = (model.part(&joint.parts[0]), model.part(&joint.parts[1])) else {
            continue;
        };
        // What a part read from a file not read yet touches is not known.
        if a.unread_import().is_some() || b.unread_import().is_some() {
            continue;
        }
        let answer = exact.decides(a, b);
        // `None`: apart by an unknown clearance above the contact tolerance.
        let apart = match answer {
            Some(pair) => match pair.gap_mm() {
                Some(gap) => (gap > joint.max_gap_mm + CONTACT_FIT_MM).then_some(Some(gap)),
                // Solids are no closer than their boxes, so the boxes' gap is
                // a least clearance: one past the allowed gap is a joint
                // without contact (review 2026-11-26 R1126ac-PG-1200).
                None => {
                    let boxes = gap(a, b);
                    Some((boxes > joint.max_gap_mm + CONTACT_FIT_MM).then_some(boxes))
                }
            },
            // Boxes within the allowed gap settle it before any face is
            // measured.
            None => {
                let gap = gap(a, b);
                (gap > joint.max_gap_mm + CONTACT_FIT_MM
                    && faces.contact(a, b).is_none()
                    && overlap(a, b).is_none())
                .then_some(Some(gap))
            }
        };
        let mut measured = None;
        let why = match apart {
            // The boxes' gap is only a least one of cut or shaped solids
            // (review run 1757: 4 mm said of solids 104 mm apart).
            Some(Some(gap)) => {
                let settled =
                    answer.is_some_and(|pair| pair.gap_mm().is_some()) || boxes_settle(a, b);
                let least = if settled { "" } else { "at least " };
                measured = Some(
                    Measured::of(gap, "mm")
                        .bounded((!settled).then_some(Bound::AtLeast))
                        .required(Comparison::AtMost, joint.max_gap_mm),
                );
                Some(format!("they are {least}{} mm apart", round(gap)))
            }
            Some(None) if boxes_settle(a, b) => continue,
            Some(None) if joint.max_gap_mm <= CONTACT_FIT_MM => {
                Some("their solids do not touch".to_owned())
            }
            // Boxes within the gap that share no face (R1126ac P3: two cubes
            // meeting at an edge passed as joined).
            None if meet_without_face(a, b) => {
                Some("they meet only at an edge or a corner".to_owned())
            }
            // The boxes are within the gap, the solids perhaps not (review run
            // 1755: a post trimmed 100 mm short of its mate passed as joined).
            Some(None) => None,
            None if answer.is_none()
                && !boxes_settle(a, b)
                && !(only_drilled(a) && only_drilled(b) && faces.contact(a, b).is_some()) =>
            {
                None
            }
            _ => continue,
        };
        let (severity, kind, message, hint) = match why {
            Some(why) => (
                Severity::Error,
                JOINT_WITHOUT_CONTACT,
                format!(
                    "joint {} connects {} and {}, but {why} (allowed gap {} mm)",
                    joint.name, a.name, b.name, joint.max_gap_mm
                ),
                "Move the parts face to face or remove the joint.",
            ),
            None => (
                Severity::Warning,
                JOINT_UNVERIFIED,
                format!(
                    "joint {} connects {} and {}, but how far apart their solids are was not measured (allowed gap {} mm)",
                    joint.name, a.name, b.name, joint.max_gap_mm
                ),
                MEASURE_THE_SOLIDS,
            ),
        };
        issues.push(Issue {
            measured,
            source_lines: Vec::new(),
            subject: Some(joint.name.clone()),
            severity,
            kind,
            parts: joint.parts.to_vec(),
            message,
            where_mm: Some((
                std::array::from_fn(|i| a.world_bounds().0[i].min(b.world_bounds().0[i])),
                std::array::from_fn(|i| a.world_bounds().1[i].max(b.world_bounds().1[i])),
            )),
            hint: hint.to_owned(),
        });
    }
}

/// Whether the boxes of `a` and `b`, turned alike, overlap along fewer than two
/// axes: then they meet at most along an edge or at a corner, and no face of one
/// can lie on a face of the other, whatever their solids inside the boxes are.
/// Parts turned differently are not decided here.
pub(crate) fn meet_without_face(a: &Part, b: &Part) -> bool {
    let Some((b_min, b_max)) = in_frame_of(a, b) else {
        return false;
    };
    let (a_min, a_max) = a.local_bounds();
    (0..3)
        .filter(|&axis| {
            a_max[axis].min(b_max[axis]) - a_min[axis].max(b_min[axis]) > CONTACT_FIT_MM
        })
        .count()
        < 2
}

/// `value` against the end of the range of `param` it passes, both as given: rounded,
/// a factor of a few ten-thousandths would read as its limit (review run 2018).
fn past_its_range(param: &Param, value: f64) -> Option<Measured> {
    let (comparison, end) = match (param.min, param.max) {
        (Some(min), _) if value < min => (Comparison::AtLeast, min),
        (_, Some(max)) if value > max => (Comparison::AtMost, max),
        _ => return None,
    };
    Some(Measured {
        required: Some(Required {
            comparison,
            value: end,
            tolerance: None,
        }),
        ..param.measured(value)
    })
}

fn params(model: &ProgramModel, issues: &mut Vec<Issue>) {
    for param in &model.params {
        if let Some(value) = param.refused_override {
            let refused = crate::eval::number_text(value);
            // A count given 2.5 is refused as one outside its range is
            // (review 2026-11-06 r23 P3: it failed the whole program); one
            // refused for both is told both (review 2026-11-07 P3).
            let outside = param.min.is_some_and(|min| value < min)
                || param.max.is_some_and(|max| value > max);
            let whole = crate::eval::is_whole_override(param, value);
            let bounds = crate::eval::range_text(param.min, param.max);
            let range = format!("is outside {bounds}");
            let (why, hint) = match (outside, whole) {
                (true, true) => (
                    range,
                    "Set a value inside the declared range, or widen the range.".to_owned(),
                ),
                // Widening the range takes no fraction either (review r26 P3):
                // the whole number of the range nearest it.
                (true, false) => {
                    let mut nearest = value.round();
                    if let Some(max) = param.max {
                        nearest = nearest.min(max.floor());
                    }
                    if let Some(min) = param.min {
                        nearest = nearest.max(min.ceil());
                    }
                    (
                        format!("{range} and {}", crate::eval::WHOLE_ONLY),
                        format!("Set a whole number inside {bounds}, as {nearest}."),
                    )
                }
                (false, _) => (
                    crate::eval::WHOLE_ONLY.to_owned(),
                    "Set a whole number, or drop whole = True from the param.".to_owned(),
                ),
            };
            issues.push(Issue {
                // Refused for its fraction too, it has no one number.
                measured: past_its_range(param, value).filter(|_| whole),
                source_lines: Vec::new(),
                subject: Some(param.name.clone()),
                severity: Severity::Error,
                kind: PARAM_OUT_OF_RANGE,
                parts: Vec::new(),
                message: format!(
                    "param {} = {refused} {why}; the default {} is used",
                    param.name,
                    crate::eval::number_text(param.default),
                ),
                where_mm: None,
                hint,
            });
        }
        let low = param.min.is_some_and(|min| param.value < min);
        let high = param.max.is_some_and(|max| param.value > max);
        if low || high {
            issues.push(Issue {
                measured: past_its_range(param, param.value),
                source_lines: Vec::new(),
                subject: Some(param.name.clone()),
                severity: Severity::Error,
                kind: PARAM_OUT_OF_RANGE,
                parts: Vec::new(),
                message: format!(
                    "param {} = {} is outside {}",
                    param.name,
                    crate::eval::number_text(param.value),
                    crate::eval::range_text(param.min, param.max),
                ),
                where_mm: None,
                hint: "Choose a value inside the declared range.".to_owned(),
            });
        }
    }
}

/// Parts that neither rest on z = 0 nor touch, through other parts, something
/// that does. Contact is face contact or a declared joint.
fn support<'a>(
    model: &'a ProgramModel,
    exact: &ExactShapes,
    issues: &mut Vec<Issue>,
    faces: &mut ContactFaces<'a>,
) {
    if !model.looks_for_floating_parts() {
        return;
    }
    let count = model.parts.len();
    let floor = model.floor_z_mm.unwrap_or(0.0);
    let grounded = model.grounded_parts();
    // None: whether it stands on the floor is not known.
    let supported: Vec<Option<bool>> = model
        .parts
        .iter()
        .map(|part| {
            if grounded.contains(&part.name) {
                Some(true)
            } else {
                on_floor(part, floor)
            }
        })
        .collect();
    // Which parts touch or are joined, through each other, as groups; a part
    // is supported where its group holds one that stands. A pair already in
    // one group is not measured (review 2026-11-22 R1122ac-PG-1102: 1 000
    // parts at one spot measured 499 500 contacts). Joints are grouped first,
    // so a jointed pair's faces are not measured either.
    let mut groups: Vec<usize> = (0..count).collect();
    let index: std::collections::BTreeMap<&str, usize> = model
        .parts
        .iter()
        .enumerate()
        .map(|(item, part)| (part.name.as_str(), item))
        .collect();
    for joint in &model.joints {
        let (Some(&left), Some(&right)) = (
            index.get(joint.parts[0].as_str()),
            index.get(joint.parts[1].as_str()),
        ) else {
            continue;
        };
        let (part, other) = (&model.parts[left], &model.parts[right]);
        let reach = joint.max_gap_mm + CONTACT_FIT_MM;
        // Solids known only to be apart are as far apart as their boxes where
        // those settle it: a drilled door across its reveal.
        let reaches = |pair: crate::exact::ExactPair| match pair.gap_mm() {
            Some(gap) => gap <= reach,
            None => boxes_settle(part, other),
        };
        if gap(part, other) <= reach && exact.decides(part, other).is_none_or(reaches) {
            join(&mut groups, left, right);
        }
    }
    let bounds: Vec<_> = model.parts.iter().map(Part::world_bounds).collect();
    let solids = (0..count).filter(|i| model.parts[*i].is_solid()).collect();
    near_pairs(&bounds, solids, CONTACT_FIT_MM, |left, right| {
        if root(&groups, left) == root(&groups, right) {
            return ControlFlow::Continue(());
        }
        let (part, other) = (&model.parts[left], &model.parts[right]);
        let touching = match exact.decides(part, other) {
            Some(pair) => pair.in_contact(),
            None => {
                faces.contact(part, other).is_some()
                    || overlap(part, other).is_some()
                    || ((part.is_rotated() || other.is_rotated())
                        && gap(part, other) <= CONTACT_FIT_MM)
            }
        };
        if touching {
            join(&mut groups, left, right);
        }
        ControlFlow::Continue(())
    });
    let standing: std::collections::BTreeSet<usize> = (0..count)
        .filter(|item| supported[*item] == Some(true))
        .map(|item| root(&groups, item))
        .collect();
    let unsure: std::collections::BTreeMap<usize, usize> = (0..count)
        .filter(|item| supported[*item].is_none())
        .map(|item| (root(&groups, item), item))
        .collect();
    // A bought part whose file is not read yet is a point: what it touches is
    // not known, which the statics and collisions say, not that it floats
    // (review 2026-11-24 R1124og-STEP-902). Nor is what rests on it known: a
    // part on one was said to float (review 2026-11-26 R1126ac P3).
    let any_unread = model
        .parts
        .iter()
        .any(|part| part.unread_import().is_some());
    for (index, part) in model.parts.iter().enumerate() {
        if part.is_solid() && !any_unread && !standing.contains(&root(&groups, index)) {
            issues.push(Issue {
                measured: None,
                source_lines: Vec::new(),
                subject: None,
                severity: Severity::Warning,
                kind: FLOATING_PART,
                parts: vec![part.name.clone()],
                message: match unsure.get(&root(&groups, index)) {
                    Some(stands) => format!(
                        "{} may touch nothing anchored or resting on the floor (z = {floor}): {}",
                        part.name,
                        doubted_floor(&model.parts[*stands].name)
                    ),
                    None => format!(
                        "{} touches nothing anchored or resting on the floor (z = {floor})",
                        part.name
                    ),
                },
                where_mm: {
                    let (min, max) = part.world_bounds();
                    Some((min.map(round), max.map(round)))
                },
                hint: "Move it onto a supporting part or connect it with a joint.".to_owned(),
            });
        }
    }
}

/// Each bought part whose file is not read yet: a point until it is, so its
/// contacts and collisions go unchecked and the report says so.
fn unread_imports(model: &ProgramModel, issues: &mut Vec<Issue>) {
    for part in &model.parts {
        let Some(file) = part.unread_import() else {
            continue;
        };
        issues.push(Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: None,
            severity: Severity::Warning,
            kind: IMPORT_UNREAD,
            parts: vec![part.name.clone()],
            message: format!(
                "{} is read from {file:?}, which was not read yet: what it touches, where it \
                 collides and what it weighs are not checked",
                part.name
            ),
            where_mm: None,
            hint: crate::expect::READ_THE_FILE.to_owned(),
        });
    }
}

/// The tags the parts carry.
pub(crate) fn carried_tags(model: &ProgramModel) -> std::collections::BTreeSet<&str> {
    (model.parts.iter())
        .flat_map(|part| part.tags.iter().map(String::as_str))
        .collect()
}

pub(crate) fn quoted(tags: &mut dyn Iterator<Item = &str>) -> String {
    tags.map(|tag| format!("{tag:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// For a tag no part carries.
pub(crate) fn carried_tags_hint(carried: &std::collections::BTreeSet<&str>) -> String {
    if carried.is_empty() {
        "No part carries a tag; give the parts theirs with tag().".to_owned()
    } else {
        format!(
            "Check the spelling; the parts carry {}.",
            quoted(&mut carried.iter().copied())
        )
    }
}

/// What `production(tags=…)` leaves out without being told to: tags no part
/// carries (an error when nothing is made at all) and bought parts and bars
/// that carry none of its tags, which then reach no hardware list or bar
/// schedule.
fn production(model: &ProgramModel, issues: &mut Vec<Issue>) {
    alternatives_counted(model, issues);
    if model.production_scope.is_empty() {
        return;
    }
    let carried = carried_tags(model);
    let made_any = model.parts.iter().any(|part| model.in_production(part));
    let unused = quoted(
        &mut model
            .production_scope
            .iter()
            .map(String::as_str)
            .filter(|tag| !carried.contains(tag)),
    );
    if !unused.is_empty() {
        issues.push(Issue {
            measured: None,
            severity: if made_any {
                Severity::Warning
            } else {
                Severity::Error
            },
            kind: PRODUCTION_TAG_UNUSED,
            parts: Vec::new(),
            message: if made_any {
                format!("production(tags=…): no part carries {unused}")
            } else {
                format!(
                    "production(tags=…): no part carries {unused}, so nothing is made: \
                     the cut list, hardware, bar schedule and takeoff are empty"
                )
            },
            where_mm: None,
            hint: carried_tags_hint(&carried),
            source_lines: Vec::new(),
            subject: None,
        });
    }
    if !made_any {
        return;
    }
    let left_out = model
        .parts
        .iter()
        .filter(|part| !part.made() && !model.in_production(part))
        .collect::<Vec<_>>();
    if left_out.is_empty() {
        return;
    }
    let bars = left_out
        .iter()
        .filter(|part| part.cut_length_mm().is_some())
        .count();
    issues.push(Issue {
        measured: None,
        severity: Severity::Warning,
        kind: "production_leaves_out_ordered_parts",
        parts: left_out.iter().map(|part| part.name.clone()).collect(),
        message: format!(
            "production(tags=…) leaves {} bought parts and {bars} bars out of the hardware \
             list and the bar schedule: none carries one of its tags",
            left_out.len() - bars
        ),
        where_mm: None,
        hint: "Tag them with tag(parts, \"<tag>\") to order them, or leave them out on purpose."
            .to_owned(),
        source_lines: Vec::new(),
        subject: None,
    });
}

/// The parts of `parts` that show one thing more than once by the tags `set` of
/// `alternatives()`: each shares none of them with another that carries one. A
/// part of several representations is not made twice beside either of them.
pub(crate) fn shown_twice<'a>(
    set: &'a std::collections::BTreeSet<String>,
    parts: impl Iterator<Item = &'a Part>,
) -> Vec<&'a Part> {
    use std::collections::BTreeSet;
    let parts = parts
        .map(|part| {
            let of = part.tags.intersection(set).map(String::as_str);
            (part, of.collect::<BTreeSet<_>>())
        })
        .filter(|(_, of)| !of.is_empty())
        .collect::<Vec<_>>();
    let shown = parts.iter().map(|(_, of)| of).collect::<BTreeSet<_>>();
    (parts.iter())
        .filter(|(_, of)| shown.iter().any(|other| other.is_disjoint(of)))
        .map(|(part, _)| *part)
        .collect()
}

/// Parts of more than one representation of a set of `alternatives()` that
/// are made: the cut list, cutting plan, hardware and quote count the same
/// thing more than once (review 2026-10-31 PG-85).
fn alternatives_counted(model: &ProgramModel, issues: &mut Vec<Issue>) {
    use std::collections::BTreeSet;
    for set in &model.alternative_tags {
        let made = shown_twice(
            set,
            (model.parts.iter()).filter(|part| model.in_production(part)),
        );
        let counted = made
            .iter()
            .flat_map(|part| part.tags.intersection(set).map(String::as_str))
            .collect::<BTreeSet<_>>();
        let Some(chosen) = counted.first() else {
            continue;
        };
        let quoted = quoted(&mut counted.iter().copied());
        issues.push(Issue {
            measured: None,
            severity: Severity::Warning,
            kind: ALTERNATIVES_COUNTED,
            parts: made.iter().map(|part| part.name.clone()).collect(),
            message: format!(
                "alternatives(): the representations {quoted} are all made, so the cut list, \
                 cutting plan, hardware and quote count the same parts more than once"
            ),
            where_mm: None,
            hint: alternatives_hint(model, set, chosen),
            source_lines: Vec::new(),
            subject: None,
        });
    }
}

/// How to make one representation, `chosen`, of the alternatives `set` and keep every other
/// part made: production(tags=[…]) with the tags of the other parts too, and the parts
/// that carry no tag, which production() leaves out (review 2026-11-01 PG-104), or only
/// one that another representation carries too, which it would bring back.
fn alternatives_hint(
    model: &ProgramModel,
    set: &std::collections::BTreeSet<String>,
    chosen: &str,
) -> String {
    use std::collections::BTreeSet;
    let left_out = (model.parts.iter())
        .filter(|part| !part.tags.is_disjoint(set) && !part.tags.contains(chosen))
        .flat_map(|part| part.tags.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let others = model
        .parts
        .iter()
        .filter(|part| model.in_production(part) && part.tags.is_disjoint(set));
    let mut tags = BTreeSet::new();
    let mut untagged = Vec::new();
    let mut shared = Vec::new();
    for part in others {
        let own = (part.tags.iter().map(String::as_str))
            .filter(|tag| !left_out.contains(tag))
            .collect::<Vec<_>>();
        if part.tags.is_empty() {
            untagged.push(part.name.as_str());
        } else if own.is_empty() {
            shared.push(part.name.as_str());
        } else {
            tags.extend(own);
        }
    }
    let named = std::iter::once(chosen)
        .chain(tags)
        .map(|tag| format!("{tag:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut hint = format!(
        "Name the representation that is made with the tags of the other parts made: \
         production(tags = [{named}])."
    );
    let first = |names: &[&str]| {
        let shown = names[..names.len().min(5)].join(", ");
        match names.len().saturating_sub(5) {
            0 => shown,
            more => format!("{shown} and {more} more"),
        }
    };
    if !untagged.is_empty() {
        hint.push_str(&format!(
            " production() leaves out the parts that carry no tag, so tag these first: {}.",
            first(&untagged)
        ));
    }
    if !shared.is_empty() {
        hint.push_str(&format!(
            " Every tag of these parts is also on another representation, which it would \
             bring back, so give them one of their own first: {}.",
            first(&shared)
        ));
    }
    hint
}

/// What the program itself says of its production: parts of `alternatives()` made
/// more than once, tags of `production()` no part carries and ordered parts it
/// leaves out. As [`validate`] reports it, also when a report lists only part of it.
#[must_use]
pub fn production_issues(model: &ProgramModel) -> Vec<Issue> {
    let mut issues = Vec::new();
    production(model, &mut issues);
    issues
}

/// All generic checks on boxes. Errors first, then warnings; stable order.
#[must_use]
pub fn validate(model: &ProgramModel) -> Vec<Issue> {
    validate_with(model, &ExactShapes::default())
}

/// All generic checks, taking the exact answer wherever the boxes of a pair
/// misstate its solids.
#[must_use]
pub fn validate_with(model: &ProgramModel, exact: &ExactShapes) -> Vec<Issue> {
    validate_with_faces(model, exact, &mut ContactFaces::default())
}

/// Only the collision check of [`validate`], on the boxes: the issues an exact
/// check settles.
pub(crate) fn collisions_only(model: &ProgramModel) -> Vec<Issue> {
    let mut issues = Vec::new();
    collisions(model, &ExactShapes::default(), &mut issues);
    issues.sort_by_key(|issue| issue.severity);
    issues
}

/// [`validate_with`] measuring contacts into `faces`, which the loads reuse.
pub(crate) fn validate_with_faces<'a>(
    model: &'a ProgramModel,
    exact: &ExactShapes,
    faces: &mut ContactFaces<'a>,
) -> Vec<Issue> {
    let mut issues = model.declared_issues.clone();
    unread_imports(model, &mut issues);
    params(model, &mut issues);
    production(model, &mut issues);
    crate::loads::unused_tags(model, &mut issues);
    crate::motion::issues(model, &mut issues);
    collisions(model, exact, &mut issues);
    crate::near_gap::issues(model, exact, &mut issues);
    crate::clearance::issues(model, &mut issues);
    let mut exceptions = Exceptions::of(model);
    holes(model, &mut exceptions, &mut issues);
    crate::workshop::issues(model, &mut exceptions, &mut issues);
    exceptions.unused(model, &mut issues);
    joints(model, exact, &mut issues, faces);
    crate::connectivity::issues(model, exact, &mut issues);
    support(model, exact, &mut issues, faces);
    crate::load_path::issues(model, exact, &mut issues, faces);
    crate::expect::check(model, exact, &mut issues);
    issues.sort_by_key(|issue| issue.severity);
    issues
}
