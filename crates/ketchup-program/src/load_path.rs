//! Load path (`load_path()`): the members a program declares load-bearing
//! must each pass their weight down. A part is carried when it rests on the
//! floor or is anchored, or when its centre of mass lies, in plan, over the
//! places where it rests from above on carried parts or hangs on a carried
//! part through a joint declared `bearing=True`. Touching a part from the side
//! carries nothing, and resting on one end only does not hold a beam.

use crate::contact::{ContactFaces, doubted_rest};
use crate::exact::ExactShapes;
use crate::model::{Joint, Part, ProgramModel, ProgramPartBody};
use crate::near_pairs::near_pairs;
use crate::validate::{
    Issue, MEMBER_NOT_CARRIED, Severity, boxes_settle, gap, is_box, meet_without_face, only_drilled,
};
use ketchup_geometry::linalg::cross2;
use ketchup_model::tolerance::{CONTACT_FIT_MM, DEFAULT_LINEAR_TOLERANCE_MM};
use ketchup_tolerance::ROUNDING;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ops::ControlFlow;

/// The name of a `load_path()` that gives none.
pub(crate) const DEFAULT_NAME: &str = "load path";

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LoadPath {
    pub name: String,
    /// Only parts carrying one of these tags are members; empty: every part.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub only_tags: BTreeSet<String>,
    /// Tags of other parts that may carry members (a floor deck); besides
    /// them only members and parts on the floor or anchored carry anything.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub carrier_tags: BTreeSet<String>,
    /// Tags of parts fastened to the members and ground they lean on or hang
    /// from (cladding screwed to studs, insulation held between them), as if
    /// a joint() tied each pair; any other part needs one (review PG-14b).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub fixed_tags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub ignore: BTreeSet<String>,
    pub hint: String,
}

impl LoadPath {
    pub(crate) fn member(&self, part: &Part) -> bool {
        !self.ignore.contains(&part.name)
            && (self.only_tags.is_empty() || !part.tags.is_disjoint(&self.only_tags))
    }
}

/// A contact face whose outward normal points at least this much downward
/// (60° from vertical) lets the part rest on the other part.
const RESTS_ON: f64 = -0.5;

/// Where a part bears on one supporter, as world points.
struct Bearing<'a> {
    supporter: usize,
    points: Vec<[f64; 3]>,
    /// Whether it bears there at all is not known ([`crate::contact::Contact::doubtful`]).
    doubtful: bool,
    /// The bearing joint it hangs by.
    joint: Option<&'a str>,
}

/// Centre of the part's volume: the profile centroid of a straight-sided
/// extrusion, otherwise the centre of its box. Cuts are not deducted.
pub(crate) fn centre_of_mass(part: &Part) -> [f64; 3] {
    if let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        ..
    } = &part.body
        && segments.iter().all(|segment| segment.is_line())
    {
        let (mut area, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for segment in segments {
            let ([x0, y0], [x1, y1]) = (segment.start_mm, segment.end_mm);
            let cross = x0 * y1 - x1 * y0;
            area += cross;
            cx += (x0 + x1) * cross;
            cy += (y0 + y1) * cross;
        }
        if area.abs() > f64::EPSILON {
            return part.to_world([cx / (3.0 * area), cy / (3.0 * area), distance_mm / 2.0]);
        }
    }
    let (min, max) = part.local_bounds();
    part.to_world(std::array::from_fn(|axis| (min[axis] + max[axis]) / 2.0))
}

/// Positive when o → a → b turns counter-clockwise.
fn turn(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    cross2([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]])
}

