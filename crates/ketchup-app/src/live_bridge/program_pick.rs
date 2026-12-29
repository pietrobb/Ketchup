//! A face or edge picked on a program-owned part, told in the program's own
//! words: which part, which named face (or the two faces of an edge), and its
//! point and outward normal in the part's frame and in the world, so the AI
//! can use the pick directly in `on`, `hole`, `push_pull` or `fillet`.
use super::*;
use crate::app::screen_projector::mesh_index;
use ketchup_geometry::linalg::{cross, dot};
use ketchup_model::document::InstancePath;
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::{APPROXIMATION, ROUNDING};
use ketchup_model::topology::{TopologicalElementKind, TopologicalElementRef};
use ketchup_program::{
    Evaluated, FaceSample, frame,
    model::{Part, ProgramModel},
};
mod provenance;

const HINT: &str = "face is the program's name for it (box: x-..z+; profile part: start, end or a \
segment name) for hole/push_pull/cut/contact; on_face is what on(part, target, face=...) takes \
(an axis of the part's own frame, else a world direction); an edge's two faces go to \
fillet/chamfer edges=[[a, b]]";

pub(crate) fn part_name(snapshot: &Snapshot, path: &InstancePath) -> Option<String> {
    ketchup_application::rule_program_part_name(snapshot, path)
}
fn round(values: [f64; 3]) -> [f64; 3] {
    values.map(|value| (value * 1000.0).round() / 1000.0 + 0.0)
}

/// The faces of a part's solid in its own frame and the program's name of each, by ordinal.
struct PickedFaces<'a> {
    samples: Vec<FaceSample<'a>>,
    names: Vec<Option<String>>,
}

/// The faces of a solid in the part's own frame, by ordinal.
pub(crate) fn face_samples(package: &ExactBodyPackage) -> Vec<FaceSample<'_>> {
    let mut samples = (package.topological_references().iter())
        .filter(|reference| reference.kind == TopologicalElementKind::Face)
        .map(|face| FaceSample {
            corners: Vec::new(),
            point: [0.0; 3],
            normal: [0.0; 3],
            // A label stands for the face in every feature: both names are it.
            label: (face.source_element_id == face.producer_element_id)
                .then_some(face.producer_element_id.as_str()),
        })
        .collect::<Vec<_>>();
    let mut largest = vec![ROUNDING; samples.len()];
    for (index, triangle) in package.triangles().iter().enumerate() {
        let Some(face) = (package.triangle_face_ordinal(index)).map(mesh_index) else {
            continue;
        };
        let Some(sample) = samples.get_mut(face) else {
            continue;
        };
        let corners = (triangle.vertex_indices)
            .map(|vertex| package.vertices()[mesh_index(vertex)].position_mm);
        sample.corners.extend(corners);
        let [a, b, c] = corners;
        let across = |to: [f64; 3]| std::array::from_fn(|i| to[i] - a[i]);
        let normal = cross(across(b), across(c));
        let area = dot(normal, normal).sqrt();
        if area > largest[face] {
            largest[face] = area;
            sample.point = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
            sample.normal = normal.map(|value| value / area);
        }
    }
    samples
}

impl<'a> PickedFaces<'a> {
    fn of(part: &Part, package: &'a ExactBodyPackage) -> Self {
        let samples = face_samples(package);
        let mut names = part.face_names(&samples);
        // The pieces are numbered after each operation: with a second one the numbers here
        // could be those of other pieces.
        if part.operations.len() == 1 && samples.iter().all(|face| face.label.is_none()) {
            number_pieces(&mut names, package);
        }
        Self { samples, names }
    }

    fn named(&self, ordinal: u32) -> Option<&str> {
        self.names.get(mesh_index(ordinal))?.as_deref()
    }

    /// The name that stands for this face alone.
    fn own_name(&self, ordinal: u32) -> Option<&str> {
        let name = self.named(ordinal)?;
        let faces = self.names.iter().flatten().filter(|other| *other == name);
        (faces.count() == 1).then_some(name)
    }
}

