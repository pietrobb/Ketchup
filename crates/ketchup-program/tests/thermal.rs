//! thermal_check(): U, the inner surface and condensation of a build-up to
//! STN 73 0540-2 or ČSN 73 0540-2 by the site's country (review 2026-11-08 §5.3).
use ketchup_program::calculation::{Language, document};
use ketchup_program::thermal::{THERMAL_FAILED, THERMAL_NOT_VERIFIED, ThermalCheck};
use ketchup_program::{Report, run};
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("thermal.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn error(source: &str) -> String {
    match run("thermal.star", source, &BTreeMap::new()) {
        Ok(_) => panic!("thermal_check() was accepted:\n{source}"),
        Err(error) => format!("{error:#}"),
    }
}

fn only(report: &Report) -> &ThermalCheck {
    assert_eq!(report.thermal.buildups.len(), 1, "{:#?}", report.thermal);
    &report.thermal.buildups[0]
}

fn kinds(report: &Report) -> Vec<&str> {
    report.issues.iter().map(|issue| issue.kind).collect()
}

/// Gypsum, a vapour retarder (s_d 2 m), 160 mm of mineral wool between C24
/// studs at 625, 60 mm of wood fibre board and a ventilated cladding.
const TIMBER_WALL: &str = r#"
WALL = [
    {"name": "gypsum", "thickness": 12.5, "material": "gypsum board", "lambda": 0.25, "mu": 10},
    {"name": "retarder", "thickness": 0.2, "material": "membrane", "lambda": 0.2, "sd": 2},
    {"name": "frame", "thickness": 160, "material": "C24", "spacing": 625, "stud": 60,
     "lambda": 0.13, "mu": 50, "infill": "mineral wool", "infill_lambda": 0.035, "infill_mu": 1},
    {"name": "wood fibre", "thickness": 60, "material": "wood fibre board", "lambda": 0.045, "mu": 5},
    {"name": "battens", "thickness": 24, "material": "battens", "ventilated": True},
    {"name": "cladding", "thickness": 20, "material": "larch cladding"},
]
"#;

fn wall(site: &str, layers: &str, extra: &str) -> String {
    format!(
        "{TIMBER_WALL}\n{site}\nT = thermal_check(\"wall S\", layers = {layers}, element = \"wall\"{extra})\n"
    )
}

pub(super) const WINTER: &str = ", theta_i = 20, theta_e = -15, phi_i = 50, phi_e = 84";
pub(super) const SOLID_WALL: &str = r#"[
    {"name": "plaster", "thickness": 15, "lambda": 0.75, "mu": 10},
    {"name": "masonry", "thickness": 240, "lambda": 0.30, "mu": 10},
    {"name": "wool", "thickness": 160, "mu": 1, "lambda": 0.04},
]"#;

// Parser fixture only: reuse the winter inputs, not a reference climate.
const MONTHS: &str = r#"[{"month": m, "theta_i": 20, "theta_e": -15, "phi_i": 50, "phi_e": 84} for m in range(1, 13)]"#;

#[test]
fn monthly_climate_is_retained_but_does_not_verify_the_year() {
    let source = wall(
        "site(\"SK\")",
        SOLID_WALL,
        &format!("{WINTER}, monthly_climate = {MONTHS}"),
    );
    let (evaluated, result) = run("thermal.star", &source, &BTreeMap::new()).unwrap();
    let input = serde_json::to_value(&evaluated.model.thermal[0]).unwrap();
    let months = input["monthly_climate"].as_array().unwrap();
    assert_eq!(months.len(), 12);
    for (index, row) in months.iter().enumerate() {
        assert_eq!(row["month"], index + 1);
        assert_eq!(row["theta_i"], 20.0);
        assert_eq!(row["theta_e"], -15.0);
        assert_eq!(row["phi_i"], 50.0);
        assert_eq!(row["phi_e"], 84.0);
    }
    assert_eq!(only(&result).condensation, "pass");
    assert_eq!(result.exit_code(), 0);
    for (language, annual, missing) in [
        (
            Language::Slovak,
            "Ročná bilancia vlhkosti: neoverené (nezistilo sa kondenzačné rozhranie)",
            "chýbajú mesačné",
        ),
        (
            Language::Czech,
            "Roční bilance vlhkosti: neověřeno (nebylo zjištěno kondenzační rozhraní)",
            "chybí měsíční",
        ),
    ] {
        let html = document("thermal.star", &result, language);
        assert!(html.contains(annual) && !html.contains(missing), "{html}");
        let mixed = report(&format!(
            "{source}thermal_check(\"winter only\", element = \"wall\", layers = WALL{WINTER})\n"
        ));
        let html = document("thermal.star", &mixed, language);
        assert!(html.contains(annual) && html.contains(missing), "{html}");
    }
    let no_winter = report(&source.replace(WINTER, ""));
    assert_eq!(only(&no_winter).condensation, "not_verified");
}

