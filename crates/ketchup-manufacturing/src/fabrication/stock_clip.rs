//! Clipping a cut to the stock it is machined from: the hull of the stock,
//! whether a tool takes anything from it, and the cut described from the face
//! it enters.

use super::*;

/// The range the hull of `points` covers along `direction`, measured from
/// `origin`.
pub(super) fn extent_along(
    points: &[[f64; 3]],
    origin: [f64; 3],
    direction: [f64; 3],
) -> (f64, f64) {
    points
        .iter()
        .map(|point| {
            (0..3)
                .map(|axis| (point[axis] - origin[axis]) * direction[axis])
                .sum::<f64>()
        })
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), along| {
            (low.min(along), high.max(along))
        })
}

/// The range the stock of `hull` covers along `interval`, measured as it is.
fn stock_along(
    hull: &[[f64; 3]],
    profile: &ExactBRepProfile,
    interval: ExactBRepLinearInterval,
) -> (f64, f64) {
    extent_along(
        hull,
        profile.frame().origin.to_array(),
        interval.direction(),
    )
}

/// A blind cut is machined from the stock face it opens on. Returns whether
/// that face is at the end of `interval` rather than at its start.
pub(super) fn blind_cut_enters_at_end(
    hull: &[[f64; 3]],
    profile: &ExactBRepProfile,
    interval: ExactBRepLinearInterval,
) -> bool {
    let (low, high) = stock_along(hull, profile, interval);
    (interval.end_mm() - high).abs() <= ROUNDING && interval.start_mm() > low + ROUNDING
}

/// Whether the blind cut `machining` along `interval` reaches from face to
/// face of the stock, so it cuts through it (JAF P05: a notch cut 30 deep into
/// a 29 mm part). A drilling keeps its depth.
pub(super) fn spans_stock(
    hull: &[[f64; 3]],
    profile: &ExactBRepProfile,
    interval: ExactBRepLinearInterval,
    machining: &GeneralMachiningGeometry,
) -> bool {
    let (low, high) = stock_along(hull, profile, interval);
    !matches!(machining, GeneralMachiningGeometry::CircularDrill { .. })
        && interval.start_mm() <= low + ROUNDING
        && interval.end_mm() >= high - ROUNDING
}

/// The corners of the box `[minimum, maximum]`.
pub(super) fn box_corners([minimum, maximum]: [[f64; 3]; 2]) -> Vec<[f64; 3]> {
    (0..8)
        .map(|corner| {
            std::array::from_fn(|axis| {
                if corner >> axis & 1 == 1 {
                    maximum[axis]
                } else {
                    minimum[axis]
                }
            })
        })
        .collect()
}

/// Points whose hull holds the stock prism `stock`: its cross-section's
/// corners at both ends, an arc by the square about its circle. The box of a
/// worktop drawn at a slant reaches past its ends, so a groove cut into an
/// end would seem to enter through no face of it (operator kitchen
/// 2026-11-28). Any other stock is held by its `bounds`.
pub(super) fn stock_hull(stock: &GeneralMachiningGeometry, bounds: [[f64; 3]; 2]) -> Vec<[f64; 3]> {
    let GeneralMachiningGeometry::PrismaticStock {
        frame,
        cross_section,
        start_mm,
        length_axis,
        length_mm,
        ..
    } = stock
    else {
        return box_corners(bounds);
    };
    let mut section = Vec::new();
    for segment in cross_section {
        match segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => {
                section.extend([*start_mm, *end_mm]);
            }
            GeneralMachiningSegment::CircularArc {
                start_mm,
                center_mm,
                ..
            } => {
                let radius = (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                for [x, y] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
                    section.push([center_mm[0] + x * radius, center_mm[1] + y * radius]);
                }
            }
        }
    }
    // The section is drawn in the frame; its first end lies at `start_mm`.
    section
        .into_iter()
        .flat_map(|[u, v]| {
            [0.0, *length_mm].map(|along| {
                std::array::from_fn(|axis| {
                    start_mm[axis]
                        + frame.x_axis[axis] * u
                        + frame.y_axis[axis] * v
                        + length_axis[axis] * along
                })
            })
        })
        .collect()
}

/// Whether the profile cut `machining` takes anything from the stock of
/// `bounds`: a tool beside the stock or past its end removes nothing, so it is
/// not machined, neither refused nor written beside the part (review
/// 2026-11-01 MF-105). An arc is taken as its whole circle, so a tool near the
/// stock is kept.
pub(super) fn cuts_stock(machining: &GeneralMachiningGeometry, bounds: &[[f64; 3]]) -> bool {
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = machining
    else {
        return true;
    };
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut take = |point: [f64; 2], reach: f64| {
        for axis in 0..2 {
            low[axis] = low[axis].min(point[axis] - reach);
            high[axis] = high[axis].max(point[axis] + reach);
        }
    };
    for segment in segments {
        match segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => {
                take(*start_mm, 0.0);
                take(*end_mm, 0.0);
            }
            GeneralMachiningSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                ..
            } => {
                let radius = (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                take(*center_mm, radius);
                take(*end_mm, 0.0);
            }
        }
    }
    let overlaps = |axis: [f64; 3], first: f64, last: f64| {
        let (low, high) = extent_along(bounds, frame.origin_mm, axis);
        last.min(high) - first.max(low) > ROUNDING
    };
    overlaps(frame.normal, *start_mm, *end_mm)
        && overlaps(frame.x_axis, low[0], high[0])
        && overlaps(frame.y_axis, low[1], high[1])
}

