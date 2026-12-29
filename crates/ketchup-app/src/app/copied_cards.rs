//! A copy of a part is for the same thing as the part, and so is the part itself once it is put
//! into a component or out of one. The program described only the parts it made, so once an edit
//! by hand detached it, a part made or moved later is told by the one it is a copy of or was.
//! Which one that is, is kept beside the model for as long as Undo reaches it.
use super::kept_cards::{CardsUnread, KeptCards, KeptFeatures, follow_edit, shown_at};
use super::moved_parts::rebased;
use super::part_card::ProgramCard;
use crate::*;
use ketchup_application::copies::CopySource;
use serde::{Deserialize, Serialize};

const PATH: &str = "copied-parts-v1.json";
const TOLD_PATH: &str = "copied-from-v1.json";

/// What a program said of parts it lost before they were pasted.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ToldParts {
    cards: KeptCards,
    features: KeptFeatures,
}

impl ToldParts {
    /// The last revision the parts were in.
    pub(super) const fn revision(&self) -> u64 {
        self.cards.revision
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct CopiedPart {
    part: InstancePath,
    /// The revision that made it.
    pub(super) made_at: u64,
    /// The part of the program it is a copy of or was, at `original_at`.
    original: InstancePath,
    pub(super) original_at: u64,
    /// The revision that made another part under its ID; see `kept_cards`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) replaced_at: Option<u64>,
}

impl CopiedPart {
    /// The part of the document the original is or lies in.
    pub(super) const fn original_root(&self) -> OccurrenceId {
        self.original.root_occurrence()
    }

    /// The path in the copy of what is at `path` in the original; none for what is not in it.
    pub(super) fn path_of(&self, path: &InstancePath) -> Option<InstancePath> {
        rebased(path, &self.original, &self.part)
    }
}

/// The copies there were at `revision`; of two made under one ID the later one.
fn copies_at(copies: &[CopiedPart], revision: u64) -> BTreeMap<&InstancePath, &CopiedPart> {
    let mut found = BTreeMap::<&InstancePath, &CopiedPart>::new();
    for copy in copies {
        if copy.made_at <= revision
            && shown_at(copy.replaced_at, revision)
            && (found.get(&copy.part)).is_none_or(|other| other.made_at <= copy.made_at)
        {
            found.insert(&copy.part, copy);
        }
    }
    found
}

/// What is said of one part and of the parts in it, each by its place in it.
type Told = (
    BTreeMap<InstancePath, ProgramCard>,
    BTreeMap<InstancePath, usize>,
);

impl KetchupApp {
    /// The parts made as copies since the program was detached.
    pub(super) fn copied_parts(&self) -> Vec<CopiedPart> {
        let owned = self.program_owned_until();
        let mut copies = self.kept_or_empty::<Vec<CopiedPart>>(PATH);
        copies.retain(|copy| owned.is_some_and(|owned| copy.made_at > owned));
        copies
    }

    /// Adds to `cards` those of the copies there were at `revision`; `kept` is what the program
    /// said.
    pub(super) fn add_copied_cards(
        &self,
        kept: &KeptCards,
        revision: u64,
        cards: &mut BTreeMap<InstancePath, ProgramCard>,
    ) {
        let copies = self.copied_parts();
        let copies = copies_at(&copies, revision);
        if copies.is_empty() {
            return;
        }
        let earlier = self.kept_told_parts();
        let mut told = BTreeMap::<u64, BTreeMap<OccurrenceId, Vec<_>>>::new();
        // One that holds others comes before them.
        for copy in copies.into_values() {
            let held = (cards.range(copy.part.clone()..))
                .map(|(path, _)| path.clone())
                .take_while(|path| copy.part.is_prefix_of(path))
                .collect::<Vec<_>>();
            for path in held {
                cards.remove(&path);
            }
            let told = told.entry(copy.original_at).or_insert_with(|| {
                let lost = earlier
                    .iter()
                    .find(|told| told.revision() == copy.original_at);
                let kept = lost.map_or(kept, |told| &told.cards);
                let mut parts = BTreeMap::<_, Vec<_>>::new();
                for (path, card) in kept.at(copy.original_at) {
                    let root = path.root_occurrence();
                    parts.entry(root).or_default().push((path, card));
                }
                parts
            });
            let original = told.get(&copy.original_root()).into_iter().flatten();
            cards.extend(
                original.filter_map(|(path, card)| Some((copy.path_of(path)?, card.clone()))),
            );
        }
    }

    /// The same for the features of the copies there were at any revision.
    pub(super) fn add_copied_features(&self, kept: &mut KeptFeatures) {
        let mut copies = self.copied_parts();
        if copies.is_empty() {
            return;
        }
        for told in self.kept_told_parts() {
            let (of, others): (Vec<_>, Vec<_>) =
                (copies.into_iter()).partition(|copy| copy.original_at == told.revision());
            kept.add_copies_of(told.features, &of);
            copies = others;
        }
        kept.add_copies(&copies);
    }

    fn kept_told_parts(&self) -> Vec<ToldParts> {
        self.kept_or_empty(TOLD_PATH)
    }

    /// What the program that owns the document says of the parts of `source`.
    pub(super) fn told_parts(&self, source: &CopySource) -> Option<ToldParts> {
        let evaluated = (self.program_evaluations).kept(self.document.current_rule_program()?)?;
        let parts = source.members().collect::<BTreeSet<_>>();
        let copied = |path: &InstancePath| parts.contains(&path.root_occurrence());
        let snapshot = source.snapshot();
        let mut told = ToldParts {
            cards: KeptCards::read(snapshot, &evaluated),
            features: KeptFeatures::read(snapshot, &evaluated),
        };
        told.cards.retain(copied);
        told.features.retain(copied);
        Some(told)
    }

    /// Keeps `told` beside the model when a copy just made is of a part the program lost since.
    pub(super) fn keep_told_parts(&mut self, told: ToldParts) {
        let copies = self.copied_parts();
        let is_used =
            |told: &ToldParts| (copies.iter()).any(|copy| copy.original_at == told.revision());
        let owned = self.program_owned_until();
        if owned.is_none_or(|owned| owned <= told.revision()) || !is_used(&told) {
            return;
        }
        let mut kept = self.kept_told_parts();
        kept.retain(|other| other.revision() != told.revision() && is_used(other));
        kept.push(told);
        self.store_kept(TOLD_PATH, &kept);
    }

    /// After an edit from `before`: a part it `moved` is told as it was. A new part of the shape
    /// of others is told as they are, when the same is said of all of them. Which one was copied,
    /// only the copying itself knows; see [`Self::keep_originals_of_copies`].
    pub(super) fn copied_parts_follow_edit(
        &mut self,
        before: &Snapshot,
        moved: &BTreeMap<InstancePath, InstancePath>,
    ) {
        if self.document.current_rule_program().is_some() || self.program_owned_until().is_none() {
            return;
        }
        let after = self.document.current();
        let mut copies = self.kept_or_empty::<Vec<CopiedPart>>(PATH);
        let count = copies.len();
        let first = (self.document.revision_history().next()).map(|revision| revision.id());
        // What was undone before the edit cannot be done again, and nothing goes back to what the
        // Undo history no longer holds.
        copies.retain(|copy| {
            copy.made_at <= before.revision_id()
                && copy
                    .replaced_at
                    .is_none_or(|replaced| first.is_some_and(|first| replaced > first))
        });
        let mut changed = copies.len() != count;
        for copy in &mut copies {
            changed |= follow_edit(&copy.part, &mut copy.replaced_at, before, &after);
        }
        if !moved.is_empty() {
            let pairs = (moved.iter())
                .map(|(from, to)| (to.clone(), from.clone()))
                .collect();
            add_copies(
                &mut copies,
                &pairs,
                before.revision_id(),
                after.revision_id(),
            );
            changed = true;
        }
        let moved = (moved.values().map(InstancePath::root_occurrence)).collect::<BTreeSet<_>>();
        let mut made = BTreeMap::<DefinitionId, Vec<OccurrenceId>>::new();
        for part in after.occurrences() {
            if before.occurrence(part.id()).is_none() && !moved.contains(&part.id()) {
                made.entry(part.definition_id())
                    .or_default()
                    .push(part.id());
            }
        }
        if !made.is_empty() {
            let mut alike = BTreeMap::<DefinitionId, Vec<OccurrenceId>>::new();
            for part in before.occurrences() {
                if made.contains_key(&part.definition_id()) {
                    alike
                        .entry(part.definition_id())
                        .or_default()
                        .push(part.id());
                }
            }
            for (shape, parts) in made {
                let Some(original) = (alike.remove(&shape))
                    .and_then(|of| self.told_alike(&of, before.revision_id()))
                else {
                    continue;
                };
                let original = InstancePath::root(original);
                let pairs = (parts.into_iter())
                    .map(|part| (InstancePath::root(part), original.clone()))
                    .collect();
                add_copies(
                    &mut copies,
                    &pairs,
                    before.revision_id(),
                    after.revision_id(),
                );
                changed = true;
            }
        }
        if changed {
            self.store_kept(PATH, &copies);
        }
    }

    /// One of `parts` when the same was said of all of them at `revision`.
    fn told_alike(&self, parts: &[OccurrenceId], revision: u64) -> Option<OccurrenceId> {
        let (first, others) = parts.split_first()?;
        if others.is_empty() {
            return Some(*first);
        }
        let (cards, features) = match (self.detached_cards_at(revision), self.detached_features()) {
            (Ok(cards), Ok(features)) => (cards, features),
            // Nothing tells yet whether they are described alike.
            (Err(CardsUnread::Pending | CardsUnread::Failed), _)
            | (_, Err(CardsUnread::Pending | CardsUnread::Failed)) => return None,
        };
        let mut told = BTreeMap::<OccurrenceId, Told>::new();
        let place = |path: &InstancePath| {
            let root = InstancePath::root(OccurrenceId(0));
            (path.steps().iter()).fold(root, |path, step| path.with_step(*step))
        };
        for (path, card) in cards {
            let of = told.entry(path.root_occurrence()).or_default();
            of.0.insert(place(&path), card);
        }
        for (path, shape) in features.shapes_at(revision) {
            let of = told.entry(path.root_occurrence()).or_default();
            of.1.insert(place(path), shape);
        }
        let of_first = told.get(first);
        (others.iter().all(|part| told.get(part) == of_first)).then_some(*first)
    }

    /// Keeps which part each copy just made is of, `originals` by the copy, picked in `source`.
    pub(crate) fn keep_originals_of_copies(
        &mut self,
        source: &Snapshot,
        originals: &BTreeMap<OccurrenceId, OccurrenceId>,
    ) {
        if self.document.current_rule_program().is_some() || self.program_owned_until().is_none() {
            return;
        }
        let now = self.document.current();
        let made_at = now.revision_id();
        let mut copies = self.kept_or_empty::<Vec<CopiedPart>>(PATH);
        copies.retain(|copy| {
            copy.made_at != made_at || !originals.contains_key(&copy.part.root_occurrence())
        });
        // Another program may have made the part since it was picked. After a cut the copy itself
        // can have its ID.
        let is_still = |id: &OccurrenceId| {
            let same = (source.occurrence(*id)).zip(now.occurrence(*id));
            !originals.contains_key(id)
                && same.is_some_and(|(was, is)| {
                    was.definition_id() == is.definition_id() && was.name() == is.name()
                })
        };
        let (still, gone): (BTreeMap<_, _>, BTreeMap<_, _>) =
            (originals.iter()).partition(|(_, original)| is_still(original));
        let paths = |parts: BTreeMap<&OccurrenceId, &OccurrenceId>| {
            (parts.into_iter())
                .map(|(part, original)| (InstancePath::root(*part), InstancePath::root(*original)))
                .collect::<BTreeMap<_, _>>()
        };
        add_copies(&mut copies, &paths(still), made_at, made_at);
        add_copies(&mut copies, &paths(gone), source.revision_id(), made_at);
        self.store_kept(PATH, &copies);
    }
}

/// Adds the copies made at `made_at`, by their originals at `original_at`. A copy of a copy is one
/// of the part the program made, and so is each copy the original holds.
fn add_copies(
    copies: &mut Vec<CopiedPart>,
    originals: &BTreeMap<InstancePath, InstancePath>,
    original_at: u64,
    made_at: u64,
) {
    let mut made = Vec::new();
    let before = copies_at(copies, original_at);
    let mut add = |part: InstancePath, original: InstancePath, original_at: u64| {
        made.push(CopiedPart {
            part,
            made_at,
            original,
            original_at,
            replaced_at: None,
        });
    };
    for (part, original) in originals {
        let copied = (original.prefixes().rev()).find_map(|path| before.get(&path).copied());
        let of_program = copied.and_then(|copy| {
            let path = rebased(original, &copy.part, &copy.original)?;
            Some((path, copy.original_at))
        });
        let (of, at) = of_program.unwrap_or_else(|| (original.clone(), original_at));
        add(part.clone(), of, at);
        let held = (before.range::<InstancePath, _>(original..))
            .take_while(|(path, _)| original.is_prefix_of(path))
            .filter(|(path, _)| **path != original);
        for (path, copy) in held {
            if let Some(part) = rebased(path, original, part) {
                add(part, copy.original.clone(), copy.original_at);
            }
        }
    }
    copies.extend(made);
}

#[cfg(test)]
mod tests {
    use crate::app::feature_card::{app, face_of, join_by_hand};
    use crate::drawn_shape::tests::evaluate_exact;
    use crate::live_bridge::LiveBridge;
    use crate::*;
    use ketchup_assistant::sidecar::AssistantStructureChange;
    use serde_json::{Value, json};

    const LID: [&str; 2] = ["Kryt svorkovnice", "Chráni svorky."];
    const SLOT: [&str; 2] = ["Vetracia štrbina", "Odvádza teplo od zdroja."];
    const FOOT: [&str; 2] = ["Pätka", "Drží kryt."];

    /// A lid with a slot, and a plain box nothing is said of.
    fn source(more: &str) -> String {
        format!(
            r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="{}", note="{}")
slot = box("strbina", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(slot, title="{}", note="{}")
subtract(lid, slot)
plain = box("doska", (20, 30, 40), at=(300, 0, 0))
{more}"#,
            LID[0], LID[1], SLOT[0], SLOT[1]
        )
    }

    fn id(app: &KetchupApp, name: &str) -> OccurrenceId {
        let snapshot = app.document.current();
        let mut parts = snapshot.occurrences();
        parts.find(|part| part.name() == name).expect(name).id()
    }

    fn select(app: &mut KetchupApp, name: &str) {
        app.selection.clear();
        app.selection.select_occurrence(id(app, name), false);
    }

    fn duplicate(app: &mut KetchupApp, name: &str) {
        select(app, name);
        assert!(app.duplicate_selection(), "{}", app.digest);
    }

    /// Scales the plain box by hand, which no program can write.
    fn detach(app: &mut KetchupApp) {
        let part = id(app, "doska");
        let transform = app
            .document
            .current()
            .occurrence(part)
            .expect("box")
            .transform();
        let twice = Transform::from_matrix([
            2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .expect("scale");
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: part,
                transform: transform.compose(twice),
            },
        ]))
        .expect("scaled");
        assert!(app.document.current_rule_program().is_none());
    }