#[test]
fn monthly_climate_requires_each_month_once_and_all_four_values() {
    for (months, reason) in [
        (MONTHS.replace("13)", "12)"), "12 months"),
        (MONTHS.replace("\"month\": m", "\"month\": 1"), "month 2"),
        (MONTHS.replace("\"theta_e\": -15, ", ""), "theta_e"),
    ] {
        let message = error(&wall(
            "",
            SOLID_WALL,
            &format!(", monthly_climate = {months}"),
        ));
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn monthly_climate_rejects_invalid_indoor_and_outdoor_humidity() {
    for (field, value) in [("phi_i", "-1"), ("phi_e", "101")] {
        let key = format!("\"{field}\": ");
        let months = MONTHS.replace(&key, &format!("{key}{value} if m == 12 else "));
        let message = error(&wall(
            "",
            SOLID_WALL,
            &format!(", monthly_climate = {months}"),
        ));
        assert!(
            message.contains("month 12") && message.contains(field),
            "{message}"
        );
    }
}

// Physibel, EN ISO 13788:2012 C.2, flat roof, NORMAL occupancy (not a compliance test).
// A10 pp. 1–2, figs. 1, 3: climate and GLASTA layers, reversed to inside first.
// https://www.physibel.be/uploads/knowledge_bases/document/71/A10_Validation_GLASTA_13788.pdf?t=1764682551
// A11 pp. 1, 3, figs. 1, 4, 5: climate, permeability and TRISCO results, NOT the C.3 column.
// https://www.physibel.be/uploads/knowledge_bases/document/123/A11_Validation_TRISCO_13788.pdf?t=1694080183
// Month, outdoor °C / RH %, indoor °C / RH %. Thickness mm, lambda W/(m K), mu dimensionless.
// Use A10's R = 3.000 for the insulation, not its rounded lambda display (0.033).
const C2_NORMAL: &str = r#"
climate = [
    (1, -1, 85, 20, 39), (2, 0, 84, 20, 40), (3, 4, 78, 20, 44),
    (4, 9, 72, 20, 49), (5, 14, 68, 22, 54), (6, 18, 69, 24, 58),
    (7, 19, 73, 24.5, 59), (8, 19, 75, 24.5, 59), (9, 15, 79, 22.5, 55),
    (10, 10, 83, 20, 50), (11, 5, 88, 20, 45), (12, 1, 88, 20, 41),
]
thermal_check("C2 normal", element = "roof", layers = [
    {"name": "liner", "thickness": 12, "lambda": 0.160, "mu": 10},
    {"name": "vapour check", "thickness": 0.1, "lambda": 1, "sd": 1000},  # A10: mu 1e7 x 0.0001 m
    {"name": "insulation", "thickness": 100, "lambda": 0.100 / 3.000, "mu": 150},
    {"name": "weatherproofing", "thickness": 10, "lambda": 0.200, "mu": 500000},
], monthly_climate = [
    {"month": m, "theta_e": te, "phi_e": he, "theta_i": ti, "phi_i": hi}
    for m, te, he, ti, hi in climate
])
"#;

#[test]
fn physibel_c2_normal_single_plane_reference() {
    let result = report(C2_NORMAL);
    let output = serde_json::to_value(only(&result)).unwrap();
    let annual = &output["annual_balance"];
    println!("C2 normal: {annual}");
    assert_eq!(annual["status"], "calculated");
    assert_eq!(annual["after_layer"], 3);
    let months = annual["months"].as_array().unwrap();
    assert_eq!(months.len(), 12);
    assert_eq!(months[0]["month"], 11);
    let html = document("normal.star", &result, Language::Slovak);
    assert!(html.contains("rozhranie za vrstvou č. 3 vyschlo"), "{html}");
    assert!(html.contains("STN/ČSN 73 0540-2: neoverené"), "{html}");
    // A11 calendar rows: actual signed gc and end-of-month Ma, kg/m² × 1e6 = mg/m².
    // July cannot evaporate more than June's remaining 109 mg/m².
    for (row, (month, gc, ma)) in months.iter().zip([
        (11, 65, 65),
        (12, 135, 200),
        (1, 158, 358),
        (2, 131, 489),
        (3, 78, 567),
        (4, -49, 518),
        (5, -160, 359),
        (6, -250, 109),
        (7, -109, 0),
        (8, 0, 0),
        (9, 0, 0),
        (10, 0, 0),
    ]) {
        assert_eq!(row["month"], month);
        let change = row["change_mg_m2"].as_f64().unwrap();
        let stored = row["stored_mg_m2"].as_f64().unwrap();
        // Monthly flux rounds to TRISCO's mg/m². For nonzero stock allow one last digit:
        // A10 inputs give 358.37 in May vs A11's 359, not an exact rounding match.
        assert!(
            (change - f64::from(gc)).abs() <= 0.5,
            "{month}: gc {change}"
        );
        assert!(
            (stored - f64::from(ma)).abs() <= if ma == 0 { 0.0 } else { 1.0 },
            "{month}: Ma {stored}"
        );
    }
}

// Physibel GLASTA A10 (URL above), C.6 pp. 6–7, figs. 11–13. Use fig. 12,
// not the C.1 climate. GLASTA end stocks (g/m²), numbered from outside:
//                     Jan   Feb   Mar   Apr   May–Dec
// I2 (after layer 12) 18.0  28.1   0     0       0
// I3 (after layer 11) 23.1  28.4  24.3   0       0
// These are not the C.12 columns or exact targets for another vapour model.
const C6: &str = r#"
climate = [
    (1, -10, 95, 20, 49), (2, -8, 94, 20, 50), (3, -5, 80, 20, 54),
    (4, 0, 82, 20, 59), (5, 13, 68, 22, 64), (6, 18, 69, 24, 68),
    (7, 19, 73, 24.5, 69), (8, 19, 75, 24.5, 69), (9, 14, 79, 22.5, 65),
    (10, 7, 83, 20, 60), (11, 1, 88, 20, 55), (12, -4, 95, 20, 51),
]
thermal_check("C6", element = "wall", layers = [
    {"name": "liner", "thickness": 13, "lambda": 0.565, "mu": 8},
] + [
    {"name": "insulation %d" % j, "thickness": 10, "lambda": 0.040, "mu": 1} for j in range(2)
] + [
    {"name": "block %d" % j, "thickness": 27.5, "lambda": 0.110, "mu": 10} for j in range(10)
] + [
    {"name": "render", "thickness": 12, "lambda": 0.800, "mu": 8},
], monthly_climate = [
    {"month": m, "theta_e": te, "phi_e": he, "theta_i": ti, "phi_i": hi}
    for m, te, he, ti, hi in climate
])
"#;

fn c6_sat(t: f64) -> f64 {
    let (a, b) = if t < 0.0 {
        (21.875, 265.5)
    } else {
        (17.269, 237.3)
    };
    610.5 * (a * t / (b + t)).exp()
}

#[test]
fn physibel_c6_carries_stock_and_recomputes_each_time_a_plane_dries() {
    check_c6_cycle(C6, 1, 1488.9855317715);

    // December is dry in C.6. Move the weather one month earlier to test
    // a nonzero December–January carry, keeping the calendar month lengths.
    let shifted = C6.replace(
        "for m, te, he, ti, hi in climate",
        "for m in range(1, 13) for te, he, ti, hi in [climate[m % 12][1:]]",
    );
    check_c6_cycle(&shifted, 12, 1488.8141214521);
}

fn check_c6_cycle(source: &str, first: u8, annual_flow: f64) {
    let (evaluated, result) = run("c6.star", source, &BTreeMap::new()).unwrap();
    let climate = evaluated.model.thermal[0].monthly_climate.as_ref().unwrap();
    let check = serde_json::to_value(only(&result)).unwrap();
    assert_eq!(
        check["annual_balance"],
        serde_json::json!({"status": "not_verified", "reason": "multiple_interfaces"})
    );
    assert_eq!(check["status"], "not_verified");
    assert_eq!(result.exit_code(), 3);
    let rows = check["indicative_cycle"].as_array().expect("C.6 cycle");
    assert_eq!(rows.len(), 12);
    let start = usize::from(first - 1);
    let (mut i2, mut i3) = (0.0, 0.0);
    let (mut year_in, mut year_out, mut stored) = (0.0, 0.0, 0.0);
    for (step, row) in rows.iter().enumerate() {
        let m = (start + step) % 12;
        let c = &climate[m];
        let days = [31., 28., 31., 30., 31., 30., 31., 31., 30., 31., 30., 31.][m];
        assert_eq!(row["month"], m + 1);
        assert_eq!(
            !ketchup_program::thermal::dry_month(&evaluated.model.thermal[0], c)
                .unwrap()
                .deposits
                .is_empty(),
            step < 2
        );
        // Independent, outside-first calculation in g/m²/day. During drying
        // switch from three paths to two and finally one, not a month-end clamp.
        let pi = c6_sat(c.theta_i) * c.phi_i / 100.0;
        let pe = c6_sat(c.theta_e) * c.phi_e / 100.0;
        let at = |r| c6_sat(c.theta_e + (c.theta_i - c.theta_e) * r / 3.208008849557522);
        let (p2, p3) = (at(0.305), at(0.555));
        let outer = 0.01728 * (p2 - pe) / 0.37101;
        let middle = 0.01728 * (p3 - p2) / 0.275;
        let inner = 0.01728 * (pi - p3) / 2.32401;
        let through = 0.01728 * (pi - pe) / 2.97002;
        let before = stored;
        println!("C6 start {first}: {row}");
        let dried = row["dried_at_days"].as_array().unwrap();
        let (input, output) = match step {
            0 | 1 => {
                i2 += days * (middle - outer);
                i3 += days * (inner - middle);
                assert!(dried.is_empty());
                (days * inner, days * outer)
            }
            2 => {
                let t2 = i2 / (outer - middle);
                let remaining3 = i3 + t2 * (inner - middle);
                let direct = 0.01728 * (p3 - pe) / 0.64601;
                let t3 = t2 + remaining3 / (direct - inner);
                assert!(0.0 < t2 && t2 < t3 && t3 < days);
                assert_eq!(dried.len(), 2);
                for (event, (layer, time)) in dried.iter().zip([(12, t2), (11, t3)]) {
                    assert_eq!(event[0], layer);
                    assert!((event[1].as_f64().unwrap() - time).abs() < 1e-8);
                }
                (i2, i3) = (0.0, 0.0);
                let dry = (days - t3) * through;
                (t3 * inner + dry, t2 * outer + (t3 - t2) * direct + dry)
            }
            _ => {
                assert!(dried.is_empty());
                (days * through, days * through)
            }
        };
        let inflow = row["inflow_g_m2"].as_f64().unwrap();
        let outflow = row["outflow_g_m2"].as_f64().unwrap();
        assert!((inflow - input).abs() < 1e-8);
        assert!((outflow - output).abs() < 1e-8);
        let stocks = row["deposits"].as_array().unwrap();
        assert_eq!(stocks.len(), if step < 2 { 2 } else { 0 });
        stored = 0.0;
        for (stock, (layer, expected)) in stocks.iter().zip([(11, i3), (12, i2)]) {
            assert_eq!(stock["after_layer"], layer);
            let amount = stock["g_m2"].as_f64().unwrap();
            assert!(amount > 0.0 && (amount - expected).abs() < 1e-8);
            stored += amount;
        }
        assert!((stored - before - (inflow - outflow)).abs() < 1e-9);
        year_in += inflow;
        year_out += outflow;
    }
    println!("C6 start {first}: {year_in} in, {year_out} out, {stored} left");
    assert!((year_in - annual_flow).abs() < 1e-8);
    assert!((year_out - annual_flow).abs() < 1e-8);
    assert!((year_in - year_out - stored).abs() < 1e-9);
    check_c6_print(&result, first);
}

fn check_c6_print(result: &Report, first: u8) {
    for (language, title, reason, calendar, layer, total) in [
        (
            Language::Slovak,
            "orientačný výpočet – nie normové overenie",
            "Ročná bilancia vlhkosti: neoverené (viac možných kondenzačných rozhraní)",
            "január február marec apríl máj jún júl august september október november december",
            "Za vrstvou č.",
            "Spolu",
        ),
        (
            Language::Czech,
            "orientační výpočet – nikoli normové ověření",
            "Roční bilance vlhkosti: neověřeno (více možných kondenzačních rozhraní)",
            "leden únor březen duben květen červen červenec srpen září říjen listopad prosinec",
            "Za vrstvou č.",
            "Celkem",
        ),
    ] {
        let html = document("c6.star", result, language);
        assert!(html.contains(reason) && html.contains("návratový kód 3"));
        let (_, section) = html.split_once(title).expect("C.6 indicative heading");
        let (table, _) = section.split_once("</table>").unwrap();
        let headers =
            format!("<th>{layer} 11 (g/m²)</th><th>{layer} 12 (g/m²)</th><th>{total} (g/m²)</th>");
        assert!(
            table.contains(&headers) && !table.contains("mg/m²"),
            "{table}"
        );
        let (_, body) = table.split_once("<tbody>").unwrap();
        let rows: Vec<_> = body.lines().filter(|s| s.starts_with("<tr>")).collect();
        assert_eq!(rows.len(), 12, "{table}");
        let names = calendar
            .split_whitespace()
            .cycle()
            .skip(usize::from(first - 1));
        for (step, (row, name)) in rows.iter().zip(names).enumerate() {
            let (i3, i2, sum) = match step {
                0 => ("24,93543", "19,49157", "44,42700"),
                1 if first == 12 => ("31,21015", "31,61296", "62,82311"),
                1 => ("30,60292", "30,43992", "61,04284"),
                _ => ("0,00000", "0,00000", "0,00000"),
            };
            let expected = format!(
                "<tr><td>{name}</td><td class=\"n\">{i3}</td><td class=\"n\">{i2}</td><td class=\"n\">{sum}</td></tr>"
            );
            assert_eq!(*row, expected);
        }
    }
}

#[test]
fn synthetic_c6_dry_december_does_not_clear_the_years_stock() {
    let source = C6.replace(
        "for m, te, he, ti, hi in climate",
        "for m in range(1, 13) for te, he, ti, hi in [climate[0 if m < 12 else 2][1:]]",
    );
    let (evaluated, result) = run("residual.star", &source, &BTreeMap::new()).unwrap();
    let wall = &evaluated.model.thermal[0];
    let december = &wall.monthly_climate.as_ref().unwrap()[11];
    let dry = ketchup_program::thermal::dry_month(wall, december).unwrap();
    assert!(dry.deposits.is_empty());
    let check = serde_json::to_value(only(&result)).unwrap();
    assert_eq!(
        check["annual_balance"],
        serde_json::json!({"status": "not_verified", "reason": "multiple_interfaces"})
    );
    assert_eq!(check["status"], "not_verified");
    assert_eq!(result.exit_code(), 3);
    let rows = check["indicative_cycle"].as_array().unwrap();
    assert_eq!(rows.len(), 12);
    // Independent daily transfers (inside → I3 → I2 → outside) from Δp/Δsd.
    // Both planes stay saturated even during the 31 days of March weather.
    let days = [31., 28., 31., 30., 31., 30., 31., 31., 30., 31., 30., 31.];
    let (mut year_in, mut year_out, mut stored) = (0.0, 0.0, 0.0);
    let (mut i3, mut i2) = (0.0, 0.0);
    for (m, (row, days)) in rows.iter().zip(days).enumerate() {
        assert_eq!(row["month"], m + 1);
        assert!(row["dried_at_days"].as_array().unwrap().is_empty());
        let (inner, middle, outer) = if m < 11 {
            (5.482496667659114, 4.678127968369257, 4.049367506829686)
        } else {
            (5.089962773351287, 5.442716475937282, 7.910_194_364_206_5)
        };
        i3 += days * (inner - middle);
        i2 += days * (middle - outer);
        let input = row["inflow_g_m2"].as_f64().unwrap();
        let output = row["outflow_g_m2"].as_f64().unwrap();
        assert!((input - days * inner).abs() < 1e-9);
        assert!((output - days * outer).abs() < 1e-9);
        let stocks = row["deposits"].as_array().unwrap();
        assert_eq!(stocks.len(), 2);
        let before = stored;
        stored = 0.0;
        for (stock, (layer, expected)) in stocks.iter().zip([(11, i3), (12, i2)]) {
            assert_eq!(stock["after_layer"], layer);
            let amount = stock["g_m2"].as_f64().unwrap();
            assert!(amount > 0.0 && (amount - expected).abs() < 1e-9);
            stored += amount;
        }
        assert!((stored - before - (input - output)).abs() < 1e-9);
        year_in += input;
        year_out += output;
    }
    assert!((stored - 391.237960400518).abs() < 1e-9);
    assert!((year_in - year_out - stored).abs() < 1e-9);
    for (language, title, name) in [
        (Language::Slovak, "orientačný výpočet", "december"),
        (Language::Czech, "orientační výpočet", "prosinec"),
    ] {
        let html = document("residual.star", &result, language);
        let (_, section) = html.split_once(title).unwrap();
        let (table, _) = section.split_once("</tbody>").unwrap();
        assert!(table.contains("<th>Za vrstvou č. 11 (g/m²)</th><th>Za vrstvou č. 12 (g/m²)</th>"));
        let last = table.lines().last().unwrap();
        let expected = format!(
            "<tr><td>{name}</td><td class=\"n\">257,72378</td><td class=\"n\">133,51418</td><td class=\"n\">391,23796</td></tr>"
        );
        assert_eq!(last, expected);
    }
}

#[test]
fn physibel_c6_two_wet_planes_have_positive_coupled_inflows() {
    let (evaluated, result) = run("c6.star", C6, &BTreeMap::new()).unwrap();
    let wall = &evaluated.model.thermal[0];
    let check = only(&result);
    let annual = serde_json::to_value(&check.annual_balance).unwrap();
    assert_eq!(annual["status"], "not_verified");
    assert_eq!(annual["reason"], "multiple_interfaces");
    // Independently walk the wall from outside. Both planes must be saturated
    // simultaneously, with no other interface above saturation on the broken line.
    let (mut r, mut sd) = (0.04, 0.00001);
    let mut planes = Vec::new();
    for layer in wall.layers.iter().rev() {
        let d = layer.thickness_mm / 1000.0;
        r += d / layer.lambda.unwrap();
        sd += d * layer.mu.unwrap();
        planes.push((r, sd));
    }
    let (rt, total) = (r + 0.13, sd + 0.00001);
    assert!((check.u_w_m2k.unwrap() - 1.0 / rt).abs() < 1e-10);
    let [(r2, s2), (r3, s3)] = [planes[1], planes[2]];
    assert!((s2 - 0.37101).abs() < 1e-9 && (s3 - 0.64601).abs() < 1e-9);
    let saturation = c6_sat;
    for (m, days, expected2, expected3) in [(0, 31, 19.49, 24.94), (1, 28, 10.95, 5.67)] {
        let c = &wall.monthly_climate.as_ref().unwrap()[m];
        let pe = saturation(c.theta_e) * c.phi_e / 100.0;
        let pi = saturation(c.theta_i) * c.phi_i / 100.0;
        let temperature = |at: f64| c.theta_e + (c.theta_i - c.theta_e) * at / rt;
        let (p2, p3) = (saturation(temperature(r2)), saturation(temperature(r3)));
        let outer = (p2 - pe) / s2;
        let middle = (p3 - p2) / (s3 - s2);
        let inner = (pi - p3) / (total - s3);
        for &(at, s) in &planes[..planes.len() - 1] {
            if s < s2 || s > s3 {
                let p = if s < s2 {
                    pe + outer * s
                } else {
                    p3 + inner * (s - s3)
                };
                let sat = saturation(temperature(at));
                assert!(p < sat, "month {} at sd={s}: {p} vs {sat}", c.month);
            }
        }
        // Three outward transfers, sharing the middle one; g/m² for this month.
        let scale = 2e-10 * f64::from(days) * 86400.0 * 1000.0;
        let deposit2 = scale * (middle - outer);
        let deposit3 = scale * (inner - middle);
        let flow = ketchup_program::thermal::dry_month(wall, c).unwrap();
        let [i3, i2] = flow.deposits.as_slice() else {
            panic!("{flow:?}");
        };
        assert_eq!((i3.after_layer, i2.after_layer), (11, 12));
        assert!((i2.g_m2 - deposit2).abs() < 1e-8);
        assert!((i3.g_m2 - deposit3).abs() < 1e-8);
        assert!((flow.inflow_g_m2 - scale * inner).abs() < 1e-8);
        assert!((flow.outflow_g_m2 - scale * outer).abs() < 1e-8);
        let net = flow.inflow_g_m2 - flow.outflow_g_m2;
        assert!((i2.g_m2 + i3.g_m2 - net).abs() < 1e-10);
        if m == 0 {
            assert!((net - 44.42700).abs() < 0.000005);
        }
        println!("month {}: {flow:?}, net {net} g/m²", c.month);
        assert!((deposit2 - expected2).abs() < 0.01);
        assert!((deposit3 - expected3).abs() < 0.01);
    }

    // Synthetic January: only indoor RH changes. The dry line crosses three
    // limits, but saturation at I2 alone leaves both neighbours dry.
    let mut control = wall.monthly_climate.as_ref().unwrap()[0].clone();
    control.phi_i = 44.0;
    let pe = saturation(control.theta_e) * control.phi_e / 100.0;
    let pi = saturation(control.theta_i) * control.phi_i / 100.0;
    let mut candidates = Vec::new();
    for (j, &(at, s)) in planes[..planes.len() - 1].iter().enumerate() {
        let t = control.theta_e + (control.theta_i - control.theta_e) * at / rt;
        if pe + (pi - pe) * s / total > saturation(t) {
            candidates.push(j + 1);
        }
    }
    assert_eq!(candidates, [1, 2, 3]);
    let flow = ketchup_program::thermal::dry_month(wall, &control).unwrap();
    println!("44 %: {flow:?}");
    let [i2] = flow.deposits.as_slice() else {
        panic!("{flow:?}");
    };
    assert_eq!(i2.after_layer, 12);
    assert!((i2.g_m2 - 17.70523585).abs() < 1e-8);
    assert!((flow.inflow_g_m2 - flow.outflow_g_m2 - i2.g_m2).abs() < 1e-10);
}

// Isolate the annual verdict from missing winter inputs or a failed U check.
fn c2_wall_with_passing_winter(source: &str) -> Report {
    let wall = format!("site(\"CZ\")\n{source}")
        .replace(
            "\"roof\"",
            "\"wall\", theta_i = 20, theta_e = 10, phi_i = 50, phi_e = 84",
        )
        .replace("\"thickness\": 12,", "\"thickness\": 30,");
    let checked = report(&wall);
    assert_eq!(only(&checked).transmittance, "pass");
    assert_eq!(only(&checked).surface, "pass");
    assert_eq!(only(&checked).condensation, "pass");
    checked
}

#[test]
fn monthly_balance_without_a_dry_interval_is_not_verified() {
    let wet_year = C6.replace(
        "for m, te, he, ti, hi in climate",
        "for m in range(1, 13) for te, he, ti, hi in [climate[0][1:]]",
    );
    let wet = report(&wet_year);
    for language in [Language::Slovak, Language::Czech] {
        let html = document("wet-c6.star", &wet, language);
        let (_, balance) = html.split_once("<b>C6</b>").unwrap();
        let (balance, _) = balance.split_once("STN/ČSN 73 0540-2").unwrap();
        assert!(!balance.contains("<table") && !balance.contains("orientač"));
    }
    let check = serde_json::to_value(only(&wet)).unwrap();
    assert_eq!(
        check["annual_balance"],
        serde_json::json!({"status": "not_verified", "reason": "multiple_interfaces"})
    );
    assert!(check.get("indicative_cycle").is_none());

    // Repeat C.2 January, retaining distinct calendar months. This is not a real climate.
    let source = C2_NORMAL.replace(
        "for m, te, he, ti, hi in climate",
        "for m in range(1, 13) for te, he, ti, hi in [climate[0][1:]]",
    );
    let result = c2_wall_with_passing_winter(&source);
    let check = serde_json::to_value(only(&result)).unwrap();
    assert_eq!(
        check["annual_balance"],
        serde_json::json!({"status": "not_verified", "reason": "no_dry_interval"}),
        "{check}"
    );
    assert_eq!(check["status"], "not_verified");
    assert!(kinds(&result).contains(&THERMAL_NOT_VERIFIED));
    assert_eq!(result.exit_code(), 3);
    for (language, verdict, reason) in [
        (
            Language::Slovak,
            "Celkový výsledok: <b>NEOVERENÉ</b> (návratový kód 3)",
            "Ročná bilancia vlhkosti: neoverené (chýba mesiac bez kondenzácie)",
        ),
        (
            Language::Czech,
            "Celkový výsledek: <b>NEOVĚŘENO</b> (návratový kód 3)",
            "Roční bilance vlhkosti: neověřeno (chybí měsíc bez kondenzace)",
        ),
    ] {
        let html = document("wet.star", &result, language);
        assert!(html.contains(verdict) && html.contains(reason), "{html}");
        let (_, after_reason) = html.split_once(reason).unwrap();
        let (balance, _) = after_reason.split_once("STN/ČSN 73 0540-2").unwrap();
        assert!(
            !balance.contains("<table") && !balance.contains("<tr>"),
            "{html}"
        );
    }
}

#[test]
fn physibel_c2_high_carries_the_stock_through_september() {
    // A11 fig. 1: HIGH adds ten percentage points indoors every month. Fig. 5
    // reports August Ma = 947 mg/m² but then zero change AND zero stock. Check
    // September by mass conservation, not that reset (C.3 also retains water).
    let source = C2_NORMAL.replace("\"phi_i\": hi", "\"phi_i\": hi + 10");
    let result = report(&source);
    let output = serde_json::to_value(only(&result)).unwrap();
    let annual = &output["annual_balance"];
    println!("C2 high: {annual}");
    let months = annual["months"].as_array().unwrap();
    assert_eq!(months[0]["month"], 10);
    assert_eq!(months[11]["month"], 9);
    let august = months[10]["stored_mg_m2"].as_f64().unwrap();
    let change = months[11]["change_mg_m2"].as_f64().unwrap();
    let residual = months[11]["stored_mg_m2"].as_f64().unwrap();
    assert!((august - 947.0).abs() <= 1.0);
    // Independent flux: 2e-10 × 30 days × 86400 × 1e6 ×
    // ((1770.61 - 1727.22) / 1015.12 - (1727.22 - 1346.48) / 5000).
    assert!((change + 17.32).abs() < 0.01);
    assert!((residual - (august + change)).abs() < 1e-8 && residual > 0.0);
    assert!(
        only(&result)
            .missing
            .join(" ")
            .contains("condensate remains")
    );
    let checked = c2_wall_with_passing_winter(&source);
    assert_eq!(only(&checked).status, "not_verified");
    assert_eq!(checked.exit_code(), 3);
    for (language, retained, compliance) in [
        (
            Language::Slovak,
            "nevyschlo",
            "STN/ČSN 73 0540-2: neoverené",
        ),
        (Language::Czech, "nevyschlo", "STN/ČSN 73 0540-2: neověřeno"),
    ] {
        let html = document("high.star", &result, language);
        assert!(
            html.contains(retained) && html.contains(compliance),
            "{html}"
        );
    }
}

#[test]
fn printable_c2_balance_shows_condensation_and_drying_in_cycle_order() {
    let normal = report(C2_NORMAL);
    let high = report(&C2_NORMAL.replace("\"phi_i\": hi", "\"phi_i\": hi + 10"));
    for (language, header, calendar, disclaimer) in [
        (
            Language::Slovak,
            "<th>Mesiac</th><th>Zmena (mg/m²)</th><th>Zásoba (mg/m²)</th>",
            "január február marec apríl máj jún júl august september október november december",
            "Úplné splnenie STN/ČSN 73 0540-2: neoverené.",
        ),
        (
            Language::Czech,
            "<th>Měsíc</th><th>Změna (mg/m²)</th><th>Zásoba (mg/m²)</th>",
            "leden únor březen duben květen červen červenec srpen září říjen listopad prosinec",
            "Úplné splnění STN/ČSN 73 0540-2: neověřeno.",
        ),
    ] {
        let names: Vec<_> = calendar.split_whitespace().collect();
        for (result, start) in [(&normal, 10), (&high, 9)] {
            let html = document("c2.star", result, language);
            assert!(!html.contains("orientač") && !html.contains("(g/m²)"));
            assert!(html.contains(disclaimer) && html.contains(header), "{html}");
            let (_, body) = html.split_once(header).unwrap();
            let (table, _) = body.split_once("</tbody>").unwrap();
            let rows: Vec<_> = table.split("<tr>").skip(1).map(str::trim).collect();
            assert_eq!(rows.len(), 12, "{table}");
            for (row, name) in rows.iter().zip(names.iter().cycle().skip(start)) {
                assert!(row.starts_with(&format!("<td>{name}</td>")), "{row}");
            }
            let values = |change: &str, stock: &str| {
                format!("<td class=\"n\">{change}</td><td class=\"n\">{stock}</td></tr>")
            };
            if start == 10 {
                assert!(rows[4].ends_with(&values("+78,28", "566,98")), "{table}");
                assert!(rows[8].ends_with(&values("-108,69", "0,00")), "{table}");
                assert!(rows[9].ends_with(&values("0,00", "0,00")), "{table}");
            } else {
                assert!(rows[11].ends_with(&values("-17,32", "929,64")), "{table}");
            }
        }
    }
}

#[test]
fn printable_balance_distinguishes_tiny_stock_from_zero() {
    // Synthetic 10 °C interface, equal sd on both sides. January deposits
    // 0.004 mg/m²; the next 334 days evaporate 0.001 mg/m² or all of it.
    let source = r#"
site("SK")
thermal_check("A < B & C", element = "wall", theta_i = 20, theta_e = 10, phi_i = 50, phi_e = 84,
    layers = [
        {"name": "inner", "thickness": 237, "lambda": 0.1, "sd": 1000},
        {"name": "outer", "thickness": 246, "lambda": 0.1, "sd": 1000},
    ], monthly_climate = [
        {"month": m, "theta_i": 20, "theta_e": 0, "phi_e": 80,
         "phi_i": 84.13642716287 if m == 1 else DRY} for m in range(1, 13)
    ])
"#;
    for (rh, code, state, change, stock) in [
        ("84.13610022368", 3, "nevyschlo", "-9,28e-5", "0,003"),
        ("80", 0, "vyschlo", "0,00", "0,00"),
    ] {
        let result = report(&source.replace("DRY", rh));
        let ketchup_program::thermal::AnnualBalance::Calculated { months, .. } =
            &only(&result).annual_balance
        else {
            panic!("{:?}", only(&result));
        };
        let residual = months[11].stored_mg_m2;
        if code == 3 {
            assert!((residual - 0.003).abs() < 1e-6, "{months:?}");
        } else {
            assert_eq!(residual, 0.0);
        }
        assert_eq!(result.exit_code(), code);
        for (language, period) in [
            (Language::Slovak, "mesiace 1–12, zostatok"),
            (Language::Czech, "měsíce 1–12, zůstatek"),
        ] {
            let html = document("trace.star", &result, language);
            let (_, balance) = html.split_once("<b>A &lt; B &amp; C</b>").unwrap();
            let (balance, _) = balance.split_once("</tbody>").unwrap();
            let summary = format!("1 {state} ({period} {stock} mg/m²)");
            let last = format!("<td class=\"n\">{change}</td><td class=\"n\">{stock}</td></tr>\n");
            assert!(balance.contains(&summary), "{balance}");
            assert!(balance.contains(">+0,004</td><td class=\"n\">0,004</td>"));
            assert!(balance.ends_with(&last), "{balance}");
        }
    }
}

#[test]
fn evaporation_from_january_stock_can_wet_a_second_interface() {
    // Synthetic wall: R = 0.13 + 2.37 + 1.25 + 1.21 + 0.04 = 5. At 20/0 °C
    // interfaces A/B are at 10/5 °C. Independent saturation pressures (Pa).
    let (sat_i, sat_a, sat_b, sat_e) = (2336.95, 1227.31, 871.86, 610.50);
    let (inside, middle, outside) = (3.00001, 3.5, 3.50001); // sd including films
    for february in [95, 60] {
        // January, February, then the same dry conditions for March–December.
        for (i, (hi, he)) in [(85, 40), (50, february), (50, 60)].into_iter().enumerate() {
            let pi = sat_i * f64::from(hi) / 100.0;
            let pe = sat_e * f64::from(he) / 100.0;
            let slope = (pe - pi) / (inside + middle + outside);
            let dry_a = pi + slope * inside;
            let dry_b = pe - slope * outside;
            assert_eq!(dry_a > sat_a, i == 0, "A: {dry_a} Pa");
            assert!(dry_b < sat_b, "B: {dry_b} Pa");
            if i == 1 {
                // With A still wet the line to outside starts at saturation, not dry_a.
                let wet_b = pe + (sat_a - pe) * outside / (middle + outside);
                assert_eq!(wet_b > sat_b, february == 95, "wet B: {wet_b} Pa");
            }
        }
        let source = r#"
site("SK")
thermal_check("drying", element = "wall", theta_i = 20, theta_e = 10, phi_i = 50, phi_e = 84,
    layers = [
        {"name": "inner", "thickness": 237, "lambda": 0.1, "sd": 3},
        {"name": "middle", "thickness": 125, "lambda": 0.1, "sd": 3.5},
        {"name": "outer", "thickness": 121, "lambda": 0.1, "sd": 3.5},
    ], monthly_climate = [
        {"month": m, "theta_i": 20, "theta_e": 0, "phi_i": 85 if m == 1 else 50,
         "phi_e": 40 if m == 1 else (FEB if m == 2 else 60)} for m in range(1, 13)
    ])
"#;
        let source = source.replace("FEB", &february.to_string());
        let (evaluated, result) = run("drying.star", &source, &BTreeMap::new()).unwrap();
        let check = only(&result);
        assert_eq!(check.transmittance, "pass");
        assert_eq!(check.surface, "pass");
        assert_eq!(check.condensation, "pass");
        let annual = serde_json::to_value(&check.annual_balance).unwrap();
        if february == 60 {
            assert_eq!(annual["status"], "calculated");
            assert_eq!(annual["after_layer"], 1);
            let rows = annual["months"].as_array().unwrap();
            assert_eq!(rows.len(), 12);
            assert_eq!(rows[0]["month"], 1);
            let stock = rows[0]["stored_mg_m2"].as_f64().unwrap();
            assert!((stock - 60_311.0).abs() < 1.0, "{stock}");
            assert_eq!(rows[1]["month"], 2);
            assert_eq!(rows[1]["change_mg_m2"], -stock);
            assert_eq!(rows[1]["stored_mg_m2"], 0.0);
            assert_eq!(result.exit_code(), 0);
            continue;
        }
        assert_eq!(
            annual,
            serde_json::json!({"status": "not_verified", "reason": "multiple_interfaces"})
        );
        assert_eq!(check.status, "not_verified");
        assert_eq!(kinds(&result), [THERMAL_NOT_VERIFIED]);
        assert_eq!(result.exit_code(), 3);

        // Reduce February RH indoors so A dries before month-end. Only the
        // moisture released by A wets B, which then starts drying as well.
        let wall = &evaluated.model.thermal[0];
        let climate = wall.monthly_climate.as_ref().unwrap();
        let jan = ketchup_program::thermal::dry_month(wall, &climate[0]).unwrap();
        let mut feb = climate[1].clone();
        feb.phi_i = 48.0;
        let dry = ketchup_program::thermal::dry_month(wall, &feb).unwrap();
        assert!(dry.deposits.is_empty());
        let flow = ketchup_program::thermal::moisture_month(wall, &feb, &jan.deposits).unwrap();
        let [a] = jan.deposits.as_slice() else {
            panic!("{jan:?}");
        };
        let [b] = flow.deposits.as_slice() else {
            panic!("{flow:?}");
        };
        assert_eq!((a.after_layer, b.after_layer), (1, 2));
        let [(1, elapsed)] = flow.dried_at_days.as_slice() else {
            panic!("{flow:?}");
        };
        let pi = sat_i * 0.48;
        let ab = 0.01728 * (sat_a - sat_b) / middle;
        let out = 0.01728 * (sat_b - sat_e * 0.95) / outside;
        let t = a.g_m2 / (ab - 0.01728 * (pi - sat_a) / inside);
        let direct = 0.01728 * (pi - sat_b) / (inside + middle);
        assert!((elapsed - t).abs() < 0.01 && t < 28.0);
        let peak = t * (ab - out);
        assert!(0.0 < b.g_m2 && b.g_m2 < peak);
        assert!((b.g_m2 - (peak + (28.0 - t) * (direct - out))).abs() < 0.01);
        assert!((b.g_m2 - a.g_m2 - (flow.inflow_g_m2 - flow.outflow_g_m2)).abs() < 1e-9);
        for (language, verdict, reason) in [
            (
                Language::Slovak,
                "Celkový výsledok: <b>NEOVERENÉ</b>",
                "Ročná bilancia vlhkosti: neoverené (viac možných kondenzačných rozhraní)",
            ),
            (
                Language::Czech,
                "Celkový výsledek: <b>NEOVĚŘENO</b>",
                "Roční bilance vlhkosti: neověřeno (více možných kondenzačních rozhraní)",
            ),
        ] {
            let html = document("drying.star", &result, language);
            assert!(html.contains(verdict) && html.contains(reason), "{html}");
            assert!(
                !html.contains("Zásoba (mg/m²)") && !html.contains("vyschlo"),
                "{html}"
            );
        }
    }
}

#[test]
fn monthly_balance_finds_the_interface_or_stays_unverified() {
    let without_liner = C2_NORMAL.replace(
        r#"{"name": "liner", "thickness": 12, "lambda": 0.160, "mu": 10},"#,
        "",
    );
    let check = serde_json::to_value(report_of(&without_liner)).unwrap();
    assert_eq!(check["annual_balance"]["after_layer"], 2);
    let two_planes = C2_NORMAL.replace(
        r#"{"name": "weatherproofing""#,
        r#"{"name": "extra insulation", "thickness": 1, "lambda": 0.04, "mu": 1},
    {"name": "weatherproofing""#,
    );
    for (source, reason) in [
        (two_planes, "multiple_interfaces"),
        (C2_NORMAL.replace(", \"mu\": 150", ""), "unsupported"),
        (
            C2_NORMAL.replace("\"roof\"", "\"floor_on_ground\""),
            "unsupported",
        ),
        (wall("site(\"SK\")", SOLID_WALL, WINTER), "missing_climate"),
    ] {
        let result = report(&source);
        for language in [Language::Slovak, Language::Czech] {
            let html = document("unverified.star", &result, language);
            assert!(!html.contains("Zásoba (mg/m²)"), "{html}");
            let january = match language {
                Language::Slovak => "<td>január</td>",
                Language::Czech => "<td>leden</td>",
            };
            let indicative = reason == "multiple_interfaces";
            assert_eq!(only(&result).indicative_cycle.is_some(), indicative);
            assert_eq!(html.matches(january).count(), usize::from(indicative));
            if indicative {
                let (_, section) = html.split_once("<section>\n<h3>Zásoba kondenzátu").unwrap();
                let (table, _) = section.split_once("</section>").unwrap();
                assert!(
                    table.contains("(g/m²)") && table.contains(january),
                    "{table}"
                );
            }
        }
        let check = serde_json::to_value(only(&result)).unwrap();
        assert_eq!(check["annual_balance"]["status"], "not_verified", "{check}");
        assert_eq!(check["annual_balance"]["reason"], reason, "{check}");
        assert!(check["annual_balance"].get("months").is_none());
    }
}

#[test]
fn a_three_layer_wall_reports_u_and_the_inner_surface_temperature() {
    // R = 0.015/0.75 + 0.24/0.30 + 0.16/0.04 = 4.82. U = 1/(0.13 + 4.82 + 0.04).
    // For mould, theta_si = 20 - 35 * 0.25/(0.25 + 4.82 + 0.04), not 20 - 35 * U * 0.13.
    let check = report_of(&wall("", SOLID_WALL, WINTER));
    assert!((check.u_w_m2k.unwrap() - 0.2004008016032064).abs() < 1e-10);
    assert!((check.theta_si_c.unwrap() - 18.28767123287671).abs() < 1e-10);
    assert_eq!(check.requirement, None);
    assert_eq!(check.transmittance, "not_verified");
    assert_eq!(check.status, "not_verified");
}

#[test]
fn missing_diffusion_or_climate_never_passes_a_well_insulated_wall() {
    let source = wall("site(\"SK\")", SOLID_WALL, WINTER);
    assert_eq!(report_of(&source).status, "pass");
    for (omit, reason, has_temperature, surface) in [
        ("\"mu\": 1,", "wool", true, "pass"),
        (", theta_e = -15", "theta_e", false, "not_verified"),
        (", theta_i = 20", "theta_i", false, "not_verified"),
        (", phi_i = 50", "phi_i", true, "not_verified"),
        (", phi_e = 84", "phi_e", true, "pass"),
    ] {
        let report = report(&source.replace(omit, ""));
        let check = only(&report);
        assert_eq!(check.transmittance, "pass");
        assert_eq!(check.condensation, "not_verified", "{omit}: {check:?}");
        let html = document("thermal.star", &report, Language::Slovak);
        assert!(html.contains("Zimný Glaser: neoverené"), "{omit}: {html}");
        assert_eq!(check.status, "not_verified");
        assert_eq!(check.theta_si_c.is_some(), has_temperature);
        assert_eq!(check.surface, surface);
        assert!(check.missing.join(" ").contains(reason), "{check:?}");
        assert_eq!(kinds(&report), [THERMAL_NOT_VERIFIED]);
        assert_eq!(report.exit_code(), 3);
    }
}

#[test]
fn a_timber_wall_passes_the_slovak_requirement_with_u_from_the_bounds_of_en_iso_6946() {
    let report = report(&wall("site(\"SK\")", "WALL", WINTER));
    let check = only(&report);
    // R_si = R_se = 0.13 behind the ventilated battens; R'_T 5.591, R''_T 5.270.
    let u = check.u_w_m2k.expect("U");
    assert!((u - 0.1842).abs() < 5e-4, "{check:#?}");
    assert!((check.r_m2k_w.unwrap() - 5.171).abs() < 2e-3, "{check:#?}");
    assert_eq!(check.transmittance, "pass", "{check:#?}");
    assert!(
        check
            .requirement
            .as_deref()
            .unwrap()
            .starts_with("U <= 0.22 W/(m²K), STN 73 0540-2"),
        "{check:#?}"
    );
    // Through the studs: 1 - 0.25 / (0.25 + 0.05 + 0.001 + 1.231 + 1.333 + 0.13).
    assert!((check.f_rsi.unwrap() - 0.9165).abs() < 1e-3, "{check:#?}");
    assert!(
        (check.f_rsi_cr.unwrap() - 0.7893).abs() < 1e-3,
        "{check:#?}"
    );
    assert_eq!(check.surface, "pass");
    assert_eq!(check.condensation, "pass", "{check:#?}");
    assert_eq!(check.status, "pass");
    assert!(check.missing.is_empty(), "{check:#?}");
    assert!(report.issues.is_empty(), "{:#?}", report.issues);
    assert!(report.thermal.basis[1].contains("STN 73 0540-2+Z1+Z2:2019"));
}

#[test]
fn a_small_u_is_only_an_estimate_when_the_bounds_are_too_far_apart() {
    // 10% ribs, 90% infill. Common R = 0.13 + 0.12/0.04 + 0.04 = 3.17.
    // Upper: parallel paths with R = 3.17 + 0.24/lambda and 9.17.
    // Lower: 3.17 + 0.24/(0.1*lambda + 0.9*0.04). Only rib lambda changes.
    for (lambda, upper, lower, error_pct, printed, reason) in [
        (0.13, 8.468711231, 8.067959184, 2.423414, "0,121", ""),
        (0.7928, 7.877615693, 5.251887578, 19.998686, "0,152", ""),
        (
            0.7929,
            7.877596047,
            5.251707000,
            20.000217,
            "0,152",
            "by over 20 %",
        ),
        (
            0.80,
            7.876212871,
            5.238965517,
            20.108361,
            "0,152",
            "20.11 %",
        ),
        (
            1.50,
            7.801762902,
            4.460322581,
            27.250180,
            "0,163",
            "27.25 %",
        ),
    ] {
        let layers = format!(
            r#"[
    {{"name": "ribs", "thickness": 240, "spacing": 600, "stud": 60,
      "lambda": {lambda}, "mu": 50, "infill_lambda": 0.04, "infill_mu": 10}},
    {{"name": "insulation", "thickness": 120, "lambda": 0.04, "mu": 1}},
]"#
        );
        let result = report(&wall("site(\"SK\")", &layers, WINTER));
        let json = serde_json::to_value(only(&result)).unwrap();
        let sum: f64 = upper + lower;
        assert!((100.0 * (upper - lower) / sum - error_pct).abs() < 1e-6);
        assert!((json["u_w_m2k"].as_f64().unwrap() - 2.0 / sum).abs() < 1e-9);
        let limit = json["requirement"].as_str().unwrap();
        assert!(limit.starts_with("U <= 0.22"));
        let over = error_pct > 20.0;
        for field in ["transmittance", "surface", "condensation", "status"] {
            let expected = if over { "not_verified" } else { "pass" };
            assert_eq!(json[field], expected, "{field}: {json}");
        }
        assert_eq!(result.exit_code(), if over { 3 } else { 0 });
        if over {
            assert_eq!(kinds(&result), [THERMAL_NOT_VERIFIED]);
            let why = json["missing"].to_string();
            assert!(why.contains(reason) && why.contains("over 20 %"), "{why}");
            assert!(why.contains("compute it numerically (EN ISO 10211)"));
        }
        for (language, verdict, reason) in [
            (Language::Slovak, "NEOVERENÉ", "chyba odhadu presahuje 20 %"),
            (Language::Czech, "NEOVĚŘENO", "chyba odhadu přesahuje 20 %"),
        ] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>wall S</b>")).unwrap();
            assert!(line.contains(&format!("U = {printed} W/(m²K)")), "{line}");
            if over {
                assert!(html.contains(&format!("<b>{verdict}</b>")), "{html}");
                assert!(!line.contains("vyhovuje"), "{line}");
                let (heat, status) = line.split_once("U_N — ").unwrap();
                assert!(status.starts_with(&verdict.to_lowercase()), "{line}");
                assert!(heat.contains(reason), "{line}");
                assert!(heat.contains("numerický výpočet (EN ISO 10211)"), "{line}");
            } else {
                assert!(line.contains("U_N — vyhovuje."), "{line}");
                assert!(!line.contains("EN ISO 10211"), "{line}");
            }
        }
    }
}

#[test]
fn the_returned_struct_gives_u_and_r_to_the_program() {
    let report = report(&format!(
        "{}check(T.u < 0.19 and T.r > 5.1, \"U %s\" % T.u, parts = [], hint = \"\")\n",
        wall("site(\"CZ\")", "WALL", "")
    ));
    assert!(
        !kinds(&report).contains(&"program_condition_failed"),
        "{:#?}",
        report.issues
    );
}

#[test]
fn a_thin_wall_fails_u_and_is_an_error() {
    let thin = r#"[
        {"name": "gypsum", "thickness": 12.5, "lambda": 0.25, "mu": 10},
        {"name": "frame", "thickness": 100, "spacing": 625, "lambda": 0.13, "mu": 50,
         "infill_lambda": 0.035, "infill_mu": 1},
        {"name": "osb", "thickness": 15, "lambda": 0.13, "mu": 50},
    ]"#;
    let report = report(&wall("site(\"SK\")", thin, WINTER));
    let check = only(&report);
    assert!((check.u_w_m2k.unwrap() - 0.3771).abs() < 5e-4, "{check:#?}");
    assert_eq!(check.transmittance, "fail");
    assert_eq!(check.status, "fail");
    // OSB outside the wool without a retarder inside: vapour condenses.
    assert_eq!(check.condenses_in, ["frame", "osb"], "{check:#?}");
    assert_eq!(check.condensation, "not_verified");
    assert!(
        kinds(&report).contains(&THERMAL_FAILED),
        "{:#?}",
        report.issues
    );
    assert!(!report.ok);
    // The Czech requirement for a wall is 0.30: it fails there too.
    let czech = report_of(&wall("site(\"CZ\")", thin, ", theta_i = 20"));
    assert_eq!(czech.transmittance, "fail", "{czech:#?}");
    let unknown = report_of(&wall("site(\"CZ\")", thin, ""));
    assert_eq!(unknown.u_w_m2k, czech.u_w_m2k);
    assert_eq!(unknown.transmittance, "not_verified", "{unknown:#?}");
}

