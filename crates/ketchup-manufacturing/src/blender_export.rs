use ketchup_geometry::linalg::Vec3;
use ketchup_model::document::{
    DefinitionId, FeatureId, GroupId, InstancePath, InstancePathStep, LocalGroupKey,
    LocalOccurrenceKey, SceneOccurrence, Snapshot, Transform,
};
use ketchup_model::exact_product::{ExactBodyPackage, ExactProductError, MeshExportSource};
use ketchup_model::import::{gltf_point_from_ketchup, gltf_transform_from_ketchup};
use ketchup_model::tolerance::limits;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::num::TryFromIntError;

mod collada;
mod edges;

pub use collada::{DaeExport, model_dae_export, model_dae_export_including_hidden};

const GLB_MAGIC: u32 = 0x4654_6c67;
const GLB_JSON_CHUNK: u32 = 0x4e4f_534a;
const GLB_BIN_CHUNK: u32 = 0x004e_4942;
const GLTF_ARRAY_BUFFER: u32 = 34_962;
const GLTF_ELEMENT_ARRAY_BUFFER: u32 = 34_963;
const GLTF_FLOAT: u32 = 5_126;
const GLTF_UNSIGNED_INT: u32 = 5_125;
const MAX_GLB_EXPORT_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExactGlbExport {
    pub glb: Vec<u8>,
    pub loss_report: String,
    /// Exact source paths to hierarchy nodes, independent of names and body count.
    pub occurrence_nodes: BTreeMap<InstancePath, usize>,
}

#[derive(Clone, Copy)]
pub struct ExactGlbInstance<'a> {
    pub package: &'a ExactBodyPackage,
    pub occurrence: &'a SceneOccurrence,
}

#[derive(Clone, Copy)]
pub struct MeshGlbInstance<'a> {
    pub source: MeshExportSource<'a>,
    pub occurrence: &'a SceneOccurrence,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct GeometryKey {
    definition_id: DefinitionId,
    producer_feature_id: FeatureId,
    result_fingerprint: String,
}

struct GeometryLayout {
    position_accessor: usize,
    index_accessor: usize,
    edge_accessor: Option<usize>,
}

struct SceneLayout {
    nodes: Vec<SceneNode>,
    root_nodes: Vec<usize>,
    occurrence_nodes: BTreeMap<InstancePath, usize>,
}

struct SceneNode {
    name: String,
    /// The Ketchup (Z-up, millimetre) local transform.
    transform: Transform,
    mesh: Option<usize>,
    children: Vec<usize>,
    extras: Value,
}

impl SceneNode {
    fn into_json(self) -> Result<Value, ExactProductError> {
        let mut node = json!({
            "name": self.name,
            "matrix": gltf_matrix(self.transform)?,
            "extras": self.extras
        });
        if let Some(mesh) = self.mesh {
            node["mesh"] = json!(mesh);
        }
        if !self.children.is_empty() {
            node["children"] = json!(self.children);
        }
        Ok(node)
    }
}

