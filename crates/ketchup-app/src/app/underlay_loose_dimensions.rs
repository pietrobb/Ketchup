//! What an edit of a drawing did to its dimensions, for the status line and the bridge, and
//! the dimensions whose points lie on nothing any more: a ring in the viewport, a sentence
//! on the Dimension card. Neither is printed nor written to a file.

use super::underlay_edit::FollowedChange;
use crate::*;
use ketchup_model::underlay::follow_dimensions::{followed_dimensions, kept_as_read};
use ketchup_model::underlay::loose_dimensions::{
    MeasuredEnd, ShownDrawing, loose_ends, newly_loose,
};
use ketchup_model::underlay::objects::{ObjectDetail, UnderlayObject};
use ketchup_model::underlay::{Underlay, UnderlayId, UnderlayLines};

/// The radius of the ring around a loose end of a dimension, in points of the screen.
const LOOSE_RING: f32 = 7.0;

/// What an edit of a drawing changed besides what it was asked to.
#[derive(Default)]
pub(crate) struct DrawingEdited {
    /// The areas that follow the drawing.
    pub(crate) areas: Vec<FollowedChange>,
    /// How many dimensions and elevation marks went along with the lines they measure.
    pub(crate) dimensions_followed: usize,
    /// How many leaders did, whose tips lie on them.
    pub(crate) leaders_followed: usize,
    /// How many could not, because Kečup cannot redraw them as the file has them.
    pub(crate) dimensions_kept_as_read: usize,
    /// How many others measure nothing any more.
    pub(crate) dimensions_loose: usize,
    /// The copies of dimensions of the file that were drawn anew, as new objects, by what
    /// they were.
    drawn_anew: BTreeMap<u32, u32>,
}

impl DrawingEdited {
    /// The object that `object` of the drawing is since the edit.
    pub(super) fn now(&self, object: u32) -> u32 {
        self.drawn_anew.get(&object).copied().unwrap_or(object)
    }
}

/// The dimensions of a document before an edit of the drawing `underlay`.
pub(super) struct DimensionsBefore {
    snapshot: Snapshot,
    underlay: UnderlayId,
    lines: Arc<UnderlayLines>,
    loose: Arc<Vec<MeasuredEnd>>,
}

impl KetchupApp {
    /// What a drawing edit changed of the areas that follow the drawing and of its
    /// dimensions, for the end of its status line: nothing when it changed none (review
    /// 2026-10-29 UO-64).
    pub(crate) fn followed_note(&self, edited: &DrawingEdited) -> String {
        let areas = edited.areas.iter().map(|change| {
            self.catalog.format(
                "digest-underlay-area-followed",
                &BTreeMap::from([
                    ("name", change.name.clone()),
                    ("now", change.now.clone()),
                    ("was", change.was.clone()),
                ]),
            )
        });
        let dimensions = [
            (
                "digest-underlay-dimensions-followed",
                edited.dimensions_followed,
            ),
            ("digest-underlay-leaders-followed", edited.leaders_followed),
            (
                "digest-underlay-dimensions-kept-as-read",
                edited.dimensions_kept_as_read,
            ),
            ("digest-underlay-dimensions-loose", edited.dimensions_loose),
        ];
        let dimensions = (dimensions.into_iter())
            .filter(|(_, count)| *count > 0)
            .map(|(key, count)| {
                self.catalog
                    .format(key, &BTreeMap::from([("count", count.to_string())]))
            });
        (areas.chain(dimensions))
            .map(|note| format!(". {note}"))
            .collect()
    }

    /// What [`Self::dimensions_edited`] compares an edit of the drawing `underlay`, its
    /// lines `lines` now, with.
    pub(super) fn dimensions_before(
        &self,
        underlay: UnderlayId,
        lines: Arc<UnderlayLines>,
    ) -> DimensionsBefore {
        DimensionsBefore {
            snapshot: self.document.current(),
            underlay,
            lines,
            loose: self.loose_dimension_ends(),
        }
    }