fn report_of(source: &str) -> ThermalCheck {
    only(&report(source)).clone()
}

#[test]
fn a_single_board_fails_the_inner_surface() {
    let board = r#"[{"name": "board", "thickness": 20, "lambda": 0.13, "mu": 50}]"#;
    let check = report_of(&wall("site(\"CZ\")", board, WINTER));
    assert!((check.f_rsi.unwrap() - 0.4367).abs() < 1e-3, "{check:#?}");
    assert_eq!(check.surface, "fail", "{check:#?}");
}

#[test]
fn missing_values_leave_the_criteria_not_verified_and_a_warning() {
    let no_mu = r#"[
        {"name": "gypsum", "thickness": 12.5, "lambda": 0.25},
        {"name": "wool", "thickness": 200, "lambda": 0.035, "mu": 1},
    ]"#;
    let report = report(&wall("", no_mu, WINTER));
    let check = only(&report);
    assert!(check.u_w_m2k.is_some());
    assert_eq!(check.transmittance, "not_verified");
    assert_eq!(check.condensation, "not_verified");
    assert_eq!(check.status, "not_verified");
    let missing = check.missing.join("\n");
    assert!(missing.contains("no site(country)"), "{missing}");
    assert!(missing.contains("layer \"gypsum\" has no mu"), "{missing}");
    assert_eq!(kinds(&report), [THERMAL_NOT_VERIFIED]);
    assert!(report.ok);

    let no_lambda = r#"[{"name": "wool", "thickness": 200, "mu": 1}]"#;
    let check = report_of(&wall("site(\"SK\")", no_lambda, ""));
    assert_eq!(check.u_w_m2k, None);
    let missing = check.missing.join("\n");
    assert!(
        missing.contains("layer \"wool\" has no lambda"),
        "{missing}"
    );
    assert!(missing.contains("no theta_e"), "{missing}");
}

