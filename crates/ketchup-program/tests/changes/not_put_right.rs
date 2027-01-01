//! Problems an edit only stopped looking at, or declared as meant: they are not
//! told as put right.
use super::{apart, between, measured, of, report, told};
use ketchup_program::changes::{ChangeKind, Renames};
use ketchup_program::{ExactPair, ReportChanges};
use serde_json::json;
use std::collections::BTreeMap;

/// Review run 1956: a small gap that an edit only stated as meant read as closed.
#[test]
fn a_small_gap_only_stated_as_meant_is_not_told_as_closed() {
    use ChangeKind::{Added, NotComparable, Removed};
    let with = |gap: f64, stated: &str| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=({}, 0, 0), grounded=True)
{stated}",
            100.0 + gap
        )
    };
    let meant = "expect_gap(a, b, 0.3, name='play')\n";
    let pin = "joint(a, b, kind='pin', max_gap=0.5, name='pin')\n";
    let slip = with(0.3, "");
    let by_play = "a and b are 0.3 mm apart; the condition \"play\" states the gap";
    for (what, before, after, change, says) in [
        ("stated", &slip, with(0.3, meant), NotComparable, by_play),
        (
            "joined across it",
            &slip,
            with(0.3, pin),
            NotComparable,
            "a and b are 0.3 mm apart; the joint \"pin\" states the gap",
        ),
        (
            "joined across it with a gap of up to 1 mm",
            &slip,
            with(0.3, "joint(a, b, kind='glue', max_gap=1, name='glue')\n"),
            NotComparable,
            "a and b are 0.3 mm apart; the joint \"glue\" states the gap",
        ),
        (
            "moved and stated",
            &slip,
            with(0.6, meant),
            NotComparable,
            "a and b are 0.6 mm apart; the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm) and is not met",
        ),
        (
            "no longer stated",
            &with(0.3, meant),
            slip.clone(),
            NotComparable,
            by_play,
        ),
        ("closed", &slip, with(0.0, ""), Removed, ""),
        ("closed and stated", &slip, with(0.0, meant), Removed, ""),
        ("widened and stated", &slip, with(5.0, meant), Removed, ""),
        (
            "made, no longer stated",
            &with(5.0, meant),
            slip.clone(),
            Added,
            "",
        ),
    ] {
        let changes = between(before, &after);
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        let (told, was, is) = &rows[0];
        assert_eq!(*told, change, "{what}: {rows:#?}");
        let other = if was.contains("almost touch") {
            is
        } else {
            was
        };
        assert_eq!(other, says, "{what}: {rows:#?}");
    }

    // The part is called otherwise after the edit, or before it.
    let renamed = |source: &str| source.replace("box('b'", "box('c'");
    for (before, after) in [(&slip, with(0.3, meant)), (&with(0.3, meant), slip.clone())] {
        let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
        let changes = ReportChanges::between(&report(before), &renames, &report(&renamed(&after)));
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }

    // Stated of the members of a component, it is meant in every instance.
    let unit = |stated: &str| {
        with(0.3, stated)
            + "unit = component('unit', [a, b], grounded=True)\ninstance('two', unit, at=(0, 1000, 0))\n"
    };
    let changes = between(&unit(""), &unit(meant));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert!(
        rows.iter().all(|(change, ..)| *change == NotComparable),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|(.., is)| is.contains("two/a and two/b are 0.3 mm"))
    );

    // Of solids that are not their boxes, the measured gap counts.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let stated = format!("{corner}expect_gap(t, c, 0.3, name='play')\n");
    let before = measured(corner, &[("t", "c", apart(0.3))]);
    for (mm, change) in [(0.3, NotComparable), (0.0, Removed), (7.0, Removed)] {
        let after = measured(&stated, &[("t", "c", apart(mm))]);
        let changes = ReportChanges::between(&before, &Renames::new(), &after);
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{mm}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{mm}: {rows:#?}");
    }
}

/// Review run 1989: a condition or joint that forbids the gap read as one that
/// states it as meant.
#[test]
fn a_small_gap_that_breaks_what_is_stated_is_not_told_as_meant() {
    use ChangeKind::NotComparable;
    let with = |gap: f64, stated: &str| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=({}, 0, 0), grounded=True)
{stated}",
            100.0 + gap
        )
    };
    let touch = "expect_contact(a, b, name='touch')\n";
    let play = "expect_gap(a, b, 0.3, name='play')\n";
    let glue = "joint(a, b, kind='glue', name='glue')\n";
    let twice = "expect('twice', terms=[(2, ('distance', a, b))], value=4, tolerance=0.2)\n";
    let no_touch = "the condition \"touch\" requires == 0 mm (tolerance 0.1 mm) and is not met";
    let no_glue = "the joint \"glue\" allows a gap of 0 mm and is not met";
    let (condition, joint) = ("expectation_failed", "joint_without_contact");
    for (gap, stated, failed, says) in [
        (0.3, touch.to_owned(), Some(condition), no_touch.to_owned()),
        (
            0.3,
            "expect_gap(a, b, 2, name='wide')\n".to_owned(),
            Some(condition),
            "the condition \"wide\" requires == 2 mm (tolerance 0.1 mm) and is not met".to_owned(),
        ),
        (0.3, glue.to_owned(), Some(joint), no_glue.to_owned()),
        // Of a sum, what is required of the gap itself.
        (
            0.3,
            twice.to_owned(),
            Some(condition),
            "the condition \"twice\" requires == 2 mm (tolerance 0.1 mm) and is not met".to_owned(),
        ),
        // One that is met does not hide those that are not.
        (
            0.3,
            format!("{play}{touch}"),
            Some(condition),
            no_touch.to_owned(),
        ),
        (
            0.3,
            format!("{play}{glue}"),
            Some(joint),
            no_glue.to_owned(),
        ),
        (
            0.3,
            format!("{glue}{play}{touch}"),
            Some(condition),
            format!("{no_touch}; {no_glue}"),
        ),
        (
            0.3,
            play.to_owned(),
            None,
            "the condition \"play\" states the gap".to_owned(),
        ),
        // At the end of the tolerance the answer says what the check says.
        (
            0.2,
            play.to_owned(),
            Some(condition),
            "the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm) and is not met"
                .to_owned(),
        ),
    ] {
        let (slip, stated) = (with(gap, ""), with(gap, &stated));
        let issues = report(&stated).issues;
        let fails = |kind| issues.iter().any(|issue| issue.kind == kind);
        assert_eq!(
            fails(condition) || fails(joint),
            failed.is_some(),
            "{stated}"
        );
        assert!(failed.is_none_or(fails), "{stated}: {issues:#?}");
        let says = format!("a and b are {gap} mm apart; {says}");
        for (before, after, stated_after) in [(&slip, &stated, true), (&stated, &slip, false)] {
            let changes = between(before, after);
            let rows = told(&changes, "near_gap");
            assert_eq!(rows.len(), 1, "{stated}: {changes:#?}");
            assert_eq!(rows[0].0, NotComparable, "{stated}: {rows:#?}");
            let other = if stated_after { &rows[0].2 } else { &rows[0].1 };
            assert_eq!(other, &says, "{stated}: {rows:#?}");
        }
    }

    // What the members of a component break, every instance of it does.
    let unit = |stated: &str| {
        with(0.3, stated)
            + "unit = component('unit', [a, b], grounded=True)\ninstance('two', unit, at=(0, 1000, 0))\n"
    };
    let changes = between(&unit(""), &unit(touch));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert!(
        rows.iter().all(|(.., is)| is.ends_with(no_touch)),
        "{rows:#?}"
    );

    // The condition is found under the name the parts had before the edit.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let renamed = with(0.3, "").replace("box('b'", "box('c'");
    let changes = ReportChanges::between(&report(&with(0.3, touch)), &renames, &report(&renamed));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert!(rows[0].1.ends_with(no_touch), "{rows:#?}");

    // Of solids nobody measured, neither is said.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let before = measured(corner, &[("t", "c", apart(0.3))]);
    let after = report(&format!("{corner}expect_gap(t, c, 0.3, name='play')\n"));
    let changes = ReportChanges::between(&before, &Renames::new(), &after);
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(
        rows[0].2,
        "how far apart c and t are was not measured; the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm)"
    );
}

/// Review run 1928: an edit that only took a failing condition away, or asked for
/// less, read as one that put it right.
#[test]
fn a_failing_condition_no_longer_stated_is_not_told_as_put_right() {
    use ChangeKind::{Added, Changed, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(102, 0, 0), grounded=True, tags=['shelf'])
";
    let clip = "clip = extrude('clip', profile=[(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance=8, material='PC-FR', grounded=True)\n";
    let with = |condition: &str| format!("{PARTS}{condition}");
    let gap = with("expect_gap(a, b, 5)\n");
    let least = "expect('apart', terms=[(1, ('distance', a, b))], op='>=', value=5, tolerance=0)\n";
    let space = "free_space('way', (50, 100, 100), (150, 0, 0)";
    let tongue = format!(
        "{clip}snap_fit('lid', clip, root=(0, 0, 4), tip=(0, 9.6, 4), bend=(1, 0, 0), deflection=0.7, layers=(0, 1, 0))\n"
    );
    let joint = |rest: &str| format!("joint(a, b, kind='glue'{rest})\n");
    let glued = with(&joint(""));
    let failed = "expectation_failed";
    let occupied = "free_space_occupied";
    let apart = "joint_without_contact";
    let carried = with("load_path(only='shelf')\n")
        .replace("at=(102, 0, 0), grounded=True", "at=(102, 0, 50)");
    let loose = "member_not_carried";
    for (what, kind, before, after, change, says) in [
        (
            "gap deleted",
            failed,
            gap.clone(),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "gap stated",
            failed,
            with(""),
            gap.clone(),
            NotComparable,
            "is not stated",
        ),
        (
            "gap set to what is there",
            failed,
            gap.clone(),
            with("expect_gap(a, b, 2)\n"),
            NotComparable,
            "== 2 mm",
        ),
        (
            "less asked for",
            failed,
            with(least),
            with(&least.replace("value=5", "value=1")),
            NotComparable,
            ">= 1 mm",
        ),
        (
            "more asked for",
            failed,
            with(&least.replace("value=5", "value=1")),
            with(least),
            Added,
            "",
        ),
        (
            "gap made",
            failed,
            gap.clone(),
            gap.replace("(102,", "(105,"),
            Removed,
            "",
        ),
        (
            "gap made, more asked for",
            failed,
            with(least),
            with(&least.replace("value=5", "value=6")).replace("(102,", "(107,"),
            Removed,
            "",
        ),
        (
            "gap lost",
            failed,
            gap.replace("(102,", "(105,"),
            gap.clone(),
            Added,
            "",
        ),
        (
            "named otherwise, still failing",
            failed,
            with(least),
            with(&least.replace("apart", "room")),
            NotComparable,
            "room: measured 2 mm",
        ),
        (
            "part and condition gone",
            failed,
            gap.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            Removed,
            "",
        ),
        (
            "space deleted",
            occupied,
            with(&format!("{space})\n")),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "part ignored",
            occupied,
            with(&format!("{space})\n")),
            with(&format!("{space}, ignore=[b])\n")),
            NotComparable,
            "ignore=",
        ),
        (
            "part of no counted tag",
            occupied,
            with(&format!("{space})\n")),
            with(&format!("{space}, only=['door'])\n")),
            NotComparable,
            "door",
        ),
        (
            "space cleared",
            occupied,
            with(&format!("{space}, only=['shelf'])\n")),
            with(&format!("{space}, only=['shelf'])\n")).replace("(102,", "(300,"),
            Removed,
            "",
        ),
        (
            "tongue not marked",
            "snap_fit_failed",
            tongue.clone(),
            clip.to_owned(),
            NotComparable,
            "is not stated",
        ),
        (
            "joint deleted",
            apart,
            glued.clone(),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "joint stated",
            apart,
            with(""),
            glued.clone(),
            NotComparable,
            "is not stated",
        ),
        (
            "joint of a wider gap",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")),
            NotComparable,
            "allows a gap of 2 mm, not 0 mm",
        ),
        (
            "joint of a narrower gap",
            apart,
            with(&joint(", max_gap=2")),
            glued.clone(),
            Added,
            "",
        ),
        (
            "parts put together",
            apart,
            glued.clone(),
            glued.replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "parts put together, a wider gap",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")).replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "parts closer, but not as close as was asked",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")).replace("(102,", "(101,"),
            NotComparable,
            "allows a gap of 2 mm, not 0 mm",
        ),
        (
            "joint named otherwise, still failing",
            apart,
            glued.clone(),
            with(&joint(", name='edge'")),
            Changed,
            "joint edge connects",
        ),
        (
            "joint named otherwise, parts put together",
            apart,
            glued.clone(),
            with(&joint(", name='edge'")).replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "one of two failing joints deleted",
            apart,
            with(&format!(
                "{}{}",
                joint(", name='edge'"),
                joint(", name='face'")
            )),
            with(&joint(", name='face'")),
            NotComparable,
            "joint face connects",
        ),
        (
            "load path deleted",
            loose,
            carried.clone(),
            carried.replace("load_path(only='shelf')\n", ""),
            NotComparable,
            "b is in no load_path()",
        ),
        (
            "member ignored",
            loose,
            carried.clone(),
            carried.replace("only='shelf'", "only='shelf', ignore=[b]"),
            NotComparable,
            "b is in no load_path()",
        ),
        (
            "member put on the floor",
            loose,
            carried.clone(),
            carried.replace("0, 50)", "0, 0)"),
            Removed,
            "",
        ),
        (
            "part and joint gone",
            apart,
            glued.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            Removed,
            "",
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, kind);
        assert!(!rows.is_empty(), "{what}: {changes:#?}");
        for (told, was, is) in rows {
            assert_eq!(told, change, "{what}: {was:?} {is:?}");
            assert!(
                was.contains(says) || is.contains(says),
                "{what}: {was:?} {is:?}"
            );
        }
    }

    // The name a joint is given holds those of its parts, which the edit changed.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let renamed = |source: &str| source.replace("box('b'", "box('c'");
    assert_eq!(
        ReportChanges::between(&report(&glued), &renames, &report(&renamed(&glued))),
        ReportChanges::default()
    );
    let wider = with(&joint(", max_gap=2"));
    for (after, change) in [
        (glued.replace("(102,", "(103,"), Changed),
        (glued.replace("(102,", "(100,"), Removed),
        (wider.clone(), NotComparable),
        (wider.replace("(102,", "(100,"), Removed),
        (with(""), NotComparable),
    ] {
        let after = renamed(&after);
        let changes = ReportChanges::between(&report(&glued), &renames, &report(&after));
        let rows = told(&changes, apart);
        assert_eq!(rows.len(), 1, "{after}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{after}: {rows:#?}");
    }
}

