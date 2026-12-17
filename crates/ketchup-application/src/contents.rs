//! Contents of a container (mechanism checks B2): a part filled with a bulk solid
//! from the mechanism catalogue, to the brim or to a height above its floor. From
//! the part's own surface it gives the volume of the fill and its centre, the mass
//! from the catalogue's unit weight with its source, and a simplified pressure on
//! the walls. Nothing is stored; the contents are computed from the model each time.
//!
//! The inside is read from level sections of the part's triangulated exact solid
//! taken across gravity: the hollow is what its walls enclose that is not material,
//! from the brim (or a lid) down to the first section with no hollow, its floor. A
//! hollow that reaches the bottom of the part is not closed from below: the check
//! stops rather than fill a container that would run out.

use crate::gravity_loads::{PartWeight, STANDARD_GRAVITY_DOWN, STANDARD_GRAVITY_M_S2};
use crate::validation::assistant_gravity_input;
use ketchup_geometry::linalg::{Affine3, Mat3, Vec3, cross, dot, normalize, scale, sub};
use ketchup_model::document::{InstancePath, ScaledPlacement, Snapshot};
use ketchup_model::exact_product::{ExactBodyPackage, ExactResultRegistry};
use ketchup_model::mechanism_catalogue::{BulkMaterial, MechanismCatalogue};
use std::fmt;

pub(crate) mod section;

use ketchup_model::tolerance::{
    APPROXIMATION, BOUNDARY_PROBE_FRACTION, ROUNDING, TESSELLATED_VOLUME_SHARE,
};
use section::{Hollow, Surface};
pub use section::{SectionError, SectionFault};

/// EN 1991-4 (6.17): the empirical coefficient b of the hopper pressure ratio F_f.
const HOPPER_COEFFICIENT_B: f64 = 0.2;
/// Walls flaring by less than this (tan β) count as vertical: a silo.
const VERTICAL_WALL_TAN: f64 = 0.01;
// not a tolerance: unit conversion, mm³ to m³.
const M3_PER_MM3: f64 = 1.0e-9;
// not a tolerance: unit conversion, mm to m.
const M_PER_MM: f64 = 1.0e-3;

/// How full the container is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillLevel {
    /// Up to the rim of an open container, or the underside of a closed one's lid.
    Brim,
    /// The height of the fill's surface above the container's floor, mm.
    Height { mm: f64 },
}

/// The wall categories of EN 1991-4 Table 4.1 the wall friction depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallSurface {
    /// D1, slippery: polished or cold-rolled stainless steel, UHMW polyethylene.
    Slippery,
    /// D2, smooth: smooth mild or galvanized steel, mill-finish stainless steel.
    Smooth,
    /// D3, rough: concrete, corroded carbon steel, abrasion-resistant steel.
    Rough,
}

impl WallSurface {
    fn category(self) -> &'static str {
        match self {
            Self::Slippery => "D1",
            Self::Smooth => "D2",
            Self::Rough => "D3",
        }
    }

    fn mean_friction(self, material: &BulkMaterial) -> f64 {
        match self {
            Self::Slippery => material.wall_friction.d1,
            Self::Smooth => material.wall_friction.d2,
            Self::Rough => material.wall_friction.d3,
        }
    }
}

/// What to fill, with what, how full.
#[derive(Clone, Copy, Debug)]
pub struct ContentsRequest<'a> {
    pub container: &'a InstancePath,
    /// A bulk material designation of the mechanism catalogue, such as "Sand".
    pub material: &'a str,
    pub fill: FillLevel,
    pub wall: WallSurface,
}

/// How the wall pressure was estimated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PressureMethod {
    /// Vertical walls: EN 1991-4 (5.1)–(5.6), p = γ·K·z0·(1 − e^(−z/z0)),
    /// z0 = (A/U)/(K·μ).
    Janssen {
        lateral_pressure_ratio: f64,
        wall_friction: f64,
        hydraulic_radius_mm: f64,
        characteristic_depth_mm: f64,
    },
    /// Flaring walls: the normal pressure F_f·p_v of EN 1991-4 (6.17)/(6.19) with
    /// the vertical stress p_v taken hydrostatic, γ·z, instead of (6.7)/(6.8).
    Hopper {
        slope_from_vertical_deg: f64,
        wall_friction: f64,
        pressure_ratio: f64,
    },
}

/// A simplified wall pressure: the largest, at the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallPressure {
    pub method: PressureMethod,
    pub max_kpa: f64,
    pub at_depth_mm: f64,
}

