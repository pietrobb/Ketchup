//! The structured model a native SketchUp `.skp` export writes: materials, component
//! definitions (triangle meshes in millimetres), groups and component instances, and the
//! checks it must pass before any file is written.

use ketchup_geometry::linalg::{cross, dot};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

/// Triangle mesh data expressed in millimetres.
#[derive(Debug, Clone)]
pub struct SkpMeshInput {
    pub vertices_mm: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
}

/// A SketchUp material with an sRGB colour and alpha.
#[derive(Debug, Clone)]
pub struct SkpMaterialInput {
    pub name: String,
    pub rgba: [u8; 4],
}

/// Geometry belonging to one component definition. Material indices refer to
/// [`SkpModelInput::materials`]; an empty list assigns no material, a non-empty one holds one
/// entry per triangle.
#[derive(Debug, Clone)]
pub struct SkpMeshPartInput {
    pub mesh: SkpMeshInput,
    pub front_materials: Vec<Option<usize>>,
    pub back_materials: Vec<Option<usize>>,
}

/// A component definition shared by all its instances. Mesh coordinates are local to it.
#[derive(Debug, Clone)]
pub struct SkpDefinitionInput {
    pub key: u64,
    pub name: String,
    pub meshes: Vec<SkpMeshPartInput>,
    pub children: Vec<SkpNodeInput>,
}

/// A SketchUp group with its own local transform and children.
#[derive(Debug, Clone)]
pub struct SkpGroupInput {
    pub name: String,
    /// Row-major Ketchup transform; translation in millimetres.
    pub transform_row_major_mm: [f64; 16],
    pub hidden: bool,
    pub material: Option<usize>,
    pub children: Vec<SkpNodeInput>,
}

/// One instance of a shared component definition.
#[derive(Debug, Clone)]
pub struct SkpInstanceInput {
    pub definition_key: u64,
    pub name: String,
    /// Row-major Ketchup transform; translation in millimetres.
    pub transform_row_major_mm: [f64; 16],
    pub hidden: bool,
    pub material: Option<usize>,
}

/// A node in the model hierarchy.
#[derive(Debug, Clone)]
pub enum SkpNodeInput {
    Group(SkpGroupInput),
    Instance(SkpInstanceInput),
}

/// A complete structured model for native SketchUp export.
#[derive(Debug, Clone)]
pub struct SkpModelInput {
    pub materials: Vec<SkpMaterialInput>,
    pub definitions: Vec<SkpDefinitionInput>,
    pub root_nodes: Vec<SkpNodeInput>,
}

/// Why a model cannot be exported. `place` names where in the model, such as
/// `definition "Part 1", part 0` or `model root/group "Group 1"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkpModelError {
    /// No triangle is reachable from the model's root.
    EmptyGeometry,
    /// A name holds a NUL character, which SketchUp files cannot store.
    NulInName {
        kind: &'static str,
        name: String,
    },
    NonFiniteCoordinate {
        place: String,
        vertex: usize,
        axis: usize,
    },
    VertexOutOfRange {
        place: String,
        triangle: usize,
        corner: usize,
        vertex: usize,
        vertex_count: usize,
    },
    RepeatedTriangleVertex {
        place: String,
        triangle: usize,
    },
    DegenerateTriangle {
        place: String,
        triangle: usize,
    },
    MaterialListLength {
        place: String,
        side: &'static str,
        entries: usize,
        triangles: usize,
    },
    UnknownMaterial {
        place: String,
        material: usize,
        material_count: usize,
    },
    NonFiniteTransform {
        place: String,
    },
    NotAffine {
        place: String,
    },
    NotInvertible {
        place: String,
    },
    UnknownDefinition {
        place: String,
        key: u64,
    },
    DuplicateDefinition {
        key: u64,
    },
    CircularDefinition {
        key: u64,
    },
}

