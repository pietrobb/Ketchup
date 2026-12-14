//! CNC DXF of the made flat parts: one AutoCAD R12 file per part, seen on its
//! face, with the outline and the machining on the layers a CNC program maps
//! to its tools.
//!
//! A part is drawn when it is in the production scope (`production(tags=…)`),
//! made in the shop (fabrication role manufactured item) and an extrusion: a
//! box is seen along its thinnest side, any other profile along its
//! extrusion when that is its thinnest (else it is no flat part). The drawing lies in the first quadrant from (0, 0), the face the
//! part is seen from up, in the frame its woodWOP program lays it in: x along
//! its longer side, y along the shorter (from the far edge where that keeps
//! the frame right-handed), and a part drilled or pocketed from below only
//! turned underside up. Layers, the numbers in millimetres with a decimal
//! point written `_` (R12 takes no `.` in a layer name):
//!
//! - `CONTOUR` the outline, `CUTOUT` a cut through the whole part;
//! - `DRILL_D8_Z12` a hole 8 across and 12 deep drilled from the face seen,
//!   a through hole as deep as the part; `DRILL_D8_Z12_BOTTOM` from the face
//!   below. A blind hole deeper than the part is drawn as deep as the part,
//!   never deeper (the machine would drill into its table);
//! - `TAP_M8X1_25_Z10` the thread of a tapped hole, its size and pitch, as a
//!   circle over the drilling, `_BOTTOM` from below as the drilling; its depth
//!   is the thread's, cut back to the drilling's;
//! - `HDRILL_D8_Z30_H9` a hole drilled into an edge, a line from where it
//!   enters to its bottom, its axis 9 above the face below (the drawing is
//!   flat: a reader drops a line's height), its thread on `HTAP_M8X1_25_Z10_H9`;
//! - `POCKET_Z5` a pocket or a cut 5 deep from the face seen,
//!   `POCKET_Z5_BOTTOM` from the face below;
//! - `PART_NAME` the part's name as text, its accents as `\U+XXXX`;
//! - `SETUP_NOTE`, nothing machined: what X and Y are measured from, the
//!   finished edge with any edge banding, as its woodWOP label says; and
//!   with `SETUP_EDGE` for a part laid underside up: that it is, that it is
//!   turned about its long edge (X stays) and the edge and corner it is laid
//!   by, named as in the model (the long edge facing back, else up, else
//!   right) as its woodWOP label and setup drawing name them (CENTAURY 8203).
//!
//! The file has no blocks, no handles and only ASCII. A part whose shape a
//! drawing on its face cannot carry (a boolean, a mirror, a slanted hole, a
//! pocket in an edge) is listed with the reason instead of drawn wrong.

use crate::model::{
    Hole, Part, Pocket, ProgramModel, ProgramOperation, ProgramPartBody, ProgramProfileSegment,
    profile_bounds,
};
use crate::table::{Cell, DecimalSeparator, Table, stored_zip};
use ketchup_manufacturing::turn_over::{ReferenceEdge, UNDERSIDE_UP_NOTE, origin_note};
use ketchup_model::drawing_export::layers::R12Layers;
use ketchup_model::r12_text;
use ketchup_tolerance::{APPROXIMATION, CNC_CURVE_CHORD_MM};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

const ROLE: &str = "classification:ketchup.fabrication-role.v1";
const MADE_IN_SHOP: &str = "fabrication.manufactured-item.v1";
/// The most lines one Bezier curve is drawn with.
const MAX_CURVE_LINES: u32 = 1000;
/// Names Windows keeps for devices; a file named so cannot be written there.
const DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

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
    /// For a part laid underside up: that it is, about which edge it is
    /// turned and which edge and corner `SETUP_EDGE` marks; then for every
    /// part what X and Y are measured from; as its woodWOP label says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_notes: Vec<String>,
}

