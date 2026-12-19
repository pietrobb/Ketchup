//! The common millimetre DXF R12 writer for part and machine setup drawings.
use crate::r12_text;
use serde::Serialize;
use std::collections::BTreeSet;

/// One drawn entity, in mm in the part's drawing.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "entity", rename_all = "snake_case")]
pub enum Entity {
    /// A closed outline: each vertex with the bulge of the segment that starts
    /// there (0 straight, tan(sweep / 4) an arc, negative clockwise).
    Outline {
        layer: String,
        vertices: Vec<([f64; 2], f64)>,
    },
    Circle {
        layer: String,
        center_mm: [f64; 2],
        radius_mm: f64,
    },
    /// A hole into an edge, from where it enters to its bottom.
    Line {
        layer: String,
        start_mm: [f64; 2],
        end_mm: [f64; 2],
    },
}

impl Entity {
    #[must_use]
    pub fn layer(&self) -> &str {
        match self {
            Self::Outline { layer, .. } | Self::Circle { layer, .. } | Self::Line { layer, .. } => {
                layer
            }
        }
    }
}

/// The drawing of one part.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CncPart {
    pub part: String,
    /// `<name>.dxf`: the name in ASCII, at most 31 characters, unique in the
    /// export without regard to case.
    pub file: String,
    pub thickness_mm: f64,
    /// The extent of the drawing along x and y.
    pub size_mm: [f64; 2],
    pub entities: Vec<Entity>,
    /// Orientation, datum and dimensions as on the shop label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_notes: Vec<String>,
}

#[must_use]
pub fn number(value: f64) -> String {
    let rounded = (value * 1.0e6).round() / 1.0e6;
    let mut text = format!("{:.6}", if rounded == 0.0 { 0.0 } else { rounded });
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

const fn layer_color(layer: &str) -> u8 {
    match layer.as_bytes() {
        [b'C', b'O', ..] => 7,
        [b'C', b'U', ..] => 6,
        [b'D', ..] => 1,
        [b'H', ..] => 5,
        [b'P', b'O', ..] => 3,
        b"SETUP_EDGE_FRONT" => 5,
        [b'S', ..] => 1,
        _ => 8,
    }
}

impl CncPart {
    /// The layers the drawing uses, the name's included.
    #[must_use]
    pub fn layers(&self) -> BTreeSet<&str> {
        self.entities
            .iter()
            .map(Entity::layer)
            .chain(["PART_NAME"])
            .chain((!self.setup_notes.is_empty()).then_some("SETUP_NOTE"))
            .collect()
    }

    /// The drawing as an ASCII DXF R12 (AC1009) file.
    #[must_use]
    pub fn dxf(&self) -> Vec<u8> {
        let layers = self.layers();
        let [width, height] = self.size_mm;
        let mut out = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n\
             9\n$EXTMIN\n10\n0\n20\n0\n30\n0\n9\n$EXTMAX\n10\n{}\n20\n{}\n30\n{}\n0\nENDSEC\n\
             0\nSECTION\n2\nTABLES\n\
             0\nTABLE\n2\nLTYPE\n70\n1\n0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0\n0\nENDTAB\n\
             0\nTABLE\n2\nLAYER\n70\n{}\n",
            number(width),
            number(height),
            number(self.thickness_mm),
            layers.len()
        );
        for layer in &layers {
            out.push_str(&format!(
                "0\nLAYER\n2\n{layer}\n70\n0\n62\n{}\n6\nCONTINUOUS\n",
                layer_color(layer)
            ));
        }
        out.push_str(
            "0\nENDTAB\n0\nTABLE\n2\nSTYLE\n70\n1\n0\nSTYLE\n2\nSTANDARD\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n",
        );
        for entity in &self.entities {
            match entity {
                Entity::Outline { layer, vertices } => {
                    out.push_str(&format!(
                        "0\nPOLYLINE\n8\n{layer}\n66\n1\n10\n0\n20\n0\n30\n0\n70\n1\n"
                    ));
                    for ([x, y], bulge) in vertices {
                        out.push_str(&format!(
                            "0\nVERTEX\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n",
                            number(*x),
                            number(*y)
                        ));
                        if *bulge != 0.0 {
                            out.push_str(&format!("42\n{}\n", number(*bulge)));
                        }
                    }
                    out.push_str(&format!("0\nSEQEND\n8\n{layer}\n"));
                }
                Entity::Circle {
                    layer,
                    center_mm: [x, y],
                    radius_mm,
                } => {
                    out.push_str(&format!(
                        "0\nCIRCLE\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n40\n{}\n",
                        number(*x),
                        number(*y),
                        number(*radius_mm)
                    ));
                }
                Entity::Line {
                    layer,
                    start_mm,
                    end_mm,
                } => {
                    out.push_str(&format!(
                        "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                        number(start_mm[0]),
                        number(start_mm[1]),
                        number(end_mm[0]),
                        number(end_mm[1])
                    ));
                }
            }
        }
        // The name inside the outline's box, small enough to stay in it.
        let text_height = (width.min(height) / 10.0).clamp(0.5, 20.0);
        let name_lines = r12_text::lines(&self.part, f64::INFINITY);
        for (line, text) in (0_u32..).map(f64::from).zip(name_lines.iter()) {
            let y = height - text_height * (1.5 * line + 2.0);
            out.push_str(&format!(
                "0\nTEXT\n8\nPART_NAME\n10\n{}\n20\n{}\n30\n0\n40\n{}\n1\n{}\n",
                number(text_height),
                number(y),
                number(text_height),
                r12_text::lossy(text)
            ));
        }
        // How the part is laid, under its name, small enough that the
        // longest note fits across the part.
        let count = |count: usize| f64::from(u32::try_from(count).unwrap_or(u32::MAX));
        let longest = count(self.setup_notes.iter().map(String::len).max().unwrap_or(1));
        let note_height = (text_height / 2.0).min(0.9 * width / longest.max(1.0));
        let notes_top = height - text_height * (1.5 * count(name_lines.len()) + 1.0);
        for (line, note) in (1_u32..).map(f64::from).zip(&self.setup_notes) {
            out.push_str(&format!(
                "0\nTEXT\n8\nSETUP_NOTE\n10\n{}\n20\n{}\n30\n0\n40\n{}\n1\n{}\n",
                number(text_height),
                number(notes_top - note_height * 1.5 * line),
                number(note_height),
                r12_text::lossy(note)
            ));
        }
        out.push_str("0\nENDSEC\n0\nEOF\n");
        out.into_bytes()
    }
}
