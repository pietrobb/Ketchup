//! `drawing action=dimension`: a client draws horizontal, vertical, aligned and angular
//! dimensions into an imported drawing in document millimetres (Peťo 2026-12-08, bod 9),
//! each one Undo step and a DIMENSION of the drawing measuring what was worked out by hand.

use super::underlay_objects::{DRAWING, ask, imported};
use super::*;

fn dimension(bridge: &mut LiveBridge, app: &mut KetchupApp, arguments: Value) -> Value {
    bridge
        .execute(app, ask("drawing_dimension", arguments), false)
        .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()))
}

#[test]
fn a_client_draws_linear_aligned_and_angular_dimensions_each_in_one_undo_step() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();

    // A 300 by 400 mm step: 300 across, 400 up and 500 along the slope (3-4-5).
    let points = json!([[0, 0], [300, 400]]);
    let mut drawn = Vec::new();
    for (kind, at, want) in [
        ("horizontal", [150.0, -200.0], 300.0),
        ("vertical", [600.0, 200.0], 400.0),
        ("aligned", [-200.0, 300.0], 500.0),
    ] {
        let answer = dimension(
            &mut bridge,
            &mut app,
            json!({"layer": "dims", "kind": kind, "points_mm": points, "at_mm": at}),
        );
        let measured = answer["measurement"].as_f64().unwrap();
        assert!((measured - want).abs() < 1e-9, "{kind}: {answer}");
        drawn.push(answer["object_id"].clone());
    }
    assert_eq!(app.undo_step_count(), undo + 3);

    // The arms along +X and along the diagonal make 45°; the arc between them.
    let angular = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "angular", "points_mm": [[0, 0], [1000, 0], [1000, 1000]],
               "at_mm": [500, 200], "text": "<> roof"}),
    );
    assert!(
        (angular["measurement"].as_f64().unwrap() - 45.0).abs() < 1e-9,
        "{angular}"
    );
    assert_eq!(angular["text"], "45° roof", "{angular}");
    // The arc outside the arms measures the rest of the turn: 360° - 45°.
    let beyond = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "angular", "points_mm": [[0, 0], [1000, 0], [1000, 1000]],
               "at_mm": [-100, 300]}),
    );
    assert!(
        (beyond["measurement"].as_f64().unwrap() - 315.0).abs() < 1e-9,
        "{beyond}"
    );
    drawn.push(angular["object_id"].clone());
    assert_eq!(app.undo_step_count(), undo + 5);

    // Each is a dimension of the drawing on its layer, with the value measured.
    for (id, want) in drawn.iter().zip([300.0, 400.0, 500.0, 45.0]) {
        let row = bridge
            .execute(
                &mut app,
                ask("underlay_objects", json!({"object_id": id})),
                false,
            )
            .unwrap()["object"]
            .clone();
        assert_eq!(row["kind"], "DIMENSION", "{row}");
        assert_eq!(row["layer"], "dims", "{row}");
        assert!(
            (row["measurement"].as_f64().unwrap() - want).abs() < 1e-9,
            "{row}"
        );
    }

    // Refused without a change: too few points, an unknown layer, points on one spot.
    let edited = app.canonical_digest();
    let refused = |bridge: &mut LiveBridge, app: &mut KetchupApp, arguments: Value| {
        let code = bridge
            .execute(app, ask("drawing_dimension", arguments), false)
            .unwrap_err();
        (
            code,
            take_error_details().map(|details| details["details"].clone()),
        )
    };
    let (code, details) = refused(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "angular", "points_mm": [[0, 0], [1, 0]], "at_mm": [1, 1]}),
    );
    assert_eq!(code, "invalid_params");
    assert_eq!(details.unwrap()["points_mm"], "3 points");
    let (code, details) = refused(
        &mut bridge,
        &mut app,
        json!({"layer": "roof", "kind": "aligned", "points_mm": points, "at_mm": [1, 1]}),
    );
    assert_eq!(code, "invalid_params");
    assert_eq!(details.unwrap()["layer"], "roof");
    let (code, _) = refused(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "aligned", "points_mm": [[5, 5], [5, 5]], "at_mm": [9, 9]}),
    );
    assert_eq!(code, "invalid_params");
    assert_eq!(app.canonical_digest(), edited);

    for _ in 0..5 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}

