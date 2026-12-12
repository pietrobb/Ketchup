#![forbid(unsafe_code)]

use crate::spatial::{
    SPATIAL_INDEX_V1, SnapshotBinding, SpatialIndex, SpatialQueryError, SpatialQueryStats,
    ray_triangle_distance, transformed_bounds,
};
use crate::triangle_index::TriangleIndex;
use crate::{Ray, Vec3};
use ketchup_geometry::linalg::{Affine3, CubicBezier, cross, dot};
use ketchup_geometry::sketch::SolvedSketchRegionProfile;
use ketchup_model::document::{
    DefinitionId, Feature, FeatureId, FeatureKind, InstancePath, ProfileSegment, Snapshot,
    Transform,
};
use ketchup_model::tolerance::{ACCUMULATED_ROUNDING, ROUNDING};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

const NORMAL_EPSILON: f64 = ROUNDING;

pub type CanonicalPlanarProfileMesh = (FeatureId, Vec<[f64; 3]>, Vec<[u32; 3]>);

#[derive(Clone, Debug, PartialEq)]
pub struct MeshSurfaceHit {
    pub definition_id: DefinitionId,
    pub feature_id: FeatureId,
    pub instance_path: InstancePath,
    pub triangle_index: usize,
    pub position_mm: Vec3,
    pub outward_normal: Vec3,
    pub ray_distance_mm: f64,
}

#[derive(Clone, Debug)]
struct MeshGeometry {
    definition_id: DefinitionId,
    feature_id: FeatureId,
    source: MeshSource,
    bounds_mm: [[f64; 3]; 2],
    /// Of the mesh's own triangles, so every placement of the definition and
    /// a moved one use the same index (review 2026-12-02 R1202ac-MESH-1300:
    /// one index per placement, dropped on every move). Built on another
    /// thread; until it is ready picks skip the mesh instead of testing every
    /// triangle, and `indexing_along` tells the caller to try again.
    index: Option<OnceLock<TriangleIndex>>,
}

/// Where a mesh's vertices and triangles are read from.
#[derive(Clone, Debug)]
enum MeshSource {
    /// A mesh body's own, read from the document's feature instead of copied:
    /// a 2.6M-triangle STL is ~63 MB.
    Body(Arc<Feature>),
    /// Triangulated from a profile.
    Surface {
        vertices_mm: Vec<[f64; 3]>,
        triangles: Vec<[u32; 3]>,
    },
}

impl MeshGeometry {
    /// The vertices and triangles; a body source is only ever made of a mesh
    /// body, any other feature would hold none.
    fn parts(&self) -> (&[[f64; 3]], &[[u32; 3]]) {
        match &self.source {
            MeshSource::Body(feature) => match feature.kind() {
                FeatureKind::MeshBody(spec) => (&spec.vertices_mm, &spec.triangles),
                _ => (&[], &[]),
            },
            MeshSource::Surface {
                vertices_mm,
                triangles,
            } => (vertices_mm, triangles),
        }
    }

    fn vertices_mm(&self) -> &[[f64; 3]] {
        self.parts().0
    }

    fn triangles(&self) -> &[[u32; 3]] {
        self.parts().1
    }
}

/// The mesh bodies and their triangle indices that projections built with it
/// share: the hover's and the surface picks' projections of one large STL
/// held a copy and an index each. A body and its index are shared while its
/// feature stays the same `Arc`.
#[derive(Clone, Debug, Default)]
pub struct MeshShare(Arc<Mutex<BTreeMap<DefinitionId, Arc<MeshGeometry>>>>);

impl MeshShare {
    /// Forgets every body and index, as when the document goes.
    pub fn clear(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<DefinitionId, Arc<MeshGeometry>>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A mesh with at least this many triangles gets a triangle index: a pick on
/// a 2.6M-triangle STL tested every triangle, ~190 ms per hover frame.
const INDEXED_MESH_TRIANGLES: usize = 4_096;

#[derive(Clone, Debug)]
struct MeshOccurrence {
    instance_path: InstancePath,
    transform: Transform,
    geometry: Arc<MeshGeometry>,
    /// The inverse of `transform` and how much it can stretch a distance at
    /// most, to ask the mesh's own index; `None` for a singular placement,
    /// whose picks test every triangle.
    to_mesh: Option<(Affine3, f64)>,
    /// Placed mirrored, which turns its triangles' winding inside out.
    mirrored: bool,
}

impl MeshOccurrence {
    /// Picked through its mesh's index, which is not built yet.
    fn indexing(&self) -> bool {
        self.to_mesh.is_some()
            && self
                .geometry
                .index
                .as_ref()
                .is_some_and(|index| index.get().is_none())
    }
}

#[derive(Clone, Copy, Debug)]
struct PhysicalMeshHit<'a> {
    occurrence: &'a MeshOccurrence,
    triangle_index: usize,
    ray_distance_mm: f64,
}

impl PhysicalMeshHit<'_> {
    /// The hit with the placed triangle's normal, `None` on a degenerate
    /// triangle. A mirrored placement turns the winding inside out, so its
    /// normal is turned back to point out (R1202ac-MESH-1300).
    fn surface_hit(&self, ray: Ray) -> Option<MeshSurfaceHit> {
        let occurrence = self.occurrence;
        let [first, second, third] = world_triangle(
            &occurrence.geometry,
            occurrence.transform,
            self.triangle_index,
        );
        let normal = cross(second - first, third - first);
        let length = normal.length();
        if length <= NORMAL_EPSILON {
            return None;
        }
        let outward = if occurrence.mirrored { -1.0 } else { 1.0 };
        Some(MeshSurfaceHit {
            definition_id: occurrence.geometry.definition_id,
            feature_id: occurrence.geometry.feature_id,
            instance_path: occurrence.instance_path.clone(),
            triangle_index: self.triangle_index,
            position_mm: ray.at(self.ray_distance_mm),
            outward_normal: normal * (outward / length),
            ray_distance_mm: self.ray_distance_mm,
        })
    }
}