    /// What an edit since `before` did, with the `areas` it changed. `moved` are the objects
    /// it moved or reshaped, whose dimensions went along; `None` when it was none of that.
    pub(super) fn dimensions_edited(
        &self,
        before: &DimensionsBefore,
        areas: Vec<FollowedChange>,
        moved: Option<&[u32]>,
    ) -> DrawingEdited {
        let mut edited = DrawingEdited {
            areas,
            ..DrawingEdited::default()
        };
        let snapshot = self.document.current();
        let was = self.shown_drawings(&before.snapshot);
        let mut kept = BTreeSet::new();
        if let Some(moved) = moved {
            let now = self.shown_drawings(&snapshot);
            let [was, now] = [&was, &now]
                .map(|drawings| (drawings.iter()).find(|own| own.underlay.id == before.underlay));
            if let (Some(was), Some(now)) = (was, now) {
                let moved = moved.iter().copied().collect();
                let edits = [was, now].map(|drawing| &drawing.underlay.edits);
                let followed = followed_dimensions(&before.lines, edits[0], edits[1], &moved);
                edited.dimensions_followed = followed.dimensions;
                edited.leaders_followed = followed.leaders;
                kept = kept_as_read(was, now, &moved);
            }
        }
        edited.dimensions_kept_as_read = kept.len();
        if let Some(lines) = (snapshot.underlay(before.underlay))
            .and_then(|underlay| self.cached_underlay_lines(underlay))
        {
            edited.drawn_anew = drawn_anew(&before.lines, &lines, moved.unwrap_or(&[]));
        }
        edited.dimensions_loose = newly_loose(&before.loose, &self.loose_dimension_ends(), &was)
            .into_iter()
            .map(|end| (end.underlay, end.object))
            .filter(|(underlay, object)| *underlay != before.underlay || !kept.contains(object))
            .collect::<BTreeSet<_>>()
            .len();
        edited
    }

    /// Picks the objects of `underlay` that `edited` drew anew in place of the picked ones
    /// they were.
    pub(super) fn pick_objects_drawn_anew(&mut self, underlay: UnderlayId, edited: &DrawingEdited) {
        let Some((picked_in, picked)) = self.picked_underlay_objects() else {
            return;
        };
        if picked_in == underlay && picked.iter().any(|id| edited.now(*id) != *id) {
            let digest = std::mem::take(&mut self.digest);
            self.select_underlay(underlay);
            for id in picked {
                self.selection.pick_underlay_object(edited.now(id), true);
            }
            self.digest = digest;
        }
    }

