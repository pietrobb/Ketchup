//! Frame members in the equilibrium model (mechanism checks, roadmap C2): a steel or
//! aluminium part that bends instead of moving as a rigid body. It becomes a planar
//! member built into the parts that hold its two ends, with the section read from its
//! surface (`frame_member`) and the elastic modulus of its material.
//!
//! A member is held only by its ends: a joint, spring or contact on the member itself is
//! rejected, and so is an end held by another member, since members meeting at a node are
//! not read yet. The member's weight and the loads on it go to its ends by the lever rule
//! along the member; the bending they cause within the member is not computed.

use super::{Anchor, Builder, MechanismRejection, MechanismRequest};
use crate::frame_member::MemberSection;
use crate::validation_rules::{ValidationRules, occurrence_materials};
use ketchup_analysis::mechanism::{PlanarLoad, PlanarMember, PlanarPoint};
use ketchup_geometry::linalg::{Vec3, dot2, sub2};
use ketchup_model::assembly_ground_contact::AssemblyContactSurface;
use ketchup_model::document::{ClassificationError, InstancePath, Snapshot};
use std::fmt;

/// A part that bends as a member of a frame instead of moving as a rigid body.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameMember {
    pub part: InstancePath,
    pub section: MemberSection,
    pub youngs_modulus_n_per_mm2: f64,
    /// The parts each end is built into, in the order of `section.ends_mm`; a grounded
    /// part holds its end on the ground.
    pub held_by: [InstancePath; 2],
}

/// Why a part has no elastic modulus to bend with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberModulusError {
    /// The material classification of the document cannot be read.
    Classification(ClassificationError),
    /// The part declares no material; a member's stiffness is not assumed.
    NoMaterial,
    /// The rules give no elastic modulus for the part's material.
    NoModulus { material: String },
}

impl fmt::Display for MemberModulusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Classification(error) => write!(f, "the material classification: {error}"),
            Self::NoMaterial => write!(
                f,
                "the part declares no material, so its stiffness is not known"
            ),
            Self::NoModulus { material } => write!(
                f,
                "the rules give no elastic modulus for material {material:?}"
            ),
        }
    }
}

impl std::error::Error for MemberModulusError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Classification(error) => Some(error),
            Self::NoMaterial | Self::NoModulus { .. } => None,
        }
    }
}

/// The elastic modulus of the material `part` declares, N/mm². Unlike the self-weight
/// check, no default material is taken: a member's stiffness decides its bending.
///
/// # Errors
/// The [`MemberModulusError`] that leaves the part without a modulus.
pub fn member_modulus(
    snapshot: &Snapshot,
    rules: &ValidationRules,
    part: &InstancePath,
) -> Result<f64, MemberModulusError> {
    let materials = occurrence_materials(snapshot).map_err(MemberModulusError::Classification)?;
    let material = materials
        .get(&part.root_occurrence())
        .ok_or(MemberModulusError::NoMaterial)?;
    rules
        .materials
        .get(material)
        .map(|properties| properties.elastic_modulus_n_mm2)
        .ok_or_else(|| MemberModulusError::NoModulus {
            material: material.clone(),
        })
}

/// The member that `path` is, or lies in.
pub(super) fn member_of<'a>(
    members: &'a [FrameMember],
    path: &InstancePath,
) -> Option<&'a FrameMember> {
    members.iter().find(|member| member.part.is_prefix_of(path))
}

