//! Native SketchUp `.skp` export through the vendored OpenSKP 1.11 writer, in pure Rust: no
//! SketchUp SDK, no DLL, and no main-thread rule.
//!
//! The classic format (v17, SketchUp 2017) is written from one [`SkpModelInput`]; SketchUp
//! 2017 and every newer SketchUp open it. The mapping goes through [`Writer`], so it does not
//! depend on the writer's handles.
//!
//! Mapping:
//! - each material becomes a solid-colour material (alpha below 255 becomes its opacity);
//!   names are made unique, as OpenSKP merges materials of the same name;
//! - each component definition becomes a component definition whose coplanar, edge-connected
//!   triangles of one material are one face ([`merged_faces`]), with its front and back
//!   material and its size as attributes;
//! - each group becomes a group definition placed as a group, so the hierarchy is kept;
//! - instances and groups keep their name, transform (rotation, scale and translation), hidden
//!   state and instance material.
//!
//! Coordinates go from millimetres to SketchUp inches.

use crate::model_input::{
    SkpDefinitionInput, SkpGroupInput, SkpInstanceInput, SkpModelError, SkpModelInput,
    SkpNodeInput, validate_model,
};
use ketchup_geometry::linalg::{Vec3, cross, dot};
use openskp::{
    ComponentDefinitionBuilder, DefinitionHandle, DefinitionOptions, FaceOptions,
    GroupInstanceOptions, InstanceOptions, SkpBuilder, SkpWriteError,
};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

const MM_PER_INCH: f64 = 25.4;

/// Why the OpenSKP export failed.
#[derive(Debug)]
pub enum OpenSkpExportError {
    /// The model is not valid for export.
    Invalid(SkpModelError),
    /// A transform's last row is not `[0, 0, 0, 1]`: SketchUp placements are affine.
    NotAffine { name: String, last_row: [f64; 4] },
    /// OpenSKP refused a step; `step` names what was being written.
    Write { step: String, cause: SkpWriteError },
}

impl fmt::Display for OpenSkpExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(cause) => write!(formatter, "the model cannot be exported: {cause}"),
            Self::NotAffine { name, last_row } => write!(
                formatter,
                "the placement of \"{name}\" is not affine (last row {last_row:?})"
            ),
            Self::Write { step, cause } => write!(formatter, "OpenSKP failed {step}: {cause}"),
        }
    }
}

impl std::error::Error for OpenSkpExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(cause) => Some(cause),
            Self::Write { cause, .. } => Some(cause),
            Self::NotAffine { .. } => None,
        }
    }
}

fn step<T>(
    result: Result<T, SkpWriteError>,
    what: impl FnOnce() -> String,
) -> Result<T, OpenSkpExportError> {
    result.map_err(|cause| OpenSkpExportError::Write {
        step: what(),
        cause,
    })
}

/// A row-major Ketchup transform (translation in millimetres) as OpenSKP's row-major 3x3 and
/// translation in inches.
fn placement(name: &str, m: &[f64; 16]) -> Result<([f64; 9], [f64; 3]), OpenSkpExportError> {
    let last_row = [m[12], m[13], m[14], m[15]];
    if last_row != [0.0, 0.0, 0.0, 1.0] {
        return Err(OpenSkpExportError::NotAffine {
            name: name.to_owned(),
            last_row,
        });
    }
    Ok((
        [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]],
        [m[3] / MM_PER_INCH, m[7] / MM_PER_INCH, m[11] / MM_PER_INCH],
    ))
}

/// A placement to write inside a definition or at the root, its definition already closed.
enum Placed<H> {
    Instance {
        handle: H,
        options: InstanceOptions,
    },
    Group {
        handle: H,
        options: GroupInstanceOptions,
    },
}

/// A definition being written by one of OpenSKP's writers.
trait DefinitionWriter {
    type Handle;
    fn add_face(&mut self, outer: &[[f64; 3]], options: &FaceOptions) -> Result<(), SkpWriteError>;
    fn add_instance(
        &mut self,
        handle: &Self::Handle,
        options: &InstanceOptions,
    ) -> Result<(), SkpWriteError>;
    fn add_group_instance(
        &mut self,
        handle: &Self::Handle,
        options: &GroupInstanceOptions,
    ) -> Result<(), SkpWriteError>;
    fn close(self) -> Result<Self::Handle, SkpWriteError>;
}

