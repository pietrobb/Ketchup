//! One exact part's CPU overlay as a frame paints it: its vertices placed and
//! projected, the face element of each triangle and the triangles of each
//! element. It is kept while the camera, the viewport and the part's exact
//! result stand still: worked out every frame, a large imported part took
//! ~5 ms of each frame it was hovered. A large part's is worked out on another
//! thread: the frame right after an edit of the largest imported part spent
//! ~22 ms on it.

use super::exact_candidate::ExactCandidate;
#[cfg(test)]
use super::overlay_edges::{Held, held_back, let_through};
use super::overlay_edges::{JobKey, OverlayEdgeJob, ProjectedEdge};
use super::screen_projector::{OverlayVertices, mesh_index};
use crate::delivery::Deliver;
use crate::*;
use ketchup_interaction::projection::ProjectedOccurrence;
use ketchup_model::exact_product::ExactResultKey;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

/// How many occurrences keep their overlay, and how many may be worked out
/// elsewhere at once.
const KEPT: usize = 4;

/// A part the GPU scene fills with at least this many triangles has its
/// overlay worked out on another thread; the frames meanwhile paint no
/// overlay of it.
const BACKGROUND_OVERLAY_TRIANGLES: usize = 20_000;

/// An occurrence's overlay and its overlay edges, `None` while projected
/// elsewhere.
type PaintedOverlay = (Arc<OccurrenceOverlay>, Option<Arc<[ProjectedEdge]>>);

pub(crate) struct OccurrenceOverlay {
    pub(crate) vertices: OverlayVertices,
    /// The face element of each triangle.
    elements: Vec<ElementId>,
    /// The triangles of each element, in mesh order.
    by_element: BTreeMap<ElementId, Vec<usize>>,
}

impl OccurrenceOverlay {
    fn new(package: &ExactBodyPackage, vertices: OverlayVertices) -> Self {
        let face_ordinals = planar_push_pull::canonical_face_ordinals(package);
        let elements = package
            .triangles()
            .iter()
            .enumerate()
            .map(|(index, triangle)| {
                let normal = triangle_normal(
                    triangle
                        .vertex_indices
                        .map(|vertex| vertices.world_mm[mesh_index(vertex)]),
                );
                planar_push_pull::triangle_element(package, &face_ordinals, index, normal)
            })
            .collect::<Vec<_>>();
        Self::with_elements(vertices, elements)
    }

    /// The overlay of a mesh whose triangles show `elements`, one each.
    pub(crate) fn with_elements(vertices: OverlayVertices, elements: Vec<ElementId>) -> Self {
        let mut by_element = BTreeMap::<_, Vec<_>>::new();
        for (index, element) in elements.iter().enumerate() {
            by_element.entry(element.clone()).or_default().push(index);
        }
        Self {
            vertices,
            elements,
            by_element,
        }
    }

    pub(crate) fn element(&self, triangle: usize) -> &ElementId {
        &self.elements[triangle]
    }

    /// Every triangle when `all`, otherwise those of `elements`; each once,
    /// in mesh order.
    pub(crate) fn triangles(
        &self,
        all: bool,
        elements: &[&ElementId],
    ) -> Box<dyn Iterator<Item = usize> + '_> {
        if all {
            return Box::new(0..self.elements.len());
        }
        let mut triangles = elements
            .iter()
            .filter_map(|element| self.by_element.get(*element))
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        triangles.sort_unstable();
        triangles.dedup();
        Box::new(triangles.into_iter())
    }
}

/// What one occurrence's overlay is worked out from.
#[derive(PartialEq)]
pub(crate) struct OverlayKey {
    /// The part, its placement, the camera, the section and the view direction.
    job: JobKey,
    /// The exact result with the revision it is bound to: an edit or a rebind
    /// works the overlay out again.
    result: ExactResultKey,
    viewport: [u32; 4],
    /// Whether it is the solid an open tool previews rather than the committed one.
    previewed: bool,
}

/// The key of an overlay: one occurrence seen by one camera.
pub(crate) trait OccurrenceKey: PartialEq {
    fn occurrence(&self) -> (DefinitionId, &InstancePath);
}

impl OccurrenceKey for OverlayKey {
    fn occurrence(&self) -> (DefinitionId, &InstancePath) {
        self.job.occurrence()
    }
}

/// The memory an overlay holds.
pub(crate) trait OverlayBytes {
    fn bytes(&self) -> usize;
    /// What the overlay of a part of `triangles` triangles over `vertices` vertices
    /// holds, before it is worked out.
    fn reckoned_bytes(triangles: usize, vertices: usize) -> usize;
}

