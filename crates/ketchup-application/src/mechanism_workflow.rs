//! The equilibrium model of a mechanism built from the document (mechanism checks, roadmap
//! C3): occurrences become rigid bodies in one plane, revolute joints become pins, springs
//! (A1) springs, one-sided contacts (A3) contacts, the self-weight (B1) permanent loads and
//! a load case (B4) the loads ramped from 0 to 100 %.
//!
//! A body is an occurrence together with everything nested in it, except what a joint
//! moves on its own; a fixed joint joins its two parts into one body, and a grounded
//! occurrence or instance makes its body the ground. Everything the planar check cannot
//! represent (sliding and screw joints, mates, couplings and drives, part joints, pin
//! joinery, mechanical conditions, contact declarations, and any axis, spring, contact
//! normal or load that leaves the plane) is rejected with its reason, never dropped, and
//! no model is returned while anything is rejected. The result carries the digest of its
//! inputs, as the FEA results do. A part declared as a frame member bends between the
//! parts that hold its ends instead of moving as a rigid body (C2, [`FrameMember`]).

mod members;

pub use members::{FrameMember, MemberModulusError, member_modulus};

use crate::gravity_loads::GravityLoads;
use crate::load_cases::LoadCaseLoads;
use ketchup_analysis::mechanism::{
    Anchor, Carries, MechanismInputError, MechanismSolution, PlanarBody, PlanarContact, PlanarLoad,
    PlanarMechanism, PlanarPin, PlanarPoint, PlanarSpring, SolveSettings, solve_planar_mechanism,
};
use ketchup_geometry::linalg::Vec3;
use ketchup_model::assembly::AssemblyMateId;
use ketchup_model::assembly_ground_contact::{AssemblyContactSurface, AssemblyGroundContactId};
use ketchup_model::assembly_joint::{AssemblyJointId, AssemblyJointKind};
use ketchup_model::assembly_spring::AssemblySpringId;
use ketchup_model::document::{CanonicalError, InstancePath, ResolvedInstance, Snapshot};
use ketchup_model::graph::sha256_bytes;
use ketchup_model::mechanical_contract::MechanicalConditionId;
use ketchup_model::mechanical_coupling::AssemblyMotionCouplingId;
use ketchup_model::pin_joint::PinJointId;
use ketchup_model::tolerance::APPROXIMATION;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The plane the mechanism moves in: `along` is its x, `up` its z, and the bodies turn
/// about `along × up`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MechanismPlane {
    pub origin_mm: [f64; 3],
    pub along: [f64; 3],
    pub up: [f64; 3],
}

/// What to build the equilibrium model from.
#[derive(Clone, Copy, Debug)]
pub struct MechanismRequest<'a> {
    pub plane: MechanismPlane,
    /// The self-weight of every part (B1): present in every load step.
    pub weights: &'a GravityLoads,
    /// The load case (B4) raised from 0 to 100 % on top of the self-weight; none checks
    /// the machine under its own weight only.
    pub case: Option<&'a LoadCaseLoads>,
    /// The parts that bend as frame members; none keeps every part rigid.
    pub members: &'a [FrameMember],
    pub settings: SolveSettings,
}

/// The equilibrium model and where each of its elements came from in the document.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentMechanism {
    pub mechanism: PlanarMechanism,
    /// The occurrences or instances that make up each body, in body order.
    pub body_members: Vec<Vec<InstancePath>>,
    /// The joint of each pin, in pin order.
    pub pin_joints: Vec<AssemblyJointId>,
    /// The spring of each planar spring, in spring order.
    pub springs: Vec<AssemblySpringId>,
    /// The contact of each planar contact, in contact order.
    pub contacts: Vec<AssemblyGroundContactId>,
    /// The part of each planar member, in member order.
    pub frame_members: Vec<InstancePath>,
    /// What the model simplifies, said in words.
    pub assumptions: Vec<String>,
    /// SHA-256 of the document digest, the built model and the solve settings.
    pub inputs_digest: String,
}