/// Why a part in scope is not drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Undrawable {
    NoRole,
    NotAnExtrusion,
    /// The axis a drawing would be seen along is not its thinnest.
    NotFlat {
        thickness_mm: f64,
    },
    /// A cut goes down local z, which is not the part's thickness.
    CutAcross {
        cut: String,
    },
    SlantedHole {
        hole: String,
    },
    PocketNotInFace {
        pocket: String,
    },
    /// An operation that changes the shape beyond what the face shows.
    Reshaped {
        kind: &'static str,
        name: String,
    },
}

impl fmt::Display for Undrawable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRole => formatter.write_str("it has no fabrication role"),
            Self::NotAnExtrusion => {
                formatter.write_str("its body is not an extrusion, so it has no flat face to draw")
            }
            Self::NotFlat { thickness_mm } => write!(
                formatter,
                "it is not a flat part: it is {} mm along the axis it would be drawn along, more than across",
                number(*thickness_mm)
            ),
            Self::CutAcross { cut } => write!(
                formatter,
                "cut {cut:?} goes down its local z, which is not its thickness"
            ),
            Self::SlantedHole { hole } => {
                write!(
                    formatter,
                    "hole {hole:?} is drilled at a slant to its faces"
                )
            }
            Self::PocketNotInFace { pocket } => write!(
                formatter,
                "pocket {pocket:?} is milled into an edge or at a slant, not into a face"
            ),
            Self::Reshaped { kind, name } => write!(
                formatter,
                "its {kind} {name:?} changes its shape in a way a drawing on its face does not show"
            ),
        }
    }
}

impl std::error::Error for Undrawable {}

impl Serialize for Undrawable {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A part in scope that is not drawn, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NotDrawn {
    pub part: String,
    pub reason: Undrawable,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CncExport {
    pub parts: Vec<CncPart>,
    pub not_drawn: Vec<NotDrawn>,
}

/// The CNC drawings of the model's made flat parts in its production scope.
#[must_use]
pub fn cnc_parts(model: &ProgramModel) -> CncExport {
    let mut files = R12Layers::reserving(&DEVICE_NAMES);
    let mut export = CncExport::default();
    for part in model
        .parts
        .iter()
        .filter(|part| model.in_production(part) && part.made())
    {
        match part.attributes.get(ROLE).map(String::as_str) {
            Some(MADE_IN_SHOP) => {}
            Some(_) => continue,
            // production(tags=…) already says the part is made (operator kitchen 2026-11-28).
            None if !model.production_scope.is_empty() => {}
            None => {
                export.not_drawn.push(NotDrawn {
                    part: part.name.clone(),
                    reason: Undrawable::NoRole,
                });
                continue;
            }
        }
        match drawing(model, part) {
            Ok((thickness_mm, size_mm, entities, setup_notes)) => export.parts.push(CncPart {
                part: part.name.clone(),
                file: format!("{}.dxf", files.layer(&part.name)),
                thickness_mm,
                size_mm,
                entities,
                setup_notes,
            }),
            Err(reason) => export.not_drawn.push(NotDrawn {
                part: part.name.clone(),
                reason,
            }),
        }
    }
    export
}

/// How a part is seen, as its woodWOP program lays it (MF-63): along local
/// axis `normal`, with local axes `across` as the drawing's x and y, the
/// longer first, from the corner `min` of its blank. `mirrored` measures y
/// from the far edge, which keeps the frame right-handed when `across` and
/// `normal` are not in cyclic order; `turned_over` lays the part underside
/// up (a half turn about x), as for a part machined from below only.
struct View {
    normal: usize,
    across: [usize; 2],
    min: [f64; 3],
    max: [f64; 3],
    size: [f64; 2],
    thickness: f64,
    mirrored: bool,
    turned_over: bool,
}

impl View {
    fn along(normal: usize, min: [f64; 3], max: [f64; 3]) -> Self {
        let extent = |axis: usize| max[axis] - min[axis];
        let mut across = [(normal + 1) % 3, (normal + 2) % 3];
        across.sort_by(|left, right| {
            extent(*right)
                .total_cmp(&extent(*left))
                .then(left.cmp(right))
        });
        Self {
            normal,
            across,
            min,
            max,
            size: across.map(extent),
            thickness: extent(normal),
            mirrored: across[0] != (normal + 1) % 3,
            turned_over: false,
        }
    }

