//! The Dimension tools on a drawing (Peťo 2026-12-08, bod 9): a click on the first point
//! measured, one on the second, and one where the dimension line goes draws a dimension
//! into the drawing, on the layer drawn into, one Undo step. The Dimension tool measures
//! horizontally or vertically as the third click lies, as AutoCAD's DIMLINEAR; the
//! Aligned dimension tool measures the true distance along the two points, as DIMALIGNED.
//! The Continued dimension tool goes on from the dimension picked or last drawn, as
//! DIMCONTINUE: each click draws the next one of the chain, from where the last one ended
//! on its line, one Undo step each. The Baseline dimension tool, as DIMBASELINE, draws each
//! from the first point of the last one, a step farther out. All draw in the style of the Dimension style window
//! ([`super::dimension_style`]); a continued one keeps that of the one it goes on from.
//! The Angular, Radius, Diameter and Quick dimension and Elevation mark tools have modules
//! of their own.

use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::app::underlay_snapping::underlay_of;
use crate::gesture::DimensionLink;
use crate::*;
use ketchup_model::tolerance::MIN_DIMENSION_MM;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::dimension::{
    DimensionDrawing, DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::drawn::AddedObject;

impl ActiveTool {
    /// Whether it is the Text, Hatch or a Dimension tool, which write into a drawing, or
    /// Print window, which marks a window over the drawings.
    pub(crate) const fn works_on_drawings(self) -> bool {
        matches!(
            self,
            Self::UnderlayText | Self::UnderlayHatch | Self::PrintWindow
        ) || self.dimensions_underlay()
    }

    /// Whether it is one of the Dimension tools of a drawing, or the Leader tool, which
    /// draws in their style.
    pub(crate) const fn dimensions_underlay(self) -> bool {
        matches!(
            self,
            Self::UnderlayDimension
                | Self::UnderlayAlignedDimension
                | Self::UnderlayContinuedDimension
                | Self::UnderlayBaselineDimension
                | Self::UnderlayAngularDimension
                | Self::UnderlayRadiusDimension
                | Self::UnderlayDiameterDimension
                | Self::UnderlayElevationMark
                | Self::UnderlayQuickDimension
                | Self::UnderlayLeader
        )
    }

    /// Whether each of its clicks draws the next dimension of a chain.
    const fn continues_dimension(self) -> bool {
        matches!(
            self,
            Self::UnderlayContinuedDimension | Self::UnderlayBaselineDimension
        )
    }
}

/// The point the line of a dimension of `points`, along `along` and set off across it, goes
/// through to lie `distance_mm` from the nearest of them, on the side of them `toward` is
/// on; a negative distance puts it on the other side.
fn line_set_off(
    points: &[Vec3],
    [along, across]: [Vec3; 2],
    toward: Vec3,
    distance_mm: f64,
) -> Option<Vec3> {
    let first = *points.first()?;
    let span = |axis: Vec3| {
        points
            .iter()
            .map(|point| dot(*point - first, axis))
            .fold((0.0_f64, 0.0_f64), |(low, high), at| {
                (low.min(at), high.max(at))
            })
    };
    let ((start, end), (low, high)) = (span(along), span(across));
    let beyond = dot(toward - first, across) >= (low + high) / 2.0;
    let line = if beyond == (distance_mm > 0.0) {
        high + distance_mm.abs()
    } else {
        low - distance_mm.abs()
    };
    // In the middle along it, where it stays the horizontal or vertical one it is.
    Some(first + along * ((start + end) / 2.0) + across * line)
}

/// The dimension the next one of a chain goes on from.
#[derive(Clone)]
pub(crate) struct DimensionChain {
    pub(crate) underlay: UnderlayId,
    pub(crate) last: LinearDimension,
    /// The scale of the drawing at which `last` shows the lengths of the model: as placed
    /// for one drawn in Kečup, 1 for one read, which shows the numbers of its drawing.
    pub(crate) scale: f64,
}

impl KetchupApp {
    /// A click of the Text, Hatch, a Dimension or the Print window tool at `pointer`.
    pub(crate) fn click_underlay_annotation(&mut self, pointer: Pos2, rect: Rect) {
        if self.active_tool == ActiveTool::PrintWindow {
            self.click_print_window(pointer, rect);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayHatch {
            self.click_underlay_hatch_at(pointer, rect);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayText {
            if let Some(point) = self.measurement_point_at_screen(pointer, rect, 0.0) {
                self.click_underlay_text(point);
            }
            return;
        }
        if self.active_tool == ActiveTool::UnderlayAngularDimension {
            self.click_underlay_angular_dimension(pointer, rect);
            return;
        }
        if self.active_tool.radial_kind().is_some() {
            self.click_underlay_radial_dimension(pointer, rect);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayElevationMark {
            self.click_underlay_elevation_mark(pointer, rect);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayQuickDimension {
            self.click_underlay_quick_dimension(pointer, rect);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayLeader {
            self.click_underlay_leader(pointer, rect);
            return;
        }
        if self.has_a_model_to_dimension()
            && self.gesture.underlay_dimension.is_empty()
            && !self.settle_what_is_dimensioned()
        {
            return;
        }
        let plane_z = self.gesture.underlay_dimension.first().map_or(0.0, |p| p.z);
        if let Some(point) = self
            .model_dimension_point_at_screen(pointer, rect)
            .or_else(|| self.dimension_line_point_at_screen(pointer, rect))
            .or_else(|| self.viewport_point_at_screen(pointer, rect, plane_z))
        {
            self.click_underlay_dimension(point);
        } else {
            self.digest = self.catalog.text("digest-plane-edge-on");
        }
    }

    /// The Text, Hatch, a Dimension or the Print window tool taken up.
    pub(crate) fn begin_underlay_annotation(&mut self, tool: ActiveTool) {
        if tool == ActiveTool::PrintWindow {
            self.begin_print_window();
        } else if tool == ActiveTool::UnderlayText {
            self.begin_underlay_text();
        } else if tool == ActiveTool::UnderlayHatch {
            self.begin_underlay_hatch();
        } else {
            self.begin_underlay_dimension();
        }
    }

    /// The Dimension tool taken up: it draws into the drawing being drawn into, or starts
    /// drawing into the selected one, or into an empty one made for it.
    pub(crate) fn begin_underlay_dimension(&mut self) {
        self.clear_clicked_points();
        if self.active_tool == ActiveTool::UnderlayQuickDimension {
            self.begin_underlay_quick_dimension();
            return;
        }
        let continued = self.active_tool.continues_dimension();
        let base = if continued {
            self.underlay_dimension_to_continue()
        } else {
            None
        };
        if continued && base.is_none() {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self
                .catalog
                .text("digest-underlay-dimension-none-to-continue");
            return;
        }
        // On the model it draws no drawing, which would cost a program its model.
        let drawing = self.underlay_draw_target().is_some() || self.has_drawing_to_draw_into();
        let model = self.has_a_model_to_dimension();
        if model && !drawing {
            self.status_key = "status-underlay-dimension-first";
            return;
        }
        let said = self.digest.clone();
        if !self.dimension_into_a_drawing(None) {
            if !model {
                self.active_tool = ActiveTool::Select;
                self.status_key = "status-ready";
                return;
            }
            // The parts can still be dimensioned.
            self.digest = said;
        }
        if let Some(base) = base {
            self.add_dimension_link(base);
        }
        self.ask_for_the_first_click();
    }

    /// Says what the first click of the active dimension tool, or of Elevation mark or
    /// Leader, is for.
    pub(crate) fn ask_for_the_first_click(&mut self) {
        self.status_key = match self.active_tool {
            tool if tool.continues_dimension() => "status-underlay-dimension-next",
            tool if tool.radial_kind().is_some() => "status-underlay-radial-circle",
            ActiveTool::UnderlayAngularDimension => "status-underlay-angular-first",
            ActiveTool::UnderlayElevationMark => "status-underlay-elevation-datum",
            ActiveTool::UnderlayLeader => "status-underlay-leader-tip",
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension => {
                "status-underlay-dimension-first"
            }
            _ => return,
        };
    }

    /// Draws into the drawing being drawn into, or starts to, into the one clicked when it
    /// is known; false with the reason said.
    fn dimension_into_a_drawing(&mut self, clicked: Option<UnderlayId>) -> bool {
        if let Some(target) = self.underlay_draw_target() {
            // The user's own choice of a drawing stays, the tool's follows the clicks.
            let other = clicked.is_some_and(|clicked| clicked != target.underlay);
            if !(other && self.gesture.dimension_began_drawing) {
                return true;
            }
        }
        self.gesture.dimension_began_drawing = match clicked {
            Some(underlay) => self.start_drawing_into(underlay),
            None => self.start_underlay_draw(),
        };
        self.gesture.dimension_began_drawing
    }

    /// What is under the pointer at the first click decides what the Dimension tool goes on
    /// to dimension. On a part it ends the drawing into a drawing it began itself, or the
    /// next shape on the part would land in the drawing.
    fn settle_what_is_dimensioned(&mut self) -> bool {
        self.gesture.dimensions_model = self.dimensions_the_model();
        if !self.gesture.dimensions_model {
            let marked = self.hover.snap.as_ref();
            let clicked = marked.and_then(|snap| underlay_of(&snap.reference));
            return self.dimension_into_a_drawing(clicked);
        }
        if std::mem::take(&mut self.gesture.dimension_began_drawing) {
            self.gesture.underlay_draw = None;
        }
        true
    }

    /// The dimension the Continued and Baseline dimension tools go on from: the one picked alone in the
    /// selected drawing, else the last one drawn.
    pub(crate) fn underlay_dimension_to_continue(&self) -> Option<DimensionChain> {
        let picked = self.picked_underlay_objects().and_then(|(id, picked)| {
            let [object] = picked[..] else {
                return None;
            };
            let snapshot = self.document.current();
            let underlay = snapshot.underlay(id)?;
            let lines = self.cached_underlay_lines(underlay)?;
            let index = |id: u32| usize::try_from(id).unwrap_or(usize::MAX);
            let own = lines.objects().objects.get(index(object))?;
            let drawn = (own.added_by).and_then(|at| underlay.edits.added.get(index(at)));
            Some(DimensionChain {
                underlay: id,
                last: lines.linear_dimension(&underlay.edits, object)?,
                scale: match drawn {
                    Some(AddedObject::Dimension { .. }) => underlay.scale(),
                    // Those of a drawing plotted to scale are true lengths at that scale.
                    _ if lines.numbers_are_true_at(underlay.scale()) => underlay.scale(),
                    _ => 1.0,
                },
            })
        });
        picked.or_else(|| self.last_dimension_link().cloned())
    }

    /// The last dimension drawn that is still there: one taken back by Undo is not.
    fn last_dimension_link(&self) -> Option<&DimensionChain> {
        let steps = self.document.visible_undo_steps() + 1;
        let links = &self.gesture.underlay_dimension_chain;
        links
            .iter()
            .rev()
            .map(|link| (link.revision, &link.chain))
            .find_map(|(drew, chain)| {
                let mut kept = self.document.revision_history().take(steps);
                kept.any(|revision| revision.id() == drew).then_some(chain)
            })
    }

    fn add_dimension_link(&mut self, chain: DimensionChain) {
        let revision = self.document_revision();
        let links = &mut self.gesture.underlay_dimension_chain;
        // Those that not even Redo brings back.
        let known: BTreeSet<u64> = (self.document.revision_history())
            .map(|revision| revision.id())
            .collect();
        links.retain(|link| known.contains(&link.revision));
        links.push(DimensionLink { revision, chain });
    }

    /// The next dimension of a chain goes on from `last`, just drawn into the drawing of
    /// `underlay`.
    pub(crate) fn go_on_from_dimension(&mut self, underlay: UnderlayId, last: &LinearDimension) {
        let scale = (self.document.current().underlay(underlay)).map(|drawing| drawing.scale());
        if let Some(scale) = scale {
            self.add_dimension_link(DimensionChain {
                underlay,
                last: last.clone(),
                scale,
            });
        }
    }

    /// One click of the Dimension tool at `point` of the document: the first two give the
    /// points measured, the third where the dimension line goes and draws it. With the
    /// Continued or Baseline dimension tool each click draws the next dimension of the chain.
    pub(crate) fn click_underlay_dimension(&mut self, point: Vec3) -> bool {
        if self.active_tool.continues_dimension() {
            let Some((target, dimension)) = self.underlay_dimension_continued_to(point) else {
                self.digest = self.catalog.text(if self.last_dimension_link().is_some() {
                    "digest-underlay-dimension-points-apart"
                } else {
                    "digest-underlay-dimension-none-to-continue"
                });
                return false;
            };
            return self.draw_underlay_dimension(target.underlay, target.layer, dimension);
        }
        let clicked = &mut self.gesture.underlay_dimension;
        if clicked.len() < 2 {
            clicked.push(point);
            self.status_key = if clicked.len() == 1 {
                "status-underlay-dimension-second"
            } else if self.active_tool == ActiveTool::UnderlayAlignedDimension {
                "status-underlay-aligned-dimension-line"
            } else {
                "status-underlay-dimension-line"
            };
            return false;
        }
        if self.dimensions_the_model() {
            return self.draw_model_dimension(point);
        }
        let Some((target, dimension)) = self.underlay_dimension_through(point) else {
            self.digest = self.catalog.text("digest-underlay-dimension-points-apart");
            return false;
        };
        self.gesture.underlay_dimension.clear();
        self.status_key = "status-underlay-dimension-first";
        self.draw_underlay_dimension(target.underlay, target.layer, dimension)
    }

    /// Whether the points measured are chosen and the next click only places the dimension
    /// line, whose distance from them can be typed instead (R1223og-AN-G4).
    pub(crate) fn places_dimension_line(&self) -> bool {
        match self.active_tool {
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension => {
                self.gesture.underlay_dimension.len() >= 2
            }
            ActiveTool::UnderlayQuickDimension => self.gesture.underlay_quick_points.is_some(),
            _ => false,
        }
    }

    /// A distance typed instead of the click that places the dimension line: the line of
    /// the dimension shown goes that far from the nearest point measured, in millimetres of
    /// the document, to the side the pointer is on; a negative one to the other side.
    pub(crate) fn apply_typed_dimension_line(&mut self) -> bool {
        let typed = parse_distance_mm(&self.value_box.input, self.window.decimal);
        let Some(distance_mm) = typed.filter(|typed| typed.abs() >= MIN_DIMENSION_MM) else {
            self.digest = self.catalog.text("digest-underlay-dimension-line-distance");
            return false;
        };
        let Some(point) = self.typed_dimension_line_point(distance_mm) else {
            self.digest = self.catalog.text("digest-underlay-dimension-line-side");
            return false;
        };
        if self.active_tool == ActiveTool::UnderlayQuickDimension {
            self.click_underlay_quick_dimension_at(point)
        } else {
            self.click_underlay_dimension(point)
        }
    }

    fn typed_dimension_line_point(&self, distance_mm: f64) -> Option<Vec3> {
        let (pointer, rect) = (self.hover.pointer?, self.camera.viewport_rect?);
        let clicked = &self.gesture.underlay_dimension;
        if self.dimensions_the_model() {
            let points = clicked.get(..2)?;
            let toward = self.dimension_line_point_at_screen(pointer, rect)?;
            let axes = self.model_dimension_axes(points[0], points[1]);
            return line_set_off(points, axes, toward, distance_mm);
        }
        let toward = self.viewport_point_at_screen(pointer, rect, 0.0)?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(self.underlay_draw_target()?.underlay)?;
        let in_document = |point: [f64; 2]| {
            let [x, y] = underlay.to_document(point);
            Vec3::new(x, y, 0.0)
        };
        let (points, angle_deg) = if self.active_tool == ActiveTool::UnderlayQuickDimension {
            let (_, points) = self.gesture.underlay_quick_points.as_ref()?;
            let (_, chain) = self.underlay_quick_chain_through(toward)?;
            let points = points.iter().copied().map(in_document).collect();
            (points, chain.first()?.angle_deg)
        } else {
            let (_, dimension) = self.underlay_dimension_through(toward)?;
            let level = |point: &Vec3| Vec3::new(point.x, point.y, 0.0);
            (
                clicked.iter().map(level).collect::<Vec<_>>(),
                dimension.angle_deg,
            )
        };
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        let axes = [[cos, sin], [-sin, cos]].map(|way| {
            let way = in_document(way) - in_document([0.0, 0.0]);
            way * (1.0 / length(way))
        });
        line_set_off(&points, axes, toward, distance_mm)
    }

    /// The dimension of the two points clicked with its line through `point`, in the
    /// millimetres of the lines of the drawing drawn into; none before both are clicked or
    /// when they lie on one spot.
    fn underlay_dimension_through(
        &self,
        point: Vec3,
    ) -> Option<(
        crate::app::underlay_draw::UnderlayDrawTarget,
        LinearDimension,
    )> {
        let target = self.underlay_draw_target()?;
        let [first, second] = self.gesture.underlay_dimension.get(..2)? else {
            return None;
        };
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let local = |at: &Vec3| underlay.to_local([at.x, at.y]);
        let measured = if self.active_tool == ActiveTool::UnderlayAlignedDimension {
            aligned_dimension
        } else {
            linear_dimension
        };
        let dimension = measured(
            local(first),
            local(second),
            local(&point),
            self.new_dimension_style(underlay, false),
        )?;
        Some((target, dimension))
    }

    /// The next dimension of the chain, to `point`, in the drawing drawn into; none when
    /// the chain is of another drawing or `point` adds nothing along it.
    fn underlay_dimension_continued_to(
        &self,
        point: Vec3,
    ) -> Option<(
        crate::app::underlay_draw::UnderlayDrawTarget,
        LinearDimension,
    )> {
        let target = self.underlay_draw_target()?;
        let chain = self.last_dimension_link()?;
        if chain.underlay != target.underlay {
            return None;
        }
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let to = underlay.to_local([point.x, point.y]);
        let mut next = if self.active_tool == ActiveTool::UnderlayBaselineDimension {
            chain.last.from_base(to)
        } else {
            chain.last.continued(to)
        };
        next.style.value = next.style.value.scaled(underlay.scale() / chain.scale);
        next.is_valid().then_some((target, next))
    }

    fn draw_underlay_dimension(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        dimension: LinearDimension,
    ) -> bool {
        let value = dimension.text();
        let drawn = {
            let (layer, dimension) = (layer.clone(), dimension.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_dimension(snapshot, underlay, &layer, dimension)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_dimension(underlay, layer, dimension);
                });
                true
            }
            Ok(changes) => {
                self.go_on_from_dimension(underlay, &dimension);
                let note = self.hidden_layer_note(underlay, &layer);
                self.digest = self.catalog.format(
                    "digest-underlay-dimension-drawn",
                    &BTreeMap::from([("value", value), ("layer", layer)]),
                ) + &note
                    + &self.followed_note(&changes);
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }

    /// While the Dimension tool has points clicked, the line from the first to the pointer,
    /// or the dimension the next click would draw, in green.
    pub(crate) fn paint_underlay_dimension_preview(&self, painter: &egui::Painter, rect: Rect) {
        if !self.active_tool.dimensions_underlay() {
            return;
        }
        let Some(pointer) = self.hover.pointer else {
            return;
        };
        if self.active_tool == ActiveTool::UnderlayAngularDimension {
            self.paint_underlay_angular_dimension_preview(painter, rect, pointer);
            return;
        }
        if self.active_tool.radial_kind().is_some() {
            self.paint_underlay_radial_dimension_preview(painter, rect, pointer);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayElevationMark {
            self.paint_underlay_elevation_mark_preview(painter, rect, pointer);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayQuickDimension {
            self.paint_underlay_quick_dimension_preview(painter, rect, pointer);
            return;
        }
        if self.active_tool == ActiveTool::UnderlayLeader {
            self.paint_underlay_leader_preview(painter, rect, pointer);
            return;
        }
        let painter = painter.with_clip_rect(rect);
        let stroke = Stroke::new(1.5_f32, Color32::from_rgb(40, 190, 70));
        let next = if self.active_tool.continues_dimension() {
            self.viewport_point_at_screen(pointer, rect, 0.0)
                .and_then(|cursor| self.underlay_dimension_continued_to(cursor))
        } else {
            let Some(first) = self.gesture.underlay_dimension.first() else {
                return;
            };
            let Some(cursor) = self
                .dimension_line_point_at_screen(pointer, rect)
                .or_else(|| self.viewport_point_at_screen(pointer, rect, first.z))
            else {
                return;
            };
            if self.dimensions_the_model() {
                if !self.paint_model_dimension_preview(&painter, rect, cursor) {
                    painter.line_segment([self.project(*first, rect), pointer], stroke);
                }
                return;
            }
            let next = self.underlay_dimension_through(cursor);
            if next.is_none() {
                painter.line_segment([self.project(*first, rect), pointer], stroke);
            }
            next
        };
        let Some((target, dimension)) = next else {
            return;
        };
        self.paint_dimension_drawing(&painter, rect, target.underlay, &dimension.drawing());
    }

    /// `drawing`, a dimension's of the drawing of `underlay`, in green: the preview of the
    /// one the next click draws.
    pub(crate) fn paint_dimension_drawing(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        underlay: UnderlayId,
        drawing: &DimensionDrawing,
    ) {
        let stroke = Stroke::new(1.5_f32, Color32::from_rgb(40, 190, 70));
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(underlay) else {
            return;
        };
        let placement = underlay.world_transform();
        let on_screen = |[x, y]: [f64; 2]| {
            self.project(transform_model_point(placement, Vec3::new(x, y, 0.0)), rect)
        };
        for run in &drawing.lines {
            painter.add(egui::Shape::line(
                run.iter().copied().map(on_screen).collect(),
                stroke,
            ));
        }
        for fill in &drawing.fills {
            painter.add(egui::Shape::convex_polygon(
                fill.map(on_screen).to_vec(),
                stroke.color,
                Stroke::NONE,
            ));
        }
        painter.text(
            on_screen(drawing.text.anchor_mm),
            egui::Align2::CENTER_CENTER,
            &drawing.text.text,
            egui::FontId::proportional(13.0),
            stroke.color,
        );
    }
}

/// The horizontal or vertical dimension of `first` to `second` with its line through
/// `line`: horizontal when `line` lies further above or below the two points than beside
/// them, vertical the other way round, and along the longer of their two distances when
/// it lies between them both ways. The other one when that measures nothing; none when
/// both do.
fn linear_dimension(
    first: [f64; 2],
    second: [f64; 2],
    line: [f64; 2],
    style: DimensionStyle,
) -> Option<LinearDimension> {
    let half = [
        (second[0] - first[0]).abs() / 2.0,
        (second[1] - first[1]).abs() / 2.0,
    ];
    let middle = [(first[0] + second[0]) / 2.0, (first[1] + second[1]) / 2.0];
    let beside = ((line[0] - middle[0]).abs() - half[0]).max(0.0);
    let above = ((line[1] - middle[1]).abs() - half[1]).max(0.0);
    let horizontal = if above == beside {
        half[0] >= half[1]
    } else {
        above > beside
    };
    let angles = if horizontal { [0.0, 90.0] } else { [90.0, 0.0] };
    angles
        .into_iter()
        .map(|angle| LinearDimension::new(first, second, line, angle, style))
        .find(LinearDimension::is_valid)
}

/// The dimension of `first` to `second` along the line through them, measuring their true
/// distance, with its line through `line`; none when they lie on one spot.
fn aligned_dimension(
    first: [f64; 2],
    second: [f64; 2],
    line: [f64; 2],
    style: DimensionStyle,
) -> Option<LinearDimension> {
    let angle = (second[1] - first[1])
        .atan2(second[0] - first[0])
        .to_degrees()
        .rem_euclid(180.0);
    Some(LinearDimension::new(first, second, line, angle, style)).filter(LinearDimension::is_valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle(line: [f64; 2]) -> Option<f64> {
        linear_dimension(
            [0.0, 0.0],
            [100.0, 40.0],
            line,
            DimensionStyle::for_scale(1.0),
        )
        .map(|dimension| dimension.angle_deg)
    }

    #[test]
    fn the_third_point_above_or_beside_the_two_makes_the_dimension_horizontal_or_vertical() {
        assert_eq!(angle([50.0, 80.0]), Some(0.0), "above");
        assert_eq!(angle([50.0, -30.0]), Some(0.0), "below");
        assert_eq!(angle([150.0, 20.0]), Some(90.0), "beside");
        assert_eq!(angle([-20.0, 20.0]), Some(90.0), "beside on the left");
        assert_eq!(angle([50.0, 20.0]), Some(0.0), "between: the longer way");
        assert_eq!(
            angle([130.0, 50.0]),
            Some(90.0),
            "further beside than above"
        );
    }

    #[test]
    fn the_aligned_dimension_measures_the_true_distance_along_the_two_points() {
        let style = DimensionStyle::for_scale(1.0);
        // A 3-4-5 slope, its line off to one side of the middle.
        let dimension =
            aligned_dimension([0.0, 0.0], [3000.0, 4000.0], [1300.0, 2150.0], style).unwrap();
        assert!(
            (dimension.measurement() - 5000.0).abs() < 1e-9,
            "{dimension:?}"
        );
        assert!((dimension.angle_deg - 53.130_102_354).abs() < 1e-6);
        // The same either way round, and on the other side.
        let back =
            aligned_dimension([3000.0, 4000.0], [0.0, 0.0], [1700.0, 1850.0], style).unwrap();
        assert!((back.measurement() - 5000.0).abs() < 1e-9);
        assert!((back.angle_deg - dimension.angle_deg).abs() < 1e-9);
        // Its line runs parallel to the two points, through the third.
        let [start, end] = dimension.ends();
        let along = [end[0] - start[0], end[1] - start[1]];
        assert!(
            (along[0] * 4000.0 - along[1] * 3000.0).abs() < 1e-6,
            "{dimension:?}"
        );
        let to_third = [1300.0 - start[0], 2150.0 - start[1]];
        assert!((along[0] * to_third[1] - along[1] * to_third[0]).abs() < 1e-6);
        assert_eq!(
            aligned_dimension([5.0, 5.0], [5.0, 5.0], [10.0, 20.0], style),
            None
        );
    }

    #[test]
    fn points_one_above_the_other_are_measured_vertically_wherever_the_line_goes() {
        let dimension = linear_dimension(
            [0.0, 0.0],
            [0.0, 60.0],
            [10.0, 200.0],
            DimensionStyle::for_scale(1.0),
        )
        .unwrap();
        assert_eq!(dimension.angle_deg, 90.0);
        assert!((dimension.measurement() - 60.0).abs() < 1e-9);
        assert_eq!(
            linear_dimension(
                [5.0, 5.0],
                [5.0, 5.0],
                [10.0, 20.0],
                DimensionStyle::for_scale(1.0)
            ),
            None
        );
    }
}