#[test]
fn winter_surface_requires_a_warmer_interior() {
    let source = wall("site(\"SK\")", SOLID_WALL, WINTER);
    let winter = report(&source);
    let reference = only(&winter);
    assert_eq!(reference.surface, "pass");
    assert!((reference.f_rsi_cr.unwrap() - 0.789).abs() < 0.0005);
    assert_eq!(winter.exit_code(), 0);
    for inside in [10, 5] {
        let result = report(&source.replace(
            "theta_i = 20, theta_e = -15",
            &format!("theta_i = {inside}, theta_e = 10"),
        ));
        let check = only(&result);
        assert_eq!(check.u_w_m2k, reference.u_w_m2k);
        assert_eq!(check.transmittance, "pass");
        assert_eq!(check.f_rsi_cr, None);
        assert_eq!(result.exit_code(), 3);
        let json = serde_json::to_value(check).unwrap();
        assert_eq!(json["surface"], "not_verified");
        assert_eq!(json["status"], "not_verified");
        assert!(json.get("f_rsi_cr").is_none());
        assert!(json["missing"].to_string().contains("theta_i > theta_e"));
        for (language, reason, verdict) in [
            (
                Language::Slovak,
                "zimná kontrola vyžaduje θi &gt; θe",
                "NEOVERENÉ",
            ),
            (
                Language::Czech,
                "zimní kontrola vyžaduje θi &gt; θe",
                "NEOVĚŘENO",
            ),
        ] {
            let html = document("thermal.star", &result, language);
            let surface = format!("f_Rsi,cr: — ({reason}) — {}.", verdict.to_lowercase());
            assert!(html.contains(&surface), "{html}");
            assert!(html.contains(&format!("<b>{verdict}</b>")), "{html}");
        }
    }
}

