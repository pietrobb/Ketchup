//! The Offset tool: a new outline at a distance from a drawn one, which stays
//! (review R1223og-PP-9, R1223og-PP-15).
use super::profile_extrusion::placed_direction;
use crate::app::new_outline::NewOutline;
use crate::*;
use ketchup_model::profile_offset::{ProfileOffsetRefusal, offset_profile};

/// The outline to offset, as the document has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OffsetSource {
    document_id: DocumentId,
    revision: u64,
    path: InstancePath,
    segments: Vec<ProfileSegment>,
    /// Where the outline stands in the model, and in its group.
    world: Transform,
    transform: Transform,
    parent: Option<GroupId>,
}

/// The outline the tool draws when it is confirmed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlanarOffsetPreview {
    pub(crate) source: OffsetSource,
    distance_mm: f64,
    segments: Vec<ProfileSegment>,
}

/// Why Offset draws no outline.
enum OffsetRefusal {
    ZeroDistance,
    /// A group stretches the outline, so one distance is not the same all round.
    Stretched,
    Outline(ProfileOffsetRefusal),
}

impl OffsetRefusal {
    fn text(&self, catalog: &LocaleCatalog) -> String {
        let key = match self {
            Self::ZeroDistance => "digest-planar-offset-zero",
            Self::Stretched => "digest-planar-offset-stretched",
            Self::Outline(ProfileOffsetRefusal::NotAnOutline) => "digest-shape-no-area",
            Self::Outline(ProfileOffsetRefusal::Collapses) => "digest-planar-offset-collapses",
            Self::Outline(ProfileOffsetRefusal::Splits) => "digest-planar-offset-splits",
            Self::Outline(ProfileOffsetRefusal::CurvedCorner) => "digest-planar-offset-curved",
            Self::Outline(ProfileOffsetRefusal::TooManySides) => {
                let most = limits::PLANAR_PROFILE_SEGMENTS.to_string();
                return catalog.format(
                    "digest-planar-offset-too-many",
                    &BTreeMap::from([("count", most)]),
                );
            }
        };
        catalog.text(key)
    }
}

impl OffsetSource {
    /// The plane of the outline in the model and the scale it stands at there, `None` when
    /// it is stretched more along one direction than along another.
    fn plane(&self) -> Option<(WorkplaneFrame, f64)> {
        let (x, scale) = placed_direction(self.world, [1.0, 0.0, 0.0])?;
        let (y, other) = placed_direction(self.world, [0.0, 1.0, 0.0])?;
        let even = (scale - other).abs() <= ROUNDING * scale && dot(x, y).abs() <= ROUNDING;
        let frame = WorkplaneFrame {
            origin_mm: self.world.transform_point([0.0; 3]),
            x_axis: x.into(),
            y_axis: y.into(),
            normal: cross(x, y).into(),
        };
        even.then_some((frame, scale))
    }

    fn offset(&self, distance_mm: f64) -> Result<Vec<ProfileSegment>, OffsetRefusal> {
        if distance_mm.abs() <= APPROXIMATION {
            return Err(OffsetRefusal::ZeroDistance);
        }
        let (_, scale) = self.plane().ok_or(OffsetRefusal::Stretched)?;
        offset_profile(&self.segments, distance_mm / scale).map_err(OffsetRefusal::Outline)
    }
}

/// The corners of `segments`, curves in steps.
fn traced(segments: &[ProfileSegment]) -> Option<Vec<[f64; 2]>> {
    let lines = segments
        .iter()
        .map(|segment| profile_segment_polyline(segment, PROFILE_CURVE_STEPS));
    Some(lines.collect::<Option<Vec<_>>>()?.concat())
}

impl KetchupApp {
    pub(crate) fn planar_offset_source(&self) -> Option<OffsetSource> {
        let selection = self.selected_outline_face()?;
        if !selection.instance_path.is_root() || (self.profile_unavailable_key()).is_some() {
            return None;
        }
        let snapshot = self.document.current();
        let (segments, _) = profile_source::drawn_outline(&snapshot, selection.definition_id)?;
        let occurrence = snapshot.occurrence(selection.instance_path.root_occurrence())?;
        Some(OffsetSource {
            document_id: snapshot.document_id(),
            revision: snapshot.revision_id(),
            segments: segments.to_vec(),
            world: snapshot.world_transform_for_occurrence(occurrence.id())?,
            transform: occurrence.transform(),
            parent: occurrence.parent(),
            path: selection.instance_path,
        })
    }

