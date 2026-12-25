//! Make component and Explode: parts become one component and a component becomes a group
//! of its parts again. A command that cannot run says why, and names the part in the way.

use crate::*;
use ketchup_application::explode::{ExplodePlan, plan_explode};
use ketchup_model::document::{HeldPart, PartHolder};
use std::error::Error;

/// What the selection would make a component of.
struct ComponentSource {
    group_id: GroupId,
    group_name: String,
    /// The selected parts the plan was made for.
    selected: BTreeSet<InstancePath>,
    /// Every part that goes into the component, those of groups in the group among them.
    parts: BTreeSet<OccurrenceId>,
    /// Groups loose parts first.
    grouping: Vec<CanonicalCommand>,
}

impl KetchupApp {
    /// Plans Make component on the selected group, or on two or more selected parts.
    pub(crate) fn make_component_source_plan(&self) -> Result<MakeComponentSourcePlan, Rejection> {
        self.refuse_in_open_component()?;
        let snapshot = self.document.current();
        let source = match self.selection.single_group() {
            Some(group_id) => self.component_of_group(&snapshot, group_id)?,
            None => self.component_of_parts(&snapshot)?,
        };
        snapshot
            .check_component_parts(&source.parts)
            .map_err(|error| self.component_refusal(failed("component.parts", error)))?;
        let new_definition_id = DefinitionId(following(
            snapshot.definitions().map(|definition| definition.id().0),
        )?);
        let new_occurrence_id = OccurrenceId(following(
            snapshot.occurrences().map(|occurrence| occurrence.id().0),
        )?);
        let component_name = self.catalog.format(
            "model-component-name",
            &BTreeMap::from([("number", source.group_id.0.to_string())]),
        );
        let mut commands = source.grouping;
        commands.push(CanonicalCommand::ConvertGroupToComponent(
            ConvertGroupPlan::new(
                source.group_id,
                new_definition_id,
                new_occurrence_id,
                component_name.clone(),
            ),
        ));
        Ok(MakeComponentSourcePlan {
            source_revision: snapshot.revision_id(),
            group_id: source.group_id,
            group_name: source.group_name,
            occurrence_count: source.selected.len(),
            occurrence_paths: source.selected,
            primary: self.selection.primary.clone(),
            groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            component_name,
            subtree_occurrence_count: source.parts.len(),
            new_definition_id,
            new_occurrence_id,
            commands,
        })
    }

    /// The parts of a component are what all its copies share, so what is grouped or taken
    /// apart among them is not decided from the scene.
    fn refuse_in_open_component(&self) -> Result<(), Rejection> {
        match self.selection.edit_context.last() {
            Some(EditContext::Definition { .. }) => {
                Err(self.catalog.refusal("component-refused-open-component"))
            }
            Some(EditContext::Group(_)) | None => Ok(()),
        }
    }

    fn component_of_group(
        &self,
        snapshot: &Snapshot,
        group_id: GroupId,
    ) -> Result<ComponentSource, Rejection> {
        let refused = |key| Err(self.catalog.refusal(key));
        let context = EditContext::Group(group_id);
        if self.selection.edit_context.contains(&context) {
            return refused("component-refused-open-group");
        }
        let Some(group) = snapshot.group(group_id) else {
            return refused("command-unavailable-selection");
        };
        let parts: BTreeSet<_> = object_pick::group_parts(snapshot, &BTreeSet::from([group_id]))
            .map(|part| part.id())
            .collect();
        if parts.is_empty() {
            return refused("component-refused-empty-group");
        }
        if self.selection.occurrences.is_empty() {
            return refused("component-refused-hidden");
        }
        Ok(ComponentSource {
            group_id,
            group_name: group.name().to_owned(),
            selected: self.selection.occurrences.clone(),
            parts,
            grouping: Vec::new(),
        })
    }

    fn component_of_parts(&self, snapshot: &Snapshot) -> Result<ComponentSource, Rejection> {
        let refused = |key| Err(self.catalog.refusal(key));
        let selected = self.selected_instance_paths();
        if let Some(path) = selected.iter().find(|path| !path.is_root()) {
            let name =
                part_name(snapshot, path).unwrap_or_else(|| path.root_occurrence().0.to_string());
            let arguments = BTreeMap::from([("part", name)]);
            let key = "component-refused-inside-component";
            return Err(self.catalog.refusal_with(key, &arguments));
        }
        if selected.len() == 1 {
            return refused("component-refused-one-part");
        }
        let Some(plan) = self.group_selection_source_plan() else {
            return refused(self.group_unavailable_key());
        };
        let mut parts = plan.occurrence_ids;
        parts.extend(object_pick::group_parts(snapshot, &plan.child_groups).map(|part| part.id()));
        Ok(ComponentSource {
            group_id: plan.group_id,
            group_name: self.catalog.format(
                "model-default-group",
                &BTreeMap::from([("number", plan.group_id.0.to_string())]),
            ),
            selected,
            parts,
            grouping: plan.commands,
        })
    }

