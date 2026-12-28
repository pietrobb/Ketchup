//! `parts` and `tags` of `file action=export`: the parts a client chose to write,
//! shown or hidden. The scenes of the exporters take them instead of the visible
//! parts, so the client hides and shows nothing in the user's window.

use crate::KetchupApp;
use crate::live_bridge::failure;
use crate::program_evaluation::Lookup;
use ketchup_application::rule_program_part_name;
use ketchup_model::document::{
    DefinitionId, InstancePath, InstancePathStep, LocalOccurrenceKey, SceneOccurrence, Snapshot,
    TagId,
};
use ketchup_program::Evaluated;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The formats whose file is the bodies of the parts and nothing else of the document.
const FORMATS: [&str; 7] = ["step", "iges", "stl", "3mf", "glb", "dae", "skp"];

/// The most part names an answer lists; `exported_part_count` counts them all.
const MAX_LISTED_PARTS: usize = 100;

#[derive(Debug)]
pub(crate) struct ChosenParts {
    paths: BTreeSet<InstancePath>,
    names: BTreeSet<String>,
}

/// Why a choice was refused, with the facts the answer gives as its details.
pub(super) struct Refused {
    code: &'static str,
    reason: String,
    details: Value,
}

impl Refused {
    fn new(code: &'static str, reason: impl Into<String>, details: Value) -> Self {
        Self {
            code,
            reason: reason.into(),
            details,
        }
    }

    /// Records the refusal for the client's answer and returns its code.
    pub(super) fn told(self) -> &'static str {
        failure(self.code, self.reason, self.details)
    }
}

impl ChosenParts {
    /// The parts a request names by `parts` and by the `tags` they carry, together;
    /// none when it names neither. A name nothing answers to refuses the export.
    pub(super) fn of_request(
        app: &KetchupApp,
        export_format: &str,
        parts: Option<Vec<String>>,
        tags: Option<Vec<String>>,
    ) -> Result<Option<Self>, Refused> {
        if parts.is_none() && tags.is_none() {
            return Ok(None);
        }
        if !FORMATS.contains(&export_format) {
            return Err(Refused::new(
                "invalid_params",
                format!(
                    "parts and tags choose what a {} export writes.",
                    FORMATS.join(", ")
                ),
                json!({"export_format": export_format}),
            ));
        }
        let parts = BTreeSet::from_iter(parts.into_iter().flatten());
        let tags = BTreeSet::from_iter(tags.into_iter().flatten());
        if parts.is_empty() && tags.is_empty() {
            return Err(Refused::new(
                "invalid_params",
                "parts or tags names at least one part or tag; leave both out to export the visible parts.",
                json!({}),
            ));
        }
        let snapshot = &app.document.current();
        let evaluated = if tags.is_empty() {
            None
        } else {
            evaluated_program(app)?
        };
        let program_parts = evaluated
            .as_ref()
            .map_or_else(BTreeMap::new, |evaluated| evaluated.model.parts_by_name());
        let tag_names = snapshot
            .tags()
            .filter(|tag| tags.contains(tag.name()))
            .map(|tag| (tag.id(), tag.name()))
            .collect::<BTreeMap<_, _>>();
        let mut unknown_parts = parts.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let mut unknown_tags = tags.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let mut chosen = Self {
            paths: BTreeSet::new(),
            names: BTreeSet::new(),
        };
        for occurrence in snapshot.scene_query() {
            if !has_body(snapshot, occurrence.definition_id) {
                continue;
            }
            let path = occurrence.instance_path;
            let Some(name) = rule_program_part_name(snapshot, &path) else {
                continue;
            };
            let mut wanted = false;
            // The part itself, or a copy of a component it lies in.
            for named in name
                .match_indices('/')
                .map(|(end, _)| &name[..end])
                .chain([name.as_str()])
            {
                if parts.contains(named) {
                    unknown_parts.remove(named);
                    wanted = true;
                }
            }
            // A program's tags reach the document on its top-level parts only; those of
            // a component's parts are read from the program, as production() reads them.
            let in_program = program_parts.get(name.as_str()).map(|part| &part.tags);
            let on_part = tags_along(snapshot, &path);
            for named in on_part
                .iter()
                .filter_map(|tag| tag_names.get(tag).copied())
                .chain(in_program.into_iter().flatten().map(String::as_str))
                .filter(|named| tags.contains(*named))
            {
                unknown_tags.remove(named);
                wanted = true;
            }
            if wanted {
                chosen.paths.insert(path);
                chosen.names.insert(name);
            }
        }
        if !unknown_parts.is_empty() || !unknown_tags.is_empty() {
            return Err(Refused::new(
                "entity_not_found",
                "No part with a body has the names or tags in details, so nothing was exported.",
                json!({"unknown_parts": unknown_parts, "unknown_tags": unknown_tags}),
            ));
        }
        Ok(Some(chosen))
    }

    pub(crate) fn holds(&self, occurrence: &SceneOccurrence) -> bool {
        self.paths.contains(&occurrence.instance_path)
    }

    /// The line of a loss report that says the file is not the visible model.
    pub(crate) fn loss_line(&self) -> String {
        let names = self
            .names
            .iter()
            .map(|name| name.replace(['\r', '\n'], " "))
            .collect::<Vec<_>>();
        format!(
            "chosen_parts=only the parts the request named, shown or hidden: {}\n",
            names.join(", ")
        )
    }

    /// Says in the `answer` of an export which parts it wrote.
    pub(in crate::live_bridge) fn describe(&self, answer: &mut Value) {
        answer["basis"] = json!("chosen_parts");
        answer["exported_part_count"] = json!(self.paths.len());
        answer["exported_parts"] =
            json!(self.names.iter().take(MAX_LISTED_PARTS).collect::<Vec<_>>());
    }
}

/// The evaluation of the program that owns the document, waited for as the request
/// answers in the same call; none when no program owns it.
fn evaluated_program(app: &KetchupApp) -> Result<Option<Arc<Evaluated>>, Refused> {
    let Some(program) = app.document.current_rule_program() else {
        return Ok(None);
    };
    app.wait_for_program_evaluation();
    match app.program_evaluations.try_get(program) {
        Lookup::Ready(Ok(evaluated)) => Ok(Some(evaluated)),
        Lookup::Ready(Err(error)) => Err(Refused::new(
            "export_refused",
            "The program does not evaluate, so the parts of a tag are not known; name them by parts.",
            json!({"program_error": error.to_string()}),
        )),
        Lookup::Pending => Err(Refused::new(
            "busy",
            "The program is still being evaluated, so the parts of a tag are not known yet.",
            json!({}),
        )),
    }
}

fn has_body(snapshot: &Snapshot, definition: DefinitionId) -> bool {
    snapshot.definition(definition).is_some_and(|definition| {
        definition.feature_ids().iter().any(|id| {
            snapshot
                .feature(*id)
                .is_some_and(|feature| feature.kind().produces_body())
        })
    })
}

/// The tags of the part at `path` and of the components it lies in.
fn tags_along(snapshot: &Snapshot, path: &InstancePath) -> BTreeSet<TagId> {
    let Some(root) = snapshot.occurrence(path.root_occurrence()) else {
        return BTreeSet::new();
    };
    let mut tags = root.tags().clone();
    let mut definition_id = root.definition_id();
    for step in path.steps() {
        if let InstancePathStep::Occurrence(local_id) = step
            && let Some(local) = snapshot.local_occurrence(LocalOccurrenceKey {
                definition_id,
                local_id: *local_id,
            })
        {
            tags.extend(local.tags());
            definition_id = local.definition_id();
        }
    }
    tags
}