/// Review run 1964: an edit that only deleted a failing `check()`, or the
/// `dowels()` that made it, read as one that put it right.
#[test]
fn a_failing_check_no_longer_made_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(102, 0, 0), grounded=True)
";
    const HUNG: &str = "header = box('header', (120, 2000, 240), grounded=True)
joist = box('joist', (3000, 120, 200), at=(120, 500, 40))
";
    let with = |lines: &str| format!("{PARTS}{lines}");
    let near = |source: &str| source.replace("(102,", "(100,");
    let dowels = with("dowels(a, b, margin=20)\n");
    let shifted = near(&with("dowels(a, b, margin=20, offset=30)\n"));
    let gap = "check(reach(b, (-1, 0, 0)) <= -100 and reach(b, (-1, 0, 0)) > -101, 'b stands %s mm off' % -reach(b, (-1, 0, 0)), parts=[a, b], hint='move b')\n";
    let own = with(gap);
    let high = "check(reach(b, (0, 0, 1)) <= 100, 'b is too high', parts=[b, a], hint='lower b')\n";
    let hung = format!("{HUNG}connector(joist, header, 'SAE380')\n");
    let b_at = |x: &str| PARTS.replace("(102,", &format!("({x},"));
    let clearance = |x: &str| {
        format!(
            "{}c = -reach(b, (-1, 0, 0)) - 100\ncheck(c >= 1, 'clearance %s mm is too small' % c, parts=[a, b], hint='move b')\n",
            b_at(x)
        )
    };
    let wall = |header: &str| {
        format!(
            "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3800, [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625{header}}}], height=2600, openings=[(1000, 900, 1500, 1250)])\n"
        )
    };
    let anchored = |door: &str, anchor: &str| {
        format!(
            "box('slab', (5000, 400, 200), at=(-500, -100, -200), grounded=True)\nbuildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 4000, [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625, 'header': 200}}], height=2600, openings=[({door}, 0, 900, 2100)]{anchor})\n"
        )
    };
    let anchor = ", anchor={'to': 'slab', 'fastener': 'M12'}";
    let hanger = ", 'hanger': 'SAE380'";
    let floor = |stud: &str, hanger: &str| {
        format!(
            "buildup('floor', (0, 0, 0), (1, 0, 0), (0, 1, 0), 3000, [{{'name': 'joists', 'thickness': 200, 'material': 'C24', 'spacing': 625, 'stud': {stud}{hanger}}}], height=3000, openings=[(1000, 1000, 900, 900)])\n"
        )
    };
    for (what, before, after, expected) in [
        (
            "dowels deleted",
            dowels.clone(),
            with(""),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        (
            "dowels, parts put together",
            dowels.clone(),
            near(&dowels),
            vec![(Removed, "")],
        ),
        (
            "dowels of other parts instead",
            dowels.clone(),
            with(
                "c = box('c', (100, 100, 100), at=(0, 100, 0), grounded=True)\ndowels(a, c, margin=20)\n",
            ),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        (
            "one of two dowels deleted",
            with("dowels(a, b, margin=20)\ndowels(a, b, margin=20)\n"),
            dowels.clone(),
            vec![(NotComparable, "called 1x for these parts, not 2x")],
        ),
        // The call makes one check less once the row fits.
        (
            "row put back",
            shifted.clone(),
            shifted.replace("offset=30", "offset=0"),
            vec![(Removed, "")],
        ),
        (
            "row deleted",
            shifted.clone(),
            near(PARTS),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        ("dowels added", with(""), dowels.clone(), vec![(Added, "")]),
        (
            "part and dowels gone",
            dowels.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            vec![(Removed, "")],
        ),
        (
            "check deleted",
            own.clone(),
            with(""),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        ("check held", own.clone(), near(&own), vec![(Removed, "")]),
        (
            "check deleted, another one of the parts holds",
            with(&format!("{gap}{high}")),
            with(high),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        (
            "another check deleted, this one holds",
            with(&format!("{gap}{high}")),
            near(&own),
            vec![(Removed, "")],
        ),
        // The number in the message loses its sign once the check holds (review run 1965).
        (
            "clearance made larger",
            clearance("100.5"),
            clearance("103"),
            vec![(Removed, "")],
        ),
        (
            "overlap made a clearance",
            clearance("98"),
            clearance("103"),
            vec![(Removed, "")],
        ),
        (
            "overlap put right, its check deleted",
            clearance("98"),
            b_at("103"),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        ("check added", with(""), own.clone(), vec![(Added, "")]),
        (
            "connector deleted",
            hung.clone(),
            HUNG.to_owned(),
            vec![(
                NotComparable,
                "connector() does not make this check for these parts",
            )],
        ),
        (
            "joist made to fit the connector",
            hung.clone(),
            hung.replace("3000, 120,", "3000, 60,"),
            vec![(Removed, "")],
        ),
        (
            "header given its depth",
            wall(""),
            wall(", 'header': 200"),
            vec![(Removed, "")],
        ),
        // The plate stays, only nothing looks at its anchors (review run 1966).
        (
            "anchor of a short plate deleted",
            anchored("200", anchor),
            anchored("200", ""),
            vec![(
                NotComparable,
                "buildup() does not make this check for these parts",
            )],
        ),
        (
            "plate made long enough for its anchors",
            anchored("200", anchor),
            anchored("600", anchor),
            vec![(Removed, "")],
        ),
        (
            "hangers of joists too wide for them deleted",
            floor("120", hanger),
            floor("120", ""),
            vec![
                (
                    NotComparable,
                    "buildup() does not make this check for these parts"
                );
                6
            ],
        ),
        // Nothing is known of what these fit, so nothing compares it (review run 1972).
        (
            "hangers of joists too wide for them called an unknown name",
            floor("120", hanger),
            floor("120", ", 'hanger': 'XYZ100'"),
            vec![
                (
                    NotComparable,
                    "buildup() does not make this check for these parts"
                );
                6
            ],
        ),
        (
            "connector of a joist too wide for it called an unknown name",
            hung.clone(),
            format!(
                "{HUNG}connector(joist, header, 'XYZ100', ratings=connector_ratings({{'XYZ100': connector_rating(load_n=5000, basis='characteristic', source='own')}}))\n"
            ),
            vec![(
                NotComparable,
                "connector() does not make this check for these parts",
            )],
        ),
        (
            "joists made to fit their hangers",
            floor("120", hanger),
            floor("60", hanger),
            vec![(Removed, ""); 6],
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), expected.len(), "{what}: {changes:#?}");
        for ((told, _, is), (change, says)) in rows.iter().zip(expected) {
            assert_eq!(*told, change, "{what}: {rows:?}");
            assert!(is.contains(says), "{what}: {rows:?}");
        }
    }

    // Called otherwise, the parts are the same ones.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    for (after, change) in [(near(&dowels), Removed), (with(""), NotComparable)] {
        let after = report(&after.replace("box('b'", "box('c'"));
        let changes = ReportChanges::between(&report(&dowels), &renames, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1968: `buildup()` looks for a board too narrow, or a joint with
/// nothing under it, only in a layer with "sheet": deleting that read as one that
/// put it right.
#[test]
fn a_board_no_longer_looked_at_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const NARROW: &str = "narrower than 200 mm beside an opening";
    const END: &str = "ends in a board narrower than 200 mm";
    const JOINTS: &str = "nothing under the joints";
    let buildup = |name: &str, up: &str, length: &str, layers: &[&str], rest: &str| {
        let layers = layers.join(", ");
        format!("buildup('{name}', (0, 0, 0), (1, 0, 0), {up}, {length}, [{layers}]{rest})\n")
    };
    let osb =
        |sheet: &str| format!("{{'name': 'osb', 'thickness': 18, 'material': 'OSB 3'{sheet}}}");
    let framed = |spacing: &str| {
        format!("{{'name': 'frame', 'thickness': 200, 'material': 'C24', 'spacing': {spacing}}}")
    };
    let sheet = ", 'sheet': (1250, 2600)";
    let named = |name: &str, length: &str, sheet: &str, opening: &str| {
        let rest = format!(", height=2600, openings=[{opening}]");
        buildup(name, "(0, 0, 1)", length, &[&osb(sheet)], &rest)
    };
    let wall = |length: &str, sheet: &str, opening: &str| named("wall", length, sheet, opening);
    let left = "(100, 900, 900, 1000)";
    let right = "(1600, 900, 900, 1000)";
    let end = |length: &str, sheet: &str| {
        let layers = [framed("1250"), osb(sheet)];
        let layers = layers.each_ref().map(String::as_str);
        buildup("wall", "(0, 0, 1)", length, &layers, ", height=2600")
    };
    let floor = |layers: &[String]| {
        let layers: Vec<&str> = layers.iter().map(String::as_str).collect();
        buildup("floor", "(0, 1, 0)", "2500", &layers, ", height=3000")
    };
    let laid = |sheet: &str| floor(&[framed("625"), osb(sheet)]);
    let not_laid = "gives no \"sheet\", so buildup() lays no sheets there";
    for (what, before, after, says, change) in [
        (
            "the narrow board stays",
            wall("1200", sheet, left),
            wall("1200", "", left),
            NARROW,
            NotComparable,
        ),
        (
            "the opening moved",
            wall("1200", sheet, left),
            wall("1200", sheet, "(300, 900, 700, 1000)"),
            NARROW,
            Removed,
        ),
        (
            "the narrow board stays under another number",
            wall("2600", sheet, right),
            wall("2600", "", right),
            NARROW,
            NotComparable,
        ),
        (
            "\"sheet\" given",
            wall("1200", "", left),
            wall("1200", sheet, left),
            NARROW,
            Added,
        ),
        (
            "no boards laid at the end",
            end("1300", sheet),
            end("1300", ""),
            END,
            NotComparable,
        ),
        (
            "a longer wall",
            end("1300", sheet),
            end("1500", sheet),
            END,
            Removed,
        ),
        (
            "no joints laid on the joists",
            laid(", 'sheet': (1250, 2500)"),
            laid(""),
            JOINTS,
            NotComparable,
        ),
        (
            "boards as long as the floor is wide",
            laid(", 'sheet': (1250, 2500)"),
            laid(", 'sheet': (1250, 3000)"),
            JOINTS,
            Removed,
        ),
        (
            "boards with tongue and groove",
            laid(", 'sheet': (1250, 2500)"),
            laid(", 'sheet': (1250, 2500), 'tongue_and_groove': True"),
            JOINTS,
            Removed,
        ),
        (
            "nothing on the joists",
            laid(", 'sheet': (1250, 2500)"),
            floor(&[framed("625")]),
            JOINTS,
            Removed,
        ),
    ] {
        let changes = between(&before, &after);
        let rows: Vec<_> = told(&changes, "program_condition_failed")
            .into_iter()
            .filter(|(_, was, is)| was.contains(says) || is.contains(says))
            .collect();
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{what}: {rows:?}");
        let unlooked = rows[0].2.contains(not_laid);
        assert_eq!(unlooked, change == NotComparable, "{what}: {rows:?}");
    }

    // The build-up called otherwise, its boards are the same ones.
    let renames: Renames = (1..=4)
        .map(|k| (format!("wall/osb {k}"), format!("panel/osb {k}")))
        .collect();
    let before = report(&wall("1200", sheet, left));
    for (sheet, opening, change) in [
        ("", left, NotComparable),
        (sheet, "(300, 900, 700, 1000)", Removed),
    ] {
        let after = report(&named("panel", "1200", sheet, opening));
        let changes = ReportChanges::between(&before, &renames, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1978: only the parts of an assembly are looked at for contact, so
/// a group made logical, or deleted, read as one whose parts were put together.
#[test]
fn a_group_no_longer_checked_for_contact_is_not_told_as_put_together() {
    use ChangeKind::{Changed, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (10, 10, 10), grounded=True)
b = box('b', (10, 10, 10), at=(210, 0, 0), grounded=True)
c = box('c', (10, 10, 10), at=(0, 10, 0), grounded=True)
";
    const NO_GROUP: &str = "not checked: no group() of kind=\"assembly\" holds all these parts";
    const LOGICAL: &str = "not checked: group \"g\" is kind=\"logical\"";
    let with = |lines: &str| format!("{PARTS}{lines}\n");
    let near = |source: &str| source.replace("(210,", "(10,");
    let without_c = |source: &str| source.replace(PARTS.lines().nth(2).unwrap(), "");
    let pair = with("group('g', [a, b])");
    let logical = with("group('g', [a, b], kind='logical')");
    let three = with("group('g', [a, b, c])");
    let nested = with("g = group('g', [a, b])\ngroup('all', [g, c])");
    let (ab, abc) = (&["a", "b"][..], &["a", "b", "c"][..]);
    for (what, before, after, parts, change, says) in [
        (
            "made logical",
            &pair,
            logical.clone(),
            ab,
            NotComparable,
            LOGICAL,
        ),
        ("deleted", &pair, with(""), ab, NotComparable, NO_GROUP),
        ("put together", &pair, near(&pair), ab, Removed, ""),
        (
            "put together, no longer checked",
            &pair,
            near(&logical),
            ab,
            NotComparable,
            LOGICAL,
        ),
        (
            "put in separate groups",
            &pair,
            with("group('g', [a])\ngroup('h', [b])"),
            ab,
            NotComparable,
            NO_GROUP,
        ),
        (
            "the part apart left out",
            &three,
            with("group('g', [a, c])"),
            abc,
            NotComparable,
            NO_GROUP,
        ),
        (
            "called otherwise",
            &pair,
            pair.replace("'g'", "'h'"),
            ab,
            Changed,
            "group h has",
        ),
        (
            "called otherwise, put together",
            &pair,
            near(&pair.replace("'g'", "'h'")),
            ab,
            Removed,
            "",
        ),
        (
            "joined by a part between them",
            &pair,
            with("d = box('d', (200, 10, 10), at=(10, 0, 0))\ngroup('g', [a, b, d])"),
            ab,
            Removed,
            "",
        ),
        (
            "given a part, still apart",
            &pair,
            three.clone(),
            ab,
            NotComparable,
            "group g has 2 disconnected",
        ),
        (
            "made logical in an assembly that is apart",
            &nested,
            nested.replace("[a, b]", "[a, b], kind='logical'"),
            ab,
            NotComparable,
            "group all has 2 disconnected",
        ),
        (
            "a part gone",
            &pair,
            PARTS.lines().next().unwrap().to_owned(),
            ab,
            Removed,
            "",
        ),
        // Review run 1979: the parts left are as far apart as they were.
        (
            "a part gone, made logical",
            &three,
            without_c(&logical),
            abc,
            NotComparable,
            LOGICAL,
        ),
        (
            "a part gone, deleted",
            &three,
            without_c(&with("")),
            abc,
            NotComparable,
            NO_GROUP,
        ),
        (
            "a part gone, still apart",
            &three,
            without_c(&pair),
            abc,
            NotComparable,
            "group g has 2 disconnected",
        ),
        (
            "a part gone, put together",
            &three,
            near(&without_c(&pair)),
            abc,
            Removed,
            "",
        ),
        (
            "the part apart gone, deleted",
            &three,
            with("").replace(PARTS.lines().nth(1).unwrap(), ""),
            abc,
            Removed,
            "",
        ),
    ] {
        let changes = between(before, &after);
        let rows: Vec<_> = (changes.issues.iter())
            .filter(|row| row.about == "disconnected_group" && row.parts == parts)
            .collect();
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        assert_eq!(rows[0].change, change, "{what}: {rows:#?}");
        let after = rows[0].after.as_ref().map(|after| after.as_str().unwrap());
        assert_eq!(after.is_none(), says.is_empty(), "{what}: {rows:#?}");
        assert!(after.unwrap_or("").contains(says), "{what}: {rows:#?}");
    }

    // Whether the parts left touch was not known, and is not looked at any more.
    let solids = "a = extrude('a', profile=[(0, 0), (100, 0), (0, 100)], distance=20)
b = box('b', (20, 20, 20), at=(70, 70, 0))
";
    let changes = between(
        &format!("{solids}c = box('c', (10, 10, 10), at=(0, 0, 20))\ngroup('g', [a, b, c])"),
        solids,
    );
    let rows = told(&changes, "group_contact_unverified");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:?}");

    // The gap was there before the edit had it looked at.
    for (before, says) in [(&logical, LOGICAL), (&with(""), NO_GROUP)] {
        let changes = between(before, &pair);
        let rows = told(&changes, "disconnected_group");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:?}");
        assert!(rows[0].1.contains(says), "{rows:?}");
    }

    // Called otherwise, the parts are the same ones.
    let renames = Renames::from([("b".to_owned(), "e".to_owned())]);
    for (after, change) in [(near(&pair), Removed), (logical.clone(), NotComparable)] {
        let after = report(&after.replace("box('b'", "box('e'"));
        let changes = ReportChanges::between(&report(&pair), &renames, &after);
        let rows = told(&changes, "disconnected_group");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1993: a part an edit only declared grounded, or an overlap it only
/// allowed, read as put right.
#[test]
fn a_problem_only_declared_as_meant_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    let one = "a = box('a', (100, 100, 100), grounded=True)\n";
    let hung =
        |at: &str, more: &str| format!("{one}b = box('b', (100, 100, 100), at=({at}){more})\n");
    let hang = hung("500, 0, 500", "");
    let on_b = "c = box('c', (100, 100, 100), at=(500, 0, 600))\n";
    let low = hang.replace("grounded=True", "at=(0, 0, 50), grounded=True");
    let clash = |x: f64, more: &str| {
        format!(
            "{one}b = box('b', (100, 100, 100), at=({x}, 0, 0), grounded=True)
alternatives(['x', 'y'])
production(tags=['x'])
{more}"
        )
    };
    let glue = |from: f64| {
        format!("joint(a, b, kind='glue', name='glue', volume=(({from}, 0, 0), (100, 100, 100)))\n")
    };
    let tagged = |source: &str| {
        source
            .replace("100), grounded", "100), tags=['x'], grounded")
            .replace("0, 0), grounded", "0, 0), tags=['y'], grounded")
    };
    let (floating, collision) = ("floating_part", "collision");
    let held = "b touches no other part and is held only because it is declared grounded";
    let by_glue = "a and b overlap by 10 mm; the volume of the joint \"glue\" allows it";
    for (kind, what, bad, silent, says) in [
        (
            floating,
            "declared grounded",
            hang.clone(),
            hung("500, 0, 500", ", grounded=True"),
            Some(held),
        ),
        (
            floating,
            "moved in the air and declared grounded",
            hang.clone(),
            hung("700, 0, 500", ", grounded=True"),
            Some(held),
        ),
        (
            floating,
            "in a group declared grounded",
            format!("{hang}group('g', [b])\n"),
            format!("{hang}group('g', [b], grounded=True)\n"),
            Some(held),
        ),
        (
            floating,
            "over a floor declared under it",
            hang.clone(),
            format!("{hang}floor(500)\n"),
            Some(
                "b touches no other part and is held only because the floor is declared at z = 500 mm, where it stands",
            ),
        ),
        (
            floating,
            "nothing stands",
            low.clone(),
            low.replace(", grounded=True", ""),
            Some(
                "not checked: no part is grounded or stands on z = 0, so nothing looks for parts that float",
            ),
        ),
        (
            floating,
            "set on a",
            hang.clone(),
            hung("0, 0, 100", ""),
            None,
        ),
        (
            floating,
            "set on a and declared grounded",
            hang.clone(),
            hung("0, 0, 100", ", grounded=True"),
            None,
        ),
        (
            floating,
            "set on the floor and declared grounded",
            hang.clone(),
            hung("500, 0, 0", ", grounded=True"),
            None,
        ),
        (
            floating,
            "on a new part that is grounded",
            hang.clone(),
            format!("{hang}box('d', (100, 100, 100), at=(500, 0, 400), grounded=True)\n"),
            None,
        ),
        (
            collision,
            "in the volume of a joint",
            clash(90.0, ""),
            clash(90.0, &glue(90.0)),
            Some(by_glue),
        ),
        (
            collision,
            "in the wider volume of the joint",
            clash(90.0, &glue(95.0)),
            clash(90.0, &glue(90.0)),
            Some(by_glue),
        ),
        (
            collision,
            "alternatives",
            clash(90.0, ""),
            tagged(&clash(90.0, "")),
            Some("a and b overlap by 10 mm; alternatives() allows it: only one of them is made"),
        ),
        (
            collision,
            "moved into the volume of the joint",
            clash(80.0, &glue(90.0)),
            clash(90.0, &glue(90.0)),
            None,
        ),
        (
            collision,
            "moved apart, with a joint",
            clash(90.0, ""),
            clash(100.0, &glue(90.0)),
            None,
        ),
        (
            "param_out_of_range",
            "a wider range",
            format!("{one}param('x', 5, min=10)\nparam('y', 5, min=10)\n"),
            format!("{one}param('x', 5, min=1)\nparam('y', 5, min=10)\n"),
            Some("param x is 5; its range is [1, inf]"),
        ),
        (
            "param_out_of_range",
            "another value",
            format!("{one}param('x', 5, min=10)\n"),
            format!("{one}param('x', 12, min=1)\n"),
            None,
        ),
    ] {
        for (before, after, side) in [(&bad, &silent, 1), (&silent, &bad, 0)] {
            let changes = between(before, after);
            let rows = told(&changes, kind);
            assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
            let (change, was, is) = &rows[0];
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            assert_eq!(*change, expected, "{what}: {rows:#?}");
            let other = if side == 1 { is } else { was };
            assert_eq!(other, says.unwrap_or_default(), "{what}: {rows:#?}");
        }
    }

    // What stands on a part only declared grounded is held by that alone.
    let changes = between(
        &format!("{hang}{on_b}"),
        &(hung("500, 0, 500", ", grounded=True") + on_b),
    );
    assert_eq!(
        of(&changes.issues, &["c"]).after,
        Some(json!("c is held only because b is declared grounded"))
    );

    // The part is called otherwise after the edit, or before it.
    let renames = Renames::from([("b".to_owned(), "z".to_owned())]);
    let renamed = |source: &str| source.replace("box('b'", "box('z'");
    let grounded = hung("500, 0, 500", ", grounded=True");
    let (crossing, glued) = (clash(90.0, ""), clash(90.0, &glue(90.0)));
    for (kind, before, after) in [
        (floating, &hang, &grounded),
        (floating, &grounded, &hang),
        (collision, &crossing, &glued),
        (collision, &glued, &crossing),
    ] {
        let changes = ReportChanges::between(&report(before), &renames, &report(&renamed(after)));
        let rows = told(&changes, kind);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }

    // Of solids that are not their boxes nothing measures an overlap allowed.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(20, 20, 0), grounded=True)
";
    let through = ExactPair {
        common_volume_mm3: 8000.0,
        common_thickness_mm: 20.0,
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    let glued = format!(
        "{corner}joint(t, c, kind='glue', name='glue', volume=((20, 20, 0), (40, 40, 20)))\n"
    );
    let [before, after] = [corner, &glued].map(|source| measured(source, &[("t", "c", through)]));
    let rows = told(
        &ReportChanges::between(&before, &Renames::new(), &after),
        collision,
    );
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    assert_eq!(
        rows[0].2,
        "not checked: whether c and t still overlap; the volume of the joint \"glue\" allows it"
    );
}

/// The travel of a motion widened over its position does not put that right.
#[test]
fn a_position_only_its_wider_travel_takes_is_not_told_as_put_right() {
    let side = |position: f64, to: f64| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(100, 0, 0))
joint(a, b, kind='motion', name='slide', motion=slide((1, 0, 0), 0, {to}), position={position})
"
        )
    };
    let rows = |before: &str, after: &str| told(&between(before, after), "joint_out_of_range");
    let widened = rows(&side(80.0, 50.0), &side(80.0, 90.0));
    assert_eq!(widened.len(), 1);
    assert_eq!(widened[0].0, ChangeKind::NotComparable, "{widened:#?}");
    assert_eq!(
        widened[0].2,
        "joint slide position is 80; its range is [0, 90]"
    );
    let moved = rows(&side(80.0, 50.0), &side(40.0, 90.0));
    assert_eq!(moved[0].0, ChangeKind::Removed, "{moved:#?}");
}

/// Review run 1997: a failing condition whose face an edit took from the part is
/// measured by nothing, and read as one put right.
#[test]
fn a_condition_that_can_no_longer_be_measured_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const FAILED: &str = "expectation_failed";
    const UNMEASURABLE: &str = "expectation_unmeasurable";
    let boxed = "a = box('a', (100, 100, 100), grounded=True)\n";
    let drawn = "a = extrude('a', profile=[(0, 0), (100, 0), (100, 100), (0, 100)], distance=100, grounded=True)\n";
    let with = |a: &str, x: i32, conditions: &str| {
        format!("{a}b = box('b', (100, 100, 100), at=({x}, 0, 100))\n{conditions}")
    };
    let flush = "expect_flush(b, a, 'x+', name='flush')\n";
    let other = "expect_contact(b, a)\n";
    let failing = with(boxed, 3, flush);
    let unmeasured = with(drawn, 3, flush);
    let subjects = |source: &str| -> Vec<(&'static str, Option<String>)> {
        (report(source).issues.iter())
            .filter(|issue| issue.kind.starts_with("expectation"))
            .map(|issue| (issue.kind, issue.subject.clone()))
            .collect()
    };
    let named = Some("flush".to_owned());
    assert_eq!(subjects(&failing), [(FAILED, named.clone())]);
    assert_eq!(subjects(&unmeasured), [(UNMEASURABLE, named)]);

    let no_face = "not checked: flush: a measure names a part or face the model does not have";
    let deleted = "not checked: the condition \"flush\" is not stated";
    let mut wrong = Vec::new();
    for (what, kind, before, after, change, side) in [
        (
            "face gone",
            FAILED,
            failing.clone(),
            unmeasured.clone(),
            NotComparable,
            [None, Some(no_face)],
        ),
        (
            "face gone, told as an error",
            UNMEASURABLE,
            failing.clone(),
            unmeasured.clone(),
            Added,
            [Some(""), None],
        ),
        (
            "face there again",
            FAILED,
            unmeasured.clone(),
            failing.clone(),
            NotComparable,
            [Some(no_face), None],
        ),
        (
            "face there again, no longer an error",
            UNMEASURABLE,
            unmeasured.clone(),
            failing.clone(),
            Removed,
            [None, Some("")],
        ),
        (
            "put right",
            FAILED,
            failing.clone(),
            with(boxed, 0, flush),
            Removed,
            [None, Some("")],
        ),
        (
            "another face named",
            UNMEASURABLE,
            unmeasured.clone(),
            with(drawn, 0, &flush.replace("x+", "segment2")),
            Removed,
            [None, Some("")],
        ),
        (
            "another face named, no name given",
            UNMEASURABLE,
            unmeasured.replace(", name='flush'", ""),
            with(drawn, 0, "expect_flush(b, a, 'segment2')\n"),
            Removed,
            [None, Some("")],
        ),
        (
            "deleted",
            UNMEASURABLE,
            unmeasured.clone(),
            with(drawn, 3, ""),
            NotComparable,
            [None, Some(deleted)],
        ),
        (
            "deleted, another one stays",
            UNMEASURABLE,
            with(drawn, 3, &format!("{flush}{other}")),
            with(drawn, 3, other),
            NotComparable,
            [None, Some(deleted)],
        ),
        (
            "stated",
            UNMEASURABLE,
            with(drawn, 3, ""),
            unmeasured.clone(),
            Added,
            [Some(""), None],
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, kind);
        let as_told = matches!(&rows[..], [(told, was, is)] if *told == change
            && side[0].is_none_or(|side| was == side) && side[1].is_none_or(|side| is == side));
        if !as_told {
            wrong.push((what, rows));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The name such a condition is given holds those of its parts.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let unnamed = |source: &str| source.replace(", name='flush'", "");
    let after = unnamed(&unmeasured).replace("box('b'", "box('c'");
    let changes = ReportChanges::between(&report(&unnamed(&failing)), &renames, &report(&after));
    let rows = told(&changes, FAILED);
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    assert!(
        rows[0].2.contains("face the model does not have"),
        "{rows:#?}"
    );
}

/// Review run 1999: a piece that fitted no stock read as put right by an edit that
/// only deleted the `stock()`.
#[test]
fn a_piece_no_longer_laid_on_stock_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "cutting_unplaced";
    let bar = |stock: &str, length: i32, more: &str| {
        format!("{stock}box('b', ({length}, 60, 120), material='KVH', grounded=True{more})\n")
    };
    let kvh = "bar_stock('KVH', [6000], kerf=4)\n";
    let long = bar(kvh, 6500, "");
    let sheet = |stock: &str, attributes: &str| {
        format!("{stock}box('b', (2300, 1200, 15), material='OSB', grounded=True{attributes})\n")
    };
    let (grained, plain) = (
        "sheet_stock('OSB', [(2500, 1250)], grain=True)\n",
        "sheet_stock('OSB', [(2500, 1250)])\n",
    );
    let across = ", attributes={'grain': 'y'}";
    let laid = sheet(grained, across);
    let no_stock =
        "not checked: no stock() is declared for \"KVH\", so no cutting plan lays it out";
    let not_made = "not checked: the part is bought or left out of production(), so no cutting plan lays it out";
    let turns = "not checked: whether b fits without being turned on the sheet; nothing holds it one way round";
    let made = "production(tags=['made'])\nbox('x', (10, 10, 10), at=(0, 900, 0), grounded=True, tags=['made'])\n";
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        ("stock deleted", &long, bar("", 6500, ""), Some(no_stock)),
        (
            "stock deleted, and shorter",
            &long,
            bar("", 5500, ""),
            Some(no_stock),
        ),
        (
            "of a material without stock",
            &long,
            long.replace("material='KVH'", "material='C24'"),
            Some("not checked: no stock() is declared for \"C24\", so no cutting plan lays it out"),
        ),
        (
            "of no material",
            &long,
            long.replace("material='KVH', ", ""),
            Some("not checked: the part has no material, so no cutting plan lays it out"),
        ),
        (
            "left out of production",
            &long,
            format!("{made}{long}"),
            Some(not_made),
        ),
        (
            "bought",
            &long,
            bar(kvh, 6500, ", attributes={'designation': 'beam'}"),
            Some(not_made),
        ),
        (
            "longer stock",
            &long,
            bar(&kvh.replace("6000", "7000"), 6500, ""),
            None,
        ),
        ("shorter", &long, bar(kvh, 5500, ""), None),
        ("grain not kept", &laid, sheet(plain, across), Some(turns)),
        ("no grain", &laid, sheet(grained, ""), Some(turns)),
        (
            "grain the other way",
            &laid,
            sheet(grained, ", attributes={'grain': 'x'}"),
            None,
        ),
        (
            "larger sheets",
            &laid,
            sheet(&grained.replace("1250", "2400"), across),
            None,
        ),
    ] {
        // Asked to keep the grain, a piece fails by the edit; put on stock at last,
        // it may have been too long before.
        let back = says.filter(|says| *says != turns);
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, back, 0)] {
            let rows = told(&between(from, to), KIND);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part is called otherwise after the edit, or before it.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let called = |source: &str| report(&source.replace("box('b'", "box('c'"));
    for (before, after) in [
        (&long, bar("", 6500, "")),
        (&bar("", 6500, ""), long.clone()),
    ] {
        let changes = ReportChanges::between(&report(before), &renames, &called(&after));
        let rows = told(&changes, KIND);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }
    // A part that is gone is cut from nothing.
    let other = "box('x', (10, 10, 10), at=(0, 900, 0), grounded=True)\n";
    let gone = told(&between(&format!("{long}{other}"), other), KIND);
    assert_eq!(gone.len(), 1, "{gone:#?}");
    assert_eq!(gone[0].0, Removed, "{gone:#?}");
}

/// Review run 1999: so did a problem of the loads by an edit that only deleted
/// what declared them.
#[test]
fn a_load_no_longer_declared_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    let path = "load_path(only=['frame'], carriers=['pad'])\n";
    let weight = "self_weight(['frame', 'steel'])\n";
    let point = "area_load('point', kind='imposed', kn_m2=2, on=['pad'], source='test')\n";
    let beam = "material_weight('steel', kg_m3=7850, source='test')
timber_design({'C24': 'C24'})
box('post a', (100, 100, 2000), material='C24', grounded=True)
box('post b', (100, 100, 2000), at=(3900, 0, 0), material='C24', grounded=True)
box('beam', (4000, 100, 160), at=(0, 0, 2000), material='C24', tags=['frame'])
";
    let block =
        "box('block', (100, 637, 1000), at=(1950, 0, 1000), material='steel', tags=['steel'])\n";
    let hung = format!("{path}{weight}{beam}{block}");
    let edge = "box('pad', (300, 40, 50), at=(1800, 20, 2160), material='C24', tags=['pad'])\n";
    let on_edge = format!("{path}{weight}{point}{beam}{edge}");
    // Braced by a batten from a block smaller than it is deep.
    let small = format!(
        "{path}{point}timber_design({{'GL24h': 'GL24h'}})
box('post a', (100, 80, 2000), material='GL24h', grounded=True)
box('post b', (100, 80, 2000), at=(5800, 0, 0), material='GL24h', grounded=True)
box('beam', (5900, 80, 400), at=(0, 0, 2000), material='GL24h', tags=['frame'])
box('pad', (300, 80, 50), at=(2800, 0, 2400), material='GL24h', tags=['pad'])
box('wall', (50, 10, 10), at=(500, 1000, 2390), material='GL24h', grounded=True)
box('batten', (50, 1100, 50), at=(500, 0, 2400), material='GL24h')
joint('batten', 'wall', kind='screw')
joint('batten', 'beam', kind='screw')
box('stand', (5900, 600, 2390), at=(0, 800, 0), material='GL24h', grounded=True)
joint('wall', 'stand', kind='screw')
"
    );
    let no_path = "not checked: no load_path() is declared, so no loads are calculated";
    let mut wrong = Vec::new();
    for (what, kind, before, after, says, back) in [
        (
            "path deleted",
            "load_unassigned",
            &hung,
            hung.replace(path, ""),
            Some(no_path),
            Some(no_path),
        ),
        (
            "weight of the block deleted",
            "load_unassigned",
            &hung,
            hung.replace(", 'steel'])\nm", "])\nm"),
            Some("not checked: no self_weight() or area_load() loads block"),
            None,
        ),
        (
            "all weight deleted",
            "load_unassigned",
            &hung,
            hung.replace(weight, ""),
            Some("not checked: no self_weight() or area_load() loads block"),
            None,
        ),
        (
            "joined",
            "load_unassigned",
            &hung,
            format!("{hung}joint('block', 'beam', kind='screw')\n"),
            None,
            None,
        ),
        (
            "area load deleted",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace(point, ""),
            Some("not checked: the area load \"point\" is not stated"),
            None,
        ),
        (
            "path of the pad deleted",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace(path, ""),
            Some(no_path),
            Some(no_path),
        ),
        (
            "laid flat",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace("(300, 40, 50)", "(300, 80, 50)"),
            None,
            None,
        ),
        (
            "load put on a flat board",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace("on=['pad']", "on=['slab']")
                + "box('slab', (300, 100, 20), at=(500, 0, 2160), material='C24', tags=['slab'])\n",
            None,
            None,
        ),
        (
            "beam no member",
            "anchorage_small",
            &small,
            small.replace("only=['frame']", "only=['pad']"),
            Some("not checked: beam is in no load_path()"),
            None,
        ),
        (
            "a larger anchorage",
            "anchorage_small",
            &small,
            small
                .replace(
                    "(50, 10, 10), at=(500, 1000, 2390)",
                    "(50, 10, 800), at=(500, 1000, 1600)",
                )
                .replace("(5900, 600, 2390)", "(5900, 600, 1600)"),
            None,
            None,
        ),
    ] {
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, back, 0)] {
            let rows = told(&between(from, to), kind);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part is called otherwise after the edit.
    let renames = Renames::from([("block".to_owned(), "crate".to_owned())]);
    let called = |source: &str| report(&source.replace("box('block'", "box('crate'"));
    let unloaded = hung.replace(weight, "self_weight(['frame'])\n");
    let joined = format!("{hung}joint('crate', 'beam', kind='screw')\n");
    for (after, change) in [(&unloaded, NotComparable), (&joined, Removed)] {
        let changes = ReportChanges::between(&report(&hung), &renames, &called(after));
        let rows = told(&changes, "load_unassigned");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }

    // `run` of these tests leaves out every weight not counted.
    let light = format!(
        "{path}{point}{beam}box('pad', (300, 100, 50), at=(1800, 0, 2160), material='C24', tags=['pad'])\n"
    );
    let direct = |source: &str| {
        ketchup_program::run("changes.star", source, &BTreeMap::new())
            .unwrap()
            .1
    };
    let left_out = "not checked: weight_left_out() leaves out the own weight of beam";
    for (after, change, says) in [
        (
            format!("{light}weight_left_out(['frame', 'pad'], reason='test')\n"),
            NotComparable,
            left_out,
        ),
        (
            format!("{light}self_weight(['frame', 'pad'])\n"),
            Removed,
            "",
        ),
        (light.replace(path, ""), NotComparable, no_path),
    ] {
        let changes = ReportChanges::between(&direct(&light), &Renames::new(), &direct(&after));
        let rows = told(&changes, "own_weight_uncounted");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!((rows[0].0, rows[0].2.as_str()), (change, says), "{rows:#?}");
    }
}

/// Review run 2001: a motion condition that could not be checked read as put right
/// by an edit that only deleted it.
#[test]
fn a_motion_condition_no_longer_stated_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "motion_condition_invalid";
    let parts = "a = box('a', (10, 10, 10), grounded=True)
b = box('b', (10, 10, 10), at=(50, 0, 0))
joint(a, b, kind='motion', name='travel', motion=slide((1, 0, 0), 0, 100))
";
    let with = |conditions: &str| format!("{parts}{conditions}");
    let far = with("expect_motion('travel', end=120)\n");
    let beyond = with("expect_motion('travel', start=110, end=120)\n");
    let apart = with("expect_motion('travel', end=120, clearance=5, name='apart')\n");
    let swing = with("expect_motion('swing')\n");
    let whole = "expect_motion('travel')\n";
    let uncovered = "not checked: no expect_motion() covers motion travel";
    let deleted = "not checked: the motion condition \"swing runs clear\" is not stated";
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        ("deleted", &far, with(""), Some(uncovered)),
        (
            "deleted, all of it beyond the limits",
            &beyond,
            with(""),
            Some(uncovered),
        ),
        (
            "end put right",
            &far,
            with("expect_motion('travel', end=100)\n"),
            None,
        ),
        (
            "put inside the limits",
            &beyond,
            with("expect_motion('travel', start=10, end=20)\n"),
            None,
        ),
        (
            "limits widened",
            &far,
            far.replace("0, 100)", "0, 150)"),
            None,
        ),
        (
            "end put right under another name",
            &far,
            with("expect_motion('travel', name='way')\n"),
            None,
        ),
        (
            "only half of the travel left",
            &far,
            with("expect_motion('travel', end=50)\n"),
            Some("not checked: expect_motion() does not cover motion travel from 0 to 100 mm"),
        ),
        (
            "deleted, another one covers as much",
            &with(&format!(
                "{whole}expect_motion('travel', end=120, name='far')\n"
            )),
            with(whole),
            None,
        ),
        (
            "deleted, another one asks for less",
            &format!("{apart}{whole}"),
            with(whole),
            Some("not checked: expect_motion() asks for 0 mm between a and b, not 5 mm"),
        ),
        (
            "motion called otherwise",
            &far,
            far.replace("name='travel'", "name='way'"),
            Some("not checked: no expect_motion() covers motion way"),
        ),
        (
            "nothing moves",
            &far,
            parts
                .lines()
                .take(2)
                .map(|line| format!("{line}\n"))
                .collect(),
            None,
        ),
        ("no such motion, deleted", &swing, with(""), Some(deleted)),
        (
            "no such motion, deleted, another one stays",
            &format!("{swing}{whole}"),
            with(whole),
            Some(deleted),
        ),
        ("motion named right", &swing, with(whole), None),
        (
            "motion called as the condition says",
            &swing,
            swing.replace("name='travel'", "name='swing'"),
            None,
        ),
    ] {
        // One the edit states came with it.
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, None, 0)] {
            // The motion called otherwise leaves a condition that names none.
            let rows: Vec<_> = (told(&between(from, to), KIND).into_iter())
                .filter(|(_, was, is)| {
                    if side == 1 {
                        !was.is_empty()
                    } else {
                        !is.is_empty()
                    }
                })
                .collect();
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part that moves is called otherwise after the edit.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let called = |source: &str| report(&source.replace("box('b'", "box('c'"));
    for (after, change) in [(with(""), NotComparable), (with(whole), Removed)] {
        let changes = ReportChanges::between(&report(&far), &renames, &called(&after));
        let rows = told(&changes, KIND);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }
    // Still wrong alike, it did not change.
    let changes = ReportChanges::between(&report(&far), &renames, &called(&far));
    assert_eq!(told(&changes, KIND).len(), 0, "{changes:#?}");
}

/// Review run 2003: loads that no member was checked with read as put right by an
/// edit that only deleted what declared them.
#[test]
fn a_load_check_no_longer_asked_for_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const OPEN: &str = "loads_unverified";
    const TAG: &str = "load_tag_unused";
    let beam = "box('beam', (1000, 100, 100), material='C24', grounded=True, tags=['frame'])\n";
    let other = "box('x', (10, 10, 10), at=(0, 900, 0), grounded=True)\n";
    let deck = "box('deck', (1000, 200, 20), at=(0, 0, 100), material='OSB', tags=['deck'])\n";
    let path = "load_path(only=['frame'], carriers=['deck'])\n";
    let partly_path = "load_path(only=['frame', 'jiost'], carriers=['deck'])\n";
    let weight = "self_weight(['frame'])\n";
    let design = "timber_design({'C24': 'C24'})\n";
    let snow =
        |on: &str| format!("area_load('snow', kind='snow', kn_m2=1, on=[{on}], source='test')\n");
    let model = |calls: &[&str]| calls.concat() + beam + deck + other;
    let on_deck = snow("'deck'");
    let (misspelled, partly) = (snow("'dekc'"), snow("'deck', 'rof'"));
    let weighed = model(&[weight]);
    let mut wrong = Vec::new();
    for (what, kind, before, after, says) in [
        (
            "weight deleted",
            OPEN,
            &weighed,
            model(&[]),
            Some("not checked: self_weight() is not declared"),
        ),
        (
            "area load deleted",
            OPEN,
            &model(&[&on_deck]),
            model(&[]),
            Some("not checked: area_load(\"snow\") is not declared"),
        ),
        (
            "strength classes deleted",
            OPEN,
            &model(&[design]),
            model(&[]),
            Some("not checked: timber_design() is not declared"),
        ),
        (
            "all deleted",
            OPEN,
            &model(&[weight, &on_deck, design]),
            model(&[]),
            Some(
                "not checked: area_load(\"snow\"), self_weight(), timber_design() are not declared",
            ),
        ),
        (
            "path added, the snow deleted",
            OPEN,
            &model(&[weight, &on_deck]),
            model(&[path, weight]),
            Some("not checked: area_load(\"snow\") is not declared"),
        ),
        (
            "load on no part deleted",
            OPEN,
            &model(&[path, weight, &misspelled]),
            model(&[path, weight]),
            Some("not checked: area_load(\"snow\") is not declared"),
        ),
        (
            "load with a tag no part carries deleted",
            TAG,
            &model(&[path, weight, &partly]),
            model(&[path, weight]),
            Some("not checked: area_load(\"snow\") is not declared"),
        ),
        (
            "load path with a tag no part carries deleted",
            TAG,
            &model(&[partly_path, weight]),
            model(&[weight]),
            Some("not checked: load_path() is not declared"),
        ),
        (
            "tag of the load path put right",
            TAG,
            &model(&[partly_path, weight]),
            model(&[path, weight]),
            None,
        ),
        ("path added", OPEN, &weighed, model(&[path, weight]), None),
        (
            "path added, the snow called otherwise",
            OPEN,
            &model(&[&on_deck]),
            model(&[
                path,
                weight,
                &on_deck.replace("'snow', kind", "'snow load', kind"),
            ]),
            None,
        ),
        (
            "tag put right",
            OPEN,
            &model(&[path, weight, &misspelled]),
            model(&[path, weight, &on_deck]),
            None,
        ),
        // It loads what it did, and now says so.
        (
            "tag no part carries left out",
            TAG,
            &model(&[path, weight, &partly]),
            model(&[path, weight, &on_deck]),
            None,
        ),
        // Nothing is left to check.
        (
            "deleted with its parts",
            OPEN,
            &weighed,
            deck.to_owned() + other,
            None,
        ),
    ] {
        // One the edit declares came with it.
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, None, 0)] {
            let rows = told(&between(from, to), kind);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part is called otherwise after the edit.
    let renames = Renames::from([("beam".to_owned(), "joist".to_owned())]);
    let called = |source: &str| report(&source.replace("box('beam'", "box('joist'"));
    for (after, change) in [
        (model(&[]), NotComparable),
        (model(&[path, weight]), Removed),
    ] {
        let changes = ReportChanges::between(&report(&weighed), &renames, &called(&after));
        let rows = told(&changes, OPEN);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }
}

