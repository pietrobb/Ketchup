//! Level sections through a part's triangulated surface: at one height, the area,
//! first moments and wetted perimeter of the part's hollows — the regions its walls
//! enclose that are not material.
//!
//! The same sections give the material of a straight member cut square to its axis.
//!
//! Points are in a frame whose third axis points up (against gravity). A section
//! height must not coincide with a vertex height; callers sample strictly inside
//! the intervals between vertex heights, where the outlines change linearly.

use ketchup_geometry::linalg::{cross, cross2, dot, dot2, sub, sub2};
use std::collections::HashMap;
use std::fmt;

/// Why a section has no closed outlines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionError {
    pub level_mm: f64,
    pub fault: SectionFault,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SectionFault {
    /// More than two walls meet in one point.
    WallsMeet,
    /// A wall outline does not close.
    OutlineOpen,
    /// Two wall outlines run into each other.
    OutlinesCross,
}

impl fmt::Display for SectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.fault {
            SectionFault::WallsMeet => "more than two walls meet in one point",
            SectionFault::OutlineOpen => "a wall outline does not close",
            SectionFault::OutlinesCross => "two wall outlines run into each other",
        };
        write!(f, "at height {:.1} mm {what}", self.level_mm)
    }
}

impl std::error::Error for SectionError {}

/// A closed triangulated surface in the up frame, wound outward.
pub(crate) struct Surface {
    points: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
}

/// The hollows of one section: area mm², first moments about the frame's axes
/// mm³, and the length of wall around them mm.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hollow {
    pub(super) area: f64,
    pub(super) moment: [f64; 2],
    pub(super) perimeter: f64,
}

/// The material of one section: area mm², first moments mm³ and second moments
/// `∫x² dA`, `∫y² dA` mm⁴, all about the frame's axes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Material {
    pub(crate) area: f64,
    pub(crate) moment: [f64; 2],
    pub(crate) second: [f64; 2],
}

/// What the surface encloses: volume mm³, first moments `∫x dV` mm⁴ and second
/// moments `∫xᵢ·xⱼ dV` mm⁵, about the frame's origin.
pub(crate) struct Solid {
    pub(crate) volume: f64,
    pub(crate) moment: [f64; 3],
    pub(crate) second: [[f64; 3]; 3],
}

struct Outline {
    points: Vec<[f64; 2]>,
    signed_area: f64,
    moment: [f64; 2],
    second: [f64; 2],
    perimeter: f64,
}

impl Surface {
    /// The surface, rewound outward when its triangles face inward; `None` when
    /// it encloses no volume.
    pub(crate) fn new(points: Vec<[f64; 3]>, mut triangles: Vec<[usize; 3]>) -> Option<Self> {
        let mut surface = Self {
            points,
            triangles: Vec::new(),
        };
        triangles.retain(|triangle| triangle.iter().all(|&index| index < surface.points.len()));
        surface.triangles = triangles;
        let volume = surface.volume();
        if !volume.is_finite() || volume.abs() <= f64::EPSILON {
            return None;
        }
        if volume < 0.0 {
            for triangle in &mut surface.triangles {
                triangle.swap(1, 2);
            }
        }
        Some(surface)
    }

    /// The volume the surface encloses, mm³ (negative when wound inward).
    pub(super) fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|&[a, b, c]| {
                let [a, b, c] = [self.points[a], self.points[b], self.points[c]];
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// Volume, first and second moments of what the surface encloses: each triangle
    /// spans a tetrahedron with the origin, `∫xᵢ·xⱼ dV = D/120·(Σ aᵢ·aⱼ + sᵢ·sⱼ)` over
    /// its corners `a` with `s` their sum and `D` six times its signed volume.
    pub(crate) fn solid(&self) -> Solid {
        let mut solid = Solid {
            volume: 0.0,
            moment: [0.0; 3],
            second: [[0.0; 3]; 3],
        };
        for &[a, b, c] in &self.triangles {
            let corners = [self.points[a], self.points[b], self.points[c]];
            let determinant = dot(corners[0], cross(corners[1], corners[2]));
            let sum: [f64; 3] =
                std::array::from_fn(|axis| corners.iter().map(|corner| corner[axis]).sum());
            solid.volume += determinant / 6.0;
            for row in 0..3 {
                solid.moment[row] += determinant * sum[row] / 24.0;
                for column in 0..3 {
                    let products: f64 = corners
                        .iter()
                        .map(|corner| corner[row] * corner[column])
                        .sum();
                    solid.second[row][column] +=
                        determinant * (products + sum[row] * sum[column]) / 120.0;
                }
            }
        }
        solid
    }

    /// The distinct heights of the surface's points, ascending.
    pub(crate) fn levels(&self, tolerance: f64) -> Vec<f64> {
        let mut levels: Vec<f64> = self.points.iter().map(|point| point[2]).collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|upper, lower| *upper - *lower <= tolerance);
        levels
    }