/// An OpenSKP writer: its definition handles and how a group comes to the root.
trait Writer: Sized {
    type Handle: Clone;
    type Definition<'w>: DefinitionWriter<Handle = Self::Handle>
    where
        Self: 'w;
    fn add_material(&mut self, name: &str, rgba: [u8; 4]) -> Result<i32, SkpWriteError>;
    fn add_definition(
        &mut self,
        name: &str,
        options: &DefinitionOptions,
    ) -> Result<Self::Definition<'_>, SkpWriteError>;
    /// A group at the root, its children prepared.
    fn root_group(
        &mut self,
        definition_name: &str,
        options: GroupInstanceOptions,
        children: Vec<Placed<Self::Handle>>,
    ) -> Result<(), OpenSkpExportError>;
    fn place_instance(
        &mut self,
        handle: &Self::Handle,
        options: &InstanceOptions,
    ) -> Result<(), SkpWriteError>;
    fn finish(self) -> Result<Vec<u8>, OpenSkpExportError>;
}

/// Adds `children` to the definition `builder` writes, named `name`.
fn add_children<D: DefinitionWriter>(
    builder: &mut D,
    name: &str,
    children: Vec<Placed<D::Handle>>,
) -> Result<(), OpenSkpExportError> {
    for child in children {
        match child {
            Placed::Instance { handle, options } => {
                step(builder.add_instance(&handle, &options), || {
                    format!("placing an instance inside \"{name}\"")
                })?;
            }
            Placed::Group { handle, options } => {
                step(builder.add_group_instance(&handle, &options), || {
                    format!("placing a group inside \"{name}\"")
                })?;
            }
        }
    }
    Ok(())
}

impl DefinitionWriter for ComponentDefinitionBuilder<'_> {
    type Handle = DefinitionHandle;
    fn add_face(&mut self, outer: &[[f64; 3]], options: &FaceOptions) -> Result<(), SkpWriteError> {
        ComponentDefinitionBuilder::add_face(self, outer, options)
    }
    fn add_instance(
        &mut self,
        handle: &DefinitionHandle,
        options: &InstanceOptions,
    ) -> Result<(), SkpWriteError> {
        ComponentDefinitionBuilder::add_instance(self, *handle, options)
    }
    fn add_group_instance(
        &mut self,
        handle: &DefinitionHandle,
        options: &GroupInstanceOptions,
    ) -> Result<(), SkpWriteError> {
        ComponentDefinitionBuilder::add_group_instance(self, *handle, options)
    }
    fn close(mut self) -> Result<DefinitionHandle, SkpWriteError> {
        ComponentDefinitionBuilder::close(&mut self)
    }
}

/// The classic writer. It takes every definition before the first placement at the root,
/// so the root groups' definitions are written with the others and placed at the end.
struct Classic {
    skp: SkpBuilder,
    root_groups: Vec<(DefinitionHandle, GroupInstanceOptions)>,
}

impl Writer for Classic {
    type Handle = DefinitionHandle;
    type Definition<'w> = ComponentDefinitionBuilder<'w>;
    fn add_material(&mut self, name: &str, rgba: [u8; 4]) -> Result<i32, SkpWriteError> {
        self.skp.add_material(name, rgba, None)
    }
    fn add_definition(
        &mut self,
        name: &str,
        options: &DefinitionOptions,
    ) -> Result<ComponentDefinitionBuilder<'_>, SkpWriteError> {
        self.skp.add_component_definition(name, options)
    }
    fn root_group(
        &mut self,
        definition_name: &str,
        options: GroupInstanceOptions,
        children: Vec<Placed<DefinitionHandle>>,
    ) -> Result<(), OpenSkpExportError> {
        let group = DefinitionOptions {
            is_group: true,
            ..DefinitionOptions::default()
        };
        let mut builder = step(self.add_definition(definition_name, &group), || {
            format!("starting group \"{definition_name}\"")
        })?;
        add_children(&mut builder, definition_name, children)?;
        let handle = step(DefinitionWriter::close(builder), || {
            format!("closing group \"{definition_name}\"")
        })?;
        self.root_groups.push((handle, options));
        Ok(())
    }
    fn place_instance(
        &mut self,
        handle: &DefinitionHandle,
        options: &InstanceOptions,
    ) -> Result<(), SkpWriteError> {
        self.skp.add_instance(*handle, options)
    }
    fn finish(mut self) -> Result<Vec<u8>, OpenSkpExportError> {
        for (handle, options) in &self.root_groups {
            step(self.skp.add_group_instance(*handle, options), || {
                format!(
                    "placing group \"{}\"",
                    options.name.as_deref().unwrap_or("")
                )
            })?;
        }
        step(self.skp.to_bytes(), || "serializing the file".to_owned())
    }
}