    /// How far the pointer is from the selected profile's outline in the
    /// profile's plane: negative inside, positive outside.
    pub(crate) fn planar_offset_distance_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<f64> {
        let source = self.planar_offset_source()?;
        let (frame, scale) = source.plane()?;
        let hit = crate::drawing_plane::local_point(
            frame,
            self.screen_to_workplane(pointer, rect, frame)?,
        );
        signed_outline_distance(&traced(&source.segments)?, [hit.x / scale, hit.y / scale])
            .map(|distance| distance * scale)
    }

    /// The offset the Offset tool applies: the typed distance, else the one the
    /// pointer asks for, rounded as it is shown.
    fn planar_offset_request(&self) -> Option<f64> {
        if self.value_box.input.trim().is_empty() {
            let shown = format_height(self.gesture.planar_offset_mm?);
            return parse_distance_mm(&shown, self.window.decimal);
        }
        parse_distance_mm(&self.value_box.input, self.window.decimal)
    }

    /// Draws the outline at the typed distance, else through the clicked point.
    pub(crate) fn click_planar_offset(&mut self, pointer: Pos2, rect: Rect) {
        if self.value_box.input.trim().is_empty() {
            self.gesture.planar_offset_mm = self.planar_offset_distance_at_screen(pointer, rect);
        }
        if self.refresh_planar_offset_preview() {
            self.confirm_planar_offset_preview();
        }
    }

    pub(crate) fn refresh_planar_offset_preview(&mut self) -> bool {
        self.tool_preview.close::<PlanarOffsetPreview>();
        let Some(source) = self.planar_offset_source() else {
            return false;
        };
        let distance_mm = self.planar_offset_request().unwrap_or(0.0);
        let segments = match source.offset(distance_mm) {
            Ok(segments) => segments,
            Err(refusal) => {
                self.digest = refusal.text(&self.catalog);
                return false;
            }
        };
        self.tool_preview.open(PlanarOffsetPreview {
            source,
            distance_mm,
            segments,
        });
        self.status_key = "status-planar-offset-preview";
        self.digest = self.catalog.format(
            "digest-planar-offset-live",
            &BTreeMap::from([("distance", format_height(distance_mm))]),
        );
        true
    }

    /// The distance of the offset shown, for tests.
    #[must_use]
    pub fn planar_offset_preview_mm(&self) -> Option<f64> {
        let preview = self.tool_preview.get::<PlanarOffsetPreview>()?;
        (self.planar_offset_preview_is_current()).then_some(preview.distance_mm)
    }

    /// Whether the outline shown is still the one asked for.
    #[must_use]
    pub fn planar_offset_preview_is_current(&self) -> bool {
        (self.tool_preview.get::<PlanarOffsetPreview>()).is_some_and(|preview| {
            self.planar_offset_request() == Some(preview.distance_mm)
                && self.planar_offset_source().as_ref() == Some(&preview.source)
        })
    }

    /// The outline shown, in the model.
    pub(crate) fn planar_offset_preview_outline(&self) -> Option<Vec<Vec3>> {
        let preview = self.tool_preview.get::<PlanarOffsetPreview>()?;
        let world = preview.source.world;
        let place = |[x, y]: [f64; 2]| Vec3::from(world.transform_point([x, y, 0.0]));
        Some(traced(&preview.segments)?.into_iter().map(place).collect())
    }

    pub(crate) fn paint_planar_offset_preview(&self, painter: &egui::Painter, rect: Rect) {
        let Some(outline) = self.planar_offset_preview_outline() else {
            return;
        };
        let points = (outline.into_iter())
            .map(|point| self.project(point, rect))
            .collect();
        let stroke = Stroke::new(2.0_f32, Color32::from_rgb(255, 199, 68));
        painter.add(egui::Shape::line(points, stroke));
    }

    pub(crate) fn confirm_planar_offset_preview(&mut self) -> bool {
        let current = self.planar_offset_preview_is_current();
        let taken = self.tool_preview.remove::<PlanarOffsetPreview>();
        let Some(preview) = taken.filter(|_| current) else {
            self.status_key = "error-preview-stale";
            return false;
        };
        let outline = NewOutline {
            segments: preview.segments,
            closed: true,
            transform: preview.source.transform,
            parent: preview.source.parent,
            default_name_key: "model-default-offset",
            profile_name_key: "model-planar-offset-feature",
        };
        if !self.add_outline(outline, Vec::new()) {
            return false;
        }
        self.active_tool = ActiveTool::Select;
        self.value_box.input.clear();
        self.status_key = "status-ready";
        self.digest = self.catalog.format(
            "digest-planar-offset-committed",
            &BTreeMap::from([("distance", format_height(preview.distance_mm))]),
        );
        true
    }
}