pub fn exact_model_glb_export(
    snapshot: &Snapshot,
    instances: &[ExactGlbInstance<'_>],
) -> Result<ExactGlbExport, ExactProductError> {
    let instances = instances
        .iter()
        .map(|instance| MeshGlbInstance {
            source: MeshExportSource::Exact(instance.package),
            occurrence: instance.occurrence,
        })
        .collect::<Vec<_>>();
    model_glb_export(snapshot, &instances)
}

pub fn model_glb_export(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
) -> Result<ExactGlbExport, ExactProductError> {
    if instances
        .iter()
        .any(|instance| !instance.occurrence.visible)
    {
        return Err(ExactProductError::StaleResult);
    }
    export_model(snapshot, instances, false)
}

/// [`model_glb_export`] of the supplied geometry even when the current layer state hides it.
pub fn model_glb_export_including_hidden(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
) -> Result<ExactGlbExport, ExactProductError> {
    export_model(snapshot, instances, false)
}

/// Scene packages need the supplied geometry even when the current layer state
/// hides it, and the edges the Viewer draws, which other readers may refuse.
/// Placements, visibility and source currency are still validated.
pub(crate) fn scene_glb_export(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
) -> Result<ExactGlbExport, ExactProductError> {
    export_model(snapshot, instances, true)
}

fn export_model(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
    include_edges: bool,
) -> Result<ExactGlbExport, ExactProductError> {
    validate_instances(snapshot, instances)?;
    let mut binary = Vec::new();
    let mut buffer_views = Vec::<Value>::new();
    let mut accessors = Vec::<Value>::new();
    let mut geometries = BTreeMap::<GeometryKey, GeometryLayout>::new();
    let mut vertex_count = 0_usize;
    let mut triangle_count = 0_usize;
    for instance in instances {
        let key = geometry_key(instance.source);
        if geometries.contains_key(&key) {
            continue;
        }
        vertex_count = add_with_limit(
            vertex_count,
            instance.source.vertex_count(),
            limits::EXPORT_VERTICES,
        )?;
        triangle_count = add_with_limit(
            triangle_count,
            instance.source.triangle_count(),
            limits::EXPORT_TRIANGLES,
        )?;
        let layout = append_geometry(
            instance.source,
            include_edges,
            &mut binary,
            &mut buffer_views,
            &mut accessors,
        )?;
        if binary.len() > MAX_GLB_EXPORT_BYTES {
            return Err(ExactProductError::ExportResourceLimit);
        }
        geometries.insert(key, layout);
    }

    let mut material_indices = BTreeMap::<[u8; 3], usize>::new();
    let mut materials = Vec::<Value>::new();
    let mut mesh_indices = BTreeMap::<(GeometryKey, Option<[u8; 3]>), usize>::new();
    let mut meshes = Vec::<Value>::new();
    let mut instance_meshes = Vec::with_capacity(instances.len());
    for instance in instances {
        let geometry_key = geometry_key(instance.source);
        let mesh_key = (geometry_key.clone(), instance.occurrence.color());
        let mesh_index = if let Some(index) = mesh_indices.get(&mesh_key) {
            *index
        } else {
            let geometry = &geometries[&geometry_key];
            let mut primitive = json!({
                "attributes": {"POSITION": geometry.position_accessor},
                "indices": geometry.index_accessor,
                "mode": 4
            });
            if let Some(color) = instance.occurrence.color() {
                let material_index = *material_indices.entry(color).or_insert_with(|| {
                    let index = materials.len();
                    materials.push(material_json(color));
                    index
                });
                primitive["material"] = json!(material_index);
            }
            let mut primitives = vec![primitive];
            if let Some(indices) = geometry.edge_accessor {
                primitives.push(json!({
                    "attributes": {"POSITION": geometry.position_accessor},
                    "indices": indices,
                    "mode": 1
                }));
            }
            let index = meshes.len();
            meshes.push(json!({
                "name": instance.occurrence.definition_name,
                "primitives": primitives
            }));
            mesh_indices.insert(mesh_key, index);
            index
        };
        instance_meshes.push(mesh_index);
    }

    let SceneLayout {
        nodes,
        root_nodes,
        occurrence_nodes,
    } = build_scene_nodes(snapshot, instances, &instance_meshes)?;
    let nodes = nodes
        .into_iter()
        .map(SceneNode::into_json)
        .collect::<Result<Vec<_>, _>>()?;
    let mut document = json!({
        "asset": {
            "version": "2.0",
            "generator": "Ketchup",
            "extras": {
                "ketchupSourceDigest": snapshot.digest_without_guides(),
                "ketchupSourceUnit": "millimetre",
                "unit": "metre",
                "upAxis": "Y"
            }
        },
        "scene": 0,
        "scenes": [{"name": "Ketchup model", "nodes": root_nodes}],
        "nodes": nodes,
        "meshes": meshes,
        "buffers": [{"byteLength": binary.len()}],
        "bufferViews": buffer_views,
        "accessors": accessors
    });
    if !materials.is_empty() {
        document["materials"] = Value::Array(materials);
    }
    let glb = encode_glb(&document, &binary)?;
    if glb.len() > MAX_GLB_EXPORT_BYTES {
        return Err(ExactProductError::ExportResourceLimit);
    }
    let canonical_mesh_count = instances
        .iter()
        .filter(|instance| instance.source.is_canonical())
        .count();
    let loss_report = format!(
        "authority=validated exact tessellations and canonical mesh bodies\nformat=glTF 2.0 binary (GLB)\nconversion=current-visible-model-to-instanced-mesh-scene\nunit_conversion=millimetres to metres\naxis_conversion=Ketchup Z-up to glTF Y-up\nhierarchy=canonical global groups, component occurrences, local groups, and nested occurrences\nmaterials=resolved occurrence sRGB colors\nblender_background_import_verified=false\neditability_loss=canonical features, rules, dimensions, constraints, and Undo history are not preserved\ntopology_loss=exact topology, analytic surfaces, and durable face identity are not preserved\ntolerance_loss=exact geometry uses its accepted tessellation; canonical mesh vertices are preserved\nsource_digest={}\noccurrence_body_count={}\ncanonical_mesh_occurrence_count={canonical_mesh_count}\nunique_geometry_count={}\nmesh_count={}\nresource_vertex_limit={}\nresource_triangle_limit={}\n",
        snapshot.digest_without_guides(),
        instances.len(),
        geometries.len(),
        mesh_indices.len(),
        limits::EXPORT_VERTICES,
        limits::EXPORT_TRIANGLES,
    );
    Ok(ExactGlbExport {
        glb,
        loss_report,
        occurrence_nodes,
    })
}

/// The checks every mesh scene export makes before it writes anything: a
/// bounded, non-empty set of current bodies on current scene occurrences.
pub(crate) fn validate_instances(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
) -> Result<(), ExactProductError> {
    if instances.is_empty() {
        return Err(ExactProductError::EmptyModelExport);
    }
    if instances.len() > limits::EXPORT_INSTANCES {
        return Err(ExactProductError::ExportResourceLimit);
    }
    if instances
        .iter()
        .any(|instance| !instance.source.is_current(snapshot))
    {
        return Err(ExactProductError::StaleResult);
    }
    if instances
        .iter()
        .any(|instance| instance.source.definition_id() != instance.occurrence.definition_id)
    {
        return Err(ExactProductError::InvalidMeshExport);
    }
    if instances
        .iter()
        .any(|instance| !instance.occurrence.matches_snapshot(snapshot))
    {
        return Err(ExactProductError::StaleResult);
    }
    Ok(())
}

/// Builds the node hierarchy of the scene; `instance_meshes[i]` is the mesh
/// (for COLLADA: the shared component) that the body of `instances[i]` uses.
fn build_scene_nodes(
    snapshot: &Snapshot,
    instances: &[MeshGlbInstance<'_>],
    instance_meshes: &[usize],
) -> Result<SceneLayout, ExactProductError> {
    let mut nodes = Vec::new();
    let mut root_nodes = Vec::new();
    let mut hierarchy = BTreeMap::<String, usize>::new();
    let mut occurrence_nodes = BTreeMap::new();
    for (instance, mesh_index) in instances.iter().zip(instance_meshes) {
        let root_id = instance.occurrence.instance_path.root_occurrence();
        let root_occurrence = snapshot
            .occurrence(root_id)
            .ok_or(ExactProductError::InvalidMeshExport)?;
        let root_key = format!("occurrence:{}", root_id.0);
        let root_index = if let Some(index) = hierarchy.get(&root_key) {
            *index
        } else {
            let parent = root_occurrence
                .parent()
                .map(|group_id| {
                    ensure_global_group(
                        snapshot,
                        group_id,
                        &mut nodes,
                        &mut root_nodes,
                        &mut hierarchy,
                    )
                })
                .transpose()?;
            let index = push_scene_node(
                &mut nodes,
                SceneNode {
                    name: root_occurrence.name().to_owned(),
                    transform: root_occurrence.transform(),
                    mesh: None,
                    children: Vec::new(),
                    extras: json!({
                        "ketchupEntity": "occurrence",
                        "ketchupDefinitionId": root_occurrence.definition_id().0,
                        "ketchupDefinition": snapshot
                            .definition(root_occurrence.definition_id())
                            .ok_or(ExactProductError::InvalidMeshExport)?
                            .name(),
                        "ketchupInstancePath": root_key
                    }),
                },
            );
            attach_scene_node(&mut nodes, &mut root_nodes, parent, index);
            hierarchy.insert(root_key.clone(), index);
            index
        };

        let mut source_path = InstancePath::root(root_id);
        occurrence_nodes.insert(source_path.clone(), root_index);
        let mut owner_definition_id = root_occurrence.definition_id();
        let mut parent_index = root_index;
        let mut path_key = root_key;
        for step in instance.occurrence.instance_path.steps() {
            source_path = source_path.with_step(*step);
            match step {
                InstancePathStep::Group(local_id) => {
                    path_key.push_str(&format!("/group:{}", local_id.0));
                    let key = LocalGroupKey {
                        definition_id: owner_definition_id,
                        local_id: *local_id,
                    };
                    let local = snapshot
                        .local_group(key)
                        .ok_or(ExactProductError::InvalidMeshExport)?;
                    parent_index = ensure_local_scene_node(
                        &mut nodes,
                        &mut hierarchy,
                        parent_index,
                        &path_key,
                        local.name(),
                        local.transform(),
                        json!({
                            "ketchupEntity": "group",
                            "ketchupOwnerDefinitionId": owner_definition_id.0,
                            "ketchupInstancePath": path_key
                        }),
                    );
                }
                InstancePathStep::Occurrence(local_id) => {
                    path_key.push_str(&format!("/occurrence:{}", local_id.0));
                    let key = LocalOccurrenceKey {
                        definition_id: owner_definition_id,
                        local_id: *local_id,
                    };
                    let local = snapshot
                        .local_occurrence(key)
                        .ok_or(ExactProductError::InvalidMeshExport)?;
                    let definition = snapshot
                        .definition(local.definition_id())
                        .ok_or(ExactProductError::InvalidMeshExport)?;
                    parent_index = ensure_local_scene_node(
                        &mut nodes,
                        &mut hierarchy,
                        parent_index,
                        &path_key,
                        local.name(),
                        local.transform(),
                        json!({
                            "ketchupEntity": "occurrence",
                            "ketchupOwnerDefinitionId": owner_definition_id.0,
                            "ketchupDefinitionId": local.definition_id().0,
                            "ketchupDefinition": definition.name(),
                            "ketchupInstancePath": path_key
                        }),
                    );
                    owner_definition_id = local.definition_id();
                    occurrence_nodes.insert(source_path.clone(), parent_index);
                }
            }
        }
        if owner_definition_id != instance.occurrence.definition_id {
            return Err(ExactProductError::InvalidMeshExport);
        }
        occurrence_nodes.insert(instance.occurrence.instance_path.clone(), parent_index);
        if nodes[parent_index].mesh.is_none() {
            nodes[parent_index].mesh = Some(*mesh_index);
            nodes[parent_index].extras["ketchupProducerFeatureId"] =
                json!(instance.source.producer_feature_id().0);
        } else {
            let body_index = push_scene_node(
                &mut nodes,
                SceneNode {
                    name: format!(
                        "{} body {}",
                        instance.occurrence.definition_name,
                        instance.source.producer_feature_id().0
                    ),
                    transform: Transform::identity(),
                    mesh: Some(*mesh_index),
                    children: Vec::new(),
                    extras: json!({
                        "ketchupEntity": "body",
                        "ketchupProducerFeatureId": instance.source.producer_feature_id().0
                    }),
                },
            );
            attach_scene_node(&mut nodes, &mut root_nodes, Some(parent_index), body_index);
        }
    }
    Ok(SceneLayout {
        nodes,
        root_nodes,
        occurrence_nodes,
    })
}

fn ensure_global_group(
    snapshot: &Snapshot,
    group_id: GroupId,
    nodes: &mut Vec<SceneNode>,
    root_nodes: &mut Vec<usize>,
    hierarchy: &mut BTreeMap<String, usize>,
) -> Result<usize, ExactProductError> {
    let key = format!("group:{}", group_id.0);
    if let Some(index) = hierarchy.get(&key) {
        return Ok(*index);
    }
    let group = snapshot
        .group(group_id)
        .ok_or(ExactProductError::InvalidMeshExport)?;
    let parent = group
        .parent()
        .map(|parent_id| ensure_global_group(snapshot, parent_id, nodes, root_nodes, hierarchy))
        .transpose()?;
    let index = push_scene_node(
        nodes,
        SceneNode {
            name: group.name().to_owned(),
            transform: group.transform(),
            mesh: None,
            children: Vec::new(),
            extras: json!({"ketchupEntity": "group", "ketchupGroupId": group_id.0}),
        },
    );
    attach_scene_node(nodes, root_nodes, parent, index);
    hierarchy.insert(key, index);
    Ok(index)
}

fn ensure_local_scene_node(
    nodes: &mut Vec<SceneNode>,
    hierarchy: &mut BTreeMap<String, usize>,
    parent_index: usize,
    key: &str,
    name: &str,
    transform: Transform,
    extras: Value,
) -> usize {
    if let Some(index) = hierarchy.get(key) {
        return *index;
    }
    let index = push_scene_node(
        nodes,
        SceneNode {
            name: name.to_owned(),
            transform,
            mesh: None,
            children: Vec::new(),
            extras,
        },
    );
    nodes[parent_index].children.push(index);
    hierarchy.insert(key.to_owned(), index);
    index
}

fn push_scene_node(nodes: &mut Vec<SceneNode>, node: SceneNode) -> usize {
    let index = nodes.len();
    nodes.push(node);
    index
}

fn attach_scene_node(
    nodes: &mut [SceneNode],
    root_nodes: &mut Vec<usize>,
    parent: Option<usize>,
    index: usize,
) {
    if let Some(parent) = parent {
        nodes[parent].children.push(index);
    } else {
        root_nodes.push(index);
    }
}

fn add_with_limit(
    current: usize,
    additional: usize,
    limit: usize,
) -> Result<usize, ExactProductError> {
    current
        .checked_add(additional)
        .filter(|total| *total <= limit)
        .ok_or(ExactProductError::ExportResourceLimit)
}

fn geometry_key(source: MeshExportSource<'_>) -> GeometryKey {
    GeometryKey {
        definition_id: source.definition_id(),
        producer_feature_id: source.producer_feature_id(),
        result_fingerprint: source.identity(),
    }
}

fn append_geometry(
    source: MeshExportSource<'_>,
    include_edges: bool,
    binary: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> Result<GeometryLayout, ExactProductError> {
    if source.vertex_count() == 0 || source.triangle_count() == 0 {
        return Err(ExactProductError::InvalidMeshExport);
    }
    align_to_four(binary, 0);
    let position_offset = binary.len();
    let mut minimum = [f32::INFINITY; 3];
    let mut maximum = [f32::NEG_INFINITY; 3];
    for index in 0..source.vertex_count() {
        let point = ketchup_point_to_gltf(
            source
                .vertex_position_mm(index)
                .ok_or(ExactProductError::InvalidMeshExport)?,
        )?;
        for axis in 0..3 {
            minimum[axis] = minimum[axis].min(point[axis]);
            maximum[axis] = maximum[axis].max(point[axis]);
            binary.extend_from_slice(&point[axis].to_le_bytes());
        }
    }
    let position_length = binary.len() - position_offset;
    let position_view = buffer_views.len();
    buffer_views.push(json!({
        "buffer": 0,
        "byteOffset": position_offset,
        "byteLength": position_length,
        "target": GLTF_ARRAY_BUFFER
    }));
    let position_accessor = accessors.len();
    accessors.push(json!({
        "bufferView": position_view,
        "byteOffset": 0,
        "componentType": GLTF_FLOAT,
        "count": source.vertex_count(),
        "type": "VEC3",
        "min": minimum,
        "max": maximum
    }));

    align_to_four(binary, 0);
    let index_offset = binary.len();
    for triangle_index in 0..source.triangle_count() {
        let indices = source
            .triangle_indices(triangle_index)
            .ok_or(ExactProductError::InvalidMeshExport)?;
        for index in indices {
            if index as usize >= source.vertex_count() {
                return Err(ExactProductError::InvalidMeshExport);
            }
            binary.extend_from_slice(&index.to_le_bytes());
        }
    }
    let index_length = binary.len() - index_offset;
    let index_view = buffer_views.len();
    buffer_views.push(json!({
        "buffer": 0,
        "byteOffset": index_offset,
        "byteLength": index_length,
        "target": GLTF_ELEMENT_ARRAY_BUFFER
    }));
    let index_accessor = accessors.len();
    accessors.push(json!({
        "bufferView": index_view,
        "byteOffset": 0,
        "componentType": GLTF_UNSIGNED_INT,
        "count": source.triangle_count() * 3,
        "type": "SCALAR"
    }));
    let edge_accessor = if include_edges {
        append_edges(source, binary, buffer_views, accessors)?
    } else {
        None
    };
    Ok(GeometryLayout {
        position_accessor,
        index_accessor,
        edge_accessor,
    })
}

fn append_edges(
    source: MeshExportSource<'_>,
    binary: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> Result<Option<usize>, ExactProductError> {
    let edges = edges::feature_edges(source)?;
    if edges.is_empty() {
        return Ok(None);
    }
    let byte_length = edges
        .len()
        .checked_mul(8)
        .ok_or(ExactProductError::ExportResourceLimit)?;
    add_with_limit(binary.len(), byte_length, MAX_GLB_EXPORT_BYTES)?;
    let byte_offset = binary.len();
    for edge in &edges {
        for index in edge {
            binary.extend_from_slice(&index.to_le_bytes());
        }
    }
    let view = buffer_views.len();
    buffer_views.push(json!({
        "buffer": 0, "byteOffset": byte_offset, "byteLength": byte_length,
        "target": GLTF_ELEMENT_ARRAY_BUFFER
    }));
    let accessor = accessors.len();
    accessors.push(json!({
        "bufferView": view, "byteOffset": 0, "componentType": GLTF_UNSIGNED_INT,
        "count": edges.len() * 2, "type": "SCALAR"
    }));
    Ok(Some(accessor))
}

fn ketchup_point_to_gltf(point_mm: [f64; 3]) -> Result<[f32; 3], ExactProductError> {
    let point = gltf_point_from_ketchup(Vec3::from(point_mm));
    if !point.is_finite() {
        return Err(ExactProductError::InvalidMeshExport);
    }
    let point = point.to_array().map(|value| value as f32);
    if point.iter().any(|value| !value.is_finite()) {
        return Err(ExactProductError::InvalidMeshExport);
    }
    Ok(point)
}

fn gltf_matrix(transform: Transform) -> Result<[f64; 16], ExactProductError> {
    let converted = gltf_transform_from_ketchup(transform.affine());
    if !converted.translation.is_finite() || converted.linear.is_singular() {
        return Err(ExactProductError::InvalidMeshExport);
    }
    Ok(converted.to_column_major())
}

fn material_json(color: [u8; 3]) -> Value {
    let [red, green, blue] = color.map(srgb_channel_to_linear);
    json!({
        "name": format!("Ketchup #{:02X}{:02X}{:02X}", color[0], color[1], color[2]),
        "pbrMetallicRoughness": {
            "baseColorFactor": [red, green, blue, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 0.8
        }
    })
}

fn srgb_channel_to_linear(channel: u8) -> f64 {
    let value = f64::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encode_glb(document: &Value, binary: &[u8]) -> Result<Vec<u8>, ExactProductError> {
    let mut json_bytes = serde_json::to_vec(document)
        .map_err(|error| ExactProductError::InvalidMeshExport.because(error))?;
    align_to_four(&mut json_bytes, b' ');
    let mut binary = binary.to_vec();
    align_to_four(&mut binary, 0);
    let total_length = 12_usize
        .checked_add(8)
        .and_then(|length| length.checked_add(json_bytes.len()))
        .and_then(|length| length.checked_add(8))
        .and_then(|length| length.checked_add(binary.len()))
        .and_then(|length| u32::try_from(length).ok())
        .ok_or(ExactProductError::InvalidMeshExport)?;
    let json_length = u32::try_from(json_bytes.len())
        .map_err(|_out_of_range: TryFromIntError| ExactProductError::InvalidMeshExport)?;
    let binary_length = u32::try_from(binary.len())
        .map_err(|_out_of_range: TryFromIntError| ExactProductError::InvalidMeshExport)?;
    let mut glb = Vec::with_capacity(total_length as usize);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&2_u32.to_le_bytes());
    glb.extend_from_slice(&total_length.to_le_bytes());
    glb.extend_from_slice(&json_length.to_le_bytes());
    glb.extend_from_slice(&GLB_JSON_CHUNK.to_le_bytes());
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&binary_length.to_le_bytes());
    glb.extend_from_slice(&GLB_BIN_CHUNK.to_le_bytes());
    glb.extend_from_slice(&binary);
    Ok(glb)
}

fn align_to_four(bytes: &mut Vec<u8>, padding: u8) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(padding);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_geometry::linalg::Affine3;

    #[test]
    fn gltf_matrix_maps_points_like_the_vertex_conversion_and_inverts_back() {
        // A rotation about z, a non-uniform scale and a translation.
        let transform = Transform::from_matrix([
            0.0, -2.0, 0.0, 10.0, 1.0, 0.0, 0.0, -5.0, 0.0, 0.0, 3.0, 7.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .unwrap();
        let exported = Affine3::from_column_major(gltf_matrix(transform).unwrap());
        let point = Vec3::new(4.0, 6.0, -2.0);
        let gltf_point = gltf_point_from_ketchup(point);
        let expected = gltf_point_from_ketchup(transform.affine().transform_point(point));
        assert!(exported.transform_point(gltf_point).distance(expected) < 1.0e-12);
        let back = exported.invert().unwrap().transform_point(expected);
        assert!(back.distance(gltf_point) < 1.0e-12);
        let flat = Transform::from_matrix([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .unwrap();
        assert_eq!(gltf_matrix(flat), Err(ExactProductError::InvalidMeshExport));
    }
}