#[derive(Clone, Debug)]
pub struct MeshInteractionProjection {
    binding: SnapshotBinding,
    occurrences: Vec<MeshOccurrence>,
    occurrence_paths: BTreeSet<InstancePath>,
    spatial_index: SpatialIndex,
}

impl MeshInteractionProjection {
    #[must_use]
    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        Self::from_snapshot_where(snapshot, |_| true)
    }

    #[must_use]
    pub fn from_snapshot_where(
        snapshot: &Snapshot,
        include: impl Fn(&InstancePath) -> bool,
    ) -> Self {
        Self::from_snapshot_sharing(snapshot, include, &MeshShare::default())
    }

    /// The projection of `snapshot`'s `include`d occurrences, with the mesh
    /// bodies and triangle indices of earlier projections built with `share`
    /// that are still current.
    #[must_use]
    pub fn from_snapshot_sharing(
        snapshot: &Snapshot,
        include: impl Fn(&InstancePath) -> bool,
        share: &MeshShare,
    ) -> Self {
        let mut shared = share.lock();
        let geometries = snapshot
            .definitions()
            .filter_map(|definition| {
                let id = definition.id();
                let body = match definition.feature_ids() {
                    [feature_id] => snapshot.shared_feature(*feature_id).and_then(|feature| {
                        match feature.kind() {
                            FeatureKind::MeshBody(spec) => Some((*feature_id, feature, spec)),
                            _ => None,
                        }
                    }),
                    _ => None,
                };
                if let Some((feature_id, feature, spec)) = body {
                    if let Some(kept) = shared.get(&id).filter(|kept| {
                        matches!(&kept.source, MeshSource::Body(kept) if Arc::ptr_eq(kept, feature))
                    }) {
                        return Some((id, Arc::clone(kept)));
                    }
                    let geometry = Arc::new(MeshGeometry {
                        definition_id: id,
                        feature_id,
                        bounds_mm: mesh_bounds(&spec.vertices_mm)?,
                        source: MeshSource::Body(Arc::clone(feature)),
                        index: unbuilt_index(spec.triangles.len()),
                    });
                    shared.insert(id, Arc::clone(&geometry));
                    return Some((id, geometry));
                }
                let (feature_id, vertices_mm, triangles) =
                    crate::profile_surface::canonical_definition_surface(snapshot, id)?;
                let bounds_mm = mesh_bounds(&vertices_mm)?;
                Some((
                    id,
                    Arc::new(MeshGeometry {
                        definition_id: id,
                        feature_id,
                        index: unbuilt_index(triangles.len()),
                        source: MeshSource::Surface {
                            vertices_mm,
                            triangles,
                        },
                        bounds_mm,
                    }),
                ))
            })
            .collect::<BTreeMap<_, _>>();
        shared.retain(|id, kept| {
            geometries
                .get(id)
                .is_some_and(|geometry| Arc::ptr_eq(geometry, kept))
        });
        drop(shared);
        let occurrences = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.visible)
            .filter(|occurrence| include(&occurrence.instance_path))
            .filter_map(|occurrence| {
                let geometry = Arc::clone(geometries.get(&occurrence.definition_id)?);
                let placement = occurrence.transform.affine();
                Some(MeshOccurrence {
                    instance_path: occurrence.instance_path,
                    transform: occurrence.transform,
                    geometry,
                    to_mesh: placement.invert().ok().map(|inverse| {
                        let stretch = inverse
                            .linear
                            .rows
                            .iter()
                            .flatten()
                            .map(|entry| entry * entry)
                            .sum::<f64>()
                            .sqrt();
                        (inverse, stretch)
                    }),
                    mirrored: placement.determinant() < 0.0,
                })
            })
            .collect::<Vec<_>>();
        build_mesh_indices(&occurrences);
        let occurrence_paths = occurrences
            .iter()
            .map(|occurrence| occurrence.instance_path.clone())
            .collect();
        let spatial_index =
            SpatialIndex::build(occurrences.iter().enumerate().map(|(index, occurrence)| {
                (
                    index,
                    transformed_bounds(occurrence.transform, occurrence.geometry.bounds_mm),
                )
            }));
        Self {
            binding: SnapshotBinding::from_snapshot(snapshot),
            occurrences,
            occurrence_paths,
            spatial_index,
        }
    }

    #[must_use]
    pub const fn spatial_index_schema(&self) -> &'static str {
        SPATIAL_INDEX_V1
    }

    #[must_use]
    pub fn is_current(&self, snapshot: &Snapshot) -> bool {
        self.binding.is_current(snapshot)
    }

    #[must_use]
    pub fn occurrence_count(&self) -> usize {
        self.occurrences.len()
    }

    #[must_use]
    pub fn contains_occurrence(&self, instance_path: &InstancePath) -> bool {
        self.occurrence_paths.contains(instance_path)
    }

    #[must_use]
    pub fn shared_geometry_count(&self) -> usize {
        let mut pointers = self
            .occurrences
            .iter()
            .map(|occurrence| Arc::as_ptr(&occurrence.geometry))
            .collect::<Vec<_>>();
        pointers.sort_unstable();
        pointers.dedup();
        pointers.len()
    }

    /// Whether `ray`, widened by `tolerance_mm`, passes a mesh whose index is
    /// still being built: its picks skip that mesh until the index is ready,
    /// so they are not final yet.
    #[must_use]
    pub fn indexing_along(&self, ray: Ray, tolerance_mm: f64) -> bool {
        let tolerance_mm = if tolerance_mm.is_finite() {
            tolerance_mm.max(0.0)
        } else {
            0.0
        };
        self.spatial_index
            .query_ray_with_tolerance(ray, tolerance_mm)
            .0
            .into_iter()
            .any(|index| self.occurrences[index].indexing())
    }

    /// Waits until every mesh's index is built, building any no other
    /// thread is building: for a caller that may wait, unlike a frame.
    pub fn finish_indexing(&self) {
        for occurrence in &self.occurrences {
            if let Some(index) = &occurrence.geometry.index {
                index.get_or_init(|| mesh_index(&occurrence.geometry));
            }
        }
    }

    #[must_use]
    pub fn exact_surface_pick(&self, ray: Ray) -> Option<MeshSurfaceHit> {
        self.exact_surface_pick_with_stats(ray).0
    }

    #[must_use]
    pub fn surface_pick_with_tolerance(
        &self,
        ray: Ray,
        tolerance_mm: f64,
    ) -> Option<MeshSurfaceHit> {
        self.surface_pick_with_tolerance_with_stats(ray, tolerance_mm)
            .0
    }

    #[must_use]
    pub fn exact_surface_pick_with_stats(
        &self,
        ray: Ray,
    ) -> (Option<MeshSurfaceHit>, SpatialQueryStats) {
        self.surface_pick_with_tolerance_with_stats(ray, 0.0)
    }

    fn surface_pick_with_tolerance_with_stats(
        &self,
        ray: Ray,
        tolerance_mm: f64,
    ) -> (Option<MeshSurfaceHit>, SpatialQueryStats) {
        let tolerance_mm = if tolerance_mm.is_finite() {
            tolerance_mm.max(0.0)
        } else {
            0.0
        };
        let (candidate_indices, stats) = self
            .spatial_index
            .query_ray_with_tolerance(ray, tolerance_mm);
        let hit = candidate_indices
            .into_iter()
            .filter_map(|index| hit_occurrence(ray, &self.occurrences[index], tolerance_mm))
            .min_by(|left, right| {
                left.ray_distance_mm
                    .total_cmp(&right.ray_distance_mm)
                    .then_with(|| {
                        left.occurrence
                            .instance_path
                            .cmp(&right.occurrence.instance_path)
                    })
                    .then_with(|| left.triangle_index.cmp(&right.triangle_index))
            });
        let Some(hit) = hit else {
            return (None, stats);
        };
        (hit.surface_hit(ray), stats)
    }

    pub fn exact_surface_picks(&self, ray: Ray) -> Vec<MeshSurfaceHit> {
        let (candidates, _) = self.spatial_index.query_ray_with_tolerance(ray, 0.0);
        let mut hits = candidates
            .into_iter()
            .filter_map(|index| {
                hit_occurrence(ray, &self.occurrences[index], 0.0)?.surface_hit(ray)
            })
            .collect::<Vec<_>>();
        hits.sort_by(|a, b| {
            a.ray_distance_mm
                .total_cmp(&b.ray_distance_mm)
                .then_with(|| a.instance_path.cmp(&b.instance_path))
                .then_with(|| a.triangle_index.cmp(&b.triangle_index))
        });
        hits
    }

    pub fn exact_surface_pick_current(
        &self,
        snapshot: &Snapshot,
        ray: Ray,
    ) -> Result<Option<MeshSurfaceHit>, SpatialQueryError> {
        if !self.is_current(snapshot) {
            return Err(SpatialQueryError::StaleProjection);
        }
        Ok(self.exact_surface_pick(ray))
    }
}

