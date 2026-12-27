use ketchup_program::{Severity, run, validate};
use std::collections::BTreeMap;

/// Messages of the parts the load path reports as not carried.
fn not_carried(source: &str) -> Vec<String> {
    let model = run("load.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .0
        .model;
    validate(&model)
        .into_iter()
        .filter(|issue| issue.kind == "member_not_carried")
        .map(|issue| issue.parts[0].clone())
        .collect()
}

const POSTS: &str = "
load_path(only = [\"frame\"])
box(\"post a\", (100, 100, 2000), tags = [\"frame\"])
box(\"post b\", (100, 100, 2000), at = (2900, 0, 0), tags = [\"frame\"])
";

#[test]
fn a_beam_touching_posts_only_from_the_side_is_not_carried_until_hangers_carry_it() {
    let hanging = format!(
        "{POSTS}beam = box(\"beam\", (2800, 100, 200), at = (100, 0, 1800), tags = [\"frame\"])\n"
    );
    assert_eq!(not_carried(&hanging), ["beam"]);
    let hung = format!(
        "{hanging}joint(beam, \"post a\", kind = \"hanger\", bearing = True)
joint(beam, \"post b\", kind = \"hanger\", bearing = True)\n"
    );
    assert_eq!(not_carried(&hung), Vec::<String>::new());
    // A bearing joint carries its first part into its second, as the loads
    // read it: the posts hanging from the beam do not hold the beam up.
    let reversed = format!(
        "{hanging}joint(\"post a\", beam, kind = \"hanger\", bearing = True)
joint(\"post b\", beam, kind = \"hanger\", bearing = True)\n"
    );
    assert_eq!(not_carried(&reversed), ["beam"]);
    // A joint that only holds the beam in place carries nothing.
    let held = format!(
        "{hanging}joint(beam, \"post a\", kind = \"screw\")
joint(beam, \"post b\", kind = \"screw\")\n"
    );
    assert_eq!(not_carried(&held), ["beam"]);
}

#[test]
fn a_beam_must_rest_on_supports_on_both_sides_of_its_centre() {
    let both =
        format!("{POSTS}box(\"beam\", (3000, 100, 200), at = (0, 0, 2000), tags = [\"frame\"])\n");
    assert_eq!(not_carried(&both), Vec::<String>::new());
    // One end on a post, the other end on nothing: it would tip off.
    let one = format!(
        "{POSTS}box(\"beam\", (2000, 100, 200), at = (2500, 0, 2000), tags = [\"frame\"])\n"
    );
    assert_eq!(not_carried(&one), ["beam"]);
    // What rests on an uncarried member is not carried either.
    let stacked =
        format!("{one}box(\"block\", (100, 100, 100), at = (3500, 0, 2200), tags = [\"frame\"])\n");
    assert_eq!(not_carried(&stacked), ["beam", "block"]);
}

#[test]
fn only_members_carriers_and_the_ground_carry_members() {
    // Anything standing on the floor carries (a foundation); above it only
    // members and declared carriers do.
    let on_glass = "
load_path(only = [\"frame\"])
box(\"plate\", (1000, 100, 100), tags = [\"frame\"])
box(\"glass\", (1000, 100, 900), at = (0, 0, 100), material = \"glass\")
box(\"beam\", (1000, 100, 100), at = (0, 0, 1000), tags = [\"frame\"])
";
    assert_eq!(not_carried(on_glass), ["beam"]);
    let on_deck = on_glass
        .replace("material = \"glass\"", "tags = [\"deck\"]")
        .replace(
            "load_path(only = [\"frame\"])",
            "load_path(only = [\"frame\"], carriers = [\"deck\"])",
        );
    assert_eq!(not_carried(&on_deck), Vec::<String>::new());
    // Parts that are not members are never reported.
    let loose = "load_path(only = [\"frame\"])\nbox(\"lamp\", (100, 100, 100), at = (0, 0, 500))\n";
    assert_eq!(not_carried(loose), Vec::<String>::new());
}

#[test]
fn a_notched_member_rests_on_its_seats_although_its_side_contacts_are_larger() {
    // Seated 50 mm deep on each plate (50 x 80 mm²), with a lip down the plate's
    // inner side (80 x 80 mm²): the side contact is the larger of each pair.
    let seated = "
load_path(only = [\"frame\"])
box(\"plate a\", (500, 100, 100), at = (0, 0, 1000), grounded = True, tags = [\"frame\"])
box(\"plate b\", (500, 100, 100), at = (0, 2000, 1000), grounded = True, tags = [\"frame\"])
member = extrude(\"member\", profile = [[50, 1100], [100, 1100], [100, 1020], [150, 1020], [150, 1100],
                                        [1950, 1100], [1950, 1020], [2000, 1020], [2000, 1100], [2050, 1100],
                                        [2050, 1300], [50, 1300]],
                 distance = 80, tags = [\"frame\"])
place(member, origin = (200, 0, 0), z = (1, 0, 0), x = (0, 1, 0))
";
    assert_eq!(not_carried(seated), Vec::<String>::new());
}

#[test]
fn a_framed_wall_stacks_headers_on_the_studs_beside_the_openings_and_sills_on_cripples() {
    let wall = "
load_path(only = [\"frame\"])
buildup(\"wall\", (0, 0, 0), (1, 0, 0), (0, 0, 1), 4000,
        [{\"name\": \"frame\", \"thickness\": 140, \"spacing\": 625, \"tags\": [\"frame\"]}], height = 2600,
        openings = [(600, 0, 900, 2100), (2000, 800, 1200, 1300)])
";
    assert_eq!(not_carried(wall), Vec::<String>::new());
    let model = run("wall.star", wall, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .0
        .model;
    // The headers run over one 60 mm stud on each side.
    for (header, width) in [
        ("wall/frame/header 1", 1020.0),
        ("wall/frame/header 2", 1320.0),
    ] {
        let (min, max) = model.part(header).unwrap().world_bounds();
        assert!(
            (max[0] - min[0] - width).abs() < 1e-6,
            "{header}: {min:?} {max:?}"
        );
    }
}

/// What `ends`, applied to post `a` of a beam on two 1 m posts, leaves of its
/// support: the area the beam bears on `a` with, whether it is reported as not
/// carried and how gravely, and whether its check says that resting on `a` is
/// not verified.
fn borne(ends: &str) -> (Option<f64>, Option<Severity>, bool) {
    let source = format!(
        "load_path(only = [\"f\"])
self_weight([\"f\"])
timber_design({{\"C24\": \"C24\"}})
a = box(\"a\", (100, 100, 1000), grounded = True, material = \"C24\")
box(\"b\", (100, 100, 1000), at = (2900, 0, 0), grounded = True, material = \"C24\")
box(\"beam\", (3000, 100, 200), at = (0, 0, 1000), material = \"C24\", tags = [\"f\"])
{ends}"
    );
    let report = run("cut_support.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{ends}: {error}"))
        .1;
    let beam = (report.loads.members.iter())
        .find(|member| member.part == "beam")
        .unwrap();
    let on_a = (beam.reactions.iter()).find(|reaction| reaction.part == "a");
    let issue = (report.issues.iter())
        .find(|issue| issue.kind == "member_not_carried" && issue.parts == ["beam"]);
    (
        on_a.map(|reaction| reaction.contact_mm2.round()),
        issue.map(|issue| issue.severity),
        (beam.missing.iter())
            .any(|reason| reason.starts_with("whether beam rests on a is not verified")),
    )
}

/// Review run 1760: a post shortened by intersect() still carried the beam on
/// the end it no longer had. So did one shortened by cut(), by a turned tool, or
/// trimmed once more where it already ended.
#[test]
fn an_end_that_was_cut_away_carries_nothing() {
    let turned = |profile: &str, operation: &str| {
        format!(
            "t = revolve(\"t\", axis = [(0, 0), (0, 1)], profile = {profile}, tool = True, at = (50, 50, 0))
rotate(t, axis = (1, 0, 0), angle = 90, pivot = (50, 50, 0))
{operation}(a, t)\n"
        )
    };
    for ends in [
        "trim(a, (0, 0, 900), (0, 0, 1))\n",
        "intersect(a, box(\"t\", (100, 100, 900), tool = True))\n",
        "intersect(a, box(\"t\", (300, 300, 1000), at = (-100, -100, -100), tool = True))\n",
        "t = box(\"t\", (100, 100, 1000), tool = True)\ntrim(t, (0, 0, 900), (0, 0, 1))\nintersect(a, t)\n",
        "intersect(a, box(\"t\", (100, 100, 900), at = (0, 0, 100), tool = True))\nmirror(a, axis = \"z\")\n",
        "cut(a, profile = [(-1, -1), (101, -1), (101, 101), (-1, 101)], depth = 100, name = \"c\")\n",
        "trim(a, (0, 0, 700), (0, 0, 1))\ntrim(a, (0, 0, 1000), (0, 0, 1))\n",
        &turned("[(0, 0), (40, 0), (40, 900), (0, 900)]", "intersect"),
        &turned("[(0, 900), (200, 900), (200, 1100), (0, 1100)]", "subtract"),
    ] {
        assert_eq!(borne(ends), (None, Some(Severity::Error), false), "{ends}");
    }
}

#[test]
fn what_is_left_of_a_cut_end_carries_with_its_own_area() {
    for (ends, area) in [
        ("", 10_000.0),
        // Tools flush with the post or wider than it leave its end as it was,
        // counted once.
        ("intersect(a, box(\"t\", (100, 100, 1000), tool = True))\n", 10_000.0),
        (
            "intersect(a, box(\"t\", (300, 300, 3000), at = (-100, -100, -100), tool = True))\n",
            10_000.0,
        ),
        // Cut down to where the beam lies: the new end carries it.
        (
            "push_pull(a, face = \"z+\", distance = 300, name = \"p\")\nintersect(a, box(\"t\", (100, 100, 1000), tool = True))\n",
            10_000.0,
        ),
        ("intersect(a, box(\"t\", (50, 100, 1000), tool = True))\n", 5_000.0),
        (
            "cut(a, profile = [(-1, -1), (50, -1), (50, 101), (-1, 101)], depth = 100, name = \"c\")\n",
            5_000.0,
        ),
        (
            "t = revolve(\"t\", axis = [(0, 0), (0, 1)], profile = [(20, 0), (40, 0), (40, 1000), (20, 1000)], tool = True, at = (50, 50, 0))
rotate(t, axis = (1, 0, 0), angle = 90, pivot = (50, 50, 0))
intersect(a, t)\n",
            (std::f64::consts::PI * (1_600.0 - 400.0)).round(),
        ),
    ] {
        let (bears_on, not_carried, doubted) = borne(ends);
        assert!(
            bears_on.is_some_and(|found| (found - area).abs() <= 1.0),
            "{ends}: {bears_on:?}"
        );
        assert_eq!((not_carried, doubted), (None, false), "{ends}");
    }
}

/// How a beam on two 1 m posts lies on post `a`, placed as `a` says and shaped
/// by `ends`, which nothing declares grounded: whether it bears on it, whether
/// the beam is reported as not carried and `a` as floating, and whether the
/// beam's check says that `a` standing on the floor is not verified.
fn stood_on(a: &str, ends: &str) -> (bool, Option<Severity>, bool, bool) {
    let source = format!(
        "load_path(only = [\"f\"])
self_weight([\"f\"])
timber_design({{\"C24\": \"C24\"}})
a = {a}
box(\"b\", (100, 100, 1000), at = (2900, 0, 0), grounded = True, material = \"C24\")
box(\"beam\", (3000, 100, 200), at = (0, 0, 1000), material = \"C24\", tags = [\"f\"])
box(\"far\", (100, 100, 100), at = (0, 5000, 0))
{ends}"
    );
    let report = run("cut_foot.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{a} {ends}: {error}"))
        .1;
    let beam = (report.loads.members.iter())
        .find(|member| member.part == "beam")
        .unwrap();
    let issue = |kind: &str, part: &str| {
        (report.issues.iter()).find(|issue| issue.kind == kind && issue.parts == [part])
    };
    (
        beam.reactions.iter().any(|reaction| reaction.part == "a"),
        issue("member_not_carried", "beam").map(|issue| issue.severity),
        issue("floating_part", "a").is_some(),
        (beam.missing.iter())
            .any(|reason| reason.starts_with("whether a stands on the floor is not verified")),
    )
}

const POST: &str = "box(\"a\", (100, 100, 1000), material = \"C24\")";

/// Review run 1761: a post on the floor whose foot was cut away still stood
/// there and carried the beam, as the box it was cut from does.
#[test]
fn a_foot_that_was_cut_away_does_not_stand_on_the_floor() {
    let lost = (false, Some(Severity::Error), false, false);
    // Written without the foot, it hangs from the beam's other post.
    assert_eq!(
        stood_on(
            "box(\"a\", (100, 100, 900), at = (0, 0, 100), material = \"C24\")",
            ""
        ),
        lost
    );
    for ends in [
        "trim(a, (0, 0, 100), (0, 0, -1))\n",
        "intersect(a, box(\"t\", (100, 100, 900), at = (0, 0, 100), tool = True))\n",
        "subtract(a, box(\"t\", (300, 300, 200), at = (-100, -100, -100), tool = True))\n",
        "cut(a, profile = [(-1, -1), (101, -1), (101, 101), (-1, 101)], depth = 100, name = \"c\")\nmirror(a, axis = \"z\")\n",
        "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 1200)], tool = True, at = (0, 0, 100))\nintersect(a, t)\n",
    ] {
        let found = stood_on(POST, ends);
        assert_eq!((found.0, found.3), (false, false), "{ends}: {found:?}");
        assert!(found.1.is_some(), "{ends}: {found:?}");
    }
    for ends in [
        "trim(a, (0, 0, 100), (0, 0, -1))\n",
        "intersect(a, box(\"t\", (100, 100, 900), at = (0, 0, 100), tool = True))\n",
    ] {
        assert_eq!(stood_on(POST, ends), lost, "{ends}");
    }
}

#[test]
fn what_is_left_of_a_foot_stands_on_the_floor() {
    let stands = (true, None, false, false);
    assert_eq!(stood_on(POST, ""), stands);
    let long = "box(\"a\", (100, 100, 1200), at = (0, 0, -200), material = \"C24\")";
    let tapered = "loft(\"a\", sections = [([(20, 20), (80, 20), (80, 80), (20, 80)], -200), ([(0, 0), (100, 0), (100, 100), (0, 100)], 1000)], material = \"C24\")";
    let level = "trim(a, (0, 0, 0), (0, 0, -1))\n";
    for (a, ends) in [
        // Trimmed exactly at the floor, also where the body is not followed.
        (long, level),
        (tapered, level),
        // Half of the foot, a slot across it and what was cut higher up.
        (
            POST,
            "intersect(a, box(\"t\", (50, 100, 1000), tool = True))\n",
        ),
        (
            POST,
            "subtract(a, box(\"t\", (40, 300, 100), at = (30, -100, 0), tool = True))\n",
        ),
        (
            POST,
            "subtract(a, box(\"t\", (300, 300, 100), at = (-100, 50, 400), tool = True))\n",
        ),
        // A foot joined on again where the first was cut off.
        (
            POST,
            "trim(a, (0, 0, 100), (0, 0, -1))\nunion(a, box(\"t\", (60, 60, 200), at = (20, 20, 0), tool = True))\n",
        ),
    ] {
        let found = stood_on(a, ends);
        // A loft has no flat faces the beam is seen to lie on.
        let expected = if a == tapered {
            (found.0, found.1, false, false)
        } else {
            stands
        };
        assert_eq!(found, expected, "{a} {ends}");
    }
}

/// The foot was cut with a tool whose section is not followed: the post is
/// neither counted as standing nor reported as gone.
#[test]
fn a_foot_shaped_by_a_tool_that_is_not_followed_is_not_verified() {
    let taken = |x: i32| {
        format!(
            "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool = True, at = ({x}, 0, -100))
subtract(a, t)\n"
        )
    };
    assert_eq!(
        stood_on(POST, &taken(0)),
        (false, Some(Severity::Warning), false, true)
    );
    // It misses the post, though not the plane of its foot.
    assert_eq!(stood_on(POST, &taken(200)), (true, None, false, false));
}

/// What the floating_part warning says of a lone block beside one that stands.
#[test]
fn a_block_whose_foot_was_cut_away_floats() {
    let floats = |ends: &str| {
        let source = format!(
            "a = box(\"a\", (100, 100, 1000))\nbox(\"far\", (100, 100, 100), at = (0, 5000, 0))\n{ends}"
        );
        let model = run("float.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{ends}: {error}"))
            .0
            .model;
        (validate(&model).into_iter())
            .find(|issue| issue.kind == "floating_part")
            .map(|issue| issue.message)
    };
    assert_eq!(floats(""), None);
    assert_eq!(floats("trim(a, (0, 0, 0), (0, 0, -1))\n"), None);
    assert_eq!(
        floats("trim(a, (0, 0, 100), (0, 0, -1))\n").as_deref(),
        Some("a touches nothing anchored or resting on the floor (z = 0)")
    );
    let unknown = floats(
        "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool = True, at = (0, 0, -100))
subtract(a, t)\n",
    )
    .unwrap();
    assert!(
        unknown.starts_with("a may touch nothing anchored or resting on the floor (z = 0): whether a stands on the floor is not verified"),
        "{unknown}"
    );
}

/// A tool whose section is not followed: whether the end is still there is not
/// known, so the support is neither counted nor reported as gone.
#[test]
fn an_end_shaped_by_a_tool_that_is_not_followed_is_not_verified() {
    let tapered = |height: u32| {
        format!(
            "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], {height})], tool = True)
intersect(a, t)\n"
        )
    };
    assert_eq!(
        borne(&tapered(1_200)),
        (None, Some(Severity::Warning), true)
    );
    let taken = |x: i32| {
        format!(
            "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool = True, at = ({x}, 0, 900))
subtract(a, t)\n"
        )
    };
    assert_eq!(borne(&taken(0)), (None, Some(Severity::Warning), true));
    // It misses the post: the whole end is there.
    assert_eq!(borne(&taken(200)), (Some(10_000.0), None, false));
    // The tool ends under the beam: nothing is left there, whatever its shape.
    assert_eq!(borne(&tapered(900)), (None, Some(Severity::Error), false));
}

/// How a beam hung between two posts by bearing joints hangs on post `a`,
/// placed as `a` says and shaped by `ends`, with `joint` added to its joint
/// there: whether it bears on it, whether the beam is reported as not carried,
/// whether its check says that the joint reaching `a` is not verified, and the
/// status of the rated joint.
fn hung_on(a: &str, ends: &str, joint: &str) -> (bool, Option<Severity>, bool, String) {
    let source = format!(
        "load_path(only = [\"f\"])
self_weight([\"f\"])
timber_design({{\"C24\": \"C24\"}})
a = {a}
box(\"b\", (100, 100, 1000), at = (2900, 0, 0), grounded = True, material = \"C24\")
beam = box(\"beam\", (2800, 100, 200), at = (100, 0, 800), material = \"C24\", tags = [\"f\"])
{ends}
rating = connector_rating(load_n = 5000, basis = \"allowable\", source = \"test\")
joint(beam, \"a\", kind = \"hanger\", bearing = True, rating = rating, name = \"at a\"{joint})
joint(beam, \"b\", kind = \"hanger\", bearing = True, rating = rating, name = \"at b\")\n"
    );
    let report = run("cut_hanger.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{a} {ends}: {error}"))
        .1;
    let beam = (report.loads.members.iter())
        .find(|member| member.part == "beam")
        .unwrap();
    let issue = (report.issues.iter())
        .find(|issue| issue.kind == "member_not_carried" && issue.parts == ["beam"]);
    let check = (report.joints.iter())
        .find(|check| check.joint == "at a")
        .unwrap();
    (
        beam.reactions.iter().any(|reaction| reaction.part == "a"),
        issue.map(|issue| issue.severity),
        (beam.missing.iter()).any(|reason| {
            reason.starts_with("whether joint at a reaches from beam to a is not verified")
        }),
        check.status.to_string(),
    )
}

const HANGER_POST: &str = "box(\"a\", (100, 100, 1000), grounded = True, material = \"C24\")";
const ROUND_POST: &str = "extrude(\"a\", profile = [[\"r1\", [100, 50], [0, 50], {\"through\": (50, 100)}], [\"r2\", [0, 50], [100, 50], {\"through\": (50, 0)}]], distance = 1000, grounded = True, material = \"C24\")";

/// Review run 1762: a beam went on hanging by its bearing joint from a post cut
/// off 100 mm under it, and the rated joint passed.
#[test]
fn a_bearing_joint_does_not_carry_across_what_was_cut_away() {
    let lost = (
        false,
        Some(Severity::Error),
        false,
        "not_verified".to_owned(),
    );
    let trimmed = "trim(a, (0, 0, 700), (0, 0, 1))\n";
    let short = "box(\"a\", (100, 100, 700), grounded = True, material = \"C24\")";
    for (a, ends, joint) in [
        (HANGER_POST, trimmed, ""),
        (HANGER_POST, trimmed, ", fasteners = [(100, 50, 900)]"),
        (
            HANGER_POST,
            "trim(a, (0, 0, 780), (0, 0, 1))\n",
            ", max_gap = 19",
        ),
        (short, "", ""),
        (short, "", ", fasteners = [(100, 50, 900)]"),
        (ROUND_POST, trimmed, ""),
        (
            HANGER_POST,
            "intersect(a, box(\"t\", (100, 100, 700), tool = True))\n",
            "",
        ),
        (
            HANGER_POST,
            "cut(a, profile = [(-1, -1), (101, -1), (101, 101), (-1, 101)], depth = 300, name = \"c\")\n",
            "",
        ),
        // Only the side the beam ends at is gone, or the end of the beam.
        (
            HANGER_POST,
            "subtract(a, box(\"t\", (50, 100, 300), at = (50, 0, 700), tool = True))\n",
            "",
        ),
        (HANGER_POST, "trim(beam, (150, 0, 0), (-1, 0, 0))\n", ""),
    ] {
        assert_eq!(hung_on(a, ends, joint), lost, "{a} {ends} {joint}");
    }
}

#[test]
fn a_bearing_joint_carries_where_its_parts_are_within_its_gap() {
    let holds = (true, None, false, "pass".to_owned());
    for (a, ends, joint) in [
        (HANGER_POST, "", ""),
        (HANGER_POST, "", ", fasteners = [(100, 50, 900)]"),
        // What is cut off elsewhere, or only in part.
        (HANGER_POST, "trim(a, (0, 0, 900), (0, 0, 1))\n", ""),
        (
            HANGER_POST,
            "subtract(a, box(\"t\", (50, 100, 300), at = (0, 0, 700), tool = True))\n",
            "",
        ),
        (ROUND_POST, "", ""),
        (ROUND_POST, "trim(a, (0, 0, 900), (0, 0, 1))\n", ""),
        // The hanger reaches across the gap it is allowed.
        (
            "box(\"a\", (97, 100, 1000), grounded = True, material = \"C24\")",
            "",
            ", max_gap = 3",
        ),
        (
            HANGER_POST,
            "trim(a, (97, 0, 0), (1, 0, 0))\n",
            ", max_gap = 3",
        ),
        (
            HANGER_POST,
            "trim(a, (0, 0, 780), (0, 0, 1))\n",
            ", max_gap = 20",
        ),
    ] {
        assert_eq!(hung_on(a, ends, joint), holds, "{a} {ends} {joint}");
    }
}

/// Where the shape is not followed, the joint is neither counted nor lost.
#[test]
fn a_bearing_joint_at_a_shape_that_is_not_followed_is_not_verified() {
    let taken = "t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 400)], tool = True, at = (0, 0, 700))
subtract(a, t)\n";
    let doubted = (
        false,
        Some(Severity::Warning),
        true,
        "not_verified".to_owned(),
    );
    assert_eq!(hung_on(HANGER_POST, taken, ""), doubted);
}
