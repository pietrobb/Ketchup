//! The pen table (permit roadmap WP-1.1): the standard one after STN 01 3420 from the
//! library, and a user's file laid over it.

use ketchup_model::drawing_pens::{LineType, PenRole, PenTable, PenTableError};

fn user(json: &str) -> Result<PenTable, PenTableError> {
    PenTable::standard().unwrap().with_user_json(json)
}

#[test]
fn the_standard_pens_draw_each_role_as_stn_01_3420_and_iso_128_have_it() {
    let table = PenTable::standard().unwrap();
    // One line group: thin : thick : very thick = 1 : 2 : 4 (STN 01 3420, ISO 128-20).
    // A named pen's width: the width a role takes when drawn with it.
    let width = |pen: &str| {
        let json = format!(
            r#"{{"schema": "ketchup.drawing-pens.v1", "roles": {{"cut_outline": "{pen}"}}}}"#
        );
        table
            .with_user_json(&json)
            .unwrap()
            .pen(PenRole::CutOutline)
            .width_mm
    };
    let [thin, thick, very_thick] = ["thin", "thick", "very thick"].map(width);
    assert!(
        (thick / thin - 2.0).abs() < 1e-9,
        "thick {thick} / thin {thin}"
    );
    assert!(
        (very_thick / thick - 2.0).abs() < 1e-9,
        "very thick {very_thick} / thick {thick}"
    );
    for pen in ["thin dashed", "thin dash-dot", "thin dash-dot-dot"] {
        assert_eq!(width(pen), thin, "{pen}");
    }
    // The cut outline thick; what lies beyond the cut, axes and dimensions thin;
    // letters of 2.5 mm text a tenth of their height (ISO 3098-1).
    let pens = PenRole::ALL.map(|role| {
        let pen = table.pen(role);
        (role, pen.width_mm, pen.line_type)
    });
    assert_eq!(
        pens,
        [
            (PenRole::CutOutline, thick, LineType::Continuous),
            (PenRole::VisibleEdge, thin, LineType::Continuous),
            (PenRole::HiddenEdge, thin, LineType::Dashed),
            (PenRole::Axis, thin, LineType::DashDot),
            (PenRole::Dimension, thin, LineType::Continuous),
            (PenRole::Text, 0.25, LineType::Continuous),
            (PenRole::Underlay, 0.13, LineType::Continuous),
            (PenRole::Hatch, 0.13, LineType::Continuous),
        ]
    );
    // Dashes in multiples of the width (ISO 128-20): 12 d dash, 3 d gap.
    let hidden = table.stroke(PenRole::HiddenEdge);
    assert_eq!(hidden.dash_mm.len(), 2);
    assert!(
        (hidden.dash_mm[0] - 12.0 * thin).abs() < 1e-12,
        "{hidden:?}"
    );
    assert!((hidden.dash_mm[1] - 3.0 * thin).abs() < 1e-12, "{hidden:?}");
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
    assert!((heavier.pen(PenRole::VisibleEdge).width_mm - 0.25).abs() < 1e-12);

    // A standard pen redefined changes every role it draws.
    let office = user(
        r#"{"schema": "ketchup.drawing-pens.v1", "name": "Office",
            "pens": {"thin": {"width_mm": 0.18, "line_type": "continuous"}},
            "line_types": {"dashed": [6, 2]}}"#,
    )
    .unwrap();
    assert!((office.pen(PenRole::VisibleEdge).width_mm - 0.18).abs() < 1e-12);
    assert!((office.pen(PenRole::Dimension).width_mm - 0.18).abs() < 1e-12);
    // "thin dashed" is a pen of its own and keeps its width, with the office's dashes.
    let hidden = office.stroke(PenRole::HiddenEdge);
    assert!((hidden.width_mm - 0.25).abs() < 1e-12);
    assert!((hidden.dash_mm[0] - 6.0 * 0.25).abs() < 1e-12, "{hidden:?}");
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
        refused(&format!(
            r#"{{{schema}, "labels": {{"sk": {{"cut": "rez"}}}}}}"#
        )),
        PenTableError::UnknownRole {
            name: "cut".to_owned()
        }
    );
    // A user file relabels a line in one language and keeps the rest.
    let office = user(&format!(
        r#"{{{schema}, "labels": {{"sk": {{"axis": "os"}}}}}}"#
    ))
    .unwrap();
    assert_eq!(office.label(PenRole::Axis, "sk"), "os");
    assert_eq!(office.label(PenRole::Axis, "cs"), "osa, rovina řezu");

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