impl OverlayBytes for OccurrenceOverlay {
    /// Its vertices placed and projected, each triangle's element, and each
    /// triangle's place in its element's list.
    fn bytes(&self) -> usize {
        let screen = self.vertices.screen.as_ref().map_or(0, Vec::capacity);
        let by_element = self
            .by_element
            .values()
            .map(|triangles| size_of::<ElementId>() + triangles.capacity() * size_of::<usize>())
            .sum::<usize>();
        self.vertices.world_mm.capacity() * size_of::<Vec3>()
            + screen * size_of::<Pos2>()
            + self.elements.capacity() * size_of::<ElementId>()
            + by_element
    }

    fn reckoned_bytes(triangles: usize, vertices: usize) -> usize {
        vertices * (size_of::<Vec3>() + size_of::<Pos2>())
            + triangles * (size_of::<ElementId>() + size_of::<usize>())
    }
}

/// The overlays kept from earlier frames, newest first, and those another
/// thread is working out: of exact parts, or (`MeshOverlay`) of mesh bodies.
/// One occurrence's together hold at most `occurrence_bytes`.
pub(crate) struct OccurrenceOverlays<K = OverlayKey, V = OccurrenceOverlay> {
    kept: Vec<(K, Arc<V>)>,
    /// Each with the bytes it is reckoned to hold.
    building: Vec<(K, usize, Receiver<Arc<V>>)>,
    /// Parts with at least this many triangles are worked out elsewhere.
    background_triangles: usize,
    occurrence_bytes: usize,
    #[cfg(test)]
    builds: usize,
    /// While `Some`, the overlays worked out elsewhere reach no frame until
    /// `let_builds_finish`, however soon their threads are done.
    #[cfg(test)]
    held: Option<Vec<Held<Arc<V>>>>,
}

impl<K, V> Default for OccurrenceOverlays<K, V> {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            building: Vec::new(),
            background_triangles: BACKGROUND_OVERLAY_TRIANGLES,
            occurrence_bytes: ketchup_model::tolerance::limits::OCCURRENCE_OVERLAY_BYTES,
            #[cfg(test)]
            builds: 0,
            #[cfg(test)]
            held: None,
        }
    }
}