#[test]
fn winter_glaser_detects_condensation_between_layer_samples() {
    // R = 5. At 155 mm vapour exceeds saturation, unlike at 150 and 160 mm.
    let excess = |x: f64| {
        let theta = 20.0 - 29.0 * (0.13 + 5.0 * x) / 5.17;
        (1.0 - x) * 0.60 * c6_sat(20.0) + x * 0.83 * c6_sat(-9.0) - c6_sat(theta)
    };
    assert!(excess(0.75) < 0.0 && excess(0.775) > 0.0 && excess(0.8) < 0.0);
    let layers = r#"[{"name": "wool", "thickness": 200, "lambda": 0.04, "mu": 1}]"#;
    for site in ["site(\"SK\")", "site(\"CZ\")"] {
        let source = wall(
            site,
            layers,
            ", theta_i = 20, theta_e = -9, phi_i = 60, phi_e = 83",
        );
        let wet = report(&source);
        let check = only(&wet);
        assert_eq!(check.transmittance, "pass");
        assert_eq!(check.surface, "pass");
        assert_eq!(check.condensation, "not_verified", "{site}: {check:?}");
        assert_eq!(check.condenses_in, ["wool"]);
        assert_eq!(wet.exit_code(), 3);
        let dry = report(&source.replace("phi_i = 60", "phi_i = 59"));
        assert_eq!(only(&dry).condensation, "pass");
        assert_eq!(dry.exit_code(), 0);
        for (language, found) in [
            (Language::Slovak, "Zimný Glaser: zistená kondenzácia"),
            (Language::Czech, "Zimní Glaser: zjištěna kondenzace"),
        ] {
            assert!(document("thermal.star", &wet, language).contains(found));
        }
    }
}

