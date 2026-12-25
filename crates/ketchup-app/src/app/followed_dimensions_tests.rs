//! What a dimension on the model says while its part changes, for the window, the files and
//! the clients (R1223og-SN-2).
use crate::*;
use ketchup_model::annotation::anchor::{DimensionAnchors, anchor_at};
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
    let bodies = app.interaction_exact_registry(&snapshot);
    let part = snapshot.scene_query()[part].instance_path.clone();
    let [from, to] = points.map(|point| anchor_at(&snapshot, &bodies, &part, point));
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
    app.picked_annotation = Some("width".into());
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