    fn point(&self, local: [f64; 3]) -> [f64; 2] {
        let [x, y] = self.across.map(|axis| local[axis] - self.min[axis]);
        if self.mirrored == self.turned_over {
            [x, y]
        } else {
            [x, self.size[1] - y]
        }
    }

    fn height(&self, local: [f64; 3]) -> f64 {
        let height = local[self.normal] - self.min[self.normal];
        if self.turned_over {
            self.thickness - height
        } else {
            height
        }
    }

    /// How far a line from `entry` going `inward` runs before it leaves the
    /// blank: the length of a hole through the part along its way in.
    fn across_blank(&self, entry: [f64; 3], inward: [f64; 3]) -> f64 {
        (0..3)
            .filter(|&axis| inward[axis].abs() > APPROXIMATION)
            .map(|axis| {
                let bound = if inward[axis] > 0.0 {
                    self.max[axis]
                } else {
                    self.min[axis]
                };
                (bound - entry[axis]) / inward[axis]
            })
            .fold(f64::INFINITY, f64::min)
            .max(0.0)
    }

    /// The edge `part`, placed in the model, is laid by in this view: the
    /// drawing's +Y and −X as directions in the model.
    fn reference_edge(&self, part: &Part) -> ReferenceEdge {
        let world = |axis: usize, sign: f64| -> [f64; 3] {
            std::array::from_fn(|row| sign * part.rotation[row][axis])
        };
        let y_sign = if self.mirrored == self.turned_over {
            1.0
        } else {
            -1.0
        };
        ReferenceEdge::of(world(self.across[1], y_sign), world(self.across[0], -1.0))
    }

    /// Which face a tool going `inward` enters.
    fn entered(&self, inward: [f64; 3]) -> Entered {
        let along = if self.turned_over {
            -inward[self.normal]
        } else {
            inward[self.normal]
        };
        if along <= -1.0 + APPROXIMATION {
            Entered::Seen
        } else if along >= 1.0 - APPROXIMATION {
            Entered::Below
        } else if along.abs() <= APPROXIMATION {
            Entered::Edge
        } else {
            Entered::Slanted
        }
    }
}

/// The face a hole or pocket enters, as the drawing sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entered {
    Seen,
    Below,
    Edge,
    Slanted,
}

type Drawing = (f64, [f64; 2], Vec<Entity>, Vec<String>);

fn drawing(model: &ProgramModel, part: &Part) -> Result<Drawing, Undrawable> {
    let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        ..
    } = &part.body
    else {
        return Err(Undrawable::NotAnExtrusion);
    };
    let ([x0, y0], [x1, y1]) = profile_bounds(segments);
    let (min, max) = (
        [x0, y0, distance_mm.min(0.0)],
        [x1, y1, distance_mm.max(0.0)],
    );
    let rectangle = axis_aligned_rectangle(segments);
    // A box is seen along the thickness of its blank as the cut list gives it
    // (review 2026-11-02 PG-123): the axis the part names, else its thinnest
    // side as woodWOP takes it; a profile only along its extrusion.
    let normal = if rectangle {
        crate::cutting::blank_axes(model, part).1[2]
    } else {
        2
    };
    let mut view = View::along(normal, min, max);
    if !rectangle && view.size.iter().any(|across| view.thickness > *across) {
        return Err(Undrawable::NotFlat {
            thickness_mm: view.thickness,
        });
    }
    view.turned_over = machined_from_below_only(&view, part);
    let size = view.size;
    let mut entities = vec![Entity::Outline {
        layer: "CONTOUR".to_owned(),
        vertices: if rectangle {
            rectangle_vertices([[0.0, 0.0], size])
        } else {
            outline_vertices(segments, &view)
        },
    }];
    for operation in &part.operations {
        match operation {
            ProgramOperation::Hole(hole) => entities.extend(hole_entities(&view, hole)?),
            ProgramOperation::Pocket(pocket) => entities.push(pocket_entity(&view, pocket)?),
            ProgramOperation::Cut(cut) => {
                if normal != 2 {
                    return Err(Undrawable::CutAcross {
                        cut: cut.name.clone(),
                    });
                }
                // A blind cut as deep as the part or deeper goes through it (MF-101).
                let layer = match cut.depth_mm {
                    Some(depth) if depth < view.thickness => format!("POCKET_Z{}", token(depth)),
                    _ => "CUTOUT".to_owned(),
                };
                entities.push(Entity::Outline {
                    layer,
                    vertices: outline_vertices(&cut.segments, &view),
                });
            }
            other => {
                return Err(Undrawable::Reshaped {
                    kind: operation_kind(other),
                    name: other.name().to_owned(),
                });
            }
        }
    }
    let mut notes = if view.turned_over {
        let edge = view.reference_edge(part);
        entities.extend(setup_edge(&view, edge));
        let [turn, at] = edge.notes(size[1]);
        vec![UNDERSIDE_UP_NOTE.to_owned(), turn, at]
    } else {
        Vec::new()
    };
    notes.push(origin_note(size));
    Ok((view.thickness, size, entities, notes))
}

