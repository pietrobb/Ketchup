//! A plan made by a program exports to DXF: profiles lifted off z = 0 in a
//! plane parallel to XY are drawn where they lie in plan, and the program's
//! annotations as TEXT, DIMENSION and POLYLINE on the layer of their tag.
use ketchup_application::DocumentSession;
use ketchup_manufacturing::dxf_export::{
    DxfProfileExport, DxfProfileExportError, export_visible_plan_dxf, export_visible_profiles_dxf,
};
use ketchup_model::annotation::anchor::{DimensionAnchors, anchor_at};
use ketchup_model::annotation::follow::followed;
use ketchup_model::annotation::{Annotation, AnnotationMark, DecimalMark};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, InstancePath, ProfileSegment, RuleProgramSource, Snapshot,
    Transform,
};
use ketchup_model::import::{DxfImportOptions, inspect_dxf};

/// The plan with the dimensions where they are without an evaluated body.
fn plan_dxf(
    snapshot: &Snapshot,
    scale: f64,
    separator: DecimalMark,
) -> Result<DxfProfileExport, DxfProfileExportError> {
    let annotations = followed(snapshot, &Default::default());
    export_visible_plan_dxf(snapshot, &annotations, scale, separator)
}

fn applied(source: &str) -> (DocumentSession, serde_json::Value) {
    let mut session = DocumentSession::default();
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
    let report = serde_json::to_value(&result.report).unwrap();
    (session, report)
}

#[test]
fn a_profile_extruded_above_the_floor_exports_where_it_lies_in_plan() {
    // As the reported anchor plan: a marker extruded from z = 5 next to a box on the floor.
    let (session, _) = applied(
        "extrude('marker', profile=[(-50, -10), (50, -10), (50, 10), (-50, 10)], distance=20, at=(1000, 2000, 5))\n\
         box('outline', (3000, 40, 5), at=(0, 0, 0))\n",
    );
    let exported = export_visible_profiles_dxf(&session.snapshot()).unwrap();
    let inspected = inspect_dxf(&exported.dxf, DxfImportOptions::new(None)).unwrap();
    let mut corners = inspected
        .profiles()
        .iter()
        .map(|profile| {
            let mut points = profile
                .segments()
                .iter()
                .map(|segment| match segment {
                    ProfileSegment::Line { start_mm, .. } => start_mm.map(f64::round),
                    other => panic!("both outlines are straight: {other:?}"),
                })
                .collect::<Vec<_>>();
            points.sort_by(|a, b| a.partial_cmp(b).unwrap());
            points
        })
        .collect::<Vec<_>>();
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        corners,
        [
            vec![[0.0, 0.0], [0.0, 40.0], [3000.0, 0.0], [3000.0, 40.0]],
            vec![
                [950.0, 1990.0],
                [950.0, 2010.0],
                [1050.0, 1990.0],
                [1050.0, 2010.0]
            ],
        ]
    );
    assert!(
        exported.loss_report.contains("elevated_profile_count=1"),
        "{}",
        exported.loss_report
    );
}