/// A group's prepared children, the name of its definition and its placement.
type PreparedGroup<H> = (Vec<Placed<H>>, String, GroupInstanceOptions);

struct Exporter<'a, W: Writer> {
    skp: W,
    definitions: BTreeMap<u64, &'a SkpDefinitionInput>,
    materials: Vec<i32>,
    closed: BTreeMap<u64, W::Handle>,
    groups_written: usize,
}

impl<'a, W: Writer> Exporter<'a, W> {
    fn material(&self, index: Option<usize>) -> Option<i32> {
        index.and_then(|index| self.materials.get(index).copied())
    }

    /// Writes every definition a node needs (children first) and returns how to place it.
    fn prepare(&mut self, node: &'a SkpNodeInput) -> Result<Placed<W::Handle>, OpenSkpExportError> {
        match node {
            SkpNodeInput::Instance(instance) => {
                let (handle, options) = self.prepare_instance(instance)?;
                Ok(Placed::Instance { handle, options })
            }
            SkpNodeInput::Group(group) => {
                let (children, definition_name, options) = self.prepare_group(group)?;
                let handle = self.write_definition(&definition_name, true, &[], children)?;
                Ok(Placed::Group { handle, options })
            }
        }
    }

    fn prepare_instance(
        &mut self,
        instance: &'a SkpInstanceInput,
    ) -> Result<(W::Handle, InstanceOptions), OpenSkpExportError> {
        let handle = self.definition(instance.definition_key)?;
        let (matrix3x3, translation) = placement(&instance.name, &instance.transform_row_major_mm)?;
        Ok((
            handle,
            InstanceOptions {
                name: Some(instance.name.clone()),
                translation,
                matrix3x3: Some(matrix3x3),
                material: self.material(instance.material),
                hidden: instance.hidden,
                ..InstanceOptions::default()
            },
        ))
    }

    fn prepare_group(
        &mut self,
        group: &'a SkpGroupInput,
    ) -> Result<PreparedGroup<W::Handle>, OpenSkpExportError> {
        let children = group
            .children
            .iter()
            .map(|child| self.prepare(child))
            .collect::<Result<Vec<_>, _>>()?;
        self.groups_written += 1;
        let definition_name = format!("{}#{}", group.name, self.groups_written);
        let (matrix3x3, translation) = placement(&group.name, &group.transform_row_major_mm)?;
        let options = GroupInstanceOptions {
            name: Some(group.name.clone()),
            translation,
            matrix3x3: Some(matrix3x3),
            material: self.material(group.material),
            hidden: group.hidden,
            ..GroupInstanceOptions::default()
        };
        Ok((children, definition_name, options))
    }

    /// The handle of a component definition, written on first use (its children first).
    fn definition(&mut self, key: u64) -> Result<W::Handle, OpenSkpExportError> {
        if let Some(handle) = self.closed.get(&key) {
            return Ok(handle.clone());
        }
        let Some(definition) = self.definitions.get(&key).copied() else {
            return Err(OpenSkpExportError::Invalid(
                SkpModelError::UnknownDefinition {
                    place: "an instance".to_owned(),
                    key,
                },
            ));
        };
        let children = definition
            .children
            .iter()
            .map(|child| self.prepare(child))
            .collect::<Result<Vec<_>, _>>()?;
        let handle =
            self.write_definition(&definition.name, false, &definition.meshes, children)?;
        self.closed.insert(key, handle.clone());
        Ok(handle)
    }

    fn write_definition(
        &mut self,
        name: &str,
        is_group: bool,
        meshes: &[crate::model_input::SkpMeshPartInput],
        children: Vec<Placed<W::Handle>>,
    ) -> Result<W::Handle, OpenSkpExportError> {
        let mut faces = Vec::new();
        for (part_index, part) in meshes.iter().enumerate() {
            faces.extend(merged_faces(name, part_index, part)?);
        }
        let attribute_dicts = if is_group {
            Vec::new()
        } else {
            size_attributes(name, meshes)
        };
        let materials = self.materials.clone();
        let material = |index: Option<usize>| index.and_then(|index| materials.get(index).copied());
        let mut builder = step(
            self.skp.add_definition(
                name,
                &DefinitionOptions {
                    is_group,
                    attribute_dicts,
                    ..DefinitionOptions::default()
                },
            ),
            || format!("starting definition \"{name}\""),
        )?;
        let inches = |loop_mm: &[[f64; 3]]| -> Vec<[f64; 3]> {
            loop_mm
                .iter()
                .map(|p| [p[0] / MM_PER_INCH, p[1] / MM_PER_INCH, p[2] / MM_PER_INCH])
                .collect()
        };
        for (face_index, face) in faces.iter().enumerate() {
            step(
                builder.add_face(
                    &inches(&face.outer),
                    &FaceOptions {
                        material: material(face.front),
                        back_material: material(face.back),
                        holes: face.holes.iter().map(|hole| inches(hole)).collect(),
                        ..FaceOptions::default()
                    },
                ),
                || {
                    format!(
                        "writing face {face_index} ({} corners, {} holes) of \"{name}\"",
                        face.outer.len(),
                        face.holes.len()
                    )
                },
            )?;
        }
        add_children(&mut builder, name, children)?;
        step(builder.close(), || format!("closing definition \"{name}\""))
    }
}

