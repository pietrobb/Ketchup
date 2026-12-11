//! `drawing action=retext`: a client changes a text of a drawing, or a leader's text, as the
//! window's Text card does (capability review 1481), in document mm, one Undo step each;
//! what it leaves out stays.

use super::underlay_objects::{DRAWING, ask, imported};
use super::*;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::retext::TextFont;

fn call(bridge: &mut LiveBridge, app: &mut KetchupApp, method: &str, arguments: Value) -> Value {
    bridge
        .execute(app, ask(method, arguments), false)
        .unwrap_or_else(|code| panic!("{method} {code}: {:?}", take_error_details()))
}

#[test]
fn a_client_changes_a_text_and_a_leaders_text_in_one_undo_step_each() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();
    let drawn = call(
        &mut bridge,
        &mut app,
        "drawing_draw",
        json!({"layer": "dims", "shapes": [{"shape": "text", "anchor_mm": [100, 100],
               "height_mm": 50, "rotation_deg": 0, "text": "Omietka"}]}),
    );
    let text = drawn["object_ids"][0].clone();
    let leader = call(
        &mut bridge,
        &mut app,
        "drawing_leader",
        json!({"layer": "dims", "points_mm": [[0, 0]], "at_mm": [300, 200], "text": "A"}),
    )["object_id"]
        .clone();
    assert_eq!(app.undo_step_count(), undo + 2);

    // The text: new letters, height and font; its angle is left as it was.
    let answer = call(
        &mut bridge,
        &mut app,
        "drawing_retext",
        json!({"object_id": text, "text": "Omietka\nMVC 20 mm", "height_mm": 70,
               "font": "sans", "bold": true}),
    );
    assert_eq!(app.undo_step_count(), undo + 3, "{answer}");
    assert_eq!(answer["text"], "Omietka\nMVC 20 mm");
    assert!(
        (answer["height_mm"].as_f64().unwrap() - 70.0).abs() < 1e-9,
        "{answer}"
    );
    assert!(
        answer["rotation_deg"].as_f64().unwrap().abs() < 1e-9,
        "{answer}"
    );
    assert_eq!(answer["font"], "sans");
    assert_eq!(answer["bold"], true);
    assert_eq!(answer["italic"], false);

    // The leader: its letters and italic; its points stay.
    let before = leader_of(&app);
    let answer = call(
        &mut bridge,
        &mut app,
        "drawing_retext",
        json!({"object_id": leader, "text": "Tepelná izolácia", "font": "serif",
               "italic": true}),
    );
    assert_eq!(app.undo_step_count(), undo + 4, "{answer}");
    let after = leader_of(&app);
    assert_eq!(after.text, "Tepelná izolácia");
    assert_eq!(after.font, TextFont::Serif);
    assert!(after.italic && !after.bold);
    assert_eq!(after.points_mm, before.points_mm);
    assert!((after.text_height_mm - before.text_height_mm).abs() < 1e-9);

    // Refused without a change: no letters, bold in the drawing's own font, an object
    // that is no text, one that does not exist.
    let edited = app.canonical_digest();
    let objects = app
        .cached_underlay_lines(app.document.current().underlays().next().unwrap())
        .unwrap()
        .objects()
        .objects
        .len();
    let line = (0..objects)
        .find(|id| {
            bridge
                .execute(
                    &mut app,
                    ask("underlay_objects", json!({"object_id": id})),
                    false,
                )
                .is_ok_and(|row| row["object"]["kind"] == "LINE")
        })
        .expect("the drawing has a line");
    for (arguments, code, named) in [
        (
            json!({"object_id": text, "text": "  "}),
            "invalid_params",
            false,
        ),
        (
            json!({"object_id": text, "font": "as_read", "bold": true}),
            "invalid_params",
            false,
        ),
        (
            json!({"object_id": line, "text": "B"}),
            "invalid_params",
            true,
        ),
        (
            json!({"object_id": objects + 5, "text": "B"}),
            "entity_not_found",
            true,
        ),
    ] {
        let refused = bridge
            .execute(&mut app, ask("drawing_retext", arguments.clone()), false)
            .unwrap_err();
        assert_eq!(refused, code, "{arguments}");
        let details = take_error_details().map(|details| details["details"].clone());
        if named {
            assert!(details.unwrap()["object_id"].is_number(), "{arguments}");
        }
    }
    assert_eq!(app.canonical_digest(), edited);

    for _ in 0..4 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}

/// Peťo k44420: a client sets every text of the drawing in ISO 3098 at once, one Undo step,
/// a leader drawn before too; with a text's own values it is refused.
#[test]
fn a_client_sets_every_text_of_a_drawing_in_one_font_in_one_undo_step() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    call(
        &mut bridge,
        &mut app,
        "drawing_leader",
        json!({"layer": "dims", "points_mm": [[0, 0]], "at_mm": [300, 200], "text": "A"}),
    );
    let undo = app.undo_step_count();
    let digest = app.canonical_digest();
    for arguments in [
        json!({"all_texts": true}),
        json!({"all_texts": true, "font": "as_read"}),
        json!({"all_texts": true, "font": "technical", "height_mm": 50}),
        json!({"all_texts": true, "font": "technical", "object_id": 0}),
        json!({"font": "technical"}),
    ] {
        let refused = bridge
            .execute(&mut app, ask("drawing_retext", arguments.clone()), false)
            .unwrap_err();
        assert_eq!(refused, "invalid_params", "{arguments}");
    }
    assert_eq!(app.canonical_digest(), digest);

    let answer = call(
        &mut bridge,
        &mut app,
        "drawing_retext",
        json!({"all_texts": true, "font": "technical"}),
    );
    assert_eq!(app.undo_step_count(), undo + 1, "{answer}");
    assert_eq!(answer["font"], "technical");
    assert_eq!(answer["bold"], false);
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    assert_eq!(
        underlay.edits.text_font.map(|font| font.font),
        Some(TextFont::Technical)
    );
    assert_eq!(leader_of(&app).font, TextFont::Technical);
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let texts = (lines.layers().iter())
        .flat_map(|layer| layer.texts())
        .collect::<Vec<_>>();
    assert!(!texts.is_empty());
    assert!(
        texts
            .iter()
            .all(|text| text.face.font == TextFont::Technical)
    );

    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.canonical_digest(), digest);
}

/// The one leader drawn into the drawing.
fn leader_of(app: &KetchupApp) -> ketchup_model::underlay::leader::Leader {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .find_map(|added| match added {
            AddedObject::Leader { leader, .. } => Some(leader.clone()),
            _ => None,
        })
        .unwrap()
}
