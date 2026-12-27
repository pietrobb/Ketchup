//! Drawing annotations a program declares: texts at points, measured dimensions
//! between them, a leader and an outline. They reach the document and its file,
//! follow their tag, and are no parts.
use ketchup_application::{DocumentSession, SaveOptions, SessionSettings};
use ketchup_model::annotation::{AnnotationMark, dimension_text};
use ketchup_model::document::{CanonicalCommand, CommandBatch, RuleProgramSource};

fn apply(session: &mut DocumentSession, source: &str) -> serde_json::Value {
    let result = session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "plan.star".into(),
                source: source.into(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap();
    serde_json::to_value(&result.report).unwrap()
}

/// Two crossing markers, so the report has a collision to compare.
const PARTS: &str = "box('marker 1', (300, 300, 20), at=(-150, -150, 5))\n\
                     box('marker 2', (300, 300, 20), at=(0, 0, 5))\n";

/// A 10 x 4 m outline with five numbered points along its south side.
const PLAN: &str = "points = [(i * 2500, 0, 5) for i in range(5)]\n\
                    for i, p in enumerate(points):\n    \
                    text('S-' + ('0' + str(i + 1))[-2:], 'S-' + ('0' + str(i + 1))[-2:], at=(p[0] + 100, p[1] + 100, 5), height_mm=3.5, tags='plan')\n\
                    chain_dim('south', points, offset_mm=-1000, tags='plan')\n\
                    leader('anchor', 'M24', point=points[0], at=(-1500, -1500), tags='plan')\n\
                    polyline('outline', [(0, 0), (10000, 0), (10000, 4000), (0, 4000)], closed=True, tags='plan')\n";

#[test]
fn annotations_reach_the_document_follow_their_tag_and_are_no_parts() {
    let _turn = crate::integration_support::file_turn();
    let mut plain = DocumentSession::default();
    let without = apply(&mut plain, PARTS);
    let mut session = DocumentSession::default();
    let with = apply(&mut session, &format!("{PARTS}{PLAN}"));

    let snapshot = session.snapshot();
    let annotations = snapshot.annotations();
    let kinds = |kind: &str| annotations.iter().filter(|a| a.kind() == kind).count();
    assert_eq!(
        (
            kinds("text"),
            kinds("dimension"),
            kinds("leader"),
            kinds("line")
        ),
        (5, 4, 1, 1)
    );
    let measured = annotations
        .iter()
        .filter_map(|annotation| annotation.dimension().map(|layout| layout.value_mm))
        .collect::<Vec<_>>();
    assert_eq!(measured, [2500.0; 4]);
    assert_eq!(annotations[5].name, "south/1");
    assert_eq!(annotations[5].text().as_deref(), Some("2500"));
    assert_eq!(dimension_text(measured[0]), "2500");
    let AnnotationMark::Text { at_mm, .. } = &annotations[1].mark else {
        panic!("S-02 is a text")
    };
    assert_eq!(*at_mm, [2600.0, 100.0, 5.0]);

    // No part, no cut-list row, no collision more than the parts alone have.
    assert_eq!(snapshot.occurrences().count(), 2);
    assert_eq!(with["bom"], without["bom"]);
    assert_eq!(with["issues"], without["issues"]);
    assert_eq!(with["relations"], without["relations"]);

    // The tag shows and hides them; the file keeps them.
    let plan = snapshot
        .tags()
        .find(|tag| tag.name() == "plan")
        .unwrap()
        .id();
    assert!(annotations.iter().all(|a| a.tags.contains(&plan)));
    let proposal = session
        .plan_commands(CommandBatch::new(vec![
            CanonicalCommand::SetTagVisibility {
                id: plan,
                visible: false,
            },
        ]))
        .unwrap();
    session.apply_proposal(&proposal).unwrap();
    assert!(
        session.rule_program().is_some(),
        "hiding a tag keeps the program"
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    let reopened = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    assert_eq!(reopened.snapshot().annotations(), annotations);

    // Without them in the program they leave the document, and so does their tag.
    apply(&mut session, PARTS);
    let snapshot = session.snapshot();
    assert!(snapshot.annotations().is_empty());
    assert!(snapshot.tags().all(|tag| tag.name() != "plan"));
    session.undo().unwrap();
    assert_eq!(session.snapshot().annotations().len(), 11);
}

/// CENTAURY 16438: a dimension drawn by hand in the model a program drives keeps the
/// program, and the program applied again, with other sizes, keeps the dimension
/// while it sets its own annotations anew.
#[test]
fn a_dimension_drawn_by_hand_keeps_the_program_and_outlives_its_next_apply() {
    use ketchup_model::annotation::Annotation;
    let mut session = DocumentSession::default();
    apply(&mut session, &format!("{PARTS}{PLAN}"));
    let mut annotations = session.snapshot().annotations().to_vec();
    let by_hand = Annotation {
        name: "Kóta 1".to_owned(),
        tags: Default::default(),
        mark: AnnotationMark::Dimension {
            from_mm: [-150.0, -150.0, 25.0],
            to_mm: [150.0, -150.0, 25.0],
            offset_mm: 200.0,
            height_mm: 2.5,
            across: None,
            anchors: None,
        },
    };
    annotations.push(by_hand.clone());
    let proposal = session
        .plan_commands(CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
            annotations,
        }]))
        .unwrap();
    session.apply_proposal(&proposal).unwrap();
    assert!(
        session.rule_program().is_some(),
        "a dimension keeps the program"
    );

    apply(
        &mut session,
        &format!(
            "{}{PLAN}",
            PARTS.replace("(300, 300, 20)", "(400, 300, 20)")
        ),
    );
    assert!(session.rule_program().is_some());
    let snapshot = session.snapshot();
    let annotations = snapshot.annotations();
    assert_eq!(
        annotations.len(),
        12,
        "the program's 11 and the one by hand"
    );
    assert_eq!(annotations.last(), Some(&by_hand));

    // Without its own annotations the program lets them go, not the one by hand.
    apply(&mut session, PARTS);
    assert_eq!(session.snapshot().annotations(), [by_hand]);
}