impl fmt::Display for SkpModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGeometry => formatter.write_str("there are no triangles to export"),
            Self::NulInName { kind, name } => {
                write!(formatter, "the {kind} name {name:?} holds a NUL character")
            }
            Self::NonFiniteCoordinate {
                place,
                vertex,
                axis,
            } => write!(
                formatter,
                "{place}: vertex {vertex} has a non-finite coordinate on axis {axis}"
            ),
            Self::VertexOutOfRange {
                place,
                triangle,
                corner,
                vertex,
                vertex_count,
            } => write!(
                formatter,
                "{place}: triangle {triangle} corner {corner} names vertex {vertex} of \
                 {vertex_count}"
            ),
            Self::RepeatedTriangleVertex { place, triangle } => {
                write!(formatter, "{place}: triangle {triangle} repeats a vertex")
            }
            Self::DegenerateTriangle { place, triangle } => {
                write!(formatter, "{place}: triangle {triangle} has no area")
            }
            Self::MaterialListLength {
                place,
                side,
                entries,
                triangles,
            } => write!(
                formatter,
                "{place}: {entries} {side} materials for {triangles} triangles"
            ),
            Self::UnknownMaterial {
                place,
                material,
                material_count,
            } => write!(
                formatter,
                "{place}: material {material} does not exist ({material_count} materials)"
            ),
            Self::NonFiniteTransform { place } => {
                write!(formatter, "{place}: the transform holds a non-finite value")
            }
            Self::NotAffine { place } => {
                write!(formatter, "{place}: the transform is not affine")
            }
            Self::NotInvertible { place } => {
                write!(formatter, "{place}: the transform cannot be inverted")
            }
            Self::UnknownDefinition { place, key } => {
                write!(
                    formatter,
                    "{place}: component definition {key} does not exist"
                )
            }
            Self::DuplicateDefinition { key } => {
                write!(formatter, "component definition key {key} is used twice")
            }
            Self::CircularDefinition { key } => write!(
                formatter,
                "component definition {key} contains itself, directly or through others"
            ),
        }
    }
}

impl std::error::Error for SkpModelError {}

fn check_name(kind: &'static str, name: &str) -> Result<(), SkpModelError> {
    if name.contains('\0') {
        return Err(SkpModelError::NulInName {
            kind,
            name: name.to_owned(),
        });
    }
    Ok(())
}

