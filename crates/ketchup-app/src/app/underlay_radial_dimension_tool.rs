//! The Radius and Diameter dimension tools on a drawing (Peťo 2026-12-08, bod 9), as
//! AutoCAD's DIMRADIUS and DIMDIAMETER: a click on a circle or arc of the drawing drawn
//! into, then a click where the text goes draws its radius or diameter there, its line from
//! the centre (or across the circle) toward the text, on the layer drawn into, in the style
//! of the Dimension style window, one Undo step.

use crate::app::underlay_draw::UnderlayDrawTarget;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_geometry::linalg::circumcenter;
use ketchup_model::tolerance::{
    UNDERLAY_ARC_OFF_CIRCLE, UNDERLAY_ARC_OFF_CIRCLE_MAX_MM, UNDERLAY_ARC_OFF_CIRCLE_MM,
};
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::radial_dimension::{
    RadialDimension, RadialKind, plan_underlay_radial_dimension,
};

/// The centre and radius of the circle all of `points` lie on, as drawn, three of them
/// spread along it giving it; none for fewer than three or points off one circle.
fn circle_through(points: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    let count = points.len();
    if count < 3 {
        return None;
    }
    let [a, b, c] = [points[0], points[count / 3], points[2 * count / 3]];
    // Taken from `a`, so coordinates far from the origin keep their digits.
    let local = |p: [f64; 2]| [p[0] - a[0], p[1] - a[1], 0.0];
    let [x, y, _] = circumcenter(local(a), local(b), local(c))?;
    let center = [a[0] + x, a[1] + y];
    let radius = x.hypot(y);
    let on = |p: &[f64; 2]| ((p[0] - center[0]).hypot(p[1] - center[1]) - radius).abs();
    // As far off as the import lets a corner of an arc it drew lie (underlay_arcs.rs).
    let off = (UNDERLAY_ARC_OFF_CIRCLE * radius).min(UNDERLAY_ARC_OFF_CIRCLE_MAX_MM)
        + UNDERLAY_ARC_OFF_CIRCLE_MM;
    (points.iter().all(|p| on(p) <= off)).then_some((center, radius))
}

impl ActiveTool {
    /// What the Radius or Diameter dimension tool measures; none for another tool.
    pub(crate) const fn radial_kind(self) -> Option<RadialKind> {
        match self {
            Self::UnderlayRadiusDimension => Some(RadialKind::Radius),
            Self::UnderlayDiameterDimension => Some(RadialKind::Diameter),
            _ => None,
        }
    }
}

impl KetchupApp {
    /// The circle or arc of a shown drawing nearest `pointer`, past lines nearer to it such
    /// as a dimension already on the circle: its drawing, centre and radius in the
    /// millimetres of its lines.
    fn underlay_circle_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(UnderlayId, [f64; 2], f64)> {
        let mut near: Vec<_> = self
            .underlay_snaps_at_screen(pointer, rect, 8.0)
            .into_iter()
            .filter_map(|(reference, _, point)| match reference.element {
                ElementId::Underlay { underlay, segment } => Some((
                    self.project(point, rect).distance(pointer),
                    underlay,
                    segment,
                )),
                _ => None,
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let snapshot = self.document.current();
        near.into_iter().find_map(|(_, underlay, segment)| {
            // A segment number past usize is no segment of the lines.
            let segment = usize::try_from(segment).unwrap_or(usize::MAX);
            let index = self.underlay_snap_index(snapshot.underlay(underlay)?)?;
            let piece = index.piece(segment)?;
            let (center, radius) = circle_through(&piece.points_mm)?;
            Some((underlay, center, radius))
        })
    }

    /// One click of the Radius or Diameter dimension tool at `pointer`: the first on a
    /// circle or arc of the drawing drawn into picks it, the next places the text and
    /// draws the dimension.
    pub(crate) fn click_underlay_radial_dimension(&mut self, pointer: Pos2, rect: Rect) {
        if self.gesture.underlay_circle.is_none() {
            let target = self.underlay_draw_target().map(|target| target.underlay);
            match self.underlay_circle_at_screen(pointer, rect) {
                Some((underlay, center, radius)) if Some(underlay) == target => {
                    self.gesture.underlay_circle = Some((center, radius));
                    self.status_key = "status-underlay-radial-text";
                }
                _ => {
                    self.digest = self.catalog.text("digest-underlay-radial-circle-required");
                }
            }
            return;
        }
        let Some(point) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        let Some((target, dimension)) = self.underlay_radial_dimension_toward(point) else {
            return;
        };
        self.gesture.underlay_circle = None;
        self.status_key = "status-underlay-radial-circle";
        self.draw_underlay_radial_dimension(target.underlay, target.layer, dimension);
    }

    /// The dimension of the circle picked with its text at `point`, in the drawing drawn
    /// into: its line from the centre toward `point`; none before a circle is picked or
    /// with `point` on its centre.
    fn underlay_radial_dimension_toward(
        &self,
        point: Vec3,
    ) -> Option<(UnderlayDrawTarget, RadialDimension)> {
        let kind = self.active_tool.radial_kind()?;
        let (center, radius) = self.gesture.underlay_circle?;
        let target = self.underlay_draw_target()?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let text = underlay.to_local([point.x, point.y]);
        let [x, y] = [text[0] - center[0], text[1] - center[1]];
        let distance = x.hypot(y);
        if distance <= f64::EPSILON * radius.max(1.0) {
            return None;
        }
        let chord = [
            center[0] + x * radius / distance,
            center[1] + y * radius / distance,
        ];
        let style = self.new_dimension_style(underlay, false);
        let dimension = RadialDimension::new(kind, center, chord, text, style);
        dimension.is_valid().then_some((target, dimension))
    }

    fn draw_underlay_radial_dimension(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        dimension: RadialDimension,
    ) -> bool {
        let value = dimension.text();
        let drawn = {
            let (layer, dimension) = (layer.clone(), dimension.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_radial_dimension(snapshot, underlay, &layer, dimension)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_radial_dimension(underlay, layer, dimension);
                });
                true
            }
            Ok(changes) => {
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

    /// While the Radius or Diameter dimension tool has its circle, the dimension the next
    /// click at `pointer` would draw, in green.
    pub(crate) fn paint_underlay_radial_dimension_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pointer: Pos2,
    ) {
        let Some(cursor) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        if let Some((target, dimension)) = self.underlay_radial_dimension_toward(cursor) {
            let painter = painter.with_clip_rect(rect);
            self.paint_dimension_drawing(&painter, rect, target.underlay, &dimension.drawing());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::circle_through;

    #[test]
    fn three_points_spread_along_a_circle_give_it_and_a_point_off_it_none() {
        let on = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            [1000.0 + 40.0 * cos, 2000.0 + 40.0 * sin]
        };
        let arc: Vec<_> = (0..=9).map(|step| on(f64::from(step) * 10.0)).collect();
        let (center, radius) = circle_through(&arc).unwrap();
        assert!((center[0] - 1000.0).abs() < 1e-9 && (center[1] - 2000.0).abs() < 1e-9);
        assert!((radius - 40.0).abs() < 1e-9);
        let mut bent = arc.clone();
        bent[1] = [bent[1][0] + 1.0, bent[1][1]];
        assert_eq!(circle_through(&bent), None);
        assert_eq!(circle_through(&arc[..2]), None);
        assert_eq!(circle_through(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]), None);
    }
}
