//! site(): the snow load on the ground from the national annex of the site's
//! country, and the altitude snow's psi depends on (review 2026-11-08 §5.3).
use super::hand_calculation::run;
use ketchup_program::Report;
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("site.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn error(source: &str) -> String {
    match run("site.star", source, &BTreeMap::new()) {
        Ok(_) => panic!("site() was accepted:\n{source}"),
        Err(error) => format!("{error:#}"),
    }
}

/// A 4000 mm beam on two grounded posts under a deck with 2 kN/m² imposed load
/// and the snow of `site` (0.8 sk), so imposed leads and snow accompanies it.
fn beam(site: &str) -> String {
    format!(
        "SITE = {site}
load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"deck\"], source = \"test\")
area_load(\"snow\", kind = \"snow\", kn_m2 = snow_load(SITE.sk, 0), on = [\"deck\"], source = SITE.source)
timber_design({{\"C24\": \"C24\"}})
box(\"post a\", (100, 100, 2000), material = \"C24\", grounded = True)
box(\"post b\", (100, 100, 2000), at = (3900, 0, 0), material = \"C24\", grounded = True)
box(\"beam\", (4000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (4000, 600, 20), at = (0, -250, 2200), material = \"OSB\", tags = [\"deck\"])
"
    )
}

fn site_line(report: &Report) -> &str {
    let last = report.design.basis.last().expect("a design basis");
    assert!(last.starts_with("site: "), "{:?}", report.design.basis);
    last
}

fn bending(report: &Report) -> (f64, String) {
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .expect("the beam is checked");
    assert_eq!(beam.status, "pass", "{beam:?}");
    let check = beam
        .checks
        .iter()
        .find(|c| c.name == "bending")
        .expect("bending");
    (check.utilization, check.combination.clone())
}

#[test]
fn named_country_uses_the_same_annex_as_positional_country() {
    for country in ["SK", "CZ"] {
        let args = format!(r#""{country}", altitude = 342, snow_zone = 2"#);
        let named = report(&beam(&format!("site(country = {args})")));
        let positional = report(&beam(&format!("site({args})")));
        assert_eq!(site_line(&named), site_line(&positional));
        assert_eq!(bending(&named), bending(&positional));
    }
}

#[test]
fn a_czech_snow_zone_gives_sk_from_the_annex_and_the_basis_names_it() {
    let report = report(&beam(
        "site(\"CZ\", municipality = \"Brno\", altitude = 237, snow_zone = \"II\")",
    ));
    let line = site_line(&report);
    assert!(line.contains("CZ, Brno, 237 m above sea level"), "{line}");
    assert!(
        line.contains("s_k = 1 kN/m² (ČSN EN 1991-1-3 national annex with Z1:2006, snow zone II)"),
        "{line}"
    );
    assert!(line.contains("snow psi0/psi2 0.5/0"), "{line}");
    // The zone as a number is the same zone; 0.8 * 1.0 kN/m² of snow loads the beam.
    let numbered = report_of_zone("2");
    assert_eq!(bending(&numbered), bending(&report));
    let snow = report
        .loads
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert!(
        snow.loads_n.get("snow").is_some_and(|n| *n > 0.0),
        "{snow:?}"
    );
}

fn report_of_zone(zone: &str) -> Report {
    report(&beam(&format!(
        "site(\"CZ\", municipality = \"Brno\", altitude = 237, snow_zone = {zone})"
    )))
}

#[test]
fn a_site_above_1000_m_combines_snow_with_psi0_0_7() {
    let low = report(&beam("site(\"CZ\", altitude = 400, snow_zone = \"I\")"));
    let high = report(&beam("site(\"CZ\", altitude = 1200, snow_zone = \"I\")"));
    let (low_u, low_combination) = bending(&low);
    let (high_u, high_combination) = bending(&high);
    assert!(
        low_combination.contains("1.5 imposed + 0.75 snow"),
        "{low_combination}"
    );
    assert!(
        high_combination.contains("1.5 imposed + 1.05 snow"),
        "{high_combination}"
    );
    assert!(high_u > low_u, "{high_u} <= {low_u}");
    assert!(site_line(&high).contains("snow psi0/psi2 0.7/0.2 (EN 1990 table A1.1, above 1000 m)"));
}

#[test]
fn snow_psi_at_the_altitude_boundary_matches_the_beam_and_both_sheets() {
    use ketchup_program::calculation::{Language, document};

    for (altitude, band, psi0, psi2, factor) in [
        (Some(1000.0), "at most 1000 m", 0.5, 0.0, 0.75),
        (Some(1000.01), "above 1000 m", 0.7, 0.2, 1.05),
        (
            None,
            "altitude not given, taken as at most 1000 m",
            0.5,
            0.0,
            0.75,
        ),
    ] {
        let input = altitude.map_or(String::new(), |a| format!(", altitude = {a}"));
        for country in ["SK", "CZ"] {
            let result = report(&beam(&format!(
                r#"site("{country}", sk = 1, source = "test only"{input})"#
            )));
            assert_eq!(result.design.site.as_ref().unwrap().altitude_m, altitude);
            let (u, combination) = bending(&result);
            assert_eq!(
                combination,
                format!("1.35 permanent + 1.5 imposed + {factor} snow")
            );
            // 600 mm deck, 3900 mm span, C24 in service class 1. Snow accompanies imposed load.
            let l: f64 = 3900.0;
            let q = 0.6 * (1.5 * 2.0 + factor * 0.8);
            let stress = q * l.powi(2) / 8.0 / (100.0 * 200.0 * 200.0 / 6.0);
            assert!((u - stress / (0.9 * 24.0 / 1.3)).abs() < 0.002, "{u}");
            let member = result
                .design
                .members
                .iter()
                .find(|m| m.part == "beam")
                .unwrap();
            let fin = member
                .checks
                .iter()
                .find(|c| c.name == "deflection_fin")
                .unwrap();
            let q_fin = 0.6 * (2.0 * (1.0 + 0.3 * 0.6) + 0.8 * (psi0 + psi2 * 0.6));
            let ei = 11000.0 * 100.0 * 200f64.powi(3) / 12.0;
            let w_fin = 5.0 * q_fin * l.powi(4) / (384.0 * ei);
            assert!(
                (fin.utilization - w_fin / (l / 250.0)).abs() < 0.002,
                "{fin:?}"
            );

            let line = site_line(&result);
            let place = altitude.map_or(country.to_owned(), |a| {
                format!("{country}, {a} m above sea level")
            });
            assert!(line.starts_with(&format!("site: {place};")), "{line}");
            let psi = format!("{psi0}/{psi2}");
            assert!(
                line.contains(&format!(
                    "s_k = 1 kN/m² (test only); snow psi0/psi2 {psi} (EN 1990 table A1.1, {band})"
                )),
                "{line}"
            );
            assert!(
                line.contains(&format!(
                    "psi from the {country} national annexes: not given"
                )) && line.contains("EN recommended values"),
                "{line}"
            );
            for (language, snow, of_snow, assumed, annex) in [
                (
                    Language::Slovak,
                    "sneh",
                    "snehu",
                    "nadmorská výška nezadaná, uvažuje sa do",
                    format!(
                        "z národných príloh {country}: nezadané, použité sú odporúčané hodnoty EN"
                    ),
                ),
                (
                    Language::Czech,
                    "sníh",
                    "sněhu",
                    "nadmořská výška nezadána, uvažuje se do",
                    format!(
                        "z národních příloh {country}: nezadáno, použity jsou doporučené hodnoty EN"
                    ),
                ),
            ] {
                let html = document("site.star", &result, language);
                assert!(html.contains(&format!("<li>{line}</li>")));
                let local = html.lines().find(|row| row.contains("stavby:")).unwrap();
                let location = place.replace('.', ",").replace("above sea level", "n. m.");
                assert!(
                    local.contains(&format!("stavby: {location}; s_k = 1 kN/m² (test only)")),
                    "{local}"
                );
                let range = match altitude {
                    None => assumed,
                    Some(_) if psi0 == 0.7 => "nad",
                    Some(_) => "do",
                };
                let pair = psi.replace('.', ",");
                assert!(
                    local.contains(&format!(
                        "ψ0/ψ2 {of_snow} {pair} (EN 1990 tab. A1.1, {range} 1000 m n. m.)"
                    )),
                    "{local}"
                );
                assert!(local.contains(&annex), "{local}");
                let row = html.lines().find(|row| row.contains("<td>Ohyb")).unwrap();
                let printed = factor.to_string().replace('.', ",");
                assert!(
                    row.contains(&format!(" + {printed} · {snow}</td>")),
                    "{row}"
                );
            }
        }
    }
}

#[test]
fn a_slovak_site_takes_sk_read_off_the_map_and_without_it_says_what_to_read() {
    let given = report(&beam(
        "site(\"SK\", municipality = \"Žilina\", altitude = 342, sk = 1.2, source = \"STN EN 1991-1-3/NA1 map, Žilina\")",
    ));
    assert!(site_line(&given).contains("s_k = 1.2 kN/m² (STN EN 1991-1-3/NA1 map, Žilina)"));
    bending(&given);

    let unknown = report(&beam("site(\"sk\", municipality = \"Žilina\")"));
    let line = site_line(&unknown);
    assert!(
        line.contains("s_k not given: read the snow zone of \"Žilina\" off the STN EN 1991-1-3/NA1:2012 map and give snow_zone= and altitude= (or sk= and source=)"),
        "{line}"
    );
    assert!(
        line.contains("altitude not given, taken as at most 1000 m"),
        "{line}"
    );
    let beam = unknown
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(beam.status, "not_verified");
    assert_eq!(beam.missing, ["snow (snow) has no value"]);
}

#[test]
fn an_ambiguous_municipality_and_altitude_do_not_supply_a_snow_load() {
    for (country, name) in [("SK", "Lúčka"), ("CZ", "Nová Ves")] {
        let report = report(&beam(&format!(
            r#"site(country = "{country}", municipality = "{name}", altitude = 350)"#
        )));
        let site = report.design.site.as_ref().unwrap();
        assert_eq!(site.snow_zone, None);
        assert_eq!(site.sk_kn_m2, None);
        let line = site_line(&report);
        assert!(
            line.contains(name) && line.contains("s_k not given"),
            "{line}"
        );
        assert!(
            line.contains("snow_zone=") && line.contains("sk= and source="),
            "{line}"
        );
        let load = report
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert!(!load.loads_n.contains_key("snow"), "{load:?}");
        let member = report
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(member.status, "not_verified");
        assert_eq!(member.missing, ["snow (snow) has no value"]);
        // Checks of the known imposed load are still meaningful.
        for check in &member.checks {
            assert!(!check.combination.contains("snow"), "{check:?}");
        }
    }
}

#[test]
fn slovak_sk_matches_integer_ceiling_at_every_whole_metre() {
    use ketchup_program::site::{Site, SiteInput};

    let mut differences = Vec::new();
    for (zone, base, b) in [
        (1, 454, 970),
        (2, 425, 505),
        (3, 454, 970),
        (4, 716, 430),
        (5, 934, 315),
    ] {
        for m in 0..=1500_u32 {
            let site = Site::resolve(SiteInput {
                country: "SK",
                municipality: None,
                altitude_m: Some(f64::from(m)),
                snow_zone: Some(zone.to_string()),
                sk: None,
                source: None,
            })
            .unwrap();
            let expected = f64::from(base + (1000 * m).div_ceil(b)) / 1000.0;
            if site.sk_kn_m2 != Some(expected) {
                differences.push((zone, m, site.sk_kn_m2, expected));
            }
        }
    }
    assert_eq!(differences.len(), 0, "{differences:?}");
}

#[test]
fn slovak_sk_rounds_up_only_above_the_boundary_in_both_sheets() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (zone, altitude, expected) in [
        (1, 388.0, 0.854),
        (3, 388.0, 0.854),
        (4, 946.0, 2.916),
        (5, 315.0, 1.934),
        (1, 388.01, 0.855),
        (1, 388.0_f64.next_up(), 0.855),
        (1, 388.97, 0.855),
        (1, 388.97_f64.next_up(), 0.856),
    ] {
        let result = report(&beam(&format!(
            r#"site("SK", altitude = {altitude}, snow_zone = {zone})"#
        )));
        let site = result.design.site.as_ref().unwrap();
        assert_eq!(site.altitude_m, Some(altitude));
        let value = format!("s_k = {expected} kN/m²");
        let basis = site_line(&result);
        let local = value.replace('.', ",");
        for (language, area) in [
            (Language::Slovak, "snehová oblasť"),
            (Language::Czech, "sněhová oblast"),
        ] {
            let html = document("site.star", &result, language);
            let row = html.lines().find(|row| row.contains("stavby:")).unwrap();
            assert!(row.contains(&format!("{area} {zone}")), "{row}");
            if site.sk_kn_m2 != Some(expected) || !basis.contains(&value) || !row.contains(&local) {
                differences.push(format!("expected {value}: {basis} / {row}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn a_slovak_snow_zone_and_altitude_give_sk_by_table_na_1() {
    // Senec, zone 1, 150 m: 0.454 + 150/970 = 0.6086, the worked example of the Slovak
    // roofers' guild rules; zone 2 at 245 m: 0.425 + 245/505 = 0.9102.
    let senec = report(&beam(
        "site(\"SK\", municipality = \"Senec\", altitude = 150, snow_zone = 1)",
    ));
    let line = site_line(&senec);
    assert!(
        line.contains("s_k = 0.609 kN/m² (STN EN 1991-1-3/NA1:2012 NA 2.8 table NA.1, snow zone 1: s_k = 0.454 + 150/970)"),
        "{line}"
    );
    bending(&senec);
    let roman = report(&beam("site(\"SK\", altitude = 245, snow_zone = \"II\")"));
    assert!(
        site_line(&roman).contains("s_k = 0.911 kN/m²"),
        "{}",
        site_line(&roman)
    );
    let zone_3 = report(&beam("site(\"SK\", altitude = 150, snow_zone = 3)"));
    assert!(site_line(&zone_3).contains("s_k = 0.609 kN/m²"));

    let no_altitude = report(&beam(
        "site(\"SK\", municipality = \"Senec\", snow_zone = 1)",
    ));
    assert!(
        site_line(&no_altitude).contains(
            "snow zone 1 gives s_k = 0.454 + A/970 by the altitude A; give altitude= of \"Senec\""
        ),
        "{}",
        site_line(&no_altitude)
    );
    for zone in ["", ", snow_zone = 5"] {
        let too_high = report(&beam(&format!(r#"site("SK", altitude = 1600{zone})"#)));
        let line = site_line(&too_high);
        assert!(
            line.contains("EN 1991-1-3 covers sites up to 1500 m; ask SHMÚ"),
            "{line}"
        );
        assert!(!line.contains("snow_zone="), "{line}");
    }
}

#[test]
fn slovak_zone_five_stops_at_1500_m_and_manual_snow_restores_the_beam_checks() {
    use ketchup_program::calculation::{Language, document};

    let at = report(&beam(r#"site("SK", snow_zone = 5, altitude = 1500)"#));
    let above = report(&beam(r#"site("SK", snow_zone = 5, altitude = 1500.01)"#));
    let manual = report(&beam(
        r#"site("SK", snow_zone = 5, altitude = 1500.01, sk = 5.696, source = "manual test")"#,
    ));
    assert!(site_line(&at).contains("table NA.1, snow zone 5"));
    assert!(site_line(&above).contains("ask SHMÚ"));
    assert!(site_line(&manual).contains("s_k = 5.696 kN/m² (manual test)"));
    for language in [Language::Slovak, Language::Czech] {
        let html = document("site.star", &manual, language);
        let row = html.lines().find(|row| row.contains("stavby:")).unwrap();
        assert!(row.contains("s_k = 5,696 kN/m² (manual test,"), "{row}");
        assert!(!row.contains("EN 1991-1-3"), "{row}");
    }

    let [table, missing, supplied] = [&at, &above, &manual].map(|result| {
        let sk = result.design.site.as_ref().unwrap().sk_kn_m2;
        let load = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let member = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        (sk, load.loads_n.get("snow").copied(), member)
    });
    let (sk, snow, member) = missing;
    assert_eq!((sk, snow), (None, None));
    assert_eq!(member.status, "not_verified");
    assert_eq!(member.missing, ["snow (snow) has no value"]);
    assert!(
        member
            .checks
            .iter()
            .any(|c| c.combination.contains("imposed"))
    );
    for check in &member.checks {
        assert!(!check.combination.contains("snow"), "{check:?}");
    }

    assert_eq!(supplied, table);
    let (sk, snow, member) = table;
    assert_eq!(sk, Some(5.696));
    let expected_n = 4.0 * 0.6 * 0.8 * 5.696 * 1000.0;
    assert!((snow.unwrap() - expected_n).abs() < 1e-9, "{snow:?}");
    let beam = at.loads.members.iter().find(|m| m.part == "beam").unwrap();
    let json = serde_json::to_value(beam).unwrap();
    assert_eq!(json["loads_n"]["snow"], 10_936.3);
    let bending = member.checks.iter().find(|c| c.name == "bending").unwrap();
    assert_eq!(
        bending.combination,
        "1.35 permanent + 1.05 imposed + 1.5 snow"
    );
    assert_eq!(bending.utilization, 0.920);
    assert_eq!(member.governing.as_deref(), Some("deflection_inst"));
    assert_eq!(member.status, "fail");
}

#[test]
fn czech_zone_viii_has_no_value_in_the_annex() {
    let report = report(&beam(
        "site(\"CZ\", municipality = \"Pec pod Sněžkou\", snow_zone = 8)",
    ));
    let line = site_line(&report);
    assert!(line.contains("snow zone VIII of the ČSN EN 1991-1-3 national annex with Z1:2006 map has no value; ask ČHMÚ for \"Pec pod Sněžkou\""), "{line}");
    let given = run(
        "site.star",
        &beam("site(\"CZ\", snow_zone = \"VIII\", sk = 5.1, source = \"ČHMÚ\")"),
        &BTreeMap::new(),
    )
    .unwrap()
    .1;
    assert!(site_line(&given).contains("s_k = 5.1 kN/m² (ČHMÚ)"));
}

#[test]
fn site_refuses_what_its_annex_does_not_give() {
    for (source, expected) in [
        ("site(\"AT\")", "country must be one of [\"SK\", \"CZ\"]"),
        (
            "site(\"SK\", snow_zone = 6)",
            "snow_zone is 1 to 5 (or I to V) of the STN EN 1991-1-3/NA1 map",
        ),
        (
            "site(\"SK\", altitude = 300, snow_zone = 2, sk = 1.2, source = \"x\")",
            "give snow_zone or sk, not both",
        ),
        ("site(\"CZ\", snow_zone = \"IX\")", "snow_zone is I to VIII"),
        (
            "site(\"CZ\", snow_zone = \"II\", sk = 1.2, source = \"x\")",
            "give snow_zone or sk, not both",
        ),
        ("site(\"SK\", sk = 1.2)", "name the source of sk"),
        (
            "site(\"SK\", sk = 0, source = \"x\")",
            "sk must be a positive kN/m²",
        ),
        (
            "site(\"SK\", altitude = 9000)",
            "altitude is metres above sea level",
        ),
        ("site(\"SK\")\nsite(\"CZ\")", "a program has one site"),
    ] {
        let message = error(source);
        assert!(message.contains(expected), "{source}: {message}");
    }
}

#[test]
fn without_a_site_the_basis_has_no_site_line() {
    let report = report(&beam("struct(sk = 1.0, source = \"test\")"));
    assert!(
        report
            .design
            .basis
            .iter()
            .all(|line| !line.starts_with("site: "))
    );
    assert!(bending(&report).1.contains("0.75 snow"));
}