/// Every joint, spring and contact that names a member part.
pub(super) fn reject_held_by_members(
    snapshot: &Snapshot,
    request: &MechanismRequest<'_>,
    rejections: &mut Vec<MechanismRejection>,
) {
    let mut reject = |item: String, path: &InstancePath| {
        if let Some(member) = member_of(request.members, path) {
            rejections.push(MechanismRejection::OnMember {
                item,
                member: member.part.clone(),
            });
        }
    };
    for joint in snapshot.assembly_joints() {
        let item = format!("joint {}", joint.id().0);
        reject(item.clone(), joint.parent_instance_path());
        reject(item, joint.child_instance_path());
    }
    for spring in snapshot.assembly_springs() {
        let item = format!("spring {}", spring.id().0);
        reject(item.clone(), spring.end_a().instance_path());
        reject(item, spring.end_b().instance_path());
    }
    for contact in snapshot.assembly_ground_contacts() {
        let item = format!("contact {}", contact.id().0);
        reject(item.clone(), contact.contact().instance_path());
        if let AssemblyContactSurface::Part { instance_path, .. } = contact.surface() {
            reject(item, instance_path);
        }
    }
    for path in snapshot.grounded_instances() {
        reject("the grounding".to_owned(), path);
    }
    for member in request.members {
        for held_by in &member.held_by {
            if member_of(request.members, held_by).is_some() {
                rejections.push(MechanismRejection::MemberEndOnMember {
                    member: member.part.clone(),
                    held_by: held_by.clone(),
                });
            }
        }
    }
}

/// The shares of a load at `at_mm` that the member's ends carry: the lever rule along
/// the member, a load beyond an end carried by that end alone.
fn end_shares(ends: [[f64; 2]; 2], at_mm: [f64; 2]) -> [f64; 2] {
    let chord = sub2(ends[1], ends[0]);
    let length_squared = dot2(chord, chord);
    let second = if length_squared > 0.0 {
        (dot2(sub2(at_mm, ends[0]), chord) / length_squared).clamp(0.0, 1.0)
    } else {
        0.5
    };
    [1.0 - second, second]
}

impl Builder<'_> {
    /// The member's ends in the plane and what holds each.
    fn member_ends(&self, member: &FrameMember) -> [PlanarPoint; 2] {
        std::array::from_fn(|end| PlanarPoint {
            on: self.bodies.anchor(&member.held_by[end]),
            at_mm: self.plane.point(Vec3::from(member.section.ends_mm[end])),
        })
    }

    /// Every member, built into the parts that hold its ends.
    pub(super) fn members(&mut self, members: &[FrameMember]) {
        for member in members {
            let item = format!("frame member {}", member.part.root_occurrence().0);
            // An end on a member is rejected already.
            if member
                .held_by
                .iter()
                .any(|held_by| member_of(members, held_by).is_some())
                || self.resolve(&member.part, &item).is_none()
                || member
                    .held_by
                    .iter()
                    .any(|held_by| self.resolve(held_by, &item).is_none())
            {
                continue;
            }
            let ends = self.member_ends(member);
            if ends.iter().all(|end| end.on == Anchor::Ground) {
                continue;
            }
            self.model.mechanism.members.push(PlanarMember {
                name: item.clone(),
                ends,
                youngs_modulus_n_per_mm2: member.youngs_modulus_n_per_mm2,
                area_mm2: member.section.area_mm2,
                second_moment_mm4: member.section.second_moment_mm4,
            });
            self.model.frame_members.push(member.part.clone());
            self.model.assumptions.push(format!(
                "{item} carries its weight and the loads on it to its ends by the lever \
                 rule: its bending under them between the ends is not computed"
            ));
        }
    }

    /// A load on `member` given to the bodies that hold its ends; `load` makes the
    /// planar load for one end from that end's body, point and share.
    pub(super) fn load_on_member(
        &mut self,
        members: &[FrameMember],
        member: &FrameMember,
        at_mm: [f64; 2],
        ramped: bool,
        load: impl Fn(usize, [f64; 2], f64) -> PlanarLoad,
    ) {
        // An end on a member is rejected already.
        if member
            .held_by
            .iter()
            .any(|held_by| member_of(members, held_by).is_some())
        {
            return;
        }
        let ends = self.member_ends(member);
        let shares = end_shares(ends.map(|end| end.at_mm), at_mm);
        for (end, share) in ends.iter().zip(shares) {
            if let Anchor::Body(body) = end.on
                && share > 0.0
            {
                let load = load(body, end.at_mm, share);
                let loads = if ramped {
                    &mut self.model.mechanism.ramped_loads
                } else {
                    &mut self.model.mechanism.permanent_loads
                };
                loads.push(load);
            }
        }
    }
}
