//! What a check measured and what it asks for, read by key alone: no sentence
//! of an issue or of a change is taken apart (review run 2012).
use super::not_put_right::{DECK, NUB};
use super::{between, measured, report};
use ketchup_program::{ExactPair, Report, ReportChanges, changes::Renames, run};
use serde_json::{Value, json};

const SHOP: &str = "workshop(drills=[(5, 40)], cutters=[(8, 20)], corner_radius=4, min_wall=4)\n";

fn issue(report: &Report, kind: &str) -> Value {
    let told = serde_json::to_value(report).unwrap();
    let mut of_kind = told["issues"].as_array().unwrap().iter();
    (of_kind.find(|issue| issue["kind"] == kind))
        .unwrap_or_else(|| panic!("no {kind} in {:#}", told["issues"]))
        .clone()
}

fn change(changes: &ReportChanges, kind: &str) -> Value {
    let told = serde_json::to_value(changes).unwrap();
    let mut of_kind = told["issues"].as_array().unwrap().iter();
    (of_kind.find(|change| change["about"] == kind))
        .unwrap_or_else(|| panic!("no {kind} in {:#}", told["issues"]))
        .clone()
}

fn mm(value: f64, comparison: &str, limit: f64) -> Value {
    json!({"value": value, "unit": "mm", "required": {"comparison": comparison, "value": limit}})
}

/// A beam 400 mm deep braced by a batten to a grounded block `height` mm tall, which
/// stands on a grounded stand.
fn anchored(height: f64) -> String {
    let under = 2400.0 - height;
    format!(
        "load_path(only=['frame'], carriers=['pad'])
area_load('point', kind='imposed', kn_m2=560, on=['pad'], source='test')
timber_design({{'GL24h': 'GL24h'}})
box('post a', (100, 80, 2000), material='GL24h', grounded=True)
box('post b', (100, 80, 2000), at=(5800, 0, 0), material='GL24h', grounded=True)
box('beam', (5900, 80, 400), at=(0, 0, 2000), material='GL24h', tags=['frame'])
box('pad', (300, 80, 50), at=(2800, 0, 2400), material='GL24h', tags=['pad'])
block = box('block', (50, 10, {height}), at=(500, 1000, {under}), material='GL24h', grounded=True)
box('batten', (50, 1100, 50), at=(500, 0, 2400), material='GL24h')
joint('batten', 'block', kind='screw')
joint('batten', 'beam', kind='screw')
box('stand', (5900, 600, {under}), at=(0, 800, 0), material='GL24h', grounded=True)
joint('block', 'stand', kind='screw')
"
    )
}

