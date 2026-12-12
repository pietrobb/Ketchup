//! Leaders of a drawing as live objects (Peťo Brieda 2026-12-08, K4 "odkaz s popisom"): a
//! line from a point it points at, marked there with an arrow, a dot or a slanted tick,
//! through its bends to where its text begins, the text beside that last point on the side
//! the leader comes from. Each point is a grip.
//! It is written as a LEADER and the MTEXT it carries, in DXF 12 as lines and TEXTs.

use super::dimension::{DimensionDrawing, DimensionStyle};
use super::drawn::AddedObject;
use super::edits::{UnderlayObjectError, top_level, with_edits};
use super::objects::{Affine, ObjectDetail, ObjectKind, apply};
use super::read_dimension::ReadDimension;
use super::retext::{TextEdit, TextFace, TextFont};
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::NEGLIGIBLE;

/// The most points a leader may have: its tip and the bends after it.
pub const MAX_LEADER_POINTS: usize = 32;

/// Between the last point of a leader and its text, per height of the text.
const TEXT_GAP_PER_HEIGHT: f64 = 0.5;

/// Corners of the polygon a dot is filled as.
const DOT_CORNERS: u32 = 16;

/// What marks the point a leader points at.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderMark {
    /// A closed filled arrow, its tip on the point, a third as wide as long.
    #[default]
    Arrow,
    /// A filled dot on the point, half the mark size across.
    Dot,
    /// A tick slanted 45° across the line through the point.
    Tick,
    /// Nothing: a leader read from a drawing that draws no arrow (71 = 0).
    None,
}

/// A leader through `points_mm`, the first the point it points at.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Leader {
    /// The point it points at, then each bend; its text begins beside the last.
    pub points_mm: Vec<[f64; 2]>,
    /// Its text, lines separated by `'\n'`.
    pub text: String,
    pub mark: LeaderMark,
    /// How long its arrow or tick is, or how wide twice its dot.
    pub mark_size_mm: f64,
    /// The height of its text's capitals.
    pub text_height_mm: f64,
    /// The font its text is drawn and written in, whether bold and whether italic: as the
    /// MTEXT of a leader read was, or as given on the Text card (capability review 1481).
    #[serde(default, skip_serializing_if = "is_as_read")]
    pub font: TextFont,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
}

fn is_as_read(font: &TextFont) -> bool {
    *font == TextFont::AsRead
}

impl Leader {
    /// A leader through `points_mm` with `text`, marked with an arrow of `mark_size_mm` and its
    /// text `text_height_mm` high.
    #[must_use]
    pub fn new(
        points_mm: Vec<[f64; 2]>,
        text: impl Into<String>,
        mark_size_mm: f64,
        text_height_mm: f64,
    ) -> Self {
        Self {
            points_mm,
            text: text.into(),
            mark: LeaderMark::Arrow,
            mark_size_mm,
            text_height_mm,
            font: TextFont::AsRead,
            bold: false,
            italic: false,
        }
    }

    /// Its text as the Text card shows it: its letters, height and face, level.
    #[must_use]
    pub fn text_edit(&self) -> TextEdit {
        TextEdit {
            text: self.text.clone(),
            height_mm: self.text_height_mm,
            rotation_deg: 0.0,
            font: self.font,
            bold: self.bold,
            italic: self.italic,
        }
    }

    /// The same with the letters, height and face of `edit`; its text stays level, so the
    /// angle of `edit` is not its.
    #[must_use]
    pub fn with_text(&self, edit: &TextEdit) -> Self {
        Self {
            text: edit.text.clone(),
            text_height_mm: edit.height_mm,
            font: edit.font,
            bold: edit.bold,
            italic: edit.italic,
            ..self.clone()
        }
    }