/// Found with review run 2003: so did a thermal check left open, and parts counted
/// more than once.
#[test]
fn an_open_thermal_check_or_alternatives_no_longer_stated_are_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    let block = "site('SK')\nbox('block', (100, 100, 100), grounded=True)\n";
    let wall = "thermal_check('S', element='wall', layers=[{'name': 'masonry', 'thickness': 240, 'mu': 10}], theta_i=20, theta_e=-15)\n";
    let open = format!("{block}{wall}");
    let rows = told(&between(&open, block), "thermal_not_verified");
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(
        (rows[0].0, rows[0].2.as_str()),
        (
            NotComparable,
            "not checked: the check thermal_check() \"S\" is not stated"
        ),
        "{rows:#?}"
    );
    let rows = told(&between(block, &open), "thermal_not_verified");
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, Added, "{rows:#?}");

    const KIND: &str = "production_counts_alternatives";
    let beam = |tag: &str| {
        format!("box('{tag}', (2000, 100, 200), material='KVH', grounded=True, tags=['{tag}'])\n")
    };
    let both = beam("simple") + &beam("detailed");
    let stated = format!("{both}alternatives(['simple', 'detailed'])\n");
    let one = "production(tags=['detailed'])\n";
    let unsaid = "not checked: no alternatives() names \"detailed\", \"simple\", so nothing looks whether they are counted more than once";
    let mut wrong = Vec::new();
    for (what, after, says) in [
        ("deleted", both.clone(), Some(unsaid)),
        ("one of them made", format!("{stated}{one}"), None),
        // Nothing is counted twice, said or not.
        ("deleted, one of them made", format!("{both}{one}"), None),
        (
            "one of them deleted",
            beam("simple") + "alternatives(['simple', 'detailed'])\n",
            None,
        ),
    ] {
        for (from, to, side) in [(&stated, &after, 1), (&after, &stated, 0)] {
            let rows = told(&between(from, to), KIND);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // A part of both is made once beside the one that is left.
    let shared = beam("shared").replace("['shared']", "['simple', 'detailed']");
    let rows = told(
        &between(&(stated.clone() + &shared), &(beam("detailed") + &shared)),
        KIND,
    );
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, Removed, "{rows:#?}");

    let renames = Renames::from([("simple".to_owned(), "plain".to_owned())]);
    let called = |source: &str| report(&source.replace("box('simple'", "box('plain'"));
    let changes = ReportChanges::between(&report(&stated), &renames, &called(&both));
    let rows = told(&changes, KIND);
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
}