/// Numbers the pieces an operation left of one face as the exact kernel does once a later
/// operation names one of them (`name_faces` in ketchup-exact): by their centroids on a
/// micrometre grid.
fn number_pieces(names: &mut [Option<String>], package: &ExactBodyPackage) {
    let mut pieces = BTreeMap::<String, Vec<([f64; 3], usize)>>::new();
    for face in package.face_evidence() {
        let ordinal = mesh_index(face.face_ordinal);
        if let Some(name) = names.get(ordinal).cloned().flatten() {
            let place = face
                .centroid_mm
                .map(|value| (value * 1_000.0).round() + 0.0);
            pieces.entry(name).or_default().push((place, ordinal));
        }
    }
    for (name, mut faces) in pieces.into_iter().filter(|(_, faces)| faces.len() > 1) {
        faces.sort_by(|(left, _), (right, _)| {
            (left.iter().zip(right))
                .map(|(left, right)| left.total_cmp(right))
                .find(|order| order.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (number, (_, ordinal)) in (1..).zip(faces) {
            names[ordinal] = Some(format!("{name}#{number}"));
        }
    }
}

fn describe_face(
    model: &ProgramModel,
    part: &Part,
    faces: &PickedFaces<'_>,
    ordinal: u32,
) -> Option<Value> {
    let sample = faces.samples.get(mesh_index(ordinal))?;
    let (point, normal) = (sample.point, sample.normal);
    if sample.corners.is_empty() || normal == [0.0; 3] {
        return None;
    }
    let normal_world = frame::apply(&part.rotation, normal);
    let on_face = (0..3)
        .find(|axis| normal[*axis].abs() > 1.0 - APPROXIMATION)
        .map_or_else(
            || json!(round(normal_world)),
            |axis| {
                json!(format!(
                    "{}{}",
                    ["x", "y", "z"][axis],
                    if normal[axis] > 0.0 { "+" } else { "-" }
                ))
            },
        );
    let holes = provenance::describe(model, part, sample);
    Some(
        json!({"face": faces.named(ordinal), "holes": holes, "machining_provenance": {"state": if holes.is_empty() { "not_identified" } else { "surface_matches" }, "scope": "finished_hole_operations", "reason": if holes.is_empty() { json!("This face is not matched to a supported drilling operation; it may be an exterior, pocket or boolean surface. No ownership is inferred from its shape; selected_context.card.feature names the body, hole, pocket or cut the picked face comes from, when there is one.") } else { Value::Null }},
            "on_face": on_face,
            "point_local_mm": round(point),
            "normal_local": round(normal),
            "point_world_mm": round(part.to_world(point)),
            "normal_world": round(normal_world),
        }),
    )
}

/// What a pick on a part a program made points at.
struct Picked<'a> {
    model: Arc<Evaluated>,
    name: String,
    package: &'a ExactBodyPackage,
    ordinal: u32,
}

impl Picked<'_> {
    fn part(&self) -> Option<&Part> {
        self.model.model.part(&self.name)
    }

    /// The two faces the picked edge lies between.
    fn edge_faces(&self) -> Option<&[u32]> {
        faces_of_edge(self.package, self.ordinal)
    }
}

/// `None` when no program owns the picked part or its solid is not evaluated yet.
fn picked<'a>(
    app: &'a KetchupApp,
    snapshot: &'a Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<Picked<'a>> {
    let program = app.document.current_rule_program()?;
    let name = part_name(snapshot, instance_path)?;
    // Only the parts' geometry is read, from the window's kept evaluation. A
    // bridge request waits for it; Fillet/Chamfer asks only once it is ready.
    let model = app.program_evaluations.get_blocking(program).ok()?;
    let (package, ordinal) = picked_element(app, snapshot, instance_path, reference)?;
    Some(Picked {
        model,
        name,
        package,
        ordinal,
    })
}

/// The solid of the picked part and which of its faces or edges is picked.
fn picked_element<'a>(
    app: &'a KetchupApp,
    snapshot: &'a Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<(&'a ExactBodyPackage, u32)> {
    let occurrence = snapshot.resolve_instance_path(instance_path).ok()?;
    let package = (app.exact.topology_results).get_render(snapshot, occurrence.definition_id)?;
    let alike = (package.topological_references().iter())
        .filter(|candidate| candidate.kind == reference.kind);
    let (ordinal, _) = (0_u32..)
        .zip(alike)
        .find(|(_, found)| *found == reference)?;
    Some((package, ordinal))
}

/// The two faces the edge `ordinal` lies between.
fn faces_of_edge(package: &ExactBodyPackage, ordinal: u32) -> Option<&[u32]> {
    (package.edge_evidence().iter())
        .find(|evidence| evidence.edge_ordinal == ordinal)
        .map(|evidence| evidence.adjacent_face_ordinals.as_slice())
}

