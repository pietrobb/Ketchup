use super::*;
use crate::app::outline_offset::PlanarOffsetPreview;

fn shown_offset() -> KetchupApp {
    let mut app = KetchupApp::new();
    assert!(app.create_closed_polyline(vec![
        [120.0, 0.0],
        [220.0, 0.0],
        [220.0, 60.0],
        [120.0, 60.0],
    ]));
    app.dispatch_command(AppCommand::PlanarOffset);
    app.value_box.input = "5".to_owned();
    assert!(app.refresh_planar_offset_preview());
    assert!(app.planar_offset_preview_is_current());
    app
}

/// The outline shown is drawn only while the document, the selection and the typed
/// distance are those it was shown for, and only once.
#[test]
fn an_offset_shown_for_something_else_is_not_drawn() {
    type Change = fn(&mut KetchupApp);
    let changes: [(&str, Change); 4] = [
        ("selection", |app| app.selection.clear()),
        ("distance", |app| app.value_box.input = "6".to_owned()),
        ("closed", |app| {
            app.tool_preview.close::<PlanarOffsetPreview>();
        }),
        ("document", |app| {
            let id = app
                .selection
                .primary
                .as_ref()
                .unwrap()
                .instance_path
                .root_occurrence();
            let hide = CanonicalCommand::SetOccurrenceVisibility { id, visible: false };
            app.document
                .apply_batch(&CommandBatch::new(vec![hide]))
                .unwrap();
        }),
    ];
    for (what, change) in changes {
        let mut app = shown_offset();
        change(&mut app);
        let before = (app.canonical_digest(), app.undo_step_count());
        assert!(!app.confirm_planar_offset_preview(), "{what}");
        let after = (app.canonical_digest(), app.undo_step_count());
        assert_eq!(after, before, "{what}");
    }

    let mut app = shown_offset();
    let (before, undo) = (app.canonical_digest(), app.undo_step_count());
    assert!(app.confirm_planar_offset_preview());
    let drawn = app.canonical_digest();
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_ne!(drawn, before);
    assert!(!app.confirm_planar_offset_preview());
    assert_eq!(app.canonical_digest(), drawn);
    assert!(app.undo());
    assert_eq!(app.canonical_digest(), before);
    assert!(app.redo());
    assert_eq!(app.canonical_digest(), drawn);
}