/// The settled mechanism, or where it moves, or that it is unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct MechanismCheck {
    pub model: DocumentMechanism,
    pub solution: MechanismSolution,
}

/// One item of the document the planar check cannot represent.
#[derive(Clone, Debug, PartialEq)]
pub enum MechanismRejection {
    /// `along` or `up` is not a direction, or they are not square to each other.
    PlaneNotSquare,
    /// A part named by an element is not in the document.
    MissingPart {
        item: String,
        cause: CanonicalError,
    },
    SlidingJoint(AssemblyJointId),
    ScrewJoint(AssemblyJointId),
    /// A revolute joint whose axis is not square to the plane.
    AxisAcrossPlane(AssemblyJointId),
    /// A revolute joint between two parts a fixed joint already holds together.
    JointInsideOneBody(AssemblyJointId),
    Mate(AssemblyMateId),
    Coupling(AssemblyMotionCouplingId),
    PartJoint {
        id: u64,
    },
    PinJoinery(PinJointId),
    MechanicalCondition(MechanicalConditionId),
    ContactDeclarations {
        count: usize,
    },
    SpringAcrossPlane(AssemblySpringId),
    ContactNormalAcrossPlane(AssemblyGroundContactId),
    GravityAcrossPlane,
    /// The load case was computed from other self-weights than the request's.
    CaseFromOtherWeights {
        case: String,
    },
    LoadAcrossPlane {
        case: String,
        part: String,
    },
    /// The pull at the hitch is not tied to a part, so the plane cannot place it.
    HitchNotTied {
        case: String,
    },
    /// A joint, spring or contact on a frame member: a member is held by its ends only.
    OnMember {
        item: String,
        member: InstancePath,
    },
    /// A frame member's end said to be held by another member lies away from it.
    MemberEndOffMember {
        member: InstancePath,
        held_by: InstancePath,
        distance_mm: f64,
    },
    /// Members meet where two different parts hold them, which would join those parts.
    MembersMeetOnTwoParts {
        first: InstancePath,
        second: InstancePath,
    },
    /// The built model is not valid for the solver.
    Solver(MechanismInputError),
}

impl fmt::Display for MechanismRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlaneNotSquare => write!(
                f,
                "the mechanism plane needs two directions square to each other"
            ),
            Self::MissingPart { item, cause } => {
                write!(f, "{item} names a part not in the document: {cause}")
            }
            Self::SlidingJoint(id) => write!(
                f,
                "joint {} slides: the planar check does not read sliding joints yet",
                id.0
            ),
            Self::ScrewJoint(id) => write!(
                f,
                "joint {} is a screw: the planar check does not read screw joints",
                id.0
            ),
            Self::AxisAcrossPlane(id) => write!(
                f,
                "joint {} turns about an axis that is not square to the mechanism plane",
                id.0
            ),
            Self::JointInsideOneBody(id) => write!(
                f,
                "joint {} turns two parts that a fixed joint already holds together",
                id.0
            ),
            Self::Mate(id) => write!(
                f,
                "mate {}: the planar check does not read mates; use a joint",
                id.0
            ),
            Self::Coupling(id) => write!(
                f,
                "coupling {}: the planar check does not read couplings or drives yet",
                id.0
            ),
            Self::PartJoint { id } => write!(
                f,
                "part joint {id}: the planar check does not read part joints; use a fixed joint"
            ),
            Self::PinJoinery(id) => write!(
                f,
                "pin joinery {}: the planar check does not read joinery; use a fixed joint",
                id.0
            ),
            Self::MechanicalCondition(id) => write!(
                f,
                "mechanical condition {}: the planar check does not read mechanical conditions",
                id.0
            ),
            Self::ContactDeclarations { count } => write!(
                f,
                "{count} contact declarations: the planar check does not read them; \
                 model the contacts as ground contacts"
            ),
            Self::SpringAcrossPlane(id) => {
                write!(f, "spring {} does not lie in the mechanism plane", id.0)
            }
            Self::ContactNormalAcrossPlane(id) => write!(
                f,
                "contact {} presses on a surface whose normal leaves the mechanism plane",
                id.0
            ),
            Self::GravityAcrossPlane => write!(f, "gravity does not lie in the mechanism plane"),
            Self::CaseFromOtherWeights { case } => write!(
                f,
                "load case {case:?} was computed from other self-weights than the check's"
            ),
            Self::LoadAcrossPlane { case, part } => write!(
                f,
                "load case {case:?} loads {part} across the mechanism plane"
            ),
            Self::HitchNotTied { case } => write!(
                f,
                "load case {case:?} pulls at a hitch point that is not tied to a part"
            ),
            Self::OnMember { item, member } => write!(
                f,
                "{item} is attached to frame member {}: a member is held by its ends; \
                 attach it to a part that holds one of them",
                member.root_occurrence().0
            ),
            Self::MemberEndOffMember {
                member,
                held_by,
                distance_mm,
            } => write!(
                f,
                "frame member {} ends {distance_mm:.0} mm away from frame member {}, which \
                 is said to hold it: a member is held by its ends where they meet; move the \
                 end onto it or name the part that holds it",
                member.root_occurrence().0,
                held_by.root_occurrence().0
            ),
            Self::MembersMeetOnTwoParts { first, second } => write!(
                f,
                "frame members meet at a point held by both occurrence {} and occurrence {}: \
                 one part holds a joint of members; name the same part at each end there",
                first.root_occurrence().0,
                second.root_occurrence().0
            ),
            Self::Solver(error) => write!(f, "{error}"),
        }
    }
}