/// The filled contents of one container.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub instance_path: InstancePath,
    pub container: String,
    /// Whether a lid closes the container above its hollow.
    pub closed: bool,
    pub material: String,
    /// The catalogue document and page the material's values come from.
    pub source: String,
    /// The upper characteristic unit weight, which EN 1991-4 uses for all actions.
    pub unit_weight_kn_per_m3: f64,
    pub density_kg_m3: f64,
    pub fill_height_mm: f64,
    pub volume_m3: f64,
    pub mass_kg: f64,
    pub centre_mm: [f64; 3],
    pub gravity_m_s2: [f64; 3],
    pub wall: WallSurface,
    pub wall_pressure: WallPressure,
}

impl Contents {
    /// The contents' weight at their centre, as a load next to the parts' self-weight.
    #[must_use]
    pub fn weight(&self) -> PartWeight {
        PartWeight {
            instance_path: self.instance_path.clone(),
            name: format!("contents of {}", self.container),
            mass_kg: self.mass_kg,
            point_mm: self.centre_mm,
            force_n: self.gravity_m_s2.map(|component| self.mass_kg * component),
        }
    }

    /// The contents in sentences: what was assumed, the numbers and their sources.
    #[must_use]
    pub fn report(&self) -> String {
        let [x, y, z] = self.centre_mm;
        let pressure = self.wall_pressure;
        let method = match pressure.method {
            PressureMethod::Janssen {
                lateral_pressure_ratio,
                wall_friction,
                hydraulic_radius_mm,
                characteristic_depth_mm,
            } => format!(
                "Janssen for vertical walls after EN 1991-4 (5.1)-(5.6), K = {lateral_pressure_ratio:.3}, \
                 μ = {wall_friction:.3} on wall {}, A/U = {hydraulic_radius_mm:.1} mm, z0 = {characteristic_depth_mm:.0} mm",
                self.wall.category()
            ),
            PressureMethod::Hopper {
                slope_from_vertical_deg,
                wall_friction,
                pressure_ratio,
            } => format!(
                "hopper walls {slope_from_vertical_deg:.1}° from vertical, hydrostatic γ·z × F_f = {pressure_ratio:.3} \
                 after EN 1991-4 (6.17)/(6.19), μ = {wall_friction:.3} on wall {}",
                self.wall.category()
            ),
        };
        format!(
            "Contents of {container:?} ({kind}): {material}, {fill:.0} mm deep, {volume:.3} m³ × {density:.1} kg/m³ \
             = {mass:.1} kg at ({x:.1}, {y:.1}, {z:.1}) mm.\n\
             Density: the upper unit weight {weight} kN/m³ ÷ {STANDARD_GRAVITY_M_S2} m/s², from {source}.\n\
             Wall pressure, simplified: up to {max:.2} kPa at {depth:.0} mm depth; {method}. \
             Simplified means no patch load, no discharge load and one wall slope for the whole hollow.",
            container = self.container,
            kind = if self.closed { "closed" } else { "open" },
            material = self.material,
            fill = self.fill_height_mm,
            volume = self.volume_m3,
            density = self.density_kg_m3,
            mass = self.mass_kg,
            weight = self.unit_weight_kn_per_m3,
            source = self.source,
            max = pressure.max_kpa,
            depth = pressure.at_depth_mm,
        )
    }
}

/// Why the contents were not computed: every reason found, the material, the fill
/// and the container checked independently. No partial result is ever returned.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentsError {
    pub reasons: Vec<ContentsReason>,
}

