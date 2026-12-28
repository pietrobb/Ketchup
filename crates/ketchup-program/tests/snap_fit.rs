//! snap_fit(): the plastics against their data sheets, and tongues of real
//! parts against the control values of an independent script (Python, scipy)
//! and against the cantilever formula.
use ketchup_program::snap_fit::{
    LayerDirection, PrintedStrength, SNAP_FIT_FAILED, SNAP_FIT_NOT_EVALUATED, SnapCheck,
    SnapFitRules, SnapStatus,
};
use ketchup_program::{LOOP_OVERWRITES_VARIABLE, Report, WorkshopVerdict, run};
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("snap.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn error(source: &str) -> String {
    match run("snap.star", source, &BTreeMap::new()) {
        Ok(_) => panic!("snap_fit() was accepted:\n{source}"),
        Err(error) => format!("{error:#}"),
    }
}

fn only(report: &Report) -> &SnapCheck {
    assert_eq!(report.snap_fit.tongues.len(), 1, "{:#?}", report.snap_fit);
    &report.snap_fit.tongues[0]
}

/// A body with a tongue 9.6 mm to its tip, 1 mm thick and 8 mm wide, away from
/// the origin.
const SHORT: &str = r#"
clip = extrude("clip", profile = [(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)],
               distance = 8, at = (100, 50, 30), material = "PC-FR (white)", grounded = True)
"#;
/// The marks of the short tongue, without the direction it is printed in.
const MARKS: &str =
    "root = (100, 50, 34), tip = (100, 59.6, 34), bend = (1, 0, 0), deflection = 0.7";

fn short(more: &str) -> String {
    format!("{SHORT}snap_fit(\"lid\", clip, {MARKS}{more})\n")
}

fn assert_near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual / expected - 1.0).abs() <= relative,
        "{actual} is not within {relative} of {expected}"
    );
}

