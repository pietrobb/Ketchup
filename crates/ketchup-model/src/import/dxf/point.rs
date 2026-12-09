//! POINT entities: a surveyed point is drawn as a cross; a dimension's definition point
//! is not drawn.

use super::*;

/// How wide a point is drawn when the drawing sizes points by the screen (`$PDSIZE` 0, its
/// default, or below): 10 cm, as a stake on a site plan.
pub(super) const POINT_MARK_MM: f64 = 100.0;

/// Reads a POINT into `output`. The points of a dimension's block are where it measures
/// from (on Defpoints), which AutoCAD neither marks nor prints; drawn as crosses they
/// marked the end of every extension line (Peťo Brieda, 2026-12-08, point 9), so they
/// are only counted.
pub(super) fn read_point(
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    ordinal: usize,
    output: &mut ParsedEntities,
    diagnostics: &mut DiagnosticCounts,
) -> Result<(), DxfImportError> {
    if in_dimension_block(diagnostics) {
        return diagnostics.add(
            ImportDiagnosticSeverity::Info,
            "dxf.dimension-definition-point",
            None,
            1,
        );
    }
    for segment in parse_point(record, units, diagnostics)? {
        output.layers.insert(segment.layer.clone());
        output.loose.push(LooseSegment { ordinal, ..segment });
    }
    Ok(())
}

/// Whether the entities being read belong to the drawn block of a dimension (`*D…`).
fn in_dimension_block(diagnostics: &DiagnosticCounts) -> bool {
    (diagnostics.block.as_deref())
        .and_then(|name| name.get(..2))
        .is_some_and(|start| start.eq_ignore_ascii_case("*D"))
}

/// A POINT as the cross an underlay draws it as, [`DiagnosticCounts::point_size_mm`]
/// wide, whatever `$PDMODE` says its mark is.
fn parse_point(
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    diagnostics: &mut DiagnosticCounts,
) -> Result<[LooseSegment; 2], DxfImportError> {
    let layer = parse_layer(record)?;
    ensure_planar_wcs(record)?;
    report_ignored_groups(
        "POINT",
        record,
        &[5, 8, 10, 20, 30, 39, 50, 100, 210, 220, 230],
        diagnostics,
    )?;
    let [x, y] = parse_xy(record, 10, 20, units.millimetres_per_unit())?;
    let half = diagnostics.point_size_mm / 2.0;
    let arm = |start_mm, end_mm| LooseSegment {
        layer: layer.clone(),
        ordinal: 0,
        style: EntityStyle::default(),
        segment: ProfileSegment::Line { start_mm, end_mm },
    };
    Ok([
        arm([x - half, y], [x + half, y]),
        arm([x, y - half], [x, y + half]),
    ])
}
