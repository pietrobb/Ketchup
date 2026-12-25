//! The drawing annotations of the document in the viewport: texts, dimensions with
//! the value the document measured, leaders and drawn lines, laid out by the same
//! marks the plan sheet draws. Their points follow the model; their text and the
//! marks of a dimension keep one size on screen at every zoom. A click on one picks
//! it; it stays no part, so the part selection is empty while it is picked. A click on
//! the picked one picks what lies under it.

use crate::program_evaluation::Lookup;
use crate::renderer::single_precision;
use crate::*;
use ketchup_manufacturing::project_drawings::annotation_marks;
use ketchup_model::annotation::follow::DimensionState;
use ketchup_model::annotation::{Annotation, DecimalMark};
use ketchup_model::sheet_pdf::{Anchor, Mark, SheetFont};

/// Screen points for one millimetre of the page the marks are laid out on: text
/// 2.5 mm tall on paper has capitals 10 points tall on screen.
const POINTS_PER_PAPER_MM: f64 = 4.0;
/// How near the pointer must come to a line of an annotation, or to the box of
/// its text, to pick it, in screen points.
const PICK_REACH_POINTS: f32 = 4.0;

/// One annotation as the viewport draws it this frame, in screen points.
pub(crate) struct DrawnAnnotation {
    pub(crate) name: String,
    pub(crate) lines: Vec<(Vec<Pos2>, bool)>,
    pub(crate) fills: Vec<Vec<Pos2>>,
    pub(crate) texts: Vec<DrawnText>,
}

pub(crate) struct DrawnText {
    /// The top left corner of the laid out text, which it is turned about.
    pub(crate) pos: Pos2,
    /// Clockwise, in radians, as egui turns text.
    pub(crate) angle: f32,
    pub(crate) galley: Arc<egui::Galley>,
}

impl DrawnText {
    fn contains(&self, pointer: Pos2) -> bool {
        let local = egui::emath::Rot2::from_angle(-self.angle) * (pointer - self.pos);
        self.galley
            .rect
            .expand(PICK_REACH_POINTS)
            .contains(local.to_pos2())
    }
}

impl DrawnAnnotation {
    fn reaches(&self, pointer: Pos2) -> bool {
        self.texts.iter().any(|text| text.contains(pointer))
            || self.lines.iter().any(|(points, closed)| {
                let count = points.len();
                let segments = if *closed {
                    count
                } else {
                    count.saturating_sub(1)
                };
                (0..segments).any(|index| {
                    let segment = [points[index], points[(index + 1) % count]];
                    distance_to_segment(pointer, segment) <= PICK_REACH_POINTS
                })
            })
    }
}