    pub(crate) fn apply_make_component_source_plan(
        &mut self,
        plan: MakeComponentSourcePlan,
    ) -> Result<(), Rejection> {
        if plan.source_revision != self.document_revision()
            || self.make_component_source_plan()? != plan
        {
            return Err(self.catalog.refusal("error-preview-stale"));
        }
        self.apply_batch_with_work_recovery(&CommandBatch::new(plan.commands))
            .map_err(|error| failed("component.make", error))?;
        self.selection.clear();
        self.selection
            .select_occurrence(plan.new_occurrence_id, false);
        self.digest = self.catalog.format(
            "digest-made-component",
            &BTreeMap::from([
                ("name", plan.component_name),
                ("count", plan.subtree_occurrence_count.to_string()),
            ]),
        );
        Ok(())
    }

    /// Make component on the selection, one Undo step; the component ends up selected. A
    /// refusal is in the status line.
    pub fn make_component(&mut self) -> bool {
        let made = self
            .make_component_source_plan()
            .and_then(|plan| self.apply_make_component_source_plan(plan));
        if let Err(refusal) = &made {
            self.digest = refusal.reason_text().to_owned();
        }
        made.is_ok()
    }

    /// What Explode would do with the component `id`, or why it cannot, in the user's words.
    pub(crate) fn component_explode_plan(
        &self,
        id: OccurrenceId,
    ) -> Result<ExplodePlan, Rejection> {
        self.refuse_in_open_component()?;
        plan_explode(&self.document.current(), id, None, None)
            .map_err(|refusal| self.component_refusal(refusal))
    }

    /// Turns the component `id` into a group of its parts, each where it stood, in one Undo
    /// step. The group is selected and returned.
    ///
    /// # Errors
    /// Why it stays a component; the text is in the user's language.
    pub fn explode_component(&mut self, id: OccurrenceId) -> Result<GroupId, Rejection> {
        let ExplodePlan {
            group_id,
            occurrence_ids,
            commands,
        } = self.component_explode_plan(id)?;
        self.apply_batch_with_work_recovery(&CommandBatch::new(commands))
            .map_err(|error| failed("component.explode", error))?;
        self.selection.clear();
        self.select_group(group_id);
        let snapshot = self.document.current();
        let name = snapshot
            .group(group_id)
            .map_or_else(|| group_id.0.to_string(), |group| group.name().to_owned());
        self.digest = self.catalog.format(
            "digest-exploded-component",
            &BTreeMap::from([("name", name), ("count", occurrence_ids.len().to_string())]),
        );
        Ok(group_id)
    }

    /// `refusal` of the shared plans with its reason in the user's language.
    fn component_refusal(&self, refusal: Rejection) -> Rejection {
        let held = refusal
            .source()
            .and_then(|cause| cause.downcast_ref::<CanonicalError>());
        let reason = if let Some(CanonicalError::PartHeld(held)) = held {
            self.held_part_text(held)
        } else {
            let key = match refusal.code() {
                "explode.not_a_component" => "component-refused-single-part",
                "explode.own_shape" => "component-refused-own-shape",
                "explode.occurrence_not_found" => "command-unavailable-selection",
                _ => return refusal,
            };
            let part = refusal.target_name().to_owned();
            self.catalog.format(key, &BTreeMap::from([("part", part)]))
        };
        refusal.reason(reason)
    }

    /// What holds the part in its place, and what to do about it.
    pub(crate) fn held_part_text(&self, held: &HeldPart) -> String {
        let (key, holder) = match &held.holder {
            PartHolder::Collection(name) => ("component-held-collection", name.clone()),
            PartHolder::AssemblyMate(id) => ("component-held-mate", id.0.to_string()),
            PartHolder::AssemblyJoint(id) => ("component-held-assembly-joint", id.0.to_string()),
            PartHolder::Spring(id) => ("component-held-spring", id.0.to_string()),
            PartHolder::GroundContact(id) => ("component-held-ground-contact", id.0.to_string()),
            PartHolder::MechanicalInterface(id) => ("component-held-interface", id.0.to_string()),
            PartHolder::PinJoint(name) => ("component-held-pin-joint", name.clone()),
            PartHolder::Joint(id) => ("component-held-joint", id.0.to_string()),
            PartHolder::ContactJoint(name) => ("component-held-contact-joint", name.clone()),
            PartHolder::AssemblyRecipe => ("component-held-recipe", String::new()),
            PartHolder::ClearanceVolume(id) => ("component-held-clearance", id.0.to_string()),
            PartHolder::DrawingSheet(name) => ("component-held-sheet", name.clone()),
            PartHolder::ProductionCode(code) => ("component-held-code", code.clone()),
            PartHolder::Grounding => ("component-held-grounded", String::new()),
            PartHolder::PoseOverride => ("component-held-pose", String::new()),
        };
        let arguments = BTreeMap::from([("part", held.name.clone()), ("holder", holder)]);
        self.catalog.format(key, &arguments)
    }
}

/// The number after the highest of `ids`.
fn following(ids: impl Iterator<Item = u64>) -> Result<u64, Rejection> {
    ids.max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| failed("component.numbers", CanonicalError::IdExhausted))
}

/// The name of the part at `path`, which may lie in components.
fn part_name(snapshot: &Snapshot, path: &InstancePath) -> Option<String> {
    let mut scene = snapshot.scene_query().into_iter();
    let part = scene.find(|item| item.instance_path == *path)?;
    Some(part.occurrence_name)
}
