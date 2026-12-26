//! Register of the product collections a batch prunes when a part they name goes
//! away (MD-2).
//!
//! Deleting an occurrence, repointing it or reshaping the local structure a nested
//! instance path goes through makes some entries stop resolving. Collections that
//! refuse such a batch (collections, mates, assembly and pin joints) fail loudly;
//! the ones listed here drop those entries silently. A reviewed proposal therefore
//! depends on every prunable entry of the parts it touches, so an entry the user
//! adds after the review makes the proposal stale instead of being dropped.
use super::*;
use crate::annotation::anchor::PointAnchor;
use crate::annotation::{Annotation, AnnotationMark};
use serde::Serialize;

/// Every field of [`ProductModel`] (and its flattened support declarations) that a
/// batch prunes when a part it names stops resolving. The test below fails when a
/// product field is added without being classified here or in [`KEPT`].
#[cfg(test)]
const PRUNED: &[&str] = &[
    "grounded_occurrences",
    "classification_assignments",
    "instance_transform_overrides",
    "grounded_instances",
    "contact_joints",
    // The dimensions on a deleted part stay, but let go of it.
    "annotations",
];

/// Product fields a batch never prunes for a vanished part: they either hold no
/// part reference, are the parts themselves, or refuse or fail validation.
#[cfg(test)]
const KEPT: &[&str] = &[
    "document_id",
    "units",
    "tolerance",
    "floor_z_mm",
    "evaluator_nodes",
    "overrides",
    "feature_parameter_bindings",
    "feature_parameter_provenance",
    "joints",
    "spaces",
    "clearance_volumes",
    "cam_plans",
    "pin_joints",
    "assembly_recipe",
    "exact_reference_evidence",
    "persistent_dimensions",
    "tags",
    "saved_views",
    "underlays",
    "guides",
    "classification_dimensions",
    "collections",
    "import_receipts",
    "definitions",
    "features",
    "hole_threads",
    "modeled_threads",
    "shaft_threads",
    "body_feature_suppression",
    "occurrences",
    "assembly_mates",
    "assembly_joints",
    "assembly_motion_couplings",
    "assembly_springs",
    "assembly_ground_contacts",
    "assembly_motion_studies",
    "mechanical_interfaces",
    "mechanical_conditions",
    "drawing_sheets",
    "groups",
    "local_occurrences",
    "local_groups",
    "production_codes",
    "canonical_digest",
    "exact_graphs",
];

/// The prunable entries that name `id` or a part below it.
pub(super) fn prunable_references_to(
    product: &ProductModel,
    id: OccurrenceId,
) -> impl Serialize + '_ {
    prunable_references(product, move |path| path.root_occurrence() == id, Some(id))
}

/// The prunable entries whose nested path goes through the local structure of
/// `definition_id`.
pub(super) fn prunable_references_through(
    product: &ProductModel,
    definition_id: DefinitionId,
) -> impl Serialize + '_ {
    prunable_references(
        product,
        move |path| path_goes_through(product, path, definition_id),
        None,
    )
}

fn prunable_references<'a>(
    product: &'a ProductModel,
    names: impl Fn(&InstancePath) -> bool,
    root: Option<OccurrenceId>,
) -> impl Serialize + 'a {
    (
        root.map(|id| product.grounded_occurrences.contains(&id)),
        root.map(|id| {
            product
                .classification_assignments
                .iter()
                .filter(|((occurrence_id, _), _)| *occurrence_id == id)
                .collect::<Vec<_>>()
        }),
        product
            .instance_transform_overrides
            .iter()
            .filter(|(path, _)| names(path))
            .collect::<Vec<_>>(),
        product
            .grounded_instances
            .iter()
            .filter(|path| names(path))
            .collect::<Vec<_>>(),
        product
            .contact_joints
            .iter()
            .filter(|joint| joint.parts.iter().any(&names))
            .collect::<Vec<_>>(),
        product
            .annotations
            .iter()
            .filter(|annotation| {
                let mut parts = annotation
                    .anchored_ends()
                    .filter_map(|end| end.part.as_ref());
                parts.any(&names)
            })
            .map(|annotation| annotation.name.as_str())
            .collect::<Vec<_>>(),
    )
}

