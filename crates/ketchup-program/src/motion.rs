//! Program poses use the canonical kinematics, separately from reference geometry.
use crate::{
    ProgramModel,
    expect::Comparison,
    frame,
    measured::Measured,
    model::{Joint, ProgramInstance},
};
use ketchup_model::{
    assembly_joint::{AssemblyJointAxis, AssemblyJointKind, AssemblyJointLimits},
    document::Transform,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramMotion {
    pub name: String,
    pub endpoints: [String; 2],
    /// Expanded copy of a shared motion; the compiler edits its original only.
    pub instanced: bool,
    /// Canonical motion without travel limits; limits are reported, never clamped.
    pub kind: AssemblyJointKind,
    pub limits: AssemblyJointLimits,
    pub position: f64,
}

/// Ordered insertion of a rigid part/group using a named motion. The source
/// order is the assembly order; undeclared parts are already present.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramAssemblyStep {
    pub motion: String,
    pub from: f64,
    pub to: f64,
}

/// Auxiliary solid at its working pose, with a declared approach ending at zero.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramToolAccess {
    pub name: String,
    pub envelope: Option<String>,
    pub kind: Option<AssemblyJointKind>,
    pub limits: Option<AssemblyJointLimits>,
    pub start: Option<f64>,
    pub end: f64,
}

/// A stated condition on a named motion (`expect_motion()`): over the whole
/// travel the moving parts stay clear of everything else. Instanced copies of
/// the motion are held to it too.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MotionCondition {
    pub name: String,
    pub motion: String,
    /// Travel in the unit of the motion; `None` is its declared limit.
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// Least distance to every other part; 0 allows contact, not collision.
    pub clearance_mm: f64,
    /// Parts and groups that touch the moving parts by design (pivots, runners):
    /// they may touch or come near, not collide.
    pub ignore: BTreeSet<String>,
    /// Parts and groups left out of the check, each named in its result.
    pub unchecked: BTreeSet<String>,
    pub hint: String,
}

/// One motion a [`MotionCondition`] covers: the named one or an instanced copy.
#[derive(Clone, Debug)]
pub struct CoveredMotion<'m> {
    pub condition: &'m MotionCondition,
    pub motion: &'m ProgramMotion,
    pub from: f64,
    pub to: f64,
    /// The ignored parts, with the members of groups; those of the copy for a copy.
    pub ignored: BTreeSet<String>,
    /// The parts left out of the check, told alike.
    pub unchecked: BTreeSet<String>,
}

/// Issue kind of a motion whose position its travel does not take.
pub(crate) const JOINT_OUT_OF_RANGE: &str = "joint_out_of_range";
/// Issue kind of a motion condition that names no motion or leaves its limits.
pub(crate) const MOTION_CONDITION_INVALID: &str = "motion_condition_invalid";
/// Issue kind of a motion condition the exact solids have not settled.
pub const MOTION_UNVERIFIED: &str = "motion_unverified";
/// Issue kind of a motion condition that does not hold.
pub const MOTION_BLOCKED: &str = "motion_blocked";

impl CoveredMotion<'_> {
    #[must_use]
    pub fn unit(&self) -> &'static str {
        self.motion.unit()
    }

    /// The condition in words, for messages; `clearance_mm` is what the parts
    /// spoken of keep.
    #[must_use]
    pub fn requirement(&self, clearance_mm: f64) -> String {
        let text = crate::eval::number_text;
        let required = if clearance_mm > 0.0 {
            format!("at least {} mm", text(clearance_mm))
        } else {
            "no collision".to_owned()
        };
        format!(
            "{required} from {} to {} {}",
            text(self.from),
            text(self.to),
            self.unit()
        )
    }

    /// The condition and the motion it is held for: a condition covers the
    /// instanced copies of its motion too.
    #[must_use]
    pub fn subject(&self) -> String {
        format!("{}: {}", self.condition.name, self.motion.name)
    }

    /// Whether the motion takes all of the travel the condition asks for.
    pub(crate) fn within_limits(&self) -> bool {
        let limits = self.motion.limits;
        limits.contains(self.from) && limits.contains(self.to)
    }

    /// The condition was not settled, and `reason` says why.
    #[must_use]
    pub fn unverified(&self, reason: &str, hint: String) -> crate::Issue {
        crate::Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: Some(self.subject()),
            severity: crate::Severity::Warning,
            kind: MOTION_UNVERIFIED,
            parts: self.motion.endpoints.to_vec(),
            message: format!(
                "{}: motion {} is not verified ({reason}); required: {}",
                self.condition.name,
                self.motion.name,
                self.requirement(self.condition.clearance_mm)
            ),
            where_mm: None,
            hint,
        }
    }
}

