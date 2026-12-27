//! Assembly declarations and rigid instances of shared definitions.
use super::*;
use crate::model::{ProgramComponent, ProgramGroup, ProgramInstance};

fn check_name(state: &State, name: &str) -> anyhow::Result<()> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        anyhow::bail!("group name must be non-empty printable text");
    }
    if state.name_taken(name) {
        anyhow::bail!("group {name:?} already exists; use a unique part or group name");
    }
    Ok(())
}

/// Which declaration owns the members of `group`, so that none can be added
/// to it any more.
fn closed_group(model: &ProgramModel, group: &str) -> Option<String> {
    let captured = (model.components.iter())
        .find(|component| component.groups.iter().any(|item| item.name == group))
        .map(|component| format!("component({:?})", component.name));
    captured.or_else(|| {
        let instance = model.instances.iter().find(|instance| {
            (model.components.iter())
                .filter(|component| component.name == instance.component)
                .flat_map(|component| instance_groups(component, instance))
                .any(|item| item.name == group)
        })?;
        Some(format!("instance({:?})", instance.name))
    })
}

fn check_member(state: &State, group: &str, member: &str) -> anyhow::Result<()> {
    if !matches!(
        state.names.borrow().get(member),
        Some(Named::Part | Named::Group)
    ) {
        anyhow::bail!(
            "group {group:?} refers to unknown member {member:?}; declare the part or group first"
        );
    }
    if let Some(parent) = state.group_of.borrow().get(member) {
        anyhow::bail!(
            "{member:?} already belongs to group {parent:?}; a member can have only one parent"
        );
    }
    Ok(())
}

fn add_group(
    state: &State,
    model: &mut ProgramModel,
    name: &str,
    members: Vec<String>,
    grounded: bool,
    logical: bool,
) -> anyhow::Result<()> {
    check_name(state, name)?;
    if model.groups.len() >= MAX_PARTS {
        anyhow::bail!("more than {MAX_PARTS} groups; check the program for a runaway loop");
    }
    let mut unique = BTreeSet::new();
    for member in &members {
        if !unique.insert(member) {
            anyhow::bail!("group {name:?} lists {member:?} twice; list each member once");
        }
        check_member(state, name, member)?;
    }
    let group = ProgramGroup {
        name: name.to_owned(),
        grounded,
        members,
        logical,
    };
    state.take_group(&group);
    model.groups.push(group);
    Ok(())
}

fn members<'v>(value: Value<'v>, heap: &'v Heap) -> anyhow::Result<Vec<String>> {
    iterate(
        value,
        heap,
        format_args!("group members must be a list of parts or groups"),
    )?
    .map(|member| part_name(member, heap))
    .collect()
}

fn descendants(model: &ProgramModel, name: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut pending = vec![name.to_owned()];
    while let Some(name) = pending.pop() {
        if names.insert(name.clone())
            && let Some(group) = model.groups.iter().find(|group| group.name == name)
        {
            pending.extend(group.members.iter().cloned());
        }
    }
    names
}

fn capture(model: &ProgramModel, name: &str) -> anyhow::Result<ProgramComponent> {
    let names = descendants(model, name);
    for joint in &model.joints {
        if joint.parts.iter().all(|part| names.contains(part))
            && joint
                .links
                .iter()
                .flat_map(|link| &link.hardware_parts)
                .any(|part| !names.contains(part))
        {
            anyhow::bail!(
                "component {name:?}: joint {:?} links hardware outside its members; include the physical hardware in the component",
                joint.name
            );
        }
    }
    Ok(ProgramComponent {
        name: name.to_owned(),
        parts: model
            .parts
            .iter()
            .filter(|part| names.contains(&part.name))
            .cloned()
            .collect(),
        groups: model
            .groups
            .iter()
            .filter(|group| names.contains(&group.name))
            .cloned()
            .collect(),
        joints: model
            .joints
            .iter()
            .filter(|joint| joint.parts.iter().all(|part| names.contains(part)))
            .cloned()
            .collect(),
        motions: model
            .motions
            .iter()
            .filter(|motion| motion.endpoints.iter().all(|name| names.contains(name)))
            .cloned()
            .collect(),
    })
}