/// Lets the dimensions on the part `from` measure the part `into`, which it is joined to by
/// the next command: its points are points of the joined one. Which sides of that one they are
/// on is not known before it is evaluated, so they keep their coordinates.
pub(super) fn join_dimensions(product: &mut ProductModel, from: OccurrenceId, into: OccurrenceId) {
    let [from, into] = [from, into].map(InstancePath::root);
    let on_it = |end: &PointAnchor| end.part.as_ref() == Some(&from);
    if !(product.annotations.iter()).any(|a| a.anchored_ends().any(on_it)) {
        return;
    }
    let placed = |path| match instance_path::resolve(product, path) {
        Ok(placed) => Some(placed.world_transform),
        // The command itself refuses to join them.
        Err(error) => {
            ketchup_rejection::log!("Dimensions stay on a part that is not joined: {error}");
            None
        }
    };
    let Some((there, name)) = placed(&into)
        .and_then(Transform::inverse)
        .zip(placed(&from))
        .map(|(back, there)| back.compose(there))
        .zip(part_name(product, &into).map(ToOwned::to_owned))
    else {
        return;
    };
    let mut annotations = product.annotations.as_ref().clone();
    for annotation in &mut annotations {
        let AnnotationMark::Dimension {
            anchors: Some(anchors),
            ..
        } = &mut annotation.mark
        else {
            continue;
        };
        for end in anchors.ends_mut().filter(|end| on_it(end)) {
            end.move_to_part(into.clone(), &name, there);
        }
    }
    product.annotations = Arc::new(annotations);
}

/// Lets the dimensions on the model go of the parts that are `gone`, right before the command
/// that takes them away: within one batch the number of a deleted part can already belong to
/// another one, which the dimension would then measure. An end let go stays where its part
/// had it.
pub(super) fn release_dimensions(
    product: &mut ProductModel,
    gone: impl Fn(&ProductModel, &InstancePath) -> bool,
) {
    let measured = |annotation: &Annotation| {
        annotation
            .anchored_ends()
            .any(|end| end.part.as_ref().is_some_and(|part| gone(product, part)))
    };
    if !product.annotations.iter().any(measured) {
        return;
    }
    let mut annotations = product.annotations.as_ref().clone();
    for annotation in annotations.iter_mut().filter(|a| measured(a)) {
        let AnnotationMark::Dimension {
            from_mm,
            to_mm,
            anchors: Some(anchors),
            ..
        } = &mut annotation.mark
        else {
            continue;
        };
        for (end, drawn) in [(&mut anchors.from, from_mm), (&mut anchors.to, to_mm)] {
            let Some(end) = end else { continue };
            let Some(part) = end.part.take_if(|part| gone(product, part)) else {
                continue;
            };
            if let Some(name) = part_name(product, &part) {
                name.clone_into(&mut end.part_name);
            }
            end.local_mm = instance_path::regrouped(product, &part)
                .and_then(|part| instance_path::resolve(product, &part).ok())
                .map(|placed| placed.world_transform.transform_point(end.local_mm))
                .filter(|point| point.iter().all(|value| value.abs() <= MAX_COORDINATE_MM))
                .unwrap_or(*drawn);
        }
    }
    product.annotations = Arc::new(annotations);
}

/// Whether `path` goes through the part `key` of a component.
pub(super) fn path_visits(
    product: &ProductModel,
    path: &InstancePath,
    key: LocalOccurrenceKey,
) -> bool {
    let Some(root) = product.occurrences.get(&path.root_occurrence()) else {
        return false;
    };
    let mut definition_id = root.definition_id;
    for step in path.steps() {
        if let InstancePathStep::Occurrence(local_id) = *step {
            let visited = LocalOccurrenceKey {
                definition_id,
                local_id,
            };
            if visited == key {
                return true;
            }
            let Some(part) = product.local_occurrences.get(&visited) else {
                return false;
            };
            definition_id = part.definition_id;
        }
    }
    false
}

