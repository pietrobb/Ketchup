//! What a dimension on the model says while its part changes, for the window, the files and
//! the clients (R1223og-SN-2).
use crate::*;
use ketchup_model::annotation::anchor::{DimensionAnchors, NoAnchor, anchor_at};
use ketchup_model::annotation::{Annotation, AnnotationMark, DecimalMark};
use ketchup_model::document::RuleProgramSource;

const PART: &str = "w = param('width', 300)\n\
    box('board', (w, 200, 40))\n\
    hole('board', 'z+', world=(150, 100, 40), diameter=30, depth=40)\n";

fn program(source: &str, width: f64) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "board.star".into(),
        source: source.into(),
        overrides: BTreeMap::from([("width".into(), width)]),
    }
}

fn window(source: &str) -> KetchupApp {
    let mut app = KetchupApp::new().with_dialogs(Box::new(
        crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(84),
    ));
    app.apply_program_source(program(source, 300.0), true)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    app
}

/// Puts dimension `name` between two points of the first part, as the Dimension tool does.
fn measure(app: &mut KetchupApp, name: &str, points: [[f64; 3]; 2]) {
    measure_part(app, 0, name, points);
}

/// [`measure`] on the part with this place in the document.
pub(crate) fn measure_part(app: &mut KetchupApp, part: usize, name: &str, points: [[f64; 3]; 2]) {
    let snapshot = app.document.current();
    let bodies = app.bodies_to_measure(&snapshot);
    let part = snapshot.scene_query()[part].instance_path.clone();
    let [from, to] = points.map(|point| anchor_at(&snapshot, &bodies, &part, point).ok());
    assert!(from.is_some() && to.is_some());
    let mut annotations = snapshot.annotations().to_vec();
    annotations.push(Annotation {
        name: name.into(),
        tags: Default::default(),
        mark: AnnotationMark::Dimension {
            from_mm: points[0],
            to_mm: points[1],
            offset_mm: -60.0,
            height_mm: 2.5,
            across: None,
            anchors: Some(Box::new(DimensionAnchors { from, to })),
        },
    });
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
            annotations,
        }]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(app);
}

fn text(app: &KetchupApp, name: &str) -> String {
    let annotations = app.followed_annotations();
    let annotation = annotations.get(name).unwrap();
    annotations.text(annotation, DecimalMark::Point).unwrap()
}

fn follows(app: &KetchupApp, name: &str) -> &'static str {
    app.dimension_summary(name).unwrap().0
}

/// The colour the annotations of the view paint `text` in, if they do.
fn painted(app: &KetchupApp, text: &str) -> Option<Color32> {
    let context = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 1000.0));
    let output = context.run(egui::RawInput::default(), |context| {
        let painter = context.layer_painter(egui::LayerId::background());
        app.paint_annotations(&painter, rect);
    });
    output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => Some(shape.fallback_color),
            _ => None,
        })
}

/// A part that cannot be evaluated leaves the value unknown: the window warns of it, but
/// not while it still waits for the part.
#[test]
fn a_dimension_warns_once_its_part_could_not_be_evaluated() {
    let mut app = window(PART);
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    assert_eq!(painted(&app, "300"), Some(app.palette().text));
    app.exact.results = Default::default();
    app.exact.topology_results = Default::default();
    app.exact.source = None;
    app.exact.followed.take();
    assert_eq!(painted(&app, "?"), Some(app.palette().text));
    app.exact.retry_at = Some(Instant::now());
    assert_eq!(painted(&app, "?"), Some(app.palette().warning));
    assert_eq!(follows(&app, "width"), "not_evaluated");
}

/// A part with a hole has no corner that is known before it is evaluated: the window goes on
/// showing the last value, an export says that it has to wait, and then both have the new one.
#[test]
fn while_the_part_is_computed_the_window_keeps_the_value_and_an_export_waits() {
    let mut app = window(PART);
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    assert_eq!(
        (text(&app, "width"), follows(&app, "width")),
        ("300".into(), "attached")
    );
    let shown = app.shown_annotations();
    let stored = app.document.current().annotations().to_vec();

    app.apply_program_source(program(PART, 400.0), false)
        .unwrap();
    app.exact.source = None;
    assert_eq!(follows(&app, "width"), "computing");
    assert_eq!(app.shown_annotations().get("width"), shown.get("width"));
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    let refused = app.export_current_plan_dxf_to(&path, 50.0).unwrap_err();
    assert!(!path.exists());
    assert!(
        app.digest.contains("still being computed"),
        "{refused}: {}",
        app.digest
    );

    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(text(&app, "width"), "400");
    assert_eq!(app.document.current().annotations(), stored);
    let written = app.export_current_plan_dxf_to(&path, 50.0).unwrap();
    assert!(written.lost_dimensions.is_empty());
    let dxf = std::fs::read_to_string(&path).unwrap();
    assert!(dxf.contains("\n400\n") && !dxf.contains("\n300\n"));
}

