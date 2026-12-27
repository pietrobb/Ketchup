//! Bending of a strip that grows from a wall, against the cantilever formula
//! and against an independent finite-element script (Python, scipy) that was
//! run on the same strips.

use ketchup_analysis::fea_plane::{
    PlaneBend, PlaneBending, PlaneError, PlaneSection, bend_plane_section,
};
use std::sync::atomic::AtomicBool;

const WALL_MM: [f64; 2] = [-3.0, 5.0];
const WALL_DEPTH_MM: f64 = 3.0;

/// A strip of `length` on a wall, straight on the side it is pushed at and
/// tapered from the other side, with chamfered corners at its root.
#[derive(Clone, Copy)]
struct Strip {
    length: f64,
    root: f64,
    tip: f64,
    chamfer: f64,
}

impl Strip {
    fn contains(&self, [x, y]: [f64; 2]) -> bool {
        if y < 0.0 {
            return true;
        }
        let taper = (y / self.length).min(1.0);
        let thickness = self.root + taper * (self.tip - self.root);
        let corner = (self.chamfer - y).max(0.0);
        (x > 0.0 && x < thickness) || (corner > 0.0 && x > -corner && x < self.root + corner)
    }

    fn section(&self, cell_mm: f64) -> PlaneSection {
        let sizes = [WALL_MM[1] - WALL_MM[0], WALL_DEPTH_MM + self.length + 1.0];
        let cells = sizes.map(|size| (size / cell_mm).round() as usize);
        let origin_mm = [WALL_MM[0], -WALL_DEPTH_MM];
        let solid = (0..cells[0])
            .flat_map(|column| (0..cells[1]).map(move |row| [column, row]))
            .map(|cell| {
                self.contains(std::array::from_fn(|axis| {
                    origin_mm[axis] + (cell[axis] as f64 + 0.5) * cell_mm
                }))
            })
            .collect();
        PlaneSection {
            origin_mm,
            cell_mm,
            cells,
            solid,
        }
    }

    fn bent(&self, cell_mm: f64, movement_mm: f64, force_at: f64) -> PlaneBending {
        bend_plane_section(
            &self.section(cell_mm),
            &PlaneBend {
                poisson_ratio: 0.38,
                held_to_mm: -WALL_DEPTH_MM,
                force_at_mm: [0.0, force_at],
                moved_point_mm: [0.0, self.length],
                movement_mm: -movement_mm,
            },
            &AtomicBool::new(false),
        )
        .expect("the strip is held and bends")
    }

    fn strain_percent(&self, cell_mm: f64, movement_mm: f64, force_at: f64) -> f64 {
        100.0
            * self
                .bent(cell_mm, movement_mm, force_at)
                .surface_strain([0.0, self.length - 1.0], 0.4)
                .expect("the strip is longer than the averaged length")
    }
}

fn assert_near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual / expected - 1.0).abs() <= relative,
        "{actual} is not within {relative} of {expected}"
    );
}

#[test]
fn a_long_strip_bends_as_the_cantilever_formula_says() {
    let strip = Strip {
        length: 30.0,
        root: 1.0,
        tip: 1.0,
        chamfer: 0.0,
    };
    let bent = strip.bent(0.1, 1.0, 30.0);
    // Well away from the root corner the force bends it by 6 F (L - y) / t².
    let strain = bent
        .surface_strain([10.0, 10.4], 0.1)
        .expect("the strip crosses these rows");
    let force = bent.force_per_width_and_modulus;
    assert_near(strain, 6.0 * force * (30.0 - 10.05), 0.01);
    // At the root the wall gives a little, so the formula is the upper side.
    assert_near(
        bent.surface_strain([0.0, 29.0], 0.4).expect("a strip"),
        1.5 / 30.0_f64.powi(2),
        0.03,
    );
    let formula = 3.0 * (1.0 / 12.0) / 30.0_f64.powi(3);
    assert_near(force, formula, 0.05);
}

#[test]
fn short_strips_agree_with_the_independent_script() {
    let short = Strip {
        length: 9.6,
        root: 1.0,
        tip: 1.0,
        chamfer: 0.0,
    };
    let long = Strip {
        length: 14.6,
        root: 1.0,
        tip: 0.8,
        chamfer: 0.4,
    };
    let bent = short.bent(0.05, 0.7, 9.6);
    let strain = bent.surface_strain([0.0, 8.6], 0.4).expect("a strip");
    assert_near(100.0 * strain, 1.061, 0.01);
    assert_near(bent.force_per_width_and_modulus, 1.7406e-4, 0.01);
    // Prying near the root bends it far more for the same movement of the tip.
    assert_near(short.strain_percent(0.05, 0.7, 5.0), 1.513, 0.01);
    assert_near(long.strain_percent(0.05, 0.7, 14.6), 0.430, 0.02);
}

#[test]
fn a_wall_beside_the_strip_is_not_taken_for_the_strip() {
    let strip = Strip {
        length: 9.6,
        root: 1.0,
        tip: 1.0,
        chamfer: 0.0,
    };
    let bend = PlaneBend {
        poisson_ratio: 0.38,
        held_to_mm: -WALL_DEPTH_MM,
        force_at_mm: [0.0, 9.6],
        moved_point_mm: [0.0, 9.6],
        movement_mm: -0.7,
    };
    let mut section = strip.section(0.1);
    let free = bend_plane_section(&section, &bend, &AtomicBool::new(false)).expect("it bends");
    // A thick wall two millimetres away, joined only through the base.
    for column in 60..80 {
        for row in 0..section.cells[1] {
            section.solid[column * section.cells[1] + row] = true;
        }
    }
    let beside = bend_plane_section(&section, &bend, &AtomicBool::new(false)).expect("it bends");
    let strain = |bent: &PlaneBending| bent.surface_strain([0.0, 8.6], 0.4).expect("a strip");
    assert_near(strain(&beside), strain(&free), 0.02);
}

#[test]
fn a_strip_that_is_not_held_or_not_there_is_refused() {
    let strip = Strip {
        length: 9.6,
        root: 1.0,
        tip: 1.0,
        chamfer: 0.0,
    };
    let bend = PlaneBend {
        poisson_ratio: 0.38,
        held_to_mm: -WALL_DEPTH_MM,
        force_at_mm: [0.0, 9.6],
        moved_point_mm: [0.0, 9.6],
        movement_mm: -0.7,
    };
    let mut section = strip.section(0.1);
    let refused = |section: &PlaneSection, bend: &PlaneBend| {
        bend_plane_section(section, bend, &AtomicBool::new(false)).expect_err("refused")
    };
    let off = PlaneBend {
        force_at_mm: [3.0, 9.6],
        ..bend
    };
    assert_eq!(refused(&section, &off), PlaneError::PointOutsideMaterial);
    // Cut through the strip two millimetres above its root.
    for column in 0..section.cells[0] {
        section.solid[column * section.cells[1] + 50] = false;
    }
    assert_eq!(refused(&section, &bend), PlaneError::NotHeld);
}