/// Each: the kind, the program before and after an edit that leaves the issue
/// there, and the numbers of both sides.
#[test]
fn an_issue_and_its_change_give_the_measured_value_and_the_limit_as_numbers() {
    let plate = |machining: &str| {
        format!("{SHOP}p = box('plate', (200, 100, 18), grounded=True)\n{machining}\n")
    };
    let pocket = |depth: f64| {
        plate(&format!(
            "pocket(p, 'z+', rect=(50, 30, 110, 70), depth={depth}, id='seat')"
        ))
    };
    let bore = |depth: f64| {
        plate(&format!(
            "hole(p, 'z+', at=(50, 50), diameter=5, depth={depth}, id='bore')"
        ))
    };
    let slot = |width: f64| {
        plate(&format!(
            "pocket(p, 'z+', rect=(50, 30, 110, {}), depth=5, id='slot')",
            30.0 + width
        ))
    };
    let deep = |depth: f64| {
        format!(
            "workshop(drills=[(5, 12)])\np = box('plate', (200, 100, 60), grounded=True)\nhole(p, 'z+', at=(50, 50), diameter=5, depth={depth}, id='bore')\n"
        )
    };
    let opposite = |depth: f64| {
        plate(&format!(
            "hole(p, 'z+', at=(50, 50), diameter=5, depth=8, id='a')\nhole(p, 'z-', at=(50, 50), diameter=5, depth={depth}, id='b')"
        ))
    };
    let apart = |gap: f64, stated: &str| {
        format!(
            "post = box('post', (50, 50, 500), grounded=True)\nshelf = box('shelf', (100, 50, 20), at=({}, 0, 100), grounded=True)\n{stated}\n",
            50.0 + gap
        )
    };
    let stated = "expect_gap(post, shelf, 3)";
    let joined = "joint(post, shelf, kind='glue', max_gap=0.5)";
    let landing = |x: f64| {
        format!(
            "post = box('post', (100, 100, 800), at=({x}, 100, 0), grounded=True)\nfree_space('landing', (900, 900, 2000), at=(0, 0, 0))\n"
        )
    };
    let stud = |length: f64| {
        format!(
            "bar_stock('KVH', [4000, 6000], kerf=4, trim=10)\nbox('stud', ({length}, 60, 120), material='KVH', grounded=True)\n"
        )
    };
    let width = |declared: &str| {
        format!("param('width', {declared})\nbox('block', (10, 10, 10), grounded=True)\n")
    };
    let rim = |x: f64| {
        format!(
            "p = box('plate', (200, 100, 18), grounded=True)\nhole(p, 'z+', at=({x}, 50), diameter=8, depth=5, id='bore')\n"
        )
    };
    let pinned = |width: f64| {
        let nub = NUB.replace("(10, 10, 10)", &format!("({width}, 10, 10)"));
        // Of beam 2 alone: the nub lies within the width of the other beam.
        let deck: String = (DECK.split_inclusive('\n'))
            .filter(|line| !line.ends_with("'beam', kind='screw')\n"))
            .collect();
        format!("{deck}{nub}diaphragm(['deck'], anchored_to=['nub'])\n")
    };
    let gap = |value: f64| {
        let mut gap = mm(value, "==", 3.0);
        gap["required"]["tolerance"] = json!(0.1);
        gap
    };
    for (kind, before, after, was, is) in [
        (
            "wall_too_thin",
            pocket(17.5),
            pocket(16.0),
            mm(0.5, ">=", 4.0),
            mm(2.0, ">=", 4.0),
        ),
        (
            "hole_wall_too_thin",
            bore(17.0),
            bore(15.5),
            mm(1.0, ">=", 4.0),
            mm(2.5, ">=", 4.0),
        ),
        (
            "hole_breaks_through",
            bore(18.0),
            bore(20.0),
            mm(0.0, ">=", 4.0),
            mm(-2.0, ">=", 4.0),
        ),
        (
            "opposing_holes_wall_too_thin",
            opposite(9.0),
            opposite(7.0),
            mm(1.0, ">=", 4.0),
            mm(3.0, ">=", 4.0),
        ),
        (
            "cutter_too_wide",
            slot(5.0),
            slot(6.0),
            mm(5.0, ">=", 8.0),
            mm(6.0, ">=", 8.0),
        ),
        (
            "tool_too_short",
            deep(30.0),
            deep(20.0),
            mm(30.0, "<=", 12.0),
            mm(20.0, "<=", 12.0),
        ),
        (
            "near_gap",
            apart(0.3, ""),
            apart(0.5, ""),
            mm(0.3, ">=", 1.0),
            mm(0.5, ">=", 1.0),
        ),
        (
            "joint_without_contact",
            apart(5.0, joined),
            apart(2.0, joined),
            mm(5.0, "<=", 0.5),
            mm(2.0, "<=", 0.5),
        ),
        (
            "expectation_failed",
            apart(5.0, stated),
            apart(2.0, stated),
            gap(5.0),
            gap(2.0),
        ),
        (
            "free_space_occupied",
            landing(850.0),
            landing(880.0),
            mm(50.0, "<=", 0.0),
            mm(20.0, "<=", 0.0),
        ),
        (
            "cutting_unplaced",
            stud(6500.0),
            stud(6200.0),
            mm(6500.0, "<=", 6000.0),
            mm(6200.0, "<=", 6000.0),
        ),
        (
            "param_out_of_range",
            width("5, min=10"),
            width("7, min=10, max=20"),
            mm(5.0, ">=", 10.0),
            mm(7.0, ">=", 10.0),
        ),
        (
            "hole_outside_face",
            rim(2.0),
            rim(3.5),
            mm(2.0, "<=", 0.0),
            mm(0.5, "<=", 0.0),
        ),
        (
            "anchorage_small",
            anchored(10.0),
            anchored(100.0),
            mm(10.0, ">=", 400.0),
            mm(100.0, ">=", 400.0),
        ),
        (
            "declared_bracing_ignored",
            pinned(10.0),
            pinned(20.0),
            mm(14.142, ">=", 400.0),
            mm(22.361, ">=", 400.0),
        ),
    ] {
        assert_eq!(issue(&report(&before), kind)["measured"], was, "{kind}");
        assert_eq!(issue(&report(&after), kind)["measured"], is, "{kind}");
        let row = change(&between(&before, &after), kind);
        assert_eq!(row["change"], "changed", "{row:#}");
        assert_eq!(row["measured_before"], was, "{row:#}");
        assert_eq!(row["measured_after"], is, "{row:#}");
        // The program worker sends its report as text.
        let whole = report(&before);
        let sent = serde_json::to_string(&whole).unwrap();
        let read: Report = serde_json::from_str(&sent).unwrap();
        assert_eq!(read.issues, whole.issues, "{kind}");
    }
}

