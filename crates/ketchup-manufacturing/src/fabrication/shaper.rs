//! Shaper Origin SVG (operator 2026-11-28): one 1:1 millimetre SVG for each
//! face of a made part that the handheld router cuts. Every shape carries its
//! cut type and depth as Origin reads them (`shaper:cutType`,
//! `shaper:cutDepth`), and its colours agree with the type, as Origin also
//! reads the colours. Origin offsets the bit itself, so a shape is the
//! finished edge of the part, never a tool path.

use super::*;
use ketchup_geometry::linalg::{Affine3, sub};
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

mod clip;
mod clip_outline;
mod opening;

/// The report the package carries beside the SVGs.
pub const SHAPER_REPORT: &str = "shaper_report.txt";
const SHAPER_NAMESPACE: &str = "http://www.shapertools.com/namespaces/shaper";

/// A face of a part the router stands on. Face A is the face turned up in
/// the model; face B is the opposite one, drawn as seen from it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShaperFace {
    A,
    B,
}

/// The SVG of one face of one part.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaperOriginFile {
    pub file_name: String,
    pub part: String,
    pub quantity: usize,
    pub face: ShaperFace,
    pub svg: Vec<u8>,
}

/// The SVGs of every made part Origin can cut, what it cuts of each, and each
/// part it cannot cut with the reason.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaperOriginExport {
    pub files: Vec<ShaperOriginFile>,
    /// One line per part cut: its size, material and the cuts of each face.
    pub parts: Vec<String>,
    pub losses: Vec<ShopLoss>,
    pub not_cut: Vec<NotProgrammed>,
}

impl ShaperOriginExport {
    /// What the package holds and what it leaves to be done otherwise.
    #[must_use]
    pub fn report(&self) -> String {
        let one_line = |text: &str| text.replace(['\r', '\n'], " ");
        let mut report = String::from(
            "Shaper Origin SVG files from Ketchup\n\nEach file is one face of a part at 1:1 in \
             millimetres, seen from that face. Every shape carries its cut type and depth \
             (shaper:cutType, shaper:cutDepth); Origin offsets the bit itself, and cuts an \
             inside cut or a pocket only with a bit narrower than its narrowest opening, which \
             each part names. Cut face A with \
             the part's top face up. Face B, when a part has one, holds what is cut into the \
             bottom face, with the outline as a guide to line the part up.\n\nParts:\n",
        );
        for part in &self.parts {
            report.push_str(&format!("- {}\n", one_line(part)));
        }
        if !self.losses.is_empty() {
            report.push_str("\nCut without:\n");
            for loss in &self.losses {
                report.push_str(&format!(
                    "- {}: {}: {}\n",
                    one_line(&loss.part),
                    loss.element,
                    loss.reason
                ));
            }
        }
        if !self.not_cut.is_empty() {
            report.push_str("\nNot cut:\n");
            for part in &self.not_cut {
                report.push_str(&format!(
                    "- {}: {}\n",
                    one_line(&part.part),
                    one_line(&part.reason.to_string())
                ));
            }
        }
        report
    }

    /// The SVGs and [`SHAPER_REPORT`] as one stored ZIP.
    ///
    /// # Errors
    /// [`GeneralFabricationError::Package`] when the ZIP cannot be packed.
    pub fn zip(&self) -> Result<Vec<u8>, GeneralFabricationError> {
        let report = self.report();
        let mut entries = self
            .files
            .iter()
            .map(|file| (file.file_name.as_str(), file.svg.as_slice()))
            .collect::<Vec<_>>();
        entries.push((SHAPER_REPORT, report.as_bytes()));
        crate::three_mf_export::encode_package(&entries, usize::MAX)
            .map_err(GeneralFabricationError::Package)
    }
}