/// The model written by `skp`: materials, then every definition (children first), then the
/// root placements.
fn export<W: Writer>(model: &SkpModelInput, mut skp: W) -> Result<Vec<u8>, OpenSkpExportError> {
    validate_model(model).map_err(OpenSkpExportError::Invalid)?;
    let names = unique_names(model.materials.iter().map(|material| material.name.clone()));
    let mut materials = Vec::with_capacity(model.materials.len());
    for (material, name) in model.materials.iter().zip(&names) {
        materials.push(step(skp.add_material(name, material.rgba), || {
            format!("writing material \"{name}\"")
        })?);
    }
    let mut exporter = Exporter {
        skp,
        definitions: model
            .definitions
            .iter()
            .map(|definition| (definition.key, definition))
            .collect(),
        materials,
        closed: BTreeMap::new(),
        groups_written: 0,
    };
    let mut instances = Vec::new();
    for node in &model.root_nodes {
        match node {
            SkpNodeInput::Instance(instance) => {
                instances.push(exporter.prepare_instance(instance)?)
            }
            SkpNodeInput::Group(group) => {
                let (children, definition_name, options) = exporter.prepare_group(group)?;
                exporter
                    .skp
                    .root_group(&definition_name, options, children)?;
            }
        }
    }
    for (handle, options) in &instances {
        step(exporter.skp.place_instance(handle, options), || {
            format!("placing \"{}\"", options.name.as_deref().unwrap_or(""))
        })?;
    }
    exporter.skp.finish()
}

/// One SketchUp face: an outer loop and its holes, in definition millimetres, with its
/// front and back material indices into `SkpModelInput::materials`.
#[derive(Debug, Clone, PartialEq)]
struct MergedFace {
    outer: Vec<[f64; 3]>,
    holes: Vec<Vec<[f64; 3]>>,
    front: Option<usize>,
    back: Option<usize>,
}

/// `a - b`, through `ketchup_geometry`'s vector type.
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    (Vec3::from(a) - Vec3::from(b)).into()
}

/// Front material, back material, quantized unit normal and quantized plane offset.
type PlaneKey = (Option<usize>, Option<usize>, [u64; 3], u64);

/// `value` rounded to steps of `1 / per_unit`, as exact bits (so -0.0 and 0.0 key alike).
fn quantized(value: f64, per_unit: f64) -> u64 {
    ((value * per_unit).round() + 0.0).to_bits()
}

/// At least three corners: a loop that encloses an area.
fn is_polygon(corners: &[usize]) -> bool {
    matches!(corners, [_, _, _, ..])
}

