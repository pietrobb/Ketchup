//! Shows what Push/Pull moves when it is not all of the face or outline pointed at: the
//! outlines around that area are drawn, and no fill promises the rest.
use super::DrawnShapeRefusal;
use super::area::DividedFace;
use crate::app::sweep_tool::{Basis, PICKED};
use crate::viewport_feedback::HOVERED_OUTLINE;
use crate::*;

/// What a click on a face or an outline with Push/Pull takes.
pub(crate) struct HoveredRing {
    target: SelectionId,
    basis: (Basis, u64),
    /// The outlines around the area; empty when all of `target` moves.
    outlines: Vec<SpatialPathSegment>,
}

impl KetchupApp {
    /// Finds the areas Push/Pull takes of what is picked and what is pointed at, again only
    /// for something else or another document: it looks through all drawn outlines.
    pub(crate) fn refresh_ring_marks(&mut self, snapshot: &Snapshot) {
        let mut known = std::mem::take(&mut self.hover.rings);
        if self.active_tool != ActiveTool::PushPull {
            return;
        }
        let picked = self.selection.primary.as_ref();
        let pointed = (self.hover.target.as_ref())
            .filter(|target| Some(*target) != picked && self.hover.object.is_none());
        let targets = picked.into_iter().chain(pointed).cloned();
        let targets = targets.collect::<Vec<_>>();
        if targets.is_empty() {
            return;
        }
        let basis = (
            self.pick_basis(snapshot),
            self.exact.topology_results.contents_stamp(),
        );
        known.retain(|ring| ring.basis == basis);
        self.hover.rings = (targets.into_iter())
            .filter_map(|target| {
                if let Some(index) = known.iter().position(|ring| ring.target == target) {
                    return Some(known.swap_remove(index));
                }
                // What is still being calculated is looked at again in the next frame.
                Some(HoveredRing {
                    outlines: self.ring_outlines(snapshot, &target)?,
                    basis: basis.clone(),
                    target,
                })
            })
            .collect();
    }

    /// The outlines around the area Push/Pull takes of `target`; `None` when it is not known
    /// yet.
    fn ring_outlines(
        &self,
        snapshot: &Snapshot,
        target: &SelectionId,
    ) -> Option<Vec<SpatialPathSegment>> {
        let area = match self.pushed_area(snapshot, target) {
            Ok(area) => area,
            Err(DrawnShapeRefusal::ExactPending | DrawnShapeRefusal::ProgramPlanning) => {
                return None;
            }
            Err(refusal) => {
                // Push/Pull says so to the user.
                ketchup_rejection::log!("no area is marked: {refusal:?}");
                None
            }
        };
        let outlines = area
            .filter(super::PushedArea::is_ring)
            .and_then(|area| area.outlines(&Transform::identity()));
        Some(outlines.map_or_else(Vec::new, |outlines| {
            let mut pieces = outlines.outer;
            pieces.extend(outlines.holes.into_iter().flatten());
            pieces
        }))
    }

    /// The area Push/Pull takes of the outline or the divided face `target`.
    fn pushed_area(
        &self,
        snapshot: &Snapshot,
        target: &SelectionId,
    ) -> Result<Option<super::PushedArea>, DrawnShapeRefusal> {
        let outline = (target.instance_path.is_root())
            .then(|| snapshot.occurrence(target.instance_path.root_occurrence()))
            .flatten()
            .and_then(|drawn| {
                let segments = super::drawn_loop(snapshot, drawn.definition_id())?;
                let world = snapshot.world_transform_for_occurrence(drawn.id())?;
                Some((drawn.id(), segments, world))
            });
        if let Some((drawn, segments, world)) = outline {
            return self.outlined_area(snapshot, drawn, (&segments, world), false);
        }
        Ok(match self.divided_face(snapshot, target)? {
            DividedFace::Area(area) => Some(*area),
            DividedFace::ReachedByOutline | DividedFace::Whole => None,
        })
    }

    /// Whether only the area between outlines of `target` moves, so it is not filled.
    pub(crate) fn takes_a_ring_of(&self, target: &SelectionId) -> bool {
        (self.hover.rings.iter()).any(|ring| ring.target == *target && !ring.outlines.is_empty())
    }

    /// Draws the outlines around the areas Push/Pull takes.
    pub(crate) fn paint_ring_marks(&self, painter: &egui::Painter, rect: Rect) {
        for ring in &self.hover.rings {
            let color = if self.selection.primary.as_ref() == Some(&ring.target) {
                PICKED
            } else {
                HOVERED_OUTLINE
            };
            self.paint_pieces(painter, rect, &ring.outlines, Stroke::new(3.0_f32, color));
        }
    }

    /// How many lines and curves mark the area Push/Pull takes.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn headless_ring_mark_count(&self) -> usize {
        self.hover
            .rings
            .iter()
            .map(|ring| ring.outlines.len())
            .sum()
    }
}