pub fn canonical_planar_profile_mesh(
    snapshot: &Snapshot,
    definition_id: DefinitionId,
) -> Option<CanonicalPlanarProfileMesh> {
    let definition = snapshot.definition(definition_id)?;
    let feature_id = *definition.feature_ids().last()?;
    canonical_profile_feature_mesh(snapshot, feature_id)
}

pub fn canonical_profile_feature_mesh(
    snapshot: &Snapshot,
    feature_id: FeatureId,
) -> Option<CanonicalPlanarProfileMesh> {
    let feature = snapshot.feature(feature_id)?;
    match feature.kind() {
        // A rectangle's prism is its own box, drawn and picked face by face.
        kind if kind.is_axis_aligned_rectangle() => None,
        FeatureKind::Profile {
            segments,
            closed: true,
        } => {
            let (positions, triangles) = segment_profile_mesh(segments)?;
            Some((feature_id, positions, triangles))
        }
        FeatureKind::Sketch(_) => canonical_sketch_feature_mesh(snapshot, feature_id),
        _ => None,
    }
}

pub fn canonical_sketch_profile_mesh(
    snapshot: &Snapshot,
    definition_id: DefinitionId,
) -> Option<CanonicalPlanarProfileMesh> {
    let definition = snapshot.definition(definition_id)?;
    let sketch_feature_id = *definition.feature_ids().last()?;
    canonical_sketch_feature_mesh(snapshot, sketch_feature_id)
}

