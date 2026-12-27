//! Where the dimensions on the model are now: each end that follows a part is looked for on
//! it as the current model has it. Nothing in the document changes by it.
//!
//! A corner goes with the sides of its body it was on: on a part made longer by Push/Pull it
//! is on the new end. A side it cannot have gone with, as when only a part of the top was
//! raised, leaves it where it was. Nothing is guessed to be the nearest corner: one that was
//! cut away or rounded off is lost, and so is a point of an edge that went away from it. A
//! point on a circle stays on it when it becomes bigger or smaller. What was in the middle of
//! its body and is found both there and where it was could be either, and is said to be.
//!
//! What it does not follow: a point on no side of its body, as the corner of a pocket, only
//! moves and turns with the part and is lost when the pocket moves; so does one of a body that
//! lies slanted in its own coordinates.

use super::anchor::{Place, PointAnchor, Side};
use super::bodies::{Bodies, Body, PartBody};
use super::{
    Annotation, AnnotationMark, DecimalMark, DimensionLayout, dimension_text_with, distance,
};
use crate::document::Snapshot;
use crate::exact_product::ExactResultRegistry;
use crate::tolerance::{APPROXIMATION, MIN_DIMENSION_MM};
use ketchup_geometry::linalg::{add, dot, normalize_within, scale, sub};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a dimension writes instead of a number that is not known.
pub const UNKNOWN_VALUE: &str = "?";

/// The annotations of a document as they are drawn: its dimensions where what they measure
/// is now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FollowedAnnotations {
    annotations: Arc<Vec<Annotation>>,
    /// Of the dimensions that follow a part at one end at least, by name.
    states: BTreeMap<String, DimensionState>,
}

/// What became of the points a dimension measures.
#[derive(Clone, Debug, PartialEq)]
pub enum DimensionState {
    /// Both ends follow a part.
    Attached,
    /// An end that follows no part stays where it is.
    Fixed,
    /// A part it measures is not evaluated yet.
    Unchecked,
    Lost(LostAnchor),
}

/// Why a dimension measures nothing any more.
#[derive(Clone, Debug, PartialEq)]
pub struct LostAnchor {
    pub end: DimensionEnd,
    pub part_name: String,
    pub why: LostWhy,
    /// What it measured when it was drawn.
    pub drawn_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimensionEnd {
    First,
    Second,
}

impl DimensionEnd {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostWhy {
    PartDeleted,
    /// Nothing is left of the part where the point was.
    PointGone,
    /// Two points of the part could be it.
    Ambiguous,
    /// Both points are on one spot.
    PointsMeet,
}

impl LostWhy {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::PartDeleted => "part_deleted",
            Self::PointGone => "point_gone",
            Self::Ambiguous => "ambiguous",
            Self::PointsMeet => "points_meet",
        }
    }

    /// What became of the point, for a report.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::PartDeleted => "the part was deleted",
            Self::PointGone => "nothing is left of the part where it measured",
            Self::Ambiguous => "two points of the part could be the one it measured",
            Self::PointsMeet => "both points it measures are on one spot",
        }
    }
}

/// Annotations of no document at hand: a dimension that follows a part has no value here.
impl From<Vec<Annotation>> for FollowedAnnotations {
    fn from(annotations: Vec<Annotation>) -> Self {
        let anchored = annotations.iter().filter(|a| a.anchors().is_some());
        let states = anchored
            .map(|annotation| (annotation.name.clone(), DimensionState::Unchecked))
            .collect();
        Self {
            annotations: Arc::new(annotations),
            states,
        }
    }
}

impl FollowedAnnotations {
    /// The annotations in the order of the document, every dimension at its points of now.
    pub fn iter(&self) -> impl Iterator<Item = &Annotation> {
        self.annotations.iter()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.annotations.is_empty()
    }

    /// These with every dimension whose parts are being evaluated as `before` had it, for a
    /// view that is drawn meanwhile.
    #[must_use]
    pub fn until_evaluated(&self, before: &Self) -> Self {
        let mut kept = self.clone();
        for annotation in Arc::make_mut(&mut kept.annotations) {
            let Some(state) = kept.states.get_mut(&annotation.name) else {
                continue;
            };
            if *state != DimensionState::Unchecked {
                continue;
            }
            let (Some(known), Some(known_state)) = (
                before.get(&annotation.name),
                before.states.get(&annotation.name),
            ) else {
                continue;
            };
            // Another dimension may have the name now.
            if known.anchors() == annotation.anchors() {
                (*annotation, *state) = (known.clone(), known_state.clone());
            }
        }
        kept
    }

