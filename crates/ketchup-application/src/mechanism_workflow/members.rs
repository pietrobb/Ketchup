//! Frame members in the equilibrium model (mechanism checks, roadmap C2): a steel or
//! aluminium part that bends instead of moving as a rigid body. It becomes a planar
//! member built into the parts that hold its two ends, with the section read from its
//! surface (`frame_member`) and the elastic modulus of its material.
//!
//! A member is held only by its ends: a joint, spring or contact on the member itself is
//! rejected. An end held by another member is welded to it, at its end or at a node that
//! splits it. The member's weight and the loads on it go to the ends and nodes beside
//! them by the lever rule; the bending they cause between those is not computed.

use super::{Anchor, Builder, MechanismRejection, MechanismRequest};
use crate::frame_member::MemberSection;
use crate::validation_rules::{ValidationRules, occurrence_materials};
use ketchup_analysis::mechanism::{PlanarBody, PlanarLoad, PlanarMember, PlanarPoint};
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
}

/// Where the members of a frame meet. A member's end held by another member is welded to
/// it: at that member's end, or at a node splitting it where the end meets it. A node
/// held by no part is a bare point of the frame that moves and turns like a body.
#[derive(Debug, Default)]
pub(super) struct FrameLayout {
    /// The stations of each member of the request, from its first end to its second;
    /// none for a member whose parts are missing.
    stations: Vec<Vec<Station>>,
}

#[derive(Clone, Copy, Debug)]
struct Station {
    /// Along the member's chord: 0 at its first end, 1 at its second.
    along: f64,
    point: PlanarPoint,
}

/// Where `point` meets the chord `ends`: how far along it (0 to 1 between the ends,
/// unclamped) and its distance from the nearest point between the ends.
fn meet(ends: [[f64; 2]; 2], point: [f64; 2]) -> (f64, f64) {
    let chord = sub2(ends[1], ends[0]);
    let length_squared = dot2(chord, chord);
    let along = if length_squared > 0.0 {
        dot2(sub2(point, ends[0]), chord) / length_squared
    } else {
        0.0
    };
    let nearest = lerp2(ends[0], ends[1], along.clamp(0.0, 1.0));
    let offset = sub2(point, nearest);
    (along, dot2(offset, offset).sqrt())
}

fn lerp2(from: [f64; 2], to: [f64; 2], along: f64) -> [f64; 2] {
    [
        from[0] + along * (to[0] - from[0]),
        from[1] + along * (to[1] - from[1]),
    ]
}

/// How far from a member's centreline an end meeting it may lie: twice its radius of
/// gyration, which reaches its surface for tubes, solid bars and I-sections alike, since
/// a member welded on is drawn ending at that surface.
fn reach(member: &FrameMember) -> f64 {
    let reach = 2.0 * (member.section.second_moment_mm4 / member.section.area_mm2).sqrt();
    if reach.is_finite() { reach } else { 0.0 }
}

/// A meeting point: a member's end (`2 × member + end`) or a point inside a member.
enum Meeting {
    End,
    Inside { member: usize, along: f64 },
}

