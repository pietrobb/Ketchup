//! The outline of a blank that is not a rectangle, as woodWOP mills it: the
//! program is set up on the rectangle around the outline, which is sawn first,
//! and contour macro 105 mills each run of the outline that leaves that
//! rectangle (its arcs and its edges inside it) through the part, as JAF Holz
//! programs a table top with rounded corners (2026-11-06).

use super::*;
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// How far below the part the router mills its outline, as JAF Holz mills it.
const BELOW_THE_PART_MM: &str = "-0.3";

/// The contour definitions of an outline, written before the workpiece, and
/// the macros that mill them.
pub(super) struct Outline {
    pub(super) contours: String,
    pub(super) macros: Vec<String>,
}

/// The woodWOP stock frame of a blank of lines and arcs drawn on a face of
/// the part and extruded through its thickness, set up on the rectangle
/// around the outline. An outline drawn on an edge is not seen from the face
/// the machine mills from: it has none.
pub(in crate::fabrication) fn shaped_stock_frame(
    stock: &GeneralMachiningGeometry,
) -> Option<WoodwopStockFrame> {
    let GeneralMachiningGeometry::PrismaticStock { length_axis, .. } = stock else {
        return None;
    };
    let frame = woodwop_blank_frame(stock_blank(stock, bounding_profile)?);
    (definition_axis(*length_axis)? == frame.definition_axes[2]).then_some(frame)
}

/// The rectangle around a closed cross-section of lines and arcs, in profile
/// coordinates, extruded by `length_mm`.
fn bounding_profile(
    cross_section: &[GeneralMachiningSegment],
    length_mm: f64,
    _: f64,
    _: f64,
) -> Option<StockBlank> {
    let ends = |segment: &GeneralMachiningSegment| match *segment {
        GeneralMachiningSegment::Line { start_mm, end_mm }
        | GeneralMachiningSegment::CircularArc {
            start_mm, end_mm, ..
        } => (start_mm, end_mm),
    };
    let closed = cross_section
        .iter()
        .zip(cross_section.iter().cycle().skip(1))
        .all(|(segment, next)| {
            distance(ends(segment).1, ends(next).0) <= DEFAULT_LINEAR_TOLERANCE_MM
        });
    let [minimum, maximum] = profile_bounds(cross_section)?;
    let extents_mm = [maximum[0] - minimum[0], maximum[1] - minimum[1], length_mm];
    (closed
        && extents_mm
            .iter()
            .all(|extent| extent.is_finite() && *extent > 0.0))
    .then_some(StockBlank {
        corner_mm: [minimum[0], minimum[1], 0.0],
        extents_mm,
    })
}

fn distance(first: [f64; 2], second: [f64; 2]) -> f64 {
    (first[0] - second[0]).hypot(first[1] - second[1])
}

/// One edge of the outline in machine X and Y: a line, or an arc about its
/// centre, anticlockwise or not.
#[derive(Clone, Copy)]
struct Edge {
    start: [f64; 2],
    end: [f64; 2],
    arc: Option<([f64; 2], bool)>,
}

impl Edge {
    fn reversed(self) -> Self {
        Self {
            start: self.end,
            end: self.start,
            arc: self
                .arc
                .map(|(center, anticlockwise)| (center, !anticlockwise)),
        }
    }

    /// Twice the signed area the edge sweeps about the origin, positive
    /// anticlockwise: summed over a closed outline, twice its area.
    fn doubled_area(self) -> f64 {
        let chord = self.start[0] * self.end[1] - self.end[0] * self.start[1];
        let Some((center, anticlockwise)) = self.arc else {
            return chord;
        };
        let angle = |point: [f64; 2]| (point[1] - center[1]).atan2(point[0] - center[0]);
        let turn = angle(self.end) - angle(self.start);
        let tau = std::f64::consts::TAU;
        let mut sweep = if anticlockwise { turn } else { -turn }.rem_euclid(tau);
        if sweep == 0.0 {
            sweep = tau;
        }
        let segment = distance(center, self.start).powi(2) * (sweep - sweep.sin());
        chord + if anticlockwise { segment } else { -segment }
    }
}

/// The contours and macro 105 of the outline of `stock`, laid in `frame`
/// and milled with `tool`: each run of the outline off the sawn rectangle,
/// anticlockwise with the tool outside the part.
pub(super) fn outline(
    stock: &GeneralMachiningGeometry,
    frame: WoodwopStockFrame,
    tool: u32,
) -> Option<Outline> {
    let edges = machine_edges(stock, frame)?;
    mill_runs(&edges, frame, tool)
}

fn machine_edges(stock: &GeneralMachiningGeometry, frame: WoodwopStockFrame) -> Option<Vec<Edge>> {
    let GeneralMachiningGeometry::PrismaticStock {
        frame: profile,
        cross_section,
        start_mm,
        ..
    } = stock
    else {
        return None;
    };
    let point = |point: [f64; 2]| {
        let machine = woodwop_coordinate(
            std::array::from_fn(|axis| {
                start_mm[axis] + profile.x_axis[axis] * point[0] + profile.y_axis[axis] * point[1]
            }),
            frame,
        );
        [machine[0], machine[1]]
    };
    let x = woodwop_direction(profile.x_axis, frame);
    let y = woodwop_direction(profile.y_axis, frame);
    let mirrored = x[0] * y[1] - x[1] * y[0] < 0.0;
    let mut edges = cross_section
        .iter()
        .map(|segment| match *segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => Edge {
                start: point(start_mm),
                end: point(end_mm),
                arc: None,
            },
            GeneralMachiningSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => Edge {
                start: point(start_mm),
                end: point(end_mm),
                arc: Some((point(center_mm), clockwise == mirrored)),
            },
        })
        .collect::<Vec<_>>();
    let area = edges.iter().map(|edge| edge.doubled_area()).sum::<f64>();
    if !area.is_finite() || area == 0.0 {
        return None;
    }
    if area < 0.0 {
        edges = edges.into_iter().rev().map(Edge::reversed).collect();
    }
    Some(edges)
}

