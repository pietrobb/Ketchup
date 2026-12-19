//! Setup coordinates are machine coordinates, not the pixels of the SVG.
use super::{Feature, SetupSheet};
use ketchup_model::cnc_dxf::{CncPart, Entity, number};

impl SetupSheet {
    pub(in crate::fabrication) fn dxf(
        &self,
        code: &str,
        setup_notes: Vec<String>,
    ) -> Option<Vec<u8>> {
        if !self.jaf {
            return None;
        }
        let [length, width] = self.size_mm;
        let mut entities = vec![
            Entity::Outline {
                layer: "CONTOUR".into(),
                vertices: if self.outline.is_empty() {
                    rectangle([length / 2.0, width / 2.0], self.size_mm, 0.0)
                } else {
                    self.outline.clone()
                },
            },
            Entity::Line {
                layer: "SETUP_EDGE_FRONT".into(),
                start_mm: [0.0, 0.0],
                end_mm: [length, 0.0],
            },
        ];
        let token = |value| number(value).replace('.', "_");
        for feature in &self.features {
            entities.push(match *feature {
                Feature::Drill {
                    at,
                    diameter,
                    depth,
                } => Entity::Circle {
                    layer: format!("DRILL_D{}_Z{}", token(diameter), token(depth)),
                    center_mm: at,
                    radius_mm: diameter / 2.0,
                },
                Feature::Pocket {
                    at,
                    size,
                    radius,
                    depth,
                } => {
                    let layer = format!("POCKET_Z{}", token(depth));
                    if size == [2.0 * radius; 2] {
                        Entity::Circle {
                            layer,
                            center_mm: at,
                            radius_mm: radius,
                        }
                    } else {
                        Entity::Outline {
                            layer,
                            vertices: rectangle(at, size, radius),
                        }
                    }
                }
                Feature::EdgeDrill {
                    at,
                    end,
                    diameter,
                    depth,
                    height,
                } => Entity::Line {
                    layer: format!(
                        "HDRILL_D{}_Z{}_H{}",
                        token(diameter),
                        token(depth),
                        token(height)
                    ),
                    start_mm: at,
                    end_mm: end,
                },
            });
        }
        Some(
            CncPart {
                part: code.into(),
                file: format!("{code}.dxf"),
                size_mm: self.size_mm,
                thickness_mm: self.thickness_mm,
                entities,
                setup_notes,
            }
            .dxf(),
        )
    }
}

/// Traverse each straight then the following quarter circle. Omit zero-length
/// straights for a slot and all arcs for a square corner.
fn rectangle([cx, cy]: [f64; 2], [w, h]: [f64; 2], r: f64) -> Vec<([f64; 2], f64)> {
    let (x0, x1, y0, y1) = (cx - w / 2.0, cx + w / 2.0, cy - h / 2.0, cy + h / 2.0);
    let mut vertices = Vec::new();
    for (start, end, extent) in [
        ([x0 + r, y0], [x1 - r, y0], w),
        ([x1, y0 + r], [x1, y1 - r], h),
        ([x1 - r, y1], [x0 + r, y1], w),
        ([x0, y1 - r], [x0, y0 + r], h),
    ] {
        if extent > 2.0 * r {
            vertices.push((start, 0.0));
        }
        if r > 0.0 {
            vertices.push((end, std::f64::consts::FRAC_PI_8.tan()));
        }
    }
    vertices
}