/// The two program face names of a picked edge, or `None` when the edge
/// cannot be told in program words.
pub(crate) fn edge_names(
    app: &KetchupApp,
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<[String; 2]> {
    let picked = picked(app, snapshot, instance_path, reference)?;
    let faces = PickedFaces::of(picked.part()?, picked.package);
    named_edge(&faces, picked.edge_faces()?)
}

fn named_edge(faces: &PickedFaces<'_>, sides: &[u32]) -> Option<[String; 2]> {
    let [first, second] = sides else {
        return None;
    };
    Some([
        faces.own_name(*first)?.to_owned(),
        faces.own_name(*second)?.to_owned(),
    ])
}

/// The name a picked face has in the program, or `None` when it cannot be told in program
/// words.
pub(crate) fn face_name(
    app: &KetchupApp,
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<String> {
    let picked = picked(app, snapshot, instance_path, reference)?;
    let faces = PickedFaces::of(picked.part()?, picked.package);
    Some(faces.own_name(picked.ordinal)?.to_owned())
}

/// The solid of the picked part and the faces a pick on it is of: the picked one, or the two an
/// edge lies between.
pub(crate) fn picked_faces<'a>(
    app: &'a KetchupApp,
    snapshot: &'a Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<(&'a ExactBodyPackage, Vec<FaceSample<'a>>)> {
    let (package, ordinal) = picked_element(app, snapshot, instance_path, reference)?;
    let sides = match reference.kind {
        TopologicalElementKind::Face => std::slice::from_ref(&ordinal),
        TopologicalElementKind::Edge => faces_of_edge(package, ordinal)?,
        TopologicalElementKind::Vertex => return None,
    };
    let samples = face_samples(package);
    let sides = (sides.iter())
        .map(|side| samples.get(mesh_index(*side)).cloned())
        .collect::<Option<Vec<_>>>()?;
    Some((package, sides))
}

/// The one body all of `found` are.
fn the_one<'a>(mut found: impl Iterator<Item = &'a Part>) -> Option<&'a Part> {
    let first = found.next()?;
    found
        .all(|other| std::ptr::eq(first, other))
        .then_some(first)
}

/// The body of `part` the picked face comes from. An edge is of the one body beside it, as the
/// mouth of a hole in the part; where two meet, of the one with the round face, as a hole in
/// the floor of a pocket, else of the one described. A flat or round face that flush bodies share
/// is of the one at `point`, where it was clicked. `as_built` is false when the solid was
/// changed since the program made it. What [`Part::is_part_itself`] is given only where there is
/// nothing else: it is no feature, and no cut made by hand either.
pub(crate) fn feature<'a>(
    app: &KetchupApp,
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
    part: &'a Part,
    point: Option<[f64; 3]>,
    as_built: bool,
) -> Option<&'a Part> {
    let (_, sides) = picked_faces(app, snapshot, instance_path, reference)?;
    feature_of_sides(part, &sides, point, as_built)
}

/// The same for a pick on the faces `sides`, in the frame of `part`.
pub(crate) fn feature_of_sides<'a>(
    part: &'a Part,
    sides: &[FaceSample<'_>],
    point: Option<[f64; 3]>,
    as_built: bool,
) -> Option<&'a Part> {
    let there = || {
        let [face] = sides else {
            return None;
        };
        part.feature_at(face, point?)
    };
    // A label names every body the face was joined of, its corners only those at its outline.
    if sides.iter().all(|side| side.label.is_none())
        && let Some(told) = there()
    {
        return told;
    }
    let features = part.face_features(sides, as_built);
    let mut found = (sides.iter().zip(features))
        .filter_map(|(side, feature)| Some((side, feature?)))
        .collect::<Vec<_>>();
    if !(found.iter()).all(|(_, feature)| feature.is_part_itself()) {
        found.retain(|(_, feature)| !feature.is_part_itself());
    }
    let bodies = || found.iter().map(|(_, feature)| *feature);
    let round = found.iter().filter(|(side, _)| !side.is_flat());
    the_one(bodies())
        .or_else(|| the_one(round.map(|(_, feature)| *feature)))
        .or_else(|| the_one(bodies().filter(|body| body.is_described())))
        .or_else(|| there().flatten())
}

/// The program's view of the one picked face or edge, or `None` when no
/// program owns the picked part or its solid is not evaluated yet.
pub(super) fn describe(
    app: &KetchupApp,
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Option<Value> {
    let picked = picked(app, snapshot, instance_path, reference)?;
    let part = picked.part()?;
    let model = &picked.model.model;
    let faces = PickedFaces::of(part, picked.package);
    let mut described = match reference.kind {
        TopologicalElementKind::Face => describe_face(model, part, &faces, picked.ordinal)?,
        TopologicalElementKind::Edge => {
            let sides = picked.edge_faces()?;
            let described = (sides.iter())
                .map(|face| describe_face(model, part, &faces, *face))
                .collect::<Option<Vec<_>>>()?;
            json!({"edge": named_edge(&faces, sides), "faces": described})
        }
        TopologicalElementKind::Vertex => return None,
    };
    described["part"] = json!(part.name);
    described["representation"] = json!("solid_part");
    described["hint"] = json!(HINT);
    Some(described)
}
