//! STL, 3MF, GLB, DAE and native SKP exports of the visible model. From the File menu the file
//! and its loss report are made on a thread, so the window keeps painting and the file activity
//! indication can cancel; consent is asked and the file written when they come back, so a
//! cancelled export writes nothing (review 2026-10-24 UI-28).

use crate::*;
use ketchup_manufacturing::blender_export::model_dae_export;
use ketchup_model::document::{
    DefinitionId, GroupId, InstancePath, InstancePathStep, LocalGroupKey, LocalOccurrenceKey,
};
use ketchup_skp::{
    SkpDefinitionInput, SkpGroupInput, SkpInstanceInput, SkpMaterialInput, SkpMeshInput,
    SkpMeshPartInput, SkpModelInput, SkpNodeInput,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeshFormat {
    Stl,
    ThreeMf,
    Glb,
    Dae,
    Skp,
    /// The same SketchUp model in the SketchUp 2021+ (VFF) container, saved as 2025.
    Skp2025,
}

/// A mesh file's bytes and its loss report.
pub(crate) struct MadeMesh {
    bytes: Vec<u8>,
    loss_report: String,
}

type SkpPointKey = [u64; 3];
type SkpTriangleKey = [SkpPointKey; 3];

/// Returns a bit-exact point key. Negative zero is normalized because it represents the same
/// geometric coordinate as positive zero. Non-finite coordinates cannot identify valid geometry.
fn skp_point_key(point: [f64; 3]) -> Result<SkpPointKey, ExportError> {
    let mut key = [0; 3];
    for (slot, coordinate) in key.iter_mut().zip(point) {
        if !coordinate.is_finite() {
            return Err(ExportError::failed(std::io::Error::other(
                "A mesh vertex contains a non-finite coordinate.",
            )));
        }
        let normalized = if coordinate == 0.0 { 0.0 } else { coordinate };
        *slot = normalized.to_bits();
    }
    Ok(key)
}

/// Makes a triangle key independent of vertex indices and cyclic starting corner, while
/// preserving winding. Reversed faces are intentionally not treated as identical.
fn skp_triangle_key(
    vertices_mm: &[[f64; 3]],
    indices: [usize; 3],
) -> Result<SkpTriangleKey, ExportError> {
    let points = [
        skp_point_key(*vertices_mm.get(indices[0]).ok_or_else(|| {
            ExportError::failed(std::io::Error::other(
                "A mesh triangle references a missing vertex.",
            ))
        })?)?,
        skp_point_key(*vertices_mm.get(indices[1]).ok_or_else(|| {
            ExportError::failed(std::io::Error::other(
                "A mesh triangle references a missing vertex.",
            ))
        })?)?,
        skp_point_key(*vertices_mm.get(indices[2]).ok_or_else(|| {
            ExportError::failed(std::io::Error::other(
                "A mesh triangle references a missing vertex.",
            ))
        })?)?,
    ];

    let rotated_once = [points[1], points[2], points[0]];
    let rotated_twice = [points[2], points[0], points[1]];
    Ok(points.min(rotated_once).min(rotated_twice))
}

/// Canonicalizes a triangle soup independent of vertex storage and triangle ordering.
/// Exact coordinate bits are used deliberately: near-equal but different geometry is not merged.
fn skp_mesh_geometry_signature(
    vertices_mm: &[[f64; 3]],
    triangles: &[[usize; 3]],
) -> Result<Vec<SkpTriangleKey>, ExportError> {
    let mut signature = Vec::new();
    signature
        .try_reserve_exact(triangles.len())
        .map_err(ExportError::failed)?;
    for triangle in triangles {
        signature.push(skp_triangle_key(vertices_mm, *triangle)?);
    }
    signature.sort_unstable();
    Ok(signature)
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
type SkpInstanceBuilds = BTreeMap<InstancePath, (DefinitionId, String, [f64; 16], Option<[u8; 3]>)>;

fn skp_transform_signature(matrix: &[f64; 16]) -> [u64; 16] {
    let mut signature = [0; 16];
    for (slot, value) in signature.iter_mut().zip(matrix.iter().copied()) {
        *slot = if value == 0.0 {
            0.0_f64.to_bits()
        } else {
            value.to_bits()
        };
    }
    signature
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
    let root = snapshot.occurrence(path.root_occurrence()).ok_or_else(|| {
        ExportError::failed(std::io::Error::other(
            "A SketchUp export path references a missing root occurrence.",
        ))
    })?;
    let mut color = root.color();
    let mut owner_definition_id = root.definition_id();

    for step in path.steps() {
        if let InstancePathStep::Occurrence(local_id) = step {
            let local = snapshot
                .local_occurrence(LocalOccurrenceKey {
                    definition_id: owner_definition_id,
                    local_id: *local_id,
                })
                .ok_or_else(|| {
                    ExportError::failed(std::io::Error::other(
                        "A SketchUp export path references a missing nested occurrence.",
                    ))
                })?;
            color = color.or(local.color());
            owner_definition_id = local.definition_id();
        }
    }

    Ok(color)
}

fn skp_material_index(
    color: Option<[u8; 3]>,
    material_indices: &BTreeMap<[u8; 3], usize>,
) -> Result<Option<usize>, ExportError> {
    color
        .map(|rgb| {
            material_indices.get(&rgb).copied().ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A visible SketchUp occurrence references a missing color material.",
                ))
            })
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
            .ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A SketchUp export path references a missing component definition.",
                ))
            })?;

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
                            ExportError::failed(std::io::Error::other(
                                "A SketchUp export path references a missing local group.",
                            ))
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
                            ExportError::failed(std::io::Error::other(
                                "A SketchUp export path references a missing nested occurrence.",
                            ))
                        })?;
                    let child_path = parent_path.with_step(step);
                    let resolved = self
                        .snapshot
                        .resolve_instance_path(&child_path)
                        .map_err(ExportError::failed)?;
                    if resolved.definition_id != local.definition_id() {
                        return Err(ExportError::failed(std::io::Error::other(
                            "A nested SketchUp occurrence resolved to an inconsistent definition.",
                        )));
                    }
                    let definition_key = self.build_definition_variant(&child_path)?;
                    let color = skp_resolved_occurrence_color(self.snapshot, &child_path)?;
                    let material = skp_material_index(color, self.material_indices)?;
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
    visiting: &mut BTreeSet<GroupId>,
) -> Result<SkpNodeInput, ExportError> {
    if !visiting.insert(group_id) {
        return Err(ExportError::failed(std::io::Error::other(
            "A cycle was found in the global group hierarchy during SketchUp export.",
        )));
    }
    let group = groups.get(&group_id).ok_or_else(|| {
        ExportError::failed(std::io::Error::other(
            "A parent group is missing from the SketchUp export hierarchy.",
        ))
    })?;

    let mut children = Vec::new();
    for child_group_id in &group.child_groups {
        children.push(build_skp_global_group_node(
            *child_group_id,
            groups,
            visiting,
        )?);
    }
    children.extend(
        group
            .child_instances
            .iter()
            .cloned()
            .map(SkpNodeInput::Instance),
    );
    visiting.remove(&group_id);

    Ok(SkpNodeInput::Group(SkpGroupInput {
        name: group.name.clone(),
        transform_row_major_mm: group.transform_row_major_mm,
        hidden: false,
        material: None,
        children,
    }))
}

