//! The wire shapes of relations between two parts of an assembly that the
//! "Will it work?" checks use: assembly joints and springs.

use super::*;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantAssemblyJointAxis {
    pub direction_in_parent: [f64; 3],
    pub pivot_in_parent_mm: [f64; 3],
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantAssemblyJointLimits {
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssistantAssemblyJointKind {
    Fixed,
    Revolute {
        axis: AssistantAssemblyJointAxis,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limits: Option<AssistantAssemblyJointLimits>,
        position_degrees: f64,
    },
    Prismatic {
        axis: AssistantAssemblyJointAxis,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limits: Option<AssistantAssemblyJointLimits>,
        position_mm: f64,
    },
    Helical {
        axis: AssistantAssemblyJointAxis,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limits: Option<AssistantAssemblyJointLimits>,
        lead_mm_per_revolution: f64,
        position_degrees: f64,
    },
}

/// One end of a spring: a point in the local coordinates (mm) of the part at
/// `instance_path`, so the end moves with the part.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantAssemblySpringEnd {
    pub instance_path: AssistantInstancePath,
    pub local_point_mm: [f64; 3],
}

/// How the spring sits as modelled: the force it pushes with (positive pushes
/// the ends apart, negative pulls them together), or its length there.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssistantAssemblySpringInstallation {
    Preload { force_n: f64 },
    InstalledLength { length_mm: f64 },
}

impl AssistantAssemblyJointAxis {
    pub(super) fn validate(self) -> Result<(), AssistantRequestInvalid> {
        if !assistant_cad_vector_is_bounded(self.direction_in_parent)
            || !assistant_cad_vector_is_nonzero(self.direction_in_parent)
            || !assistant_cad_vector_is_bounded(self.pivot_in_parent_mm)
        {
            return Err(AssistantRequestInvalid::invalid("assembly joint axis"));
        }
        Ok(())
    }
}

impl AssistantAssemblyJointLimits {
    pub(super) fn validate(self, position: f64) -> Result<(), AssistantRequestInvalid> {
        if !self.min.is_finite()
            || !self.max.is_finite()
            || self.min > self.max
            || self.min.abs() > MAX_COORDINATE_MM
            || self.max.abs() > MAX_COORDINATE_MM
            || position < self.min
            || position > self.max
        {
            return Err(AssistantRequestInvalid::invalid(
                "assembly joint limit range",
            ));
        }
        Ok(())
    }
}

impl AssistantAssemblyJointKind {
    pub(super) fn validate(self) -> Result<(), AssistantRequestInvalid> {
        let validate_motion = |axis: AssistantAssemblyJointAxis,
                               limits: Option<AssistantAssemblyJointLimits>,
                               position: f64| {
            axis.validate()?;
            if !position.is_finite() || position.abs() > MAX_COORDINATE_MM {
                return Err(AssistantRequestInvalid::invalid("assembly joint position"));
            }
            if let Some(limits) = limits {
                limits.validate(position)?;
            }
            Ok(())
        };
        match self {
            Self::Fixed => Ok(()),
            Self::Revolute {
                axis,
                limits,
                position_degrees,
            } => validate_motion(axis, limits, position_degrees),
            Self::Prismatic {
                axis,
                limits,
                position_mm,
            } => validate_motion(axis, limits, position_mm),
            Self::Helical {
                axis,
                limits,
                lead_mm_per_revolution,
                position_degrees,
            } => {
                validate_motion(axis, limits, position_degrees)?;
                if !lead_mm_per_revolution.is_finite()
                    || lead_mm_per_revolution <= 0.0
                    || lead_mm_per_revolution > MAX_COORDINATE_MM
                {
                    return Err(AssistantRequestInvalid::invalid("assembly helical joint"));
                }
                Ok(())
            }
        }
    }
}

impl AssistantCadEditProgram {
    /// The schema checks of `create_assembly_spring`; whether the values make a
    /// spring that fits its travel is the document's check.
    pub(super) fn validate_spring_operation(
        operation: &AssistantCadEditOperation,
    ) -> Result<usize, AssistantRequestInvalid> {
        let AssistantCadEditOperation::CreateAssemblySpring {
            end_a,
            end_b,
            stiffness_n_per_mm,
            free_length_mm,
            allowed_compression_mm,
            allowed_extension_mm,
            installation,
            catalogue_reference,
        } = operation
        else {
            return Ok(0);
        };
        for end in [end_a, end_b] {
            end.instance_path.validate()?;
            if !assistant_cad_vector_is_bounded(end.local_point_mm) {
                return Err(AssistantRequestInvalid::invalid("assembly spring end"));
            }
        }
        if end_a.instance_path == end_b.instance_path {
            return Err(AssistantRequestInvalid::invalid("assembly spring end pair"));
        }
        let installed = match *installation {
            AssistantAssemblySpringInstallation::Preload { force_n } => force_n,
            AssistantAssemblySpringInstallation::InstalledLength { length_mm } => length_mm,
        };
        if ![
            *stiffness_n_per_mm,
            *free_length_mm,
            *allowed_compression_mm,
            *allowed_extension_mm,
            installed,
        ]
        .iter()
        .all(|value| value.is_finite())
        {
            return Err(AssistantRequestInvalid::invalid("assembly spring values"));
        }
        if catalogue_reference.as_deref().is_some_and(|reference| {
            reference.trim().is_empty() || reference.len() > limits::CATALOGUE_REFERENCE_BYTES
        }) {
            return Err(AssistantRequestInvalid::invalid(
                "assembly spring catalogue reference",
            ));
        }
        Ok(0)
    }
}
