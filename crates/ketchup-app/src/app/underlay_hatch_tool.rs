//! Tools > Hatch into drawing (Peťo 2026-12-08, bod 11): a click inside a closed area of
//! the drawing being drawn into hatches it, holes and all, on the layer drawn on, in the
//! pattern, scale and angle last applied on a Hatch card (ANSI31 until one is), one Undo
//! step.

use super::underlay_draw::UnderlayDrawTarget;
use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_hatch_card::HatchStyle;
use crate::live_bridge::underlay_regions::{NearError, region_near};
use crate::*;
use ketchup_model::tolerance::same_coordinate_mm;
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::regions::MAX_REGION_SEGMENTS;
use ketchup_model::underlay::rehatch::{Hatch, plan_underlay_hatch_drawing};

/// A click of the Hatch tool: the point in the plane of the drawing, the model's shape
/// under the pointer, and the revision of the document it waits on while the closed areas
/// of the drawing are being found; a click that waits is let go when the document changes.
pub(crate) struct HatchClick {
    revision_id: u64,
    point: Vec3,
    model_shape: Option<DefinitionId>,
}

impl KetchupApp {
    /// The Hatch tool taken up: it hatches the drawing being drawn into, or starts drawing
    /// into the selected one, and has its closed areas found off the UI thread meanwhile.
    pub(crate) fn begin_underlay_hatch(&mut self) {
        if self.underlay_draw_target().is_none() && !self.start_underlay_draw() {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            return;
        }
        self.search_underlay_regions_ahead();
        self.status_key = "status-underlay-hatch";
    }

    /// What the Hatch tool draws in now.
    pub(crate) fn underlay_hatch_style(&self) -> HatchStyle {
        self.window
            .styles
            .hatch_style
            .clone()
            .unwrap_or_else(|| HatchStyle {
                pattern: standard_patterns().into_iter().next(),
                scale: 1.0,
                angle_deg: 0.0,
            })
    }

    /// A click of the Hatch tool at `pointer`.
    pub(crate) fn click_underlay_hatch_at(&mut self, pointer: Pos2, rect: Rect) {
        let Some(target) = self.underlay_draw_target() else {
            return;
        };
        let Some(height) = (self.document.current().underlay(target.underlay))
            .and_then(|underlay| underlay.plan_height())
        else {
            return;
        };
        let Some(point) = self.screen_to_plane(pointer, rect, height) else {
            return;
        };
        let click = HatchClick {
            revision_id: self.document.current().revision_id(),
            point,
            model_shape: (self.pick_result_at_screen(pointer, rect, 4.0))
                .map(|pick| pick.primary.reference.definition_id),
        };
        self.hatch_or_await(click);
    }

    /// Hatches where `click` was made, or, while the closed areas of the drawing are still
    /// being found, keeps it to hatch on the frame they are (Peťo #16428 k44473, bod 11: a
    /// click right after a shape was drawn into the drawing was lost).
    fn hatch_or_await(&mut self, mut click: HatchClick) {
        if !self.underlay_regions_ready() {
            self.digest = self.catalog.text("digest-underlay-hatch-searching");
            click.revision_id = self.document.current().revision_id();
            self.solid_tools.hatch_clicks_await_regions.push(click);
            return;
        }
        let Some(target) = self.underlay_draw_target() else {
            return;
        };
        let point = click.point;
        let missed = !self.click_underlay_hatch([point.x, point.y])
            && self.digest == self.catalog.text("digest-underlay-hatch-no-area");
        // Peťo 2026-12-11, bod 11: an area he drew with the model's tools, flat on the
        // drawing, is hatched in the drawing with its outline drawn there too.
        if missed
            && let Some(definition) = click.model_shape
            && !self.hatch_model_area(target, definition, point, point.z)
        {
            self.digest = self.catalog.text("digest-underlay-hatch-model-shape");
        }
    }

    /// Hatches the clicks that waited, on the frame the closed areas are found; whether
    /// any still waits.
    pub(crate) fn poll_hatch_clicks(&mut self) -> bool {
        if self.solid_tools.hatch_clicks_await_regions.is_empty() {
            return false;
        }
        if self.active_tool != ActiveTool::UnderlayHatch {
            self.solid_tools.hatch_clicks_await_regions.clear();
            return false;
        }
        let revision = self.document.current().revision_id();
        if (self.solid_tools.hatch_clicks_await_regions.iter())
            .any(|click| click.revision_id != revision)
        {
            self.solid_tools.hatch_clicks_await_regions.clear();
            self.digest = self.catalog.text("digest-underlay-hatch-click-changed");
            return false;
        }
        if !self.underlay_regions_ready() {
            return true;
        }
        for click in std::mem::take(&mut self.solid_tools.hatch_clicks_await_regions) {
            self.hatch_or_await(click);
        }
        !self.solid_tools.hatch_clicks_await_regions.is_empty()
    }