/// A declared motion some of whose travel nothing asks to check.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UncheckedTravel {
    pub motion: String,
    pub unit: &'static str,
    /// The declared limits.
    pub travel: [f64; 2],
    /// The parts of it that a check covers, in order.
    pub checked: Vec<[f64; 2]>,
}

/// The spans in order, those that meet as one.
fn joined(spans: impl Iterator<Item = [f64; 2]>) -> Vec<[f64; 2]> {
    let mut spans = spans.collect::<Vec<_>>();
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut joined: Vec<[f64; 2]> = Vec::new();
    for [from, to] in spans {
        match joined.last_mut() {
            Some(last) if from <= last[1] => last[1] = last[1].max(to),
            _ => joined.push([from, to]),
        }
    }
    joined
}

/// Whether the spans together leave nothing of `travel` out.
pub(crate) fn covers(spans: impl Iterator<Item = [f64; 2]>, travel: [f64; 2]) -> bool {
    (joined(spans).iter()).any(|[from, to]| *from <= travel[0] && travel[1] <= *to)
}

impl ProgramMotion {
    /// The unit of its position and limits.
    #[must_use]
    pub fn unit(&self) -> &'static str {
        match self.kind {
            AssemblyJointKind::Prismatic { .. } => "mm",
            _ => "degrees",
        }
    }

    pub fn transform(&self) -> Option<Transform> {
        self.kind.transform_from_zero()
    }

    pub(crate) fn instanced(&self, instance: &ProgramInstance) -> Self {
        let axis = |axis: AssemblyJointAxis| {
            let pivot = frame::apply(&instance.rotation, axis.pivot_in_parent_mm());
            AssemblyJointAxis::new(
                frame::apply(&instance.rotation, axis.direction_in_parent()),
                std::array::from_fn(|i| pivot[i] + instance.at_mm[i]),
            )
        };
        let kind = match self.kind {
            AssemblyJointKind::Prismatic {
                axis: a,
                limits,
                position_mm,
            } => AssemblyJointKind::Prismatic {
                axis: axis(a),
                limits,
                position_mm,
            },
            AssemblyJointKind::Revolute {
                axis: a,
                limits,
                position_degrees,
            } => AssemblyJointKind::Revolute {
                axis: axis(a),
                limits,
                position_degrees,
            },
            other => other,
        };
        Self {
            name: format!("{}/{}", instance.name, self.name),
            endpoints: self
                .endpoints
                .each_ref()
                .map(|name| format!("{}/{name}", instance.name)),
            instanced: true,
            kind,
            limits: self.limits,
            position: self.position,
        }
    }
}

/// What `ties` lead to from the parts `from`, directly or through others, each
/// with the joint that leads to it; a barred part is neither named nor passed.
fn fastened_to<'m>(
    from: &BTreeSet<String>,
    ties: &BTreeMap<&'m str, Vec<(&'m str, &'m Joint)>>,
    barred: impl Fn(&str) -> bool,
) -> BTreeMap<&'m str, &'m Joint> {
    let mut reached = BTreeMap::new();
    let mut pending: Vec<&str> = from.iter().map(String::as_str).collect();
    while let Some(part) = pending.pop() {
        for &(next, joint) in ties.get(part).into_iter().flatten() {
            if !barred(next) && !reached.contains_key(next) {
                reached.insert(next, joint);
                pending.push(next);
            }
        }
    }
    reached
}