fn build_skp_global_root_nodes(
    snapshot: &Snapshot,
    instances: Vec<(Option<GroupId>, SkpInstanceInput)>,
) -> Result<Vec<SkpNodeInput>, ExportError> {
    let mut groups = BTreeMap::<GroupId, SkpGlobalGroupBuild>::new();
    let mut root_instances = Vec::new();

    for (parent_id, instance) in instances {
        let mut lineage = Vec::new();
        let mut visited = BTreeSet::new();
        let mut cursor = parent_id;
        while let Some(group_id) = cursor {
            if !visited.insert(group_id) {
                return Err(ExportError::failed(std::io::Error::other(
                    "A cycle was found in the global group hierarchy during SketchUp export.",
                )));
            }
            let group = snapshot.group(group_id).ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A root occurrence references a missing global group.",
                ))
            })?;
            lineage.push(group_id);
            cursor = group.parent();
        }
        lineage.reverse();

        for group_id in &lineage {
            let group = snapshot.group(*group_id).ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A global group disappeared while building the SketchUp hierarchy.",
                ))
            })?;
            groups
                .entry(*group_id)
                .or_insert_with(|| SkpGlobalGroupBuild {
                    name: group.name().to_owned(),
                    transform_row_major_mm: *group.transform().matrix(),
                    parent: group.parent(),
                    child_groups: BTreeSet::new(),
                    child_instances: Vec::new(),
                });
        }
        for pair in lineage.windows(2) {
            let parent = groups.get_mut(&pair[0]).ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A global parent group is missing while linking the SketchUp hierarchy.",
                ))
            })?;
            parent.child_groups.insert(pair[1]);
        }
        if let Some(group_id) = lineage.last() {
            let group = groups.get_mut(group_id).ok_or_else(|| {
                ExportError::failed(std::io::Error::other(
                    "A global parent group is missing while attaching a SketchUp occurrence.",
                ))
            })?;
            group.child_instances.push(instance);
        } else {
            root_instances.push(instance);
        }
    }

    let mut nodes = Vec::new();
    for (group_id, group) in &groups {
        if group.parent.is_none() {
            nodes.push(build_skp_global_group_node(
                *group_id,
                &groups,
                &mut BTreeSet::new(),
            )?);
        }
    }
    nodes.extend(root_instances.into_iter().map(SkpNodeInput::Instance));
    Ok(nodes)
}