fn instance_part(part: &Part, instance: &ProgramInstance) -> Part {
    let mut part = part.clone();
    part.name = format!("{}/{}", instance.name, part.name);
    if let Some(item) = part.attributes.get_mut("bought_item") {
        *item = format!("{}/{item}", instance.name);
    }
    move_part(&mut part, &instance.rotation, [0.0; 3]);
    translate_part(&mut part, instance.at_mm);
    part.refresh_feature_tree();
    part
}

fn instance_groups(component: &ProgramComponent, instance: &ProgramInstance) -> Vec<ProgramGroup> {
    component
        .groups
        .iter()
        .map(|group| ProgramGroup {
            name: if group.name == component.name {
                instance.name.clone()
            } else {
                format!("{}/{}", instance.name, group.name)
            },
            grounded: group.grounded,
            members: group
                .members
                .iter()
                .map(|member| format!("{}/{}", instance.name, member))
                .collect(),
            logical: group.logical,
        })
        .collect()
}

fn instance_joint(joint: &Joint, instance: &ProgramInstance) -> Joint {
    let mut joint = joint.clone();
    joint.name = format!("{}/{}", instance.name, joint.name);
    joint.parts = joint
        .parts
        .map(|name| format!("{}/{}", instance.name, name));
    for link in &mut joint.links {
        for operation in &mut link.operations {
            operation.part = format!("{}/{}", instance.name, operation.part);
        }
        for part in &mut link.hardware_parts {
            *part = format!("{}/{}", instance.name, part);
        }
    }
    let point = |p| {
        let rotated = frame::apply(&instance.rotation, p);
        std::array::from_fn(|axis| rotated[axis] + instance.at_mm[axis])
    };
    joint.fasteners_mm = joint.fasteners_mm.into_iter().map(point).collect();
    joint.slide_axis = joint
        .slide_axis
        .map(|axis| frame::apply(&instance.rotation, axis));
    joint.volume_mm = joint.volume_mm.map(|(min, max)| {
        frame::Obb::new(instance.at_mm, &instance.rotation, min, max).world_bounds()
    });
    joint
}

/// The bought item a copy `name` of piece `source` of `item` is a piece of: a
/// new one, shared by the copies of the item's other pieces made the same way
/// (the same suffix, as `mirrored(piece, piece + " mirrored", ...)`, or under
/// the same group, as `"east/" + piece`, or the piece's label before or after
/// the same new text, as `"west " + label`), so a copied window is one more
/// window. `pieces` are the names of the item's pieces.
fn copied_item(item: &str, source: &str, name: &str, pieces: &[&str]) -> String {
    if let Some(suffix) = name
        .strip_prefix(source)
        .filter(|suffix| !suffix.is_empty())
    {
        return format!("{item} copied as{suffix}");
    }
    if let Some((group, _)) = name.rsplit_once('/') {
        return format!("{item} copied to {group}");
    }
    // Review 2026-10-26 PG-42: the label is what tells this piece from the item's
    // others, the source less the text they all start and end with.
    let label = piece_label(source, pieces);
    let rest = (!label.is_empty())
        .then(|| {
            name.strip_suffix(label)
                .or_else(|| name.strip_prefix(label))
        })
        .flatten()
        .map(str::trim)
        .filter(|rest| !rest.is_empty());
    format!("{item} copied as {}", rest.unwrap_or(name))
}

/// `source` less the text every one of `pieces` starts and ends with; empty for
/// an item of one piece.
fn piece_label<'a>(source: &'a str, pieces: &[&str]) -> &'a str {
    let others = || pieces.iter().filter(|piece| **piece != source);
    if others().next().is_none() {
        return "";
    }
    let start = others()
        .map(|piece| {
            source
                .char_indices()
                .zip(piece.chars())
                .find(|((_, a), b)| a != b)
                .map_or(source.len().min(piece.len()), |((at, _), _)| at)
        })
        .min()
        .unwrap_or(0);
    let end = others()
        .map(|piece| {
            source
                .char_indices()
                .rev()
                .zip(piece.chars().rev())
                .find(|((_, a), b)| a != b)
                .map_or(
                    source.len() - source.len().min(piece.len()),
                    |((at, a), _)| at + a.len_utf8(),
                )
        })
        .max()
        .unwrap_or(source.len());
    source.get(start..end.max(start)).unwrap_or("")
}

