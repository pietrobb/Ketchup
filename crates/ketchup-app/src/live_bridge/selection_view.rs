//! The selection as a connected AI reads it: the parts selected, the groups and components
//! picked as wholes, what is open, and the part and face the user pointed at.

use super::{LiveBridge, MAX_SELECTION, program_pick};
use crate::KetchupApp;
use crate::app::feature_card::FeatureCard;
use crate::app::object_pick::PickedObject;
use crate::transform_operation::resolved;
use ketchup_interaction::SelectionId;
use ketchup_interaction::exact_projection::SnapshotBoundTopologicalSelection;
use ketchup_model::document::{InstancePath, InstancePathStep, OccurrenceId, Snapshot};
use ketchup_model::pin_joint::project_pin_joint_contract;
use ketchup_model::tolerance::ROUNDING;
use ketchup_model::topology::{TopologicalElementKind, TopologicalElementRef};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Why the selection, or the parts a client names, cannot be used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SelectionRefusal {
    /// Something else than parts that lie loose in the document.
    Scope,
    Limit,
    Hidden,
    NotFound,
}

/// The code a client reads.
impl From<SelectionRefusal> for &'static str {
    fn from(refusal: SelectionRefusal) -> Self {
        match refusal {
            SelectionRefusal::Scope => "unsupported_selection_scope",
            SelectionRefusal::Limit => "selection_limit",
            SelectionRefusal::Hidden => "selection_hidden",
            SelectionRefusal::NotFound => "entity_not_found",
        }
    }
}

fn path_json(path: &InstancePath) -> Value {
    json!({"root_occurrence_id":path.root_occurrence().0,
        "steps":path.steps().iter().map(|step| match step {
            InstancePathStep::Group(id) => json!({"kind":"group","local_id":id.0}),
            InstancePathStep::Occurrence(id) => json!({"kind":"occurrence","local_id":id.0}),
        }).collect::<Vec<_>>()})
}

fn topology_json(reference: &TopologicalElementRef) -> Value {
    json!({"definition_id":reference.definition_id.0,
    "source_feature_id":reference.source_feature_id.0,
    "producer_feature_id":reference.producer_feature_id.0,
    "kind":match reference.kind {
        TopologicalElementKind::Face => "face",
        TopologicalElementKind::Edge => "edge",
        TopologicalElementKind::Vertex => "vertex",
    }})
}