/// Guides are the user's: they leave a document its program, and the program applied again,
/// with other sizes, leaves the guides (R1223og-SN-G2).
#[test]
fn guides_keep_the_program_and_outlive_its_next_apply() {
    use ketchup_model::guide::Guide;
    let mut session = DocumentSession::default();
    let without = apply(&mut session, PARTS);
    let guides = vec![
        Guide::line([0.0, 600.0, 0.0], [1.0, 0.0, 0.0]).unwrap(),
        Guide::Point { at_mm: [0.0; 3] },
    ];
    let proposal = session
        .plan_commands(CommandBatch::new(vec![CanonicalCommand::SetGuides {
            guides: guides.clone(),
        }]))
        .unwrap();
    session.apply_proposal(&proposal).unwrap();
    assert!(session.rule_program().is_some(), "guides keep the program");
    // The guides are in none of what the program reports of its parts.
    let with = apply(&mut session, PARTS);
    for key in ["bom", "issues", "relations"] {
        assert_eq!(with[key], without[key], "{key}");
    }
    apply(
        &mut session,
        &PARTS.replace("(300, 300, 20)", "(400, 300, 20)"),
    );
    assert!(session.rule_program().is_some());
    assert_eq!(session.snapshot().guides(), guides);
}

/// A program that takes over a document, drawn by hand or holding only guides, builds its
/// model among the guides and on the drawing that are there.
#[test]
fn guides_and_a_drawing_outlive_a_program_that_replaces_the_document() {
    use ketchup_model::document::{DefinitionId, TagId, Transform};
    use ketchup_model::guide::Guide;
    use ketchup_model::underlay::{Underlay, UnderlayId};
    let guides = vec![Guide::line([0.0, 600.0, 0.0], [1.0, 0.0, 0.0]).unwrap()];
    let source = RuleProgramSource {
        variants: Default::default(),
        file_name: "plan.star".into(),
        source: "box('a', (10, 20, 30))\n".into(),
        overrides: Default::default(),
    };
    for by_hand in [false, true] {
        let mut commands = vec![CanonicalCommand::SetGuides {
            guides: guides.clone(),
        }];
        if by_hand {
            commands.push(CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Drawn".to_owned(),
            });
            commands.push(CanonicalCommand::CreateTag {
                id: TagId(7),
                name: "Plan".to_owned(),
                visible: false,
            });
            commands.push(CanonicalCommand::upsert_underlay(Underlay {
                id: UnderlayId(1),
                name: "Plan".to_owned(),
                tag: TagId(7),
                layers: Vec::new(),
                lines_sha256: [1; 32],
                offset_mm_bits: [0; 2],
                placement: Transform::identity(),
                edits: Default::default(),
                view: Default::default(),
                code_page: None,
                raster: None,
            }));
        }
        let mut session = DocumentSession::default();
        let proposal = session.plan_commands(CommandBatch::new(commands)).unwrap();
        session.apply_proposal(&proposal).unwrap();
        let applied = session.apply_rule_program(source.clone(), true).unwrap();
        assert!(applied.replaced_document);
        let snapshot = session.snapshot();
        assert_eq!(snapshot.occurrences().count(), 1);
        assert_eq!(snapshot.guides(), guides, "by hand: {by_hand}");
        assert_eq!(snapshot.underlays().count(), usize::from(by_hand));
        assert_eq!(snapshot.tag(TagId(7)).is_some(), by_hand);
        assert_eq!(session.rule_program(), Some(&source));
    }
}

#[test]
fn an_annotation_that_cannot_be_drawn_names_its_line() {
    let mut session = DocumentSession::default();
    let error = session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "plan.star".into(),
                source: "box('a', (10, 10, 10))\ndim('d', (5, 5), (5, 5, 0))\n".into(),
                overrides: Default::default(),
            },
            false,
        )
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("dim(\"d\")"), "{error}");
    assert!(error.contains("less than 0.001 mm apart"), "{error}");
    assert!(error.contains(":2:"), "{error}");
}