/// Why there is no equilibrium model: every item that cannot be represented.
#[derive(Clone, Debug, PartialEq)]
pub struct MechanismWorkflowError {
    pub rejections: Vec<MechanismRejection>,
}

impl fmt::Display for MechanismWorkflowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "mechanism not checked: ")?;
        for (index, rejection) in self.rejections.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{rejection}")?;
        }
        Ok(())
    }
}

impl std::error::Error for MechanismWorkflowError {}

/// Builds the model and settles it.
///
/// # Errors
/// Every item [`planar_mechanism_from_document`] rejects, or the solver's input problems.
pub fn check_mechanism(
    snapshot: &Snapshot,
    request: &MechanismRequest<'_>,
) -> Result<MechanismCheck, MechanismWorkflowError> {
    let model = planar_mechanism_from_document(snapshot, request)?;
    let solution =
        solve_planar_mechanism(&model.mechanism, &request.settings).map_err(|error| {
            MechanismWorkflowError {
                rejections: vec![MechanismRejection::Solver(error)],
            }
        })?;
    Ok(MechanismCheck { model, solution })
}

/// The equilibrium model of the document's mechanism in the request's plane.
///
/// # Errors
/// A [`MechanismWorkflowError`] listing every item of the document the planar check
/// cannot represent.
pub fn planar_mechanism_from_document(
    snapshot: &Snapshot,
    request: &MechanismRequest<'_>,
) -> Result<DocumentMechanism, MechanismWorkflowError> {
    let mut rejections = Vec::new();
    let Some(plane) = Plane::new(request.plane) else {
        return Err(MechanismWorkflowError {
            rejections: vec![MechanismRejection::PlaneNotSquare],
        });
    };
    reject_unread_items(snapshot, &mut rejections);
    members::reject_held_by_members(snapshot, request, &mut rejections);
    let bodies = Bodies::new(snapshot, request);
    let mut builder = Builder {
        snapshot,
        plane,
        bodies: &bodies,
        rejections,
        frame: members::FrameLayout::default(),
        model: DocumentMechanism {
            mechanism: PlanarMechanism {
                bodies: bodies.planar(snapshot, plane, request),
                springs: Vec::new(),
                pins: Vec::new(),
                contacts: Vec::new(),
                members: Vec::new(),
                permanent_loads: Vec::new(),
                ramped_loads: Vec::new(),
            },
            body_members: bodies.members.clone(),
            pin_joints: Vec::new(),
            springs: Vec::new(),
            contacts: Vec::new(),
            frame_members: Vec::new(),
            assumptions: Vec::new(),
            inputs_digest: String::new(),
        },
    };
    builder.joints();
    builder.springs();
    builder.contacts();
    builder.members(request.members);
    builder.weights(request.weights, request.members);
    if let Some(case) = request.case {
        builder.case(request.weights, case, request.members);
    }
    let Builder {
        rejections,
        mut model,
        ..
    } = builder;
    if !rejections.is_empty() {
        return Err(MechanismWorkflowError { rejections });
    }
    model.inputs_digest = inputs_digest(snapshot, &model.mechanism, &request.settings);
    Ok(model)
}

