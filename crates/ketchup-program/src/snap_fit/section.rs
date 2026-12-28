//! The section of a tongue, taken from the solid of its part, and its bending.
//! Axis 0 of the section is the direction the tip gives way in, axis 1 runs
//! along the tongue from its root.

use super::{SnapTongue, TongueSize, runs_along};
use crate::material::{KnownTest, leaves};
use crate::model::Part;
use ketchup_analysis::fea_plane::{PlaneBend, PlaneBending, PlaneSection, bend_plane_section};
use ketchup_geometry::linalg::{add, cross, dot, scale, sub};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::cell::Cell;
use std::sync::atomic::AtomicBool;

/// Cells across the thickness of the tongue.
// not a tolerance: the fineness of the grid; 20 gives the control values of
// the independent script within 1 %.
const CELLS_ACROSS: u32 = 20;
/// The body kept under the root and beside the tongue, in thicknesses.
// not a tolerance: past it the body no longer gives way.
const BODY_THICKNESSES: f64 = 3.0;
/// The length of surface the strain is a mean over, in mm.
// not a tolerance: in a sharp corner the strain at a point has no limit.
const MEAN_OVER_MM: f64 = 0.4;
/// The farthest a tongue is measured, in mm.
// not a tolerance: a search range.
const REACH_MM: f64 = 200.0;
/// How much the width may vary along the tongue: the section stands for all of it.
// not a tolerance: the share of the width a plane section may misstate.
const WIDTH_VARIES: f64 = 0.1;

/// One bending, for the movement the program gives.
#[derive(Clone, Copy)]
pub(super) struct Bent {
    pub strain_percent: f64,
    /// For each millimetre of width and each MPa of Young's modulus.
    pub force_per_width_and_modulus: f64,
}

pub(super) struct BentTongue {
    pub size: TongueSize,
    pub joining: Bent,
    pub opening: Bent,
}

/// The solid as the section asks for it; remembers a point that is not known.
struct Solid<'a> {
    test: KnownTest<'a>,
    unknown: Cell<bool>,
}

impl Solid<'_> {
    fn has(&self, at: [f64; 3]) -> bool {
        (self.test)(at).unwrap_or_else(|| {
            self.unknown.set(true);
            true
        })
    }

    /// How far the solid goes on from `inside` in a unit direction.
    fn reach(&self, inside: [f64; 3], towards: [f64; 3], limit: f64) -> f64 {
        leaves(&|at| self.has(at), inside, towards, 0.0, limit)
    }
}

/// The frame of the section in the part.
struct Frame {
    root: [f64; 3],
    bend: [f64; 3],
    along: [f64; 3],
    across: [f64; 3],
}

impl Frame {
    fn at(&self, [bent, along]: [f64; 2]) -> [f64; 3] {
        add(
            self.root,
            add(scale(self.bend, bent), scale(self.along, along)),
        )
    }

    fn of(&self, point: [f64; 3]) -> [f64; 2] {
        let from = sub(point, self.root);
        [dot(from, self.bend), dot(from, self.along)]
    }
}

/// Where the tongue lies in the section, measured on the solid.
struct Measured {
    /// Its two sides along axis 0, half way along it.
    sides: [f64; 2],
    size: TongueSize,
}

fn measure(solid: &Solid<'_>, frame: &Frame, length_mm: f64) -> Result<Measured, String> {
    let half = length_mm / 2.0;
    // The root is given on a surface, so the tongue is on one side of it.
    let start = [CONTACT_FIT_MM, -CONTACT_FIT_MM]
        .map(|step| 2.0 * step)
        .into_iter()
        .find(|&bent| solid.has(frame.at([bent, half])))
        .ok_or("half way from root= to tip= there is no material beside the line between them")?;
    let inside = frame.at([start, half]);
    let back = scale(frame.bend, -1.0);
    let sides = [
        start - solid.reach(inside, back, REACH_MM),
        start + solid.reach(inside, frame.bend, REACH_MM),
    ];
    let thickness_mm = sides[1] - sides[0];
    if thickness_mm * 2.0 > length_mm {
        return Err(format!(
            "the tongue is {thickness_mm:.2} mm thick and only {length_mm:.2} mm long: it does \
             not bend as a strip"
        ));
    }
    let middle = f64::midpoint(sides[0], sides[1]);
    let widths = [thickness_mm, half, length_mm - thickness_mm].map(|along| {
        let inside = frame.at([middle, along]);
        [frame.across, scale(frame.across, -1.0)]
            .map(|towards| solid.reach(inside, towards, REACH_MM))
            .iter()
            .sum::<f64>()
    });
    let width_mm = widths.iter().copied().fold(f64::INFINITY, f64::min);
    let widest = widths.iter().copied().fold(0.0, f64::max);
    if widest - width_mm > WIDTH_VARIES * widest {
        return Err(format!(
            "the tongue is {width_mm:.2} to {widest:.2} mm wide; only one of even width is \
             calculated"
        ));
    }
    Ok(Measured {
        sides,
        size: TongueSize {
            length_mm,
            thickness_mm,
            width_mm,
        },
    })
}

