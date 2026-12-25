//! Copies of parts and whole groups: the one planner behind Duplicate, Paste,
//! copying moves and turns, Mirror and the patterns, for the window and for the
//! typed edits of the bridge alike.
//!
//! Only what the caller names (the roots) is placed anew. Everything below a
//! copied group keeps its placement in it, so turned and scaled groups need no
//! case of their own, and a part moved within a component stands so in its copies.
//! Joints, mates, grounding, classification, production codes and drawings stay
//! with the original.
use ketchup_model::document::{
    CanonicalCommand, DefinitionId, FeatureId, Group, GroupId, InstancePath, LocalGroupKey,
    LocalOccurrenceKey, Occurrence, OccurrenceId, Snapshot, TagId, Transform,
};
use ketchup_rejection::{Rejection, RejectionPhase};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The objects a copy is made of, or made: whole groups and single parts.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CopyRoots {
    pub parts: BTreeSet<OccurrenceId>,
    pub groups: BTreeSet<GroupId>,
}

/// What is copied, as it was when it was picked. It keeps its own snapshot: an
/// ID may name another part once the picked one is deleted (R1223og-MV-15).
#[derive(Clone)]
pub struct CopySource {
    snapshot: Snapshot,
    roots: CopyRoots,
    /// Every group copied, each after the group it lies in.
    groups: Vec<GroupId>,
    /// Every part copied, hidden ones too.
    parts: Vec<OccurrenceId>,
}

/// What a cut takes away that no paste brings back.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LostWithOriginal {
    /// The contact joints of the parts. A part another joint holds is not cut.
    pub joints: usize,
    /// The parts that stood on the ground.
    pub grounded: usize,
    /// The parts with a category in some classification.
    pub categories: usize,
}

/// The commands that make the copies.
#[derive(Clone, Debug)]
pub struct CopiesPlan {
    pub commands: Vec<CanonicalCommand>,
    /// The new objects of each map, in the order of the maps.
    pub copies: Vec<CopyRoots>,
}

fn refused(code: &'static str, target: String) -> Rejection {
    Rejection::new(code, RejectionPhase::Planning).target(target)
}

fn part_gone(id: OccurrenceId) -> Rejection {
    refused("copy.source_missing", format!("occurrence:{}", id.0))
        .reason(format!("Part {} is not in the model.", id.0))
        .fix_hint("Select parts that are in the model, then copy again.")
}

fn group_gone(id: GroupId) -> Rejection {
    refused("copy.source_missing", format!("group:{}", id.0))
        .reason(format!("Group {} is not in the model.", id.0))
        .fix_hint("Select groups that are in the model, then copy again.")
}

/// The groups `parent` lies in, itself first.
fn lineage(snapshot: &Snapshot, parent: Option<GroupId>) -> impl Iterator<Item = GroupId> {
    std::iter::successors(parent, |id| snapshot.group(*id)?.parent())
}

