//! How the shop lays a part for a woodWOP setup, in words and in a drawing
//! that can be compared between its setups (CENTAURY 8203: JAF Holz turned
//! the studio table top over about its short edge, while setup A had been
//! programmed turned over about its long edge, and nothing said which). A
//! part is turned over about its long edge, the machine X axis: X stays and
//! the edge at Y=0 goes to Y=width. Each setup marks the same physical edge,
//! named by the way it faces in the model, and its corner at X=0.

use super::*;

/// The schema of the drawing of one setup.
pub(in crate::fabrication) const HOMAG_SETUP_DRAWING_V1: &str = "ketchup.homag-setup-drawing.v1";

/// How one program lays its part: turned over or not, its size in the
/// program, where the reference edge lies and what the program machines.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::fabrication) struct SetupSheet {
    pub(in crate::fabrication) turned_over: bool,
    size_mm: [f64; 2],
    /// The reference edge is the long edge at Y=width, else the one at Y=0.
    edge_at_far_side: bool,
    /// The way the reference edge faces in the model, and the end at X=0.
    edge: &'static str,
    end: &'static str,
    features: Vec<Feature>,
}

/// What a program machines into the face up, where it shows on the drawing.
#[derive(Clone, Debug, PartialEq)]
enum Feature {
    Drill { at: [f64; 2], diameter: f64 },
    Pocket { at: [f64; 2], size: [f64; 2] },
    EdgeDrill { at: [f64; 2] },
}

/// The way a direction in the model faces, by its largest component: +Y is
/// the back, as a named box calls its faces.
fn facing(direction: [f64; 3]) -> &'static str {
    let axis = (0..3)
        .max_by(|left, right| direction[*left].abs().total_cmp(&direction[*right].abs()))
        .unwrap_or(0);
    match (axis, direction[axis] > 0.0) {
        (0, true) => "right",
        (0, false) => "left",
        (1, true) => "back",
        (1, false) => "front",
        (2, true) => "top",
        _ => "bottom",
    }
}

/// A number of millimetres as the shop reads it: at most one decimal.
fn mm(value: f64) -> String {
    format!("{}", (value * 10.0).round() / 10.0 + 0.0)
}

impl SetupSheet {
    /// The sheet of `program`, of a piece placed in the model by `world`.
    pub(in crate::fabrication) fn of(program: &WoodwopProgram, world: Transform) -> Self {
        let frame = program.frame;
        let [x_axis, y_axis, _] = frame.definition_axes;
        let unit = |axis: usize, sign: f64| -> [f64; 3] {
            std::array::from_fn(|index| if index == axis { sign } else { 0.0 })
        };
        // The definition direction the program's +Y runs along, and its −X.
        let y_sign = if frame.reversed_y == frame.turned_over {
            1.0
        } else {
            -1.0
        };
        let far = world.transform_vector(unit(y_axis, y_sign));
        let start = world.transform_vector(unit(x_axis, -1.0));
        // The long edge facing back is kept, else the one facing up, else
        // right: the same physical edge whichever face is up.
        let edge_at_far_side = [far[1], far[2], far[0]]
            .into_iter()
            .find(|component| component.abs() > ROUNDING)
            .is_some_and(|component| component > 0.0);
        let edge_normal = if edge_at_far_side {
            far
        } else {
            far.map(|value| -value)
        };
        let [length, width, _] = frame.dimensions_mm;
        Self {
            turned_over: frame.turned_over,
            size_mm: [length, width],
            edge_at_far_side,
            edge: facing(edge_normal),
            end: facing(start),
            features: program
                .macros
                .iter()
                .map(String::as_str)
                .filter_map(feature)
                .collect(),
        }
    }

    fn edge_y(&self) -> f64 {
        if self.edge_at_far_side {
            self.size_mm[1]
        } else {
            0.0
        }
    }

    /// What the label of the program of setup `side` says beside its code:
    /// which face is up, about which edge the part is turned over and where
    /// the reference edge lies.
    pub(in crate::fabrication) fn label_notes(&self, side: Option<WoodwopSide>) -> Vec<String> {
        let face = if self.turned_over {
            super::homag_label::WOODWOP_UNDERSIDE_UP_NOTE.to_owned()
        } else if side == Some(WoodwopSide::B) {
            "B: top up, after A turned over".to_owned()
        } else {
            return Vec::new();
        };
        let edge_y = mm(self.edge_y());
        vec![
            face,
            format!(
                "turn about long edge: X stays, Y=0 goes to Y={}",
                mm(self.size_mm[1])
            ),
            format!(
                "{} edge at Y={edge_y}, {}-{} corner X=0 Y={edge_y}",
                self.edge, self.edge, self.end
            ),
        ]
    }

