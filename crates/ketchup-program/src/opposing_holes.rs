//! Clearance between parallel cylindrical bores entering from opposite sides.
use crate::model::Part;
use crate::validate::{Issue, Severity};
use crate::workshop::{Exceptions, Miss};
use ketchup_geometry::linalg::{dot, length};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_model::tolerance::ROUNDING;

/// Less than the kept wall is left between two of them.
pub(crate) const WALL_TOO_THIN: &str = "opposing_holes_wall_too_thin";

/// Whether two holes are drilled straight towards each other, or away.
pub(crate) fn opposed(axis: [f64; 3], other: [f64; 3]) -> bool {
    (0..3).all(|i| (axis[i] + other[i]).abs() <= ROUNDING)
}

/// Holes of `part` that leave less than `least` mm between them.
pub(crate) fn issues(
    part: &Part,
    least: f64,
    exceptions: &mut Exceptions<'_>,
    issues: &mut Vec<Issue>,
) {
    let holes: Vec<_> = part.finished_holes().collect();
    for (index, (a, (a_entry, axis))) in holes.iter().enumerate() {
        for (b, (b_entry, b_axis)) in &holes[index + 1..] {
            if !opposed(*axis, *b_axis) {
                continue;
            }
            let delta = std::array::from_fn(|i| b_entry[i] - a_entry[i]);
            let span = dot(delta, *axis);
            if span <= CONTACT_FIT_MM {
                continue;
            }
            let radial: [f64; 3] = std::array::from_fn(|i| delta[i] - span * axis[i]);
            let offset = length(radial);
            let a_radius = a.diameter_mm / 2.;
            let b_radius = b.diameter_mm / 2.;
            let radial_gap = (offset - a_radius - b_radius).max(0.);
            let axial_gap = (span - a.depth_mm - b.depth_mm).max(0.);
            let clearance = radial_gap.hypot(axial_gap);
            if clearance >= least - CONTACT_FIT_MM {
                continue;
            }
            // Closest points on two cylinders = closest points on their axial
            // intervals and on their circular cross sections independently.
            let (a_z, b_z) = if axial_gap > 0. {
                (a.depth_mm, span - b.depth_mm)
            } else {
                let middle = ((span - b.depth_mm).max(0.) + a.depth_mm.min(span)) / 2.;
                (middle, middle)
            };
            let (a_r, b_r) = if radial_gap > 0. {
                (a_radius, offset - b_radius)
            } else {
                let middle =
                    ((offset - b_radius).max(-a_radius) + a_radius.min(offset + b_radius)) / 2.;
                (middle, middle)
            };
            let point = |z: f64, r: f64| {
                part.to_world(std::array::from_fn(|i| {
                    a_entry[i]
                        + axis[i] * z
                        + if offset > ROUNDING {
                            radial[i] * r / offset
                        } else {
                            0.
                        }
                }))
            };
            let first = point(a_z, a_r);
            let second = point(b_z, b_r);
            let round = |x: f64| (x * 1000.).round() / 1000.;
            let meeting = clearance <= CONTACT_FIT_MM;
            let miss = Miss {
                kind: WALL_TOO_THIN,
                operations: vec![a.id.clone(), b.id.clone()],
                side: None,
                face: None,
                measured_mm: clearance,
                bound: None,
                limit_mm: Some(least),
                assumes: None,
            };
            let (note, offer) = if meeting {
                (String::new(), String::new())
            } else {
                let Some(note) = exceptions.missed(&part.name, &miss, None) else {
                    continue;
                };
                (note, miss.offer(&part.name))
            };
            issues.push(Issue {
                measured: Some(miss.measured()),
                source_lines: Vec::new(),
                subject: Some(miss.subject()),
                severity: if meeting { Severity::Error } else { Severity::Warning },
                kind: if meeting { "opposing_holes_intersect" } else { WALL_TOO_THIN },
                parts: vec![part.name.clone()],
                message: format!(
                    "opposing holes {} and {} in {} leave {} mm between their cylindrical bores{}; keep at least {} mm{note}",
                    a.id, b.id, part.name, round(clearance),
                    if meeting { " (they meet or intersect)" } else { "" }, round(least),
                ),
                where_mm: Some((
                    std::array::from_fn(|i| round(first[i].min(second[i]))),
                    std::array::from_fn(|i| round(first[i].max(second[i]))),
                )),
                hint: format!("Reduce the drilling depths, stagger the holes farther apart, or increase the part thickness.{offer}"),
            });
        }
    }
}