impl CopySource {
    /// `roots` of `snapshot` with everything in them. A root that lies in
    /// another root is copied with that one, once.
    ///
    /// # Errors
    /// No root, a root that is not in `snapshot`, or a group without a part.
    pub fn new(snapshot: &Snapshot, mut roots: CopyRoots) -> Result<Self, Rejection> {
        if let Some(id) = roots
            .parts
            .iter()
            .find(|id| snapshot.occurrence(**id).is_none())
        {
            return Err(part_gone(*id));
        }
        if let Some(id) = roots
            .groups
            .iter()
            .find(|id| snapshot.group(**id).is_none())
        {
            return Err(group_gone(*id));
        }
        if roots == CopyRoots::default() {
            return Err(refused("copy.nothing", "selection".to_owned())
                .reason("Nothing is selected to copy.")
                .fix_hint("Select a part or a group first."));
        }
        let named = roots.groups.clone();
        let inside = |parent| lineage(snapshot, parent).any(|id| named.contains(&id));
        roots.groups.retain(|id| {
            snapshot
                .group(*id)
                .is_some_and(|group| !inside(group.parent()))
        });
        roots.parts.retain(|id| {
            snapshot
                .occurrence(*id)
                .is_some_and(|part| !inside(part.parent()))
        });

        // Asked for every frame while a copy command is in view, so loose parts do not
        // pay for reading the whole model.
        let whole = !roots.groups.is_empty();
        let mut groups_in = BTreeMap::<GroupId, Vec<GroupId>>::new();
        for group in snapshot.groups().filter(|_| whole) {
            if let Some(parent) = group.parent() {
                groups_in.entry(parent).or_default().push(group.id());
            }
        }
        let mut parts_in = BTreeMap::<GroupId, Vec<OccurrenceId>>::new();
        for part in snapshot.occurrences().filter(|_| whole) {
            if let Some(parent) = part.parent() {
                parts_in.entry(parent).or_default().push(part.id());
            }
        }
        let mut groups = Vec::new();
        let mut parts = roots.parts.iter().copied().collect::<Vec<_>>();
        for root in &roots.groups {
            let (first_group, first_part) = (groups.len(), parts.len());
            groups.push(*root);
            let mut next = first_group;
            while let Some(id) = groups.get(next).copied() {
                groups.extend(groups_in.get(&id).into_iter().flatten());
                parts.extend(parts_in.get(&id).into_iter().flatten());
                next += 1;
            }
            if parts.len() == first_part {
                let name = snapshot.group(*root).map_or("", |group| group.name());
                return Err(refused("copy.group_empty", format!("group:{}", root.0))
                    .reason(format!("Group \"{name}\" has no part to copy."))
                    .fix_hint("Put a part into the group first, or select another one."));
            }
        }
        Ok(Self {
            snapshot: snapshot.clone(),
            roots,
            groups,
            parts,
        })
    }

    /// The model the source was picked in.
    #[must_use]
    pub const fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// The objects copied, none of them inside another.
    #[must_use]
    pub const fn roots(&self) -> &CopyRoots {
        &self.roots
    }

    /// How many parts one copy makes, hidden ones too.
    #[must_use]
    pub fn part_count(&self) -> usize {
        self.parts.len()
    }

    /// Every part copied, hidden ones too.
    pub fn members(&self) -> impl Iterator<Item = OccurrenceId> + '_ {
        self.parts.iter().copied()
    }

    /// Every group copied, each after the group it lies in.
    pub fn groups(&self) -> impl Iterator<Item = GroupId> + '_ {
        self.groups.iter().copied()
    }

    /// What deleting the copied parts takes out of the model besides them.
    #[must_use]
    pub fn lost_with_original(&self) -> LostWithOriginal {
        let members = self.members().collect::<BTreeSet<_>>();
        let copied = |path: &InstancePath| members.contains(&path.root_occurrence());
        let snapshot = &self.snapshot;
        LostWithOriginal {
            joints: (snapshot.contact_joints().iter())
                .filter(|joint| joint.parts.iter().any(copied))
                .count(),
            grounded: (self.members())
                .filter(|id| snapshot.instance_is_grounded(&InstancePath::root(*id)))
                .count(),
            categories: (self.members())
                .filter(|id| snapshot.occurrence_classifications(*id).next().is_some())
                .count(),
        }
    }

    /// How many joints, mates and springs hold two of the copied parts together.
    /// The copies do not get them, which the user has to be told.
    #[must_use]
    pub fn joints_left_with_original(&self) -> usize {
        let members = self.members().collect::<BTreeSet<_>>();
        let copied = |path: &InstancePath| members.contains(&path.root_occurrence());
        // A joint within one component is copied with the component.
        let inside = |a: &InstancePath, b: &InstancePath| {
            copied(a) && copied(b) && a.root_occurrence() != b.root_occurrence()
        };
        let snapshot = &self.snapshot;
        let declared = snapshot.joints().filter(|joint| {
            let parts = (joint.participant_a().part(), joint.participant_b().part());
            matches!(parts, (Some(a), Some(b)) if inside(a, b))
        });
        let contacts = (snapshot.contact_joints().iter())
            .filter(|joint| inside(&joint.parts[0], &joint.parts[1]));
        let pinned = (snapshot.pin_joints())
            .filter(|joint| inside(&joint.first.instance_path, &joint.second.instance_path));
        let moving = (snapshot.assembly_joints())
            .filter(|joint| inside(joint.parent_instance_path(), joint.child_instance_path()));
        let mated = snapshot.assembly_mates().filter(|mate| {
            inside(
                mate.endpoint_a().instance_path(),
                mate.endpoint_b().instance_path(),
            )
        });
        let sprung = (snapshot.assembly_springs()).filter(|spring| {
            inside(
                spring.end_a().instance_path(),
                spring.end_b().instance_path(),
            )
        });
        declared.count()
            + contacts.count()
            + pinned.count()
            + moving.count()
            + mated.count()
            + sprung.count()
    }
}