    /// Only those `keep` accepts.
    #[must_use]
    pub fn only(&self, keep: impl Fn(&Annotation) -> bool) -> Self {
        let kept: Vec<_> = self.iter().filter(|a| keep(a)).cloned().collect();
        let states = kept
            .iter()
            .filter_map(|a| Some((a.name.clone(), self.states.get(&a.name)?.clone())))
            .collect();
        Self {
            annotations: Arc::new(kept),
            states,
        }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Annotation> {
        self.annotations
            .iter()
            .find(|annotation| annotation.name == name)
    }

    /// What became of the points of dimension `name`; none of another annotation.
    #[must_use]
    pub fn state(&self, name: &str) -> Option<&DimensionState> {
        self.states
            .get(name)
            .or_else(|| (self.get(name)?.kind() == "dimension").then_some(&DimensionState::Fixed))
    }

    /// The text `annotation` of these writes, a number with `mark` before its decimal: the
    /// one way to the value of a dimension, [`UNKNOWN_VALUE`] where it has none.
    #[must_use]
    pub fn text(&self, annotation: &Annotation, mark: DecimalMark) -> Option<String> {
        let Some(layout) = annotation.dimension() else {
            return annotation.text();
        };
        Some(match self.states.get(&annotation.name) {
            Some(DimensionState::Lost(_) | DimensionState::Unchecked) => UNKNOWN_VALUE.to_owned(),
            Some(DimensionState::Attached | DimensionState::Fixed) | None => {
                dimension_text_with(layout.value_mm, mark)
            }
        })
    }

    /// Why dimension `name` writes [`UNKNOWN_VALUE`], for the report of an export.
    #[must_use]
    pub fn why_unknown(&self, name: &str) -> Option<String> {
        match self.states.get(name)? {
            DimensionState::Lost(lost) => Some(format!(
                "{} (its {} point, part {})",
                lost.why.reason(),
                lost.end.code(),
                lost.part_name
            )),
            DimensionState::Unchecked => Some("a part it measures is not evaluated".to_owned()),
            DimensionState::Attached | DimensionState::Fixed => None,
        }
    }

    /// The dimensions that measure nothing any more, in the order of the document.
    pub fn lost(&self) -> impl Iterator<Item = (&Annotation, &LostAnchor)> {
        self.annotations.iter().filter_map(|annotation| {
            match self.states.get(&annotation.name)? {
                DimensionState::Lost(lost) => Some((annotation, lost)),
                _ => None,
            }
        })
    }

    /// The dimensions whose parts are not evaluated yet.
    pub fn unchecked(&self) -> impl Iterator<Item = &Annotation> {
        self.annotations.iter().filter(|annotation| {
            matches!(
                self.states.get(&annotation.name),
                Some(DimensionState::Unchecked)
            )
        })
    }
}

/// The annotations of `snapshot` with its dimensions where the bodies of `registry` have what
/// they measure; with an empty registry, only what needs no evaluated body is found.
#[must_use]
pub fn followed(snapshot: &Snapshot, registry: &ExactResultRegistry) -> FollowedAnnotations {
    let document = snapshot.annotations_shared();
    if document.iter().all(|a| a.anchors().is_none()) {
        return FollowedAnnotations {
            annotations: Arc::clone(document),
            states: BTreeMap::new(),
        };
    }
    let mut bodies = Bodies::new(snapshot, registry);
    let mut states = BTreeMap::new();
    let annotations = document
        .iter()
        .map(|annotation| {
            let Some((annotation, state)) = moved(snapshot, &mut bodies, annotation) else {
                return annotation.clone();
            };
            states.insert(annotation.name.clone(), state);
            annotation
        })
        .collect();
    FollowedAnnotations {
        annotations: Arc::new(annotations),
        states,
    }
}

/// `annotation` where it is now; none for one that follows nothing.
fn moved(
    snapshot: &Snapshot,
    bodies: &mut Bodies<'_>,
    annotation: &Annotation,
) -> Option<(Annotation, DimensionState)> {
    let mut annotation = annotation.clone();
    let AnnotationMark::Dimension {
        from_mm,
        to_mm,
        across,
        anchors: Some(anchors),
        ..
    } = &mut annotation.mark
    else {
        return None;
    };
    let drawn_mm = distance(*from_mm, *to_mm);
    let mut end = |anchor: &Option<PointAnchor>, drawn: [f64; 3]| {
        anchor.as_ref().map_or((drawn, None), |anchor| {
            found(snapshot, bodies, anchor, drawn)
        })
    };
    let (from, to) = (end(&anchors.from, *from_mm), end(&anchors.to, *to_mm));
    let lost = |end, anchor: &Option<PointAnchor>, why| {
        DimensionState::Lost(LostAnchor {
            end,
            part_name: anchor
                .as_ref()
                .map_or_else(String::new, |anchor| part_name(snapshot, anchor)),
            why,
            drawn_mm,
        })
    };
    let state = match (from.1, to.1) {
        (Some(Trouble::Lost(why)), _) => lost(DimensionEnd::First, &anchors.from, why),
        (_, Some(Trouble::Lost(why))) => lost(DimensionEnd::Second, &anchors.to, why),
        (Some(Trouble::Unchecked), _) | (_, Some(Trouble::Unchecked)) => DimensionState::Unchecked,
        (None, None) if distance(from.0, to.0) < MIN_DIMENSION_MM => {
            let end = if anchors.to.is_some() {
                (DimensionEnd::Second, &anchors.to)
            } else {
                (DimensionEnd::First, &anchors.from)
            };
            lost(end.0, end.1, LostWhy::PointsMeet)
        }
        (None, None) if anchors.from.is_some() && anchors.to.is_some() => DimensionState::Attached,
        (None, None) => DimensionState::Fixed,
    };
    // On one spot there is no line to draw: it stays as it was drawn.
    if distance(from.0, to.0) >= MIN_DIMENSION_MM {
        (*from_mm, *to_mm) = (from.0, to.0);
        *across = across.and_then(|across| square_to(across, from.0, to.0));
    }
    Some((annotation, state))
}

/// The unit vector nearest `across` that is square to the way from `from` to `to`; none when
/// that way runs along it.
fn square_to(across: [f64; 3], from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
    let along = DimensionLayout::new(from, to, 0.0, None).along;
    normalize_within(sub(across, scale(along, dot(across, along))), APPROXIMATION)
}

fn part_name(snapshot: &Snapshot, anchor: &PointAnchor) -> String {
    let now = anchor.part.as_ref().and_then(|part| {
        let part = snapshot.regrouped_path(part)?;
        snapshot.part_name(&part).map(ToOwned::to_owned)
    });
    now.unwrap_or_else(|| anchor.part_name.clone())
}

pub(super) enum Trouble {
    Unchecked,
    Lost(LostWhy),
}

/// Where the point of `anchor` is in the world, or the nearest there is to say with why it is
/// not known; `drawn` is where it was clicked.
fn found(
    snapshot: &Snapshot,
    bodies: &mut Bodies<'_>,
    anchor: &PointAnchor,
    drawn: [f64; 3],
) -> ([f64; 3], Option<Trouble>) {
    let placed = anchor.part.as_ref().and_then(|part| {
        let part = snapshot.regrouped_path(part)?;
        snapshot.resolve_instance_path(&part).ok()
    });
    let Some(placed) = placed else {
        // Once deleted, the anchor holds where it was in the world.
        let last = if anchor.part.is_none() {
            anchor.local_mm
        } else {
            drawn
        };
        return (last, Some(Trouble::Lost(LostWhy::PartDeleted)));
    };
    let (local_mm, trouble) = found_on(
        bodies.of(placed.definition_id),
        anchor,
        snapshot.tolerance().linear_mm(),
    );
    (placed.world_transform.transform_point(local_mm), trouble)
}

/// [`found`] in the coordinates of the definition `bodies` are of.
pub(super) fn found_on(
    bodies: &[PartBody<'_>],
    anchor: &PointAnchor,
    tolerance: f64,
) -> ([f64; 3], Option<Trouble>) {
    // A component, or a part with only curves drawn in it, has nothing that could change
    // under the point.
    if bodies.is_empty() {
        return (anchor.local_mm, None);
    }
    let own = bodies.iter().filter(|(id, _)| *id == anchor.body);
    let own: Vec<_> = own.map(|(_, body)| body).collect();
    // Its body went into another one, as in a union: any of them may have the point.
    let candidates = if own.is_empty() {
        bodies.iter().map(|(_, body)| body).collect()
    } else {
        own
    };
    let Some(bodies) = candidates
        .into_iter()
        .map(|body| body.as_ref().filter(|body| body.knows(anchor.place)))
        .collect::<Option<Vec<_>>>()
    else {
        return (anchor.local_mm, Some(Trouble::Unchecked));
    };
    let levels = levels(&bodies, anchor);
    for level in &levels {
        let mut hits: Vec<[f64; 3]> = Vec::new();
        for candidate in level {
            let Some(hit) = candidate.found(anchor.place, tolerance) else {
                continue;
            };
            let differs = |known: &[f64; 3]| distance(*known, hit) > tolerance;
            hits.extend(hits.iter().all(differs).then_some(hit));
            // In the middle by chance, as one hole of a row, it may have stayed where it was.
            let stayed = (candidate.not_in_the_middle(anchor).into_iter())
                .filter_map(|stayed| stayed.found(anchor.place, tolerance))
                .find(|stayed| distance(*stayed, hit) > tolerance);
            hits.extend(stayed);
        }
        match hits[..] {
            [] => {}
            [hit] => return (hit, None),
            _ => {
                return (anchor.local_mm, Some(Trouble::Lost(LostWhy::Ambiguous)));
            }
        }
    }
    // The middle of the body on an edge that has another middle since a corner was rounded.
    let sided = !anchor.sides.contains(&Side::Free);
    if anchor.place == Place::Midpoint && sided {
        let whole = levels.first().into_iter().flatten();
        let mut still = whole.filter_map(|candidate| candidate.found(Place::Edge, tolerance));
        if let (Some(hit), None) = (still.next(), still.next()) {
            return (hit, None);
        }
    }
    let gone = Some(Trouble::Lost(LostWhy::PointGone));
    // Where a corner rounded off would be, not where it was when the part had another size.
    let nearest = levels.first().and_then(|level| level.first());
    let nearest = nearest.map_or(anchor.local_mm, |candidate| match anchor.place {
        Place::Rim(rim) => add(candidate.base_mm, rim.arm_mm),
        _ => candidate.base_mm,
    });
    (nearest, gone)
}

/// A place to look for an anchor at.
#[derive(Clone, Copy)]
struct Candidate<'a> {
    body: &'a Body<'a>,
    base_mm: [f64; 3],
    /// Whether it went with the side of the body it was on, along each axis.
    went: [bool; 3],
}

impl Candidate<'_> {
    fn found(&self, place: Place, tolerance: f64) -> Option<[f64; 3]> {
        self.body.find(place, self.base_mm, tolerance)
    }

