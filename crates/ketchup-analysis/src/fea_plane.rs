//! Plane-stress bending of a cross-section sampled on a square grid: one point
//! is pushed until a chosen point has moved by a given distance, and the strain
//! along the bent strip is read at its surface. Small displacements and a
//! linear material, so the strain does not depend on Young's modulus and the
//! force is proportional to it.

use crate::sparse::{FactorError, SymmetricMatrix};
use ketchup_model::tolerance::NEGLIGIBLE;
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::ops::Range;
use std::sync::atomic::AtomicBool;

/// The most cells a section's grid may have.
pub const MAX_PLANE_CELLS: usize = 400_000;
/// The memory the factored stiffness of a section may take: 512 MiB.
pub const MAX_PLANE_FACTOR_BYTES: usize = 512 << 20;
/// How many cells from the surface the largest strain is looked for: the
/// steps of a slanted edge leave its outermost cells nearly unloaded.
const SURFACE_CELLS: usize = 3;
/// How far from the material a named point may lie, in cells.
const POINT_REACH_CELLS: f64 = 2.0;

/// A cross-section on square cells. Axis 0 is the direction of bending, axis 1
/// runs along the strip.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaneSection {
    /// The corner of cell `[0, 0]`.
    pub origin_mm: [f64; 2],
    pub cell_mm: f64,
    /// Cells along axis 0 and axis 1.
    pub cells: [usize; 2],
    /// Whether each cell is material: cell `[i, j]` is at `i * cells[1] + j`.
    pub solid: Vec<bool>,
}

/// How the section is held and bent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneBend {
    pub poisson_ratio: f64,
    /// Everything at or below this place along axis 1 does not move.
    pub held_to_mm: f64,
    /// Where the force acts, along axis 0.
    pub force_at_mm: [f64; 2],
    /// The point whose movement along axis 0 is prescribed.
    pub moved_point_mm: [f64; 2],
    /// Its movement along axis 0; the sign is the direction of bending.
    pub movement_mm: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaneError {
    /// A size, place or material value is not finite or out of range.
    InvalidInput,
    TooManyCells,
    /// No material is near the point the force acts at or the moved point.
    PointOutsideMaterial,
    /// The material at the force does not reach the held end.
    NotHeld,
    /// The stiffness cannot be factored, or the moved point does not move.
    SingularSystem,
    FactorTooLarge {
        needed_bytes: usize,
    },
    Cancelled,
}

impl fmt::Display for PlaneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput => formatter.write_str(
                "the section needs a positive cell size, one value for each cell, finite places, \
                 a movement other than zero and a Poisson's ratio from 0 to under 0.5",
            ),
            Self::TooManyCells => write!(
                formatter,
                "the section has more than {MAX_PLANE_CELLS} cells; use larger cells"
            ),
            Self::PointOutsideMaterial => formatter
                .write_str("the force or the moved point is not on the material of the section"),
            Self::NotHeld => {
                formatter.write_str("the material at the force is not connected to the held end")
            }
            Self::SingularSystem => {
                formatter.write_str("the stiffness of the section cannot be solved")
            }
            Self::FactorTooLarge { needed_bytes } => write!(
                formatter,
                "the section would need {} MiB to solve; use larger cells",
                needed_bytes.div_ceil(1 << 20)
            ),
            Self::Cancelled => formatter.write_str("the study was cancelled"),
        }
    }
}

impl std::error::Error for PlaneError {}

/// The bent section.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaneBending {
    section: PlaneSection,
    /// Strain along axis 1 at the centre of each cell; zero off the material
    /// connected to the force.
    along: Vec<f64>,
    force_cell: [usize; 2],
    /// The force, for each millimetre of width and each MPa of Young's modulus.
    pub force_per_width_and_modulus: f64,
}

type ElementMatrix = [[f64; 8]; 8];

/// A grid index as a number; a grid of [`MAX_PLANE_CELLS`] stays far below 2³².
fn number(index: usize) -> f64 {
    u32::try_from(index).map_or(f64::INFINITY, f64::from)
}

impl PlaneSection {
    fn index(&self, [column, row]: [usize; 2]) -> usize {
        column * self.cells[1] + row
    }

    fn is_valid(&self) -> bool {
        self.cell_mm.is_finite()
            && self.cell_mm > 0.0
            && self.origin_mm.iter().all(|value| value.is_finite())
            && self.cells[0].checked_mul(self.cells[1]) == Some(self.solid.len())
    }