/// Convex hull, counter-clockwise, of points in plan.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup_by(|a, b| (a[0] - b[0]).abs() <= ROUNDING && (a[1] - b[1]).abs() <= ROUNDING);
    if points.len() < 3 {
        return points;
    }
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &point in &points {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &point in points.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

/// Whether `p` lies inside the hull of `points` or within the tolerance of it.
fn over(p: [f64; 2], points: &[[f64; 3]]) -> bool {
    let hull = hull(points.iter().map(|point| [point[0], point[1]]).collect());
    match hull.len() {
        0 => false,
        1 => segment_distance(p, hull[0], hull[0]) <= CONTACT_FIT_MM,
        2 => segment_distance(p, hull[0], hull[1]) <= CONTACT_FIT_MM,
        count => {
            (0..count).all(|i| turn(hull[i], hull[(i + 1) % count], p) >= 0.0)
                || (0..count)
                    .any(|i| segment_distance(p, hull[i], hull[(i + 1) % count]) <= CONTACT_FIT_MM)
        }
    }
}

/// Whether a bearing joint reaches from the part it carries to the one that
/// carries it; `None`: how far apart their finished solids are is not known.
/// One across more than its allowed gap carries nothing (review run 1762: a
/// beam went on hanging from a post cut off 100 mm under it). Shared by the
/// load path and the load transfer; `exact` holds what was measured.
pub(crate) fn joint_reaches<'a>(
    joint: &Joint,
    exact: &ExactShapes,
    faces: &mut ContactFaces<'a>,
    carried: &'a Part,
    carrier: &'a Part,
) -> Option<bool> {
    // What a part read from a file not read yet touches is not known, which
    // its own checks say.
    if carried.unread_import().is_some() || carrier.unread_import().is_some() {
        return Some(true);
    }
    let reach = joint.max_gap_mm + CONTACT_FIT_MM;
    let measured = exact.decides(carried, carrier);
    if let Some(gap) = measured.and_then(|pair| pair.gap_mm()) {
        return Some(gap <= reach);
    }
    // Solids are no closer than their boxes.
    if gap(carried, carrier) > reach || meet_without_face(carried, carrier) {
        return Some(false);
    }
    if boxes_settle(carried, carrier) || !faces.contacts(carried, carrier).is_empty() {
        return Some(true);
    }
    let near = [(carried, carrier), (carrier, carried)]
        .map(|(part, other)| part.is_left_near(other, reach));
    if near.contains(&Some(false)) {
        return Some(false);
    }
    // Near the box of the other part is near its solid only where that is one.
    let solid = |part: &Part| is_box(part) && only_drilled(part);
    (near == [Some(true); 2] && (solid(carried) || solid(carrier))).then_some(true)
}

/// Why a joint of which [`joint_reaches`] is not known is not counted as
/// carrying.
pub(crate) fn doubted_joint(joint: &str, carried: &str, carrier: &str) -> String {
    format!(
        "whether joint {joint} reaches from {carried} to {carrier} is not verified: how far apart their finished solids are is not followed"
    )
}

/// Where a bearing joint passes its load: at its fasteners, else on the
/// contact of its parts, else over the overlap of their boxes (a hanger
/// across a small gap). Shared by the load path and the load transfer.
pub(crate) fn joint_points<'a>(
    joint: &Joint,
    faces: &mut ContactFaces<'a>,
    carried: &'a Part,
    carrier: &'a Part,
) -> Vec<[f64; 3]> {
    if !joint.fasteners_mm.is_empty() {
        return joint.fasteners_mm.clone();
    }
    faces.contact(carried, carrier).map_or_else(
        || {
            let (a, b) = (carried.world_bounds(), carrier.world_bounds());
            corners((
                std::array::from_fn(|axis| a.0[axis].max(b.0[axis])),
                std::array::from_fn(|axis| a.1[axis].min(b.1[axis])),
            ))
        },
        |contact| contact.points_mm,
    )
}

fn corners((min, max): ([f64; 3], [f64; 3])) -> Vec<[f64; 3]> {
    (0..4)
        .map(|corner: usize| {
            [
                if corner & 1 == 0 { min[0] } else { max[0] },
                if corner & 2 == 0 { min[1] } else { max[1] },
                min[2],
            ]
        })
        .collect()
}

/// Whether `part` stands on the floor; `None`: what is left of it there is not
/// known. Booleans (a trim at the floor) can end a part exactly at the floor
/// although its uncut box reaches below, or take its foot away (review run
/// 1761: a post cut off 100 mm above the floor still stood on it).
pub(crate) fn on_floor(part: &Part, floor: f64) -> Option<bool> {
    let (min, max) = part.world_bounds();
    let reaches = if part.booleans().next().is_none() {
        (min[2] - floor).abs() <= CONTACT_FIT_MM
    } else {
        min[2] <= floor + CONTACT_FIT_MM && max[2] > floor + CONTACT_FIT_MM
    };
    if !reaches {
        return Some(false);
    }
    // Just above what still counts as touching the floor, within a thin part.
    let above = floor + CONTACT_FIT_MM + 10.0 * DEFAULT_LINEAR_TOLERANCE_MM;
    part.is_left_at(above.min((min[2].max(floor) + max[2]) / 2.0))
}

/// Why a part of which [`on_floor`] is not known is not counted as standing.
pub(crate) fn doubted_floor(part: &str) -> String {
    format!(
        "whether {part} stands on the floor is not verified: it was cut there, and its section or that of the tool is not followed"
    )
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}

