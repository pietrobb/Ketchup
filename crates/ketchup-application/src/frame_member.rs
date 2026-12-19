//! A straight member's section read from its surface (mechanism checks, roadmap C2), so a
//! steel or aluminium part bends in the planar check without being drawn again: a part
//! imported as a mesh has no profile to read it from.
//!
//! The member's axis is the direction in the mechanism plane along which its volume
//! spreads most. The surface is cut square to that axis at a quarter, the middle and three
//! quarters of its length; the three sections must have one area, and the middle one gives
//! the area and the second moment of area about the axis normal to the plane. The ends lie
//! on the line through the middle section's centroid, where the member's surface ends.

use crate::contents::SectionError;
use crate::contents::section::Surface;
use crate::mechanism_workflow::{MechanismPlane, Plane};
use ketchup_geometry::linalg::Vec3;
use ketchup_model::tolerance::APPROXIMATION;
use std::collections::HashMap;
use std::fmt;

/// Where the section is compared with the middle one, as fractions of the length.
const STATIONS: [f64; 2] = [0.25, 0.75];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberSection {
    /// The ends of the line through the section centroids, in world mm; the first is the
    /// one further against the plane's `along`.
    pub ends_mm: [[f64; 3]; 2],
    pub length_mm: f64,
    pub area_mm2: f64,
    /// About the axis normal to the mechanism plane through the section centroid.
    pub second_moment_mm4: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MemberSectionError {
    /// `along` or `up` is not a direction, or they are not square to each other.
    PlaneNotSquare,
    /// Edges of the surface that only one triangle runs along that way, so it encloses
    /// no definite volume.
    NotClosed { open_edges: usize },
    /// The surface encloses no volume.
    NoVolume,
    /// The part spreads most across the mechanism plane, or along no one direction in it.
    AcrossPlane,
    /// A section square to the axis has no closed outlines.
    Section(SectionError),
    /// The section at `fraction` of the length differs from the middle one.
    NotPrismatic {
        fraction: f64,
        area_mm2: f64,
        middle_area_mm2: f64,
    },
}

impl fmt::Display for MemberSectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlaneNotSquare => write!(
                f,
                "the mechanism plane needs two directions square to each other"
            ),
            Self::NotClosed { open_edges } => write!(
                f,
                "the part's surface is open along {open_edges} edges; close it to read its section"
            ),
            Self::NoVolume => write!(f, "the part's surface encloses no volume"),
            Self::AcrossPlane => write!(
                f,
                "the part does not run along one direction in the mechanism plane, so it \
                 does not bend in it"
            ),
            Self::Section(error) => write!(f, "the part's section square to its axis: {error}"),
            Self::NotPrismatic {
                fraction,
                area_mm2,
                middle_area_mm2,
            } => write!(
                f,
                "the part's section is {area_mm2:.1} mm² at {:.0} % of its length and \
                 {middle_area_mm2:.1} mm² in the middle; only a member of one section is read",
                fraction * 100.0
            ),
        }
    }
}

impl std::error::Error for MemberSectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Section(error) => Some(error),
            _ => None,
        }
    }
}

