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