/// Review run 2005: a declared brace or diaphragm that holds nothing read as put
/// right by an edit that only deleted it, and so did fasteners away from where
/// their parts touch by one that only no longer said where they are.
#[test]
fn bracing_no_longer_declared_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "declared_bracing_ignored";
    const STRAY: &str = "fastener_off_contact";
    let frame = "load_path(only=['frame'], carriers=['pad'])
area_load('point', kind='imposed', kn_m2=560, on=['pad'], source='test')
timber_design({'GL24h': 'GL24h'})
box('plinth', (100, 80, 10), at=(5800, 0, -10), material='GL24h', grounded=True)
box('post a', (100, 80, 2000), material='GL24h', grounded=True)
box('post b', (100, 80, 2000), at=(5800, 0, 0), material='GL24h', tags=['frame'])
box('beam', (5900, 80, 400), at=(0, 0, 2000), material='GL24h', tags=['frame'])
box('pad', (300, 80, 50), at=(2800, 0, 2400), material='GL24h', tags=['pad'])
box('wall', (5900, 100, 2400), at=(0, 1000, 0), material='GL24h', grounded=True)
";
    let lath = |x: i32, z: i32| {
        format!(
            "box('lath {x}', (50, 920, 50), at=({x}, 80, {z}), material='GL24h')
joint('lath {x}', 'beam', kind='screw')
"
        )
    };
    let tie = |x: i32| format!("joint('lath {x}', 'wall', kind='screw')\n");
    let brace = |held: &str, by: &str, edge: &str| {
        format!("brace(['{held}'], by=['{by}'], edge='{edge}')\n")
    };
    let top = brace("beam", "lath 300", "top");
    let laths = format!(
        "{frame}{}{}{}",
        lath(300, 2350),
        lath(2100, 2350),
        tie(2100)
    );
    let tied = format!("{laths}{}", tie(300));
    let low = format!("{frame}{}{}", lath(300, 2000), tie(300));
    let decks = format!(
        "{frame}box('end wall', (100, 1080, 2400), at=(6000, 0, 0), material='GL24h', grounded=True)
box('deck a', (2750, 920, 22), at=(0, 0, 2400), material='GL24h', tags=['deck'])
box('deck b', (2950, 920, 22), at=(3150, 0, 2400), material='GL24h', tags=['deck'])
joint('deck a', 'beam', kind='screw')
joint('deck b', 'beam', kind='screw')
"
    );
    let end = "joint('deck b', 'end wall', kind='screw')\n";
    let bridge =
        "box('deck tie', (700, 700, 22), at=(2600, 200, 2422), material='GL24h', tags=['deck'])
