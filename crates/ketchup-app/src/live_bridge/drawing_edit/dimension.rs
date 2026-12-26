//! `drawing action=dimension`: a client draws a live dimension into an imported drawing
//! as the window's Dimension, Aligned, Angular, Radius, Diameter and Elevation mark tools do
//! (Peťo 2026-12-08, bod 9): the points it measures and where its line, arc or text goes, in
//! document millimetres, on a layer, in the style of the Dimension style window, one Undo
//! step.

use super::*;
use ketchup_model::underlay::angular_dimension::{
    AngularDimension, plan_underlay_angular_dimension,
};
use ketchup_model::underlay::dimension::{LinearDimension, plan_underlay_dimension};
use ketchup_model::underlay::elevation_mark::{ElevationMark, plan_underlay_elevation_mark};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::quick_dimension::{
    dimensioned_points, plan_underlay_dimensions, quick_dimensions,
};
use ketchup_model::underlay::radial_dimension::{
    RadialDimension, RadialKind, plan_underlay_radial_dimension,
};

/// What a dimension measures: the distance along the drawing's X or Y axis, the true
/// distance of its points, the angle at a vertex, the radius or diameter of a circle, or
/// the level of a point over a ±0,000 level in metres.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DimensionKind {
    Horizontal,
    Vertical,
    Aligned,
    Angular,
    Radius,
    Diameter,
    Elevation,
    Quick,
}

/// `drawing_dimension`: for a horizontal, vertical or aligned dimension `points_mm` are the
/// two points it measures and its line goes through `at_mm`; for an angular one they are
/// the vertex and a point on each arm, and its arc goes through `at_mm`, which also picks
/// which of the two angles between the arms it measures; for a radius or diameter they are
/// the centre and a point of the circle, and its text goes along the line through them
/// where `at_mm` lies across it; for an elevation mark they are a point of the ±0,000 level
/// and the level marked, its text over its baseline left or right of the tip as `at_mm` is; a
/// quick one measures the corners, ends and centres of `object_ids` in a chain along X or Y
/// with its line through `at_mm`. `text` replaces the measured value.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionRequest {
    #[serde(default)]
    expected: Option<Stamp>,
    #[serde(default)]
    underlay_id: Option<u64>,
    layer: String,
    kind: DimensionKind,
    #[serde(default)]
    points_mm: Vec<[f64; 2]>,
    #[serde(default)]
    object_ids: Vec<u32>,
    at_mm: [f64; 2],
    #[serde(default)]
    text: String,
}

/// Why a dimension was not drawn.
pub(super) enum DimensionRefusal {
    /// A refusal already recorded, by its code.
    Recorded(&'static str),
    /// Fewer or more points than its kind needs, which is this many.
    Points(usize),
    Edit(UnderlayEditError),
}

impl DimensionRefusal {
    /// The code the client gets, its details recorded.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Recorded(code) => code,
            Self::Points(count) => {
                record_rejection(
                    &rejected("invalid_params"),
                    json!({"points_mm": format!("{count} points")}),
                );
                "invalid_params"
            }
            Self::Edit(error) => edit_failure(error),
        }
    }
}

/// A dimension the request draws, in the millimetres of the drawing's lines.
enum Drawn {
    Linear(LinearDimension),
    Angular(AngularDimension),
    Radial(RadialDimension),
    Elevation(ElevationMark),
    Chain(Vec<LinearDimension>),
}