impl ProgramModel {
    /// Includes the endpoint itself, groups and all their leaf members.
    pub fn member_names(&self, endpoint: &str) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut pending = vec![endpoint.to_owned()];
        while let Some(name) = pending.pop() {
            if names.insert(name.clone())
                && let Some(group) = self.groups.iter().find(|group| group.name == name)
            {
                pending.extend(group.members.iter().cloned());
            }
        }
        names
    }

    /// The parts fastened to those `moving` that a motion against `anchor`
    /// leaves standing where they are, each with the joint that leads to it.
    /// A part that the standing side holds too is not among them; the standing side is the anchor, what is grounded and what is
    /// fastened to either.
    #[must_use]
    pub fn left_behind(&self, anchor: &str, moving: &BTreeSet<String>) -> BTreeMap<&str, &Joint> {
        let mut ties: BTreeMap<&str, Vec<(&str, &Joint)>> = BTreeMap::new();
        for joint in self.joints.iter().filter(|joint| joint.fastens()) {
            let [a, b] = joint.parts.each_ref().map(String::as_str);
            ties.entry(a).or_default().push((b, joint));
            ties.entry(b).or_default().push((a, joint));
        }
        let mut standing = self.member_names(anchor);
        standing.extend(self.grounded_parts());
        standing.retain(|part| !moving.contains(part));
        let held = fastened_to(&standing, &ties, |part| moving.contains(part));
        fastened_to(moving, &ties, |part| {
            moving.contains(part) || standing.contains(part) || held.contains_key(part)
        })
    }

    /// Every motion the conditions of the program cover, with its travel.
    /// Conditions that name no motion or leave its limits are not among them:
    /// [`crate::validate()`] reports those.
    #[must_use]
    pub fn covered_motions(&self) -> Vec<CoveredMotion<'_>> {
        self.motion_conditions
            .iter()
            .flat_map(|condition| self.motions_of(condition))
            .filter(CoveredMotion::within_limits)
            .collect()
    }

    /// The motions whose declared travel neither the conditions of the program
    /// nor `asked`, a check of one motion from one position to another, cover
    /// from end to end.
    #[must_use]
    pub fn unchecked_travel(&self, asked: Option<(&str, f64, f64)>) -> Vec<UncheckedTravel> {
        let covered = self.covered_motions();
        let unchecked = |motion: &ProgramMotion| {
            let limits = motion.limits;
            let spans = (covered.iter())
                .map(|covered| (covered.motion.name.as_str(), covered.from, covered.to))
                .chain(asked.filter(|(_, from, to)| limits.contains(*from) && limits.contains(*to)))
                .filter(|(name, ..)| *name == motion.name)
                .map(|(_, from, to)| [from.min(to), from.max(to)]);
            let checked = joined(spans);
            let travel = [limits.min(), limits.max()];
            (travel[0] < travel[1] && checked != [travel]).then(|| UncheckedTravel {
                motion: motion.name.clone(),
                unit: motion.unit(),
                travel,
                checked,
            })
        };
        self.motions.iter().filter_map(unchecked).collect()
    }

    pub(crate) fn motions_of<'m>(
        &'m self,
        condition: &'m MotionCondition,
    ) -> impl Iterator<Item = CoveredMotion<'m>> {
        self.motions.iter().filter_map(move |motion| {
            // "copy/inner/" of the copy "copy/inner/travel" of "travel".
            let copy = motion.name.strip_suffix(condition.motion.as_str())?;
            if !copy.is_empty() && !(motion.instanced && copy.ends_with('/')) {
                return None;
            }
            let members = |listed: &BTreeSet<String>| {
                (listed.iter())
                    .flat_map(|name| {
                        // A copy ignores its own pivot, not the original's.
                        let copied = format!("{copy}{name}");
                        let names = self.member_names(&copied);
                        let known = names.len() > 1 || self.part(&copied).is_some();
                        if known {
                            names
                        } else {
                            self.member_names(name)
                        }
                    })
                    .collect()
            };
            Some(CoveredMotion {
                condition,
                motion,
                from: condition.from.unwrap_or(motion.limits.min()),
                to: condition.to.unwrap_or(motion.limits.max()),
                ignored: members(&condition.ignore),
                unchecked: members(&condition.unchecked),
            })
        })
    }
}

fn validate_shared(model: &ProgramModel, motion: &ProgramMotion) -> anyhow::Result<()> {
    if motion.instanced {
        return Ok(());
    }
    let target = &motion.endpoints[1];
    if model
        .instances
        .iter()
        .any(|i| &i.name != target && model.member_names(&i.name).contains(target))
    {
        anyhow::bail!(
            "joint {:?}: cannot drive a copied member separately; declare its motion before component() in the shared definition",
            motion.name
        );
    }
    if let Some(owner) = model
        .components
        .iter()
        .find(|c| c.groups.iter().any(|g| g.members.contains(target)))
        && !owner.motions.contains(motion)
    {
        anyhow::bail!(
            "joint {:?}: shared member {target:?} requires both endpoints and its motion before component({:?}); move the whole instance for independent placement",
            motion.name,
            owner.name
        );
    }
    Ok(())
}