/// Whether a step of `path` is looked up among the local groups or occurrences of
/// `definition_id`.
fn path_goes_through(
    product: &ProductModel,
    path: &InstancePath,
    definition_id: DefinitionId,
) -> bool {
    let Some(root) = product.occurrences.get(&path.root_occurrence()) else {
        return false;
    };
    let mut owner = root.definition_id;
    for step in path.steps() {
        if owner == definition_id {
            return true;
        }
        if let InstancePathStep::Occurrence(local_id) = *step {
            let Some(occurrence) = product.local_occurrences.get(&LocalOccurrenceKey {
                definition_id: owner,
                local_id,
            }) else {
                return false;
            };
            owner = occurrence.definition_id;
        }
    }
    false
}

/// An entry of the document that names a part by its place, with what a message needs to
/// point the user at it. Turning a group into a component, or a component back into a
/// group, gives its parts new places, so each of these would be pruned or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartHolder {
    Collection(String),
    AssemblyMate(AssemblyMateId),
    AssemblyJoint(AssemblyJointId),
    Spring(AssemblySpringId),
    GroundContact(AssemblyGroundContactId),
    MechanicalInterface(MechanicalInterfaceId),
    PinJoint(String),
    Joint(JointId),
    ContactJoint(String),
    AssemblyRecipe,
    ClearanceVolume(ClearanceVolumeId),
    DrawingSheet(String),
    ProductionCode(String),
    Grounding,
    /// A category the other parts do not have, after the name of its classification.
    Category(String),
}

impl PartHolder {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Collection(_) => "canonical.part_in_collection",
            Self::AssemblyMate(_) => "canonical.part_in_assembly_mate",
            Self::AssemblyJoint(_) => "canonical.part_in_assembly_joint",
            Self::Spring(_) => "canonical.part_in_assembly_spring",
            Self::GroundContact(_) => "canonical.part_in_ground_contact",
            Self::MechanicalInterface(_) => "canonical.part_in_mechanical_interface",
            Self::PinJoint(_) => "canonical.part_in_pin_joint",
            Self::Joint(_) => "canonical.part_in_joint",
            Self::ContactJoint(_) => "canonical.part_in_contact_joint",
            Self::AssemblyRecipe => "canonical.part_in_assembly_recipe",
            Self::ClearanceVolume(_) => "canonical.part_owns_clearance_volume",
            Self::DrawingSheet(_) => "canonical.part_in_drawing_sheet",
            Self::ProductionCode(_) => "canonical.part_has_production_code",
            Self::Grounding => "canonical.part_grounded_alone",
            Self::Category(_) => "canonical.part_category_alone",
        }
    }

    /// What to change so that nothing is lost.
    #[must_use]
    pub const fn fix_hint(&self) -> &'static str {
        match self {
            Self::Collection(_) => "Take the part out of the collection first.",
            Self::AssemblyMate(_) => "Delete the mate first and set it again afterwards.",
            Self::AssemblyJoint(_) => "Delete the joint first and set it again afterwards.",
            Self::Spring(_) => "Delete the spring first and set it again afterwards.",
            Self::GroundContact(_) => {
                "Delete the ground contact first and set it again afterwards."
            }
            Self::MechanicalInterface(_) => {
                "Delete the mechanical interface first and set it again afterwards."
            }
            Self::PinJoint(_) => "Delete the pin joint first and set it again afterwards.",
            Self::Joint(_) => "Delete the joint first and set it again afterwards.",
            Self::ContactJoint(_) => {
                "Remove the contact joint first (in a program, its joint() line) and declare it again afterwards."
            }
            Self::AssemblyRecipe => "Delete the assembly recipe first and set it again afterwards.",
            Self::ClearanceVolume(_) => {
                "Delete the clearance volume first and set it again afterwards."
            }
            Self::DrawingSheet(_) => "Delete the drawing sheet first and draw it again afterwards.",
            Self::ProductionCode(_) => {
                "Clear the production code first and assign it again afterwards."
            }
            Self::Grounding => "Ground all parts of the whole or none of them, then try again.",
            Self::Category(_) => {
                "Give all parts of the whole the same category, or clear it, then try again."
            }
        }
    }
}