pub(super) fn validate(model: &ProgramModel) -> anyhow::Result<()> {
    for part in model.parts.iter().filter(|p| !p.is_solid()) {
        if !part.operations.is_empty() || model.joints.iter().any(|j| j.parts.contains(&part.name))
        {
            anyhow::bail!(
                "profile_part {:?}: planar members cannot carry solid operations or joints; use an extruded solid for machining and joints",
                part.name
            );
        }
    }
    for component in &model.components {
        for part in &component.parts {
            if model.part(&part.name) != Some(part) {
                anyhow::bail!(
                    "component {:?} member {:?} changed after component(); finish machining and placement before declaring the component",
                    component.name,
                    part.name
                );
            }
        }
        for instance in model
            .instances
            .iter()
            .filter(|item| item.component == component.name)
        {
            for part in &component.parts {
                let expected = instance_part(part, instance);
                if model.part(&expected.name) != Some(&expected) {
                    anyhow::bail!(
                        "instance {:?} member {:?} was edited separately; edit the shared parts before component(), or use copy() for an independent part",
                        instance.name,
                        expected.name
                    );
                }
            }
        }
    }
    Ok(())
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// Copies geometry and the part's explicit support anchor, not joints or
    /// contacts; `color=` gives the copy a colour of its own.
    fn copy<'v>(
        #[starlark(require = pos)] part: Value<'v>,
        #[starlark(require = pos)] name: &str,
        #[starlark(require = named)] color: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let heap = eval.heap();
        let color = Look::read(None, color, None, None, false, heap)?.color;
        let source = part_name(part, heap)?;
        check_part_name(name)?;
        let state = state(eval)?;
        let (mut copy, tool) = {
            let model = state.model.borrow();
            let (mut copy, tool) = match (model.part(&source), model.tool(&source)) {
                (Some(part), _) => (part.clone(), false),
                (None, Some(part)) => (part.clone(), true),
                (None, None) => anyhow::bail!("copy(): unknown part {source:?}"),
            };
            if let Some(item) = copy.attributes.get_mut("bought_item") {
                let pieces: Vec<&str> = model
                    .parts
                    .iter()
                    .filter(|part| part.bought_item() == Some(item.as_str()))
                    .map(|part| part.name.as_str())
                    .collect();
                *item = copied_item(item, &source, name, &pieces);
            }
            (copy, tool)
        };
        copy.name = name.to_owned();
        if color.is_some() {
            copy.color = color;
        }
        let copy = insert_part(&state, copy, tool)?;
        state.inherit_sources(&source, name);
        record_source(eval, &state, &[name]);
        Ok(part_value(&copy, heap))
    }

    /// Groups existing parts or groups without moving their world frames:
    /// `kind="assembly"` (the default), whose members must touch, or
    /// `kind="logical"`, grouped only to be found, shown and hidden together
    /// and never checked for contact.
    fn group<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = pos)] items: Value<'v>,
        #[starlark(require = named, default = false)] grounded: bool,
        #[starlark(require = named, default = "assembly")] kind: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let logical = match kind {
            "assembly" => false,
            "logical" => true,
            other => anyhow::bail!(
                "group {name:?}: kind {other:?} is \"assembly\" (its members must touch; the default) or \"logical\" (grouped only to be found, shown and hidden together, never checked for contact)"
            ),
        };
        // Grouped only to be found, a logical group holds nothing up (review
        // 2026-11-04 PG-144): grounding it would anchor every part in it.
        if logical && grounded {
            anyhow::bail!(
                "group {name:?}: a kind=\"logical\" group cannot be grounded; it groups parts only to find, show and hide them. Ground the parts that stand on something instead"
            );
        }
        let heap = eval.heap();
        let members = members(items, heap)?;
        let state = state(eval)?;
        add_group(
            &state,
            &mut state.model.borrow_mut(),
            name,
            members,
            grounded,
            logical,
        )?;
        Ok(heap.alloc(AllocStruct([("name", heap.alloc(name))])))
    }

    /// Puts parts or groups that are in no group yet into `group`, declared
    /// before, without moving them; before the component() that takes it.
    fn add_to_group<'v>(
        #[starlark(require = pos)] group: Value<'v>,
        #[starlark(require = pos)] items: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let group = part_name(group, heap)?;
        let members = members(items, heap)?;
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        if let Some(owner) = closed_group(&model, &group) {
            anyhow::bail!(
                "group {group:?} belongs to {owner}, which already has its members; add {members:?} before the component() is declared"
            );
        }
        for member in &members {
            let mut above = Some(group.clone());
            while let Some(name) = above {
                if name == *member {
                    anyhow::bail!("group {member:?} cannot lie in itself");
                }
                above = state.group_of.borrow().get(&name).cloned();
            }
            check_member(&state, &group, member)?;
            let Some(into) = model.groups.iter_mut().find(|item| item.name == group) else {
                anyhow::bail!("unknown group {group:?}; declare group() first");
            };
            into.members.push(member.clone());
            state
                .group_of
                .borrow_mut()
                .insert(member.clone(), group.clone());
            if model.part(member).is_some() {
                record_source(eval, &state, &[member]);
            }
        }
        Ok(NoneType)
    }

    /// Adds document tags (layers) to parts: `items` is a part, a group (every
    /// part in it) or a list of them; `tags` one name or a list. Tag shared
    /// parts before component(), so every instance carries the same tags.
    fn tag<'v>(
        #[starlark(require = pos)] items: Value<'v>,
        #[starlark(require = pos)] tags: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let single =
            items.unpack_str().is_some() || items.get_attr("name", heap).ok().flatten().is_some();
        let items = if single {
            vec![part_name(items, heap)?]
        } else {
            members(items, heap)?
        };
        let tags = tag_names(tags, heap)?;
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        let mut names = BTreeSet::new();
        for item in &items {
            if model.part(item).is_none() && !model.groups.iter().any(|group| &group.name == item) {
                anyhow::bail!("tag(): unknown part or group {item:?}; declare it first");
            }
            names.extend(descendants(&model, item));
        }
        for part in model
            .parts
            .iter_mut()
            .filter(|part| names.contains(&part.name))
        {
            part.tags.extend(tags.iter().cloned());
        }
        Ok(NoneType)
    }

    /// Declares tags that are alternative representations of the same thing (a concept
    /// and a construction): parts carrying different ones of them are never reported
    /// as colliding with each other. Parts carrying none or the same one are checked.
    fn alternatives<'v>(
        #[starlark(require = pos)] tags: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let tags = tag_names(tags, eval.heap())?;
        if tags.len() < 2 {
            anyhow::bail!("alternatives(): name at least two tags, got {tags:?}");
        }
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        if let Some(taken) = tags
            .iter()
            .find(|tag| model.alternative_tags.iter().any(|set| set.contains(*tag)))
        {
            anyhow::bail!(
                "alternatives(): tag {taken:?} is already in another set of alternatives"
            );
        }
        model.alternative_tags.push(tags.into_iter().collect());
        Ok(NoneType)
    }

    /// Declares a shared assembly, retaining its first instance at the current position.
    fn component<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = pos)] items: Value<'v>,
        #[starlark(require = named, default = false)] grounded: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let heap = eval.heap();
        let members = members(items, heap)?;
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        add_group(&state, &mut model, name, members, grounded, false)?;
        let component = capture(&model, name)?;
        model.components.push(component);
        Ok(heap.alloc(AllocStruct([("name", heap.alloc(name))])))
    }

    /// Instantiates a component under a new name with a rigid transform from the program origin.
    fn instance<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = pos)] component: Value<'v>,
        #[starlark(require = named)] grounded: Option<bool>,
        #[starlark(require = named)] at: Option<Value<'v>>,
        #[starlark(require = named)] x: Option<Value<'v>>,
        #[starlark(require = named)] z: Option<Value<'v>>,
        #[starlark(require = named)] matrix: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let heap = eval.heap();
        let component_name = part_name(component, heap)?;
        let matrix = given(matrix)
            .map(|m| numbers::<16>(m, heap, "instance matrix"))
            .transpose()?;
        if matrix.is_some() && [at, x, z].into_iter().any(|v| given(v).is_some()) {
            anyhow::bail!("instance {name:?}: use matrix or at/x/z, not both");
        }
        let mut at_mm = given(at)
            .map(|value| numbers::<3>(value, heap, "instance at"))
            .transpose()?
            .unwrap_or([0.0; 3]);
        let x = given(x)
            .map(|value| numbers::<3>(value, heap, "instance x"))
            .transpose()?
            .unwrap_or([1.0, 0.0, 0.0]);
        let z = given(z)
            .map(|value| numbers::<3>(value, heap, "instance z"))
            .transpose()?
            .unwrap_or([0.0, 0.0, 1.0]);
        let mut rotation = frame::from_axes(x, z).ok_or_else(|| {
            anyhow::anyhow!("instance {name:?}: x and z must be non-zero and not parallel")
        })?;
        if let Some(m) = matrix {
            if m[12..] != [0.0, 0.0, 0.0, 1.0] {
                anyhow::bail!("instance {name:?}: matrix must be affine with last row [0,0,0,1]");
            }
            let transform = ketchup_model::document::Transform::from_matrix(m)?;
            if transform.inverse().is_none() {
                anyhow::bail!(
                    "instance {name:?}: matrix must be invertible; use nonzero scales and independent axes"
                );
            }
            at_mm = [m[3], m[7], m[11]];
            rotation = std::array::from_fn(|r| std::array::from_fn(|c| m[r * 4 + c]));
        }
        let instance = ProgramInstance {
            name: name.to_owned(),
            component: component_name.clone(),
            at_mm,
            rotation,
        };
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        let component = model
            .components
            .iter()
            .find(|item| item.name == component_name)
            .ok_or_else(|| {
                anyhow::anyhow!("unknown component {component_name:?}; declare component() first")
            })?
            .clone();
        let metric = frame::multiply(&frame::transposed(&rotation), &rotation);
        let rigid = (0..3).all(|r| {
            (0..3).all(|c| {
                (metric[r][c] - if r == c { 1.0 } else { 0.0 }).abs()
                    < ketchup_model::tolerance::ROUNDING
            })
        }) && ketchup_geometry::linalg::dot(
            rotation[0],
            ketchup_geometry::linalg::cross(rotation[1], rotation[2]),
        ) > 0.0;
        if !rigid
            && (component
                .parts
                .iter()
                .any(|p| p.is_solid() || !p.operations.is_empty())
                || !component.joints.is_empty()
                || !component.motions.is_empty())
        {
            anyhow::bail!(
                "instance {name:?}: nonrigid matrices require planar profile members without solid operations, joints or motion; use at/x/z for solids"
            );
        }
        let parts = component
            .parts
            .iter()
            .map(|part| instance_part(part, &instance))
            .collect::<Vec<_>>();
        let mut groups = instance_groups(&component, &instance);
        if let Some(grounded) = grounded {
            for group in groups.iter_mut().filter(|group| group.name == name) {
                group.grounded = grounded;
            }
        }
        if model.parts.len() + model.tools.len() + parts.len() > MAX_PARTS
            || model.groups.len() + groups.len() > MAX_PARTS
        {
            anyhow::bail!(
                "instance {name:?} exceeds {MAX_PARTS} parts or groups; reduce the instance count"
            );
        }
        let mut names = BTreeSet::new();
        for name in parts
            .iter()
            .map(|part| &part.name)
            .chain(groups.iter().map(|group| &group.name))
        {
            check_name(&state, name)?;
            if !names.insert(name) {
                anyhow::bail!(
                    "instance {name:?} has colliding member names; rename the source members"
                );
            }
        }
        for (original, part) in component.parts.iter().zip(&parts) {
            check_part_name(&part.name)?;
            state.inherit_sources(&original.name, &part.name);
            record_source(eval, &state, &[&part.name]);
        }
        let bodies = parts.iter().map(super::boolean_bodies).sum();
        state.add_bodies(bodies, &format!("instance {name:?}"))?;
        for part in &parts {
            state.take_name(&part.name, Named::Part);
        }
        for group in &groups {
            state.take_group(group);
        }
        model.parts.extend(parts);
        model.groups.extend(groups);
        model.joints.extend(
            component
                .joints
                .iter()
                .map(|joint| instance_joint(joint, &instance)),
        );
        model.motions.extend(
            component
                .motions
                .iter()
                .map(|motion| motion.instanced(&instance)),
        );
        model.instances.push(instance);
        Ok(heap.alloc(AllocStruct([("name", heap.alloc(name))])))
    }
}