/// Měchenice 2026-11-02 MECH-9: one pipe standing upright made the whole plan
/// fail. The plan leaves that part out, names it, and draws everything else.
#[test]
fn a_part_whose_profile_is_not_parallel_to_xy_is_left_out_of_the_plan_and_named() {
    let (session, _) = applied(
        "box('floor', (3000, 40, 5), at=(0, 0, 0))\n\
         pipe = extrude('pipe', profile=[(-50, -50), (50, -50), (50, 50), (-50, 50)], distance=700, at=(1000, 1000, 0))\n\
         rotate(pipe, axis=(1, 0, 0), angle=90, pivot=(1000, 1000, 0))\n",
    );
    let exported = export_visible_profiles_dxf(&session.snapshot()).unwrap();
    let inspected = inspect_dxf(&exported.dxf, DxfImportOptions::new(None)).unwrap();
    assert_eq!(inspected.profiles().len(), 1, "only the floor is drawn");
    assert_eq!(exported.omitted_parts, ["pipe"]);
    for line in [
        "omitted_part_count=1",
        "omitted_parts=pipe",
        "profile_count=1",
    ] {
        assert!(
            exported.loss_report.lines().any(|found| found == line),
            "{line} in {}",
            exported.loss_report
        );
    }

    // The part is named as the model names it, not as its definition (review
    // 2026-11-04 P3 drawings): renamed, the pipe is reported as the riser it is.
    let snapshot = session.snapshot();
    let pipe = snapshot
        .occurrences()
        .find(|occurrence| occurrence.name() == "pipe")
        .unwrap()
        .id();
    let renamed = snapshot
        .preview_batch(&CommandBatch::new(vec![CanonicalCommand::RenameEntity {
            id: pipe,
            name: "riser north".into(),
        }]))
        .unwrap();
    assert_eq!(
        export_visible_profiles_dxf(&renamed).unwrap().omitted_parts,
        ["riser north"]
    );

    // With nothing else to draw the plan is still refused, naming the part.
    let (pipe_only, _) = applied(
        "pipe = extrude('pipe', profile=[(-50, -50), (50, -50), (50, 50), (-50, 50)], distance=700)\n\
         rotate(pipe, axis=(1, 0, 0), angle=90, pivot=(0, 0, 0))\n",
    );
    assert_eq!(
        export_visible_profiles_dxf(&pipe_only.snapshot()),
        Err(DxfProfileExportError::UnsupportedTransform {
            part: "pipe".to_owned()
        })
    );
}

/// The entities of one section of a DXF file, each as its type and its pairs.
fn section(dxf: &[u8], name: &str) -> Vec<(String, Vec<(i32, String)>)> {
    let text = std::str::from_utf8(dxf).unwrap();
    let lines = text.lines().collect::<Vec<_>>();
    let pairs = lines
        .chunks(2)
        .map(|pair| (pair[0].trim().parse::<i32>().unwrap(), pair[1].to_owned()))
        .collect::<Vec<_>>();
    let start = pairs
        .windows(2)
        .position(|window| window[0] == (0, "SECTION".into()) && window[1] == (2, name.into()))
        .unwrap_or_else(|| panic!("no {name} section"));
    let mut entities = Vec::new();
    for (code, value) in &pairs[start + 2..] {
        match (code, value.as_str()) {
            (0, "ENDSEC") => break,
            (0, kind) => entities.push((kind.to_owned(), Vec::new())),
            _ => entities.last_mut().unwrap().1.push((*code, value.clone())),
        }
    }
    entities
}

fn number(pairs: &[(i32, String)], code: i32) -> f64 {
    pairs
        .iter()
        .find(|(found, _)| *found == code)
        .unwrap_or_else(|| panic!("no group {code} in {pairs:?}"))
        .1
        .parse()
        .unwrap()
}

fn text(pairs: &[(i32, String)], code: i32) -> &str {
    &pairs.iter().find(|(found, _)| *found == code).unwrap().1
}

/// A 35 x 35 m outline with eight numbered anchor points 5 m apart along its
/// south side, as the anchor plan that had to be drawn elsewhere.
const ANCHOR_PLAN: &str = "side = 35000\n\
    polyline('outline', [(0, 0), (side, 0), (side, side), (0, side)], closed=True, tags='plan')\n\
    south = [(i * 5000, 0) for i in range(8)]\n\
    for i, p in enumerate(south):\n    \
    label = 'S-' + ('0' + str(i + 1))[-2:]\n    \
    text(label, label, at=(p[0] + 150, p[1] + 150), height_mm=3.5, tags='plan')\n\
    chain_dim('south', south, offset_mm=-1500, tags='plan')\n";