/// The reference edge of a part laid underside up and its corner at X=0 on
/// layer `SETUP_EDGE`, which nothing machines: the edge its woodWOP label and
/// setup drawing mark (CENTAURY 8203).
fn setup_edge(view: &View, edge: ReferenceEdge) -> [Entity; 2] {
    let [length, width] = view.size;
    let y = edge.y(width);
    [
        Entity::Line {
            layer: "SETUP_EDGE".to_owned(),
            start_mm: [0.0, y],
            end_mm: [length, y],
        },
        Entity::Circle {
            layer: "SETUP_EDGE".to_owned(),
            center_mm: [0.0, y],
            radius_mm: (width.min(length) / 40.0).clamp(1.0, 10.0),
        },
    ]
}

/// Whether the part's holes and pockets enter only the face below the one
/// `view` sees, so its woodWOP program lays it underside up (MF-20); a cut
/// goes down from the top, the face seen.
fn machined_from_below_only(view: &View, part: &Part) -> bool {
    let entered = part
        .operations
        .iter()
        .filter_map(|operation| match operation {
            ProgramOperation::Hole(hole) => Some(view.entered(hole.inward)),
            ProgramOperation::Pocket(pocket) => Some(view.entered(pocket.inward)),
            ProgramOperation::Cut(_) => Some(Entered::Seen),
            _ => None,
        })
        .collect::<Vec<_>>();
    entered.contains(&Entered::Below) && !entered.contains(&Entered::Seen)
}

fn operation_kind(operation: &ProgramOperation) -> &'static str {
    match operation {
        ProgramOperation::Cut(_) => "cut",
        ProgramOperation::Finish(_) => "edge finish",
        ProgramOperation::FaceOffset(_) => "face offset",
        ProgramOperation::Boolean(_) => "boolean",
        ProgramOperation::Mirror(_) => "mirror",
        ProgramOperation::Shell(_) => "shell",
        ProgramOperation::Hole(_) => "hole",
        ProgramOperation::Pocket(_) => "pocket",
    }
}

