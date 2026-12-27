//! A drawn outline as a program writes it: with the six decimals that are easier to read, and
//! with every digit where it runs along an edge of the part or along another outline, where
//! those would leave a skin between the two.
use super::PushedArea;
use ketchup_geometry::linalg::{point_segment_distance2, sub2};
use ketchup_model::document::{ProfileSegment, SpatialPathSegment, Transform};
use ketchup_model::path_chain::PlaneAxes;
use ketchup_model::tolerance::{APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM};
use ketchup_program::source_edit::{number_literal, quote, written};

/// The coordinates that keep every digit.
type Exact = [bool; 2];

fn either(a: Exact, b: Exact) -> Exact {
    [a[0] || b[0], a[1] || b[1]]
}

/// What a point has to keep to stay on `border`: how far a level line is along the other axis
/// does not matter.
fn kept_on(border: &ProfileSegment) -> Exact {
    let ProfileSegment::Line { start_mm, end_mm } = border else {
        return [true; 2];
    };
    let level = [0, 1].map(|axis| (start_mm[axis] - end_mm[axis]).abs() <= APPROXIMATION);
    if level == [false; 2] {
        [true; 2]
    } else {
        level
    }
}

/// Whether `point` is on `piece`, of an arc on its whole circle.
fn is_on(piece: &ProfileSegment, point: [f64; 2]) -> bool {
    match piece {
        ProfileSegment::Line { start_mm, end_mm } => {
            point_segment_distance2(point, *start_mm, *end_mm) <= APPROXIMATION
        }
        ProfileSegment::CircularArc {
            start_mm,
            center_mm,
            ..
        } => (distance(point, *center_mm) - distance(*start_mm, *center_mm)).abs() <= APPROXIMATION,
        ProfileSegment::CubicBezier { .. } | ProfileSegment::Spline { .. } => false,
    }
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    let [x, y] = sub2(a, b);
    x.hypot(y)
}

/// Whether the arc `arc` touches or runs along `border` between the ends of the two.
fn is_touched(arc: &ProfileSegment, border: &ProfileSegment) -> bool {
    let circle = |piece: &ProfileSegment| match piece {
        ProfileSegment::CircularArc {
            start_mm,
            center_mm,
            ..
        } => Some((*center_mm, distance(*start_mm, *center_mm))),
        _ => None,
    };
    let Some((center, radius)) = circle(arc) else {
        return false;
    };
    match (circle(border), border) {
        (Some((other, wide)), _) => {
            let apart = distance(center, other);
            [(radius - wide).abs(), radius + wide]
                .iter()
                .any(|touching| (apart - touching).abs() <= APPROXIMATION)
        }
        (None, ProfileSegment::Line { start_mm, end_mm }) => {
            (point_segment_distance2(center, *start_mm, *end_mm) - radius).abs() <= APPROXIMATION
        }
        _ => false,
    }
}

/// What all of `piece` has to keep to stay along `borders`.
fn kept_of(piece: &ProfileSegment, borders: &[ProfileSegment]) -> Exact {
    let touched = borders.iter().any(|border| {
        [border.start_mm(), border.end_mm()]
            .iter()
            .any(|end| is_on(piece, *end))
            || is_touched(piece, border)
            || is_touched(border, piece)
    });
    if touched { kept_on(piece) } else { [false; 2] }
}

