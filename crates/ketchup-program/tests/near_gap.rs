//! Parts that almost touch are named unless the program states the gap.
use ketchup_program::{ExactPair, ExactShapes, Issue, exact_candidates, refine, run};

/// A shelf between two sides, `gap` mm short of the right one.
fn shelf(gap: f64, more: &str) -> Vec<Issue> {
    let source = format!(
        "left=box('left',(18,300,700),grounded=True)\nright=box('right',(18,300,700),at=(582,0,0),grounded=True)\nshelf=box('shelf',({},300,18),at=(18,0,300))\n{more}",
        564.0 - gap
    );
    let (_, report) = run("shelf.star", &source, &Default::default()).unwrap();
    gaps(report.issues)
}

fn gaps(issues: Vec<Issue>) -> Vec<Issue> {
    (issues.into_iter())
        .filter(|issue| issue.kind.starts_with("near_gap"))
        .collect()
}

#[test]
fn a_shelf_a_hair_short_of_its_side_is_named_with_the_gap_and_the_place() {
    let issues = shelf(0.3, "");
    assert_eq!(issues.len(), 1, "{issues:?}");
    let issue = &issues[0];
    assert_eq!(issue.kind, "near_gap");
    assert_eq!(issue.parts, ["right", "shelf"]);
    assert!(issue.message.contains("0.3 mm apart"), "{issue:?}");
    let (min, max) = issue.where_mm.unwrap();
    assert!((min[0] - 581.7).abs() < 1e-6 && (max[0] - 582.0).abs() < 1e-6);
    assert!(
        issue.hint.contains("expect_gap(\"right\", \"shelf\", 0.3)"),
        "{issue:?}"
    );
}

#[test]
fn touching_parts_a_real_clearance_and_a_stated_gap_are_not_named() {
    for (gap, more) in [
        (0.0, ""),
        (0.005, ""),
        (1.0, ""),
        (3.0, ""),
        (0.3, "expect_gap(shelf,right,0.3)"),
        (0.3, "joint(shelf,right,kind='shelf pin',max_gap=1)"),
    ] {
        let issues = shelf(gap, more);
        assert!(issues.is_empty(), "{gap} {more}: {issues:?}");
    }
}

#[test]
fn many_equal_slips_are_listed_up_to_a_limit_that_says_so() {
    let source = "for i in range(150):\n    box('board '+str(i),(100,20,300),at=(i*100.5,0,0))\n";
    let (_, report) = run("boards.star", source, &Default::default()).unwrap();
    let issues = gaps(report.issues);
    assert_eq!(issues.len(), 101);
    assert!(
        issues
            .iter()
            .any(|issue| issue.parts.is_empty() && issue.message.contains("more than 100"))
    );
}

#[test]
fn solids_that_are_not_their_boxes_are_measured_before_the_gap_is_named() {
    // The box of the slanted plate is 0.4 mm from the post.
    let source = "post=box('post',(50,50,500))\nplate=extrude('plate',profile=[(50.4,0),(150,0),(150,100)],distance=20)\n";
    let (evaluated, report) = run("plate.star", source, &Default::default()).unwrap();
    assert_eq!(
        exact_candidates(&evaluated.model)
            .into_iter()
            .collect::<Vec<_>>(),
        ["plate", "post"]
    );
    let unmeasured = gaps(report.issues);
    assert_eq!(unmeasured.len(), 1, "{unmeasured:?}");
    assert_eq!(unmeasured[0].kind, "near_gap_unverified");
    for (distance_mm, named) in [(0.4, true), (7.0, false)] {
        let mut exact = ExactShapes::default();
        exact.insert(
            "post",
            "plate",
            ExactPair {
                distance_mm: Some(distance_mm),
                ..ExactPair::default()
            },
        );
        let issues = gaps(refine(&evaluated.model, &exact).issues);
        assert_eq!(!issues.is_empty(), named, "{issues:?}");
        assert!(issues.iter().all(|issue| issue.kind == "near_gap"));
    }
}
