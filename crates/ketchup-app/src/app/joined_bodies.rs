//! Which part a body joined to another one by hand was: Union uses that part up, and a click on
//! the body still tells what it is and what it is for. Kept beside the model by the feature that
//! joined it, since the document keeps only the shape.
use super::feature_card::FeatureCard;
use super::kept_cards::CardsUnread;
use super::part_card::ProgramCard;
use crate::live_bridge::program_pick;
use crate::*;
use ketchup_model::document::SolidToolPlan;
use ketchup_program::FaceSample;
use serde::{Deserialize, Serialize};

const PATH: &str = "joined-bodies-v1.json";

#[derive(Serialize, Deserialize)]
pub(super) struct JoinedBodies {
    bodies: Vec<JoinedBody>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct JoinedBody {
    /// The Union.
    pub(super) feature: FeatureId,
    /// The part it was at `revision`, the last one before the Union.
    path: InstancePath,
    revision: u64,
    name: String,
    /// Typed for the part in the window, in place of the note of the program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typed_note: Option<String>,
    /// Typed for every copy of the part; it follows the other note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    every_note: Option<String>,
}

impl KetchupApp {
    /// The joined bodies there will be once `plan` is applied to `snapshot`. It copies the
    /// features of both bodies, with the bodies joined to them before.
    pub(super) fn joined_bodies_after(
        &self,
        snapshot: &Snapshot,
        plan: &SolidToolPlan,
    ) -> JoinedBodies {
        let kept = self.kept_entry::<JoinedBodies>(PATH);
        let mut kept = kept.unwrap_or(JoinedBodies { bodies: Vec::new() });
        let copies = snapshot
            .solid_tool_feature_copies(plan)
            .unwrap_or_else(|error| {
                ketchup_rejection::log!("the bodies joined before are not told: {error}");
                Vec::new()
            });
        let copied = (copies.into_iter())
            .filter_map(|(from, feature)| {
                let body = kept.bodies.iter().find(|body| body.feature == from)?;
                Some(JoinedBody {
                    feature,
                    ..body.clone()
                })
            })
            .collect::<Vec<_>>();
        // After Undo the same numbers are given again.
        (kept.bodies).retain(|body| !plan.result_feature_ids.contains(&body.feature));
        kept.bodies.extend(copied);
        if plan.operation == BooleanOperation::Union
            && let Some(feature) = plan.result_feature_ids.last()
            && let Some(tool) = snapshot.occurrence(plan.tool_occurrence_id)
        {
            let path = InstancePath::root(tool.id());
            let settings = self.stored_viewer_settings().unwrap_or_else(|error| {
                ketchup_rejection::log!("the notes of the joined part are not kept: {error}");
                Default::default()
            });
            let typed = |note: &str| (!note.is_empty()).then(|| note.to_owned());
            let typed_note = typed(settings.occurrence_note(&path));
            let every_note = typed(settings.definition_note(tool.definition_id()));
            kept.bodies.push(JoinedBody {
                feature: *feature,
                path,
                revision: snapshot.revision_id(),
                name: tool.name().to_owned(),
                typed_note,
                every_note,
            });
        }
        kept
    }

    pub(super) fn keep_joined_bodies(&mut self, bodies: &JoinedBodies) {
        self.store_kept(PATH, bodies);
    }

    /// The bodies joined by hand.
    pub(super) fn joined_bodies(&self) -> Vec<JoinedBody> {
        (self.kept_entry::<JoinedBodies>(PATH)).map_or_else(Vec::new, |kept| kept.bodies)
    }

    /// What is said of the part `body` was.
    pub(super) fn joined_body_card(&self, body: &JoinedBody) -> FeatureCard {
        let card = match self.detached_cards_at(body.revision) {
            Ok(cards) => (cards.get(&body.path)).map_or_else(ProgramCard::default, Clone::clone),
            Err(CardsUnread::Pending | CardsUnread::Failed) => ProgramCard::default(),
        };
        let notes = (body.typed_note.clone().or(card.note).into_iter())
            .chain(body.every_note.clone())
            .collect::<Vec<_>>();
        FeatureCard {
            body: body.name.clone(),
            kind: ketchup_program::FeatureKind::Joined,
            size_mm: [0.0; 3],
            title: card.title,
            note: (!notes.is_empty()).then(|| notes.join("\n")),
            by_hand: true,
        }
    }