/// Plans one copy of `source` in `into` for each of `maps`, a motion of the
/// world. The two are the same model but for a paste, where `into` moved on
/// since the source was copied. A copy joins the group its original lies in
/// when that is `open_group` or lies in it (any group when none is open), else
/// `open_group`.
///
/// # Errors
/// A copied shape that is gone from `into` or changed there, a placement that
/// cannot be represented, or no ID left.
pub fn plan_copies(
    into: &Snapshot,
    source: &CopySource,
    maps: &[Transform],
    open_group: Option<GroupId>,
) -> Result<CopiesPlan, Rejection> {
    plan_copies_keeping_ids(into, into, source, maps, open_group)
}

/// [`plan_copies`] that gives no copy an ID `kept` uses: an edit program names
/// the parts of the model it started from, also after it deleted one of them.
pub(crate) fn plan_copies_keeping_ids(
    kept: &Snapshot,
    into: &Snapshot,
    source: &CopySource,
    maps: &[Transform],
    open_group: Option<GroupId>,
) -> Result<CopiesPlan, Rejection> {
    if let Some(id) = open_group.filter(|id| into.group(*id).is_none()) {
        return Err(group_gone(id));
    }
    check_shapes(into, source)?;
    let mut copier = Copier {
        into,
        source,
        open_group,
        part_names: FreeNames::beside(into.occurrences().map(Occurrence::name)),
        group_names: FreeNames::beside(into.groups().map(Group::name)),
        ids: NewIds::new(&[kept, into], source.parts.len() * maps.len())?,
        commands: Vec::new(),
    };
    let copies = maps
        .iter()
        .map(|map| copier.copy(*map))
        .collect::<Result<_, _>>()?;
    Ok(CopiesPlan {
        commands: copier.commands,
        copies,
    })
}

/// Refuses a source whose shapes `into` no longer has as they were copied.
fn check_shapes(into: &Snapshot, source: &CopySource) -> Result<(), Rejection> {
    let mut checked = BTreeSet::new();
    for id in &source.parts {
        let part = source
            .snapshot
            .occurrence(*id)
            .ok_or_else(|| part_gone(*id))?;
        let target = format!("occurrence:{}", id.0);
        if into.definition(part.definition_id()).is_none() {
            return Err(refused("copy.shape_gone", target)
                .reason(format!(
                    "The copied shape of \"{}\" is no longer in the model.",
                    part.name()
                ))
                .fix_hint("Copy the part again."));
        }
        if !same_shape(into, &source.snapshot, part.definition_id(), &mut checked) {
            return Err(refused("copy.shape_changed", target)
                .reason(format!(
                    "The shape of \"{}\" changed since it was copied.",
                    part.name()
                ))
                .fix_hint("Copy the part again to paste it as it is now."));
        }
    }
    Ok(())
}

/// Whether definition `id` makes the same shape in both models: its features,
/// bodies and threads, and those of every definition placed in it. Its name may
/// differ.
fn same_shape(
    left: &Snapshot,
    right: &Snapshot,
    id: DefinitionId,
    checked: &mut BTreeSet<DefinitionId>,
) -> bool {
    if !checked.insert(id) {
        return true;
    }
    let (Some(a), Some(b)) = (left.definition(id), right.definition(id)) else {
        return false;
    };
    let same_feature = |feature: &FeatureId| {
        let same = match (
            left.shared_feature(*feature),
            right.shared_feature(*feature),
        ) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        let hole = |snapshot: &Snapshot| {
            let made = snapshot.hole_threads().find(|(id, _)| id == feature);
            made.map(|(_, thread)| thread.clone())
        };
        same && a.feature_body_ownership(*feature) == b.feature_body_ownership(*feature)
            && left.shaft_thread(*feature) == right.shaft_thread(*feature)
            && hole(left) == hole(right)
    };
    let same_local = |local_id| {
        let key = LocalOccurrenceKey {
            definition_id: id,
            local_id,
        };
        left.local_occurrence(key) == right.local_occurrence(key)
    };
    let same_group = |local_id| {
        let key = LocalGroupKey {
            definition_id: id,
            local_id,
        };
        left.local_group(key) == right.local_group(key)
    };
    a.feature_ids() == b.feature_ids()
        && a.active_body_id() == b.active_body_id()
        && a.bodies().eq(b.bodies())
        && a.bodies().all(|body| {
            left.suppressed_feature_ids(id, body.id())
                == right.suppressed_feature_ids(id, body.id())
        })
        && a.local_occurrence_ids() == b.local_occurrence_ids()
        && a.local_group_ids() == b.local_group_ids()
        && a.feature_ids().iter().all(same_feature)
        && a.local_occurrence_ids().iter().copied().all(same_local)
        && a.local_group_ids().iter().copied().all(same_group)
        && a.local_occurrence_ids().iter().all(|local_id| {
            let key = LocalOccurrenceKey {
                definition_id: id,
                local_id: *local_id,
            };
            left.local_occurrence(key)
                .is_some_and(|part| same_shape(left, right, part.definition_id(), checked))
        })
}