#[test]
fn an_anchor_plan_exports_one_text_per_point_and_a_measured_dimension_between_neighbours() {
    let (session, report) = applied(ANCHOR_PLAN);
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.occurrences().count(),
        0,
        "annotations are no parts"
    );
    assert_eq!(report["bom"]["cut_list"], serde_json::json!([]), "{report}");

    let exported = plan_dxf(&snapshot, 50.0, DecimalMark::Point).unwrap();
    let entities = section(&exported.dxf, "ENTITIES");
    let of = |kind: &str| {
        entities
            .iter()
            .filter(|(found, _)| found == kind)
            .map(|(_, pairs)| pairs.as_slice())
            .collect::<Vec<_>>()
    };
    let (texts, dimensions) = (of("TEXT"), of("DIMENSION"));
    assert_eq!(
        (texts.len(), dimensions.len(), of("POLYLINE").len()),
        (8, 7, 1)
    );

    // Each label at its point, 3.5 mm tall on paper at 1:50, on the layer of its tag.
    for (index, pairs) in texts.iter().enumerate() {
        assert_eq!(text(pairs, 1), format!("S-0{}", index + 1));
        assert_eq!(text(pairs, 8), "plan");
        let x = 5000.0 * f64::from(u8::try_from(index).unwrap()) + 150.0;
        assert_eq!(
            [number(pairs, 10), number(pairs, 20), number(pairs, 40)],
            [x, 150.0, 175.0]
        );
    }

    // Each dimension measures its two neighbouring points; its block writes the value.
    let blocks = section(&exported.dxf, "BLOCKS");
    for pairs in dimensions {
        assert_eq!(text(pairs, 8), "plan");
        let (first, second) = (
            [number(pairs, 13), number(pairs, 23)],
            [number(pairs, 14), number(pairs, 24)],
        );
        let measured = (second[0] - first[0]).hypot(second[1] - first[1]);
        assert!((measured - 5000.0).abs() <= 0.5, "{measured}");
        assert_eq!([first[1], second[1]], [0.0, 0.0]);
        let block = text(pairs, 2);
        let start = blocks
            .iter()
            .position(|(kind, block_pairs)| kind == "BLOCK" && text(block_pairs, 2) == block)
            .unwrap();
        let value = blocks[start..]
            .iter()
            .find(|(kind, _)| kind == "TEXT")
            .map(|(_, block_pairs)| text(block_pairs, 1))
            .unwrap();
        assert_eq!(value, "5000");
        // The dimension line is 1.5 m south of the points.
        assert_eq!(number(pairs, 20), -1500.0);
    }
    assert!(
        exported.loss_report.contains("scale=1:50"),
        "{}",
        exported.loss_report
    );
    assert!(
        exported
            .loss_report
            .contains("annotation_dimension_count=7"),
        "{}",
        exported.loss_report
    );

    // Hiding their tag leaves nothing to draw.
    let plan = snapshot
        .tags()
        .find(|tag| tag.name() == "plan")
        .unwrap()
        .id();
    let hidden = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetTagVisibility {
                id: plan,
                visible: false,
            },
        ]))
        .unwrap();
    assert_eq!(
        plan_dxf(&hidden, 50.0, DecimalMark::Point),
        Err(DxfProfileExportError::Empty)
    );
    assert_eq!(
        plan_dxf(&snapshot, 0.5, DecimalMark::Point),
        Err(DxfProfileExportError::InvalidScale)
    );
}

#[test]
fn an_anchor_plan_written_as_dwg_keeps_its_dimensions_texts_and_tag_layer() {
    let (session, _) = applied(ANCHOR_PLAN);
    let exported = plan_dxf(&session.snapshot(), 50.0, DecimalMark::Point).unwrap();
    let dwg = ketchup_dwg::dxf_to_dwg(&exported.dxf).unwrap();
    let back = ketchup_dwg::dwg_to_dxf(&dwg, 64 << 20).unwrap();
    let entities = section(&back.dxf, "ENTITIES");
    let of = |kind: &str| {
        entities
            .iter()
            .filter(|(found, _)| found == kind)
            .map(|(_, pairs)| pairs.as_slice())
            .collect::<Vec<_>>()
    };
    let kinds = entities
        .iter()
        .map(|(kind, _)| kind.as_str())
        .collect::<Vec<_>>();
    let (texts, dimensions) = (of("TEXT"), of("DIMENSION"));
    assert_eq!((texts.len(), dimensions.len()), (8, 7), "{kinds:?}");
    for pairs in texts.iter().chain(&dimensions) {
        assert_eq!(text(pairs, 8).trim(), "plan");
    }
    for pairs in dimensions {
        let (first, second) = (
            [number(pairs, 13), number(pairs, 23)],
            [number(pairs, 14), number(pairs, 24)],
        );
        let measured = (second[0] - first[0]).hypot(second[1] - first[1]);
        assert!((measured - 5000.0).abs() <= 0.5, "{measured}");
    }
}