/// The centre of a hole goes with the hole, or is lost with it; the other corners of the
/// board do not mind the hole.
#[test]
fn the_centre_of_a_hole_is_followed_and_lost_with_the_hole() {
    let mut app = window(PART);
    measure(&mut app, "hole", [[0.0; 3], [150.0, 100.0, 0.0]]);
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    assert_eq!(follows(&app, "hole"), "attached");
    // The middle of the board, where the hole was, is 200 now; the hole stayed.
    let source = PART.replace("diameter=30", "diameter=50");
    app.apply_program_source(program(&source, 300.0), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(
        (text(&app, "hole"), follows(&app, "hole")),
        ("180.3".into(), "attached")
    );

    let source = "w = param('width', 300)\nbox('board', (w, 200, 40))\n";
    app.apply_program_source(program(source, 300.0), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(
        (text(&app, "hole"), follows(&app, "hole")),
        ("?".into(), "lost")
    );
    assert_eq!(
        (text(&app, "width"), follows(&app, "width")),
        ("300".into(), "attached")
    );
}

/// The program applied again without the part deletes it, and with it again makes another one:
/// the dimension does not take that for what it measured.
#[test]
fn a_part_the_program_no_longer_makes_is_lost() {
    const TWO: &str = "w = param('width', 300)\n\
        box('board', (w, 200, 40))\nbox('other', (50, 50, 10), at=(0, 900, 0))\n";
    let mut app = window(TWO);
    let first = app.document.current().scene_query()[0].clone();
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    let mut lines = TWO.lines();
    let without = [lines.next().unwrap(), lines.nth(1).unwrap(), ""].join("\n");
    app.apply_program_source(program(&without, 300.0), false)
        .unwrap();
    let id = first.instance_path.root_occurrence();
    assert!(app.document.current().occurrence(id).is_none());
    assert_eq!(
        (text(&app, "width"), follows(&app, "width")),
        ("?".into(), "lost")
    );
    app.apply_program_source(program(TWO, 300.0), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(follows(&app, "width"), "lost");
}

/// A client is told which dimensions measure nothing any more and why, and a plan export
/// names them in the window and in its report.
#[test]
fn a_lost_dimension_is_named_to_clients_and_by_the_export() {
    let mut app = window(&format!(
        "{PART}box('other', (50, 50, 10), at=(0, 900, 0))\n"
    ));
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    let none = app.model_dimensions_summary();
    assert_eq!(
        (none["count"].as_u64(), none["lost_count"].as_u64()),
        (Some(1), Some(0))
    );
    let snapshot = app.document.current();
    let id = snapshot.scene_query()[0].instance_path.root_occurrence();
    let name = snapshot.occurrence(id).unwrap().name().to_owned();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteOccurrence { id },
        ]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let summary = app.model_dimensions_summary();
    assert_eq!(
        summary,
        serde_json::json!({
            "count": 1,
            "lost_count": 1,
            "lost_complete": true,
            "lost": [{
                "name": "width",
                "end": "first",
                "part": name,
                "reason": "part_deleted",
                "drawn_mm": 300.0,
            }],
        })
    );
    assert_eq!(painted(&app, "?"), Some(app.palette().warning));
    app.picked_mark = Some(super::picked_mark::PickedMark::Annotation("width".into()));
    assert_eq!(painted(&app, "?"), Some(app.palette().accent));
    let picked = app.picked_annotation_summary().unwrap();
    assert_eq!(
        (&picked["text"], &picked["follows"]),
        (&"?".into(), &"lost".into())
    );
    assert_eq!(picked["lost"]["reason"], "part_deleted");

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    let written = app.export_current_plan_dxf_to(&path, 50.0).unwrap();
    assert_eq!(written.lost_dimensions, ["width"]);
    let said = app.catalog.format(
        "digest-exported-lost-dimensions",
        &BTreeMap::from([("names", "width".to_owned())]),
    );
    assert!(app.digest.ends_with(&said), "{}", app.digest);
    let report = std::fs::read_to_string(written.loss_report.unwrap()).unwrap();
    assert!(report.contains("lost_dimension=width: the part was deleted"));
}

/// A part on a layer that is switched off is evaluated as any other, so a dimension on it
/// goes on following it.
#[test]
fn a_dimension_on_a_hidden_part_still_follows_it() {
    let mut app = window(PART);
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    let id = app.document.current().scene_query()[0]
        .instance_path
        .root_occurrence();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility { id, visible: false },
        ]))
        .unwrap();
    app.apply_program_source(program(PART, 400.0), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(
        (text(&app, "width"), follows(&app, "width")),
        ("400".into(), "attached")
    );
}