/// The items that carry forces but that the planar check does not read.
fn reject_unread_items(snapshot: &Snapshot, rejections: &mut Vec<MechanismRejection>) {
    rejections.extend(
        snapshot
            .assembly_mates()
            .map(|mate| MechanismRejection::Mate(mate.id())),
    );
    rejections.extend(
        snapshot
            .assembly_motion_couplings()
            .map(|coupling| MechanismRejection::Coupling(coupling.id())),
    );
    rejections.extend(
        snapshot
            .joints()
            .map(|joint| MechanismRejection::PartJoint { id: joint.id().0 }),
    );
    rejections.extend(
        snapshot
            .pin_joints()
            .map(|joint| MechanismRejection::PinJoinery(joint.id)),
    );
    rejections.extend(
        snapshot
            .mechanical_conditions()
            .map(|condition| MechanismRejection::MechanicalCondition(condition.id())),
    );
    let declarations = snapshot.contact_joints().len();
    if declarations > 0 {
        rejections.push(MechanismRejection::ContactDeclarations {
            count: declarations,
        });
    }
}

/// The plane with unit axes and its normal.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    pub(crate) origin: Vec3,
    pub(crate) along: Vec3,
    pub(crate) up: Vec3,
    pub(crate) normal: Vec3,
}

impl Plane {
    pub(crate) fn new(plane: MechanismPlane) -> Option<Self> {
        let along = Vec3::from(plane.along).normalized()?;
        let up = Vec3::from(plane.up).normalized()?;
        let origin = Vec3::from(plane.origin_mm);
        (origin.is_finite() && along.dot(up).abs() <= APPROXIMATION).then(|| Self {
            origin,
            along,
            up,
            normal: along.cross(up),
        })
    }

    fn point(self, world: Vec3) -> [f64; 2] {
        let offset = world - self.origin;
        [offset.dot(self.along), offset.dot(self.up)]
    }

    fn vector(self, world: Vec3) -> [f64; 2] {
        [world.dot(self.along), world.dot(self.up)]
    }

    /// Whether `world` lies in the plane: its part along the normal is negligible.
    fn holds(self, world: Vec3) -> bool {
        world.dot(self.normal).abs() <= APPROXIMATION * world.length()
    }
}

/// Which body every instance belongs to.
struct Bodies {
    /// Body roots: the root occurrence of every instance any element names, and every
    /// instance a non-fixed joint moves.
    roots: Vec<InstancePath>,
    /// The body of each root after the fixed joints joined them.
    body_of_root: Vec<usize>,
    /// The members of every moving body, in body order.
    members: Vec<Vec<InstancePath>>,
    /// The moving body of each joined body, or none for the ground.
    moving: BTreeMap<usize, usize>,
}