/// The section of the member whose closed surface is `points` and `triangles`, in world
/// mm, for bending in `plane`.
///
/// # Errors
/// The [`MemberSectionError`] that keeps the surface from being one straight member of
/// one section in the plane.
pub fn member_section(
    points: &[[f64; 3]],
    triangles: &[[usize; 3]],
    plane: MechanismPlane,
) -> Result<MemberSection, MemberSectionError> {
    let plane = Plane::new(plane).ok_or(MemberSectionError::PlaneNotSquare)?;
    let open_edges = open_edges(points, triangles);
    if open_edges > 0 {
        return Err(MemberSectionError::NotClosed { open_edges });
    }
    // Plane coordinates (along, up, normal), right-handed, from the first point.
    let reference = points
        .first()
        .map_or(Vec3::ZERO, |point| Vec3::from(*point));
    let local = points
        .iter()
        .map(|point| {
            let offset = Vec3::from(*point) - reference;
            [
                offset.dot(plane.along),
                offset.dot(plane.up),
                offset.dot(plane.normal),
            ]
        })
        .collect::<Vec<_>>();
    let axis = long_axis(&local, triangles)?;
    // Section frame: x square to the axis in the plane, y the plane normal, z the axis.
    let across = [-axis[1], axis[0]];
    let framed = local
        .iter()
        .map(|[a, b, n]| [across[0] * a + across[1] * b, *n, axis[0] * a + axis[1] * b])
        .collect::<Vec<_>>();
    let surface = Surface::new(framed, triangles.to_vec()).ok_or(MemberSectionError::NoVolume)?;
    let levels = surface.levels(APPROXIMATION);
    let (Some(&low), Some(&high)) = (levels.first(), levels.last()) else {
        return Err(MemberSectionError::NoVolume);
    };
    let length_mm = high - low;
    let cut = |fraction: f64| {
        surface
            .material(station(&levels, low + fraction * length_mm))
            .map_err(MemberSectionError::Section)
    };
    let middle = cut(0.5)?;
    for fraction in STATIONS {
        let area = cut(fraction)?.area;
        if (area - middle.area).abs() > APPROXIMATION * middle.area.abs().max(1.0) {
            return Err(MemberSectionError::NotPrismatic {
                fraction,
                area_mm2: area,
                middle_area_mm2: middle.area,
            });
        }
    }
    let centroid = [
        middle.moment[0] / middle.area,
        middle.moment[1] / middle.area,
    ];
    let end = |height: f64| -> [f64; 3] {
        let a = across[0] * centroid[0] + axis[0] * height;
        let b = across[1] * centroid[0] + axis[1] * height;
        (reference + plane.along * a + plane.up * b + plane.normal * centroid[1]).into()
    };
    Ok(MemberSection {
        ends_mm: [end(low), end(high)],
        length_mm,
        area_mm2: middle.area,
        second_moment_mm4: middle.second[0] - middle.area * centroid[0] * centroid[0],
    })
}

/// How many edges no triangle runs back along. Edges are matched by their points, not
/// their indices: a display mesh repeats a point for every face that meets there.
fn open_edges(points: &[[f64; 3]], triangles: &[[usize; 3]]) -> usize {
    let key = |index: usize| points.get(index).map(|point| point.map(f64::to_bits));
    let mut runs: HashMap<([u64; 3], [u64; 3]), isize> = HashMap::new();
    for triangle in triangles {
        for edge in 0..3 {
            let (Some(from), Some(to)) = (key(triangle[edge]), key(triangle[(edge + 1) % 3]))
            else {
                continue;
            };
            // One count per undirected edge: +1 one way, −1 back.
            let (pair, way) = if from <= to {
                ((from, to), 1)
            } else {
                ((to, from), -1)
            };
            *runs.entry(pair).or_default() += way;
        }
    }
    runs.values().map(|count| count.unsigned_abs()).sum()
}

/// The unit direction in the plane, as `[along, up]` with `along ≥ 0`, along which the
/// enclosed volume spreads most: the largest eigenvector of its second moments in the
/// plane about the centroid.
fn long_axis(local: &[[f64; 3]], triangles: &[[usize; 3]]) -> Result<[f64; 2], MemberSectionError> {
    let surface =
        Surface::new(local.to_vec(), triangles.to_vec()).ok_or(MemberSectionError::NoVolume)?;
    let solid = surface.solid();
    let centroid = solid.moment.map(|moment| moment / solid.volume);
    let spread = |row: usize, column: usize| {
        solid.second[row][column] - solid.volume * centroid[row] * centroid[column]
    };
    let angle = (2.0 * spread(0, 1)).atan2(spread(0, 0) - spread(1, 1)) / 2.0;
    let (sin, cos) = angle.sin_cos();
    let along_axis =
        cos * cos * spread(0, 0) + 2.0 * sin * cos * spread(0, 1) + sin * sin * spread(1, 1);
    let tilt = cos * spread(0, 2) + sin * spread(1, 2);
    if spread(2, 2) >= along_axis || tilt.abs() > APPROXIMATION * along_axis {
        return Err(MemberSectionError::AcrossPlane);
    }
    Ok([cos, sin])
}

/// `height`, or the middle of the next gap between the surface's vertex heights when a
/// vertex lies there: a cut through a vertex has no clean outline.
fn station(levels: &[f64], height: f64) -> f64 {
    let touching = levels
        .iter()
        .position(|level| (level - height).abs() <= APPROXIMATION * height.abs().max(1.0));
    match touching {
        Some(index) => levels
            .get(index + 1)
            .map_or(height, |next| (levels[index] + next) / 2.0),
        None => height,
    }
}