impl GeneralFabricationProjection {
    /// The Shaper Origin SVGs of every made part Origin can cut, and each
    /// part it cannot with the reason; refused only when no part can be cut
    /// or the whole model is refused (another state, not validated).
    ///
    /// # Errors
    /// The refusal of the whole model, or of the first part when no part
    /// can be cut.
    pub fn shaper_origin_svgs(
        &self,
        snapshot: &Snapshot,
    ) -> Result<ShaperOriginExport, GeneralFabricationError> {
        self.bom_export(snapshot)?;
        self.manufacturing_export(snapshot)?;
        let format = ShopFormat::ShaperSvg;
        let pin_holes = capabilities::undrilled_pin_holes(snapshot)?;
        let mut export = ShaperOriginExport {
            files: Vec::new(),
            parts: Vec::new(),
            losses: self.unmade_pin_holes(snapshot, format),
            not_cut: Vec::new(),
        };
        for row in self
            .bom
            .rows
            .iter()
            .filter(|row| format.writes(row.item_kind))
        {
            let part = snapshot
                .definition(row.definition_id)
                .map_or_else(String::new, |definition| definition.name().to_owned());
            let cut = self
                .admit_row(snapshot, format, row, &pin_holes)
                .and_then(|losses| Ok((losses, self.shaper_part(snapshot, row, &part)?)));
            match cut {
                Ok((losses, (summary, files, left))) => {
                    export.losses.extend(losses);
                    export.losses.extend(left);
                    export.parts.push(summary);
                    export.files.extend(files);
                }
                Err(reason) => export.not_cut.push(NotProgrammed {
                    reason: reason.at_part(&part),
                    part,
                }),
            }
        }
        if export.files.is_empty() {
            return Err(export.not_cut.into_iter().next().map_or(
                GeneralFabricationError::ExportBlocked(ExportBlock::NothingToWrite),
                |part| part.reason,
            ));
        }
        Ok(export)
    }