fn canonical_sketch_feature_mesh(
    snapshot: &Snapshot,
    sketch_feature_id: FeatureId,
) -> Option<CanonicalPlanarProfileMesh> {
    let feature = snapshot.feature(sketch_feature_id)?;
    let definition_id = feature.definition_id();
    let FeatureKind::Sketch(sketch) = feature.kind() else {
        return None;
    };
    let workplane = snapshot.feature(sketch.workplane)?;
    if workplane.definition_id() != definition_id {
        return None;
    }
    let FeatureKind::Workplane(workplane) = workplane.kind() else {
        return None;
    };
    let [region] = sketch.solved_regions().ok()?.try_into().ok()?;
    if !region.holes.is_empty() {
        return None;
    }
    let SolvedSketchRegionProfile::Polyline(points) = region.outer else {
        return None;
    };
    let triangles = oriented_triangles(&points)?;
    let frame = workplane.frame;
    let vertices = points
        .into_iter()
        .map(|point| {
            [
                frame.origin_mm[0] + frame.x_axis[0] * point[0] + frame.y_axis[0] * point[1],
                frame.origin_mm[1] + frame.x_axis[1] * point[0] + frame.y_axis[1] * point[1],
                frame.origin_mm[2] + frame.x_axis[2] * point[0] + frame.y_axis[2] * point[1],
            ]
        })
        .collect();
    Some((sketch_feature_id, vertices, triangles))
}

pub fn segment_profile_mesh(
    segments: &[ProfileSegment],
) -> Option<crate::profile_surface::SurfaceMesh> {
    let points = segment_profile_boundary(segments)?;
    let triangles = oriented_triangles(&points)?;
    Some((
        points
            .into_iter()
            .map(|point| [point[0], point[1], 0.0])
            .collect(),
        triangles,
    ))
}

fn segment_profile_boundary(segments: &[ProfileSegment]) -> Option<Vec<[f64; 2]>> {
    let mut boundary = Vec::new();
    for segment in segments {
        let sampled = match segment {
            ProfileSegment::Line { start_mm, end_mm } => vec![*start_mm, *end_mm],
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => sample_arc(*start_mm, *end_mm, *center_mm, *clockwise)?,
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => (0..=32)
                .map(|step| {
                    CubicBezier::new([*start_mm, *control_1_mm, *control_2_mm, *end_mm])
                        .eval(f64::from(step) / 32.0)
                })
                .collect(),
            // Splines are drawn from the exact kernel's tessellation only.
            ProfileSegment::Spline { .. } => return None,
        };
        if boundary.is_empty() {
            boundary.extend(sampled);
        } else {
            if !same_point(*boundary.last()?, sampled[0]) {
                return None;
            }
            boundary.extend(sampled.into_iter().skip(1));
        }
    }
    if boundary.len() < 4 || !same_point(boundary[0], *boundary.last()?) {
        return None;
    }
    boundary.pop();
    boundary.dedup_by(|left, right| same_point(*left, *right));
    Some(boundary)
}

fn sample_arc(
    start_mm: [f64; 2],
    end_mm: [f64; 2],
    center_mm: [f64; 2],
    clockwise: bool,
) -> Option<Vec<[f64; 2]>> {
    let start_radius = [start_mm[0] - center_mm[0], start_mm[1] - center_mm[1]];
    let end_radius = [end_mm[0] - center_mm[0], end_mm[1] - center_mm[1]];
    let radius = start_radius[0].hypot(start_radius[1]);
    let end_length = end_radius[0].hypot(end_radius[1]);
    if !radius.is_finite()
        || radius <= ROUNDING
        || (radius - end_length).abs() > ACCUMULATED_ROUNDING * radius.max(end_length).max(1.0)
    {
        return None;
    }
    let start_angle = start_radius[1].atan2(start_radius[0]);
    let end_angle = end_radius[1].atan2(end_radius[0]);
    let mut sweep = end_angle - start_angle;
    if clockwise {
        while sweep >= 0.0 {
            sweep -= std::f64::consts::TAU;
        }
    } else {
        while sweep <= 0.0 {
            sweep += std::f64::consts::TAU;
        }
    }
    let steps = ((sweep.abs() / std::f64::consts::TAU * 64.0 - ROUNDING).ceil() as usize).max(1);
    Some(
        (0..=steps)
            .map(|step| {
                let angle = start_angle + sweep * step as f64 / steps as f64;
                [
                    center_mm[0] + radius * angle.cos(),
                    center_mm[1] + radius * angle.sin(),
                ]
            })
            .collect(),
    )
}

fn same_point(left: [f64; 2], right: [f64; 2]) -> bool {
    (left[0] - right[0]).abs() <= ACCUMULATED_ROUNDING
        && (left[1] - right[1]).abs() <= ACCUMULATED_ROUNDING
}