/// IDs of new parts and groups. Parts go on from the last part and step over the
/// groups, groups go on above both: a group with the ID of its member cannot
/// become a component.
pub struct NewIds {
    group_ids: BTreeSet<u64>,
    next_part: u64,
    next_group: u64,
}

fn ids_exhausted() -> Rejection {
    refused("copy.ids_exhausted", "document".to_owned())
        .reason("The model has no ID left for another part or group.")
        .fix_hint("Copy the parts into a new document.")
}

impl NewIds {
    /// IDs for `parts` new parts and any number of groups that no model of `models` uses.
    ///
    /// # Errors
    /// No ID is left.
    pub fn new(models: &[&Snapshot], parts: usize) -> Result<Self, Rejection> {
        let group_ids = models
            .iter()
            .flat_map(|model| model.groups().map(|group| group.id().0))
            .collect::<BTreeSet<_>>();
        let first = models
            .iter()
            .flat_map(|model| model.occurrences().map(|part| part.id().0))
            .max()
            .unwrap_or(0);
        let mut ids = Self {
            group_ids,
            next_part: first,
            next_group: 0,
        };
        // The last part the copies take, found by taking them all.
        let mut last = 0;
        for _ in 0..parts {
            last = ids.part()?.0;
        }
        ids.next_part = first;
        ids.next_group = (ids.group_ids.last().copied().unwrap_or(0)).max(last.max(first));
        Ok(ids)
    }

    /// The ID of the next new part.
    ///
    /// # Errors
    /// No ID is left.
    pub fn part(&mut self) -> Result<OccurrenceId, Rejection> {
        loop {
            self.next_part = self.next_part.checked_add(1).ok_or_else(ids_exhausted)?;
            if !self.group_ids.contains(&self.next_part) {
                return Ok(OccurrenceId(self.next_part));
            }
        }
    }

    /// The ID of the next new group.
    ///
    /// # Errors
    /// No ID is left.
    pub fn group(&mut self) -> Result<GroupId, Rejection> {
        self.next_group = self.next_group.checked_add(1).ok_or_else(ids_exhausted)?;
        Ok(GroupId(self.next_group))
    }
}

/// Names for new parts or groups beside those in the model: the name itself when it is
/// free, as after a cut, or else its next free number, "Leg 2", "Leg 3". A program finds
/// its groups by name, so no two get one name.
#[derive(Default)]
pub struct FreeNames {
    taken: BTreeSet<String>,
    /// The last number given to each name.
    numbers: BTreeMap<String, usize>,
}

