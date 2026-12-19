use super::*;

#[test]
fn shear_limits_keep_coincident_forces_on_the_same_side() {
    let components = [
        vec![(4.0, 4.0, 3.0), (4.0, 4.0, 7.0)],
        vec![(2.0, 6.0, 10.0)],
    ];
    for (kind, left, right) in [
        (Kind::Span, [7.0, 1.0], [-3.0, 1.0]),
        (Kind::LeftCantilever, [0.0, 5.0], [10.0, 5.0]),
        (Kind::RightCantilever, [10.0, 5.0], [0.0, 5.0]),
    ] {
        let seg = segment(
            kind,
            &components,
            &[[0.0, 10.0], [0.0, 0.0]],
            1.0,
            1.0,
            vec![0.0, 4.0, 10.0],
            |_| [[1.0, 0.0]; 2],
        );
        let (_, limits) = seg.shear_limits.iter().find(|(x, _)| *x == 4.0).unwrap();
        assert_eq!(limits[0], left);
        assert_eq!(limits[1], right);
        assert_eq!([seg.shears[0][1], seg.shears[1][1]], right);
    }
}

#[test]
fn bending_peak_uses_the_combined_moment_between_pattern_changes() {
    // M_G = -0.3x, M_Q = x(10-x)-9. Q adds only on (1,9) to the
    // upper envelope, where favourable G shifts its vertex from 5 to 4.9.
    let seg = segment(
        Kind::Span,
        &[vec![], vec![(0.0, 10.0, 20.0)]],
        &[[0.0, -3.0], [-9.0, -9.0]],
        1.0,
        1.0,
        vec![0.0, 10.0],
        |_| [[1.0, 0.0]; 2],
    );
    let factors = Loads::from([("permanent".to_owned(), 1.35), ("imposed".to_owned(), 1.5)]);
    let square = polygon(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    let along = Along::Prismatic(Bending::of(&Section::new(&square, &[], 1)));
    let peaks = bending_peaks(&seg, &[0, 1], &factors, &along);
    assert!(peaks.iter().any(|(x, m)| {
        (x - 4.9).abs() < 1e-12
            && (envelope(&factors, &[0, 1], m, Some(1.0)) - 22.515).abs() < 1e-12
    }));
}

#[test]
fn rounded_cantilever_end_preserves_patch_force_and_support_moment() {
    let mut differences = Vec::new();
    for (end, from, to, reported_to, support) in [
        (2647.5364, 2100.0, 2647.46, 2647.5, 1999.96),
        (2647.5364, 2100.0, 2647.46, 2647.5, 2000.0),
        (2647.5364, 2100.0, 2647.46, 2647.5, 2000.04),
        (2647.5364, 2100.0, 2647.5364, 2647.5, 2000.0),
        (2647.4636, 2100.0, 2647.4636, 2647.5, 2000.0),
        (2647.5364, 2100.0, 2647.4, 2647.4, 2000.0),
        (2647.4636, 2100.0, 2647.4, 2647.4, 2000.0),
        (2647.5364, 2100.04, 2647.46, 2647.5, 2000.0),
    ] {
        // Vary the pressure on a 500 mm wide deck to keep its load at 1000 N.
        let length = to - from;
        let pressure = 2000.0 / length;
        let source = format!(
            r#"load_path(only = ["frame"], carriers = ["deck"])
area_load("live", kind = "imposed", kn_m2 = {pressure}, on = ["deck"], source = "test")
timber_design({{"C24": "C24"}})
box("left", (100, 100, 2000), grounded = True)
box("right", (100, 100, 2000), at = ({support} - 50, 0, 0), grounded = True)
part = extrude("beam", profile = [(0, 0), ({end}, 0), ({end}, 200), (0, 200)],
               distance = 100, material = "C24", tags = ["frame"])
place(part, origin = (0, 100, 2000), z = (0, -1, 0), x = (1, 0, 0))
box("deck", ({length}, 500, 20), at = ({from}, -200, 2200), tags = ["deck"])
"#
        );
        let (model, report) = crate::run("tip.star", &source, &BTreeMap::new()).unwrap();
        let load = &report.loads.members[0];
        assert_eq!(load.patches.len(), 1);
        let json = serde_json::to_value(load).unwrap();
        assert_eq!(json["length_mm"], 2647.5);
        assert_eq!(json["patches"][0]["from_mm"], 2100.0);
        assert_eq!(json["patches"][0]["to_mm"], reported_to);
        let right = load
            .reactions
            .iter()
            .position(|r| r.part == "right")
            .unwrap();
        assert_eq!(json["reactions"][right]["at_mm"], 2000.0);
        let at = load.reactions[right].at_mm;
        let shape = shape(model.model.parts_by_name()["beam"], load.axis).unwrap();
        let design = Design {
            class: &model.model.strength_classes["C24"],
            gamma_m: 1.3,
            kdef: 0.6,
        };
        let (uls, _) = combinations(&["imposed"], design.kdef, (0.0, 0.0));
        let result = beam_checks(load, &shape, &design, &uls, &[]);
        // Recover the unfactored actions from the unrounded C24 checks.
        let u = |name| {
            result
                .checks
                .iter()
                .find(|c| c.name == name)
                .unwrap()
                .utilization
        };
        let force = u("shear") * (0.67 * 100.0 * 200.0 / 1.5) * (0.8 * 4.0 / 1.3) / 1.5;
        let moment = u("bending") * (100.0 * 200.0 * 200.0 / 6.0) * (0.8 * 24.0 / 1.3) / 1.5;
        let expected = 1000.0 * ((from + to) / 2.0 - support);
        let patch = &load.patches[0];
        if !((at - support).abs() < 1e-9
            && (load.length_mm - end).abs() < 1e-9
            && (patch.from_mm - from).abs() < 1e-9
            && (patch.to_mm - to).abs() < 1e-9
            && (force - 1000.0).abs() < 1e-9
            && (moment - expected).abs() < 1e-6)
        {
            differences.push(format!(
                "end={end} from={from} to={to} support={support}: got {} [{}..{}] at={at}, F={force} M={moment}, expected 1000 and {expected}",
                load.length_mm, patch.from_mm, patch.to_mm
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn thin_taper_tip_modulus_is_independent_of_profile_origin() {
    let along = Along::Profile {
        profile: polygon(&[[0.0, 3563.0], [1.0, 3562.0], [1.0, 3563.0]]),
        long: 0,
        start: 0.0,
        long_axis: [0.0, 0.0],
        other: [0.0, 1.0],
        extrusion: [1.0, 0.0],
        distance: 80.0,
        corners: vec![0.0, 1.0],
    };
    let h = 1.0 / 32.0;
    let section = along.at(h, &mut HashMap::new()).unwrap();
    let expected = 80.0 * h * h / 6.0;
    assert!(
        (section.modulus / expected - 1.0).abs() < 1e-12,
        "{} != {expected}",
        section.modulus
    );
}

#[test]
fn tapered_cantilever_bending_peaks_inside_a_linear_negative_moment() {
    // Tip load: M = -x, W = (2+x)^2/6. The maximum |M|/W is 3/4 at x=2.
    let seg = segment(
        Kind::LeftCantilever,
        &[vec![(0.0, 0.0, 1.0)]],
        &[[0.0; 2]],
        1.0,
        1.0,
        vec![0.0, 10.0],
        |_| [[1.0, 0.0]; 2],
    );
    let along = Along::Profile {
        profile: polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 12.0], [0.0, 2.0]]),
        long: 0,
        start: 0.0,
        long_axis: [0.0, 0.0],
        other: [0.0, 1.0],
        extrusion: [1.0, 0.0],
        distance: 1.0,
        corners: vec![0.0, 10.0],
    };
    let factors = Loads::from([("imposed".to_owned(), 1.0)]);
    let peaks = bending_peaks(&seg, &[1], &factors, &along);
    assert!(peaks.iter().any(|(x, m)| {
        (x - 2.0).abs() < 1e-6 && (-6.0 * m[0] / (2.0 + x).powi(2) - 0.75).abs() < 1e-12
    }));
}

#[test]
fn deflection_integrates_loads_between_stations_on_spans_and_both_cantilevers() {
    // Unit EI, length 10. Neither the point nor the patch edges are stations.
    for (kind, point, patch, tip) in [
        (Kind::RightCantilever, 7.0, (6.0, 8.0), 3),
        (Kind::LeftCantilever, 3.0, (2.0, 4.0), 0),
    ] {
        let seg = segment(
            kind,
            &[
                vec![(point, point, 1.0)],
                vec![(patch.0, patch.1, 2.0)],
                vec![(0.0, 10.0, 10.0)],
            ],
            &[[0.0; 2]; 3],
            1.0,
            1.0,
            vec![0.0, 1.0, 5.0, 10.0],
            |_| [[1.0, 0.0]; 2],
        );
        // Tip displacement for a unit force at a: a²(3L-a)/6; integrate for q=1.
        let integral = |a: f64| 10.0 * a.powi(3) / 6.0 - a.powi(4) / 24.0;
        let expected = [
            49.0 * 23.0 / 6.0,
            integral(8.0) - integral(6.0),
            10_000.0 / 8.0,
        ];
        for (w, expected) in seg.deflections[0].iter().zip(expected) {
            assert!(
                (w[tip] - expected).abs() < 1e-10,
                "{} != {expected}",
                w[tip]
            );
            assert_eq!(w[3 - tip], 0.0);
        }
    }
    let seg = segment(
        Kind::Span,
        &[vec![(3.0, 3.0, 1.0)]],
        &[[0.0; 2]],
        1.0,
        1.0,
        vec![0.0, 5.0, 10.0],
        |_| [[1.0, 0.0]; 2],
    );
    // Midspan under an eccentric unit load: a(3L²-4a²)/48.
    assert!((seg.deflections[0][0][1] - 16.5).abs() < 1e-12);
}

fn settled(utilizations: &[f64]) -> MemberCheck {
    let mut member = MemberCheck {
        part: "beam".to_owned(),
        role: "beam",
        strength_class: None,
        service_class: None,
        glulam: false,
        section_mm: None,
        utilization: None,
        unrounded_utilization: None,
        governing: None,
        checks: ["bending", "shear"]
            .iter()
            .zip(utilizations)
            .map(|(name, utilization)| Check {
                name,
                utilization: *utilization,
                unrounded_utilization: None,
                combination: String::new(),
                at: String::new(),
            })
            .collect(),
        status: "not_verified",
        missing: Vec::new(),
        bracing: Vec::new(),
        held_by: Vec::new(),
        brace_shortfalls: Vec::new(),
        unverified_stretch_mm: None,
    };
    settle(&mut member);
    member
}

#[test]
fn a_utilization_that_is_not_a_number_never_passes_and_never_hides_a_failure() {
    let unknown = settled(&[f64::NAN, 0.5]);
    assert_eq!(unknown.status, "not_verified");
    assert_eq!(unknown.utilization, Some(0.5));
    assert_eq!(unknown.missing, ["a utilization is not a number"]);
    assert_eq!(settled(&[f64::NAN, 1.2]).status, "fail");
    assert_eq!(settled(&[0.4, 0.5]).status, "pass");
}

#[test]
fn a_utilization_just_over_one_fails_even_though_it_rounds_to_one() {
    let over = settled(&[1.0004, 0.5]);
    assert_eq!(over.status, "fail");
    assert_eq!(over.governing.as_deref(), Some("bending"));
    assert_eq!(settled(&[1.0, 0.5]).status, "pass");
}

#[test]
fn summary_ranks_separate_beams_before_rounding_even_after_serialization() {
    use serde_json::json;

    for (high, low, status, shown) in [
        (1.0004, 0.9996, "fail", 1.0004),
        (0.8004, 0.7996, "pass", 0.8),
        (1.0, 0.9996, "pass", 1.0),
    ] {
        let mut a = settled(&[high]);
        a.part = "A".to_owned();
        let mut b = settled(&[0.2, low]);
        b.part = "B".to_owned();
        assert_eq!(a.utilization, b.utilization);
        let mut design = DesignReport {
            members: vec![a, b],
            ..Default::default()
        };
        for order in ["AB", "BA"] {
            let bytes = serde_json::to_vec(&design).unwrap();
            let restored: DesignReport = serde_json::from_slice(&bytes).unwrap();
            let statics = serde_json::to_value(restored.summary()).unwrap();
            assert_eq!(statics, json!(design.summary()));
            let fail = usize::from(status == "fail");
            assert_eq!(statics["members"], 2);
            assert_eq!(statics["with_utilization"], 2);
            assert_eq!(statics["pass"], 2 - fail);
            assert_eq!(statics["fail"], fail);
            assert_eq!(statics["not_verified"], 0);
            assert_eq!(
                statics["failing"],
                if fail == 1 { json!(["A"]) } else { json!([]) }
            );
            let expected = json!({
                "part": "A", "governing": "bending", "status": status, "utilization": shown
            });
            assert_eq!(statics["highest"], expected, "{order} A={high} B={low}");
            design.members.reverse();
        }
    }
}

#[test]
fn summary_accepts_older_members_without_the_original_maximum() {
    let mut old = serde_json::to_value(settled(&[0.8123])).unwrap();
    old.as_object_mut().unwrap().remove("unrounded_utilization");
    let design = DesignReport {
        members: vec![serde_json::from_value(old).unwrap(), settled(&[])],
        ..Default::default()
    };
    let summary = design.summary();
    assert_eq!(summary.with_utilization, 1);
    assert_eq!(summary.not_verified, 1);
    assert_eq!(summary.highest.unwrap().utilization, 0.812);
}

#[test]
fn bearing_uses_unrounded_reaction_and_contact_area() {
    // C24, imposed: R_limit = A * 2.5 * 0.8 / (1.3 * 1.5) = A * 40/39.
    // A 2 m² deck gives each post 1000 N per kN/m², without self-weight.
    let mut differences = Vec::new();
    for (reaction, area) in [
        (7999.96, 7800.0),
        (8000.0, 7800.0),
        (8000.04, 7800.0),
        (8000.0, 7799.96),
        (8000.0, 7800.04),
    ] {
        let width = area / 100.0;
        let pressure = reaction / 1000.0;
        let source = format!(
            r#"load_path(only = ["frame"], carriers = ["deck"])
area_load("live", kind = "imposed", kn_m2 = {pressure}, on = ["deck"], source = "test")
timber_design({{"C24": "C24"}})
box("left", (100, {width}, 2000), grounded = True)
box("right", (100, {width}, 2000), at = (3900, 0, 0), grounded = True)
box("beam", (4000, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("deck", (4000, 500, 20), at = (0, -200, 2200), tags = ["deck"])
"#
        );
        let (_, report) = crate::run("bearing.star", &source, &BTreeMap::new()).unwrap();
        let load = &report.loads.members[0];
        assert_eq!(load.patches.len(), 1);
        assert_eq!(load.reactions.len(), 2);
        for r in &load.reactions {
            assert!((r.contact_mm2 - area).abs() < 1e-9);
            assert!((r.loads_n["imposed"] - reaction).abs() < 1e-9);
            let json = serde_json::to_value(r).unwrap();
            assert_eq!(json["contact_mm2"], 7800.0);
            assert_eq!(json["loads_n"]["imposed"], 8000.0);
        }
        let bearing = report.design.members[0]
            .checks
            .iter()
            .find(|c| c.name == "bearing")
            .unwrap();
        let u = bearing.unrounded_utilization.unwrap();
        let expected = reaction * 39.0 / (area * 40.0);
        if (u - expected).abs() > 1e-12 || (u > 1.0) != (expected > 1.0) {
            differences.push(format!(
                "R={reaction} A={area}: u={u:?}, expected {expected:?}"
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn printed_bearings_keep_the_governing_place_and_limit_before_rounding() {
    use crate::calculation::{Language, document};

    let (_, mut report) = crate::run("beam.star", "", &Default::default()).unwrap();
    for (high, low, status, a_cell, b_cell) in [
        (1.0004, 0.9996, "fail", "n fail\">1,0004", "n\">0,9996"),
        (1.0, 0.9996, "pass", "n\">1,000", "n\">0,9996"),
        (1.00001, 0.9996, "fail", "n fail\">1,00001", "n\">0,9996"),
        (0.8004, 0.7996, "pass", "n\">0,8004", "n\">0,7996"),
    ] {
        for reverse in [false, true] {
            let mut member = settled(&[]);
            for (at, utilization) in [("A", high), ("B", low)] {
                member.checks.push(Check {
                    name: "bearing",
                    utilization,
                    unrounded_utilization: None,
                    combination: "permanent".to_owned(),
                    at: at.to_owned(),
                });
            }
            if reverse {
                member.checks.reverse();
            }
            settle(&mut member);
            assert_eq!(member.status, status);
            report.design.members = vec![member];
            for language in [Language::Slovak, Language::Czech] {
                let html = document("beam.star", &report, language);
                let row = |at: &str| html.lines().find(|line| line.contains(at)).unwrap();
                let a = row("<td>A</td>");
                let b = row("<td>B</td>");
                assert!(a.contains("(rozhoduje)"), "{a}");
                assert!(!b.contains("(rozhoduje)"), "{b}");
                assert!(a.contains(&format!("class=\"{a_cell}</td>")), "{a}");
                assert!(b.contains(&format!("class=\"{b_cell}</td>")), "{b}");
            }
        }
    }
}

/// Review 2026-11-09 PG-310.
#[test]
fn repeats_are_listed_once_in_the_order_they_first_come() {
    let listed = |items: &[&str]| distinct(items.iter().map(|s| (*s).to_owned()).collect());
    assert_eq!(listed(&["wool", "foam", "wool"]), ["wool", "foam"]);
    assert_eq!(listed(&["b", "a", "b", "a", "c"]), ["b", "a", "c"]);
}