impl Builder<'_> {
    /// The member's ends in the plane.
    fn member_ends(&self, member: &FrameMember) -> [[f64; 2]; 2] {
        member
            .section
            .ends_mm
            .map(|end| self.plane.point(Vec3::from(end)))
    }

    /// Every member, welded into the parts and members that hold its ends, split where
    /// other members end on it.
    pub(super) fn members(&mut self, members: &[FrameMember]) {
        let usable = members
            .iter()
            .map(|member| {
                let item = format!("frame member {}", member.part.root_occurrence().0);
                self.resolve(&member.part, &item).is_some()
                    && member
                        .held_by
                        .iter()
                        .all(|held_by| self.resolve(held_by, &item).is_some())
            })
            .collect::<Vec<_>>();
        let ends = members
            .iter()
            .map(|member| self.member_ends(member))
            .collect::<Vec<_>>();
        let mut meetings = (0..2 * members.len())
            .map(|_| Meeting::End)
            .collect::<Vec<_>>();
        let mut joined = (0..meetings.len()).collect::<Vec<_>>();
        let mut fixed = vec![None; meetings.len()];
        for (index, member) in members.iter().enumerate() {
            if !usable[index] {
                continue;
            }
            for (end, held_by) in member.held_by.iter().enumerate() {
                let slot = 2 * index + end;
                let Some(host) = members
                    .iter()
                    .position(|candidate| candidate.part.is_prefix_of(held_by))
                else {
                    fixed[slot] = Some((held_by.clone(), self.bodies.anchor(held_by)));
                    continue;
                };
                if !usable[host] {
                    continue;
                }
                let host_ends = ends[host];
                let (along, distance_mm) = meet(host_ends, ends[index][end]);
                let reach = reach(&members[host]);
                let length = sub2(host_ends[1], host_ends[0]);
                let length = dot2(length, length).sqrt();
                if distance_mm > reach {
                    self.rejections
                        .push(MechanismRejection::MemberEndOffMember {
                            member: member.part.clone(),
                            held_by: members[host].part.clone(),
                            distance_mm,
                        });
                    continue;
                }
                let other = if along * length <= reach {
                    2 * host
                } else if (1.0 - along) * length <= reach {
                    2 * host + 1
                } else if let Some(inside) = meetings.iter().position(|meeting| {
                    matches!(meeting, Meeting::Inside { member, along: at }
                        if *member == host && (at - along).abs() * length <= reach)
                }) {
                    inside
                } else {
                    meetings.push(Meeting::Inside {
                        member: host,
                        along,
                    });
                    joined.push(joined.len());
                    fixed.push(None);
                    meetings.len() - 1
                };
                let (slot, other) = (
                    super::find(&mut joined, slot),
                    super::find(&mut joined, other),
                );
                joined[slot] = other;
            }
        }
        let groups = (0..meetings.len())
            .map(|meeting| super::find(&mut joined, meeting))
            .collect::<Vec<_>>();
        let names = super::instance_names(self.snapshot);
        let name_of = |path: &InstancePath| {
            names
                .get(path)
                .cloned()
                .unwrap_or_else(|| format!("occurrence {}", path.root_occurrence().0))
        };
        let mut anchors = vec![None; meetings.len()];
        for group in groups
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
        {
            let in_group = (0..meetings.len())
                .filter(|meeting| groups[*meeting] == group)
                .collect::<Vec<_>>();
            let mut parts: Vec<(InstancePath, Anchor)> = Vec::new();
            for (part, anchor) in in_group
                .iter()
                .filter_map(|meeting| fixed[*meeting].clone())
            {
                if parts.iter().all(|(_, known)| *known != anchor) {
                    parts.push((part, anchor));
                }
            }
            let anchor = match parts.as_slice() {
                [] => {
                    let mut meeting_members = Vec::new();
                    for meeting in &in_group {
                        let member = match meetings[*meeting] {
                            Meeting::End => meeting / 2,
                            Meeting::Inside { member, .. } => member,
                        };
                        if !meeting_members.contains(&members[member].part) {
                            meeting_members.push(members[member].part.clone());
                        }
                    }
                    if meeting_members.len() < 2 {
                        // A free end: nothing holds it.
                        continue;
                    }
                    let centre_mm = in_group
                        .iter()
                        .find_map(|meeting| match meetings[*meeting] {
                            Meeting::Inside { member, along } => {
                                Some(lerp2(ends[member][0], ends[member][1], along))
                            }
                            Meeting::End => None,
                        })
                        .unwrap_or(ends[in_group[0] / 2][in_group[0] % 2]);
                    let joint = meeting_members
                        .iter()
                        .map(name_of)
                        .collect::<Vec<_>>()
                        .join(" + ");
                    self.model.assumptions.push(format!(
                        "the joint of {joint} is taken as rigid (welded): the members \
                         turn together there"
                    ));
                    let body = self.model.mechanism.bodies.len();
                    self.model.mechanism.bodies.push(PlanarBody {
                        name: format!("joint of {joint}"),
                        centre_mm,
                    });
                    self.model.body_members.push(meeting_members);
                    Anchor::Body(body)
                }
                [(_, anchor)] => *anchor,
                [(first, _), (second, _), ..] => {
                    self.rejections
                        .push(MechanismRejection::MembersMeetOnTwoParts {
                            first: first.clone(),
                            second: second.clone(),
                        });
                    continue;
                }
            };
            for meeting in in_group {
                anchors[meeting] = Some(anchor);
            }
        }
        let mut layout = FrameLayout::default();
        for (index, member) in members.iter().enumerate() {
            let station = |along: f64, meeting: usize, at_mm: [f64; 2]| {
                anchors[meeting].map(|on| Station {
                    along,
                    point: PlanarPoint { on, at_mm },
                })
            };
            let mut stations = vec![station(0.0, 2 * index, ends[index][0])];
            let mut inside = meetings
                .iter()
                .enumerate()
                .filter_map(|(meeting, kind)| match kind {
                    Meeting::Inside { member, along } if *member == index => {
                        Some((*along, meeting))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            inside.sort_by(|left, right| left.0.total_cmp(&right.0));
            for (along, meeting) in inside {
                stations.push(station(
                    along,
                    meeting,
                    lerp2(ends[index][0], ends[index][1], along),
                ));
            }
            stations.push(station(1.0, 2 * index + 1, ends[index][1]));
            let stations = if usable[index] {
                stations.into_iter().collect::<Option<Vec<_>>>()
            } else {
                None
            };
            let Some(stations) = stations else {
                layout.stations.push(Vec::new());
                continue;
            };
            let item = format!("frame member {}", member.part.root_occurrence().0);
            let parts = stations.len() - 1;
            let mut built = false;
            for (part, pair) in stations.windows(2).enumerate() {
                if pair
                    .iter()
                    .all(|station| station.point.on == Anchor::Ground)
                {
                    continue;
                }
                let name = if parts == 1 {
                    item.clone()
                } else {
                    format!("{item} (part {} of {parts})", part + 1)
                };
                self.model.mechanism.members.push(PlanarMember {
                    name,
                    ends: [pair[0].point, pair[1].point],
                    youngs_modulus_n_per_mm2: member.youngs_modulus_n_per_mm2,
                    area_mm2: member.section.area_mm2,
                    second_moment_mm4: member.section.second_moment_mm4,
                });
                self.model.frame_members.push(member.part.clone());
                built = true;
            }
            if built {
                self.model.assumptions.push(format!(
                    "{item} carries its weight and the loads on it to its ends and joints \
                     by the lever rule: its bending under them between them is not computed"
                ));
            }
            layout.stations.push(stations);
        }
        self.frame = layout;
    }

    /// A load on `member` given to the bodies that hold the ends of the part of it the
    /// load is on; `load` makes the planar load for one end from that end's body, point
    /// and share.
    pub(super) fn load_on_member(
        &mut self,
        members: &[FrameMember],
        member: &FrameMember,
        at_mm: [f64; 2],
        ramped: bool,
        load: impl Fn(usize, [f64; 2], f64) -> PlanarLoad,
    ) {
        let Some(index) = members
            .iter()
            .position(|candidate| candidate.part == member.part)
        else {
            return;
        };
        let Some(stations) = self.frame.stations.get(index) else {
            return;
        };
        let (along, _) = meet(self.member_ends(member), at_mm);
        let Some(pair) = stations
            .windows(2)
            .find(|pair| along <= pair[1].along)
            .or_else(|| stations.windows(2).last())
        else {
            // A member whose parts are missing; that is rejected already.
            return;
        };
        let ends = [pair[0].point, pair[1].point];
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