/// `outline`, which is closed, with six decimals where it need not run along `borders`.
fn tidied(outline: &[ProfileSegment], borders: &[ProfileSegment]) -> Vec<ProfileSegment> {
    let of_pieces = (outline.iter())
        .map(|piece| kept_of(piece, borders))
        .collect::<Vec<_>>();
    // The corner a piece starts at is the end of the one before it.
    let of_corners = (outline.iter().zip(&of_pieces))
        .zip(of_pieces.iter().cycle().skip(outline.len().max(1) - 1))
        .map(|((piece, own), before)| {
            let point = piece.start_mm();
            let on = borders.iter().filter(|border| is_on(border, point));
            on.map(kept_on).fold(either(*own, *before), either)
        })
        .collect::<Vec<_>>();
    let tidy = |point: [f64; 2], exact: Exact| {
        [0, 1].map(|axis| {
            let value = written(point[axis]);
            let is_close = (value - point[axis]).abs() <= DEFAULT_LINEAR_TOLERANCE_MM;
            if exact[axis] && !is_close {
                point[axis]
            } else {
                value
            }
        })
    };
    (outline.iter().zip(&of_pieces).enumerate())
        .map(|(index, (piece, own))| {
            let start_mm = tidy(piece.start_mm(), of_corners[index]);
            let end_mm = tidy(piece.end_mm(), of_corners[(index + 1) % outline.len()]);
            match piece {
                ProfileSegment::Line { .. } => ProfileSegment::Line { start_mm, end_mm },
                ProfileSegment::CircularArc {
                    center_mm,
                    clockwise,
                    ..
                } => ProfileSegment::CircularArc {
                    start_mm,
                    end_mm,
                    center_mm: tidy(*center_mm, *own),
                    clockwise: *clockwise,
                },
                ProfileSegment::CubicBezier {
                    control_1_mm,
                    control_2_mm,
                    ..
                } => ProfileSegment::CubicBezier {
                    start_mm,
                    control_1_mm: tidy(*control_1_mm, *own),
                    control_2_mm: tidy(*control_2_mm, *own),
                    end_mm,
                },
                ProfileSegment::Spline { .. } => piece.clone(),
            }
        })
        .collect()
}

/// The outline as a program writes it beside `borders`, which when unknown leave it every digit:
/// a point list for a polygon, named segments when it holds arcs or cubics; `None` when it
/// holds a spline, which a program profile cannot express.
pub(super) fn program_profile(
    segments: &[ProfileSegment],
    borders: Option<&[ProfileSegment]>,
) -> Option<String> {
    let segments = borders.map_or_else(|| segments.to_vec(), |borders| tidied(segments, borders));
    let pair = |[u, v]: [f64; 2]| format!("[{}, {}]", number_literal(u), number_literal(v));
    if (segments.iter()).all(|segment| matches!(segment, ProfileSegment::Line { .. })) {
        let points = segments.iter().map(|segment| pair(segment.start_mm()));
        return Some(format!("[{}]", points.collect::<Vec<_>>().join(", ")));
    }
    let items = segments.iter().enumerate().map(|(index, segment)| {
        let name = quote(&format!("edge{}", index + 1));
        let ends = format!("{}, {}", pair(segment.start_mm()), pair(segment.end_mm()));
        Some(match segment {
            ProfileSegment::Line { .. } => format!("[{name}, {ends}]"),
            ProfileSegment::CircularArc {
                center_mm: [u, v],
                clockwise,
                ..
            } => format!(
                "[{name}, {ends}, {{\"center\": ({}, {}), \"clockwise\": {}}}]",
                number_literal(*u),
                number_literal(*v),
                if *clockwise { "True" } else { "False" }
            ),
            ProfileSegment::CubicBezier {
                control_1_mm,
                control_2_mm,
                ..
            } => format!(
                "[{name}, {ends}, {{\"controls\": [{}, {}]}}]",
                pair(*control_1_mm),
                pair(*control_2_mm)
            ),
            ProfileSegment::Spline { .. } => return None,
        })
    });
    Some(format!(
        "[{}]",
        items.collect::<Option<Vec<_>>>()?.join(", ")
    ))
}