/// A hole's drilling and, when it is tapped, its thread on a `TAP` layer of
/// its own (review 2026-11-01 MF-100: the thread was lost). A blind hole
/// deeper than the part goes through it and no further (MF-101: the machine
/// drilled into the table).
fn hole_entities(view: &View, hole: &Hole) -> Result<Vec<Entity>, Undrawable> {
    let entered = view.entered(hole.inward);
    let across = match entered {
        Entered::Edge => view.across_blank(hole.entry_mm, hole.inward),
        _ => view.thickness,
    };
    let through = hole.through || hole.depth_mm >= across;
    let depth = if through { across } else { hole.depth_mm };
    let diameter = token(hole.diameter_mm);
    let tap = hole.thread.as_ref().map(|thread| {
        let size: String = thread
            .size
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        (
            format!("{size}X{}", token(thread.pitch_mm)),
            thread.depth_mm.min(depth),
        )
    });
    match entered {
        face @ (Entered::Seen | Entered::Below) => {
            let below = if face == Entered::Below {
                "_BOTTOM"
            } else {
                ""
            };
            let circle = |layer: String| Entity::Circle {
                layer,
                center_mm: view.point(hole.entry_mm),
                radius_mm: hole.diameter_mm / 2.0,
            };
            let drill = if through { "" } else { below };
            let mut entities = vec![circle(format!(
                "DRILL_D{diameter}_Z{}{drill}",
                token(depth)
            ))];
            if let Some((thread, depth)) = tap {
                entities.push(circle(format!("TAP_{thread}_Z{}{below}", token(depth))));
            }
            Ok(entities)
        }
        Entered::Edge => {
            let height = token(view.height(hole.entry_mm));
            let line = |layer: String, depth: f64| {
                let end: [f64; 3] =
                    std::array::from_fn(|i| hole.entry_mm[i] + hole.inward[i] * depth);
                Entity::Line {
                    layer,
                    start_mm: view.point(hole.entry_mm),
                    end_mm: view.point(end),
                }
            };
            let mut entities = vec![line(
                format!("HDRILL_D{diameter}_Z{}_H{height}", token(depth)),
                depth,
            )];
            if let Some((thread, depth)) = tap {
                entities.push(line(
                    format!("HTAP_{thread}_Z{}_H{height}", token(depth)),
                    depth,
                ));
            }
            Ok(entities)
        }
        Entered::Slanted => Err(Undrawable::SlantedHole {
            hole: hole.id.clone(),
        }),
    }
}

fn pocket_entity(view: &View, pocket: &Pocket) -> Result<Entity, Undrawable> {
    let below = match view.entered(pocket.inward) {
        Entered::Seen => false,
        Entered::Below => true,
        Entered::Edge | Entered::Slanted => {
            return Err(Undrawable::PocketNotInFace {
                pocket: pocket.id.clone(),
            });
        }
    };
    let [du, dv] = pocket.extent_mm();
    let corner = |a: f64, b: f64| {
        view.point(std::array::from_fn(|i| {
            pocket.corner_mm[i] + pocket.u[i] * a + pocket.v[i] * b
        }))
    };
    let mut points = vec![
        corner(0.0, 0.0),
        corner(du, 0.0),
        corner(du, dv),
        corner(0.0, dv),
    ];
    let doubled_area: f64 = (0..4)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % 4]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if doubled_area < 0.0 {
        points.reverse();
    }
    // A pocket as deep as the part or deeper goes through it (review 2026-11-01 MF-101).
    let layer = if pocket.depth_mm >= view.thickness {
        "CUTOUT".to_owned()
    } else {
        format!(
            "POCKET_Z{}{}",
            token(pocket.depth_mm),
            if below { "_BOTTOM" } else { "" }
        )
    };
    Ok(Entity::Outline {
        layer,
        vertices: points.into_iter().map(|point| (point, 0.0)).collect(),
    })
}

/// Whether a closed profile is a rectangle with sides along x and y.
fn axis_aligned_rectangle(segments: &[ProgramProfileSegment]) -> bool {
    segments.len() == 4
        && segments.iter().all(|segment| {
            segment.is_line()
                && (segment.start_mm[0] == segment.end_mm[0]
                    || segment.start_mm[1] == segment.end_mm[1])
        })
}

fn rectangle_vertices([[x0, y0], [x1, y1]]: [[f64; 2]; 2]) -> Vec<([f64; 2], f64)> {
    vec![
        ([x0, y0], 0.0),
        ([x1, y0], 0.0),
        ([x1, y1], 0.0),
        ([x0, y1], 0.0),
    ]
}

