//! Which of the faces under the pointer is the hovered one: the front one, the one the
//! user cycled to, or the one kept while results arrive under a resting pointer.

use crate::app::overlay_edges::seen_points;
use crate::app::sweep_tool::EDGE_REACH;
use crate::*;

impl KetchupApp {
    /// Orders the drawn outlines under the pointer for the tools that take one, so that of
    /// outlines in each other the innermost comes first, and says whether one was put before
    /// the solids on or over it, as Push/Pull does. An outline whose corners only enclose the
    /// pointer lets it through, unless the tool takes a line and the pointer is at that.
    pub(crate) fn prioritize_outline_pick(
        &self,
        pick: &mut Option<PickResult>,
        pointer: Option<Pos2>,
        rect: Rect,
    ) -> bool {
        let before_solids = self.active_tool == ActiveTool::PushPull;
        if !before_solids
            && !matches!(
                self.active_tool,
                ActiveTool::Sweep | ActiveTool::PlanarOffset
            )
        {
            return false;
        }
        let snapshot = self.document.current();
        let closed_profile = |id| {
            (snapshot.feature(id)).is_some_and(|feature| match feature.kind() {
                FeatureKind::Profile { closed, .. } => *closed,
                FeatureKind::Sketch(_) => true,
                _ => false,
            })
        };
        let profiles = (self.active_boxes().into_iter())
            .filter(|item| item.extrusion_feature_id.is_none())
            .filter(|item| closed_profile(item.profile_feature_id))
            .map(|item| (item.instance_path, (item.definition_id, item.size_mm)))
            .collect::<BTreeMap<_, _>>();
        let at_line = match pointer {
            Some(pointer) if !before_solids => {
                self.outlines_with_line_at(&snapshot, &profiles, pointer, rect)
            }
            _ => Vec::new(),
        };
        let Some(mut under) = with_hits(pick.take(), &at_line) else {
            return false;
        };
        let size_mm = |hit: &ExactHit| {
            (matches!(hit.reference.element, ElementId::Face { .. }))
                .then(|| profiles.get(&hit.reference.instance_path))
                .flatten()
                .map(|(_, size)| length(*size))
        };
        let is_at_line = |outline: &SelectionId| {
            (at_line.iter()).any(|hit| hit.reference.instance_path == outline.instance_path)
        };
        (under.overlapping).retain(|hit| {
            size_mm(hit).is_none()
                || drawn_shape::outline_holds(&snapshot, &hit.reference, hit.position_mm)
                || is_at_line(&hit.reference)
        });
        let level = |first: &ExactHit, next: &ExactHit| {
            (next.ray_distance_mm - first.ray_distance_mm).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
        };
        for hits in under.overlapping.chunk_by_mut(level) {
            let size_mm = |hit: &ExactHit| size_mm(hit).unwrap_or(f64::INFINITY);
            hits.sort_by(|a, b| size_mm(a).total_cmp(&size_mm(b)));
        }
        let innermost = (under.overlapping.iter()).position(|hit| size_mm(hit).is_some());
        if let Some(innermost) = innermost.filter(|_| before_solids) {
            under.overlapping[..=innermost].rotate_right(1);
        }
        let Some(front) = under.overlapping.first() else {
            return false;
        };
        // What was in front may be an outline the pointer is not in.
        let keeps_primary = size_mm(front).is_none() && under.overlapping.contains(&under.primary);
        let taken = if keeps_primary {
            under.primary.clone()
        } else {
            front.clone()
        };
        if under.snap.kind == SnapKind::Face && under.snap.reference != taken.reference {
            under.snap.reference = taken.reference.clone();
            under.snap.position_mm = taken.position_mm;
        }
        under.primary = taken;
        *pick = Some(under);
        before_solids && innermost.is_some()
    }

    /// The drawn outlines of `profiles` whose line runs where the pointer is, each where the
    /// pointer meets its plane.
    fn outlines_with_line_at(
        &self,
        snapshot: &Snapshot,
        profiles: &BTreeMap<InstancePath, (DefinitionId, Vec3)>,
        pointer: Pos2,
        rect: Rect,
    ) -> Vec<ExactHit> {
        let Some(ray) = self.view_ray(pointer, rect) else {
            return Vec::new();
        };
        (profiles.iter())
            .filter_map(|(instance_path, (definition_id, _))| {
                let reference = SelectionId {
                    definition_id: *definition_id,
                    instance_path: instance_path.clone(),
                    element: face_element_from_normal(ray.direction * -1.0),
                };
                let corners = drawn_shape::outline_corners(snapshot, &reference)?;
                if !self.is_at_ring(&corners, pointer, rect) {
                    return None;
                }
                let along = drawn_shape::outline_plane_mm(snapshot, &reference, ray)?;
                let position_mm = ray.at(along);
                self.section_keeps(position_mm).then_some(ExactHit {
                    reference,
                    position_mm,
                    ray_distance_mm: along,
                })
            })
            .collect()
    }

    /// Whether the closed line through `corners` of the model runs where the pointer is.
    fn is_at_ring(&self, corners: &[Vec3], pointer: Pos2, rect: Rect) -> bool {
        let projector = self.screen_projector(rect);
        let near = Rect::from_center_size(pointer, Vec2::splat(2.0 * EDGE_REACH));
        let around = corners.iter().chain(corners.first());
        let points = around.map(|corner| (*corner, projector.project(*corner)));
        seen_points(points, near).windows(2).any(|ends| {
            let [(_, start), (_, end)] = [ends[0], ends[1]];
            let along = end - start;
            let share = (pointer - start).dot(along) / along.length_sq().max(f32::EPSILON);
            pointer.distance(start + along * share.clamp(0.0, 1.0)) <= EDGE_REACH
        })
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

/// `pick` with those of `hits` whose part it does not have, then the nearest first.
fn with_hits(pick: Option<PickResult>, hits: &[ExactHit]) -> Option<PickResult> {
    let mut pick = match (pick, hits.first()) {
        (Some(pick), _) => pick,
        (None, Some(first)) => PickResult {
            primary: first.clone(),
            overlapping: Vec::new(),
            snap: SnapResult {
                kind: SnapKind::Face,
                reference: first.reference.clone(),
                position_mm: first.position_mm,
                distance_mm: 0.0,
            },
        },
        (None, None) => return None,
    };
    let parts = (pick.overlapping.iter())
        .map(|hit| hit.reference.instance_path.clone())
        .collect::<BTreeSet<_>>();
    let more = (hits.iter())
        .filter(|hit| !parts.contains(&hit.reference.instance_path))
        .cloned()
        .collect::<Vec<_>>();
    if !more.is_empty() {
        pick.overlapping.extend(more);
        (pick.overlapping).sort_by(|a, b| a.ray_distance_mm.total_cmp(&b.ray_distance_mm));
    }
    Some(pick)
}
