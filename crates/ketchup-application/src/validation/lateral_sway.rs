//! Small-displacement screening of a symmetric two-side plate frame, not a strength check.
use ketchup_model::document::{OccurrenceId, Snapshot};
use ketchup_model::exact_validation::GeneralBodyParticipant;
use ketchup_model::tolerance::ROUNDING;
use serde_json::{Value, json};
use std::collections::BTreeSet;

// Illustrative inputs, not material data, measured joints or a normative test.
const FORCE_N: f64 = 30.0;
const LIMIT_MM: f64 = 1.0;
const E_MPA: f64 = 2500.0;
const FOOT_N_MM: f64 = 300.0;
const SLIP_N_MM: f64 = 2500.0;
const TOP_GROUP_N_MM: f64 = 600.0;
const RAIL_GROUP_N_MM: f64 = 100.0;

struct Plate {
    id: OccurrenceId,
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Plate {
    fn size(&self, axis: usize) -> f64 {
        self.hi[axis] - self.lo[axis]
    }
}

fn rigidity(depth: f64, thickness: f64) -> f64 {
    E_MPA * depth * thickness.powi(3) / 12.0
}

// Equal end rotations of a spanning member: 6EI/L at each end, in series
// with the connector group (sum of fastener stiffness times squared lever arm).
fn restraint(span: f64, ei: f64, group: f64) -> f64 {
    (span / (6.0 * ei) + group.recip()).recip()
}

// One side carries half the push. Solve for slope theta under unit shear:
// -EI theta'' = 1 between rotational springs. Eliminate slopes from the
// freely rotating foot upwards. Each interval adds the integral of the
// parabolic part of theta as well as the two end-slope contributions.
fn compliance(ei: f64, levels: &[(f64, f64)], foot: f64, slip: f64) -> f64 {
    let (mut z, mut spring, mut load) = (0.0, 0.0, 0.0);
    let mut flexibility = foot.recip() + slip.recip();
    for &(height, joint) in levels {
        let h = height - z;
        let flexural_rate = ei / h;
        let diagonal = spring + flexural_rate;
        let rhs = load + h / 2.0;
        flexibility += rhs * rhs / diagonal + h.powi(3) / (12.0 * ei);
        load = h / 2.0 + flexural_rate / diagonal * rhs;
        spring = joint + flexural_rate / diagonal * spring;
        z = height;
    }
    (flexibility + load * load / spring) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_geometry_keeps_the_wire_reasons() {
        assert_eq!(
            json!(NotEvaluated::NeedMatchingParallelSidePanels),
            "need_matching_parallel_side_panels"
        );
        assert_eq!(
            json!(NotEvaluated::NeedCompleteAxisAlignedRootPanels),
            "need_complete_axis_aligned_root_panels"
        );
    }

    #[test]
    fn single_top_matches_bending_plus_joint_rotation_and_support_slip() {
        let (h, ei, k, foot, slip): (f64, f64, f64, f64, f64) = (600., 2e9, 1e6, 300., 2000.);
        let expected = (h.powi(3) / (3. * ei) + h * h / k + 1. / foot + 1. / slip) / 2.;
        let actual = compliance(ei, &[(h, k)], foot, slip);
        assert!((actual / expected - 1.).abs() < 1e-10);
        assert!(compliance(ei, &[(h, k)], foot / 2., slip) > actual);
        assert!(compliance(ei, &[(h, k * 2.)], foot, slip) < actual);
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum NotEvaluated {
    NeedTwoFloorSupports,
    NeedMatchingParallelSidePanels,
    NeedSpanningTopOnBothSides,
    AmbiguousTop,
    CoincidentRestraints,
    NoFiniteLateralStiffness,
    NeedCompleteAxisAlignedRootPanels,
}

fn screen(snapshot: &Snapshot, plates: &[Plate]) -> Result<Value, NotEvaluated> {
    let floor = snapshot.floor_z_mm().unwrap_or(0.0);
    let eps = snapshot.tolerance().linear_mm();
    let near = |a: f64, b: f64| (a - b).abs() <= eps;
    let feet: Vec<_> = plates.iter().filter(|p| near(p.lo[2], floor)).collect();
    let &[mut left, mut right] = feet.as_slice() else {
        return Err(NotEvaluated::NeedTwoFloorSupports);
    };
    let x = usize::from(left.size(1) < left.size(0));
    let y = 1 - x;
    if left.lo[x] > right.lo[x] {
        std::mem::swap(&mut left, &mut right);
    }
    let gap = right.lo[x] - left.hi[x];
    let thickness = left.size(x);
    let height = left.size(2);
    if gap <= eps
        || thickness >= height
        || thickness >= left.size(y)
        || !near(left.lo[y], right.lo[y])
        || !(0..3).all(|i| near(left.size(i), right.size(i)))
    {
        return Err(NotEvaluated::NeedMatchingParallelSidePanels);
    }
    let mut tops = plates.iter().filter(|p| {
        near(p.lo[2], left.hi[2])
            && p.lo[x] <= left.lo[x] + eps
            && p.hi[x] >= right.hi[x] - eps
            && p.lo[y] <= left.lo[y] + eps
            && p.hi[y] >= left.hi[y] - eps
    });
    let top = tops
        .next()
        .ok_or(NotEvaluated::NeedSpanningTopOnBothSides)?;
    if tops.next().is_some() {
        return Err(NotEvaluated::AmbiguousTop);
    }
    let mut attached = BTreeSet::new();
    for joint in snapshot.contact_joints().iter().filter(|j| j.fastens) {
        let [a, b] = &joint.parts;
        if a.steps().is_empty() && b.steps().is_empty() {
            attached.insert((a.root_occurrence(), b.root_occurrence()));
            attached.insert((b.root_occurrence(), a.root_occurrence()));
        }
    }
    let joined =
        |p: &Plate| attached.contains(&(p.id, left.id)) && attached.contains(&(p.id, right.id));
    if !joined(top) {
        return Ok(
            json!({"state":"not_evaluated", "complete":false, "applicable_count":1,
            "issue_count":1, "issues_complete":true, "evaluations":[],
            "issues":[{"code":"physics.lateral_sway_unverified", "severity":"warning", "occurrence_id":top.id.0,
                "evidence":"Lateral stiffness unknown: confirm fastenings between the top and both sides. Geometric contact alone does not brace the frame."}],
            "not_evaluated":[{"reason":"unverified_top_fastening"}]}),
        );
    }
    let mut rails = Vec::new();
    let mut levels = Vec::new();
    for p in plates {
        if near(p.lo[x], left.hi[x])
            && near(p.hi[x], right.lo[x])
            && p.lo[y] >= left.lo[y] - eps
            && p.hi[y] <= left.hi[y] + eps
            && p.lo[2] > floor
            && p.hi[2] <= top.lo[2] + eps
            && joined(p)
        {
            let z = (p.lo[2] + p.hi[2]) / 2.0 - floor;
            let group = RAIL_GROUP_N_MM * p.size(2).powi(2);
            let k = restraint(gap, rigidity(p.size(y), p.size(2)), group);
            levels.push((z, k));
            rails.push(json!({"occurrence_id":p.id.0,"height_mm":p.size(2),"centre_above_floor_mm":z,"joint_n_mm_per_rad":group}));
        }
    }
    let top_group = TOP_GROUP_N_MM * thickness.powi(2);
    levels.push((
        height,
        restraint(
            gap + thickness,
            rigidity(top.size(y), top.size(2)),
            top_group,
        ),
    ));
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    if levels.windows(2).any(|p| p[1].0 - p[0].0 <= eps) {
        return Err(NotEvaluated::CoincidentRestraints);
    }
    let flexibility = compliance(
        rigidity(left.size(y), thickness),
        &levels,
        FOOT_N_MM,
        SLIP_N_MM,
    );
    let displacement = FORCE_N * flexibility;
    if !displacement.is_finite() || displacement <= 0.0 || !flexibility.recip().is_finite() {
        return Err(NotEvaluated::NoFiniteLateralStiffness);
    }
    let evaluations = [-FORCE_N, FORCE_N].map(|force| json!({
        "force_n":force,"displacement_mm":force*flexibility,"stiffness_n_per_mm":flexibility.recip()
    }));
    let mut issues = Vec::new();
    if displacement > LIMIT_MM {
        issues.push(json!({"code":"physics.lateral_sway_exceeded","severity":"warning","occurrence_id":top.id.0,
            "displacement_mm":displacement,"limit_mm":LIMIT_MM,
            "evidence":format!("Estimated lateral movement ±{displacement:.2} mm at ±{FORCE_N} N ({:.2} N/mm) exceeds assumed {LIMIT_MM} mm. Check joint rotation, support slip and bracing.", flexibility.recip()),
            "fix_hint":"Verify joint and floor stiffness or increase rotational restraint across the sides; test both directions."}));
    }
    Ok(
        json!({"state":"not_evaluated","complete":false,"applicable_count":1,"issues_complete":true,
        "issue_count":issues.len(),"issues":issues,"evaluations":evaluations,
        "axis":if x==0 {"X"} else {"Y"},"top":top.id.0,"sides":[left.id.0,right.id.0],"rails":rails,
        "edge_z_mm":top.hi[2],"side_height_mm":height,"span_mm":gap,
        "assumptions":{"force_n":FORCE_N,"limit_mm":LIMIT_MM,"elastic_modulus_mpa":E_MPA,
            "floor_z_mm":floor,"foot_n_per_mm":FOOT_N_MM,"top_slip_n_per_mm":SLIP_N_MM,
            "top_joint_n_mm_per_rad":top_group,"rail_joint_per_height_squared_n_per_mm":RAIL_GROUP_N_MM,
            "basis":"Illustrative, not measured or normative. Symmetric linear plate envelopes; horizontal push along top edge at mid-depth, no twist. Feet rotate freely, no lift or gross sliding. Top and rails bend independently; no composite action, cutouts or accessory stiffness."},
        "not_evaluated":[{"reason":"assumed_inputs_not_a_serviceability_approval"}]}),
    )
}

pub(super) fn report(
    snapshot: &Snapshot,
    bodies: &[GeneralBodyParticipant],
    requested: bool,
    complete: bool,
) -> Value {
    if !requested {
        return json!({"state":"skipped","complete":false,"issue_count":0,"issues":[]});
    }
    let aligned = |body: &GeneralBodyParticipant| {
        (0..3).all(|i| {
            body.geometry_evidence()
                .source_axis_world_direction(i)
                .is_some_and(|axis| axis.iter().any(|v| v.abs() >= 1.0 - ROUNDING))
        })
    };
    let result = if complete && bodies.iter().all(aligned) {
        let plates = bodies
            .iter()
            .map(|b| Plate {
                id: b.instance_path().root_occurrence(),
                lo: b.bounds().min(),
                hi: b.bounds().max(),
            })
            .collect::<Vec<_>>();
        screen(snapshot, &plates)
    } else {
        Err(NotEvaluated::NeedCompleteAxisAlignedRootPanels)
    };
    result.unwrap_or_else(|reason| {
        json!({"state":"not_evaluated","complete":false,"applicable_count":0,
        "issue_count":0,"issues":[],"evaluations":[],"not_evaluated":[{"reason":reason}]})
    })
}