/// A closed profile in the local xy plane as polyline vertices in `view`'s
/// drawing: arcs as bulges, a full circle as two halves, Bezier curves as
/// lines.
fn outline_vertices(segments: &[ProgramProfileSegment], view: &View) -> Vec<([f64; 2], f64)> {
    let moved = |point: [f64; 2]| view.point([point[0], point[1], 0.0]);
    // Seen from below, a turn the other way round.
    let sign = if view.turned_over { -1.0 } else { 1.0 };
    let mut vertices = Vec::new();
    for segment in segments {
        if let Some(arc) = segment.arc {
            let c = arc.center_mm;
            let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
            let counter =
                (angle(segment.end_mm) - angle(segment.start_mm)).rem_euclid(std::f64::consts::TAU);
            let sweep = if arc.clockwise {
                (std::f64::consts::TAU - counter).rem_euclid(std::f64::consts::TAU)
            } else {
                counter
            };
            let sign = if arc.clockwise { -sign } else { sign };
            if sweep <= f64::EPSILON {
                // A whole circle: two half arcs, a bulge of ±1 each.
                let opposite = [
                    2.0 * c[0] - segment.start_mm[0],
                    2.0 * c[1] - segment.start_mm[1],
                ];
                vertices.push((moved(segment.start_mm), sign));
                vertices.push((moved(opposite), sign));
            } else {
                vertices.push((moved(segment.start_mm), sign * (sweep / 4.0).tan()));
            }
        } else if let Some([c1, c2]) = segment.bezier {
            let second = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
                (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1])
            };
            let bend = second(segment.start_mm, c1, c2).max(second(c1, c2, segment.end_mm));
            let lines = (0.75 * bend / CNC_CURVE_CHORD_MM)
                .sqrt()
                .ceil()
                .clamp(1.0, f64::from(MAX_CURVE_LINES));
            for step in (0..MAX_CURVE_LINES)
                .map(f64::from)
                .take_while(|step| *step < lines)
            {
                let t = step / lines;
                vertices.push((moved(segment.bezier_point(t)), 0.0));
            }
        } else {
            vertices.push((moved(segment.start_mm), 0.0));
        }
    }
    counterclockwise(vertices)
}

/// A closed polyline turned counterclockwise, as every outline of a drawing
/// is, whichever way its profile turns or its part lies (review 2026-10-31 P3
/// MF): reversed, each bulge belongs to the segment before and turns the
/// other way.
fn counterclockwise(mut vertices: Vec<([f64; 2], f64)>) -> Vec<([f64; 2], f64)> {
    let count = vertices.len();
    // Twice the area: the polygon plus each arc's circular segment.
    let doubled: f64 = (0..count)
        .map(|index| {
            let ((a, bulge), (b, _)) = (vertices[index], vertices[(index + 1) % count]);
            let segment = if bulge == 0.0 {
                0.0
            } else {
                let sweep = 4.0 * bulge.atan();
                let radius = (b[0] - a[0]).hypot(b[1] - a[1]) / (2.0 * (sweep / 2.0).sin());
                radius * radius * (sweep - sweep.sin())
            };
            a[0] * b[1] - b[0] * a[1] + segment
        })
        .sum();
    if doubled < 0.0 {
        let bulges = vertices.iter().map(|(_, bulge)| -bulge).collect::<Vec<_>>();
        vertices.reverse();
        for (index, vertex) in vertices.iter_mut().enumerate() {
            vertex.1 = bulges[(2 * count - 2 - index) % count];
        }
    }
    vertices
}

/// A length in a layer name: to a hundredth of a mm, `.` written `_`.
fn token(mm: f64) -> String {
    number((mm * 100.0).round() / 100.0).replace('.', "_")
}