/// The mesh's triangles as SketchUp faces: triangles that lie in one plane, share edges and
/// carry the same materials become one face (with holes where they enclose some), so SketchUp
/// shows no triangulation diagonals. A set whose boundary is not a clean loop (a pinch point,
/// an edge shared by more than two triangles) stays as its triangles. Vertices are matched by
/// their exact coordinates; nothing is moved.
fn merged_faces(
    name: &str,
    part_index: usize,
    part: &crate::model_input::SkpMeshPartInput,
) -> Result<Vec<MergedFace>, OpenSkpExportError> {
    use std::collections::HashMap;

    let vertices = &part.mesh.vertices_mm;
    // Canonical vertex ids by exact coordinates (-0.0 counted as 0.0).
    let mut ids: HashMap<[u64; 3], usize> = HashMap::new();
    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut canonical = Vec::with_capacity(vertices.len());
    for vertex in vertices {
        let key = [
            (vertex[0] + 0.0).to_bits(),
            (vertex[1] + 0.0).to_bits(),
            (vertex[2] + 0.0).to_bits(),
        ];
        let id = *ids.entry(key).or_insert_with(|| {
            positions.push(*vertex);
            positions.len() - 1
        });
        canonical.push(id);
    }

    struct Triangle {
        corners: [usize; 3],
        normal: [f64; 3],
        front: Option<usize>,
        back: Option<usize>,
    }
    let mut triangles = Vec::with_capacity(part.mesh.triangles.len());
    for (triangle_index, triangle) in part.mesh.triangles.iter().enumerate() {
        let mut corners = [0usize; 3];
        for (corner, vertex_index) in triangle.iter().enumerate() {
            let Some(id) = canonical.get(*vertex_index) else {
                return Err(OpenSkpExportError::Invalid(
                    SkpModelError::VertexOutOfRange {
                        place: format!("definition {name:?}, part {part_index}"),
                        triangle: triangle_index,
                        corner,
                        vertex: *vertex_index,
                        vertex_count: vertices.len(),
                    },
                ));
            };
            corners[corner] = *id;
        }
        let [a, b, c] = corners.map(|id| positions[id]);
        let raw = cross(difference(b, a), difference(c, a));
        let length = dot(raw, raw).sqrt();
        if corners[0] == corners[1]
            || corners[1] == corners[2]
            || corners[0] == corners[2]
            || length.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        {
            // No area: nothing SketchUp could draw, so the face is left out.
            continue;
        }
        triangles.push(Triangle {
            corners,
            normal: [raw[0] / length, raw[1] / length, raw[2] / length],
            front: part.front_materials.get(triangle_index).copied().flatten(),
            back: part.back_materials.get(triangle_index).copied().flatten(),
        });
    }

    // Triangles of one plane (normal to a millionth, offset to a thousandth of a millimetre)
    // and the same materials.
    let mut planes: BTreeMap<PlaneKey, Vec<usize>> = BTreeMap::new();
    for (index, triangle) in triangles.iter().enumerate() {
        let n = triangle.normal;
        let offset = dot(n, positions[triangle.corners[0]]);
        let key = (
            triangle.front,
            triangle.back,
            [
                quantized(n[0], 1e6),
                quantized(n[1], 1e6),
                quantized(n[2], 1e6),
            ],
            quantized(offset, 1e3),
        );
        planes.entry(key).or_default().push(index);
    }

    let as_face = |triangle: &Triangle| MergedFace {
        outer: triangle.corners.iter().map(|id| positions[*id]).collect(),
        holes: Vec::new(),
        front: triangle.front,
        back: triangle.back,
    };

    let mut faces = Vec::new();
    for members in planes.values() {
        // Connected sets: triangles sharing an edge.
        let mut parent: Vec<usize> = (0..members.len()).collect();
        fn find(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        let mut by_edge: HashMap<(usize, usize), usize> = HashMap::new();
        for (local, &index) in members.iter().enumerate() {
            let c = triangles[index].corners;
            for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
                let key = (a.min(b), a.max(b));
                if let Some(&other) = by_edge.get(&key) {
                    let (x, y) = (find(&mut parent, local), find(&mut parent, other));
                    parent[x] = y;
                } else {
                    by_edge.insert(key, local);
                }
            }
        }
        let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (local, &member) in members.iter().enumerate() {
            let root = find(&mut parent, local);
            sets.entry(root).or_default().push(member);
        }
        for set in sets.values() {
            if let [only] = set.as_slice() {
                faces.push(as_face(&triangles[*only]));
                continue;
            }
            match boundary_loops(set.iter().map(|&i| triangles[i].corners), &positions) {
                Some((outer, holes)) => {
                    let triangle = &triangles[set[0]];
                    let point = |id: &usize| positions[*id];
                    faces.push(MergedFace {
                        outer: outer.iter().map(point).collect(),
                        holes: holes
                            .iter()
                            .map(|hole| hole.iter().map(point).collect())
                            .collect(),
                        front: triangle.front,
                        back: triangle.back,
                    });
                }
                None => faces.extend(set.iter().map(|&i| as_face(&triangles[i]))),
            }
        }
    }
    Ok(faces)
}

