use super::hand_calculation::run;
use ketchup_program::Report;
use ketchup_program::joint_check::{
    NO_LOAD, NO_RATING, NO_SERVICE_CLASS, NO_TENSION_RATING, density_below, density_unknown,
    not_bearing, service_class_outside,
};
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("joints.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn rejected(source: &str) -> String {
    match run("joints.star", source, &BTreeMap::new()) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => error.to_string(),
    }
}

/// A 60 x 200 mm joist hanging on a 120 x 240 mm header beside it.
const FRAME: &str = "
header = box(\"header\", (120, 2000, 240), grounded = True)
joist = box(\"joist\", (3000, 60, 200), at = (120, 500, 40))
";

#[test]
fn an_arunda_joint_carries_its_published_allowable_load_but_stays_unverified_without_a_load() {
    let report = report(&format!("{FRAME}arunda(joist, header, \"50 B\")\n"));
    assert_eq!(report.errors, 0, "{:?}", report.issues);
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    assert_eq!(check.parts, ["joist".to_owned(), "header".to_owned()]);
    assert_eq!(check.kind, "Arunda 50 B");
    let rating = check.rating.as_ref().expect("Arunda is rated");
    // 240 kg, the lowest value of the 50 mm template's range.
    assert!(
        (rating.load_n.unwrap() - 240.0 * 9.81).abs() < 1e-9,
        "{rating:?}"
    );
    assert_eq!(rating.basis, "allowable");
    assert!(rating.source.contains("arunda.sk"), "{}", rating.source);
    assert!(rating.note.contains("not an ETA or EC5"), "{}", rating.note);
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [NO_LOAD]);
}

/// Review 2026-11-20 ac P3: `--summary` counted only the members in its
/// statics block, so a program whose joints left the verdict not verified
/// showed every member passing and nothing else.
#[test]
fn the_summary_counts_the_joints_of_the_statics_verdict() {
    let directory = std::env::temp_dir().join(format!("ketchup-summary-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("joints.star");
    std::fs::write(&file, format!("{FRAME}arunda(joist, header, \"50 B\")\n")).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
        .arg("check")
        .arg(&file)
        .arg("--summary")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    let summary: serde_json::Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {output:?}"));
    assert_eq!(summary["statics_verdict"], "not_verified", "{summary:#}");
    assert_eq!(
        summary["statics"]["joints"],
        serde_json::json!({"checked": 1, "pass": 0, "fail": 0, "not_verified": 1}),
        "{summary:#}"
    );
}

/// Review 2026-10-09 (P3): the dovetail was missing from BTLx without a word.
#[test]
fn an_arunda_dovetail_that_no_export_cuts_is_a_warning() {
    let report = report(&format!("{FRAME}arunda(joist, header, \"50 B\")\n"));
    assert_eq!(report.errors, 0, "{:?}", report.issues);
    let not_cut = report
        .issues
        .iter()
        .find(|issue| issue.message.contains("dovetail is not cut"))
        .unwrap_or_else(|| panic!("{:?}", report.issues));
    assert_eq!(not_cut.severity, ketchup_program::Severity::Warning);
    assert!(not_cut.message.contains("BTLx"), "{}", not_cut.message);
    assert_eq!(not_cut.parts, ["joist", "header"]);
    // Stated as routed in the workshop, it is the same rated joint without the warning.
    let routed = self::report(&format!(
        "{FRAME}arunda(joist, header, \"50 B\", routed_by_hand = True)\n"
    ));
    assert_eq!(routed.issues, []);
    assert_eq!(routed.joints, report.joints);
    assert!(
        rejected(&format!(
            "{FRAME}check(False, \"x\", parts = [joist], hint = \"y\", severity = \"note\")\n"
        ))
        .contains("severity is \"error\" or \"warning\"")
    );
}

#[test]
fn a_hanger_without_a_published_rating_is_listed_as_not_verified() {
    let report = report(&format!(
        "{FRAME}joint(joist, header, kind = \"hanger\", fastener = \"strmeň\", bearing = True,
      rating = connector_rating_of(\"strmeň\"))
joint(joist, header, kind = \"screw\", fastener = \"vrut\")\n"
    ));
    // Only the bearing joint is listed; the screw only holds the joist in place.
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    assert_eq!(check.fastener.as_deref(), Some("strmeň"));
    assert!(check.rating.is_none());
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [NO_RATING, NO_LOAD]);
}

#[test]
fn an_arunda_template_must_suit_the_width_of_the_carried_timber() {
    let report = report(&format!("{FRAME}arunda(joist, header, \"120 B\")\n"));
    let issue = report
        .issues
        .iter()
        .find(|issue| {
            issue
                .message
                .contains("template 120 B takes timber 120-200 mm wide")
        })
        .unwrap_or_else(|| panic!("{:?}", report.issues));
    assert!(
        issue.message.contains("joist is 60 x 200 mm"),
        "{}",
        issue.message
    );
}

#[test]
fn a_rating_needs_a_bearing_joint_a_known_basis_and_a_source() {
    let rated = |args: &str| {
        format!(
            "{FRAME}joint(joist, header, kind = \"hanger\"{args},
      rating = connector_rating(load_n = 5000, basis = \"characteristic\", source = \"ETA-00/0000\"))\n"
        )
    };
    assert!(rejected(&rated("")).contains("add bearing=True"));
    let bearing = rated(", bearing = True");
    assert_eq!(report(&bearing).joints[0].missing, [NO_LOAD]);
    assert!(
        rejected(&bearing.replace("characteristic", "guessed"))
            .contains("rating basis must be one of")
    );
    assert!(rejected(&bearing.replace("ETA-00/0000", " ")).contains("rating source must name"));
    assert!(rejected(&bearing.replace("5000", "0")).contains("positive number of newtons"));
    // A bearing joint needs the load it may carry down, not only a pull.
    assert!(
        rejected(&bearing.replace("load_n = 5000", "tension_n = 5000")).contains("needs load_n")
    );
    assert!(
        rejected(&bearing.replace("load_n = 5000", "density_kg_m3 = 350"))
            .contains("neither load_n nor tension_n")
    );
}

/// `hung_source` with the joist on a catalogued connector instead, the header
/// of `header` timber and the materials of `classes` (timber_design).
fn hung_on(connector: &str, header: &str, classes: &str) -> Report {
    let source = hung_source("load_n = 1, basis = \"design\"");
    let (frame, _) = source.split_once("joint(joist").expect("the hanger");
    report(&format!(
        "{}{connector}\n",
        frame
            .replace(
                "timber_design({\"C24\": \"C24\"})",
                &format!("timber_design({classes})")
            )
            .replace(
                "(120, 2000, 240), grounded = True",
                &format!("(120, 2000, 240), material = \"{header}\", grounded = True")
            )
    ))
}

/// Review 2026-10-09 §5.2 step 16: a catalogued ETA joist hanger is checked
/// like any rating, and only where the timber is as dense as the table's.
#[test]
fn a_catalogued_joist_hanger_is_checked_on_its_eta_rating_for_dense_enough_timber() {
    let sae = "connector(joist, header, \"SAE380\")";
    let check = only_check(&hung_on(sae, "C24", "{\"C24\": \"C24\"}"));
    assert_eq!(check.kind, "connector");
    assert_eq!(check.fastener.as_deref(), Some("SAE380"));
    let rating = check.rating.as_ref().expect("catalogued");
    assert_eq!(rating.load_n, Some(22300.0));
    assert_eq!(rating.basis, "characteristic");
    assert_eq!(rating.density_kg_m3, Some(350.0));
    assert!(rating.source.contains("ETA-06/0270"), "{}", rating.source);
    // 1.5 Q against kmod (medium term, 0.8) R1,k / 1.3.
    let q = check.load_n.as_ref().expect("a load")["imposed"];
    let expected = 1.5 * q / (0.8 * 22300.0 / 1.3);
    assert!(
        (check.utilization.unwrap() - expected).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "pass", "{check:?}");

    // C16 (rho_k 310) is lighter than the C24 (350) the table holds for.
    let check = only_check(&hung_on(sae, "C24", "{\"C24\": \"C16\"}"));
    assert_eq!(check.status, "not_verified");
    assert_eq!(
        check.missing,
        [
            density_below("joist", "C16", 310.0, 350.0),
            density_below("header", "C16", 310.0, 350.0)
        ]
    );
    // A header of timber with no strength class: its density is unknown.
    let check = only_check(&hung_on(sae, "spruce", "{\"C24\": \"C24\"}"));
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [density_unknown("header", 350.0)]);
    // Glulam GL24h (385) is dense enough.
    let check = only_check(&hung_on(
        sae,
        "BSH",
        "{\"C24\": \"C24\", \"BSH\": \"GL24h\"}",
    ));
    assert_eq!(check.status, "pass", "{check:?}");

    assert!(
        rejected(&format!("{FRAME}connector(joist, header, \"SAE999\")\n"))
            .contains("no rating for \"SAE999\"")
    );
}

/// Review 2026-10-09 §5.2 step 16: an angle bracket is not bearing; its
/// published pull is still checked, and a program may override the catalogue.
#[test]
fn a_catalogued_pair_of_angle_brackets_holds_a_member_down_and_its_rating_can_be_overridden() {
    let classes = "timber_design({\"C24\": \"C24\"})\n";
    let abr = |ratings: &str| {
        only_check(&anchored(&format!(
            "{classes}connector(beam, post, \"ABR105 pair CNA4.0x35\"{ratings})"
        )))
    };
    let check = abr("");
    assert_eq!(check.kind, "connector");
    assert!(check.load_n.is_none(), "not bearing: {check:?}");
    let rating = check.rating.as_ref().expect("catalogued");
    assert_eq!(rating.load_n, None);
    assert_eq!(rating.tension_n, Some(8840.0));
    assert!(rating.source.contains("ETA-06/0106"), "{}", rating.source);
    let design = check.tension.as_ref().expect("a pull").design_n;
    assert!((design - 794.0).abs() < 0.5, "{design}");
    // Characteristic: kmod of the permanent load that also lifts, 0.6 in
    // service class 1, over gamma_M 1.3.
    assert!(
        (check.utilization.unwrap() - design / (0.6 * 8840.0 / 1.3)).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "pass", "{check:?}");
    assert!(check.missing.is_empty(), "{:?}", check.missing);

    // The program's own rating replaces the catalogue's.
    let check = abr(", ratings = connector_ratings({\"ABR105 pair CNA4.0x35\": \
         connector_rating(tension_n = 500, basis = \"design\", source = \"site pull test\")})");
    assert_eq!(check.rating.as_ref().unwrap().source, "site pull test");
    assert!(
        (check.utilization.unwrap() - design / 500.0).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "fail");
    // ...and None takes a rating out.
    assert!(
        rejected(&format!(
            "{FRAME}connector(joist, header, \"SAE380\", ratings = connector_ratings({{\"SAE380\": None}}))\n"
        ))
        .contains("no rating for \"SAE380\"")
    );
}

/// Review 2026-10-29 PG-65: a catalogued hanger was rated whatever joist it
/// held. Its ETA tabulates R1,k for some joist widths, the hanger is (A - b)/2
/// deep around a joist b wide, and it must be at least 60 % of the joist deep.
#[test]
fn a_catalogued_hanger_is_rated_only_around_a_joist_it_is_made_for() {
    let misfit = |source: &str, wanted: &str| {
        let report = report(source);
        let issue = report
            .issues
            .iter()
            .find(|issue| issue.message.contains(wanted))
            .unwrap_or_else(|| panic!("{wanted} in {:?}", report.issues));
        assert_eq!(issue.severity, ketchup_program::Severity::Error);
        assert_eq!(issue.parts, ["joist", "header"]);
        report
    };
    // SAE250 around the 60 mm joist is 95 mm deep: the 200 mm joist would tip in it.
    let tipping = misfit(
        &format!("{FRAME}connector(joist, header, \"SAE250\")\n"),
        "SAE250 holds a joist 60 mm wide only 95-158.3 mm high; joist is 200 mm",
    );
    let [check] = tipping.joints.as_slice() else {
        panic!("{:?}", tipping.joints);
    };
    assert!(check.rating.is_none(), "{check:?}");
    assert_eq!(check.status, "not_verified");
    // SAE380 is tabulated for joists 38-100 mm wide.
    misfit(
        &format!("{FRAME}connector(joist, header, \"SAE380\")\n").replace("60, 200)", "120, 200)"),
        "SAE380 is rated for joists 38-100 mm wide; joist is 120 mm",
    );
    // A pair of ABR105 nails its 105 mm flange to the held member's side.
    misfit(
        &format!("{FRAME}connector(joist, header, \"ABR105 pair CNA4.0x35\")\n")
            .replace("60, 200)", "60, 100)"),
        "ABR105 nails its 105 mm flange to the side of a member at least 105 mm high; joist is 100 mm",
    );

    // pick=True takes the catalogued hanger that fits.
    let picked = report(&format!(
        "{FRAME}connector(joist, header, \"SAE\", pick = True)\n"
    ));
    assert_eq!(picked.errors, 0, "{:?}", picked.issues);
    assert_eq!(picked.joints[0].fastener.as_deref(), Some("SAE380"));
    assert!(
        rejected(
            &format!("{FRAME}connector(joist, header, \"SAE\", pick = True)\n")
                .replace("60, 200)", "120, 200)")
        )
        .contains("none of SAE250, SAE380, SAE500 fits")
    );
}

/// Review 2026-10-29 PG-65: the ETAs hold for service classes 1 and 2, and
/// the nails their ratings count were in neither the hardware list nor a quote.
#[test]
fn a_catalogued_connector_holds_in_its_service_classes_with_the_nails_it_counts() {
    let sae = "connector(joist, header, \"SAE380\")";
    let report = hung_on(sae, "C24", "{\"C24\": \"C24\"}, service_class = 3");
    let check = only_check(&report);
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [service_class_outside("joist", 3, &[1, 2])]);
    assert_eq!(
        check.rating.as_ref().unwrap().service_classes,
        [1, 2],
        "{check:?}"
    );

    let bought = |report: &Report| {
        report
            .bom
            .hardware
            .iter()
            .map(|row| (row.item.clone(), row.count))
            .collect::<Vec<_>>()
    };
    let report = hung_on(sae, "C24", "{\"C24\": \"C24\"}");
    assert_eq!(
        bought(&report),
        [
            ("SAE380".to_owned(), 1),
            ("square twist nail 3.75x30".to_owned(), 34)
        ]
    );
    let report = anchored(
        "timber_design({\"C24\": \"C24\"})\nconnector(beam, post, \"ABR105 pair CNA4.0x50\")",
    );
    assert_eq!(
        bought(&report),
        [("ABR105".to_owned(), 2), ("CNA4.0x50".to_owned(), 48)]
    );
}

/// Review 2026-10-31 PG-82: the service class and kmod came from the first
/// joined part that had one, so a joist in class 1 on a header in class 3
/// passed a hanger galvanized for classes 1 and 2 only. The worst class of
/// the joined parts decides, and timber on timber takes kmod = sqrt(kmod1
/// kmod2) (EN 1995-1-1 2.3.2.1(2)).
#[test]
fn a_joint_is_rated_in_the_worst_service_class_of_its_parts_with_their_mean_kmod() {
    let wet_header = |source: String| {
        source
            .replace(
                "timber_design({\"C24\": \"C24\"})",
                "timber_design({\"C24\": \"C24\"})\ntimber_design({\"C24 wet\": \"C24\"}, service_class = 3)",
            )
            .replace(
                "(120, 2000, 240), grounded = True",
                "(120, 2000, 240), material = \"C24 wet\", grounded = True",
            )
    };
    let sae = "connector(joist, header, \"SAE380\")";
    let source = hung_source("load_n = 1, basis = \"design\"");
    let (frame, _) = source.split_once("joint(joist").expect("the hanger");
    let check = only_check(&report(&wet_header(format!("{frame}{sae}\n"))));
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [service_class_outside("header", 3, &[1, 2])]);

    let check = only_check(&report(&wet_header(hung_source(
        "load_n = 5000, basis = \"characteristic\"",
    ))));
    let q = check.load_n.as_ref().expect("a load")["imposed"];
    // Medium term: 0.8 in service class 1, 0.65 in 3.
    let expected = 1.5 * q / ((0.8_f64 * 0.65).sqrt() * 5000.0 / 1.3);
    assert!(
        (check.utilization.unwrap() - expected).abs() < 0.001,
        "{check:?}"
    );
}

/// Review 2026-10-31 PG-82: a member's width and height were its two smallest
/// sizes, so a flat joist 100 wide and 60 high passed SAE250 (for joists
/// 50-76 wide and at least 95 high) and a 200 x 160 header was read 200 high.
/// Width is across the span, level; height is plumb.
#[test]
fn a_connector_fits_a_member_by_its_width_and_height_as_it_lies() {
    let flat =
        format!("{FRAME}connector(joist, header, \"SAE250\")\n").replace("60, 200)", "100, 60)");
    let issues = report(&flat).issues;
    assert!(
        issues.iter().any(|issue| issue
            .message
            .contains("SAE250 is rated for joists 50-76 mm wide; joist is 100 mm")),
        "{issues:?}"
    );
    // SAE380 is 160 mm deep around a 60 mm joist; a header 200 wide and only
    // 150 high takes no such hanger.
    let low = format!("{FRAME}connector(joist, header, \"SAE380\")\n")
        .replace("(120, 2000, 240)", "(200, 2000, 150)")
        .replace("at = (120, 500, 40)", "at = (200, 500, 0)");
    let report = report(&low);
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.message.contains("deeper than header (150 mm)")),
        "{:?}",
        report.issues
    );
}