/// An open check never looks like a number, and one put right has none.
#[test]
fn what_was_not_measured_has_no_number() {
    let shelf = "post = box('post', (50, 50, 500), grounded=True)\nshelf = box('shelf', (100, 50, 20), at=(50.5, 0, 100), grounded=True)\n";
    let bored = format!("{shelf}hole(shelf, 'z+', at=(50, 25), diameter=8, depth=10)\n");
    let open = issue(&report(&bored), "near_gap_unverified");
    assert!(open.get("measured").is_none(), "{open:#}");
    let closed = change(&between(shelf, &shelf.replace("50.5", "50")), "near_gap");
    assert_eq!(closed["change"], "removed");
    assert_eq!(closed["measured_before"], mm(0.5, ">=", 1.0));
    assert!(closed.get("measured_after").is_none(), "{closed:#}");
}

/// What a declaration takes as meant is still there, with its number.
#[test]
fn what_an_edit_only_states_as_meant_keeps_its_number() {
    let shelf = "post = box('post', (50, 50, 500), grounded=True)\nshelf = box('shelf', (100, 50, 20), at=(50.5, 0, 100), grounded=True)\n";
    let row = change(
        &between(shelf, &format!("{shelf}expect_gap(post, shelf, 0.5)\n")),
        "near_gap",
    );
    assert_eq!(row["change"], "not_comparable", "{row:#}");
    assert_eq!(row["measured_before"], mm(0.5, ">=", 1.0));
    assert_eq!(row["measured_after"], json!({"value": 0.5, "unit": "mm"}));

    let thin = format!(
        "{SHOP}p = box('plate', (200, 100, 18), grounded=True)\npocket(p, 'z+', rect=(50, 30, 110, 70), depth=16, id='seat')\n"
    );
    let accepted = format!(
        "{thin}accept_limit(p, 'seat', kind='wall_too_thin', side='under', value=2, reason='light')\n"
    );
    let row = change(&between(&thin, &accepted), "wall_too_thin");
    assert_eq!(row["change"], "not_comparable", "{row:#}");
    assert_eq!(row["measured_before"], mm(2.0, ">=", 4.0));
    assert_eq!(row["measured_after"], mm(2.0, ">=", 4.0));
}

/// The solids lie within their boxes: until they are measured the gap is a least
/// one. Those that overlap have a volume, which no limit in mm goes with.
#[test]
fn a_number_read_off_the_boxes_says_which_way_it_may_be_off() {
    let plate = "post = box('post', (50, 50, 500))\nplate = extrude('plate', profile=[(60, 0), (150, 0), (150, 100)], distance=20)\nexpect_gap(post, plate, 3)\n";
    let boxes = report(plate);
    assert_eq!(
        issue(&boxes, "expectation_failed")["measured"],
        json!({"value": 10.0, "unit": "mm", "bound": "at_least",
            "required": {"comparison": "==", "value": 3.0, "tolerance": 0.1}})
    );
    let near = "post = box('post', (50, 50, 500))\nplate = extrude('plate', profile=[(30, 0), (150, 0), (150, 100)], distance=20)\n";
    let solids = |volume: f64| {
        let pair = ExactPair {
            common_volume_mm3: volume,
            ..ExactPair::default()
        };
        measured(near, &[("post", "plate", pair)])
    };
    let (was, is) = (solids(500.0), solids(200.0));
    let told = issue(&was, "collision");
    assert_eq!(told["measured"], json!({"value": 500.0, "unit": "mm³"}));
    let changes = ReportChanges::between(&was, &Renames::new(), &is);
    let row = change(&changes, "collision");
    assert_eq!(row["measured_before"]["value"], 500.0, "{row:#}");
    assert_eq!(row["measured_after"]["value"], 200.0, "{row:#}");
}

