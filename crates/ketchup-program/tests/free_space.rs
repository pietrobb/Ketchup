use ketchup_program::{Issue, Severity, run};
use std::collections::BTreeMap;

const HOUSE: &str = include_str!("../../../examples/programs/tiny-house.star");

fn issues(source: &str, overrides: &[(&str, f64)]) -> Vec<Issue> {
    let overrides = overrides
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect::<BTreeMap<_, _>>();
    run("house.star", source, &overrides)
        .unwrap_or_else(|error| panic!("{error}"))
        .1
        .issues
}

/// `(part, message)` of every part reaching into a free space.
fn occupied(issues: &[Issue]) -> Vec<(String, String)> {
    issues
        .iter()
        .filter(|issue| issue.kind == "free_space_occupied")
        .map(|issue| (issue.parts[0].clone(), issue.message.clone()))
        .collect()
}

fn changed(from: &str, to: &str) -> String {
    assert!(HOUSE.contains(from), "{from}");
    HOUSE.replacen(from, to, 1)
}

/// Review run 1855: a post in the free space exited 1, the same post with one
/// small hole 0. What the hole cannot remove still stands there; only what
/// nothing decides is a warning, and that is no pass either.
#[test]
fn a_drilled_part_in_a_free_space_is_an_error_and_an_undecided_one_no_pass() {
    let post = "post = box('post', (60, 60, 800), grounded = True)\n";
    let hole = "hole(post, 'z+', at = (30, 30), diameter = 8, depth = 20)\n";
    let trimmed = "trim(post, (0, 0, 700), (0, 0, 1))\n";
    let landing = "free_space('landing', (900, 900, 2000), at = (-400, -400, 0))\n";
    let elsewhere = "free_space('landing', (900, 900, 2000), at = (1000, 1000, 0))\n";
    // Only the end of the post that the trim took off, or the drilled core.
    let above = "free_space('landing', (900, 900, 200), at = (-400, -400, 750))\n";
    let in_hole = "free_space('landing', (4, 4, 10), at = (28, 28, 785))\n";
    let seat = "seat = revolve('seat', profile = [(0, 0), (150, 0), (150, 20), (0, 20)], \
                axis = [(0, 0), (0, 1)], at = (0, 0, 20))\nrotate(seat, axis = (1, 0, 0), angle = 90)\n\
                free_space('landing', (40, 40, 200), at = (115, 115, 0))\n";
    // The corner the post stands in is taken off the space.
    let notched = "zone = box('landing', (900, 900, 2000), tool = True)\n\
                   subtract(zone, box('corner', (100, 100, 2000), tool = True))\nkeep_clear(zone)\n";
    let ignored =
        "free_space('landing', (900, 900, 2000), at = (-400, -400, 0), ignore = [post])\n";
    for (source, said, code) in [
        (format!("{post}{landing}"), &["free_space_occupied"][..], 1),
        (
            format!("{post}{hole}{landing}"),
            &["free_space_occupied"],
            1,
        ),
        (format!("{post}{hole}{elsewhere}"), &[], 0),
        (format!("{post}{hole}{ignored}"), &[], 0),
        (
            format!("{post}{hole}{in_hole}"),
            &["free_space_unverified"],
            3,
        ),
        (seat.to_owned(), &["free_space_unverified"], 3),
        (
            format!("{post}{trimmed}{landing}"),
            &["free_space_occupied"],
            1,
        ),
        (format!("{post}{trimmed}{above}"), &[], 0),
        (format!("{post}{notched}"), &[], 0),
        (
            format!(
                "{post}{}",
                notched.replace("(100, 100, 2000)", "(100, 50, 2000)")
            ),
            &["free_space_occupied"],
            1,
        ),
    ] {
        let report = run("test.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .1;
        let kinds: Vec<_> = report.issues.iter().map(|issue| issue.kind).collect();
        assert_eq!(kinds, said, "{source}{:#?}", report.issues);
        assert_eq!(report.exit_code(), code, "{source}");
    }
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_the_house_keeps_its_landings_headroom_stove_space_and_bed_free() {
    for overrides in [
        &[][..],
        &[("system", 1.0)],
        &[("roof_pitch", 50.0)],
        &[("length", 7400.0)],
    ] {
        let issues = issues(HOUSE, overrides);
        let spaces: Vec<_> = issues
            .iter()
            .filter(|issue| issue.kind.starts_with("free_space"))
            .collect();
        assert!(spaces.is_empty(), "{overrides:?}: {spaces:#?}");
    }
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_a_window_over_the_bed_is_reported() {
    let source = changed(
        "        (\"east\", \"okno\", \"okná/prízemie východ\"",
        "        (\"east\", \"okno\", \"okná/podkrovie východ\", 1500, attic + 500 - SLAB, 1000, 1000),\n        (\"east\", \"okno\", \"okná/prízemie východ\"",
    );
    let found = occupied(&issues(&source, &[]));
    // The bed's zone reaches y = 2010: the right frame piece (y 2420..2500) is beyond it.
    let parts: Vec<_> = found.iter().map(|(part, _)| part.as_str()).collect();
    assert_eq!(
        parts,
        [
            "okná/podkrovie východ/frame bottom",
            "okná/podkrovie východ/frame top",
            "okná/podkrovie východ/frame left",
            "okná/podkrovie východ/glass"
        ],
        "{found:#?}"
    );
    assert!(
        found
            .iter()
            .all(|(_, message)| message.contains("podkrovie/posteľ rám/no window above")),
        "{found:#?}"
    );
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_a_stair_ending_at_the_wall_has_no_landing() {
    // The first step 200 mm from the west wall, as the house had it before.
    let found = occupied(&issues(
        &changed("stair_x = WALL + LANDING", "stair_x = WALL + 200"),
        &[],
    ));
    assert!(
        found.iter().any(
            |(part, message)| part.starts_with("konštrukcia/prízemie/stena západ/")
                && message.contains("schody/landing at the foot")
        ),
        "{found:#?}"
    );
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_a_stair_under_the_low_roof_has_no_headroom_at_the_top() {
    // Along the north wall the roof comes down over the upper steps.
    let found = occupied(&issues(
        &changed(
            "stair_y = B / 2.0 - 100",
            "stair_y = B - WALL - STAIR_W - STRINGER",
        ),
        &[],
    ));
    assert!(
        found.iter().any(
            |(part, message)| part.starts_with("konštrukcia/strecha severná")
                && message.contains("schody/headroom 13")
        ),
        "{found:#?}"
    );
}

/// R1109-PG-308: at 30° and 35° the north roof over a 1000 mm knee wall comes
/// down into the landing at the top of the stair, which is reported, not
/// passed; the knee wall the parameter's doc names for that pitch frees it.
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_a_low_roof_needs_the_knee_wall_its_doc_names_over_the_stair() {
    for pitch in [30.0, 35.0] {
        let found = occupied(&issues(HOUSE, &[("roof_pitch", pitch)]));
        assert!(!found.is_empty(), "{pitch}°");
        assert!(
            found
                .iter()
                .all(|(part, message)| (part.starts_with("strecha/severná")
                    || part.starts_with("konštrukcia/strecha severná")
                    || part == "konštrukcia/hrebeňová väznica")
                    && message.contains("schody/")),
            "{pitch}°: {found:#?}"
        );
        assert!(
            found
                .iter()
                .any(|(_, message)| message.contains("schody/landing at the top")),
            "{pitch}°: {found:#?}"
        );
    }
    assert!(HOUSE.contains("pri sklone 30° aspoň 1300 mm, pri 35° aspoň 1100 mm"));
    for overrides in [
        &[("roof_pitch", 30.0), ("knee_wall", 1300.0)][..],
        &[("roof_pitch", 35.0), ("knee_wall", 1100.0)],
    ] {
        let issues = issues(HOUSE, overrides);
        let spaces: Vec<_> = issues
            .iter()
            .filter(|issue| issue.kind.starts_with("free_space"))
            .collect();
        assert!(spaces.is_empty(), "{overrides:?}: {spaces:#?}");
    }
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_something_in_front_of_the_stove_door_is_reported() {
    let source = changed(
        "no_window_over(bed",
        "box(\"skriňa\", (600, 600, 1800), at = (part_info(stove).max[0] + 400, part_info(stove).min[1], SLAB))\nno_window_over(bed",
    );
    let issues = issues(&source, &[]);
    let found = occupied(&issues);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].0, "skriňa");
    assert!(found[0].1.contains("kachle/miesto na prikladanie"));
    let issue = issues.iter().find(|i| i.parts == ["skriňa"]).unwrap();
    assert_eq!(issue.severity, Severity::Error);
    assert!(
        issue.hint.contains("1000 mm in front of kachle"),
        "{}",
        issue.hint
    );
}