#[test]
fn a_client_draws_radius_and_diameter_dimensions_each_in_one_undo_step() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();
    // The circle about (1000, 500) through (1300, 900): 300² + 400² = 500².
    let points = json!([[1000, 500], [1300, 900]]);
    let radius = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "radius", "points_mm": points, "at_mm": [1600, 1300]}),
    );
    assert!(
        (radius["measurement"].as_f64().unwrap() - 500.0).abs() < 1e-9,
        "{radius}"
    );
    assert_eq!(radius["text"], "R500", "{radius}");
    let diameter = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "diameter", "points_mm": points, "at_mm": [1000, 500],
               "text": "<> otvor"}),
    );
    assert!(
        (diameter["measurement"].as_f64().unwrap() - 1000.0).abs() < 1e-9,
        "{diameter}"
    );
    assert_eq!(diameter["text"], "Ø1000 otvor", "{diameter}");
    assert_eq!(app.undo_step_count(), undo + 2);
    for (answer, want) in [(&radius, 500.0), (&diameter, 1000.0)] {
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
        assert_eq!(row["kind"], "DIMENSION", "{row}");
        assert!(
            (row["measurement"].as_f64().unwrap() - want).abs() < 1e-9,
            "{row}"
        );
    }

    // A centre and its point on one spot, or a third point, are refused without a change.
    let edited = app.canonical_digest();
    for points in [json!([[5, 5], [5, 5]]), json!([[0, 0], [1, 0], [2, 0]])] {
        let code = bridge
            .execute(
                &mut app,
                ask(
                    "drawing_dimension",
                    json!({"layer": "dims", "kind": "radius", "points_mm": points, "at_mm": [9, 9]}),
                ),
                false,
            )
            .unwrap_err();
        assert_eq!(code, "invalid_params");
        take_error_details();
    }
    assert_eq!(app.canonical_digest(), edited);

    for _ in 0..2 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}

#[test]
fn a_client_draws_elevation_marks_in_metres_over_the_datum_in_one_undo_step() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();
    // The ±0,000 level through (0, 200); levels 3150 above it and 450 below it.
    let above = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "elevation", "points_mm": [[0, 200], [800, 3350]],
               "at_mm": [900, 3350]}),
    );
    assert!(
        (above["measurement"].as_f64().unwrap() - 3150.0).abs() < 1e-9,
        "{above}"
    );
    assert_eq!(above["text"], "+3,150", "{above}");
    let below = dimension(
        &mut bridge,
        &mut app,
        json!({"layer": "dims", "kind": "elevation", "points_mm": [[0, 200], [800, -250]],
               "at_mm": [700, -250], "text": "<> UT"}),
    );
    assert_eq!(below["text"], "-0,450 UT", "{below}");
    assert_eq!(app.undo_step_count(), undo + 2);
    let row = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"object_id": above["object_id"]})),
            false,
        )
        .unwrap()["object"]
        .clone();
    assert_eq!(row["kind"], "DIMENSION", "{row}");

    // A third point is refused without a change.
    let edited = app.canonical_digest();
    let code = bridge
        .execute(
            &mut app,
            ask(
                "drawing_dimension",
                json!({"layer": "dims", "kind": "elevation",
                       "points_mm": [[0, 0], [1, 0], [2, 0]], "at_mm": [9, 9]}),
            ),
            false,
        )
        .unwrap_err();
    assert_eq!(code, "invalid_params");
    take_error_details();
    assert_eq!(app.canonical_digest(), edited);

    for _ in 0..2 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}