pub(crate) fn issues<'a>(
    model: &'a ProgramModel,
    exact: &ExactShapes,
    issues: &mut Vec<Issue>,
    faces: &mut ContactFaces<'a>,
) {
    if model.load_paths.is_empty() {
        return;
    }
    let parts = &model.parts;
    let floor = model.floor_z_mm.unwrap_or(0.0);
    let grounded = model.grounded_parts();
    let index = |name: &str| parts.iter().position(|part| part.name == name);
    let mut bearings: Vec<Vec<Bearing>> = parts.iter().map(|_| Vec::new()).collect();
    // Side contacts, kept only to name them when a member is not carried.
    let mut beside: Vec<BTreeSet<usize>> = parts.iter().map(|_| BTreeSet::new()).collect();

    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    near_pairs(
        &bounds,
        (0..parts.len()).collect(),
        CONTACT_FIT_MM,
        |left, right| {
            let (a, b) = (&parts[left], &parts[right]);
            if model.are_alternatives(a, b) {
                return ControlFlow::Continue(());
            }
            for contact in faces.every_contact(a, b) {
                if contact.normal[2] <= RESTS_ON {
                    bearings[left].push(Bearing {
                        supporter: right,
                        points: contact.points_mm,
                        doubtful: contact.doubtful,
                        joint: None,
                    });
                } else if contact.normal[2] >= -RESTS_ON {
                    bearings[right].push(Bearing {
                        supporter: left,
                        points: contact.points_mm,
                        doubtful: contact.doubtful,
                        joint: None,
                    });
                } else if !contact.doubtful {
                    beside[left].insert(right);
                    beside[right].insert(left);
                }
            }
            ControlFlow::Continue(())
        },
    );
    // Joints too far from what they would hang a part on, to name them.
    let mut away: Vec<BTreeSet<String>> = parts.iter().map(|_| BTreeSet::new()).collect();
    // A bearing joint carries its first part into its second, as `loads` reads it.
    for joint in model.joints.iter().filter(|joint| joint.bearing) {
        let (Some(carried), Some(carrier)) = (index(&joint.parts[0]), index(&joint.parts[1]))
        else {
            continue;
        };
        let reaches = joint_reaches(joint, exact, faces, &parts[carried], &parts[carrier]);
        if reaches == Some(false) {
            away[carried].insert(format!(
                "joint {} does not reach from it to {}",
                joint.name, parts[carrier].name
            ));
            continue;
        }
        let points = joint_points(joint, faces, &parts[carried], &parts[carrier]);
        bearings[carried].push(Bearing {
            supporter: carrier,
            points,
            doubtful: reaches.is_none(),
            joint: Some(&joint.name),
        });
    }

    let centres: Vec<_> = parts.iter().map(centre_of_mass).collect();
    let stands: Vec<Option<bool>> = parts
        .iter()
        .map(|part| {
            if grounded.contains(&part.name) {
                Some(true)
            } else {
                on_floor(part, floor)
            }
        })
        .collect();
    let mut carried: Vec<bool> = stands.iter().map(|stands| *stands == Some(true)).collect();
    // Windows, doors and finishes touching a member do not hold it up.
    let may_carry: Vec<bool> = parts
        .iter()
        .zip(&carried)
        .map(|(part, carried)| {
            *carried
                || model
                    .load_paths
                    .iter()
                    .any(|path| path.member(part) || !part.tags.is_disjoint(&path.carrier_tags))
        })
        .collect();
    for list in &mut bearings {
        list.retain_mut(|bearing| {
            // It carries only if it stands on the floor.
            let unsure = !may_carry[bearing.supporter] && stands[bearing.supporter].is_none();
            bearing.doubtful |= unsure;
            may_carry[bearing.supporter] || unsure
        });
    }
    for (item, set) in beside.iter_mut().enumerate() {
        if !may_carry[item] {
            set.clear();
        }
        // A part it also rests on is not only beside it.
        set.retain(|other| {
            may_carry[*other]
                && !bearings[item]
                    .iter()
                    .any(|bearing| bearing.supporter == *other)
        });
    }
    let pass_down = |carried: &mut Vec<bool>, doubtful: bool| {
        let mut changed = true;
        while changed {
            changed = false;
            for item in 0..parts.len() {
                if carried[item] || !may_carry[item] {
                    continue;
                }
                let points: Vec<[f64; 3]> = bearings[item]
                    .iter()
                    .filter(|bearing| carried[bearing.supporter] && (doubtful || !bearing.doubtful))
                    .flat_map(|bearing| bearing.points.iter().copied())
                    .collect();
                if over([centres[item][0], centres[item][1]], &points) {
                    carried[item] = true;
                    changed = true;
                }
            }
        }
    };
    pass_down(&mut carried, false);
    // Those that would be carried if every doubtful bearing held and every
    // part that may stand on the floor did.
    let mut perhaps: Vec<bool> = carried
        .iter()
        .zip(&stands)
        .map(|(carried, stands)| *carried || stands.is_none())
        .collect();
    if perhaps != carried || bearings.iter().flatten().any(|bearing| bearing.doubtful) {
        pass_down(&mut perhaps, true);
    }

    // A bought part whose file is not read yet is a point: as a member it is
    // not known to be carried or not (its member check says it is not
    // verified), and a member may rest on one (review 2026-11-26 R1126ac P3:
    // both were an error, exit 1 where the check is only not verified, 3).
    let unread: Vec<&str> = parts.iter().filter_map(Part::unread_import).collect();
    let mut reported = BTreeSet::new();
    for path in &model.load_paths {
        for (item, part) in parts.iter().enumerate() {
            if carried[item]
                || !path.member(part)
                || part.unread_import().is_some()
                || !reported.insert(item)
            {
                continue;
            }
            let names = |set: &mut dyn Iterator<Item = usize>| {
                let mut names: Vec<_> = set.map(|other| parts[other].name.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                names.join(", ")
            };
            let carrying = names(
                &mut bearings[item]
                    .iter()
                    .filter(|bearing| carried[bearing.supporter] && !bearing.doubtful)
                    .map(|bearing| bearing.supporter),
            );
            let uncarried = names(
                &mut bearings[item]
                    .iter()
                    .filter(|bearing| !carried[bearing.supporter] && !bearing.doubtful)
                    .map(|bearing| bearing.supporter),
            );
            let sideways = names(&mut beside[item].iter().copied());
            let centre = centres[item];
            let mut message = format!(
                "{} ({}) is not carried: its centre of mass at ({}, {}) mm",
                part.name,
                path.name,
                round(centre[0]),
                round(centre[1])
            );
            message.push_str(&if carrying.is_empty() {
                " rests on nothing that carries it".to_owned()
            } else {
                format!(" is not over its supports on {carrying}")
            });
            if !uncarried.is_empty() {
                message.push_str(&format!(
                    "; what it rests on or hangs from ({uncarried}) is not carried itself"
                ));
            }
            if !sideways.is_empty() {
                message.push_str(&format!(
                    "; it only touches {sideways} from the side, which carries nothing without a bearing joint"
                ));
            }
            if !unread.is_empty() {
                message.push_str(&format!(
                    "; it may rest on a part whose file was not read yet ({})",
                    unread.join(", ")
                ));
            }
            for joint in &away[item] {
                message.push_str("; ");
                message.push_str(joint);
            }
            let doubted: BTreeSet<(usize, Option<&str>)> = bearings[item]
                .iter()
                .filter(|bearing| bearing.doubtful)
                .map(|bearing| (bearing.supporter, bearing.joint))
                .collect();
            if stands[item].is_none() {
                message.push_str("; ");
                message.push_str(&doubted_floor(&part.name));
            }
            for (supporter, joint) in doubted {
                message.push_str("; ");
                message.push_str(&if stands[supporter].is_none() {
                    doubted_floor(&parts[supporter].name)
                } else if let Some(joint) = joint {
                    doubted_joint(joint, &part.name, &parts[supporter].name)
                } else {
                    doubted_rest(&part.name, &parts[supporter].name)
                });
            }
            let (min, max) = bounds[item];
            issues.push(Issue {
                measured: None,
                source_lines: Vec::new(),
                subject: None,
                severity: if unread.is_empty() && !perhaps[item] {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                kind: MEMBER_NOT_CARRIED,
                parts: vec![part.name.clone()],
                message,
                where_mm: Some((min.map(round), max.map(round))),
                hint: path.hint.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_over_a_hull_or_its_edge_is_over_it() {
        let square = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ];
        assert!(over([5.0, 5.0], &square));
        assert!(over([10.0, 5.0], &square));
        assert!(!over([10.5, 5.0], &square));
        let line = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        assert!(over([5.0, 0.0], &line));
        assert!(!over([5.0, 1.0], &line));
        assert!(!over([0.0, 0.0], &[]));
    }
}
