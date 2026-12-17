//! Mechanism checks B2: the contents of a container from its own hollow and a bulk
//! solid of the mechanism catalogue, or a refusal that says why, with no partial result.

use super::program_access::apply_source;
use super::*;
use ketchup_application::contents::{
    Contents, ContentsError, ContentsReason, ContentsRequest, FillLevel, PressureMethod,
    WallSurface, contents,
};
use ketchup_application::gravity_loads::STANDARD_GRAVITY_M_S2;
use ketchup_model::document::InstancePath;
use ketchup_model::mechanism_catalogue::MechanismCatalogue;

/// A square steel hopper flaring 1 in 2 (tan β = 0.5): a 5 mm floor and walls 5 mm
/// thick across, its hollow 300 × 300 mm at the floor (z = 5), 1240 × 1240 mm at
/// the rim (z = 945), 940 mm deep.
const HOPPER: &str = "def square(half):\n    return [(-half, -half), (half, -half), (half, half), (-half, half)]\n\
    h = loft(\"násypka\", sections = [(square(152.5), 0), (square(625), 945)], material = \"steel\")\n\
    t = loft(\"vnútro\", sections = [(square(150), 5), (square(625), 955)], tool = True)\n\
    subtract(h, t)\n";

/// A straight-walled steel bin, its hollow 1000 × 750 mm and 800 mm deep over a 5 mm floor.
const BIN: &str = "b = box(\"zásobník\", (1008, 758, 805), material = \"steel\")\n\
    i = box(\"dutina\", (1000, 750, 801), at = (4, 4, 5), tool = True)\n\
    subtract(b, i)\n";

