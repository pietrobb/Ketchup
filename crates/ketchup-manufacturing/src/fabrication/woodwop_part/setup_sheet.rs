//! A label and drawing share the program's physical datum. Standard HOMAG
//! turns about X; the JAF pair holds the front at Y=0 and swaps ends.

mod dxf;
use super::*;
use ketchup_model::turn_over::{ReferenceEdge, origin_note, shop_mm as mm};

/// The schema of the drawing of one setup.
pub(in crate::fabrication) const HOMAG_SETUP_DRAWING_V1: &str = "ketchup.homag-setup-drawing.v1";

/// How one program lays its part: turned over or not, its size in the
/// program, where the reference edge lies and what the program machines.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::fabrication) struct SetupSheet {
    pub(in crate::fabrication) turned_over: bool,
    size_mm: [f64; 2],
    thickness_mm: f64,
    outline: Vec<([f64; 2], f64)>,
    jaf: bool,
    reference: ReferenceEdge,
    features: Vec<Feature>,
}

/// What a program machines into the face up, where it shows on the drawing.
#[derive(Clone, Debug, PartialEq)]
enum Feature {
    Drill {
        at: [f64; 2],
        diameter: f64,
        depth: f64,
    },
    Pocket {
        at: [f64; 2],
        size: [f64; 2],
        radius: f64,
        depth: f64,
    },
    EdgeDrill {
        at: [f64; 2],
        end: [f64; 2],
        diameter: f64,
        depth: f64,
        height: f64,
    },
}

impl SetupSheet {
    /// The sheet of `program`, of a piece placed in the model by `world`.
    pub(in crate::fabrication) fn of(
        program: &WoodwopProgram,
        world: Transform,
        jaf: bool,
        stock: &GeneralMachiningGeometry,
    ) -> Result<Self, GeneralFabricationError> {
        let frame = program.frame;
        let unsupported =
            || GeneralFabricationError::ExportBlocked(ExportBlock::UnsupportedMachining);
        let outline = if jaf && !program.contours.is_empty() {
            contour::drawing_vertices(stock, frame).ok_or_else(unsupported)?
        } else {
            Vec::new()
        };
        let features = program
            .macros
            .iter()
            .filter(|m| !m.starts_with("<105 "))
            .map(|m| feature(m).ok_or_else(unsupported))
            .collect::<Result<Vec<_>, _>>()?;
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
        let [length, width, _] = frame.dimensions_mm;
        Ok(Self {
            turned_over: frame.turned_over,
            size_mm: [length, width],
            thickness_mm: frame.dimensions_mm[2],
            outline,
            jaf,
            reference: if jaf {
                ReferenceEdge::jaf(frame.turned_over)
            } else {
                ReferenceEdge::of(far, start)
            },
            features,
        })
    }

    /// For a part laid underside up or setup B: which face is up, about which
    /// edge the part is turned over and where the reference edge lies.
    fn setup_notes(&self, side: Option<WoodwopSide>) -> Option<Vec<String>> {
        if self.jaf {
            return Some(ReferenceEdge::jaf_notes(self.turned_over, self.size_mm[1]));
        }
        let face = if self.turned_over {
            super::homag_label::WOODWOP_UNDERSIDE_UP_NOTE.to_owned()
        } else if side == Some(WoodwopSide::B) {
            "B: top up, after A turned over".to_owned()
        } else {
            return None;
        };
        let [turn, edge] = self.reference.notes(self.size_mm[1]);
        Some(vec![face, turn, edge])
    }

    /// What the label of the program of setup `side` says beside its code:
    /// its setup notes, if it has any, and what X and Y are measured from.
    pub(in crate::fabrication) fn label_notes(&self, side: Option<WoodwopSide>) -> Vec<String> {
        let setup = self.setup_notes(side).into_iter().flatten();
        setup.chain([origin_note(self.size_mm)]).collect()
    }