fn number(value: f64) -> String {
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
            write!(
                out,
                "0\nLAYER\n2\n{layer}\n70\n0\n62\n{}\n6\nCONTINUOUS\n",
                layer_color(layer)
            )
            .expect("a String takes every write");
        }
        out.push_str(
            "0\nENDTAB\n0\nTABLE\n2\nSTYLE\n70\n1\n0\nSTYLE\n2\nSTANDARD\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n",
        );
        for entity in &self.entities {
            match entity {
                Entity::Outline { layer, vertices } => {
                    write!(
                        out,
                        "0\nPOLYLINE\n8\n{layer}\n66\n1\n10\n0\n20\n0\n30\n0\n70\n1\n"
                    )
                    .expect("a String takes every write");
                    for ([x, y], bulge) in vertices {
                        write!(
                            out,
                            "0\nVERTEX\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n",
                            number(*x),
                            number(*y)
                        )
                        .expect("a String takes every write");
                        if *bulge != 0.0 {
                            write!(out, "42\n{}\n", number(*bulge))
                                .expect("a String takes every write");
                        }
                    }
                    write!(out, "0\nSEQEND\n8\n{layer}\n").expect("a String takes every write");
                }
                Entity::Circle {
                    layer,
                    center_mm: [x, y],
                    radius_mm,
                } => {
                    write!(
                        out,
                        "0\nCIRCLE\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n40\n{}\n",
                        number(*x),
                        number(*y),
                        number(*radius_mm)
                    )
                    .expect("a String takes every write");
                }
                Entity::Line {
                    layer,
                    start_mm,
                    end_mm,
                } => {
                    write!(
                        out,
                        "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                        number(start_mm[0]),
                        number(start_mm[1]),
                        number(end_mm[0]),
                        number(end_mm[1])
                    )
                    .expect("a String takes every write");
                }
            }
        }
        // The name inside the outline's box, small enough to stay in it.
        let text_height = (width.min(height) / 10.0).clamp(0.5, 20.0);
        let name_lines = r12_text::lines(&self.part, f64::INFINITY);
        for (line, text) in (0_u32..).map(f64::from).zip(name_lines.iter()) {
            let y = height - text_height * (1.5 * line + 2.0);
            write!(
                out,
                "0\nTEXT\n8\nPART_NAME\n10\n{}\n20\n{}\n30\n0\n40\n{}\n1\n{}\n",
                number(text_height),
                number(y),
                number(text_height),
                r12_text::lossy(text)
            )
            .expect("a String takes every write");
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

impl CncExport {
    /// The files and what is not drawn, one row per part: a CSV beside the
    /// drawings tells the shop what it got.
    #[must_use]
    pub fn table(&self) -> Table {
        let mut rows = self
            .parts
            .iter()
            .map(|part| {
                vec![
                    Cell::Text(part.part.clone()),
                    Cell::Text(part.file.clone()),
                    Cell::Number(part.thickness_mm),
                    Cell::Number(part.size_mm[0]),
                    Cell::Number(part.size_mm[1]),
                    Cell::Text(part.layers().into_iter().collect::<Vec<_>>().join(" ")),
                    Cell::Text(String::new()),
                ]
            })
            .collect::<Vec<_>>();
        rows.extend(self.not_drawn.iter().map(|part| {
            vec![
                Cell::Text(part.part.clone()),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
                Cell::Text(part.reason.to_string()),
            ]
        }));
        Table {
            header: [
                "part",
                "file",
                "thickness_mm",
                "x_mm",
                "y_mm",
                "layers",
                "not_drawn",
            ]
            .map(str::to_owned)
            .to_vec(),
            rows,
        }
    }

    /// Every drawing as `<name>.dxf` and the table as `parts.csv`, in one
    /// ZIP archive.
    #[must_use]
    pub fn zip(&self) -> Vec<u8> {
        let drawings = self
            .parts
            .iter()
            .map(|part| (part.file.as_str(), part.dxf()))
            .collect::<Vec<_>>();
        let table = self.table().csv(DecimalSeparator::Point).into_bytes();
        let files = drawings
            .iter()
            .map(|(name, bytes)| (*name, bytes.as_slice()))
            .chain([("parts.csv", table.as_slice())])
            .collect::<Vec<_>>();
        stored_zip(&files)
    }
}