fn check_part(
    place: &str,
    part: &SkpMeshPartInput,
    material_count: usize,
) -> Result<(), SkpModelError> {
    let mesh = &part.mesh;
    for (vertex, point) in mesh.vertices_mm.iter().enumerate() {
        if let Some(axis) = point.iter().position(|value| !value.is_finite()) {
            return Err(SkpModelError::NonFiniteCoordinate {
                place: place.to_owned(),
                vertex,
                axis,
            });
        }
    }
    for (triangle, corners) in mesh.triangles.iter().enumerate() {
        for (corner, &vertex) in corners.iter().enumerate() {
            if vertex >= mesh.vertices_mm.len() {
                return Err(SkpModelError::VertexOutOfRange {
                    place: place.to_owned(),
                    triangle,
                    corner,
                    vertex,
                    vertex_count: mesh.vertices_mm.len(),
                });
            }
        }
        if corners[0] == corners[1] || corners[1] == corners[2] || corners[0] == corners[2] {
            return Err(SkpModelError::RepeatedTriangleVertex {
                place: place.to_owned(),
                triangle,
            });
        }
        let [a, b, c] = corners.map(|vertex| mesh.vertices_mm[vertex]);
        let normal = cross(
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        if normal.iter().all(|component| *component == 0.0) {
            return Err(SkpModelError::DegenerateTriangle {
                place: place.to_owned(),
                triangle,
            });
        }
    }
    for (side, assignments) in [
        ("front", &part.front_materials),
        ("back", &part.back_materials),
    ] {
        if !assignments.is_empty() && assignments.len() != mesh.triangles.len() {
            return Err(SkpModelError::MaterialListLength {
                place: place.to_owned(),
                side,
                entries: assignments.len(),
                triangles: mesh.triangles.len(),
            });
        }
        check_materials(place, assignments.iter().copied().flatten(), material_count)?;
    }
    Ok(())
}

fn check_materials(
    place: &str,
    materials: impl IntoIterator<Item = usize>,
    material_count: usize,
) -> Result<(), SkpModelError> {
    match materials
        .into_iter()
        .find(|&material| material >= material_count)
    {
        Some(material) => Err(SkpModelError::UnknownMaterial {
            place: place.to_owned(),
            material,
            material_count,
        }),
        None => Ok(()),
    }
}

/// A row-major Ketchup transform must be finite, affine and invertible (a mirror, with a
/// negative determinant, is fine).
fn check_transform(place: &str, m: &[f64; 16]) -> Result<(), SkpModelError> {
    if m.iter().any(|value| !value.is_finite()) {
        return Err(SkpModelError::NonFiniteTransform {
            place: place.to_owned(),
        });
    }
    if [m[12], m[13], m[14], m[15]] != [0.0, 0.0, 0.0, 1.0] {
        return Err(SkpModelError::NotAffine {
            place: place.to_owned(),
        });
    }
    let determinant = dot(
        [m[0], m[1], m[2]],
        cross([m[4], m[5], m[6]], [m[8], m[9], m[10]]),
    );
    if !determinant.is_finite() || determinant == 0.0 {
        return Err(SkpModelError::NotInvertible {
            place: place.to_owned(),
        });
    }
    Ok(())
}

fn check_nodes(
    nodes: &[SkpNodeInput],
    material_count: usize,
    keys: &BTreeSet<u64>,
    place: &str,
) -> Result<(), SkpModelError> {
    for node in nodes {
        match node {
            SkpNodeInput::Group(group) => {
                let place = format!("{place}/group {:?}", group.name);
                check_name("group", &group.name)?;
                check_transform(&place, &group.transform_row_major_mm)?;
                check_materials(&place, group.material, material_count)?;
                check_nodes(&group.children, material_count, keys, &place)?;
            }
            SkpNodeInput::Instance(instance) => {
                let place = format!("{place}/instance {:?}", instance.name);
                check_name("component instance", &instance.name)?;
                check_transform(&place, &instance.transform_row_major_mm)?;
                check_materials(&place, instance.material, material_count)?;
                if !keys.contains(&instance.definition_key) {
                    return Err(SkpModelError::UnknownDefinition {
                        place,
                        key: instance.definition_key,
                    });
                }
            }
        }
    }
    Ok(())
}

/// The definitions a node list places, directly or through groups.
fn placed_keys(nodes: &[SkpNodeInput], keys: &mut Vec<u64>) {
    for node in nodes {
        match node {
            SkpNodeInput::Group(group) => placed_keys(&group.children, keys),
            SkpNodeInput::Instance(instance) => keys.push(instance.definition_key),
        }
    }
}

fn visit(
    key: u64,
    definitions: &BTreeMap<u64, &SkpDefinitionInput>,
    visiting: &mut HashSet<u64>,
    visited: &mut HashSet<u64>,
) -> Result<(), SkpModelError> {
    if visited.contains(&key) {
        return Ok(());
    }
    if !visiting.insert(key) {
        return Err(SkpModelError::CircularDefinition { key });
    }
    if let Some(definition) = definitions.get(&key) {
        let mut children = Vec::new();
        placed_keys(&definition.children, &mut children);
        for child in children {
            visit(child, definitions, visiting, visited)?;
        }
    }
    visiting.remove(&key);
    visited.insert(key);
    Ok(())
}

fn reaches_faces(
    nodes: &[SkpNodeInput],
    definitions: &BTreeMap<u64, &SkpDefinitionInput>,
    seen: &mut HashSet<u64>,
) -> bool {
    let mut keys = Vec::new();
    placed_keys(nodes, &mut keys);
    keys.into_iter().any(|key| {
        seen.insert(key)
            && definitions.get(&key).is_some_and(|definition| {
                definition
                    .meshes
                    .iter()
                    .any(|part| !part.mesh.triangles.is_empty())
                    || reaches_faces(&definition.children, definitions, seen)
            })
    })
}

/// Checks the whole model before a file is written: names, finite and well-formed meshes,
/// material indices, affine invertible transforms, known and acyclic definitions, and at
/// least one triangle reachable from the root.
///
/// # Errors
/// The first problem found, naming where it is.
pub fn validate_model(model: &SkpModelInput) -> Result<(), SkpModelError> {
    let material_count = model.materials.len();
    for material in &model.materials {
        check_name("material", &material.name)?;
    }
    let mut keys = BTreeSet::new();
    let mut definitions = BTreeMap::new();
    for definition in &model.definitions {
        check_name("component definition", &definition.name)?;
        if !keys.insert(definition.key) {
            return Err(SkpModelError::DuplicateDefinition {
                key: definition.key,
            });
        }
        definitions.insert(definition.key, definition);
    }
    for definition in &model.definitions {
        for (index, part) in definition.meshes.iter().enumerate() {
            let place = format!("definition {:?}, part {index}", definition.name);
            check_part(&place, part, material_count)?;
        }
        let place = format!("definition {:?}", definition.name);
        check_nodes(&definition.children, material_count, &keys, &place)?;
    }
    check_nodes(&model.root_nodes, material_count, &keys, "model root")?;
    let (mut visiting, mut visited) = (HashSet::new(), HashSet::new());
    for &key in definitions.keys() {
        visit(key, &definitions, &mut visiting, &mut visited)?;
    }
    if !reaches_faces(&model.root_nodes, &definitions, &mut HashSet::new()) {
        return Err(SkpModelError::EmptyGeometry);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [f64; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];

    fn triangle_model(transform: [f64; 16], children: Vec<SkpNodeInput>) -> SkpModelInput {
        SkpModelInput {
            materials: Vec::new(),
            definitions: vec![SkpDefinitionInput {
                key: 1,
                name: "Tri".into(),
                meshes: vec![SkpMeshPartInput {
                    mesh: SkpMeshInput {
                        vertices_mm: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]],
                        triangles: vec![[0, 1, 2]],
                    },
                    front_materials: Vec::new(),
                    back_materials: Vec::new(),
                }],
                children,
            }],
            root_nodes: vec![SkpNodeInput::Instance(SkpInstanceInput {
                definition_key: 1,
                name: "A".into(),
                transform_row_major_mm: transform,
                hidden: false,
                material: None,
            })],
        }
    }

    #[test]
    fn a_placed_triangle_is_valid_and_a_mirror_too() {
        assert_eq!(
            validate_model(&triangle_model(IDENTITY, Vec::new())),
            Ok(())
        );
        let mut mirror = IDENTITY;
        mirror[0] = -1.0;
        assert_eq!(validate_model(&triangle_model(mirror, Vec::new())), Ok(()));
    }

    #[test]
    fn a_flattening_transform_is_refused() {
        let mut flat = IDENTITY;
        flat[10] = 0.0;
        assert!(matches!(
            validate_model(&triangle_model(flat, Vec::new())),
            Err(SkpModelError::NotInvertible { .. })
        ));
    }

    #[test]
    fn a_definition_that_contains_itself_is_refused() {
        let child = SkpNodeInput::Instance(SkpInstanceInput {
            definition_key: 1,
            name: "Self".into(),
            transform_row_major_mm: IDENTITY,
            hidden: false,
            material: None,
        });
        assert_eq!(
            validate_model(&triangle_model(IDENTITY, vec![child])),
            Err(SkpModelError::CircularDefinition { key: 1 })
        );
    }

    #[test]
    fn a_model_whose_root_places_nothing_is_empty() {
        let mut model = triangle_model(IDENTITY, Vec::new());
        model.root_nodes.clear();
        assert_eq!(validate_model(&model), Err(SkpModelError::EmptyGeometry));
    }
}