/// Applies `source` with this value of its parameter and evaluates what it makes.
fn apply_and_evaluate(app: &mut KetchupApp, source: &str, width: f64) {
    app.apply_program_source(program(source, width), false)
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(app);
}

#[track_caller]
fn assert_reads(app: &KetchupApp, name: &str, value: &str, state: &str) {
    assert_eq!(
        (text(app, name).as_str(), follows(app, name)),
        (value, state),
        "{name}"
    );
}

/// A point of an edge is lost when the edge goes away from under it, also where a face is
/// there instead: the edge of a step, moved outwards, leaves the top of the board behind.
#[test]
fn a_point_of_an_edge_does_not_stay_behind_in_the_face_the_edge_leaves() {
    const STEP: &str = "w = param('width', 300)\n\
        box('board', (300, 160, 40))\npocket('board', 'z+', rect=(w - 100, 0, 300, 160), depth=20)\n";
    let mut app = window(STEP);
    let corner = [0.0, 0.0, 40.0];
    measure(&mut app, "middle", [corner, [200.0, 80.0, 40.0]]);
    measure(&mut app, "along", [corner, [200.0, 30.0, 40.0]]);
    measure(&mut app, "end", [corner, [200.0, 0.0, 40.0]]);
    measure(&mut app, "face", [corner, [120.0, 30.0, 40.0]]);
    assert_reads(&app, "middle", "215.4", "attached");
    apply_and_evaluate(&mut app, STEP, 350.0);
    for name in ["middle", "along", "end"] {
        assert_reads(&app, name, "?", "lost");
        let lost = app.dimension_summary(name).unwrap().1.unwrap();
        assert_eq!(lost["reason"], "point_gone", "{name}");
    }
    assert_reads(&app, "face", "123.7", "attached");
}

/// The middle of an edge goes with the middle of the board it is as long as.
#[test]
fn the_middle_of_an_edge_stays_the_middle() {
    let mut app = window(PART);
    measure(&mut app, "half", [[0.0; 3], [150.0, 0.0, 0.0]]);
    apply_and_evaluate(&mut app, PART, 400.0);
    assert_reads(&app, "half", "200", "attached");
}

/// A disc of `w / 3` across drawn as two half circles that begin at 10 degrees, as wide as
/// the Circle tool draws it, with a hole through its middle.
const DISC: &str = "w = param('width', 300)\nr = w / 6\n\
    x, y = r * 0.984807753012208, r * 0.17364817766693033\n\
    extrude('disc', profile=[('a', (x, y), (-x, -y), {'center': (0, 0)}), \
    ('b', (-x, -y), (x, y), {'center': (0, 0)})], distance=20)\n\
    hole('disc', 'end', world=(0, 0, 20), diameter=w / 10, depth=20)\n";

fn on_circle(radius: f64, degrees: f64, z: f64) -> [f64; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [radius * cos, radius * sin, z]
}

#[test]
fn a_diameter_measured_from_rim_to_rim_grows_with_the_circle() {
    let mut app = window(DISC);
    for degrees in [0.0, 45.0, 90.0, 137.0] {
        let across = |radius| [degrees, degrees + 180.0].map(|at| on_circle(radius, at, 20.0));
        measure(&mut app, &format!("disc {degrees}"), across(50.0));
        measure(&mut app, &format!("hole {degrees}"), across(15.0));
        measure(
            &mut app,
            &format!("wall {degrees}"),
            [
                on_circle(15.0, degrees, 20.0),
                on_circle(50.0, degrees, 20.0),
            ],
        );
    }
    for (width, disc, hole, wall) in [(300.0, "100", "30", "35"), (360.0, "120", "36", "42")] {
        apply_and_evaluate(&mut app, DISC, width);
        for degrees in [0.0, 45.0, 90.0, 137.0] {
            assert_reads(&app, &format!("disc {degrees}"), disc, "attached");
            assert_reads(&app, &format!("hole {degrees}"), hole, "attached");
            assert_reads(&app, &format!("wall {degrees}"), wall, "attached");
        }
    }
    // Without the hole its rim is gone, and the disc is not taken for it.
    let mut plain = DISC.lines().take(4).collect::<Vec<_>>().join("\n");
    plain.push('\n');
    apply_and_evaluate(&mut app, &plain, 300.0);
    assert_reads(&app, "disc 45", "100", "attached");
    assert_reads(&app, "hole 45", "?", "lost");
}

