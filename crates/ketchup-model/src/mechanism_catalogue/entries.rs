//! The physical range each kind of catalogue entry must lie in.

use super::{
    BearingSeries, BearingUnit, BulkMaterial, CompressionSpring, Entry, RollerChain, SourceRef,
    ToothedBelt, VBelt, Wheel, not_positive, unless,
};

/// How far a spring's maximum force may differ from rate × deflection; the catalogue
/// rounds each of the three.
const SPRING_FORCE_TOLERANCE: f64 = 0.01;

/// The highest C0/C a radial ball or roller bearing has.
const MAX_STATIC_TO_DYNAMIC_RATING: f64 = 1.5;

impl Entry for RollerChain {
    const CATEGORY: &'static str = "roller chain";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the pitch", self.pitch_mm),
            ("the roller diameter", self.roller_diameter_mm),
            ("the inner width", self.inner_width_mm),
            ("the tensile strength", self.tensile_strength_n),
            ("the mass per metre", self.mass_kg_per_m),
        ])
        .or_else(|| {
            unless((1..=3).contains(&self.strands), || {
                format!("it has {} strands, not 1 to 3", self.strands)
            })
        })
        .or_else(|| {
            unless(self.roller_diameter_mm < self.pitch_mm, || {
                format!(
                    "its rollers of {} mm do not fit its pitch of {} mm",
                    self.roller_diameter_mm, self.pitch_mm
                )
            })
        })
    }
}

impl Entry for VBelt {
    const CATEGORY: &'static str = "V-belt";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the top width", self.top_width_mm),
            ("the height", self.height_mm),
            (
                "the smallest pulley diameter",
                self.smallest_pulley_diameter_mm,
            ),
            ("the mass per metre", self.mass_kg_per_m),
        ])
        .or_else(|| {
            unless(self.height_mm < self.top_width_mm, || {
                format!(
                    "its height of {} mm is not below its top width of {} mm",
                    self.height_mm, self.top_width_mm
                )
            })
        })
    }
}

impl Entry for ToothedBelt {
    const CATEGORY: &'static str = "toothed belt";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the pitch", self.pitch_mm),
            ("the tooth height", self.tooth_height_mm),
            ("the belt height", self.belt_height_mm),
        ])
        .or_else(|| {
            unless(self.tooth_height_mm < self.belt_height_mm, || {
                format!(
                    "its teeth of {} mm are not lower than the belt of {} mm",
                    self.tooth_height_mm, self.belt_height_mm
                )
            })
        })
    }
}

impl Entry for Wheel {
    const CATEGORY: &'static str = "wheel";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the diameter", self.diameter_mm),
            ("the width", self.width_mm),
            ("the load capacity", self.load_capacity_kg),
            ("the speed of the load capacity", self.at_speed_kmh),
            ("the tyre pressure", self.tyre_pressure_bar.unwrap_or(1.0)),
        ])
        .or_else(|| {
            unless(self.width_mm < self.diameter_mm, || {
                format!(
                    "it is {} mm wide but only {} mm across",
                    self.width_mm, self.diameter_mm
                )
            })
        })
    }
}

impl Entry for BearingSeries {
    const CATEGORY: &'static str = "bearing series";
    fn designation(&self) -> &str {
        &self.name
    }
    fn source(&self) -> &SourceRef {
        &self.tilt_source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the permissible tilt", self.permissible_tilt_deg),
            ("the axial factor Y", self.axial_factor),
            ("the static axial factor Y0", self.static_axial_factor),
        ])
        .or_else(|| {
            unless(self.permissible_tilt_deg <= 90.0, || {
                format!(
                    "its permissible tilt of {}° is over 90°",
                    self.permissible_tilt_deg
                )
            })
        })
    }
}