#[test]
fn no_condensing_interface_does_not_hide_winter_condensation_inside_a_layer() {
    let layers = r#"[
        {"name": "inner wool", "thickness": 100, "lambda": 0.04, "mu": 1},
        {"name": "outer wool", "thickness": 100, "lambda": 0.04, "mu": 1},
    ]"#;
    for (rh, january, wet) in [(60, 60, true), (59, 59, false), (59, 60, false)] {
        let excess = |rh: i32, mm: f64| {
            let x = mm / 200.0;
            let theta = 20.0 - 29.0 * (0.13 + 5.0 * x) / 5.17;
            (1.0 - x) * f64::from(rh) / 100.0 * c6_sat(20.0) + x * 0.83 * c6_sat(-9.0)
                - c6_sat(theta)
        };
        assert!(excess(rh, 100.0) < 0.0);
        assert_eq!(excess(rh, 155.0) > 0.0, wet);
        if january != rh {
            // Apply the winter profile to January for comparison, not as an annual check.
            assert!((excess(january, 100.0) + 68.365).abs() < 0.001);
            assert!((excess(january, 155.0) - 0.428).abs() < 0.001);
        }
        let inputs = format!(
            r#", theta_i = 20, theta_e = -9, phi_i = {rh}, phi_e = 83,
            monthly_climate = [{{"month": 1, "theta_i": 20, "theta_e": -9, "phi_i": {january}, "phi_e": 83}}] +
                [{{"month": m, "theta_i": 20, "theta_e": 15, "phi_i": 40, "phi_e": 40}} for m in range(2, 13)]"#
        );
        for site in ["site(\"SK\")", "site(\"CZ\")"] {
            let result = report(&wall(site, layers, &inputs));
            let check = serde_json::to_value(only(&result)).unwrap();
            assert_eq!(check["monthly_climate_supplied"], true);
            assert_eq!(
                check["annual_balance"],
                serde_json::json!({"status": "not_verified", "reason": "no_condensing_interface"})
            );
            let status = if wet { "not_verified" } else { "pass" };
            if january != rh {
                assert!(result.thermal.basis.iter().any(|line| {
                    line.contains("design state, not the whole year")
                        && line.contains("layer interfaces only, not layer interiors")
                }));
            }
            assert_eq!(check["condensation"], status, "{site} {rh}%: {check}");
            assert_eq!(check["status"], status);
            if wet {
                assert_eq!(check["condenses_in"], serde_json::json!(["outer wool"]));
            } else {
                assert!(check.get("condenses_in").is_none());
            }
            assert_eq!(kinds(&result).contains(&THERMAL_NOT_VERIFIED), wet);
            let code = if wet { 3 } else { 0 };
            assert_eq!(result.exit_code(), code);
            for (language, found, dry, annual) in [
                (
                    Language::Slovak,
                    "Zimný Glaser: zistená kondenzácia",
                    "Zimný Glaser: bez kondenzácie",
                    "Ročná bilancia vlhkosti: neoverené (nezistilo sa kondenzačné rozhranie)",
                ),
                (
                    Language::Czech,
                    "Zimní Glaser: zjištěna kondenzace",
                    "Zimní Glaser: bez kondenzace",
                    "Roční bilance vlhkosti: neověřeno (nebylo zjištěno kondenzační rozhraní)",
                ),
            ] {
                let html = document("thermal.star", &result, language);
                assert_eq!(html.contains(found), wet, "{html}");
                assert_eq!(html.contains(dry), !wet, "{html}");
                assert!(html.contains(annual) && !html.contains("vyschlo"), "{html}");
                assert!(html.contains(&format!("(návratový kód {code})")));
                if january != rh {
                    assert!(result.ok && result.errors == 0 && result.warnings == 0);
                    assert!(html.contains("Statika: <b>BEZ STATICKÉHO POSUDKU</b>"));
                    let (design, scope, compliance) = match language {
                        Language::Slovak => (
                            "v návrhovom stave",
                            "Mesačný výpočet kontroluje iba rozhrania medzi vrstvami, nie vnútro vrstiev.",
                            "Úplné splnenie STN/ČSN 73 0540-2: neoverené.",
                        ),
                        Language::Czech => (
                            "v návrhovém stavu",
                            "Měsíční výpočet kontroluje pouze rozhraní mezi vrstvami, nikoli vnitřek vrstev.",
                            "Úplné splnění STN/ČSN 73 0540-2: neověřeno.",
                        ),
                    };
                    assert!(html.contains(&format!("{dry} {design}. {annual}. {scope}")));
                    assert!(html.contains(compliance));
                }
            }
        }
    }
}

#[test]
fn winter_glaser_requires_a_warmer_interior_but_keeps_wet_layers() {
    for (ti, te, rh, wet) in [
        (5, 10, 70, false),
        (10, 10, 84, false),
        (5, 10, 84, true),
        (20, -15, 84, false),
    ] {
        let inputs = format!(", theta_i = {ti}, theta_e = {te}, phi_i = 50, phi_e = {rh}");
        let result = report(&wall("site(\"SK\")", SOLID_WALL, &inputs));
        let json = serde_json::to_value(only(&result)).unwrap();
        for (language, label, dry, unknown, found) in [
            (
                Language::Slovak,
                "Zimný Glaser",
                "bez kondenzácie",
                "neoverené (θi ≤ θe)",
                "zistená kondenzácia",
            ),
            (
                Language::Czech,
                "Zimní Glaser",
                "bez kondenzace",
                "neověřeno (θi ≤ θe)",
                "zjištěna kondenzace",
            ),
        ] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>wall S</b>")).unwrap();
            let outcome = if ti > te { dry } else { unknown };
            assert!(
                line.contains(&format!("{label}: {outcome}")),
                "{json}\n{line}"
            );
            assert_eq!(line.contains(found), wet, "{line}");
        }
        if ti <= te {
            let reasons = json["missing"].to_string();
            assert!(reasons.contains("condensation checks require theta_i > theta_e"));
            assert!(!reasons.contains("design winter state"));
        }
        if wet {
            assert_eq!(json["condenses_in"], serde_json::json!(["masonry", "wool"]));
        } else {
            assert!(json.get("condenses_in").is_none());
        }
        let expected = if ti > te { "pass" } else { "not_verified" };
        assert_eq!(json["condensation"], expected);
        assert_eq!(json["status"], expected);
        assert_eq!(result.exit_code(), if ti > te { 0 } else { 3 });
    }
}

#[test]
fn summer_months_do_not_require_a_winter_gradient() {
    let source = C2_NORMAL
        .replace("(7, 19,", "(7, 24.5,")
        .replace("(8, 19,", "(8, 27,");
    let result = report(&source);
    let annual = serde_json::to_value(&only(&result).annual_balance).unwrap();
    assert_eq!(annual["status"], "calculated", "{annual}");
    assert_eq!(annual["months"].as_array().unwrap().len(), 12);
}

#[test]
fn surface_print_and_issues_use_the_compared_thousandths() {
    // U fails in both cases. The second wall has f = 0.7875, printed as 0.787 by direct formatting.
    for (mm, raw, surface, diagnostic, printed) in [
        (
            35.8,
            0.7890295358649789,
            "pass",
            "f_Rsi 0.789 >= 0.789",
            "f_Rsi = 0,789 ≥ f_Rsi,cr = 0,789 — vyhovuje.",
        ),
        (
            35.45882352941176,
            0.7875,
            "fail",
            "f_Rsi 0.788 < 0.789",
            "f_Rsi = 0,788 &lt; f_Rsi,cr = 0,789 — nevyhovuje.",
        ),
    ] {
        let result = report(&format!(
            r#"site("SK")
thermal_check("edge", element = "wall", theta_i = 20, theta_e = -15, phi_i = 50, phi_e = 80,
    layers = [{{"name": "wool", "thickness": {mm}, "lambda": 0.04, "mu": 1}}])
"#
        ));
        let json = serde_json::to_value(&result).unwrap();
        let check = &json["thermal"]["buildups"][0];
        assert_eq!(check["transmittance"], "fail");
        assert_eq!(check["surface"], surface, "{check}");
        assert_eq!(result.exit_code(), 1);
        let f = check["f_rsi"].as_f64().unwrap();
        let cr = check["f_rsi_cr"].as_f64().unwrap();
        assert!((f - raw).abs() < 1e-14, "{check}");
        assert!((cr - 0.78927452293145).abs() < 1e-14, "{check}");
        let issue = json["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == THERMAL_FAILED)
            .unwrap();
        let message = issue["message"].as_str().unwrap();
        assert!(message.contains(diagnostic), "{check} {message}");
        let warning = diagnostic.replace('<', "&lt;").replace('>', "&gt;");
        for language in [Language::Slovak, Language::Czech] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>edge</b>")).unwrap();
            assert!(line.contains(printed), "{line}");
            assert!(html.contains(&warning), "{warning}");
        }
    }
}