/// The joist of `FRAME` on a hanger at the header and a post at its far end,
/// under a 600 mm deck with 2 kN/m² imposed load, its hanger rated `rating`.
fn hung(rating: &str) -> Report {
    report(&hung_source(rating))
}

fn hung_source(rating: &str) -> String {
    format!(
        "load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"deck\"], source = \"test\")
timber_design({{\"C24\": \"C24\"}})
header = box(\"header\", (120, 2000, 240), grounded = True)
joist = box(\"joist\", (3000, 60, 200), at = (120, 500, 40), material = \"C24\", tags = [\"frame\"])
box(\"post\", (100, 60, 240), at = (3020, 500, -200), material = \"C24\", grounded = True)
box(\"deck\", (3000, 600, 20), at = (120, 230, 240), material = \"OSB\", tags = [\"deck\"])
joint(joist, header, kind = \"hanger\", bearing = True,
      rating = connector_rating({rating}, source = \"ETA-00/0000\"))
"
    )
}

#[test]
fn a_rated_hanger_compares_its_load_with_its_capacity_on_the_rating_basis() {
    let check = |rating: &str| {
        let report = hung(rating);
        let [check] = report.joints.as_slice() else {
            panic!("{:?}", report.joints);
        };
        let imposed = check.load_n.as_ref().expect("a load")["imposed"];
        let reaction = 3600.0 * 1450.0 / 2950.0;
        assert!((imposed - reaction).abs() <= 0.05, "{:?}", check.load_n);
        (check.clone(), reaction)
    };
    // Allowable: the characteristic load against 1000 N.
    let (allowable, q) = check("load_n = 1000, basis = \"allowable\"");
    assert_eq!(
        allowable.utilization,
        Some((q / 1000.0 * 1000.0).round() / 1000.0)
    );
    assert_eq!(allowable.status, "fail");
    // Characteristic: 1.5 Q against kmod (medium term, 0.8) R_k / 1.3.
    let (characteristic, q) = check("load_n = 5000, basis = \"characteristic\"");
    let expected = 1.5 * q / (0.8 * 5000.0 / 1.3);
    assert!(
        (characteristic.utilization.unwrap() - expected).abs() < 0.001,
        "{characteristic:?}"
    );
    assert_eq!(characteristic.status, "pass");
    assert_eq!(
        characteristic.combination.as_deref(),
        Some("1.35 permanent + 1.5 imposed")
    );
    // Design: 1.5 Q against R_d.
    let (design, q) = check("load_n = 2000, basis = \"design\"");
    assert!(
        (design.utilization.unwrap() - 1.5 * q / 2000.0).abs() < 0.001,
        "{design:?}"
    );
    assert_eq!(design.status, "fail");
}

#[test]
fn a_hanger_is_judged_and_printed_before_rounding_at_capacity() {
    use ketchup_program::Statics::{Failed, NotVerified, Verified};
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (force, header, status, shown, verdict, code) in [
        (1000.4, "C24", "fail", "1,0004", Failed, 1),
        (1000.4, "spruce", "fail", "1,0004", Failed, 1),
        (1000.4, "C16", "fail", "1,0004", Failed, 1),
        (1000.04, "C24", "fail", "1,00004", Failed, 1),
        (1000.0, "C24", "pass", "1,000", Verified, 0),
        (999.96, "C24", "pass", "0,99996", Verified, 0),
        (999.6, "C24", "pass", "0,9996", Verified, 0),
        (999.6, "spruce", "not_verified", "0,9996", NotVerified, 3),
        (999.6, "C16", "not_verified", "0,9996", NotVerified, 3),
    ] {
        let source = hung_source("load_n = 1000, basis = \"allowable\", density_kg_m3 = 350")
            .replace("{\"C24\": \"C24\"}", "{\"C24\": \"C24\", \"C16\": \"C16\"}")
            .replace(
                "(120, 2000, 240), grounded = True",
                &format!("(120, 2000, 240), material = \"{header}\", grounded = True"),
            );
        // 1.8 m² of deck; the hanger takes 1450/2950 of the imposed load.
        let pressure = force * 2950.0 / (1800.0 * 1450.0);
        let result = report(&source.replace("kn_m2 = 2.0", &format!("kn_m2 = {pressure}")));
        let check = only_check(&result);
        let reported = (force * 10.0_f64).round() / 10.0;
        assert_eq!(check.load_n.as_ref().unwrap()["imposed"], reported);
        let missing = match header {
            "spruce" => vec![density_unknown("header", 350.0)],
            "C16" => vec![density_below("header", "C16", 310.0, 350.0)],
            _ => vec![],
        };
        assert_eq!(check.missing, missing, "{check:?}");
        assert!(result.ok, "{:?}", result.issues);
        assert!(result.design.members.iter().all(|m| m.status == "pass"));
        let output = serde_json::to_value(&result).unwrap();
        let json = &output["joints"][0];
        assert_eq!(json["load_n"]["imposed"], reported);
        assert_eq!(
            output["loads"]["joints"][&check.joint]["loads_n"],
            json["load_n"]
        );
        assert_eq!(json["status"], status, "{force} N: {json}");
        assert!(
            (json["utilization"].as_f64().unwrap() - force / 1000.0).abs() < 1e-12,
            "{force} N: {json}"
        );
        assert_eq!(json["missing"], serde_json::json!(missing));
        assert_eq!(result.statics(), verdict);
        assert_eq!(result.exit_code(), code);
        for language in [Language::Slovak, Language::Czech] {
            let html = document("joints.star", &result, language);
            let row = html
                .lines()
                .find(|line| line.starts_with("<tr><td>hanger:joist+header</td>"))
                .unwrap();
            let word = match status {
                "fail" => "nevyhovuje",
                "pass" => "vyhovuje",
                _ if language == Language::Slovak => "neoverené",
                _ => "neověřeno",
            };
            assert!(
                row.contains(&format!(">{shown}</td><td class=\"{status}\">{word}</td>")),
                "{language:?}: {row}"
            );
            let overall = word.to_uppercase();
            assert!(html.contains(&format!("<b>{overall}</b> (návratový kód {code})")));
            let warning = html
                .lines()
                .find(|line| line.contains("<td>spoj (hanger)</td>"));
            if status == "pass" {
                assert!(warning.is_none(), "{language:?}: {warning:?}");
                continue;
            }
            let warning = warning.unwrap();
            assert!(
                warning.contains(&format!("class=\"fail\">{word}</td>")),
                "{warning}"
            );
            let mut reasons = Vec::new();
            if status == "fail" {
                let combination = row
                    .split("</td>")
                    .nth(3)
                    .unwrap()
                    .strip_prefix("<td>")
                    .unwrap();
                assert!(!combination.is_empty() && combination != "—", "{row}");
                reasons.push(match language {
                    Language::Slovak => format!("využitie {shown}, kombinácia: {combination}"),
                    Language::Czech => format!("využití {shown}, kombinace: {combination}"),
                });
            }
            match (header, language) {
                ("spruce", Language::Slovak) => reasons.push(
                    "Diel header: charakteristická hustota ρk nie je známa, požadované minimum je 350 kg/m³".to_owned(),
                ),
                ("spruce", Language::Czech) => reasons.push(
                    "Díl header: charakteristická hustota ρk není známa, požadované minimum je 350 kg/m³".to_owned(),
                ),
                ("C16", Language::Slovak) => reasons.push(
                    "Diel header (C16): charakteristická hustota ρk = 310 kg/m³ je nižšia ako požadované minimum 350 kg/m³".to_owned(),
                ),
                ("C16", Language::Czech) => reasons.push(
                    "Díl header (C16): charakteristická hustota ρk = 310 kg/m³ je nižší než požadované minimum 350 kg/m³".to_owned(),
                ),
                _ => {}
            }
            let expected = format!("<td>hanger:joist+header: {}</td>", reasons.join("; "));
            if !warning.contains(&expected) {
                differences.push(format!(
                    "{language:?}: {warning}\n{row}\nexpected {expected}"
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn a_characteristic_rating_on_parts_without_a_strength_class_is_not_verified() {
    let rating = "load_n = 5000, basis = \"characteristic\"";
    let report =
        report(&hung_source(rating).replace("material = \"C24\"", "material = \"spruce\""));
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    assert!(check.load_n.is_some(), "{check:?}");
    assert_eq!(check.utilization, None);
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [NO_SERVICE_CLASS]);
}

/// The balcony beam of `member_loads` (posts centred 50 and 2950 mm, a 1550 mm
/// cantilever, a 1 m deck with g 0.5 and q 2 kN/m²) held down at post a by `joint`.
fn anchored(joint: &str) -> Report {
    anchored_with_live_load(joint, 2.0)
}

fn anchored_with_live_load(joint: &str, q: f64) -> Report {
    report(&format!(
        "load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"finish\", kind = \"permanent\", kn_m2 = 0.5, on = [\"deck\"], source = \"test\")
area_load(\"live\", kind = \"imposed\", kn_m2 = {q}, on = [\"deck\"], source = \"test\")
post = box(\"post a\", (100, 100, 2000), material = \"C24\", grounded = True)
box(\"post b\", (100, 100, 2000), at = (2900, 0, 0), material = \"C24\", grounded = True)
beam = box(\"beam\", (4500, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (4500, 1000, 20), at = (0, -450, 2200), material = \"OSB\", tags = [\"deck\"])
{joint}
"
    ))
}

/// Post a's reaction by hand, per N/mm: 1450 / 2900 of the 3000 mm between
/// the outer bearing edges, less 800 / 2900 of the 1500 mm cantilever.
const INSIDE: f64 = 1500.0;
const CANTILEVER: f64 = -1500.0 * 800.0 / 2900.0;

fn hold_down(rating: &str) -> String {
    format!(
        "joint(beam, post, kind = \"hold-down\", bearing = True, fasteners = [(50, 50, 2100)],
      rating = connector_rating({rating}, source = \"ETA-00/0000\"))"
    )
}

fn only_check(report: &Report) -> ketchup_program::joint_check::JointCheck {
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    check.clone()
}

#[test]
fn overloaded_joint_combinations_are_localized_in_summary_and_table() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    let mut verify = |result: Report, raw: &str, sk: &str, cz: &str| {
        let check = only_check(&result);
        let json = &serde_json::to_value(&result).unwrap()["joints"][0];
        assert_eq!(json["status"], "fail", "{check:?}");
        assert_eq!(json["combination"], raw);
        let prefix = format!("<tr><td>{}</td>", check.joint);
        for (lang, label, expected) in [
            (Language::Slovak, "kombinácia", sk),
            (Language::Czech, "kombinace", cz),
        ] {
            let html = document("joints.star", &result, lang);
            let (summary, joints) = html.split_once("<h2>Spoje</h2>").unwrap();
            let warning = summary.lines().find(|s| s.contains("<td>spoj (")).unwrap();
            let row = joints.lines().find(|s| s.starts_with(&prefix)).unwrap();
            if !warning.ends_with(&format!(", {label}: {expected}</td></tr>")) {
                differences.push(format!("{lang:?}: {warning}"));
            }
            if !row.contains(&format!("<td>{expected}</td><td class=\"n\">")) {
                differences.push(format!("{lang:?}: {row}"));
            }
        }
    };
    verify(
        hung("load_n = 1000, basis = \"allowable\""),
        "characteristic sum",
        "charakteristický súčet zaťažení",
        "charakteristický součet zatížení",
    );
    verify(
        anchored(&hold_down(
            "load_n = 5000, basis = \"allowable\", tension_n = 250",
        )),
        "pull, characteristic: permanent + variable where it lifts",
        "charakteristický ťah: celé stále zaťaženie + premenné zaťaženie len tam, kde spôsobuje nadvihnutie",
        "charakteristický tah: celé stálé zatížení + proměnné zatížení jen tam, kde způsobuje nadzvednutí",
    );
    verify(
        anchored(&hold_down(
            "load_n = 5000, basis = \"design\", tension_n = 700",
        )),
        "pull, EQU: 0.9 permanent holding, 1.1 permanent and 1.5 variable lifting",
        "ťah EQU: 0,9 · stabilizujúce stále zaťaženie, 1,1 · nadvihujúce stále zaťaženie a 1,5 · nadvihujúce premenné zaťaženie",
        "tah EQU: 0,9 · stabilizující stálé zatížení, 1,1 · nadzvedávající stálé zatížení a 1,5 · nadzvedávající proměnné zatížení",
    );
    verify(
        hung("load_n = 2000, basis = \"design\""),
        "1.35 permanent + 1.5 imposed",
        "1,35 · stále (G) + 1,5 · úžitkové, kat. A",
        "1,35 · stálé (G) + 1,5 · užitné, kat. A",
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn missing_area_loads_are_named_on_the_joist_and_hanger_but_zero_is_known() {
    use ketchup_program::calculation::{Language, document};

    let frame = hung_source("load_n = 5000, basis = \"design\"");
    let loads = [
        (
            "permanent",
            "podlaha (A) <A&B>",
            "stáleho zaťaženia",
            "stálého zatížení",
        ),
        (
            "imposed",
            "prevádzka & B",
            "úžitkového zaťaženia",
            "užitného zatížení",
        ),
        (
            "roof",
            "údržba",
            "zaťaženia strechy pri údržbe",
            "zatížení střechy při údržbě",
        ),
        (
            "snow",
            "strecha <A&B>",
            "zaťaženia snehom",
            "zatížení sněhem",
        ),
    ];
    let mut differences = Vec::new();
    for case in loads.chunks(1).chain([&loads[..2]]) {
        let build = |zero: bool| {
            let mut source = frame.clone();
            for (kind, name, ..) in case {
                let value = match (zero, *kind) {
                    (true, _) => "kn_m2 = 0.0, ",
                    (false, "snow") => "kn_m2 = snow_load(0, 40), ",
                    _ => "",
                };
                source.push_str(&format!(
                    "area_load(\"{name}\", kind = \"{kind}\", {value}on = [\"deck\"], source = \"test\")\n"
                ));
            }
            report(&source)
        };
        let missing = build(false);
        let zero = build(true);
        let reasons: Vec<_> = case
            .iter()
            .map(|(kind, name, ..)| format!("{name} ({kind}) has no value"))
            .collect();
        let joint_reasons: Vec<_> = reasons
            .iter()
            .map(|r| format!("the load is incomplete: {r}"))
            .collect();
        let json = serde_json::to_value(&missing).unwrap();
        let beam = &json["design"]["members"][0];
        assert_eq!(beam["part"], "joist");
        assert_eq!(beam["status"], "not_verified");
        assert_eq!(beam["missing"], serde_json::json!(reasons));
        let joint = &json["joints"][0];
        assert_eq!(joint["status"], "not_verified");
        assert_eq!(joint["missing"], serde_json::json!(joint_reasons));
        assert_eq!(missing.statics(), ketchup_program::Statics::NotVerified);
        assert_eq!(zero.statics(), ketchup_program::Statics::Verified);
        assert_eq!(zero.design.members[0].status, "pass");
        assert_eq!(zero.joints[0].status, "pass");
        for (lang, member) in [(Language::Slovak, "prvok"), (Language::Czech, "prvek")] {
            let expected: Vec<_> = case
                .iter()
                .map(|(_, name, sk, cz)| {
                    let name = name
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    match lang {
                        Language::Slovak => format!("Zaťaženie „{name}“: chýba hodnota {sk}"),
                        Language::Czech => format!("Zatížení „{name}“: chybí hodnota {cz}"),
                    }
                })
                .collect();
            let html = document("joints.star", &missing, lang);
            let detail = html
                .split_once(". joist (")
                .unwrap()
                .1
                .split_once("</section>")
                .unwrap()
                .0;
            let row = format!("<td>{member}</td><td>joist</td>");
            let summary = expected.join("; ");
            for prefix in ["<td>hanger:joist+header: ".to_owned(), format!("{row}<td>")] {
                let line = html.lines().find(|line| line.contains(&prefix)).unwrap();
                if !line.ends_with(&format!("{prefix}{summary}</td></tr>")) {
                    differences.push(format!("{lang:?}: {line}"));
                }
            }
            if !expected
                .iter()
                .all(|message| detail.matches(&format!("<li>{message}</li>")).count() == 1)
            {
                let items: Vec<_> = detail
                    .lines()
                    .filter(|line| line.contains("<li>"))
                    .collect();
                differences.push(format!("{lang:?} joist: {items:?}"));
            }
            if html.contains("the load is incomplete:") || html.contains("has no value") {
                differences.push(format!("{lang:?}: English load reason in {reasons:?}"));
            }
            let control = document("joints.star", &zero, lang);
            assert!(!control.contains("<td>spoj (") && !control.contains(&row));
            assert!(
                !control.contains("has no value") && expected.iter().all(|s| !control.contains(s))
            );
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn deck_self_weight_by_volume_or_area_reaches_both_supports_and_the_hanger() {
    let frame = hung_source("load_n = 5000, basis = \"design\"") + "weight_scope([\"deck\"])\n";
    // Deck centroid at 1500 mm, hanger at 0 and post centre at 2950 mm.
    let share = (2950.0 - 1500.0) / 2950.0;
    let weight = 21.6 * 9.81;
    let live = 3600.0;
    let check = |input: &str| {
        let result = report(&format!(
            "{frame}material_weight(\"OSB\", {input}, source = \"test\")\n"
        ));
        let joint = only_check(&result);
        assert_eq!(joint.status, "pass", "{joint:?}");
        let joist = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "joist")
            .unwrap();
        let [a, b] = joist.reactions.as_slice() else {
            panic!("{:?}", joist.reactions);
        };
        let (hanger, post) = if a.part == "header" { (a, b) } else { (b, a) };
        assert_eq!(hanger.joint.as_deref(), Some(joint.joint.as_str()));
        assert_eq!(post.part, "post");
        assert_eq!(result.loads.joints[&joint.joint].loads_n, hanger.loads_n);
        // Compare the rounded joint report to the serialized reaction, not the raw force.
        assert_eq!(
            serde_json::to_value(&joint.load_n).unwrap(),
            serde_json::to_value(hanger).unwrap()["loads_n"]
        );
        for (kind, total) in [("permanent", weight), ("imposed", live)] {
            let h = hanger.loads_n[kind];
            let p = post.loads_n[kind];
            assert!((h + p - total).abs() < 1e-9, "{input} {kind}: {h} + {p}");
            assert!((h - share * total).abs() < 1e-9, "{input} {kind}: {h}");
            assert!(
                (p - (1.0 - share) * total).abs() < 1e-9,
                "{input} {kind}: {p}"
            );
        }
        let u = joint.utilization.unwrap();
        let expected = share * (1.35 * weight + 1.5 * live) / 5000.0;
        assert!((u - expected).abs() <= 0.0005, "{input}: {u}");
        (serde_json::to_value(hanger).unwrap(), u)
    };
    assert_eq!(check("kg_m3 = 600"), check("kg_m2 = 12"));
}

#[test]
fn a_design_hanger_combines_unrounded_deck_reactions() {
    use ketchup_program::calculation::{Language, document};

    let source = hung_source("load_n = 2794.88, basis = \"design\"")
        + "weight_scope([\"deck\"])\nmaterial_weight(\"OSB\", kg_m3 = 600, source = \"test\")\n";
    let result = report(&source);
    let joint = only_check(&result);
    let demand = (1.35 * 21.6 * 9.81 + 1.5 * 3600.0) * 1450.0 / 2950.0;
    let output = serde_json::to_value(&result).unwrap();
    let json = &output["joints"][0];
    let loads = &output["loads"]["joints"][&joint.joint]["loads_n"];
    assert_eq!(loads, &json["load_n"]);
    assert_eq!(loads["permanent"], 104.2);
    assert_eq!(loads["imposed"], 1769.5);
    // Combining the displayed reactions would give 2794.92 N, above capacity.
    assert_eq!(
        json["status"],
        "pass",
        "{json}, code {}",
        result.exit_code()
    );
    assert!((json["utilization"].as_f64().unwrap() - demand / 2794.88).abs() < 1e-12);
    assert_eq!(result.statics(), ketchup_program::Statics::Verified);
    assert_eq!(result.exit_code(), 0);
    for language in [Language::Slovak, Language::Czech] {
        let html = document("joints.star", &result, language);
        let row = html
            .lines()
            .find(|line| line.starts_with("<tr><td>hanger:joist+header</td>"))
            .unwrap();
        assert!(
            row.contains("<td class=\"n\">0,999987</td><td class=\"pass\">vyhovuje</td>"),
            "{row}"
        );
        assert!(!html.contains("<td>spoj (hanger)</td>"));
        assert!(html.contains("<b>VYHOVUJE</b> (návratový kód 0)"));
    }
}

#[test]
fn missing_self_weight_is_named_on_the_joist_and_hanger() {
    use ketchup_program::calculation::{Language, document};

    let frame = hung_source("load_n = 5000, basis = \"design\"") + "weight_scope([\"deck\"])\n";
    let mut differences = Vec::new();
    for (material, shown) in [
        ("OSB", "OSB"),
        ("OSB \"3\" <A&B>", "OSB &quot;3&quot; &lt;A&amp;B&gt;"),
    ] {
        let source = frame.replace("\"OSB\"", &format!("{material:?}"));
        let missing = report(&source);
        let known = report(&format!(
            "{source}material_weight({material:?}, kg_m3 = 600, source = \"test\")\n"
        ));
        let reason = format!("the weight of material {material:?} is not known");
        let json = serde_json::to_value(&missing).unwrap();
        let beam = &json["design"]["members"][0];
        let joint = &json["joints"][0];
        assert_eq!(beam["part"], "joist");
        assert_eq!(beam["status"], "not_verified");
        assert_eq!(beam["missing"], serde_json::json!([reason]));
        assert_eq!(joint["status"], "not_verified");
        assert_eq!(
            joint["missing"],
            serde_json::json!([format!("the load is incomplete: {reason}")])
        );
        assert_eq!(missing.statics(), ketchup_program::Statics::NotVerified);
        let control = serde_json::to_value(&known).unwrap();
        assert_eq!(control["design"]["members"][0]["status"], "pass");
        assert_eq!(control["joints"][0]["status"], "pass");
        assert_eq!(known.statics(), ketchup_program::Statics::Verified);
        assert!(known.joints[0].load_n.as_ref().unwrap()["permanent"] > 0.0);
        for (lang, member, status, message) in [
            (
                Language::Slovak,
                "prvok",
                "neoverené",
                format!("Vlastná tiaž: hmotnosť materiálu „{shown}“ nie je známa"),
            ),
            (
                Language::Czech,
                "prvek",
                "neověřeno",
                format!("Vlastní tíha: hmotnost materiálu „{shown}“ není známa"),
            ),
        ] {
            let html = document("joints.star", &missing, lang);
            let row = format!("<td>{member}</td><td>joist</td>");
            for (key, prefix) in [
                (row.as_str(), ""),
                ("<td>spoj (hanger)</td>", "hanger:joist+header: "),
            ] {
                let line = html.lines().find(|line| line.contains(key)).unwrap();
                assert!(line.contains(&format!(">{status}</td>")), "{line}");
                if !line.ends_with(&format!("<td>{prefix}{message}</td></tr>")) {
                    differences.push(format!("{lang:?}: {line}"));
                }
            }
            let detail = html
                .split_once(". joist (")
                .unwrap()
                .1
                .split_once("</section>")
                .unwrap()
                .0;
            assert!(detail.contains(&format!("<span class=\"not_verified\">{status}</span>")));
            if !detail.contains(&format!("<li>{message}</li>"))
                || detail.contains("the weight of material")
            {
                differences.push(format!(
                    "{lang:?} joist: {:?}",
                    detail.lines().find(|s| s.contains("<li>"))
                ));
            }
            let valid = document("joints.star", &known, lang);
            assert!(!valid.contains(&row) && !valid.contains("<td>spoj ("));
            assert!(!valid.contains(&message) && !valid.contains("the weight of material"));
            assert!(valid.contains("<span class=\"pass\">vyhovuje</span>"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn unverified_joint_reasons_are_localized_in_the_summary() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    let mut verify = |result: Report, missing: Vec<String>, sk: &str, cz: &str| {
        let check = only_check(&result);
        let json = &serde_json::to_value(&result).unwrap()["joints"][0];
        assert_eq!(json["status"], "not_verified", "{check:?}");
        assert_eq!(json["missing"], serde_json::json!(missing));
        for (lang, status, expected) in [
            (Language::Slovak, "neoverené", sk),
            (Language::Czech, "neověřeno", cz),
        ] {
            let html = document("joints.star", &result, lang);
            let warning = html
                .lines()
                .find(|line| line.contains("<td>spoj ("))
                .unwrap();
            let name = check.joint.replace("<A&B>", "&lt;A&amp;B&gt;");
            if !warning.contains(&format!(">{status}</td>"))
                || !warning.ends_with(&format!("<td>{name}: {expected}</td></tr>"))
                || warning.contains("<A&B>")
            {
                differences.push(format!("{lang:?}: {warning}"));
            }
        }
    };
    verify(
        report(&format!(
            "{FRAME}joint(joist, header, kind = \"hanger\", bearing = True)\n"
        )),
        vec![NO_RATING.into(), NO_LOAD.into()],
        "Chýba zverejnená únosnosť spoja s uvedením zdroja; Zaťaženie spoja nebolo vypočítané",
        "Chybí zveřejněná únosnost spoje s uvedením zdroje; Zatížení spoje nebylo vypočteno",
    );
    verify(
        report(
            &hung_source("load_n = 5000, basis = \"characteristic\"")
                .replace("material = \"C24\"", "material = \"spruce\""),
        ),
        vec![NO_SERVICE_CLASS.into()],
        "Žiadny zo spájaných dielov nemá pevnostnú triedu dreva, preto nemožno určiť k_mod",
        "Žádný ze spojovaných dílů nemá pevnostní třídu dřeva, proto nelze určit k_mod",
    );
    for (classes, allowed) in [(vec![1], "1"), (vec![1, 2], "1 a 2")] {
        let source = hung_source(&format!(
            "load_n = 5000, basis = \"design\", service_classes = {classes:?}"
        ))
        .replace(
            "{\"C24\": \"C24\"}",
            "{\"C24\": \"C24\"}, service_class = 3",
        )
        .replace("\"joist\"", "\"joist <A&B>\"");
        verify(
            report(&source),
            vec![service_class_outside("joist <A&B>", 3, &classes)],
            &format!(
                "Diel joist &lt;A&amp;B&gt;: trieda použitia 3 je mimo rozsahu platnosti únosnosti (povolené: {allowed})"
            ),
            &format!(
                "Díl joist &lt;A&amp;B&gt;: třída použití 3 je mimo rozsah platnosti únosnosti (povoleno: {allowed})"
            ),
        );
    }
    verify(
        anchored(&hold_down("load_n = 5000, basis = \"design\"")),
        vec![NO_TENSION_RATING.into()],
        "Chýba ťahová únosnosť spoja (tension_n), únosnosť smerom nadol pre ťah neplatí",
        "Chybí tahová únosnost spoje (tension_n), únosnost směrem dolů pro tah neplatí",
    );
    let screw = anchored(
        "joint(beam, post, kind = \"screw\", fastener = \"screw 8 x 200\", fasteners = [(50, 50, 2100)])",
    );
    let force = screw.joints[0].tension.as_ref().unwrap().design_n;
    assert!((force - 794.0).abs() < 0.1);
    let shown = force.to_string().replace('.', ",");
    verify(
        screw,
        vec![not_bearing(force)],
        &format!(
            "Spoj bráni nadvihnutiu prvku pri ťahovej sile {shown} N (EQU), chýba ťahová únosnosť spoja (tension_n)"
        ),
        &format!(
            "Spoj brání nadzvednutí prvku při tahové síle {shown} N (EQU), chybí tahová únosnost spoje (tension_n)"
        ),
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

fn overhang_on_touching_posts(
    posts: &[(&str, u32)],
    ties: &[(&str, f64)],
    capacity: u32,
) -> Report {
    let mut source = String::from(
        r#"load_path(only = ["frame"], carriers = ["pad"])
timber_design({"C24": "C24"})
area_load("strip", kind = "permanent", kn_m2 = 600, on = ["pad"], source = "test")
"#,
    );
    let mut start = 0;
    for (name, width) in posts {
        source.push_str(&format!(
            "{name} = box(\"{name}\", ({width}, 100, 2000), at = ({start}, 0, 0), material = \"C24\", grounded = True)\n"
        ));
        start += width;
    }
    source.push_str(
        r#"
box("pivot", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
beam = box("beam", (4500, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = (4390, 0, 2200), material = "OSB", tags = ["pad"])
"#,
    );
    for (post, x) in ties {
        source.push_str(&format!(
            r#"joint(beam, {post}, kind = "hold-down", bearing = True, fasteners = [({x}, 50, 2100)],
      rating = connector_rating(load_n = 5000, tension_n = {capacity}, basis = "design", source = "test"))
"#
        ));
    }
    report(&source)
}

#[test]
fn only_the_anchored_post_of_a_touching_pair_can_take_uplift() {
    let mut differences = Vec::new();
    for (post, x) in [("left", 25.0), ("right", 75.0)] {
        let result = overhang_on_touching_posts(&[("left", 50), ("right", 50)], &[(post, x)], 500);
        let beam = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(beam.loads_n["permanent"], 1200.0);
        assert_eq!(beam.reactions.len(), 3);
        let at = |pos| beam.reactions.iter().find(|r| r.at_mm == pos).unwrap();
        let anchor = at(x);
        let free = at(100.0 - x);
        assert_eq!(anchor.part, post);
        let check = only_check(&result);
        let tension = result.loads.joints[&check.joint].tension.as_ref().unwrap();
        let a = anchor.loads_n["permanent"];
        let b = at(2950.0).loads_n["permanent"];
        // Take moments about the pivot, not the centre of the paired posts.
        let moment = 1200.0 * (4400.0 - 2950.0);
        let pull = moment / (2950.0 - x);
        let json = serde_json::to_value(&result).unwrap();
        let joint = &json["joints"][0];
        assert_eq!(anchor.joint.as_ref(), Some(&check.joint));
        assert!(free.joint.is_none());
        if !free.lifted_off
            || !free.loads_n.is_empty()
            || anchor.lifted_off
            || (a + b - 1200.0).abs() > 1e-9
            || (a * (x - 2950.0) - moment).abs() > 1e-6
            || (tension.characteristic_n - pull).abs() > 1e-9
            || (tension.design_n - 1.1 * pull).abs() > 1e-9
            || joint["status"] != "fail"
            || (joint["utilization"].as_f64().unwrap() - 1.1 * pull / 500.0).abs() > 0.0005
            || (joint["tension"]["design_n"].as_f64().unwrap() - 1.1 * pull).abs() > 0.05
            || result.statics() != ketchup_program::Statics::Failed
        {
            differences.push(format!(
                "x={x}: anchor={a}, free={:?}, lifted={}, pivot={b}, tension={tension:?}, {}",
                free.loads_n, free.lifted_off, check.status
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn both_anchors_of_a_touching_pair_share_uplift_by_their_arms() {
    let mut differences = Vec::new();
    for (width, x, y, pulls) in [
        (40, 20.0, 70.0, [240.0, 360.0]),
        (60, 30.0, 80.0, [360.0, 240.0]),
    ] {
        let ties = [("left", x), ("right", y)];
        let result =
            overhang_on_touching_posts(&[("left", width), ("right", 100 - width)], &ties, 350);
        let beam = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let at = |pos| beam.reactions.iter().find(|r| r.at_mm == pos).unwrap();
        assert_eq!(beam.loads_n["permanent"], 1200.0);
        assert_eq!(at(2950.0).loads_n["permanent"], 1800.0);
        let json = serde_json::to_value(&result).unwrap();
        let joints = json["joints"].as_array().unwrap();
        assert_eq!(joints.len(), 2);
        // The point model fixes the pair's resultant at 50 mm, not the stiffness of either tie.
        let mut moment = 0.0;
        for ((post, pos), pull) in ties.into_iter().zip(pulls) {
            let reaction = at(pos);
            assert_eq!(reaction.part, post);
            assert!((reaction.loads_n["permanent"] + pull).abs() < 1e-9);
            let name = reaction.joint.as_ref().unwrap();
            let joint = joints.iter().find(|j| j["joint"] == name.as_str()).unwrap();
            let tension = result.loads.joints[name].tension.as_ref().unwrap();
            moment += tension.characteristic_n * (2950.0 - pos);
            let design = 1.1 * pull;
            let status = if design > 350.0 { "fail" } else { "pass" };
            assert_eq!(json["loads"]["joints"][name]["tension"], joint["tension"]);
            if (tension.characteristic_n - pull).abs() > 1e-9
                || (tension.design_n - design).abs() > 1e-9
                || joint["tension"]["characteristic_n"] != pull
                || joint["tension"]["design_n"] != design.round()
                || (joint["utilization"].as_f64().unwrap() - design / 350.0).abs() > 0.0005
                || joint["status"] != status
            {
                differences.push(format!(
                    "left={width} x={pos} reaction=-{pull}, {} {} u={}",
                    joint["tension"], joint["status"], joint["utilization"]
                ));
            }
        }
        if (moment - 1200.0 * (4400.0 - 2950.0)).abs() > 1e-6
            || result.statics() != ketchup_program::Statics::Failed
            || result.exit_code() != 1
        {
            differences.push(format!(
                "left={width}: M={moment}, {:?} code {}",
                result.statics(),
                result.exit_code()
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

fn transverse_anchor_pair(front: i32, back: i32, capacity: u32) -> Report {
    report(&transverse_pair_source(front, back, 4390, 5000, capacity))
}

fn transverse_pair_source(front: i32, back: i32, pad_x: i32, load_n: u32, capacity: u32) -> String {
    let (a, b) = (front - 30, back - 40);
    format!(
        r#"load_path(only = ["frame"], carriers = ["pad"])
timber_design({{"C24": "C24"}})
area_load("strip", kind = "permanent", kn_m2 = 600, on = ["pad"], source = "test")
front = box("front", (60, 50, 2000), at = ({a}, 0, 0), material = "C24", grounded = True)
back = box("back", (80, 50, 2000), at = ({b}, 50, 0), material = "C24", grounded = True)
pivot = box("pivot", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
beam = box("beam", (4500, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = ({pad_x}, 0, 2200), material = "OSB", tags = ["pad"])
rating = connector_rating(load_n = {load_n}, tension_n = {capacity}, basis = "design", source = "test")
joint(beam, front, kind = "hold-down", bearing = True, fasteners = [({front}, 25, 2100)], rating = rating)
joint(beam, back, kind = "hold-down", bearing = True, fasteners = [({back}, 75, 2100)], rating = rating)
"#
    )
}

#[test]
fn anchors_at_the_same_station_share_uplift_only_as_an_estimate() {
    use ketchup_program::Statics::{Failed, NotVerified};
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (capacity, status, verdict, code) in [
        (350, "not_verified", NotVerified, 3),
        (300, "fail", Failed, 1),
    ] {
        let result = transverse_anchor_pair(50, 50, capacity);
        let beam = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let json = serde_json::to_value(&result).unwrap();
        let joints = json["joints"].as_array().unwrap();
        assert_eq!(joints.len(), 2);
        let reason = "anchor pulls estimated; anchor stiffness not verified";
        let (mut sum, mut design, mut moment, mut equ_moment) = (0.0, 0.0, 0.0, 0.0);
        for post in ["front", "back"] {
            let r = beam.reactions.iter().find(|r| r.part == post).unwrap();
            assert_eq!(r.at_mm, 50.0);
            let name = r.joint.as_ref().unwrap();
            let joint = joints.iter().find(|j| j["joint"] == name.as_str()).unwrap();
            let load = &json["loads"]["joints"][name];
            let t = result.loads.joints[name].tension.as_ref().unwrap();
            assert!((r.loads_n["permanent"] + t.characteristic_n).abs() < 1e-9);
            sum += t.characteristic_n;
            design += t.design_n;
            moment += t.characteristic_n * (2950.0 - r.at_mm);
            equ_moment += t.design_n * (2950.0 - r.at_mm);
            assert_eq!(load["tension"], joint["tension"]);
            assert_eq!(joint["tension"]["characteristic_n"], 300.0);
            assert_eq!(joint["tension"]["design_n"], 330.0);
            if joint["status"] != status
                || !joint["missing"].to_string().contains(reason)
                || !load["missing"].to_string().contains(reason)
            {
                differences.push(format!("{capacity} N {post}: {joint}"));
            }
        }
        assert!((sum - 600.0).abs() < 1e-9 && (design - 660.0).abs() < 1e-9);
        assert!((moment - 1_740_000.0).abs() < 1e-6 && (equ_moment - 1_914_000.0).abs() < 1e-6);
        for (lang, warning) in [
            (Language::Slovak, "je odhad. Tuhosť kotiev nie je overená"),
            (Language::Czech, "je odhad. Tuhost kotev není ověřena"),
        ] {
            let html = document("joints.star", &result, lang);
            if !html.contains(warning) || html.contains("anchor pulls estimated") {
                differences.push(format!("{capacity} N: expected {warning}"));
            }
        }
        if result.statics() != verdict || result.exit_code() != code {
            differences.push(format!(
                "{capacity} N: {:?} code {}",
                result.statics(),
                result.exit_code()
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn overlapping_anchors_with_distinct_arms_do_not_verify_torsion() {
    use ketchup_program::Statics::{Failed, NotVerified};
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (front, back) in [(30, 60), (70, 40)] {
        for (capacity, verdict, code) in [(500, NotVerified, 3), (350, Failed, 1)] {
            let result = transverse_anchor_pair(front, back, capacity);
            let beam = result
                .loads
                .members
                .iter()
                .find(|m| m.part == "beam")
                .unwrap();
            let json = serde_json::to_value(&result).unwrap();
            let joints = json["joints"].as_array().unwrap();
            assert_eq!(joints.len(), 2);
            let reason = "estimated 1D reactions, 3D load distribution and torsion not verified";
            let (mut sum, mut design, mut moment, mut transverse) = (0.0, 0.0, 0.0, 0.0);
            for (post, x, y, pull, equ) in [
                ("front", front, 25.0, 200.0, 220.0),
                ("back", back, 75.0, 400.0, 440.0),
            ] {
                let r = beam.reactions.iter().find(|r| r.part == post).unwrap();
                assert_eq!(r.at_mm, f64::from(x));
                assert!((r.loads_n["permanent"] + pull).abs() < 1e-9);
                let name = r.joint.as_ref().unwrap();
                let joint = joints.iter().find(|j| j["joint"] == name.as_str()).unwrap();
                let load = &json["loads"]["joints"][name];
                let t = result.loads.joints[name].tension.as_ref().unwrap();
                assert_eq!(load["tension"], joint["tension"]);
                assert_eq!(joint["tension"]["characteristic_n"], pull);
                assert_eq!(joint["tension"]["design_n"], equ);
                sum += t.characteristic_n;
                design += t.design_n;
                moment += t.design_n * (2950.0 - r.at_mm);
                transverse += t.design_n * (y - 50.0);
                let status = if equ > f64::from(capacity) {
                    "fail"
                } else {
                    "not_verified"
                };
                if joint["status"] != status
                    || !joint["missing"].to_string().contains(reason)
                    || !load["missing"].to_string().contains(reason)
                {
                    differences.push(format!(
                        "x={x} {capacity} N {post}: {} {} {}",
                        joint["tension"], joint["status"], joint["missing"]
                    ));
                }
            }
            assert!((sum - 600.0).abs() < 1e-9 && (design - 660.0).abs() < 1e-9);
            assert!((moment - 1_914_000.0).abs() < 1e-6);
            // Moment of the pulls alone, not a 3D equilibrium check of the beam.
            assert!((transverse.abs() - 5500.0).abs() < 1e-6);
            for (lang, warning) in [
                (
                    Language::Slovak,
                    "odhadom z 1D modelu. Priestorové rozdelenie síl ani krútenie nie sú overené",
                ),
                (
                    Language::Czech,
                    "odhadem z 1D modelu. Prostorové rozdělení sil ani kroucení nejsou ověřeny",
                ),
            ] {
                let html = document("joints.star", &result, lang);
                if !html.contains(warning) || html.contains(reason) {
                    differences.push(format!("{front}/{back} {capacity} N: expected {warning}"));
                }
            }
            if result.statics() != verdict || result.exit_code() != code {
                differences.push(format!(
                    "{front}/{back} {capacity} N: {:?} code {}",
                    result.statics(),
                    result.exit_code()
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn overlapping_bearing_joints_inherit_only_their_own_reaction_estimate() {
    use ketchup_program::Statics::{Failed, NotVerified};
    use ketchup_program::calculation::{Language, document};

    let reason = "estimated 1D reactions, 3D load distribution and torsion not verified";
    let mut differences = Vec::new();
    for (front, back) in [(30, 60), (70, 40)] {
        for (capacity, back_status, verdict) in
            [(1000, "not_verified", NotVerified), (350, "fail", Failed)]
        {
            let mut source = transverse_pair_source(front, back, 1490, capacity, 500);
            source.push_str(r#"joint(beam, pivot, kind = "hanger", bearing = True, fasteners = [(2950, 50, 2100)],
      rating = connector_rating(load_n = 5000, basis = "design", source = "test"))
"#);
            let result = report(&source);
            let beam = result
                .loads
                .members
                .iter()
                .find(|m| m.part == "beam")
                .unwrap();
            assert_eq!(beam.loads_n["permanent"], 1200.0);
            assert!(beam.missing.iter().any(|s| s.contains(reason)));
            let json = serde_json::to_value(&result).unwrap();
            let joints = json["joints"].as_array().unwrap();
            assert_eq!(joints.len(), 3);
            let (mut sum, mut moment) = (0.0, 0.0);
            for (post, force, status) in [
                ("front", 200.0, "not_verified"),
                ("back", 400.0, back_status),
                ("pivot", 600.0, "pass"),
            ] {
                let r = beam.reactions.iter().find(|r| r.part == post).unwrap();
                let name = r.joint.as_ref().unwrap();
                let joint = joints.iter().find(|j| j["joint"] == name.as_str()).unwrap();
                let load = &json["loads"]["joints"][name];
                assert!((r.loads_n["permanent"] - force).abs() < 1e-9);
                sum += r.loads_n["permanent"];
                moment += r.loads_n["permanent"] * r.at_mm;
                assert_eq!(load["loads_n"]["permanent"], force);
                assert_eq!(joint["load_n"]["permanent"], force);
                assert!(load["tension"].is_null() && joint["tension"].is_null());
                let missing_ok = [&load["missing"], &joint["missing"]].iter().all(|m| {
                    let reasons = m.as_array().unwrap();
                    if post == "pivot" {
                        reasons.is_empty()
                    } else {
                        reasons.len() == 1 && reasons[0].as_str().unwrap().contains(reason)
                    }
                });
                if joint["status"] != status || !missing_ok {
                    differences.push(format!(
                        "{front}/{back} {capacity} N {post}: {force} N {} load={} joint={}",
                        joint["status"], load["missing"], joint["missing"]
                    ));
                }
            }
            assert!((sum - 1200.0).abs() < 1e-9 && (moment - 1_800_000.0).abs() < 1e-6);
            assert_eq!(result.statics(), verdict);
            for (lang, warning) in [
                (
                    Language::Slovak,
                    "Priestorové rozdelenie síl ani krútenie nie sú overené",
                ),
                (
                    Language::Czech,
                    "Prostorové rozdělení sil ani kroucení nejsou ověřeny",
                ),
            ] {
                let html = document("joints.star", &result, lang);
                assert!(!html.contains(reason));
                for joint in &result.joints {
                    let prefix = format!("<td>{}: ", joint.joint);
                    let row = html.lines().find(|s| s.contains(&prefix));
                    if row.is_some_and(|s| s.contains(warning)) != (joint.kind == "hold-down") {
                        differences.push(format!("{lang:?} {}: {row:?}", joint.joint));
                    }
                }
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn three_free_posts_preserve_the_missing_equ_moment_at_release() {
    let mut differences = Vec::new();
    for (left, right, positions, expected) in [
        (20, 50, [10.0, 35.0, 75.0], [132.0, 198.0, 330.0]),
        (50, 20, [25.0, 65.0, 90.0], [330.0, 198.0, 132.0]),
    ] {
        let posts = [("left", left), ("middle", 30), ("right", right)];
        let result = overhang_on_touching_posts(&posts, &[], 0);
        assert!(result.joints.is_empty() && result.loads.joints.is_empty());
        let json = serde_json::to_value(&result).unwrap();
        let beam = json["loads"]["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["part"] == "beam")
            .unwrap();
        let reactions = beam["reactions"].as_array().unwrap();
        assert_eq!(reactions.len(), 4);
        let at = |name: &str| reactions.iter().find(|r| r["part"] == name).unwrap();
        assert_eq!(at("pivot")["at_mm"], 2950.0);
        assert_eq!(at("pivot")["loads_n"]["permanent"], 1200.0);
        assert!(at("pivot")["equ_uplift_n"].is_null());
        // Missing restraint before release, not a force carried by the free posts.
        let mut missing = [0.0; 3];
        let mut moment = 0.0;
        for (i, (name, _)) in posts.iter().enumerate() {
            let r = at(name);
            let x = r["at_mm"].as_f64().unwrap();
            assert_eq!(x, positions[i]);
            assert_eq!(r["lifted_off"], true);
            assert!(r["loads_n"].as_object().unwrap().is_empty());
            missing[i] = r["equ_uplift_n"].as_f64().unwrap();
            moment += missing[i] * (2950.0 - x);
        }
        let sum = missing.iter().sum::<f64>();
        let reason = beam["missing"].to_string();
        if missing
            .iter()
            .zip(expected)
            .any(|(f, e)| (f - e).abs() > 1e-9)
            || (sum - 660.0).abs() > 1e-9
            || (moment - 1.1 * 1200.0 * (4400.0 - 2950.0)).abs() > 1e-6
            || !reason.contains("tips over its last support")
            || result.statics() != ketchup_program::Statics::NotVerified
            || result.exit_code() != 3
        {
            differences.push(format!(
                "left={left}: EQU={missing:?}, sum={sum}, M={moment}, {reason}, {:?} code {}",
                result.statics(),
                result.exit_code()
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn three_touching_anchors_share_uplift_by_modelled_width() {
    let mut differences = Vec::new();
    for (left, right, positions, pulls) in [
        (20, 50, [10.0, 35.0, 75.0], [120.0, 180.0, 300.0]),
        (50, 20, [25.0, 65.0, 90.0], [300.0, 180.0, 120.0]),
    ] {
        let posts = [("left", left), ("middle", 30), ("right", right)];
        let ties = [
            ("left", positions[0]),
            ("middle", positions[1]),
            ("right", positions[2]),
        ];
        let result = overhang_on_touching_posts(&posts, &ties, 280);
        let beam = result
            .loads
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let at = |pos| beam.reactions.iter().find(|r| r.at_mm == pos).unwrap();
        assert_eq!(beam.loads_n["permanent"], 1200.0);
        assert_eq!(at(2950.0).loads_n["permanent"], 1800.0);
        let json = serde_json::to_value(&result).unwrap();
        let joints = json["joints"].as_array().unwrap();
        assert_eq!(joints.len(), 3);
        let (mut sum, mut design_sum, mut moment) = (0.0, 0.0, 0.0);
        for ((post, pos), pull) in ties.into_iter().zip(pulls) {
            let reaction = at(pos);
            assert_eq!(reaction.part, post);
            let name = reaction.joint.as_ref().unwrap();
            let joint = joints.iter().find(|j| j["joint"] == name.as_str()).unwrap();
            let t = result.loads.joints[name].tension.as_ref().unwrap();
            sum += t.characteristic_n;
            design_sum += t.design_n;
            moment += t.characteristic_n * (2950.0 - pos);
            let design = 1.1 * pull;
            assert_eq!(json["loads"]["joints"][name]["tension"], joint["tension"]);
            if (reaction.loads_n["permanent"] + pull).abs() > 1e-9
                || (t.characteristic_n - pull).abs() > 1e-9
                || (t.design_n - design).abs() > 1e-9
                || joint["tension"]["characteristic_n"] != pull
                || joint["tension"]["design_n"] != design.round()
                || (joint["utilization"].as_f64().unwrap() - design / 280.0).abs() > 0.0005
                || joint["status"]
                    != if pull == 300.0 {
                        "fail"
                    } else {
                        "not_verified"
                    }
                || !joint["missing"].as_array().unwrap().iter().any(|reason| {
                    reason
                        .as_str()
                        .unwrap()
                        .contains("anchor stiffness not verified")
                })
            {
                differences.push(format!(
                    "left={left} x={pos} reaction={} {} {} u={}",
                    reaction.loads_n["permanent"],
                    joint["tension"],
                    joint["status"],
                    joint["utilization"]
                ));
            }
        }
        use ketchup_program::calculation::{Language, document};
        for (lang, warning) in [
            (Language::Slovak, "Tuhosť kotiev nie je overená"),
            (Language::Czech, "Tuhost kotev není ověřena"),
        ] {
            let html = document("joints.star", &result, lang);
            assert!(html.contains(warning));
            assert!(!html.contains("anchor pulls estimated"));
        }
        if (sum - 600.0).abs() > 1e-9
            || (design_sum - 660.0).abs() > 1e-9
            || (moment - 1200.0 * (4400.0 - 2950.0)).abs() > 1e-6
            || result.statics() != ketchup_program::Statics::Failed
            || result.exit_code() != 1
        {
            differences.push(format!(
                "left={left}: sum={sum} EQU={design_sum} M={moment}, {:?} code {}",
                result.statics(),
                result.exit_code()
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn balcony_pull_is_checked_before_rounding_on_both_rating_bases() {
    use ketchup_program::Statics::{Failed, Verified};
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (basis, q, capacity, shown, status, verdict, code) in [
        ("design", 2.0, 793.98, "0,999982", "pass", Verified, 0),
        ("allowable", 2.0, 284.49, "0,999975", "pass", Verified, 0),
        ("design", 2.0001, 794.0, "1,000035", "fail", Failed, 1),
    ] {
        let joint = hold_down(&format!(
            "load_n = 5000, basis = \"{basis}\", tension_n = {capacity}"
        ));
        let result =
            anchored_with_live_load(&format!("{joint}\ntimber_design({{\"C24\": \"C24\"}})"), q);
        let check = only_check(&result);
        let design = -(0.45 * INSIDE + (0.55 + 1.5 * q) * CANTILEVER);
        let characteristic = -(0.5 * INSIDE + (0.5 + q) * CANTILEVER);
        let force = if basis == "design" {
            design
        } else {
            characteristic
        };
        let output = serde_json::to_value(&result).unwrap();
        let json = &output["joints"][0];
        assert_eq!(
            json["tension"],
            serde_json::json!({
                "design_n": 794.0, "characteristic_n": 284.5, "lifted_by": ["imposed", "permanent"]
            })
        );
        assert_eq!(
            output["loads"]["joints"][&check.joint]["tension"],
            json["tension"]
        );
        let u = json["utilization"].as_f64().unwrap();
        if (u - force / capacity).abs() > 1e-12
            || json["status"] != status
            || result.statics() != verdict
            || result.exit_code() != code
        {
            differences.push(format!(
                "{basis} q={q}: {force}/{capacity}, u={u}, {} {:?} code {}",
                check.status,
                result.statics(),
                result.exit_code()
            ));
        }
        for lang in [Language::Slovak, Language::Czech] {
            let html = document("joints.star", &result, lang);
            let row = html
                .lines()
                .find(|line| line.starts_with("<tr><td>hold-down:beam+post a</td>"))
                .unwrap();
            let word = if status == "pass" {
                "vyhovuje"
            } else {
                "nevyhovuje"
            };
            let pull = match (basis, lang) {
                ("design", Language::Slovak) => "ťah EQU",
                ("design", Language::Czech) => "tah EQU",
                (_, Language::Slovak) => "charakteristický ťah",
                (_, Language::Czech) => "charakteristický tah",
            };
            let warning = html
                .lines()
                .find(|line| line.contains("<td>spoj (hold-down)</td>"));
            if !row.contains(pull)
                || !row.contains(&format!(">{shown}</td><td class=\"{status}\">{word}</td>"))
                || !html.contains(&format!(
                    "<b>{}</b> (návratový kód {code})",
                    word.to_uppercase()
                ))
                || !match warning {
                    None => status == "pass",
                    Some(w) => status == "fail" && w.contains(shown) && w.contains(pull),
                }
            {
                differences.push(format!("{lang:?}: {row}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// Review cbec147 ST-N3: a rated hanger compared |pull| with its downward
/// capacity, and a pull through any other joint was never checked.
#[test]
fn a_joint_holding_a_balcony_down_is_checked_for_its_pull_against_a_tension_rating() {
    let (g, q) = (0.5, 2.0);
    // EQU: 0.9 g inside, 1.1 g and 1.5 q on the cantilever: 794 N of pull.
    let design = -(0.9 * g * INSIDE + 1.1 * g * CANTILEVER + 1.5 * q * CANTILEVER);
    // Characteristic: g whole, q only on the cantilever: 284 N.
    let characteristic = -(g * (INSIDE + CANTILEVER) + q * CANTILEVER);
    assert!((design - 794.0).abs() < 0.1 && (characteristic - 284.5).abs() < 0.1);
    // Downward (whole deck, lever rule): g and q x 4500 x 700 / 2900.
    let down = |load: f64| load * 4500.0 * 700.0 / 2900.0;

    // A design rating that gives only the load downward: the pull is not verified.
    let check = only_check(&anchored(&hold_down("load_n = 5000, basis = \"design\"")));
    let tension = check.tension.as_ref().expect("a pull");
    assert!((tension.design_n - design).abs() < 0.1, "{tension:?}");
    assert!(
        (tension.characteristic_n - characteristic).abs() < 0.1,
        "{tension:?}"
    );
    assert_eq!(tension.lifted_by, ["imposed", "permanent"]);
    let downward = (1.35 * down(g) + 1.5 * down(q)) / 5000.0;
    assert!(
        (check.utilization.unwrap() - downward).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "not_verified");
    assert_eq!(check.missing, [NO_TENSION_RATING]);

    // With tension_n the pull governs: 794 / 700.
    let check = only_check(&anchored(&hold_down(
        "load_n = 5000, basis = \"design\", tension_n = 700",
    )));
    assert!(
        (check.utilization.unwrap() - design / 700.0).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "fail");
    assert!(
        check
            .combination
            .as_deref()
            .unwrap()
            .starts_with("pull, EQU")
    );

    // Allowable: the characteristic pull, 284 / 250.
    let check = only_check(&anchored(&hold_down(
        "load_n = 5000, basis = \"allowable\", tension_n = 250",
    )));
    assert!(
        (check.utilization.unwrap() - characteristic / 250.0).abs() < 0.001,
        "{check:?}"
    );
    assert_eq!(check.status, "fail");
    let check = only_check(&anchored(&hold_down(
        "load_n = 5000, basis = \"allowable\", tension_n = 400",
    )));
    assert_eq!(check.status, "pass", "{check:?}");

    // A screw that is not bearing holds it down too, but is never checked.
    let check = only_check(&anchored(
        "joint(beam, post, kind = \"screw\", fastener = \"screw 8 x 200\", fasteners = [(50, 50, 2100)])",
    ));
    assert_eq!(check.joint, "screw:beam+post a");
    assert_eq!(check.status, "not_verified");
    assert_eq!(
        check.missing,
        [not_bearing(check.tension.as_ref().unwrap().design_n)]
    );
    assert!((check.tension.unwrap().design_n - design).abs() < 0.1);
    assert!(
        rejected(&format!(
            "{FRAME}joint(joist, header, kind = \"hanger\", bearing = True,
      rating = connector_rating(load_n = 5000, basis = \"design\", source = \"ETA\", tension_n = 0))\n"
        ))
        .contains("tension_n must be a positive number")
    );
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_every_bearing_joint_of_the_house_is_listed_with_its_rating_or_as_not_verified() {
    const HOUSE: &str = include_str!("../../../examples/programs/tiny-house.star");
    let report = report(HOUSE);
    super::member_loads::check_house_hangers(&report);
}

/// Review 2026-11-01 PG-107: a catalogued connector that does not fit its members loses
/// its rating, and with it the nails the rating counted: the hardware list bought the
/// hanger without them. What one connection is bought as does not depend on whether its
/// published values hold.
#[test]
fn a_connector_that_does_not_fit_is_still_bought_with_its_nails() {
    let flat =
        format!("{FRAME}connector(joist, header, \"SAE250\")\n").replace("60, 200)", "100, 60)");
    let report = report(&flat);
    assert!(report.joints[0].rating.is_none(), "{:?}", report.joints);
    let bought = report
        .bom
        .hardware
        .iter()
        .map(|row| (row.item.clone(), row.count))
        .collect::<Vec<_>>();
    assert_eq!(
        bought,
        [
            ("SAE250".to_owned(), 1),
            ("square twist nail 3.75x30".to_owned(), 19)
        ]
    );
}