    /// What a connected AI reads of every part with the slot, clicked on a wall of it: the title
    /// and notes of the part, then the title and note of the slot.
    fn told(app: &mut KetchupApp) -> Vec<Value> {
        evaluate_exact(app);
        let snapshot = app.document.current();
        let mut told = Vec::new();
        for part in snapshot.scene_query() {
            let package = (app.exact.topology_results).get_render(&snapshot, part.definition_id);
            if package.is_none_or(|package| package.face_evidence().len() < 10) {
                continue;
            }
            let slot = face_of(app, &part, [25.0, 20.0, 5.0], [0.0, 1.0, 0.0]);
            assert!(app.select_topological_locator(slot));
            let card = LiveBridge::selected_context(app)["card"].clone();
            let feature = &card["feature"];
            told.push(json!([
                card["title"],
                card["notes"],
                feature["title"],
                feature["note"]
            ]));
        }
        app.selection.clear();
        told
    }

    fn lids(count: usize) -> Vec<Value> {
        vec![json!([LID[0], [LID[1]], SLOT[0], SLOT[1]]); count]
    }

    fn reopened(app: &mut KetchupApp) -> KetchupApp {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        opened
    }

    /// Mirrors the lid across x = -50, as the Mirror tool does.
    fn mirror(app: &mut KetchupApp) {
        select(app, "kryt");
        let occurrence_ids = vec![id(app, "kryt").0];
        app.queue_window_edit(
            AssistantCadEditOperation::Mirror {
                selector: AssistantCadEntitySelector::Occurrences { occurrence_ids },
                plane_origin_mm: [-50.0, 0.0, 0.0],
                plane_normal: [1.0, 0.0, 0.0],
            },
            "digest-mirror-created",
            None,
        );
        app.finish_window_edit();
    }

