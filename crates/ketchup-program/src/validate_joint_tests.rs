use super::*;

/// A joint whose boxes touch is settled by the boxes, and support groups
/// jointed parts before measuring contacts, so no face of either is measured
/// (a 142-part model with 66 joints spent 10 s on them in a debug build).
#[test]
fn touching_jointed_parts_are_checked_without_measuring_faces() {
    let source = "\
a = box(\"a\", (600, 400, 18))
b = box(\"b\", (600, 18, 400), at = (0, 0, 18))
joint(a, b, kind = \"glue\")
";
    let model = crate::evaluate("joint.star", source, &std::collections::BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let mut faces = ContactFaces::default();
    let issues = validate_with_faces(&model, &ExactShapes::default(), &mut faces);
    let kinds: Vec<_> = issues.iter().map(|issue| issue.kind).collect();
    assert!(!kinds.contains(&"joint_without_contact"), "{kinds:?}");
    assert!(!kinds.contains(&"floating_part"), "{kinds:?}");
    assert_eq!(faces.parts_measured(), 0);
}

/// Review run 1762: a bearing joint at a post cut by a tool that is not
/// followed is doubtful until the solids are measured; then the measure tells.
#[test]
fn a_measured_bearing_joint_carries_or_not() {
    let source = "\
load_path(only = [\"f\"])
a = box(\"a\", (100, 100, 1000), grounded = True)
box(\"b\", (100, 100, 1000), at = (2900, 0, 0), grounded = True)
beam = box(\"beam\", (2800, 100, 200), at = (100, 0, 800), tags = [\"f\"])
t = loft(\"t\", sections = [([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 400)], tool = True, at = (0, 0, 700))
subtract(a, t)
joint(beam, a, kind = \"hanger\", bearing = True)
joint(beam, \"b\", kind = \"hanger\", bearing = True)
";
    let model = crate::evaluate("joint.star", source, &std::collections::BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    for (distance_mm, expected) in [
        (None, Some(Severity::Warning)),
        (Some(0.0), None),
        (Some(20.0), Some(Severity::Error)),
    ] {
        let mut exact = ExactShapes::default();
        if distance_mm.is_some() {
            let pair = crate::ExactPair {
                distance_mm,
                ..crate::ExactPair::default()
            };
            exact.insert("a", "beam", pair);
        }
        let found = validate_with_faces(&model, &exact, &mut ContactFaces::default())
            .into_iter()
            .find(|issue| issue.kind == "member_not_carried")
            .map(|issue| issue.severity);
        assert_eq!(found, expected, "{distance_mm:?}");
    }
}

/// R1126ac P3 (row 6): a joint of two cubes that meet only along an edge, or
/// only at a corner, is a joint without contact; cubes face to face stay
/// joined. Still no face is measured.
#[test]
fn a_joint_of_cubes_meeting_only_at_an_edge_or_a_corner_is_reported() {
    for (at, reported) in [
        ("(10, 10, 0)", true),
        ("(10, 10, 10)", true),
        ("(10, 0, 0)", false),
        ("(10, 5, 0)", false),
    ] {
        let source = format!(
            "a = box(\"a\", (10, 10, 10))\nb = box(\"b\", (10, 10, 10), at = {at})\njoint(a, b, kind = \"glue\")\n"
        );
        let model = crate::evaluate("joint.star", &source, &std::collections::BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        let mut faces = ContactFaces::default();
        let issues = validate_with_faces(&model, &ExactShapes::default(), &mut faces);
        let joint = issues
            .iter()
            .find(|issue| issue.kind == "joint_without_contact");
        assert_eq!(joint.is_some(), reported, "{at}: {issues:#?}");
        if let Some(joint) = joint {
            assert_eq!(joint.severity, Severity::Error);
            assert!(
                joint.message.contains("only at an edge or a corner"),
                "{}",
                joint.message
            );
        }
        assert_eq!(faces.parts_measured(), 0, "{at}");
    }
}