fn collect_skp_source_data(
    snapshot: &Snapshot,
    scene: &[CurrentVisibleMesh],
) -> Result<(SkpDefinitionBuilds, SkpInstanceBuilds), ExportError> {
    let mut definition_builds = SkpDefinitionBuildsWorking::new();
    let mut added_meshes = BTreeSet::new();
    let mut instance_builds = SkpInstanceBuilds::new();

    for body in scene {
        let source = body.source.as_export_source();
        if !body.occurrence.visible
            || !body.occurrence.matches_snapshot(snapshot)
            || !source.is_current(snapshot)
        {
            return Err(ExportError::failed(std::io::Error::other(
                "A visible mesh source is stale or no longer visible.",
            )));
        }

        let definition_id = source.definition_id();
        let definition = definition_builds.entry(definition_id).or_insert_with(|| {
            (
                body.occurrence.definition_name.clone(),
                Vec::new(),
                Vec::new(),
            )
        });
        if definition.0 != body.occurrence.definition_name {
            return Err(ExportError::failed(std::io::Error::other(
                "One Ketchup definition resolved to inconsistent component names.",
            )));
        }

        let producer_feature_id = source.producer_feature_id();
        if added_meshes.insert((definition_id, producer_feature_id)) {
            let mut vertices_mm = Vec::new();
            vertices_mm
                .try_reserve_exact(source.vertex_count())
                .map_err(ExportError::failed)?;
            for vertex_index in 0..source.vertex_count() {
                let point = source.vertex_position_mm(vertex_index).ok_or_else(|| {
                    ExportError::failed(std::io::Error::other("A mesh vertex could not be read."))
                })?;
                vertices_mm.push(point);
            }

            let mut triangles = Vec::new();
            triangles
                .try_reserve_exact(source.triangle_count())
                .map_err(ExportError::failed)?;
            for triangle_index in 0..source.triangle_count() {
                let indices = source.triangle_indices(triangle_index).ok_or_else(|| {
                    ExportError::failed(std::io::Error::other("A mesh triangle could not be read."))
                })?;
                triangles.push([
                    usize::try_from(indices[0]).map_err(ExportError::failed)?,
                    usize::try_from(indices[1]).map_err(ExportError::failed)?,
                    usize::try_from(indices[2]).map_err(ExportError::failed)?,
                ]);
            }

            definition
                .2
                .extend(skp_mesh_geometry_signature(&vertices_mm, &triangles)?);
            definition.1.push(SkpMeshPartInput {
                mesh: SkpMeshInput {
                    vertices_mm,
                    triangles,
                },
                front_materials: Vec::new(),
                back_materials: Vec::new(),
            });
        }

        let instance = (
            definition_id,
            body.occurrence.occurrence_name.clone(),
            *body.occurrence.transform.matrix(),
            body.occurrence.color(),
        );
        let path = body.occurrence.instance_path.clone();
        if let Some(existing) = instance_builds.get(&path) {
            if existing != &instance {
                return Err(ExportError::failed(std::io::Error::other(
                    "One Ketchup occurrence path resolved to inconsistent export data.",
                )));
            }
        } else {
            instance_builds.insert(path, instance);
        }
    }

    let definition_builds = definition_builds
        .into_iter()
        .map(|(definition_id, (name, meshes, mut signature))| {
            signature.sort_unstable();
            (definition_id, (name, meshes, Arc::new(signature)))
        })
        .collect();

    Ok((definition_builds, instance_builds))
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

/// Builds a structured SketchUp model from the visible occurrence scene without calling the
/// SketchUp C API. Geometry remains definition-local. Global and definition-local groups and
/// nested component occurrences are rebuilt from instance paths and local transforms. Component
/// definitions are shared only when both their geometry and complete nested hierarchy match.
/// The SketchUp model of the visible meshes, written by `serialize` (an OpenSKP writer).
fn make_skp_model(
    snapshot: &Snapshot,
    scene: &[CurrentVisibleMesh],
    writer_line: &str,
    serialize: fn(&SkpModelInput) -> Result<Vec<u8>, ketchup_skp::OpenSkpExportError>,
) -> Result<MadeMesh, ExportError> {
    if scene.is_empty() {
        return Err(ExportError::NothingToExport {
            subject: "visible mesh",
        });
    }

    let (definition_builds, instance_builds) = collect_skp_source_data(snapshot, scene)?;
    if definition_builds.is_empty() || instance_builds.is_empty() {
        return Err(ExportError::NothingToExport {
            subject: "visible mesh",
        });
    }

    let scene_paths = instance_builds.keys().cloned().collect::<Vec<_>>();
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
        let root_occurrence = snapshot.occurrence(root_id).ok_or_else(|| {
            ExportError::failed(std::io::Error::other(
                "A visible SketchUp export path references a missing root occurrence.",
            ))
        })?;
        let resolved = snapshot
            .resolve_instance_path(&root_path)
            .map_err(ExportError::failed)?;
        let definition_key = hierarchy.build_definition_variant(&root_path)?;
        let color = skp_resolved_occurrence_color(snapshot, &root_path)?;
        let material = skp_material_index(color, &material_indices)?;
        global_instances.push((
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
    ketchup_skp::validate_model(&model).map_err(ExportError::failed)?;

    let source_definition_count = source_definition_ids.len();
    let source_occurrence_variant_count = component_context_paths.len();
    let exported_definition_count = model.definitions.len();
    let deduplicated_variant_count =
        source_occurrence_variant_count.saturating_sub(exported_definition_count);
    let loss_report_details = [
        "format=SketchUp native SKP",
        writer_line,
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
        "topology_loss=triangles only; exact B-Rep and parametric editability are not preserved",
    ]
    .join("\n");
    let loss_report = format!(
        "{loss_report_details}\nsource_definition_count={source_definition_count}\nsource_occurrence_variant_count={source_occurrence_variant_count}\nsketchup_definition_count={exported_definition_count}\ndeduplicated_occurrence_variant_count={deduplicated_variant_count}"
    );

    Ok(MadeMesh {
        bytes: serialize(&model).map_err(ExportError::failed)?,
        loss_report,
    })
}

impl MeshFormat {
    pub(crate) fn of_command(command: AppCommand) -> Option<Self> {
        match command {
            AppCommand::ExportMeshStl => Some(Self::Stl),
            AppCommand::ExportPrintThreeMf => Some(Self::ThreeMf),
            AppCommand::ExportBlenderGlb => Some(Self::Glb),
            AppCommand::ExportSketchupDae => Some(Self::Dae),
            AppCommand::ExportSketchupSkp => Some(Self::Skp),
            AppCommand::ExportSketchupSkp2025 => Some(Self::Skp2025),
            _ => None,
        }
    }

    pub(crate) fn command(self) -> AppCommand {
        match self {
            Self::Stl => AppCommand::ExportMeshStl,
            Self::ThreeMf => AppCommand::ExportPrintThreeMf,
            Self::Glb => AppCommand::ExportBlenderGlb,
            Self::Dae => AppCommand::ExportSketchupDae,
            Self::Skp => AppCommand::ExportSketchupSkp,
            Self::Skp2025 => AppCommand::ExportSketchupSkp2025,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
            Self::Glb => "glb",
            Self::Dae => "dae",
            Self::Skp => "skp",
            // Same extension, file dialog filter and report texts as the 2017 file.
            Self::Skp2025 => "skp",
        }
    }

    fn evidence_domain(self) -> &'static [u8] {
        match self {
            Self::Stl => b"ketchup.current-model-stl-export.v1",
            Self::ThreeMf => b"ketchup.current-model-3mf-export.v1",
            Self::Glb => b"ketchup.current-model-blender-glb-export.v1",
            Self::Dae => b"ketchup.current-model-dae-export.v1",
            Self::Skp => b"ketchup.current-model-sketchup-skp-export.v1",
            Self::Skp2025 => b"ketchup.current-model-sketchup-skp-2025-export.v1",
        }
    }

    fn consent(self) -> ExportConsent<'static> {
        let lossy = |operation, overwrite_operations| ExportConsent {
            class: HighRiskClass::LossyConversion,
            operation,
            title_key: "dialog-export-lossy-title",
            risk_key: "dialog-export-lossy-risk",
            overwrite_title_key: "dialog-export-overwrite-title",
            overwrite_operations,
        };
        match self {
            Self::Stl => lossy(
                "export-current-model-stl-with-loss-report",
                [
                    "overwrite-current-model-stl-export",
                    "overwrite-current-model-stl-loss-report",
                ],
            ),
            Self::ThreeMf => lossy(
                "export-current-model-3mf-with-loss-report",
                [
                    "overwrite-current-model-3mf-export",
                    "overwrite-current-model-3mf-loss-report",
                ],
            ),
            Self::Glb => ExportConsent {
                title_key: "dialog-export-blender-title",
                risk_key: "dialog-export-blender-risk",
                ..lossy(
                    "export-current-model-blender-glb-with-loss-report",
                    [
                        "overwrite-current-model-blender-glb-export",
                        "overwrite-current-model-blender-glb-loss-report",
                    ],
                )
            },
            Self::Dae => ExportConsent {
                title_key: "dialog-export-sketchup-title",
                risk_key: "dialog-export-sketchup-risk",
                overwrite_title_key: "dialog-export-sketchup-overwrite-title",
                ..lossy(
                    "export-current-model-dae-with-loss-report",
                    [
                        "overwrite-current-model-dae-export",
                        "overwrite-current-model-dae-loss-report",
                    ],
                )
            },
            Self::Skp | Self::Skp2025 => ExportConsent {
                title_key: "dialog-export-sketchup-skp-title",
                risk_key: "dialog-export-sketchup-skp-risk",
                overwrite_title_key: "dialog-export-sketchup-skp-overwrite-title",
                ..lossy(
                    "export-current-model-skp-with-loss-report",
                    [
                        "overwrite-current-model-skp-export",
                        "overwrite-current-model-skp-loss-report",
                    ],
                )
            },
        }
    }

    /// The file of `scene`, the visible meshes of `snapshot`.
    fn make(
        self,
        snapshot: &Snapshot,
        scene: &[CurrentVisibleMesh],
    ) -> Result<MadeMesh, ExportError> {
        match self {
            Self::Skp => make_skp_model(
                snapshot,
                scene,
                "writer=OpenSKP 1.11 classic format {17.0.1}: opens in SketchUp 2017 and newer; millimetre units",
                ketchup_skp::openskp_model_bytes,
            ),
            Self::Skp2025 => make_skp_model(
                snapshot,
                scene,
                "writer=OpenSKP 1.11 VFF format {25.0.571}: opens in SketchUp 2025 and newer; the VFF writer keeps inch display units (change in Model Info > Units)",
                ketchup_skp::openskp_model_bytes_2025,
            ),
            Self::Stl => {
                if scene.iter().any(|body| {
                    matches!(
                        body.source,
                        CurrentVisibleMeshSource::Exact(ref package)
                            if matches!(package.as_ref(), ExactBodyPackage::Imported(_))
                    )
                }) {
                    return Err(ExportError::UnsupportedContent {
                        reason: "imported STEP bounds proxies cannot be exported as STL",
                    });
                }
                let bodies = scene
                    .iter()
                    .map(|body| MeshExportBody {
                        source: body.source.as_export_source(),
                        transform: body.occurrence.transform,
                    })
                    .collect::<Vec<_>>();
                let bundle = model_stl_export(snapshot, &bodies).map_err(ExportError::failed)?;
                Ok(MadeMesh {
                    bytes: bundle.mesh_stl.into_bytes(),
                    loss_report: bundle.loss_report,
                })
            }
            Self::ThreeMf => {
                if scene.iter().any(|body| {
                    matches!(&body.source, CurrentVisibleMeshSource::Canonical { mesh, .. } if mesh.is_sheet())
                }) {
                    return Err(ExportError::UnsupportedContent {
                        reason: "a 3MF print package holds closed solids; an open sheet, such as an imported SketchUp face, closes none",
                    });
                }
                let instances = scene
                    .iter()
                    .map(|body| MeshThreeMfInstance {
                        source: body.source.as_export_source(),
                        occurrence: &body.occurrence,
                    })
                    .collect::<Vec<_>>();
                let bundle =
                    model_three_mf_export(snapshot, &instances).map_err(ExportError::failed)?;
                Ok(MadeMesh {
                    bytes: bundle.three_mf,
                    loss_report: bundle.loss_report,
                })
            }
            Self::Glb | Self::Dae => {
                let instances = scene
                    .iter()
                    .map(|body| MeshGlbInstance {
                        source: body.source.as_export_source(),
                        occurrence: &body.occurrence,
                    })
                    .collect::<Vec<_>>();
                if self == Self::Glb {
                    let bundle =
                        model_glb_export(snapshot, &instances).map_err(ExportError::failed)?;
                    Ok(MadeMesh {
                        bytes: bundle.glb,
                        loss_report: bundle.loss_report,
                    })
                } else {
                    let bundle =
                        model_dae_export(snapshot, &instances).map_err(ExportError::failed)?;
                    Ok(MadeMesh {
                        bytes: bundle.dae.into_bytes(),
                        loss_report: bundle.loss_report,
                    })
                }
            }
        }
    }
}

/// A mesh export whose file is being made on its own thread.
pub(crate) struct MeshExportTask {
    format: MeshFormat,
    path: PathBuf,
    receiver: Receiver<Result<MadeMesh, ExportError>>,
}

impl MeshExportTask {
    pub(crate) fn format(&self) -> MeshFormat {
        self.format
    }
}

impl KetchupApp {
    /// Makes the file and writes it, waiting; the live bridge and a window without a frame
    /// take this path.
    pub(crate) fn export_mesh_to(
        &mut self,
        format: MeshFormat,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let result = self
            .current_visible_mesh_scene(&snapshot)
            .and_then(|scene| format.make(&snapshot, &scene))
            .and_then(|made| self.publish_mesh_export(format, path, &made));
        self.report_export_outcome(format.key(), path, result)
    }

    /// Starts making the file on a thread; [`Self::poll_mesh_export`] writes it.
    pub(super) fn start_mesh_export(
        &mut self,
        format: MeshFormat,
        path: PathBuf,
        context: &egui::Context,
    ) {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let scene = match self.current_visible_mesh_scene(&snapshot) {
            Ok(scene) => scene,
            Err(error) => {
                self.show_export_outcome(format.key(), &path, Err(&error));
                return;
            }
        };
        let (sender, receiver) = mpsc::channel();
        let repaint = context.clone();
        std::thread::spawn(move || {
            if sender.send(format.make(&snapshot, &scene)).is_ok() {
                repaint.request_repaint();
            }
        });
        self.file.activity.mesh_export = Some(MeshExportTask {
            format,
            path,
            receiver,
        });
        context.request_repaint();
    }

    /// Drops the export; its thread finishes, but nothing is written.
    pub(super) fn cancel_mesh_export(&mut self) {
        if self.file.activity.mesh_export.take().is_some() {
            self.digest = self.catalog.text("digest-cancelled");
        }
    }

    pub(super) fn poll_mesh_export(&mut self, context: &egui::Context) {
        let Some(task) = self.file.activity.mesh_export.as_ref() else {
            return;
        };
        let made = match task.receiver.try_recv() {
            Ok(made) => made,
            Err(TryRecvError::Empty) => return,
            Err(error @ TryRecvError::Disconnected) => Err(ExportError::failed(error)),
        };
        let task = self
            .file
            .activity
            .mesh_export
            .take()
            .expect("polled export");
        let result = made.and_then(|made| self.publish_mesh_export(task.format, &task.path, &made));
        self.show_export_outcome(task.format.key(), &task.path, result.as_ref());
        context.request_repaint();
    }

    /// Asks for consent and writes the file with its loss report.
    fn publish_mesh_export(
        &mut self,
        format: MeshFormat,
        path: &Path,
        made: &MadeMesh,
    ) -> Result<Written, ExportError> {
        let report_path = path.with_extension(format!("{}.loss.txt", format.key()));
        let precondition = self.export_precondition(path, &report_path)?;
        let report = crate::export_bundle::loss_report_naming(&made.loss_report, &made.bytes);
        let evidence = super::export::export_bundle_evidence(
            format.evidence_domain(),
            path,
            &made.bytes,
            &report_path,
            report.as_bytes(),
        );
        self.authorize_export_bundle(
            format.consent(),
            path,
            &report_path,
            &precondition,
            &evidence,
        )?;
        write_export_bundle(
            path,
            &made.bytes,
            &report_path,
            report.as_bytes(),
            &precondition,
        )?;
        Ok(Written::with_loss_report(path, &report_path))
    }
}

#[cfg(test)]
mod skp_geometry_dedup_tests {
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

        let first = skp_mesh_geometry_signature(&first_vertices, &first_triangles).unwrap();
        let second = skp_mesh_geometry_signature(&second_vertices, &second_triangles).unwrap();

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
        let forward = skp_mesh_geometry_signature(&vertices, &[[0, 1, 2]]).unwrap();
        let reversed = skp_mesh_geometry_signature(&vertices, &[[0, 2, 1]]).unwrap();

        let forward_key: SkpTriangleKey = forward[0];
        let reversed_key: SkpTriangleKey = reversed[0];
        assert_ne!(forward_key, reversed_key);
    }
}