    /// The summary line and the SVGs of one admitted part, and the cuts
    /// Origin leaves to be made otherwise.
    fn shaper_part(
        &self,
        snapshot: &Snapshot,
        row: &GeneralBomRow,
        part: &str,
    ) -> Result<(String, Vec<ShaperOriginFile>, Vec<ShopLoss>), GeneralFabricationError> {
        let mismatch = || GeneralFabricationError::ExportBlocked(ExportBlock::ResultMismatch);
        let GeneralBodySource::Exact(_) = &row.source else {
            return Err(GeneralFabricationError::ExportBlocked(
                ExportBlock::NotExactBody,
            ));
        };
        let operations = self
            .manufacturing
            .row_operations(ShopFormat::ShaperSvg, row);
        let [stock, machining @ ..] = operations.as_slice() else {
            return Err(mismatch());
        };
        let first_copy = row.instances.first().ok_or_else(mismatch)?;
        let placement = snapshot
            .resolve_instance_path(first_copy)
            .map_err(GeneralFabricationError::UnresolvedInstance)?;
        if stock.kind != GeneralManufacturingKind::Stock {
            return Err(mismatch());
        }
        let refuse = |element, reason| GeneralFabricationError::CannotCarry {
            format: ShopFormat::ShaperSvg,
            part: part.to_owned(),
            element,
            reason,
        };
        let layout =
            FaceLayout::of(&stock.machining, placement.world_transform).map_err(|reason| {
                match reason {
                    LayoutRefusal::SideProfile => {
                        refuse(ShopElement::ShapedBlank, capabilities::SHAPER_SIDE_PROFILE)
                    }
                    LayoutRefusal::Invalid => {
                        GeneralFabricationError::ExportBlocked(ExportBlock::UnsupportedMachining)
                    }
                }
            })?;
        if !layout.drawn_on_face
            && let Some(finishes) = self
                .manufacturing
                .edge_finishes(ShopFormat::ShaperSvg, &row.source)
            && finishes.largest_body_mm > EDGE_BREAK_MM
        {
            return Err(refuse(
                ShopElement::EdgeFinish(finishes.count),
                capabilities::SHAPER_FINISHED_SIDE_PROFILE,
            ));
        }
        let mut faces = [vec![layout.outline(Cut::Outside)], Vec::new()];
        let mut left = Vec::new();
        if layout.squared_side {
            left.push(ShopLoss {
                part: part.to_owned(),
                element: ShopElement::ShapedBlank,
                reason: capabilities::SHAPER_ROUNDED_SIDE_PROFILE,
            });
        }
        for operation in machining {
            let Some((face, shape)) = layout.cut(&operation.machining) else {
                left.push(ShopLoss {
                    part: part.to_owned(),
                    element: ShopElement::CutNotFromAFace,
                    reason: capabilities::SHAPER_NOT_FROM_A_FACE,
                });
                continue;
            };
            faces[match face {
                ShaperFace::A => 0,
                ShaperFace::B => 1,
            }]
            .push(shape);
        }
        let left_out = self
            .manufacturing
            .edge_finishes(ShopFormat::ShaperSvg, &row.source)
            .map_or(&[][..], |finishes| &finishes.left_out);
        for (name, cut) in left_out {
            // A slot that opens a face Origin cuts would leave that face
            // wrong, so the part is not cut at all.
            if layout.reaches_a_face(&cut.machining) {
                return Err(refuse(
                    ShopElement::UndescribedMachining,
                    capabilities::UNDESCRIBED,
                ));
            }
            left.push(ShopLoss {
                part: part.to_owned(),
                element: ShopElement::UndescribedEdgeCut(name.clone()),
                reason: capabilities::SHAPER_EDGE_CUT,
            });
        }
        let too_deep = faces.iter().flatten().filter(|shape| {
            shape.cut != Cut::Guide
                && shape.depth_mm
                    > capabilities::SHAPER_MAX_CUT_DEPTH_MM + DEFAULT_LINEAR_TOLERANCE_MM
        });
        left.extend(too_deep.map(|_| ShopLoss {
            part: part.to_owned(),
            element: ShopElement::CutDeeperThanOriginReaches,
            reason: capabilities::SHAPER_DEEP_CUT,
        }));
        let narrowest = faces
            .iter()
            .flatten()
            .filter(|shape| matches!(shape.cut, Cut::Inside | Cut::Pocket))
            .filter_map(|shape| match &shape.outline {
                Outline::Circle { radius, .. } => Some(2.0 * radius),
                Outline::Path(segments) => opening::narrowest_opening(segments),
            })
            .reduce(f64::min);
        if !faces[1].is_empty() {
            faces[1].insert(0, layout.outline(Cut::Guide));
        }
        let mut files = Vec::new();
        let mut summary = format!(
            "{:02} {part}, {} {}, {} x {} x {} mm, {}",
            row.position,
            row.quantity,
            if row.quantity == 1 { "piece" } else { "pieces" },
            format_number(layout.size()[0]),
            format_number(layout.size()[1]),
            format_number(layout.thickness()),
            if row.material_key.is_empty() {
                "no material"
            } else {
                &row.material_key
            },
        );
        for (face, shapes) in [ShaperFace::A, ShaperFace::B].into_iter().zip(&faces) {
            if shapes.is_empty() {
                continue;
            }
            let letter = match face {
                ShaperFace::A => "A",
                ShaperFace::B => "B",
            };
            summary.push_str(&format!("; face {letter}: {}", cut_counts(shapes)));
            files.push(ShaperOriginFile {
                file_name: format!("{:02} {} {letter}.svg", row.position, file_safe(part)),
                part: part.to_owned(),
                quantity: row.quantity,
                face,
                svg: layout.svg(
                    face,
                    shapes,
                    &format!("{:02} {part}, face {letter}", row.position),
                ),
            });
        }
        if let Some(width) = narrowest {
            summary.push_str(&format!("; narrowest opening {} mm", format_number(width)));
        }
        Ok((summary, files, left))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cut {
    Outside,
    Inside,
    Pocket,
    Guide,
}

impl Cut {
    const fn name(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Inside => "inside",
            Self::Pocket => "pocket",
            Self::Guide => "guide",
        }
    }

    /// The fill, stroke and stroke width Origin reads as this cut type.
    const fn paint(self) -> &'static str {
        match self {
            Self::Outside => "fill=\"#000000\" stroke=\"#000000\" stroke-width=\"0.2\"",
            Self::Inside => "fill=\"#FFFFFF\" stroke=\"#000000\" stroke-width=\"0.2\"",
            Self::Pocket => "fill=\"#7F7F7F\" stroke=\"none\"",
            Self::Guide => "fill=\"none\" stroke=\"#0068FF\" stroke-width=\"0.2\"",
        }
    }
}

#[derive(Clone, Debug)]
enum Outline {
    /// Lines and circular arcs in plan millimetres.
    Path(Vec<GeneralMachiningSegment>),
    Circle {
        center: [f64; 2],
        radius: f64,
    },
}

#[derive(Clone, Debug)]
struct Shape {
    cut: Cut,
    depth_mm: f64,
    outline: Outline,
}

