//! What the clicked face or edge belongs to: the body that was cut out of the part or joined to
//! it, or the hole, pocket or cut. A face of the part itself has none; of bodies that end flush
//! and share a face it is the one clicked. They stay when an edit detaches the program. A cut
//! made or a body joined by hand is told by the document, see `hand_cut`.
use super::kept_cards::CardsUnread;
use crate::app_state::ExactCacheKey;
use crate::live_bridge::program_pick;
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_model::topology::TopologicalElementRef;
use ketchup_program::FeatureKind;

/// The body or operation a face comes from: its name in the program, what it is and what
/// `describe()` says about it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FeatureCard {
    pub(crate) body: String,
    pub(crate) kind: FeatureKind,
    pub(crate) size_mm: [f64; 3],
    pub(crate) title: Option<String>,
    pub(crate) note: Option<String>,
    /// Made by an edit, not by the program: `body` is then the name of the document's feature,
    /// or of the part that was joined.
    pub(crate) by_hand: bool,
}

impl FeatureCard {
    /// Of a body told by [`ketchup_program::model::Part::with_features_told`].
    pub(super) fn of(body: &ketchup_program::model::Part) -> Option<Self> {
        Some(Self {
            body: body.name.clone(),
            kind: body.feature_kind()?,
            size_mm: body.size_mm,
            title: body.title().map(str::to_owned),
            note: body.note().map(str::to_owned),
            by_hand: false,
        })
    }
}

/// The answer for one face of one state of the document and its exact solids.
pub(crate) struct FeatureCache {
    key: (
        ExactCacheKey,
        InstancePath,
        TopologicalElementRef,
        Option<[f64; 3]>,
    ),
    card: Option<FeatureCard>,
}

impl KetchupApp {
    /// The body the one clicked face comes from; nothing while the program or the
    /// solid is still being evaluated.
    pub(crate) fn clicked_feature(&self) -> Option<FeatureCard> {
        let face = match (
            &self.selection.clicked,
            self.selection.topological.as_slice(),
        ) {
            (Some((_, face)), _) => face.as_ref()?,
            (None, [(_, face)]) => face,
            (None, _) => return None,
        };
        let point = (self.selection.pointed.as_ref())
            .filter(|(pointed, _)| pointed.target() == face.target())
            .map(|(_, point)| *point);
        self.feature_behind(face, point)
    }

    /// The body `face` comes from, where bodies share it the one at `point`.
    pub(super) fn feature_behind(
        &self,
        face: &SnapshotBoundTopologicalSelection,
        point: Option<[f64; 3]>,
    ) -> Option<FeatureCard> {
        let snapshot = self.document.current();
        let evaluated = match self.document.current_rule_program() {
            Some(program) => match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => Some(evaluated),
                Lookup::Ready(Err(_)) | Lookup::Pending => return None,
            },
            None => None,
        };
        let target = face.target();
        let exact = (
            snapshot.document_id(),
            snapshot.revision_id(),
            self.exact.topology_results.contents_stamp(),
        );
        let mut cache = self.exact.clicked_features.borrow_mut();
        if let Some(held) = cache.iter().find(|held| {
            held.key.0 == exact
                && held.key.1 == target.instance_path
                && held.key.2 == target.reference
                && held.key.3 == point
        }) {
            return held.card.clone();
        }
        let path = &target.instance_path;
        // `Some(None)` where the program says that it is the part itself.
        let read = |part: &ketchup_program::model::Part, as_built| {
            let part = part.with_features_told();
            let reference = &target.reference;
            let body =
                program_pick::feature(self, &snapshot, path, reference, &part, point, as_built)?;
            if body.is_part_itself() {
                return Some(None);
            }
            Some(Some(FeatureCard::of(body)?))
        };
        let card = match &evaluated {
            Some(evaluated) => program_pick::part_name(&snapshot, path)
                .and_then(|name| read(evaluated.model.part(&name)?, true))
                .flatten(),
            // The part card says why when they cannot be told.
            None => {
                let kept = match self.detached_features() {
                    Ok(kept) => kept,
                    Err(CardsUnread::Pending | CardsUnread::Failed) => return None,
                };
                let made = kept.of(&snapshot, path, target.reference.definition_id);
                // A solid still as the program made it has nothing made by hand.
                let changed = made.is_none_or(|(_, as_built)| !as_built);
                (made.and_then(|(part, as_built)| read(part, as_built))).unwrap_or_else(|| {
                    let has_features = made.is_some();
                    (changed.then(|| {
                        self.made_by_hand(&snapshot, path, &target.reference, point, has_features)
                    }))?
                })
            }
        };
        cache.truncate(1);
        cache.insert(
            0,
            FeatureCache {
                key: (
                    exact,
                    target.instance_path.clone(),
                    target.reference.clone(),
                    point,
                ),
                card: card.clone(),
            },
        );
        card
    }

    /// What a feature without a title is, a hole with its size.
    fn feature_kind_line(&self, card: &FeatureCard) -> String {
        let [diameter, _, depth] = card
            .size_mm
            .map(|size| self.user_decimal(crate::selection_measures_ui::length(size)));
        let sizes = BTreeMap::from([("diameter", diameter), ("depth", depth)]);
        match card.kind {
            FeatureKind::Hole => self.catalog.format("feature-kind-hole", &sizes),
            FeatureKind::ThroughHole => self.catalog.format("feature-kind-through-hole", &sizes),
            FeatureKind::Pocket => self.catalog.format("feature-kind-pocket", &sizes),
            FeatureKind::Cut => self.catalog.text("feature-kind-cut"),
            FeatureKind::Removed => self.catalog.text("feature-kind-removed"),
            FeatureKind::Common => self.catalog.text("feature-kind-common"),
            FeatureKind::Joined => self.catalog.text("feature-kind-joined"),
        }
    }

    /// What the clicked face is of, under the card of its part. Without a title it says what
    /// the feature is, without a note that nothing tells what it is for. Then the opening the
    /// click went through, told the same way.
    pub(super) fn show_clicked_feature_card(&self, ui: &mut egui::Ui) {
        if let Some(card) = self.clicked_feature() {
            self.show_feature_card(ui, card, |name| {
                (self.catalog).format(
                    "selection-clicked-feature",
                    &BTreeMap::from([("name", name)]),
                )
            });
        }
        if let Some((path, card)) = self.opening_clicked_through() {
            let part = self.told_part_name(&path);
            self.show_feature_card(ui, card, |name| {
                self.catalog.format(
                    "selection-clicked-through",
                    &BTreeMap::from([("name", name), ("part", part)]),
                )
            });
        }
    }

    fn show_feature_card(
        &self,
        ui: &mut egui::Ui,
        card: FeatureCard,
        line: impl FnOnce(String) -> String,
    ) {
        let kind = self.feature_kind_line(&card);
        let untitled = if card.by_hand { &kind } else { &card.body };
        let name = card.title.as_ref().unwrap_or(untitled).clone();
        ui.add(egui::Label::new(egui::RichText::new(line(name)).strong()).wrap());
        if card.title.is_none() && !card.by_hand {
            ui.add(egui::Label::new(kind).wrap());
        }
        let unknown = if card.by_hand {
            "cut-not-described"
        } else {
            "feature-not-described"
        };
        let note = (card.note).unwrap_or_else(|| self.catalog.text(unknown));
        ui.add(egui::Label::new(note).wrap());
    }
}

#[cfg(test)]
pub(super) use tests::{app, face, face_of, join_by_hand, solid_tool_by_hand};

#[cfg(test)]
mod tests {
    use crate::drawn_shape::tests::evaluate_exact;
    use crate::live_bridge::LiveBridge;
    use crate::*;
    use egui_kittest::{Harness, kittest::Queryable as _};
    use ketchup_model::document::RuleProgramSource;

    const LID: &str = "Kryt svorkovnice";
    const SLOT: [&str; 2] = ["Vetracia štrbina", "Odvádza teplo od zdroja."];
    const CABLE: [&str; 2] = ["Otvor na kábel", "Prechádza ním napájací kábel."];
    const LEVER: [&str; 2] = ["Páčka západky", "Zatlačením sa kryt uvoľní."];
    const HOOK: [&str; 2] = ["Zúbok západky", "Zapadne pod hranu krabice."];

    /// A lid with two cuts and a lever joined to it, which has a tooth of its own.
    const PROGRAM: &str = r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="Kryt svorkovnice")