impl<K: OccurrenceKey, V: OverlayBytes + Send + Sync + 'static> OccurrenceOverlays<K, V> {
    /// The overlay of `key`: kept, worked out now, or — for a part of
    /// `triangles` triangles over `vertices` vertices that may be worked out
    /// `elsewhere` — `None` while another thread works it out.
    pub(crate) fn get(
        &mut self,
        key: K,
        (elsewhere, triangles, vertices): (bool, usize, usize),
        build: impl FnOnce() -> V + Send + 'static,
    ) -> Option<Arc<V>> {
        self.receive();
        if let Some(index) = self.kept.iter().position(|(kept, _)| *kept == key) {
            let kept = self.kept.remove(index);
            let overlay = Arc::clone(&kept.1);
            self.kept.insert(0, kept);
            return Some(overlay);
        }
        if !elsewhere || triangles < self.background_triangles {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            let overlay = Arc::new(build());
            self.keep(key, Arc::clone(&overlay));
            return Some(overlay);
        }
        // A wheel zoom asks for a new camera every frame: no more threads than
        // `KEPT`, the newest camera is started once one of them is done.
        if self.building.len() >= KEPT
            || self.building.iter().any(|(building, ..)| *building == key)
        {
            return None;
        }
        if let Some(bytes) = self.room_for(&key, triangles, vertices) {
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                // Nobody waits for the overlay of a camera or part gone meanwhile.
                Deliver::deliver(&sender, Arc::new(build()));
            });
            #[cfg(test)]
            let receiver = held_back(&mut self.held, receiver);
            self.building.insert(0, (key, bytes, receiver));
        }
        None
    }

    /// The bytes the overlay of `key` is reckoned to hold, if its occurrence has room
    /// for it beside those of its overlays being worked out. Its overlays kept for
    /// other cameras go, oldest first, to make room; this frame paints none of them.
    /// With none being worked out, it always has room.
    fn room_for(&mut self, key: &K, triangles: usize, vertices: usize) -> Option<usize> {
        let occurrence = key.occurrence();
        // An earlier camera's overlay of the same part holds as much as this one will.
        let bytes = self
            .kept
            .iter()
            .find(|(kept, _)| kept.occurrence() == occurrence)
            .map_or_else(
                || V::reckoned_bytes(triangles, vertices),
                |(_, overlay)| overlay.bytes(),
            );
        let building = self
            .building
            .iter()
            .filter(|(building, ..)| building.occurrence() == occurrence)
            .map(|(_, bytes, _)| bytes)
            .sum::<usize>();
        while building + bytes + self.kept_bytes(occurrence) > self.occurrence_bytes {
            let Some(oldest) = self
                .kept
                .iter()
                .rposition(|(kept, _)| kept.occurrence() == occurrence)
            else {
                break;
            };
            self.kept.remove(oldest);
        }
        (building == 0 || building + bytes <= self.occurrence_bytes).then_some(bytes)
    }

    /// The bytes the kept overlays of `occurrence` hold.
    fn kept_bytes(&self, occurrence: (DefinitionId, &InstancePath)) -> usize {
        self.kept
            .iter()
            .filter(|(kept, _)| kept.occurrence() == occurrence)
            .map(|(_, overlay)| overlay.bytes())
            .sum()
    }

    /// Receives the overlays worked out elsewhere; whether any was still
    /// awaited. The frame after one arrives must be painted although nothing
    /// else changed; one no frame paints any more is kept all the same, so
    /// the waiting ends.
    pub(crate) fn poll(&mut self) -> bool {
        let waiting = !self.building.is_empty();
        self.receive();
        waiting
    }

    #[cfg(test)]
    pub(crate) fn is_building(&self) -> bool {
        !self.building.is_empty()
    }

    fn receive(&mut self) {
        let mut index = 0;
        while index < self.building.len() {
            match self.building[index].2.try_recv() {
                Ok(overlay) => {
                    let (key, ..) = self.building.remove(index);
                    self.keep(key, overlay);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.building.remove(index);
                }
                Err(mpsc::TryRecvError::Empty) => index += 1,
            }
        }
    }

    /// Keeps `overlay` as the newest; its occurrence's older ones go, oldest first,
    /// while they and those being worked out hold more than its budget.
    fn keep(&mut self, key: K, overlay: Arc<V>) {
        self.kept.retain(|(kept, _)| *kept != key);
        self.kept.insert(0, (key, overlay));
        self.kept.truncate(KEPT);
        loop {
            let occurrence = self.kept[0].0.occurrence();
            let building = self
                .building
                .iter()
                .filter(|(building, ..)| building.occurrence() == occurrence)
                .map(|(_, bytes, _)| bytes)
                .sum::<usize>();
            if building + self.kept_bytes(occurrence) <= self.occurrence_bytes {
                break;
            }
            let oldest = self
                .kept
                .iter()
                .rposition(|(kept, _)| kept.occurrence() == occurrence)
                .filter(|oldest| *oldest > 0);
            let Some(oldest) = oldest else {
                break;
            };
            self.kept.remove(oldest);
        }
    }

    /// The bytes the kept overlays hold and those being worked out are reckoned to.
    #[cfg(test)]
    pub(crate) fn resident_bytes(&self) -> usize {
        let kept = self.kept.iter().map(|(_, overlay)| overlay.bytes());
        kept.chain(self.building.iter().map(|(_, bytes, _)| *bytes))
            .sum()
    }

    /// Holds one occurrence's overlays to `bytes`.
    #[cfg(test)]
    pub(crate) fn set_occurrence_bytes(&mut self, bytes: usize) {
        self.occurrence_bytes = bytes;
    }

    /// Drops the overlays whose key does not satisfy `wanted`, kept or being worked out.
    pub(crate) fn retain(&mut self, wanted: impl Fn(&K) -> bool) {
        self.kept.retain(|(key, _)| wanted(key));
        self.building.retain(|(key, ..)| wanted(key));
    }

    /// Drops the kept overlays and stops waiting for those worked out
    /// elsewhere, as when the document goes.
    pub(crate) fn clear(&mut self) {
        self.kept.clear();
        self.building.clear();
    }

    /// How many overlays were worked out on this thread rather than kept or
    /// received.
    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.builds
    }

    /// Works every part's overlay out elsewhere, however few its triangles.
    #[cfg(test)]
    pub(crate) fn build_all_elsewhere(&mut self) {
        self.background_triangles = 0;
    }

    /// Waits until the overlays worked out elsewhere have arrived.
    #[cfg(test)]
    pub(crate) fn wait_for_builds(&mut self) {
        for (key, _, receiver) in std::mem::take(&mut self.building) {
            if let Ok(overlay) = receiver.recv() {
                self.keep(key, overlay);
            }
        }
    }

    /// Holds back the overlays worked out elsewhere from now on: no frame
    /// receives one before `let_builds_finish`.
    #[cfg(test)]
    pub(crate) fn hold_builds(&mut self) {
        self.held = Some(Vec::new());
    }

    /// Waits until the overlays held back are done, and leaves them for
    /// `poll` to receive.
    #[cfg(test)]
    pub(crate) fn let_builds_finish(&mut self) {
        let_through(&mut self.held);
    }
}

