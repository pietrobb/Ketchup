//! The texts of the structural calculation and the thermal check (review
//! 2026-11-10 og PG-403 to PG-410): what governs, the clauses cited, a column,
//! the site in the sheet language, the thermal comparison and the brace of a
//! column.
use super::hand_calculation::run;
use ketchup_program::Report;
use ketchup_program::calculation::{Language, document};
use ketchup_program::thermal::THERMAL_FAILED;
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("calculation.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

/// A 4000 mm beam on two grounded posts under a deck with 2 kN/m² imposed
/// load and the snow of a site.
fn beam(site: &str, class: &str) -> String {
    format!(
        "SITE = {site}
load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"deck\"], source = \"test\")
area_load(\"snow\", kind = \"snow\", kn_m2 = snow_load(SITE.sk, 0), on = [\"deck\"], source = SITE.source)
timber_design({{\"{class}\": \"{class}\"}})
box(\"post a\", (100, 100, 2000), material = \"{class}\", grounded = True)
box(\"post b\", (100, 100, 2000), at = (3900, 0, 0), material = \"{class}\", grounded = True)
box(\"beam\", (4000, 100, 200), at = (0, 0, 2000), material = \"{class}\", tags = [\"frame\"])
box(\"deck\", (4000, 600, 20), at = (0, -250, 2200), material = \"OSB\", tags = [\"deck\"])
"
    )
}

const CZECH_SITE: &str =
    "site(\"CZ\", municipality = \"Brno\", altitude = 237, snow_zone = \"II\")";
const SLOVAK_SITE: &str =
    "site(\"SK\", municipality = \"Poprad\", altitude = 672, snow_zone = \"2\")";

/// A C24 post 60 x 140 x 3000 on a grounded slab under a deck.
const POST: &str = "load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"heavy\", kind = \"imposed\", kn_m2 = 200.0, on = [\"deck\"], source = \"test\")
timber_design({\"C24\": \"C24\"})
box(\"slab\", (300, 300, 50), at = (-100, -80, 0), material = \"C24\", grounded = True)
box(\"post\", (60, 140, 3000), at = (0, 0, 50), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (60, 140, 20), at = (0, 0, 3050), material = \"OSB\", tags = [\"deck\"])
";

fn section<'a>(html: &'a str, part: &str) -> &'a str {
    let start = html
        .find(&format!(". {part} ("))
        .unwrap_or_else(|| panic!("no section of {part}:\n{html}"));
    let end = html[start..].find("</section>").expect("the section ends") + start;
    &html[start..end]
}

/// PG-403: "(rozhoduje)" went by the check's name, so every bearing row said
/// it governs when bearing did.
#[test]
fn only_the_highest_row_of_the_governing_check_says_it_governs() {
    let mut report = report(&beam(CZECH_SITE, "C24"));
    let beam = report
        .design
        .members
        .iter_mut()
        .find(|m| m.part == "beam")
        .expect("the beam is checked");
    // A member bearing at several places has a bearing row for each.
    let mut lower = beam
        .checks
        .iter()
        .find(|check| check.name == "bearing")
        .expect("a bearing row")
        .clone();
    lower.utilization /= 2.0;
    beam.checks.push(lower);
    let bearings: Vec<f64> = beam
        .checks
        .iter()
        .filter(|check| check.name == "bearing")
        .map(|check| check.utilization)
        .collect();
    assert!(bearings.len() >= 2, "{beam:?}");
    beam.governing = Some("bearing".to_owned());
    let highest = bearings.iter().copied().fold(f64::MIN, f64::max);
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "beam");
    assert_eq!(text.matches("(rozhoduje)").count(), 1, "{text}");
    let row = text
        .lines()
        .find(|line| line.contains("(rozhoduje)"))
        .expect("the governing row");
    let shown = format!("{highest:.3}").replace('.', ",");
    assert!(row.contains(&format!(">{shown}</td>")), "{row}");
}

/// PG-404: k_h of glulam is 3.3 (3.2); the instantaneous deflection does not
/// follow equation (2.2), which gives u_fin.
#[test]
fn bending_cites_the_size_factor_of_its_product_and_u_inst_no_u_fin_equation() {
    let solid = report(&beam(CZECH_SITE, "C24"));
    let html = document("calculation.star", &solid, Language::Slovak);
    let text = section(&html, "beam");
    assert!(text.contains("k_h 3.2 (3.1)"), "{text}");
    assert!(!text.contains("2.2.3 (2.2)"), "{text}");
    assert!(text.contains("EN 1995-1-1 2.2.3, 7.2 tab. 7.2"), "{text}");

    let glulam = report(&beam(CZECH_SITE, "GL24h"));
    let html = document("calculation.star", &glulam, Language::Slovak);
    let text = section(&html, "beam");
    assert!(text.contains("k_h 3.3 (3.2)"), "{text}");
    assert!(!text.contains("k_h 3.2 (3.1)"), "{text}");
}

/// PG-405: a column is not checked for lateral torsional buckling, so its
/// section does not say how it is.
#[test]
fn a_column_says_nothing_of_lateral_torsional_buckling() {
    let report = report(POST);
    let post = report
        .design
        .members
        .iter()
        .find(|m| m.part == "post")
        .expect("the post is checked");
    assert_eq!(post.role, "column", "{post:?}");
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "post");
    assert!(text.contains("(stĺp)"), "{text}");
    assert!(!text.contains("klopenie"), "{text}");
    assert!(!text.contains("Zaistené úseky"), "{text}");
}

/// PG-408: brace() on a column said the brace "is not anchored"; the reason is
/// that the check of a column does not use bracing.
#[test]
fn a_brace_declared_on_a_column_says_a_column_is_not_braced() {
    let source = format!(
        "{POST}box(\"wall\", (60, 100, 3000), at = (0, 400, 50), material = \"C24\", grounded = True)
box(\"rail\", (60, 400, 60), at = (0, 140, 1500), material = \"C24\")
joint(\"rail\", \"post\", kind = \"screw\")
joint(\"rail\", \"wall\", kind = \"screw\")
brace([\"post\"], by = [\"rail\"], edge = \"top\")
"
    );
    let report = report(&source);
    let ignored: Vec<&str> = report
        .issues
        .iter()
        .filter(|issue| issue.kind == "declared_bracing_ignored")
        .map(|issue| issue.message.as_str())
        .collect();
    assert!(
        ignored
            .iter()
            .any(|message| message.contains("post is a column")),
        "{ignored:?}"
    );
    assert!(
        ignored
            .iter()
            .all(|message| !message.contains("not anchored")),
        "{ignored:?}"
    );
}

/// The calculation before its basis, which it quotes in English as such.
fn body(html: &str) -> &str {
    &html[..html.find("<h2>Podklady výpočtu</h2>").expect("a basis")]
}

/// PG-406: the site line was English inside a Slovak or Czech calculation.
#[test]
fn the_site_is_written_in_the_sheet_language() {
    let report = report(&beam(SLOVAK_SITE, "C24"));
    let html = document("calculation.star", &report, Language::Slovak);
    let text = body(&html);
    assert!(
        text.contains("Miesto stavby: SK, Poprad, 672 m n. m."),
        "{text}"
    );
    assert!(text.contains("snehová oblasť 2"), "{text}");
    assert!(
        text.contains("γ_M a ψ z národných príloh SK: nezadané"),
        "{text}"
    );
    assert!(text.contains("EN 1995-1-1 tab. 3.1"), "{text}");
    assert!(text.contains("do 1000 m n. m."), "{text}");
    for english in [
        "above sea level",
        "snow zone",
        "recommended values",
        "at most",
    ] {
        assert!(!text.contains(english), "{english}: {text}");
    }

    let report = self::report(&beam(CZECH_SITE, "C24"));
    let html = document("calculation.star", &report, Language::Czech);
    let text = body(&html);
    assert!(
        text.contains("Místo stavby: CZ, Brno, 237 m n. m."),
        "{text}"
    );
    assert!(text.contains("sněhová oblast II"), "{text}");
    assert!(
        text.contains("γ_M a ψ z národních příloh CZ: nezadáno"),
        "{text}"
    );
    assert!(text.contains("EN 1995-1-1 tab. 3.1"), "{text}");
    assert!(!text.contains("snow zone"), "{text}");
}

#[test]
fn snow_source_is_separate_from_en_factors_in_json_and_both_sheet_languages() {
    for (country, zoned) in [("SK", SLOVAK_SITE), ("CZ", CZECH_SITE)] {
        let manual = format!(r#"site("{country}", altitude = 1200, sk = 1, source = "survey A")"#);
        for (site, psi) in [(manual.as_str(), "0.7/0.2"), (zoned, "0.5/0")] {
            let report = report(&beam(site, "C24"));
            let json = serde_json::to_value(&report).unwrap();
            let design = &json["design"];
            let basis = design["basis"].as_array().unwrap();
            let line = basis.last().unwrap().as_str().unwrap();
            assert_eq!(line, report.design.basis.last().unwrap());
            assert!(basis.iter().any(|entry| {
                let text = entry.as_str().unwrap();
                text.contains("EN 1995-1-1")
                    && text.contains("kmod table 3.1")
                    && text.contains("gamma_M table 2.3")
            }));
            assert!(
                line.contains(&format!("snow psi0/psi2 {psi} (EN 1990 table A1.1")),
                "{line}"
            );
            if site == manual {
                assert_eq!(design["site"]["source"], "survey A");
                assert!(line.contains("s_k = 1 kN/m² (survey A)"), "{line}");
                let member = report
                    .design
                    .members
                    .iter()
                    .find(|m| m.part == "beam")
                    .unwrap();
                let bending = member.checks.iter().find(|c| c.name == "bending").unwrap();
                assert!(
                    bending.combination.contains("1.5 imposed + 1.05 snow"),
                    "{bending:?}"
                );
            }
            for (language, annex, used) in [
                (
                    Language::Slovak,
                    "z národných príloh",
                    "nezadané, použité sú odporúčané hodnoty EN",
                ),
                (
                    Language::Czech,
                    "z národních příloh",
                    "nezadáno, použity jsou doporučené hodnoty EN",
                ),
            ] {
                let html = document("calculation.star", &report, language);
                assert!(html.contains(&format!("<li>{line}</li>")), "{line}");
                let text = body(&html);
                assert!(text.contains("EN 1995-1-1 tab. 3.1") && text.contains("tab. 2.3"));
                let local = text.lines().find(|row| row.contains("stavby:")).unwrap();
                if site == manual {
                    assert!(local.contains("s_k = 1 kN/m² (survey A)"), "{local}");
                }
                assert!(
                    local.contains(&format!("{} (EN 1990 tab. A1.1", psi.replace('.', ","))),
                    "{local}"
                );
                assert!(
                    line.contains(&format!(
                        "kmod, gamma_M and psi from the {country} national annexes: not given"
                    )) && line.contains("EN recommended values")
                        && local.contains(&format!("k_mod, γ_M a ψ {annex} {country}: {used}")),
                    "{line}\n{local}"
                );
            }
        }
    }
}

#[test]
fn missing_snow_inputs_are_named_in_the_sheet_language() {
    for (site, hint) in [
        (
            r#"site("SK", municipality = "Žilina", altitude = 342)"#,
            "snow_zone=",
        ),
        (r#"site("CZ", municipality = "Brno")"#, "snow_zone="),
        (r#"site("SK", snow_zone = 2)"#, "altitude="),
        (r#"site("SK", snow_zone = 5, altitude = 1600)"#, "SHMÚ"),
        (r#"site("SK", altitude = 1600)"#, "SHMÚ"),
        (r#"site("CZ", snow_zone = 8)"#, "ČHMÚ"),
    ] {
        let report = report(&beam(site, "C24"));
        assert!(
            report
                .design
                .members
                .iter()
                .any(|m| m.part == "beam" && m.status == "not_verified")
        );
        for (language, missing) in [
            (Language::Czech, "s_k nezadáno"),
            (Language::Slovak, "s_k nezadané"),
        ] {
            let html = document("calculation.star", &report, language);
            let line = body(&html)
                .lines()
                .find(|line| line.contains("stavby:"))
                .unwrap();
            assert!(line.contains(missing) && line.contains(hint), "{line}");
            assert!(!line.contains("not given"), "{line}");
            if site.contains("Žilina") {
                assert!(!line.contains("altitude="), "{line}");
            }
        }
    }
}

#[test]
fn a_snow_zone_without_a_table_value_does_not_replace_the_given_source() {
    for (args, zone) in [
        (r#""CZ", snow_zone = 8"#, "VIII"),
        (r#""SK", snow_zone = 5, altitude = 1600"#, "5"),
        (r#""SK", snow_zone = 2"#, "2"),
    ] {
        let site = format!(r#"site({args}, sk = 5.1, source = "survey <A> & B")"#);
        let report = report(&beam(&site, "C24"));
        assert!(
            report
                .design
                .basis
                .last()
                .unwrap()
                .contains("survey <A> & B")
        );
        for (language, label) in [
            (Language::Czech, "sněhová oblast"),
            (Language::Slovak, "snehová oblasť"),
        ] {
            let html = document("calculation.star", &report, language);
            let line = body(&html)
                .lines()
                .find(|line| line.contains("s_k ="))
                .unwrap();
            assert!(
                line.contains("s_k = 5,1 kN/m² (survey &lt;A&gt; &amp; B"),
                "{line}"
            );
            assert!(line.contains(&format!("{label} {zone}")), "{line}");
            assert!(!line.contains("EN 1991-1-3"), "{line}");
        }
    }
}

/// PG-410: a site below sea level takes A = 0 for s_k, and its source said
/// the altitude given.
#[test]
fn a_site_below_sea_level_names_the_altitude_s_k_used() {
    let report = report(&beam(
        "site(\"SK\", altitude = -20, snow_zone = \"2\")",
        "C24",
    ));
    let site = report
        .design
        .basis
        .iter()
        .find(|line| line.starts_with("site: "))
        .expect("a site line");
    assert!(site.contains("s_k = 0.425 + 0/505"), "{site}");
    assert!(!site.contains("-20/505"), "{site}");
}

#[test]
fn a_dry_winter_is_not_an_annual_moisture_verdict() {
    use super::thermal::{SOLID_WALL, WINTER};

    for (site, language, winter, annual, compliance) in [
        (
            SLOVAK_SITE,
            Language::Slovak,
            "Zimný Glaser: bez kondenzácie",
            "Ročná bilancia vlhkosti: neoverené",
            "Úplné splnenie STN/ČSN 73 0540-2: neoverené",
        ),
        (
            CZECH_SITE,
            Language::Czech,
            "Zimní Glaser: bez kondenzace",
            "Roční bilance vlhkosti: neověřeno",
            "Úplné splnění STN/ČSN 73 0540-2: neověřeno",
        ),
    ] {
        let source = format!(
            "{}thermal_check(\"A & B\", element = \"wall\", layers = {SOLID_WALL}{WINTER})\n",
            beam(site, "C24")
        );
        let report = report(&source);
        let check = &report.thermal.buildups[0];
        assert_eq!(check.condensation, "pass");
        assert!(check.condenses_in.is_empty());
        assert_eq!(report.exit_code(), 0, "{:?}", report.issues);
        let html = document("calculation.star", &report, language);
        let text = body(&html);
        let summary = text.split("<table>").next().unwrap();
        for line in summary.lines().filter(|line| line.starts_with("<p")) {
            println!("{line}");
        }
        assert!(summary.contains("A &amp; B"), "{summary}");
        for phrase in [winter, annual, compliance] {
            assert!(summary.contains(phrase), "{summary}");
        }
        assert!(summary.contains("Statika: <b>VYHOVUJE</b>"));
    }
}

/// PG-407 and PG-409: a wall failing only U printed "f_Rsi 0.9 < 0.8"; the
/// Slovak 0.22 is the normalized U_N, not U_r2.
#[test]
fn a_thermal_failure_compares_f_rsi_as_it_is_and_names_u_n() {
    let source = r#"site("SK")
thermal_check("thin", element = "wall", theta_i = 20, theta_e = -15, phi_i = 50, phi_e = 84, layers = [
    {"name": "gypsum", "thickness": 12.5, "lambda": 0.25, "mu": 10},
    {"name": "frame", "thickness": 100, "spacing": 625, "lambda": 0.13, "mu": 50,
     "infill_lambda": 0.035, "infill_mu": 1},
    {"name": "osb", "thickness": 15, "lambda": 0.13, "mu": 50},
])
"#;
    let report = report(source);
    let html = document("calculation.star", &report, Language::Slovak);
    assert!(body(&html).contains("Zimný Glaser: zistená kondenzácia"));
    let check = &report.thermal.buildups[0];
    let (f, cr) = (check.f_rsi.unwrap(), check.f_rsi_cr.unwrap());
    assert!(f >= cr, "the surface passes: {check:#?}");
    let requirement = check.requirement.as_deref().unwrap();
    assert!(requirement.contains("U_N"), "{requirement}");
    assert!(!requirement.contains("U_r2"), "{requirement}");
    let failed = report
        .issues
        .iter()
        .find(|issue| issue.kind == THERMAL_FAILED)
        .expect("U fails");
    assert!(
        failed.message.contains(&format!("f_Rsi {f:.3} >= {cr:.3}")),
        "{}",
        failed.message
    );
    assert!(
        !report
            .thermal
            .basis
            .iter()
            .any(|line| line.contains("U_r2"))
    );
}

/// Review 2026-11-10 PG-402: the sheet did not say that the own weight of a
/// member is not counted.
#[test]
fn own_weight_not_counted_is_told_and_why_it_is_meant() {
    let source = "load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 1.0, on = [\"deck\"], source = \"test\")
timber_design({\"C24\": \"C24\"})
box(\"post a\", (100, 100, 2000), grounded = True)
box(\"post b\", (100, 100, 2000), at = (3900, 0, 0), grounded = True)
box(\"beam\", (4000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (4000, 600, 20), at = (0, -250, 2200), tags = [\"deck\"])
";
    let evaluated = |source: &str| ketchup_program::run("own.star", source, &BTreeMap::new());
    let open = evaluated(source).unwrap().1;
    let meant = format!("{source}weight_left_out(reason = \"in <live>\")\n");
    let meant = evaluated(&meant).unwrap().1;
    assert_eq!((open.exit_code(), meant.exit_code()), (3, 0));
    for (language, missing, left_out) in [
        (
            Language::Slovak,
            "nie je započítaná tiaž tohto prvku alebo dielu na ňom či pri ňom",
            "Vlastná tiaž zámerne nie je započítaná: beam, deck — in &lt;live&gt;",
        ),
        (
            Language::Czech,
            "není započtena tíha tohoto prvku nebo dílu na něm či u něj",
            "Vlastní tíha záměrně není započtena: beam, deck — in &lt;live&gt;",
        ),
    ] {
        let sheets = [&open, &meant].map(|report| document("own.star", report, language));
        assert_eq!(
            sheets.each_ref().map(|sheet| sheet.contains(missing)),
            [true, false]
        );
        assert_eq!(
            sheets.each_ref().map(|sheet| sheet.contains(left_out)),
            [false, true]
        );
    }
    for (call, said) in [
        (
            "weight_left_out([], reason = \"x\")",
            "name at least one tag",
        ),
        ("weight_left_out(reason = \" \")", "say why"),
    ] {
        let error = evaluated(call).unwrap_err().to_string();
        assert!(error.contains(said), "{error}");
    }
}