/// The pin joints whose hole the face or edge `reference` of the part at `instance_path`
/// belongs to, two at most: more than one is ambiguous.
fn pin_pairs(
    app: &KetchupApp,
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    reference: &TopologicalElementRef,
) -> Vec<Value> {
    let edges = resolved(snapshot, instance_path)
        .and_then(|instance| {
            app.exact
                .topology_results
                .get_render(snapshot, instance.definition_id)
        })
        .map_or_else(Vec::new, |package| {
            let ordinal = (0_u32..)
                .zip(
                    package
                        .topological_references()
                        .iter()
                        .filter(|candidate| candidate.kind == reference.kind),
                )
                .find_map(|(ordinal, candidate)| (candidate == reference).then_some(ordinal));
            package
                .edge_evidence()
                .iter()
                .filter(|edge| match (reference.kind, ordinal) {
                    (TopologicalElementKind::Edge, Some(index)) => edge.edge_ordinal == index,
                    (TopologicalElementKind::Face, Some(index)) => {
                        edge.adjacent_face_ordinals.contains(&index)
                    }
                    _ => false,
                })
                .cloned()
                .collect::<Vec<_>>()
        });
    snapshot
        .pin_joints()
        .filter_map(|joint| {
            let bindings = joint.physical_hole_pairs.as_ref()?;
            let projection = match project_pin_joint_contract(snapshot, joint) {
                Ok(projection) => projection,
                Err(error) => {
                    ketchup_rejection::log!("Joint {} names no holes: {error}", joint.id.0);
                    return None;
                }
            };
            Some(
                bindings
                    .iter()
                    .zip(projection.pairs.iter())
                    .enumerate()
                    .filter_map(|(index, (binding, pair))| {
                        let (hole, side) = if *instance_path == pair.first.instance_path {
                            (&pair.first, "first")
                        } else if *instance_path == pair.second.instance_path {
                            (&pair.second, "second")
                        } else {
                            return None;
                        };
                        let linear_mm = snapshot.tolerance().linear_mm();
                        let matches_hole = edges.iter().any(|edge| {
                            let (Some(radius), Some(center), Some(axis)) = (
                                edge.circle_radius_mm,
                                edge.axis_origin_mm,
                                edge.unit_axis_direction,
                            ) else {
                                return false;
                            };
                            let delta = std::array::from_fn::<_, 3, _>(|i| {
                                center[i] - hole.entry_local_mm[i]
                            });
                            let depth = (0..3)
                                .map(|i| delta[i] * hole.inward_unit_local[i])
                                .sum::<f64>();
                            (radius - hole.diameter_mm / 2.0).abs() <= linear_mm
                                && (0..3)
                                    .map(|i| axis[i] * hole.inward_unit_local[i])
                                    .sum::<f64>()
                                    .abs()
                                    >= 1.0 - ROUNDING
                                && depth >= -linear_mm
                                && depth <= hole.depth_mm + linear_mm
                                && (0..3)
                                    .map(|i| (delta[i] - depth * hole.inward_unit_local[i]).powi(2))
                                    .sum::<f64>()
                                    <= linear_mm * linear_mm
                        });
                        matches_hole.then(|| {
                            json!({"joint_id":joint.id.0,
                    "joint_name":joint.name,"pair_index":index,
                    "first_pocket_feature_id":binding.first_pocket_feature_id.0,
                    "second_pocket_feature_id":binding.second_pocket_feature_id.0,
                    "selected_side":side})
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .take(2)
        .collect::<Vec<_>>()
}

/// The part and face a click on a group or component landed on. The whole object is
/// selected, but "this face" in the user's words means that one.
fn clicked_json(
    app: &KetchupApp,
    snapshot: &Snapshot,
    clicked: &(SelectionId, Option<SnapshotBoundTopologicalSelection>),
) -> Value {
    let (part, face) = clicked;
    // A face of a solid that is being evaluated anew has no name yet.
    let face = (face.as_ref()).and_then(|face| {
        match face.resolve_current(snapshot, &app.exact.topology_results) {
            Ok(face) => Some(face),
            Err(error) => {
                ketchup_rejection::log!("The clicked face is not named: {error}");
                None
            }
        }
    });
    json!({"instance_path":path_json(&part.instance_path),
    "name":app.object_name(&PickedObject::Occurrence(part.instance_path.clone())),
    "topology":face.as_ref().map(|face| topology_json(&face.reference)),
    "program":face.as_ref().and_then(|face| {
        program_pick::describe(app, snapshot, &face.instance_path, &face.reference)
    })})
}

/// What the window's card says about the part pointed at, or the one part selected, and about
/// the body its picked face comes from, and the opening the click went through. Unlike `program`
/// it stays when an edit detaches the program.
fn card_json(app: &KetchupApp) -> Value {
    let paths = app.selected_instance_paths();
    let path = match &app.selection.clicked {
        Some((part, _)) => Some(&part.instance_path),
        None if paths.len() == 1 && app.selection.single_group().is_none() => paths.first(),
        None => None,
    };
    let Some(path) = path else {
        return Value::Null;
    };
    let card = app.part_card(path);
    let told = |feature: FeatureCard| json!({"body":feature.body,"kind":feature.kind.name(),"title":feature.title,"note":feature.note});
    let through = app.opening_clicked_through().map(|(path, opening)| {
        let mut opening = told(opening);
        opening["part"] = json!(app.told_part_name(&path));
        opening["instance_path"] = path_json(&path);
        opening
    });
    json!({"state":app.part_card_state(),"title":card.title,"designation":card.designation,
        "notes":card.notes,"feature":app.clicked_feature().map(told),"through":through})
}

impl LiveBridge {
    pub(crate) fn selected_context(app: &KetchupApp) -> Value {
        let snapshot = app.document.current();
        let mut context = Self::selected_parts(app, &snapshot);
        let groups = &app.selection.groups;
        let named = groups.iter().filter_map(|id| snapshot.group(*id));
        context["selected_group_id"] = json!(app.selection.single_group().map(|id| id.0));
        context["selected_group_ids"] = json!(groups.iter().map(|id| id.0).collect::<Vec<_>>());
        context["selected_group_names"] =
            json!(named.map(|group| group.name()).collect::<Vec<_>>());
        context["open"] = json!(app.edit_context_names());
        context["clicked"] = json!(
            (app.selection.clicked.as_ref()).map(|clicked| clicked_json(app, &snapshot, clicked))
        );
        // Last: naming the picked face above waits for the program.
        context["card"] = card_json(app);
        context
    }

    fn selected_parts(app: &KetchupApp, snapshot: &Snapshot) -> Value {
        let paths = app.selected_instance_paths();
        if paths.len() > MAX_SELECTION {
            return json!({"state":"selection_limit"});
        }
        let selected_paths = paths.iter().map(path_json).collect::<Vec<_>>();
        if app.selection.topological.is_empty() {
            let state = if !app.selection.groups.is_empty() {
                "group_only"
            } else if paths.is_empty() {
                "empty"
            } else {
                "part_only"
            };
            return json!({"state":state,"instance_paths":selected_paths,"pin_pair":Value::Null});
        }
        if app.selection.topological.len() != 1 || paths.len() != 1 {
            return json!({"state":"multiple_topological_elements",
                "instance_paths":selected_paths,"pin_pair":Value::Null});
        }
        let target = app.selection.topological[0]
            .1
            .resolve_current(snapshot, &app.exact.topology_results);
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                ketchup_rejection::log!("The selected face or edge is not named: {error}");
                return json!({"state":"stale_topology","instance_paths":selected_paths,
                    "pin_pair":Value::Null});
            }
        };
        let (path, reference) = (&target.instance_path, &target.reference);
        let matches = pin_pairs(app, snapshot, path, reference);
        json!({"state":if matches.len() == 1 {"pin_pair"}
            else if matches.is_empty() {"topological_element"} else {"ambiguous_pin_pair"},
            "instance_paths":selected_paths,
            "topology":topology_json(reference),
            "program":program_pick::describe(app, snapshot, path, reference),
            "pin_pair":if matches.len() == 1 {matches.into_iter().next()} else {None}})
    }

    /// The selection an edit may be guarded by: root occurrences outside groups, with no
    /// face picked and nothing open.
    pub(super) fn selection(app: &KetchupApp) -> Result<Vec<u64>, SelectionRefusal> {
        if !app.selection.edit_context.is_empty()
            || !app.selection.groups.is_empty()
            || app.selected_instance_paths().iter().any(|p| !p.is_root())
        {
            return Err(SelectionRefusal::Scope);
        }
        let ids = Self::viewed_selection(app)?;
        Self::root_ids(app, &ids)?;
        Ok(ids)
    }

    /// The selection the window shows and an image frames: visible root occurrences, the
    /// members of selected groups and of the open group among them. A part of an open
    /// component stands for the whole component here. A picked face or edge is no part to
    /// frame.
    pub(crate) fn viewed_selection(app: &KetchupApp) -> Result<Vec<u64>, SelectionRefusal> {
        if !app.selection.topological.is_empty() {
            return Err(SelectionRefusal::Scope);
        }
        let selected: BTreeSet<_> = (app.selected_instance_paths().iter())
            .map(|path| path.root_occurrence().0)
            .collect();
        if selected.len() > MAX_SELECTION {
            return Err(SelectionRefusal::Limit);
        }
        let ids: Vec<_> = selected.into_iter().collect();
        Self::visible_ids(app, &ids)?;
        Ok(ids)
    }

    pub(super) fn root_ids(app: &KetchupApp, ids: &[u64]) -> Result<(), SelectionRefusal> {
        if ids.is_empty() {
            return Ok(());
        }
        let snapshot = app.document.current();
        for id in ids {
            let occurrence = snapshot
                .occurrence(OccurrenceId(*id))
                .ok_or(SelectionRefusal::NotFound)?;
            if occurrence.parent().is_some() {
                return Err(SelectionRefusal::Scope);
            }
        }
        Self::visible_root_ids(app, ids)
    }

    /// Refuses `ids` when one of them is hidden, by itself or by a tag.
    fn visible_ids(app: &KetchupApp, ids: &[u64]) -> Result<(), SelectionRefusal> {
        let snapshot = app.document.current();
        for id in ids {
            let occurrence = snapshot
                .occurrence(OccurrenceId(*id))
                .ok_or(SelectionRefusal::NotFound)?;
            let tag_hidden = occurrence
                .tags()
                .iter()
                .any(|tag| snapshot.tag(*tag).is_some_and(|tag| !tag.visible()));
            if !occurrence.visible() || tag_hidden {
                return Err(SelectionRefusal::Hidden);
            }
        }
        Ok(())
    }

    pub(super) fn visible_root_ids(app: &KetchupApp, ids: &[u64]) -> Result<(), SelectionRefusal> {
        Self::visible_ids(app, ids)?;
        let selectable: BTreeSet<_> = app
            .active_scene_query()
            .into_iter()
            .filter(|o| o.visible && o.instance_path.is_root())
            .map(|o| o.instance_path.root_occurrence().0)
            .collect();
        if ids.iter().any(|id| !selectable.contains(id)) {
            return Err(SelectionRefusal::Scope);
        }
        Ok(())
    }
}