    /// The place `offset` cells from the grid's corner.
    fn place(&self, offset: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| self.origin_mm[axis] + offset[axis] * self.cell_mm)
    }

    fn within_reach(&self, place: [f64; 2], point: [f64; 2]) -> Option<f64> {
        let distance = (place[0] - point[0]).hypot(place[1] - point[1]);
        (distance <= POINT_REACH_CELLS * self.cell_mm).then_some(distance)
    }

    /// The solid cell nearest `point`.
    fn cell_at(&self, point: [f64; 2]) -> Option<[usize; 2]> {
        (0..self.cells[0])
            .flat_map(|column| (0..self.cells[1]).map(move |row| [column, row]))
            .filter(|&cell| self.solid[self.index(cell)])
            .filter_map(|cell| {
                let centre = self.place(cell.map(|index| number(index) + 0.5));
                Some((self.within_reach(centre, point)?, cell))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, cell)| cell)
    }

    /// Only the material joined to `start` through cell sides.
    fn connected_to(&self, start: [usize; 2]) -> Vec<bool> {
        let mut reached = vec![false; self.solid.len()];
        reached[self.index(start)] = true;
        let mut queue = VecDeque::from([start]);
        while let Some([column, row]) = queue.pop_front() {
            for next in [
                [column.wrapping_sub(1), row],
                [column + 1, row],
                [column, row.wrapping_sub(1)],
                [column, row + 1],
            ] {
                if next[0] < self.cells[0]
                    && next[1] < self.cells[1]
                    && self.solid[self.index(next)]
                    && !reached[self.index(next)]
                {
                    reached[self.index(next)] = true;
                    queue.push_back(next);
                }
            }
        }
        reached
    }
}

/// Bends the section.
///
/// # Errors
/// Invalid input, a point off the material, material that is not held, a
/// section too large to solve, or cancelled.
pub fn bend_plane_section(
    section: &PlaneSection,
    bend: &PlaneBend,
    cancelled: &AtomicBool,
) -> Result<PlaneBending, PlaneError> {
    let places = [bend.force_at_mm, bend.moved_point_mm];
    if !section.is_valid()
        || !(0.0..0.5).contains(&bend.poisson_ratio)
        || !bend.held_to_mm.is_finite()
        || !places.iter().flatten().all(|value| value.is_finite())
        || !bend.movement_mm.is_finite()
        || bend.movement_mm == 0.0
    {
        return Err(PlaneError::InvalidInput);
    }
    if section.solid.len() > MAX_PLANE_CELLS {
        return Err(PlaneError::TooManyCells);
    }
    let force_cell = section
        .cell_at(bend.force_at_mm)
        .ok_or(PlaneError::PointOutsideMaterial)?;
    let mut section = section.clone();
    section.solid = section.connected_to(force_cell);
    let mesh = Mesh::new(&section);
    let displacement = mesh.solve(&section, bend, cancelled)?;

    let mut along = vec![0.0; section.solid.len()];
    for (cell, nodes) in &mesh.elements {
        let [low, low_next, high_next, high] = nodes.map(|node| displacement.unit[2 * node + 1]);
        along[*cell] =
            displacement.scale * (high + high_next - low - low_next) / (2.0 * section.cell_mm);
    }
    Ok(PlaneBending {
        section,
        along,
        force_cell,
        force_per_width_and_modulus: displacement.scale.abs(),
    })
}

/// The nodes and square elements of a section's material.
struct Mesh {
    /// Grid position of each node.
    nodes: Vec<[usize; 2]>,
    /// The cell and its nodes, anticlockwise from its corner.
    elements: Vec<(usize, [usize; 4])>,
}

/// The movement under a unit force and what to multiply it by.
struct Displacement {
    unit: Vec<f64>,
    scale: f64,
}

impl Mesh {
    fn new(section: &PlaneSection) -> Self {
        let mut numbers = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut elements = Vec::new();
        for column in 0..section.cells[0] {
            for row in 0..section.cells[1] {
                let cell = section.index([column, row]);
                if !section.solid[cell] {
                    continue;
                }
                let corners = [
                    [column, row],
                    [column + 1, row],
                    [column + 1, row + 1],
                    [column, row + 1],
                ];
                elements.push((
                    cell,
                    corners.map(|corner| {
                        *numbers.entry(corner).or_insert_with(|| {
                            nodes.push(corner);
                            nodes.len() - 1
                        })
                    }),
                ));
            }
        }
        Self { nodes, elements }
    }

