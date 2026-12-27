//! Construction guides set out with the Measure tool (R1223og-SN-G2): dragged from a straight
//! edge it leaves a guide parallel to it, from a corner a guide point. A distance typed while
//! dragging or after letting go sets it exactly; typed after the guide is placed it corrects
//! that guide in the same Undo step. Two clicks only measure.
use crate::*;
use ketchup_model::document::{DocumentId, TipReplacementParent};
use ketchup_model::guide::{Guide, MAX_GUIDES};
use ketchup_model::tolerance::MAX_COORDINATE_MM;

/// What the first measured point is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum GuideFrom {
    /// A straight edge along this unit vector.
    Edge(Vec3),
    /// A curved edge, no guide runs along.
    Curve,
    /// A corner, a crossing or a centre.
    Point,
}

impl GuideFrom {
    /// The point the guide's distance to `cursor` is measured from: `start`, on an edge the
    /// point of its line nearest to `cursor`.
    pub(crate) fn foot(self, start: Vec3, cursor: Vec3) -> Vec3 {
        match self {
            Self::Edge(along) => start + along * dot(cursor - start, along),
            Self::Curve | Self::Point => start,
        }
    }
}

/// The side of its start a guide is set out to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GuideWay {
    from: GuideFrom,
    foot: Vec3,
    unit: Vec3,
}

impl GuideWay {
    /// The way from `start` to `cursor` with its length, `None` when it has none.
    fn to(from: GuideFrom, start: Vec3, cursor: Vec3) -> Option<(Self, f64)> {
        let foot = from.foot(start, cursor);
        let distance = length(cursor - foot);
        (distance > limits::MIN_LENGTH_MM).then(|| {
            let unit = (cursor - foot) * (1.0 / distance);
            (Self { from, foot, unit }, distance)
        })
    }

    /// The guide `distance` this way, a negative one the other way.
    fn guide(&self, distance: f64) -> Result<Guide, GuideRefusal> {
        if distance.abs() <= limits::MIN_LENGTH_MM {
            return Err(GuideRefusal::NoDistance);
        }
        let at = self.foot + self.unit * distance;
        if (at.to_array().iter()).any(|value| value.abs() > MAX_COORDINATE_MM) {
            return Err(GuideRefusal::TooFar);
        }
        match self.from {
            GuideFrom::Edge(along) => {
                Guide::line(at.to_array(), along.to_array()).ok_or(GuideRefusal::NoWay)
            }
            GuideFrom::Point => Ok(Guide::Point {
                at_mm: at.to_array(),
            }),
            GuideFrom::Curve => Err(GuideRefusal::Curved),
        }
    }
}

/// The guide just placed, while no later edit followed it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedGuide {
    way: GuideWay,
    guide: Guide,
    source: (DocumentId, u64),
}

/// Why no guide is placed.
#[derive(Clone, Debug, PartialEq)]
enum GuideRefusal {
    Curved,
    NoDistance,
    NoWay,
    NeedsStart,
    NoLength(String),
    TooFar,
    AlreadyThere,
    TooMany,
}

impl KetchupApp {
    /// What a press at `pointer` starts a guide from: `None` on a face or in the air.
    pub(crate) fn guide_from(&self, pointer: Pos2, rect: Rect) -> Option<GuideFrom> {
        let snap = self.scene_snap_at_screen(pointer, rect, 8.0, None)?;
        match snap.kind {
            SnapKind::Edge | SnapKind::Midpoint => {
                let straight = self.segment_at(&snap, rect).and_then(|[from, to]| {
                    let long = length(to - from);
                    (long > limits::MIN_LENGTH_MM).then(|| (to - from) * (1.0 / long))
                });
                Some(straight.map_or(GuideFrom::Curve, GuideFrom::Edge))
            }
            SnapKind::Endpoint | SnapKind::Intersection | SnapKind::Center => {
                Some(GuideFrom::Point)
            }
            SnapKind::Tangent => Some(GuideFrom::Curve),
            SnapKind::Face => None,
        }
    }

    /// The button that placed the first point is let go of. A drag from an edge or a corner
    /// leaves its guide, unless a distance is being typed for it; a click, and a drag from
    /// anywhere else, measures on.
    pub(crate) fn let_go_of_measure(&mut self, dragged: bool) {
        let measure = &self.gesture.measure;
        let (Some(from), Some(start), Some(cursor), None) =
            (measure.from, measure.start, measure.cursor, measure.end)
        else {
            return;
        };
        if !dragged || measure.typing || length(cursor - start) <= limits::MIN_LENGTH_MM {
            return;
        }
        let placed = if from == GuideFrom::Curve {
            Err(GuideRefusal::Curved)
        } else {
            (GuideWay::to(from, start, cursor).ok_or(GuideRefusal::NoDistance))
                .and_then(|(way, distance)| self.place_guide(way, distance))
        };
        if let Err(refusal) = placed {
            self.refuse_guide(&refusal);
        }
    }

    /// The typed distance: of the guide being set out, else of the one just placed.
    pub(crate) fn apply_typed_guide(&mut self) -> bool {
        match self.typed_guide() {
            Ok(()) => true,
            Err(refusal) => {
                self.refuse_guide(&refusal);
                false
            }
        }
    }