impl Bodies {
    fn new(snapshot: &Snapshot, request: &MechanismRequest<'_>) -> Self {
        // A member is no body, and a joint on it is rejected.
        let rigid = |path: &InstancePath| members::member_of(request.members, path).is_none();
        let joints = snapshot
            .assembly_joints()
            .filter(|joint| {
                rigid(joint.parent_instance_path()) && rigid(joint.child_instance_path())
            })
            .collect::<Vec<_>>();
        let named = named_instances(snapshot, request);
        let mut roots = named
            .iter()
            .filter(|path| rigid(path))
            .map(|path| InstancePath::root(path.root_occurrence()))
            .collect::<BTreeSet<_>>();
        for joint in &joints {
            if !matches!(joint.kind(), AssemblyJointKind::Fixed) {
                roots.insert(joint.child_instance_path().clone());
            }
        }
        let roots = roots.into_iter().collect::<Vec<_>>();
        let mut joined = (0..roots.len()).collect::<Vec<_>>();
        for joint in &joints {
            if matches!(joint.kind(), AssemblyJointKind::Fixed) {
                let parent = find(
                    &mut joined,
                    root_index(&roots, joint.parent_instance_path()),
                );
                let child = find(&mut joined, root_index(&roots, joint.child_instance_path()));
                joined[child] = parent;
            }
        }
        let body_of_root = (0..roots.len())
            .map(|root| find(&mut joined, root))
            .collect::<Vec<_>>();
        let mut grounded = BTreeSet::new();
        for (index, root) in roots.iter().enumerate() {
            let occurrence_grounded =
                root.is_root() && snapshot.occurrence_is_grounded(root.root_occurrence());
            if occurrence_grounded {
                grounded.insert(body_of_root[index]);
            }
        }
        for path in snapshot
            .grounded_instances()
            .iter()
            .filter(|path| rigid(path))
        {
            grounded.insert(body_of_root[root_index(&roots, path)]);
        }
        let mut moving = BTreeMap::new();
        let mut members = Vec::<Vec<InstancePath>>::new();
        for (index, root) in roots.iter().enumerate() {
            let body = body_of_root[index];
            if grounded.contains(&body) {
                continue;
            }
            let next = moving.len();
            let slot = *moving.entry(body).or_insert(next);
            if slot == members.len() {
                members.push(Vec::new());
            }
            members[slot].push(root.clone());
        }
        Self {
            roots,
            body_of_root,
            members,
            moving,
        }
    }

    /// What `path` is fixed to.
    fn anchor(&self, path: &InstancePath) -> Anchor {
        let body = self.body_of_root[root_index(&self.roots, path)];
        self.moving
            .get(&body)
            .map_or(Anchor::Ground, |index| Anchor::Body(*index))
    }

    /// Every moving body, turning about its centre of mass, or about its first member's
    /// origin when none of its parts is weighed; frame members are not weighed with it.
    fn planar(
        &self,
        snapshot: &Snapshot,
        plane: Plane,
        request: &MechanismRequest<'_>,
    ) -> Vec<PlanarBody> {
        let names = instance_names(snapshot);
        self.members
            .iter()
            .enumerate()
            .map(|(index, members)| {
                let mut mass = 0.0;
                let mut moment = [0.0, 0.0];
                for part in &request.weights.parts {
                    if members::member_of(request.members, &part.instance_path).is_none()
                        && self.anchor(&part.instance_path) == Anchor::Body(index)
                    {
                        let at = plane.point(Vec3::from(part.point_mm));
                        mass += part.mass_kg;
                        moment[0] += part.mass_kg * at[0];
                        moment[1] += part.mass_kg * at[1];
                    }
                }
                let first = &members[0];
                let centre_mm = if mass > 0.0 {
                    [moment[0] / mass, moment[1] / mass]
                } else {
                    snapshot
                        .resolve_instance_path(first)
                        .map_or([0.0, 0.0], |resolved| {
                            plane.point(Vec3::from(
                                resolved.world_transform.transform_point([0.0; 3]),
                            ))
                        })
                };
                let name = members
                    .iter()
                    .map(|member| {
                        names
                            .get(member)
                            .cloned()
                            .unwrap_or_else(|| format!("occurrence {}", member.root_occurrence().0))
                    })
                    .collect::<Vec<_>>()
                    .join(" + ");
                PlanarBody { name, centre_mm }
            })
            .collect()
    }
}

