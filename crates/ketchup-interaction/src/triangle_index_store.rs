#![forbid(unsafe_code)]

//! The triangle indices of exact parts, shared by every projection that
//! picks with them and kept across revisions while a part's mesh and
//! placement stay the same: an edit of one part rebinds every package to the
//! new revision, and the other parts keep their indices instead of building
//! them again, which is too slow for the UI thread on the 655k-triangle
//! reference import.

use crate::Vec3;
use crate::triangle_index::TriangleIndex;
use ketchup_model::document::Transform;
use ketchup_model::exact_product::{ExactBodyPackage, ExactResultKey};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// One part's index, empty until it is built.
pub(crate) type SharedTriangleIndex = Arc<OnceLock<TriangleIndex>>;

/// A part's index is dropped once this many projections in a row did not
/// ask for it, so the two viewport projections of one revision and the
/// next revision's keep it, and a dragged part does not pile up indices.
const KEPT_REQUESTS: u64 = 4;

/// Where projections get their parts' triangle indices. A background store
/// builds them on another thread: building them is too slow for the UI
/// thread on the 655k-triangle reference import. Until a part's index is
/// ready its picks test every triangle, so picks are the same either way.
/// Clones share the indices.
#[derive(Clone, Debug)]
pub struct TriangleIndexStore {
    parts: Arc<Mutex<Parts>>,
    background: bool,
    /// How many threads build missing indices; half the cores unless a test
    /// sets it.
    threads: Option<usize>,
}

#[derive(Debug, Default)]
struct Parts {
    requests: u64,
    by_part: BTreeMap<PartKey, Part>,
    /// How many indices were started.
    started: usize,
}

/// A part by what its mesh is made from, the revision its package is bound
/// to aside, the size of the mesh and the bits of its placement.
type PartKey = (ExactResultKey, usize, usize, [u64; 16]);

#[derive(Debug)]
struct Part {
    index: SharedTriangleIndex,
    last_request: u64,
}

impl TriangleIndexStore {
    /// Builds missing indices on another thread.
    #[must_use]
    pub fn background() -> Self {
        Self {
            parts: Arc::default(),
            background: true,
            threads: None,
        }
    }

    /// Builds missing indices before handing them out.
    #[must_use]
    pub fn immediate() -> Self {
        Self {
            parts: Arc::default(),
            background: false,
            threads: None,
        }
    }

    #[cfg(test)]
    fn on_threads(self, threads: usize) -> Self {
        Self {
            threads: Some(threads),
            ..self
        }
    }

    /// The index of each part placed by its transform, in order, and starts
    /// building those not yet built or being built.
    pub(crate) fn indices<'a>(
        &self,
        parts: impl IntoIterator<Item = (&'a Arc<ExactBodyPackage>, Transform)>,
    ) -> Vec<SharedTriangleIndex> {
        let mut store = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        store.requests += 1;
        let request = store.requests;
        let mut missing = Vec::new();
        let mut indices = Vec::new();
        for (package, transform) in parts {
            let key = (
                package.content_key(),
                package.vertices().len(),
                package.triangles().len(),
                transform.matrix().map(f64::to_bits),
            );
            let part = store.by_part.entry(key).or_insert_with(|| {
                let index = SharedTriangleIndex::default();
                missing.push((Arc::clone(package), transform, Arc::clone(&index)));
                Part {
                    index,
                    last_request: request,
                }
            });
            part.last_request = request;
            indices.push(Arc::clone(&part.index));
        }
        store
            .by_part
            .retain(|_, part| part.last_request + KEPT_REQUESTS > request);
        store.started += missing.len();
        drop(store);
        if !missing.is_empty() {
            let threads = self.threads;
            if self.background {
                std::thread::spawn(move || build_all(missing, threads));
            } else {
                build_all(missing, threads);
            }
        }
        indices
    }

    /// Drops every part's index, as when the document goes. An index still
    /// being built is finished for nobody.
    pub fn clear(&self) {
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .by_part
            .clear();
    }
}

type MissingIndex = (Arc<ExactBodyPackage>, Transform, SharedTriangleIndex);