fn distance_to_segment(point: Pos2, [start, end]: [Pos2; 2]) -> f32 {
    let along = end - start;
    let length = along.length_sq();
    let share = if length > 0.0 {
        ((point - start).dot(along) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(start + along * share)
}

impl KetchupApp {
    /// The picked annotation's name while nothing else is selected and the annotation
    /// is still shown.
    pub(crate) fn picked_annotation_name(&self) -> Option<&str> {
        let name = self.picked_annotation.as_ref()?;
        if !self.selection.is_empty() {
            return None;
        }
        let snapshot = self.document.current();
        snapshot
            .annotations()
            .iter()
            .any(|annotation| annotation.name == *name && snapshot.tags_visible(&annotation.tags))
            .then_some(name.as_str())
    }

    /// Lets go of an annotation that something else was selected over, or that is no longer
    /// shown, so it does not come back once that is deselected or deleted, for the next
    /// Delete to remove unseen (R1223og-SN-3).
    pub(crate) fn drop_covered_annotation_pick(&mut self) {
        if self.picked_annotation_name().is_none() {
            self.picked_annotation = None;
        }
    }

    /// The picked annotation for a client: its name, kind, the text it writes,
    /// the names of its tags and, of a dimension, whether it follows what it measures.
    pub(crate) fn picked_annotation_summary(&self) -> Option<serde_json::Value> {
        let name = self.picked_annotation_name()?;
        let snapshot = self.document.current();
        let annotations = self.followed_annotations();
        let annotation = annotations.get(name)?;
        let tags: Vec<_> = annotation
            .tags
            .iter()
            .filter_map(|tag| snapshot.tag(*tag).map(|tag| tag.name().to_owned()))
            .collect();
        let mut summary = serde_json::json!({
            "name": annotation.name,
            "kind": annotation.kind(),
            "text": annotations.text(annotation, DecimalMark::Point),
            "tags": tags,
        });
        if let Some((follows, lost)) = self.dimension_summary(name) {
            summary["follows"] = follows.into();
            if let Some(lost) = lost {
                summary["lost"] = lost;
            }
        }
        Some(summary)
    }

    /// Picks the annotation `name` and says what it is.
    fn pick_annotation(&mut self, name: &str) -> bool {
        let annotations = self.shown_annotations();
        let Some(annotation) = annotations.get(name) else {
            return false;
        };
        self.clear_selection();
        self.picked_space = None;
        self.picked_dimension = None;
        self.picked_joint = None;
        self.picked_annotation = Some(annotation.name.clone());
        self.digest = self.picked_annotation_text(&annotations, annotation);
        true
    }

    /// The names of the shown annotations under `pointer`, the last drawn first.
    fn annotations_under(&self, context: &egui::Context, pointer: Pos2, rect: Rect) -> Vec<String> {
        self.drawn_annotations(context, rect)
            .into_iter()
            .rev()
            .filter(|drawn| drawn.reaches(pointer))
            .map(|drawn| drawn.name)
            .collect()
    }

    /// Picks the shown annotation under `pointer`, the last drawn first, as it is
    /// drawn on top; a click beside every annotation lets go of the picked one.
    /// A click on the picked one goes through to what lies under it: the next annotation
    /// there, then the part, so a wall under labels that keep their size on screen as the
    /// plan is zoomed out is still picked (review 2026-10-24 UI-26). Whether one was picked.
    pub(crate) fn pick_annotation_at(
        &mut self,
        context: &egui::Context,
        pointer: Pos2,
        rect: Rect,
    ) -> bool {
        let under = self.annotations_under(context, pointer, rect);
        let picked = self
            .picked_annotation_name()
            .and_then(|picked| under.iter().position(|name| name == picked));
        let Some(name) = under.get(picked.map_or(0, |at| at + 1)).cloned() else {
            self.picked_annotation = None;
            return false;
        };
        self.pick_annotation(&name)
    }

    /// A right-click with Select picks the shown annotation on top there, or keeps the
    /// picked one when it is under it too, so the menu acts on what was pointed at; one on
    /// a selected part keeps the selection. Whether an annotation is picked by it.
    pub(crate) fn right_click_annotation(&mut self, response: &egui::Response) -> bool {
        let on_selected = self
            .hover
            .target
            .as_ref()
            .is_some_and(|target| self.selection.contains(&target.instance_path));
        let Some(pointer) = response.interact_pointer_pos() else {
            return false;
        };
        if on_selected || self.active_tool != ActiveTool::Select {
            return false;
        }
        let under = self.annotations_under(&response.ctx, pointer, response.rect);
        if let Some(picked) = self.picked_annotation_name()
            && under.iter().any(|name| name == picked)
        {
            return true;
        }
        (under.first()).is_some_and(|name| self.pick_annotation(name))
    }

    /// The rows the viewport's right-click menu shows for the picked annotation.
    pub(crate) fn annotation_menu_rows(&mut self, ui: &mut egui::Ui) {
        if let Some(name) = self.picked_annotation_name() {
            ui.label(
                egui::RichText::new(name)
                    .color(self.palette().faint)
                    .size(SHELL_SMALL_SIZE),
            );
            ui.separator();
            self.menu_command(ui, AppCommand::Delete);
        }
    }

    /// Deletes the annotation `name` as one Undo step. One the current program makes would
    /// come back when the program is applied again, so it is refused with where to remove
    /// it (R1223og-SN-3).
    pub(crate) fn delete_picked_annotation(&mut self, name: &str) -> bool {
        if let Some(program) = self.document.current_rule_program() {
            match self.program_evaluations.try_get(program) {
                Lookup::Pending => {
                    self.digest = self.catalog.text("status-program-planning");
                    return false;
                }
                Lookup::Ready(Ok(evaluated))
                    if evaluated.model.annotations.iter().any(|a| a.name == name) =>
                {
                    self.digest = self.catalog.format(
                        "digest-annotation-of-program",
                        &BTreeMap::from([("name", name.to_owned())]),
                    );
                    return false;
                }
                // What a program that does not evaluate would make is unknown; it makes
                // nothing until it is corrected.
                Lookup::Ready(_) => {}
            }
        }
        let mut annotations = self.document.current().annotations().to_vec();
        annotations.retain(|annotation| annotation.name != name);
        let batch = CommandBatch::new(vec![CanonicalCommand::SetAnnotations { annotations }]);
        if let Err(error) = self.apply_batch_with_work_recovery(&batch) {
            self.digest = error.to_string();
            return false;
        }
        self.picked_annotation = None;
        self.digest = self.catalog.format(
            "digest-annotation-deleted",
            &BTreeMap::from([("name", name.to_owned())]),
        );
        true
    }

    /// Where a world point is on the page the marks are laid out on, or `None`
    /// at or behind a converging eye.
    fn annotation_page_point(&self, point: [f64; 3], rect: Rect) -> Option<[f64; 2]> {
        let point = Vec3::new(point[0], point[1], point[2]);
        if self.camera.projection_mode == ProjectionMode::Perspective {
            let (_, _, forward) = self.camera_basis();
            let depth = self.camera_distance() + dot(point - self.camera_target(), forward);
            if depth <= PERSPECTIVE_NEAR_MM {
                return None;
            }
        }
        let screen = self.project(point, rect);
        Some([
            f64::from(screen.x) / POINTS_PER_PAPER_MM,
            f64::from(screen.y) / POINTS_PER_PAPER_MM,
        ])
    }

    /// Every shown annotation as the viewport draws it this frame.
    pub(crate) fn drawn_annotations(
        &self,
        context: &egui::Context,
        rect: Rect,
    ) -> Vec<DrawnAnnotation> {
        let snapshot = self.document.current();
        let annotations = self.shown_annotations();
        annotations
            .iter()
            .filter(|annotation| snapshot.tags_visible(&annotation.tags))
            .filter_map(|annotation| {
                let value = annotations.text(annotation, DecimalMark::Point);
                self.drawn_annotation(context, rect, annotation, value)
            })
            .collect()
    }

    /// `annotation`, a dimension with the text `value`, as the viewport draws it this frame;
    /// `None` behind the eye.
    pub(crate) fn drawn_annotation(
        &self,
        context: &egui::Context,
        rect: Rect,
        annotation: &Annotation,
        value: Option<String>,
    ) -> Option<DrawnAnnotation> {
        let screen = |[x, y]: [f64; 2]| {
            let [x, y, _] =
                single_precision([x * POINTS_PER_PAPER_MM, y * POINTS_PER_PAPER_MM, 0.0]);
            Pos2::new(x, y)
        };
        let marks = annotation_marks(annotation, value, |point| {
            self.annotation_page_point(point, rect)
        })?;
        let mut drawn = DrawnAnnotation {
            name: annotation.name.clone(),
            lines: Vec::new(),
            fills: Vec::new(),
            texts: Vec::new(),
        };
        for mark in marks {
            match mark {
                Mark::Line { points, closed, .. } => drawn
                    .lines
                    .push((points.into_iter().map(screen).collect(), closed)),
                Mark::Fill { loops, .. } => drawn.fills.extend(
                    loops
                        .into_iter()
                        .map(|points| points.into_iter().map(screen).collect()),
                ),
                Mark::Text {
                    at,
                    text,
                    height_mm,
                    anchor,
                    angle_deg,
                    ..
                } => drawn.texts.push(drawn_text(
                    context,
                    screen(at),
                    text,
                    height_mm * POINTS_PER_PAPER_MM,
                    anchor,
                    angle_deg,
                )),
                // An annotation draws no image.
                Mark::Image { .. } => {}
            }
        }
        Some(drawn)
    }

    /// Paints the shown annotations over the model, the picked one in the
    /// selection colour and a dimension that shows `?` in that of a warning.
    pub(crate) fn paint_annotations(&self, painter: &egui::Painter, rect: Rect) {
        if self.document.current().annotations().is_empty() {
            return;
        }
        let palette = self.palette();
        let picked = self.picked_annotation_name();
        let annotations = self.shown_annotations();
        // Before its part is evaluated for the first time a dimension only waits.
        let waits = self.awaits_bodies(&self.document.current());
        for drawn in self.drawn_annotations(painter.ctx(), rect) {
            let color = match annotations.state(&drawn.name) {
                _ if picked == Some(drawn.name.as_str()) => palette.accent,
                Some(DimensionState::Lost(_)) => palette.warning,
                Some(DimensionState::Unchecked) if !waits => palette.warning,
                _ => palette.text,
            };
            paint_drawn_annotation(painter, drawn, color);
        }
    }
}

/// Paints `drawn` in `color`.
pub(crate) fn paint_drawn_annotation(
    painter: &egui::Painter,
    drawn: DrawnAnnotation,
    color: Color32,
) {
    let stroke = Stroke::new(1.0_f32, color);
    for (points, closed) in drawn.lines {
        painter.add(if closed {
            egui::Shape::closed_line(points, stroke)
        } else {
            egui::Shape::line(points, stroke)
        });
    }
    for points in drawn.fills {
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    for text in drawn.texts {
        painter
            .add(egui::epaint::TextShape::new(text.pos, text.galley, color).with_angle(text.angle));
    }
}

/// A line of text with capitals `height_points` tall on screen, its baseline at
/// `at` (screen points) and turned `angle_deg` counter-clockwise about it.
pub(crate) fn drawn_text(
    context: &egui::Context,
    at: Pos2,
    text: String,
    height_points: f64,
    anchor: Anchor,
    angle_deg: f64,
) -> DrawnText {
    let [size, angle, _] = single_precision([
        SheetFont::standard().size_for(height_points),
        -angle_deg.to_radians(),
        0.0,
    ]);
    let galley = context.fonts(|fonts| {
        fonts.layout_no_wrap(text, egui::FontId::proportional(size), Color32::PLACEHOLDER)
    });
    let baseline = galley.rows.first().map_or(galley.rect.height(), |row| {
        row.pos.y + row.row.glyphs.first().map_or(0.0, |glyph| glyph.pos.y)
    });
    let width = galley.rect.width();
    let along = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => -width / 2.0,
        Anchor::End => -width,
    };
    let offset = egui::emath::Rot2::from_angle(angle) * egui::vec2(along, -baseline);
    DrawnText {
        pos: at + offset,
        angle,
        galley,
    }
}
