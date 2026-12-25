use ketchup_program::{Issue, run};
use std::collections::BTreeMap;

fn failures(source: &str) -> Vec<Issue> {
    run("test.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
        .issues
        .into_iter()
        .filter(|issue| issue.kind == "expectation_failed")
        .collect()
}

fn messages(source: &str) -> Vec<String> {
    failures(source)
        .into_iter()
        .map(|issue| issue.message)
        .collect()
}

// A tilted back stood on a turned seat by relation, as in P2.
const CHAIR: &str = "seat = box(\"seat\", (400, 380, 30), at = (100, 50, 420))\n\
rotate(seat, axis = (0, 0, 1), angle = 30, pivot = (300, 240, 0))\n\
back = box(\"back\", (360, 20, 400))\n\
rotate(back, axis = (1, 0, 0), angle = -12)\n\
rotate(back, axis = (0, 0, 1), angle = 30)\n\
on(back, seat, align = \"y+\", center = \"x\")\n";

#[test]
fn intent_that_holds_on_rotated_parts_reports_nothing() {
    let source = format!(
        "{CHAIR}\
         expect_contact(back, seat)\n\
         expect_flush(back, seat, \"y+\")\n\
         expect_symmetric(back, back, seat, axis = \"x\")\n\
         expect_gap(seat, back, 0)\n"
    );
    assert_eq!(messages(&source), Vec::<String>::new());
}

/// A condition measured along a face the part does not have used to be skipped,
/// so the intent looked met.
#[test]
fn intent_along_a_face_the_part_lacks_is_an_error_not_a_pass() {
    let source = "a = box(\"a\", (100, 100, 18))\n\
         expect(\"reach\", terms = [(1, (\"reach\", a, (a, \"no_such_face\")))], value = 5)\n";
    let issues = run("test.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
        .issues;
    let unmeasurable: Vec<_> = issues
        .iter()
        .filter(|issue| issue.kind == "expectation_unmeasurable")
        .collect();
    assert_eq!(unmeasurable.len(), 1, "{issues:#?}");
    assert_eq!(unmeasurable[0].severity, ketchup_program::Severity::Error);
    assert_eq!(unmeasurable[0].parts, ["a"]);
}

#[test]
fn intent_is_measured_after_the_whole_program() {
    // Stated before the move that makes it true.
    let source = "a = box(\"a\", (100, 100, 18))\n\
         b = box(\"b\", (100, 100, 18), at = (300, 0, 0))\n\
         expect_contact(b, a, face = \"x+\")\n\
         on(b, a, face = \"x+\")\n";
    assert_eq!(messages(source), Vec::<String>::new());
}

#[test]
fn broken_intent_is_an_error_with_measured_and_required_numbers() {
    let source = format!(
        "{CHAIR}\
         move(back, by = (0, 0, 5))\n\
         expect_contact(back, seat)\n"
    );
    let failed = failures(&source);
    assert_eq!(failed.len(), 1, "{failed:#?}");
    let issue = &failed[0];
    assert_eq!(issue.severity, ketchup_program::Severity::Error);
    assert_eq!(issue.parts, ["back", "seat"]);
    assert!(
        issue
            .message
            .starts_with("back touches seat: measured 5 mm, required == 0 mm"),
        "{}",
        issue.message
    );
    assert!(!issue.hint.is_empty());
}

#[test]
fn flush_on_a_rotated_target_reports_how_far_the_part_sticks_out() {
    let source = format!(
        "{CHAIR}\
         move(back, by = vec_scale(face_normal(seat, \"y+\"), 7))\n\
         expect_flush(back, seat, \"y+\")\n"
    );
    assert_eq!(
        messages(&source),
        ["back flush with seat y+: measured 7 mm, required == 0 mm (tolerance 0.1 mm)"]
    );
}

#[test]
fn gap_contact_face_symmetry_and_inside_each_fail_with_their_numbers() {
    let base = "top = box(\"top\", (1000, 600, 25), at = (0, 0, 700))\n\
         left = box(\"left\", (60, 60, 700), at = (40, 40, 0))\n\
         right = box(\"right\", (60, 60, 700), at = (890, 40, 0))\n\
         door = box(\"door\", (400, 18, 500), at = (103, 40, 50))\n\
         drawer = box(\"drawer\", (300, 500, 80), at = (350, 50, 610))\n";
    let holds = format!(
        "{base}expect_contact(left, top, face = \"z-\")\n\
         expect_gap(door, left, 3)\n\
         expect_inside(drawer, top)\n"
    );
    // The drawer is not inside the top: it only sits under it.
    assert_eq!(
        messages(&holds),
        ["drawer inside top at z-: measured 90 mm, required <= 0 mm (tolerance 0.1 mm)"]
    );
    let broken = format!(
        "{base}expect_gap(door, left, 2)\n\
         expect_symmetric(left, right, top)\n\
         expect_contact(door, top, face = \"z-\")\n"
    );
    assert_eq!(
        messages(&broken),
        [
            "door is 2 mm from left: measured 3 mm, required == 2 mm (tolerance 0.1 mm)",
            "left and right symmetric about top: measured -10 mm, required == 0 mm (tolerance 0.1 mm)",
            "door touches top: measured 150 mm, required == 0 mm (tolerance 0.1 mm)",
            "door touches top on z-: measured 0 mm², required > 0 mm² (tolerance 0 mm²)",
        ]
    );
}

#[test]
fn raw_expect_compares_any_sum_of_measures() {
    let source = "seat = box(\"seat\", (400, 400, 30), at = (0, 0, 420))\n\
         expect(\"seat height\", terms = [(1, (\"reach\", seat, (0, 0, 1)))], value = 450)\n\
         expect(\"seat thickness\", terms = [(1, (\"reach\", seat, (seat, \"z+\"))), (1, (\"reach\", seat, (seat, \"z-\")))], op = \">=\", value = 40)\n";
    assert_eq!(
        messages(source),
        ["seat thickness: measured 30 mm, required >= 40 mm (tolerance 0.1 mm)"]
    );
    let error = run(
        "bad.star",
        "a = box(\"a\", (1, 1, 1))\nexpect(\"x\", terms = [(1, (\"volume\", a))])\n",
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.message.contains("measure must be"),
        "{}",
        error.message
    );
}

fn stated(source: &str) -> Vec<(String, String, String)> {
    run("test.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .1
        .issues
        .into_iter()
        .filter(|issue| issue.kind.starts_with("expectation"))
        .map(|issue| (issue.kind.to_owned(), issue.message, issue.hint))
        .collect()
}

/// Review run 1753: a post trimmed 100 mm short of the panel was level with
/// it by its uncut body, and one trimmed level stuck out by 200 mm.
#[test]
fn how_far_a_trimmed_part_reaches_is_measured_after_the_trim() {
    let post = |height: u32, cut: &str| {
        format!(
            "panel = box('panel', (600, 18, 800))\n\
             post = box('post', (60, 60, {height}), at = (700, 0, 0))\n\
             {cut}\n\
             expect_flush(post, panel, 'z+')\n"
        )
    };
    let short = "post flush with panel z+: measured -100 mm, required == 0 mm (tolerance 0.1 mm)";
    for cut in [
        "trim(post, (0, 0, 700), (0, 0, 1))",
        "split(post, (0, 0, 700), (0, 0, 1))",
        "pocket(post, 'z+', rect = (0, 0, 60, 60), depth = 100)",
        "intersect(post, box('keep', (100, 100, 700), at = (690, -10, 0), tool = True))",
    ] {
        assert_eq!(messages(&post(800, cut)), [short], "{cut}");
    }
    for cut in [
        "trim(post, (0, 0, 800), (0, 0, 1))",
        // The other piece is the one above.
        "split(post, (0, 0, 800), (0, 0, 1))",
        // Two trims whose second only spans what the first left.
        "trim(post, (0, 0, 900), (0, 0, 1))\ntrim(post, (0, 0, 800), (0, 0, 1))",
        // A slanted end whose upper edge is level.
        "trim(post, (700, 0, 800), (1, 0, 1))",
    ] {
        assert_eq!(stated(&post(1000, cut)), [], "{cut}");
    }
    // A cut that leaves part of the end leaves the reach.
    for cut in [
        "hole(post, 'z+', at = (30, 30), diameter = 20, depth = 50)",
        "pocket(post, 'z+', rect = (0, 0, 30, 60), depth = 100)",
        "trim(post, (700, 0, 40), (0, 0, -1))",
        "trim(post, (760, 0, 780), (1, 0, 1))",
        "fillet(post, edges = [('x+', 'z+'), ('x-', 'z+')], radius = 10)",
        "mirror(post, axis = 'z')\ntrim(post, (0, 0, 10), (0, 0, -1))",
    ] {
        assert_eq!(stated(&post(800, cut)), [], "{cut}");
    }
}

/// What the program cannot follow is neither met nor failed, and the advice
/// names conditions that are measured.
#[test]
fn an_end_shaped_by_a_curved_tool_leaves_its_reach_unverified() {
    let source = "panel = box('panel', (600, 18, 800))\n\
         post = box('post', (60, 60, 800), at = (700, 0, 0))\n\
         bite = extrude('bite', profile = [(-5, 0), (35, -40), (75, 0)], distance = 80, tool = True)\n\
         place(bite, origin = (695, 70, 800), z = (0, -1, 0), x = (1, 0, 0))\n\
         subtract(post, bite)\n";
    let level = format!("{source}expect_flush(post, panel, 'z+')\n");
    let found = stated(&level);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "expectation_unverified", "{found:?}");
    assert!(found[0].1.contains("how far post reaches"), "{found:?}");
    assert!(found[0].2.contains("expect_gap"), "{found:?}");
    // The body never reaches further than before it was cut.
    let higher = format!(
        "{source}expect('high', terms = [(1, ('reach', post, (0, 0, 1)))], op = '>=', value = 900)\n\
         expect('low', terms = [(1, ('reach', post, (0, 0, 1)))], op = '<=', value = 800)\n"
    );
    assert_eq!(
        messages(&higher),
        ["high: at most 800 mm by the bounding boxes, required >= 900 mm (tolerance 0.1 mm)"]
    );
    assert_eq!(stated(&higher).len(), 1);
}
