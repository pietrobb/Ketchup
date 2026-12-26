//! The table of storeys against the model (review 2026-11-09 MF-300): a table
//! whose plans would be nonsense (a structure over its floor, one plan twice,
//! a plan cutting nothing) is refused; a row the model does not bear out is
//! reported with the drawings, which are written (review 2026-11-10
//! R1110-MF-400, §3); and the storeys found fill a new table for the designer
//! to correct.

use super::{
    DrawingSolid, FLOOR_SHARE_OF_LARGEST_LEVEL, Storey, bounds, floor_levels, ground_floor_of,
    plan_overlap, storeys_on, unit_normal, upward_levels, winds_inward,
};
use crate::title_block::StoreyLevels;
use ketchup_geometry::linalg::{cross, sub};
use ketchup_model::tolerance::ROUNDING;
use std::sync::atomic::AtomicBool;

/// How far under the structure of a row the face it stands on may lie: a
/// layer under the structure the table names, not modelled (not a tolerance:
/// a floor build-up). The finish over the structure is the table's own.
pub const NEAR_FLOOR_MM: f64 = 50.0;

/// The most a finished floor may lie over its structure: a raised access floor
/// at most (not a tolerance: a floor build-up). A row of 2 900 over 200 is a
/// storey's height typed as its build-up (review 2026-11-12 P3).
pub const MAX_BUILD_UP_MM: i32 = 1000;

/// Why a row of the table of storeys does not describe the model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreyTableProblem {
    /// Its structure is over its finished floor, which lies on it.
    StructureAboveFloor,
    /// Its finished floor is that of the storey given (from 1): one plan twice.
    SameFloorAs(usize),
    /// Its finished floor is under the model or over its top: its plan would
    /// cut nothing.
    OutsideModel,
    /// Its finished floor is more than [`MAX_BUILD_UP_MM`] over its structure.
    /// Only reported, as [`Self::NoFloorInModel`].
    ThickBuildUp,
    /// No face of the model to stand on, one looking up with no solid lying
    /// on all of it, lies from [`NEAR_FLOOR_MM`] under its structure up to
    /// its finished floor (a finish lies on its face, not under it). Only
    /// reported: the plans and levels are the table's.
    NoFloorInModel,
    /// A storey found in the model, on the floor its levels name, that no row
    /// covers, so it has no plan (review 2026-11-10 r2 MF-501). Only reported;
    /// its number is that of the storey found, counted from the lowest.
    NotInTable,
}

impl StoreyTableProblem {
    /// Whether the drawings are refused for it: their plans would be wrong or
    /// empty. The others are reported with the drawings written.
    #[must_use]
    pub const fn refuses(self) -> bool {
        !matches!(
            self,
            Self::NoFloorInModel | Self::ThickBuildUp | Self::NotInTable
        )
    }
}

/// A row of the table of storeys the model contradicts: the export of the
/// drawings is refused when its [`StoreyTableProblem::refuses`], else it is
/// reported with them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreyTableError {
    /// The row, by the number of its plan sheet (see [`sheet_numbers`]), as the
    /// window numbers it (review 2026-11-10 R1110-MF-401).
    pub storey: usize,
    pub levels: StoreyLevels,
    pub problem: StoreyTableProblem,
}

impl std::fmt::Display for StoreyTableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            storey,
            levels,
            problem,
        } = self;
        let floor = levels.finished_floor_mm;
        if *problem == StoreyTableProblem::NotInTable {
            return write!(
                formatter,
                "storey {storey} of the model, its floor at {floor} mm, is in no row of the table of storeys, so it has no plan"
            );
        }
        write!(
            formatter,
            "storey {storey} of the table of storeys, its finished floor at {floor} mm, "
        )?;
        match problem {
            StoreyTableProblem::StructureAboveFloor => write!(
                formatter,
                "has its structure above it at {} mm",
                levels.structural_mm
            ),
            StoreyTableProblem::SameFloorAs(other) => {
                write!(formatter, "is the floor of storey {other} again")
            }
            StoreyTableProblem::OutsideModel => {
                formatter.write_str("is under the model or over its top")
            }
            StoreyTableProblem::ThickBuildUp => write!(
                formatter,
                "lies more than {MAX_BUILD_UP_MM} mm over its structure at {} mm",
                levels.structural_mm
            ),
            StoreyTableProblem::NoFloorInModel => write!(
                formatter,
                "has no face of the model to stand on from {NEAR_FLOOR_MM} mm under its structure at {} mm up to it",
                levels.structural_mm
            ),
            StoreyTableProblem::NotInTable => Ok(()),
        }
    }
}