impl Entry for BearingUnit {
    const CATEGORY: &'static str = "bearing unit";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        not_positive(&[
            ("the bore", self.bore_mm),
            ("the dynamic load rating C", self.dynamic_load_rating_n),
            ("the static load rating C0", self.static_load_rating_n),
        ])
        .or_else(|| {
            unless(
                self.static_load_rating_n
                    <= MAX_STATIC_TO_DYNAMIC_RATING * self.dynamic_load_rating_n,
                || {
                    format!(
                        "C0 of {} N is over {MAX_STATIC_TO_DYNAMIC_RATING} × C of {} N",
                        self.static_load_rating_n, self.dynamic_load_rating_n
                    )
                },
            )
        })
    }
}

impl Entry for CompressionSpring {
    const CATEGORY: &'static str = "compression spring";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        let deflection = self.free_length_mm - self.min_length_mm;
        let force = self.rate_n_per_mm * deflection;
        not_positive(&[
            ("the wire diameter", self.wire_diameter_mm),
            ("the outer diameter", self.outer_diameter_mm),
            ("the free length", self.free_length_mm),
            ("the rate", self.rate_n_per_mm),
            ("the number of active coils", self.active_coils),
            ("the shortest length", self.min_length_mm),
            ("the maximum force", self.max_force_n),
        ])
        .or_else(|| unless(2.0 * self.wire_diameter_mm < self.outer_diameter_mm, || {
            format!(
                "its wire of {} mm does not fit an outer diameter of {} mm",
                self.wire_diameter_mm, self.outer_diameter_mm
            )
        }))
        .or_else(|| unless(deflection > 0.0, || {
            format!(
                "its shortest length of {} mm is not below its free length of {} mm",
                self.min_length_mm, self.free_length_mm
            )
        }))
        .or_else(|| {
            unless(
                (force - self.max_force_n).abs() <= SPRING_FORCE_TOLERANCE * self.max_force_n,
                || {
                    format!(
                        "its maximum force of {} N is not rate {} N/mm × {deflection:.2} mm = {force:.1} N",
                        self.max_force_n, self.rate_n_per_mm
                    )
                },
            )
        })
    }
}

impl Entry for BulkMaterial {
    const CATEGORY: &'static str = "bulk material";
    fn designation(&self) -> &str {
        &self.designation
    }
    fn source(&self) -> &SourceRef {
        &self.source
    }
    fn implausible(&self) -> Option<String> {
        let weight = self.unit_weight_kn_per_m3;
        let friction = self.wall_friction;
        not_positive(&[
            ("the lower unit weight", weight.lower),
            ("the upper unit weight", weight.upper),
            ("the angle of repose", self.angle_of_repose_deg),
            ("the wall friction on D1", friction.d1),
            ("the wall friction on D2", friction.d2),
            ("the wall friction on D3", friction.d3),
        ])
        .or_else(|| {
            unless(weight.lower <= weight.upper, || {
                format!(
                    "its lower unit weight of {} kN/m³ is over its upper of {} kN/m³",
                    weight.lower, weight.upper
                )
            })
        })
        .or_else(|| {
            unless(self.angle_of_repose_deg < 90.0, || {
                format!(
                    "its angle of repose of {}° is not below 90°",
                    self.angle_of_repose_deg
                )
            })
        })
        .or_else(|| {
            unless(
                [friction.d1, friction.d2, friction.d3]
                    .iter()
                    .all(|mu| *mu < 1.5),
                || format!("a wall friction coefficient of {friction:?} is 1.5 or more"),
            )
        })
        .or_else(|| {
            let ratio = self.lateral_pressure_ratio;
            unless(ratio.mean > 0.0 && ratio.upper() < 1.0, || {
                format!("its lateral pressure ratio {ratio:?} is not between 0 and 1")
            })
        })
        .or_else(|| {
            unless(
                self.wall_friction_factor >= 1.0 && self.lateral_pressure_ratio.factor >= 1.0,
                || "a conversion factor is below 1".to_owned(),
            )
        })
    }
}
