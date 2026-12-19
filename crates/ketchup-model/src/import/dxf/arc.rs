//! ARC and CIRCLE entities of a drawing: an arc as a loose segment, a circle and an arc of a
//! whole turn as a closed profile.

use super::*;

pub(super) fn validate_arc_sweep_envelope(
    start: [f64; 2],
    end: [f64; 2],
    center: [f64; 2],
    radius: f64,
    clockwise: bool,
    major: bool,
) -> Result<(), DxfImportError> {
    let start_vector = [start[0] - center[0], start[1] - center[1]];
    let end_vector = [end[0] - center[0], end[1] - center[1]];
    for direction in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]] {
        if directed_arc_contains(
            start_vector,
            end_vector,
            direction,
            clockwise,
            major,
            radius,
        ) {
            normalize_coordinate(center[0] + radius * direction[0])?;
            normalize_coordinate(center[1] + radius * direction[1])?;
        }
    }
    Ok(())
}

fn directed_arc_contains(
    start: [f64; 2],
    end: [f64; 2],
    direction: [f64; 2],
    clockwise: bool,
    major: bool,
    radius: f64,
) -> bool {
    let (from, to) = if clockwise {
        (end, start)
    } else {
        (start, end)
    };
    let tolerance = DXF_GEOMETRY_EPSILON_MM * radius.max(1.0);
    if major {
        !(cross2(to, direction) > tolerance && cross2(direction, from) > tolerance)
    } else {
        cross2(from, direction) >= -tolerance && cross2(direction, to) >= -tolerance
    }
}

pub(super) fn whole_turn_arc(record: &[DxfPair<'_>]) -> Result<bool, DxfImportError> {
    Ok(crate::underlay::drawn::whole_turn(
        parse_required_number(record, 50)?,
        parse_required_number(record, 51)?,
    ))
}

/// A CIRCLE, or an ARC of a whole turn (`entity`), as its closed profile.
pub(super) fn parse_circle(
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    ordinal: usize,
    diagnostics: &mut DiagnosticCounts,
    entity: &str,
) -> Result<(OrderedProfile, crate::underlay::drawn::DrawnShape), DxfImportError> {
    let layer = parse_layer(record)?;
    let mirrored = ensure_planar_ocs(record)?;
    let accepted: &[i16] = if entity == "ARC" {
        &[5, 8, 10, 20, 30, 40, 50, 51, 100, 210, 220, 230]
    } else {
        &[5, 8, 10, 20, 30, 39, 40, 100, 210, 220, 230]
    };
    report_ignored_groups(entity, record, accepted, diagnostics)?;
    let scale = units.millimetres_per_unit();
    let center = parse_xy(record, 10, 20, scale)?;
    let radius = scale_coordinate(parse_required_number(record, 40)?, scale)?;
    if radius <= DXF_GEOMETRY_EPSILON_MM {
        return Err(DxfImportError::DegenerateGeometry);
    }
    let right = [normalize_coordinate(center[0] + radius)?, center[1]];
    let left = [normalize_coordinate(center[0] - radius)?, center[1]];
    normalize_coordinate(center[1] + radius)?;
    normalize_coordinate(center[1] - radius)?;
    ensure_distinct(right, left)?;
    let segments = vec![
        ProfileSegment::CircularArc {
            start_mm: right,
            end_mm: left,
            center_mm: center,
            clockwise: false,
        },
        ProfileSegment::CircularArc {
            start_mm: left,
            end_mm: right,
            center_mm: center,
            clockwise: false,
        },
    ];
    let profile = OrderedProfile {
        layer,
        ordinal,
        style: EntityStyle::default(),
        segments: if mirrored {
            segments.into_iter().map(mirror_ocs).collect()
        } else {
            segments
        },
        closed: true,
    };
    let circle = crate::underlay::drawn::DrawnShape::Circle {
        center_mm: if mirrored {
            [-center[0], center[1]]
        } else {
            center
        },
        radius_mm: radius,
    };
    Ok((profile, circle))
}

pub(super) fn parse_arc(
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    diagnostics: &mut DiagnosticCounts,
) -> Result<(LooseSegment, crate::underlay::drawn::DrawnShape), DxfImportError> {
    let layer = parse_layer(record)?;
    let mirrored = ensure_planar_ocs(record)?;
    report_ignored_groups(
        "ARC",
        record,
        &[5, 8, 10, 20, 30, 40, 50, 51, 100, 210, 220, 230],
        diagnostics,
    )?;
    let scale = units.millimetres_per_unit();
    let center = parse_xy(record, 10, 20, scale)?;
    let radius = scale_coordinate(parse_required_number(record, 40)?, scale)?;
    if radius <= DXF_GEOMETRY_EPSILON_MM {
        return Err(DxfImportError::DegenerateGeometry);
    }
    let start_angle = parse_required_number(record, 50)?.rem_euclid(360.0);
    let end_angle = parse_required_number(record, 51)?.rem_euclid(360.0);
    let sweep = (end_angle - start_angle).rem_euclid(360.0);
    if sweep <= f64::EPSILON || (360.0 - sweep) <= f64::EPSILON {
        return Err(DxfImportError::DegenerateGeometry);
    }
    let (start_sin, start_cos) = deterministic_sin_cos_degrees(start_angle);
    let (end_sin, end_cos) = deterministic_sin_cos_degrees(end_angle);
    let start = [
        normalize_coordinate(center[0] + radius * start_cos)?,
        normalize_coordinate(center[1] + radius * start_sin)?,
    ];
    let end = [
        normalize_coordinate(center[0] + radius * end_cos)?,
        normalize_coordinate(center[1] + radius * end_sin)?,
    ];
    validate_arc_sweep_envelope(start, end, center, radius, false, sweep > 180.0)?;
    ensure_distinct(start, end)?;
    let segment = ProfileSegment::CircularArc {
        start_mm: start,
        end_mm: end,
        center_mm: center,
        clockwise: false,
    };
    let arc = crate::underlay::drawn::DrawnShape::Arc {
        center_mm: if mirrored {
            [-center[0], center[1]]
        } else {
            center
        },
        radius_mm: radius,
        start_deg: if mirrored {
            180. - end_angle
        } else {
            start_angle
        },
        end_deg: if mirrored {
            180. - start_angle
        } else {
            end_angle
        },
    };
    let loose = LooseSegment {
        layer,
        ordinal: 0,
        style: EntityStyle::default(),
        segment: if mirrored {
            mirror_ocs(segment)
        } else {
            segment
        },
    };
    Ok((loose, arc))
}