/// The cells over a length, rounded up.
fn cells_over(length_mm: f64, cell_mm: f64) -> Result<u32, String> {
    let least = length_mm / cell_mm - CONTACT_FIT_MM;
    (0..=u32::from(u16::MAX))
        .find(|&count| f64::from(count) >= least)
        .ok_or_else(|| "the tongue is too long for its thickness to be calculated".to_owned())
}

/// Bends the tongue as the program says it is snapped in and opened.
///
/// # Errors
/// Why it cannot be calculated.
pub(super) fn bend_tongue(
    part: &Part,
    tongue: &SnapTongue,
    poisson_ratio: f64,
) -> Result<BentTongue, String> {
    let along = runs_along(tongue).ok_or("root= and tip= do not say which way the tongue runs")?;
    let frame = Frame {
        root: tongue.root_mm,
        bend: tongue.bend,
        along,
        across: cross(along, tongue.bend),
    };
    let solid = Solid {
        test: part.known_solid(),
        unknown: Cell::new(false),
    };
    let not_followed = || {
        "the shape of the part is not followed there (a shell, a swept or lofted body, or a \
         pushed face)"
            .to_owned()
    };
    let tip = frame.of(tongue.tip_mm);
    let measured = measure(&solid, &frame, tip[1]);
    if solid.unknown.get() {
        return Err(not_followed());
    }
    let Measured { sides, size } = measured?;

    let thickness = size.thickness_mm;
    let cell_mm = thickness / f64::from(CELLS_ACROSS);
    let body = BODY_THICKNESSES * thickness;
    let middle = f64::midpoint(sides[0], sides[1]);
    let under = solid
        .reach(frame.at([middle, cell_mm]), scale(along, -1.0), body)
        .max(cell_mm);
    // Cell boundaries lie on the root line and on the side of the tongue.
    let below = cells_over(under, cell_mm)?;
    let above = cells_over(tip[1] + thickness, cell_mm)?;
    let beside = cells_over(body, cell_mm)?;
    let columns = 2 * beside + CELLS_ACROSS;
    let origin_mm = [
        sides[0] - f64::from(beside) * cell_mm,
        -f64::from(below) * cell_mm,
    ];
    let rows = below + above;
    let centre = |axis: usize, index: u32| origin_mm[axis] + (f64::from(index) + 0.5) * cell_mm;
    let solid_cells = (0..columns)
        .flat_map(|column| (0..rows).map(move |row| [column, row]))
        .map(|[column, row]| solid.has(frame.at([centre(0, column), centre(1, row)])))
        .collect::<Vec<_>>();
    if solid.unknown.get() {
        return Err(not_followed());
    }
    let count = |cells: u32| usize::try_from(cells).map_err(|error| error.to_string());
    let section = PlaneSection {
        origin_mm,
        cell_mm,
        cells: [count(columns)?, count(rows)?],
        solid: solid_cells,
    };

    let bend = |force_at_mm: [f64; 2], movement_mm: f64| {
        bend_plane_section(
            &section,
            &PlaneBend {
                poisson_ratio,
                held_to_mm: origin_mm[1] + cell_mm,
                force_at_mm,
                moved_point_mm: tip,
                movement_mm,
            },
            &AtomicBool::new(false),
        )
        .map_err(|error| error.to_string())
    };
    let strained = |bent: &PlaneBending| {
        bent.surface_strain([0.0, size.length_mm - thickness], MEAN_OVER_MM)
            .map(|strain| Bent {
                strain_percent: 100.0 * strain,
                force_per_width_and_modulus: bent.force_per_width_and_modulus,
            })
            .ok_or_else(|| "the tongue does not reach from the root to the tip".to_owned())
    };
    let pressed_at = |force_at_mm: [f64; 2], movement_mm: f64| {
        bend(force_at_mm, movement_mm).and_then(|bent| strained(&bent))
    };
    // Everything grows with the movement, so the same place needs no new solve.
    let (joining, opening) = if tongue.opening_at_mm == tongue.tip_mm {
        let joining = pressed_at(tip, tongue.deflection_mm)?;
        let share = tongue.opening_deflection_mm / tongue.deflection_mm;
        let opening = Bent {
            strain_percent: share * joining.strain_percent,
            force_per_width_and_modulus: share * joining.force_per_width_and_modulus,
        };
        (joining, opening)
    } else {
        let opening_at = frame.of(tongue.opening_at_mm);
        let (joining, opening) = std::thread::scope(|scope| {
            let opening = scope.spawn(|| pressed_at(opening_at, tongue.opening_deflection_mm));
            let joining = pressed_at(tip, tongue.deflection_mm);
            let opening = opening
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (joining, opening)
        });
        (joining?, opening?)
    };
    Ok(BentTongue {
        size,
        joining,
        opening,
    })
}