/// Builds `missing` on up to one thread per two cores, the largest part
/// first: one after another they are too slow for the UI thread on the
/// 655k-triangle reference import, with hovers testing every triangle
/// meanwhile; side by side they take about as long as the largest part.
/// The other half of the cores stays free for the frames painted meanwhile.
fn build_all(mut missing: Vec<MissingIndex>, threads: Option<usize>) {
    missing.sort_by_key(|(package, ..)| std::cmp::Reverse(package.triangles().len()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = threads
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(1, std::num::NonZero::get) / 2
        })
        .max(1)
        .min(missing.len());
    let build = || {
        while let Some((package, transform, index)) =
            missing.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
        {
            // Nobody holds an index dropped meanwhile: skip it.
            if Arc::strong_count(index) > 1 {
                index.get_or_init(|| build_index(package, *transform));
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(build);
        }
        build();
    });
}

fn build_index(package: &ExactBodyPackage, transform: Transform) -> TriangleIndex {
    TriangleIndex::build(
        (0..package.triangles().len()).map(|triangle| world_triangle(package, transform, triangle)),
    )
}

/// The corners of one of `package`'s triangles placed by `transform`.
pub(crate) fn world_triangle(
    package: &ExactBodyPackage,
    transform: Transform,
    triangle_index: usize,
) -> [Vec3; 3] {
    package.triangles()[triangle_index]
        .vertex_indices
        .map(|index| {
            let position = package.vertices()[index as usize].position_mm;
            transform
                .affine()
                .transform_point(Vec3::new(position[0], position[1], position[2]))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ray;
    use crate::exact_projection::ExactInteractionProjection;
    use ketchup_model::document::{
        CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
        FeatureKind, OccurrenceId, Snapshot,
    };
    use ketchup_model::exact_product::{ExactFaceRole, ExactResultRegistry};
    use ketchup_model::testing::box_package;

    const DEFINITION: DefinitionId = DefinitionId(1);
    const BODY: FeatureId = FeatureId(2);
    const PARTS: u64 = 19;

    /// Each visible occurrence's package and placement, as projections ask.
    fn parts(
        snapshot: &Snapshot,
        results: &ExactResultRegistry,
    ) -> Vec<(Arc<ExactBodyPackage>, Transform)> {
        let packages = results.render_values(snapshot).collect::<Vec<_>>();
        snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.visible)
            .flat_map(|occurrence| {
                packages
                    .iter()
                    .filter(move |package| package.definition_id() == occurrence.definition_id)
                    .map(move |package| (Arc::clone(package), occurrence.transform))
            })
            .collect()
    }

    fn indices(
        store: &TriangleIndexStore,
        parts: &[(Arc<ExactBodyPackage>, Transform)],
    ) -> Vec<SharedTriangleIndex> {
        store.indices(
            parts
                .iter()
                .map(|(package, transform)| (package, *transform)),
        )
    }

    fn started(store: &TriangleIndexStore) -> usize {
        store
            .parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .started
    }

    /// 19 boxes of 10 mm, 20 mm apart along x, and their results.
    fn boxes() -> (DocumentStore, ExactResultRegistry) {
        let mut commands = vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Box".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: DEFINITION,
                name: "Profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: BODY,
                definition_id: DEFINITION,
                name: "Extrusion".to_owned(),
                kind: FeatureKind::extrusion(FeatureId(1), Dimension::from_decimal("10").unwrap()),
            },
        ];
        commands.extend((0..PARTS).map(|index| CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(index + 1),
            definition_id: DEFINITION,
            name: format!("Box {index}"),
            transform: Transform::from_translation(20.0 * index as f64, 0.0, 0.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        }));
        let mut document = DocumentStore::new();
        document.apply_batch(&CommandBatch::new(commands)).unwrap();
        let before = document.current();
        let package = box_package(
            &before,
            DEFINITION,
            BODY,
            "result",
            &[
                ExactFaceRole::Top,
                ExactFaceRole::Bottom,
                ExactFaceRole::LinearSide,
            ],
        )
        .unwrap();
        let results = ExactResultRegistry::accept(&before, [Arc::new(package)]).unwrap();
        (document, results)
    }

    /// The 19 parts' indices built one after another on one thread and side
    /// by side on four pick the same parts, faces, points and distances for
    /// every ray, also through the boxes' shared edges and corners.
    #[test]
    fn indices_built_on_one_thread_or_four_pick_the_same() {
        let (document, results) = boxes();
        let snapshot = document.current();
        let scanned = ExactInteractionProjection::from_snapshot(&snapshot, &results);
        let built_on = |threads| {
            let store = TriangleIndexStore::immediate().on_threads(threads);
            let projection = ExactInteractionProjection::from_snapshot(&snapshot, &results)
                .with_triangle_index(&store);
            assert_eq!(started(&store), PARTS as usize);
            assert_eq!(
                projection.indexed_occurrence_count(),
                projection.occurrence_count(),
                "{threads} threads left indices unbuilt"
            );
            projection
        };
        let (one, four) = (built_on(1), built_on(4));
        assert_eq!(one.occurrence_count(), PARTS as usize);
        let mut hits = 0;
        for step in 0..=780 {
            let x = -5.0 + 0.5 * f64::from(step);
            for y in [-1.0, 0.0, 2.5, 5.0, 10.0, 11.0] {
                for ray in [
                    Ray::new(Vec3::new(x, y, 30.0), Vec3::new(0.0, 0.0, -1.0)),
                    Ray::new(Vec3::new(x, y - 25.0, 25.0), Vec3::new(1.5, 25.0, -20.0)),
                ] {
                    let ray = ray.unwrap();
                    let picks = one.exact_surface_picks(ray);
                    assert_eq!(four.exact_surface_picks(ray), picks, "ray {ray:?}");
                    assert_eq!(scanned.exact_surface_picks(ray), picks, "ray {ray:?}");
                    hits += usize::from(!picks.is_empty());
                }
            }
        }
        assert!(hits > 1_000, "the rays must reach the boxes: {hits}");
    }

    /// A cleared store, as after the document went, keeps no index: the
    /// next projection builds every part's again.
    #[test]
    fn a_cleared_store_builds_every_index_again() {
        let (document, results) = boxes();
        let parts = parts(&document.current(), &results);
        let store = TriangleIndexStore::immediate();
        let first = indices(&store, &parts);
        store.clear();
        let second = indices(&store, &parts);
        assert_eq!(started(&store), 2 * PARTS as usize);
        for (part, (old, new)) in first.iter().zip(&second).enumerate() {
            assert!(!Arc::ptr_eq(old, new), "part {part} kept its index");
        }
    }

    /// Moving one of 19 parts publishes a revision that rebinds every
    /// package: the 18 others keep the very same indices and only the moved
    /// part's index is built again.
    #[test]
    fn an_edit_of_one_part_keeps_the_other_parts_indices() {
        let (mut document, results) = boxes();
        let before = document.current();
        let store = TriangleIndexStore::immediate();
        let first = indices(&store, &parts(&before, &results));
        assert_eq!(first.len(), PARTS as usize);
        assert_eq!(started(&store), PARTS as usize);

        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceTransform {
                    id: OccurrenceId(1),
                    transform: Transform::from_translation(-30.0, 5.0, 0.0).unwrap(),
                },
            ]))
            .unwrap();
        let after = document.current();
        let rebound = ExactResultRegistry::carried_forward(&after, &results);
        let after_parts = parts(&after, &rebound);
        assert!(
            !Arc::ptr_eq(&after_parts[1].0, &parts(&before, &results)[1].0),
            "the edit rebinds the package to a new one"
        );
        let second = indices(&store, &after_parts);
        assert_eq!(
            started(&store),
            PARTS as usize + 1,
            "only the moved part is built"
        );
        assert!(!Arc::ptr_eq(&first[0], &second[0]));
        for (part, (old, new)) in first.iter().zip(&second).enumerate().skip(1) {
            assert!(Arc::ptr_eq(old, new), "part {part} got a new index");
            assert!(new.get().is_some(), "part {part} has no built index");
        }
    }
}