impl std::error::Error for StoreyTableError {}

impl From<StoreyTableError> for super::ProjectDrawingError {
    fn from(error: StoreyTableError) -> Self {
        Self::StoreyTable(error)
    }
}

/// The rows of `table` the model does not bear out, to report with the
/// drawings, then each storey of the model, its plan cut `above_floor_mm`
/// over its floor, that no row covers; passes no table, and any table with no
/// solid to check against (annotations alone).
///
/// # Errors
/// [`ProjectDrawingError::StoreyTable`] of the lowest row whose problem
/// [`StoreyTableProblem::refuses`] the drawings;
/// [`ProjectDrawingError::Cancelled`] once `stop` is set (review 2026-11-10
/// R1110-MF-401: Cancel did not stop the check).
///
/// [`ProjectDrawingError::StoreyTable`]: super::ProjectDrawingError::StoreyTable
/// [`ProjectDrawingError::Cancelled`]: super::ProjectDrawingError::Cancelled
pub(super) fn check(
    table: &[StoreyLevels],
    solids: &[DrawingSolid],
    above_floor_mm: Option<f64>,
    stop: &AtomicBool,
) -> Result<Vec<StoreyTableError>, super::ProjectDrawingError> {
    let mut reported = Vec::new();
    if table.is_empty() {
        return Ok(reported);
    }
    for error in contradicted(table, solids, above_floor_mm, stop)? {
        if error.problem.refuses() {
            return Err(error.into());
        }
        reported.push(error);
    }
    Ok(reported)
}

/// The number of each row's plan sheet: the plans go up from the lowest
/// finished floor, two rows of one floor in the table's order (review
/// 2026-11-09 MF-301).
#[must_use]
pub fn sheet_numbers(table: &[StoreyLevels]) -> Vec<usize> {
    let mut order = (0..table.len()).collect::<Vec<_>>();
    order.sort_by_key(|&index| table[index].finished_floor_mm);
    let mut numbers = vec![0; table.len()];
    for (number, index) in order.into_iter().enumerate() {
        numbers[index] = number + 1;
    }
    numbers
}

