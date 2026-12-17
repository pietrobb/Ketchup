//! The mechanism catalogue: chains, belts, wheels, bearing units, springs and bulk
//! solids, every entry with the document and page its values were read from.

use ketchup_model::mechanism_catalogue::{CatalogueError, MechanismCatalogue};

fn standard() -> MechanismCatalogue {
    MechanismCatalogue::standard().unwrap()
}

/// The shipped library JSON with `from` replaced by `to` once.
fn edited(from: &str, to: &str) -> Result<MechanismCatalogue, CatalogueError> {
    let json = include_str!("../library/mechanism-catalogue.json");
    assert!(json.contains(from), "the library has no {from:?}");
    MechanismCatalogue::from_json(&json.replacen(from, to, 1))
}

#[test]
fn every_entry_names_a_listed_document_and_the_page_it_was_read_from() {
    let catalogue = standard();
    let cited = catalogue.citations();
    assert!(cited.len() >= 40, "{}", cited.len());
    for (category, designation, source) in cited {
        let document = catalogue
            .document(&source.document)
            .unwrap_or_else(|| panic!("{category} {designation}: {source:?}"));
        assert!(!document.publisher.trim().is_empty(), "{document:?}");
        assert!(!document.title.trim().is_empty(), "{document:?}");
        assert!(document.url.starts_with("https://"), "{document:?}");
        assert!(!source.page.trim().is_empty(), "{category} {designation}");
    }
}

#[test]
fn a_designation_is_found_in_any_letter_case_and_spacing() {
    let catalogue = standard();
    let chain = catalogue.roller_chain("08b-1").unwrap();
    assert_eq!(chain.designation, "08B-1");
    assert!((chain.pitch_mm - 12.7).abs() < 1e-9);
    assert!((chain.tensile_strength_n - 18_000.0).abs() < 1e-9);

    let unit = catalogue.bearing_unit("ucp205").unwrap();
    assert_eq!(unit.designation, "UCP 205");
    assert!((unit.dynamic_load_rating_n - 14_000.0).abs() < 1e-9);
    assert!((unit.static_load_rating_n - 7_800.0).abs() < 1e-9);
    let series = catalogue.series_of(unit).unwrap();
    assert!((series.permissible_tilt_deg - 2.0).abs() < 1e-9);
    assert!((series.static_axial_factor - 0.5).abs() < 1e-9);

    assert!((catalogue.v_belt("spa").unwrap().top_width_mm - 12.7).abs() < 1e-9);
    assert!((catalogue.toothed_belt("8M").unwrap().pitch_mm - 8.0).abs() < 1e-9);
    let wheel = catalogue.wheel("P 265/20-75R").unwrap();
    assert!((wheel.load_capacity_kg - 250.0).abs() < 1e-9);
    let spring = catalogue.compression_spring("d-289").unwrap();
    assert!((spring.rate_n_per_mm - 2.196).abs() < 1e-9);
    let sand = catalogue.bulk_material("Sand").unwrap();
    assert!((sand.angle_of_repose_deg - 39.0).abs() < 1e-9);
    assert!((sand.wall_friction.d2 - 0.48).abs() < 1e-9);
    assert!((sand.wall_friction_factor - 1.16).abs() < 1e-9);
    assert!((sand.lateral_pressure_ratio.upper() - 0.45 * 1.11).abs() < 1e-9);

    assert!(catalogue.roller_chain("16B-1").is_none());
    assert!(catalogue.bearing_unit("").is_none());
}