    /// The extent of the surface across the up axis, mm².
    pub(super) fn plan_area(&self) -> f64 {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for point in &self.points {
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        (high[0] - low[0]) * (high[1] - low[1])
    }

    /// The hollows at height `level`, or why the section has no closed outlines.
    pub(super) fn hollow(&self, level: f64) -> Result<Hollow, SectionError> {
        let outlines = self.outlines(level)?;
        let mut hollow = Hollow::default();
        for (index, outline) in outlines.iter().enumerate() {
            let depth = outlines
                .iter()
                .enumerate()
                .filter(|(other, around)| {
                    *other != index && contains(&around.points, outline.points[0])
                })
                .count();
            // Clockwise outlines bound hollows; counter-clockwise ones nested in a
            // hollow are islands standing in it.
            if outline.signed_area < 0.0 || depth >= 2 {
                hollow.area -= outline.signed_area;
                hollow.moment[0] -= outline.moment[0];
                hollow.moment[1] -= outline.moment[1];
                hollow.perimeter += outline.perimeter;
            }
        }
        Ok(hollow)
    }

    /// The material at height `level`: counter-clockwise outlines add, the clockwise
    /// ones of its holes take away.
    pub(crate) fn material(&self, level: f64) -> Result<Material, SectionError> {
        let mut material = Material::default();
        for outline in self.outlines(level)? {
            material.area += outline.signed_area;
            for axis in 0..2 {
                material.moment[axis] += outline.moment[axis];
                material.second[axis] += outline.second[axis];
            }
        }
        Ok(material)
    }

    /// The closed outlines of the section, material on their left.
    fn outlines(&self, level: f64) -> Result<Vec<Outline>, SectionError> {
        let fault = |fault| SectionError {
            level_mm: level,
            fault,
        };
        let mut segments = Vec::new();
        for &[a, b, c] in &self.triangles {
            let corners = [self.points[a], self.points[b], self.points[c]];
            let crossings: Vec<[f64; 2]> = (0..3)
                .filter_map(|edge| crossing(corners[edge], corners[(edge + 1) % 3], level))
                .collect();
            let [start, end] = crossings.as_slice() else {
                continue;
            };
            if start == end {
                continue;
            }
            let normal = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
            // Material lies to the left of up × outward normal.
            let along = [-normal[1], normal[0]];
            let forward = dot2(sub2(*end, *start), along) >= 0.0;
            segments.push(if forward {
                [*start, *end]
            } else {
                [*end, *start]
            });
        }
        let key = |point: [f64; 2]| (point[0].to_bits(), point[1].to_bits());
        let mut starting: HashMap<(u64, u64), usize> = HashMap::with_capacity(segments.len());
        for (index, segment) in segments.iter().enumerate() {
            if starting.insert(key(segment[0]), index).is_some() {
                return Err(fault(SectionFault::WallsMeet));
            }
        }
        let mut used = vec![false; segments.len()];
        let mut outlines = Vec::new();
        for first in 0..segments.len() {
            if used[first] {
                continue;
            }
            let mut points = Vec::new();
            let mut current = first;
            while !used[current] {
                used[current] = true;
                points.push(segments[current][0]);
                current = *starting
                    .get(&key(segments[current][1]))
                    .ok_or(fault(SectionFault::OutlineOpen))?;
            }
            if current != first {
                return Err(fault(SectionFault::OutlinesCross));
            }
            outlines.push(outline(points));
        }
        Ok(outlines)
    }
}

/// Where edge `from`–`to` crosses height `level`, computed from the endpoints in
/// a fixed order so the two triangles sharing the edge get the same bits.
fn crossing(from: [f64; 3], to: [f64; 3], level: f64) -> Option<[f64; 2]> {
    if (from[2] < level) == (to[2] < level) {
        return None;
    }
    let (low, high) = if from.map(f64::to_bits) <= to.map(f64::to_bits) {
        (from, to)
    } else {
        (to, from)
    };
    let t = (level - low[2]) / (high[2] - low[2]);
    Some([
        low[0] + t * (high[0] - low[0]),
        low[1] + t * (high[1] - low[1]),
    ])
}

fn outline(points: Vec<[f64; 2]>) -> Outline {
    let mut signed_area = 0.0;
    let mut moment = [0.0; 2];
    let mut second = [0.0; 2];
    let mut perimeter = 0.0;
    for (index, start) in points.iter().enumerate() {
        let end = points[(index + 1) % points.len()];
        let cross = cross2(*start, end);
        signed_area += cross / 2.0;
        for axis in 0..2 {
            moment[axis] += cross * (start[axis] + end[axis]) / 6.0;
            second[axis] += cross
                * (start[axis] * start[axis] + start[axis] * end[axis] + end[axis] * end[axis])
                / 12.0;
        }
        perimeter += (end[0] - start[0]).hypot(end[1] - start[1]);
    }
    Outline {
        points,
        signed_area,
        moment,
        second,
        perimeter,
    }
}

/// Whether `point` lies inside the closed polygon `around` (even-odd rule).
fn contains(around: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut inside = false;
    for (index, start) in around.iter().enumerate() {
        let end = around[(index + 1) % around.len()];
        if (start[1] > point[1]) != (end[1] > point[1]) {
            let x = start[0] + (point[1] - start[1]) / (end[1] - start[1]) * (end[0] - start[0]);
            if point[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}