/// Of a tool that is not followed only the body's thickness is known: the wall is
/// at most that, also once it is accepted (review run 2013).
#[test]
fn a_wall_known_from_the_body_alone_is_at_most_that_also_accepted() {
    let thin = format!(
        "{SHOP}p = box('plate', (200, 100, 18), grounded=True)
hole(p, 'z+', at=(50, 50), diameter=5, depth=16, id='bore')
t = loft('t', sections=[([(40, 40), (60, 40), (60, 60), (40, 60)], 0), ([(45, 45), (55, 45), (55, 55), (45, 55)], 1)], tool=True)
subtract(p, t)
"
    );
    let accepted = format!(
        "{thin}accept_limit(p, 'bore', kind='hole_wall_too_thin', value=2, reason='hidden')\n"
    );
    let mut at_most = mm(2.0, ">=", 4.0);
    at_most["bound"] = json!("at_most");
    assert_eq!(
        issue(&report(&thin), "hole_wall_too_thin")["measured"],
        at_most
    );
    let row = change(&between(&thin, &accepted), "hole_wall_too_thin");
    assert_eq!(row["measured_before"], at_most, "{row:#}");
    assert_eq!(row["measured_after"], at_most, "{row:#}");
}

/// Review run 2014: U of a build-up and its limit stood only in the sentence. One
/// number stands for one criterion: where two fail, each is in the thermal report.
#[test]
fn a_build_up_that_fails_one_criterion_gives_its_number_and_the_limit() {
    let wall = |wool: f64, phi_i: f64| {
        format!(
            "site('SK')\nbox('block', (100, 100, 100), grounded=True)\nthermal_check('S', element='wall', layers=[{{'name': 'plaster', 'thickness': 15, 'lambda': 0.75, 'mu': 10}}, {{'name': 'masonry', 'thickness': 240, 'lambda': 0.30, 'mu': 10}}, {{'name': 'wool', 'thickness': {wool}, 'lambda': 0.04, 'mu': 1}}], theta_i=20, phi_i={phi_i}, phi_e=84, theta_e=-15)\n"
        )
    };
    let failed = "thermal_requirement_failed";
    let numbers = |value: f64, unit: &str, comparison: &str, limit: f64| {
        json!({"value": value, "unit": unit,
            "required": {"comparison": comparison, "value": limit}})
    };
    let u = |value: f64| numbers(value, "W/(m²K)", "<=", 0.22);
    let (thin, thicker) = (wall(20.0, 50.0), wall(40.0, 50.0));
    assert_eq!(issue(&report(&thin), failed)["measured"], u(0.671));
    let row = change(&between(&thin, &thicker), failed);
    assert_eq!(row["change"], "changed", "{row:#}");
    assert_eq!(row["measured_before"], u(0.671), "{row:#}");
    assert_eq!(row["measured_after"], u(0.503), "{row:#}");

    // Air at 80 % reaches it on any surface colder than itself.
    let damp = report(&wall(200.0, 80.0));
    assert_eq!(
        issue(&damp, failed)["measured"],
        numbers(0.959, "1", ">=", 1.0)
    );
    let both = report(&wall(20.0, 80.0));
    assert!(issue(&both, failed).get("measured").is_none());
    let told = serde_json::to_value(&both).unwrap();
    let check = &told["thermal"]["buildups"][0];
    assert_eq!(
        check["limit"],
        json!({"quantity": "U", "comparison": "<=", "value": 0.22, "unit": "W/(m²K)"}),
        "{check:#}"
    );
    assert!(check["u_w_m2k"].is_f64() && check["f_rsi"].is_f64() && check["f_rsi_cr"].is_f64());
}