    fn typed_guide(&mut self) -> Result<(), GuideRefusal> {
        let distance = parse_distance_mm(&self.value_box.input, self.window.decimal)
            .ok_or_else(|| GuideRefusal::NoLength(self.value_box.input.trim().to_owned()))?;
        if let Some(way) = self.guide_way() {
            let (way, at_pointer) = way?;
            // Confirmed as it is, a reading that is not taken square to the edge gives the
            // guide through the point it was read at.
            let measure = &self.gesture.measure;
            let untouched =
                !measure.typing && !measure.dragging && self.value_box.input == measure.reading;
            return self.place_guide(way, if untouched { at_pointer } else { distance });
        }
        let source = self.guide_source();
        let placed = (self.gesture.measure.placed)
            .filter(|placed| placed.source == source)
            .ok_or(GuideRefusal::NeedsStart)?;
        let parent = (self.document.tip_replacement_parent()).map_err(|error| {
            ketchup_rejection::log!("the guide placed last cannot be corrected: {error}");
            GuideRefusal::NeedsStart
        })?;
        self.correct_guide(&parent, placed, distance)
    }

    /// The document and revision a guide is placed in.
    fn guide_source(&self) -> (DocumentId, u64) {
        let snapshot = self.document.current();
        (snapshot.document_id(), snapshot.revision_id())
    }

    /// The way of the guide being set out, with its length to the pointer; `None` when no
    /// measurement is open.
    fn guide_way(&self) -> Option<Result<(GuideWay, f64), GuideRefusal>> {
        let start = self.measure_anchor()?;
        let measure = &self.gesture.measure;
        Some(match measure.from {
            None => Err(GuideRefusal::NeedsStart),
            Some(GuideFrom::Curve) => Err(GuideRefusal::Curved),
            Some(from) => (measure.cursor)
                .and_then(|cursor| GuideWay::to(from, start, cursor))
                .ok_or(GuideRefusal::NoWay),
        })
    }

    fn place_guide(&mut self, way: GuideWay, distance: f64) -> Result<(), GuideRefusal> {
        let guide = way.guide(distance)?;
        let mut guides = self.document.current().guides().to_vec();
        if guides.iter().any(|other| other.same_place(&guide)) {
            self.view.set(ViewFlag::Guides, true);
            return Err(GuideRefusal::AlreadyThere);
        }
        if guides.len() >= MAX_GUIDES {
            return Err(GuideRefusal::TooMany);
        }
        guides.push(guide);
        // A refusal of the document is in the status line.
        if self.commit_batch(&CommandBatch::new(vec![CanonicalCommand::SetGuides {
            guides,
        }])) {
            self.guide_is_placed(way, guide, distance);
        }
        Ok(())
    }

    /// Puts the guide `placed` last `distance` from its start, in the step that placed it.
    fn correct_guide(
        &mut self,
        parent: &TipReplacementParent,
        placed: PlacedGuide,
        distance: f64,
    ) -> Result<(), GuideRefusal> {
        let guide = placed.way.guide(distance)?;
        if !guide.same_place(&placed.guide) {
            let mut guides = parent.snapshot().guides().to_vec();
            if guides.iter().any(|other| other.same_place(&guide)) {
                return Err(GuideRefusal::AlreadyThere);
            }
            guides.push(guide);
            let batch = CommandBatch::new(vec![CanonicalCommand::SetGuides { guides }]);
            let corrected = self.commit_transform_correction(parent, batch);
            if self.refused(corrected).is_none() {
                return Ok(());
            }
        }
        self.guide_is_placed(placed.way, guide, distance);
        Ok(())
    }

    /// Ends the measurement the guide came from; a value typed next corrects the guide, to the
    /// side it is on.
    fn guide_is_placed(&mut self, way: GuideWay, guide: Guide, distance: f64) {
        self.clear_measurement();
        self.gesture.measure.placed = Some(PlacedGuide {
            way: GuideWay {
                unit: way.unit * distance.signum(),
                ..way
            },
            guide,
            source: self.guide_source(),
        });
        self.view.set(ViewFlag::Guides, true);
        self.status_key = "status-measure-first-point";
        self.value_box.input = format_height(distance.abs());
        self.digest = self.catalog.format(
            match guide {
                Guide::Line { .. } => "digest-guide-placed",
                Guide::Point { .. } => "digest-guide-point-placed",
            },
            &BTreeMap::from([("distance", format_height(distance.abs()))]),
        );
    }

    fn refuse_guide(&mut self, refusal: &GuideRefusal) {
        let with = |key: &str, name, value: String| {
            self.catalog.format(key, &BTreeMap::from([(name, value)]))
        };
        self.digest = match refusal {
            GuideRefusal::Curved => self.catalog.text("digest-guide-curved-edge"),
            GuideRefusal::NoDistance => self.catalog.text("digest-guide-no-distance"),
            GuideRefusal::NoWay => self.catalog.text("digest-guide-no-way"),
            GuideRefusal::NeedsStart => self.catalog.text("digest-guide-needs-start"),
            GuideRefusal::NoLength(typed) => {
                with("digest-guide-invalid-distance", "text", typed.clone())
            }
            GuideRefusal::TooFar => with(
                "digest-guide-too-far",
                "limit",
                MAX_COORDINATE_MM.to_string(),
            ),
            GuideRefusal::AlreadyThere => self.catalog.text("digest-guide-already-there"),
            GuideRefusal::TooMany => {
                with("digest-guides-too-many", "limit", MAX_GUIDES.to_string())
            }
        };
    }

    /// The guide letting go now, or confirming the typed distance, would leave.
    fn guide_being_drawn(&self) -> Option<Guide> {
        let measure = &self.gesture.measure;
        if !(measure.dragging || measure.typing) {
            return None;
        }
        let (way, distance) = GuideWay::to(measure.from?, self.measure_anchor()?, measure.cursor?)?;
        let typed = (measure.typing)
            .then(|| parse_distance_mm(&self.value_box.input, self.window.decimal))
            .flatten();
        way.guide(typed.unwrap_or(distance)).ok()
    }

    pub(crate) fn paint_guide_being_drawn(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        color: Color32,
    ) {
        if let Some(guide) = self.guide_being_drawn() {
            self.paint_guide(painter, rect, &guide, color);
        }
    }
}