/// Both the DXF and its DWG write a dimension on a part as it measures now, and one of a
/// deleted part as `?`, which no reader that measures again turns back into the old size.
#[test]
fn a_plan_writes_a_dimension_as_its_part_is_now_and_a_lost_one_as_a_question_mark() {
    let (session, _) = applied(
        "box('first', (300, 40, 5), at=(0, 0, 0))\nbox('second', (300, 40, 5), at=(700, 0, 0))\n",
    );
    let snapshot = session.snapshot();
    let [first, second] = ["first", "second"].map(|name| {
        let part = snapshot.occurrences().find(|part| part.name() == name);
        part.unwrap().id()
    });
    let anchor = |id, point| {
        let anchor = anchor_at(
            &snapshot,
            &Default::default(),
            &InstancePath::root(id),
            point,
        )
        .ok();
        assert!(anchor.is_some());
        anchor
    };
    let (from_mm, to_mm) = ([300.0, 0.0, 0.0], [700.0, 0.0, 0.0]);
    let annotations = vec![Annotation {
        name: "gap".into(),
        tags: Default::default(),
        mark: AnnotationMark::Dimension {
            from_mm,
            to_mm,
            offset_mm: 40.0,
            height_mm: 2.5,
            across: None,
            anchors: Some(Box::new(DimensionAnchors {
                from: anchor(first, from_mm),
                to: anchor(second, to_mm),
            })),
        },
    }];
    let written = |last: CanonicalCommand| {
        let changed = snapshot
            .preview_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetAnnotations {
                    annotations: annotations.clone(),
                },
                last,
            ]))
            .unwrap();
        let exported = plan_dxf(&changed, 50.0, DecimalMark::Point).unwrap();
        let dwg = ketchup_dwg::dxf_to_dwg(&exported.dxf).unwrap();
        let back = ketchup_dwg::dwg_to_dxf(&dwg, 64 << 20).unwrap();
        let files = [exported.dxf.clone(), back.dxf].map(|dxf| {
            let entities = section(&dxf, "ENTITIES");
            let dimension = entities.into_iter().find(|(kind, _)| kind == "DIMENSION");
            let (_, pairs) = dimension.unwrap();
            let value = pairs.iter().find(|(code, _)| *code == 1);
            let value = value.map_or_else(String::new, |(_, value)| value.trim().to_owned());
            let apart = number(&pairs, 14) - number(&pairs, 13);
            let block = section(&dxf, "BLOCKS");
            let written = block.iter().find(|(kind, _)| kind == "TEXT").unwrap();
            (value, apart.round(), text(&written.1, 1).trim().to_owned())
        });
        (exported, files)
    };
    let (exported, files) = written(CanonicalCommand::SetOccurrenceTransform {
        id: second,
        transform: Transform::from_translation(925.0, 0.0, 0.0).unwrap(),
    });
    for (value, apart, shown) in files {
        assert_eq!((apart, shown.as_str()), (625.0, "625"));
        assert!(value.is_empty() || value == "<>", "{value}");
    }
    assert!(exported.lost_dimensions.is_empty());
    assert!(exported.loss_report.contains("lost_dimensions=0\n"));

    let (exported, files) = written(CanonicalCommand::DeleteOccurrence { id: second });
    for (value, _, shown) in files {
        assert_eq!((value.as_str(), shown.as_str()), ("?", "?"));
    }
    assert_eq!(exported.lost_dimensions, ["gap"]);
    let line = "lost_dimensions=1\nlost_dimension=gap: the part was deleted (its second point, part second)";
    assert!(
        exported.loss_report.contains(line),
        "{}",
        exported.loss_report
    );
}