impl KetchupApp {
    /// While overlays or overlay edges are worked out elsewhere, asks for the
    /// frame that receives them: it must be painted though nothing else
    /// changed. Once all have arrived it asks no more, even when no frame
    /// paints their part any more.
    pub(crate) fn repaint_for_pending_overlays(&self, ctx: &egui::Context) {
        // `|`, not `||`: both are received.
        if self.render.projected_overlay_edges.borrow_mut().poll()
            | self.render.occurrence_overlays.borrow_mut().poll()
            | self.render.mesh_overlays.borrow_mut().poll()
        {
            // egui takes a frame off the delay; 10 ms alone would be now.
            let frame = std::time::Duration::from_secs_f32(ctx.input(|input| input.predicted_dt));
            ctx.request_repaint_after(frame + std::time::Duration::from_millis(10));
        }
    }

    /// The solid drawn in place of the committed one. Without one the overlays of those
    /// previewed before are dropped: no frame shows them again.
    pub(crate) fn previewed_solid_to_project(&self) -> Option<&Rc<ExactCandidate>> {
        let solid = self.live_preview_solid();
        if solid.is_none() {
            let mut overlays = self.render.occurrence_overlays.borrow_mut();
            overlays.retain(|key| !key.previewed);
        }
        solid
    }

    /// `occurrence`'s overlay from `package` placed by `transform`, and its
    /// overlay edges: `None` while another thread projects them.
    pub(crate) fn occurrence_overlay(
        &self,
        occurrence: &ProjectedOccurrence,
        package: &Arc<ExactBodyPackage>,
        transform: Transform,
        view: (Rect, Vec3),
        (previewed, cpu_fill): (bool, bool),
    ) -> Option<PaintedOverlay> {
        let (overlay, job) =
            self.placed_overlay(occurrence, package, transform, view, (previewed, cpu_fill))?;
        let edges = self
            .render
            .projected_overlay_edges
            .borrow_mut()
            .get(job, &overlay.vertices);
        Some((overlay, edges))
    }

    /// `occurrence`'s overlay from `package` placed by `transform`, and what its
    /// overlay edges are projected from. `None` while
    /// another thread works a large part's overlay out; a part the CPU
    /// fills (`cpu_fill`) would vanish meanwhile, so its is worked out here.
    pub(crate) fn placed_overlay(
        &self,
        occurrence: &ProjectedOccurrence,
        package: &Arc<ExactBodyPackage>,
        transform: Transform,
        (rect, forward): (Rect, Vec3),
        (previewed, cpu_fill): (bool, bool),
    ) -> Option<(Arc<OccurrenceOverlay>, OverlayEdgeJob)> {
        let definition_id = occurrence.body.definition_id;
        // The render plan already derived the edges of a part it draws.
        let feature_edges = self
            .render
            .cache
            .exact_overlay_edges(package)
            .unwrap_or_else(|| {
                self.overlay_feature_edges(
                    definition_id,
                    &format!("exact:{}", package.result_fingerprint()),
                    || {
                        (
                            package
                                .vertices()
                                .iter()
                                .map(|vertex| vertex.position_mm.map(|value| value as f32))
                                .collect(),
                            package
                                .triangles()
                                .iter()
                                .map(|triangle| triangle.vertex_indices)
                                .collect(),
                            package
                                .triangles()
                                .iter()
                                .map(|triangle| triangle.face_role)
                                .collect(),
                        )
                    },
                )
            });
        let projector = self.screen_projector(rect);
        let job = OverlayEdgeJob {
            definition_id,
            instance_path: occurrence.instance_path.clone(),
            package: Arc::clone(package),
            feature_edges,
            transform,
            projector,
            section: self.section,
            forward,
        };
        let build = {
            let package = Arc::clone(package);
            let projector = self.section.is_none().then_some(projector);
            move || {
                let vertices = OverlayVertices::new(&package, transform, projector.as_ref());
                OccurrenceOverlay::new(&package, vertices)
            }
        };
        let key = OverlayKey {
            job: job.key(),
            result: package.result_key(),
            viewport: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f32::to_bits),
            previewed,
        };
        let overlay = self.render.occurrence_overlays.borrow_mut().get(
            key,
            (
                !cpu_fill,
                package.triangles().len(),
                package.vertices().len(),
            ),
            build,
        )?;
        Some((overlay, job))
    }
}