fn filled(
    source: &str,
    container: &str,
    request: (&str, FillLevel, WallSurface),
) -> Result<Contents, ContentsError> {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(&mut app, apply_source(source), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    app.wait_for_program_evaluation();
    let snapshot = app.document.current();
    let path: InstancePath = snapshot
        .scene_query()
        .into_iter()
        .find(|occurrence| occurrence.occurrence_name == container)
        .unwrap_or_else(|| panic!("{container} is a part"))
        .instance_path;
    let exact = app.exact_results_for_snapshot(&snapshot);
    let (material, fill, wall) = request;
    contents(
        &snapshot,
        exact,
        &MechanismCatalogue::standard().unwrap(),
        &ContentsRequest {
            container: &path,
            material,
            fill,
            wall,
        },
    )
}

fn close(actual: f64, expected: f64, relative: f64) -> bool {
    (actual - expected).abs() <= relative * expected.abs().max(1.0)
}

/// Sand of EN 1991-4 Table E.1: upper unit weight 16 kN/m³, so 16000 / g kg/m³.
#[test]
fn a_hopper_full_of_sand_holds_about_a_tonne() {
    let full = filled(
        HOPPER,
        "násypka",
        ("Sand", FillLevel::Brim, WallSurface::Smooth),
    )
    .unwrap_or_else(|error| panic!("{error}"));

    // By hand: half-width a = 150 + s/2 over s = 0..940 above the floor at z = 5.
    let (b, k, depth) = (150.0_f64, 0.5_f64, 940.0_f64);
    let top = b + k * depth;
    let volume_mm3 = 4.0 * (top.powi(3) - b.powi(3)) / (3.0 * k);
    let first_moment = 4.0
        * (b * b * depth.powi(2) / 2.0
            + 2.0 * b * k * depth.powi(3) / 3.0
            + k * k * depth.powi(4) / 4.0);
    let centre_z = 5.0 + first_moment / volume_mm3;
    let density = 16_000.0 / STANDARD_GRAVITY_M_S2;
    let mass_kg = density * volume_mm3 * 1.0e-9;
    assert!(close(volume_mm3, 626_541_333.3, 1.0e-9));
    assert!(
        close(full.volume_m3, volume_mm3 * 1.0e-9, 1.0e-6),
        "{full:?}"
    );
    assert!(close(full.density_kg_m3, density, 1.0e-12), "{full:?}");
    assert!(close(full.mass_kg, mass_kg, 1.0e-6), "{full:?}");
    assert!(
        (1000.0..1050.0).contains(&full.mass_kg),
        "about a tonne: {full:?}"
    );
    assert!(close(full.fill_height_mm, depth, 1.0e-9), "{full:?}");
    assert!(full.centre_mm[0].abs() < 1.0e-6 && full.centre_mm[1].abs() < 1.0e-6);
    assert!(close(full.centre_mm[2], centre_z, 1.0e-6), "{full:?}");
    assert!(!full.closed);
    let weight = full.weight();
    assert!(close(
        weight.force_n[2],
        -mass_kg * STANDARD_GRAVITY_M_S2,
        1.0e-6
    ));
    assert_eq!(weight.name, "contents of násypka");

    // Hopper walls: F_f = 1 − 0.2 / (1 + tan β / μ_h), μ_h = 0.48 / 1.16 on a
    // smooth (D2) wall, normal pressure F_f · γ · z at the floor.
    let mu = 0.48 / 1.16;
    let ratio = 1.0 - 0.2 / (1.0 + 0.5 / mu);
    let PressureMethod::Hopper {
        slope_from_vertical_deg,
        pressure_ratio,
        ..
    } = full.wall_pressure.method
    else {
        panic!("flaring walls are a hopper: {full:?}");
    };
    assert!(
        close(slope_from_vertical_deg, 0.5_f64.atan().to_degrees(), 1.0e-6),
        "{full:?}"
    );
    assert!(close(pressure_ratio, ratio, 1.0e-6), "{full:?}");
    assert!(
        close(full.wall_pressure.max_kpa, ratio * 16.0 * 0.94, 1.0e-6),
        "{full:?}"
    );

    let report = full.report();
    for shown in [
        "0.627 m³",
        "1631.5 kg/m³",
        "16 kN/m³",
        "EN 1991-4",
        "Table E.1",
        "simplified",
    ] {
        assert!(report.contains(shown), "{shown} in {report}");
    }
}

/// Straight walls are a silo: Janssen, EN 1991-4 (5.1)-(5.6), here half full of wheat.
#[test]
fn a_bin_half_full_of_wheat_presses_on_its_walls_after_janssen() {
    let half = filled(
        BIN,
        "zásobník",
        (
            "wheat",
            FillLevel::Height { mm: 400.0 },
            WallSurface::Slippery,
        ),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let density = 9_000.0 / STANDARD_GRAVITY_M_S2;
    assert!(close(half.volume_m3, 0.3, 1.0e-9), "{half:?}");
    assert!(close(half.mass_kg, 0.3 * density, 1.0e-9), "{half:?}");
    for (got, want) in half.centre_mm.iter().zip([504.0, 379.0, 205.0]) {
        assert!(close(*got, want, 1.0e-9), "{half:?}");
    }
    assert_eq!(half.material, "Wheat");

    // A/U = 1000 · 750 / 3500 mm, K = 0.54 · 1.11, μ = 0.24 / 1.16 on a D1 wall.
    let (radius, k, mu) = (750_000.0_f64 / 3500.0, 0.54_f64 * 1.11, 0.24_f64 / 1.16);
    let z0_m = radius / (k * mu) * 1.0e-3;
    let pressure = 9.0 * k * z0_m * (1.0 - (-0.4 / z0_m).exp());
    let PressureMethod::Janssen {
        hydraulic_radius_mm,
        ..
    } = half.wall_pressure.method
    else {
        panic!("vertical walls are a silo: {half:?}");
    };
    assert!(close(hydraulic_radius_mm, radius, 1.0e-9));
    assert!(
        close(half.wall_pressure.max_kpa, pressure, 1.0e-9),
        "{half:?}"
    );
}

/// A hopper with an outlet through its floor, no or an unknown solid and a fill
/// above the brim stop the check with the list of every reason, not just the first.
#[test]
fn an_open_bottom_a_missing_solid_or_an_overfill_stops_the_check_with_every_reason() {
    let outlet = format!(
        "{HOPPER}o = box(\"výpust\", (100, 100, 20), at = (-50, -50, -5), tool = True)\nsubtract(h, o)\n"
    );
    let error = filled(
        &outlet,
        "násypka",
        ("Sand", FillLevel::Brim, WallSurface::Smooth),
    )
    .expect_err("the sand runs out of the outlet");
    assert!(
        matches!(error.reasons[..], [ContentsReason::OpenBelow { .. }]),
        "{error}"
    );
    let message = error.to_string();
    assert!(
        message.contains("\"násypka\" is not closed from below"),
        "{message}"
    );

    // No solid chosen and no floor: both reasons, in that order.
    let error = filled(
        &outlet,
        "násypka",
        ("", FillLevel::Brim, WallSurface::Smooth),
    )
    .expect_err("nothing to fill with and no floor");
    assert!(
        matches!(
            error.reasons[..],
            [
                ContentsReason::NoMaterial { .. },
                ContentsReason::OpenBelow { .. }
            ]
        ),
        "{error}"
    );
    let message = error.to_string();
    assert!(message.contains("no bulk material is chosen"), "{message}");
    assert!(message.contains("Sand"), "{message}");
    assert!(message.contains("not closed from below"), "{message}");

    let error = filled(
        BIN,
        "zásobník",
        ("Soil", FillLevel::Brim, WallSurface::Rough),
    )
    .expect_err("soil is not in the catalogue");
    assert_eq!(error.reasons.len(), 1, "{error}");
    let message = error.to_string();
    assert!(message.contains("no bulk material \"Soil\""), "{message}");
    assert!(message.contains("Sand"), "{message}");

    let error = filled(
        BIN,
        "zásobník",
        ("Sand", FillLevel::Height { mm: 900.0 }, WallSurface::Rough),
    )
    .expect_err("900 mm does not fit 800 mm");
    assert!(
        error.to_string().contains("whose hollow is 800.0 mm deep"),
        "{error}"
    );
}
