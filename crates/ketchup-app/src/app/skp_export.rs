//! The native SketchUp (`.skp`) export of the visible model: its occurrences, groups and
//! definitions as an [`SkpModelInput`] for the OpenSKP writer of `ketchup-skp`.

use crate::*;
use ketchup_model::document::{
    DefinitionId, GroupId, InstancePath, InstancePathStep, LocalGroupKey, LocalOccurrenceKey,
};
use ketchup_skp::{
    SkpDefinitionInput, SkpGroupInput, SkpInstanceInput, SkpMaterialInput, SkpMeshInput,
    SkpMeshPartInput, SkpModelInput, SkpNodeInput,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The occurrence at `path` names something the snapshot the scene was made of lacks.
fn missing(path: &InstancePath, reason: &'static str) -> ExportError {
    ExportError::OccurrenceNotExportable {
        occurrence: path.clone(),
        reason,
    }
}

type SkpPointKey = [u64; 3];
type SkpTriangleKey = [SkpPointKey; 3];

/// The bits of a point, -0.0 counted as 0.0.
fn skp_point_key(point: [f64; 3]) -> SkpPointKey {
    point.map(|coordinate| (coordinate + 0.0).to_bits())
}

/// A triangle by the bits of its corners, from its smallest corner on: independent of vertex
/// indices and starting corner, but not of winding, so a reversed face is another triangle.
fn skp_triangle_key(vertices_mm: &[[f64; 3]], indices: [usize; 3]) -> SkpTriangleKey {
    // A vertex out of range is refused by `validate_model`, naming it.
    let points = indices.map(|index| {
        vertices_mm
            .get(index)
            .map_or([u64::MAX; 3], |point| skp_point_key(*point))
    });
    let rotated_once = [points[1], points[2], points[0]];
    let rotated_twice = [points[2], points[0], points[1]];
    points.min(rotated_once).min(rotated_twice)
}

/// A mesh by its triangles, independent of vertex storage and triangle order. Exact
/// coordinate bits are used deliberately: near-equal but different geometry is not merged.
fn skp_mesh_geometry_signature(
    vertices_mm: &[[f64; 3]],
    triangles: &[[usize; 3]],
) -> Vec<SkpTriangleKey> {
    let mut signature: Vec<_> = triangles
        .iter()
        .map(|triangle| skp_triangle_key(vertices_mm, *triangle))
        .collect();
    signature.sort_unstable();
    signature
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum SkpNodeSignature {
    Group {
        name: String,
        transform: [u64; 16],
        children: Vec<SkpNodeSignature>,
    },
    Instance {
        definition_key: u64,
        name: String,
        transform: [u64; 16],
        material: Option<[u8; 3]>,
    },
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct SkpDefinitionVariantSignature {
    geometry: Arc<Vec<SkpTriangleKey>>,
    children: Vec<SkpNodeSignature>,
}

type SkpDefinitionBuilds =
    BTreeMap<DefinitionId, (String, Vec<SkpMeshPartInput>, Arc<Vec<SkpTriangleKey>>)>;
type SkpDefinitionBuildsWorking =
    BTreeMap<DefinitionId, (String, Vec<SkpMeshPartInput>, Vec<SkpTriangleKey>)>;

fn skp_transform_signature(matrix: &[f64; 16]) -> [u64; 16] {
    matrix.map(|value| (value + 0.0).to_bits())
}

fn skp_immediate_child_steps(
    parent_path: &InstancePath,
    scene_paths: &[InstancePath],
) -> BTreeSet<InstancePathStep> {
    let parent_depth = parent_path.steps().len();
    scene_paths
        .iter()
        .filter(|path| parent_path.is_prefix_of(path) && path.steps().len() > parent_depth)
        .filter_map(|path| path.steps().get(parent_depth).copied())
        .collect()
}

fn skp_resolved_occurrence_color(
    snapshot: &Snapshot,
    path: &InstancePath,
) -> Result<Option<[u8; 3]>, ExportError> {
    let root = snapshot
        .occurrence(path.root_occurrence())
        .ok_or_else(|| missing(path, "names a root occurrence the document lacks"))?;
    let mut color = root.color();
    let mut owner_definition_id = root.definition_id();

    for step in path.steps() {
        if let InstancePathStep::Occurrence(local_id) = step {
            let local = snapshot
                .local_occurrence(LocalOccurrenceKey {
                    definition_id: owner_definition_id,
                    local_id: *local_id,
                })
                .ok_or_else(|| missing(path, "names a nested occurrence the document lacks"))?;
            color = color.or(local.color());
            owner_definition_id = local.definition_id();
        }
    }

    Ok(color)
}

fn skp_material_index(
    path: &InstancePath,
    color: Option<[u8; 3]>,
    material_indices: &BTreeMap<[u8; 3], usize>,
) -> Result<Option<usize>, ExportError> {
    color
        .map(|rgb| {
            material_indices
                .get(&rgb)
                .copied()
                .ok_or_else(|| missing(path, "has a colour no SketchUp material was made for"))
        })
        .transpose()
}

struct SkpHierarchyBuilder<'a> {
    snapshot: &'a Snapshot,
    scene_paths: &'a [InstancePath],
    definition_builds: &'a SkpDefinitionBuilds,
    material_indices: &'a BTreeMap<[u8; 3], usize>,
    variant_cache: BTreeMap<SkpDefinitionVariantSignature, u64>,
    definitions: Vec<SkpDefinitionInput>,
}

impl<'a> SkpHierarchyBuilder<'a> {
    fn new(
        snapshot: &'a Snapshot,
        scene_paths: &'a [InstancePath],
        definition_builds: &'a SkpDefinitionBuilds,
        material_indices: &'a BTreeMap<[u8; 3], usize>,
    ) -> Self {
        Self {
            snapshot,
            scene_paths,
            definition_builds,
            material_indices,
            variant_cache: BTreeMap::new(),
            definitions: Vec::new(),
        }
    }

    fn build_definition_variant(&mut self, path: &InstancePath) -> Result<u64, ExportError> {
        let resolved = self
            .snapshot
            .resolve_instance_path(path)
            .map_err(ExportError::failed)?;
        let source_definition = self
            .snapshot
            .definition(resolved.definition_id)
            .ok_or_else(|| missing(path, "names a component definition the document lacks"))?;

        let (name, geometry_signature) = if let Some((name, _, signature)) =
            self.definition_builds.get(&resolved.definition_id)
        {
            (name.clone(), Arc::clone(signature))
        } else {
            (source_definition.name().to_owned(), Arc::new(Vec::new()))
        };

        let (children, child_signature) = self.build_child_nodes(path, resolved.definition_id)?;
        let signature = SkpDefinitionVariantSignature {
            geometry: geometry_signature,
            children: child_signature,
        };

        if let Some(existing_key) = self.variant_cache.get(&signature) {
            return Ok(*existing_key);
        }

        let meshes = self
            .definition_builds
            .get(&resolved.definition_id)
            .map_or_else(Vec::new, |(_, meshes, _)| meshes.clone());
        let key = u64::try_from(self.definitions.len()).map_err(ExportError::failed)?;
        self.definitions.push(SkpDefinitionInput {
            key,
            name,
            meshes,
            children,
        });
        self.variant_cache.insert(signature, key);
        Ok(key)
    }

    fn build_child_nodes(
        &mut self,
        parent_path: &InstancePath,
        owner_definition_id: DefinitionId,
    ) -> Result<(Vec<SkpNodeInput>, Vec<SkpNodeSignature>), ExportError> {
        let mut nodes = Vec::new();
        let mut signatures = Vec::new();

        for step in skp_immediate_child_steps(parent_path, self.scene_paths) {
            match step {
                InstancePathStep::Group(local_id) => {
                    let local = self
                        .snapshot
                        .local_group(LocalGroupKey {
                            definition_id: owner_definition_id,
                            local_id,
                        })
                        .ok_or_else(|| {
                            missing(
                                &parent_path.with_step(step),
                                "names a group the document lacks",
                            )
                        })?;
                    let group_path = parent_path.with_step(step);
                    let (children, child_signature) =
                        self.build_child_nodes(&group_path, owner_definition_id)?;
                    let name = local.name().to_owned();
                    let transform = *local.transform().matrix();
                    signatures.push(SkpNodeSignature::Group {
                        name: name.clone(),
                        transform: skp_transform_signature(&transform),
                        children: child_signature,
                    });
                    nodes.push(SkpNodeInput::Group(SkpGroupInput {
                        name,
                        transform_row_major_mm: transform,
                        hidden: false,
                        material: None,
                        children,
                    }));
                }
                InstancePathStep::Occurrence(local_id) => {
                    let local = self
                        .snapshot
                        .local_occurrence(LocalOccurrenceKey {
                            definition_id: owner_definition_id,
                            local_id,
                        })
                        .ok_or_else(|| {
                            missing(
                                &parent_path.with_step(step),
                                "names a nested occurrence the document lacks",
                            )
                        })?;
                    let child_path = parent_path.with_step(step);
                    let resolved = self
                        .snapshot
                        .resolve_instance_path(&child_path)
                        .map_err(ExportError::failed)?;
                    let definition_key = self.build_definition_variant(&child_path)?;
                    let color = skp_resolved_occurrence_color(self.snapshot, &child_path)?;
                    let material = skp_material_index(&child_path, color, self.material_indices)?;
                    let name = local.name().to_owned();
                    let transform = *resolved.local_transform.matrix();
                    signatures.push(SkpNodeSignature::Instance {
                        definition_key,
                        name: name.clone(),
                        transform: skp_transform_signature(&transform),
                        material: color,
                    });
                    nodes.push(SkpNodeInput::Instance(SkpInstanceInput {
                        definition_key,
                        name,
                        transform_row_major_mm: transform,
                        hidden: false,
                        material,
                    }));
                }
            }
        }

        Ok((nodes, signatures))
    }
}

struct SkpGlobalGroupBuild {
    name: String,
    transform_row_major_mm: [f64; 16],
    parent: Option<GroupId>,
    child_groups: BTreeSet<GroupId>,
    child_instances: Vec<SkpInstanceInput>,
}

fn build_skp_global_group_node(
    group_id: GroupId,
    groups: &BTreeMap<GroupId, SkpGlobalGroupBuild>,
) -> Option<SkpNodeInput> {
    let group = groups.get(&group_id)?;
    let mut children: Vec<_> = group
        .child_groups
        .iter()
        .filter_map(|child| build_skp_global_group_node(*child, groups))
        .collect();
    children.extend(
        group
            .child_instances
            .iter()
            .cloned()
            .map(SkpNodeInput::Instance),
    );
    Some(SkpNodeInput::Group(SkpGroupInput {
        name: group.name.clone(),
        transform_row_major_mm: group.transform_row_major_mm,
        hidden: false,
        material: None,
        children,
    }))
}

/// The root nodes: the global groups that hold the root occurrences, each under its parent
/// group, and the occurrences in no group.
fn build_skp_global_root_nodes(
    snapshot: &Snapshot,
    instances: Vec<(InstancePath, Option<GroupId>, SkpInstanceInput)>,
) -> Result<Vec<SkpNodeInput>, ExportError> {
    let mut groups = BTreeMap::<GroupId, SkpGlobalGroupBuild>::new();
    let mut root_instances = Vec::new();
    for (path, parent_id, instance) in instances {
        let mut instance = Some(instance);
        let mut child = None;
        let mut cursor = parent_id;
        // Up to the root, or to a group already known, whose parents are known too.
        while let Some(group_id) = cursor {
            let group = snapshot
                .group(group_id)
                .ok_or_else(|| missing(&path, "lies in a group the document lacks"))?;
            let known = groups.contains_key(&group_id);
            let build = groups
                .entry(group_id)
                .or_insert_with(|| SkpGlobalGroupBuild {
                    name: group.name().to_owned(),
                    transform_row_major_mm: *group.transform().matrix(),
                    parent: group.parent(),
                    child_groups: BTreeSet::new(),
                    child_instances: Vec::new(),
                });
            build.child_instances.extend(instance.take());
            build.child_groups.extend(child);
            if known {
                break;
            }
            child = Some(group_id);
            cursor = group.parent();
        }
        root_instances.extend(instance);
    }
    let mut nodes: Vec<_> = groups
        .iter()
        .filter(|(_, group)| group.parent.is_none())
        .filter_map(|(group_id, _)| build_skp_global_group_node(*group_id, &groups))
        .collect();
    nodes.extend(root_instances.into_iter().map(SkpNodeInput::Instance));
    Ok(nodes)
}

fn collect_skp_source_data(
    scene: &[CurrentVisibleMesh],
) -> Result<(SkpDefinitionBuilds, BTreeSet<InstancePath>), ExportError> {
    let mut definition_builds = SkpDefinitionBuildsWorking::new();
    let mut added_meshes = BTreeSet::new();
    let mut paths = BTreeSet::new();

    for body in scene {
        let source = body.source.as_export_source();
        let definition_id = source.definition_id();
        let definition = definition_builds.entry(definition_id).or_insert_with(|| {
            (
                body.occurrence.definition_name.clone(),
                Vec::new(),
                Vec::new(),
            )
        });

        let producer_feature_id = source.producer_feature_id();
        if added_meshes.insert((definition_id, producer_feature_id)) {
            let mut vertices_mm = Vec::new();
            vertices_mm
                .try_reserve_exact(source.vertex_count())
                .map_err(ExportError::failed)?;
            for vertex_index in 0..source.vertex_count() {
                let point = source.vertex_position_mm(vertex_index).ok_or_else(|| {
                    missing(
                        &body.occurrence.instance_path,
                        "has a mesh vertex that cannot be read",
                    )
                })?;
                vertices_mm.push(point);
            }

            let mut triangles = Vec::new();
            triangles
                .try_reserve_exact(source.triangle_count())
                .map_err(ExportError::failed)?;
            for triangle_index in 0..source.triangle_count() {
                let indices = source.triangle_indices(triangle_index).ok_or_else(|| {
                    missing(
                        &body.occurrence.instance_path,
                        "has a mesh triangle that cannot be read",
                    )
                })?;
                triangles.push([
                    usize::try_from(indices[0]).map_err(ExportError::failed)?,
                    usize::try_from(indices[1]).map_err(ExportError::failed)?,
                    usize::try_from(indices[2]).map_err(ExportError::failed)?,
                ]);
            }

            definition
                .2
                .extend(skp_mesh_geometry_signature(&vertices_mm, &triangles));
            definition.1.push(SkpMeshPartInput {
                mesh: SkpMeshInput {
                    vertices_mm,
                    triangles,
                },
                front_materials: Vec::new(),
                back_materials: Vec::new(),
            });
        }

        paths.insert(body.occurrence.instance_path.clone());
    }

    let definition_builds = definition_builds
        .into_iter()
        .map(|(definition_id, (name, meshes, mut signature))| {
            signature.sort_unstable();
            (definition_id, (name, meshes, Arc::new(signature)))
        })
        .collect();

    Ok((definition_builds, paths))
}

fn skp_component_context_paths(scene_paths: &[InstancePath]) -> BTreeSet<InstancePath> {
    let mut paths = BTreeSet::new();
    for scene_path in scene_paths {
        let mut prefix = InstancePath::root(scene_path.root_occurrence());
        paths.insert(prefix.clone());
        for step in scene_path.steps() {
            prefix = prefix.with_step(*step);
            if matches!(step, InstancePathStep::Occurrence(_)) {
                paths.insert(prefix.clone());
            }
        }
    }
    paths
}

/// The SketchUp 2017 file of the visible meshes, written by OpenSKP, and its loss report.
/// Geometry stays definition-local; global and definition-local groups and
/// nested component occurrences are rebuilt from instance paths and local transforms.
/// Component definitions are shared only when both their geometry and complete nested
/// hierarchy match.
pub(super) fn make_skp_model(
    snapshot: &Snapshot,
    scene: &[CurrentVisibleMesh],
) -> Result<(Vec<u8>, String), ExportError> {
    if scene.is_empty() {
        return Err(ExportError::NothingToExport {
            subject: "visible mesh",
        });
    }

    let (definition_builds, scene_paths) = collect_skp_source_data(scene)?;
    let scene_paths = scene_paths.into_iter().collect::<Vec<_>>();
    let component_context_paths = skp_component_context_paths(&scene_paths);
    let mut material_colors = BTreeSet::new();
    for path in &component_context_paths {
        if let Some(color) = skp_resolved_occurrence_color(snapshot, path)? {
            material_colors.insert(color);
        }
    }
    let materials = material_colors
        .iter()
        .map(|rgb| SkpMaterialInput {
            name: format!("Ketchup RGB #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
            rgba: [rgb[0], rgb[1], rgb[2], 255],
        })
        .collect::<Vec<_>>();
    let material_indices = material_colors
        .iter()
        .copied()
        .enumerate()
        .map(|(index, rgb)| (rgb, index))
        .collect::<BTreeMap<_, _>>();

    let mut source_definition_ids = BTreeSet::new();
    for path in &component_context_paths {
        let resolved = snapshot
            .resolve_instance_path(path)
            .map_err(ExportError::failed)?;
        source_definition_ids.insert(resolved.definition_id);
    }

    let mut hierarchy = SkpHierarchyBuilder::new(
        snapshot,
        &scene_paths,
        &definition_builds,
        &material_indices,
    );
    let mut global_instances = Vec::new();
    let root_ids = scene_paths
        .iter()
        .map(InstancePath::root_occurrence)
        .collect::<BTreeSet<_>>();

    for root_id in root_ids {
        let root_path = InstancePath::root(root_id);
        let root_occurrence = snapshot
            .occurrence(root_id)
            .ok_or_else(|| missing(&root_path, "names a root occurrence the document lacks"))?;
        let resolved = snapshot
            .resolve_instance_path(&root_path)
            .map_err(ExportError::failed)?;
        let definition_key = hierarchy.build_definition_variant(&root_path)?;
        let color = skp_resolved_occurrence_color(snapshot, &root_path)?;
        let material = skp_material_index(&root_path, color, &material_indices)?;
        global_instances.push((
            root_path.clone(),
            root_occurrence.parent(),
            SkpInstanceInput {
                definition_key,
                name: root_occurrence.name().to_owned(),
                transform_row_major_mm: *resolved.local_transform.matrix(),
                hidden: false,
                material,
            },
        ));
    }

    let root_nodes = build_skp_global_root_nodes(snapshot, global_instances)?;
    let model = SkpModelInput {
        materials,
        definitions: hierarchy.definitions,
        root_nodes,
    };

    let source_definition_count = source_definition_ids.len();
    let source_occurrence_variant_count = component_context_paths.len();
    let exported_definition_count = model.definitions.len();
    let deduplicated_variant_count =
        source_occurrence_variant_count.saturating_sub(exported_definition_count);
    let loss_report_details = [
        "format=SketchUp native SKP",
        "writer=OpenSKP 1.11 classic format {17.0.1}: opens in SketchUp 2017 and newer; millimetre units",
        "conversion=visible Ketchup occurrence definitions to SketchUp component instances",
        "unit_conversion=millimetres to SketchUp inches",
        "placement=definition-local vertices; local transforms are stored on root and nested component instances",
        "hierarchy=visible global groups, local groups and nested component occurrences containing exported geometry are preserved",
        "component_deduplication=identical geometry and identical nested hierarchy share one SketchUp definition; instance-specific child transforms create separate variants",
        "geometry_identity=exact vertex coordinates in millimetres; independent of vertex indices and triangle order; face winding preserved",
        "geometry_merge_limit=differently triangulated or numerically different meshes are not merged",
        "instance_names=each original occurrence name is retained; a shared definition keeps the first source definition name",
        "appearance=resolved inherited Ketchup occurrence sRGB colors exported as SketchUp instance materials",
        "face_appearance_loss=the current Ketchup mesh model does not expose per-face front/back material assignments",
        "topology_loss=coplanar triangles of one material become one face; exact B-Rep and parametric editability are not preserved",
    ]
    .join("\n");
    let loss_report = format!(
        "{loss_report_details}\nsource_definition_count={source_definition_count}\nsource_occurrence_variant_count={source_occurrence_variant_count}\nsketchup_definition_count={exported_definition_count}\ndeduplicated_occurrence_variant_count={deduplicated_variant_count}"
    );

    let bytes = ketchup_skp::openskp_model_bytes(&model).map_err(ExportError::failed)?;
    Ok((bytes, loss_report))
}

#[cfg(test)]
mod tests {
    use super::{
        SkpDefinitionVariantSignature, SkpNodeSignature, SkpTriangleKey,
        skp_mesh_geometry_signature, skp_transform_signature,
    };

    #[test]
    fn identical_triangle_soup_matches_after_vertex_and_triangle_reordering() {
        let first_vertices = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let first_triangles = [[0, 1, 2], [0, 2, 3]];

        // Same four points in a different vertex array order, with triangles reordered and
        // cyclically rotated. Their represented surfaces and face winding are unchanged.
        let second_vertices = [
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ];
        let second_triangles = [[0, 2, 1], [3, 0, 1]];

        let first = skp_mesh_geometry_signature(&first_vertices, &first_triangles);
        let second = skp_mesh_geometry_signature(&second_vertices, &second_triangles);

        assert_eq!(first, second);
    }

    #[test]
    fn component_variants_keep_nested_occurrence_transforms_distinct() {
        let identity = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let mut moved = identity;
        moved[3] = 25.4;
        let mut negative_zero = identity;
        negative_zero[3] = -0.0;

        let signature = |transform: &[f64; 16]| SkpDefinitionVariantSignature {
            geometry: std::sync::Arc::new(Vec::new()),
            children: vec![SkpNodeSignature::Instance {
                definition_key: 7,
                name: "Nested part".to_owned(),
                transform: skp_transform_signature(transform),
                material: None,
            }],
        };

        assert_eq!(signature(&identity), signature(&negative_zero));
        assert_ne!(signature(&identity), signature(&moved));
    }

    #[test]
    fn reversed_face_winding_does_not_match() {
        let vertices = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let forward = skp_mesh_geometry_signature(&vertices, &[[0, 1, 2]]);
        let reversed = skp_mesh_geometry_signature(&vertices, &[[0, 2, 1]]);

        let forward_key: SkpTriangleKey = forward[0];
        let reversed_key: SkpTriangleKey = reversed[0];
        assert_ne!(forward_key, reversed_key);
    }
}