impl FreeNames {
    /// Names beside `taken`.
    pub fn beside<'a>(taken: impl Iterator<Item = &'a str>) -> Self {
        Self {
            taken: taken.map(str::to_owned).collect(),
            numbers: BTreeMap::new(),
        }
    }

    /// The name of a copy of `name`, which is taken from now on. `shape` is the name of the
    /// shape a part is made from: the copy of "Leg 3" or "Leg #1" made from "Leg" is
    /// "Leg 4", or the next number that is free.
    pub fn take(&mut self, name: &str, shape: Option<&str>) -> String {
        if self.taken.insert(name.to_owned()) {
            return name.to_owned();
        }
        // A copy of "Frame 2" beside "Frame" is "Frame 3"; "Wall 40"
        // alone is a name of its own and its copy "Wall 40 2".
        let numbered = |(base, number): &(&str, &str)| {
            number.bytes().all(|byte| byte.is_ascii_digit()) && self.taken.contains(*base)
        };
        let base = shape
            .filter(|shape| is_shape_with_number(name, shape))
            .or_else(|| Some(name.rsplit_once(' ').filter(numbered)?.0))
            .unwrap_or(name);
        let number = self.numbers.entry(base.to_owned()).or_insert(1);
        loop {
            *number += 1;
            let name = format!("{base} {number}");
            if self.taken.insert(name.clone()) {
                return name;
            }
        }
    }
}

/// Whether `name` is that of `shape` and a number, alone or after a sign: "Leg 3", "Leg #1",
/// "Leg no. 1", but not "Leg left 3", which the user gave.
fn is_shape_with_number(name: &str, shape: &str) -> bool {
    let after = name.strip_prefix(shape).and_then(|n| n.strip_prefix(' '));
    after.is_some_and(|after| {
        let sign = after.trim_end_matches(|c: char| c.is_ascii_digit());
        sign.len() < after.len() && !sign.trim_end().ends_with(char::is_alphanumeric)
    })
}

struct Copier<'a> {
    into: &'a Snapshot,
    source: &'a CopySource,
    open_group: Option<GroupId>,
    part_names: FreeNames,
    group_names: FreeNames,
    ids: NewIds,
    commands: Vec<CanonicalCommand>,
}

/// A group the copies of one map go into: its ID and its place in the world.
#[derive(Clone, Copy)]
struct Frame {
    id: Option<GroupId>,
    world: Transform,
}