/// A part another entry of the document names by its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPart {
    pub path: InstancePath,
    pub name: String,
    pub holder: PartHolder,
}

impl HeldPart {
    pub(super) fn new(product: &ProductModel, path: InstancePath, holder: PartHolder) -> Self {
        let name = part_name(product, &path).map_or_else(
            || format!("occurrence:{}", path.root_occurrence().0),
            ToOwned::to_owned,
        );
        Self { path, name, holder }
    }
}

impl fmt::Display for HeldPart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, holder, .. } = self;
        write!(
            formatter,
            "part {name:?} would lose its place in the document: {holder}"
        )
    }
}

/// The name of the last part `path` goes through.
pub(super) fn part_name<'a>(product: &'a ProductModel, path: &InstancePath) -> Option<&'a str> {
    let root = product.occurrences.get(&path.root_occurrence())?;
    let (mut name, mut definition_id) = (root.name.as_str(), root.definition_id);
    for step in path.steps() {
        if let InstancePathStep::Occurrence(local_id) = *step {
            let part = product.local_occurrences.get(&LocalOccurrenceKey {
                definition_id,
                local_id,
            })?;
            (name, definition_id) = (part.name.as_str(), part.definition_id);
        }
    }
    Some(name)
}

impl fmt::Display for PartHolder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Collection(name) => write!(formatter, "collection {name:?} lists it"),
            Self::AssemblyMate(id) => write!(formatter, "assembly mate {} holds it", id.0),
            Self::AssemblyJoint(id) => write!(formatter, "assembly joint {} holds it", id.0),
            Self::Spring(id) => write!(formatter, "spring {} is fixed to it", id.0),
            Self::GroundContact(id) => write!(formatter, "ground contact {} is on it", id.0),
            Self::MechanicalInterface(id) => {
                write!(formatter, "mechanical interface {} is on it", id.0)
            }
            Self::PinJoint(name) => write!(formatter, "pin joint {name:?} holds it"),
            Self::Joint(id) => write!(formatter, "joint {} holds it", id.0),
            Self::ContactJoint(name) => write!(formatter, "contact joint {name:?} holds it"),
            Self::AssemblyRecipe => formatter.write_str("the assembly recipe names it"),
            Self::ClearanceVolume(id) => {
                write!(formatter, "clearance volume {} belongs to it", id.0)
            }
            Self::DrawingSheet(name) => write!(formatter, "drawing sheet {name:?} shows it"),
            Self::ProductionCode(code) => write!(formatter, "it has the production code {code}"),
            Self::Grounding => formatter.write_str("it is grounded on its own"),
            Self::Category(name) => write!(
                formatter,
                "it has the category {name:?} and the other parts do not"
            ),
        }
    }
}

impl Snapshot {
    /// Every entry of the document that names a part at a place `names` accepts, with that
    /// part. A root part grounded by its own flag is not listed: the flag is read with
    /// [`Snapshot::instance_is_grounded`] and can be set again on what replaces the part.
    #[must_use]
    pub fn held_parts(&self, names: impl Fn(&InstancePath) -> bool) -> Vec<HeldPart> {
        held_parts(&self.product, &names)
    }
}