    /// The drawing of the setup of `program_name`: the part as the machine
    /// holds it, X to the right and Y up, the reference edge and corner, what
    /// the program machines into the face up and the notes of its label.
    pub(in crate::fabrication) fn drawing_svg(
        &self,
        program_name: &str,
        notes: &[String],
    ) -> Vec<u8> {
        const MARGIN: f64 = 60.0;
        const TOP: f64 = 50.0;
        let [length, width] = self.size_mm;
        let scale = (600.0 / length).min(300.0 / width);
        let [drawn_length, drawn_width] = [length * scale, width * scale];
        // The base line of each note, 16 apart under the part.
        let notes_y = notes
            .iter()
            .scan(TOP + drawn_width + 34.0, |y, _| {
                *y += 16.0;
                Some(*y)
            })
            .collect::<Vec<_>>();
        let [view_width, view_height] = [
            drawn_length + 2.0 * MARGIN,
            notes_y.last().copied().unwrap_or(TOP + drawn_width + 34.0) + 10.0,
        ];
        let point = |[x, y]: [f64; 2]| [MARGIN + x * scale, TOP + (width - y) * scale];
        let title = if self.turned_over {
            "underside up"
        } else {
            "top up"
        };
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" data-schema=\"{HOMAG_SETUP_DRAWING_V1}\" viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"setup of HOMAG program {program_name}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/>\
             <text x=\"{MARGIN}\" y=\"24\" font-family=\"sans-serif\" font-size=\"16\">{program_name}: {title}</text>\
             <rect x=\"{MARGIN}\" y=\"{TOP}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"black\" stroke-width=\"1\"/>",
            mm(view_width),
            mm(view_height),
            mm(drawn_length),
            mm(drawn_width),
        );
        // The machine's corner X=0 Y=0 and the far ends of both axes.
        let [x0, y0] = point([0.0, 0.0]);
        let [x1, y1] = point([length, width]);
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"10\">X=0 Y=0</text>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"10\" text-anchor=\"end\">X={}</text>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"10\" text-anchor=\"end\">Y={}</text>",
            mm(x0 - 40.0),
            mm(y0 + 14.0),
            mm(x1),
            mm(y0 + 14.0),
            mm(length),
            mm(x0 - 4.0),
            mm(y1 + 10.0),
            mm(width),
        ));
        let edge_y = self.edge_y();
        let [_, drawn_edge] = point([0.0, edge_y]);
        let label_y = if self.edge_at_far_side {
            drawn_edge - 8.0
        } else {
            drawn_edge + 26.0
        };
        let (edge, end) = (self.edge, self.end);
        svg.push_str(&format!(
            "<line data-mark=\"reference-edge\" data-edge=\"{edge}\" data-y=\"{}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"red\" stroke-width=\"5\"/>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"red\" text-anchor=\"middle\">{edge} edge</text>\
             <circle data-mark=\"reference-corner\" data-corner=\"{edge}-{end}\" data-x=\"0\" data-y=\"{}\" cx=\"{}\" cy=\"{}\" r=\"7\" fill=\"red\"/>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"red\">{edge}-{end} corner</text>",
            mm(edge_y),
            mm(x0),
            mm(drawn_edge),
            mm(x1),
            mm(drawn_edge),
            mm((x0 + x1) / 2.0),
            mm(label_y),
            mm(edge_y),
            mm(x0),
            mm(drawn_edge),
            mm(x0 + 12.0),
            mm(label_y),
        ));
        for feature in &self.features {
            svg.push_str(&match feature {
                Feature::Drill { at, diameter } => {
                    let [x, y] = point(*at);
                    format!(
                        "<circle data-feature=\"drill\" data-x=\"{}\" data-y=\"{}\" cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"black\"/>",
                        mm(at[0]),
                        mm(at[1]),
                        mm(x),
                        mm(y),
                        mm((diameter * scale / 2.0).max(2.0)),
                    )
                }
                Feature::Pocket { at, size } => {
                    let [x, y] = point([at[0] - size[0] / 2.0, at[1] + size[1] / 2.0]);
                    format!(
                        "<rect data-feature=\"pocket\" data-x=\"{}\" data-y=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"black\"/>",
                        mm(at[0]),
                        mm(at[1]),
                        mm(x),
                        mm(y),
                        mm(size[0] * scale),
                        mm(size[1] * scale),
                    )
                }
                Feature::EdgeDrill { at } => {
                    let [x, y] = point(*at);
                    format!(
                        "<circle data-feature=\"edge-drill\" data-x=\"{}\" data-y=\"{}\" cx=\"{}\" cy=\"{}\" r=\"2\" fill=\"black\"/>",
                        mm(at[0]),
                        mm(at[1]),
                        mm(x),
                        mm(y),
                    )
                }
            });
        }
        for (note, y) in notes.iter().zip(notes_y) {
            svg.push_str(&format!(
                "<text x=\"{MARGIN}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"13\">{note}</text>",
                mm(y),
            ));
        }
        svg.push_str("</svg>\n");
        svg.into_bytes()
    }
}

/// Where a macro of a program machines the face up or an edge, as it says.
fn feature(text: &str) -> Option<Feature> {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            line.strip_prefix(key)?
                .strip_prefix("=\"")?
                .strip_suffix('"')?
                .parse::<f64>()
                .ok()
        })
    };
    let at = [value("XA")?, value("YA")?];
    match text.split_whitespace().next()? {
        "<102" => Some(Feature::Drill {
            at,
            diameter: value("DU")?,
        }),
        "<112" => Some(Feature::Pocket {
            at,
            size: [value("LA")?, value("BR")?],
        }),
        "<103" => Some(Feature::EdgeDrill { at }),
        _ => None,
    }
}