impl fmt::Display for ContentsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "contents not computed: ")?;
        for (index, reason) in self.reasons.iter().enumerate() {
            if index > 0 {
                write!(f, "; ")?;
            }
            write!(f, "{reason}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ContentsError {}

/// One reason the contents were not computed.
#[derive(Clone, Debug, PartialEq)]
pub enum ContentsReason {
    NoMaterial {
        known: Vec<String>,
    },
    UnknownMaterial {
        material: String,
        known: Vec<String>,
    },
    Container {
        reason: String,
    },
    /// The container is placed scaled, so its hollow is not the definition's.
    Placement {
        container: String,
        cause: ScaledPlacement,
    },
    /// A level section of the container has no closed outlines.
    Section {
        container: String,
        cause: SectionError,
    },
    NoHollow {
        container: String,
    },
    OpenBelow {
        container: String,
        bottom_mm: f64,
    },
    AboveBrim {
        container: String,
        height_mm: f64,
        depth_mm: f64,
    },
    FillHeight {
        height_mm: f64,
    },
}

impl fmt::Display for ContentsReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMaterial { known } => write!(
                f,
                "no bulk material is chosen to fill it with; the mechanism catalogue lists {}",
                known.join(", ")
            ),
            Self::UnknownMaterial { material, known } => write!(
                f,
                "the mechanism catalogue has no bulk material {material:?}; it lists {}",
                known.join(", ")
            ),
            Self::Container { reason } => write!(f, "{reason}"),
            Self::Placement { container, cause } => write!(f, "{container:?}: {cause}"),
            Self::Section { container, cause } => write!(f, "{container:?}: {cause}"),
            Self::NoHollow { container } => {
                write!(f, "{container:?} has no hollow to fill")
            }
            Self::OpenBelow {
                container,
                bottom_mm,
            } => write!(
                f,
                "{container:?} is not closed from below: its hollow runs through its bottom at \
                 {bottom_mm:.1} mm, so the contents would run out; close it with a floor or a gate first"
            ),
            Self::AboveBrim {
                container,
                height_mm,
                depth_mm,
            } => write!(
                f,
                "a fill {height_mm} mm high does not fit {container:?}, whose hollow is {depth_mm:.1} mm deep"
            ),
            Self::FillHeight { height_mm } => {
                write!(f, "a fill height must be above 0 mm, got {height_mm}")
            }
        }
    }
}

/// The contents of `request.container` filled as requested, or why not.
///
/// # Errors
/// A [`ContentsError`] listing every reason found: no material or one not in the
/// catalogue, a fill height that is not positive, a container with no exact solid
/// or hollow, a hollow open below, or a fill that does not fit.
pub fn contents(
    snapshot: &Snapshot,
    exact: Option<&ExactResultRegistry>,
    catalogue: &MechanismCatalogue,
    request: &ContentsRequest<'_>,
) -> Result<Contents, ContentsError> {
    let mut reasons = Vec::new();
    let known = || {
        catalogue
            .bulk_materials
            .iter()
            .map(|material| material.designation.clone())
            .collect()
    };
    let material = match request.material.trim() {
        "" => {
            reasons.push(ContentsReason::NoMaterial { known: known() });
            None
        }
        designation => {
            let material = catalogue.bulk_material(designation);
            if material.is_none() {
                reasons.push(ContentsReason::UnknownMaterial {
                    material: designation.to_owned(),
                    known: known(),
                });
            }
            material
        }
    };
    let mut fill = request.fill;
    if let FillLevel::Height { mm } = fill
        && !(mm.is_finite() && mm > 0.0)
    {
        reasons.push(ContentsReason::FillHeight { height_mm: mm });
        // Still read the hollow, to name what else is wrong with the container.
        fill = FillLevel::Brim;
    }
    let gravity_m_s2 = assistant_gravity_input(snapshot)
        .map_or(STANDARD_GRAVITY_DOWN, |gravity| gravity.vector_m_s2);
    let filled = UpFrame::against(gravity_m_s2)
        .ok_or_else(|| ContentsReason::Container {
            reason: "the declared gravity has no direction".to_owned(),
        })
        .and_then(|frame| {
            let (name, surface) = container_surface(snapshot, exact, request.container, &frame)?;
            let hollow = fill_hollow(&surface, &name, fill)?;
            Ok((frame, name, hollow))
        });
    let (material, (frame, name, hollow)) = match (material, filled) {
        (Some(material), Ok(filled)) if reasons.is_empty() => (material, filled),
        (_, filled) => {
            reasons.extend(filled.err());
            return Err(ContentsError { reasons });
        }
    };
    let unit_weight_kn_per_m3 = material.unit_weight_kn_per_m3.upper;
    let density_kg_m3 = unit_weight_kn_per_m3 * 1000.0 / STANDARD_GRAVITY_M_S2;
    let volume_m3 = hollow.volume_mm3 * M3_PER_MM3;
    let publication = catalogue.document(&material.source.document).map_or_else(
        || material.source.document.clone(),
        |document| format!("{}, {}", document.publisher, document.title),
    );
    Ok(Contents {
        instance_path: request.container.clone(),
        container: name,
        closed: hollow.closed,
        material: material.designation.clone(),
        source: format!("{publication}, page {}", material.source.page),
        unit_weight_kn_per_m3,
        density_kg_m3,
        fill_height_mm: hollow.depth_mm,
        volume_m3,
        mass_kg: density_kg_m3 * volume_m3,
        centre_mm: frame.to_world(hollow.centre),
        gravity_m_s2,
        wall: request.wall,
        wall_pressure: wall_pressure(material, request.wall, &hollow),
    })
}