#[test]
fn printable_surface_depends_on_indoor_humidity_even_when_u_passes() {
    let source = wall("site(\"SK\")", SOLID_WALL, WINTER);
    for (humidity, surface, comparison) in [
        (", phi_i = 50", "pass", " ≥ f_Rsi,cr = 0,789"),
        (", phi_i = 75", "fail", " &lt; f_Rsi,cr = 0,970"),
        ("", "not_verified", "; f_Rsi,cr: —"),
    ] {
        let result = report(&source.replace(", phi_i = 50", humidity));
        let check = only(&result);
        assert_eq!(check.transmittance, "pass");
        assert_eq!(check.surface, surface);
        assert_eq!(check.f_rsi_cr.is_none(), humidity.is_empty());
        for (language, label, unknown) in [
            (Language::Czech, "Vnitřní povrch", "neověřeno"),
            (Language::Slovak, "Vnútorný povrch", "neoverené"),
        ] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>wall S</b>")).unwrap();
            let verdict = match surface {
                "pass" => "vyhovuje",
                "fail" => "nevyhovuje",
                _ => unknown,
            };
            let expected =
                format!("{label}: θsi = 18,29 °C; f_Rsi = 0,951{comparison} — {verdict}.");
            assert!(line.contains("U = 0,200 W/(m²K)"), "{line}");
            assert!(line.contains(&expected), "{expected}\n{line}");
        }
    }
}

#[test]
fn czech_wall_u_requires_an_indoor_temperature_in_range() {
    let source = wall("site(\"CZ\")", SOLID_WALL, WINTER);
    for (input, valid) in [
        (", theta_i = 18", true),
        (", theta_i = 22", true),
        (", theta_i = 17", false),
        (", theta_i = 23", false),
        ("", false),
    ] {
        let result = report(&source.replace(", theta_i = 20", input));
        let json = serde_json::to_value(only(&result)).unwrap();
        assert!((json["u_w_m2k"].as_f64().unwrap() - 1.0 / 4.99).abs() < 1e-9);
        let expected = if valid { "pass" } else { "not_verified" };
        assert_eq!(json["transmittance"], expected, "{input}: {json}");
        if valid {
            assert!(json["requirement"].as_str().unwrap().contains("U <= 0.30"));
        } else {
            assert!(json.get("requirement").is_none());
            assert_eq!(json["status"], "not_verified");
            let missing = json["missing"].to_string();
            let reason = if input.is_empty() {
                "no theta_i".to_owned()
            } else {
                input.replace(", theta_i =", "theta_i is")
            };
            assert!(missing.contains("U_N,20") && missing.contains("18-22 °C"));
            assert!(missing.contains(&reason), "{missing}");
        }
        for (language, absent, outside, unknown) in [
            (
                Language::Slovak,
                "chýba θi; platí pre",
                "θi mimo rozsahu",
                "neoverené",
            ),
            (
                Language::Czech,
                "chybí θi; platí pro",
                "θi mimo rozsah",
                "neověřeno",
            ),
        ] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>wall S</b>")).unwrap();
            assert!(line.contains("U = 0,200 W/(m²K)"), "{line}");
            if valid {
                let limit = "U ≤ 0,30 W/(m²K), ČSN 73 0540-2:2011 tab. 3, U_N,20 — vyhovuje.";
                assert!(line.contains(limit), "{line}");
            } else {
                let why = if input.is_empty() { absent } else { outside };
                let message = format!("U_N,20 ({why} 18–22 °C) — {unknown}.");
                assert!(line.contains(&message), "{line}");
                assert!(!line.contains("U ≤"), "{line}");
            }
        }
    }
}

#[test]
fn printable_transmittance_uses_the_site_not_the_sheet_language() {
    let source = r#"
thermal_check("A & B", element = "wall", layers = [{"name": "wool", "thickness": 160, "lambda": 0.04}])
thermal_check("floor", element = "floor_on_ground", layers = [{"name": "xps", "thickness": 120, "lambda": 0.04}])
"#;
    // Wall U = 1/4.17; floor R = 3 without surfaces, U = 1/3.17.
    let sk = report(&format!("site(\"SK\")\n{source}"));
    let cz_source = source.replace("element =", "theta_i = 20, element =");
    let cz = report(&format!("site(\"CZ\")\n{cz_source}"));
    assert_eq!(sk.thermal.buildups[0].transmittance, "fail");
    assert_eq!(cz.thermal.buildups[0].transmittance, "pass");
    assert_eq!(sk.thermal.buildups[1].transmittance, "pass");
    assert_eq!(sk.thermal.buildups[1].status, "not_verified");
    for (language, heat, limit) in [
        (Language::Slovak, "Prechod tepla", "požiadavka"),
        (Language::Czech, "Prostup tepla", "požadavek"),
    ] {
        let slovak = document("thermal.star", &sk, language);
        let czech = document("thermal.star", &cz, language);
        for (html, name, value, requirement, result) in [
            (
                &slovak,
                "A &amp; B",
                "U = 0,240 W/(m²K)",
                "U ≤ 0,22 W/(m²K), STN 73 0540-2+Z1+Z2:2019 tab. 1, U_N",
                "nevyhovuje",
            ),
            (
                &slovak,
                "floor",
                "R = 3,000 m²K/W",
                "R ≥ 2,50 m²K/W, STN 73 0540-2+Z1+Z2:2019 tab. A.1, R_N",
                "vyhovuje",
            ),
            (
                &czech,
                "A &amp; B",
                "U = 0,240 W/(m²K)",
                "U ≤ 0,30 W/(m²K), ČSN 73 0540-2:2011 tab. 3, U_N,20",
                "vyhovuje",
            ),
            (
                &czech,
                "floor",
                "U = 0,315 W/(m²K)",
                "U ≤ 0,45 W/(m²K), ČSN 73 0540-2:2011 tab. 3, U_N,20",
                "vyhovuje",
            ),
        ] {
            let expected =
                format!("<b>{name}</b> — {heat}: {value}; {limit}: {requirement} — {result}.");
            assert!(html.contains(&expected), "{expected}\n{html}");
        }
    }
}

#[test]
fn heat_transfer_print_and_issues_use_the_compared_thousandths() {
    for (country, thickness, expected_raw, displayed, verdict) in [
        ("SK", 99.979, 2.499475, "2.499", "fail"),
        ("SK", 99.98, 2.4995, "2.500", "pass"),
        ("SK", 99.981, 2.499525, "2.500", "pass"),
        ("CZ", 126.312, 0.3004988280545706, "0.300", "pass"),
        ("CZ", 126.31148086522464, 0.3005, "0.301", "fail"),
        ("CZ", 126.311, 0.3005010855601716, "0.301", "fail"),
    ] {
        let (element, field, symbol, unit, requirement) = if country == "SK" {
            ("floor_on_ground", "r_m2k_w", "R", "m²K/W", "R >= 2.50")
        } else {
            ("wall", "u_w_m2k", "U", "W/(m²K)", "U <= 0.30")
        };
        let result = report(&format!(
            r#"site("{country}")
thermal_check("edge", element = "{element}", theta_i = 20,
    layers = [{{"name": "xps", "thickness": {thickness}, "lambda": 0.04}}])
"#
        ));
        let json = serde_json::to_value(&result).unwrap();
        let check = &json["thermal"]["buildups"][0];
        let raw = check[field].as_f64().unwrap();
        assert!((raw - expected_raw).abs() < 1e-14, "{check}");
        assert_eq!(check["transmittance"], verdict, "{check}");
        let failed = verdict == "fail";
        let issue = json["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == THERMAL_FAILED);
        assert_eq!(issue.is_some(), failed, "{}", json["issues"]);
        let diagnostic = format!("{symbol} fails ({symbol} {displayed} {unit}");
        if let Some(issue) = issue {
            let expected = format!("{diagnostic}, {requirement} {unit}");
            assert!(
                issue["message"].as_str().unwrap().contains(&expected),
                "{issue}"
            );
        }
        let measured = format!("{symbol} = {} {unit}", displayed.replace('.', ","));
        let limit = requirement
            .replace(">=", "≥")
            .replace("<=", "≤")
            .replace('.', ",");
        let status = if failed { "nevyhovuje" } else { "vyhovuje" };
        for language in [Language::Slovak, Language::Czech] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>edge</b>")).unwrap();
            assert!(line.contains(&measured), "{line}");
            assert!(line.contains(&limit), "{line}");
            assert!(line.contains(&format!(" — {status}.")), "{line}");
            assert_eq!(html.contains(&diagnostic), failed, "{diagnostic}");
        }
    }
}

#[test]
fn failed_ground_floor_issue_matches_the_site_requirement_in_both_languages() {
    // SK: R = 0.08/0.04. CZ: U = 1/(0.06/0.04 + 0.17).
    for (country, thickness, diagnostic, measured, required) in [
        (
            "CZ",
            60,
            "U fails (U 0.599 W/(m²K), U <= 0.45 W/(m²K), ČSN 73 0540-2:2011 table 3, U_N,20",
            "U = 0,599 W/(m²K)",
            "U ≤ 0,45 W/(m²K), ČSN 73 0540-2:2011 tab. 3, U_N,20",
        ),
        (
            "SK",
            80,
            "R fails (R 2.000 m²K/W, R >= 2.50 m²K/W, STN 73 0540-2+Z1+Z2:2019 table A.1, R_N",
            "R = 2,000 m²K/W",
            "R ≥ 2,50 m²K/W, STN 73 0540-2+Z1+Z2:2019 tab. A.1, R_N",
        ),
    ] {
        let result = report(&format!(
            r#"site("{country}")
thermal_check("floor", element = "floor_on_ground", theta_i = 20,
    layers = [{{"name": "xps", "thickness": {thickness}, "lambda": 0.04}}])
"#
        ));
        assert_eq!(only(&result).transmittance, "fail");
        assert_eq!(only(&result).status, "fail");
        assert_eq!(result.exit_code(), 1);
        let json = serde_json::to_value(&result).unwrap();
        let issue = json["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|issue| issue["kind"] == THERMAL_FAILED)
            .unwrap();
        let message = issue["message"].as_str().unwrap();
        for (language, limit) in [
            (Language::Slovak, "požiadavka"),
            (Language::Czech, "požadavek"),
        ] {
            let html = document("thermal.star", &result, language);
            let summary = format!("{measured}; {limit}: {required} — nevyhovuje.");
            assert!(html.contains(&summary), "{html}");
            let decoded = html
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"");
            assert!(decoded.contains(message), "{html}");
        }
        assert!(message.contains(diagnostic), "{message}");
    }
}