/// The border of `area` and what stays inside it, as a program writes them in the plane of
/// `axes` on a part that ends at `borders` there.
pub(super) fn program_outlines(
    area: &PushedArea,
    axes: &PlaneAxes,
    borders: Option<&[ProfileSegment]>,
) -> Option<(String, Vec<String>)> {
    let outlines = area.outlines(&Transform::identity())?;
    let flat = |pieces: &Vec<SpatialPathSegment>| {
        (pieces.iter())
            .map(|piece| axes.flattened(piece))
            .collect::<Vec<_>>()
    };
    let flat = std::iter::once(&outlines.outer)
        .chain(&outlines.holes)
        .map(flat)
        .collect::<Vec<_>>();
    let mut written = flat.iter().enumerate().map(|(index, outline)| {
        // Those beside it are borders to it, too.
        let borders = borders.map(|borders| {
            let others = flat.iter().enumerate().filter(|(other, _)| *other != index);
            let others = others.flat_map(|(_, outline)| outline);
            borders.iter().chain(others).cloned().collect::<Vec<_>>()
        });
        program_profile(outline, borders.as_deref())
    });
    let outer = written.next()??;
    Some((outer, written.collect::<Option<_>>()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polygon(corners: &[[f64; 2]]) -> Vec<ProfileSegment> {
        (corners.iter().zip(corners.iter().cycle().skip(1)))
            .map(|(from, to)| ProfileSegment::Line {
                start_mm: *from,
                end_mm: *to,
            })
            .collect()
    }

    fn circle([x, y]: [f64; 2], radius: f64) -> Vec<ProfileSegment> {
        [[x + radius, x - radius], [x - radius, x + radius]]
            .map(|[from, to]| ProfileSegment::CircularArc {
                start_mm: [from, y],
                end_mm: [to, y],
                center_mm: [x, y],
                clockwise: false,
            })
            .to_vec()
    }

    const THIRD: f64 = 100.0 / 3.0;
    const CLICKED: f64 = 7.123_456_789_012;

    #[test]
    fn only_a_coordinate_on_an_edge_keeps_every_digit() {
        let face = polygon(&[[0.0, 0.0], [THIRD, 0.0], [THIRD, 60.0], [0.0, 60.0]]);
        let free = polygon(&[[CLICKED, 1.0], [12.0, 1.0], [12.0, CLICKED]]);
        assert_eq!(
            program_profile(&free, Some(&face)).unwrap(),
            "[[7.123457, 1], [12, 1], [12, 7.123457]]"
        );
        let to_the_edge = polygon(&[[12.0, CLICKED], [THIRD, CLICKED], [THIRD, 50.0]]);
        assert_eq!(
            program_profile(&to_the_edge, Some(&face)).unwrap(),
            format!("[[12, 7.123457], [{THIRD}, 7.123457], [{THIRD}, 50]]")
        );
        // Past the ends of the edge as well.
        let along = polygon(&[[12.0, -5.0], [THIRD, -5.0], [THIRD, 65.0]]);
        assert_eq!(
            program_profile(&along, Some(&face)).unwrap(),
            format!("[[12, -5], [{THIRD}, -5], [{THIRD}, 65]]")
        );
        // On a slanted edge both count, and with an edge unknown all do.
        let slanted = polygon(&[[0.0, 0.0], [THIRD, 0.0], [0.0, THIRD]]);
        let half = THIRD / 2.0;
        let corner = polygon(&[[half, half], [2.0, CLICKED], [2.0, 1.0]]);
        assert_eq!(
            program_profile(&corner, Some(&slanted)).unwrap(),
            format!("[[{half}, {half}], [2, 7.123457], [2, 1]]")
        );
        assert_eq!(
            program_profile(&corner, None).unwrap(),
            format!("[[{half}, {half}], [2, {CLICKED}], [2, 1]]")
        );
    }

    #[test]
    fn an_arc_is_as_exact_as_what_it_touches() {
        let round = |borders: &[ProfileSegment]| {
            program_profile(&circle([CLICKED, 20.0], THIRD), Some(borders)).unwrap()
        };
        let free = round(&polygon(&[[90.0, 0.0], [95.0, 0.0], [95.0, 5.0]]));
        assert!(
            free.contains("[40.45679, 20]") && free.contains("(7.123457, 20)"),
            "{free}"
        );
        let edge = CLICKED + THIRD;
        for touched in [
            polygon(&[[edge, 0.0], [95.0, 0.0], [95.0, 60.0], [edge, 60.0]]),
            circle([CLICKED, 20.0], THIRD),
            circle([edge + 5.0, 20.0], 5.0),
        ] {
            let exact = round(&touched);
            assert!(
                exact.contains(&format!("[{edge}, 20]"))
                    && exact.contains(&format!("({CLICKED}, 20)")),
                "{exact}"
            );
        }
    }
}