    /// The drawings of `snapshot` whose lines can be read.
    fn shown_drawings<'a>(&self, snapshot: &'a Snapshot) -> Vec<ShownDrawing<'a>> {
        let shown = |underlay: &'a Underlay| {
            let lines = self.cached_underlay_lines(underlay)?;
            Some(ShownDrawing {
                underlay,
                tree: self.cached_object_tree(underlay, &lines),
                read: self.cached_decoded_underlay_lines(underlay)?,
                lines,
            })
        };
        snapshot.underlays().filter_map(shown).collect()
    }

    /// The points of the dimensions of the document's drawings that lie on nothing: on no
    /// line of any drawing, and not over a shown part or image either, since parts are
    /// dimensioned over a drawing too. That box around a part is larger than the part, so
    /// some loose ones are not found; none is called loose wrongly. Worked out once for each
    /// state of the document.
    pub(crate) fn loose_dimension_ends(&self) -> Arc<Vec<MeasuredEnd>> {
        let snapshot = self.document.current();
        if (snapshot.underlays()).all(|underlay| underlay.edits.draws_as_read()) {
            return Arc::default();
        }
        self.refresh_interaction_projection_cache(&snapshot);
        let find = || {
            let mut loose = loose_ends(&self.shown_drawings(&snapshot));
            if !loose.is_empty() {
                let parts = self.shown_part_bounds(&snapshot);
                let covered = |end: &MeasuredEnd| {
                    let Some(underlay) =
                        (snapshot.underlay(end.underlay)).filter(|underlay| underlay.lies_flat())
                    else {
                        return false;
                    };
                    let [x, y] = underlay.to_document(end.point_mm);
                    let slack = snapshot.tolerance().linear_mm();
                    let over = |at: f64, low: f64, size: f64| {
                        (low - slack..=low + size + slack).contains(&at)
                    };
                    let over_part = (parts.iter())
                        .any(|(low, size)| over(x, low.x, size.x) && over(y, low.y, size.y));
                    over_part
                        || (snapshot.underlays()).any(|other| {
                            let there = other.to_local([x, y]);
                            other.lies_flat()
                                && (other.raster.as_ref()).is_some_and(|image| image.covers(there))
                        })
                };
                loose.retain(|end| !covered(end));
            }
            Arc::new(loose)
        };
        // Working it out borrows the cache again, only to read it.
        match self.hover.projection_cache.borrow().as_ref() {
            Some(cache) => Arc::clone(cache.frame.loose_dimensions.get_or_init(find)),
            None => find(),
        }
    }

    /// Draws a ring around each point of a shown dimension that lies on nothing.
    pub(crate) fn paint_loose_dimension_ends(&self, painter: &egui::Painter, rect: Rect) {
        let loose = self.loose_dimension_ends();
        if loose.is_empty() {
            return;
        }
        let snapshot = self.document.current();
        let painter = painter.with_clip_rect(rect);
        let stroke = Stroke::new(2.0_f32, self.palette().warning);
        for end in loose.iter() {
            let Some(underlay) = snapshot.underlay(end.underlay) else {
                continue;
            };
            let Some(lines) = self.cached_underlay_lines(underlay) else {
                continue;
            };
            let shown = (usize::try_from(end.object).ok())
                .and_then(|at| lines.objects().objects.get(at))
                .and_then(|object| usize::try_from(object.layer).ok())
                .is_some_and(|layer| Self::underlay_layer_shown(&snapshot, underlay, layer));
            if shown {
                let [x, y] = end.point_mm;
                let at = transform_model_point(underlay.world_transform(), Vec3::new(x, y, 0.0));
                painter.circle_stroke(self.project(at, rect), LOOSE_RING, stroke);
            }
        }
    }

    /// Says of the dimension picked alone which of its points lie on nothing, when any does;
    /// whether it did.
    pub(super) fn show_loose_dimension_note(&self, ui: &mut egui::Ui) {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return;
        };
        let [object] = ids[..] else {
            return;
        };
        let loose = self.loose_dimension_ends();
        let ends = (loose.iter())
            .filter(|end| (end.underlay, end.object) == (underlay, object))
            .map(|end| end.end)
            .collect::<Vec<_>>();
        let snapshot = self.document.current();
        let linear = (snapshot.underlay(underlay))
            .and_then(|underlay| self.cached_underlay_lines(underlay))
            .zip(usize::try_from(object).ok())
            .is_some_and(|(lines, at)| {
                (lines.objects().objects.get(at)).is_some_and(|object| {
                    matches!(
                        object.detail,
                        ObjectDetail::Dimension {
                            dimension_type: 0 | 1,
                            ..
                        }
                    )
                })
            });
        let key = match (linear, ends.as_slice()) {
            (_, []) => return,
            (true, [0]) => "dimension-card-first-loose",
            (true, [1]) => "dimension-card-second-loose",
            (true, _) => "dimension-card-both-loose",
            (false, _) => "dimension-card-loose",
        };
        ui.colored_label(self.palette().warning, self.catalog.text(key));
    }
}

/// The dimensions of the drawing that an edit from `before` to `after` took out and drew
/// anew at its end, with the objects they are now: first those of `moved`, which it moved
/// itself, then those that went along.
fn drawn_anew(before: &UnderlayLines, after: &UnderlayLines, moved: &[u32]) -> BTreeMap<u32, u32> {
    let (before, after) = (&before.objects().objects, &after.objects().objects);
    let is_dimension = |object: &UnderlayObject| {
        matches!(object.detail, ObjectDetail::Dimension { .. }) && object.parent.is_none()
    };
    let mut gone = (0_u32..)
        .zip(before.iter().zip(after))
        .filter(|(_, (was, now))| is_dimension(was) && !was.removed && now.removed)
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    gone.sort_by_key(|id| (!moved.contains(id), *id));
    let anew = ((0_u32..).zip(after).skip(before.len()))
        .filter(|(_, object)| is_dimension(object))
        .map(|(id, _)| id);
    gone.into_iter().zip(anew).collect()
}