    /// Whether it has two to [`MAX_LEADER_POINTS`] finite points, its first two apart, sizes
    /// finite and above zero, and a text with letters and no control character but a line
    /// break or tab.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let positive = |value: f64| value.is_finite() && value > 0.0;
        (2..=MAX_LEADER_POINTS).contains(&self.points_mm.len())
            && self
                .points_mm
                .iter()
                .flatten()
                .all(|value| value.is_finite())
            && self.direction().is_some()
            && positive(self.mark_size_mm)
            && positive(self.text_height_mm)
            && !(self.bold && self.font == TextFont::AsRead)
            && !self.text.trim().is_empty()
            && !(self.text.chars())
                .any(|letter| letter.is_control() && !matches!(letter, '\n' | '\t'))
    }

    /// The unit direction from its tip along its first piece; `None` when the two lie on one
    /// another.
    fn direction(&self) -> Option<[f64; 2]> {
        let [tip, next] = [self.points_mm.first()?, self.points_mm.get(1)?];
        let (dx, dy) = (next[0] - tip[0], next[1] - tip[1]);
        let length = dx.hypot(dy);
        (length > NEGLIGIBLE).then(|| [dx / length, dy / length])
    }

    /// Whether its text stands left of its last point: when its last piece runs to the left.
    #[must_use]
    pub fn text_on_the_left(&self) -> bool {
        match self.points_mm.as_slice() {
            [.., before, last] => last[0] < before[0],
            _ => false,
        }
    }

    /// Where its text is anchored: beside its last point, half its height away, its lines'
    /// middle level with the point.
    #[must_use]
    pub fn text_anchor(&self) -> [f64; 2] {
        let gap = self.text_height_mm * TEXT_GAP_PER_HEIGHT;
        let side = if self.text_on_the_left() { -1.0 } else { 1.0 };
        match self.points_mm.as_slice() {
            [.., last] => [last[0] + side * gap, last[1]],
            [] => [0.0, 0.0],
        }
    }

    /// A straight LEADER a drawing records ([`ObjectDetail::Leader`]) carrying `text`, its
    /// MTEXT as it is now: its letters and face, its height where the LEADER records none;
    /// its arrow, as Kečup draws a dimension's, in Peťo's proportions to that height. `None`
    /// for another object or one that would be no valid leader.
    #[must_use]
    pub fn from_detail(detail: &ObjectDetail, text: &TextEdit) -> Option<Self> {
        let ObjectDetail::Leader {
            points_mm,
            arrow,
            text_height_mm: recorded,
            ..
        } = detail
        else {
            return None;
        };
        let height = if *recorded > 0.0 {
            *recorded
        } else {
            text.height_mm
        };
        // Peťo's style is 2.5 mm text at 1 : 50; the text gives the scale.
        let style = DimensionStyle::for_scale(height / 2.5);
        let mut leader = Self::new(
            points_mm.clone(),
            text.text.clone(),
            style.mark_size_mm,
            height,
        );
        (leader.font, leader.bold, leader.italic) = (text.font, text.bold, text.italic);
        if !arrow {
            leader.mark = LeaderMark::None;
        }
        leader.is_valid().then_some(leader)
    }

    /// The same with point `grip` (0 the tip) dragged to `to`.
    #[must_use]
    pub fn with_grip_at(&self, grip: usize, to: [f64; 2]) -> Self {
        let mut moved = self.clone();
        if let Some(point) = moved.points_mm.get_mut(grip) {
            *point = to;
        }
        moved
    }

    /// The same mapped by `map`, a similarity: its points mapped, its sizes scaled.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let scale = (map[0][0] * map[1][1] - map[0][1] * map[1][0]).abs().sqrt();
        Self {
            points_mm: self.points_mm.iter().map(|at| apply(map, *at)).collect(),
            mark_size_mm: self.mark_size_mm * scale,
            text_height_mm: self.text_height_mm * scale,
            ..self.clone()
        }
    }

    /// The corners of its arrow, the tip first, or of its dot.
    #[must_use]
    pub fn mark_fill(&self) -> Option<Vec<[f64; 2]>> {
        let tip = *self.points_mm.first()?;
        let [dx, dy] = self.direction()?;
        let size = self.mark_size_mm;
        match self.mark {
            LeaderMark::Arrow => {
                let base = [tip[0] + dx * size, tip[1] + dy * size];
                let half = size / 6.0;
                Some(vec![
                    tip,
                    [base[0] - dy * half, base[1] + dx * half],
                    [base[0] + dy * half, base[1] - dx * half],
                ])
            }
            LeaderMark::Dot => {
                let radius = size / 4.0;
                let step = std::f64::consts::TAU / f64::from(DOT_CORNERS);
                Some(
                    (0..DOT_CORNERS)
                        .map(|corner| {
                            let (sin, cos) = (step * f64::from(corner)).sin_cos();
                            [tip[0] + radius * cos, tip[1] + radius * sin]
                        })
                        .collect(),
                )
            }
            LeaderMark::Tick | LeaderMark::None => None,
        }
    }

    /// Its tick, slanted 45° from its first piece through its tip, as long as its mark size.
    #[must_use]
    pub fn tick(&self) -> Option<[[f64; 2]; 2]> {
        if self.mark != LeaderMark::Tick {
            return None;
        }
        let tip = *self.points_mm.first()?;
        let [dx, dy] = self.direction()?;
        let half = self.mark_size_mm / 2.0;
        let slant = std::f64::consts::FRAC_1_SQRT_2;
        let [sx, sy] = [(dx - dy) * slant, (dx + dy) * slant];
        Some([
            [tip[0] - sx * half, tip[1] - sy * half],
            [tip[0] + sx * half, tip[1] + sy * half],
        ])
    }

    /// Its text as drawn: from beside its last point, its lines' middle level with it.
    #[must_use]
    pub fn drawn_text(&self) -> UnderlayText {
        let mut text =
            UnderlayText::new(self.text.clone(), self.text_anchor(), self.text_height_mm);
        text.horizontal = if self.text_on_the_left() {
            TextHorizontal::Right
        } else {
            TextHorizontal::Left
        };
        text.vertical = TextVertical::Middle;
        text.face = TextFace {
            font: self.font,
            bold: self.bold,
            italic: self.italic,
        };
        text
    }

    /// What an object drawing it holds: its points, whether it has an arrow and its text's
    /// height, its text in itself.
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        ObjectDetail::Leader {
            points_mm: self.points_mm.clone(),
            arrow: self.mark == LeaderMark::Arrow,
            text_height_mm: self.text_height_mm,
            annotation: 0,
        }
    }

    /// What it draws: its line through its points, its tick, its arrow or dot filled, and
    /// its text.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        let mut lines = vec![self.points_mm.clone()];
        lines.extend(self.tick().map(|tick| tick.to_vec()));
        let fills = self.mark_fill().map_or_else(Vec::new, |corners| {
            // A fill of the drawing is a fan of triangles from its first corner.
            (1..corners.len().saturating_sub(1))
                .map(|at| [corners[0], corners[at], corners[at + 1]])
                .collect()
        });
        DimensionDrawing {
            lines,
            fills,
            text: self.drawn_text(),
        }
    }
}

