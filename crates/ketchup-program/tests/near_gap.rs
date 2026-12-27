//! Parts that almost touch are named unless the program states the gap.
use ketchup_program::{ExactPair, ExactShapes, Issue, exact_candidates, refine, run};

/// A shelf between two sides, `gap` mm short of the right one.
fn report(gap: f64, more: &str) -> Vec<Issue> {
    let source = format!(
        "left=box('left',(18,300,700),grounded=True)\nright=box('right',(18,300,700),at=(582,0,0),grounded=True)\nshelf=box('shelf',({},300,18),at=(18,0,300))\n{more}",
        564.0 - gap
    );
    let (_, report) = run("shelf.star", &source, &Default::default()).unwrap();
    report.issues
}

fn shelf(gap: f64, more: &str) -> Vec<Issue> {
    gaps(report(gap, more))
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

/// A joint across a reveal bounds the gap from above only (capability review 1777).
#[test]
fn a_joint_across_a_wider_reveal_does_not_say_a_hair_is_meant() {
    let wide = "joint(shelf,right,kind='hinge',max_gap=3)";
    assert_eq!(shelf(0.3, wide).len(), 1);
    assert!(shelf(2.0, wide).is_empty());
    let stated = format!("{wide}\nexpect_gap(shelf,right,0.3)");
    assert!(shelf(0.3, &stated).is_empty());
}

/// Only a condition that pins the gap says a hair is meant (capability review 1779).
#[test]
fn a_condition_a_hair_happens_to_meet_does_not_say_it_is_meant() {
    let reveal =
        |rest: &str| format!("expect('reveal',terms=[(1,('distance',shelf,right))],{rest})");
    for (more, named) in [
        (reveal("op='<=',value=3"), true),
        (reveal("op='>=',value=0.2"), true),
        (reveal("op='>',value=0"), true),
        (reveal("value=2,tolerance=1.9"), true),
        (reveal("op='<=',value=0.5,tolerance=3"), true),
        (reveal("op='<=',value=0.5"), false),
        ("expect_gap(shelf,right,0.3)".to_owned(), false),
    ] {
        assert_eq!(shelf(0.3, &more).len(), usize::from(named), "{more}");
    }
    // The stated clearance is an error of its own here.
    for more in [
        reveal("op='>=',value=2"),
        "expect_gap(shelf,right,2)".to_owned(),
        "expect_contact(shelf,right)".to_owned(),
    ] {
        let issues = report(0.3, &more);
        assert!(
            (issues.iter()).any(|issue| issue.kind == "expectation_failed"),
            "{more}"
        );
        assert!(gaps(issues).is_empty(), "{more}");
    }
}

/// Two reveals only compared with each other may both be a slip.
#[test]
fn equal_reveals_do_not_say_a_hair_is_meant() {
    let source = "left=box('left',(18,300,700),grounded=True)\nright=box('right',(18,300,700),at=(582,0,0),grounded=True)\ndoor=box('door',(563.4,18,600),at=(18.3,0,50))\nexpect('equal reveals',terms=[(1,('distance',door,left)),(-1,('distance',door,right))])\n";
    let (_, report) = run("door.star", source, &Default::default()).unwrap();
    assert!(report.issues.iter().all(|i| i.kind != "expectation_failed"));
    assert_eq!(gaps(report.issues).len(), 2);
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

/// A pair 0.3 mm apart shared as the component `unit`; `stated` comes before it.
fn unit(stated: &str, more: &str) -> Vec<Vec<String>> {
    let source = format!(
        "left=box('left',(100,20,300),grounded=True)\nright=box('right',(100,20,300),at=(100.3,0,0),grounded=True)\n{stated}\nunit=component('unit',[left,right],grounded=True)\n{more}"
    );
    let (_, report) = run("unit.star", &source, &Default::default()).unwrap();
    gaps(report.issues)
        .into_iter()
        .map(|issue| issue.parts)
        .collect()
}

/// An instance is the same rigid geometry (capability review 1810).
#[test]
fn a_gap_stated_in_a_component_is_meant_in_every_instance() {
    let two = "instance('two',unit,at=(0,1000,0))\n";
    let gap = "expect_gap(left,right,0.3)";
    assert_eq!(
        unit("", two),
        [["left", "right"], ["two/left", "two/right"]]
    );
    for stated in [gap, "joint(left,right,kind='pin',max_gap=1)"] {
        assert!(unit(stated, two).is_empty(), "{stated}");
    }
    assert!(unit("", &format!("{two}{gap}\n")).is_empty());
    // An instance in a component of its own, and a slash in an instance's name.
    let nested = "inner=instance('row/1',unit,at=(0,1000,0))\nouter=component('outer',[inner],grounded=True)\ninstance('far',outer,at=(0,1000,0))\n";
    assert!(unit(gap, nested).is_empty());
    assert_eq!(unit("", nested).len(), 3);
    // A slip declared after many instances is still named.
    let many = "for i in range(1,102):\n    instance('unit '+str(i),unit,at=(0,1000*i,0))\nbox('slip a',(100,20,300),at=(5000,0,0))\nbox('slip b',(100,20,300),at=(5100.3,0,0))\n";
    assert_eq!(unit(gap, many), [["slip a", "slip b"]]);
}

/// What a component says of its own members says nothing of its neighbours.
#[test]
fn a_gap_stated_in_a_component_says_nothing_of_the_parts_around_it() {
    let gap = "expect_gap(left,right,0.3)";
    let side_by_side =
        "instance('two',unit,at=(200.6,0,0))\ninstance('three',unit,at=(401.2,0,0))\n";
    assert_eq!(
        unit(gap, side_by_side),
        [["right", "two/left"], ["two/right", "three/left"]]
    );
    // Named as if it were of the instance, but no member of the component.
    let outsider =
        "instance('two',unit,at=(0,1000,0))\nbox('two/right side',(50,20,300),at=(0,1020.3,0))\n";
    assert_eq!(unit(gap, outsider), [["two/left", "two/right side"]]);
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

/// A box 0.3 mm from both legs of an angle, whose box holds all of it.
const ANGLE: &str = "bracket=extrude('bracket',profile=[(0,0),(200,0),(200,18),(18,18),(18,200),(0,200)],distance=100,grounded=True)\nshelf=box('shelf',(100,100,100),at=(18.3,18.3,0),grounded=True)\n";

#[test]
fn a_part_inside_the_box_of_an_angle_is_asked_on_the_exact_solids() {
    let (evaluated, report) = run("angle.star", ANGLE, &Default::default()).unwrap();
    // Not measured yet: the overlap of the boxes says so once.
    assert!(gaps(report.issues.clone()).is_empty());
    assert!((report.issues.iter()).any(|issue| issue.kind == "collision_unverified"));
    for (distance_mm, kinds) in [
        (Some(0.3), vec!["near_gap"]),
        (Some(0.0), vec![]),
        (Some(7.0), vec![]),
        (None, vec!["near_gap_unverified"]),
    ] {
        let mut exact = ExactShapes::default();
        exact.insert(
            "bracket",
            "shelf",
            ExactPair {
                distance_mm,
                ..ExactPair::default()
            },
        );
        let issues = gaps(refine(&evaluated.model, &exact).issues);
        let named: Vec<_> = issues.iter().map(|issue| issue.kind).collect();
        assert_eq!(named, kinds, "{distance_mm:?}: {issues:?}");
        for issue in issues.iter().filter(|issue| issue.kind == "near_gap") {
            assert_eq!(issue.parts, ["bracket", "shelf"]);
            assert!(issue.message.contains("0.3 mm apart"), "{issue:?}");
            assert!(!issue.hint.contains("along ("), "{issue:?}");
        }
    }
}