/// Every row of `table` that `solids` contradict, lowest sheet first, then
/// the storeys found with plans cut `above_floor_mm` over their floors that
/// no row covers; [`super::ProjectDrawingError::Cancelled`] once `stop` is set.
fn contradicted(
    table: &[StoreyLevels],
    solids: &[DrawingSolid],
    above_floor_mm: Option<f64>,
    stop: &AtomicBool,
) -> Result<Vec<StoreyTableError>, super::ProjectDrawingError> {
    let Some((low, high)) = bounds(solids) else {
        return Ok(Vec::new());
    };
    let standing = standing_levels(solids, stop).ok_or(super::ProjectDrawingError::Cancelled)?;
    let faces = standing
        .iter()
        .filter(|level| level.stands_on())
        .map(|level| level.height_mm)
        .collect::<Vec<_>>();
    let numbers = sheet_numbers(table);
    let mut by_sheet = table.iter().zip(numbers).collect::<Vec<_>>();
    by_sheet.sort_by_key(|(_, number)| *number);
    let mut found = Vec::new();
    for (place, (levels, number)) in by_sheet.iter().enumerate() {
        let floor = f64::from(levels.finished_floor_mm);
        let under = f64::from(levels.structural_mm) - NEAR_FLOOR_MM;
        let build_up = i64::from(levels.finished_floor_mm) - i64::from(levels.structural_mm);
        let problem = if build_up < 0 {
            Some(StoreyTableProblem::StructureAboveFloor)
        } else if let Some((_, other)) = by_sheet[..place]
            .iter()
            .find(|(below, _)| below.finished_floor_mm == levels.finished_floor_mm)
        {
            Some(StoreyTableProblem::SameFloorAs(*other))
        } else if floor < low[2] - NEAR_FLOOR_MM || f64::from(levels.structural_mm) > high[2] {
            // A floor at the top is walked on, its plan the model's top seen from above
            // (review 2026-11-10 R1110-MF-401: it was refused); its structure is in the
            // model, a build-up over it may not be (review 2026-11-13 P3).
            Some(StoreyTableProblem::OutsideModel)
        } else if build_up > i64::from(MAX_BUILD_UP_MM) {
            Some(StoreyTableProblem::ThickBuildUp)
        } else if !faces.iter().any(|face| (under..=floor).contains(face)) {
            Some(StoreyTableProblem::NoFloorInModel)
        } else {
            None
        };
        found.extend(problem.map(|problem| StoreyTableError {
            storey: *number,
            levels: **levels,
            problem,
        }));
    }
    // A storey of the model no row covers has no plan, and ±0,000 may move to
    // the floor above it (review 2026-11-10 r2 MF-501).
    let model_storeys = above_floor_mm.map_or_else(Vec::new, |above| {
        storeys_on(&storey_floors(&standing), high[2], above)
    });
    for (index, storey) in model_storeys.iter().enumerate() {
        let Some(floor) = storey.floor_mm else {
            continue;
        };
        let covered = table.iter().any(|row| {
            (f64::from(row.structural_mm) - NEAR_FLOOR_MM..=f64::from(row.finished_floor_mm))
                .contains(&floor)
        });
        if let Some(whole) = whole_floor(floor).filter(|_| !covered) {
            found.push(StoreyTableError {
                storey: index + 1,
                levels: StoreyLevels {
                    finished_floor_mm: whole,
                    structural_mm: whole,
                },
                problem: StoreyTableProblem::NotInTable,
            });
        }
    }
    Ok(found)
}

/// The floors a storey stands on among `standing`, lowest first: those with
/// as much free of solids as [`FLOOR_SHARE_OF_LARGEST_LEVEL`] of the freest.
fn storey_floors(standing: &[StandingLevel]) -> Vec<f64> {
    let largest = standing
        .iter()
        .map(|level| level.free_area)
        .fold(0.0, f64::max);
    standing
        .iter()
        .filter(|level| level.free_area >= largest * FLOOR_SHARE_OF_LARGEST_LEVEL)
        .map(|level| level.height_mm)
        .collect()
}

/// A floor in whole millimetres, as the sheet's dimensions write it; none past i32.
fn whole_floor(mm: f64) -> Option<i32> {
    super::whole_mm(mm).parse::<i32>().ok()
}

/// The floors of a model as found from its faces, kept to find its ground
/// floor and its storeys at any plan cut.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelFloors {
    /// The upward levels large enough to be a floor, lowest first, as
    /// [`super::ground_floor`] finds ±0,000 among them.
    pub floors_mm: Vec<f64>,
    /// The floors a storey stands on, lowest first: those of `floors_mm`
    /// measured by what of them no solid lies on, so the top of a ceiling's
    /// lining under the next layer is not the floor of the storey above, the
    /// top of the last layer is (capability review of PR #54).
    pub storey_floors_mm: Vec<f64>,
    /// The bottom and the top of the model.
    pub bottom_mm: f64,
    pub top_mm: f64,
}

impl ModelFloors {
    /// The floors of `solids`; none with no solid.
    #[must_use]
    pub fn of(solids: &[DrawingSolid]) -> Option<Self> {
        let (low, high) = bounds(solids)?;
        // Nothing stops it: it is found once, on a worker, for the window.
        let standing = standing_levels(solids, &AtomicBool::new(false))?;
        Some(Self::on(solids, [low[2], high[2]], &standing))
    }