fn oriented_triangles(points: &[[f64; 2]]) -> Option<Vec<[u32; 3]>> {
    let mut triangles = triangulate_polygon(points)?;
    if polygon_area(points) < 0.0 {
        for triangle in &mut triangles {
            triangle.swap(1, 2);
        }
    }
    Some(triangles)
}

fn polygon_area(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(left, right)| left[0] * right[1] - right[0] * left[1])
        .sum::<f64>()
        * 0.5
}

fn triangulate_polygon(points: &[[f64; 2]]) -> Option<Vec<[u32; 3]>> {
    let orientation = polygon_area(points).signum();
    if points.len() < 3 || orientation == 0.0 {
        return None;
    }
    let mut remaining = (0..points.len()).collect::<Vec<_>>();
    let mut triangles = Vec::with_capacity(points.len() - 2);
    while remaining.len() > 3 {
        let mut ear = None;
        for index in 0..remaining.len() {
            let previous = remaining[(index + remaining.len() - 1) % remaining.len()];
            let current = remaining[index];
            let next = remaining[(index + 1) % remaining.len()];
            if triangle_cross(points[previous], points[current], points[next]) * orientation
                <= ROUNDING
            {
                continue;
            }
            if remaining.iter().copied().any(|candidate| {
                candidate != previous
                    && candidate != current
                    && candidate != next
                    && point_in_triangle(
                        points[candidate],
                        points[previous],
                        points[current],
                        points[next],
                    )
            }) {
                continue;
            }
            ear = Some((index, [previous as u32, current as u32, next as u32]));
            break;
        }
        let (index, triangle) = ear?;
        triangles.push(triangle);
        remaining.remove(index);
    }
    triangles.push([
        remaining[0] as u32,
        remaining[1] as u32,
        remaining[2] as u32,
    ]);
    Some(triangles)
}

fn triangle_cross(left: [f64; 2], middle: [f64; 2], right: [f64; 2]) -> f64 {
    (middle[0] - left[0]) * (right[1] - left[1]) - (middle[1] - left[1]) * (right[0] - left[0])
}

fn point_in_triangle(point: [f64; 2], first: [f64; 2], second: [f64; 2], third: [f64; 2]) -> bool {
    let crosses = [
        triangle_cross(first, second, point),
        triangle_cross(second, third, point),
        triangle_cross(third, first, point),
    ];
    let has_negative = crosses.iter().any(|value| *value < -ROUNDING);
    let has_positive = crosses.iter().any(|value| *value > ROUNDING);
    !(has_negative && has_positive)
}

fn mesh_bounds(vertices: &[[f64; 3]]) -> Option<[[f64; 3]; 2]> {
    let first = *vertices.first()?;
    let mut minimum = first;
    let mut maximum = first;
    for vertex in &vertices[1..] {
        for axis in 0..3 {
            minimum[axis] = minimum[axis].min(vertex[axis]);
            maximum[axis] = maximum[axis].max(vertex[axis]);
        }
    }
    Some([minimum, maximum])
}

/// An index to build for a mesh of `triangles`, none for a small one.
fn unbuilt_index(triangles: usize) -> Option<OnceLock<TriangleIndex>> {
    (triangles >= INDEXED_MESH_TRIANGLES).then(OnceLock::new)
}

/// Starts building the unbuilt indices of `occurrences`' meshes on another
/// thread, each mesh once however many times it is placed; one no projection
/// or share holds any more is skipped.
fn build_mesh_indices(occurrences: &[MeshOccurrence]) {
    let mut missing = occurrences
        .iter()
        .filter(|occurrence| {
            occurrence
                .geometry
                .index
                .as_ref()
                .is_some_and(|index| index.get().is_none())
        })
        .map(|occurrence| Arc::clone(&occurrence.geometry))
        .collect::<Vec<_>>();
    missing.sort_unstable_by_key(Arc::as_ptr);
    missing.dedup_by(|left, right| Arc::ptr_eq(left, right));
    if missing.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for geometry in missing {
            if Arc::strong_count(&geometry) > 1
                && let Some(index) = &geometry.index
            {
                index.get_or_init(|| mesh_index(&geometry));
            }
        }
    });
}

/// The index of `geometry`'s own triangles.
fn mesh_index(geometry: &MeshGeometry) -> TriangleIndex {
    TriangleIndex::build(geometry.triangles().iter().map(|triangle| {
        triangle.map(|index| {
            let [x, y, z] = geometry.vertices_mm()[index as usize];
            Vec3::new(x, y, z)
        })
    }))
}

/// The corners of one of `geometry`'s triangles placed by `transform`.
fn world_triangle(geometry: &MeshGeometry, transform: Transform, triangle: usize) -> [Vec3; 3] {
    geometry.triangles()[triangle].map(|index| {
        let position = geometry.vertices_mm()[index as usize];
        transform
            .affine()
            .transform_point(Vec3::new(position[0], position[1], position[2]))
    })
}