    fn node_at(&self, section: &PlaneSection, point: [f64; 2]) -> Result<usize, PlaneError> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(node, position)| {
                let place = section.place(position.map(number));
                Some((section.within_reach(place, point)?, node))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, node)| node)
            .ok_or(PlaneError::PointOutsideMaterial)
    }

    fn solve(
        &self,
        section: &PlaneSection,
        bend: &PlaneBend,
        cancelled: &AtomicBool,
    ) -> Result<Displacement, PlaneError> {
        let force = self.node_at(section, bend.force_at_mm)?;
        let moved = self.node_at(section, bend.moved_point_mm)?;
        // A held line drawn on a cell boundary holds the nodes on it.
        let held_to = bend.held_to_mm + section.cell_mm * NEGLIGIBLE.sqrt();
        let held = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, position)| section.place(position.map(number))[1] <= held_to)
            .map(|(node, _)| node)
            .collect::<Vec<_>>();
        // One node could still turn about itself.
        if held.len() < 2 {
            return Err(PlaneError::NotHeld);
        }

        let stiffness = element_stiffness(bend.poisson_ratio);
        let entries = self
            .elements
            .iter()
            .flat_map(|(_, nodes)| {
                let unknowns: [usize; 8] =
                    std::array::from_fn(|index| 2 * nodes[index / 2] + index % 2);
                (0..64).map(move |entry| {
                    let (row, column) = (entry / 8, entry % 8);
                    (unknowns[row], unknowns[column], (row, column))
                })
            })
            .map(|(row, column, place)| (row, column, stiffness[place.0][place.1]))
            .collect();
        let size = 2 * self.nodes.len();
        let mut matrix = SymmetricMatrix::from_entries(size, entries);
        let mut rhs = vec![0.0; size];
        rhs[2 * force] = 1.0;
        let scale = matrix.largest_magnitude();
        for node in held {
            matrix.prescribe(2 * node, 0.0, scale, &mut rhs);
            matrix.prescribe(2 * node + 1, 0.0, scale, &mut rhs);
        }
        let unit = matrix
            .factor(scale * NEGLIGIBLE, MAX_PLANE_FACTOR_BYTES, cancelled)
            .map_err(|error| match error {
                FactorError::Singular => PlaneError::SingularSystem,
                FactorError::Cancelled => PlaneError::Cancelled,
                FactorError::TooLarge { needed_bytes } => {
                    PlaneError::FactorTooLarge { needed_bytes }
                }
            })?
            .solve(&rhs);
        let scale = bend.movement_mm / unit[2 * moved];
        if !scale.is_finite() || unit.iter().any(|value| !value.is_finite()) {
            return Err(PlaneError::SingularSystem);
        }
        Ok(Displacement { unit, scale })
    }
}

/// The stiffness of a square plane-stress element for unit modulus and width,
/// the same for every size. Two quadratic modes for each axis, condensed out,
/// let the square bend without false shear stiffness (Wilson and Taylor).
fn element_stiffness(poisson: f64) -> ElementMatrix {
    const SIDE_X: [f64; 4] = [-1.0, 1.0, 1.0, -1.0];
    const SIDE_Y: [f64; 4] = [-1.0, -1.0, 1.0, 1.0];
    let direct = 1.0 / (1.0 - poisson * poisson);
    let shear = direct * (1.0 - poisson) / 2.0;
    let gauss = 1.0 / 3.0_f64.sqrt();
    // The element is 2 × 2 in its own coordinates: strain and area scale out.
    let mut stiffness = [[0.0; 8]; 8];
    let mut coupling = [[0.0; 8]; 4];
    let mut modes = [0.0; 4];
    for a in [-gauss, gauss] {
        for b in [-gauss, gauss] {
            // Strain (xx, yy, xy) for each unknown, and the stress it causes.
            let strain: [[f64; 3]; 8] = std::array::from_fn(|unknown| {
                let node = unknown / 2;
                let dx = SIDE_X[node] * (1.0 + SIDE_Y[node] * b) / 4.0;
                let dy = SIDE_Y[node] * (1.0 + SIDE_X[node] * a) / 4.0;
                if unknown % 2 == 0 {
                    [dx, 0.0, dy]
                } else {
                    [0.0, dy, dx]
                }
            });
            let stress = strain.map(|[xx, yy, xy]| {
                [
                    direct * (xx + poisson * yy),
                    direct * (yy + poisson * xx),
                    shear * xy,
                ]
            });
            for (row, left) in strain.iter().enumerate() {
                for (column, right) in stress.iter().enumerate() {
                    stiffness[row][column] += (0..3).map(|k| left[k] * right[k]).sum::<f64>();
                }
            }
            // The modes 1 - a² and 1 - b² of each displacement. Each has one
            // strain component, and no two of them work on each other.
            for (mode, (component, value, modulus)) in [
                (0, -2.0 * a, direct),
                (2, -2.0 * a, shear),
                (2, -2.0 * b, shear),
                (1, -2.0 * b, direct),
            ]
            .into_iter()
            .enumerate()
            {
                modes[mode] += value * value * modulus;
                for (entry, stress) in coupling[mode].iter_mut().zip(&stress) {
                    *entry += value * stress[component];
                }
            }
        }
    }
    for (row, values) in stiffness.iter_mut().enumerate() {
        for (column, value) in values.iter_mut().enumerate() {
            *value -= (0..4)
                .map(|mode| coupling[mode][row] * coupling[mode][column] / modes[mode])
                .sum::<f64>();
        }
    }
    stiffness
}