/// Where a body is made of triangles only near its true shape, a point of it that no
/// dimension would find again is an end that stays where it is, not one lost at once.
#[test]
fn a_point_a_dimension_would_not_find_again_is_no_point_to_follow() {
    let mut app = window(DISC);
    apply_and_evaluate(&mut app, DISC, 9000.0);
    let snapshot = app.document.current();
    let bodies = app.bodies_to_measure(&snapshot);
    let part = snapshot.scene_query()[0].instance_path.clone();
    let mut annotations = Vec::new();
    for degrees in (0..360).step_by(3).map(|at| f64::from(at) + 0.7) {
        for z in [0.0, 7.0, 20.0] {
            let from_mm = on_circle(1500.0, degrees, z);
            let Ok(from) = anchor_at(&snapshot, &bodies, &part, from_mm) else {
                assert_eq!(z, 7.0, "{degrees}");
                continue;
            };
            annotations.push(Annotation {
                name: format!("{degrees} {z}"),
                tags: Default::default(),
                mark: AnnotationMark::Dimension {
                    from_mm,
                    to_mm: [0.0, 0.0, 500.0],
                    offset_mm: 0.0,
                    height_mm: 2.5,
                    across: None,
                    anchors: Some(Box::new(DimensionAnchors {
                        from: Some(from),
                        to: None,
                    })),
                },
            });
        }
    }
    // Both rims, and none between the lines the mesh makes of the round side.
    let found = annotations.len();
    assert!((240..360).contains(&found), "{found}");
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
            annotations,
        }]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let read = app.followed_annotations();
    assert_eq!((read.lost().count(), read.unchecked().count()), (0, 0));
    // Beside it, there is nothing of it.
    let beside = anchor_at(&snapshot, &bodies, &part, [1490.0, 1490.0, 20.0]);
    assert_eq!(beside, Err(NoAnchor::Nothing));
}

/// One hole of a row, in the middle of the board by chance, is not the one that is in the
/// middle once the board is longer; a lone hole kept in the middle is.
#[test]
fn a_hole_of_a_row_is_not_taken_for_the_one_now_in_the_middle() {
    const ROW: &str = "w = param('width', 300)\nbox('board', (w, 80, 20))\n\
        for i in range(5):\n    \
        hole('board', 'z+', world=(50 * (i + 1), 40, 20), diameter=12, depth=20, id='h%d' % i)\n";
    let mut app = window(ROW);
    measure(&mut app, "third", [[0.0; 3], [150.0, 40.0, 0.0]]);
    measure(&mut app, "fourth", [[0.0; 3], [200.0, 40.0, 0.0]]);
    assert_reads(&app, "third", "155.2", "attached");
    apply_and_evaluate(&mut app, ROW, 400.0);
    assert_reads(&app, "third", "?", "lost");
    let lost = app.dimension_summary("third").unwrap().1.unwrap();
    assert_eq!(lost["reason"], "ambiguous");
    assert_reads(&app, "fourth", "204", "attached");

    let middle = PART.replace("world=(150,", "world=(w / 2,");
    let mut app = window(&middle);
    measure(&mut app, "hole", [[0.0; 3], [150.0, 100.0, 0.0]]);
    apply_and_evaluate(&mut app, &middle, 400.0);
    assert_reads(&app, "hole", "223.6", "attached");
}

/// Hiding a body of a part changes nothing about what is measured on it.
#[test]
fn a_dimension_on_a_hidden_body_still_follows_it() {
    let mut app = window(PART);
    measure(&mut app, "width", [[0.0; 3], [300.0, 0.0, 0.0]]);
    let snapshot = app.document.current();
    let definition = snapshot.scene_query()[0].definition_id;
    let body = snapshot.definition(definition).unwrap().bodies().next();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetBodyVisibility {
                definition_id: definition,
                id: body.unwrap().id(),
                visible: false,
            },
        ]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_reads(&app, "width", "300", "attached");
}