/// The same oriented boundary as macro 105, including the sawn segments.
pub(super) fn drawing_vertices(
    stock: &GeneralMachiningGeometry,
    frame: WoodwopStockFrame,
) -> Option<Vec<([f64; 2], f64)>> {
    machine_edges(stock, frame)?
        .into_iter()
        .map(|edge| {
            let mut bulge = 0.0;
            if let Some((center, ccw)) = edge.arc {
                let angle = |p: [f64; 2]| (p[1] - center[1]).atan2(p[0] - center[0]);
                let sign = if ccw { 1.0 } else { -1.0 };
                let sweep = (sign * (angle(edge.end) - angle(edge.start)))
                    .rem_euclid(std::f64::consts::TAU);
                if sweep == 0.0 {
                    return None;
                }
                bulge = sign * (sweep / 4.0).tan();
            }
            Some((edge.start, bulge))
        })
        .collect()
}

fn mill_runs(edges: &[Edge], frame: WoodwopStockFrame, tool: u32) -> Option<Outline> {
    let [length, width, thickness] = frame.dimensions_mm;
    let on = |value: f64, side: f64| (value - side).abs() <= DEFAULT_LINEAR_TOLERANCE_MM;
    let along = |edge: &Edge, axis: usize, side: f64| {
        on(edge.start[axis], side) && on(edge.end[axis], side)
    };
    let sawn = |edge: &Edge| {
        edge.arc.is_none()
            && (along(edge, 0, 0.0)
                || along(edge, 0, length)
                || along(edge, 1, 0.0)
                || along(edge, 1, width))
    };
    // Each run starts after a sawn edge, the first one after the front edge
    // (Y = 0) where the outline has it; an outline with none is one run.
    let count = edges.len();
    let first = (0..count)
        .find(|index| along(&edges[*index], 1, 0.0) && sawn(&edges[*index]))
        .or_else(|| (0..count).find(|index| sawn(&edges[*index])))
        .map_or(0, |index| index + 1);
    let mut runs = Vec::<Vec<Edge>>::new();
    let mut run = Vec::new();
    for edge in (0..count).map(|offset| edges[(first + offset) % count]) {
        if sawn(&edge) {
            runs.extend((!run.is_empty()).then(|| std::mem::take(&mut run)));
        } else {
            run.push(edge);
        }
    }
    runs.extend((!run.is_empty()).then_some(run));
    let mut outline = Outline {
        contours: String::new(),
        macros: Vec::new(),
    };
    for (index, run) in runs.iter().enumerate() {
        let number = index + 1;
        outline.contours.push_str(&contour(number, run, thickness)?);
        outline.macros.push(format!(
            "<105 \\Konturfraesen\\\nEA=\"{number}:0\"\nMDA=\"TAN\"\nRK=\"WRKR\"\nEE=\"{number}:{}\"\nMDE=\"TAN_AB\"\nEM=\"0\"\nRI=\"1\"\nTNO=\"{tool}\"\nSM=\"0\"\nS_=\"STANDARD\"\nF_=\"STANDARD\"\nAB=\"0\"\nZA=\"{BELOW_THE_PART_MM}\"\nKM=\"outline off the sawn rectangle, milled through\"\n??=\"1\"\nEN=\"1\"\n",
            run.len()
        ));
    }
    Some(outline)
}

/// Contour `number` of `run` on the top face at `z`: its start point, then
/// each line and arc, every value also as woodWOP writes it evaluated.
fn contour(number: usize, run: &[Edge], z: f64) -> Option<String> {
    let rounded = |value: f64| (value * 10_000.0).round() / 10_000.0 + 0.0;
    let mut text = format!("]{number}\n");
    let mut entry = |index: usize, kind: &str, values: &[(&str, f64)]| -> Option<()> {
        if values.iter().any(|(_, value)| !value.is_finite()) {
            return None;
        }
        text.push_str(&format!("$E{index}\n{kind}\n"));
        for (name, value) in values {
            text.push_str(&format!("{name}={}\n", format_number(rounded(*value))));
            if *name == "Z" && kind == "KP" {
                text.push_str("KO=00\n");
            }
        }
        for (name, value) in values {
            if *name == "DS" {
                text.push_str(&format!(".DS={value}\n"));
            } else {
                text.push_str(&format!(".{name}={:.4}\n", rounded(*value)));
            }
        }
        text.push('\n');
        Some(())
    };
    let start = run.first()?.start;
    entry(0, "KP", &[("X", start[0]), ("Y", start[1]), ("Z", z)])?;
    for (index, edge) in run.iter().enumerate() {
        let end = [("X", edge.end[0]), ("Y", edge.end[1]), ("Z", z)];
        match edge.arc {
            None => entry(index + 1, "KL", &end)?,
            Some((center, anticlockwise)) => entry(
                index + 1,
                "KA",
                &[
                    end[0],
                    end[1],
                    end[2],
                    ("I", center[0]),
                    ("J", center[1]),
                    ("DS", f64::from(u8::from(anticlockwise))),
                    ("R", distance(center, edge.end)),
                ],
            )?,
        }
    }
    Some(text)
}