    /// [`Self::of`], on the worker of an export.
    ///
    /// # Errors
    /// [`super::ProjectDrawingError::Cancelled`] once `stop` is set.
    pub fn of_until(
        solids: &[DrawingSolid],
        stop: &AtomicBool,
    ) -> Result<Option<Self>, super::ProjectDrawingError> {
        let Some((low, high)) = bounds(solids) else {
            return Ok(None);
        };
        let standing =
            standing_levels(solids, stop).ok_or(super::ProjectDrawingError::Cancelled)?;
        Ok(Some(Self::on(solids, [low[2], high[2]], &standing)))
    }

    /// The floors of `solids`, from `bottom_mm` up to `top_mm`, with the
    /// levels found standing.
    fn on(
        solids: &[DrawingSolid],
        [bottom_mm, top_mm]: [f64; 2],
        standing: &[StandingLevel],
    ) -> Self {
        Self {
            floors_mm: floor_levels(solids),
            storey_floors_mm: storey_floors(standing),
            bottom_mm,
            top_mm,
        }
    }

    /// Where ±0,000 is by default (see [`super::ground_floor`]).
    #[must_use]
    pub fn ground(&self) -> f64 {
        ground_floor_of(&self.floors_mm, Some((self.bottom_mm, self.top_mm)))
    }

    /// The storeys found, cut `above_floor_mm` above their floors, as rows of
    /// a table of storeys, each structure at its floor; none for a model with
    /// no floor that far below its top.
    #[must_use]
    pub fn table(&self, above_floor_mm: f64) -> Vec<StoreyLevels> {
        storeys_on(&self.storey_floors_mm, self.top_mm, above_floor_mm)
            .iter()
            .filter_map(|Storey { floor_mm, .. }| {
                let floor = floor_mm.and_then(whole_floor)?;
                Some(StoreyLevels {
                    finished_floor_mm: floor,
                    structural_mm: floor,
                })
            })
            .collect()
    }
}

/// An upward level of the model and how much of it no solid lies on.
pub(super) struct StandingLevel {
    pub(super) height_mm: f64,
    area: f64,
    free_area: f64,
}

impl StandingLevel {
    /// Whether anything of it is free to stand on: the top of a layer
    /// another covers all of is not.
    pub(super) fn stands_on(&self) -> bool {
        self.free_area > self.area * ROUNDING
    }
}

/// The upward levels of `solids`, lowest first, each less what lies under the
/// underside of a solid at its height: the top of a layer another lies on,
/// or of a slab under a wall, is no place to stand. `None` once `stop` is set.
pub(super) fn standing_levels(
    solids: &[DrawingSolid],
    stop: &AtomicBool,
) -> Option<Vec<StandingLevel>> {
    // Each underside facing down, its mean height and its triangle in plan
    // counter-clockwise, as `upward_levels` keeps the faces looking up.
    let mut undersides = Vec::new();
    for solid in solids {
        let outward = if winds_inward(solid) { -1.0 } else { 1.0 };
        for triangle in &solid.triangles {
            let [a, b, c] = triangle;
            let Some(normal) = unit_normal(triangle) else {
                continue;
            };
            if normal[2] * outward > -(1.0 - ROUNDING) {
                continue;
            }
            let mut plan = [[a[0], a[1]], [b[0], b[1]], [c[0], c[1]]];
            if cross(sub(*b, *a), sub(*c, *a))[2] < 0.0 {
                plan.swap(1, 2);
            }
            undersides.push(((a[2] + b[2] + c[2]) / 3.0, plan));
        }
    }
    upward_levels(solids)
        .into_iter()
        .map(|(height_mm, level)| {
            // At the same whole millimetre `upward_levels` rounds its levels to.
            let over = undersides
                .iter()
                .filter(|(mean, _)| (mean.round() - height_mm).abs() < 0.5)
                .map(|(_, plan)| *plan)
                .collect::<Vec<_>>();
            let covered = plan_overlap::area_over(&level.triangles, &over, stop)?;
            Some(StandingLevel {
                height_mm,
                area: level.area,
                free_area: level.area - covered,
            })
        })
        .collect()
}