    /// What the program says of the hole, cut or body of the part `body` was that the faces
    /// `sides` come from, both they and `point` in the frame of that part; `Some(None)` for the
    /// part itself.
    pub(super) fn feature_of_joined_body(
        &self,
        body: &JoinedBody,
        sides: &[FaceSample<'_>],
        point: Option<[f64; 3]>,
    ) -> Option<Option<FeatureCard>> {
        if self.program_owned_until()? > body.revision {
            return None;
        }
        let kept = match self.detached_features() {
            Ok(kept) => kept,
            Err(CardsUnread::Pending | CardsUnread::Failed) => return None,
        };
        let part = (kept.part_at(&body.path, body.revision)?).with_features_told();
        let feature = program_pick::feature_of_sides(&part, sides, point, false)?;
        if feature.is_part_itself() {
            return Some(None);
        }
        FeatureCard::of(feature).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::feature_card::{app, face, join_by_hand, solid_tool_by_hand};
    use crate::live_bridge::LiveBridge;
    use crate::*;
    use egui_kittest::{Harness, kittest::Queryable as _};
    use serde_json::json;

    const LID: &str = "Chráni svorky.";
    const LEVER: &str = "Uvoľní kryt.";
    const PARTS: &str = r#"
box("kryt", (100, 60, 10))
box("packa", (20, 10, 15), at=(70, 10, 10))
box("zubok", (4, 10, 5), at=(10, 10, 10))
box("vyrez", (10, 10, 20), at=(40, 40, -5))
"#;

    fn path(app: &KetchupApp, name: &str) -> InstancePath {
        let snapshot = app.document.current();
        let mut parts = snapshot.occurrences();
        InstancePath::root(parts.find(|part| part.name() == name).expect(name).id())
    }

    fn definition(app: &KetchupApp, path: &InstancePath) -> DefinitionId {
        let snapshot = app.document.current();
        let part = snapshot.occurrence(path.root_occurrence());
        part.expect("part").definition_id()
    }

    /// Types `note` for every copy of the part named `name`.
    fn note_every(app: &mut KetchupApp, name: &str, note: &str) {
        let id = definition(app, &path(app, name));
        assert!(app.set_viewer_definition_note(id, note));
    }

    /// The notes of the part and the note of the joined body told for the top at `point`, which
    /// the window shows too.
    fn told(app: &mut KetchupApp, point: [f64; 3]) -> serde_json::Value {
        let top = face(app, point, [0.0, 0.0, 1.0]);
        assert!(app.select_topological_locator(top));
        let card = LiveBridge::selected_context(app)["card"].clone();
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        let notes = card["notes"].as_array().expect("notes").iter();
        for note in notes.chain([&card["feature"]["note"]]) {
            if let Some(note) = note.as_str() {
                assert!(harness.query_by_label(note).is_some(), "{note}");
            }
        }
        json!([card["notes"], card["feature"]["note"]])
    }

    const TOP: [f64; 3] = [f64::NAN, f64::NAN, 10.0];
    const LEVER_TOP: [f64; 3] = [80.0, 15.0, 25.0];

    /// Review run 1951: Union gives the part it keeps another component, and the notes typed for
    /// every copy of both parts were told no more.
    #[test]
    fn notes_typed_for_every_copy_stay_told_after_union() {
        let mut app = app(PARTS);
        note_every(&mut app, "kryt", LID);
        note_every(&mut app, "packa", LEVER);
        for name in ["kryt", "packa"] {
            let notes = app.part_card(&path(&app, name)).notes;
            assert_eq!(notes, [if name == "kryt" { LID } else { LEVER }]);
        }
        join_by_hand(&mut app, "kryt", "packa");
        let check = |app: &mut KetchupApp, when: &str| {
            assert_eq!(told(app, TOP), json!([[LID], null]), "{when}");
            assert_eq!(told(app, LEVER_TOP), json!([[LID], LEVER]), "{when}");
        };
        check(&mut app, "joined");
        // The features of both are copied again.
        join_by_hand(&mut app, "kryt", "zubok");
        check(&mut app, "joined to one more");
        assert!(app.undo() && app.undo() && app.redo() && app.redo());
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        check(&mut app, "after Undo and Redo");
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("notes.ketchup");
        assert!(app.save_document_to(&file), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&file), "{}", opened.digest);
        crate::drawn_shape::tests::evaluate_exact(&mut opened);
        check(&mut opened, "after opening the file");
    }

    #[test]
    fn a_joined_part_tells_the_note_of_the_one_and_of_every_copy() {
        let mut app = app(PARTS);
        note_every(&mut app, "packa", LEVER);
        let lever = path(&app, "packa");
        assert!(app.set_viewer_occurrence_note(&lever, "Len táto."));
        assert_eq!(app.part_card(&lever).notes, ["Len táto.", LEVER]);
        join_by_hand(&mut app, "kryt", "packa");
        let both = format!("Len táto.\n{LEVER}");
        assert_eq!(told(&mut app, LEVER_TOP), json!([[], both]));
    }

    #[test]
    fn a_note_typed_for_every_copy_stays_told_after_the_other_solid_tools() {
        for command in [
            AppCommand::SolidSubtract,
            AppCommand::SolidTrim,
            AppCommand::SolidIntersect,
            AppCommand::SolidSplit,
        ] {
            let mut app = app(PARTS);
            note_every(&mut app, "kryt", LID);
            solid_tool_by_hand(&mut app, command, "kryt", "vyrez");
            assert_eq!(
                app.part_card(&path(&app, "kryt")).notes,
                [LID],
                "{command:?}"
            );
        }
    }

    #[test]
    fn a_copy_made_unique_keeps_the_note_and_the_others_theirs() {
        let mut app = app(
            "component(\"noha\", [box(\"hranol\", (10, 10, 50))])\ninstance(\"druha\", \"noha\", at=(100, 0, 0))\n",
        );
        note_every(&mut app, "druha", LID);
        let copy = path(&app, "druha");
        (app.selection).select_occurrence(copy.root_occurrence(), false);
        assert!(app.make_unique(), "{}", app.digest);
        let snapshot = app.document.current();
        for part in snapshot.occurrences() {
            let card = app.part_card(&InstancePath::root(part.id()));
            assert_eq!(card.notes, [LID], "{}", part.name());
        }
    }

    /// After Undo the next component gets the number of the undone one.
    #[test]
    fn a_component_made_after_undo_does_not_take_over_the_note_of_the_undone_one() {
        for made_by in ["Union", "a batch", "Rectangle", "Rectangle with a program"] {
            let mut app = app(PARTS);
            note_every(&mut app, "kryt", LID);
            if made_by == "Rectangle" {
                join_by_hand(&mut app, "kryt", "vyrez");
            }
            let owned = app.document.current_rule_program().is_some();
            assert_eq!(owned, made_by != "Rectangle", "{made_by}");
            join_by_hand(&mut app, "kryt", "packa");
            let undone = definition(&app, &path(&app, "kryt"));
            assert!(app.undo());
            crate::drawn_shape::tests::evaluate_exact(&mut app);
            let made = if made_by.starts_with("Rectangle") {
                let before = app.document.current();
                let corners = [Vec3::new(200.0, 0.0, 0.0), Vec3::new(230.0, 20.0, 0.0)];
                assert!(
                    app.complete_rectangle_sketch(corners[0], corners[1]),
                    "{}",
                    app.digest
                );
                let after = app.document.current();
                let mut parts = after.occurrences();
                let drawn = parts.find(|part| before.occurrence(part.id()).is_none());
                InstancePath::root(drawn.expect("drawn").id())
            } else if made_by == "a batch" {
                let snapshot = app.document.current();
                let definition = snapshot.definitions().map(|item| item.id().0).max();
                let feature = snapshot.features().map(|item| item.id().0).max();
                let feature = feature.expect("feature");
                let block = OccurrenceId(1000);
                app.apply_batch_with_work_recovery(&create_box_batch(
                    DefinitionId(definition.expect("definition") + 1),
                    [FeatureId(feature + 1), FeatureId(feature + 2)],
                    block,
                    ["block", "block profile", "block extrusion", "block 1"],
                    Vec3::ZERO,
                    Vec3::new(10.0, 10.0, 10.0),
                ))
                .expect("drawn");
                InstancePath::root(block)
            } else {
                join_by_hand(&mut app, "packa", "zubok");
                path(&app, "packa")
            };
            assert_eq!(definition(&app, &made), undone, "{made_by}");
            assert_eq!(
                app.part_card(&made).notes,
                Vec::<String>::new(),
                "{made_by}"
            );
            assert_eq!(app.part_card(&path(&app, "kryt")).notes, [LID], "{made_by}");
        }
    }
}