/// A tongue bent too far one way gives that strain; bent too far both ways it has
/// two, which the snap-fit report tells.
#[test]
fn a_tongue_bent_too_far_one_way_gives_its_strain_and_the_allowed_one() {
    let clip = |joining: f64, opening: f64| {
        report(&format!(
            "clip = extrude('clip', profile=[(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance=8, material='PETG HF', grounded=True)\nsnap_fit('lid', clip, root=(0, 0, 4), tip=(0, 9.6, 4), bend=(1, 0, 0), deflection={joining}, opening_deflection={opening}, layers=(0, 0, 1))\n"
        ))
    };
    for (joining, opening, strain, bend) in [
        (3.0, 0.1, "joining_strain_percent", "joining"),
        (0.1, 3.0, "opening_strain_percent", "opening"),
    ] {
        let told = clip(joining, opening);
        let measured = &issue(&told, "snap_fit_failed")["measured"];
        let whole = serde_json::to_value(&told).unwrap();
        let tongue = &whole["snap_fit"]["tongues"][0];
        let plastics = tongue["plastics"].as_array().unwrap();
        let own = (plastics.iter())
            .find(|row| row["plastic"] == "PETG HF")
            .unwrap();
        assert_eq!(measured["unit"], "%", "{tongue:#}");
        assert_eq!(measured["required"]["comparison"], "<=");
        for (said, listed) in [
            (&measured["value"], &tongue[strain]),
            (
                &measured["required"]["value"],
                &own[bend]["allowed_percent"],
            ),
        ] {
            let apart = said.as_f64().unwrap() - listed.as_f64().unwrap();
            assert!(apart.abs() <= 0.0005, "{said} {listed}");
        }
    }
    let both = issue(&clip(3.0, 3.0), "snap_fit_failed");
    assert!(both.get("measured").is_none(), "{both:#}");
}

/// Review run 2016: how far a part reaches into a free space is the shortest way
/// out of it, also for one that stands wholly inside; read off the box of a part
/// that is cut it is at most that, and one not decided has no number.
#[test]
fn a_part_in_a_free_space_gives_the_shortest_way_out_of_it() {
    let occupied = "free_space_occupied";
    let post = "post = box('post', (60, 60, 800), at=(100, 300, 0), grounded=True)\n";
    let landing = "free_space('landing', (900, 900, 2000), at=(0, 0, 0))\n";
    let inside = report(&format!("{post}{landing}"));
    assert_eq!(issue(&inside, occupied)["measured"], mm(160.0, "<=", 0.0));

    let turned = report(&format!(
        "post = box('post', (100, 100, 800), at=(900, 300, 0), grounded=True)\nrotate(post, axis=(0, 0, 1), angle=45)\n{landing}"
    ));
    let told = issue(&turned, occupied);
    let depth = told["measured"]["value"].as_f64().unwrap();
    let region = told["where_mm"].as_array().unwrap();
    let across = region[1][0].as_f64().unwrap() - region[0][0].as_f64().unwrap();
    assert!((depth - across).abs() <= 0.002, "{told:#}");
    assert!(told["measured"].get("bound").is_none(), "{told:#}");

    let mut at_most = mm(160.0, "<=", 0.0);
    at_most["bound"] = json!("at_most");
    for cut in [
        "hole(post, 'z+', at=(30, 30), diameter=8, depth=20)\n",
        "trim(post, (0, 0, 700), (0, 0, 1))\n",
    ] {
        let told = issue(&report(&format!("{post}{cut}{landing}")), occupied);
        assert_eq!(told["measured"], at_most, "{cut}");
    }

    let open = report(&format!(
        "{post}hole(post, 'z+', at=(30, 30), diameter=8, depth=20)\nfree_space('landing', (4, 4, 10), at=(128, 328, 785))\n"
    ));
    let open = issue(&open, "free_space_unverified");
    assert!(open.get("measured").is_none(), "{open:#}");
}