    fn pattern(app: &mut KetchupApp, name: &str) {
        select(app, name);
        let part = id(app, name);
        assert!(
            app.preview_linear_pattern(part, Axis::Y, 100.0, 3),
            "{}",
            app.digest
        );
        assert!(app.confirm_occurrence_operation_preview(), "{}", app.digest);
        app.finish_window_edit();
    }

    /// Review run 1969: a copy of a described part said that nothing describes it.
    #[test]
    fn a_copy_of_a_described_part_tells_what_the_part_does() {
        type Copying = fn(&mut KetchupApp);
        let ways: [(&str, usize, Copying); 9] = [
            ("Duplicate", 2, |app| duplicate(app, "kryt")),
            ("Duplicate of a copy", 3, |app| {
                duplicate(app, "kryt");
                duplicate(app, "kryt 2");
            }),
            ("Paste", 2, |app| {
                select(app, "kryt");
                assert!(app.copy_selection_to_clipboard(), "{}", app.digest);
                assert!(app.paste_clipboard(), "{}", app.digest);
            }),
            ("Cut and Paste twice", 2, |app| {
                select(app, "kryt");
                assert!(app.cut_selection_to_clipboard(), "{}", app.digest);
                assert!(app.paste_clipboard(), "{}", app.digest);
                assert!(app.paste_clipboard(), "{}", app.digest);
            }),
            ("Cut and Paste of a group", 1, |app| {
                let snapshot = app.document.current();
                let group = snapshot.groups().next().expect("group").id();
                app.select_group(group);
                assert!(app.cut_selection_to_clipboard(), "{}", app.digest);
                assert!(app.paste_clipboard(), "{}", app.digest);
            }),
            ("a copying Move with x3", 4, |app| {
                select(app, "kryt");
                app.dispatch_command(AppCommand::Move);
                assert!(
                    app.copy_selected(Vec3::new(0.0, 100.0, 0.0)),
                    "{}",
                    app.digest
                );
                app.value_box.input = "x3".to_owned();
                assert!(app.apply_value_input(), "{}", app.digest);
                app.dispatch_command(AppCommand::Select);
            }),
            ("Linear pattern", 3, |app| pattern(app, "kryt")),
            ("Mirror", 2, mirror),
            ("Duplicate of a group", 2, |app| {
                let snapshot = app.document.current();
                let group = snapshot.groups().next().expect("group").id();
                app.select_group(group);
                assert!(app.duplicate_selection(), "{}", app.digest);
            }),
        ];
        let mut found = Vec::new();
        let mut expected = Vec::new();
        for (way, count, copy) in ways {
            for detached in [false, true] {
                // Mirror is written into the program while it owns the parts, and it loses no part
                // it still names.
                if ["Mirror", "Cut and Paste twice"].contains(&way) && !detached {
                    continue;
                }
                let group = if way.ends_with("group") {
                    "group(\"celok\", [lid, plain])\n"
                } else {
                    ""
                };
                let mut app = app(&source(group));
                if detached {
                    detach(&mut app);
                }
                evaluate_exact(&mut app);
                let steps = app.undo_step_count();
                copy(&mut app);
                assert!(app.document.current_rule_program().is_none(), "{way}");
                let made = app.undo_step_count() - steps;
                found.push((way, detached, "made", told(&mut app)));
                for _ in 0..made {
                    assert!(app.undo(), "{}", app.digest);
                }
                found.push((way, detached, "undone", told(&mut app)));
                for _ in 0..made {
                    assert!(app.redo(), "{}", app.digest);
                }
                found.push((way, detached, "done again", told(&mut app)));
                found.push((way, detached, "opened", told(&mut reopened(&mut app))));
                for (when, count) in [
                    ("made", count),
                    ("undone", 1),
                    ("done again", count),
                    ("opened", count),
                ] {
                    expected.push((way, detached, when, lids(count)));
                }
            }
        }
        for (found, expected) in found.iter().zip(&expected) {
            assert_eq!(found, expected);
        }
        assert_eq!(found.len(), expected.len());
    }