impl Copier<'_> {
    /// One copy of the source, moved in the world by `map`.
    fn copy(&mut self, map: Transform) -> Result<CopyRoots, Rejection> {
        let source = self.source;
        let mirrors = map.affine().determinant() < 0.0;
        let mut made = CopyRoots::default();
        let mut frames = BTreeMap::<GroupId, Frame>::new();
        for id in &source.groups {
            let group = source.snapshot.group(*id).ok_or_else(|| group_gone(*id))?;
            let target = || format!("group:{}", id.0);
            let copied_parent = group.parent().and_then(|id| frames.get(&id).copied());
            let parent = match copied_parent {
                Some(parent) => parent,
                None => self.parent_of(group.parent(), &target())?,
            };
            let old_world =
                (source.snapshot.world_transform_for_group(*id)).ok_or_else(|| group_gone(*id))?;
            let mut world = map.compose(old_world);
            if mirrors {
                world = unmirrored(world, old_world);
            }
            let transform = if copied_parent.is_some() && !mirrors {
                group.transform()
            } else {
                placed_in(parent, world, &target())?
            };
            let new_id = self.ids.group()?;
            self.commands.push(CanonicalCommand::CreateGroup {
                id: new_id,
                name: self.group_names.take(group.name(), None),
                transform,
                parent: parent.id,
            });
            if group.logical() {
                self.commands.push(CanonicalCommand::SetGroupLogical {
                    id: new_id,
                    logical: true,
                });
            }
            if copied_parent.is_none() {
                made.groups.insert(new_id);
            }
            let id = Some(new_id);
            frames.insert(group.id(), Frame { id, world });
        }
        for id in &source.parts {
            let part = (source.snapshot.occurrence(*id)).ok_or_else(|| part_gone(*id))?;
            let target = format!("occurrence:{}", id.0);
            let copied_parent = part.parent().and_then(|id| frames.get(&id).copied());
            let parent = match copied_parent {
                Some(parent) => parent,
                None => self.parent_of(part.parent(), &target)?,
            };
            let transform = if copied_parent.is_some() && !mirrors {
                part.transform()
            } else {
                let world = (source.snapshot.world_transform_for_occurrence(*id))
                    .ok_or_else(|| part_gone(*id))?;
                placed_in(parent, map.compose(world), &target)?
            };
            let new_id = self.ids.part()?;
            self.place(part, new_id, parent.id, transform);
            if copied_parent.is_none() {
                made.parts.insert(new_id);
            }
        }
        Ok(made)
    }

    fn place(
        &mut self,
        part: &Occurrence,
        id: OccurrenceId,
        parent: Option<GroupId>,
        transform: Transform,
    ) {
        let shape = self.into.definition(part.definition_id());
        let shape = shape.map(|definition| definition.name());
        let tags = (part.tags().iter().copied())
            .filter(|tag| self.still_has_tag(*tag))
            .collect();
        self.commands.push(CanonicalCommand::CreateOccurrence {
            id,
            definition_id: part.definition_id(),
            name: self.part_names.take(part.name(), shape),
            transform,
            parent,
            tags,
            visible: part.visible(),
        });
        if part.color().is_some() {
            self.commands.push(CanonicalCommand::SetOccurrenceColor {
                id,
                color: part.color(),
            });
        }
        // A part moved within the copied component, an open door, stands so in the copy.
        let poses = self.source.snapshot.instance_poses(part.id());
        self.commands.extend(poses.map(|(path, transform)| {
            let steps = path.steps().iter();
            CanonicalCommand::SetInstancePose {
                path: steps.fold(InstancePath::root(id), |path, step| path.with_step(*step)),
                transform,
            }
        }));
    }

    /// A tag deleted since the source was copied is left off; its ID may be
    /// another tag's by now.
    fn still_has_tag(&self, id: TagId) -> bool {
        let was = self.source.snapshot.tag(id).map(|tag| tag.name());
        was.is_some() && self.into.tag(id).map(|tag| tag.name()) == was
    }

    /// The group of `into` that takes the copy of a root lying in `parent`.
    fn parent_of(&self, parent: Option<GroupId>, target: &str) -> Result<Frame, Rejection> {
        let was = parent.and_then(|id| self.source.snapshot.group(id));
        let still = was.filter(|was| {
            (self.into.group(was.id())).is_some_and(|group| group.name() == was.name())
                && self
                    .open_group
                    .is_none_or(|open| lineage(self.into, Some(was.id())).any(|id| id == open))
        });
        let id = still.map(|group| group.id()).or(self.open_group);
        let world = match id {
            Some(id) => (self.into.world_transform_for_group(id)).ok_or_else(|| group_gone(id))?,
            None => Transform::identity(),
        };
        if world.inverse().is_none() {
            let name = id
                .and_then(|id| self.into.group(id))
                .map_or("", |group| group.name());
            return Err(refused("copy.parent_flat", target.to_owned())
                .reason(format!(
                    "Group \"{name}\" is scaled to nothing in one direction, so no copy can be placed in it."
                ))
                .fix_hint("Give the group a scale other than zero, or copy the part outside of it."));
        }
        Ok(Frame { id, world })
    }
}

/// The placement in `parent` of what stands at `world`.
fn placed_in(parent: Frame, world: Transform, target: &str) -> Result<Transform, Rejection> {
    let unplaced = || {
        refused("copy.placement_invalid", target.to_owned())
            .reason("The copy would lie too far away or have no size.")
            .fix_hint("Use a shorter distance, or a plane or axis nearer to the part.")
    };
    if parent.id.is_none() {
        return Transform::from_affine(world.affine()).map_err(|error| unplaced().caused_by(error));
    }
    let local = parent.world.inverse().ok_or_else(unplaced)?.compose(world);
    Transform::from_affine(local.affine()).map_err(|error| unplaced().caused_by(error))
}

/// `world`, the mirror image of a group's frame `was`, turned back to a frame
/// that is not mirrored, so what the user draws in the copy is not. The axis the
/// mirror turned most is reversed: the copy of an unturned group stays unturned.
fn unmirrored(world: Transform, was: Transform) -> Transform {
    let mut matrix = *world.matrix();
    if world.affine().determinant() >= 0.0 {
        return world;
    }
    let turned = |axis: usize| {
        let old = was.matrix();
        let (mut change, mut size) = (0.0, 0.0);
        for row in 0..3 {
            let at = row * 4 + axis;
            change += (matrix[at] - old[at]).powi(2);
            size += old[at].powi(2);
        }
        change / size
    };
    let axis = (1..3).fold(0, |most, axis| {
        if turned(axis) > turned(most) {
            axis
        } else {
            most
        }
    });
    for row in 0..3 {
        matrix[row * 4 + axis] = -matrix[row * 4 + axis];
    }
    Transform::from_matrix(matrix).unwrap_or(world)
}