/// One batch, so one Undo step, that draws `leader` as a new object on the layer named
/// `layer` of the drawing of underlay `id`.
pub fn plan_underlay_leader(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    leader: Leader,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !underlay.layers.iter().any(|known| known.name == layer) {
        return Err(UnderlayObjectError::UnknownLayer(layer.to_owned()));
    }
    if !leader.is_valid() {
        return Err(UnderlayObjectError::InvalidLeader);
    }
    let mut edits = underlay.edits.clone();
    edits.added.push(AddedObject::Leader {
        layer: layer.to_owned(),
        leader,
    });
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that makes the leader `object` of the drawing of underlay
/// `id`, whose lines as drawn now are `lines`, `leader`: a point moved or its text changed.
pub fn plan_underlay_leader_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    leader: Leader,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !leader.is_valid() {
        return Err(UnderlayObjectError::InvalidLeader);
    }
    let found = top_level(&lines.objects().objects, object)?;
    if lines.leader(&underlay.edits, object).is_none() {
        return Err(UnderlayObjectError::NotALeader(object));
    }
    let mut edits = underlay.edits.clone();
    match found.added_by {
        Some(added_by) => match edits.added.get_mut(super::index(added_by)) {
            Some(
                AddedObject::Leader { leader: own, .. }
                | AddedObject::Redimensioned {
                    dimension: ReadDimension::Leader(own),
                    ..
                },
            ) => *own = leader,
            _ => return Err(UnderlayObjectError::NotALeader(object)),
        },
        None => edits.place_read(
            object,
            &AddedObject::Redimensioned {
                of: object,
                dimension: ReadDimension::Leader(leader),
            },
        ),
    }
    Ok(with_edits(underlay, edits))
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits`, as a leader: as it was drawn or
    /// edited in Kečup, or as the drawing records it ([`Leader::from_detail`]) with the text
    /// of the MTEXT it names; `None` for any other object.
    #[must_use]
    pub fn leader(&self, edits: &super::edits::UnderlayEdits, id: u32) -> Option<Leader> {
        let object = self.objects.objects.get(super::index(id))?;
        if object.removed {
            return None;
        }
        if let Some(added_by) = object.added_by {
            return match edits.added.get(super::index(added_by))? {
                AddedObject::Leader { leader, .. }
                | AddedObject::Redimensioned {
                    dimension: ReadDimension::Leader(leader),
                    ..
                } => Some(leader.clone()),
                _ => None,
            };
        }
        match edits.redimensioned_objects.get(&id) {
            Some(ReadDimension::Leader(leader)) => Some(leader.clone()),
            Some(_) => None,
            None => {
                let text_id = self.leader_text(&object.detail)?;
                let text = super::retext::text_edit_of(self, edits, text_id)?;
                Leader::from_detail(&object.detail, &text)
            }
        }
    }

    /// The MTEXT a leader read with `detail` carries: the object the drawing names by its
    /// handle, read at the top of the drawing and still there.
    #[must_use]
    pub fn leader_text(&self, detail: &ObjectDetail) -> Option<u32> {
        let ObjectDetail::Leader { annotation, .. } = detail else {
            return None;
        };
        let mtext = ObjectKind::from_dxf("MTEXT")?;
        let at = self.objects.objects.iter().position(|object| {
            *annotation != 0
                && object.handle == *annotation
                && object.kind == mtext
                && object.parent.is_none()
                && object.added_by.is_none()
        })?;
        u32::try_from(at).ok()
    }
}