pub(crate) fn validate(model: &ProgramModel) -> anyhow::Result<()> {
    let moving = model
        .motions
        .iter()
        .map(|m| model.member_names(&m.endpoints[1]))
        .collect::<Vec<_>>();
    for (index, motion) in model.motions.iter().enumerate() {
        let [anchor, target] = &motion.endpoints;
        for name in [anchor, target] {
            if model.part(name).is_none() && !model.groups.iter().any(|g| &g.name == name) {
                anyhow::bail!("joint {:?}: unknown endpoint {name:?}", motion.name);
            }
        }
        validate_shared(model, motion)?;
        let anchored = model.member_names(anchor);
        if !moving[index].is_disjoint(&anchored) {
            anyhow::bail!(
                "joint {:?}: anchor and moving endpoint overlap; choose disjoint assemblies",
                motion.name
            );
        }
        for (other, names) in moving.iter().enumerate() {
            if other == index {
                continue;
            }
            if !moving[index].is_disjoint(names)
                && (moving[index] == *names
                    || (!moving[index].is_subset(names) && !names.is_subset(&moving[index])))
            {
                anyhow::bail!(
                    "joint {:?}: moving endpoints overlap; use one motion per assembly",
                    motion.name
                );
            }
            // A parent carries both sides of an internal joint. Separate driven-anchor
            // chains need the canonical constraint solver, not an order-dependent pose.
            if !anchored.is_disjoint(names)
                && !(anchored.is_subset(names) && moving[index].is_subset(names))
            {
                anyhow::bail!(
                    "joint {:?}: its anchor is driven by another joint; coupled motion chains are not yet supported",
                    motion.name
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn pose(reference: &ProgramModel) -> anyhow::Result<ProgramModel> {
    validate(reference)?;
    let mut posed = reference.clone();
    let mut motions = reference
        .motions
        .iter()
        .map(|m| (m, reference.member_names(&m.endpoints[1])))
        .collect::<Vec<_>>();
    // Descendant motion is expressed in the reference frame, then carried by its parent.
    motions.sort_by_key(|(_, names)| names.len());
    for (motion, names) in motions {
        let transform = motion.transform().ok_or_else(|| {
            anyhow::anyhow!("joint {:?}: invalid motion axis or position", motion.name)
        })?;
        let matrix = transform.matrix();
        let rotation = std::array::from_fn(|row| std::array::from_fn(|col| matrix[row * 4 + col]));
        let shift = [matrix[3], matrix[7], matrix[11]];
        for part in &mut posed.parts {
            if names.contains(&part.name) {
                crate::eval::pose_part(part, &rotation, shift);
            }
        }
        for joint in &mut posed.joints {
            if joint.parts.iter().all(|name| names.contains(name)) {
                for point in &mut joint.fasteners_mm {
                    *point = transform.transform_point(*point);
                }
                joint.volume_mm = joint
                    .volume_mm
                    .map(|(min, max)| frame::Obb::new(shift, &rotation, min, max).world_bounds());
            }
        }
    }
    Ok(posed)
}

pub(crate) fn issues(model: &ProgramModel, issues: &mut Vec<crate::Issue>) {
    for motion in &model.motions {
        if !motion.limits.contains(motion.position) {
            issues.push(crate::Issue {
                measured: Some({
                    let measured = Measured::of(motion.position, motion.unit());
                    if motion.position > motion.limits.max() {
                        measured.required(Comparison::AtMost, motion.limits.max())
                    } else {
                        measured.required(Comparison::AtLeast, motion.limits.min())
                    }
                }),
                source_lines: Vec::new(),
                subject: Some(motion.name.clone()),
                severity: crate::Severity::Error,
                kind: JOINT_OUT_OF_RANGE,
                parts: motion.endpoints.to_vec(),
                message: format!(
                    "joint {} position {} is outside {}",
                    motion.name,
                    crate::eval::number_text(motion.position),
                    crate::eval::range_text(Some(motion.limits.min()), Some(motion.limits.max()))
                ),
                where_mm: None,
                hint:
                    "Set the position inside the declared travel range; the pose was not clamped."
                        .to_owned(),
            });
        }
    }
    for condition in &model.motion_conditions {
        condition_issues(model, condition, issues);
    }
}

/// A condition stays unverified until the exact solids settle it; one that
/// cannot be checked at all must not look met.
fn condition_issues(
    model: &ProgramModel,
    condition: &MotionCondition,
    issues: &mut Vec<crate::Issue>,
) {
    let invalid = |subject: String, parts: Vec<String>, message: String, hint: &str| crate::Issue {
        measured: None,
        source_lines: Vec::new(),
        subject: Some(subject),
        severity: crate::Severity::Error,
        kind: MOTION_CONDITION_INVALID,
        parts,
        message: format!("{}: {message}", condition.name),
        where_mm: None,
        hint: hint.to_owned(),
    };
    let mut covered = model.motions_of(condition).peekable();
    if covered.peek().is_none() {
        issues.push(invalid(
            condition.name.clone(),
            Vec::new(),
            format!("the program has no motion named {:?}", condition.motion),
            "Name a motion declared with joint(a, b, kind=\"motion\", name=..., motion=...).",
        ));
    }
    for covered in covered {
        let limits = covered.motion.limits;
        if covered.within_limits() {
            issues.push(covered.unverified(
                "the exact solids were not checked",
                "Apply or validate the program in Kečup, which checks the whole travel.".to_owned(),
            ));
        } else {
            issues.push(invalid(
                covered.subject(),
                covered.motion.endpoints.to_vec(),
                format!(
                    "the travel {} to {} leaves the limits of motion {}, {}",
                    crate::eval::number_text(covered.from),
                    crate::eval::number_text(covered.to),
                    covered.motion.name,
                    crate::eval::range_text(Some(limits.min()), Some(limits.max()))
                ),
                "Keep start and end inside the limits of the motion, or widen its limits.",
            ));
        }
    }
}