    /// The copy itself detaches the program, which is still being read.
    #[test]
    fn a_copy_made_while_the_program_is_read_is_told_once_it_is() {
        let mut app = app(&source(""));
        evaluate_exact(&mut app);
        let program = (app.document.current_rule_program().expect("program")).clone();
        let evaluation = crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program);
        let held = app.program_evaluations.hold(&program);
        duplicate(&mut app, "kryt");
        assert!(app.document.current_rule_program().is_none());
        let copy = InstancePath::root(id(&app, "kryt 2"));
        assert_eq!(app.part_card(&copy).title, None);
        held.send(evaluation).expect("evaluation");
        assert_eq!(told(&mut app), lids(2));
        assert_eq!(told(&mut reopened(&mut app)), lids(2));
    }

    fn title(app: &KetchupApp, name: &str) -> Option<String> {
        app.part_card(&InstancePath::root(id(app, name))).title
    }

    /// Two parts of one solid for different things: a copy is told as the one it is of.
    #[test]
    fn a_copy_is_told_as_the_one_it_is_of_and_not_as_another_of_the_same_shape() {
        let feet = format!(
            "foot = box(\"noha\", (10, 10, 50), at=(0, 200, 0))\n\
             other = box(\"doraz\", (20, 10, 50), at=(50, 200, 0))\n\
             describe(foot, title=\"{}\", note=\"{}\")\n\
             describe(other, title=\"Doraz\", note=\"Zastaví dvierka.\")\n",
            FOOT[0], FOOT[1]
        );
        let mut app = app(&source(&feet));
        let shape = |app: &KetchupApp, name: &str| {
            let snapshot = app.document.current();
            let part = snapshot.occurrence(id(app, name)).expect(name);
            part.definition_id()
        };
        select(&mut app, "doraz");
        app.begin_component_replacement();
        let target = shape(&app, "noha");
        (app.modal.get_mut::<PendingComponentReplacement>())
            .expect("dialog")
            .target_definition_id = target;
        assert!(app.confirm_component_replacement(), "{}", app.digest);
        assert_eq!(shape(&app, "doraz"), target, "one shape");
        for (copied, expected) in [("doraz", "Doraz"), ("noha", FOOT[0])] {
            let before = app.document.current();
            duplicate(&mut app, copied);
            evaluate_exact(&mut app);
            pattern(&mut app, copied);
            let after = app.document.current();
            let made = (after.occurrences())
                .filter(|part| before.occurrence(part.id()).is_none())
                .map(|part| title(&app, part.name()))
                .collect::<Vec<_>>();
            assert_eq!(made, vec![Some(expected.to_owned()); 3], "{copied}");
        }
        // Another edit does not say which of them it copied, so nothing is guessed.
        let definition_id = shape(&app, "noha");
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1000),
                definition_id,
                name: "ktora".to_owned(),
                transform: Transform::identity(),
                parent: None,
                tags: BTreeSet::new(),
                visible: true,
            },
        ]))
        .expect("made");
        assert_eq!(title(&app, "ktora"), None);
        // In one component they are still told apart.
        make_component(&mut app, ["noha", "doraz"]);
        for (name, expected) in [("noha", FOOT[0]), ("doraz", "Doraz")] {
            let mut scene = app.document.current().scene_query().into_iter();
            let part = scene.find(|part| part.occurrence_name == name);
            let path = part.expect(name).instance_path;
            assert!(!path.is_root(), "{name}");
            assert_eq!(app.part_card(&path).title.as_deref(), Some(expected));
        }
    }

    /// The program loses the group cut out of it and still owns the rest.
    #[test]
    fn a_group_cut_from_the_program_is_told_once_it_is_pasted() {
        let mut app = app(&source("group(\"celok\", [lid])\n"));
        evaluate_exact(&mut app);
        let snapshot = app.document.current();
        let group = snapshot.groups().next().expect("group").id();
        app.select_group(group);
        assert!(app.cut_selection_to_clipboard(), "{}", app.digest);
        assert!(app.document.current_rule_program().is_some());
        assert_eq!(told(&mut app), lids(0));
        for count in 1..=2 {
            assert!(app.paste_clipboard(), "{}", app.digest);
            assert_eq!(told(&mut app), lids(count));
        }
        assert_eq!(told(&mut reopened(&mut app)), lids(2));
    }

    /// The number of an undone or deleted copy is used again by a part of another shape.
    #[test]
    fn a_part_under_the_id_of_a_copy_that_is_gone_is_not_told_as_it() {
        for undone in [false, true] {
            let mut app = app(&source(""));
            duplicate(&mut app, "kryt");
            let copy = id(&app, "kryt 2");
            let title = |app: &KetchupApp| app.part_card(&InstancePath::root(copy)).title;
            assert_eq!(title(&app).as_deref(), Some(LID[0]));
            if undone {
                assert!(app.undo());
            } else {
                select(&mut app, "kryt 2");
                app.dispatch_command(AppCommand::Delete);
            }
            duplicate(&mut app, "doska");
            assert_eq!(id(&app, "doska 2"), copy, "the number is used again");
            assert_eq!(title(&app), None, "{undone}");
            if !undone {
                assert!(app.undo() && app.undo());
                assert_eq!(title(&app).as_deref(), Some(LID[0]));
                assert!(app.redo() && app.redo());
                assert_eq!(title(&app), None);
            }
        }
    }

    /// A note typed for one part alone stays with that part; its copy keeps what the program says.
    #[test]
    fn a_copy_does_not_take_over_the_note_typed_for_one_part() {
        let mut app = app(&source(""));
        let lid = InstancePath::root(id(&app, "kryt"));
        assert!(app.set_viewer_occurrence_note(&lid, "Len tento"));
        duplicate(&mut app, "kryt");
        assert_eq!(app.part_card(&lid).notes, ["Len tento"]);
        let copy = InstancePath::root(id(&app, "kryt 2"));
        assert_eq!(app.part_card(&copy).notes, [LID[1]]);
    }

    #[test]
    fn a_copy_of_a_component_tells_what_its_parts_are_for() {
        let mut app = app(&source("component(\"celok\", [lid, plain])\n"));
        evaluate_exact(&mut app);
        duplicate(&mut app, "celok");
        assert_eq!(told(&mut app), lids(2));
        assert_eq!(told(&mut reopened(&mut app)), lids(2));
    }

    fn make_component(app: &mut KetchupApp, names: [&str; 2]) {
        select(app, names[0]);
        app.selection.select_occurrence(id(app, names[1]), true);
        assert!(app.make_component(), "{}", app.digest);
    }

    fn explode(app: &mut KetchupApp, name: &str) {
        select(app, name);
        assert!(app.ungroup_selected(), "{}", app.digest);
    }

    /// The change as a connected AI makes it.
    fn restructure(app: &mut KetchupApp, change: AssistantStructureChange) {
        app.queue_window_edit(
            AssistantCadEditOperation::Structure { change },
            "digest-mirror-created",
            None,
        );
        app.finish_window_edit();
    }

    /// The lid, wherever in the model it is.
    fn path_of_lid(app: &KetchupApp) -> InstancePath {
        let mut scene = app.document.current().scene_query().into_iter();
        let lid = scene.find(|part| part.occurrence_name == "kryt");
        lid.expect("lid").instance_path
    }

    /// Review run 1971: the same part said that nothing describes it once it was put into a
    /// component or a component was taken apart.
    #[test]
    fn a_part_put_into_a_component_or_out_of_it_tells_what_it_did() {
        const COMPONENT: &str = "spare = box(\"podlozka\", (20, 20, 5), at=(0, 300, 0))\n\
                                 component(\"celok\", [lid, spare])\n";
        const GROUP: &str = "spare = box(\"podlozka\", (20, 20, 5), at=(0, 300, 0))\n\
                             group(\"celok\", [lid, spare])\n";
        type Change = fn(&mut KetchupApp);
        let ways: [(&str, &str, usize, Change); 7] = [
            ("Make component", "", 1, |app| {
                make_component(app, ["kryt", "doska"]);
            }),
            ("Make component of a component", COMPONENT, 1, |app| {
                make_component(app, ["celok", "doska"]);
            }),
            ("Explode", COMPONENT, 1, |app| explode(app, "celok")),
            ("Make component and Explode", "", 1, |app| {
                make_component(app, ["kryt", "doska"]);
                assert!(app.ungroup_selected(), "{}", app.digest);
            }),
            ("Duplicate of a component made", "", 2, |app| {
                make_component(app, ["kryt", "doska"]);
                assert!(app.duplicate_selection(), "{}", app.digest);
            }),
            ("make_component of an AI", GROUP, 1, |app| {
                let group = app.document.current().groups().next().expect("group").id();
                restructure(
                    app,
                    AssistantStructureChange::MakeComponent {
                        group_id: group.0,
                        name: "zostava".to_owned(),
                    },
                );
            }),
            ("explode_component of an AI", COMPONENT, 1, |app| {
                let occurrence_id = id(app, "celok").0;
                restructure(
                    app,
                    AssistantStructureChange::ExplodeComponent {
                        occurrence_id,
                        group_id: 900,
                    },
                );
            }),
        ];
        let mut found = Vec::new();
        let mut expected = Vec::new();
        for (way, more, count, change) in ways {
            for detached in [false, true] {
                // An AI changes the program instead while it owns the parts.
                if way.ends_with("AI") && !detached {
                    continue;
                }
                let mut app = app(&source(more));
                if detached {
                    detach(&mut app);
                }
                evaluate_exact(&mut app);
                let steps = app.undo_step_count();
                let before = path_of_lid(&app);
                change(&mut app);
                assert_ne!(path_of_lid(&app), before, "{way}: {}", app.digest);
                assert!(app.document.current_rule_program().is_none(), "{way}");
                let made = app.undo_step_count() - steps;
                found.push((way, detached, "made", told(&mut app)));
                for _ in 0..made {
                    assert!(app.undo(), "{}", app.digest);
                }
                found.push((way, detached, "undone", told(&mut app)));
                for _ in 0..made {
                    assert!(app.redo(), "{}", app.digest);
                }
                found.push((way, detached, "done again", told(&mut app)));
                found.push((way, detached, "opened", told(&mut reopened(&mut app))));
                for (when, count) in [
                    ("made", count),
                    ("undone", 1),
                    ("done again", count),
                    ("opened", count),
                ] {
                    expected.push((way, detached, when, lids(count)));
                }
            }
        }
        let wrong = (found.iter().zip(&expected))
            .filter(|(found, expected)| found != expected)
            .map(|(found, _)| found)
            .collect::<Vec<_>>();
        assert!(
            wrong.is_empty(),
            "{} of {}: {wrong:#?}",
            wrong.len(),
            found.len()
        );
        assert_eq!(found.len(), expected.len());
    }

    #[test]
    fn a_note_typed_for_one_part_goes_into_a_component_and_out_of_it_with_the_part() {
        let mut app = app(&source(""));
        let lid = path_of_lid(&app);
        assert!(app.set_viewer_occurrence_note(&lid, "Len tento"));
        let notes = |app: &KetchupApp| app.part_card(&path_of_lid(app)).notes;
        let mut found = vec![("typed", notes(&app))];
        make_component(&mut app, ["kryt", "doska"]);
        found.push(("in a component", notes(&app)));
        assert!(app.ungroup_selected(), "{}", app.digest);
        found.push(("out of it", notes(&app)));
        assert!(app.undo() && app.undo(), "{}", app.digest);
        found.push(("undone", notes(&app)));
        assert!(app.redo(), "{}", app.digest);
        found.push(("in it again", notes(&app)));
        assert!(app.redo(), "{}", app.digest);
        found.push(("out of it again", notes(&app)));
        found.push(("opened", notes(&reopened(&mut app))));
        for (when, notes) in found {
            assert_eq!(notes, ["Len tento"], "{when}");
        }
    }

    #[test]
    fn a_copy_joined_by_hand_still_tells_what_it_is() {
        let foot = format!(
            "foot = box(\"noha\", (10, 10, 50), at=(0, 200, 0))\n\
             describe(foot, title=\"{}\", note=\"{}\")\n",
            FOOT[0], FOOT[1]
        );
        let mut app = app(&source(&foot));
        evaluate_exact(&mut app);
        duplicate(&mut app, "noha");
        // Onto the plain box.
        let copy = id(&app, "noha 2");
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: copy,
                transform: Transform::from_translation(305.0, 10.0, 40.0).expect("place"),
            },
        ]))
        .expect("moved");
        evaluate_exact(&mut app);
        join_by_hand(&mut app, "doska", "noha 2");
        let snapshot = app.document.current();
        let scene = snapshot.scene_query();
        let joined = (scene.iter())
            .find(|part| part.instance_path.root_occurrence() == id(&app, "doska"))
            .expect("joined");
        let top = face_of(&app, joined, [10.0, 15.0, 90.0], [0.0, 0.0, 1.0]);
        assert!(app.select_topological_locator(top));
        let feature = LiveBridge::selected_context(&app)["card"]["feature"].clone();
        assert_eq!(json!([feature["title"], feature["note"]]), json!(FOOT));
    }
}