impl PlaneBending {
    /// The largest strain along the bent strip at either of its sides, between
    /// two places along axis 1, as a mean over `length_mm` of the surface: in
    /// a sharp corner the strain at a point grows without end as the cells
    /// shrink. Never a mean through the thickness, which hides bending.
    /// `None` when no such length of the strip lies between the places or the
    /// strip is a single cell thick.
    #[must_use]
    pub fn surface_strain(&self, between_mm: [f64; 2], length_mm: f64) -> Option<f64> {
        let mut sides = [Vec::new(), Vec::new()];
        for (row, strip) in self.strip().into_iter().enumerate() {
            let place = self.section.place([0.0, number(row) + 0.5])[1];
            if place <= between_mm[0] || place >= between_mm[1] {
                continue;
            }
            let strip = strip?;
            let thickness = strip.len();
            if thickness < 2 {
                return None;
            }
            // The outermost centre is half a cell under the surface.
            let to_surface = number(thickness) / number(thickness - 1);
            let depth = SURFACE_CELLS.min(thickness);
            let largest = |columns: Range<usize>| {
                columns
                    .map(|column| self.along[self.section.index([column, row])].abs())
                    .fold(0.0, f64::max)
                    * to_surface
            };
            sides[0].push(largest(strip.start..strip.start + depth));
            sides[1].push(largest(strip.end - depth..strip.end));
        }
        // The whole number of cells nearest the length, at least one.
        let shortest = length_mm - self.section.cell_mm / 2.0;
        let count = (1..=self.section.cells[1])
            .find(|&count| number(count) * self.section.cell_mm > shortest)?;
        sides
            .iter()
            .flat_map(|side| side.windows(count))
            .map(|window| window.iter().sum::<f64>() / number(count))
            .max_by(f64::total_cmp)
    }

    /// The columns of the bent strip in each row, followed both ways from the
    /// force, so a wall beside the strip is not taken for a part of it.
    fn strip(&self) -> Vec<Option<Range<usize>>> {
        let rows = self.section.cells[1];
        let [column, start] = self.force_cell;
        let mut strips = vec![None; rows];
        for row in (0..=start).rev() {
            let last = strips.get(row + 1).cloned().flatten();
            let last = last.unwrap_or(column..column + 1);
            strips[row] = self.widest_run(row, &last);
            if strips[row].is_none() {
                break;
            }
        }
        for row in start + 1..rows {
            strips[row] = strips[row - 1]
                .clone()
                .and_then(|last| self.widest_run(row, &last));
        }
        strips
    }

    /// The widest run of material in `row` that touches `beside`.
    fn widest_run(&self, row: usize, beside: &Range<usize>) -> Option<Range<usize>> {
        let solid = |column: usize| self.section.solid[self.section.index([column, row])];
        let mut widest: Option<Range<usize>> = None;
        let mut column = 0;
        while column < self.section.cells[0] {
            let start = column;
            while column < self.section.cells[0] && solid(column) {
                column += 1;
            }
            let touches = start < beside.end && column > beside.start;
            if touches && column - start > widest.as_ref().map_or(0, ExactSizeIterator::len) {
                widest = Some(start..column);
            }
            column += 1;
        }
        widest
    }
}
