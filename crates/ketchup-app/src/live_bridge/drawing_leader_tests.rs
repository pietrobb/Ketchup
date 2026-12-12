//! `drawing action=leader`: a client draws a leader with its text into an imported drawing
//! in document millimetres (K4, "odkaz s popisom"), one Undo step and a LEADER of the
//! drawing, its tip marked as asked or as the Dimension style window chooses.

use super::underlay_objects::{DRAWING, ask, imported};
use super::*;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::leader::{Leader, LeaderMark};

fn leader(bridge: &mut LiveBridge, app: &mut KetchupApp, arguments: Value) -> Value {
    bridge
        .execute(app, ask("drawing_leader", arguments), false)
        .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()))
}

/// The leaders drawn into the drawing.
fn leaders(app: &KetchupApp) -> Vec<Leader> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Leader { leader, .. } => Some(leader.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_client_draws_a_leader_with_its_text_in_one_undo_step() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();

    // From the corner up the slope, then along to where its two lines of text begin.
    let answer = leader(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "points_mm": [[0, 0], [300, 400]], "at_mm": [600, 400],
               "text": "Omietka\nMVC 15 mm", "mark": "dot"}),
    );
    assert_eq!(app.undo_step_count(), undo + 1, "{answer}");
    assert_eq!(answer["text"], "Omietka\nMVC 15 mm");
    let row = bridge
        .execute(
            &mut app,
            ask(
                "underlay_objects",
                json!({"object_id": answer["object_id"]}),
            ),
            false,
        )
        .unwrap()["object"]
        .clone();
    assert_eq!(row["kind"], "LEADER", "{row}");
    assert_eq!(row["layer"], "dims", "{row}");

    let drawn = leaders(&app);
    assert_eq!(drawn.len(), 1);
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let expected = [[0.0, 0.0], [300.0, 400.0], [600.0, 400.0]].map(|at| underlay.to_local(at));
    assert_eq!(drawn[0].points_mm, expected);
    assert_eq!(drawn[0].mark, LeaderMark::Dot);
    assert_eq!(drawn[0].text, "Omietka\nMVC 15 mm");
    let style = app.window.dimension.style(underlay.scale());
    assert!((drawn[0].text_height_mm - style.text_height_mm).abs() < 1e-9);

    // Without a mark it is marked as the Dimension style window chooses.
    app.window.dimension.leader_mark = LeaderMark::Tick;
    leader(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "points_mm": [[0, 0]], "at_mm": [-300, 200], "text": "A"}),
    );
    assert_eq!(leaders(&app)[1].mark, LeaderMark::Tick);
    assert_eq!(app.undo_step_count(), undo + 2);

    // Refused without a change: no letters, an unknown layer, the tip on its next point.
    let edited = app.canonical_digest();
    for (arguments, field) in [
        (
            json!({"layer": "dims", "points_mm": [[0, 0]], "at_mm": [100, 0], "text": " "}),
            None,
        ),
        (
            json!({"layer": "roof", "points_mm": [[0, 0]], "at_mm": [100, 0], "text": "A"}),
            Some("layer"),
        ),
        (
            json!({"layer": "dims", "points_mm": [[5, 5]], "at_mm": [5, 5], "text": "A"}),
            None,
        ),
    ] {
        let code = bridge
            .execute(&mut app, ask("drawing_leader", arguments.clone()), false)
            .unwrap_err();
        assert_eq!(code, "invalid_params", "{arguments}");
        let details = take_error_details().map(|details| details["details"].clone());
        if let Some(field) = field {
            assert!(details.unwrap()[field].is_string(), "{arguments}");
        }
    }
    assert_eq!(app.canonical_digest(), edited);

    for _ in 0..2 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}
