//! The pen table (permit roadmap WP-1.1): the standard one after STN 01 3420 from the
//! library, and a user's file laid over it.

use ketchup_model::drawing_pens::{LineType, PenRole, PenTable, PenTableError};

fn user(json: &str) -> Result<PenTable, PenTableError> {
    PenTable::standard().unwrap().with_user_json(json)
}

#[test]
fn the_standard_pens_draw_each_role_as_stn_01_3420_and_iso_128_have_it() {
    let table = PenTable::standard().unwrap();
    let pens = PenRole::ALL.map(|role| {
        let pen = table.pen(role);
        (role, pen.width_mm, pen.line_type)
    });
    assert_eq!(
        pens,
        [
            (PenRole::CutOutline, 0.5, LineType::Continuous),
            (PenRole::VisibleEdge, 0.18, LineType::Continuous),
            (PenRole::HiddenEdge, 0.18, LineType::Dashed),
            (PenRole::Axis, 0.18, LineType::DashDot),
            (PenRole::Dimension, 0.18, LineType::Continuous),
            (PenRole::Text, 0.25, LineType::Continuous),
            (PenRole::Underlay, 0.13, LineType::Continuous),
        ]
    );
    // Dashes in multiples of the width (ISO 128-20): 12 d dash, 3 d gap.
    let hidden = table.stroke(PenRole::HiddenEdge);
    assert_eq!(hidden.dash_mm.len(), 2);
    assert!((hidden.dash_mm[0] - 2.16).abs() < 1e-12, "{hidden:?}");
    assert!((hidden.dash_mm[1] - 0.54).abs() < 1e-12, "{hidden:?}");
    assert!(table.stroke(PenRole::CutOutline).dash_mm.is_empty());
    assert!(table.name.contains("STN 01 3420"));
    assert!(!table.sources.is_empty());
}

#[test]
fn a_user_file_changes_the_pens_and_roles_it_names_and_keeps_the_rest() {
    // A role drawn with another pen of the standard.
    let heavier =
        user(r#"{"schema": "ketchup.drawing-pens.v1", "roles": {"cut_outline": "very thick"}}"#)
            .unwrap();
    assert!((heavier.pen(PenRole::CutOutline).width_mm - 1.0).abs() < 1e-12);
    assert!((heavier.pen(PenRole::VisibleEdge).width_mm - 0.18).abs() < 1e-12);

    // A standard pen redefined changes every role it draws.
    let office = user(
        r#"{"schema": "ketchup.drawing-pens.v1", "name": "Office",
            "pens": {"thin": {"width_mm": 0.25, "line_type": "continuous"}},
            "line_types": {"dashed": [6, 2]}}"#,
    )
    .unwrap();
    assert!((office.pen(PenRole::VisibleEdge).width_mm - 0.25).abs() < 1e-12);
    assert!((office.pen(PenRole::Dimension).width_mm - 0.25).abs() < 1e-12);
    // "thin dashed" is a pen of its own and keeps its width, with the office's dashes.
    let hidden = office.stroke(PenRole::HiddenEdge);
    assert!((hidden.width_mm - 0.18).abs() < 1e-12);
    assert!((hidden.dash_mm[0] - 6.0 * 0.18).abs() < 1e-12, "{hidden:?}");
    assert_eq!(office.name, "STN 01 3420 / ČSN 01 3420 + Office");
}

#[test]
fn a_user_file_that_is_not_a_pen_table_is_refused_naming_what_to_fix() {
    let refused = |json: &str| user(json).unwrap_err();
    let schema = "\"schema\": \"ketchup.drawing-pens.v1\"";

    let error = refused(&format!(
        r#"{{{schema}, "pens": {{"odd": {{"width_mm": 0.3, "line_type": "continuous"}}}}}}"#
    ));
    assert_eq!(
        error,
        PenTableError::Width {
            pen: "odd".to_owned(),
            width_mm: 0.3
        }
    );
    assert!(error.to_string().contains("0.35"), "{error}");

    let error = refused(&format!(r#"{{{schema}, "roles": {{"cut": "thick"}}}}"#));
    assert_eq!(
        error,
        PenTableError::UnknownRole {
            name: "cut".to_owned()
        }
    );
    assert!(error.to_string().contains("cut_outline"), "{error}");

    assert_eq!(
        refused(&format!(r#"{{{schema}, "roles": {{"axis": "chain"}}}}"#)),
        PenTableError::UnknownPen {
            role: PenRole::Axis,
            pen: "chain".to_owned()
        }
    );
    assert_eq!(
        refused(&format!(
            r#"{{{schema}, "line_types": {{"dashed": [12]}}}}"#
        )),
        PenTableError::LineTypePattern {
            line_type: LineType::Dashed,
            pattern: vec![12.0]
        }
    );
    assert_eq!(
        refused(r#"{"schema": "ketchup.pens.v0"}"#),
        PenTableError::Schema {
            found: "ketchup.pens.v0".to_owned()
        }
    );
    assert!(matches!(
        refused(&format!(r#"{{{schema}, "colour": "red"}}"#)),
        PenTableError::Json { .. }
    ));
}
