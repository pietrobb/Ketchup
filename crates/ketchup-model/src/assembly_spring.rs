//! A spring between two parts of an assembly: a generic functional element the
//! "Will it work?" checks load, not a drawn part.
use crate::document::{InstancePath, OccurrenceId};
use crate::tolerance::MAX_COORDINATE_MM;

pub const ASSEMBLY_SPRING_SCHEMA_V1: &str = "ketchup.assembly-spring.v1";

const MAX_STIFFNESS_N_PER_MM: f64 = 1.0e9;
const MAX_PRELOAD_N: f64 = 1.0e12;
const MAX_CATALOGUE_REFERENCE_BYTES: usize = 256;

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct AssemblySpringId(pub u64);

/// One end of a spring: a point in the local coordinates of a part, so the end
/// moves with the part.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblySpringEnd {
    pub(crate) instance_path: InstancePath,
    pub(crate) local_point_mm: [f64; 3],
}

impl AssemblySpringEnd {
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

    fn is_valid(&self) -> bool {
        self.instance_path.root_occurrence().0 != 0
            && self
                .local_point_mm
                .iter()
                .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE_MM)
    }
}

/// How the spring sits in the assembly as modelled: the force it pushes with,
/// or its length there. Either one gives the other through the stiffness.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AssemblySpringInstallation {
    /// Force at installation in N: positive pushes the ends apart (compressed),
    /// negative pulls them together (extended).
    PreloadN(f64),
    InstalledLengthMm(f64),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblySpring {
    pub(crate) schema: String,
    pub(crate) id: AssemblySpringId,
    pub(crate) end_a: AssemblySpringEnd,
    pub(crate) end_b: AssemblySpringEnd,
    pub(crate) stiffness_n_per_mm: f64,
    pub(crate) free_length_mm: f64,
    pub(crate) installation: AssemblySpringInstallation,
    pub(crate) allowed_compression_mm: f64,
    pub(crate) allowed_extension_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) catalogue_reference: Option<String>,
}

/// What a linear spring is, as a catalogue lists it: stiffness, free length and
/// the travel from the free length it may take without damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AssemblySpringCharacteristic {
    pub stiffness_n_per_mm: f64,
    pub free_length_mm: f64,
    pub allowed_compression_mm: f64,
    pub allowed_extension_mm: f64,
}

impl AssemblySpring {
    #[must_use]
    pub fn new(
        id: AssemblySpringId,
        end_a: AssemblySpringEnd,
        end_b: AssemblySpringEnd,
        characteristic: AssemblySpringCharacteristic,
        installation: AssemblySpringInstallation,
    ) -> Self {
        Self {
            schema: ASSEMBLY_SPRING_SCHEMA_V1.to_owned(),
            id,
            end_a,
            end_b,
            stiffness_n_per_mm: characteristic.stiffness_n_per_mm,
            free_length_mm: characteristic.free_length_mm,
            installation,
            allowed_compression_mm: characteristic.allowed_compression_mm,
            allowed_extension_mm: characteristic.allowed_extension_mm,
            catalogue_reference: None,
        }
    }

    /// The catalogue item the values come from, e.g. a maker's part number.
    #[must_use]
    pub fn with_catalogue_reference(mut self, reference: impl Into<String>) -> Self {
        self.catalogue_reference = Some(reference.into());
        self
    }

    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub const fn id(&self) -> AssemblySpringId {
        self.id
    }

    #[must_use]
    pub const fn end_a(&self) -> &AssemblySpringEnd {
        &self.end_a
    }

    #[must_use]
    pub const fn end_b(&self) -> &AssemblySpringEnd {
        &self.end_b
    }

    #[must_use]
    pub const fn stiffness_n_per_mm(&self) -> f64 {
        self.stiffness_n_per_mm
    }

    #[must_use]
    pub const fn free_length_mm(&self) -> f64 {
        self.free_length_mm
    }

    #[must_use]
    pub const fn installation(&self) -> AssemblySpringInstallation {
        self.installation
    }

    #[must_use]
    pub const fn allowed_compression_mm(&self) -> f64 {
        self.allowed_compression_mm
    }

    #[must_use]
    pub const fn allowed_extension_mm(&self) -> f64 {
        self.allowed_extension_mm
    }

    #[must_use]
    pub fn catalogue_reference(&self) -> Option<&str> {
        self.catalogue_reference.as_deref()
    }

    /// The force at `length_mm` in N; positive pushes the ends apart.
    #[must_use]
    pub fn force_n_at_length(&self, length_mm: f64) -> f64 {
        self.stiffness_n_per_mm * (self.free_length_mm - length_mm)
    }

    #[must_use]
    pub fn installed_length_mm(&self) -> f64 {
        match self.installation {
            AssemblySpringInstallation::InstalledLengthMm(length) => length,
            AssemblySpringInstallation::PreloadN(preload) => {
                self.free_length_mm - preload / self.stiffness_n_per_mm
            }
        }
    }

    #[must_use]
    pub fn preload_n(&self) -> f64 {
        match self.installation {
            AssemblySpringInstallation::PreloadN(preload) => preload,
            AssemblySpringInstallation::InstalledLengthMm(length) => self.force_n_at_length(length),
        }
    }

    /// The shortest length the spring may take, its free length less the allowed compression.
    #[must_use]
    pub fn min_length_mm(&self) -> f64 {
        self.free_length_mm - self.allowed_compression_mm
    }

    #[must_use]
    pub fn max_length_mm(&self) -> f64 {
        self.free_length_mm + self.allowed_extension_mm
    }

    #[must_use]
    pub fn has_valid_shape(&self) -> bool {
        let installation_is_finite = match self.installation {
            AssemblySpringInstallation::PreloadN(preload) => {
                preload.is_finite() && preload.abs() <= MAX_PRELOAD_N
            }
            AssemblySpringInstallation::InstalledLengthMm(length) => length.is_finite(),
        };
        let installed = self.installed_length_mm();
        self.schema == ASSEMBLY_SPRING_SCHEMA_V1
            && self.id.0 != 0
            && self.end_a.is_valid()
            && self.end_b.is_valid()
            && self.end_a.instance_path != self.end_b.instance_path
            && self.stiffness_n_per_mm.is_finite()
            && self.stiffness_n_per_mm > 0.0
            && self.stiffness_n_per_mm <= MAX_STIFFNESS_N_PER_MM
            && self.free_length_mm.is_finite()
            && self.free_length_mm > 0.0
            && self.free_length_mm <= MAX_COORDINATE_MM
            && self.allowed_compression_mm.is_finite()
            && self.allowed_compression_mm >= 0.0
            && self.allowed_compression_mm < self.free_length_mm
            && self.allowed_extension_mm.is_finite()
            && self.allowed_extension_mm >= 0.0
            && self.allowed_extension_mm <= MAX_COORDINATE_MM
            && installation_is_finite
            && installed.is_finite()
            && installed >= self.min_length_mm()
            && installed <= self.max_length_mm()
            && self
                .catalogue_reference
                .as_deref()
                .is_none_or(valid_catalogue_reference)
    }
}

fn valid_catalogue_reference(reference: &str) -> bool {
    !reference.trim().is_empty()
        && reference.trim() == reference
        && reference.len() <= MAX_CATALOGUE_REFERENCE_BYTES
        && !reference.chars().any(char::is_control)
}