impl LiveBridge {
    pub(super) fn drawing_dimension(
        &mut self,
        app: &mut KetchupApp,
        request: &DimensionRequest,
        ui_busy: bool,
        cancelled: &AtomicBool,
    ) -> Result<Value, DimensionRefusal> {
        use DimensionRefusal::{Edit, Points, Recorded};
        Self::guard(app, &request.expected).map_err(Recorded)?;
        Self::available(app, ui_busy).map_err(Recorded)?;
        let snapshot = app.document.current();
        let underlay = super::super::underlay_regions::one_underlay(&snapshot, request.underlay_id)
            .map_err(Recorded)?;
        let id = underlay.id;
        let local = |point: &[f64; 2]| underlay.to_local(*point);
        let style = match request.kind {
            // Its text is a level in metres, whatever unit the drawing is dimensioned in.
            DimensionKind::Elevation => app.window.dimension.style(underlay.scale()),
            kind => app.new_dimension_style(underlay, kind == DimensionKind::Angular),
        };
        let at = local(&request.at_mm);
        let text = request.text.clone();
        let lines = app
            .cached_underlay_lines(underlay)
            .ok_or(Recorded("entity_not_found"))?;
        let first = lines.objects().objects.len();
        let drawn = match (request.kind, &request.points_mm[..]) {
            (DimensionKind::Quick, _) => {
                let index = ObjectIndex::new(&lines);
                let mut points = Vec::new();
                for object in &request.object_ids {
                    if index.object(*object).is_none() {
                        return Err(Recorded("entity_not_found"));
                    }
                    points.extend(dimensioned_points(&index, &lines, &underlay.edits, *object));
                }
                let mut chain = quick_dimensions(&points, at, style);
                if chain.is_empty() {
                    record_rejection(
                        &rejected("invalid_params"),
                        json!({"object_ids": "fewer than two points along X or Y"}),
                    );
                    return Err(Recorded("invalid_params"));
                }
                for dimension in &mut chain {
                    dimension.text_override.clone_from(&text);
                }
                Drawn::Chain(chain)
            }
            (DimensionKind::Angular, [vertex, first, second]) => {
                let mut dimension =
                    AngularDimension::new(local(vertex), local(first), local(second), at, style);
                dimension.text_override = text;
                Drawn::Angular(dimension)
            }
            (DimensionKind::Angular, _) => return Err(Points(3)),
            (DimensionKind::Radius | DimensionKind::Diameter, [center, chord]) => {
                let kind = if request.kind == DimensionKind::Radius {
                    RadialKind::Radius
                } else {
                    RadialKind::Diameter
                };
                let mut dimension =
                    RadialDimension::new(kind, local(center), local(chord), at, style);
                dimension.text_override = text;
                Drawn::Radial(dimension)
            }
            (DimensionKind::Elevation, [datum, point]) => {
                let mut mark = ElevationMark::new(local(point), local(datum), 0.0, at, style);
                mark.text_override = text;
                Drawn::Elevation(mark)
            }
            (kind, [first, second]) => {
                let (first, second) = (local(first), local(second));
                let angle = match kind {
                    DimensionKind::Vertical => 90.0,
                    DimensionKind::Aligned => (second[1] - first[1])
                        .atan2(second[0] - first[0])
                        .to_degrees()
                        .rem_euclid(180.0),
                    _ => 0.0,
                };
                let mut dimension = LinearDimension::new(first, second, at, angle, style);
                dimension.text_override = text;
                Drawn::Linear(dimension)
            }
            _ => return Err(Points(2)),
        };
        let (measurement, value) = match &drawn {
            Drawn::Linear(dimension) => (dimension.measurement(), dimension.text()),
            Drawn::Angular(dimension) => (dimension.measurement(), dimension.text()),
            Drawn::Radial(dimension) => (dimension.measurement(), dimension.text()),
            Drawn::Elevation(mark) => (mark.rise_mm(), mark.text()),
            Drawn::Chain(chain) => (
                chain.iter().map(LinearDimension::measurement).sum(),
                (chain.iter().map(LinearDimension::text))
                    .collect::<Vec<_>>()
                    .join(" + "),
            ),
        };
        let count = match &drawn {
            Drawn::Chain(chain) => chain.len(),
            _ => 1,
        };
        Self::require_request_authority(cancelled).map_err(Recorded)?;
        let layer = request.layer.clone();
        let changes = app
            .edit_underlay_drawing(id, FindRegions::Here, |snapshot, _| match drawn {
                Drawn::Linear(dimension) => {
                    plan_underlay_dimension(snapshot, id, &layer, dimension)
                }
                Drawn::Angular(dimension) => {
                    plan_underlay_angular_dimension(snapshot, id, &layer, dimension)
                }
                Drawn::Radial(dimension) => {
                    plan_underlay_radial_dimension(snapshot, id, &layer, dimension)
                }
                Drawn::Elevation(mark) => plan_underlay_elevation_mark(snapshot, id, &layer, mark),
                Drawn::Chain(chain) => plan_underlay_dimensions(snapshot, id, &layer, chain),
            })
            .map_err(Edit)?;
        self.query.invalidate();
        Ok(with_followed(
            json!({
                "object_id": first,
                "object_ids": (first..first + count).collect::<Vec<_>>(),
                "measurement": measurement,
                "text": value,
                "underlay_id": id.0,
                "layer": request.layer,
                "dirty": app.is_dirty(),
            }),
            &changes,
        ))
    }
}