/// Every instance an element or a load names.
fn named_instances(snapshot: &Snapshot, request: &MechanismRequest<'_>) -> Vec<InstancePath> {
    let mut named = Vec::new();
    for joint in snapshot.assembly_joints() {
        named.push(joint.parent_instance_path().clone());
        named.push(joint.child_instance_path().clone());
    }
    for spring in snapshot.assembly_springs() {
        named.push(spring.end_a().instance_path().clone());
        named.push(spring.end_b().instance_path().clone());
    }
    for contact in snapshot.assembly_ground_contacts() {
        named.extend(contact.instance_paths().cloned());
    }
    named.extend(
        request
            .weights
            .parts
            .iter()
            .map(|part| part.instance_path.clone()),
    );
    if let Some(case) = request.case {
        named.extend(
            case.loads
                .parts
                .iter()
                .map(|part| part.instance_path.clone()),
        );
    }
    named.extend(snapshot.grounded_instances().iter().cloned());
    for member in request.members {
        named.extend(member.held_by.iter().cloned());
    }
    named
}

fn instance_names(snapshot: &Snapshot) -> BTreeMap<InstancePath, String> {
    snapshot
        .scene_query()
        .into_iter()
        .map(|occurrence| (occurrence.instance_path, occurrence.occurrence_name))
        .collect()
}

/// The root with the longest prefix of `path`; every path has one, since the root
/// occurrence of every named instance is a root.
fn root_index(roots: &[InstancePath], path: &InstancePath) -> usize {
    roots
        .iter()
        .enumerate()
        .filter(|(_, root)| root.is_prefix_of(path))
        .max_by_key(|(_, root)| root.steps().len())
        .map_or(0, |(index, _)| index)
}

fn find(joined: &mut [usize], mut index: usize) -> usize {
    while joined[index] != index {
        joined[index] = joined[joined[index]];
        index = joined[index];
    }
    index
}

struct Builder<'a> {
    snapshot: &'a Snapshot,
    plane: Plane,
    bodies: &'a Bodies,
    rejections: Vec<MechanismRejection>,
    frame: members::FrameLayout,
    model: DocumentMechanism,
}