    /// The drawing of the setup `side` of `program_name`, for a part laid
    /// underside up or setup B: the part as the machine holds it, with
    /// the program origin under its title, the
    /// reference edge and corner, what the program machines into the face up
    /// and the setup notes of its label.
    pub(in crate::fabrication) fn drawing_svg(
        &self,
        program_name: &str,
        side: Option<WoodwopSide>,
    ) -> Option<Vec<u8>> {
        let notes = self.setup_notes(side)?;
        const MARGIN: f64 = 60.0;
        let top = if self.jaf { 76.0 } else { 50.0 };
        let [length, width] = self.size_mm;
        let scale = (600.0 / length).min(300.0 / width);
        let [drawn_length, drawn_width] = [length * scale, width * scale];
        // The base line of each note, 16 apart under the part.
        let notes_y = notes
            .iter()
            .scan(top + drawn_width + 34.0, |y, _| {
                *y += 16.0;
                Some(*y)
            })
            .collect::<Vec<_>>();
        let [view_width, view_height] = [
            drawn_length + 2.0 * MARGIN,
            notes_y.last().copied().unwrap_or(top + drawn_width + 34.0) + 10.0,
        ];
        let point = |[x, y]: [f64; 2]| {
            let [u, v] = if self.jaf {
                [length - x, y]
            } else {
                [x, width - y]
            };
            [MARGIN + u * scale, top + v * scale]
        };
        let title = if self.turned_over {
            "underside up"
        } else {
            "top up"
        };
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" data-schema=\"{HOMAG_SETUP_DRAWING_V1}\" viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"setup of HOMAG program {program_name}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/>\
             <text x=\"{MARGIN}\" y=\"24\" font-family=\"sans-serif\" font-size=\"16\">{program_name}: {title}</text>\
             <text data-note=\"origin\" x=\"{MARGIN}\" y=\"40\" font-family=\"sans-serif\" font-size=\"12\">{}</text>\
             <rect x=\"{MARGIN}\" y=\"{top}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"black\" stroke-width=\"1\"/>",
            mm(view_width),
            mm(view_height),
            origin_note(self.size_mm),
            mm(drawn_length),
            mm(drawn_width),
        );
        // The machine's corner X=0 Y=0 and the far ends of both axes.
        let [x0, y0] = point([0.0, 0.0]);
        let [x1, y1] = point([length, width]);
        if self.jaf {
            for x in [x1 + drawn_length * 0.25, x1 + drawn_length * 0.75] {
                svg.push_str(&format!(
                    "<rect data-mark=\"support\" x=\"{}\" y=\"{}\" width=\"16\" height=\"6\"/>",
                    mm(x - 8.0),
                    mm(y0 - 8.0)
                ));
            }
            svg.push_str(&format!("<rect data-mark=\"stop\" x=\"{}\" y=\"{}\" width=\"6\" height=\"14\"/><g font-family=\"sans-serif\" font-size=\"10\"><text x=\"{}\" y=\"{}\">0,0</text><text x=\"4\" y=\"{}\">X={}</text><text x=\"{}\" y=\"{}\">Y={}</text><text x=\"{}\" y=\"{}\" text-anchor=\"middle\">back edge</text></g>",mm(x0+2.0), mm(y0+drawn_width/2.0-7.0), mm(x0+10.0), mm(y0+4.0), mm(y0+4.0), mm(length), mm(x0+4.0), mm(y1+10.0), mm(width), mm((x0+x1)/2.0),mm(y1+14.0)));
        } else {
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
        }
        let edge_y = self.reference.y(width);
        let [_, drawn_edge] = point([0.0, edge_y]);
        let label_y = if self.jaf {
            drawn_edge - 14.0
        } else if self.reference.at_far_side {
            drawn_edge - 8.0
        } else {
            drawn_edge + 26.0
        };
        let (edge, end) = (self.reference.edge, self.reference.end);
        // JAF uses red for the underside, not the datum.
        let datum_color = if self.jaf { "#00589c" } else { "red" };
        svg.push_str(&format!(
            "<line data-mark=\"reference-edge\" data-edge=\"{edge}\" data-y=\"{}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{datum_color}\" stroke-width=\"5\"/>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"{datum_color}\" text-anchor=\"middle\">{edge} edge</text>\
             <circle data-mark=\"reference-corner\" data-corner=\"{edge}-{end}\" data-x=\"0\" data-y=\"{}\" cx=\"{}\" cy=\"{}\" r=\"7\" fill=\"{datum_color}\"/>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"{datum_color}\">{edge}-{end} corner</text>",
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
            mm(if self.jaf { x0 - 124.0 } else { x0 + 12.0 }),
            mm(label_y),
        ));
        if let Some((first, _)) = self.outline.first() {
            let [x, y] = point(*first);
            let mut path = format!("M {} {}", mm(x), mm(y));
            for ((start, bulge), (end, _)) in
                self.outline.iter().zip(self.outline.iter().cycle().skip(1))
            {
                let [x, y] = point(*end).map(mm);
                if *bulge == 0.0 {
                    path.push_str(&format!(" L {x} {y}"));
                } else {
                    let chord = (start[0] - end[0]).hypot(start[1] - end[1]);
                    let r = mm(scale * chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs()));
                    // The JAF drawing reverses X, so a positive bulge sweeps negatively in SVG.
                    let large = u8::from(bulge.abs() > 1.0);
                    let sweep = u8::from(*bulge < 0.0);
                    path.push_str(&format!(" A {r} {r} 0 {large} {sweep} {x} {y}"));
                }
            }
            svg.push_str(&format!(
                "<path data-feature=\"outline\" d=\"{path} Z\" fill=\"none\" stroke=\"black\"/>"
            ));
        }
        for feature in &self.features {
            svg.push_str(&match feature {
                Feature::Drill { at, diameter, .. } => {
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
                Feature::Pocket { at, size, radius, .. } => {
                    let [cx, cy] = point(*at);
                    let [x, y] = [cx - scale * size[0] / 2.0, cy - scale * size[1] / 2.0];
                    let rounding = if self.jaf { format!(" rx=\"{}\"", mm(scale * radius)) } else { String::new() };
                    format!(
                        "<rect data-feature=\"pocket\" data-x=\"{}\" data-y=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{rounding} fill=\"none\" stroke=\"black\"/>",
                        mm(at[0]),
                        mm(at[1]),
                        mm(x),
                        mm(y),
                        mm(size[0] * scale),
                        mm(size[1] * scale),
                    )
                }
                Feature::EdgeDrill { at, .. } => {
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
        Some(svg.into_bytes())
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
    let depth = value("TI")?;
    match text.split_whitespace().next()? {
        "<102" => Some(Feature::Drill {
            at,
            depth,
            diameter: value("DU")?,
        }),
        "<112" => Some(Feature::Pocket {
            at,
            depth,
            radius: value("RD")?,
            size: [value("LA")?, value("BR")?],
        }),
        "<103" => {
            let [x, y] = at;
            let end = match text.lines().find_map(|line| line.strip_prefix("BM=\""))? {
                "XP\"" => [x + depth, y],
                "XM\"" => [x - depth, y],
                "YP\"" => [x, y + depth],
                "YM\"" => [x, y - depth],
                _ => return None,
            };
            Some(Feature::EdgeDrill {
                at,
                end,
                depth,
                diameter: value("DU")?,
                height: value("ZA")?,
            })
        }
        _ => None,
    }
}