/// Review run 2018: a bar has one length against the longest stock, whole, as a piece
/// up to it keeps the bar's ends. A sheet has two sizes, and grain through the
/// thickness none.
#[test]
fn a_piece_no_stock_holds_gives_its_length_where_that_alone_decides() {
    let unplaced = "cutting_unplaced";
    let stud = |length: f64| {
        report(&format!(
            "bar_stock('KVH', [6000], kerf=4, trim=10)\nbox('stud', ({length}, 60, 120), material='KVH', grounded=True)\n"
        ))
    };
    let whole = stud(6000.0);
    assert!(whole.issues.iter().all(|issue| issue.kind != unplaced));
    let long = stud(6001.0);
    assert_eq!(issue(&long, unplaced)["measured"], mm(6001.0, "<=", 6000.0));
    let sheet = |size: &str, grain: &str| {
        report(&format!(
            "sheet_stock('OSB', [(2500, 1250)], grain=True)\nbox('panel', {size}, material='OSB', grounded=True{grain})\n"
        ))
    };
    for told in [
        sheet("(2600, 1300, 15)", ""),
        sheet("(600, 300, 15)", ", attributes={'grain': 'z'}"),
    ] {
        let told = issue(&told, unplaced);
        assert!(told.get("measured").is_none(), "{told:#}");
    }
}

/// Review run 2018: the value and the end of the range it passes, as given and not
/// rounded; a param of `unit=""` has no unit to tell. A refused fraction of a count
/// passes no limit, and one refused for both reasons has no one number.
#[test]
fn a_param_out_of_its_range_gives_its_value_and_the_end_it_passes() {
    let kind = "param_out_of_range";
    let block = "box('block', (10, 10, 10), grounded=True)\n";
    let slack = report(&format!(
        "param('slack', 0.0004, max=0.0001, unit='')\n{block}"
    ));
    assert_eq!(
        issue(&slack, kind)["measured"],
        json!({"value": 0.0004, "unit": "", "required": {"comparison": "<=", "value": 0.0001}})
    );
    let count = format!("param('count', 4, min=1, max=8, unit='', whole=True)\n{block}");
    let given = |value: f64| {
        let overrides = [("count".to_owned(), value)].into();
        let told = run("changes.star", &count, &overrides).unwrap().1;
        issue(&told, kind)
    };
    assert_eq!(
        given(9.0)["measured"],
        json!({"value": 9.0, "unit": "", "required": {"comparison": "<=", "value": 8.0}})
    );
    for value in [2.5, 9.5] {
        let told = given(value);
        assert!(told.get("measured").is_none(), "{told:#}");
    }

    // Only the range is widened: the value is still there, with its number.
    let narrow = format!("param('width', 5, min=10)\n{block}");
    let row = change(&between(&narrow, &narrow.replace("10)\n", "1)\n")), kind);
    assert_eq!(row["change"], "not_comparable", "{row:#}");
    assert_eq!(row["measured_before"], mm(5.0, ">=", 10.0));
    assert_eq!(row["measured_after"], json!({"value": 5.0, "unit": "mm"}));

    // So it is for a motion standing past its travel.
    let slid = |to: f64| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)\nb = box('b', (100, 100, 100), at=(100, 0, 0))\njoint(a, b, kind='motion', name='slide', motion=slide((1, 0, 0), 0, {to}), position=80)\n"
        )
    };
    let row = change(&between(&slid(50.0), &slid(90.0)), "joint_out_of_range");
    assert_eq!(row["change"], "not_comparable", "{row:#}");
    assert_eq!(row["measured_before"], mm(80.0, "<=", 50.0));
    assert_eq!(row["measured_after"], json!({"value": 80.0, "unit": "mm"}));
}