fn hit_occurrence<'a>(
    ray: Ray,
    occurrence: &'a MeshOccurrence,
    tolerance_mm: f64,
) -> Option<PhysicalMeshHit<'a>> {
    let hit = |triangle_index: usize| {
        let [first, second, third] =
            world_triangle(&occurrence.geometry, occurrence.transform, triangle_index);
        Some(PhysicalMeshHit {
            occurrence,
            triangle_index,
            ray_distance_mm: ray_triangle_distance_with_tolerance(
                ray,
                first,
                second,
                third,
                tolerance_mm,
            )?,
        })
    };
    let nearest = |left: &PhysicalMeshHit<'a>, right: &PhysicalMeshHit<'a>| {
        left.ray_distance_mm
            .total_cmp(&right.ray_distance_mm)
            .then_with(|| left.triangle_index.cmp(&right.triangle_index))
    };
    // Scanning every triangle of a mesh whose index is still being built took
    // ~0.7 s per hover frame at 10M triangles (R1202ac-MESH-1300); it is
    // skipped until the index is ready, which `indexing_along` reports.
    if occurrence.indexing() {
        return None;
    }
    let index = occurrence
        .geometry
        .index
        .as_ref()
        .and_then(OnceLock::get)
        .zip(occurrence.to_mesh);
    match index {
        // The same half-line in the mesh's own coordinates, its direction
        // left unscaled; the margin grows by the most the inverse stretches a
        // distance, plus rounding of the moved ray, so it keeps every
        // triangle the placed ray passes within `tolerance_mm` of.
        Some((index, (to_mesh, stretch))) => index
            .candidates_within(
                Ray {
                    origin: to_mesh.transform_point(ray.origin),
                    direction: to_mesh.transform_vector(ray.direction),
                },
                tolerance_mm * stretch + ACCUMULATED_ROUNDING,
            )
            .into_iter()
            .filter_map(hit)
            .min_by(nearest),
        None => (0..occurrence.geometry.triangles().len())
            .filter_map(hit)
            .min_by(nearest),
    }
}

fn ray_triangle_distance_with_tolerance(
    ray: Ray,
    first: Vec3,
    second: Vec3,
    third: Vec3,
    tolerance_mm: f64,
) -> Option<f64> {
    if let Some(distance) = ray_triangle_distance(ray, first, second, third) {
        return Some(distance);
    }
    if tolerance_mm <= 0.0 {
        return None;
    }
    let normal = cross(second - first, third - first);
    let denominator = dot(normal, ray.direction);
    if denominator.abs() <= NORMAL_EPSILON {
        return None;
    }
    let distance = dot(normal, first - ray.origin) / denominator;
    if distance < 0.0 || !distance.is_finite() {
        return None;
    }
    let point = ray.at(distance);
    let edge_distance = [
        point_segment_distance(point, first, second),
        point_segment_distance(point, second, third),
        point_segment_distance(point, third, first),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min);
    (edge_distance <= tolerance_mm).then_some(distance)
}