/// An orthonormal frame whose third axis points against gravity; world X and Y
/// stay the first two axes under gravity along −Z.
struct UpFrame {
    /// Rows: the frame's axes in world coordinates.
    axes: Mat3,
}

impl UpFrame {
    fn against(gravity: [f64; 3]) -> Option<Self> {
        let up = normalize(scale(gravity, -1.0))?;
        let seed = if up[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let first = normalize(sub(seed, scale(up, dot(seed, up))))?;
        Some(Self {
            axes: Mat3::from_rows([first, cross(up, first), up]),
        })
    }

    fn to_frame(&self, point: [f64; 3]) -> [f64; 3] {
        self.axes.mul_vec(point.into()).into()
    }

    fn to_world(&self, point: [f64; 3]) -> [f64; 3] {
        self.axes.transpose().mul_vec(point.into()).into()
    }
}

/// The container's name and its placed surface in the up frame.
fn container_surface(
    snapshot: &Snapshot,
    exact: Option<&ExactResultRegistry>,
    path: &InstancePath,
    frame: &UpFrame,
) -> Result<(String, Surface), ContentsReason> {
    let refuse = |reason: String| Err(ContentsReason::Container { reason });
    let Some(occurrence) = snapshot
        .scene_query()
        .into_iter()
        .find(|occurrence| occurrence.instance_path == *path)
    else {
        return refuse("the container is not a part of the model".to_owned());
    };
    let name = occurrence.occurrence_name;
    if !occurrence.visible {
        return refuse(format!("{name:?} is hidden: show it to fill it"));
    }
    if let Err(cause) = ScaledPlacement::check(occurrence.occurrence_id, occurrence.transform) {
        return Err(ContentsReason::Placement {
            container: name,
            cause,
        });
    }
    let package = exact.and_then(|exact| exact.get_render(snapshot, occurrence.definition_id));
    let Some(ExactBodyPackage::Graph(graph)) = package.map(AsRef::as_ref) else {
        return refuse(format!(
            "{name:?} has no exact solid to read its hollow from: re-evaluate the model"
        ));
    };
    let placement = Affine3::from_row_major(*occurrence.transform.matrix());
    let points = graph
        .vertices
        .iter()
        .map(|vertex| {
            let [x, y, z] = vertex.position_mm;
            let placed = placement.transform_point(Vec3::new(x, y, z));
            frame.to_frame([placed.x, placed.y, placed.z])
        })
        .collect();
    let triangles = graph
        .triangles
        .iter()
        .map(|triangle| {
            // An index past the vertices is dropped with its triangle by `Surface::new`.
            triangle
                .vertex_indices
                .map(|index| usize::try_from(index).unwrap_or(usize::MAX))
        })
        .collect();
    let surface = Surface::new(points, triangles)
        .filter(|surface| {
            (surface.volume() - graph.volume_mm3).abs()
                <= TESSELLATED_VOLUME_SHARE * graph.volume_mm3
        })
        .ok_or_else(|| ContentsReason::Container {
            reason: format!("{name:?}: its surface mesh does not enclose its solid's volume"),
        })?;
    Ok((name, surface))
}

/// The filled part of the hollow, in the up frame.
struct FilledHollow {
    closed: bool,
    depth_mm: f64,
    volume_mm3: f64,
    centre: [f64; 3],
    /// ∫ U dz, mm²: the wetted wall area projected on the vertical.
    wall_mm2: f64,
    /// tan β: how much the hollow widens per height, from its area at the floor
    /// and at the surface over the wall between them.
    flare: f64,
}

fn fill_hollow(
    surface: &Surface,
    name: &str,
    fill: FillLevel,
) -> Result<FilledHollow, ContentsReason> {
    let section = |level: f64| {
        surface
            .hollow(level)
            .map_err(|cause| ContentsReason::Section {
                container: name.to_owned(),
                cause,
            })
    };
    let levels = surface.levels(APPROXIMATION);
    let empty = ROUNDING * surface.plan_area();
    let mut hollow_in = Vec::with_capacity(levels.len());
    for pair in levels.windows(2) {
        hollow_in.push(section(0.5 * (pair[0] + pair[1]))?.area > empty);
    }
    // From the top: a lid, then the hollow down to its floor.
    let (Some(&bottom_mm), Some(top)) =
        (levels.first(), hollow_in.iter().rposition(|&hollow| hollow))
    else {
        return Err(ContentsReason::NoHollow {
            container: name.to_owned(),
        });
    };
    let closed = top + 1 < hollow_in.len();
    let Some(floor) = hollow_in[..top].iter().rposition(|&hollow| !hollow) else {
        return Err(ContentsReason::OpenBelow {
            container: name.to_owned(),
            bottom_mm,
        });
    };
    let floor_mm = levels[floor + 1];
    let brim_mm = levels[top + 1];
    let surface_mm = match fill {
        FillLevel::Brim => brim_mm,
        FillLevel::Height { mm } if floor_mm + mm <= brim_mm + APPROXIMATION => floor_mm + mm,
        FillLevel::Height { mm } => {
            return Err(ContentsReason::AboveBrim {
                container: name.to_owned(),
                height_mm: mm,
                depth_mm: brim_mm - floor_mm,
            });
        }
    };
    // Within an interval the outlines move linearly, so area is quadratic and the
    // moments cubic in height: two Gauss points integrate them exactly.
    let gauss = 0.5 / 3.0_f64.sqrt();
    let mut filled = FilledHollow {
        closed,
        depth_mm: surface_mm - floor_mm,
        volume_mm3: 0.0,
        centre: [0.0; 3],
        wall_mm2: 0.0,
        flare: 0.0,
    };
    let mut moment = [0.0; 3];
    for pair in levels.windows(2) {
        let (low, high) = (pair[0].max(floor_mm), pair[1].min(surface_mm));
        if high <= low {
            continue;
        }
        let half = 0.5 * (high - low);
        for offset in [-gauss, gauss] {
            let level = 0.5 * (low + high) + offset * (high - low);
            let Hollow {
                area,
                moment: [mx, my],
                perimeter,
            } = section(level)?;
            filled.volume_mm3 += half * area;
            moment[0] += half * mx;
            moment[1] += half * my;
            moment[2] += half * area * level;
            filled.wall_mm2 += half * perimeter;
        }
    }
    // The areas are read just inside the fill, so the wall between them is shorter
    // by the inset at both ends; the perimeter varies linearly there.
    let inset = BOUNDARY_PROBE_FRACTION * filled.depth_mm;
    let (bottom, top) = (section(floor_mm + inset)?, section(surface_mm - inset)?);
    filled.flare =
        (top.area - bottom.area) / (filled.wall_mm2 - inset * (bottom.perimeter + top.perimeter));
    filled.centre = moment.map(|first| first / filled.volume_mm3);
    Ok(filled)
}

fn wall_pressure(
    material: &BulkMaterial,
    wall: WallSurface,
    hollow: &FilledHollow,
) -> WallPressure {
    let unit_weight = material.unit_weight_kn_per_m3.upper;
    // The lower wall friction and the upper pressure ratio give the largest
    // normal wall pressure (EN 1991-4 Table 3.1).
    let wall_friction = wall.mean_friction(material) / material.wall_friction_factor;
    let depth_m = hollow.depth_mm * M_PER_MM;
    let flare = hollow.flare;
    if flare > VERTICAL_WALL_TAN {
        let pressure_ratio = 1.0 - HOPPER_COEFFICIENT_B / (1.0 + flare / wall_friction);
        return WallPressure {
            method: PressureMethod::Hopper {
                slope_from_vertical_deg: flare.atan().to_degrees(),
                wall_friction,
                pressure_ratio,
            },
            max_kpa: pressure_ratio * unit_weight * depth_m,
            at_depth_mm: hollow.depth_mm,
        };
    }
    let lateral_pressure_ratio = material.lateral_pressure_ratio.upper();
    let hydraulic_radius_mm = hollow.volume_mm3 / hollow.wall_mm2;
    let characteristic_depth_mm = hydraulic_radius_mm / (lateral_pressure_ratio * wall_friction);
    let z0_m = characteristic_depth_mm * M_PER_MM;
    WallPressure {
        method: PressureMethod::Janssen {
            lateral_pressure_ratio,
            wall_friction,
            hydraulic_radius_mm,
            characteristic_depth_mm,
        },
        max_kpa: unit_weight * lateral_pressure_ratio * z0_m * (1.0 - (-depth_m / z0_m).exp()),
        at_depth_mm: hollow.depth_mm,
    }
}