/// Review run 2020: the size of an anchorage across the member and the depth it has to
/// reach. As deep as the member as told, it is not small; cut, it is at most its box.
#[test]
fn an_anchorage_gives_its_size_across_the_member_and_the_depth_it_has_to_reach() {
    let kind = "anchorage_small";
    let told = issue(&report(&anchored(399.99)), kind);
    assert_eq!(told["measured"], mm(399.99, ">=", 400.0));
    let message = told["message"].as_str().unwrap();
    assert!(
        message.contains("is 399.99 mm") && message.contains("(400 mm)"),
        "{message}"
    );
    assert!(
        told["hint"].as_str().unwrap().contains("at least 400 mm"),
        "{told:#}"
    );
    for height in [399.9998, 400.0] {
        let whole = report(&anchored(height));
        assert!(whole.issues.iter().all(|issue| issue.kind != kind));
    }
    let bored = report(&format!(
        "{}hole(block, 'x+', at=(5, 50), diameter=4, depth=10)\n",
        anchored(100.0)
    ));
    let mut at_most = mm(100.0, ">=", 400.0);
    at_most["bound"] = json!("at_most");
    assert_eq!(issue(&bored, kind)["measured"], at_most);
}

/// A diaphragm that turns about its anchors gives how far apart they hold it, to a
/// `brace()` by one of its sheets too; no number tells why another holds nothing.
#[test]
fn a_diaphragm_gives_how_far_apart_its_anchors_hold_it_only_where_that_decides() {
    let numbers = |source: &str, reason: &str| -> Vec<Value> {
        let told = serde_json::to_value(report(source)).unwrap();
        (told["issues"].as_array().unwrap().iter())
            .filter(|issue| issue["kind"] == "declared_bracing_ignored")
            .filter(|issue| issue["message"].as_str().unwrap().contains(reason))
            .map(|issue| issue["measured"].clone())
            .collect()
    };
    let pinned = format!(
        "{DECK}{NUB}diaphragm(['deck'], anchored_to=['nub'])\nbrace(['beam 2'], by=['deck a'], edge='top')\n"
    );
    let spread = mm(14.142, ">=", 400.0);
    let braced = numbers(&pinned, "is a sheet of a diaphragm()");
    assert!(matches!(&braced[..], [one] if *one == spread), "{braced:?}");
    let all = numbers(&pinned, "so it turns about them");
    assert!(
        all.len() >= 2 && all.iter().all(|one| *one == spread),
        "{all:?}"
    );
    let loose = pinned.replace("2422), material='GL24h', grounded=True)", "2422))");
    let all = numbers(&loose, "is not declared grounded");
    assert!(!all.is_empty() && all.iter().all(Value::is_null), "{all:?}");
}

/// How far the rim goes past the end of the face it goes past most, along the round of
/// a round face; a rim that keeps to the face is no issue, also across its seam.
#[test]
fn a_hole_off_its_face_gives_how_far_its_rim_goes_past_the_edge() {
    let kind = "hole_outside_face";
    let bored = |at: &str| {
        report(&format!(
            "p = box('plate', (200, 100, 18), grounded=True)\nhole(p, 'z+', at={at}, diameter=8, depth=5)\n"
        ))
    };
    assert_eq!(
        issue(&bored("(199, 97)"), kind)["measured"],
        mm(3.0, "<=", 0.0)
    );
    assert!(bored("(196, 96)").issues.iter().all(|one| one.kind != kind));

    let round = |angle: f64, at: &str| {
        report(&format!(
            "p = revolve('p', profile=[(0, 0), (50, 0), (50, 100), (0, 100)], axis=[(0, 0), (0, 1)], angle={angle}, grounded=True)\nside = [f for f in faces(p) if f.kind == 'cylindrical'][0]\nhole(p, side, at={at}, diameter=8, depth=5)\n"
        ))
    };
    for (at, angle) in [("(2, 50)", 2.0_f64), ("(358, 50)", -2.0), ("(88, 50)", 2.0)] {
        let past = issue(&round(90.0, at), kind);
        let along = 4.0 - angle.to_radians() * 50.0;
        let told = past["measured"]["value"].as_f64().unwrap();
        assert!((told - along).abs() <= 0.001, "{at} {past:#}");
    }
    assert_eq!(
        issue(&round(360.0, "(180, 98)"), kind)["measured"],
        mm(2.0, "<=", 0.0)
    );
    let seam = round(360.0, "(0, 50)");
    assert!(
        seam.issues.iter().all(|one| one.kind != kind),
        "{:?}",
        seam.issues
    );
}