/// The boundary of an edge-connected set of coplanar, consistently wound triangles: the outer
/// loop (wound as the triangles) and the holes. `None` when the boundary is not made of
/// simple loops, or not of exactly one outer loop.
fn boundary_loops(
    triangles: impl Iterator<Item = [usize; 3]>,
    positions: &[[f64; 3]],
) -> Option<(Vec<usize>, Vec<Vec<usize>>)> {
    use std::collections::HashMap;

    let mut directed: HashMap<(usize, usize), usize> = HashMap::new();
    let mut normal = [0.0; 3];
    for c in triangles {
        let [a, b, d] = c.map(|id| positions[id]);
        let n = cross(difference(b, a), difference(d, a));
        normal = [normal[0] + n[0], normal[1] + n[1], normal[2] + n[2]];
        for edge in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            *directed.entry(edge).or_insert(0) += 1;
        }
    }
    let mut next: HashMap<usize, usize> = HashMap::new();
    for (&(a, b), &count) in &directed {
        let reverse = directed.get(&(b, a)).copied().unwrap_or(0);
        if count > 1 || reverse > 1 {
            return None; // an edge shared the same way twice: not a manifold sheet
        }
        if reverse == 0 && next.insert(a, b).is_some() {
            return None; // two boundary edges leave one vertex: a pinch point
        }
    }
    let mut loops: Vec<Vec<usize>> = Vec::new();
    let mut remaining = next.clone();
    while let Some(&start) = remaining.keys().next() {
        let mut current = start;
        let mut lp = Vec::new();
        loop {
            lp.push(current);
            let following = remaining.remove(&current)?;
            if following == start {
                break;
            }
            if lp.len() > next.len() {
                return None;
            }
            current = following;
        }
        loops.push(lp);
    }
    let signed_area = |lp: &[usize]| {
        let mut sum = [0.0; 3];
        for (i, &id) in lp.iter().enumerate() {
            let p = positions[id];
            let q = positions[lp[(i + 1) % lp.len()]];
            let c = cross(p, q);
            sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
        }
        dot(sum, normal)
    };
    let (outer, holes): (Vec<Vec<usize>>, Vec<Vec<usize>>) =
        loops.into_iter().partition(|lp| signed_area(lp) > 0.0);
    match <[Vec<usize>; 1]>::try_from(outer) {
        Ok([outer]) if is_polygon(&outer) && holes.iter().all(|hole| is_polygon(hole)) => {
            Some((outer, holes))
        }
        _ => None,
    }
}