type Sheet = (&'static str, [f64; 3], f64, [f64; 3], f64);

/// Modulus and strength in MPa and elongation at break in percent, along the
/// layers and across them, as the data sheets print them, and the strain in
/// percent one joining may use: half the elongation, or strength / modulus.
const DATA_SHEETS: [Sheet; 4] = [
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

#[test]
fn a_tongue_of_a_part_has_the_strain_and_force_of_the_control_script() {
    let report = report(&short(
        ", opening_at = (100, 55, 34), repeated = False, layers = (0, 1, 0)",
    ));
    let check = only(&report);
    assert_near(check.joining_strain_percent.unwrap(), 1.061, 0.01);
    // Prying near the root bends it far more for the same movement of the tip.
    assert_near(check.opening_strain_percent.unwrap(), 1.513, 0.01);
    let size = check.size.unwrap();
    assert_near(size.length_mm, 9.6, 1.0e-6);
    assert_near(size.thickness_mm, 1.0, 1.0e-4);
    assert_near(size.width_mm, 8.0, 1.0e-4);
    assert_eq!(check.direction, Some(LayerDirection::Z));

    let row = |plastic: &str| {
        check
            .plastics
            .iter()
            .find(|row| row.plastic == plastic)
            .unwrap()
    };
    assert_eq!(check.plastics.len(), 4);
    let own = row("PC-FR");
    // Allowed 0.75 %, broken at 1.5 %.
    assert_eq!(own.joining.status, SnapStatus::Fail);
    assert_eq!(own.opening.status, SnapStatus::Breaks);
    assert_near(own.joining.force_n, 1.7406e-4 * 8.0 * 1450.0, 0.01);
    assert_near(own.joining.margin, 0.75 / 1.061, 0.01);
    // PETG HF takes 1.494 %: enough to snap in, not to be pried open.
    assert_eq!(row("PETG HF").joining.status, SnapStatus::Pass);
    assert_eq!(row("PETG HF").opening.status, SnapStatus::Fail);

    assert_eq!(check.status, SnapStatus::Breaks);
    let issue = report
        .issues
        .iter()
        .find(|issue| issue.kind == SNAP_FIT_FAILED)
        .unwrap();
    assert!(issue.message.contains("opening breaks it"), "{issue:?}");
    assert!(issue.message.contains("an estimate"), "{issue:?}");
    assert_eq!(report.exit_code(), 1);
}

#[test]
fn a_tapered_tongue_with_chamfered_corners_agrees_with_the_control_script() {
    let source = r#"
clip = extrude("clip", profile = [(-20, -10), (20, -10), (20, 0), (1.4, 0), (0.989, 0.4), (0.8, 14.6), (0.8, 15.6),
                                  (0, 15.6), (0, 0.4), (-0.4, 0), (-20, 0)],
               distance = 8, material = "PC", grounded = True)
snap_fit("lid", clip, root = (0, 0, 4), tip = (0, 14.6, 4), bend = (-1, 0, 0), deflection = 0.7, layers = (0, 0, 1))
"#;
    let report = report(source);
    let check = only(&report);
    assert_near(check.joining_strain_percent.unwrap(), 0.430, 0.02);
    // Opened as far at the tip, when the program says nothing else.
    assert_eq!(check.joining_strain_percent, check.opening_strain_percent);
    assert_eq!(check.direction, Some(LayerDirection::Xy));
    assert!(check.repeated);
    assert_eq!(check.status, SnapStatus::Pass, "{check:#?}");
    assert_eq!(report.exit_code(), 0, "{:#?}", report.issues);
}

#[test]
fn a_long_tongue_joined_to_a_box_bends_as_the_cantilever_formula_says() {
    let source = r#"
base = box("base", (40, 20, 10), material = "ASA", grounded = True)
clip = union(base, box("strip", (8, 1, 32), at = (16, 10, 9), tool = True))
snap_fit("lid", clip, root = (20, 10, 10), tip = (20, 10, 40), bend = (0, 1, 0), deflection = 1, layers = (1, 0, 0))
"#;
    let report = report(source);
    let check = only(&report);
    // 1.5 t δ / L²; the body gives a little, so the formula is the upper side.
    assert_near(
        check.joining_strain_percent.unwrap(),
        100.0 * 1.5 / 30.0_f64.powi(2),
        0.04,
    );
    assert_near(check.size.unwrap().width_mm, 8.0, 1.0e-4);
}

/// The one tongue is not evaluated, for the reason named, and says so.
fn assert_not_evaluated(source: &str, reason: &str) {
    let report = report(source);
    let check = only(&report);
    assert_eq!(check.status, SnapStatus::NotEvaluated, "{check:#?}");
    let issue = report
        .issues
        .iter()
        .find(|issue| issue.kind == SNAP_FIT_NOT_EVALUATED)
        .unwrap();
    assert!(issue.message.contains(reason), "{issue:?}");
    assert_eq!(report.exit_code(), 3);
}

#[test]
fn what_is_not_known_is_not_evaluated_and_never_passes() {
    assert_not_evaluated(&short(""), "no layers=");
    assert_not_evaluated(&short(", layers = (0, 1, 1)"), "aslant");
    let along = ", layers = (0, 1, 0)";
    assert_not_evaluated(
        &short(along).replace("PC-FR (white)", "PLA"),
        "no values for \"PLA\"",
    );
    assert_not_evaluated(
        &short(along).replace(", material = \"PC-FR (white)\"", ""),
        "no material",
    );
    // Marked beside the tongue, there is nothing to bend.
    assert_not_evaluated(
        &short(along).replace(
            "(100, 50, 34), tip = (100, 59.6",
            "(105, 50, 34), tip = (105, 59.6",
        ),
        "there is no material",
    );
}

/// The example the library gives an AI holds, and the short summary of the
/// command line says why a tongue ends it with 1 or 3.
#[test]
fn the_library_example_holds_and_the_summary_names_the_tongues_that_do_not() {
    let topic = ketchup_program::PRELUDE
        .split("#@topic ")
        .find(|topic| topic.starts_with("snap_fit:"))
        .unwrap();
    let (_, example) = topic.split_once("#   Example:\n").unwrap();
    let example: String = example
        .lines()
        .map_while(|line| line.strip_prefix("#     "))
        .flat_map(|line| [line, "\n"])
        .collect();
    let example = example.replace("material =", "grounded = True, material =");

    let directory = std::env::temp_dir().join(format!("ketchup-snap-fit-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("clip.star");
    for (source, code, verdict, fail, open) in [
        (example.clone(), 0, "pass", vec![], vec![]),
        (
            short(", layers = (0, 1, 0)"),
            1,
            "fail",
            vec!["lid"],
            vec![],
        ),
        (short(""), 3, "not_evaluated", vec![], vec!["lid"]),
    ] {
        std::fs::write(&file, &source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
            .arg("check")
            .arg(&file)
            .arg("--summary")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{source}{output:?}");
        let summary: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            summary["snap_fit"],
            serde_json::json!({
                "verdict": verdict,
                "estimate": true,
                "checked": 1,
                "fail": fail,
                "not_evaluated": open,
            }),
            "{summary:#}"
        );
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_tongue_that_cannot_be_meant_is_refused() {
    let marked = |from: &str, to: &str| error(&short("").replace(from, to));
    assert!(marked("deflection = 0.7", "deflection = 0").contains("must be positive"));
    assert!(marked("bend = (1, 0, 0)", "bend = (0, 1, 0)").contains("further along the tongue"));
    assert!(marked("bend = (1, 0, 0)", "bend = (0, 0, 0)").contains("must not be zero"));
    let twice = format!("{}snap_fit(\"lid\", clip, {MARKS})\n", short(""));
    assert!(error(&twice).contains("checked already"));
}

/// A tongue, the machining and a loop are judged beside each other: none hides
/// what another found, before the exact check or after it. A printed part needs
/// a workshop() of its own beside that of the boards, or it stays unverified.
#[test]
fn a_tongue_the_workshop_and_a_loop_each_keep_their_verdict() {
    let open = short("");
    let holds = short(", repeated = False, layers = (0, 0, 1)");
    let shop = |limits: &str, tongue: &str| {
        format!(
            "workshop(drills = [(5, 40)], materials = \"board\"{limits})\nworkshop(cutters = [(1, 40)], corner_radius = 1, min_wall = 0.5, materials = \"PC-FR (white)\")\n{tongue}Y = 0\nfor i in range(2):\n    Y = 10 * i\nplate = box(\"plate\", (200, 100, 18), at = (300, Y, 0), material = \"board\")\nhole(plate, \"z+\", at = (50, 50), diameter = 5, depth = 14)\n"
        )
    };
    let missed = shop(", min_wall = 4", &open).replace("diameter = 5", "diameter = 6");
    for (source, workshop, tongue_open, code) in [
        (
            shop(", min_wall = 4", &holds),
            WorkshopVerdict::Pass,
            false,
            0,
        ),
        (
            shop(", min_wall = 4", &open),
            WorkshopVerdict::Pass,
            true,
            3,
        ),
        (shop("", &holds), WorkshopVerdict::NotVerified, false, 3),
        (missed, WorkshopVerdict::Fail, true, 1),
    ] {
        let evaluated = ketchup_program::evaluate("snap.star", &source, &BTreeMap::new()).unwrap();
        let whole = ketchup_program::report(&evaluated);
        let mut refined = ketchup_program::report_before_exact(&evaluated);
        refined.apply_refined(ketchup_program::refine(
            &evaluated.model,
            &Default::default(),
        ));
        for report in [&whole, &refined] {
            let told = |kind: &str| report.issues.iter().any(|issue| issue.kind == kind);
            assert_eq!(report.workshop(), workshop, "{source}{:#?}", report.bom);
            assert_eq!(told(SNAP_FIT_NOT_EVALUATED), tongue_open, "{source}");
            assert!(
                told(LOOP_OVERWRITES_VARIABLE),
                "{source}{:#?}",
                report.issues
            );
            assert_eq!(report.exit_code(), code, "{source}{:#?}", report.issues);
        }
    }
}
