use ketchup_program::joint_check::NO_RATING;
use ketchup_program::loads::MemberLoad;
use ketchup_program::{Report, run};
use std::collections::BTreeMap;

const HOUSE: &str = include_str!("../../../examples/programs/tiny-house.star");

fn report(source: &str, overrides: &[(&str, f64)]) -> Report {
    let overrides: BTreeMap<String, f64> = overrides
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect();
    run("loads.star", source, &overrides)
        .unwrap_or_else(|error| panic!("{error}"))
        .1
}

fn member<'a>(report: &'a Report, name: &str) -> &'a MemberLoad {
    report
        .loads
        .members
        .iter()
        .find(|member| member.part == name)
        .unwrap_or_else(|| panic!("no loads on {name}"))
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 0.15, "{actual} != {expected}");
}

/// A C24 beam 3000 x 100 x 200 mm on two posts, centres 50 and 2950 mm along it.
const BEAM: &str = "
load_path(only = [\"frame\"])
self_weight([\"construction\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"floor\"], source = \"test\")
box(\"post a\", (100, 100, 2000), material = \"C24\", tags = [\"frame\", \"construction\"])
box(\"post b\", (100, 100, 2000), at = (2900, 0, 0), material = \"C24\", tags = [\"frame\", \"construction\"])
box(\"beam\", (3000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\", \"construction\"])
";

#[test]
fn a_beam_passes_its_weight_and_what_lies_on_it_to_its_posts_by_the_lever_rule() {
    let weight = |volume_m3: f64| volume_m3 * 420.0 * 9.81;
    let even = report(BEAM, &[]);
    let beam = member(&even, "beam");
    assert_eq!(beam.missing, Vec::<String>::new());
    close(beam.length_mm, 3000.0);
    close(beam.loads_n["permanent"], weight(0.06));
    let [a, b] = beam.reactions.as_slice() else {
        panic!("{:?}", beam.reactions);
    };
    let (a, b) = if a.part == "post a" { (a, b) } else { (b, a) };
    close(a.loads_n["permanent"], weight(0.06) / 2.0);
    close(b.loads_n["permanent"], weight(0.06) / 2.0);

    // A 300 x 100 x 50 mm board centred 750 mm along the beam with 2 kN/m² on it.
    let loaded = report(
        &format!(
            "{BEAM}box(\"board\", (300, 100, 50), at = (600, 0, 2200), material = \"C24\", tags = [\"construction\", \"floor\"])\n"
        ),
        &[],
    );
    let beam = member(&loaded, "beam");
    let live = 2000.0 * 0.3 * 0.1;
    close(beam.loads_n["imposed"], live);
    let near = (2950.0 - 750.0) / 2900.0;
    for reaction in &beam.reactions {
        let share = if reaction.part == "post a" {
            near
        } else {
            1.0 - near
        };
        close(reaction.loads_n["imposed"], live * share);
        close(
            reaction.loads_n["permanent"],
            weight(0.06) / 2.0 + weight(0.0015) * share,
        );
    }
    // The posts stand on the floor and take their own weight besides.
    close(
        member(&loaded, "post a").loads_n["permanent"],
        weight(0.02) + weight(0.06) / 2.0 + weight(0.0015) * near,
    );
}

#[test]
fn a_deck_passes_what_stands_on_it_to_the_joist_underneath_at_that_place() {
    let report = report(
        "load_path(only = [\"frame\"], carriers = [\"deck\"])
material_weight(\"steel\", kg_m3 = 7850, source = \"test\")
weight_scope([\"heavy\"])
for y in (0, 1000):
    box(\"post a %d\" % y, (100, 80, 1000), at = (0, y, 0), material = \"C24\", grounded = True)
    box(\"post b %d\" % y, (100, 80, 1000), at = (2900, y, 0), material = \"C24\", grounded = True)
    box(\"joist %d\" % y, (3000, 80, 200), at = (0, y, 1000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (3000, 1080, 20), at = (0, 0, 1200), material = \"OSB\", tags = [\"deck\"])
box(\"weight\", (100, 80, 100), at = (200, 0, 1220), material = \"steel\", tags = [\"heavy\"])\n",
        &[],
    );
    let weight = 0.0008 * 7850.0 * 9.81;
    let near = member(&report, "joist 0");
    close(near.loads_n["permanent"], weight);
    let patch = near
        .patches
        .iter()
        .find(|patch| patch.source == "deck")
        .expect("the deck's patch");
    close(patch.from_mm, 200.0);
    close(patch.to_mm, 300.0);
    let far = member(&report, "joist 1000");
    assert_eq!(far.loads_n.get("permanent").copied().unwrap_or(0.0), 0.0);
}

/// #2420: on the house the gypsum board over the east window rested on nothing
/// and touched only the OSB beside it, so its weight reached no member.
#[test]
fn a_board_fixed_to_the_side_of_a_carrier_passes_its_weight_through_it() {
    // A 100 x 100 x 2000 mm post; from z = 500 a 1000 mm high 15 mm board on its
    // side and a 12.5 mm gypsum board screwed to the board, neither on the floor.
    let wall = |board_tags: &str| {
        format!(
            "load_path(only = [\"frame\"], carriers = [\"deck\"])
self_weight([\"construction\"])
box(\"post\", (100, 100, 2000), material = \"C24\", tags = [\"frame\", \"construction\"])
box(\"board\", (100, 15, 1000), at = (0, 100, 500), material = \"C24\", tags = [{board_tags}])
box(\"gypsum\", (100, 12.5, 1000), at = (0, 115, 500), material = \"C24\", tags = [\"construction\"])
joint(\"gypsum\", \"board\", kind = \"screw\")\n"
        )
    };
    let weight = |volume_m3: f64| volume_m3 * 420.0 * 9.81;
    let carrier = report(&wall("\"deck\", \"construction\""), &[]);
    assert_eq!(carrier.loads.unassigned, BTreeMap::new());
    close(
        member(&carrier, "post").loads_n["permanent"],
        weight(0.02) + weight(0.0015) + weight(0.00125),
    );

    // A board that carries nothing is no place to fix to: two parts resting on
    // nothing still never lean on each other. Nor does the board, unjoined, lean
    // on the post (PG-14b) unless the load path says boards are fixed.
    let plain = report(&wall("\"construction\""), &[]);
    assert_eq!(
        plain.loads.unassigned.keys().collect::<Vec<_>>(),
        ["board", "gypsum"]
    );
    close(member(&plain, "post").loads_n["permanent"], weight(0.02));
    let fixed = report(
        &wall("\"construction\", \"boards\"").replace(
            "carriers = [\"deck\"]",
            "carriers = [\"deck\"], fixed = [\"boards\"]",
        ),
        &[],
    );
    assert_eq!(
        fixed.loads.unassigned.keys().collect::<Vec<_>>(),
        ["gypsum"]
    );
    close(
        member(&fixed, "post").loads_n["permanent"],
        weight(0.02) + weight(0.0015),
    );
}

/// PG-14 (review 2026-10-19): a 52 kg block beside the 20 mm edge of an OSB
/// carrier, with no joint and nothing under it, put 605.7 N on the post instead
/// of its own 90.6 N and was not reported as resting on nothing.
#[test]
fn a_part_touching_a_carrier_without_a_joint_keeps_its_weight() {
    // The 100 x 100 x 2000 mm post with a 20 mm OSB carrier on its side from z = 500;
    // a 100 x 100 x 662.4 mm steel block (52 kg) against the board's 20 mm edge,
    // 5 mm clear of the post.
    let wall = |fixing: &str| {
        format!(
            "load_path(only = [\"frame\"], carriers = [\"deck\"])
material_weight(\"steel\", kg_m3 = 7850, source = \"test\")
self_weight([\"construction\"])
box(\"post\", (100, 100, 2000), material = \"C24\", tags = [\"frame\", \"construction\"])
box(\"osb\", (100, 20, 1000), at = (0, 100, 500), material = \"C24\", tags = [\"deck\", \"construction\"])
box(\"block\", (100, 100, 662.4), at = (100, 105, 500), material = \"steel\", tags = [\"construction\"])
{fixing}"
        )
    };
    let wood = |volume_m3: f64| volume_m3 * 420.0 * 9.81;
    let block = 0.006624 * 7850.0 * 9.81;

    let loose = report(&wall(""), &[]);
    close(
        member(&loose, "post").loads_n["permanent"],
        wood(0.02) + wood(0.002),
    );
    let reason = loose
        .loads
        .unassigned
        .get("block")
        .unwrap_or_else(|| panic!("the block keeps its weight: {:?}", loose.loads.unassigned));
    assert!(reason.contains("rests on nothing"), "{reason}");
    assert!(reason.contains("only touches osb"), "{reason}");

    // Screwed to the board, it hangs on it and so on the post.
    let screwed = report(&wall("joint(\"block\", \"osb\", kind = \"screw\")\n"), &[]);
    assert_eq!(screwed.loads.unassigned, BTreeMap::new());
    close(
        member(&screwed, "post").loads_n["permanent"],
        wood(0.02) + wood(0.002) + block,
    );
}

/// PG-14b (review 2026-10-24): a 500 kg steel block that only touches a post
/// from the side, or hangs under a beam, gave it 4 988.7 N with no joint and
/// no word. A carrier (sheathing) still leans on its members without one.
#[test]
fn a_part_beside_or_under_a_member_without_a_joint_keeps_its_weight() {
    let block = 0.0637 * 7850.0 * 9.81;
    let cases = [
        // Beside the post, 100 mm clear of the floor.
        (
            "box(\"post\", (100, 100, 2000), material = \"C24\", grounded = True, tags = [\"frame\"])
box(\"block\", (100, 637, 1000), at = (100, 0, 100), material = \"steel\", tags = [\"construction\"])\n",
            "post",
        ),
        // Under a beam on two posts.
        (
            "box(\"left\", (100, 100, 2000), material = \"C24\", grounded = True)
box(\"right\", (100, 100, 2000), at = (2900, 0, 0), material = \"C24\", grounded = True)
box(\"post\", (3000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"block\", (100, 637, 1000), at = (1000, 0, 1000), material = \"steel\", tags = [\"construction\"])\n",
            "post",
        ),
    ];
    for (parts, holder) in cases {
        let source = |fixing: &str| {
            format!(
                "load_path(only = [\"frame\"])
material_weight(\"steel\", kg_m3 = 7850, source = \"test\")
self_weight([\"construction\"])
{parts}{fixing}"
            )
        };
        let loose = report(&source(""), &[]);
        let reason = loose
            .loads
            .unassigned
            .get("block")
            .unwrap_or_else(|| panic!("the block keeps its weight: {:?}", loose.loads));
        assert!(reason.contains("only touches post"), "{reason}");
        assert!(
            member(&loose, holder)
                .loads_n
                .get("permanent")
                .copied()
                .unwrap_or(0.0)
                < 1.0,
            "{:?}",
            member(&loose, holder).loads_n
        );

        let screwed = report(
            &source("joint(\"block\", \"post\", kind = \"screw\")\n"),
            &[],
        );
        assert_eq!(screwed.loads.unassigned, BTreeMap::new());
        close(member(&screwed, holder).loads_n["permanent"], block);
    }
}

#[test]
fn a_deck_shares_its_area_load_by_the_strip_each_joist_is_nearest_to() {
    // Joists 80 mm wide at y = 0 (edge), 500 and 1520 (edge) under a 3000 x 1600
    // deck with 2 kN/m²: the strips end halfway between them, at 290 and 1050.
    let report = report(
        "load_path(only = [\"frame\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"floor\"], source = \"test\")
for y in (0, 500, 1520):
    box(\"post a %d\" % y, (100, 80, 1000), at = (0, y, 0), material = \"C24\", grounded = True)
    box(\"post b %d\" % y, (100, 80, 1000), at = (2900, y, 0), material = \"C24\", grounded = True)
    box(\"joist %d\" % y, (3000, 80, 200), at = (0, y, 1000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (3000, 1600, 20), at = (0, 0, 1200), material = \"OSB\", tags = [\"floor\"])\n",
        &[],
    );
    for (joist, strip_mm) in [
        ("joist 0", 290.0),
        ("joist 500", 760.0),
        ("joist 1520", 550.0),
    ] {
        let expected = 2000.0 * 3.0 * strip_mm / 1000.0;
        let actual = member(&report, joist).loads_n["imposed"];
        assert!(
            (actual - expected).abs() <= expected * 0.03,
            "{joist}: {actual} N, expected {expected} N"
        );
    }
}

#[test]
fn a_beam_over_three_posts_is_continuous_and_its_middle_post_takes_five_quarters() {
    // 6000 mm beam, post centres 50, 3000 and 5950 mm, 1.2 N/mm from the deck.
    let report = report(
        "load_path(only = [\"frame\"], carriers = [\"deck\"])
area_load(\"live\", kind = \"imposed\", kn_m2 = 2.0, on = [\"deck\"], source = \"test\")
for x in (0, 2950, 5900):
    box(\"post %d\" % x, (100, 100, 2000), at = (x, 0, 0), material = \"C24\", grounded = True)
box(\"beam\", (6000, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"deck\", (6000, 600, 20), at = (0, -250, 2200), material = \"OSB\", tags = [\"deck\"])\n",
        &[],
    );
    let beam = member(&report, "beam");
    let reaction = |part: &str| {
        beam.reactions
            .iter()
            .find(|reaction| reaction.part == part)
            .unwrap_or_else(|| panic!("{:?}", beam.reactions))
            .loads_n["imposed"]
    };
    let middle = 1.25 * 1.2 * 2950.0;
    assert!(
        (reaction("post 2950") - middle).abs() <= middle * 0.01,
        "{}",
        reaction("post 2950")
    );
    close(
        reaction("post 0") + reaction("post 2950") + reaction("post 5900"),
        1.2 * 6000.0,
    );
}

#[test]
fn touching_posts_preserve_the_bearing_force_and_moment() {
    use ketchup_program::calculation::{Language, document};

    for left in [40, 60, 50] {
        let right = 100 - left;
        let result = report(
            &format!(
                r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 500, on = ["pad"], source = "test")
box("left", ({left}, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("right", ({right}, 100, 2000), at = ({}, 0, 0), material = "C24", grounded = True)
box("beam", (3100, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = (2940, 0, 2200), material = "OSB", tags = ["pad"])
"#,
                2900 + left
            ),
            &[],
        );
        let beam = member(&result, "beam");
        let [patch] = beam.patches.as_slice() else {
            panic!("{beam:?}")
        };
        assert_eq!((patch.from_mm, patch.to_mm), (2940.0, 2960.0));
        assert!((patch.loads_n["permanent"] - 1000.0).abs() < 1e-9);
        assert_eq!(beam.reactions.len(), 2);
        let sk = document("loads.star", &result, Language::Slovak);
        let cz = document("loads.star", &result, Language::Czech);
        let mut force = 0.0;
        let mut moment = 0.0;
        for (name, width, x) in [
            ("left", left, 2900 + left / 2),
            ("right", right, 3000 - right / 2),
        ] {
            let r = beam.reactions.iter().find(|r| r.part == name).unwrap();
            assert_eq!(r.at_mm, f64::from(x));
            assert_eq!(r.contact_mm2, f64::from(width * 100));
            assert!(!r.lifted_off && r.equ_uplift_n.is_none() && r.joint.is_none());
            let json = serde_json::to_value(r).unwrap();
            let f = json["loads_n"]["permanent"].as_f64().unwrap();
            assert!((r.loads_n["permanent"] - f).abs() < 1e-9);
            let n = width * 10;
            assert_eq!(f, f64::from(n));
            assert!(sk.contains(&format!("{name} pri {x} mm: stále (G) 0,{n} kN")));
            assert!(cz.contains(&format!("{name} v {x} mm: stálé (G) 0,{n} kN")));
            force += f;
            moment += f * (json["at_mm"].as_f64().unwrap() - 2950.0);
        }
        let check = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        assert_eq!(force, 1000.0);
        assert_eq!(moment, 0.0);
        assert_eq!(check.status, "pass", "{left}/{right}: {:?}", beam.missing);
    }
}

#[test]
fn posts_with_overlapping_projections_preserve_the_longitudinal_moment() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    // In front/back order. Coincident axes leave the split indeterminate.
    for (a, b, expected) in [
        (0, 40, [400.0, 600.0]),
        (60, 0, [400.0, 600.0]),
        (30, 20, [500.0, 500.0]),
    ] {
        let result = report(
            &format!(
                r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 500, on = ["pad"], source = "test")
box("front", (60, 50, 2000), at = ({a}, 0, 0), material = "C24", grounded = True)
box("back", (80, 50, 2000), at = ({b}, 50, 0), material = "C24", grounded = True)
box("far", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("beam", (3000, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = (50, 0, 2200), material = "OSB", tags = ["pad"])
"#
            ),
            &[],
        );
        let beam = member(&result, "beam");
        assert_eq!(beam.reactions.len(), 3);
        let mut forces = [0.0; 2];
        let mut moment = 0.0;
        for (name, x, area) in [
            ("front", a + 30, 3000),
            ("back", b + 40, 4000),
            ("far", 2950, 10000),
        ] {
            let r = beam.reactions.iter().find(|r| r.part == name).unwrap();
            let json = serde_json::to_value(r).unwrap();
            assert_eq!(json["at_mm"].as_f64(), Some(f64::from(x)));
            assert_eq!(r.contact_mm2, f64::from(area));
            let f = json["loads_n"]["permanent"].as_f64().unwrap_or_default();
            assert!((r.loads_n.get("permanent").copied().unwrap_or_default() - f).abs() < 1e-9);
            if name == "far" {
                assert_eq!(f, 0.0);
            } else {
                forces[usize::from(name == "back")] = f;
            }
            moment += f * f64::from(x);
        }
        let check = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let json = serde_json::to_value(check).unwrap();
        let reason = json["missing"].to_string();
        if json["status"] != "not_verified"
            || !reason.contains("estimated 1D reactions")
            || !reason.contains("3D load distribution and torsion not verified")
            || !reason.contains("individual contact reactions not verified")
        {
            differences.push(format!(
                "front x={a}: {forces:?}, F={}, M={moment}, {} {reason}",
                forces.iter().sum::<f64>(),
                json["status"]
            ));
        }
        for (language, limit) in [
            (
                Language::Slovak,
                "Priestorové rozdelenie síl ani krútenie nie sú overené",
            ),
            (
                Language::Czech,
                "Prostorové rozdělení sil ani kroucení nejsou ověřeny",
            ),
        ] {
            let html = document("loads.star", &result, language);
            if !html.contains(limit) || !html.contains("odhad") || !html.contains("1D") {
                differences.push(format!("front x={a}: missing 1D estimate: {limit}"));
            }
        }
        let force = forces.iter().sum::<f64>();
        if forces != expected || force != 1000.0 || moment != 60000.0 {
            differences.push(format!("front x={a}: {forces:?}, F={force}, M={moment}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn three_posts_with_overlapping_projections_preserve_the_longitudinal_moment() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for (a, b) in [(0, 40), (60, 0)] {
        let result = report(
            &format!(
                r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 500, on = ["pad"], source = "test")
box("front", (60, 30, 2000), at = ({a}, 0, 0), material = "C24", grounded = True)
box("middle", (40, 40, 2000), at = (40, 30, 0), material = "C24", grounded = True)
box("back", (80, 30, 2000), at = ({b}, 70, 0), material = "C24", grounded = True)
box("far", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("beam", (3000, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = (50, 0, 2200), material = "OSB", tags = ["pad"])
"#
            ),
            &[],
        );
        let beam = member(&result, "beam");
        assert_eq!(beam.reactions.len(), 4);
        let mut forces = Vec::new();
        let mut moment = 0.0;
        let mut printed = Vec::new();
        for (name, x, area) in [
            ("front", a + 30, 1800),
            ("middle", 60, 1600),
            ("back", b + 40, 2400),
            ("far", 2950, 10000),
        ] {
            let r = beam.reactions.iter().find(|r| r.part == name).unwrap();
            let json = serde_json::to_value(r).unwrap();
            assert_eq!(json["at_mm"].as_f64(), Some(f64::from(x)));
            assert_eq!(r.contact_mm2, f64::from(area));
            let f = r.loads_n.get("permanent").copied().unwrap_or_default();
            assert!(f >= 0.0);
            if name == "far" {
                assert!(f.abs() < 1e-9);
            }
            forces.push(f);
            printed.push(json["loads_n"]["permanent"].as_f64().unwrap_or_default());
            moment += f * f64::from(x);
        }
        let force = forces.iter().sum::<f64>();
        let check = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let json = serde_json::to_value(check).unwrap();
        let reason = json["missing"].to_string();
        // In front/middle/back order the same post has the longer arm in both mirrors.
        if printed != [250.0, 375.0, 375.0, 0.0]
            || (force - 1000.0).abs() > 1e-9
            || (moment - 60000.0).abs() > 1e-6
            || forces
                .iter()
                .zip(&printed)
                .any(|(f, p)| (f - p).abs() > 1e-9)
            || json["status"] != "not_verified"
            || !reason.contains("estimated")
            || !reason.contains("3D load distribution and torsion not verified")
        {
            differences.push(format!(
                "front x={a}: {forces:?}, F={force}, M={moment}, JSON={printed:?}, {} {reason}",
                json["status"]
            ));
        }
        for (language, limit) in [
            (
                Language::Slovak,
                "Priestorové rozdelenie síl ani krútenie nie sú overené",
            ),
            (
                Language::Czech,
                "Prostorové rozdělení sil ani kroucení nejsou ověřeny",
            ),
        ] {
            let html = document("loads.star", &result, language);
            if !html.contains(limit) || !html.contains("odhad") || !html.contains("1D") {
                differences.push(format!("front x={a}: missing 1D estimate: {limit}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn three_touching_posts_preserve_equilibrium_under_assumed_uniform_pressure() {
    check_three_posts(100, &[[20, 30, 50], [50, 30, 20], [30, 40, 30]]);
}

#[test]
fn three_touching_posts_of_different_depths_preserve_equilibrium_without_uniform_pressure() {
    check_three_posts(50, &[[20, 30, 50], [50, 30, 20]]);
}

#[test]
fn three_posts_with_one_mm_gaps_preserve_equilibrium_on_actual_contacts() {
    check_three_posts(100, &[[20, 28, 50], [50, 28, 20]]);
}

fn check_three_posts(depth: i32, cases: &[[i32; 3]]) {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    let y = (100 - depth) / 2;
    for &widths in cases {
        let [a, b, c] = widths;
        let gap = (100 - a - b - c) / 2;
        let result = report(
            &format!(
                r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 600, on = ["pad"], source = "test")
box("left", ({a}, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("middle", ({b}, {depth}, 2000), at = ({}, {y}, 0), material = "C24", grounded = True)
box("right", ({c}, 100, 2000), at = ({}, 0, 0), material = "C24", grounded = True)
box("beam", (3100, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = (2940, 0, 2200), material = "OSB", tags = ["pad"])
"#,
                2900 + a + gap,
                3000 - c
            ),
            &[],
        );
        let beam = member(&result, "beam");
        let [patch] = beam.patches.as_slice() else {
            panic!("{beam:?}")
        };
        assert_eq!((patch.from_mm, patch.to_mm), (2940.0, 2960.0));
        assert!((patch.loads_n["permanent"] - 1200.0).abs() < 1e-9);
        assert_eq!(beam.reactions.len(), 3);
        let sk = document("loads.star", &result, Language::Slovak);
        let cz = document("loads.star", &result, Language::Czech);
        let mut start = 2900;
        let mut force = 0.0;
        let mut moment = 0.0;
        let mut forces = Vec::new();
        for (name, width) in ["left", "middle", "right"].into_iter().zip(widths) {
            let x = start + width / 2;
            start += width + gap;
            let r = beam.reactions.iter().find(|r| r.part == name).unwrap();
            assert_eq!(r.length_mm, f64::from(width));
            let json = serde_json::to_value(r).unwrap();
            assert_eq!(json["at_mm"].as_f64(), Some(f64::from(x)));
            assert_eq!(r.at_mm, f64::from(x));
            let contact_depth = if name == "middle" { depth } else { 100 };
            assert_eq!(r.contact_mm2, f64::from(width * contact_depth));
            assert!(!r.lifted_off && r.equ_uplift_n.is_none() && r.joint.is_none());
            let f = r.loads_n["permanent"];
            assert_eq!(json["loads_n"]["permanent"], (f * 10.0).round() / 10.0);
            let printed = f.round();
            assert!(sk.contains(&format!("{name} pri {x} mm: stále (G) 0,{printed} kN")));
            assert!(cz.contains(&format!("{name} v {x} mm: stálé (G) 0,{printed} kN")));
            forces.push(f);
            force += f;
            moment += f * (r.at_mm - 2950.0);
        }
        let check = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let json = serde_json::to_value(check).unwrap();
        let missing = json["missing"].to_string();
        let (basis, sk_basis, cz_basis) = if gap > 0 {
            assert!(!missing.contains("uniform pressure"));
            assert!(!sk.contains("rovnomerný tlak") && !cz.contains("rovnoměrný tlak"));
            (
                "reactions estimated on separate contacts with gaps",
                "sily sú odhadnuté iba na kontaktoch oddelených medzerami",
                "síly jsou odhadnuty pouze na kontaktech oddělených mezerami",
            )
        } else if depth == 100 {
            (
                "uniform pressure assumed",
                "predpokladá sa rovnomerný tlak",
                "předpokládá se rovnoměrný tlak",
            )
        } else {
            assert!(!missing.contains("uniform pressure"));
            assert!(!sk.contains("rovnomerný tlak") && !cz.contains("rovnoměrný tlak"));
            (
                "reactions estimated by width at different contact depths",
                "pri rôznych hĺbkach kontaktov sú sily odhadnuté podľa šírky",
                "při různých hloubkách kontaktů jsou síly odhadnuty podle šířky",
            )
        };
        // Each 1 mm gap contributes 12 N split at its midpoint between
        // adjacent centres (arms 10.5/14.5 and 14.5/25.5 mm, or mirrored).
        let expected = match widths {
            [20, 28, 50] => [246.96, 348.69, 604.35],
            [50, 28, 20] => [604.35, 348.69, 246.96],
            _ => widths.map(|w| f64::from(w * 12)),
        };
        if (force - 1200.0).abs() > 1e-9
            || moment.abs() > 1e-6
            || forces.iter().zip(expected).any(|(f, e)| (f - e).abs() > 1e-9)
            || json["status"] != "not_verified"
            || !missing.contains(&format!("{basis}; individual contact reactions not verified on left, middle, right"))
            || !sk.contains(&format!("„left, middle, right“: {sk_basis}. Rozdelenie síl medzi jednotlivé kontakty nie je overené."))
            || !cz.contains(&format!("„left, middle, right“: {cz_basis}. Rozdělení sil mezi jednotlivé kontakty není ověřeno."))
        {
            differences.push(format!(
                "{widths:?}: {forces:?}, F={force}, M={moment}, {} {:?}",
                check.status, check.missing
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn continuous_bearing_cannot_hide_an_untransferred_moment() {
    use ketchup_program::calculation::{Language, document};

    let mut differences = Vec::new();
    for count in [1, 2, 3] {
        let width = 600 / count;
        for offset in [-60, 0, 60] {
            let result = report(
                &format!(
                    r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 500, on = ["pad"], source = "test")
box("base", (600, 100, 100), grounded = True)
for i in range({count}):
    box("post %d" % i, ({width}, 100, 2000), at = (i * {width}, 0, 100), material = "C24", tags = ["frame"])
box("beam", (600, 100, 100), at = (0, 0, 2100), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = ({}, 0, 2200), material = "OSB", tags = ["pad"])
"#,
                    290 + offset
                ),
                &[],
            );
            let beam = member(&result, "beam");
            let [patch] = beam.patches.as_slice() else {
                panic!("{beam:?}");
            };
            let force = patch.loads_n["permanent"];
            let input = force * (f64::midpoint(patch.from_mm, patch.to_mm) - 300.0);
            assert!((force - 1000.0).abs() < 1e-9);
            assert!((input - 1000.0 * f64::from(offset)).abs() < 1e-8);
            assert_eq!(beam.reactions.len(), count);
            let mut output = 0.0;
            let mut sum = 0.0;
            for r in &beam.reactions {
                assert!(r.joint.is_none() && !r.lifted_off && r.equ_uplift_n.is_none());
                let f = r.loads_n["permanent"];
                sum += f;
                output += f * (r.at_mm - 300.0);
                let post = member(&result, &r.part);
                assert!((post.loads_n["permanent"] - f).abs() < 1e-9);
                let [base] = post.reactions.as_slice() else {
                    panic!("{post:?}");
                };
                assert_eq!(base.part, "base");
                assert!((base.loads_n["permanent"] - f).abs() < 1e-9);
            }
            assert!((force - sum).abs() < 1e-9 && output.abs() < 1e-8);
            // No contact transmits a couple. Three shares remain estimates even at zero offset.
            let uncertain = offset != 0 || count == 3;
            let status = if uncertain { "not_verified" } else { "pass" };
            let code = if uncertain { 3 } else { 0 };
            let summary = result.design.summary();
            let mut valid = result.exit_code() == code
                && summary.members == count + 1
                && summary.not_verified == if uncertain { count + 1 } else { 0 };
            for m in &result.design.members {
                valid &= m.status == status
                    && m.missing == member(&result, &m.part).missing
                    && m.missing
                        .iter()
                        .any(|s| s.contains("contact pressure not verified"))
                        == (offset != 0);
            }
            for (language, word, pressure, moment) in [
                (
                    Language::Slovak,
                    "NEOVERENÉ",
                    "kontaktný tlak",
                    "rovnováhu momentov",
                ),
                (
                    Language::Czech,
                    "NEOVĚŘENO",
                    "kontaktní tlak",
                    "rovnováhu momentů",
                ),
            ] {
                let html = document("loads.star", &result, language);
                let verdict = if uncertain { word } else { "VYHOVUJE" };
                valid &= html.contains(&format!("<b>{verdict}</b> (návratový kód {code})"))
                    && html.contains(pressure) == (offset != 0)
                    && html.contains(moment) == (offset != 0);
            }
            if !valid {
                let members: Vec<_> = result
                    .design
                    .members
                    .iter()
                    .map(|m| (&m.part, &m.status, &m.missing))
                    .collect();
                differences.push(format!(
                    "{count} contacts, {offset} mm: F={force}/{sum}, M={input}/{output}, exit={}, {members:?}",
                    result.exit_code()
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn optional_imposed_load_cannot_hide_eccentric_permanent_pressure() {
    use ketchup_program::calculation::{Language, document};

    for (g, q, expected_moment, eccentric) in [
        (2925, None, -25000.0, true),
        (2950, Some(2950), 0.0, false),
        (2925, Some(2975), 0.0, true),
    ] {
        // Coincident strips act on the same pad, not on overlapping solids.
        let live = match q {
            None => String::new(),
            Some(x) if x == g => {
                r#"area_load("Q", kind = "imposed", kn_m2 = 500, on = ["g"], source = "test")"#
                    .into()
            }
            Some(x) => format!(
                r#"area_load("Q", kind = "imposed", kn_m2 = 500, on = ["q"], source = "test")
box("live", (20, 100, 10), at = ({}, 0, 2200), material = "OSB", tags = ["pad", "q"])"#,
                x - 10
            ),
        };
        let result = report(
            &format!(
                r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("G", kind = "permanent", kn_m2 = 500, on = ["g"], source = "test")
box("post b", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("beam", (3100, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("dead", (20, 100, 10), at = ({}, 0, 2200), material = "OSB", tags = ["pad", "g"])
{live}
"#,
                g - 10
            ),
            &[],
        );
        let beam = member(&result, "beam");
        let [b] = beam.reactions.as_slice() else {
            panic!("{beam:?}")
        };
        assert_eq!(
            (b.part.as_str(), b.at_mm, b.length_mm),
            ("post b", 2950.0, 100.0)
        );
        assert!(!b.lifted_off && b.equ_uplift_n.is_none() && b.joint.is_none());
        assert_eq!(b.loads_n.len(), 1 + usize::from(q.is_some()));
        let mut moment = 0.0;
        for (kind, x) in [("permanent", Some(g)), ("imposed", q)] {
            let Some(x) = x else { continue };
            let patch = beam
                .patches
                .iter()
                .find(|p| p.loads_n.contains_key(kind))
                .unwrap();
            assert_eq!(
                (patch.from_mm, patch.to_mm),
                (f64::from(x - 10), f64::from(x + 10))
            );
            assert!((patch.loads_n[kind] - 1000.0).abs() < 1e-9);
            assert!((b.loads_n[kind] - 1000.0).abs() < 1e-9);
            moment += patch.loads_n[kind] * (f64::from(x) - b.at_mm);
        }
        assert!((moment - expected_moment).abs() < 1e-8);
        let check = result
            .design
            .members
            .iter()
            .find(|m| m.part == "beam")
            .unwrap();
        let why = beam.missing.join("; ");
        assert!(!why.contains("tips over"), "{why}");
        assert_eq!(
            check.status,
            if eccentric { "not_verified" } else { "pass" },
            "G={g}, Q={q:?}, M={moment}, B={:?}: {why}",
            b.loads_n
        );
        assert_eq!(
            why.contains("contact pressure not verified on post b"),
            eccentric
        );
        for (language, text) in [
            (Language::Slovak, "kontaktný tlak"),
            (Language::Czech, "kontaktní tlak"),
        ] {
            let html = document("loads.star", &result, language);
            assert_eq!(
                html.lines()
                    .any(|line| line.contains("„post b“") && line.contains(text)),
                eccentric
            );
        }
    }
}

#[test]
fn losing_contact_is_not_tipping_over_the_last_bearing() {
    let mut differences = Vec::new();
    for (x, equ_moment) in [(2975.0, 22500.0), (3025.0, -27500.0)] {
        for with_a in [false, true] {
            let a = if with_a {
                r#"box("post a", (100, 100, 2000), material = "C24", grounded = True)"#
            } else {
                ""
            };
            let result = report(
                &format!(
                    r#"load_path(only = ["frame"], carriers = ["pad"])
weight_scope(["heavy"])
timber_design({{"C24": "C24"}})
area_load("strip", kind = "permanent", kn_m2 = 500, on = ["pad"], source = "test")
{a}
box("post b", (100, 100, 2000), at = (2900, 0, 0), material = "C24", grounded = True)
box("beam", (3100, 100, 200), at = (0, 0, 2000), material = "C24", tags = ["frame"])
box("pad", (20, 100, 10), at = ({}, 0, 2200), material = "OSB", tags = ["pad"])
"#,
                    x - 10.0
                ),
                &[],
            );
            let beam = member(&result, "beam");
            let check = result
                .design
                .members
                .iter()
                .find(|m| m.part == "beam")
                .unwrap();
            assert_eq!(beam.loads_n.len(), 1);
            let [patch] = beam.patches.as_slice() else {
                panic!("{beam:?}")
            };
            let force = patch.loads_n["permanent"];
            assert!(
                (force - 1000.0).abs() < 1e-9 && (beam.loads_n["permanent"] - force).abs() < 1e-9
            );
            assert!(
                (patch.from_mm - (x - 10.0)).abs() < 1e-9
                    && (patch.to_mm - (x + 10.0)).abs() < 1e-9
            );
            assert_eq!(beam.reactions.len(), 1 + usize::from(with_a));
            let b = beam.reactions.iter().find(|r| r.part == "post b").unwrap();
            assert_eq!(
                (b.at_mm, b.length_mm, b.contact_mm2),
                (2950.0, 100.0, 10000.0)
            );
            assert!(b.joint.is_none() && !b.lifted_off && b.equ_uplift_n.is_none());
            assert!((b.loads_n["permanent"] - force).abs() < 1e-9);
            if with_a {
                let a = beam.reactions.iter().find(|r| r.part == "post a").unwrap();
                assert_eq!(a.at_mm, 50.0);
                assert!(a.joint.is_none() && a.lifted_off && a.loads_n.is_empty());
                let pull = force * (x - b.at_mm) / (b.at_mm - a.at_mm);
                assert!((a.equ_uplift_n.unwrap() - 1.1 * pull).abs() < 1e-9);
            }
            // Positive holds about the right edge. The strip is wholly on one side.
            let moment = force * (b.at_mm + b.length_mm / 2.0 - x);
            let factor = if moment > 0.0 { 0.9 } else { 1.1 };
            assert!((factor * moment - equ_moment).abs() < 1e-8);
            let why = beam.missing.join("; ");
            if equ_moment > 0.0 {
                use ketchup_program::calculation::{Language, document};
                for (language, text) in [
                    (
                        Language::Slovak,
                        "poloha výslednice reakcie ani kontaktný tlak",
                    ),
                    (
                        Language::Czech,
                        "poloha výslednice reakce ani kontaktní tlak",
                    ),
                ] {
                    let html = document("loads.star", &result, language);
                    assert!(
                        html.lines()
                            .any(|line| line.contains("„post b“") && line.contains(text))
                    );
                }
            }
            if why.contains("tips over") != (equ_moment < 0.0)
                || why.contains("contact pressure not verified on post b") != (equ_moment > 0.0)
                || check.status != "not_verified"
            {
                differences.push(format!("x={x} A={with_a}: {} {why}", check.status));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn a_load_on_an_overhang_lifts_the_far_end_off_its_post_and_says_so() {
    // Posts at 50 and 3000 mm, a steel block centred 4500 mm along the beam.
    let report = report(
        "load_path(only = [\"frame\"])
material_weight(\"steel\", kg_m3 = 7850, source = \"test\")
weight_scope([\"heavy\"])
box(\"post a\", (100, 100, 2000), material = \"C24\", tags = [\"frame\"])
box(\"post b\", (100, 100, 2000), at = (2950, 0, 0), material = \"C24\", tags = [\"frame\"])
box(\"beam\", (4600, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"block\", (100, 100, 100), at = (4450, 0, 2200), material = \"steel\", tags = [\"heavy\"])\n",
        &[],
    );
    // Held at both posts, post a would have to pull down by 1500 / 2950 of
    // the block; resting, the beam lets go of it and tips over post b.
    let weight = 0.001 * 7850.0 * 9.81;
    let beam = member(&report, "beam");
    let reaction = |part: &str| {
        beam.reactions
            .iter()
            .find(|reaction| reaction.part == part)
            .unwrap_or_else(|| panic!("{:?}", beam.reactions))
    };
    assert!(reaction("post a").lifted_off);
    assert!(!reaction("post b").lifted_off);
    close(reaction("post b").loads_n["permanent"], weight);
    assert_eq!(
        beam.missing,
        [
            "it lifts off post a and tips over its last support (EQU 0.9 G + 1.5 Q): no joint holds it down"
        ]
    );
    assert_eq!(
        member(&report, "post a")
            .loads_n
            .get("permanent")
            .copied()
            .unwrap_or(0.0),
        0.0
    );
    // Screwed to post a, the beam stays on it: the screw pulls it down.
    let held = report_with_screw();
    let beam = member(&held, "beam");
    let screw = beam
        .reactions
        .iter()
        .find(|reaction| reaction.part == "post a")
        .unwrap();
    assert!(!screw.lifted_off);
    close(screw.loads_n["permanent"], -weight * 1500.0 / 2950.0);
    assert_eq!(beam.missing, Vec::<String>::new());
    // The pull is not passed down as relief: post a carries nothing of the block.
    assert_eq!(
        member(&held, "post a")
            .loads_n
            .get("permanent")
            .copied()
            .unwrap_or(0.0),
        0.0
    );
}

/// A balcony beam 4500 mm long on posts centred 50 and 2950 mm along it, a
/// 1550 mm cantilever beyond, under a 1 m wide deck with `g` and `q` kN/m².
fn balcony(g: f64, q: f64, cantilever_only: bool) -> Report {
    let deck = if cantilever_only {
        r#"box("inside", (3000, 1000, 20), at = (0, -450, 2200), material = "OSB", tags = ["deck"])
box("outside", (1500, 1000, 20), at = (3000, -450, 2200), material = "OSB", tags = ["deck", "live"])"#
    } else {
        r#"box("deck", (4500, 1000, 20), at = (0, -450, 2200), material = "OSB", tags = ["deck", "live"])"#
    };
    report(
        &format!(
            "load_path(only = [\"frame\"], carriers = [\"deck\"])
weight_scope([\"heavy\"])
area_load(\"finish\", kind = \"permanent\", kn_m2 = {g}, on = [\"deck\"], source = \"test\")
area_load(\"live\", kind = \"imposed\", kn_m2 = {q}, on = [\"live\"], source = \"test\")
box(\"post a\", (100, 100, 2000), material = \"C24\", grounded = True)
box(\"post b\", (100, 100, 2000), at = (2900, 0, 0), material = \"C24\", grounded = True)
box(\"beam\", (4500, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
{deck}\n"
        ),
        &[],
    )
}

#[test]
fn a_balcony_loaded_only_on_its_cantilever_lifts_off_its_back_post() {
    // Reaction at post a (centre 50, span 2900 mm) of 1 N/mm, by hand: between
    // the outer bearing edges 0-3000 (3000 x 1450 / 2900) and on the cantilever
    // past post b, 3000-4500 (-1500 x 800 / 2900).
    let (inside, cantilever) = (1500.0, -1500.0 * 800.0 / 2900.0);
    let (g, q) = (0.5, 2.0);
    // EQU (EN 1990 A1.2(A), 6.4.3.1(4)): permanent 0.9 where it holds post a
    // down, 1.1 on the cantilever; imposed only on the cantilever, by 1.5:
    // 0.9 x 750 - 1.1 x 206.9 - 1.5 x 827.6 = -794 N. The beam tips. Taken as one
    // action loaded everywhere it would be 0.9 x 543 > 0 (the review's `pass`).
    let holding = 0.9 * g * inside + 1.1 * g * cantilever + 1.5 * q * cantilever;
    assert!(holding < -790.0, "{holding}");
    assert!(0.9 * g * (inside + cantilever) > 0.0);
    let report = balcony(g, q, false);
    let beam = member(&report, "beam");
    let post_a = beam
        .reactions
        .iter()
        .find(|reaction| reaction.part == "post a")
        .unwrap_or_else(|| panic!("{:?}", beam.reactions));
    // The cantilever-only EQU pattern lifts A; the full deck load presses on it.
    assert!((post_a.equ_uplift_n.unwrap() + holding).abs() < 1e-9);
    assert!(!post_a.lifted_off, "{:?}", beam.reactions);
    close(post_a.loads_n["permanent"], g * (inside + cantilever));
    close(post_a.loads_n["imposed"], q * (inside + cantilever));
    assert_eq!(
        beam.missing,
        [
            "it lifts off post a and tips over its last support (EQU 0.9 G + 1.5 Q): no joint holds it down"
        ]
    );
    // With Q physically restricted to the cantilever even the unfactored
    // reaction is negative: 543 - 828 N. The support really carries nothing.
    let partial = balcony(g, q, true);
    let tipped = member(&partial, "beam");
    let post_a = tipped
        .reactions
        .iter()
        .find(|r| r.part == "post a")
        .unwrap();
    assert!(post_a.lifted_off, "{:?}", tipped.reactions);
    assert!(post_a.loads_n.is_empty());
    assert!((post_a.equ_uplift_n.unwrap() + holding).abs() < 1e-9);
    assert_eq!(tipped.missing, beam.missing);
    // Without imposed load the finish holds it down: 0.9 x 750 - 1.1 x 206.9 = +447 N,
    // and post a takes the elastic reaction of the finish, g x 1086.2 = 543 N.
    let report = balcony(g, 0.0, false);
    let beam = member(&report, "beam");
    assert!(
        beam.reactions.iter().all(|reaction| !reaction.lifted_off),
        "{:?}",
        beam.reactions
    );
    assert_eq!(beam.missing, Vec::<String>::new());
    let post_a = beam
        .reactions
        .iter()
        .find(|reaction| reaction.part == "post a")
        .unwrap();
    // 4500 mm of g centred 2250, lever (2950 - 2250) / 2900.
    close(post_a.loads_n["permanent"], g * 4500.0 * 700.0 / 2900.0);
}

fn report_with_screw() -> Report {
    report(
        "load_path(only = [\"frame\"])
material_weight(\"steel\", kg_m3 = 7850, source = \"test\")
weight_scope([\"heavy\"])
a = box(\"post a\", (100, 100, 2000), material = \"C24\", tags = [\"frame\"])
box(\"post b\", (100, 100, 2000), at = (2950, 0, 0), material = \"C24\", tags = [\"frame\"])
b = box(\"beam\", (4600, 100, 200), at = (0, 0, 2000), material = \"C24\", tags = [\"frame\"])
box(\"block\", (100, 100, 100), at = (4450, 0, 2200), material = \"steel\", tags = [\"heavy\"])
joint(b, a, kind = \"screw\", fastener = \"screw 8 x 200\", fasteners = [(50, 50, 2100)])\n",
        &[],
    )
}

#[test]
fn unknown_weights_and_loads_are_listed_with_the_members_they_reach() {
    let source = format!(
        "{BEAM}box(\"crate\", (300, 100, 50), at = (600, 0, 2200), material = \"mystery\", tags = [\"construction\"])
area_load(\"snow\", kind = \"snow\", kn_m2 = snow_load(0, 40), on = [\"floor\"])
box(\"board\", (300, 100, 50), at = (1600, 0, 2200), material = \"C24\", tags = [\"construction\", \"floor\"])\n"
    );
    let report = report(&source, &[]);
    let expected = [
        "snow (snow) has no value".to_owned(),
        "the weight of material \"mystery\" is not known".to_owned(),
    ];
    assert_eq!(member(&report, "beam").missing, expected);
    assert_eq!(member(&report, "post a").missing, expected);
}

#[test]
fn a_bearing_joint_carries_the_reaction_of_the_part_hanging_on_it() {
    let report = report(
        "load_path(only = [\"frame\"])
self_weight([\"frame\"])
h = box(\"header\", (120, 2000, 240), material = \"C24\", grounded = True, tags = [\"frame\"])
j = box(\"joist\", (3000, 60, 200), at = (120, 500, 40), material = \"C24\", tags = [\"frame\"])
box(\"wall\", (100, 2000, 240), at = (3020, 0, -200), material = \"C24\", grounded = True, tags = [\"frame\"])
arunda(j, h, \"50 B\")\n",
        &[],
    );
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    // The dovetail at 0 mm and the wall at 2950 mm share the span between them;
    // the last 50 mm rest on the wall alone.
    let half = 3.0 * 0.06 * 0.2 * 420.0 * 9.81 * 2950.0 / 3000.0 / 2.0;
    close(check.load_n.as_ref().expect("load")["permanent"], half);
    assert_eq!(check.missing, Vec::<String>::new());
    // Arunda's allowable 240 kg against the characteristic load.
    close(
        check.utilization.expect("rated and loaded"),
        (half / (240.0 * 9.81) * 1000.0).round() / 1000.0,
    );
    assert_eq!(check.status, "pass");
}

#[test]
fn a_hanger_across_a_small_gap_carries_the_end_of_the_joist_not_its_middle() {
    // As above, the joist 2 mm off the header: the hanger holds it where the
    // two overlap, at its end, so it still shares the span with the wall.
    let report = report(
        "load_path(only = [\"frame\"])
self_weight([\"frame\"])
h = box(\"header\", (120, 2000, 240), material = \"C24\", grounded = True, tags = [\"frame\"])
j = box(\"joist\", (3000, 60, 200), at = (122, 500, 40), material = \"C24\", tags = [\"frame\"])
box(\"wall\", (100, 2000, 240), at = (3022, 0, -200), material = \"C24\", grounded = True, tags = [\"frame\"])
joint(j, h, kind = \"hanger\", bearing = True, max_gap = 3)\n",
        &[],
    );
    assert_eq!(report.errors, 0, "{:?}", report.issues);
    let [check] = report.joints.as_slice() else {
        panic!("{:?}", report.joints);
    };
    let half = 3.0 * 0.06 * 0.2 * 420.0 * 9.81 * 2950.0 / 3000.0 / 2.0;
    let carried = check.load_n.as_ref().expect("load")["permanent"];
    assert!(
        (carried - half).abs() <= half * 0.02,
        "{carried} N, expected {half} N"
    );
}

/// #2420: the ridge cap lay on the roofing, which carried nothing, so its weight,
/// snow and maintenance load went nowhere.
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_every_load_of_the_house_reaches_something_that_carries_it() {
    for system in [0.0, 1.0] {
        let report = report(HOUSE, &[("system", system), ("snow_sk", 1.0)]);
        assert_eq!(report.loads.unassigned, BTreeMap::new(), "system {system}");
    }
}

// Five adjacent floor sheets support the north plate. Their projected edges
// differ only by floating-point roundoff, not by physical gaps.
const NORTH: [&str; 2] = [
    "EQU: reaction position and contact pressure not verified on konštrukcia/strop/OSB 1, konštrukcia/strop/OSB 3, konštrukcia/strop/OSB 6, konštrukcia/strop/OSB 8, konštrukcia/strop/OSB 9",
    "uniform pressure assumed; individual contact reactions not verified on konštrukcia/strop/OSB 9, konštrukcia/strop/OSB 8, konštrukcia/strop/OSB 6, konštrukcia/strop/OSB 3, konštrukcia/strop/OSB 1",
];
const SOUTH: [&str; 2] = [
    "EQU: reaction position and contact pressure not verified on konštrukcia/strop/OSB 1, konštrukcia/strop/OSB 2, konštrukcia/strop/OSB 4, konštrukcia/strop/OSB 7, konštrukcia/strop/OSB 9",
    "uniform pressure assumed; individual contact reactions not verified on konštrukcia/strop/OSB 1, konštrukcia/strop/OSB 2, konštrukcia/strop/OSB 4, konštrukcia/strop/OSB 7, konštrukcia/strop/OSB 9",
];

// Only hangers carrying estimated floor reactions inherit that uncertainty.
pub(super) fn check_house_hangers(report: &Report) {
    assert_eq!(report.joints.len(), 28);
    for check in &report.joints {
        let source = check.parts[0].strip_prefix("konštrukcia/strop/stropnice/");
        let estimate = match source {
            Some(
                "header 1" | "stud 5" | "stud 7" | "stud 9" | "stud 11" | "stud 14" | "stud 16"
                | "stud 18",
            ) => Some(NORTH),
            Some(
                "sill 1" | "sill 2" | "stud 4" | "stud 6" | "stud 8" | "stud 10" | "stud 12"
                | "stud 15" | "stud 17",
            ) => Some(SOUTH),
            _ => None,
        };
        assert_eq!(check.status, "not_verified", "{}", check.joint);
        assert!(check.load_n.is_some(), "{}", check.joint);
        assert_eq!(
            report.loads.joints[&check.joint].missing,
            estimate.as_slice().as_flattened(),
            "{}",
            check.joint
        );
        if let Some(reasons) = estimate {
            let [pressure, split] = reasons.map(|s| format!("the load is incomplete: {s}"));
            assert_eq!(
                check.missing,
                [NO_RATING, &pressure, &split],
                "{}",
                check.joint
            );
        } else {
            assert_eq!(check.missing, [NO_RATING], "{}", check.joint);
        }
    }
}

// The house also has triple studs. The site supplies snow, not a pressure distribution.
pub(super) fn check_house_loads(report: &Report) {
    let mut groups = std::collections::BTreeSet::new();
    // The same five widths in opposite directions. A sub-roundoff overlap at
    // a sheet edge must not silently switch either plate to five equal shares.
    for (side, estimate) in [("severná", NORTH), ("južná", SOUTH)] {
        let plate = member(
            report,
            &format!("konštrukcia/podkrovie/nadmurovka {side}/stĺpiky/bottom plate"),
        );
        assert_eq!(plate.reactions.len(), 5);
        for (kind, force) in &plate.loads_n {
            let mut sum = 0.0;
            let mut moment = 0.0;
            for r in &plate.reactions {
                let expected = force * r.length_mm / 5800.0;
                let actual = r.loads_n[kind];
                assert!(
                    (actual - expected).abs() < 1e-8,
                    "{side} {} {kind}: {actual} != {expected}",
                    r.part
                );
                sum += actual;
                moment += actual * (r.at_mm - 2900.0);
            }
            assert!((sum - force).abs() < 1e-8 && moment.abs() < 1e-6);
        }
        let applied: f64 = plate
            .patches
            .iter()
            .map(|p| {
                p.loads_n.get("permanent").copied().unwrap_or(0.0)
                    * (f64::midpoint(p.from_mm, p.to_mm) - 2900.0)
            })
            .sum();
        assert!(applied.abs() > 1e-6, "{side}: {applied} N mm");
        assert_eq!(plate.missing, estimate);
    }
    // At these two joists a pair of OSB edges shares one projected interval beside the plate.
    let overlaps = [(15, "južná", 5, 67.5), (20, "severná", 4, 3707.5)].map(|(stud, side, sheet, x)| {
        let joist = member(report, &format!("konštrukcia/strop/stropnice/stud {stud}"));
        let wall = format!("konštrukcia/prízemie/stena {side}");
        let mut names = vec![format!("{wall}/stĺpiky/top plate")];
        for number in [3, sheet] {
            let name = format!("{wall}/OSB {number}");
            let r = joist.reactions.iter().find(|r| r.part == name).unwrap();
            assert_eq!((r.at_mm, r.length_mm), (x, 15.0));
            names.push(name);
        }
        if side == "severná" {
            names.reverse();
        }
        let reason = format!("overlapping projections: estimated 1D reactions, 3D load distribution and torsion not verified; individual contact reactions not verified on {}", names.join(", "));
        assert!(joist.missing.contains(&reason), "{}: {:?}", joist.part, joist.missing);
        reason
    });
    // A single continuous face can also conceal a moment. Require the exact
    // warning at its source before accepting it further down the load path.
    let mut eccentric = std::collections::BTreeSet::new();
    for load in &report.loads.members {
        let [r] = load.reactions.as_slice() else {
            continue;
        };
        if r.length_mm <= 400.0 || load.axis[2].abs() == 1.0 {
            continue;
        }
        let off_centre = load.loads_n.keys().any(|kind| {
            let moment: f64 = load
                .patches
                .iter()
                .map(|p| {
                    p.loads_n.get(kind).copied().unwrap_or(0.0)
                        * (f64::midpoint(p.from_mm, p.to_mm) - r.at_mm)
                })
                .sum();
            moment.abs() > 1e-6
        });
        if off_centre {
            let reason = format!(
                "EQU: reaction position and contact pressure not verified on {}",
                r.part
            );
            assert!(load.missing.contains(&reason), "{}: {reason}", load.part);
            eccentric.insert(reason);
        }
    }
    for load in &report.loads.members {
        for reason in &load.missing {
            if NORTH.contains(&reason.as_str())
                || SOUTH.contains(&reason.as_str())
                || overlaps.contains(reason)
                || eccentric.contains(reason)
            {
                continue;
            }
            let names = reason
                .strip_prefix(
                    "uniform pressure assumed; individual contact reactions not verified on ",
                )
                .unwrap_or_else(|| panic!("{}: {reason}", load.part));
            if groups.insert(names) {
                let posts: Vec<_> = names.split(", ").collect();
                assert_eq!(posts.len(), 3, "{names}");
                for post in posts {
                    assert!(post.contains("/stud "), "{post}");
                    assert!(member(report, post).missing.contains(reason), "{post}");
                }
            }
        }
    }
    assert!(!groups.is_empty());
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_every_member_of_the_house_carries_its_loads_with_the_site_snow() {
    let without = report(HOUSE, &[]);
    let with = report(HOUSE, &[("snow_sk", 1.0)]);
    // Review 2026-11-08 PG-241: a kind qualified by side or product ("krokvová
    // spojka ľavá") is the catalogue's kind, not an unknown one.
    let unknown = with
        .issues
        .iter()
        .filter(|issue| issue.kind == ketchup_program::loads::JOINT_KIND_UNKNOWN)
        .map(|issue| issue.message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(unknown, Vec::<&str>::new());
    assert!(
        with.loads.members.len() > 200,
        "{}",
        with.loads.members.len()
    );
    check_house_loads(&with);
    for member in &with.loads.members {
        assert!(
            member
                .loads_n
                .get("permanent")
                .is_some_and(|load| *load > 0.0),
            "{}",
            member.part
        );
    }
    // Review 2026-11-08 §5.3: by default the house stands in Senec, 150 m, snow zone 1
    // of the STN EN 1991-1-3/NA1 map, so site() gives s_k = 0.454 + 150/970 = 0.609 and
    // no member lacks its snow.
    use ketchup_program::calculation::{Language, document};
    let source = &with.design.site.as_ref().unwrap().source;
    assert!(
        matches!(
            source.as_str(),
            "zadané --set snow_sk = 1 kN/m²" | "zadané --set snow_sk = 1.0 kN/m²"
        ),
        "{source}"
    );
    let manual = format!("s_k = 1 kN/m² ({source})");
    let mapped = "s_k = 0.609 kN/m² (STN EN 1991-1-3/NA1:2012 NA 2.8 table NA.1, snow zone 1: s_k = 0.454 + 150/970)";
    for (language, zone) in [
        (Language::Slovak, "snehová oblasť 1"),
        (Language::Czech, "sněhová oblast 1"),
    ] {
        let local =
            format!("s_k = 0,609 kN/m² (STN EN 1991-1-3/NA1:2012 NA 2.8 tab. NA.1, {zone})");
        for (report, expected, printed, excluded) in [
            (&without, mapped, &local, "--set snow_sk"),
            (&with, manual.as_str(), &manual, "STN EN 1991-1-3/NA1"),
        ] {
            let basis = report
                .design
                .basis
                .iter()
                .find(|line| line.starts_with("site: "))
                .unwrap();
            assert!(
                basis.contains(expected) && !basis.contains(excluded),
                "{basis}"
            );
            let html = document("tiny-house.star", report, language);
            let line = html.lines().find(|row| row.contains("stavby:")).unwrap();
            assert!(line.contains(printed) && !line.contains(excluded), "{line}");
        }
    }
    check_house_loads(&without);
    let default_rafter = member(&without, "konštrukcia/strecha južná/krokva 3");
    close(
        default_rafter.loads_n["snow"],
        default_rafter.loads_n["roof"] / 400.0 * 0.8 * 20.0 / 30.0 * 609.0,
    );
    check_house_hangers(&with);
    // A rafter carries snow on its plan area: mu1(40°) = 0.8 * 20 / 30.
    let rafter = member(&with, &default_rafter.part);
    assert_eq!(rafter.length_mm, default_rafter.length_mm);
    assert_eq!(rafter.axis, default_rafter.axis);
    assert_eq!(rafter.loads_n["roof"], default_rafter.loads_n["roof"]);
    let before = default_rafter.loads_n["snow"];
    let after = rafter.loads_n["snow"];
    println!("{}: {before} N -> {after} N", rafter.part);
    assert!(before > 0.0);
    close(after, before / 0.609);
    let plan = rafter.loads_n["roof"] / 400.0;
    close(rafter.loads_n["snow"], plan * 0.8 * 20.0 / 30.0 * 1000.0);
}