/// "1 outside 18 mm, 2 inside 18 mm": the shapes of a face that are cut, by
/// type and depth in the order they appear.
fn cut_counts(shapes: &[Shape]) -> String {
    let mut counts: Vec<(Cut, String, usize)> = Vec::new();
    for shape in shapes.iter().filter(|shape| shape.cut != Cut::Guide) {
        let depth = format_number(shape.depth_mm);
        match counts
            .iter_mut()
            .find(|(cut, found, _)| *cut == shape.cut && *found == depth)
        {
            Some((_, _, count)) => *count += 1,
            None => counts.push((shape.cut, depth, 1)),
        }
    }
    counts
        .iter()
        .map(|(cut, depth, count)| format!("{count} {} {depth} mm", cut.name()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A part name as a file name: the characters a file system reserves become `_`.
fn file_safe(part: &str) -> String {
    let name = part
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    let name = name.trim().trim_end_matches('.');
    if name.is_empty() {
        "part".to_owned()
    } else {
        name.to_owned()
    }
}

/// Whether `cross_section`, bounded by `bounds`, is its bounding rectangle
/// with corners or ends rounded by at most an edge break: every line lies on
/// a side of the rectangle and every arc is that small.
fn edge_broken_rectangle(cross_section: &[GeneralMachiningSegment], bounds: [[f64; 2]; 2]) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= DEFAULT_LINEAR_TOLERANCE_MM;
    cross_section.iter().all(|segment| match *segment {
        GeneralMachiningSegment::Line { start_mm, end_mm } => (0..2).any(|axis| {
            bounds.iter().any(|corner| {
                near(start_mm[axis], corner[axis]) && near(end_mm[axis], corner[axis])
            })
        }),
        GeneralMachiningSegment::CircularArc {
            start_mm,
            center_mm,
            ..
        } => (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]) <= EDGE_BREAK_MM,
    })
}

enum LayoutRefusal {
    /// The stock is no prism a face can be laid out from.
    Invalid,
    /// The outline is drawn on an edge of the part and is not a rectangle
    /// with at most edge breaks rounded off.
    SideProfile,
}

/// A part laid out in plan: `a` right and `b` up on face A, `t` out of
/// face A, all in definition millimetres from `origin`.
struct FaceLayout {
    origin: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
    t: [f64; 3],
    /// Minimum and maximum plan corner.
    plan: [[f64; 2]; 2],
    /// Depth of face B and of face A along `t`.
    depth: [f64; 2],
    outline: Vec<GeneralMachiningSegment>,
    /// Whether the outline is drawn on face A, so the stock's caps are the
    /// faces Origin stands on.
    drawn_on_face: bool,
    /// Whether the outline is drawn on an edge with arcs of at most an edge
    /// break, so its blank is cut square and those arcs are left to finish.
    squared_side: bool,
}

impl FaceLayout {
    /// The part of `stock` laid out: its thickness runs along its smallest extent,
    /// and face A is the face the first copy, placed by `placement`, turns up.
    fn of(stock: &GeneralMachiningGeometry, placement: Transform) -> Result<Self, LayoutRefusal> {
        let GeneralMachiningGeometry::PrismaticStock {
            frame,
            cross_section,
            start_mm,
            length_mm,
            cross_section_width_mm,
            cross_section_height_mm,
            ..
        } = stock
        else {
            return Err(LayoutRefusal::Invalid);
        };
        let drawn_on_face = *length_mm
            <= cross_section_width_mm.min(*cross_section_height_mm) + DEFAULT_LINEAR_TOLERANCE_MM;
        let squared;
        let (frame, cross_section) = if drawn_on_face {
            squared = along_longest_edge(frame, cross_section);
            (&squared.0, squared.1.as_slice())
        } else {
            (frame, &cross_section[..])
        };
        let [minimum, maximum] = profile_bounds(cross_section).ok_or(LayoutRefusal::Invalid)?;
        let squared_side = !drawn_on_face
            && cross_section
                .iter()
                .any(|segment| matches!(segment, GeneralMachiningSegment::CircularArc { .. }));
        let (a, b, t) = if drawn_on_face {
            (frame.x_axis, frame.y_axis, frame.normal)
        } else if rectangular_stock(stock).is_none()
            && !edge_broken_rectangle(cross_section, [minimum, maximum])
        {
            return Err(LayoutRefusal::SideProfile);
        } else if cross_section_width_mm <= cross_section_height_mm {
            (frame.y_axis, frame.normal, frame.x_axis)
        } else {
            (frame.normal, frame.x_axis, frame.y_axis)
        };
        let upward = Affine3::from_row_major(*placement.matrix())
            .transform_vector(t.into())
            .z;
        let (b, t) = if upward < -ROUNDING {
            (b.map(|value| 0.0 - value), t.map(|value| 0.0 - value))
        } else {
            (b, t)
        };
        let mut layout = Self {
            origin: frame.origin_mm,
            a,
            b,
            t,
            plan: [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
            depth: [f64::INFINITY, f64::NEG_INFINITY],
            outline: Vec::new(),
            drawn_on_face,
            squared_side,
        };
        let start = dot(sub(*start_mm, frame.origin_mm), frame.normal);
        for u in [minimum[0], maximum[0]] {
            for v in [minimum[1], maximum[1]] {
                for s in [start, start + length_mm] {
                    let corner = std::array::from_fn(|axis| {
                        frame.origin_mm[axis]
                            + frame.x_axis[axis] * u
                            + frame.y_axis[axis] * v
                            + frame.normal[axis] * s
                    });
                    let [x, y] = layout.plan_point(corner);
                    let depth = layout.depth_of(corner);
                    layout.plan = [
                        [layout.plan[0][0].min(x), layout.plan[0][1].min(y)],
                        [layout.plan[1][0].max(x), layout.plan[1][1].max(y)],
                    ];
                    layout.depth = [layout.depth[0].min(depth), layout.depth[1].max(depth)];
                }
            }
        }
        let [[x0, y0], [x1, y1]] = layout.plan;
        layout.outline = if drawn_on_face {
            layout.plan_segments(frame, cross_section)
        } else {
            [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
                .into_iter()
                .zip([[x1, y0], [x1, y1], [x0, y1], [x0, y0]])
                .map(|(start_mm, end_mm)| GeneralMachiningSegment::Line { start_mm, end_mm })
                .collect()
        };
        let finite = layout
            .plan
            .iter()
            .flatten()
            .chain(&layout.depth)
            .all(|value| value.is_finite());
        if !finite || layout.thickness() <= DEFAULT_LINEAR_TOLERANCE_MM {
            return Err(LayoutRefusal::Invalid);
        }
        Ok(layout)
    }

    fn size(&self) -> [f64; 2] {
        [
            self.plan[1][0] - self.plan[0][0],
            self.plan[1][1] - self.plan[0][1],
        ]
    }

    fn thickness(&self) -> f64 {
        self.depth[1] - self.depth[0]
    }

    fn plan_point(&self, point: [f64; 3]) -> [f64; 2] {
        let offset = sub(point, self.origin);
        [dot(offset, self.a), dot(offset, self.b)]
    }

    fn depth_of(&self, point: [f64; 3]) -> f64 {
        dot(sub(point, self.origin), self.t)
    }

    fn frame_point(frame: &GeneralMachiningFrame, [u, v]: [f64; 2]) -> [f64; 3] {
        std::array::from_fn(|axis| {
            frame.origin_mm[axis] + frame.x_axis[axis] * u + frame.y_axis[axis] * v
        })
    }

    /// `segments` drawn in `frame`, in plan: an arc keeps its sense unless the
    /// frame looks at the part from the other side.
    fn plan_segments(
        &self,
        frame: &GeneralMachiningFrame,
        segments: &[GeneralMachiningSegment],
    ) -> Vec<GeneralMachiningSegment> {
        let point = |planar| self.plan_point(Self::frame_point(frame, planar));
        let reversed = dot(frame.normal, self.t) < 0.0;
        segments
            .iter()
            .map(|segment| match *segment {
                GeneralMachiningSegment::Line { start_mm, end_mm } => {
                    GeneralMachiningSegment::Line {
                        start_mm: point(start_mm),
                        end_mm: point(end_mm),
                    }
                }
                GeneralMachiningSegment::CircularArc {
                    start_mm,
                    end_mm,
                    center_mm,
                    clockwise,
                } => GeneralMachiningSegment::CircularArc {
                    start_mm: point(start_mm),
                    end_mm: point(end_mm),
                    center_mm: point(center_mm),
                    clockwise: clockwise != reversed,
                },
            })
            .collect()
    }

    fn outline(&self, cut: Cut) -> Shape {
        Shape {
            cut,
            depth_mm: self.thickness(),
            outline: Outline::Path(self.outline.clone()),
        }
    }

    /// The face a cut enters and its shape: through the part an opening
    /// (inside), from one face a pocket as deep as it reaches. None for a cut
    /// that does not enter square through face A or face B.
    fn cut(&self, machining: &GeneralMachiningGeometry) -> Option<(ShaperFace, Shape)> {
        let (frame, start_mm, end_mm, through, outline) = match machining {
            GeneralMachiningGeometry::ProfileCut {
                frame,
                segments,
                start_mm,
                end_mm,
            } => (
                frame,
                *start_mm,
                *end_mm,
                false,
                Outline::Path(self.plan_segments(frame, segments)),
            ),
            GeneralMachiningGeometry::CircularDrill {
                frame,
                center_mm,
                diameter_mm,
                through,
                start_mm,
                end_mm,
            } => (
                frame,
                *start_mm,
                *end_mm,
                *through,
                Outline::Circle {
                    center: self.plan_point(Self::frame_point(frame, *center_mm)),
                    radius: diameter_mm / 2.0,
                },
            ),
            GeneralMachiningGeometry::PrismaticStock { .. } => return None,
        };
        if (dot(frame.normal, self.t).abs() - 1.0).abs() > ROUNDING {
            return None;
        }
        let depth_at = |s: f64| {
            self.depth_of(std::array::from_fn(|axis| {
                frame.origin_mm[axis] + frame.normal[axis] * s
            }))
        };
        let (first, second) = (depth_at(start_mm), depth_at(end_mm));
        let low = first.min(second).max(self.depth[0]);
        let high = first.max(second).min(self.depth[1]);
        let tolerance = DEFAULT_LINEAR_TOLERANCE_MM;
        if high - low <= tolerance {
            return None;
        }
        let opens_a = high >= self.depth[1] - tolerance;
        let opens_b = low <= self.depth[0] + tolerance;
        let outline = self.within_part(outline)?;
        let (face, cut, depth_mm) = if through || (opens_a && opens_b) {
            (ShaperFace::A, Cut::Inside, self.thickness())
        } else if opens_a {
            (ShaperFace::A, Cut::Pocket, self.depth[1] - low)
        } else if opens_b {
            (ShaperFace::B, Cut::Pocket, high - self.depth[0])
        } else {
            return None;
        };
        Some((
            face,
            Shape {
                cut,
                depth_mm,
                outline,
            },
        ))
    }

    /// Whether the prism tool `machining` reaches face A or face B: its
    /// profile (an arc by the square about its circle) at both ends.
    fn reaches_a_face(&self, machining: &GeneralMachiningGeometry) -> bool {
        let GeneralMachiningGeometry::ProfileCut {
            frame,
            segments,
            start_mm,
            end_mm,
        } = machining
        else {
            return true;
        };
        let mut planar = Vec::new();
        for segment in segments {
            match *segment {
                GeneralMachiningSegment::Line { start_mm, end_mm } => {
                    planar.extend([start_mm, end_mm]);
                }
                GeneralMachiningSegment::CircularArc {
                    start_mm,
                    center_mm,
                    ..
                } => {
                    let radius = distance(start_mm, center_mm);
                    for [x, y] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
                        planar.push([center_mm[0] + x * radius, center_mm[1] + y * radius]);
                    }
                }
            }
        }
        let (low, high) = planar
            .iter()
            .flat_map(|point| {
                let point = Self::frame_point(frame, *point);
                [*start_mm, *end_mm].map(|along| {
                    self.depth_of(std::array::from_fn(|axis| {
                        point[axis] + frame.normal[axis] * along
                    }))
                })
            })
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), depth| {
                (low.min(depth), high.max(depth))
            });
        low <= self.depth[0] + DEFAULT_LINEAR_TOLERANCE_MM
            || high >= self.depth[1] - DEFAULT_LINEAR_TOLERANCE_MM
    }

    /// `outline` cut only where the part is: a tool drawn past the part's edge
    /// (a connector pocket across a joint) is clipped to the part's plan
    /// rectangle, and on a part of another outline (an L, a rounded corner)
    /// to that outline. None when nothing of it is on the part.
    fn within_part(&self, outline: Outline) -> Option<Outline> {
        let [[x0, y0], [x1, y1]] = self.plan;
        let shaped = self.shaped_outline();
        let segments = match outline.clone() {
            Outline::Circle { center, radius }
                if shaped.is_none()
                    && center[0] - radius >= x0 - DEFAULT_LINEAR_TOLERANCE_MM
                    && center[0] + radius <= x1 + DEFAULT_LINEAR_TOLERANCE_MM
                    && center[1] - radius >= y0 - DEFAULT_LINEAR_TOLERANCE_MM
                    && center[1] + radius <= y1 + DEFAULT_LINEAR_TOLERANCE_MM =>
            {
                return Some(outline);
            }
            Outline::Circle { center, radius } => clip::circle(center, radius),
            Outline::Path(segments) => segments,
        };
        let clipped = clip::clip_to_rectangle(&segments, self.plan);
        let clipped = match shaped {
            Some(part) => clip_outline::clip_to_outline(&clipped, part).unwrap_or(clipped),
            None => clipped,
        };
        if clipped == segments {
            return Some(outline);
        }
        (!clipped.is_empty()).then_some(Outline::Path(clipped))
    }

    /// The part's outline when it is one loop that is not its plan rectangle.
    fn shaped_outline(&self) -> Option<&[GeneralMachiningSegment]> {
        let [[x0, y0], [x1, y1]] = self.plan;
        let near = |a: f64, b: f64| (a - b).abs() <= DEFAULT_LINEAR_TOLERANCE_MM;
        let on_a_side = |start: [f64; 2], end: [f64; 2]| {
            (near(start[0], end[0]) && (near(start[0], x0) || near(start[0], x1)))
                || (near(start[1], end[1]) && (near(start[1], y0) || near(start[1], y1)))
        };
        let rectangle = self.outline.iter().all(|segment| {
            matches!(*segment, GeneralMachiningSegment::Line { start_mm, end_mm }
                if on_a_side(start_mm, end_mm))
        });
        (!rectangle && clip::loops(&self.outline).len() == 1).then_some(self.outline.as_slice())
    }

    /// A plan point on the sheet of `face`, in SVG millimetres (y down): face
    /// A seen from above, face B from below, so mirrored.
    fn sheet(&self, face: ShaperFace, [x, y]: [f64; 2]) -> [f64; 2] {
        let [[x0, _], [x1, y1]] = self.plan;
        match face {
            ShaperFace::A => [x - x0, y1 - y],
            ShaperFace::B => [x1 - x, y1 - y],
        }
    }

    fn svg(&self, face: ShaperFace, shapes: &[Shape], title: &str) -> Vec<u8> {
        let [width, height] = self.size().map(number);
        let mut svg = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:shaper=\"{SHAPER_NAMESPACE}\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"0 0 {width} {height}\">\n<title>{}</title>\n",
            xml_escape(title)
        );
        for shape in shapes {
            let geometry = match &shape.outline {
                Outline::Path(segments) => format!("path d=\"{}\"", self.path(face, segments)),
                Outline::Circle { center, radius } => {
                    let [x, y] = self.sheet(face, *center);
                    format!(
                        "circle cx=\"{}\" cy=\"{}\" r=\"{}\"",
                        number(x),
                        number(y),
                        number(*radius)
                    )
                }
            };
            let depth = if shape.cut == Cut::Guide {
                String::new()
            } else {
                format!(" shaper:cutDepth=\"{}mm\"", number(shape.depth_mm))
            };
            svg.push_str(&format!(
                "<{geometry} {} shaper:cutType=\"{}\"{depth}/>\n",
                shape.cut.paint(),
                shape.cut.name()
            ));
        }
        svg.push_str("</svg>\n");
        svg.into_bytes()
    }

    /// SVG path data of `segments` on the sheet of `face`. An arc the sheet
    /// shows clockwise sweeps the positive SVG angle (y down); face B is
    /// mirrored, so it turns each arc's sense.
    fn path(&self, face: ShaperFace, segments: &[GeneralMachiningSegment]) -> String {
        let point = |planar| {
            let [x, y] = self.sheet(face, planar);
            format!("{} {}", number(x), number(y))
        };
        let mut data = String::new();
        let mut at: Option<[f64; 2]> = None;
        for segment in segments {
            let (start, end) = match *segment {
                GeneralMachiningSegment::Line { start_mm, end_mm }
                | GeneralMachiningSegment::CircularArc {
                    start_mm, end_mm, ..
                } => (start_mm, end_mm),
            };
            if at.is_none_or(|at| distance(at, start) > DEFAULT_LINEAR_TOLERANCE_MM) {
                if !data.is_empty() {
                    data.push_str(" Z ");
                }
                data.push_str(&format!("M {}", point(start)));
            }
            match *segment {
                GeneralMachiningSegment::Line { end_mm, .. } => {
                    data.push_str(&format!(" L {}", point(end_mm)));
                }
                GeneralMachiningSegment::CircularArc {
                    start_mm,
                    end_mm,
                    center_mm,
                    clockwise,
                } => {
                    let radius = distance(start_mm, center_mm);
                    let angle = |p: [f64; 2]| (p[1] - center_mm[1]).atan2(p[0] - center_mm[0]);
                    let turn = if clockwise {
                        angle(start_mm) - angle(end_mm)
                    } else {
                        angle(end_mm) - angle(start_mm)
                    }
                    .rem_euclid(std::f64::consts::TAU);
                    let sweep = u8::from(clockwise != (face == ShaperFace::B));
                    let arc = |to: [f64; 2], large: bool| {
                        format!(
                            " A {r} {r} 0 {} {sweep} {}",
                            u8::from(large),
                            point(to),
                            r = number(radius)
                        )
                    };
                    if turn * radius <= DEFAULT_LINEAR_TOLERANCE_MM {
                        // A whole circle: two half arcs through the opposite point.
                        let opposite = [
                            2.0 * center_mm[0] - start_mm[0],
                            2.0 * center_mm[1] - start_mm[1],
                        ];
                        data.push_str(&arc(opposite, false));
                        data.push_str(&arc(end_mm, false));
                    } else {
                        data.push_str(&arc(end_mm, turn > std::f64::consts::PI));
                    }
                }
            }
            at = Some(end);
        }
        data.push_str(" Z");
        data
    }
}