joint('deck tie', 'deck a', kind='screw')
joint('deck tie', 'deck b', kind='screw')
";
    let plane =
        |sheets: &str, anchor: &str| format!("diaphragm(['{sheets}'], anchored_to=['{anchor}'])\n");
    let whole = plane("deck", "end wall");
    let placed = |y: i32| {
        tied.replace(
            "joint('lath 300', 'beam', kind='screw')",
            &format!("joint('lath 300', 'beam', kind='screw', fasteners=[(325, {y}, 2375)])"),
        )
    };
    let not_held = Some("not checked: no brace() holds beam by lath 300");
    let mut wrong = Vec::new();
    for (what, kind, before, after, says) in [
        (
            "deleted",
            KIND,
            format!("{laths}{top}"),
            laths.clone(),
            not_held,
        ),
        (
            "anchored",
            KIND,
            format!("{laths}{top}"),
            format!("{tied}{top}"),
            None,
        ),
        // The geometry shows that it holds the edge.
        (
            "anchored and deleted",
            KIND,
            format!("{laths}{top}"),
            tied.clone(),
            None,
        ),
        (
            "another lath declared instead",
            KIND,
            format!("{laths}{top}"),
            format!("{laths}{}", brace("beam", "lath 2100", "top")),
            not_held,
        ),
        (
            "other edge deleted",
            KIND,
            format!("{low}{top}"),
            low.clone(),
            not_held,
        ),
        (
            "edge put right",
            KIND,
            format!("{low}{top}"),
            format!("{low}{}", brace("beam", "lath 300", "bottom")),
            None,
        ),
        (
            "both edges, the other one deleted",
            KIND,
            format!("{low}{top}{}", brace("beam", "lath 300", "bottom")),
            format!("{low}{}", brace("beam", "lath 300", "bottom")),
            not_held,
        ),
        (
            "by nothing, deleted",
            KIND,
            format!("{tied}{}", brace("beam", "lath 30", "top")),
            tied.clone(),
            Some("not checked: no brace() holds beam"),
        ),
        (
            "by nothing, put right",
            KIND,
            format!("{tied}{}", brace("beam", "lath 30", "top")),
            format!("{tied}{top}"),
            None,
        ),
        (
            "of nothing, deleted",
            KIND,
            format!("{tied}{}", brace("baem", "lath 300", "top")),
            tied.clone(),
            Some("not checked: no brace() is by lath 300"),
        ),
        // Its bracing is not used, so leaving it out is what the hint asks for.
        (
            "column left out",
            KIND,
            format!("{tied}{}", brace("post b", "lath 300", "top")),
            tied.clone(),
            None,
        ),
        (
            "no member, left out",
            KIND,
            format!("{tied}{}", brace("pad", "lath 300", "top")),
            tied.clone(),
            None,
        ),
        (
            "deleted with its lath",
            KIND,
            format!("{laths}{top}"),
            laths.replace(&lath(300, 2350), ""),
            None,
        ),
        (
            "diaphragm deleted",
            KIND,
            format!("{decks}{whole}"),
            decks.clone(),
            Some("not checked: no diaphragm() names deck a"),
        ),
        (
            "diaphragm anchored",
            KIND,
            format!("{decks}{whole}"),
            format!("{decks}{bridge}{end}{whole}"),
            None,
        ),
        (
            "sheet that reaches no anchor left out",
            KIND,
            format!("{decks}{end}{whole}"),
            format!("{decks}{end}{}", plane("deck b", "end wall")),
            Some("not checked: no diaphragm() names deck a"),
        ),
        (
            "sheet that reaches no anchor joined",
            KIND,
            format!("{decks}{end}{whole}"),
            format!("{decks}{end}{bridge}{whole}"),
            None,
        ),
        (
            "anchored to nothing, deleted",
            KIND,
            format!("{decks}{bridge}{end}{}", plane("deck", "end wal")),
            format!("{decks}{bridge}{end}"),
            Some("not checked: no diaphragm() names deck a"),
        ),
        (
            "anchored to nothing, put right",
            KIND,
            format!("{decks}{bridge}{end}{}", plane("deck", "end wal")),
            format!("{decks}{bridge}{end}{whole}"),
            None,
        ),
        (
            "of no sheet, deleted",
            KIND,
            format!("{decks}{end}{}", plane("dekc", "end wall")),
            format!("{decks}{end}"),
            Some("not checked: no diaphragm() is declared"),
        ),
        (
            "fasteners no longer placed",
            STRAY,
            placed(500),
            tied.clone(),
            Some("not checked: no joint() of beam and lath 300 says where its fasteners are"),
        ),
        ("fastener moved", STRAY, placed(500), placed(80), None),
        (
            "joint of the fastener deleted",
            STRAY,
            placed(500),
            tied.replace("joint('lath 300', 'beam', kind='screw')\n", ""),
            None,
        ),
    ] {
        // One the edit declares came with it.
        for (from, to, says, side) in [(&before, &after, says, 1), (&after, &before, None, 0)] {
            let rows = told(&between(from, to), kind);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The lath is called otherwise after the edit.
    let renames = Renames::from([("lath 300".to_owned(), "batten".to_owned())]);
    let called = |source: &str| report(&source.replace("'lath 300'", "'batten'"));
    let loose = format!("{laths}{top}");
    for (after, change) in [
        (&laths, NotComparable),
        (&format!("{tied}{top}"), Removed),
        (&tied, Removed),
    ] {
        let changes = ReportChanges::between(&report(&loose), &renames, &called(after));
        let rows = told(&changes, KIND);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }
}

/// A deck of two sheets tied into one, screwed to two beams.
pub(super) const DECK: &str = "load_path(only=['frame'], carriers=['pad'])
area_load('point', kind='imposed', kn_m2=560, on=['pad'], source='test')
timber_design({'GL24h': 'GL24h'})
box('post a', (100, 80, 2000), material='GL24h', grounded=True)
box('post b', (100, 80, 2000), at=(5800, 0, 0), material='GL24h', grounded=True)
box('beam', (5900, 80, 400), at=(0, 0, 2000), material='GL24h', tags=['frame'])
box('pad', (300, 80, 50), at=(2800, 0, 2400), material='GL24h', tags=['pad'])
box('post c', (100, 80, 2000), at=(0, 1000, 0), material='GL24h', grounded=True)
box('post d', (100, 80, 2000), at=(5800, 1000, 0), material='GL24h', grounded=True)
box('beam 2', (5900, 80, 400), at=(0, 1000, 2000), material='GL24h', tags=['frame'])
box('deck a', (2750, 1080, 22), at=(0, 0, 2400), material='GL24h', tags=['deck'])
box('deck b', (2950, 1080, 22), at=(3150, 0, 2400), material='GL24h', tags=['deck'])
box('deck tie', (700, 880, 22), at=(2600, 200, 2422), material='GL24h', tags=['deck'])
joint('deck tie', 'deck a', kind='screw')
joint('deck tie', 'deck b', kind='screw')
joint('deck a', 'beam', kind='screw')
joint('deck b', 'beam', kind='screw')
joint('deck a', 'beam 2', kind='screw')
joint('deck b', 'beam 2', kind='screw')
";
/// A pin the deck turns about.
pub(super) const NUB: &str =
    "box('nub', (10, 10, 10), at=(4000, 35, 2422), material='GL24h', grounded=True)
joint('deck b', 'nub', kind='screw')
";
/// Walls that hold the deck at both ends.
const WALLS: &str =
    "box('end wall', (100, 1080, 2400), at=(6000, 0, 0), material='GL24h', grounded=True)
joint('deck b', 'end wall', kind='screw')
box('start wall', (100, 840, 2400), at=(100, 120, 0), material='GL24h', grounded=True)
joint('deck a', 'start wall', kind='screw')
";

/// Review run 2006: a diaphragm that holds nothing of a member read as put right
/// by an edit that only left the member out of the load path, let go of it, or
/// took the anchorage of all of the diaphragm. Leaving a member out of its own
/// diaphragm, as the hint asks, is putting it right.
#[test]
fn a_diaphragm_that_holds_nothing_of_a_member_is_not_put_right_unless_it_holds_it() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "declared_bracing_ignored";
    let (deck, nub, walls) = (DECK, NUB, WALLS);
    let to_walls = "diaphragm(['deck'], anchored_to=['end wall', 'start wall'])\n";
    let own = format!(
        "{deck}{walls}diaphragm(['deck', 'beam 2'], anchored_to=['end wall', 'start wall'])\n"
    );
    let pinned = format!("{deck}{nub}diaphragm(['deck'], anchored_to=['nub'])\n");
    let anchored = format!("{deck}{walls}{to_walls}");
    let beam = "at=(0, 1000, 2000), material='GL24h', tags=['frame']";
    let unscrewed = |source: &str| {
        source
            .replace("joint('deck a', 'beam 2', kind='screw')\n", "")
            .replace("joint('deck b', 'beam 2', kind='screw')\n", "")
    };
    let no_member = "not checked: beam 2 is in no load_path()";
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        (
            "out of the load path",
            &pinned,
            pinned.replace(beam, &beam.replace("frame", "spare")),
            Some(no_member),
        ),
        ("anchored to walls", &pinned, anchored.clone(), None),
        (
            "let go of",
            &pinned,
            unscrewed(&pinned),
            Some("not checked: no joint() fastens deck a to beam 2"),
        ),
        (
            "anchor let go of",
            &pinned,
            pinned.replace("joint('deck b', 'nub', kind='screw')\n", ""),
            Some(
                "diaphragm(): its anchor nub is fastened to none of its sheets where they touch by a joint() that fastens; it holds nothing.",
            ),
        ),
        (
            "diaphragm deleted",
            &pinned,
            format!("{deck}{nub}"),
            Some("not checked: no diaphragm() names deck a"),
        ),
        (
            "deleted with the beam",
            &pinned,
            unscrewed(&pinned).replace(&format!("box('beam 2', (5900, 80, 400), {beam})\n"), ""),
            None,
        ),
        (
            "left out of its own diaphragm",
            &own,
            anchored.clone(),
            None,
        ),
        (
            "its own diaphragm, out of the load path",
            &own,
            own.replace(beam, &beam.replace("frame", "spare")),
            Some(no_member),
        ),
    ] {
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, None, 0)] {
            let mut rows = told(&between(from, to), KIND);
            rows.retain(|(_, was, is)| {
                (if side == 1 { was } else { is }).contains("it holds nothing of beam 2")
            });
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = !rows.is_empty()
                && rows.iter().all(|(change, was, is)| {
                    *change == expected
                        && if side == 1 { is } else { was } == says.unwrap_or_default()
                });
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The sheet and the member are called otherwise after the edit.
    let renames = Renames::from([
        ("deck a".to_owned(), "board".to_owned()),
        ("beam 2".to_owned(), "a joist".to_owned()),
    ]);
    let called = |source: &str| {
        report(
            &source
                .replace("'deck a'", "'board'")
                .replace("'beam 2'", "'a joist'"),
        )
    };
    for (after, change, says) in [
        (
            pinned.replace(beam, &beam.replace("frame", "spare")),
            NotComparable,
            "not checked: a joist is in no load_path()",
        ),
        (
            unscrewed(&pinned),
            NotComparable,
            "not checked: no joint() fastens board to a joist",
        ),
        (anchored, Removed, ""),
    ] {
        let changes = ReportChanges::between(&report(&pinned), &renames, &called(&after));
        let mut rows = told(&changes, KIND);
        rows.retain(|(_, was, _)| was.contains("it holds nothing of beam 2"));
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!((rows[0].0, rows[0].2.as_str()), (change, says), "{rows:#?}");
    }
}