/// The definition's size along its own axes, in millimetres, for SketchUp to show: a
/// `Ketchup` dictionary (length >= width >= thickness, and the X/Y/Z extents) and the
/// `dynamic_attributes` LenX/LenY/LenZ (in inches, as SketchUp keeps lengths), read-only.
fn size_attributes(
    name: &str,
    meshes: &[crate::model_input::SkpMeshPartInput],
) -> Vec<(String, openskp::AttributeDict)> {
    use openskp::AttributeValue;

    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in meshes.iter().flat_map(|part| &part.mesh.vertices_mm) {
        for axis in 0..3 {
            min[axis] = min[axis].min(vertex[axis]);
            max[axis] = max[axis].max(vertex[axis]);
        }
    }
    if !(0..3).all(|axis| min[axis].is_finite() && max[axis].is_finite()) {
        return Vec::new();
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let mut sorted = size;
    sorted.sort_by(|a, b| b.total_cmp(a));
    let round = |mm: f64| (mm * 1000.0).round() / 1000.0;

    let mut ketchup = openskp::AttributeDict::new();
    ketchup.insert("length_mm".into(), AttributeValue::Double(round(sorted[0])));
    ketchup.insert("width_mm".into(), AttributeValue::Double(round(sorted[1])));
    ketchup.insert(
        "thickness_mm".into(),
        AttributeValue::Double(round(sorted[2])),
    );
    ketchup.insert("size_x_mm".into(), AttributeValue::Double(round(size[0])));
    ketchup.insert("size_y_mm".into(), AttributeValue::Double(round(size[1])));
    ketchup.insert("size_z_mm".into(), AttributeValue::Double(round(size[2])));

    let mut dynamic = openskp::AttributeDict::new();
    dynamic.insert("_name".into(), AttributeValue::String(name.to_owned()));
    // Metric component (SketchUp's own unit choice there is inches or centimetres); each size
    // attribute itself is shown in millimetres, and Length/Width/Thickness are listed too.
    dynamic.insert(
        "_lengthunits".into(),
        AttributeValue::String("CENTIMETERS".into()),
    );
    for (key, label, extent) in [
        ("lenx", "LenX", size[0]),
        ("leny", "LenY", size[1]),
        ("lenz", "LenZ", size[2]),
        ("length", "Length", sorted[0]),
        ("width", "Width", sorted[1]),
        ("thickness", "Thickness", sorted[2]),
    ] {
        dynamic.insert(
            format!("_{key}_units"),
            AttributeValue::String("MILLIMETERS".into()),
        );
        dynamic.insert(key.into(), AttributeValue::Length(extent / MM_PER_INCH));
        dynamic.insert(
            format!("_{key}_label"),
            AttributeValue::String(label.into()),
        );
        dynamic.insert(
            format!("_{key}_formlabel"),
            AttributeValue::String(label.into()),
        );
        dynamic.insert(
            format!("_{key}_access"),
            AttributeValue::String("VIEW".into()),
        );
    }
    vec![
        ("Ketchup".to_owned(), ketchup),
        ("dynamic_attributes".to_owned(), dynamic),
    ]
}

/// Unique material names: OpenSKP returns the first material for a repeated name.
fn unique_names(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut used = HashSet::new();
    names
        .map(|name| {
            let base = if name.trim().is_empty() {
                "Material".to_owned()
            } else {
                name
            };
            let mut candidate = base.clone();
            let mut suffix = 2;
            while !used.insert(candidate.clone()) {
                candidate = format!("{base} {suffix}");
                suffix += 1;
            }
            candidate
        })
        .collect()
}

/// The model as the bytes of a classic (SketchUp 2017) `.skp` file, in millimetre units.
///
/// # Errors
/// The model is invalid, a transform is not affine, or OpenSKP refused a step.
pub fn openskp_model_bytes(model: &SkpModelInput) -> Result<Vec<u8>, OpenSkpExportError> {
    let mut skp = Classic {
        skp: openskp::create(),
        root_groups: Vec::new(),
    };
    // Ketchup works in millimetres: the file opens with millimetre display units.
    step(
        skp.skp.set_document_options(&openskp::DocumentOptions {
            length_unit: 2,
            length_precision: 1,
            ..Default::default()
        }),
        || "setting millimetre units".to_owned(),
    )?;
    export(model, skp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_input::{
        SkpDefinitionInput, SkpMaterialInput, SkpMeshInput, SkpMeshPartInput,
    };

    fn part(vertices_mm: Vec<[f64; 3]>, triangles: Vec<[usize; 3]>) -> SkpMeshPartInput {
        SkpMeshPartInput {
            mesh: SkpMeshInput {
                vertices_mm,
                triangles,
            },
            front_materials: Vec::new(),
            back_materials: Vec::new(),
        }
    }

    /// A 600 x 400 x 18 mm board: 12 triangles, 24 vertices (4 per side, as a mesh with
    /// per-face normals duplicates them).
    fn board() -> SkpMeshPartInput {
        let (x, y, z) = (600.0, 400.0, 18.0);
        let quads = [
            [[0.0, 0.0, 0.0], [0.0, y, 0.0], [x, y, 0.0], [x, 0.0, 0.0]],
            [[0.0, 0.0, z], [x, 0.0, z], [x, y, z], [0.0, y, z]],
            [[0.0, 0.0, 0.0], [x, 0.0, 0.0], [x, 0.0, z], [0.0, 0.0, z]],
            [[0.0, y, 0.0], [0.0, y, z], [x, y, z], [x, y, 0.0]],
            [[0.0, 0.0, 0.0], [0.0, 0.0, z], [0.0, y, z], [0.0, y, 0.0]],
            [[x, 0.0, 0.0], [x, y, 0.0], [x, y, z], [x, 0.0, z]],
        ];
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for quad in quads {
            let base = vertices.len();
            vertices.extend(quad);
            triangles.push([base, base + 1, base + 2]);
            triangles.push([base, base + 2, base + 3]);
        }
        part(vertices, triangles)
    }

    #[test]
    fn two_triangles_of_a_square_become_one_face() {
        let square = part(
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        let faces = merged_faces("square", 0, &square).unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].outer.len(), 4);
        assert!(faces[0].holes.is_empty());
    }

    #[test]
    fn a_frame_of_triangles_becomes_one_face_with_a_hole() {
        // Outer 0..30 square, inner 10..20 square, 8 triangles between them.
        let v = vec![
            [0.0, 0.0, 0.0],
            [30.0, 0.0, 0.0],
            [30.0, 30.0, 0.0],
            [0.0, 30.0, 0.0],
            [10.0, 10.0, 0.0],
            [20.0, 10.0, 0.0],
            [20.0, 20.0, 0.0],
            [10.0, 20.0, 0.0],
        ];
        let t = vec![
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let faces = merged_faces("frame", 0, &part(v, t)).unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].outer.len(), 4);
        assert_eq!(faces[0].holes.len(), 1);
        assert_eq!(faces[0].holes[0].len(), 4);
    }

    #[test]
    fn triangles_with_different_materials_stay_apart() {
        let mut square = part(
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        square.front_materials = vec![Some(0), Some(1)];
        assert_eq!(merged_faces("square", 0, &square).unwrap().len(), 2);
    }

    #[test]
    fn two_squares_touching_at_one_corner_stay_triangles() {
        // A pinch point: the boundary is no simple loop, so nothing is merged.
        let v = vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [20.0, 10.0, 0.0],
            [20.0, 20.0, 0.0],
            [10.0, 20.0, 0.0],
        ];
        let t = vec![[0, 1, 2], [0, 2, 3], [2, 4, 5], [2, 5, 6]];
        let faces = merged_faces("pinch", 0, &part(v, t)).unwrap();
        // Two separate edge-connected sets (they share only a vertex): two quads.
        assert_eq!(faces.len(), 2);
        assert!(faces.iter().all(|face| face.outer.len() == 4));
    }

    #[test]
    fn a_board_is_written_as_six_faces_in_millimetres_with_its_size() {
        let model = SkpModelInput {
            materials: vec![SkpMaterialInput {
                name: "Oak".into(),
                rgba: [180, 135, 85, 255],
            }],
            definitions: vec![SkpDefinitionInput {
                key: 1,
                name: "Board".into(),
                meshes: vec![board()],
                children: Vec::new(),
            }],
            root_nodes: vec![
                SkpNodeInput::Instance(crate::model_input::SkpInstanceInput {
                    definition_key: 1,
                    name: "Board A".into(),
                    transform_row_major_mm: [
                        1.0, 0.0, 0.0, 500.0, 0.0, 1.0, 0.0, 1000.0, 0.0, 0.0, 1.0, 200.0, 0.0,
                        0.0, 0.0, 1.0,
                    ],
                    hidden: false,
                    material: Some(0),
                }),
                SkpNodeInput::Instance(crate::model_input::SkpInstanceInput {
                    definition_key: 1,
                    name: "Board B".into(),
                    transform_row_major_mm: [
                        1.0, 0.0, 0.0, 700.0, 0.0, 1.0, 0.0, 1000.0, 0.0, 0.0, 1.0, 200.0, 0.0,
                        0.0, 0.0, 1.0,
                    ],
                    hidden: false,
                    material: Some(0),
                }),
            ],
        };
        let bytes = openskp_model_bytes(&model).unwrap();
        let read = openskp::parse_skp(&bytes, &openskp::ParseOptions::default()).unwrap();
        assert_eq!(read.version, "{17.0.1}");
        let board = read
            .definitions
            .values()
            .find(|definition| definition.name == "Board")
            .unwrap();
        assert_eq!(
            board.faces.len(),
            6,
            "a board is six faces, not twelve triangles"
        );
        assert_eq!(board.vertices.len(), 8);
        assert_eq!(board.edges.len(), 12, "no triangulation diagonals");
        assert!(
            board
                .faces
                .values()
                .all(|face| face.loops.len() == 1 && face.loops[0].len() == 4),
            "every side is one four-edged face"
        );
        let ketchup = board.parsed_dictionaries.get("Ketchup").unwrap();
        assert_eq!(ketchup.get("length_mm").unwrap().number(), 600.0);
        assert_eq!(ketchup.get("width_mm").unwrap().number(), 400.0);
        assert_eq!(ketchup.get("thickness_mm").unwrap().number(), 18.0);
        // One definition, two placements at their own positions, origin kept.
        let root = read.root();
        assert_eq!(root.instances.len(), 2);
        let mut names: Vec<&str> = root.instances.iter().map(|i| i.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Board A", "Board B"], "names are kept as they are");
        let mut positions: Vec<[f64; 3]> = root
            .instances
            .iter()
            .map(|i| {
                [
                    i.matrix[9] * MM_PER_INCH,
                    i.matrix[10] * MM_PER_INCH,
                    i.matrix[11] * MM_PER_INCH,
                ]
            })
            .collect();
        positions.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for (got, want) in positions
            .iter()
            .zip([[500.0, 1000.0, 200.0], [700.0, 1000.0, 200.0]])
        {
            for axis in 0..3 {
                assert!((got[axis] - want[axis]).abs() < 1e-6, "{got:?} vs {want:?}");
            }
        }
        assert!(
            root.instances
                .iter()
                .all(|i| i.ref_idx == root.instances[0].ref_idx)
        );
    }
}