#[test]
fn the_catalogue_covers_the_sizes_the_mechanism_checks_need() {
    let catalogue = standard();
    for chain in ["06B-1", "08B-1", "10B-1", "12B-1"] {
        assert!(catalogue.roller_chain(chain).is_some(), "{chain}");
    }
    for size in 204..=210 {
        for housing in ["UCP", "UCF"] {
            let designation = format!("{housing} {size}");
            assert!(
                catalogue.bearing_unit(&designation).is_some(),
                "{designation}"
            );
        }
    }
    for material in ["Sand", "Aggregate", "Wheat"] {
        assert!(catalogue.bulk_material(material).is_some(), "{material}");
    }
    assert!(catalogue.v_belts.len() >= 2);
    assert!(catalogue.toothed_belts.len() >= 2);
    assert!(catalogue.wheels.len() >= 2);
    assert!(catalogue.compression_springs.len() >= 2);
}

#[test]
fn an_entry_without_a_source_or_page_is_refused() {
    assert!(matches!(
        edited(
            r#""designation": "06B-1", "source": {"document": "skf-chains", "page": "38, Table 1"},"#,
            r#""designation": "06B-1","#
        ),
        Err(CatalogueError::Json { .. })
    ));
    assert_eq!(
        edited(r#""document": "skf-chains""#, r#""document": "renold""#).unwrap_err(),
        CatalogueError::UnknownDocument {
            category: "roller chain",
            designation: "06B-1".to_owned(),
            document: "renold".to_owned(),
        }
    );
    let error = edited(r#""page": "38, Table 1""#, r#""page": " ""#).unwrap_err();
    assert_eq!(
        error,
        CatalogueError::NoPage {
            category: "roller chain",
            designation: "06B-1".to_owned(),
        }
    );
    assert!(error.to_string().contains("page"), "{error}");
}

#[test]
fn values_out_of_their_physical_range_are_refused() {
    let implausible = |from: &str, to: &str, designation: &str| match edited(from, to).unwrap_err()
    {
        CatalogueError::Implausible {
            designation: found,
            reason,
            ..
        } => {
            assert_eq!(found, designation, "{reason}");
            reason
        }
        other => panic!("{other:?}"),
    };
    implausible(r#""pitch_mm": 9.525"#, r#""pitch_mm": 0"#, "06B-1");
    implausible(r#""pitch_mm": 9.525"#, r#""pitch_mm": 6.0"#, "06B-1");
    let reason = implausible(
        r#""static_load_rating_n": 6700"#,
        r#""static_load_rating_n": 20000"#,
        "UCP 204",
    );
    assert!(reason.contains("C0"), "{reason}");
    let reason = implausible(
        r#""max_force_n": 409.743"#,
        r#""max_force_n": 600"#,
        "D-288ZB",
    );
    assert!(reason.contains("rate"), "{reason}");
    implausible(
        r#""angle_of_repose_deg": 39"#,
        r#""angle_of_repose_deg": 95"#,
        "Sand",
    );
    implausible(r#""upper": 16.0"#, r#""upper": 13.0"#, "Sand");
    implausible(
        r#""load_capacity_kg": 75"#,
        r#""load_capacity_kg": -75"#,
        "P 200/20-48R",
    );
    implausible(
        r#""tooth_height_mm": 1.2"#,
        r#""tooth_height_mm": 2.4"#,
        "3M",
    );
}

#[test]
fn a_designation_listed_twice_or_a_unit_of_an_unknown_series_is_refused() {
    assert_eq!(
        edited(r#""designation": "08B-1""#, r#""designation": "06b-1""#).unwrap_err(),
        CatalogueError::Duplicate {
            category: "roller chain",
            designation: "06b-1".to_owned(),
        }
    );
    assert_eq!(
        edited(r#""series": "UC 2""#, r#""series": "UC 3""#).unwrap_err(),
        CatalogueError::UnknownSeries {
            designation: "UCP 204".to_owned(),
            series: "UC 3".to_owned(),
        }
    );
    assert_eq!(
        MechanismCatalogue::from_json(r#"{"schema": "ketchup.mechanism-catalogue.v0"}"#)
            .unwrap_err(),
        CatalogueError::Schema {
            found: "ketchup.mechanism-catalogue.v0".to_owned()
        }
    );
}