/// Review run 2007: what a diaphragm holds nothing of is told of one of its
/// sheets. Told of another one after an edit, it read as put right there and as
/// new here.
#[test]
fn what_a_diaphragm_holds_nothing_of_is_one_problem_under_any_of_its_sheets() {
    use ChangeKind::{Added, Changed, NotComparable, Removed};
    const KIND: &str = "declared_bracing_ignored";
    const TURNS: &str = "so it turns about them; it holds nothing of beam 2.";
    let screwed = "joint('deck a', 'beam 2', kind='screw')\n";
    let both = format!("{DECK}{NUB}diaphragm(['deck'], anchored_to=['nub'])\n");
    let one = both.replace(screwed, "");
    let sheets: Vec<&str> = (DECK.lines())
        .filter(|line| line.starts_with("box('deck a'") || line.starts_with("box('deck b'"))
        .collect();
    let swapped = both.replace(&sheets.join("\n"), &[sheets[1], sheets[0]].join("\n"));
    let wider = both.replace("box('nub', (10, 10, 10)", "box('nub', (20, 10, 10)");
    let anchored = |source: &str| {
        source.replace(NUB, WALLS).replace(
            "anchored_to=['nub']",
            "anchored_to=['end wall', 'start wall']",
        )
    };
    // Each sheet a diaphragm of its own, refused in the same words.
    let apart = format!(
        "{DECK}{NUB}box('nub a', (10, 10, 10), at=(1000, 35, 2422), material='GL24h', grounded=True)
joint('deck a', 'nub a', kind='screw')
diaphragm(['deck a'], anchored_to=['nub a'])
diaphragm(['deck b'], anchored_to=['nub'])
"
    );
    let a_held = format!(
        "{}{WALLS}",
        apart.replace("anchored_to=['nub a']", "anchored_to=['start wall']")
    );
    let of_b = "diaphragm(['deck b'], anchored_to=['nub'])\n";
    let b_held = format!(
        "{}{WALLS}",
        apart.replace(of_b, "diaphragm(['deck b'], anchored_to=['end wall'])\n")
    );
    let refused = |source: &str| -> Vec<Vec<String>> {
        (report(source).issues.into_iter())
            .filter(|issue| issue.kind == KIND && issue.message.ends_with(TURNS))
            .map(|issue| issue.parts)
            .collect()
    };
    let mut wrong = Vec::new();
    for (source, sheets) in [
        (&one, &["deck b"][..]),
        (&both, &["deck a"][..]),
        (&swapped, &["deck b"][..]),
        (&wider, &["deck a"][..]),
        (&apart, &["deck a", "deck b"][..]),
        (&a_held, &["deck b"][..]),
        (&b_held, &["deck a"][..]),
    ] {
        let expected: Vec<_> = sheets.iter().map(|sheet| [*sheet, "beam 2"]).collect();
        let is = refused(source);
        if is != expected {
            wrong.push(format!("{is:?}, not {expected:?}: {source}"));
        }
    }

    let none: &[(ChangeKind, &str)] = &[];
    for (what, before, after, there, back) in [
        ("the other sheet screwed", &one, &both, none, none),
        ("the sheets in another order", &both, &swapped, none, none),
        (
            "refused otherwise under the other sheet",
            &one,
            &wider,
            &[(Changed, "")][..],
            &[(Changed, "")][..],
        ),
        (
            "anchored to walls",
            &one,
            &anchored(&both),
            &[(Removed, "deck b")][..],
            &[(Added, "deck b")][..],
        ),
        (
            "one diaphragm of two anchored",
            &apart,
            &a_held,
            &[(Removed, "deck a")][..],
            &[(Added, "deck a")][..],
        ),
        // Review run 2009: told of the first diaphragm alone, the second came
        // and went unsaid.
        (
            "the second diaphragm of two anchored",
            &apart,
            &b_held,
            &[(Removed, "deck b")][..],
            &[(Added, "deck b")][..],
        ),
        (
            "one anchored, the other let go of",
            &a_held,
            &b_held,
            &[(Added, "deck a"), (Removed, "deck b")][..],
            &[(Added, "deck b"), (Removed, "deck a")][..],
        ),
        (
            "a second diaphragm declared",
            &apart.replace(of_b, ""),
            &apart,
            &[(Added, "deck b")][..],
            &[(NotComparable, "deck b")][..],
        ),
    ] {
        for (from, to, expected) in [(before, after, there), (after, before, back)] {
            let changes = between(from, to);
            let rows: Vec<_> = (changes.issues.iter())
                .filter(|row| row.about == KIND && row.parts.iter().any(|part| part == "beam 2"))
                .collect();
            let right = rows.len() == expected.len()
                && (rows.iter().zip(expected)).all(|(row, (change, sheet))| {
                    row.change == *change
                        && (sheet.is_empty() || row.parts.iter().any(|part| part == sheet))
                        && row.before.is_some() == (*change != Added)
                        && row.after.is_some() == (*change != Removed)
                });
            if !right {
                wrong.push(format!("{what}: {rows:#?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // The sheet and the member are called otherwise after the edit.
    let renames = Renames::from([
        ("deck a".to_owned(), "board".to_owned()),
        ("beam 2".to_owned(), "a joist".to_owned()),
    ]);
    let called = |source: &str| {
        report(
            &source
                .replace("'deck a'", "'board'")
                .replace("'beam 2'", "'a joist'"),
        )
    };
    for (before, after, rows) in [
        (&one, &both, 0),
        (&both, &one, 0),
        (&one, &anchored(&both), 1),
    ] {
        let changes = ReportChanges::between(&report(before), &renames, &called(after));
        let mut left = told(&changes, KIND);
        left.retain(|(_, was, is)| was.ends_with(TURNS) || is.contains("nothing of a joist"));
        assert_eq!(left.len(), rows, "{left:#?}");
        assert!(left.iter().all(|row| row.0 == Removed), "{left:#?}");
    }
}

/// Review run 2024: an edit that only made a free space smaller read as one that
/// moved the part out of it.
#[test]
fn a_part_a_smaller_free_space_leaves_out_is_not_told_as_moved_out_of_it() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "free_space_occupied";
    let with = |x: i32, more: &str, space: &str| {
        format!(
            "post = box('post', (100, 100, 800), at=({x}, 100, 0), grounded=True)\n{more}{space}"
        )
    };
    let landing = |size: &str, x: i32| format!("free_space('landing', ({size}), at=({x}, 0, 0))\n");
    let whole = landing("900, 900, 2000", 0);
    let narrow = landing("800, 900, 2000", 0);
    let occupied = with(850, "", &whole);
    let hole = "hole(post, 'z+', at=(50, 50), diameter=8, depth=20)\n";
    let notched = "zone = box('landing', (900, 900, 2000), tool=True)\nsubtract(zone, box('corner', (200, 300, 2000), at=(800, 0, 0), tool=True))\nkeep_clear(zone)\n";
    let now = "as it was, 900 x 900 x 2000 mm; it is 800 x 900 x 2000 mm now";
    let settled = |mm: i32| {
        format!("post would have to move {mm} mm to be out of the free space \"landing\" {now}")
    };
    let open = format!("not checked: whether post reaches into the free space \"landing\" {now}");
    let mut wrong = Vec::new();
    for (what, before, after, says, mm) in [
        ("smaller", &occupied, with(850, "", &narrow), Some(settled(50)), Some(50.0)),
        (
            "smaller, the post moved, but not out of what was kept",
            &occupied,
            with(880, "", &narrow),
            Some(settled(20)),
            Some(20.0),
        ),
        ("smaller, the post moved out of what was kept", &occupied, with(900, "", &narrow), None, None),
        ("post moved", &occupied, with(900, "", &whole), None, None),
        (
            "smaller, of a drilled post",
            &with(850, hole, &whole),
            with(850, hole, &narrow),
            Some(open.clone()),
            None,
        ),
        (
            "another shape",
            &occupied,
            with(850, "", notched),
            Some("post would have to move 50 mm to be out of the free space \"landing\" as it was, 900 x 900 x 2000 mm; it has another shape now".to_owned()),
            Some(50.0),
        ),
    ] {
        for (from, to, side) in [(before, &after, 1), (&after, before, 0)] {
            let changes = between(from, to);
            let rows: Vec<_> = changes.issues.iter().filter(|row| row.about == KIND).collect();
            let expected = match (&says, side) {
                (Some(_), 1) => NotComparable,
                (None, 1) => Removed,
                (_, _) => Added,
            };
            let told = says.as_ref().filter(|_| side == 1).map(|says| json!(says));
            let number = |row: &ketchup_program::changes::Change| row.measured_after.as_ref().map(|m| m.value);
            let right = matches!(&rows[..], [row] if row.change == expected
                && if side == 1 { row.after == told && number(row) == mm } else { row.before.is_none() });
            if !right {
                wrong.push(format!("{what}, {side}: {rows:#?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // The post is called otherwise after the edit.
    let renames = Renames::from([("post".to_owned(), "column".to_owned())]);
    let called = |source: &str| report(&source.replace("box('post'", "box('column'"));
    for (after, change) in [
        (with(850, "", &narrow), NotComparable),
        (with(900, "", &narrow), Removed),
    ] {
        let changes = ReportChanges::between(&report(&occupied), &renames, &called(&after));
        let rows = told(&changes, KIND);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }
}

/// Review run 2029: a free space only shifted off the part that stands in it read
/// as one the part was moved out of.
#[test]
fn a_part_a_moved_free_space_leaves_is_not_told_as_moved_out_of_it() {
    use ChangeKind::{NotComparable, Removed};
    const KIND: &str = "free_space_occupied";
    let program = |post: i32, stair: (&str, i32), landing: (&str, i32), more: &str| {
        let ((stair, stair_x), (landing, x)) = (stair, landing);
        format!(
            "post = box('post', (100, 100, 800), at=({post}, 100, 0), grounded=True)\n\
             stair = box('stair', ({stair}, 200), at=({stair_x}, 900, 0), grounded=True)\n\
             free_space('landing', ({landing}, 2000), at=({x}, 0, 0))\n{more}"
        )
    };
    let chair =
        |x: i32| format!("box('chair', (400, 400, 400), at=({x}, 5000, 0), grounded=True)\n");
    let floor = |x: i32, thick: i32| {
        let wide = 4000 - x;
        format!("box('floor', ({wide}, 5000, {thick}), at=({x}, -1000, -{thick}), grounded=True)\n")
    };
    // Its middle is that of a landing of 900 x 700 at (0, 0).
    let mat = |at: &str| format!("box('mat', (2900, 2700, 100), at=({at}, -100), grounded=True)\n");
    let (stair, whole) = (("900, 3000", 0), ("900, 900", 0));
    let before = program(850, stair, whole, "");
    let with_floor = program(850, stair, whole, &floor(-1000, 100));
    let with_chair = program(850, stair, whole, &chair(0));
    let left = |to: &str| {
        Some(format!(
            "post would have to move 50 mm to be out of the free space \"landing\" as it was, from (0, 0, 0) to (900, 900, 2000) mm; it is {to} mm now and no part moved with it"
        ))
    };
    let shifted = left("from (-100, 0, 0) to (800, 900, 2000)");
    let turned = Some("post would have to move 50 mm to be out of the free space \"landing\" as it was, from (0, 0, 0) to (900, 700, 2000) mm; it is from (0, 0, 0) to (700, 900, 2000) mm now and no part moved with it".to_owned());
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        (
            "only the space moved",
            &before,
            program(850, stair, ("900, 900", -100), ""),
            shifted.clone(),
        ),
        (
            "the space moved, a part elsewhere moved otherwise",
            &with_chair,
            program(850, stair, ("900, 900", -100), &chair(300)),
            shifted.clone(),
        ),
        (
            "only the space moved, and is bigger",
            &before,
            program(850, stair, ("1000, 900", -200), ""),
            left("from (-200, 0, 0) to (800, 900, 2000)"),
        ),
        // Review run 2030: a part beside it that changed did not go with it by that.
        (
            "only the space moved, the stair is longer at its far end",
            &before,
            program(850, ("900, 3100", 0), ("900, 900", -100), ""),
            shifted.clone(),
        ),
        (
            "only the space moved, the floor under it is thicker downwards",
            &with_floor,
            program(850, stair, ("900, 900", -100), &floor(-1000, 120)),
            shifted.clone(),
        ),
        (
            "only the space moved, the floor under it is wider by as much",
            &with_floor,
            program(850, stair, ("900, 900", -100), &floor(-1100, 100)),
            shifted.clone(),
        ),
        (
            "only the space moved, the stair is narrower by as much",
            &before,
            program(850, ("800, 3000", 0), ("900, 900", -100), ""),
            shifted.clone(),
        ),
        (
            "only the space moved, a part elsewhere is narrower by as much",
            &with_chair,
            program(
                850,
                stair,
                ("900, 900", -100),
                &chair(0).replace("(400,", "(300,"),
            ),
            shifted.clone(),
        ),
        (
            "the stair moved with it",
            &before,
            program(850, ("900, 3000", -100), ("900, 900", -100), ""),
            None,
        ),
        (
            "the stair moved with it, and it is bigger",
            &before,
            program(850, ("900, 3000", -100), ("1000, 900", -200), ""),
            None,
        ),
        (
            "what stands apart moved with it",
            &with_chair,
            program(850, stair, ("900, 900", -100), &chair(-100)),
            None,
        ),
        (
            "the stair moved with it, and both are wider",
            &before,
            program(850, ("1000, 3000", -200), ("1000, 900", -200), ""),
            None,
        ),
        (
            "the post moved",
            &before,
            program(900, stair, whole, ""),
            None,
        ),
        (
            "both moved apart",
            &before,
            program(900, stair, ("900, 900", -100), ""),
            None,
        ),
        (
            "only the space turned",
            &program(850, stair, ("900, 700", 0), ""),
            program(850, stair, ("700, 900", 0), ""),
            turned.clone(),
        ),
        // Review run 2034: one corner of a space turned in place stays, another moves.
        (
            "only the space turned, a part elsewhere is narrower by as much",
            &program(850, stair, ("900, 700", 0), &chair(0)),
            program(
                850,
                stair,
                ("700, 900", 0),
                &chair(0).replace("(400,", "(200,"),
            ),
            turned.clone(),
        ),
        (
            "only the space turned, the floor under it is narrower by as much",
            &program(850, stair, ("900, 700", 0), &floor(-1000, 100)),
            program(
                850,
                stair,
                ("700, 900", 0),
                &floor(-1000, 100).replace("(5000,", "(4800,"),
            ),
            turned.clone(),
        ),
        // Review run 2037: a part moved by as much as one corner of a space that
        // did not move as one.
        (
            "only the space turned, a part elsewhere moved as one corner of it",
            &program(850, stair, ("900, 700", 0), &chair(0)),
            program(850, stair, ("700, 900", 0), &chair(-200)),
            turned.clone(),
        ),
        (
            "only the space turned, the floor under it moved as one corner of it",
            &program(850, stair, ("900, 700", 0), &floor(-1000, 100)),
            program(
                850,
                stair,
                ("700, 900", 0),
                &floor(-1000, 100).replace("at=(-1000,", "at=(-1200,"),
            ),
            turned.clone(),
        ),
        (
            "only the space turned, the floor under it moved as the middle of it",
            &program(850, stair, ("900, 700", 0), &mat("-1000, -1000")),
            program(850, stair, ("700, 900", 0), &mat("-1100, -900")),
            turned.clone(),
        ),
        (
            "only the space turned, the stair moved back by as much",
            &program(850, stair, ("900, 700", 0), "").replace("at=(0, 900, 0)", "at=(0, 700, 0)"),
            program(850, stair, ("700, 900", 0), ""),
            turned.clone(),
        ),
        (
            "only the space moved, and is bigger, a part elsewhere moved as one corner of it",
            &with_chair,
            program(850, stair, ("1000, 900", -200), &chair(-200)),
            left("from (-200, 0, 0) to (800, 900, 2000)"),
        ),
        (
            "the stair moved back with it, and both are narrower",
            &program(850, stair, ("900, 700", 0), "").replace("at=(0, 900, 0)", "at=(0, 700, 0)"),
            program(850, ("700, 3000", 0), ("700, 900", 0), ""),
            None,
        ),
        (
            "the stair turned with a space that is not square",
            &program(850, stair, ("900, 700", 0), "").replace("at=(0, 900, 0)", "at=(0, 700, 0)"),
            program(850, ("3000, 900", -3000), ("700, 900", 0), "")
                .replace("at=(-3000, 900, 0)", "at=(-3000, 0, 0)"),
            None,
        ),
        (
            "the stair turned with it",
            &program(850, stair, ("900, 900", 0), ""),
            program(850, ("3000, 900", -3900), ("900, 900", -900), "")
                .replace("at=(-3900, 900, 0)", "at=(-3900, 0, 0)"),
            None,
        ),
    ] {
        let changes = between(before, &after);
        let rows: Vec<_> = (changes.issues.iter())
            .filter(|row| row.about == KIND)
            .collect();
        let change = if says.is_some() {
            NotComparable
        } else {
            Removed
        };
        let mm = says.as_ref().map(|_| 50.0);
        let told = says.map(|says| json!(says));
        if !matches!(&rows[..], [row] if row.change == change && row.after == told
            && row.measured_after.as_ref().map(|m| m.value) == mm)
        {
            wrong.push(format!("{what}: {rows:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The spaces the library keeps free go with the stove or the stair they serve.
#[test]
fn a_free_space_of_the_library_goes_with_what_it_serves() {
    use ChangeKind::{NotComparable, Removed};
    let stove = |deep: i32, x: i32, side: &str| {
        format!(
            "stove = box('stove', ({deep}, 500, 800), at=({x}, 0, 0), grounded=True)\n\
             box('stool', (100, 100, 400), at=(1400, 200, 0), grounded=True)\n\
             service_space(stove, '{side}', 1000)\n"
        )
    };
    let stair = |x: i32, going: i32| {
        format!(
            "treads = [box('tread %d' % k, ({going}, 900, 40), at=({x} + k * {going}, 0, 160 + k * 200), grounded=True) for k in range(4)]\n\
             box('post', (100, 100, 800), at=(-950, 100, 0), grounded=True)\n\
             stair_space('stair', treads, 1000)\n"
        )
    };
    let (stove_was, stair_was) = (stove(450, 0, "x+"), stair(0, 280));
    let mut wrong = Vec::new();
    for (what, before, after, change) in [
        ("stove moved", &stove_was, stove(450, -100, "x+"), Removed),
        ("stove less deep", &stove_was, stove(350, 0, "x+"), Removed),
        (
            "the other side of the stove",
            &stove_was,
            stove(450, 0, "x-"),
            NotComparable,
        ),
        ("stair moved", &stair_was, stair(100, 280), Removed),
        (
            "stair moved and longer",
            &stair_was,
            stair(100, 300),
            Removed,
        ),
    ] {
        let changes = between(before, &after);
        let rows = told(&changes, "free_space_occupied");
        if !matches!(&rows[..], [row] if row.0 == change) {
            wrong.push(format!("{what}: {rows:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review run 2026: another free space of the same name hid that the one the
/// part stands in was deleted or made smaller.
#[test]
fn a_free_space_does_not_stand_in_for_another_of_its_name() {
    use ChangeKind::{NotComparable, Removed};
    const KIND: &str = "free_space_occupied";
    let zone = |name: &str, x_mm: i32, at: i32| {
        format!("{name} = box('{name}', ({x_mm}, 900, 2000), at=({at}, 0, 0), tool=True)\n")
    };
    let post = |x: i32| {
        format!(
            "post = box('post', (100, 100, 800), at=({x}, 100, 0), grounded=True, tags=['post'])\n"
        )
    };
    let keep = |name: &str, more: &str| format!("keep_clear({name}, name='landing'{more})\n");
    let both = keep("z1", "") + &keep("z2", "");
    let (z1, z2) = (zone("z1", 900, 0), zone("z2", 900, 5000));
    let before = format!("{}{z1}{z2}{both}", post(850));
    let tagged = keep("z1", ", only='post'") + &keep("z1", ", only='window'");
    let two_tags = format!("{}{z1}{tagged}", post(850));
    let gone = "not checked: the free space \"landing\" of the tool body \"z1\" is not stated";
    let smaller = "post would have to move 50 mm to be out of the free space \"landing\" as it was, 900 x 900 x 2000 mm; it is 800 x 900 x 2000 mm now";
    let ignored = "not checked: post is in ignore= of the free space \"landing\"";
    let alone = "post would have to move 50 mm to be out of the free space \"landing\" as it was, from (0, 0, 0) to (900, 900, 2000) mm; it is from (-100, 0, 0) to (800, 900, 2000) mm now and no part moved with it";
    let stair =
        |x: i32| format!("box('stair', (900, 3000, 200), at=({x}, 900, 0), grounded=True)\n");
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        (
            "deleted",
            &before,
            format!("{}{z1}{z2}{}", post(850), keep("z2", "")),
            Some(gone),
        ),
        (
            "deleted, the other called as it was",
            &before,
            format!("{}{}{}", post(850), zone("z1", 900, 5000), keep("z1", "")),
            Some(gone),
        ),
        (
            "smaller",
            &before,
            format!("{}{}{z2}{both}", post(850), zone("z1", 800, 0)),
            Some(smaller),
        ),
        (
            "smaller, called otherwise and stated last",
            &before,
            format!(
                "{}{z2}{}{}{}",
                post(850),
                zone("z3", 800, 0),
                keep("z2", ""),
                keep("z3", "")
            ),
            Some(smaller),
        ),
        (
            "ignored in the one it stands in",
            &before,
            format!(
                "{}{z1}{z2}{}{}",
                post(850),
                keep("z2", ""),
                keep("z1", ", ignore=[post]")
            ),
            Some(ignored),
        ),
        (
            "ignored in the other",
            &before,
            format!(
                "{}{z1}{z2}{}{}",
                post(900),
                keep("z2", ", ignore=[post]"),
                keep("z1", "")
            ),
            None,
        ),
        (
            "one of two on a tool body deleted",
            &two_tags,
            format!("{}{z1}{}", post(850), keep("z1", ", only='window'")),
            Some(gone),
        ),
        (
            "post moved",
            &before,
            format!("{}{z1}{z2}{both}", post(900)),
            None,
        ),
        (
            "both spaces moved alone",
            &before,
            format!(
                "{}{}{}{both}",
                post(850),
                zone("z1", 900, -100),
                zone("z2", 900, 4900)
            ),
            Some(alone),
        ),
        (
            "both spaces moved with a stair",
            &format!("{before}{}", stair(0)),
            format!(
                "{}{}{}{both}{}",
                post(850),
                zone("z1", 900, -100),
                zone("z2", 900, 4900),
                stair(-100)
            ),
            None,
        ),
    ] {
        let changes = between(before, &after);
        let rows: Vec<_> = changes
            .issues
            .iter()
            .filter(|row| row.about == KIND)
            .collect();
        let change = if says.is_some() {
            NotComparable
        } else {
            Removed
        };
        let told = says.map(|says| json!(says));
        if !matches!(&rows[..], [row] if row.change == change && row.after == told) {
            wrong.push(format!("{what}: {rows:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // The post is called otherwise after the edit.
    let renames = Renames::from([("post".to_owned(), "column".to_owned())]);
    let after = format!("{}{z1}{z2}{}", post(850), keep("z2", ""));
    let after = report(&after.replace("box('post'", "box('column'"));
    let rows = told(
        &ReportChanges::between(&report(&before), &renames, &after),
        KIND,
    );
    assert!(
        matches!(&rows[..], [row] if row.0 == NotComparable),
        "{rows:#?}"
    );
}

/// Review run 2027: of a part in two free spaces of one name, what was found in
/// the one was told as what became of the other.
#[test]
fn a_part_in_two_free_spaces_of_one_name_is_told_of_each() {
    use ChangeKind::{Changed, NotComparable, Removed};
    const KIND: &str = "free_space_occupied";
    let program = |post: i32, z2: (i32, i32), keeps: &[&str]| {
        let (long, at) = z2;
        let keeps: String = (keeps.iter())
            .map(|name| format!("keep_clear({name}, name='landing')\n"))
            .collect();
        format!(
            "post = box('post', (100, 100, 800), at=({post}, 100, 0), grounded=True)\n\
             z1 = box('z1', (900, 900, 2000), tool=True)\n\
             z2 = box('z2', ({long}, 900, 2000), at=({at}, 0, 0), tool=True)\n{keeps}"
        )
    };
    let gone = "not checked: the free space \"landing\" of the tool body \"z1\" is not stated";
    let whole = (900, 940);
    let mut wrong = Vec::new();
    for keeps in [["z1", "z2"], ["z2", "z1"]] {
        let before = report(&program(850, whole, &keeps));
        let mut found: Vec<_> = (before.issues.iter())
            .filter(|issue| issue.kind == KIND)
            .filter_map(|issue| issue.measured.as_ref().map(|m| m.value))
            .collect();
        found.sort_by(f64::total_cmp);
        assert_eq!(found, [10.0, 50.0], "{:#?}", before.issues);
        let deleted = (NotComparable, Some(50.0), None, Some(gone));
        for (what, after, expected) in [
            (
                "one deleted, the other deeper",
                program(850, (910, 930), &["z2"]),
                vec![(Changed, Some(10.0), Some(20.0), None), deleted],
            ),
            (
                "one deleted, the other as deep as it was",
                program(850, (940, 900), &["z2"]),
                vec![(Changed, Some(10.0), Some(50.0), None), deleted],
            ),
            (
                "one deleted, the other kept",
                program(850, whole, &["z2"]),
                vec![deleted],
            ),
            (
                "post moved out of one, deeper into the other",
                program(900, whole, &keeps),
                vec![
                    (Changed, Some(10.0), Some(60.0), None),
                    (Removed, Some(50.0), None, None),
                ],
            ),
        ] {
            let changes = ReportChanges::between(&before, &Renames::new(), &report(&after));
            let rows: Vec<_> = (changes.issues.iter())
                .filter(|row| row.about == KIND)
                .collect();
            let number =
                |m: &Option<ketchup_program::measured::Measured>| m.as_ref().map(|m| m.value);
            let right = rows.len() == expected.len()
                && (rows.iter().zip(&expected)).all(|(row, (change, was, is, says))| {
                    row.change == *change
                        && number(&row.measured_before) == *was
                        && number(&row.measured_after) == *is
                        && (row.change == Changed || row.after == says.map(|says| json!(says)))
                });
            if !right {
                wrong.push(format!("{keeps:?}, {what}: {rows:#?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
