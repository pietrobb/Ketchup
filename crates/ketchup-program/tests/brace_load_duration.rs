//! Review 2026-11-25 R1125og-PG-1001 and PG-1004: the braces of a member buckle
//! at the design strength of each ultimate combination, and a brace of a
//! material naming no product has no known k_mod.

use super::hand_calculation::run;
use ketchup_program::Report;
use ketchup_program::calculation::{Language, document};
use ketchup_program::member_check::MemberCheck;
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("design.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn member<'a>(report: &'a Report, name: &str) -> &'a MemberCheck {
    report
        .design
        .members
        .iter()
        .find(|member| member.part == name)
        .unwrap_or_else(|| panic!("no check of {name}: {:?}", report.design.members))
}

/// A GL24h 80 x 400 beam over 5.8 m under `permanent` and `imposed` kN/m² on a
/// pad at mid-span, its top held by six strips `side` x `side` of `material`
/// screwed to it and to a grounded wall.
fn braced_beam(permanent: f64, imposed: f64, side: f64, material: &str) -> String {
    let mut source = format!(
        "load_path(only = [\"frame\"], carriers = [\"pad\"])
area_load(\"pg\", kind = \"permanent\", kn_m2 = {permanent}, on = [\"pad\"], source = \"test\")
area_load(\"pq\", kind = \"imposed\", kn_m2 = {imposed}, on = [\"pad\"], source = \"test\")
timber_design({{\"GL24h\": \"GL24h\", \"C24\": \"C24\"}})
timber_strength(\"bare C24\", strength_class = \"C24\", service_class = 1, glulam = False, fm_k = 24, fv_k = 4.0, fc0_k = 21, fc90_k = 2.5, e0_mean = 11000, e0_05 = 7400, source = \"test\")
box(\"post a\", (100, 80, 2000), material = \"GL24h\", grounded = True)
box(\"post b\", (100, 80, 2000), at = (5800, 0, 0), material = \"GL24h\", grounded = True)
box(\"beam\", (5900, 80, 400), at = (0, 0, 2000), material = \"GL24h\", tags = [\"frame\"])
box(\"pad\", (300, 80, 50), at = (2800, 0, 2400), material = \"GL24h\", tags = [\"pad\"])
box(\"wall\", (5900, 600, 2400), at = (0, 900, 0), material = \"GL24h\", grounded = True)
brace([\"beam\"], by = [\"strip\"], edge = \"top\")
"
    );
    for x in [300, 1200, 2100, 3600, 4500, 5400] {
        source.push_str(&format!(
            "box(\"strip {x}\", ({side}, 1500, {side}), at = ({}, 0, 2400), material = \"{material}\", tags = [\"strip\"])
joint(\"strip {x}\", \"beam\", kind = \"screw\", fasteners = [({x}, 40, 2400)])
joint(\"strip {x}\", \"wall\", kind = \"screw\", fasteners = [({x}, 1480, 2400)])
",
            f64::from(x) - side / 2.0
        ));
    }
    source
}

#[test]
fn braces_must_meet_stiffness_and_buckling_force_before_rounding() {
    // Vary the wall thickness for C alone, the strip section for buckling alone.
    let reference = report(&braced_beam(540.0, 0.0, 30.0, "C24"));
    let demand = &member(&reference, "beam").bracing[0];
    let mut differences = Vec::new();
    for (side, wall, holds) in [
        (30.0, 34.72547, false),
        (30.0, 34.725595, true),
        (20.50182879, 600.0, false),
        (20.50183514, 600.0, true),
    ] {
        let source = braced_beam(540.0, 0.0, side, "C24")
            .replace("5900, 600, 2400", &format!("5900, {wall}, 2400"))
            .replace("0, 900, 0", &format!("0, {}, 0", 1500.0 - wall));
        let checked = report(&source);
        let load = checked
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(load.braced_by.len(), 6);
        let path = load.braced_by[0].anchorage.as_ref().unwrap();
        let beam = member(&checked, "beam");
        let why = beam.missing.first().map_or("", String::as_str);
        let capacity = path.capacity_n.unwrap() * 0.6 / 1.3;
        let stiffness = demand.stiffness_n_mm.unwrap();
        let (provided, needed, reason) = if wall < 600.0 {
            assert!(capacity > demand.force_n);
            (path.stiffness_n_mm, stiffness, "against k_s N_d / a")
        } else {
            assert!(path.stiffness_n_mm > stiffness);
            (capacity, demand.force_n, "against F_d")
        };
        assert_eq!(format!("{provided:.3}"), format!("{needed:.3}"));
        assert_ne!(provided, needed);
        assert_eq!(provided > needed, holds);
        for (lang, flexible, buckling, free, warning) in [
            (
                Language::Slovak,
                "Nedostatočná tuhosť",
                "Vzper",
                "Voľný úsek",
                "Klopenie nie je overené",
            ),
            (
                Language::Czech,
                "Nedostatečná tuhost",
                "Vzpěr",
                "Volný úsek",
                "Klopení není ověřeno",
            ),
        ] {
            let html = document("design.star", &checked, lang);
            let text = html
                .split_once(". beam (")
                .unwrap()
                .1
                .split_once("</section>")
                .unwrap()
                .0;
            let (cause, other, unit) = if wall < 600.0 {
                (flexible, buckling, "N/mm")
            } else {
                (buckling, flexible, "N")
            };
            let comparison =
                format!("{cause}: {provided:.6} {unit} &lt; {needed:.6} {unit}").replace('.', ",");
            let stretch = format!("{free}: 100–5 800 mm");
            let correct = if holds {
                !text.contains(free)
                    && !text.contains(warning)
                    && !text.contains(&format!("{cause}:"))
                    && !text.contains("nezapočítala")
            } else {
                text.matches(&comparison).count() == 1
                    && text.matches(&stretch).count() == 1
                    && text.matches(warning).count() == 1
                    && text.contains(reason)
                    && text.contains("from 100 to 5800 mm")
            };
            assert!(!text.contains("zostávajúce výstuhy") && !text.contains("zbývající výztuhy"));
            if !correct || text.contains(&format!("{other}:")) {
                let notes: Vec<_> = text
                    .lines()
                    .filter(|line| line.starts_with("<p class=\"note\">"))
                    .collect();
                differences.push(format!(
                    "{lang:?}, holds={holds}, {comparison}, {stretch}: {notes:?}"
                ));
            }
        }
        let ok = if holds {
            beam.held_by.len() == 6 && why.is_empty() && beam.bracing[0].by.len() == 6
        } else {
            beam.held_by.is_empty()
                && beam.bracing.is_empty()
                && why.contains(reason)
                && why.contains(&provided.to_string())
                && why.contains(&needed.to_string())
                && why.contains("from 100 to 5800 mm")
        };
        if !ok {
            differences.push(format!(
                "side {side}, wall {wall}: {path:?}, held {}, demand {:?}, reason {why}",
                beam.held_by.len(),
                beam.bracing
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn mixed_shortfalls_name_only_the_strip_that_failed_each_requirement() {
    let source = braced_beam(540.0, 0.0, 30.0, "C24");
    let (evaluated, mut checked) = run("design.star", &source, &BTreeMap::new()).unwrap();
    let original = member(&checked, "beam");
    assert_eq!(original.held_by.len(), 6);
    let stiffness = original.bracing[0].stiffness_n_mm.unwrap();
    let force = original.bracing[0].force_n;
    let load = checked
        .loads
        .members
        .iter_mut()
        .find(|m| m.part == "beam")
        .unwrap();
    for brace in &mut load.braced_by {
        let path = brace.anchorage.as_mut().unwrap();
        match brace.part.as_str() {
            "strip 1200" => path.capacity_n = Some(260.0), // 120 N at 0.6 / 1.3
            "strip 4500" => path.stiffness_n_mm = 12.5,
            _ => {}
        }
    }
    checked.design = ketchup_program::member_check::member_checks(&evaluated.model, &checked.loads);
    let beam = member(&checked, "beam");
    let [demand] = beam.bracing.as_slice() else {
        panic!("{:?}", beam.bracing);
    };
    let names = ["strip 2100", "strip 300", "strip 3600", "strip 5400"];
    assert_eq!(demand.by, names);
    let mut held = Vec::new();
    for brace in &beam.held_by {
        held.push(brace.part.as_str());
        let path = brace.anchorage.as_ref().unwrap();
        assert!(path.stiffness_n_mm > demand.stiffness_n_mm.unwrap());
        assert!(path.capacity_n.unwrap() > demand.force_n);
    }
    held.sort_unstable();
    assert_eq!(held, names);
    // The longer free stretch reduces C, but the diagnosis uses the original demand.
    assert!(demand.stiffness_n_mm.unwrap() < stiffness);
    assert_eq!(beam.brace_shortfalls.len(), 2);
    let short = |name: &str| {
        beam.brace_shortfalls
            .iter()
            .find(|s| s.part == name)
            .unwrap()
    };
    assert_eq!(short("strip 1200").buckling_n, Some([120.0, force]));
    assert_eq!(short("strip 1200").stiffness_n_mm, None);
    assert_eq!(short("strip 4500").stiffness_n_mm, Some([12.5, stiffness]));
    assert_eq!(short("strip 4500").buckling_n, None);

    let mut differences = Vec::new();
    let final_c = format!("{:.1} N/mm", demand.stiffness_n_mm.unwrap()).replace('.', ",");
    assert_eq!(final_c, "40,6 N/mm");
    for (lang, flexible, buckling, context) in [
        (
            Language::Slovak,
            "Nedostatočná tuhosť",
            "Vzper",
            "Porovnania vyššie platia pre krok, v ktorom bola daná výstuha vyradená. Tabuľka uvádza požiadavky na zostávajúce výstuhy po prepočte.",
        ),
        (
            Language::Czech,
            "Nedostatečná tuhost",
            "Vzpěr",
            "Porovnání výše platí pro krok, ve kterém byla daná výztuha vyřazena. Tabulka uvádí požadavky na zbývající výztuhy po přepočtu.",
        ),
    ] {
        let html = document("design.star", &checked, lang);
        let text = html
            .split_once(". beam (")
            .unwrap()
            .1
            .split_once("</section>")
            .unwrap()
            .0;
        let (before, table) = text.split_once("požadovaná C (9.34)").unwrap();
        let row = table.lines().nth(1).unwrap();
        assert!(
            row.contains(&format!("<td>{}</td>", demand.by.join(", "))),
            "{row}"
        );
        assert!(row.ends_with(&format!(">{final_c}</td></tr>")), "{row}");
        if !before.contains(&format!("{context}</p>\n<table>")) {
            let notes: Vec<_> = before
                .lines()
                .filter(|s| s.contains("class=\"note\""))
                .collect();
            differences.push(format!("{lang:?}: {notes:?} {row}"));
        }
        assert_eq!(text.matches("<tr><td>strip ").count(), 4, "{text}");
        for name in &held {
            assert!(text.contains(&format!("<tr><td>{name}</td>")), "{text}");
        }
        let dropped = text
            .lines()
            .find(|line| line.contains("nezapočítala"))
            .unwrap();
        assert!(
            dropped.starts_with("<p class=\"note\">strip 1200, strip 4500 "),
            "{dropped}"
        );
        for (cause, name, comparison) in [
            (flexible, "strip 4500", "12,500 N/mm &lt; 48,737 N/mm"),
            (buckling, "strip 1200", "120,000 N &lt; 228,454 N"),
        ] {
            let note = format!("<p class=\"note\">{name} – {cause}: {comparison}.</p>");
            assert_eq!(text.matches(&format!("{cause}:")).count(), 1, "{text}");
            assert!(before.contains(&note), "{text}");
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn braces_at_exactly_the_required_stiffness_and_force_hold() {
    let source = braced_beam(540.0, 0.0, 30.0, "C24");
    let (evaluated, mut checked) = run("design.star", &source, &BTreeMap::new()).unwrap();
    let demand = &member(&checked, "beam").bracing[0];
    let stiffness = demand.stiffness_n_mm.unwrap();
    let force = demand.force_n;
    // Set the load-path inputs exactly at both limits, undoing k_mod / gamma_M.
    let characteristic = force * 1.3 / 0.6;
    assert_eq!(characteristic * 0.6 / 1.3, force);
    let load = checked
        .loads
        .members
        .iter_mut()
        .find(|m| m.part == "beam")
        .unwrap();
    for brace in &mut load.braced_by {
        let path = brace.anchorage.as_mut().unwrap();
        path.stiffness_n_mm = stiffness;
        path.capacity_n = Some(characteristic);
    }
    checked.design = ketchup_program::member_check::member_checks(&evaluated.model, &checked.loads);
    let beam = member(&checked, "beam");
    assert_eq!(beam.held_by.len(), 6, "{:?}", beam.missing);
    assert!(beam.missing.is_empty());
    for brace in &beam.held_by {
        let path = brace.anchorage.as_ref().unwrap();
        assert_eq!(path.stiffness_n_mm, stiffness);
        assert_eq!(path.capacity_n, Some(force));
        assert_eq!(path.force_n, Some(force));
    }
    let mut differences = Vec::new();
    for (lang, condition, caveat) in [
        (
            Language::Slovak,
            "v každej kombinácii pri jej k_mod platí pre vzper F_cap ≥ F_d",
            "spojovacích prostriedkov na sily F_d posúdená nie je",
        ),
        (
            Language::Czech,
            "v každé kombinaci při jejím k_mod platí pro vzpěr F_cap ≥ F_d",
            "spojovacích prostředků na síly F_d posouzena není",
        ),
    ] {
        let html = document("design.star", &checked, lang);
        let note = html
            .lines()
            .find(|line| line.contains("N_d a F_d"))
            .unwrap();
        if !note.contains(condition) || !note.contains(caveat) {
            differences.push(format!("{lang:?}, F_cap = F_d, 6/6: {note}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// R1125og-PG-1001 (= R1125lo-1): k_mod came from the combination of the
/// largest moment only. Under the permanent load alone C24 strips 20 x 20
/// buckle at 207.133 N (k_mod 0.6) against F_d = 228.454 N and the beam is not
/// verified; adding a small imposed load made 1.35 G + 1.5 Q govern the moment
/// with k_mod 0.8 (276.177 N), and the beam passed, though 1.35 G alone still
/// asks 228.454 N of strips good for 207.133 N at its k_mod.
#[test]
fn a_brace_buckles_under_every_combination_at_its_own_k_mod() {
    for imposed in [0.0, 60.0] {
        let checked = report(&braced_beam(540.0, imposed, 20.0, "C24"));
        let beam = member(&checked, "beam");
        assert_ne!(beam.status, "pass", "imposed {imposed}: {beam:?}");
        let reason = "buckles at k_c f_c,0,d A = 207.133 N (k_mod 0.6, 1.35 permanent) against F_d = 228.454 N";
        assert!(
            beam.missing.iter().any(|why| why.contains(reason)),
            "imposed {imposed}: {reason} in {:?}",
            beam.missing
        );
        assert!(
            beam.held_by.is_empty(),
            "imposed {imposed}: {:?}",
            beam.held_by
        );
    }
    // Strips 30 x 30 hold under both combinations; the calculation names the
    // combination and k_mod each buckles at.
    let checked = report(&braced_beam(540.0, 60.0, 30.0, "C24"));
    let beam = member(&checked, "beam");
    assert_eq!(beam.held_by.len(), 6, "{beam:?}");
    for brace in &beam.held_by {
        let anchorage = brace.anchorage.as_ref().unwrap();
        assert!(
            anchorage.k_mod.is_some() && anchorage.combination.is_some(),
            "{anchorage:?}"
        );
        assert!(anchorage.capacity_n >= anchorage.force_n, "{anchorage:?}");
    }
    let html = ketchup_program::calculation::document(
        "design.star",
        &checked,
        ketchup_program::calculation::Language::Slovak,
    );
    assert!(
        html.contains("<th>k_mod (kombinácia najbližšia vzperu)</th>"),
        "{html}"
    );
    assert!(html.contains("<td>0,60 (1.35 permanent)</td>"), "{html}");
}

/// R1126og-PG-1104: under G 400 + Q 106 kN/m² strips 20 x 20 hold, buckling at
/// 0.207 kN (k_mod 0.6, 1.35 permanent) against the 0.169 kN that combination
/// asks; the calculation printed only the largest F_d, 0.219 kN of 1.35 G +
/// 1.5 Q, so the brace looked too weak for what the check accepted.
#[test]
fn the_calculation_prints_the_force_of_the_combination_a_brace_buckles_in() {
    let checked = report(&braced_beam(400.0, 106.0, 20.0, "C24"));
    let beam = member(&checked, "beam");
    assert_eq!(beam.status, "pass", "{beam:?}");
    assert_eq!(beam.held_by.len(), 6, "{beam:?}");
    let html = ketchup_program::calculation::document(
        "design.star",
        &checked,
        ketchup_program::calculation::Language::Slovak,
    );
    let row =
        "<td class=\"n\">0,207 kN</td><td class=\"n\">0,169 kN</td><td>0,60 (1.35 permanent)</td>";
    assert_eq!(html.matches(row).count(), 6, "{html}");
    assert!(html.contains("<th>F_d (tej kombinácie)</th>"), "{html}");
}

/// R1125og-PG-1004: a brace of a material naming no product took the k_mod and
/// gamma_M of solid timber, though a member of it is not verified for that.
#[test]
fn a_brace_of_a_material_naming_no_product_leaves_the_member_not_verified() {
    let named = report(&braced_beam(100.0, 0.0, 30.0, "C24"));
    assert_eq!(member(&named, "beam").held_by.len(), 6);
    let material = r#"bare "C24" \ <A&B>"#;
    let source = braced_beam(100.0, 0.0, 30.0, "bare C24")
        .replace("\"bare C24\"", &format!("{material:?}"))
        .replace("strip 300", r"strip 300\\\\A");
    let bare = report(&source);
    let beam = member(&bare, "beam");
    assert_eq!(beam.status, "not_verified", "{beam:?}");
    let json = serde_json::to_value(beam).unwrap();
    assert_eq!(json["status"], "not_verified");
    assert_eq!(json["missing"], serde_json::json!(beam.missing));
    let parts = [
        r"strip 300\\A",
        "strip 1200",
        "strip 2100",
        "strip 3600",
        "strip 4500",
        "strip 5400",
    ];
    for part in parts {
        let reason = format!(
            "{part} braces it, but timber_strength({material:?}) names no product (product=\"solid\", \"osb3\", ...), so the k_mod and gamma_M it buckles at are unknown"
        );
        assert!(beam.missing.contains(&reason), "{:?}", beam.missing);
    }
    let mut differences = Vec::new();
    for (lang, status, brace, explanation) in [
        (
            Language::Slovak,
            "neoverené",
            "Výstuha",
            "pri materiáli „bare &quot;C24&quot; \\ &lt;A&amp;B&gt;“ chýba druh dreveného výrobku, preto nemožno určiť k_mod a γ_M",
        ),
        (
            Language::Czech,
            "neověřeno",
            "Výztuha",
            "u materiálu „bare &quot;C24&quot; \\ &lt;A&amp;B&gt;“ chybí druh dřevěného výrobku, proto nelze určit k_mod a γ_M",
        ),
    ] {
        let html = document("design.star", &bare, lang);
        let summary = html
            .lines()
            .find(|row| row.contains("<td>beam</td>") && row.contains("class=\"fail\""))
            .unwrap();
        let detail = html
            .split_once(". beam (nosník)")
            .unwrap()
            .1
            .split_once("</section>")
            .unwrap()
            .0;
        assert!(
            summary.contains(status)
                && detail.contains(&format!("class=\"not_verified\">{status}"))
        );
        for (place, text) in [("summary", summary), ("detail", detail)] {
            let identified = parts.iter().all(|part| {
                let message = format!("{brace} {part}: {explanation}");
                text.matches(&message).count() == 1
            });
            if !identified
                || text.contains("timber_strength(")
                || text.contains("names no product")
                || text.contains("<A&B>")
                || text.contains("k_def a γ_M")
            {
                let first = text.split_once("„bare ").map_or(text, |(_, rest)| rest);
                differences.push(format!("{lang:?} {place}: {first:.160}"));
            }
        }
        let control = document("design.star", &named, lang);
        assert!(
            !control.contains("druh dreveného výrobku")
                && !control.contains("druh dřevěného výrobku")
        );
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