pub(super) fn held_parts(
    product: &ProductModel,
    names: &dyn Fn(&InstancePath) -> bool,
) -> Vec<HeldPart> {
    let mut held = Vec::new();
    let mut hold = |path: &InstancePath, holder: PartHolder| {
        if names(path) {
            held.push(HeldPart::new(product, path.clone(), holder));
        }
    };
    for collection in product.collections.values() {
        for id in &collection.occurrence_ids {
            let holder = PartHolder::Collection(collection.name.clone());
            hold(&InstancePath::root(*id), holder);
        }
    }
    for (id, mate) in &product.assembly_mates {
        for end in [mate.endpoint_a(), mate.endpoint_b()] {
            hold(end.instance_path(), PartHolder::AssemblyMate(*id));
        }
    }
    for (id, joint) in &product.assembly_joints {
        for path in [joint.parent_instance_path(), joint.child_instance_path()] {
            hold(path, PartHolder::AssemblyJoint(*id));
        }
    }
    for (id, spring) in &product.assembly_springs {
        for end in [&spring.end_a, &spring.end_b] {
            hold(end.instance_path(), PartHolder::Spring(*id));
        }
    }
    for (id, contact) in &product.assembly_ground_contacts {
        for path in contact.instance_paths() {
            hold(path, PartHolder::GroundContact(*id));
        }
    }
    for (id, interface) in &product.mechanical_interfaces {
        let path = InstancePath::root(interface.occurrence_id());
        hold(&path, PartHolder::MechanicalInterface(*id));
    }
    for joint in product.pin_joints.values() {
        for face in [&joint.first, &joint.second] {
            let holder = PartHolder::PinJoint(joint.name.clone());
            hold(&face.instance_path, holder);
        }
    }
    for (id, joint) in &product.joints {
        for participant in [joint.participant_a(), joint.participant_b()] {
            if let Some(path) = participant.part() {
                hold(path, PartHolder::Joint(*id));
            }
        }
    }
    for joint in &product.contact_joints {
        for path in &joint.parts {
            hold(path, PartHolder::ContactJoint(joint.name.clone()));
        }
    }
    for part in product.assembly_recipe.iter().flat_map(|r| r.parts()) {
        hold(&part.instance_path, PartHolder::AssemblyRecipe);
    }
    for (id, clearance) in &product.clearance_volumes {
        if let ClearanceOwner::Occurrence(path) = clearance.owner() {
            hold(path, PartHolder::ClearanceVolume(*id));
        }
    }
    for sheet in product.drawing_sheets.values() {
        let holder = || PartHolder::DrawingSheet(sheet.name().to_owned());
        match sheet.source() {
            DrawingSource::Definition(_) => {}
            DrawingSource::RigidAssembly { occurrence_ids } => {
                for id in occurrence_ids {
                    hold(&InstancePath::root(*id), holder());
                }
            }
            DrawingSource::RigidAssemblyInstances { instance_paths } => {
                for path in instance_paths {
                    hold(path, holder());
                }
            }
        }
    }
    for (path, code) in &product.production_codes {
        hold(path, PartHolder::ProductionCode(code.clone()));
    }
    for path in &product.grounded_instances {
        hold(path, PartHolder::Grounding);
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    fn struct_fields(source: &str, header: &str) -> Vec<String> {
        let body = source
            .split_once(header)
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map(|(body, _)| body)
            .unwrap_or_else(|| panic!("{header} not found"));
        body.lines()
            .filter_map(|line| {
                line.trim()
                    .strip_prefix("pub(crate) ")
                    .or(line.trim().strip_prefix("pub "))
            })
            .filter_map(|line| line.split_once(':').map(|(name, _)| name.trim().to_owned()))
            .collect()
    }

    #[test]
    fn every_product_field_is_classified_as_pruned_or_kept() {
        let fields = struct_fields(
            include_str!("../document.rs"),
            "pub(crate) struct ProductModel {",
        );
        assert!(fields.len() > 40, "{fields:?}");
        let unclassified = fields
            .iter()
            .filter(|field| !PRUNED.contains(&field.as_str()) && !KEPT.contains(&field.as_str()))
            .collect::<Vec<_>>();
        assert!(
            unclassified.is_empty(),
            "classify in part_references.rs whether a batch prunes these when a part goes: {unclassified:?}"
        );
        let stale = PRUNED
            .iter()
            .chain(KEPT)
            .filter(|name| !fields.iter().any(|field| field == *name))
            .collect::<Vec<_>>();
        assert!(stale.is_empty(), "no longer product fields: {stale:?}");
    }
}