fn point_segment_distance(point: Vec3, start: Vec3, end: Vec3) -> f64 {
    let segment = end - start;
    let length_squared = dot(segment, segment);
    if length_squared <= NORMAL_EPSILON {
        return point.distance(start);
    }
    let parameter = (dot(point - start, segment) / length_squared).clamp(0.0, 1.0);
    point.distance(start + segment * parameter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_model::document::{
        CanonicalCommand, CommandBatch, DocumentStore, MESH_SHEET_SCHEMA_V1, MeshAuthority,
        MeshBodySpec, OccurrenceId,
    };

    /// Projections built with one share pick on the document's own mesh body
    /// and its one triangle index, which an occurrence moved elsewhere keeps
    /// (R1202ac-MESH-1300: each placement had an index of its own, and a move
    /// dropped it).
    #[test]
    fn projections_built_with_one_share_hold_one_body_and_one_index() {
        let mut document = wavy_grid_document();
        let snapshot = document.current();
        let share = MeshShare::default();
        let first = MeshInteractionProjection::from_snapshot_sharing(&snapshot, |_| true, &share);
        let second = MeshInteractionProjection::from_snapshot_sharing(&snapshot, |_| true, &share);
        let (first, second) = (&first.occurrences[0], &second.occurrences[0]);
        assert!(Arc::ptr_eq(&first.geometry, &second.geometry));
        assert!(first.geometry.index.is_some(), "a large mesh is indexed");
        let MeshSource::Body(feature) = &first.geometry.source else {
            panic!("a mesh body is read from its feature");
        };
        assert!(Arc::ptr_eq(
            feature,
            snapshot.shared_feature(FeatureId(1)).unwrap()
        ));

        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceTransform {
                    id: OccurrenceId(1),
                    transform: Transform::from_translation(0.0, 0.0, 0.0).unwrap(),
                },
            ]))
            .unwrap();
        let moved =
            MeshInteractionProjection::from_snapshot_sharing(&document.current(), |_| true, &share);
        let moved = &moved.occurrences[0];
        assert!(
            Arc::ptr_eq(&moved.geometry, &first.geometry),
            "the same body and the same index"
        );
    }

    /// A wavy 80 x 80 grid of 1 mm cells, two triangles each, placed off origin.
    fn wavy_grid_document() -> DocumentStore {
        let size = 80_u32;
        let vertices_mm = (0..=size)
            .flat_map(|row| (0..=size).map(move |column| (row, column)))
            .map(|(row, column)| {
                let (x, y) = (f64::from(column), f64::from(row));
                [x, y, (x * 0.3).sin() * 2.0 + (y * 0.2).cos()]
            })
            .collect();
        let at = move |row: u32, column: u32| row * (size + 1) + column;
        let triangles = (0..size)
            .flat_map(|row| (0..size).map(move |column| (row, column)))
            .flat_map(|(row, column)| {
                [
                    [
                        at(row, column),
                        at(row, column + 1),
                        at(row + 1, column + 1),
                    ],
                    [
                        at(row, column),
                        at(row + 1, column + 1),
                        at(row + 1, column),
                    ],
                ]
            })
            .collect();
        mesh_document(
            vertices_mm,
            triangles,
            Transform::from_translation(100.0, -40.0, 5.0).unwrap(),
        )
    }

    /// A document of one mesh body placed once by `transform`.
    fn mesh_document(
        vertices_mm: Vec<[f64; 3]>,
        triangles: Vec<[u32; 3]>,
        transform: Transform,
    ) -> DocumentStore {
        let mesh = MeshBodySpec {
            look: None,
            schema: MESH_SHEET_SCHEMA_V1.to_owned(),
            vertices_mm,
            triangles,
            authority: MeshAuthority::Authored {
                provenance: "indexed-mesh-fixture".to_owned(),
            },
        };
        let mut document = DocumentStore::new();
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(1),
                    name: "Grid".to_owned(),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(1),
                    definition_id: DefinitionId(1),
                    name: "Mesh".to_owned(),
                    kind: FeatureKind::MeshBody(mesh),
                },
                CanonicalCommand::CreateOccurrence {
                    id: OccurrenceId(1),
                    definition_id: DefinitionId(1),
                    name: "Grid".to_owned(),
                    transform,
                    parent: None,
                    tags: Default::default(),
                    visible: true,
                },
            ]))
            .unwrap();
        document
    }

    /// The projection of `snapshot` with its mesh's index built, and a copy
    /// that scans every triangle.
    fn indexed_and_scanned(
        snapshot: &Snapshot,
    ) -> (MeshInteractionProjection, MeshInteractionProjection) {
        let indexed = MeshInteractionProjection::from_snapshot(snapshot);
        let geometry = &indexed.occurrences[0].geometry;
        let index = geometry.index.as_ref().expect("a large mesh is indexed");
        index.get_or_init(|| mesh_index(geometry));
        let unindexed = Arc::new(MeshGeometry {
            index: None,
            ..MeshGeometry::clone(geometry)
        });
        let mut scanned = indexed.clone();
        for occurrence in &mut scanned.occurrences {
            occurrence.geometry = Arc::clone(&unindexed);
        }
        (indexed, scanned)
    }

    /// `indexed` picks the same triangle, point, normal and distance as
    /// `scanned` for rays aimed at the grid placed by `placement` and just
    /// past its rim; how many picks hit.
    fn picks_match(
        indexed: &MeshInteractionProjection,
        scanned: &MeshInteractionProjection,
        placement: Transform,
    ) -> usize {
        let mut hits = 0;
        for step in 0..60 {
            let x = -1.7 + 1.43 * f64::from(step);
            for y in [-2.0, 0.0, 26.3, 40.0, 79.9, 80.0, 81.0] {
                let target = placement.affine().transform_point(Vec3::new(
                    x,
                    y,
                    (x * 0.3).sin() * 2.0 + (y * 0.2).cos(),
                ));
                for direction in [Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.75, -1.2)] {
                    let ray = Ray::new(target - direction * 30.0, direction).unwrap();
                    let picks = scanned.exact_surface_picks(ray);
                    assert_eq!(indexed.exact_surface_picks(ray), picks, "ray {ray:?}");
                    let near = scanned.surface_pick_with_tolerance(ray, 1.5);
                    assert_eq!(
                        indexed.surface_pick_with_tolerance(ray, 1.5),
                        near,
                        "ray {ray:?}"
                    );
                    hits += usize::from(!picks.is_empty()) + usize::from(near.is_some());
                }
            }
        }
        hits
    }

    /// While a large mesh's index is still being built, a pick does not test
    /// every triangle on the caller's thread (R1202ac-MESH-1300: ~0.7 s per
    /// hover frame at 10M triangles): the ray reports the mesh as indexing and
    /// hits nothing, and once the index is ready it picks what a scan picks.
    #[test]
    fn a_pick_on_a_mesh_still_being_indexed_waits_instead_of_scanning() {
        let snapshot = wavy_grid_document().current();
        let (indexed, scanned) = indexed_and_scanned(&snapshot);
        let geometry = &scanned.occurrences[0].geometry;
        let unbuilt = Arc::new(MeshGeometry {
            index: unbuilt_index(geometry.triangles().len()),
            ..MeshGeometry::clone(geometry)
        });
        let mut indexing = indexed;
        for occurrence in &mut indexing.occurrences {
            occurrence.geometry = Arc::clone(&unbuilt);
        }
        let ray = Ray::new(Vec3::new(130.0, -10.0, 30.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
        let picks = scanned.exact_surface_picks(ray);
        assert!(!picks.is_empty(), "the ray hits the grid");
        assert!(indexing.indexing_along(ray, 1.5));
        assert_eq!(indexing.exact_surface_picks(ray), Vec::new());
        assert_eq!(indexing.surface_pick_with_tolerance(ray, 1.5), None);

        indexing.finish_indexing();
        assert!(!indexing.indexing_along(ray, 1.5));
        assert_eq!(indexing.exact_surface_picks(ray), picks);
    }

    /// The indexed grid picks the same triangle, point and distance as a
    /// scan of every triangle, for rays onto it and rays just past its rim.
    #[test]
    fn an_indexed_mesh_picks_what_a_scan_of_every_triangle_picks() {
        let snapshot = wavy_grid_document().current();
        let (indexed, scanned) = indexed_and_scanned(&snapshot);
        let placement = indexed.occurrences[0].transform;
        let hits = picks_match(&indexed, &scanned, placement);
        assert!(hits > 500, "the rays must reach the grid: {hits}");
    }

    /// The index of the mesh's own triangles picks what a scan picks also for
    /// a placement that turns, stretches and mirrors it: the ray is moved
    /// into the mesh and the pick margin stretched with it.
    #[test]
    fn a_turned_stretched_mirrored_placement_picks_what_a_scan_picks() {
        let (cos, sin) = (30_f64.to_radians().cos(), 30_f64.to_radians().sin());
        let placement = Transform::from_matrix([
            1.5 * cos,
            sin,
            0.0,
            100.0,
            1.5 * sin,
            -cos,
            0.0,
            -40.0,
            0.0,
            0.0,
            0.8,
            5.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ])
        .unwrap();
        let mut document = wavy_grid_document();
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceTransform {
                    id: OccurrenceId(1),
                    transform: placement,
                },
            ]))
            .unwrap();
        let (indexed, scanned) = indexed_and_scanned(&document.current());
        assert!(indexed.occurrences[0].mirrored);
        let hits = picks_match(&indexed, &scanned, placement);
        assert!(hits > 500, "the rays must reach the grid: {hits}");
    }

    /// A box placed mirrored still reports its faces' normals pointing out
    /// of it (R1202ac-MESH-1300: they pointed in).
    #[test]
    fn a_mirrored_box_picks_normals_pointing_out() {
        let vertices_mm = (0..8)
            .map(|corner| [0, 1, 2].map(|axis| f64::from((corner >> axis) & 1) * 10.0))
            .collect();
        let triangles = vec![
            [0, 2, 3],
            [0, 3, 1],
            [4, 5, 7],
            [4, 7, 6],
            [0, 1, 5],
            [0, 5, 4],
            [2, 6, 7],
            [2, 7, 3],
            [0, 4, 6],
            [0, 6, 2],
            [1, 3, 7],
            [1, 7, 5],
        ];
        let mut mirror = *Transform::from_translation(50.0, 0.0, 0.0)
            .unwrap()
            .matrix();
        mirror[0] = -1.0;
        let document = mesh_document(
            vertices_mm,
            triangles,
            Transform::from_matrix(mirror).unwrap(),
        );
        let projection = MeshInteractionProjection::from_snapshot(&document.current());
        for (origin, direction, outward) in [
            ([45.0, 5.0, 30.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0]),
            ([60.0, 5.0, 5.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([30.0, 5.0, 5.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ] {
            let ray = Ray::new(Vec3::from(origin), Vec3::from(direction)).unwrap();
            let hit = projection
                .exact_surface_pick(ray)
                .expect("the ray hits the box");
            assert!(
                dot(hit.outward_normal, Vec3::from(outward)) > 0.999,
                "ray {ray:?}: {:?}",
                hit.outward_normal
            );
        }
    }

    /// A projection that reuses the body and index another projection built
    /// through the share picks exactly what a projection of its own picks,
    /// also after the occurrence moves.
    #[test]
    fn a_shared_projection_picks_what_its_own_projection_picks() {
        let mut document = wavy_grid_document();
        let share = MeshShare::default();
        for moved in [false, true] {
            if moved {
                document
                    .apply_batch(&CommandBatch::new(vec![
                        CanonicalCommand::SetOccurrenceTransform {
                            id: OccurrenceId(1),
                            transform: Transform::from_translation(107.0, -43.0, 7.0).unwrap(),
                        },
                    ]))
                    .unwrap();
            }
            let snapshot = document.current();
            let first =
                MeshInteractionProjection::from_snapshot_sharing(&snapshot, |_| true, &share);
            let shared =
                MeshInteractionProjection::from_snapshot_sharing(&snapshot, |_| true, &share);
            let own = MeshInteractionProjection::from_snapshot(&snapshot);
            for projection in [&first, &shared, &own] {
                projection.finish_indexing();
            }
            let mut hits = 0;
            for step in 0..40 {
                let x = 95.0 + 2.17 * f64::from(step);
                for y in [-43.0, -40.0, -11.3, 0.0, 36.6, 40.0, 44.0] {
                    for ray in [
                        Ray::new(Vec3::new(x, y, 30.0), Vec3::new(0.0, 0.0, -1.0)),
                        Ray::new(
                            Vec3::new(x - 20.0, y - 15.0, 30.0),
                            Vec3::new(1.0, 0.75, -1.2),
                        ),
                    ] {
                        let ray = ray.unwrap();
                        let picks = own.exact_surface_picks(ray);
                        assert_eq!(first.exact_surface_picks(ray), picks, "ray {ray:?}");
                        assert_eq!(shared.exact_surface_picks(ray), picks, "ray {ray:?}");
                        let near = own.surface_pick_with_tolerance(ray, 1.5);
                        assert_eq!(
                            shared.surface_pick_with_tolerance(ray, 1.5),
                            near,
                            "ray {ray:?}"
                        );
                        hits += usize::from(!picks.is_empty()) + usize::from(near.is_some());
                    }
                }
            }
            assert!(
                hits > 300,
                "the rays must reach the grid (moved {moved}): {hits}"
            );
        }
    }
}
