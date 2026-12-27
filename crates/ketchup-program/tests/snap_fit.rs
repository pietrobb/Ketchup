use ketchup_program::snap_fit::{PrintedStrength, SnapFitRules};

/// Modulus and strength in MPa and elongation at break in percent, along the
/// layers and across them, as the data sheets print them, and the strain in
/// percent one joining may use: half the elongation, or strength / modulus.
const DATA_SHEETS: [(&str, [f64; 3], f64, [f64; 3], f64); 4] = [
    (
        "ASA",
        [2450.0, 37.0, 9.2],
        1.510,
        [2120.0, 31.0, 4.6],
        1.462,
    ),
    ("PC", [2110.0, 62.0, 3.8], 1.9, [1450.0, 56.0, 2.1], 1.05),
    ("PC-FR", [1670.0, 60.0, 2.4], 1.2, [1450.0, 21.0, 1.5], 0.75),
    (
        "PETG HF",
        [1810.0, 34.0, 8.6],
        1.878,
        [1540.0, 23.0, 5.1],
        1.494,
    ),
];

#[test]
fn every_plastic_has_the_values_of_its_data_sheet_in_both_directions() {
    let rules = SnapFitRules::library().unwrap();
    let names: Vec<_> = rules.plastics.keys().map(String::as_str).collect();
    assert_eq!(names, DATA_SHEETS.map(|(name, ..)| name));
    for (name, xy, xy_once, z, z_once) in DATA_SHEETS {
        let plastic = &rules.plastics[name];
        assert!(plastic.source.contains("https://"), "{name}");
        for (given, sheet, once) in [(&plastic.xy, xy, xy_once), (&plastic.z, z, z_once)] {
            let [
                elastic_modulus_n_mm2,
                tensile_strength_n_mm2,
                elongation_at_break_percent,
            ] = sheet;
            assert_eq!(
                *given,
                PrintedStrength {
                    elastic_modulus_n_mm2,
                    tensile_strength_n_mm2,
                    elongation_at_break_percent,
                },
                "{name}"
            );
            let allowed = rules.allowed_strain_percent(given, false);
            assert!((allowed - once).abs() < 0.001, "{name}: {allowed}");
            let repeated = rules.allowed_strain_percent(given, true);
            assert!((repeated - 0.6 * once).abs() < 0.001, "{name}: {repeated}");
        }
    }
}