impl Builder<'_> {
    /// Where the point `local_mm` of `path` is in the world.
    fn world(&mut self, path: &InstancePath, local_mm: [f64; 3], item: &str) -> Option<Vec3> {
        let resolved = self.resolve(path, item)?;
        Some(Vec3::from(
            resolved.world_transform.transform_point(local_mm),
        ))
    }

    /// The part at `path`, or `None` with the rejection recorded for `item`.
    fn resolve(&mut self, path: &InstancePath, item: &str) -> Option<ResolvedInstance> {
        match self.snapshot.resolve_instance_path(path) {
            Ok(resolved) => Some(resolved),
            Err(cause) => {
                self.rejections.push(MechanismRejection::MissingPart {
                    item: item.to_owned(),
                    cause,
                });
                None
            }
        }
    }

    fn point(&self, path: &InstancePath, world: Vec3) -> PlanarPoint {
        PlanarPoint {
            on: self.bodies.anchor(path),
            at_mm: self.plane.point(world),
        }
    }

    fn joints(&mut self) {
        let joints = self.snapshot.assembly_joints().cloned().collect::<Vec<_>>();
        for joint in joints {
            let id = joint.id();
            let axis = match joint.kind() {
                AssemblyJointKind::Fixed => continue,
                AssemblyJointKind::Prismatic { .. } => {
                    self.rejections.push(MechanismRejection::SlidingJoint(id));
                    continue;
                }
                AssemblyJointKind::Helical { .. } => {
                    self.rejections.push(MechanismRejection::ScrewJoint(id));
                    continue;
                }
                AssemblyJointKind::Revolute { axis, .. } => axis,
            };
            let item = format!("joint {}", id.0);
            let parent = joint.parent_instance_path();
            let Some(resolved) = self.resolve(parent, &item) else {
                continue;
            };
            let direction = Vec3::from(
                resolved
                    .world_transform
                    .transform_vector(axis.direction_in_parent()),
            );
            if direction.cross(self.plane.normal).length() > APPROXIMATION * direction.length() {
                self.rejections
                    .push(MechanismRejection::AxisAcrossPlane(id));
                continue;
            }
            let pivot = Vec3::from(
                resolved
                    .world_transform
                    .transform_point(axis.pivot_in_parent_mm()),
            );
            let child = joint.child_instance_path();
            if self.resolve(child, &item).is_none() {
                continue;
            }
            let ends = [self.point(parent, pivot), self.point(child, pivot)];
            match (ends[0].on, ends[1].on) {
                (Anchor::Ground, Anchor::Ground) => continue,
                (first, second) if first == second => {
                    self.rejections
                        .push(MechanismRejection::JointInsideOneBody(id));
                    continue;
                }
                _ => {}
            }
            self.model
                .mechanism
                .pins
                .push(PlanarPin { name: item, ends });
            self.model.pin_joints.push(id);
        }
    }

    fn springs(&mut self) {
        let springs = self
            .snapshot
            .assembly_springs()
            .cloned()
            .collect::<Vec<_>>();
        for spring in springs {
            let id = spring.id();
            let item = format!("spring {}", id.0);
            let ends = [spring.end_a(), spring.end_b()];
            let (Some(a), Some(b)) = (
                self.world(ends[0].instance_path(), ends[0].local_point_mm(), &item),
                self.world(ends[1].instance_path(), ends[1].local_point_mm(), &item),
            ) else {
                continue;
            };
            if !self.plane.holds(b - a) {
                self.rejections
                    .push(MechanismRejection::SpringAcrossPlane(id));
                continue;
            }
            let ends = [
                self.point(ends[0].instance_path(), a),
                self.point(ends[1].instance_path(), b),
            ];
            self.model.mechanism.springs.push(PlanarSpring {
                name: item,
                ends,
                stiffness_n_per_mm: spring.stiffness_n_per_mm(),
                free_length_mm: spring.free_length_mm(),
                carries: Carries::PushAndPull,
            });
            self.model.springs.push(id);
        }
    }

    fn contacts(&mut self) {
        let contacts = self
            .snapshot
            .assembly_ground_contacts()
            .cloned()
            .collect::<Vec<_>>();
        for contact in contacts {
            let id = contact.id();
            let item = format!("contact {}", id.0);
            let at = contact.contact();
            let Some(point) = self.world(at.instance_path(), at.local_point_mm(), &item) else {
                continue;
            };
            let (surface_on, surface_point, normal) = match contact.surface() {
                AssemblyContactSurface::Ground { point_mm, normal } => {
                    (None, Vec3::from(*point_mm), Vec3::from(*normal))
                }
                AssemblyContactSurface::Part {
                    instance_path,
                    local_point_mm,
                    local_normal,
                } => {
                    let Some(resolved) = self.resolve(instance_path, &item) else {
                        continue;
                    };
                    (
                        Some(instance_path.clone()),
                        Vec3::from(resolved.world_transform.transform_point(*local_point_mm)),
                        Vec3::from(resolved.world_transform.transform_vector(*local_normal)),
                    )
                }
            };
            let Some(normal) = normal
                .normalized()
                .filter(|normal| self.plane.holds(*normal))
            else {
                self.rejections
                    .push(MechanismRejection::ContactNormalAcrossPlane(id));
                continue;
            };
            // The wheel's centre stays one radius off the surface it rolls on.
            let surface_point = surface_point + normal * contact.radius_mm();
            let surface = PlanarPoint {
                on: surface_on
                    .as_ref()
                    .map_or(Anchor::Ground, |path| self.bodies.anchor(path)),
                at_mm: self.plane.point(surface_point),
            };
            let normal_2d = self.plane.vector(normal);
            self.model.mechanism.contacts.push(PlanarContact {
                name: item,
                point: self.point(at.instance_path(), point),
                surface,
                normal: normal_2d,
                friction_coefficient: contact.friction_coefficient(),
            });
            self.model.contacts.push(id);
            self.model.assumptions.push(format!(
                "contact {} is taken as rigid: its stiffness of {} N/mm is not used",
                id.0,
                contact.radial_stiffness_n_per_mm()
            ));
        }
    }

    /// The self-weight of every part on a moving body, present in every step; the ground
    /// carries its own parts.
    fn weights(&mut self, weights: &GravityLoads, members: &[FrameMember]) {
        let gravity = Vec3::from(weights.gravity_m_s2);
        if !self.plane.holds(gravity) {
            self.rejections.push(MechanismRejection::GravityAcrossPlane);
            return;
        }
        let gravity_2d = self.plane.vector(gravity);
        for part in &weights.parts {
            let at_mm = self.plane.point(Vec3::from(part.point_mm));
            if let Some(member) = members::member_of(members, &part.instance_path) {
                self.load_on_member(members, member, at_mm, false, |body, end_mm, share| {
                    PlanarLoad::Weight {
                        body,
                        centre_of_mass_mm: end_mm,
                        mass_kg: part.mass_kg * share,
                        gravity_m_per_s2: gravity_2d,
                    }
                });
            } else if let Anchor::Body(body) = self.bodies.anchor(&part.instance_path) {
                self.model
                    .mechanism
                    .permanent_loads
                    .push(PlanarLoad::Weight {
                        body,
                        centre_of_mass_mm: at_mm,
                        mass_kg: part.mass_kg,
                        gravity_m_per_s2: gravity_2d,
                    });
            }
        }
    }

    /// What the load case adds to the self-weight, raised from 0 to 100 %.
    fn case(&mut self, weights: &GravityLoads, case: &LoadCaseLoads, members: &[FrameMember]) {
        let parts = &case.loads.parts;
        let same_weights = parts.len() >= weights.parts.len()
            && weights
                .parts
                .iter()
                .zip(parts)
                .all(|(weight, part)| weight.instance_path == part.instance_path);
        if !same_weights {
            self.rejections
                .push(MechanismRejection::CaseFromOtherWeights {
                    case: case.name.clone(),
                });
            return;
        }
        for (index, part) in parts.iter().enumerate() {
            let mut force = Vec3::from(part.force_n(&case.loads.axes));
            if let Some(weight) = weights.parts.get(index) {
                force -= Vec3::from(weight.force_n);
            }
            if force.length() == 0.0 {
                continue;
            }
            if !self.plane.holds(force) {
                self.rejections.push(MechanismRejection::LoadAcrossPlane {
                    case: case.name.clone(),
                    part: format!("{:?}", part.name),
                });
                continue;
            }
            let at_mm = self.plane.point(Vec3::from(part.point_mm));
            let force_n = self.plane.vector(force);
            if let Some(member) = members::member_of(members, &part.instance_path) {
                self.load_on_member(members, member, at_mm, true, |body, end_mm, share| {
                    PlanarLoad::Force {
                        body,
                        at_mm: end_mm,
                        force_n: force_n.map(|component| component * share),
                    }
                });
            } else if let Anchor::Body(body) = self.bodies.anchor(&part.instance_path) {
                self.model.mechanism.ramped_loads.push(PlanarLoad::Force {
                    body,
                    at_mm,
                    force_n,
                });
            }
        }
        if case
            .loads
            .hitch
            .is_some_and(|hitch| Vec3::from(hitch.force_n).length() > 0.0)
        {
            self.rejections.push(MechanismRejection::HitchNotTied {
                case: case.name.clone(),
            });
        }
    }
}

/// SHA-256 of the document digest, the model built from it and the solve settings.
fn inputs_digest(snapshot: &Snapshot, model: &PlanarMechanism, settings: &SolveSettings) -> String {
    let text = format!("{}\n{model:?}\n{settings:?}", snapshot.canonical_digest());
    sha256_bytes(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
