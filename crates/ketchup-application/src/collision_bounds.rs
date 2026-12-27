//! Certified canonical envelopes for rejection only; never collision evidence.
use ketchup_model::document::{
    DefinitionId, FeatureId, FeatureKind, ImportedExactBodySpec, Snapshot,
};
use ketchup_model::exact_brep_graph::{
    ExactBRepChamferMode, ExactBRepGraph, ExactBRepNodeId, ExactBRepOperation,
    ExactBRepPlanarGeometry, ExactBRepPlanarLoop, ExactBRepPlanarSegment, ExactBRepProfileId,
    ExactBRepSpatialPath, ExactBRepSpatialPathSegment,
};
use ketchup_model::tolerance::limits;
use std::collections::BTreeMap;

/// A profile's position in the graph's profiles and in every per-profile list.
fn profile_index(profile: ExactBRepProfileId) -> usize {
    profile.0 as usize
}

fn node_index(node: ExactBRepNodeId) -> usize {
    node.0 as usize
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds([[f64; 3]; 2]);

// Large guard over the handful of products/sums per operation. Track absolute
// intermediate magnitudes (not just output coordinates) to cover cancellation,
// and propagate accumulated error through every affine transform.
const ROUNDING: f64 = 64.0 * f64::EPSILON;

/// Largest coordinate magnitude a boundary can reach (line ends, the full
/// circle of an arc, the control polygon that contains a cubic) and the
/// radius mismatch of its arcs, which their producer bounds do not include.
fn segments_scale(segments: &[ExactBRepPlanarSegment]) -> Option<(f64, f64)> {
    let mut scale: f64 = 1.0;
    let mut slack: f64 = 0.0;
    for segment in segments {
        let reach = match segment {
            ExactBRepPlanarSegment::Line {
                start_bits,
                end_bits,
            } => [start_bits, end_bits]
                .into_iter()
                .flatten()
                .map(|bits| f64::from_bits(*bits).abs())
                .fold(0.0, f64::max),
            ExactBRepPlanarSegment::CircularArc {
                start_bits,
                end_bits,
                center_bits,
                ..
            } => {
                let [start, end, center] =
                    [start_bits, end_bits, center_bits].map(|bits| bits.map(f64::from_bits));
                let start_radius = (start[0] - center[0]).hypot(start[1] - center[1]);
                let end_radius = (end[0] - center[0]).hypot(end[1] - center[1]);
                slack = slack.max((start_radius - end_radius).abs());
                circle_scale(*center_bits, start_radius.max(end_radius).to_bits())
            }
            ExactBRepPlanarSegment::CubicBezier {
                start_bits,
                control_1_bits,
                control_2_bits,
                end_bits,
            } => [start_bits, control_1_bits, control_2_bits, end_bits]
                .into_iter()
                .flatten()
                .map(|bits| f64::from_bits(*bits).abs())
                .fold(0.0, f64::max),
        };
        if !reach.is_finite() || !slack.is_finite() {
            return None;
        }
        scale = scale.max(reach);
    }
    Some((scale, slack))
}

fn circle_scale(center: [u64; 2], radius: u64) -> f64 {
    center
        .map(f64::from_bits)
        .into_iter()
        .map(f64::abs)
        .fold(1.0, f64::max)
        + f64::from_bits(radius).abs()
}

fn loop_scale(boundary: &ExactBRepPlanarLoop) -> Option<(f64, f64)> {
    match boundary {
        ExactBRepPlanarLoop::Boundary { segments } => segments_scale(segments),
        ExactBRepPlanarLoop::Circle {
            center_bits,
            radius_bits,
        } => Some((circle_scale(*center_bits, *radius_bits), 0.0)),
    }
}

fn profile_scale(geometry: &ExactBRepPlanarGeometry) -> Option<(f64, f64)> {
    match geometry {
        ExactBRepPlanarGeometry::Boundary {
            closed: true,
            segments,
        } => segments_scale(segments),
        ExactBRepPlanarGeometry::Circle {
            center_bits,
            radius_bits,
        } => Some((circle_scale(*center_bits, *radius_bits), 0.0)),
        ExactBRepPlanarGeometry::Region { outer, holes } => {
            let scale = loop_scale(outer)?;
            for hole in holes {
                loop_scale(hole)?;
            }
            Some(scale)
        }
        _ => None,
    }
}

fn affine_scale(matrix: [f64; 16], magnitude: f64, error: f64) -> Option<(f64, f64)> {
    if !matrix.iter().all(|x| x.is_finite()) || matrix[12..] != [0.0, 0.0, 0.0, 1.0] {
        return None;
    }
    let norm = (0..3)
        .map(|axis| (0..3).map(|j| matrix[4 * axis + j].abs()).sum::<f64>())
        .fold(1.0, f64::max)
        * (1.0 + ROUNDING);
    let translation = [matrix[3], matrix[7], matrix[11]]
        .into_iter()
        .map(f64::abs)
        .fold(0.0, f64::max);
    let magnitude = (norm * magnitude + translation).max(1.0) * (1.0 + ROUNDING);
    let error = norm * error + ROUNDING * magnitude;
    (magnitude.is_finite() && error.is_finite()).then_some((magnitude, error))
}

/// The roundoff of the trigonometry behind a swept or revolved envelope, the
/// radius mismatch of its profile's arcs and the surface fit.
fn swept_error(magnitude: f64, slack: f64) -> Option<f64> {
    let error = 16.0 * ROUNDING * magnitude
        + 2.0 * slack
        + ketchup_model::tolerance::SWEPT_ENVELOPE_MARGIN_MM;
    error.is_finite().then_some(error)
}

/// Largest coordinate magnitude a spatial path can reach: line ends, the
/// whole sphere of an arc's circle, the control points that contain a cubic.
fn spatial_path_reach(path: &ExactBRepSpatialPath) -> Option<f64> {
    let largest = |points: &[&[u64; 3]]| {
        points
            .iter()
            .flat_map(|point| point.iter())
            .map(|bits| f64::from_bits(*bits).abs())
            .fold(0.0, f64::max)
    };
    let mut reach: f64 = 1.0;
    for segment in &path.segments {
        reach = reach.max(match segment {
            ExactBRepSpatialPathSegment::Line {
                start_bits,
                end_bits,
            } => largest(&[start_bits, end_bits]),
            ExactBRepSpatialPathSegment::CircularArc {
                start_bits,
                center_bits,
                ..
            } => {
                let [start, center] =
                    [start_bits, center_bits].map(|bits| bits.map(f64::from_bits));
                let radius = (0..3)
                    .map(|axis| (start[axis] - center[axis]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                largest(&[center_bits]) + radius * (1.0 + ROUNDING)
            }
            ExactBRepSpatialPathSegment::CubicBezier {
                start_bits,
                control_1_bits,
                control_2_bits,
                end_bits,
            } => largest(&[start_bits, control_1_bits, control_2_bits, end_bits]),
        });
    }
    reach.is_finite().then_some(reach)
}

fn supported_operation(operation: &ExactBRepOperation) -> bool {
    matches!(
        operation,
        ExactBRepOperation::Extrude { .. }
            | ExactBRepOperation::ProfileCut { .. }
            | ExactBRepOperation::RigidTransform { .. }
            | ExactBRepOperation::Boolean { .. }
            | ExactBRepOperation::Revolve { .. }
            | ExactBRepOperation::SpatialSweep { .. }
            | ExactBRepOperation::EdgeFinish { .. }
    )
}

/// How far a fillet or chamfer may reach past its target's box: a chamfer
/// face joins two points of the target's faces, so it stays inside the box;
/// a fillet lies on balls of its radius that touch the target's faces, so
/// within twice its largest radius of them.
fn finish_reach(operation: &ExactBRepOperation) -> Option<f64> {
    let ExactBRepOperation::EdgeFinish {
        amount_bits,
        fillet_radius_stations,
        chamfer_mode,
        ..
    } = operation
    else {
        return None;
    };
    let second = match chamfer_mode {
        ExactBRepChamferMode::TwoDistance {
            second_distance_bits,
        } => Some(*second_distance_bits),
        ExactBRepChamferMode::Symmetric | ExactBRepChamferMode::DistanceAngle { .. } => None,
    };
    let reach = fillet_radius_stations
        .iter()
        .map(|station| station.radius_bits)
        .chain([*amount_bits])
        .chain(second)
        .map(f64::from_bits)
        .try_fold(0.0_f64, |reach, length| {
            (length.is_finite() && length >= 0.0).then(|| reach.max(length))
        })?;
    Some(2.0 * reach * (1.0 + ROUNDING))
}

pub(super) fn certified_bounds(graph: &ExactBRepGraph) -> Option<Bounds> {
    if !graph
        .nodes
        .iter()
        .all(|node| supported_operation(&node.operation))
    {
        return None;
    }
    // This API validates the entire graph. Its envelopes alone are NOT safe for
    // every operation: Shell/FaceOffset may grow solids, and an EdgeFinish
    // keeps its target's envelope, so its reach is added below.
    let bounds = graph.producer_bounds_mm().ok()??;
    let scales = graph
        .profiles
        .iter()
        .map(|p| profile_scale(&p.geometry))
        .collect::<Option<Vec<_>>>()?;
    let mut errors: Vec<(f64, f64)> = Vec::with_capacity(graph.nodes.len());
    for node in &graph.nodes {
        let (magnitude, error) = match &node.operation {
            ExactBRepOperation::Extrude {
                profile, interval, ..
            } => {
                let [origin, x_axis, y_axis, _] =
                    graph.profiles[profile_index(*profile)].frame().to_vectors();
                let (scale, slack) = scales[profile_index(*profile)];
                let distance = interval.start_mm().abs().max(interval.end_mm().abs());
                let magnitude = (0..3)
                    .map(|axis| {
                        origin[axis].abs()
                            + (x_axis[axis].abs() + y_axis[axis].abs()) * scale
                            + interval.direction()[axis].abs() * distance
                    })
                    .fold(1.0, f64::max)
                    * (1.0 + ROUNDING);
                // The frame axes are unit vectors, so a radius mismatch moves
                // the solid by at most that much along each axis.
                (magnitude, ROUNDING * magnitude + 2.0 * slack)
            }
            // A point of the profile turns about an axis point at its own
            // distance from it, at most 3 * reach, and the axis point lies
            // within 2 * reach of the frame origin.
            ExactBRepOperation::Revolve {
                profile,
                axis_start_bits,
                axis_end_bits,
                ..
            } => {
                let [origin, ..] = graph.profiles[profile_index(*profile)].frame().to_vectors();
                let (scale, slack) = scales[profile_index(*profile)];
                let reach = [axis_start_bits, axis_end_bits]
                    .into_iter()
                    .flatten()
                    .map(|bits| f64::from_bits(*bits).abs())
                    .fold(scale, f64::max);
                let magnitude = (origin.iter().map(|value| value.abs()).fold(1.0, f64::max)
                    + 5.0 * reach)
                    * (1.0 + ROUNDING);
                (magnitude, swept_error(magnitude, slack)?)
            }
            // Every point of the solid lies within the profile's reach of its
            // path, which lies inside the points the path reaches. The tip of
            // a mitre, which only a fixed up direction makes, lies farther out.
            ExactBRepOperation::SpatialSweep {
                profile,
                path,
                up_bits,
            } => {
                let (scale, slack) = scales[profile_index(*profile)];
                let tip = up_bits.map_or(1.0, |_| {
                    (limits::MITRE_TURN_DEGREES / 2.0)
                        .to_radians()
                        .cos()
                        .recip()
                });
                let magnitude =
                    (spatial_path_reach(path)? + 2.0 * scale * tip).max(1.0) * (1.0 + ROUNDING);
                (magnitude, swept_error(magnitude, slack)?)
            }
            ExactBRepOperation::ProfileCut { target, .. } => errors[node_index(*target)],
            ExactBRepOperation::EdgeFinish { target, .. } => {
                let (magnitude, error) = errors[node_index(*target)];
                let reach = finish_reach(&node.operation)?;
                ((magnitude + reach) * (1.0 + ROUNDING), error + reach)
            }
            ExactBRepOperation::Boolean { target, tool, .. } => {
                let l = errors[node_index(*target)];
                let r = errors[node_index(*tool)];
                (l.0.max(r.0), l.1.max(r.1))
            }
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } => {
                let (magnitude, error) = errors[node_index(*target)];
                affine_scale(matrix_bits.map(f64::from_bits), magnitude, error)?
            }
            // Reject the entire certification, including unsupported ancestors
            // of otherwise safe cuts/transforms. Native queries remain available.
            _ => return None,
        };
        if !magnitude.is_finite() || !error.is_finite() {
            return None;
        }
        errors.push((magnitude, error));
    }
    let error = errors.last()?.1;
    Bounds::expanded(bounds, error)
}

/// Each graph's box in its own frame: certified from its operations, or for a
/// bought part from the bounds its feature recorded. `graph_indices` maps each
/// body's definition and producing feature to its graph.
pub(super) fn local_bounds(
    snapshot: &Snapshot,
    graphs: &[ExactBRepGraph],
    graph_indices: &BTreeMap<(DefinitionId, FeatureId), usize>,
) -> Vec<Option<Bounds>> {
    let mut producers = vec![None; graphs.len()];
    for ((_, producer), index) in graph_indices {
        producers[*index] = Some(*producer);
    }
    graphs
        .iter()
        .zip(&producers)
        .map(|(graph, producer)| {
            certified_bounds(graph).or_else(|| match snapshot.feature((*producer)?)?.kind() {
                FeatureKind::ImportedExactBody(spec) => imported_bounds(graph, spec),
                _ => None,
            })
        })
        .collect()
}

/// A bought part's box, from the bounds its import recorded in the part's own
/// frame; the occurrence's transform already holds where the source assembly
/// places the part, and [`Bounds::world`] carries all 8 corners through it.
/// Only for a graph that is that body alone, read from the source and result
/// the feature names; nothing new is stored.
pub(super) fn imported_bounds(
    graph: &ExactBRepGraph,
    spec: &ImportedExactBodySpec,
) -> Option<Bounds> {
    let [node] = graph.nodes.as_slice() else {
        return None;
    };
    let ExactBRepOperation::ImportedExact {
        source_sha256,
        result_fingerprint,
        source_part_index,
        ..
    } = &node.operation
    else {
        return None;
    };
    if *source_sha256 != spec.source_sha256
        || *result_fingerprint != spec.result_fingerprint
        || *source_part_index != spec.source_part_index
    {
        return None;
    }
    let magnitude = spec
        .bounds_mm
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(1.0, f64::max)
        * (1.0 + ROUNDING);
    Bounds::expanded(
        spec.bounds_mm,
        ROUNDING * magnitude + ketchup_model::tolerance::IMPORTED_BOUNDS_MARGIN_MM,
    )
}

impl Bounds {
    pub(super) fn coordinates(self) -> [[f64; 3]; 2] {
        self.0
    }

    fn expanded(mut bounds: [[f64; 3]; 2], margin: f64) -> Option<Self> {
        for coordinate in &mut bounds[0] {
            *coordinate = (*coordinate - margin).next_down();
        }
        for coordinate in &mut bounds[1] {
            *coordinate = (*coordinate + margin).next_up();
        }
        (bounds.iter().flatten().all(|x| x.is_finite())
            && (0..3).all(|axis| bounds[0][axis] <= bounds[1][axis]))
        .then_some(Self(bounds))
    }

    pub(super) fn world(self, matrix: [f64; 16], tolerance: f64) -> Option<Self> {
        if !tolerance.is_finite() || tolerance < 0.0 {
            return None;
        }
        let magnitude = self.0.iter().flatten().map(|x| x.abs()).fold(1.0, f64::max);
        let (_, error) = affine_scale(matrix, magnitude, 0.0)?;
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for x in [self.0[0][0], self.0[1][0]] {
            for y in [self.0[0][1], self.0[1][1]] {
                for z in [self.0[0][2], self.0[1][2]] {
                    let [lower, upper] = &mut bounds;
                    for ((lower, upper), row) in lower
                        .iter_mut()
                        .zip(upper.iter_mut())
                        .zip(matrix.chunks_exact(4))
                    {
                        let value = row[0] * x + row[1] * y + row[2] * z + row[3];
                        if !value.is_finite() {
                            return None;
                        }
                        *lower = (*lower).min(value);
                        *upper = (*upper).max(value);
                    }
                }
            }
        }
        Self::expanded(bounds, tolerance + error)
    }

    #[cfg(test)]
    fn separated(self, other: Self) -> bool {
        (0..3).any(|axis| self.0[1][axis] < other.0[0][axis] || other.0[1][axis] < self.0[0][axis])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_model::document::*;
    use ketchup_model::exact_brep_graph::{ExactBRepNodeId, ExactBRepProfileId};
    use ketchup_model::tolerance::TolerancePolicy;

    fn graph(points: Vec<[f64; 2]>) -> ExactBRepGraph {
        let mut document = DocumentStore::new();
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(1),
                    name: "Part".into(),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(1),
                    definition_id: DefinitionId(1),
                    name: "Profile".into(),
                    kind: FeatureKind::polygon(&points),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(2),
                    definition_id: DefinitionId(1),
                    name: "Solid".into(),
                    kind: FeatureKind::extrusion(FeatureId(1), Dimension::new("10", 10.0).unwrap()),
                },
            ]))
            .unwrap();
        ExactBRepGraph::from_snapshot(&document.current(), DefinitionId(1), FeatureId(2)).unwrap()
    }

    fn square() -> ExactBRepGraph {
        graph(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]])
    }

    fn world(bounds: Bounds, x: f64) -> Bounds {
        bounds
            .world(
                *Transform::from_translation(x, 0.0, 0.0).unwrap().matrix(),
                TolerancePolicy::default().linear_mm(),
            )
            .unwrap()
    }

    #[test]
    fn certified_canonical_bounds_safely_reject_separated_solids() {
        let bounds = certified_bounds(&square()).unwrap();
        assert!(world(bounds, 0.0).separated(world(bounds, 20.0)));
        assert!(!world(bounds, 0.0).separated(world(bounds, 9.0)));
    }

    #[test]
    fn sloped_false_positive_remains_a_native_candidate() {
        let left = certified_bounds(&graph(vec![[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]])).unwrap();
        let right = certified_bounds(&graph(vec![[10.0, 10.0], [1.0, 10.0], [10.0, 1.0]])).unwrap();
        assert!(!world(left, 0.0).separated(world(right, 0.0)));
    }

    #[test]
    fn touching_and_tolerance_boundary_are_not_rejected() {
        let bounds = certified_bounds(&square()).unwrap();
        let epsilon = TolerancePolicy::default().linear_mm();
        for offset in [10.0, 10.0 + epsilon, 10.0 + 2.0 * epsilon] {
            assert!(!world(bounds, 0.0).separated(world(bounds, offset)));
        }
        assert!(world(bounds, 0.0).separated(world(bounds, 10.0 + 4.0 * epsilon)));
    }

    /// The 10 mm square board with the edges of its top face finished.
    fn finished(kind: EdgeFinishKind, amount: f64) -> ExactBRepGraph {
        let points = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let length = |value: f64| Dimension::new(value.to_string(), value).unwrap();
        let mut document = DocumentStore::new();
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(1),
                    name: "Part".into(),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(1),
                    definition_id: DefinitionId(1),
                    name: "Profile".into(),
                    kind: FeatureKind::polygon(&points),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(2),
                    definition_id: DefinitionId(1),
                    name: "Solid".into(),
                    kind: FeatureKind::extrusion(FeatureId(1), length(10.0)),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(3),
                    definition_id: DefinitionId(1),
                    name: "Finish".into(),
                    kind: FeatureKind::EdgeFinish {
                        target: FeatureId(2),
                        edges: vec![EdgeRef::Named(ProfileEdgeReference {
                            first: ProfileFaceReference::End,
                            second: ProfileFaceReference::Start,
                        })],
                        kind,
                        amount: length(amount),
                        fillet_radius_stations: Vec::new(),
                        chamfer_mode: ChamferMode::Symmetric,
                        chamfer_edge_sides: Vec::new(),
                    },
                },
            ]))
            .unwrap();
        ExactBRepGraph::from_snapshot(&document.current(), DefinitionId(1), FeatureId(3)).unwrap()
    }

    // Rounded or bevelled boards (a worktop's corners) were paired with every
    // body of the model, so a 20-part kitchen ran 186 exact checks and its
    // shop exports ran out of time. A chamfer face joins two points of the
    // target's faces, so it stays in the target's box; a fillet lies on balls
    // of its radius touching those faces, so within twice the radius of it.
    #[test]
    fn a_filleted_or_chamfered_solid_is_bounded_by_its_target_grown_by_twice_the_finish() {
        let plain = certified_bounds(&square()).unwrap().coordinates();
        for (graph, reach) in [
            (finished(EdgeFinishKind::Fillet, 2.0), 2.0),
            (finished(EdgeFinishKind::Chamfer, 2.5), 2.5),
        ] {
            let bounds = certified_bounds(&graph).expect("a finished solid has bounds");
            let [lower, upper] = bounds.coordinates();
            for axis in 0..3 {
                assert!(lower[axis] <= plain[0][axis] - 2.0 * reach);
                assert!(upper[axis] >= plain[1][axis] + 2.0 * reach);
                assert!(lower[axis] > plain[0][axis] - 2.0 * reach - 1e-6);
            }
            assert!(world(bounds, 0.0).separated(world(bounds, 10.0 + 4.0 * reach + 1e-3)));
            assert!(!world(bounds, 0.0).separated(world(bounds, 10.0 + 4.0 * reach)));
        }
    }

    #[test]
    fn unsupported_operations_and_invalid_graphs_fall_back() {
        for operation in [
            ExactBRepOperation::Shell {
                target: ExactBRepNodeId(0),
                removed_faces: vec![],
                thickness_bits: 1.0_f64.to_bits(),
                direction: ketchup_model::exact_brep_graph::ExactBRepShellDirection::Inward,
                profile_faces: Vec::new(),
                name: None,
            },
            ExactBRepOperation::PlanarOffset {
                profile: ExactBRepProfileId(0),
                distance_bits: 1.0_f64.to_bits(),
            },
            ExactBRepOperation::Sweep {
                profile: ExactBRepProfileId(0),
                path: ExactBRepProfileId(0),
            },
            ExactBRepOperation::ImportedExact {
                source_sha256: [0; 32],
                source_byte_len: 1,
                result_fingerprint: "unknown".into(),
                source_format: Default::default(),
                source_part_index: None,
            },
        ] {
            let mut graph = square();
            assert!(!supported_operation(&operation));
            graph.nodes[0].operation = operation;
            assert!(certified_bounds(&graph).is_none());
        }
        let mut invalid = square();
        invalid.nodes.clear();
        assert!(certified_bounds(&invalid).is_none());
    }

    // Bought parts had no box, so each was paired with every body of the
    // model; the bounds their import recorded now reject the pairs apart, and
    // still keep the ones that touch or overlap.
    #[test]
    fn an_imported_part_is_bounded_by_the_bounds_its_import_recorded() {
        let mut graph = square();
        graph.nodes.truncate(1);
        graph.nodes[0].operation = ExactBRepOperation::ImportedExact {
            source_sha256: [7; 32],
            source_byte_len: 1,
            result_fingerprint: "0123456789abcdef".into(),
            source_format: Default::default(),
            source_part_index: Some(0),
        };
        graph.reseal_for_testing().unwrap();
        // The graph alone has no box: nothing about the body is stored in it.
        assert!(certified_bounds(&graph).is_none());
        let spec = ImportedExactBodySpec {
            schema: "test".into(),
            import_id: ketchup_model::import::ImportId(1),
            source_sha256: [7; 32],
            source_byte_len: 1,
            source_part_index: Some(0),
            result_fingerprint: "0123456789abcdef".into(),
            body_kind: BodyKind::Solid,
            solid_count: 1,
            topology_counts: None,
            area_mm2: 600.0,
            volume_mm3: 1000.0,
            bounds_mm: [[0.0; 3], [10.0; 3]],
            backend: "occt-test".into(),
            tolerance: "test-tolerance".into(),
            source_placement: None,
            repairs: Vec::new(),
        };
        let part = imported_bounds(&graph, &spec).unwrap();
        assert!(part.coordinates()[0].iter().all(|value| *value <= 0.0));
        assert!(part.coordinates()[1].iter().all(|value| *value >= 10.0));
        let board = certified_bounds(&square()).unwrap();
        assert!(world(part, 0.0).separated(world(board, 11.0)));
        // Touching (10) and overlapping boards are still measured.
        for overlapping in [10.0, 9.0, -5.0] {
            assert!(!world(part, 0.0).separated(world(board, overlapping)));
        }
        // A part turned by its occurrence: all 8 corners go through the transform.
        let turned = part
            .world(
                [
                    0.0, -1.0, 0.0, 100.0, //
                    1.0, 0.0, 0.0, 0.0, //
                    0.0, 0.0, 1.0, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ],
                0.0,
            )
            .unwrap()
            .coordinates();
        assert!(turned[0][0] <= 90.0 && turned[1][0] >= 100.0, "{turned:?}");
        assert!(turned[0][1] <= 0.0 && turned[1][1] >= 10.0, "{turned:?}");
        // Bounds of another result, or a graph with more than the body, give none.
        let mut other = spec.clone();
        other.result_fingerprint = "fedcba9876543210".into();
        assert!(imported_bounds(&graph, &other).is_none());
        assert!(imported_bounds(&square(), &spec).is_none());
    }

    // A pipe fitting turned from a profile had no box either, so it too was
    // paired with every body of the model.
    #[test]
    fn a_revolved_solid_is_bounded_by_the_cylinder_it_turns_in() {
        let mut graph = square();
        graph.nodes.truncate(1);
        graph.nodes[0].operation = ExactBRepOperation::Revolve {
            profile: ExactBRepProfileId(0),
            axis_start_bits: [0.0_f64.to_bits(); 2],
            axis_end_bits: [0.0_f64.to_bits(), 1.0_f64.to_bits()],
            angle_degrees_bits: 360.0_f64.to_bits(),
        };
        graph.reseal_for_testing().unwrap();
        // The 10 mm square turned about its edge on y: a cylinder of radius 10.
        let [low, high] = certified_bounds(&graph).unwrap().coordinates();
        for axis in 0..3 {
            let (solid_low, solid_high) = if axis == 1 {
                (0.0, 10.0)
            } else {
                (-10.0, 10.0)
            };
            assert!(
                low[axis] <= solid_low && low[axis] > solid_low - 1.0,
                "{low:?}"
            );
            assert!(
                high[axis] >= solid_high && high[axis] < solid_high + 1.0,
                "{high:?}"
            );
        }
    }

    #[test]
    fn splines_fall_back_but_circles_arcs_and_cubics_are_supported() {
        assert!(
            profile_scale(&ExactBRepPlanarGeometry::Circle {
                center_bits: [0; 2],
                radius_bits: 10.0_f64.to_bits()
            })
            .is_some()
        );
        let bits = |point: [f64; 2]| point.map(f64::to_bits);
        // A half arc around (100, 0) still reaches the whole circle of radius 50.
        let (scale, slack) = profile_scale(&ExactBRepPlanarGeometry::Boundary {
            closed: true,
            segments: vec![
                ExactBRepPlanarSegment::CircularArc {
                    start_bits: bits([150.0, 0.0]),
                    end_bits: bits([50.0, 0.0]),
                    center_bits: bits([100.0, 0.0]),
                    clockwise: false,
                },
                ExactBRepPlanarSegment::Line {
                    start_bits: bits([50.0, 0.0]),
                    end_bits: bits([150.0, 0.0]),
                },
            ],
        })
        .unwrap();
        assert!(scale >= 150.0 && slack == 0.0, "{scale} {slack}");
        let (scale, _) = profile_scale(&ExactBRepPlanarGeometry::Boundary {
            closed: true,
            segments: vec![
                ExactBRepPlanarSegment::CubicBezier {
                    start_bits: bits([0.0, 0.0]),
                    control_1_bits: bits([0.0, -300.0]),
                    control_2_bits: bits([10.0, 0.0]),
                    end_bits: bits([10.0, 0.0]),
                },
                ExactBRepPlanarSegment::Line {
                    start_bits: bits([10.0, 0.0]),
                    end_bits: bits([0.0, 0.0]),
                },
            ],
        })
        .unwrap();
        assert!(scale >= 300.0, "{scale}");
        assert!(
            profile_scale(&ExactBRepPlanarGeometry::Spline {
                control_point_bits: vec![]
            })
            .is_none()
        );
    }

    #[test]
    fn occurrence_affine_corners_and_roundoff_are_conservative() {
        let bounds = certified_bounds(&square()).unwrap();
        let matrix = [
            1.0, -1.0, 0.0, 1.0e12, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let transformed = bounds.world(matrix, 0.0).unwrap();
        assert!(transformed.0[0][0] < 1.0e12 - 10.0);
        assert!(transformed.0[1][0] > 1.0e12 + 10.0);
        assert!(transformed.0[1][1] > 20.0);
        assert!(transformed.0[1][2] > 20.0);
        let mut invalid = matrix;
        invalid[12] = 0.1;
        assert!(bounds.world(invalid, 0.0).is_none());
    }
}
