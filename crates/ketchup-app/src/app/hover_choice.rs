//! Which of the faces under the pointer is the hovered one: the front one, the one the
//! user cycled to, or the one kept while results arrive under a resting pointer.

use crate::*;

impl KetchupApp {
    /// Puts a drawn outline before the solids on or over it for Push/Pull, and says
    /// whether it did.
    pub(crate) fn prioritize_push_pull_profile_pick(&self, pick: &mut PickResult) -> bool {
        if self.active_tool != ActiveTool::PushPull {
            return false;
        }
        let snapshot = self.document.current();
        let profiles = self
            .active_boxes()
            .into_iter()
            .filter(|item| {
                item.extrusion_feature_id.is_none()
                    && snapshot.feature(item.profile_feature_id).is_some_and(
                        |feature| match feature.kind() {
                            FeatureKind::Profile { closed, .. } => *closed,
                            FeatureKind::Sketch(_) => true,
                            _ => false,
                        },
                    )
            })
            .map(|item| item.instance_path)
            .collect::<BTreeSet<_>>();
        let Some(index) = pick.overlapping.iter().position(|hit| {
            matches!(hit.reference.element, ElementId::Face { .. })
                && profiles.contains(&hit.reference.instance_path)
        }) else {
            return false;
        };
        pick.overlapping.rotate_left(index);
        pick.primary = pick.overlapping[0].clone();
        if pick.snap.kind == SnapKind::Face {
            pick.snap.reference = pick.primary.reference.clone();
            pick.snap.position_mm = pick.primary.position_mm;
        }
        true
    }

    /// Follows the overlap choice to `pick`, the faces now under the pointer.
    /// `profile_in_front` tells that Push/Pull put a drawn outline first.
    pub(super) fn follow_overlap_choice(
        &mut self,
        pick: Option<&PickResult>,
        profile_in_front: bool,
        pointer_moved: bool,
    ) {
        let previous = self.hover.pick.as_ref().map(overlap_signature);
        let current = pick.map(overlap_signature);
        // Kept only because the faces came in another order, not chosen.
        if self.hover.kept_tie && (pointer_moved || profile_in_front) {
            self.hover.overlap_index = 0;
        }
        if pointer_moved {
            // A deliberate non-front choice stays attached to that face while
            // the moving pointer still intersects it; leaving it resets to front.
            // A choice made with Alt lasts only while Alt is held.
            self.hover.overlap_index = if self.hover.overlap_index == 0
                || (self.hover.alt_choice && !self.face_workflow.alt_pick_through_held())
            {
                0
            } else {
                self.hover
                    .target
                    .as_ref()
                    .and_then(|chosen| {
                        current
                            .as_ref()?
                            .iter()
                            .position(|candidate| candidate == chosen)
                    })
                    .unwrap_or(0)
            };
        } else if previous != current {
            let was_front = self.hover.overlap_index == 0;
            let index = republished_overlap_index(
                self.hover.target.as_ref(),
                self.hover.overlap_index,
                previous.as_deref(),
                current.as_deref(),
            );
            // Orbit can reorder the same faces under a stationary pointer. Keep a
            // coplanar tie, but never turn a front hover into a pick-through, nor
            // keep the face under an outline Push/Pull puts first.
            let behind = pick.is_some_and(|pick| {
                pick.overlapping[index].ray_distance_mm
                    > pick.primary.ray_distance_mm + DEFAULT_LINEAR_TOLERANCE_MM
            });
            self.hover.overlap_index = if was_front && index != 0 && (behind || profile_in_front) {
                0
            } else {
                index
            };
            if was_front {
                self.hover.kept_tie = self.hover.overlap_index != 0;
            }
            if current.is_none() {
                self.face_workflow.set_xray_preview(false);
            }
        }
        if self.hover.overlap_index == 0 {
            self.hover.alt_choice = false;
            self.hover.kept_tie = false;
        }
    }

    /// The face of a selected part under the pointer that no face lies in front of. Of parts
    /// flush with each other the selected one is meant, unless another was cycled to.
    pub(crate) fn selected_face_in_front(&self) -> Option<SelectionId> {
        if self.hover.overlap_index != 0 && !self.hover.kept_tie {
            return None;
        }
        let pick = self.hover.pick.as_ref()?;
        let front = pick.primary.ray_distance_mm + DEFAULT_LINEAR_TOLERANCE_MM;
        let mut hits = pick.overlapping.iter();
        let selected = hits.find(|hit| {
            hit.ray_distance_mm <= front && (self.selection).contains(&hit.reference.instance_path)
        });
        selected.map(|hit| hit.reference.clone())
    }
}

/// The overlap choice after a background recompute republished the stack under an
/// unmoved pointer. An exact result replacing a box or mesh stand-in gives a body new
/// face references and can reorder coplanar faces, so the hovered body is kept by its
/// instance path while it is still under the pointer: the next click must act on the
/// highlighted solid. Only a body new to the stack in front of it (a profile just
/// drawn on a face) takes the front when nothing was cycled to.
fn republished_overlap_index(
    chosen: Option<&SelectionId>,
    overlap_index: usize,
    previous: Option<&[SelectionId]>,
    current: Option<&[SelectionId]>,
) -> usize {
    let (Some(chosen), Some(current)) = (chosen, current) else {
        return 0;
    };
    let front_is_new = current.first().is_some_and(|front| {
        previous.is_none_or(|previous| {
            !previous
                .iter()
                .any(|old| old.instance_path == front.instance_path)
        })
    });
    if overlap_index == 0 && front_is_new {
        return 0;
    }
    // Renamed faces (box faces replaced by exact ones) keep their place among
    // the faces of their part: the line through the model enters and leaves
    // each part, and a choice of the face it leaves stays on that face.
    let same_part = |candidate: &&SelectionId| candidate.instance_path == chosen.instance_path;
    let rank = previous
        .and_then(|previous| {
            let index = previous.iter().position(|candidate| candidate == chosen)?;
            Some(previous[..index].iter().filter(same_part).count())
        })
        .unwrap_or(0);
    current
        .iter()
        .position(|candidate| candidate == chosen)
        .or_else(|| {
            let faces = current
                .iter()
                .enumerate()
                .filter(|(_, candidate)| same_part(candidate))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            faces.get(rank).or(faces.first()).copied()
        })
        .unwrap_or(0)
}

fn overlap_signature(pick: &PickResult) -> Vec<SelectionId> {
    pick.overlapping
        .iter()
        .map(|hit| hit.reference.clone())
        .collect()
}
