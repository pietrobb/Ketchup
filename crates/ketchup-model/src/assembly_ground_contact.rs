//! A one-sided contact with friction: a wheel or a foot on the ground or a slope, or a
//! part pressing on another part (a brush on a gate, a roller on a rail). It only
//! pushes, so it can lift off, and it passes a sideways force only up to μ times the
//! force pressing it, so it can slip. A generic functional element the "Will it work?"
//! checks load, not a drawn part.
use crate::document::{InstancePath, OccurrenceId};
use crate::tolerance::MAX_COORDINATE_MM;
use ketchup_geometry::linalg::{dot, length, normalize, scale, sub};

pub const ASSEMBLY_GROUND_CONTACT_SCHEMA_V1: &str = "ketchup.assembly-ground-contact.v1";

const MAX_STIFFNESS_N_PER_MM: f64 = 1.0e9;
/// Rubber on dry concrete is about 1, steel on clean steel in vacuum about 1.5; a
/// larger value is a typing error.
const MAX_FRICTION_COEFFICIENT: f64 = 2.0;

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct AssemblyGroundContactId(pub u64);

/// The centre of the wheel, or the tip of the foot, in the local coordinates of the
/// part that carries it, so it moves with the part.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblyContactPoint {
    pub(crate) instance_path: InstancePath,
    pub(crate) local_point_mm: [f64; 3],
}

impl AssemblyContactPoint {
    #[must_use]
    pub const fn new(instance_path: InstancePath, local_point_mm: [f64; 3]) -> Self {
        Self {
            instance_path,
            local_point_mm,
        }
    }

    #[must_use]
    pub const fn on_occurrence(occurrence_id: OccurrenceId, local_point_mm: [f64; 3]) -> Self {
        Self::new(InstancePath::root(occurrence_id), local_point_mm)
    }

    #[must_use]
    pub const fn instance_path(&self) -> &InstancePath {
        &self.instance_path
    }

    #[must_use]
    pub const fn local_point_mm(&self) -> [f64; 3] {
        self.local_point_mm
    }
}

/// The plane the contact presses on, with its normal pointing out of the surface
/// towards the wheel.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AssemblyContactSurface {
    /// The ground or a slope, fixed in the world.
    Ground {
        point_mm: [f64; 3],
        normal: [f64; 3],
    },
    /// A face of another part, in that part's local coordinates, so it moves with it.
    Part {
        instance_path: InstancePath,
        local_point_mm: [f64; 3],
        local_normal: [f64; 3],
    },
}

/// A plane in one coordinate system, with a unit normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactPlane {
    pub point_mm: [f64; 3],
    pub normal: [f64; 3],
}

impl AssemblyContactSurface {
    /// The ground plane with a unit normal; `None` for a face of a part, whose place
    /// depends on the pose, or for a normal of no length.
    #[must_use]
    pub fn plane_in_world(&self) -> Option<ContactPlane> {
        match self {
            Self::Ground { point_mm, normal } => plane(*point_mm, *normal),
            Self::Part { .. } => None,
        }
    }

    /// The plane in the local coordinates it is given in.
    fn local_plane(&self) -> Option<ContactPlane> {
        match self {
            Self::Ground { point_mm, normal } => plane(*point_mm, *normal),
            Self::Part {
                local_point_mm,
                local_normal,
                ..
            } => plane(*local_point_mm, *local_normal),
        }
    }
}

fn plane(point_mm: [f64; 3], normal: [f64; 3]) -> Option<ContactPlane> {
    let finite = point_mm
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE_MM);
    let normal = normalize(normal).filter(|_| finite)?;
    Some(ContactPlane { point_mm, normal })
}

/// Whether the contact holds the load it is given.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssemblyContactState {
    /// The load pulls the part away from the surface: nothing passes.
    LiftedOff,
    /// Friction holds the sideways share of the load.
    Sticks,
    /// The sideways share is more than μ times the pressing share: the part slides
    /// and only the friction limit passes.
    Slips,
}

/// The forces a contact passes for a load, in N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AssemblyContactForce {
    pub state: AssemblyContactState,
    /// The force pressing the part onto the surface, never negative.
    pub normal_n: f64,
    /// The sideways share of the load.
    pub tangential_demand_n: f64,
    /// μ times the normal force.
    pub friction_limit_n: f64,
    /// The sideways force the contact passes: the demand, at most the friction limit.
    pub tangential_n: f64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblyGroundContact {
    pub(crate) schema: String,
    pub(crate) id: AssemblyGroundContactId,
    pub(crate) contact: AssemblyContactPoint,
    /// The wheel's radius; 0 for a foot or a brush touching at its point.
    pub(crate) radius_mm: f64,
    /// How much force one millimetre of compression into the surface takes: a tyre, a
    /// rubber foot, a bristle pack.
    pub(crate) radial_stiffness_n_per_mm: f64,
    pub(crate) friction_coefficient: f64,
    pub(crate) surface: AssemblyContactSurface,
}