slot = box("strbina", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(slot, title="Vetracia štrbina", note="Odvádza teplo od zdroja.")
subtract(lid, slot)
cable = box("otvor", (8, 8, 20), at=(50, 40, -5), tool=True)
describe(cable, title="Otvor na kábel", note="Prechádza ním napájací kábel.")
subtract(lid, cable)
lever = box("packa", (20, 10, 15), at=(70, 10, 10))
describe(lever, title="Páčka západky", note="Zatlačením sa kryt uvoľní.")
hook = box("zubok", (4, 10, 5), at=(90, 10, 18))
describe(hook, title="Zúbok západky", note="Zapadne pod hranu krabice.")
union(lever, hook)
union(lid, lever)
"#;

    pub(in crate::app) fn app(source: &str) -> KetchupApp {
        let mut app = KetchupApp::new();
        app.apply_program_source(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "card.star".into(),
                source: source.into(),
                overrides: BTreeMap::new(),
            },
            true,
        )
        .expect("program");
        evaluate_exact(&mut app);
        app
    }

    /// The one face centred at `point` (NaN: anywhere) looking along `normal`, both in the
    /// frame of the part.
    pub(in crate::app) fn face(
        app: &KetchupApp,
        point: [f64; 3],
        normal: [f64; 3],
    ) -> TopologicalPickLocator {
        let scene = app.document.current().scene_query();
        face_of(app, scene.first().expect("part"), point, normal)
    }

    pub(in crate::app) fn face_of(
        app: &KetchupApp,
        part: &SceneOccurrence,
        point: [f64; 3],
        normal: [f64; 3],
    ) -> TopologicalPickLocator {
        let snapshot = app.document.current();
        let package = (app.exact.topology_results)
            .get_render(&snapshot, part.definition_id)
            .expect("exact solid");
        let mut faces = package.face_evidence().iter().filter(|face| {
            (0..3).all(|axis| {
                (point[axis].is_nan() || (face.centroid_mm[axis] - point[axis]).abs() < 0.01)
                    && (face.unit_normal[axis] - normal[axis]).abs() < 0.01
            })
        });
        let found = faces.next().unwrap_or_else(|| {
            let all = package.face_evidence().iter();
            let all = all.map(|face| (face.centroid_mm, face.unit_normal));
            panic!("no face at {point:?}: {:?}", all.collect::<Vec<_>>())
        });
        assert!(faces.next().is_none(), "one face at {point:?}");
        TopologicalPickLocator {
            instance_path: part.instance_path.clone(),
            producer_feature_id: package.producer_feature_id(),
            kind: ketchup_model::topology::TopologicalElementKind::Face,
            ordinal: found.face_ordinal,
        }
    }

    /// The bodies of the tests nothing is said of.
    const BARE: [&str; 3] = ["bez_popisu", "packa", "vyrez"];

    /// Which of the bodies the window names: a described one by title and note together, one
    /// nothing is said of by its name and that it is not described. A connected AI reads the
    /// same one.
    fn shown(app: &mut KetchupApp) -> Vec<&'static str> {
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        let read = LiveBridge::selected_context(harness.state())["card"]["feature"].clone();
        let named = |name: &str| {
            let line = harness.state().catalog.format(
                "selection-clicked-feature",
                &BTreeMap::from([("name", name.to_owned())]),
            );
            harness.query_by_label(&line).is_some()
        };
        let mut shown = [SLOT, CABLE, LEVER, HOOK]
            .into_iter()
            .filter(|[title, note]| {
                let titled = named(title);
                assert_eq!(titled, harness.query_by_label(note).is_some(), "{title}");
                titled
            })
            .map(|[title, note]| (title, serde_json::json!([title, note])))
            .collect::<Vec<_>>();
        let bare = BARE.into_iter().filter(|name| named(name));
        let bare = bare.map(|name| (name, serde_json::json!([null, null])));
        let bare = bare.collect::<Vec<_>>();
        let undescribed = harness.state().catalog.text("feature-not-described");
        assert_eq!(
            bare.len(),
            usize::from(harness.query_by_label(&undescribed).is_some()),
            "{bare:?}"
        );
        for (name, _) in &bare {
            assert_eq!(read["body"], *name, "read by the AI");
        }
        shown.extend(bare);
        let read = (!read.is_null()).then(|| serde_json::json!([read["title"], read["note"]]));
        assert_eq!(
            read.iter().collect::<Vec<_>>(),
            shown.iter().map(|(_, told)| told).collect::<Vec<_>>(),
            "read by the AI"
        );
        shown.into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn a_connected_ai_reads_the_card_of_the_part_and_the_body_the_window_names() {
        let mut app = app(PROGRAM);
        let card = |app: &KetchupApp| LiveBridge::selected_context(app)["card"].clone();
        assert!(card(&app).is_null(), "nothing is selected");
        let slot = face(&app, [25.0, 20.0, 5.0], [0.0, 1.0, 0.0]);
        assert!(app.select_topological_locator(slot));
        let told = |feature: serde_json::Value| serde_json::json!({"state": "ready", "title": LID, "designation": null, "notes": [], "feature": feature, "through": null});
        assert_eq!(
            card(&app),
            told(
                serde_json::json!({"body": "strbina", "kind": "removed_body", "title": SLOT[0], "note": SLOT[1]})
            )
        );
        let side = face(&app, [50.0, 60.0, 5.0], [0.0, 1.0, 0.0]);
        assert!(app.select_topological_locator(side));
        assert_eq!(card(&app), told(serde_json::Value::Null));
    }

    /// Also beside a note typed for the part, which says nothing of the slot.
    #[test]
    fn a_click_in_a_slot_says_that_its_program_is_still_being_read() {
        for typed in [false, true] {
            let mut app = app(PROGRAM);
            let slot = face(&app, [25.0, 20.0, 5.0], [0.0, 1.0, 0.0]);
            assert!(app.select_topological_locator(slot));
            if typed {
                let path = app.selected_instance_paths().first().expect("part").clone();
                assert!(app.set_viewer_occurrence_note(&path, "Len tento"));
            }
            let pending = app.catalog.text("part-card-pending");
            let program = (app.document.current_rule_program().expect("program")).clone();
            let evaluation =
                crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program);
            let held = app.program_evaluations.hold(&program);
            // Only the window: a connected AI waits for the evaluation.
            let mut harness = Harness::builder()
                .with_size(Vec2::new(1600.0, 1000.0))
                .build_state(
                    |context, app: &mut &mut KetchupApp| app.ui(context),
                    &mut app,
                );
            harness.run_steps(3);
            assert!(harness.query_by_label(SLOT[1]).is_none());
            assert_eq!(harness.query_all_by_label(&pending).count(), 1, "{typed}");
            held.send(evaluation).expect("evaluation");
            harness.run_steps(3);
            assert_eq!(harness.query_all_by_label(&pending).count(), 0, "{typed}");
            drop(harness);
            assert_eq!(shown(&mut app), [SLOT[0]]);
        }
    }

    #[test]
    fn a_click_on_a_face_names_the_cut_or_the_joined_body_that_made_it() {
        let mut app = app(PROGRAM);
        for (point, normal, expected) in [
            // The walls of both cuts look into them.
            ([25.0, 20.0, 5.0], [0.0, 1.0, 0.0], vec![SLOT[0]]),
            ([10.0, 23.0, 5.0], [1.0, 0.0, 0.0], vec![SLOT[0]]),
            ([50.0, 44.0, 5.0], [1.0, 0.0, 0.0], vec![CABLE[0]]),
            ([54.0, 48.0, 5.0], [0.0, -1.0, 0.0], vec![CABLE[0]]),
            ([70.0, 15.0, 17.5], [-1.0, 0.0, 0.0], vec![LEVER[0]]),
            ([80.0, 15.0, 25.0], [0.0, 0.0, 1.0], vec![LEVER[0]]),
            // The tooth joined to the lever before the lever was joined to the lid.
            ([94.0, 15.0, 20.5], [1.0, 0.0, 0.0], vec![HOOK[0]]),
            ([92.0, 15.0, 23.0], [0.0, 0.0, 1.0], vec![HOOK[0]]),
            // The lid itself.
            ([0.0, 30.0, 5.0], [-1.0, 0.0, 0.0], vec![]),
            ([50.0, 60.0, 5.0], [0.0, 1.0, 0.0], vec![]),
        ] {
            let locator = face(&app, point, normal);
            assert!(app.select_topological_locator(locator), "{point:?}");
            assert_eq!(shown(&mut app), expected, "{point:?}");
            let path = app.selected_instance_paths().first().expect("part").clone();
            assert_eq!(app.part_card(&path).title.as_deref(), Some(LID));
        }
    }

    /// With a finished edge the exact kernel names the faces, not their surfaces.
    #[test]
    fn a_face_the_kernel_names_belongs_to_the_same_body() {
        let mut app = app(&format!(
            "{PROGRAM}fillet(lid, edges=[(\"x-\", \"y-\")], radius=3)\n"
        ));
        for (point, normal, expected) in [
            ([25.0, 20.0, 5.0], [0.0, 1.0, 0.0], vec![SLOT[0]]),
            ([50.0, 44.0, 5.0], [1.0, 0.0, 0.0], vec![CABLE[0]]),
            ([80.0, 15.0, 25.0], [0.0, 0.0, 1.0], vec![LEVER[0]]),
            ([94.0, 15.0, 20.5], [1.0, 0.0, 0.0], vec![HOOK[0]]),
            ([50.0, 60.0, 5.0], [0.0, 1.0, 0.0], vec![]),
        ] {
            let locator = face(&app, point, normal);
            assert!(app.select_topological_locator(locator), "{point:?}");
            assert_eq!(shown(&mut app), expected, "{point:?}");
        }
    }

    /// What the window and a connected AI say of a feature nothing is said of.
    #[test]
    fn a_feature_nothing_is_said_of_is_told_by_what_it_is() {
        let source = r#"
lid = box("kryt", (100, 60, 10))
hole(lid, "z+", at=(20, 20), diameter=4.5, depth=6, id="slepa")
hole(lid, "z+", at=(90, 50), diameter=4, depth=10, through=True, id="priechodna")
pocket(lid, "z+", rect=(50, 20, 80, 26), depth=4, id="drazka")
cut(lid, profile=[["s", (10, 40), (30, 40)], ["e", (30, 40), (30, 50)], ["n", (30, 50), (10, 50)], ["w", (10, 50), (10, 40)]], name="okno", through=True)
subtract(lid, union(box("strbina", (4, 4, 20), at=(40, 5, -5), tool=True), box("koniec", (4, 4, 20), at=(44, 5, -5), tool=True)), name="strbina")
latch = box("packa", (20, 10, 15), at=(70, 35, 10))
union(lid, latch)
intersect(lid, box("obalka", (104, 70, 60), at=(-5, -5, -5), tool=True))
"#;
        for finish in ["", "fillet(lid, edges=[(\"x-\", \"y-\")], radius=3)\n"] {
            let mut app = app(&format!("{source}{finish}"));
            app.window.decimal = crate::length_input::DecimalSeparator::Comma;
            for (min, max, count, body, kind, key, sizes) in [
                (
                    [17.0, 17.0, 3.9],
                    [23.0, 23.0, 9.5],
                    2,
                    "slepa",
                    "hole",
                    "feature-kind-hole",
                    ["4,5", "6"],
                ),
                (
                    [87.0, 47.0, 1.0],
                    [93.0, 53.0, 9.5],
                    1,
                    "priechodna",
                    "through_hole",
                    "feature-kind-through-hole",
                    ["4", ""],
                ),
                (
                    [49.9, 19.9, 5.0],
                    [80.1, 26.1, 9.5],
                    5,
                    "drazka",
                    "pocket",
                    "feature-kind-pocket",
                    ["", "4"],
                ),
                (
                    [9.9, 39.9, 1.0],
                    [30.1, 50.1, 9.5],
                    4,
                    "okno",
                    "cut",
                    "feature-kind-cut",
                    ["", ""],
                ),
                // Made of two bodies, it is one opening.
                (
                    [39.9, 4.9, 1.0],
                    [48.1, 9.1, 9.5],
                    4,
                    "strbina",
                    "removed_body",
                    "feature-kind-removed",
                    ["", ""],
                ),
                (
                    [69.9, 34.9, 11.0],
                    [70.1, 45.1, 24.0],
                    1,
                    "packa",
                    "joined_body",
                    "feature-kind-joined",
                    ["", ""],
                ),
                (
                    [98.9, 1.0, 1.0],
                    [99.1, 59.0, 9.0],
                    1,
                    "obalka",
                    "common_body",
                    "feature-kind-common",
                    ["", ""],
                ),
            ] {
                let faces = faces_within(&app, min, max);
                assert!(faces.len() >= count, "{body}: {}", faces.len());
                for face in faces {
                    assert!(app.select_topological_locator(face), "{body}");
                    let feature = LiveBridge::selected_context(&app)["card"]["feature"].clone();
                    assert_eq!(
                        feature,
                        serde_json::json!({"body": body, "kind": kind, "title": null, "note": null}),
                        "{finish}"
                    );
                    let mut harness = Harness::builder()
                        .with_size(Vec2::new(1600.0, 1000.0))
                        .build_state(
                            |context, app: &mut &mut KetchupApp| app.ui(context),
                            &mut app,
                        );
                    harness.run_steps(3);
                    let catalog = &harness.state().catalog;
                    let [diameter, depth] = sizes.map(str::to_owned);
                    for line in [
                        catalog.format(
                            "selection-clicked-feature",
                            &BTreeMap::from([("name", body.to_owned())]),
                        ),
                        catalog.format(
                            key,
                            &BTreeMap::from([("diameter", diameter), ("depth", depth)]),
                        ),
                        catalog.text("feature-not-described"),
                    ] {
                        assert!(harness.query_by_label(&line).is_some(), "{body}: {line}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_feature_with_a_title_alone_is_told_to_have_no_purpose_given() {
        let mut app = app(&format!(
            "lid = box(\"kryt\", (100, 60, 10))\n\
             describe(hole(lid, \"z+\", at=(20, 20), diameter=4, depth=6, id=\"diera\"), title=\"{}\")\n",
            CABLE[0]
        ));
        let faces = faces_within(&app, [17.0, 17.0, 3.9], [23.0, 23.0, 9.5]);
        assert_eq!(faces.len(), 2, "the wall and the floor");
        for face in faces {
            assert!(app.select_topological_locator(face));
            let mut harness = Harness::builder()
                .with_size(Vec2::new(1600.0, 1000.0))
                .build_state(
                    |context, app: &mut &mut KetchupApp| app.ui(context),
                    &mut app,
                );
            harness.run_steps(3);
            let catalog = &harness.state().catalog;
            let named = BTreeMap::from([("name", CABLE[0].to_owned())]);
            for line in [
                catalog.format("selection-clicked-feature", &named),
                catalog.text("feature-not-described"),
                catalog.text("part-not-described"),
            ] {
                assert!(harness.query_by_label(&line).is_some(), "{line}");
            }
        }
    }

    /// Selected otherwise than by a click, as from a list or by an AI.
    #[test]
    fn a_face_shared_by_two_bodies_names_neither_when_no_place_on_it_was_clicked() {
        // The lever ends flush with the lid, so their tops are one face.
        let source = r#"
lid = box("kryt", (100, 60, 10))
lever = box("packa", (20, 40, 10), at=(100, 0, 0))
describe(lever, title="Páčka západky", note="Zatlačením sa kryt uvoľní.")
union(lid, lever)
"#;
        let anywhere = [f64::NAN; 3];
        for finish in ["", "fillet(lid, edges=[(\"x-\", \"y+\")], radius=3)\n"] {
            let mut app = app(&format!("{source}{finish}"));
            let end = face(&app, [120.0, 20.0, 5.0], [1.0, 0.0, 0.0]);
            assert!(app.select_topological_locator(end));
            assert_eq!(shown(&mut app), [LEVER[0]]);
            let top = face(&app, anywhere, [0.0, 0.0, 1.0]);
            assert!(app.select_topological_locator(top));
            assert_eq!(shown(&mut app), Vec::<&str>::new());
        }
    }

    /// Bodies that end flush share one face; a click on it is told by the body under it.
    #[test]
    fn a_click_on_a_face_shared_by_flush_bodies_names_the_one_under_it() {
        // Away from the origin, so that the frame of the part is not that of the model.
        let source = format!(
            r#"
lid = box("kryt", (100, 60, 10), at=(30, 20, 5))
describe(lid, title="{LID}")
lever = box("packa", (20, 40, 10), at=(130, 20, 5))
describe(lever, title="{}", note="{}")
union(lid, lever)
button = box("zubok", (20, 15, 10), at=(130, 60, 5))
describe(button, title="{}", note="{}")
union(lid, button)
bare = box("bez_popisu", (20, 30, 10), at=(10, 20, 5))
union(lid, bare)
"#,
            LEVER[0], LEVER[1], HOOK[0], HOOK[1]
        );
        let grouped = "base = box(\"krabica\", (100, 60, 5), at=(30, 20, 0))\ngroup(\"celok\", [lid, base])\n";
        for rest in [
            "",
            "fillet(lid, edges=[(\"x-\", \"y+\")], radius=3)\n",
            grouped,
        ] {
            let mut app = app(&format!(
                "{source}{rest}box(\"plain\", (20, 30, 5), at=(200, 0, 0))\n"
            ));
            for when in ["owned by the program", "detached"] {
                if when == "detached" {
                    scale(&mut app, "plain");
                    assert!(app.document.current_rule_program().is_none());
                    evaluate_exact(&mut app);
                }
                for (point, expected) in [
                    ([140.0, 40.0, 15.0], vec![LEVER[0]]),
                    ([140.0, 70.0, 15.0], vec![HOOK[0]]),
                    ([20.0, 35.0, 15.0], vec!["bez_popisu"]),
                    ([80.0, 50.0, 15.0], vec![]),
                ] {
                    app.selection.clear();
                    click_in_window(&mut app, point);
                    let (clicked, _) = app.selection.pointed.clone().expect("a face clicked");
                    assert_eq!(shown(&mut app), expected, "{when}: {point:?}\n{rest}");
                    // The next choice of the same face is no click on that place.
                    if rest.is_empty() {
                        let (picked, face) = app.selection.topological[0].clone();
                        assert_eq!(face.target(), clicked.target());
                        app.selection.select_topological(picked, face, false);
                        assert_eq!(shown(&mut app), Vec::<&str>::new(), "{when}: {point:?}");
                    }
                }
            }
        }
    }

    /// Review run 1927: with the side panel folded a click told neither what the part or the slot
    /// is nor what it is for.
    #[test]
    fn a_click_with_the_side_panel_folded_tells_the_part_and_the_feature_too() {
        const PART: [&str; 2] = ["Krabica zdroja", "Chráni zdroj pred dotykom."];
        let mut app = app(&format!(
            "{PROGRAM}describe(box(\"krabica\", (60, 60, 10), at=(120, 0, 0)), title=\"{}\", note=\"{}\")\n",
            PART[0], PART[1]
        ));
        let mut told = Vec::new();
        let mut expected = Vec::new();
        for folded in [false, true] {
            app.window.panes.dock_collapsed = folded;
            for (point, titles, features) in [
                // The top of the lever, the lid itself and the box beside it.
                ([75.0, 15.0, 25.0], [1, 0, 0], vec![LEVER[0]]),
                ([50.0, 10.0, 10.0], [1, 0, 0], vec![]),
                ([150.0, 30.0, 10.0], [0, 1, 1], vec![]),
            ] {
                app.selection.clear();
                click_in_window(&mut app, point);
                let shown = shown(&mut app);
                let mut harness = Harness::builder()
                    .with_size(Vec2::new(1280.0, 800.0))
                    .build_state(
                        |context, app: &mut &mut KetchupApp| app.ui(context),
                        &mut app,
                    );
                harness.run_steps(3);
                let lines = [LID, PART[0], PART[1]];
                let lines = lines.map(|line| harness.query_all_by_label(line).count());
                assert_eq!(harness.state().window.panes.dock_collapsed, folded);
                told.push((folded, point, lines, shown));
                expected.push((folded, point, titles, features));
            }
        }
        assert_eq!(told, expected);

        // The card lies over the model and takes no click from it.
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1280.0, 800.0))
            .build_state(
                |context, app: &mut &mut KetchupApp| app.ui(context),
                &mut app,
            );
        harness.run_steps(3);
        let pos = harness.get_by_label(PART[1]).rect().center();
        let viewport = harness.state().viewport_rect().expect("viewport");
        assert!(viewport.contains(pos), "{pos:?} in {viewport:?}");
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(pos));
        harness.step();
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(2);
        assert!(
            harness.query_by_label(PART[1]).is_none(),
            "nothing is there"
        );
        assert!(harness.state().selected_instance_paths().is_empty());
    }

    /// Review run 1886: round bodies set end to end share their wall, and a click on it told
    /// only the part. Two whole rounds did not even join: their merged wall was not valid.
    #[test]
    fn a_click_on_a_round_wall_shared_by_flush_bodies_names_the_one_under_it() {
        let circle = r#"[["a", (-10, 0), (10, 0), {"center": (0, 0)}], ["b", (10, 0), (-10, 0), {"center": (0, 0)}]]"#;
        let turned = r#"[["a", (0, -10), (0, 10), {"center": (0, 0)}], ["b", (0, 10), (0, -10), {"center": (0, 0)}]]"#;
        let half = r#"[["a", (-10, 0), (10, 0), {"center": (0, 0)}], ["right", (10, 0), (10, 12)], ["back", (10, 12), (-10, 12)], ["left", (-10, 12), (-10, 0)]]"#;
        // With a finished edge the exact kernel names the faces.
        let bevel = "chamfer(stem, edges=[(\"start\", \"back\")], distance=1)\n";
        let mut told = Vec::new();
        let mut expected = Vec::new();
        for (case, stem, button, finish) in [
            ("round", circle, circle, ""),
            ("round, turned", circle, turned, ""),
            ("half round", half, half, ""),
            ("half round, finished", half, half, bevel),
        ] {
            let mut app = app(&format!(
                "stem = extrude(\"kryt\", profile={stem}, distance=30)\ndescribe(stem, title=\"{LID}\")\n{finish}button = extrude(\"packa\", profile={button}, distance=15, at=(0, 0, 30))\ndescribe(button, title=\"{}\", note=\"{}\")\nunion(stem, button)\nbox(\"plain\", (20, 30, 5), at=(200, 0, 0))\n",
                LEVER[0], LEVER[1]
            ));
            for detached in [false, true] {
                if detached {
                    scale(&mut app, "plain");
                    assert!(app.document.current_rule_program().is_none());
                    evaluate_exact(&mut app);
                }
                for (z, body) in [(38.0, vec![LEVER[0]]), (15.0, vec![])] {
                    for degrees in [245.0_f64, 290.0] {
                        let (sin, cos) = degrees.to_radians().sin_cos();
                        app.selection.clear();
                        click_in_window(&mut app, [10.0 * cos, 10.0 * sin, z]);
                        assert!(app.selection.pointed.is_some(), "{case}: {z} {degrees}");
                        told.push((case, detached, z, shown(&mut app)));
                        expected.push((case, detached, z, body.clone()));
                    }
                }
            }
        }
        assert_eq!(told, expected);
    }

    /// All corners of the shared face are those of the body around the other one.
    #[test]
    fn a_click_on_a_flush_body_inside_another_names_the_one_under_it() {
        let describe = |part: &str, [title, note]: [&str; 2]| {
            format!("describe({part}, title=\"{title}\", note=\"{note}\")\n")
        };
        let window = "subtract(lever, box(\"okno\", (20, 16, 20), at=(40, 22, 8), tool=True))\n";
        let button = |window: &str| {
            [
                "lid = box(\"kryt\", (100, 60, 10))\n",
                "lever = box(\"packa\", (60, 40, 15), at=(20, 10, 10))\n",
                &describe("lever", LEVER),
                window,
                "union(lid, lever, name=\"packa\")\n",
                "button = box(\"zubok\", (20, 16, 15), at=(40, 22, 10))\n",
                &describe("button", HOOK),
                "union(lid, button, name=\"zubok\")\n",
            ]
            .concat()
        };
        let around_the_lid = [
            "lid = box(\"kryt\", (20, 16, 10), at=(40, 22, 0))\n",
            "lever = box(\"packa\", (60, 40, 10), at=(20, 10, 0))\n",
            &describe("lever", LEVER),
            "subtract(lever, box(\"okno\", (20, 16, 20), at=(40, 22, -5), tool=True))\n",
            "union(lid, lever, name=\"packa\")\n",
        ]
        .concat();
        let mut told = Vec::new();
        let mut expected = Vec::new();
        for (case, source, top, inside) in [
            ("in a window", button(window), 25.0, vec![HOOK[0]]),
            ("the part itself", around_the_lid, 10.0, vec![]),
            // Both bodies are there.
            ("overlapping", button(""), 25.0, vec![]),
        ] {
            for finish in [
                "",
                "fillet(lid, edges=[(\"packa.x-\", \"packa.y+\")], radius=3)\n",
            ] {
                let mut app = app(&format!(
                    "{source}{finish}box(\"plain\", (20, 30, 5), at=(200, 0, 0))\n"
                ));
                for detached in [false, true] {
                    if detached {
                        scale(&mut app, "plain");
                        assert!(app.document.current_rule_program().is_none());
                        evaluate_exact(&mut app);
                    }
                    let faces = [[50.0, 30.0, top], [28.0, 16.0, top]].map(|point| {
                        app.selection.clear();
                        click_in_window(&mut app, point);
                        let (clicked, _) = app.selection.pointed.clone().expect("a face clicked");
                        told.push((case, !finish.is_empty(), detached, shown(&mut app)));
                        clicked.target().reference.clone()
                    });
                    assert_eq!(faces[0], faces[1], "{case}: one face");
                    for body in [inside.clone(), vec![LEVER[0]]] {
                        expected.push((case, !finish.is_empty(), detached, body));
                    }
                }
            }
        }
        assert_eq!(told, expected);
    }

    /// Round, sloping and swept walls are told apart like flat ones.
    #[test]
    fn a_wall_that_is_not_flat_belongs_to_its_cut() {
        for tool in [
            r#"extrude("t", profile=[["a", (-4, 0), (4, 0), {"center": (0, 0)}], ["b", (4, 0), (-4, 0), {"center": (0, 0)}]], distance=20, at=(50, 30, -5), tool=True)"#,
            r#"loft("t", sections=[([(0, 0), (10, 0), (10, 10), (0, 10)], 0), ([(-5, -5), (15, -5), (15, 15), (-5, 15)], 20)], tool=True, at=(45, 25, -5))"#,
        ] {
            let mut app = app(&format!(
                "lid = box(\"kryt\", (100, 60, 10))\nt = {tool}\ndescribe(t, title=\"{}\", note=\"{}\")\nsubtract(lid, t)\n",
                CABLE[0], CABLE[1]
            ));
            let scene = app.document.current().scene_query();
            let part = scene.first().expect("part");
            let snapshot = app.document.current();
            let package = (app.exact.topology_results)
                .get_render(&snapshot, part.definition_id)
                .expect("exact solid");
            let producer_feature_id = package.producer_feature_id();
            let inner = (package.face_evidence().iter())
                .filter(|face| {
                    (20.0..80.0).contains(&face.centroid_mm[0])
                        && (15.0..45.0).contains(&face.centroid_mm[1])
                        && (1.0..9.0).contains(&face.centroid_mm[2])
                })
                .map(|face| face.face_ordinal)
                .collect::<Vec<_>>();
            assert!(!inner.is_empty(), "{tool}");
            for ordinal in inner {
                assert!(app.select_topological_locator(TopologicalPickLocator {
                    instance_path: part.instance_path.clone(),
                    producer_feature_id,
                    kind: ketchup_model::topology::TopologicalElementKind::Face,
                    ordinal,
                }));
                assert_eq!(shown(&mut app), [CABLE[0]], "{tool}");
            }
        }
    }

    /// The faces of the lid whose centre lies in the box from `min` to `max`.
    fn faces_within(app: &KetchupApp, min: [f64; 3], max: [f64; 3]) -> Vec<TopologicalPickLocator> {
        let snapshot = app.document.current();
        let part = (snapshot.scene_query().into_iter())
            .find(|part| {
                (snapshot.occurrence(part.instance_path.root_occurrence()))
                    .is_some_and(|root| root.name() == "kryt")
            })
            .expect("lid");
        let package = (app.exact.topology_results)
            .get_render(&snapshot, part.definition_id)
            .expect("exact solid");
        (package.face_evidence().iter())
            .filter(|face| {
                (0..3).all(|axis| (min[axis]..=max[axis]).contains(&face.centroid_mm[axis]))
            })
            .map(|face| TopologicalPickLocator {
                instance_path: part.instance_path.clone(),
                producer_feature_id: package.producer_feature_id(),
                kind: ketchup_model::topology::TopologicalElementKind::Face,
                ordinal: face.face_ordinal,
            })
            .collect()
    }

    /// A lid with a blind hole, a groove and a window made by hole(), pocket() and cut(), and
    /// a hole nothing is said of.
    fn machined(rest: &str) -> String {
        format!(
            r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="{LID}")
screw = hole(lid, "z+", at=(20, 20), diameter=4, depth=6, id="skrutka")
describe(screw, title="{}", note="{}")
groove = pocket(lid, "z+", rect=(50, 20, 80, 26), depth=4, id="drazka")
describe(groove, title="{}", note="{}")
window = cut(lid, profile=[["s", (10, 40), (30, 40)], ["e", (30, 40), (30, 50)], ["n", (30, 50), (10, 50)], ["w", (10, 50), (10, 40)]], name="okno", through=True)
describe(window, title="{}", note="{}")
hole(lid, "z+", at=(90, 50), diameter=4, depth=10, through=True, id="bez_popisu")
{rest}"#,
            CABLE[0], CABLE[1], SLOT[0], SLOT[1], HOOK[0], HOOK[1]
        )
    }

    /// Clicks every wall and floor of the machining of [`machined`].
    fn assert_machining_told(app: &mut KetchupApp, mirrored: bool, when: &str) {
        for (min, max, count, expected) in [
            ([18.0, 18.0, 3.0], [22.0, 22.0, 9.5], 2, vec![CABLE[0]]),
            ([49.9, 19.9, 5.0], [80.1, 26.1, 9.5], 5, vec![SLOT[0]]),
            ([9.9, 39.9, 1.0], [30.1, 50.1, 9.5], 4, vec![HOOK[0]]),
            ([88.0, 48.0, 1.0], [92.0, 52.0, 9.5], 1, vec!["bez_popisu"]),
            // A side of the lid itself.
            ([1.0, 60.0, 1.0], [99.0, 60.0, 9.0], 1, vec![]),
        ] {
            let (mut low, mut high) = (min, max);
            if mirrored {
                (low[0], high[0]) = (100.0 - max[0], 100.0 - min[0]);
            }
            let faces = faces_within(app, low, high);
            assert!(faces.len() >= count, "{when}: {min:?}: {}", faces.len());
            for face in faces {
                assert!(app.select_topological_locator(face), "{when}: {min:?}");
                assert_eq!(shown(app), expected, "{when}: {min:?}");
            }
        }
    }

    #[test]
    fn a_click_in_a_hole_a_pocket_or_a_cut_names_it() {
        let finish = "fillet(lid, edges=[(\"x-\", \"y-\")], radius=3)\n";
        // After another operation the holes are no longer drilled with the body, and a copy is
        // a solid the kernel made under the name of the first part.
        let later = machined(finish).replace(
            "screw = hole",
            "subtract(lid, box(\"roh\", (5, 5, 20), at=(95, 0, -5), tool=True))\nscrew = hole",
        );
        let copied = format!("{}move(lid, by=(0, 0, 500))\n", machined(finish))
            .replace("lid = box(\"kryt\"", "lid = box(\"iny\"")
            + "copy(lid, \"kryt\")\n";
        for (source, mirrored) in [
            (machined(""), false),
            (machined("mirror(lid, axis=\"x\")\n"), true),
            // With a finished edge the exact kernel names the faces.
            (machined(finish), false),
            (later, false),
            (copied, false),
        ] {
            let mut app = app(&source);
            assert_machining_told(&mut app, mirrored, &source);
        }
    }

    /// Clicks with the Select tool in the window where `point` is drawn; the kind of element it
    /// selected.
    fn click_in_window(
        app: &mut KetchupApp,
        point: [f64; 3],
    ) -> Option<ketchup_model::topology::TopologicalElementKind> {
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        harness.state().hover.snap_parts.settled();
        let [x, y, z] = point;
        let pos = (harness.state().viewport_position(Vec3::new(x, y, z))).expect("on screen");
        for event in [
            egui::Event::PointerMoved(pos),
            egui::Event::PointerMoved(pos),
        ] {
            harness.input_mut().events.push(event);
            harness.step();
            harness.state().hover.snap_parts.settled();
        }
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        let selected = harness.state().selection.topological.first();
        selected.map(|(_, element)| element.target().reference.kind)
    }

    /// In the middle of a small hole and near a rim Select takes the edge, not the wall.
    #[test]
    fn a_click_on_the_mouth_of_a_hole_a_pocket_or_a_cut_names_it() {
        use ketchup_model::topology::TopologicalElementKind::Edge;
        let inner = format!(
            "pin = hole(lid, \"z+\", at=(65, 23), diameter=3, depth=8, id=\"cap\")\ndescribe(pin, title=\"{}\", note=\"{}\")\n",
            LEVER[0], LEVER[1]
        );
        let after = machined(&inner);
        let before = machined("").replace("groove = pocket", &format!("{inner}groove = pocket"));
        assert_ne!(before, machined(""));
        let clicks = [
            // The middle and the rim of the round hole.
            ([20.0, 20.0, 10.0], vec![CABLE[0]]),
            ([20.0, 22.0, 10.0], vec![CABLE[0]]),
            // Top edges of the groove and of the window.
            ([56.0, 20.0, 10.0], vec![SLOT[0]]),
            ([56.0, 26.0, 10.0], vec![SLOT[0]]),
            ([16.0, 50.0, 10.0], vec![HOOK[0]]),
            // The hole in the floor of the groove: two described features meet at its rim.
            ([65.0, 23.0, 6.0], vec![LEVER[0]]),
            // The hole nothing is said of and an edge of the lid itself.
            ([90.0, 50.0, 10.0], vec!["bez_popisu"]),
            ([40.0, 0.0, 10.0], vec![]),
        ];
        for source in [after, before] {
            let mut app = app(&source);
            let told = clicks.clone().map(|(point, _)| {
                app.selection.clear();
                let kind = click_in_window(&mut app, point);
                (point, kind, shown(&mut app))
            });
            let expected = (clicks.clone()).map(|(point, expected)| (point, Some(Edge), expected));
            assert_eq!(told, expected, "{source}");
        }
    }

    /// The names of the parts selected, and what the window and a connected AI say of the
    /// opening the click went through: its name in the program, title, note and part.
    fn told_through(app: &mut KetchupApp) -> (Vec<String>, serde_json::Value) {
        let snapshot = app.document.current();
        let selected = (app.selected_instance_paths().iter())
            .filter_map(|path| snapshot.occurrence(path.root_occurrence()))
            .map(|part| part.name().to_owned())
            .collect();
        let through = LiveBridge::selected_context(app)["card"]["through"].clone();
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        if let Some(part) = through["part"].as_str() {
            let name = through["title"].as_str().or(through["body"].as_str());
            let line = harness.state().catalog.format(
                "selection-clicked-through",
                &BTreeMap::from([
                    ("name", name.expect("name").to_owned()),
                    ("part", part.to_owned()),
                ]),
            );
            assert!(harness.query_by_label(&line).is_some(), "{line}");
            if let Some(note) = through["note"].as_str() {
                assert!(harness.query_by_label(note).is_some(), "{note}");
            }
        }
        let keys = ["body", "title", "note", "part"];
        let through = (!through.is_null()).then(|| keys.map(|key| through[key].clone()));
        (selected, serde_json::json!(through))
    }

    /// Review run 1931: a click into an opening one sees through met no wall of it, so it told
    /// nothing, or only the part behind.
    #[test]
    fn a_click_through_an_open_slot_names_it() {
        let lid = format!(
            "lid = box(\"kryt\", (100, 60, 2))\ndescribe(lid, title=\"{LID}\")\nslot = box(\"strbina\", (40, 30, 10), at=(30, 15, -4), tool=True)\ndescribe(slot, title=\"{}\", note=\"{}\")\nsubtract(lid, slot)\n",
            SLOT[0], SLOT[1]
        );
        let behind = "box(\"krabica\", (300, 260, 10), at=(-100, -100, -38))\n";
        let mouth = [50.0, 30.0, 2.0];
        for has_behind in [false, true] {
            let mut app = app(&format!("{lid}{}", if has_behind { behind } else { "" }));
            for folded in [false, true] {
                app.window.panes.dock_collapsed = folded;
                app.selection.clear();
                click_in_window(&mut app, mouth);
                let rect = app.viewport_rect().expect("viewport");
                let at = |[x, y, z]: [f64; 3]| app.project(Vec3::new(x, y, z), rect);
                let across = at([30.0, 30.0, 2.0]).distance(at([70.0, 30.0, 2.0]));
                let along = at([50.0, 15.0, 2.0]).distance(at([50.0, 45.0, 2.0]));
                assert!(across > 40.0 && along > 40.0, "{across} by {along} px");
                let hits = (app.pick_result_at_screen(at(mouth), rect, 0.0).into_iter())
                    .flat_map(|pick| pick.overlapping)
                    .map(|hit| {
                        app.object_name(&PickedObject::Occurrence(hit.reference.instance_path))
                    })
                    .collect::<BTreeSet<_>>();
                assert!(!hits.contains("kryt"), "{hits:?}");
                let (selected, through) = told_through(&mut app);
                if has_behind {
                    assert_eq!(selected, ["krabica"]);
                    assert_eq!(
                        through,
                        serde_json::json!(["strbina", SLOT[0], SLOT[1], LID])
                    );
                } else {
                    assert_eq!(selected, ["kryt"]);
                    assert!(through.is_null(), "{through}");
                    assert_eq!(shown(&mut app), [SLOT[0]]);
                }
            }
        }
    }

    /// Review run 1935: a slot that runs out at the edge of the part has no closed rim. One with
    /// a smaller one in its end, a plain corner and what is beyond the edge are told apart.
    #[test]
    fn a_click_through_a_slot_open_at_the_edge_names_it() {
        let lid = format!(
            r#"
lid = box("kryt", (100, 60, 2))
describe(lid, title="{LID}")
slot = box("strbina", (40, 40, 10), at=(30, -10, -4), tool=True)
describe(slot, title="{}", note="{}")
subtract(lid, slot)
cable = box("otvor", (20, 30, 10), at=(40, 20, -4), tool=True)
describe(cable, title="{}", note="{}")
subtract(lid, cable)
"#,
            SLOT[0], SLOT[1], CABLE[0], CABLE[1]
        );
        let behind = "box(\"krabica\", (300, 260, 10), at=(-100, -100, -38))\n";
        for has_behind in [false, true] {
            let mut app = app(&format!("{lid}{}", if has_behind { behind } else { "" }));
            for (point, expected) in [
                ([50.0, 14.0, 2.0], Some(("strbina", SLOT))),
                ([34.0, 5.0, 2.0], Some(("strbina", SLOT))),
                ([50.0, 40.0, 2.0], Some(("otvor", CABLE))),
                // Beyond the edge the slot runs out at, and beside a plain edge.
                ([50.0, -8.0, 2.0], None),
                ([15.0, -8.0, 2.0], None),
                ([-8.0, 30.0, 2.0], None),
            ] {
                app.selection.clear();
                click_in_window(&mut app, point);
                let rect = app.viewport_rect().expect("viewport");
                let at = app.project(Vec3::new(point[0], point[1], point[2]), rect);
                let hits = (app.pick_result_at_screen(at, rect, 0.0).into_iter())
                    .flat_map(|pick| pick.overlapping)
                    .map(|hit| {
                        app.object_name(&PickedObject::Occurrence(hit.reference.instance_path))
                    })
                    .collect::<BTreeSet<_>>();
                assert!(!hits.contains("kryt"), "{point:?}: {hits:?}");
                let (selected, through) = told_through(&mut app);
                let when = format!("behind {has_behind}: {point:?}: {selected:?} {through}");
                match (has_behind, expected) {
                    (true, Some((body, [title, note]))) => {
                        assert_eq!(selected, ["krabica"], "{when}");
                        assert_eq!(
                            through,
                            serde_json::json!([body, title, note, LID]),
                            "{when}"
                        );
                    }
                    (true, None) => {
                        assert_eq!(selected, ["krabica"], "{when}");
                        assert!(through.is_null(), "{when}");
                    }
                    (false, Some((_, [title, _]))) => {
                        assert_eq!(selected, ["kryt"], "{when}");
                        assert_eq!(shown(&mut app), [title], "{when}");
                    }
                    (false, None) => assert!(selected.is_empty(), "{when}"),
                }
            }
        }
    }

    /// Round and square, in the floor of a pocket and in a group, also once an edit detached the
    /// program; the floor of the pocket and the lid itself are seen through nothing.
    #[test]
    fn a_click_through_any_opening_names_the_one_the_view_goes_through() {
        let source = format!(
            r#"
lid = box("kryt", (200, 100, 4))
describe(hole(lid, "z+", at=(30, 50), diameter=34, depth=4, through=True, id="otvor"), title="{}", note="{}")
describe(cut(lid, profile=[["s", (60, 30), (100, 30)], ["e", (100, 30), (100, 70)], ["n", (100, 70), (60, 70)], ["w", (60, 70), (60, 30)]], name="okno", through=True), title="{}", note="{}")
describe(pocket(lid, "z+", rect=(115, 10, 190, 90), depth=2, id="drazka"), title="{}", note="{}")
subtract(lid, box("bez_popisu", (40, 40, 20), at=(135, 30, -8), tool=True))
base = box("krabica", (500, 400, 10), at=(-150, -150, -40))
box("plain", (20, 30, 5), at=(-140, 150, -30))
"#,
            CABLE[0], CABLE[1], HOOK[0], HOOK[1], SLOT[0], SLOT[1]
        );
        let null = serde_json::Value::Null;
        for grouped in [false, true] {
            let group = if grouped {
                "group(\"celok\", [lid, base])\n"
            } else {
                ""
            };
            let mut app = app(&format!("{source}{group}"));
            for when in ["owned by the program", "detached"] {
                if when == "detached" {
                    scale(&mut app, "plain");
                    assert!(app.document.current_rule_program().is_none());
                    evaluate_exact(&mut app);
                }
                for (point, expected) in [
                    (
                        [30.0, 50.0, 4.0],
                        serde_json::json!(["otvor", CABLE[0], CABLE[1], "kryt"]),
                    ),
                    (
                        [80.0, 50.0, 4.0],
                        serde_json::json!(["okno", HOOK[0], HOOK[1], "kryt"]),
                    ),
                    // Inside the rim of the pocket too; the opening in its floor is the smaller.
                    (
                        [155.0, 50.0, 2.0],
                        serde_json::json!(["bez_popisu", null, null, "kryt"]),
                    ),
                    ([125.0, 20.0, 2.0], null.clone()),
                    ([107.0, 80.0, 4.0], null.clone()),
                ] {
                    app.selection.clear();
                    click_in_window(&mut app, point);
                    let (_, through) = told_through(&mut app);
                    assert_eq!(through, expected, "{when}, grouped {grouped}: {point:?}");
                    if grouped {
                        assert!(app.selection.single_group().is_some(), "{when}: {point:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_click_through_a_window_made_by_hand_tells_the_window() {
        let mut app = KetchupApp::new();
        let block = crate::drawn_shape::tests::blocks(&mut app, &[Transform::identity()])[0];
        evaluate_exact(&mut app);
        sink(&mut app, [30.0, 15.0], [70.0, 45.0], "-60");
        assert!(app.document.current_rule_program().is_none());
        // From above, for the block is as deep as the window is wide.
        app.camera.pitch = 0.0;
        app.selection.clear();
        click_in_window(&mut app, [50.0, 30.0, 40.0]);
        assert_eq!(
            app.selected_instance_paths(),
            BTreeSet::from([InstancePath::root(block)])
        );
        assert_cut_told(
            &mut app,
            "cut",
            "feature-kind-cut",
            ["", ""],
            "seen through",
        );
        // Beside the block there is still nothing.
        click_in_window(&mut app, [-30.0, 30.0, 40.0]);
        assert!(app.selected_instance_paths().is_empty());
    }

    #[test]
    fn an_edge_between_two_flat_bodies_names_neither() {
        let mut app = app(PROGRAM);
        let lever = face(&app, [90.0, 15.0, 24.0], [1.0, 0.0, 0.0]);
        let hook = face(&app, [92.0, 15.0, 23.0], [0.0, 0.0, 1.0]);
        let end = face(&app, [94.0, 15.0, 20.5], [1.0, 0.0, 0.0]);
        for (sides, expected) in [([&lever, &hook], vec![]), ([&hook, &end], vec![HOOK[0]])] {
            let sides = sides.map(|side| side.ordinal);
            let snapshot = app.document.current();
            let part = snapshot.scene_query().into_iter().next().expect("part");
            let package = (app.exact.topology_results)
                .get_render(&snapshot, part.definition_id)
                .expect("exact solid");
            let edge = (package.edge_evidence().iter())
                .find(|edge| {
                    let beside = &edge.adjacent_face_ordinals;
                    sides.iter().all(|side| beside.contains(side))
                })
                .expect("edge")
                .edge_ordinal;
            assert!(app.select_topological_locator(TopologicalPickLocator {
                kind: ketchup_model::topology::TopologicalElementKind::Edge,
                ordinal: edge,
                ..hook.clone()
            }));
            assert_eq!(shown(&mut app), expected);
        }
    }

    /// A rounded or bevelled mouth is told like the sharp one it replaced.
    #[test]
    fn a_click_on_a_finished_mouth_names_what_the_sharp_one_did() {
        let source = format!(
            r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="{LID}")
recess = box("vyrez", (50, 20, 10), at=(5, 15, 6), tool=True)
describe(recess, title="{}", note="{}")
subtract(lid, recess, name="vyrez")
slot = box("strbina", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(slot, title="{}", note="{}")
subtract(lid, slot, name="strbina")
bare = box("bez_popisu", (6, 6, 20), at=(60, 45, -5), tool=True)
subtract(lid, bare, name="bez_popisu")
lever = box("packa", (20, 10, 15), at=(70, 10, 10))
describe(lever, title="{}", note="{}")
hook = box("zubok", (4, 10, 5), at=(90, 10, 18))
describe(hook, title="{}", note="{}")
union(lever, hook, name="zubok")
INNER
union(lid, lever, name="packa")
"#,
            CABLE[0], CABLE[1], SLOT[0], SLOT[1], LEVER[0], LEVER[1], HOOK[0], HOOK[1]
        );
        for finish in ["fillet", "chamfer"] {
            let size = if finish == "fillet" {
                "radius=1"
            } else {
                "distance=1"
            };
            let inner = format!("{finish}(lever, edges=[[\"x+#2\", \"zubok.z+\"]], {size})");
            let edges = [
                // The mouth of the recess, that of the slot in the bottom and in the floor of
                // the recess, that of the cut nothing is said of and the root of the lever.
                (
                    r#"["z+", "vyrez.y-"]"#,
                    [6.0, 13.9, 8.9],
                    [54.0, 15.1, 10.0],
                    vec![CABLE[0]],
                ),
                (
                    r#"["z-", "strbina.y-"]"#,
                    [11.0, 18.9, 0.0],
                    [39.0, 20.1, 1.1],
                    vec![SLOT[0]],
                ),
                (
                    r#"["vyrez.z-", "strbina.y+"]"#,
                    [11.0, 25.9, 4.9],
                    [39.0, 27.1, 6.0],
                    vec![],
                ),
                (
                    r#"["z+", "bez_popisu.y-"]"#,
                    [60.0, 43.9, 8.9],
                    [66.0, 45.1, 10.0],
                    vec!["bez_popisu"],
                ),
                (
                    r#"["z+", "packa.x-"]"#,
                    [68.9, 11.0, 9.9],
                    [70.1, 19.0, 11.1],
                    vec![LEVER[0]],
                ),
                // Made on the lever before it was joined: inside it two described bodies meet.
                (
                    inner.as_str(),
                    [88.9, 11.0, 21.9],
                    [91.1, 19.0, 24.1],
                    vec![LEVER[0]],
                ),
            ];
            let told = edges.clone().map(|(edge, min, max, _)| {
                let source = if edge == inner {
                    source.replace("INNER", &inner)
                } else {
                    source.replace("INNER", "")
                        + &format!("{finish}(lid, edges=[{edge}], {size})\n")
                };
                let mut app = app(&source);
                let snapshot = app.document.current();
                let part = snapshot.scene_query().into_iter().next().expect("lid");
                let package = (app.exact.topology_results)
                    .get_render(&snapshot, part.definition_id)
                    .expect("exact solid");
                let slanted = (package.face_evidence().iter())
                    .filter(|face| face.unit_normal.iter().all(|along| along.abs() < 0.99))
                    .map(|face| face.face_ordinal)
                    .collect::<Vec<_>>();
                let mut faces = faces_within(&app, min, max);
                faces.retain(|face| slanted.contains(&face.ordinal));
                assert_eq!(faces.len(), 1, "{finish} {edge}");
                assert!(app.select_topological_locator(faces.remove(0)), "{edge}");
                (edge, shown(&mut app))
            });
            let expected = edges.map(|(edge, _, _, expected)| (edge, expected));
            assert_eq!(told, expected, "{finish}");
        }
    }

    #[test]
    fn a_click_on_the_finished_mouth_of_a_cut_names_it() {
        for finish in ["fillet", "chamfer"] {
            let size = if finish == "fillet" {
                "radius=1"
            } else {
                "distance=1"
            };
            let mut app = app(&machined(&format!(
                "{finish}(lid, edges=[[\"z+\", \"okno.s\"]], {size})\n"
            )));
            let mut faces = faces_within(&app, [11.0, 38.9, 8.9], [29.0, 39.99, 9.99]);
            assert_eq!(faces.len(), 1, "{finish}");
            assert!(app.select_topological_locator(faces.remove(0)), "{finish}");
            assert_eq!(shown(&mut app), [HOOK[0]], "{finish}");
        }
    }

    /// What the library mills and joins is told like the rest, also under a name with a `+`,
    /// which the kernel puts between the names of faces that became one.
    #[test]
    fn a_click_in_a_feature_made_by_a_library_helper_names_it() {
        for finish in ["", "fillet(lid, edges=[(\"x-\", \"y-\")], radius=3)\n"] {
            let mut app = app(&format!(
                r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="{LID}")
pocket_shape(lid, "z+", [(40, 20), (50, 20), (50, 30), (40, 30)], 4, title="{}", note="{}")
countersunk_hole(lid, "z+", (80, 30), 4, 6, 8, title="{}", note="{}")
boss(lid, "x+", [(20, 2), (30, 2), (30, 8), (20, 8)], 8, name="A+B", title="{}", note="{}")
describe(groove(lid, "z+", along="y", width=4, depth=3, offset=10, margin=5), title="{}", note="{}")
{finish}"#,
                SLOT[0], SLOT[1], CABLE[0], CABLE[1], LEVER[0], LEVER[1], HOOK[0], HOOK[1]
            ));
            for (min, max, count, expected) in [
                ([39.9, 19.9, 5.0], [50.1, 30.1, 9.5], 5, SLOT[0]),
                ([75.9, 25.9, 3.0], [84.1, 34.1, 9.9], 3, CABLE[0]),
                ([100.1, 19.9, 1.9], [108.1, 30.1, 8.1], 5, LEVER[0]),
                ([9.9, 4.9, 6.0], [14.1, 55.1, 9.5], 5, HOOK[0]),
            ] {
                let faces = faces_within(&app, min, max);
                assert!(faces.len() >= count, "{expected}: {}", faces.len());
                for face in faces {
                    assert!(app.select_topological_locator(face), "{expected}");
                    assert_eq!(shown(&mut app), [expected], "{finish}");
                }
            }
        }
    }

    /// Every face of the part called "kryt".
    fn all_faces(app: &KetchupApp) -> Vec<TopologicalPickLocator> {
        faces_within(app, [-1000.0; 3], [1000.0; 3])
    }

    /// Review run 1909: the shank of a described bolt was told as a body joined to it nothing is
    /// said of.
    #[test]
    fn a_click_on_any_face_of_a_bought_part_tells_the_part_alone() {
        for (made, count) in [
            ("bolt(\"kryt\", \"M8\", 40)", 10),
            ("bolt(\"kryt\", \"M8\", 40, norm=\"ISO 4762\")", 12),
            ("nut(\"kryt\", \"M8\")", 9),
            ("washer(\"kryt\", \"M8\")", 4),
            ("bearing_envelope(\"kryt\", \"6204\")", 4),
            ("ball_screw_nut(\"kryt\", \"R16-5T3-FSI\")", 14),
            (
                "stepper_motor(\"kryt\", \"17HS19-2004S1\", mount_drill_depth=7.5)",
                18,
            ),
            (
                "linear_carriage(\"kryt\", \"MGN12H\", mount_drill_depth=7)",
                18,
            ),
        ] {
            let mut app = app(&format!(
                "describe({made}, title=\"{LID}\", note=\"Drží kryt.\")\n\
                 box(\"plain\", (20, 30, 40), at=(200, 0, 0))\n"
            ));
            for when in ["owned by the program", "detached"] {
                if when == "detached" {
                    scale(&mut app, "plain");
                    assert!(app.document.current_rule_program().is_none());
                    evaluate_exact(&mut app);
                }
                let faces = all_faces(&app);
                assert!(faces.len() >= count, "{made}: {}", faces.len());
                for face in faces {
                    assert!(app.select_topological_locator(face), "{made}");
                    let card = LiveBridge::selected_context(&app)["card"].clone();
                    assert!(card["feature"].is_null(), "{made} {when}: {card}");
                    assert_eq!(card["title"], LID, "{made} {when}");
                }
                assert_eq!(shown(&mut app), Vec::<&str>::new(), "{made} {when}");
            }
        }
    }

    /// Review run 1923: the end a described part was cut off at was told as a removed body
    /// nothing is said of. A hole drilled before stays told, and so does a trim that is described.
    #[test]
    fn a_click_on_a_trimmed_or_split_end_tells_the_part_alone() {
        let made = |name: &str, more: &str| {
            format!(
                "p = box(\"{name}\", (100, 60, 40))\n\
                 describe(p, title=\"{LID}\", note=\"Drží kryt.\")\n\
                 hole(p, \"z+\", at=(50, 30), diameter=8, depth=25, id=\"vyrez\")\n{more}"
            )
        };
        let described = format!(
            "trim(p, (0, 0, 30), (0, 0, 1), name=\"skos\")\n\
             describe(struct(part=\"kryt\", id=\"skos\"), title=\"{}\", note=\"{}\")\n",
            SLOT[0], SLOT[1]
        );
        let top = ([-0.1, -0.1, 29.9], [100.1, 60.1, 30.1]);
        let middle = ([49.9, -0.1, -0.1], [50.1, 60.1, 40.1]);
        let split = "split(p, (50, 0, 0), (1, 0, 0), name=";
        for (source, (min, max), expected) in [
            (
                made("kryt", "trim(p, (0, 0, 30), (0, 0, 1))\n"),
                top,
                vec![],
            ),
            (made("kryt", &described), top, vec![SLOT[0]]),
            (
                made("kryt", &format!("{split}\"druha\")\n")),
                middle,
                vec![],
            ),
            (made("prva", &format!("{split}\"kryt\")\n")), middle, vec![]),
        ] {
            let mut app = app(&source);
            let ends = faces_within(&app, min, max);
            assert_eq!(ends.len(), 1, "{source}");
            for end in ends {
                assert!(app.select_topological_locator(end), "{source}");
                let card = LiveBridge::selected_context(&app)["card"].clone();
                assert_eq!(card["feature"].is_null(), expected.is_empty(), "{card}");
                assert_eq!(shown(&mut app), expected, "{source}");
                assert_eq!(card["title"], LID, "{source}");
            }
            // The floor of the hole, or of what the split left of it.
            let floor = faces_within(&app, [45.0, 25.0, 14.9], [55.0, 35.0, 15.1]);
            assert_eq!(floor.len(), 1, "{source}");
            for face in floor {
                assert!(app.select_topological_locator(face), "{source}");
                assert_eq!(shown(&mut app), ["vyrez"], "{source}");
            }
        }
    }

    #[test]
    fn what_a_program_cuts_into_a_bought_part_is_told() {
        let mut app = app(&format!(
            r#"
screw = bolt("kryt", "M8", 40)
slot = box("strbina", (20, 1.5, 3), at=(-10, -0.75, 3.8), tool=True)
describe(slot, title="{}", note="{}")
subtract(screw, slot)
subtract(screw, box("vyrez", (2, 20, 2), at=(-1, -10, -31), tool=True))
"#,
            SLOT[0], SLOT[1]
        ));
        for (min, max, count, expected) in [
            ([-10.0, -0.8, 3.7], [10.0, 0.8, 5.2], 3, vec![SLOT[0]]),
            ([-1.1, -4.0, -31.1], [1.1, 4.0, -28.9], 4, vec!["vyrez"]),
            // The tip of the shank.
            ([-1.0, -1.0, -40.1], [1.0, 1.0, -39.9], 1, vec![]),
        ] {
            let faces = faces_within(&app, min, max);
            assert!(faces.len() >= count, "{expected:?}: {}", faces.len());
            for face in faces {
                assert!(app.select_topological_locator(face), "{expected:?}");
                assert_eq!(shown(&mut app), expected);
            }
        }
    }

    /// The bore of the nut is no cut made by hand, though the nut was drilled by hand since.
    #[test]
    fn a_bought_part_drilled_by_hand_tells_the_drilled_hole_alone() {
        let mut app = app(&format!(
            "describe(nut(\"kryt\", \"M20\"), title=\"{LID}\")\n"
        ));
        let before = all_faces(&app).len();
        let top = faces_within(&app, [-20.0, -20.0, 10.0], [20.0, 20.0, 30.0]);
        assert_eq!(top.len(), 1, "the top of the nut");
        let snapshot = app.document.current();
        let part = snapshot.scene_query().into_iter().next().expect("nut");
        let height = (app.exact.topology_results)
            .get_render(&snapshot, part.definition_id)
            .expect("exact solid")
            .vertices()
            .iter()
            .map(|vertex| vertex.position_mm[2])
            .fold(0.0, f64::max);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let click = app.project(Vec3::new(0.0, 13.5, height), rect);
        app.dispatch_command(AppCommand::Hole);
        app.value_box.input = "2".to_owned();
        assert!(app.drill_hole_at_screen(click, rect), "{}", app.digest);
        app.finish_window_edit();
        app.cancel_or_deselect(false);
        evaluate_exact(&mut app);
        assert!(app.document.current_rule_program().is_none());
        let faces = all_faces(&app);
        assert!(faces.len() > before);
        let mut told = Vec::new();
        for face in faces {
            assert!(app.select_topological_locator(face));
            let feature = LiveBridge::selected_context(&app)["card"]["feature"].clone();
            if !feature.is_null() {
                told.push(feature["kind"].clone());
            }
        }
        assert_eq!(told, ["through_hole"]);
    }

    /// The holes a joint drills into both of its parts; the part clicked is the one called "kryt".
    #[test]
    fn a_click_in_a_hole_of_a_dowel_or_a_hinge_names_it() {
        for (side, other) in [("kryt", "b"), ("a", "kryt")] {
            let dowelled = format!(
                r#"
a = board("{side}", (18, 300, 600))
b = board("{other}", (400, 300, 18), at=(18, 0, 0))
dowels(a, b, dowel="8x30", margin=50, title="{}", note="{}")
"#,
                SLOT[0], SLOT[1]
            );
            let hinged = format!(
                r#"
s = board("{side}", (18, 350, 600))
d = board("{other}", (560, 18, 560), at=(20, 0, 20))
hinge(d, s, count=2, margin=100, title="{}", note="{}", plate_title="{}", plate_note="{}")
"#,
                CABLE[0], CABLE[1], LEVER[0], LEVER[1]
            );
            // Two dowels, two cups or two plates of two holes, each with a wall and a floor.
            let (dowelled_size, hinge_size, hinge_hole, hinge_faces) = if side == "kryt" {
                ([18.0, 300.0, 600.0], [18.0, 350.0, 600.0], LEVER[0], 8)
            } else {
                ([400.0, 300.0, 18.0], [560.0, 18.0, 560.0], CABLE[0], 4)
            };
            for (source, size, expected, count) in [
                (dowelled, dowelled_size, SLOT[0], 4),
                (hinged, hinge_size, hinge_hole, hinge_faces),
            ] {
                let mut app = app(&source);
                // A face whose centre lies inside the board is one of a hole.
                let faces = faces_within(&app, [0.1; 3], size.map(|side| side - 0.1));
                assert!(faces.len() >= count, "{expected}: {}", faces.len());
                for face in faces {
                    assert!(app.select_topological_locator(face), "{expected}");
                    assert_eq!(shown(&mut app), [expected], "{source}");
                }
            }
        }
    }

    /// Review run 1915: the examples people open first said nothing of their openings, and the
    /// table nothing of its parts. That every part and opening of the small examples is
    /// described is checked on their models, in ketchup-program.
    #[test]
    fn a_click_in_the_cabinet_or_the_table_example_says_what_it_is_for() {
        let cabinet = include_str!("../../../../examples/programs/cabinet.star");
        let table = include_str!("../../../../examples/programs/table.star");
        // A face whose centre lies inside the board is one of a hole or a groove.
        let near = |at: [f64; 3]| (at.map(|x| x - 0.1), at.map(|x| x + 0.1));
        let inside = |size: [f64; 3]| ([0.1; 3], size.map(|side| side - 0.1));
        for (source, clicks) in [
            (
                cabinet,
                vec![
                    ("carcass/left", near([0.0, 175.0, 360.0]), None),
                    (
                        "carcass/left",
                        near([10.0, 338.0, 360.0]),
                        Some("Back panel groove"),
                    ),
                    (
                        "carcass/left",
                        near([8.0, 37.0, 114.0]),
                        Some("Shelf pin hole"),
                    ),
                    (
                        "carcass/bottom",
                        ([0.1, 1.0, 1.0], [60.0, 330.0, 17.0]),
                        Some("Dowel hole"),
                    ),
                ],
            ),
            (
                table,
                vec![
                    ("table/top", near([600.0, 350.0, 25.0]), None),
                    (
                        "table/top",
                        inside([1200.0, 700.0, 25.0]),
                        Some("Dowel hole"),
                    ),
                    ("table/leg-front-left", near([0.0, 35.0, 360.0]), None),
                    (
                        "table/leg-front-left",
                        inside([70.0, 70.0, 720.0]),
                        Some("Dowel hole"),
                    ),
                ],
            ),
        ] {
            let mut app = app(source);
            for (part, (min, max), feature) in clicks {
                let snapshot = app.document.current();
                let scene = snapshot.scene_query();
                let clicked = (scene.iter())
                    .find(|item| {
                        ketchup_application::rule_program_part_name(&snapshot, &item.instance_path)
                            .as_deref()
                            == Some(part)
                    })
                    .expect(part);
                let package = (app.exact.topology_results)
                    .get_render(&snapshot, clicked.definition_id)
                    .expect("exact solid");
                let face = (package.face_evidence().iter())
                    .find(|face| {
                        (0..3).all(|axis| (min[axis]..=max[axis]).contains(&face.centroid_mm[axis]))
                    })
                    .unwrap_or_else(|| panic!("no such face: {part} {feature:?}"));
                let locator = TopologicalPickLocator {
                    instance_path: clicked.instance_path.clone(),
                    producer_feature_id: package.producer_feature_id(),
                    kind: ketchup_model::topology::TopologicalElementKind::Face,
                    ordinal: face.face_ordinal,
                };
                assert!(app.select_topological_locator(locator), "{part}");
                let card = LiveBridge::selected_context(&app)["card"].clone();
                assert!(card["title"].is_string(), "{part}: {card}");
                assert_eq!(card["feature"]["title"].as_str(), feature, "{part}: {card}");
                let mut notes = vec![card["notes"][0].as_str().expect("what the part is for")];
                if feature.is_some() {
                    let note = card["feature"]["note"].as_str();
                    notes.push(note.expect("what the feature is for"));
                }
                let mut harness = Harness::builder()
                    .with_size(Vec2::new(1600.0, 1000.0))
                    .build_state(
                        |context, app: &mut &mut KetchupApp| app.ui(context),
                        &mut app,
                    );
                harness.run_steps(3);
                for note in notes {
                    assert!(harness.query_by_label(note).is_some(), "{part}: {note}");
                }
                for key in ["part-not-described", "feature-not-described"] {
                    let line = harness.state().catalog.text(key);
                    assert!(harness.query_by_label(&line).is_none(), "{part}: {card}");
                }
            }
        }
    }

    #[test]
    fn described_machining_stays_told_when_an_edit_detaches_the_program() {
        let mut app = app(&machined("box(\"plain\", (20, 30, 40), at=(200, 0, 0))\n"));
        scale(&mut app, "plain");
        assert!(app.document.current_rule_program().is_none());
        evaluate_exact(&mut app);
        assert_machining_told(&mut app, false, "after the edit");
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        evaluate_exact(&mut opened);
        assert_machining_told(&mut opened, false, "after opening the file");
    }

    /// The window of a lever joined to the lid is told, not the lever. The hole of a body cut out
    /// of the lid is not in the lid, so the floor it would have opened in is that body's.
    #[test]
    fn a_cut_in_a_joined_body_is_told_too() {
        let describe = |part: &str, [title, note]: [&str; 2]| {
            format!("describe({part}, title=\"{title}\", note=\"{note}\")\n")
        };
        for (bodies, finish) in [(true, false), (false, false), (true, true), (false, true)] {
            let told = |part, card| {
                if bodies {
                    describe(part, card)
                } else {
                    String::new()
                }
            };
            let source = [
                "lid = box(\"kryt\", (100, 60, 10))\n",
                "lever = box(\"packa\", (20, 20, 15), at=(70, 10, 10))\n",
                &told("lever", LEVER),
                "window = cut(lever, profile=[[\"s\", (5, 5), (15, 5)], [\"e\", (15, 5), (15, 15)], [\"n\", (15, 15), (5, 15)], [\"w\", (5, 15), (5, 5)]], name=\"okno\", through=True)\n",
                &describe("window", HOOK),
                "union(lid, lever)\n",
                "recess = box(\"vyrez\", (30, 30, 10), at=(10, 20, 4), tool=True)\n",
                &told("recess", SLOT),
                "pin = hole(recess, \"z-\", at=(15, 15), diameter=6, depth=3, id=\"cap\")\n",
                &describe("pin", CABLE),
                "subtract(lid, recess)\n",
                if finish {
                    "fillet(lid, edges=[(\"x-\", \"y-\")], radius=3)\n"
                } else {
                    ""
                },
                "box(\"plain\", (20, 30, 40), at=(200, 0, 0))\n",
            ]
            .concat();
            let mut app = app(&source);
            for when in ["owned by the program", "detached"] {
                if when == "detached" {
                    scale(&mut app, "plain");
                    assert!(app.document.current_rule_program().is_none());
                    evaluate_exact(&mut app);
                }
                let body = |title, name| vec![if bodies { title } else { name }];
                for (min, max, count, expected) in [
                    ([74.9, 14.9, 11.0], [85.1, 25.1, 24.0], 4, vec![HOOK[0]]),
                    (
                        [69.9, 15.0, 11.0],
                        [70.1, 25.0, 24.0],
                        1,
                        body(LEVER[0], "packa"),
                    ),
                    // The floor and a wall of the recess.
                    (
                        [20.0, 30.0, 3.9],
                        [30.0, 40.0, 7.1],
                        1,
                        body(SLOT[0], "vyrez"),
                    ),
                    (
                        [9.9, 30.0, 5.0],
                        [10.1, 40.0, 9.0],
                        1,
                        body(SLOT[0], "vyrez"),
                    ),
                    ([1.0, 60.0, 1.0], [99.0, 60.0, 9.0], 1, vec![]),
                ] {
                    let faces = faces_within(&app, min, max);
                    assert!(faces.len() >= count, "{when}: {min:?}: {}", faces.len());
                    for face in faces {
                        assert!(app.select_topological_locator(face), "{when}: {min:?}");
                        assert_eq!(shown(&mut app), expected, "{when}: {min:?}\n{source}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_click_in_a_group_names_the_feature_too() {
        let mut app = app(&format!(
            "{PROGRAM}base = box(\"krabica\", (100, 60, 30), at=(0, 0, -30))\ngroup(\"celok\", [lid, base])\n"
        ));
        let snapshot = app.document.current();
        let lid = (snapshot.scene_query().into_iter())
            .find(|part| {
                ketchup_application::rule_program_part_name(&snapshot, &part.instance_path)
                    .as_deref()
                    == Some("kryt")
            })
            .expect("lid");
        let locator = face_of(&app, &lid, [50.0, 44.0, 5.0], [1.0, 0.0, 0.0]);
        let picked = app.bind_topological_selection(&locator).expect("face");
        let target = SelectionId {
            definition_id: lid.definition_id,
            instance_path: lid.instance_path.clone(),
            element: ElementId::TopologicalFace(locator.ordinal),
        };
        app.select_clicked(Some(target), Some(picked), false);
        assert!(app.selection.single_group().is_some());
        assert_eq!(shown(&mut app), [CABLE[0]]);
    }

    #[test]
    fn describing_a_cut_later_keeps_the_ids_of_the_part_and_its_features() {
        // A hole through the part has no depth to edit, so any other change rebuilds it.
        let described =
            format!("{PROGRAM}hole(lid, \"z+\", at=(5, 5), diameter=3, depth=10, through=True)\n");
        let bare = described
            .lines()
            .filter(|line| !line.starts_with("describe("))
            .collect::<Vec<_>>()
            .join("\n");
        let mut app = app(&bare);
        let ids = |app: &KetchupApp| {
            let snapshot = app.document.current();
            let part = snapshot.occurrences().next().expect("part");
            let definition = snapshot
                .definition(part.definition_id())
                .expect("definition");
            (
                part.id(),
                definition.id(),
                definition.feature_ids().to_vec(),
            )
        };
        let before = ids(&app);
        let mut source = (app.document.current_rule_program().expect("program")).clone();
        source.source = described;
        app.apply_program_source(source, true).expect("described");
        assert_eq!(ids(&app), before);
        evaluate_exact(&mut app);
        let locator = face(&app, [25.0, 20.0, 5.0], [0.0, 1.0, 0.0]);
        assert!(app.select_topological_locator(locator));
        assert_eq!(shown(&mut app), [SLOT[0]]);
    }

    /// Scales the part named `name` by hand, which no program can write.
    fn scale(app: &mut KetchupApp, name: &str) {
        let snapshot = app.document.current();
        let part = (snapshot.occurrences()).find(|part| part.name() == name);
        let part = part.expect("part to scale");
        let (id, transform) = (part.id(), part.transform());
        let twice = Transform::from_matrix([
            2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .expect("scale");
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id,
                transform: transform.compose(twice),
            },
        ]))
        .expect("scaled");
    }

    /// Clicks a wall of the slot, the top of the lever, its tooth and the lid itself.
    fn assert_told(app: &mut KetchupApp, when: &str) {
        let snapshot = app.document.current();
        let lid = (snapshot.scene_query().into_iter())
            .find(|part| {
                (snapshot.occurrence(part.instance_path.root_occurrence()))
                    .is_some_and(|root| root.name() == "kryt")
            })
            .expect("lid");
        for (point, normal, expected) in [
            ([25.0, 20.0, 5.0], [0.0, 1.0, 0.0], vec![SLOT[0]]),
            ([80.0, 15.0, 25.0], [0.0, 0.0, 1.0], vec![LEVER[0]]),
            ([94.0, 15.0, 20.5], [1.0, 0.0, 0.0], vec![HOOK[0]]),
            ([50.0, 60.0, 5.0], [0.0, 1.0, 0.0], vec![]),
        ] {
            let locator = face_of(app, &lid, point, normal);
            assert!(app.select_topological_locator(locator), "{when}: {point:?}");
            assert_eq!(shown(app), expected, "{when}: {point:?}");
        }
    }

    #[test]
    fn the_features_stay_told_when_an_edit_of_another_part_detaches_the_program() {
        let mut app = app(&format!(
            "{PROGRAM}box(\"plain\", (20, 30, 40), at=(200, 0, 0))\n"
        ));
        assert_told(&mut app, "owned by the program");
        scale(&mut app, "plain");
        assert!(app.document.current_rule_program().is_none());
        evaluate_exact(&mut app);
        assert_told(&mut app, "after the edit");
        // More edits than Undo steps back over: the program is out of the history.
        for _ in 0..=ketchup_model::tolerance::limits::UNDO_REVISIONS {
            scale(&mut app, "plain");
        }
        assert!(app.document.detached_rule_program().is_none());
        evaluate_exact(&mut app);
        assert_told(&mut app, "after many edits");

        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        evaluate_exact(&mut opened);
        assert_told(&mut opened, "after opening the file");
    }

    /// The slot stays told in a lid drilled by hand; the hole is told as a hole and takes over no
    /// description, though the sloping cut has walls of its own on no surface the program names.
    #[test]
    fn a_hole_drilled_by_hand_takes_over_no_feature_and_takes_none_away() {
        let mut app = app(&format!(
            r#"
lid = box("kryt", (100, 60, 10))
slot = box("strbina", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(slot, title="{}", note="{}")
subtract(lid, slot)
funnel = loft("lievik", sections=[([(0, 0), (10, 0), (10, 10), (0, 10)], 0), ([(-5, -5), (15, -5), (15, 15), (-5, 15)], 20)], tool=True, at=(70, 25, -5))
describe(funnel, title="{}", note="{}")
subtract(lid, funnel)
box("plain", (20, 30, 40), at=(200, 0, 0))
"#,
            SLOT[0], SLOT[1], CABLE[0], CABLE[1]
        ));
        scale(&mut app, "plain");
        evaluate_exact(&mut app);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let click = app.project(Vec3::new(30.0, 50.0, 10.0), rect);
        app.dispatch_command(AppCommand::Hole);
        app.value_box.input = "6".to_owned();
        assert!(app.drill_hole_at_screen(click, rect), "{}", app.digest);
        app.finish_window_edit();
        assert_eq!(app.digest, app.catalog.text("digest-hole-created"));
        app.cancel_or_deselect(false);
        evaluate_exact(&mut app);

        let slot = face(&app, [25.0, 20.0, 5.0], [0.0, 1.0, 0.0]);
        assert!(app.select_topological_locator(slot));
        assert_eq!(shown(&mut app), [SLOT[0]]);

        let snapshot = app.document.current();
        let lid = snapshot.scene_query().into_iter().next().expect("lid");
        let package = (app.exact.topology_results)
            .get_render(&snapshot, lid.definition_id)
            .expect("exact solid");
        let producer_feature_id = package.producer_feature_id();
        let walls = (package.face_evidence().iter())
            .filter(|face| {
                let [x, y, z] = face.centroid_mm;
                (x - 30.0).abs() < 4.0 && (y - 50.0).abs() < 4.0 && (1.0..9.0).contains(&z)
            })
            .map(|face| face.face_ordinal)
            .collect::<Vec<_>>();
        assert!(!walls.is_empty(), "the wall of the drilled hole");
        for ordinal in walls {
            assert!(app.select_topological_locator(TopologicalPickLocator {
                instance_path: lid.instance_path.clone(),
                producer_feature_id,
                kind: ketchup_model::topology::TopologicalElementKind::Face,
                ordinal,
            }));
            let kind = "feature-kind-through-hole";
            assert_cut_told(&mut app, "through_hole", kind, ["6", ""], "by hand");
        }
    }

    /// What the window and a connected AI say of a cut no program made.
    fn assert_cut_told(app: &mut KetchupApp, kind: &str, key: &str, sizes: [&str; 2], at: &str) {
        let read = LiveBridge::selected_context(app)["card"]["feature"].clone();
        assert_eq!(read["kind"], kind, "{at}: {read}");
        assert_eq!(
            [&read["title"], &read["note"]],
            [&serde_json::Value::Null; 2]
        );
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        let catalog = &harness.state().catalog;
        let [diameter, depth] = sizes.map(str::to_owned);
        let name = catalog.format(
            key,
            &BTreeMap::from([("diameter", diameter), ("depth", depth)]),
        );
        for line in [
            catalog.format(
                "selection-clicked-feature",
                &BTreeMap::from([("name", name)]),
            ),
            catalog.text("cut-not-described"),
        ] {
            assert!(harness.query_by_label(&line).is_some(), "{at}: {line}");
        }
        let program = catalog.text("feature-not-described");
        assert!(harness.query_by_label(&program).is_none(), "{at}");
    }

    /// A block of 100 by 60 by 40 mm with a hole through it, one 12 mm deep and a slot 7 mm deep,
    /// all made in the window from the top.
    fn block_cut_by_hand() -> (KetchupApp, OccurrenceId) {
        let mut app = KetchupApp::new();
        app.window.decimal = crate::length_input::DecimalSeparator::Comma;
        let block = crate::drawn_shape::tests::blocks(&mut app, &[Transform::identity()])[0];
        evaluate_exact(&mut app);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        for (input, x) in [("6", 20.0), ("4,5 12", 40.0)] {
            let click = app.project(Vec3::new(x, 30.0, 40.0), rect);
            app.dispatch_command(AppCommand::Hole);
            app.value_box.input = input.to_owned();
            assert!(app.drill_hole_at_screen(click, rect), "{}", app.digest);
            app.finish_window_edit();
            app.cancel_or_deselect(false);
            evaluate_exact(&mut app);
        }
        sink(&mut app, [60.0, 20.0], [90.0, 26.0], "-7");
        assert!(app.document.current_rule_program().is_none());
        (app, block)
    }

    /// Draws a rectangle on the top of the block and pushes it in.
    fn sink(app: &mut KetchupApp, [left, front]: [f64; 2], [right, back]: [f64; 2], by: &str) {
        let corners = [[left, front], [right, front], [right, back], [left, back]];
        sink_outline(app, sides(&corners), by);
    }

    /// The straight sides between `corners`.
    fn sides(corners: &[[f64; 2]]) -> Vec<ProfileSegment> {
        let next = corners.iter().cycle().skip(1);
        (corners.iter().zip(next))
            .map(|(start, end)| ProfileSegment::Line {
                start_mm: *start,
                end_mm: *end,
            })
            .collect()
    }

    fn sink_outline(app: &mut KetchupApp, outline: Vec<ProfileSegment>, by: &str) {
        let top = Transform::from_translation(0.0, 0.0, 40.0).expect("top");
        assert!(app.create_segment_profile_at(
            top,
            outline,
            true,
            "model-default-box",
            "model-default-profile"
        ));
        push(app, by);
    }

    /// Push/Pull of what is picked.
    fn push(app: &mut KetchupApp, by: &str) {
        app.set_push_pull_distance_input(by);
        assert!(app.start_preview(), "{}", app.digest);
        assert!(app.confirm_preview_and_wait(), "{}", app.digest);
        evaluate_exact(app);
    }

    /// The faces of the block by their centres.
    fn faces(app: &KetchupApp, block: OccurrenceId) -> Vec<([f64; 3], TopologicalPickLocator)> {
        let snapshot = app.document.current();
        let definition = snapshot.occurrence(block).expect("block").definition_id();
        let package = (app.exact.topology_results)
            .get_render(&snapshot, definition)
            .expect("exact solid");
        (package.face_evidence().iter())
            .map(|face| {
                let locator = TopologicalPickLocator {
                    instance_path: InstancePath::root(block),
                    producer_feature_id: package.producer_feature_id(),
                    kind: ketchup_model::topology::TopologicalElementKind::Face,
                    ordinal: face.face_ordinal,
                };
                (face.centroid_mm, locator)
            })
            .collect()
    }

    /// Review run 1896: a click in a hole drilled in the window told only of the part.
    #[test]
    fn a_hole_or_slot_made_by_hand_is_told_by_the_document() {
        let (mut app, block) = block_cut_by_hand();
        let path = InstancePath::root(block);
        let through = ("through_hole", "feature-kind-through-hole", ["6", ""]);
        let blind = ("hole", "feature-kind-hole", ["4,5", "12"]);
        // How deep the slot is, its tool does not tell: it reaches past the face.
        let slot = ("cut", "feature-kind-cut", ["", ""]);
        let mut told = [0; 4];
        for (centre, face) in faces(&app, block) {
            assert!(app.select_topological_locator(face));
            let inside = |[left, right]: [f64; 2]| (left..=right).contains(&centre[0]);
            let of_part = centre[2] < 0.1
                || centre[2] > 39.9
                || [0.0, 100.0]
                    .iter()
                    .any(|side| (centre[0] - side).abs() < 0.1)
                || [0.0, 60.0]
                    .iter()
                    .any(|side| (centre[1] - side).abs() < 0.1);
            let (index, expected) = if of_part {
                (0, None)
            } else if inside([16.0, 24.0]) {
                (1, Some(through))
            } else if inside([37.0, 43.0]) {
                (2, Some(blind))
            } else {
                (3, Some(slot))
            };
            told[index] += 1;
            match expected {
                Some((kind, key, sizes)) => {
                    assert_cut_told(&mut app, kind, key, sizes, &format!("{centre:?}"));
                }
                None => assert!(
                    LiveBridge::selected_context(&app)["card"]["feature"].is_null(),
                    "{centre:?}"
                ),
            }
        }
        assert_eq!(
            told,
            [6, 1, 2, 5],
            "faces of the block, both holes and the slot"
        );

        for (point, (kind, key, sizes)) in [
            ([20.0, 30.0, 40.0], through),
            ([40.0, 30.0, 40.0], blind),
            ([75.0, 20.0, 40.0], slot),
        ] {
            app.selection.clear();
            click_in_window(&mut app, point);
            assert_cut_told(&mut app, kind, key, sizes, &format!("click at {point:?}"));
        }

        // The rims, which the Select tool often takes instead of the wall.
        let snapshot = app.document.current();
        let definition = snapshot.occurrence(block).expect("block").definition_id();
        let package = Arc::clone(
            (app.exact.topology_results.get_render(&snapshot, definition)).expect("exact solid"),
        );
        let mut rims = 0;
        for edge in package.edge_evidence() {
            let sides = &edge.adjacent_face_ordinals;
            let centres = (package.face_evidence().iter())
                .filter(|face| sides.contains(&face.face_ordinal))
                .map(|face| face.centroid_mm)
                .collect::<Vec<_>>();
            let beside_top = centres.iter().any(|centre| centre[2] > 39.9);
            let hole = (centres.iter())
                .find(|[x, y, _]| (16.0..44.0).contains(x) && (28.0..32.0).contains(y));
            let Some([x, ..]) = hole.filter(|_| beside_top) else {
                continue;
            };
            assert!(app.select_topological_locator(TopologicalPickLocator {
                instance_path: path.clone(),
                producer_feature_id: package.producer_feature_id(),
                kind: ketchup_model::topology::TopologicalElementKind::Edge,
                ordinal: edge.edge_ordinal,
            }));
            let (kind, key, sizes) = if *x < 30.0 { through } else { blind };
            assert_cut_told(&mut app, kind, key, sizes, &format!("rim at {x}"));
            rims += 1;
        }
        assert_eq!(rims, 2);

        // Of a stretched part the sizes are no longer those it was drilled with.
        let name = (app
            .document
            .current()
            .occurrence(block)
            .expect("block")
            .name())
        .to_owned();
        scale(&mut app, &name);
        evaluate_exact(&mut app);
        let (_, wall) = (faces(&app, block).into_iter())
            .find(|([x, _, z], _)| (16.0..24.0).contains(x) && (5.0..35.0).contains(z))
            .expect("the wall of the hole");
        assert!(app.select_topological_locator(wall));
        assert_cut_told(&mut app, "cut", "feature-kind-cut", ["", ""], "stretched");
    }

    /// Review run 1898: after a later Push/Pull a hole was told as deep as it was drilled, or not
    /// at all.
    #[test]
    fn a_hole_made_by_hand_is_told_as_deep_as_later_edits_leave_it() {
        const TOP: [f64; 3] = [50.0, 30.0, 40.0];
        const FLOOR: [f64; 3] = [40.0, 30.0, 28.0];
        const BOTTOM: [f64; 3] = [50.0, 30.0, 0.0];
        const SLOT_FRONT: [f64; 3] = [75.0, 20.0, 36.5];
        const SLOT_END: [f64; 3] = [60.0, 23.0, 36.5];
        let lower_top = [50.0, 30.0, 35.0];
        let hole = |depth: &'static str| ("hole", "feature-kind-hole", ["4,5", depth]);
        let through = |diameter| ("through_hole", "feature-kind-through-hole", [diameter, ""]);
        let cut = ("cut", "feature-kind-cut", ["", ""]);
        for (pushes, expected, has_floor) in [
            (vec![(TOP, "-5")], hole("7"), true),
            (vec![(TOP, "10")], hole("22"), true),
            (vec![(TOP, "-5"), (lower_top, "10")], hole("17"), true),
            (vec![(FLOOR, "-3")], hole("15"), true),
            (vec![(FLOOR, "3")], hole("9"), true),
            // The bottom of the block comes above the floor of the hole.
            (vec![(BOTTOM, "-30")], through("4,5"), false),
            // Review run 1901: a slot made wider or narrower was no longer told.
            (vec![(SLOT_FRONT, "-2")], hole("12"), true),
            (vec![(SLOT_FRONT, "2")], hole("12"), true),
            (
                vec![(SLOT_FRONT, "-2"), (SLOT_END, "-3"), (TOP, "-5")],
                hole("7"),
                true,
            ),
        ] {
            let (mut app, block) = block_cut_by_hand();
            for (at, by) in &pushes {
                // The slot draws the centre of the top aside.
                let near = |centre: &[f64; 3]| {
                    let off = |axis: usize| (centre[axis] - at[axis]).abs();
                    off(0) < 2.0 && off(1) < 2.0 && off(2) < 0.1
                };
                let (_, face) = (faces(&app, block).into_iter())
                    .find(|(centre, _)| near(centre))
                    .expect("the face to push");
                assert!(app.select_topological_locator(face));
                push(&mut app, by);
                let snapshot = app.document.current();
                let last = snapshot.features().last().expect("push").kind();
                assert!(matches!(last, FeatureKind::FaceOffset { .. }), "{last:?}");
            }
            let all = faces(&app, block);
            let heights = || all.iter().map(|(centre, _)| centre[2]);
            let ends = [
                heights().fold(f64::INFINITY, f64::min),
                heights().fold(f64::NEG_INFINITY, f64::max),
            ];
            let mut told = [0; 4];
            for (centre, face) in all {
                let at = format!("{pushes:?}: {centre:?}");
                assert!(app.select_topological_locator(face));
                let is_at = |axis: usize, sides: [f64; 2]| {
                    sides.iter().any(|side| (centre[axis] - side).abs() < 0.1)
                };
                let (index, expected) =
                    if is_at(0, [0.0, 100.0]) || is_at(1, [0.0, 60.0]) || is_at(2, ends) {
                        (0, None)
                    } else if (16.0..24.0).contains(&centre[0]) {
                        (1, Some(through("6")))
                    } else if (37.0..43.0).contains(&centre[0]) {
                        (2, Some(expected))
                    } else {
                        (3, Some(cut))
                    };
                told[index] += 1;
                match expected {
                    Some((kind, key, sizes)) => assert_cut_told(&mut app, kind, key, sizes, &at),
                    None => assert!(
                        LiveBridge::selected_context(&app)["card"]["feature"].is_null(),
                        "{at}"
                    ),
                }
            }
            assert_eq!([told[0], told[3]], [6, 5], "{pushes:?}");
            // A pulled face can leave the wall of a hole in it in two pieces.
            assert!(
                told[1] > 0 && told[2] > usize::from(has_floor),
                "{pushes:?}: {told:?}"
            );
        }
    }

    /// Review run 1903: the outside of a box was told as its pocket once the rim was raised by as
    /// much as the walls are thick, or by as much as the far side lies from a wall.
    #[test]
    fn the_outside_of_a_hollowed_block_is_not_told_as_its_pocket_after_a_push() {
        const RIM: [f64; 3] = [50.0, 30.0, 40.0];
        const FRONT: [f64; 3] = [50.0, 0.0, 20.0];
        const POCKET_FRONT: [f64; 3] = [50.0, 5.0, 22.5];
        for pushes in [
            vec![(RIM, "5")],
            vec![(RIM, "55")],
            vec![(FRONT, "5")],
            vec![(POCKET_FRONT, "-3")],
            vec![(POCKET_FRONT, "5")],
            // The wall of the pocket comes to where the front of the block was.
            vec![(FRONT, "10"), (POCKET_FRONT, "-5")],
        ] {
            let mut app = KetchupApp::new();
            app.window.decimal = crate::length_input::DecimalSeparator::Comma;
            let block = crate::drawn_shape::tests::blocks(&mut app, &[Transform::identity()])[0];
            evaluate_exact(&mut app);
            sink(&mut app, [5.0, 5.0], [95.0, 55.0], "-35");
            for (at, by) in &pushes {
                let (_, face) = (faces(&app, block).into_iter())
                    .find(|(centre, _)| (0..3).all(|axis| (centre[axis] - at[axis]).abs() < 0.1))
                    .expect("the face to push");
                assert!(app.select_topological_locator(face));
                push(&mut app, by);
                let snapshot = app.document.current();
                let last = snapshot.features().last().expect("push").kind();
                assert!(matches!(last, FeatureKind::FaceOffset { .. }), "{last:?}");
            }

            let all = faces(&app, block);
            let ends: [[f64; 2]; 3] = std::array::from_fn(|axis| {
                let places = || all.iter().map(|(centre, _)| centre[axis]);
                [
                    places().fold(f64::INFINITY, f64::min),
                    places().fold(f64::NEG_INFINITY, f64::max),
                ]
            });
            let mut told = [Vec::new(), Vec::new()];
            for (centre, face) in all {
                let outside = (0..3).any(|axis| {
                    ends[axis]
                        .iter()
                        .any(|end| (centre[axis] - end).abs() < 0.1)
                });
                assert!(app.select_topological_locator(face));
                let read = LiveBridge::selected_context(&app)["card"]["feature"].clone();
                told[usize::from(outside)].push((centre, read["kind"].clone()));
            }
            let [pocket, outside] = told;
            assert_eq!([pocket.len(), outside.len()], [5, 6], "{pushes:?}");
            assert!(
                pocket.iter().all(|(_, kind)| kind == "cut"),
                "{pushes:?}: {pocket:?}"
            );
            assert!(
                outside.iter().all(|(_, kind)| kind.is_null()),
                "{pushes:?}: {outside:?}"
            );
        }
    }

    /// Review run 1905: a Push/Pull moves a wall straight, so where its neighbours are not square
    /// to it, it leaves a narrow wall at each end, and those were not told.
    #[test]
    fn the_steps_a_pushed_wall_leaves_in_a_cut_are_told_as_the_cut() {
        let hexagon = sides(&[
            [60.0, 30.0],
            [55.0, 38.66],
            [45.0, 38.66],
            [40.0, 30.0],
            [45.0, 21.34],
            [55.0, 21.34],
        ]);
        let triangle = sides(&[[40.0, 20.0], [60.0, 20.0], [50.0, 37.32]]);
        let [front, back] = [([40.0, 26.0], [60.0, 26.0]), ([60.0, 34.0], [40.0, 34.0])];
        let line = |(start_mm, end_mm)| ProfileSegment::Line { start_mm, end_mm };
        let round = |start_mm, end_mm, center_mm| ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise: false,
        };
        let slot = vec![
            line(front),
            round(front.1, back.0, [60.0, 30.0]),
            line(back),
            round(back.1, front.0, [40.0, 30.0]),
        ];
        const HEXAGON_FRONT: [f64; 3] = [50.0, 21.34, 36.5];
        const HEXAGON_RIGHT: [f64; 3] = [57.5, 25.67, 36.5];
        const TRIANGLE_FRONT: [f64; 3] = [50.0, 20.0, 36.5];
        const TRIANGLE_RIGHT: [f64; 3] = [55.0, 28.66, 36.5];
        const SLOT_FRONT: [f64; 3] = [50.0, 26.0, 36.5];
        let mut wrong = Vec::new();
        for (outline, pushes, in_cut) in [
            (&hexagon, vec![(HEXAGON_FRONT, "-2")], 9),
            (&hexagon, vec![(HEXAGON_FRONT, "2")], 9),
            (
                &hexagon,
                vec![(HEXAGON_FRONT, "-5"), ([50.0, 16.34, 36.5], "2")],
                9,
            ),
            (
                &hexagon,
                vec![(HEXAGON_FRONT, "-2"), (HEXAGON_RIGHT, "-2")],
                11,
            ),
            // The second wall buries the step of the first and most of its own.
            (
                &hexagon,
                vec![(HEXAGON_FRONT, "2"), (HEXAGON_RIGHT, "5")],
                10,
            ),
            (&slot, vec![(SLOT_FRONT, "-2")], 7),
            (&slot, vec![(SLOT_FRONT, "2")], 7),
            (&triangle, vec![(TRIANGLE_FRONT, "-2")], 6),
            (&triangle, vec![(TRIANGLE_FRONT, "2")], 4),
            // The front was made shorter before it was moved.
            (
                &triangle,
                vec![(TRIANGLE_RIGHT, "2"), ([48.845, 20.0, 36.5], "-2")],
                6,
            ),
        ] {
            let mut app = KetchupApp::new();
            app.window.decimal = crate::length_input::DecimalSeparator::Comma;
            let block = crate::drawn_shape::tests::blocks(&mut app, &[Transform::identity()])[0];
            evaluate_exact(&mut app);
            sink_outline(&mut app, outline.clone(), "-7");
            for (at, by) in &pushes {
                let (_, face) = (faces(&app, block).into_iter())
                    .find(|(centre, _)| (0..3).all(|axis| (centre[axis] - at[axis]).abs() < 0.1))
                    .expect("the wall to push");
                assert!(app.select_topological_locator(face));
                push(&mut app, by);
                let snapshot = app.document.current();
                let last = snapshot.features().last().expect("push").kind();
                assert!(matches!(last, FeatureKind::FaceOffset { .. }), "{last:?}");
            }

            let mut told = [0; 2];
            for (centre, face) in faces(&app, block) {
                let outside = [100.0, 60.0, 40.0]
                    .iter()
                    .zip(centre)
                    .any(|(end, at)| at.abs() < 0.1 || (at - end).abs() < 0.1);
                told[usize::from(outside)] += 1;
                assert!(app.select_topological_locator(face));
                let read = LiveBridge::selected_context(&app)["card"]["feature"].clone();
                if outside != read["kind"].is_null() || !(outside || read["kind"] == "cut") {
                    wrong.push(format!("{pushes:?}: {centre:?} is told as {read}"));
                }
            }
            if told != [in_cut, 6] {
                wrong.push(format!("{pushes:?}: {told:?} faces, not {in_cut} and 6"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A pocket milled round the mouth of a hole leaves it shallower, a chamfer of its rim does
    /// not.
    #[test]
    fn a_hole_made_by_hand_keeps_its_depth_under_a_chamfer_but_not_under_a_pocket() {
        for (chamfer, pocket, depth) in [(false, true, "7"), (true, false, "12"), (true, true, "7")]
        {
            let (mut app, block) = block_cut_by_hand();
            if chamfer {
                let snapshot = app.document.current();
                let definition = snapshot.occurrence(block).expect("block").definition_id();
                let package = Arc::clone(
                    (app.exact.topology_results.get_render(&snapshot, definition))
                        .expect("exact solid"),
                );
                let centre = |ordinal: &u32| {
                    let mut faces = package.face_evidence().iter();
                    let face = faces.find(|face| face.face_ordinal == *ordinal);
                    face.expect("face").centroid_mm
                };
                let rim = (package.edge_evidence().iter())
                    .find(|edge| {
                        let sides = edge.adjacent_face_ordinals.iter().map(centre);
                        let sides = sides.collect::<Vec<_>>();
                        sides.iter().any(|side| side[2] > 39.9)
                            && (sides.iter())
                                .any(|side| (side[0] - 40.0).abs() < 0.5 && side[2] < 39.0)
                    })
                    .expect("the rim of the hole");
                let rim = TopologicalPickLocator {
                    instance_path: InstancePath::root(block),
                    producer_feature_id: package.producer_feature_id(),
                    kind: ketchup_model::topology::TopologicalElementKind::Edge,
                    ordinal: rim.edge_ordinal,
                };
                assert!(
                    app.prepare_general_finish(rim, GeneralFinishKind::Chamfer, 1.0),
                    "{}",
                    app.digest
                );
                assert!(
                    app.confirm_general_finish() || app.wait_for_confirmation(),
                    "{}",
                    app.digest
                );
                evaluate_exact(&mut app);
            }
            if pocket {
                sink(&mut app, [34.0, 24.0], [46.0, 36.0], "-5");
            }
            let at = format!("chamfer {chamfer}, pocket {pocket}");
            // The wall of the hole and its floor, below the chamfer and the pocket.
            let of_hole = (faces(&app, block).into_iter())
                .filter(|([x, y, z], _)| {
                    (x - 40.0).abs() < 0.5 && (y - 30.0).abs() < 0.5 && (27.0..34.9).contains(z)
                })
                .collect::<Vec<_>>();
            assert_eq!(of_hole.len(), 2, "{at}");
            for (_, face) in of_hole {
                assert!(app.select_topological_locator(face));
                let sizes = ["4,5", depth];
                assert_cut_told(&mut app, "hole", "feature-kind-hole", sizes, &at);
            }
        }
    }

    /// Joins the part named `tool` to the one named `target` with Model > Union.
    pub(in crate::app) fn join_by_hand(app: &mut KetchupApp, target: &str, tool: &str) {
        solid_tool_by_hand(app, AppCommand::SolidUnion, target, tool);
    }

    /// Runs `command` of the Model menu, which uses the part named `tool` up; only Split keeps it.
    pub(in crate::app) fn solid_tool_by_hand(
        app: &mut KetchupApp,
        command: AppCommand,
        target: &str,
        tool: &str,
    ) {
        let snapshot = app.document.current();
        let named = |name: &str| {
            let mut parts = snapshot.occurrences();
            parts.find(|part| part.name() == name).expect(name).id()
        };
        let (target, tool) = (named(target), named(tool));
        app.dispatch_command(command);
        assert!(app.headless_select_solid_tool_operand(target, false));
        assert!(
            app.headless_select_solid_tool_operand(tool, false),
            "{}",
            app.digest
        );
        assert!(
            app.confirm_occurrence_operation_preview() || app.wait_for_confirmation(),
            "{}",
            app.digest
        );
        app.finish_window_edit();
        app.cancel_or_deselect(false);
        // It stays the tool, and would take the clicks that follow.
        app.dispatch_command(AppCommand::Select);
        evaluate_exact(app);
        assert!(app.document.current_rule_program().is_none());
        let kept = app.document.current().occurrence(tool).is_some();
        assert_eq!(kept, command == AppCommand::SolidSplit);
    }

    /// Review run 1939: a click on a part joined to another by hand told only of the other one.
    #[test]
    fn a_part_joined_by_hand_still_tells_what_it_is() {
        const SLOT_TOLD: &str = r#"
slot = box("strbina", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(slot, title="Vetracia štrbina", note="Odvádza teplo od zdroja.")
subtract(lid, slot)
"#;
        for cut in ["", SLOT_TOLD] {
            let mut app = app(&format!(
                r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="Kryt svorkovnice")
{cut}
lever = box("packa", (20, 10, 15), at=(70, 10, 10))
describe(lever, title="Páčka západky", note="Zatlačením sa kryt uvoľní.")
hook = box("zubok", (4, 10, 5), at=(90, 10, 18))
describe(hook, title="Zúbok západky", note="Zapadne pod hranu krabice.")
box("nicnehovori", (10, 10, 5), at=(10, 40, 10))
"#
            ));
            // Each Union copies the features of both bodies.
            join_by_hand(&mut app, "packa", "zubok");
            join_by_hand(&mut app, "kryt", "packa");
            join_by_hand(&mut app, "kryt", "nicnehovori");
            assert_joined_told(&mut app, !cut.is_empty(), "joined");
            assert!(app.undo() && app.undo() && app.undo());
            assert!(app.redo() && app.redo() && app.redo());
            evaluate_exact(&mut app);
            assert_joined_told(&mut app, !cut.is_empty(), "after Undo and Redo");

            let folder = tempfile::tempdir().expect("folder");
            let path = folder.path().join("card.ketchup");
            assert!(app.save_document_to(&path), "{}", app.digest);
            drop(app);
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&path), "{}", opened.digest);
            evaluate_exact(&mut opened);
            assert_joined_told(&mut opened, !cut.is_empty(), "after opening the file");
        }
    }

    fn assert_joined_told(app: &mut KetchupApp, has_slot: bool, when: &str) {
        let mut expected = vec![
            ([70.0, 15.0, 17.5], [-1.0, 0.0, 0.0], vec![LEVER[0]]),
            ([80.0, 15.0, 25.0], [0.0, 0.0, 1.0], vec![LEVER[0]]),
            ([94.0, 15.0, 20.5], [1.0, 0.0, 0.0], vec![HOOK[0]]),
            ([0.0, 30.0, 5.0], [-1.0, 0.0, 0.0], vec![]),
            ([f64::NAN, f64::NAN, 10.0], [0.0, 0.0, 1.0], vec![]),
        ];
        if has_slot {
            expected.push(([25.0, 20.0, 5.0], [0.0, 1.0, 0.0], vec![SLOT[0]]));
        }
        for (point, normal, expected) in expected {
            let at = format!("{when}, slot {has_slot}: {point:?}");
            let locator = face(app, point, normal);
            assert!(app.select_topological_locator(locator), "{at}");
            assert_eq!(shown(app), expected, "{at}");
            let path = app.selected_instance_paths().first().expect("part").clone();
            assert_eq!(app.part_card(&path).title.as_deref(), Some(LID), "{at}");
        }
        // Nothing was said of this one.
        let locator = face(app, [15.0, 45.0, 15.0], [0.0, 0.0, 1.0]);
        assert!(app.select_topological_locator(locator));
        assert_cut_told(app, "joined_body", "feature-kind-joined", ["", ""], when);
        let read = LiveBridge::selected_context(app)["card"]["feature"].clone();
        assert_eq!(read["body"], "nicnehovori", "{when}");
    }

    /// Review run 1941: the slot and the tooth of the joined part lost what the program says of
    /// them.
    #[test]
    fn the_features_of_a_part_joined_by_hand_stay_told() {
        const LID_SLOT: &str = r#"
opening = box("strbina_kryt", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(opening, title="Otvor na kábel", note="Prechádza ním napájací kábel.")
subtract(lid, opening)
"#;
        // The lever turned where the program puts it, so that its own frame is another one.
        const TURN: &str = r#"rotate(lever, axis=(0, 0, 1), angle=90, pivot=(80, 15, 0))"#;
        for (cut, turn) in [("", ""), (LID_SLOT, ""), ("", TURN)] {
            let mut app = app(&format!(
                r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="Kryt svorkovnice")
{cut}
lever = box("packa", (20, 10, 15), at=(70, 10, 10))
describe(lever, title="Páčka západky", note="Zatlačením sa kryt uvoľní.")
slot = box("strbina", (6, 20, 4), at=(77, 5, 15), tool=True)
describe(slot, title="Vetracia štrbina", note="Odvádza teplo od zdroja.")
subtract(lever, slot)
hook = box("zubok", (4, 6, 5), at=(90, 12, 18))
describe(hook, title="Zúbok západky", note="Zapadne pod hranu krabice.")
union(lever, hook)
{turn}
box("nicnehovori", (10, 10, 5), at=(10, 40, 10))
"#
            ));
            join_by_hand(&mut app, "kryt", "packa");
            join_by_hand(&mut app, "kryt", "nicnehovori");
            let folder = tempfile::tempdir().expect("folder");
            let path = folder.path().join("card.ketchup");
            assert!(app.save_document_to(&path), "{}", app.digest);
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&path), "{}", opened.digest);
            evaluate_exact(&mut opened);
            for (mut app, when) in [(app, "joined"), (opened, "after opening the file")] {
                let block = app.document.current().scene_query()[0]
                    .instance_path
                    .root_occurrence();
                let mut told = BTreeMap::<Vec<&str>, usize>::new();
                for (centre, face) in faces(&app, block) {
                    // The lid and the body nothing is said of.
                    if centre[2] < 10.1 || centre[0] < 21.0 {
                        continue;
                    }
                    assert!(app.select_topological_locator(face));
                    *told.entry(shown(&mut app)).or_insert(0) += 1;
                }
                assert_eq!(
                    told,
                    BTreeMap::from([(vec![LEVER[0]], 5), (vec![SLOT[0]], 4), (vec![HOOK[0]], 5)]),
                    "{when}, slot in the lid {}, turned {}",
                    !cut.is_empty(),
                    !turn.is_empty()
                );
            }
        }
    }

    /// Review run 1944: the tops of a lid and of a lever set flush with it become one face, and a
    /// click on the lever told only the lid.
    #[test]
    fn a_click_on_a_face_shared_with_a_part_joined_by_hand_names_the_one_under_it() {
        const LID_SLOT: &str = r#"
opening = box("strbina_kryt", (30, 6, 20), at=(10, 20, -5), tool=True)
describe(opening, title="Vetracia štrbina", note="Odvádza teplo od zdroja.")
subtract(lid, opening)
"#;
        let told = [
            format!("title=\"{}\", note=\"{}\"", LEVER[0], LEVER[1]),
            format!("title=\"{}\", note=\"{}\"", HOOK[0], HOOK[1]),
        ];
        let beside = format!(
            r#"
lever = box("packa", (20, 40, 10), at=(100, 0, 0))
describe(lever, {})
hook = box("zubok", (10, 20, 10), at=(120, 10, 0))
describe(hook, {})
union(lever, hook)
"#,
            told[0], told[1]
        );
        // A button that fills its opening, one through the lid and one in a blind recess.
        let button = |depth: f64| {
            format!(
                "seat = box(\"sedlo\", (20, 20, 20), at=(60, 30, {}), tool=True)\nsubtract(lid, seat)\nbutton = box(\"packa\", (20, 20, {depth}), at=(60, 30, {}))\ndescribe(button, {})\n",
                if depth < 10.0 { 10.0 - depth } else { -5.0 },
                10.0 - depth,
                told[0]
            )
        };
        let on_lever = vec![
            ([110.0, 30.0, 10.0], vec![LEVER[0]]),
            ([125.0, 20.0, 10.0], vec![HOOK[0]]),
            ([50.0, 40.0, 10.0], vec![]),
        ];
        let on_button = vec![
            ([70.0, 40.0, 10.0], vec![LEVER[0]]),
            ([50.0, 40.0, 10.0], vec![]),
        ];
        let mut found = Vec::new();
        let mut expected = Vec::new();
        for (case, cut, joined, clicks) in [
            ("beside", "", &beside, &on_lever),
            ("beside, slot in the lid", LID_SLOT, &beside, &on_lever),
            ("through the lid", "", &button(10.0), &on_button),
            ("in a recess", "", &button(6.0), &on_button),
        ] {
            let mut app = app(&format!(
                "lid = box(\"kryt\", (100, 60, 10))\ndescribe(lid, title=\"{LID}\")\n{cut}{joined}"
            ));
            join_by_hand(&mut app, "kryt", "packa");
            let folder = tempfile::tempdir().expect("folder");
            let path = folder.path().join("card.ketchup");
            assert!(app.save_document_to(&path), "{}", app.digest);
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&path), "{}", opened.digest);
            evaluate_exact(&mut opened);
            for (mut app, when) in [(app, "joined"), (opened, "after opening the file")] {
                // The one face of all of them.
                let top = face(&app, [f64::NAN, f64::NAN, 10.0], [0.0, 0.0, 1.0]);
                for (point, body) in clicks {
                    app.selection.clear();
                    click_in_window(&mut app, *point);
                    assert!(app.selection.pointed.is_some(), "{case}, {when}: {point:?}");
                    found.push((case, when, *point, shown(&mut app)));
                    expected.push((case, when, *point, body.clone()));
                }
                // Not clicked: nothing tells which of them is meant.
                app.selection.clear();
                assert!(app.select_topological_locator(top));
                if case.starts_with("beside") {
                    assert_eq!(shown(&mut app), Vec::<&str>::new(), "{case}, {when}");
                }
            }
        }
        assert_eq!(found, expected);
    }

    #[test]
    fn a_click_on_a_round_wall_shared_with_a_part_joined_by_hand_names_the_one_under_it() {
        let circle = r#"[["a", (-10, 0), (10, 0), {"center": (0, 0)}], ["b", (10, 0), (-10, 0), {"center": (0, 0)}]]"#;
        let half = r#"[["a", (-10, 0), (10, 0), {"center": (0, 0)}], ["right", (10, 0), (10, 12)], ["back", (10, 12), (-10, 12)], ["left", (-10, 12), (-10, 0)]]"#;
        let mut told = Vec::new();
        let mut expected = Vec::new();
        for (case, outline) in [("round", circle), ("half round", half)] {
            let mut app = app(&format!(
                "stem = extrude(\"kryt\", profile={outline}, distance=30)\ndescribe(stem, title=\"{LID}\")\nbutton = extrude(\"packa\", profile={outline}, distance=15, at=(0, 0, 30))\ndescribe(button, title=\"{}\", note=\"{}\")\n",
                LEVER[0], LEVER[1]
            ));
            join_by_hand(&mut app, "kryt", "packa");
            for (z, body) in [(38.0, vec![LEVER[0]]), (15.0, vec![])] {
                for degrees in [245.0_f64, 290.0] {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    app.selection.clear();
                    click_in_window(&mut app, [10.0 * cos, 10.0 * sin, z]);
                    assert!(app.selection.pointed.is_some(), "{case}: {z} {degrees}");
                    told.push((case, z, shown(&mut app)));
                    expected.push((case, z, body.clone()));
                }
            }
        }
        assert_eq!(told, expected);
    }

    /// Undo gives the number of the Union again, to one of another part.
    #[test]
    fn a_part_joined_by_hand_after_undo_is_not_told_as_the_one_joined_before() {
        let mut app = app(r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="Kryt svorkovnice")
lever = box("packa", (20, 10, 15), at=(70, 10, 10))
describe(lever, title="Páčka západky", note="Zatlačením sa kryt uvoľní.")
hook = box("zubok", (4, 10, 5), at=(10, 10, 10))
describe(hook, title="Zúbok západky", note="Zapadne pod hranu krabice.")
"#);
        join_by_hand(&mut app, "kryt", "packa");
        let union = |app: &KetchupApp| {
            app.document
                .current()
                .features()
                .last()
                .map(|feature| feature.id())
        };
        let first = union(&app);
        assert!(app.undo());
        evaluate_exact(&mut app);
        join_by_hand(&mut app, "kryt", "zubok");
        assert_eq!(union(&app), first);
        let locator = face(&app, [12.0, 15.0, 15.0], [0.0, 0.0, 1.0]);
        assert!(app.select_topological_locator(locator));
        assert_eq!(shown(&mut app), [HOOK[0]]);
    }

    /// A note typed in the window stands in place of the program's, also once the part is joined.
    #[test]
    fn a_turned_knob_joined_by_hand_is_told_with_the_note_typed_for_it() {
        let mut app = app(r#"
lid = box("kryt", (100, 60, 10))
describe(lid, title="Kryt svorkovnice")
knob = revolve("gombik", profile=[(0, 0), (8, 0), (5, 12), (0, 12)], axis=[(0, 0), (0, 1)], at=(50, 30, 10))
describe(knob, title="Gombík", note="Program.")
"#);
        let snapshot = app.document.current();
        let mut parts = snapshot.occurrences();
        let knob = parts.find(|part| part.name() == "gombik").expect("knob");
        assert!(app.set_viewer_occurrence_note(&InstancePath::root(knob.id()), "Otáča sa ním."));
        join_by_hand(&mut app, "kryt", "gombik");
        let scene = app.document.current().scene_query();
        let block = scene.first().expect("part").instance_path.root_occurrence();
        let mut told = 0;
        for (centre, face) in faces(&app, block) {
            assert!(app.select_topological_locator(face));
            let read = LiveBridge::selected_context(&app)["card"]["feature"].clone();
            if centre[2] > 10.1 {
                told += 1;
                assert_eq!(read["title"], "Gombík", "{centre:?}");
                assert_eq!(read["note"], "Otáča sa ním.", "{centre:?}");
            } else {
                assert!(read.is_null(), "{centre:?}: {read}");
            }
        }
        assert!(told >= 2, "the side and the top of the knob: {told}");
    }

    #[test]
    fn a_part_drawn_under_the_id_of_a_deleted_one_has_none_of_its_features() {
        let mut app = app(&format!(
            "{PROGRAM}box(\"plain\", (20, 30, 40), at=(200, 0, 0))\n"
        ));
        let snapshot = app.document.current();
        let named = |name: &str| {
            let mut parts = snapshot.occurrences();
            let part = parts.find(|part| part.name() == name).expect("part");
            (part.id(), part.definition_id(), part.transform())
        };
        let (id, ..) = named("kryt");
        let (_, definition_id, transform) = named("plain");
        let path = InstancePath::root(id);
        let told = |app: &KetchupApp| {
            let kept = app.detached_features().expect("read");
            kept.of(&app.document.current(), &path, definition_id)
                .is_some()
        };
        scale(&mut app, "plain");
        assert!(told(&app));
        for command in [
            CanonicalCommand::DeleteOccurrence { id },
            CanonicalCommand::CreateOccurrence {
                id,
                definition_id,
                name: "druhy".to_owned(),
                transform,
                parent: None,
                tags: BTreeSet::new(),
                visible: true,
            },
        ] {
            app.apply_batch_with_work_recovery(&CommandBatch::new(vec![command]))
                .expect("edit");
        }
        assert!(!told(&app));
        assert!(app.undo() && app.undo());
        assert!(told(&app));
    }
}