/// `frame` and `cross_section` turned about the frame normal, by at most a
/// quarter turn either way, so the longest straight edge of the outline runs
/// along an axis: a part drawn at a slant in the model (a worktop along a
/// wall that is not square) is laid out along its own edges, and its sheet
/// and reported size are the part's size (operator kitchen 2026-11-28).
fn along_longest_edge(
    frame: &GeneralMachiningFrame,
    cross_section: &[GeneralMachiningSegment],
) -> (GeneralMachiningFrame, Vec<GeneralMachiningSegment>) {
    let longest = cross_section
        .iter()
        .filter_map(|segment| match *segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => {
                Some([end_mm[0] - start_mm[0], end_mm[1] - start_mm[1]])
            }
            GeneralMachiningSegment::CircularArc { .. } => None,
        })
        .max_by(|left, right| left[0].hypot(left[1]).total_cmp(&right[0].hypot(right[1])));
    let Some([du, dv]) = longest else {
        return (*frame, cross_section.to_vec());
    };
    let quarter = std::f64::consts::FRAC_PI_2;
    let angle = dv.atan2(du);
    let turn = angle - (angle / quarter).round() * quarter;
    if turn.abs() <= f64::EPSILON {
        return (*frame, cross_section.to_vec());
    }
    let (sin, cos) = turn.sin_cos();
    let point = |[u, v]: [f64; 2]| [u * cos + v * sin, v * cos - u * sin];
    let turned = GeneralMachiningFrame {
        x_axis: std::array::from_fn(|i| frame.x_axis[i] * cos + frame.y_axis[i] * sin),
        y_axis: std::array::from_fn(|i| frame.y_axis[i] * cos - frame.x_axis[i] * sin),
        ..*frame
    };
    let segments = cross_section
        .iter()
        .map(|segment| match *segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => GeneralMachiningSegment::Line {
                start_mm: point(start_mm),
                end_mm: point(end_mm),
            },
            GeneralMachiningSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => GeneralMachiningSegment::CircularArc {
                start_mm: point(start_mm),
                end_mm: point(end_mm),
                center_mm: point(center_mm),
                clockwise,
            },
        })
        .collect();
    (turned, segments)
}

fn distance(left: [f64; 2], right: [f64; 2]) -> f64 {
    (left[0] - right[0]).hypot(left[1] - right[1])
}

/// A length as the SVG writes it: at most nine decimals, no negative zero.
fn number(value: f64) -> String {
    let formatted = format_number(value);
    if formatted == "-0" {
        "0".to_owned()
    } else {
        formatted
    }
}