impl AssemblyGroundContact {
    #[must_use]
    pub fn new(
        id: AssemblyGroundContactId,
        contact: AssemblyContactPoint,
        radius_mm: f64,
        radial_stiffness_n_per_mm: f64,
        friction_coefficient: f64,
        surface: AssemblyContactSurface,
    ) -> Self {
        Self {
            schema: ASSEMBLY_GROUND_CONTACT_SCHEMA_V1.to_owned(),
            id,
            contact,
            radius_mm,
            radial_stiffness_n_per_mm,
            friction_coefficient,
            surface,
        }
    }

    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub const fn id(&self) -> AssemblyGroundContactId {
        self.id
    }

    #[must_use]
    pub const fn contact(&self) -> &AssemblyContactPoint {
        &self.contact
    }

    #[must_use]
    pub const fn radius_mm(&self) -> f64 {
        self.radius_mm
    }

    #[must_use]
    pub const fn radial_stiffness_n_per_mm(&self) -> f64 {
        self.radial_stiffness_n_per_mm
    }

    #[must_use]
    pub const fn friction_coefficient(&self) -> f64 {
        self.friction_coefficient
    }

    #[must_use]
    pub const fn surface(&self) -> &AssemblyContactSurface {
        &self.surface
    }

    /// The parts the contact hangs on: the one carrying the wheel and, for a contact
    /// between parts, the one carrying the surface.
    pub fn instance_paths(&self) -> impl Iterator<Item = &InstancePath> {
        let surface = match &self.surface {
            AssemblyContactSurface::Part { instance_path, .. } => Some(instance_path),
            AssemblyContactSurface::Ground { .. } => None,
        };
        std::iter::once(&self.contact.instance_path).chain(surface)
    }

    /// How far the wheel, centred at `centre_mm`, reaches into `plane`, measured square
    /// to it: positive compresses the tyre, negative is the air gap. Both in the same
    /// coordinates; `None` for a non-finite centre.
    #[must_use]
    pub fn penetration_mm(&self, centre_mm: [f64; 3], plane: ContactPlane) -> Option<f64> {
        let height = dot(sub(centre_mm, plane.point_mm), plane.normal);
        height.is_finite().then_some(self.radius_mm - height)
    }

    /// The force pressing the contact at a compression: the stiffness times the compression,
    /// and nothing in an air gap, since the surface cannot pull.
    #[must_use]
    pub fn normal_force_n(&self, penetration_mm: f64) -> f64 {
        self.radial_stiffness_n_per_mm * penetration_mm.max(0.0)
    }

    /// What the contact passes when the part pushes `load_n` onto a surface with the
    /// given outward normal: the share into the surface is carried, the sideways share
    /// up to μ times it. `None` for a normal of no length or a non-finite load.
    #[must_use]
    pub fn resolve_load(&self, load_n: [f64; 3], normal: [f64; 3]) -> Option<AssemblyContactForce> {
        let normal = normalize(normal)?;
        let into_surface = dot(load_n, normal);
        let sideways = length(sub(load_n, scale(normal, into_surface)));
        if !into_surface.is_finite() || !sideways.is_finite() {
            return None;
        }
        let normal_n = (-into_surface).max(0.0);
        let friction_limit_n = self.friction_coefficient * normal_n;
        let state = if normal_n == 0.0 {
            AssemblyContactState::LiftedOff
        } else if sideways <= friction_limit_n {
            AssemblyContactState::Sticks
        } else {
            AssemblyContactState::Slips
        };
        Some(AssemblyContactForce {
            state,
            normal_n,
            tangential_demand_n: sideways,
            friction_limit_n,
            tangential_n: sideways.min(friction_limit_n),
        })
    }

    #[must_use]
    pub fn has_valid_shape(&self) -> bool {
        let point_is_valid = self
            .contact
            .local_point_mm
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE_MM);
        let surface_is_valid = match &self.surface {
            AssemblyContactSurface::Ground { .. } => true,
            AssemblyContactSurface::Part { instance_path, .. } => {
                instance_path.root_occurrence().0 != 0
                    && *instance_path != self.contact.instance_path
            }
        };
        self.schema == ASSEMBLY_GROUND_CONTACT_SCHEMA_V1
            && self.id.0 != 0
            && self.contact.instance_path.root_occurrence().0 != 0
            && point_is_valid
            && surface_is_valid
            && self.surface.local_plane().is_some()
            && self.radius_mm.is_finite()
            && (0.0..=MAX_COORDINATE_MM).contains(&self.radius_mm)
            && self.radial_stiffness_n_per_mm.is_finite()
            && self.radial_stiffness_n_per_mm > 0.0
            && self.radial_stiffness_n_per_mm <= MAX_STIFFNESS_N_PER_MM
            && self.friction_coefficient.is_finite()
            && (0.0..=MAX_FRICTION_COEFFICIENT).contains(&self.friction_coefficient)
    }
}