#[test]
fn printable_transmittance_without_a_requirement_is_not_a_pass() {
    let result = report(&wall("", SOLID_WALL, WINTER));
    assert_eq!(only(&result).requirement, None);
    assert_eq!(only(&result).transmittance, "not_verified");
    for (language, expected) in [
        (
            Language::Czech,
            "Prostup tepla: U = 0,200 W/(m²K); požadavek: chybí — neověřeno.",
        ),
        (
            Language::Slovak,
            "Prechod tepla: U = 0,200 W/(m²K); požiadavka: chýba — neoverené.",
        ),
    ] {
        let html = document("thermal.star", &result, language);
        let line = html
            .lines()
            .find(|line| line.contains("<b>wall S</b>"))
            .unwrap();
        assert!(
            line.starts_with(&format!("<p><b>wall S</b> — {expected}")),
            "{line}"
        );
    }
}

#[test]
fn a_slovak_floor_on_the_ground_is_checked_by_its_resistance() {
    let floor = r#"[
        {"name": "screed", "thickness": 50, "lambda": 1.3, "mu": 50},
        {"name": "xps", "thickness": 100, "lambda": 0.034, "mu": 100},
    ]"#;
    for extra in [WINTER, ""] {
        let result = report(&format!(
            "site(\"SK\")\nthermal_check(\"floor\", layers = {floor}, element = \"floor_on_ground\"{extra})\n"
        ));
        let check = only(&result);
        // 0.05 / 1.3 + 0.1 / 0.034 = 2.98 m²K/W, at least 2.50.
        assert!((check.r_m2k_w.unwrap() - 2.980).abs() < 2e-3, "{check:#?}");
        assert_eq!(check.transmittance, "pass");
        let requirement = check.requirement.as_deref().unwrap();
        assert!(requirement.starts_with("R >= 2.50"));
        assert_eq!(check.theta_si_c, None);
        assert_eq!(check.surface, "not_verified");
        assert_eq!(check.condensation, "not_verified");
        assert_eq!(check.status, "not_verified");
        assert_eq!(result.exit_code(), 3);
        let json = serde_json::to_value(&result).unwrap();
        let issue = json["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|issue| issue["kind"] == THERMAL_NOT_VERIFIED)
            .unwrap();
        let message = issue["message"].as_str().unwrap();
        assert!(
            message.contains("ground's temperature is not modelled"),
            "{issue}"
        );
        assert_eq!(
            serde_json::to_value(&check.annual_balance).unwrap()["reason"],
            "missing_climate"
        );
        assert!(!message.contains("no theta_e"), "{issue}");
        assert_eq!(
            issue["hint"],
            "Assess the inner surface and condensation separately using a model that accounts for ground temperature."
        );
        let ordinary = report(&wall("site(\"SK\")", SOLID_WALL, extra));
        for (language, verdict, reason) in [
            (
                Language::Slovak,
                "Vnútorný povrch: nevypočítané — neoverené. Zimný Glaser: neoverené.",
                "Program nemodeluje teplotu zeminy potrebnú na overenie povrchu a kondenzácie. Vonkajšia teplota θe ju nenahrádza.",
            ),
            (
                Language::Czech,
                "Vnitřní povrch: nevypočteno — neověřeno. Zimní Glaser: neověřeno.",
                "Program nemodeluje teplotu zeminy potřebnou k ověření povrchu a kondenzace. Venkovní teplota θe ji nenahrazuje.",
            ),
        ] {
            let html = document("thermal.star", &result, language);
            let line = html.lines().find(|s| s.contains("<b>floor</b>")).unwrap();
            assert!(line.contains("R = 2,980 m²K/W"), "{line}");
            assert!(line.contains("R ≥ 2,50 m²K/W"), "{line}");
            let expected = format!(" — vyhovuje. {verdict} {reason}");
            assert!(line.contains(&expected), "{line}");
            assert!(!document("thermal.star", &ordinary, language).contains("zeminy"));
        }
    }
}

#[test]
fn ground_advice_does_not_hide_missing_site_or_wall_temperature() {
    let floor = report(&format!(
        "thermal_check(\"floor\", layers = {SOLID_WALL}, element = \"floor_on_ground\"{WINTER})\n"
    ));
    let wall = report(&wall(
        "site(\"SK\")",
        SOLID_WALL,
        ", theta_i = 20, phi_i = 50, phi_e = 84",
    ));
    for (result, reason, advice, absent) in [
        (&floor, "no site(country)", "no site(country)", "theta_e"),
        (&wall, "no theta_e:", "theta_e", "ground"),
    ] {
        assert_eq!(result.exit_code(), 3);
        let json = serde_json::to_value(&result.issues).unwrap();
        let issue = json
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == THERMAL_NOT_VERIFIED)
            .unwrap();
        assert!(
            issue["message"].as_str().unwrap().contains(reason),
            "{issue}"
        );
        let hint = issue["hint"].as_str().unwrap();
        assert!(hint.contains(advice) && !hint.contains(absent), "{hint}");
        for language in [Language::Slovak, Language::Czech] {
            let html = document("thermal.star", result, language);
            assert!(html.contains(reason), "{html}");
        }
    }
}

#[test]
fn wrong_inputs_are_refused() {
    let one = r#"[{"name": "wool", "thickness": 200, "lambda": 0.035, "mu": 1}]"#;
    let refused = |source: String, expected: &str| {
        let message = error(&source);
        assert!(message.contains(expected), "{message}");
    };
    refused(
        format!("thermal_check(\"a\", layers = {one}, element = \"window\")"),
        "element must be one of",
    );
    refused(
        "thermal_check(\"a\", layers = [{\"name\": \"x\", \"thickness\": 10, \"lambda\": 0.1, \"r\": 1}], element = \"wall\")".to_owned(),
        "takes lambda or r, not both",
    );
    refused(
        "thermal_check(\"a\", layers = [{\"name\": \"x\", \"thickness\": 10, \"mu\": 0.5}], element = \"wall\")".to_owned(),
        "mu is at least 1",
    );
    // Review 2026-11-20 ac P3: r 9.0 on 20 mm of air gave U 0.108.
    refused(
        "thermal_check(\"a\", layers = [{\"name\": \"air\", \"thickness\": 20, \"r\": 9.0, \"mu\": 1}], element = \"wall\")".to_owned(),
        "at most 0.175 m²K/W (EN ISO 6946 Table 8)",
    );
    // Review 2026-11-21 ac P3: Table 8 gives 5 mm of air 0.11, not 0.23.
    // R1122ac, review §4 P3: its column is the way heat flows through the
    // element, sideways through a wall (0.18 from 25 mm), up through a roof
    // (0.16 from 15 mm), down through a floor (up to 0.23).
    let air = |element: &str, thickness: f64, r: f64| {
        format!(
            "thermal_check(\"a\", layers = [{{\"name\": \"air\", \"thickness\": {thickness}, \"r\": {r}, \"mu\": 1}}], element = \"{element}\")"
        )
    };
    refused(
        air("wall", 5.0, 0.2),
        "at most 0.110 m²K/W (EN ISO 6946 Table 8)",
    );
    refused(air("wall", 25.0, 0.19), "at most 0.180 m²K/W");
    refused(air("wall", 400.0, 0.23), "at most 0.180 m²K/W");
    refused(air("roof", 15.0, 0.17), "at most 0.160 m²K/W");
    refused(air("steep_roof", 300.0, 0.23), "at most 0.160 m²K/W");
    refused(
        air("floor_over_exterior", 400.0, 0.24),
        "at most 0.230 m²K/W",
    );
    for (element, thickness, r) in [
        ("wall", 5.0, 0.11),
        ("wall", 8.5, 0.139),
        ("wall", 300.0, 0.18),
        ("wall", 400.0, 0.18),
        ("roof", 100.0, 0.16),
        ("floor_over_exterior", 300.0, 0.23),
        ("floor_over_exterior", 400.0, 0.23),
    ] {
        let check = report_of(&air(element, thickness, r));
        assert!(
            check.u_w_m2k.is_some(),
            "{element} {thickness} mm, r {r}: {check:#?}"
        );
    }
    refused(
        "thermal_check(\"a\", layers = [{\"name\": \"x\", \"thickness\": 10, \"lambda\": 1e300}], element = \"wall\")".to_owned(),
        "lambda must be a finite number within ±1000000, got",
    );
    refused(
        format!("thermal_check(\"a\", layers = {one}, element = \"wall\", phi_i = 120)"),
        "phi_i must lie in",
    );
    refused(
        format!(
            "thermal_check(\"a\", layers = {one}, element = \"wall\")\nthermal_check(\"a\", layers = {one}, element = \"roof\")"
        ),
        "checked already",
    );
}

/// Review 2026-11-20 ac TH-900: a wall whose U and inner surface pass but in
/// which Glaser finds condensation is not verified, so `check` exits 3 as it
/// does for statics, not 0.
#[test]
fn a_condensing_wall_is_not_verified_and_check_exits_3() {
    let osb_outside = r#"[
        {"name": "gypsum", "thickness": 12.5, "lambda": 0.25, "mu": 10},
        {"name": "frame", "thickness": 160, "spacing": 625, "stud": 60, "lambda": 0.13, "mu": 50,
         "infill_lambda": 0.035, "infill_mu": 1},
        {"name": "osb", "thickness": 15, "lambda": 0.13, "mu": 50},
    ]"#;
    let source = wall("site(\"CZ\")", osb_outside, WINTER);
    let condensing = report(&source);
    let check = only(&condensing);
    assert_eq!(check.transmittance, "pass", "{check:#?}");
    assert_eq!(check.surface, "pass", "{check:#?}");
    assert_eq!(check.condensation, "not_verified", "{check:#?}");
    assert!(!check.condenses_in.is_empty(), "{check:#?}");
    assert_eq!(check.status, "not_verified");
    assert!(condensing.ok, "{:#?}", condensing.issues);
    assert_eq!(condensing.exit_code(), 3);
    // Review 2026-11-21 ac P3: nothing is missing here, so the advice is about
    // the condensation, not "Give what is missing (lambda and mu …)".
    let hint = &condensing.issues[0].hint;
    assert!(!hint.contains("Give what is missing"), "{hint}");
    assert!(hint.contains("vapour control layer"), "{hint}");
    assert!(hint.contains("EN ISO 13788"), "{hint}");
    // R1122ac, review §4 P3: condensing without a site, the advice names the
    // site as well as the vapour control layer.
    let no_site = report(&wall("", osb_outside, WINTER));
    let check = only(&no_site);
    assert!(!check.condenses_in.is_empty(), "{check:#?}");
    let hint = &no_site.issues[0].hint;
    assert!(hint.contains("vapour control layer"), "{hint}");
    assert!(hint.contains("no site(country)"), "{hint}");

    let directory = std::env::temp_dir().join(format!("ketchup-th900-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("wall.star");
    std::fs::write(&file, &source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
        .arg("check")
        .arg(&file)
        .arg("--summary")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    // Review 2026-11-21 ac P3: the summary showed "statics_verdict" none and
    // "ok" true and nothing of the thermal check that made it exit 3.
    let summary: serde_json::Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {output:?}"));
    assert_eq!(
        summary["thermal"],
        serde_json::json!({
            "verdict": "not_verified",
            "checked": 1,
            "pass": 0,
            "fail": 0,
            "not_verified": ["wall S"],
        }),
        "{summary:#}"
    );

    let passing = report(&wall("site(\"SK\")", "WALL", WINTER));
    assert_eq!(passing.exit_code(), 0);
}