/// A Boolean tool may reach past the stock. The cut is machined only where the
/// stock is (its interval clipped to the stock along the normal), and a cut
/// that opens only on the far face is described from that face, like a blind
/// profile cut. A rectangular cut that neither enters nor leaves through a face
/// along its normal (open only to a side) is described along the profile axis
/// through whose face it opens, so a notch or a side pocket is machined from
/// that face. None when nothing of the tool lies in the stock, or when no
/// description enters through a face (another profile open only to a side, or
/// a cavity): the tool would have to pass through material that stays.
pub(super) fn within_stock(
    machining: GeneralMachiningGeometry,
    bounds: &[[f64; 3]],
) -> Option<GeneralMachiningGeometry> {
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = machining
    else {
        return Some(machining);
    };
    let (low, high) = extent_along(bounds, frame.origin_mm, frame.normal);
    let (start_mm, end_mm) = (start_mm.max(low), end_mm.min(high));
    if end_mm - start_mm <= ROUNDING {
        return None;
    }
    if let Some(cut) = clipped_along(frame, segments.clone(), start_mm, end_mm, bounds) {
        return Some(cut);
    }
    let [[x0, y0], [x1, y1]] = rectangle(&segments)?;
    let overlaps = |axis: [f64; 3], first: f64, last: f64| {
        let (low, high) = extent_along(bounds, frame.origin_mm, axis);
        last.min(high) - first.max(low) > ROUNDING
    };
    if !overlaps(frame.x_axis, x0, x1) || !overlaps(frame.y_axis, y0, y1) {
        return None;
    }
    // Right-handed turns of the frame: (y, normal, x) and (normal, x, y).
    let along_x = GeneralMachiningFrame {
        x_axis: frame.y_axis,
        y_axis: frame.normal,
        normal: frame.x_axis,
        ..frame
    };
    let along_y = GeneralMachiningFrame {
        x_axis: frame.normal,
        y_axis: frame.x_axis,
        normal: frame.y_axis,
        ..frame
    };
    [
        (along_x, [y0, start_mm], [y1, end_mm], x0, x1),
        (along_y, [start_mm, x0], [end_mm, x1], y0, y1),
    ]
    .into_iter()
    .find_map(|(frame, low, high, start_mm, end_mm)| {
        clipped_along(
            frame,
            rectangle_segments(low, high),
            start_mm,
            end_mm,
            bounds,
        )
    })
}

/// The cut clipped to the stock along its normal, described from the face it
/// enters; None when it neither enters nor leaves through a face there.
fn clipped_along(
    frame: GeneralMachiningFrame,
    segments: Vec<GeneralMachiningSegment>,
    start_mm: f64,
    end_mm: f64,
    bounds: &[[f64; 3]],
) -> Option<GeneralMachiningGeometry> {
    let (low, high) = extent_along(bounds, frame.origin_mm, frame.normal);
    let (start_mm, end_mm) = (start_mm.max(low), end_mm.min(high));
    let (enters, leaves) = (start_mm <= low + ROUNDING, end_mm >= high - ROUNDING);
    if end_mm - start_mm <= ROUNDING || !(enters || leaves) {
        return None;
    }
    let clipped = GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    };
    Some(if !enters {
        entering_from_end(clipped)
    } else {
        clipped
    })
}

/// The corners `[[x0, y0], [x1, y1]]` of a profile that is a rectangle along
/// its frame axes.
pub(super) fn rectangle(segments: &[GeneralMachiningSegment]) -> Option<[[f64; 2]; 2]> {
    let lines = segments
        .iter()
        .map(|segment| match segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => Some((*start_mm, *end_mm)),
            GeneralMachiningSegment::CircularArc { .. } => None,
        })
        .collect::<Option<Vec<_>>>()?;
    if lines.len() != 4 {
        return None;
    }
    let points = || lines.iter().flat_map(|(start, end)| [*start, *end]);
    let low = [0, 1].map(|axis| points().map(|p| p[axis]).fold(f64::INFINITY, f64::min));
    let high = [0, 1].map(|axis| points().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max));
    let close = |left: f64, right: f64| (left - right).abs() <= ROUNDING;
    let corner =
        |p: [f64; 2]| (0..2).all(|axis| close(p[axis], low[axis]) || close(p[axis], high[axis]));
    let square = lines.iter().all(|(start, end)| {
        corner(*start) && corner(*end) && (close(start[0], end[0]) != close(start[1], end[1]))
    });
    (square && (0..2).all(|axis| high[axis] - low[axis] > ROUNDING)).then_some([low, high])
}

pub(super) fn rectangle_segments(
    [x0, y0]: [f64; 2],
    [x1, y1]: [f64; 2],
) -> Vec<GeneralMachiningSegment> {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
        .into_iter()
        .zip([[x1, y0], [x1, y1], [x0, y1], [x0, y0]])
        .map(|(start_mm, end_mm)| GeneralMachiningSegment::Line { start_mm, end_mm })
        .collect()
}
