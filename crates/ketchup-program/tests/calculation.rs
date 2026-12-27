//! The printable structural calculation in Slovak and Czech (review 2026-11-08
//! §5.3): for each member its inputs, the clause and equation of each check,
//! the governing combination and the stretches held sideways.
use super::hand_calculation::run;
use ketchup_program::Report;
use ketchup_program::calculation::{Language, document};
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("calculation.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

/// A 4000 mm C24 beam on two grounded posts under a deck with 2 kN/m² imposed
/// load and the snow of a Czech site in zone II.
const CZECH_BEAM: &str = "SITE = site(\"CZ\", municipality = \"Brno\", altitude = 237, snow_zone = \"II\")
load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"deck\"], source = \"test\")
area_load(\"snow\", kind = \"snow\", kn_m2 = snow_load(SITE.sk, 0), on = [\"deck\"], source = SITE.source)
timber_design({\"C24\": \"C24\"})
box(\"post a\", (100, 100, 2000), material = \"C24\", grounded = True)
box(\"post b\", (100, 100, 2000), at = (3900, 0, 0), material = \"C24\", grounded = True)
box(\"beam\", (4000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (4000, 600, 20), at = (0, -250, 2200), material = \"OSB\", tags = [\"deck\"])
";

/// A GL24h 80 x 400 beam over 5.8 m under 13 kN at its middle; with `braced`,
/// battens rest on its top and on a grounded wall beside it, screwed to both.
fn slender_beam(braced: bool) -> String {
    let mut source = String::from(
        "load_path(only = [\"frame\"], carriers = [\"pad\"])
area_load(\"point\", kind = \"imposed\", kn_m2 = 560, on = [\"pad\"], source = \"test\")
timber_design({\"GL24h\": \"GL24h\"})
box(\"post a\", (100, 80, 2000), material = \"GL24h\", grounded = True)
box(\"post b\", (100, 80, 2000), at = (5800, 0, 0), material = \"GL24h\", grounded = True)
box(\"beam\", (5900, 80, 400), at = (0, 0, 2000), material = \"GL24h\", tags = [\"frame\"])
box(\"pad\", (300, 80, 50), at = (2800, 0, 2400), material = \"GL24h\", tags = [\"pad\"])
",
    );
    if braced {
        source.push_str(
            "box(\"wall\", (5900, 100, 2400), at = (0, 1000, 0), material = \"GL24h\", grounded = True)\n",
        );
        for (index, x) in [300, 1200, 2100, 3600, 4500, 5400].iter().enumerate() {
            source.push_str(&format!(
                "box(\"batten {index}\", (50, 1100, 50), at = ({x}, 0, 2400), material = \"GL24h\")
joint(\"batten {index}\", \"beam\", kind = \"screw\")
joint(\"batten {index}\", \"wall\", kind = \"screw\")
"
            ));
        }
    }
    source
}

/// The text of the member section of `part`.
fn section<'a>(html: &'a str, part: &str) -> &'a str {
    let start = html
        .find(&format!(". {part} ("))
        .unwrap_or_else(|| panic!("no section of {part}:\n{html}"));
    let end = html[start..].find("</section>").expect("the section ends") + start;
    &html[start..end]
}

#[test]
fn each_member_prints_its_own_service_class_even_with_the_same_strength_class() {
    let report = report(
        r#"load_path(only = ["frame"], carriers = ["deck"])
area_load("live", kind = "imposed", kn_m2 = 200, on = ["deck"], source = "test")
timber_design({"dry": "C24"}, service_class = 1)
timber_design({"wet": "C24"}, service_class = 3)
def post(name, x, material):
    box(name + " base", (300, 300, 50), at = (x, 0, 0), grounded = True)
    box(name, (60, 140, 3000), at = (x, 0, 50), material = material, tags = ["frame"])
    box(name + " deck", (60, 140, 20), at = (x, 0, 3050), material = "OSB", tags = ["deck"])
post("A", 0, "dry")
post("B", 500, "wet")
post("C", 1000, "unknown")
"#,
    );
    let members = &report.design.members;
    let member = |part: &str| members.iter().find(|m| m.part == part).unwrap();
    assert_eq!(member("A").strength_class.as_deref(), Some("C24"));
    assert_eq!(member("B").strength_class.as_deref(), Some("C24"));
    assert!(member("A").utilization.unwrap() < member("B").utilization.unwrap());
    assert_eq!(member("C").status, "not_verified");

    for (language, label) in [
        (Language::Slovak, "Trieda použitia"),
        (Language::Czech, "Třída provozu"),
    ] {
        let html = document("calculation.star", &report, language);
        for (part, expected) in [("A", "1"), ("B", "3"), ("C", "—")] {
            let text = section(&html, part);
            assert_eq!(text.matches(label).count(), 1, "{text}");
            assert!(
                text.contains(&format!("<th>{label}</th><td>{expected}</td>")),
                "{text}"
            );
        }
    }
}

#[test]
fn beam_material_reasons_are_localized_in_warnings_and_detail() {
    let material = "Smrek <A&B> \"24\"";
    let source = CZECH_BEAM.replace(
        "material = \"C24\", tags",
        &format!("material = {material:?}, tags"),
    );
    let bare = format!(
        "timber_strength({material:?}, strength_class = \"C24\", service_class = 1, glulam = False, fm_k = 24, fv_k = 4.0, fc0_k = 21, fc90_k = 2.5, e0_mean = 11000, e0_05 = 7400, source = \"test\")\n{source}"
    );
    let control = report(CZECH_BEAM);
    let mut differences = Vec::new();
    for (input, class, reason, sk, cz) in [
        (
            &source,
            None,
            format!("material {material:?} has no timber strength class (timber_strength)"),
            "chýba pevnostná trieda dreva",
            "chybí pevnostní třída dřeva",
        ),
        (
            &bare,
            Some("C24"),
            format!(
                "timber_strength({material:?}) names no product (product=\"solid\", \"osb3\", ...), so its kmod, kdef and gamma_M are unknown"
            ),
            "chýba druh dreveného výrobku, preto nemožno určiť k_mod, k_def a γ_M",
            "chybí druh dřevěného výrobku, proto nelze určit k_mod, k_def a γ_M",
        ),
    ] {
        let checked = report(input);
        let beam = checked
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(beam.strength_class.as_deref(), class);
        let json = serde_json::to_value(beam).unwrap();
        assert_eq!(json["status"], "not_verified");
        assert!(beam.missing.contains(&reason), "{:?}", beam.missing);
        assert_eq!(json["missing"], serde_json::json!(beam.missing));
        for (lang, status, message) in [
            (Language::Slovak, "neoverené", sk),
            (Language::Czech, "neověřeno", cz),
        ] {
            let html = document("calculation.star", &checked, lang);
            let summary = html
                .lines()
                .find(|line| line.contains("<td>beam</td>") && line.contains("class=\"fail\""))
                .unwrap();
            let detail = section(&html, "beam");
            assert!(
                summary.contains(status)
                    && detail.contains(&format!("class=\"not_verified\">{status}"))
            );
            for (place, text) in [("summary", summary), ("detail", detail)] {
                let expected =
                    format!("Materiál „Smrek &lt;A&amp;B&gt; &quot;24&quot;“: {message}");
                if text.matches(&expected).count() != 1
                    || text.contains("<A&B>")
                    || text.contains("has no timber strength class")
                    || text.contains("names no product")
                    || text.contains("Výstuha")
                    || text.contains("Výztuha")
                {
                    differences.push(format!(
                        "{lang:?} {place}: {}",
                        text.lines()
                            .find(|line| line.contains("Smrek"))
                            .unwrap_or("missing material")
                    ));
                }
            }
            let valid = document("calculation.star", &control, lang);
            assert!(section(&valid, "beam").contains("vyhovuje") && !valid.contains(message));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn overloaded_beam_warning_matches_the_governing_detail_row() {
    let overloaded = report(&CZECH_BEAM.replace("kn_m2 = 2.0", "kn_m2 = 12.0"));
    let beam = overloaded
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(beam.status, "fail", "{beam:?}");
    assert!(beam.missing.is_empty());
    let load = overloaded
        .loads
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(load.length_mm, 4000.0);
    assert_eq!(load.reactions.len(), 2);
    assert_eq!(
        [load.reactions[0].at_mm, load.reactions[1].at_mm],
        [50.0, 3950.0]
    );
    assert_eq!(load.loads_n.get("permanent").copied().unwrap_or(0.0), 0.0);
    assert_eq!(load.loads_n["imposed"], 28800.0);
    assert_eq!(load.loads_n["snow"], 1920.0);
    // Both 50 mm overhangs relieve midspan under variable load, so the
    // governing pattern loads only the span. No self-weight is specified.
    let span = 3900.0_f64;
    let q = (12.0 + 0.5 * 0.8) * 0.6;
    let ei = 11000.0 * 100.0 * 200.0_f64.powi(3) / 12.0;
    let w = 5.0 * q * span.powi(4) / (384.0 * ei);
    let limit = span / 300.0;
    assert_eq!(beam.governing.as_deref(), Some("deflection_inst"));
    assert!((beam.unrounded_utilization.unwrap() - w / limit).abs() < 1e-12);
    assert_eq!(beam.utilization, Some(2.351));
    let control = report(CZECH_BEAM);
    let mut differences = Vec::new();
    for (lang, kind, name, utilization, combination) in [
        (
            Language::Slovak,
            "prvok",
            "Okamžitý priehyb",
            "využitie 2,351",
            "1 · stále (G) + 1 · úžitkové, kat. A + 0,5 · sneh",
        ),
        (
            Language::Czech,
            "prvek",
            "Okamžitý průhyb",
            "využití 2,351",
            "1 · stálé (G) + 1 · užitné, kat. A + 0,5 · sníh",
        ),
    ] {
        let prefix = format!("<td>{kind}</td><td>beam</td><td>");
        let valid = document("calculation.star", &control, lang);
        assert!(!valid.contains(&prefix));
        let html = document("calculation.star", &overloaded, lang);
        let summary = html.lines().find(|line| line.contains(&prefix)).unwrap();
        let row = section(&html, "beam")
            .lines()
            .find(|line| line.contains("(rozhoduje)"))
            .unwrap();
        assert!(row.contains(&format!("<td>{name} (rozhoduje)</td>")));
        assert!(row.contains(&format!("<td>{combination}</td>")));
        assert!(row.contains("<td class=\"n fail\">2,351</td>"));
        if !summary.contains("nevyhovuje")
            || !summary.contains(name)
            || !summary.contains(utilization)
            || !summary.contains(combination)
        {
            differences.push(format!("{lang:?}: {summary}\n{row}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn a_czech_calculation_names_each_check_by_its_clause_with_the_governing_combination() {
    let report = report(CZECH_BEAM);
    let html = document("calculation.star", &report, Language::Czech);
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains("<html lang=\"cs\">"), "{html}");
    assert!(html.contains("@page { size: A4;"), "{html}");
    assert!(
        html.contains("Příloha k dokumentaci pro stavební povolení"),
        "{html}"
    );
    assert!(html.contains("Ověřil a podepsal"), "{html}");
    assert!(html.contains("Místo stavby: CZ, Brno, 237 m"), "{html}");

    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .expect("the beam is checked");
    assert_eq!(beam.status, "pass", "{beam:?}");
    let text = section(&html, "beam");
    assert!(text.contains("(nosník)"), "{text}");
    assert!(text.contains("vyhovuje"), "{text}");
    assert!(
        text.contains("<tr><th>Třída pevnosti</th><td>C24</td></tr>"),
        "{text}"
    );
    assert!(text.contains("100 × 200 mm"), "{text}");
    assert!(
        text.contains("<tr><th>Délka</th><td>4000 mm</td></tr>"),
        "{text}"
    );
    // Inputs: the loads by kind in kN, and each support with its reaction.
    assert!(text.contains("užitné, kat. A "), "{text}");
    assert!(text.contains("sníh "), "{text}");
    assert!(text.contains("post a v "), "{text}");
    assert!(text.contains("post b v "), "{text}");
    // Each check by its clause and equation, its combination with the load
    // kinds named and decimal commas, and its utilization as computed.
    assert!(text.contains("EN 1995-1-1 6.1.6 (6.11), (6.12)"), "{text}");
    assert!(text.contains("EN 1995-1-1 6.1.7 (6.13)"), "{text}");
    assert!(text.contains("EN 1995-1-1 6.1.5 (6.3)"), "{text}");
    assert!(
        text.contains("1,35 · stálé (G) + 1,5 · užitné, kat. A"),
        "{text}"
    );
    assert!(!text.contains("permanent"), "{text}");
    assert!(text.contains("<td>pole 50-3950 mm</td>"), "{text}");
    let governing = beam.governing.as_deref().expect("a governing check");
    let named = match governing {
        "bending" => "Ohyb",
        "shear" => "Smyk",
        "deflection_fin" => "Konečný průhyb",
        "deflection_inst" => "Okamžitý průhyb",
        other => panic!("unexpected governing check {other}"),
    };
    assert!(text.contains(&format!("{named} (rozhoduje)")), "{text}");
    let utilization = format!("{:.3}", beam.utilization.unwrap()).replace('.', ",");
    assert!(text.contains(&format!(">{utilization}</td>")), "{text}");
    // Nothing holds the beam's top sideways in this program.
    assert!(
        text.contains("žádná část nedrží okraj prvku do strany"),
        "{text}"
    );
    // The basis follows, as the check words it.
    assert!(html.contains("Podklady výpočtu"), "{html}");
    assert!(html.contains("EN 1990 6.4.3.2 (6.10)"), "{html}");
}

#[test]
fn a_slovak_calculation_lists_the_stretches_held_and_what_their_braces_take() {
    let report = report(&slender_beam(true));
    let html = document("calculation.star", &report, Language::Slovak);
    assert!(html.contains("<html lang=\"sk\">"), "{html}");
    assert!(
        html.contains("Príloha k dokumentácii pre stavebné povolenie"),
        "{html}"
    );
    let text = section(&html, "beam");
    assert!(text.contains("vyhovuje"), "{text}");
    assert!(
        text.contains("Zaistené úseky (okraj držaný do strany):"),
        "{text}"
    );
    assert!(text.contains("horný okraj"), "{text}");
    assert!(text.contains("(batten 0)"), "{text}");
    assert!(text.contains("(batten 5)"), "{text}");
    assert!(
        text.contains("horný okraj 325 mm (batten 0); horný okraj 1225 mm (batten 1)"),
        "{text}"
    );
    // What the braces of the top must take (9.2.5.2), as the check gives it.
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    let [top] = beam.bracing.as_slice() else {
        panic!("one braced edge: {:?}", beam.bracing);
    };
    let kn = |n: f64| format!("{:.3} kN", n / 1000.0).replace('.', ",");
    assert!(text.contains("N_d (9.2.5.2(4))"), "{text}");
    assert!(
        text.contains(&format!(
            "<td>horný</td><td>batten 0, batten 1, batten 2, batten 3, batten 4, batten 5</td><td class=\"n\">{}</td><td class=\"n\">{}</td>",
            kn(top.axial_n),
            kn(top.force_n)
        )),
        "{text}"
    );
    assert!(
        text.contains("spojovacích prostriedkov na sily F_d posúdená nie je"),
        "{text}"
    );
    assert!(text.contains("<td>Ohyb (rozhoduje)</td>"), "{text}");
}

#[test]
fn support_positions_match_json_in_both_languages() {
    let shifted = CZECH_BEAM.replace(
        r#""post a", (100, 100, 2000),"#,
        r#""post a", (100, 100, 2000), at = (0.24, 0, 0),"#,
    );
    let mut differences = Vec::new();
    for (source, raw, json, printed) in [
        (CZECH_BEAM, 50.0, 50.0, "50"),
        (shifted.as_str(), 50.24, 50.2, "50,2"),
    ] {
        let report = report(source);
        let beam = report
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let post = beam.reactions.iter().find(|r| r.part == "post a").unwrap();
        assert!((post.at_mm - raw).abs() < 1e-9, "{post:?}");
        assert_eq!(serde_json::to_value(post).unwrap()["at_mm"], json);
        let right = beam.reactions.iter().find(|r| r.part == "post b").unwrap();
        let shifted = raw > 50.0;
        let span = 3950.0 - raw;
        let mut uplift = 0.0;
        for (kind, force) in [("imposed", 4800.0), ("snow", 1920.0)] {
            let a = post.loads_n.get(kind).copied().unwrap_or_default();
            let b = right.loads_n.get(kind).copied().unwrap_or_default();
            let moment = a * raw + b * right.at_mm - force * 2000.0;
            if (a + b - force).abs() > 1e-9 || moment.abs() > 1e-6 {
                differences.push(format!(
                    "{raw} {kind}: A={a}, B={b}, residual moment={moment}"
                ));
            }
            // EQU: only the strip before the outside face of A is adverse at B.
            let width = raw - 50.0;
            let strip = force * width / 4000.0;
            let rb = strip * (width / 2.0 - raw) / span;
            uplift -= 1.5 * rb;
        }
        let left_json = serde_json::to_value(post).unwrap();
        let right_json = serde_json::to_value(right).unwrap();
        assert!(!post.lifted_off && !right.lifted_off);
        assert!(right_json.get("lifted_off").is_none());
        let (qa, qb, sa, sb) = if shifted {
            (2400.1, 2399.9, 960.1, 959.9)
        } else {
            (2400.0, 2400.0, 960.0, 960.0)
        };
        assert_eq!(left_json["loads_n"]["imposed"], qa);
        assert_eq!(right_json["loads_n"]["imposed"], qb);
        assert_eq!(left_json["loads_n"]["snow"], sa);
        assert_eq!(right_json["loads_n"]["snow"], sb);
        assert!(post.equ_uplift_n.is_none());
        assert_eq!(right.equ_uplift_n.is_some(), shifted);
        assert_eq!(right_json["equ_uplift_n"].as_f64(), right.equ_uplift_n);
        assert!((right.equ_uplift_n.unwrap_or_default() - uplift).abs() < 1e-10);
        assert_eq!(
            beam.missing.iter().any(|s| s.contains("lifts off post b")),
            shifted
        );
        for (language, label, at, loads, warning) in [
            (
                Language::Slovak,
                "Podpory a reakcie",
                "pri",
                "úžitkové, kat. A 2,400 kN; sneh 0,960 kN",
                "EQU: pri nepriaznivom rozložení zaťaženia sa môže nosník nadvihnúť z podpery „post b“",
            ),
            (
                Language::Czech,
                "Podpory a reakce",
                "v",
                "užitné, kat. A 2,400 kN; sníh 0,960 kN",
                "EQU: při nepříznivém rozložení zatížení se může nosník nadzvednout z podpory „post b“",
            ),
        ] {
            let html = document("calculation.star", &report, language);
            let row = section(&html, "beam")
                .lines()
                .find(|line| line.contains(&format!("<th>{label}</th>")))
                .unwrap();
            if !row.contains(&format!("post a {at} {printed} mm: {loads}"))
                || !row.contains(&format!("post b {at} 3950 mm: {loads}"))
                || row.contains("odľahčená")
                || row.contains("odlehčená")
                || row.contains("EQU:") != shifted
                || section(&html, "beam").contains(warning) != shifted
                || html.matches(warning).count() != if shifted { 2 } else { 0 }
                || html.contains("it lifts off post b")
            {
                differences.push(format!("{raw} mm: {row}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn two_beams_keep_their_load_positions_and_governing_rows_in_both_languages() {
    let source = format!(
        r#"{}area_load("snow", kind = "snow", kn_m2 = 4, on = ["second"], source = "test")
box("left", (100, 120, 2000), at = (0, 2000, 0), material = "GL24h", grounded = True)
box("right", (100, 120, 2000), at = (3100, 2000, 0), material = "GL24h", grounded = True)
box("other", (3200, 120, 200), at = (0, 2000, 2000), material = "GL24h", tags = ["frame"])
box("snow & <B>", (3200, 600, 20), at = (0, 1760, 2200), material = "OSB", tags = ["second"])
"#,
        slender_beam(true).replace(r#"carriers = ["pad"]"#, r#"carriers = ["pad", "second"]"#)
    );
    let shifted = report(&source.replace("(2800, 0, 2400)", "(2800.24, 0, 2400)"));
    let report = report(&source);
    assert_eq!(report.design.members.len(), 2);
    let beam = shifted
        .loads
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    let [pad] = beam.patches.as_slice() else {
        panic!("{beam:?}")
    };
    assert!((pad.from_mm - 2800.24).abs() < 1e-9 && (pad.to_mm - 3100.24).abs() < 1e-9);
    let json = serde_json::to_value(pad).unwrap();
    assert_eq!(json["from_mm"], 2800.2);
    assert_eq!(json["to_mm"], 3100.2);
    for language in [Language::Slovak, Language::Czech] {
        let html = document("calculation.star", &report, language);
        let (g, imposed, snow, deflection, top, free, distribution) = match language {
            Language::Slovak => (
                "stále (G)",
                "úžitkové, kat. A",
                "sneh",
                "Okamžitý priehyb",
                "horný",
                "žiadna časť nedrží okraj",
                "Rozloženie zaťaženia",
            ),
            Language::Czech => (
                "stálé (G)",
                "užitné, kat. A",
                "sníh",
                "Okamžitý průhyb",
                "horní",
                "žádná část nedrží okraj",
                "Rozložení zatížení",
            ),
        };
        for member in &report.design.members {
            let load = report
                .loads
                .members
                .iter()
                .find(|m| m.part == member.part)
                .unwrap();
            let text = section(&html, &member.part);
            let [patch] = load.patches.as_slice() else {
                panic!("{load:?}")
            };
            let [b, h] = member.section_mm.unwrap();
            assert!(text.contains(&format!("{b} × {h} mm")), "{text}");
            assert!(
                text.contains(&format!("<td>{} mm</td>", load.length_mm)),
                "{text}"
            );
            assert!(text.contains("<td>GL24h</td>"));
            let (kind, label, name, equation, combination) = match member.part.as_str() {
                "beam" => {
                    assert_eq!(member.held_by.len(), 6);
                    for brace in &member.held_by {
                        assert_eq!(brace.edge, "top");
                        assert_eq!(brace.from_mm, brace.to_mm);
                        assert!(text.contains(&format!(
                            "{top} okraj {} mm ({})",
                            brace.from_mm, brace.part
                        )));
                    }
                    assert!(!text.contains("snow &amp; &lt;B&gt;"));
                    (
                        "imposed",
                        imposed,
                        "Ohyb",
                        "(6.11), (6.12)",
                        format!("1,35 · {g} + 1,5 · {imposed}"),
                    )
                }
                "other" => {
                    assert!(member.held_by.is_empty() && text.contains(free));
                    assert!(!text.contains("batten") && !text.contains("pad:"));
                    (
                        "snow",
                        snow,
                        deflection,
                        "(6.14b)",
                        format!("1 · {g} + 1 · {snow}"),
                    )
                }
                _ => panic!("unexpected member {}", member.part),
            };
            let check = member
                .checks
                .iter()
                .max_by(|a, b| a.utilization.total_cmp(&b.utilization))
                .unwrap();
            assert_eq!(member.governing.as_deref(), Some(check.name));
            let expected = if kind == "imposed" {
                "1.35 permanent + 1.5 imposed"
            } else {
                "1 permanent + 1 snow"
            };
            assert_eq!(check.combination, expected);
            assert_eq!(text.matches("(rozhoduje)").count(), 1);
            let row = text
                .lines()
                .find(|line| line.contains("(rozhoduje)"))
                .unwrap();
            assert!(
                row.contains(&format!("{name} (rozhoduje)")) && row.contains(equation),
                "{row}"
            );
            assert!(row.contains(&format!("<td>{combination}</td>")), "{row}");
            let utilization = format!("{:.3}", check.utilization).replace('.', ",");
            assert!(row.contains(&format!(">{utilization}</td>")), "{row}");
            let (source, from, to, force) = match member.part.as_str() {
                "beam" => ("pad", 2800.0, 3100.0, 13440.0),
                "other" => ("snow & <B>", 0.0, 3200.0, 7680.0),
                _ => unreachable!(),
            };
            assert_eq!(patch.source, source);
            assert!((patch.from_mm - from).abs() < 1e-9 && (patch.to_mm - to).abs() < 1e-9);
            assert!((patch.loads_n[kind] - force).abs() < 1e-9);
            let json = serde_json::to_value(patch).unwrap();
            assert_eq!(json["from_mm"], from);
            assert_eq!(json["to_mm"], to);
            let kn = format!("{:.3}", force / 1000.0).replace('.', ",");
            let input = format!("{}: {from}–{to} mm: {label} {kn} kN", escape(source));
            assert!(
                text.contains(&format!("<th>{distribution}</th><td>{input}</td>")),
                "{input} missing in {text}"
            );
        }
        let shifted_html = document("calculation.star", &shifted, language);
        assert!(section(&shifted_html, "beam").contains(&format!(
            "<th>{distribution}</th><td>pad: 2800,2–3100,2 mm: {imposed} 13,440 kN</td>"
        )));
    }
}

#[test]
fn unverified_buckling_is_printed_even_without_braces_to_drop() {
    let mut differences = Vec::new();
    for braced in [false, true] {
        let report = report(&slender_beam(braced));
        let beam = report
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(
            beam.unverified_stretch_mm,
            (!braced).then_some([100.0, 5800.0])
        );
        assert_eq!(beam.status, if braced { "pass" } else { "not_verified" });
        for (lang, warning, free) in [
            (Language::Slovak, "Klopenie nie je overené", "Voľný úsek"),
            (Language::Czech, "Klopení není ověřeno", "Volný úsek"),
        ] {
            let html = document("calculation.star", &report, lang);
            let text = section(&html, "beam");
            let expected = usize::from(!braced);
            if text.matches(warning).count() != expected
                || text.matches(&format!("{free}: 100–5 800 mm")).count() != expected
                || text.contains("nezapočítala")
                || text
                    .matches("lateral torsional buckling is not verified")
                    .count()
                    != expected
            {
                differences.push(format!("{lang:?}, braced={braced}: {text}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn a_member_left_not_verified_says_so_with_why() {
    let report = report(&slender_beam(false));
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "beam");
    assert!(text.contains("neoverené"), "{text}");
    assert!(text.contains("Neoverené, chýba"), "{text}");
    assert!(
        text.contains("lateral torsional buckling is not verified"),
        "{text}"
    );
    assert!(
        text.contains("žiadna časť nedrží okraj prvku do strany"),
        "{text}"
    );
    assert!(
        html.contains(
            "<tr><td class=\"n\">1</td><td class=\"n\">0</td><td class=\"n\">0</td><td class=\"n\">1</td></tr>"
        ),
        "{html}"
    );
}

/// og:R1110-PG-402: a deck piece far from the beam takes its share of the
/// imposed load, which reaches no member (`load_unassigned`, the command line
/// exits 3), while the beam itself passes. The calculation printed "Prvkov 1,
/// Vyhovuje 1, Nevyhovuje 0" and nothing of the lost load.
#[test]
fn a_lost_load_is_warned_of_and_the_verdict_with_its_exit_code_heads_the_calculation() {
    let report = report(&format!(
        "{CZECH_BEAM}box(\"deck far\", (1000, 600, 20), at = (8000, -250, 2200), material = \"OSB\", tags = [\"deck\"])\n"
    ));
    assert_eq!(report.statics(), ketchup_program::Statics::NotVerified);
    assert_eq!(report.exit_code(), 3);
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .expect("the beam is checked");
    assert_eq!(beam.status, "pass", "{beam:?}");
    let lost = report
        .issues
        .iter()
        .find(|issue| issue.kind == "load_unassigned")
        .unwrap_or_else(|| panic!("no load_unassigned: {:?}", report.issues));

    let html = document("calculation.star", &report, Language::Slovak);
    let verdict = html.find("Celkový výsledok").expect("a verdict");
    let first_member = html.find(". beam (").expect("the beam's section");
    assert!(verdict < first_member, "{html}");
    assert!(
        html.contains("Celkový výsledok: <b>NEOVERENÉ</b> (návratový kód 3)"),
        "{html}"
    );
    let warnings = html
        .find("<h2>Upozornenia</h2>")
        .expect("a warnings section");
    assert!(warnings < first_member, "{html}");
    assert!(html.contains("load_unassigned"), "{html}");
    assert!(html.contains(&escape(&lost.message)), "{html}");

    let czech = document("calculation.star", &report, Language::Czech);
    assert!(
        czech.contains("Celkový výsledek: <b>NEOVĚŘENO</b> (návratový kód 3)"),
        "{czech}"
    );
    assert!(czech.contains("<h2>Upozornění</h2>"), "{czech}");
}

/// A calculation without any warning says so and that it passes with code 0.
#[test]
fn a_clean_calculation_passes_with_code_zero_and_no_warnings() {
    let report = report(CZECH_BEAM);
    assert_eq!(report.exit_code(), 0, "{:?}", report.issues);
    let html = document("calculation.star", &report, Language::Slovak);
    assert!(
        html.contains("Celkový výsledok: <b>VYHOVUJE</b> (návratový kód 0)"),
        "{html}"
    );
    assert!(
        html.contains("<h2>Upozornenia</h2>\n<p>Žiadne.</p>"),
        "{html}"
    );
}

/// Review run 1816: a stated motion nobody checked is no pass, and the page
/// says so instead of blaming the statics alone.
#[test]
fn a_calculation_names_an_open_condition_of_the_program_as_not_verified() {
    let report = report(&format!(
        "{CZECH_BEAM}a = box(\"a\", (10, 10, 10), at = (0, 9000, 0), grounded = True)\n\
         b = box(\"b\", (10, 10, 10), at = (50, 9000, 0), grounded = True)\n\
         joint(a, b, kind = \"motion\", name = \"travel\", motion = slide((1, 0, 0), 0, 100))\n\
         expect_motion(\"travel\")\n"
    ));
    assert_eq!(report.statics(), ketchup_program::Statics::Verified);
    assert_eq!(report.exit_code(), 3, "{:?}", report.issues);
    for (language, says) in [
        (
            Language::Slovak,
            "<b>NEOVERENÉ</b> (návratový kód 3) — nič nie je nevyhovujúce",
        ),
        (Language::Slovak, "podmienka, ktorú uvádza program"),
        (Language::Czech, "podmínka, kterou uvádí program"),
    ] {
        let html = document("calculation.star", &report, language);
        assert!(html.contains(says), "{html}");
        assert!(html.contains("motion_unverified"), "{html}");
    }
}

/// R1119og-PG-802: battens screwed to the beam and to free posts 40 x 40 x
/// 2 400 touch its top, but the posts are too slender to hold it, so the check
/// counts no brace and the beam is not verified. The calculation listed the
/// battens as holding the top edge beside "nothing holds its compressed top".
#[test]
fn braces_the_check_dropped_are_not_listed_as_holding_and_held_ones_give_c_and_f_cap() {
    let mut source = slender_beam(false);
    for (index, x) in [300, 1200, 2100, 3600, 4500, 5400].iter().enumerate() {
        source.push_str(&format!(
            "box(\"post {index}\", (40, 40, 2400), at = ({x}, 1000, 0), material = \"GL24h\", grounded = True)
box(\"batten {index}\", (50, 1100, 50), at = ({x}, 0, 2400), material = \"GL24h\")
joint(\"batten {index}\", \"beam\", kind = \"screw\")
joint(\"batten {index}\", \"post {index}\", kind = \"screw\")
"
        ));
    }
    let report = report(&source);
    let load = report
        .loads
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert!(!load.braced_by.is_empty(), "the battens touch its top");
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_ne!(beam.status, "pass", "{beam:?}");
    assert!(beam.held_by.is_empty(), "{:?}", beam.held_by);
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "beam");
    assert!(!text.contains("horný okraj 325 mm (batten 0)"), "{text}");
    assert!(
        text.contains("žiadna časť nedrží okraj prvku do strany"),
        "{text}"
    );
    assert!(
        text.contains("batten 0") && text.contains("kontrola ich nezapočítala"),
        "{text}"
    );

    for (lang, reference) in [
        (Language::Slovak, "dôvod v časti Neoverené"),
        (Language::Czech, "důvod v části Neověřeno"),
    ] {
        let html = document("calculation.star", &report, lang);
        let text = section(&html, "beam");
        assert!(text.contains(reference), "{text}");
        assert!(
            text.contains("batten 0 holds its top edge through"),
            "{text}"
        );
        assert!(text.contains("too flexible or too slender"), "{text}");
    }

    // The battens on a grounded wall hold it: each with the stiffness C and
    // the force F_cap of its path to the ground.
    let report = self::report(&slender_beam(true));
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(beam.held_by.len(), 6, "{:?}", beam.held_by);
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "beam");
    let anchorage = beam.held_by[0]
        .anchorage
        .as_ref()
        .expect("a batten on the wall has a path to the ground");
    assert!(
        text.contains(&format!(
            "<td>batten 0</td><td>horný</td><td class=\"n\">325 mm</td><td class=\"n\">{} N/mm</td>",
            format!("{:.1}", anchorage.stiffness_n_mm).replace('.', ",")
        )),
        "{text}"
    );
    assert!(text.contains("F_cap"), "{text}");
    // R1124og-PG-902: a brace the check counts carries its design buckling
    // force, not the characteristic one of the load report, and is still the
    // same brace, not one the check dropped.
    assert!(!text.contains("kontrola ich nezapočítala"), "{text}");
    assert!(
        !text.contains("Výstuhy, ich ukotvenie a spojovacie"),
        "{text}"
    );
    assert!(
        !text.contains("Výstuhy, ich ukotvenie a spojovacie"),
        "{text}"
    );
}

#[test]
fn only_effective_battens_of_a_mixed_beam_are_printed_as_holding() {
    let mut source = slender_beam(false);
    let positions = [300, 1200, 2100, 3600, 4500, 5400];
    for (i, x) in positions.iter().enumerate() {
        let support = if i % 2 == 0 { "600, 100" } else { "40, 40" };
        source.push_str(&format!(
            r#"box("support {i}", ({support}, 2400), at = ({x}, 1000, 0), material = "GL24h", grounded = True)
box("batten {i}", (50, 1100, 50), at = ({x}, 0, 2400), material = "GL24h")
joint("batten {i}", "beam", kind = "screw")
joint("batten {i}", "support {i}", kind = "screw")
"#
        ));
    }
    let report = report(&source);
    let load = report
        .loads
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    let beam = report
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(load.braced_by.len(), 6, "{:?}", load.braced_by);
    assert_eq!(beam.held_by.len(), 3, "{:?}", beam.held_by);
    for (i, x) in positions.iter().enumerate() {
        let matches = |b: &ketchup_program::loads::Brace| {
            b.part == format!("batten {i}")
                && b.edge == "top"
                && b.from_mm == f64::from(x + 25)
                && b.to_mm == b.from_mm
        };
        let contact = load.braced_by.iter().find(|b| matches(b)).unwrap();
        let stiffness = contact.anchorage.as_ref().unwrap().stiffness_n_mm;
        assert_eq!(
            stiffness >= beam.bracing[0].stiffness_n_mm.unwrap(),
            i % 2 == 0
        );
        assert_eq!(beam.held_by.iter().any(matches), i % 2 == 0, "batten {i}");
    }
    let names = ["batten 0", "batten 2", "batten 4"];
    assert_eq!(beam.bracing[0].by, names);
    assert!(beam.missing.is_empty(), "{:?}", beam.missing);

    // An unknown joint at a bearing leaves the beam unverified, not its bracing.
    source.push_str("joint(\"beam\", \"post a\", kind = \"custom bearing\")\n");
    let other = self::report(&source);
    let member = other
        .design
        .members
        .iter()
        .find(|m| m.part == "beam")
        .unwrap();
    assert_eq!(member.held_by, beam.held_by);
    let [reason] = member.missing.as_slice() else {
        panic!("{:?}", member.missing);
    };
    assert!(reason.contains("custom bearing"), "{reason}");
    for (lang, top, dropped) in [
        (
            Language::Slovak,
            "horný",
            "sa okraja dotýkajú, ale kontrola ich nezapočítala",
        ),
        (
            Language::Czech,
            "horní",
            "se okraje dotýkají, ale kontrola je nezapočítala",
        ),
    ] {
        let html = document("calculation.star", &report, lang);
        let text = section(&html, "beam");
        assert_eq!(text.matches(" mm (batten ").count(), 3, "{text}");
        assert_eq!(text.matches("<tr><td>batten ").count(), 3, "{text}");
        for brace in &beam.held_by {
            let (name, x) = (&brace.part, brace.from_mm);
            assert!(
                text.contains(&format!("{top} okraj {x} mm ({name})")),
                "{text}"
            );
            assert!(
                text.contains(&format!(
                    "<tr><td>{name}</td><td>{top}</td><td class=\"n\">{x} mm</td>"
                )),
                "{text}"
            );
        }
        assert!(
            text.contains(&format!("<td>{top}</td><td>{}</td>", names.join(", "))),
            "{text}"
        );
        let note = format!("<p class=\"note\">batten 1, batten 3, batten 5 {dropped}.</p>");
        assert!(text.contains(&note), "{text}");

        let html = document("calculation.star", &other, lang);
        let text = section(&html, "beam");
        assert!(text.contains(&note), "{text}");
        assert!(
            text.contains(&format!("<li>{}</li>", escape(reason))),
            "{text}"
        );
    }
}

#[test]
fn a_brace_refused_by_a_few_newtons_does_not_print_the_force_it_must_take() {
    // R1124og-PG-907: forces were printed in kN to two decimals, so a brace
    // holding 259 N against 263 N read "0,26 kN" against "0,26 kN". They
    // print to the newton.
    let mut report = report(&slender_beam(true));
    let beam = report
        .design
        .members
        .iter_mut()
        .find(|m| m.part == "beam")
        .unwrap();
    let anchorage = beam.held_by[0].anchorage.as_mut().unwrap();
    anchorage.capacity_n = Some(259.0);
    let [top] = beam.bracing.as_mut_slice() else {
        panic!("one braced edge: {:?}", beam.bracing);
    };
    top.force_n = 263.0;
    top.axial_n = 5_000.2;
    let html = document("calculation.star", &report, Language::Slovak);
    let text = section(&html, "beam");
    assert!(text.contains("<td class=\"n\">0,259 kN</td>"), "{text}");
    assert!(
        text.contains("<td class=\"n\">5,000 kN</td><td class=\"n\">0,263 kN</td>"),
        "{text}"
    );
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[test]
fn a_program_without_members_says_it_has_none_and_the_language_codes_are_read() {
    let report = report("box(\"a\", (100, 100, 100))\n");
    let html = document("calculation.star", &report, Language::Slovak);
    assert!(html.contains("Program nemá žiadny nosný prvok"), "{html}");
    assert_eq!(Language::from_code("SK"), Some(Language::Slovak));
    assert_eq!(Language::from_code("cz"), Some(Language::Czech));
    assert_eq!(Language::from_code("cs"), Some(Language::Czech));
    assert_eq!(Language::from_code("de"), None);
}
