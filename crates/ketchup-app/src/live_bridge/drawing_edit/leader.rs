//! `drawing action=leader`: a client draws a leader with its text into an imported drawing
//! as the window's Leader tool does (K4, "odkaz s popisom"): the point it points at and its
//! bends, where its text begins, its text and the mark of its tip, in document
//! millimetres, on a layer, sized as the Dimension style window sizes a dimension, one Undo
//! step.

use super::dimension::DimensionRefusal;
use super::*;
use ketchup_model::underlay::leader::{Leader, LeaderMark, plan_underlay_leader};

/// `drawing_leader`: `points_mm` are the point the leader points at and its bends, `at_mm`
/// its last point, where its text begins; `text` its lines, separated by `\n`. `mark`
/// marks its tip, by default as the Dimension style window chooses.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LeaderRequest {
    #[serde(default)]
    expected: Option<Stamp>,
    #[serde(default)]
    underlay_id: Option<u64>,
    layer: String,
    points_mm: Vec<[f64; 2]>,
    at_mm: [f64; 2],
    text: String,
    #[serde(default)]
    mark: Option<LeaderMark>,
}

impl LiveBridge {
    pub(super) fn drawing_leader(
        &mut self,
        app: &mut KetchupApp,
        request: &LeaderRequest,
        ui_busy: bool,
        cancelled: &AtomicBool,
    ) -> Result<Value, DimensionRefusal> {
        use DimensionRefusal::{Edit, Recorded};
        Self::guard(app, &request.expected).map_err(Recorded)?;
        Self::available(app, ui_busy).map_err(Recorded)?;
        let snapshot = app.document.current();
        let underlay = super::super::underlay_regions::one_underlay(&snapshot, request.underlay_id)
            .map_err(Recorded)?;
        let id = underlay.id;
        let style = app.window.dimension.style(underlay.scale());
        let points = (request.points_mm.iter().chain([&request.at_mm]))
            .map(|point| underlay.to_local(*point))
            .collect();
        let mut leader = Leader::new(
            points,
            request.text.clone(),
            style.mark_size_mm,
            style.text_height_mm,
        );
        leader.mark = request.mark.unwrap_or(app.window.dimension.leader_mark);
        let first = app
            .cached_underlay_lines(underlay)
            .ok_or(Recorded("entity_not_found"))?
            .objects()
            .objects
            .len();
        Self::require_request_authority(cancelled).map_err(Recorded)?;
        let layer = request.layer.clone();
        let changes = app
            .edit_underlay_drawing(id, FindRegions::Here, |snapshot, _| {
                plan_underlay_leader(snapshot, id, &layer, leader)
            })
            .map_err(Edit)?;
        self.query.invalidate();
        Ok(with_followed(
            json!({
                "object_id": first,
                "text": request.text,
                "underlay_id": id.0,
                "layer": request.layer,
                "dirty": app.is_dirty(),
            }),
            &changes,
        ))
    }
}