    /// The same without having gone with the middle of the body along one axis or more; none
    /// for a point of a face, whose middle is one by itself.
    fn not_in_the_middle(&self, anchor: &PointAnchor) -> Vec<Self> {
        if matches!(anchor.place, Place::Surface | Place::OnPart) {
            return Vec::new();
        }
        let base_mm = anchor.base_mm();
        let middle = (0..3).filter(|axis| self.went[*axis] && anchor.sides[*axis] == Side::Middle);
        let mut stayed: Vec<Self> = Vec::new();
        for axis in middle {
            for from in std::iter::once(*self).chain(stayed.clone()) {
                let mut candidate = from;
                candidate.base_mm[axis] = base_mm[axis];
                candidate.went[axis] = false;
                stayed.push(candidate);
            }
        }
        stayed
    }
}

/// The places to look for `anchor` at, by how many of the sides it was on it goes with: all
/// of them first, its own coordinates last.
fn levels<'a>(bodies: &[&'a Body<'a>], anchor: &PointAnchor) -> Vec<Vec<Candidate<'a>>> {
    let sided: Vec<usize> = (0..3)
        .filter(|axis| anchor.sides[*axis] != Side::Free)
        .collect();
    let mut levels = vec![Vec::new(); sided.len() + 1];
    for body in bodies {
        let extent = body.extent();
        for chosen in 0_u32..1 << sided.len() {
            let mut candidate = Candidate {
                body,
                base_mm: anchor.base_mm(),
                went: [false; 3],
            };
            for (bit, axis) in sided.iter().enumerate() {
                let side = extent
                    .filter(|_| chosen & (1 << bit) != 0)
                    .and_then(|extent| extent.at(*axis, anchor.sides[*axis]));
                if let Some(at) = side {
                    candidate.base_mm[*axis] = at;
                    candidate.went[*axis] = true;
                }
            }
            let stayed = (0..sided.len())
                .filter(|bit| chosen & (1 << bit) == 0)
                .count();
            levels[stayed].push(candidate);
        }
    }
    levels
}