    /// Hatches into the drawing, outline and all, the smallest closed flat shape of the
    /// model's `definition` holding `point` and lying at the drawing's `height`.
    fn hatch_model_area(
        &mut self,
        target: UnderlayDrawTarget,
        definition: DefinitionId,
        point: Vec3,
        height: f64,
    ) -> bool {
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(target.underlay) else {
            return false;
        };
        let ring = (snapshot.occurrences())
            .filter(|occurrence| occurrence.definition_id() == definition)
            .filter_map(|occurrence| {
                let world = snapshot.world_transform_for_occurrence(occurrence.id())?;
                let local = flat_outline(&snapshot, definition)?;
                let ring = local
                    .into_iter()
                    .map(|corner| world.transform_point(corner))
                    .map(|[x, y, z]| same_coordinate_mm(z, height).then_some([x, y]))
                    .collect::<Option<Vec<_>>>()?;
                let area = signed_area(&ring);
                (area.abs() > 0.0 && holds(&ring, [point.x, point.y])).then_some((area, ring))
            })
            .min_by(|(left, _), (right, _)| left.abs().total_cmp(&right.abs()));
        let Some((area, mut ring)) = ring else {
            return false;
        };
        if area < 0.0 {
            ring.reverse();
        }
        let style = self.underlay_hatch_style();
        let hatch = Hatch {
            rings_mm: vec![ring.into_iter().map(|p| underlay.to_local(p)).collect()],
            pattern: style.pattern,
            scale: style.scale,
            angle_deg: style.angle_deg,
            origin_mm: [0.0; 2],
        };
        self.draw_underlay_hatch(target, hatch, true)
    }

    /// Hatches the innermost closed area of the drawing drawn into around the document point
    /// `point_mm`, the closed figures inside it left as islands, as AutoCAD's pick point
    /// does (Peťo #16428 k44487: a rectangle drawn inside an area bounded on another layer
    /// hatched that whole area); its closed areas found. Says what was drawn or why not.
    fn click_underlay_hatch(&mut self, point_mm: [f64; 2]) -> bool {
        let Some(target) = self.underlay_draw_target() else {
            return false;
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(target.underlay) else {
            return false;
        };
        let Some(lines) = self.cached_underlay_lines(underlay) else {
            return false;
        };
        let found = region_near(&snapshot, underlay, &lines, point_mm, MAX_REGION_SEGMENTS);
        let region = match found {
            Ok(Some(region)) => region,
            Ok(None) => {
                self.digest = self.catalog.text("digest-underlay-hatch-no-area");
                return false;
            }
            Err(NearError::TooManyLines { count, limit }) => {
                self.digest = self.catalog.format(
                    "digest-underlay-hatch-too-many-lines",
                    &BTreeMap::from([("count", count.to_string()), ("limit", limit.to_string())]),
                );
                return false;
            }
            Err(NearError::Refused(code)) => {
                let refusal = super::underlay_extrude::AreaRefusal::taken(code);
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", refusal.to_string())]),
                );
                return false;
            }
        };
        let rings_mm = std::iter::once(region.outline)
            .chain(region.holes)
            .collect();
        let style = self.underlay_hatch_style();
        let hatch = Hatch {
            rings_mm,
            pattern: style.pattern,
            scale: style.scale,
            angle_deg: style.angle_deg,
            origin_mm: [0.0; 2],
        };
        self.draw_underlay_hatch(target, hatch, false)
    }

    /// Draws `hatch`, `outlined` with its rings as closed polylines too.
    fn draw_underlay_hatch(
        &mut self,
        target: UnderlayDrawTarget,
        hatch: Hatch,
        outlined: bool,
    ) -> bool {
        let given = hatch.clone();
        let layer = target.layer.clone();
        let result = self.edit_underlay_drawing(
            target.underlay,
            FindRegions::OffUiThread,
            |snapshot, lines| {
                plan_underlay_hatch_drawing(
                    snapshot,
                    target.underlay,
                    lines,
                    &layer,
                    given,
                    outlined,
                )
            },
        );
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_hatch(target, hatch, outlined);
                });
                true
            }
            Ok(changes) => {
                let key = if outlined {
                    "digest-underlay-hatch-model-outline"
                } else {
                    "digest-underlay-drawn"
                };
                self.digest = self.catalog.format(
                    key,
                    &BTreeMap::from([
                        ("kind", "HATCH".to_owned()),
                        ("layer", target.layer.clone()),
                    ]),
                ) + &self.hidden_layer_note(target.underlay, &target.layer)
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
}

/// The corners, in its own space, of the closed profile that is all of `definition`, a
/// flat shape with no body; none for any other part.
fn flat_outline(snapshot: &Snapshot, definition: DefinitionId) -> Option<Vec<[f64; 3]>> {
    let features = snapshot.definition(definition)?.feature_ids();
    let mut profiles = features.iter().filter_map(|id| snapshot.feature(*id));
    if profiles
        .clone()
        .any(|feature| feature.kind().produces_body())
    {
        return None;
    }
    profiles.find_map(|feature| {
        crate::renderer::canonical_profile_feature_mesh(snapshot, feature.id())
            .map(|(corners, _)| corners)
            .or_else(|| {
                let corners = feature.kind().polygon_points()?;
                Some(corners.into_iter().map(|[x, y]| [x, y, 0.0]).collect())
            })
    })
}

/// The area of `ring`, positive counterclockwise.
fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let pairs = ring.iter().zip(ring.iter().cycle().skip(1));
    pairs.map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
}

/// Whether `point` lies inside `ring`, by the crossings of a ray from it.
fn holds(ring: &[[f64; 2]], point: [f64; 2]) -> bool {
    let pairs = ring.iter().zip(ring.iter().cycle().skip(1));
    pairs
        .filter(|(a, b)| {
            (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < a[0] + (point[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        })
        .count()
        % 2
        == 1
}
