//! What the clicked face belongs to: the described body that was cut out of the part or
//! joined to it. A face of the part itself, or of several bodies at once, has none.
use crate::app_state::ExactCacheKey;
use crate::live_bridge::program_pick;
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_model::topology::TopologicalElementRef;

/// The name and the note of the body a face comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FeatureCard {
    name: String,
    note: Option<String>,
}

/// The answer for one face of one state of the document and its exact solids.
pub(crate) struct FeatureCache {
    key: (ExactCacheKey, InstancePath, TopologicalElementRef),
    card: Option<FeatureCard>,
}

impl KetchupApp {
    /// The described body the one clicked face comes from; nothing while the program or the
    /// solid is still being evaluated.
    fn clicked_feature(&self) -> Option<FeatureCard> {
        let face = match (
            &self.selection.clicked,
            self.selection.topological.as_slice(),
        ) {
            (Some((_, face)), _) => face.as_ref()?,
            (None, [(_, face)]) => face,
            (None, _) => return None,
        };
        let snapshot = self.document.current();
        let Lookup::Ready(Ok(_)) =
            (self.program_evaluations).try_get(self.document.current_rule_program()?)
        else {
            return None;
        };
        let target = face.target();
        let exact = (
            snapshot.document_id(),
            snapshot.revision_id(),
            self.exact.topology_results.contents_stamp(),
        );
        let mut cache = self.exact.clicked_feature.borrow_mut();
        if let Some(held) = cache.as_ref()
            && held.key.0 == exact
            && held.key.1 == target.instance_path
            && held.key.2 == target.reference
        {
            return held.card.clone();
        }
        let card = program_pick::feature(
            self,
            &snapshot,
            &target.instance_path,
            &target.reference,
            |body| FeatureCard {
                name: body.title().unwrap_or(&body.name).to_owned(),
                note: body.note().map(str::to_owned),
            },
        );
        *cache = Some(FeatureCache {
            key: (
                exact,
                target.instance_path.clone(),
                target.reference.clone(),
            ),
            card: card.clone(),
        });
        card
    }

    /// What the clicked face is of, under the card of its part.
    pub(super) fn show_clicked_feature_card(&self, ui: &mut egui::Ui) {
        let Some(card) = self.clicked_feature() else {
            return;
        };
        let line = self.catalog.format(
            "selection-clicked-feature",
            &BTreeMap::from([("name", card.name)]),
        );
        ui.add(egui::Label::new(egui::RichText::new(line).strong()).wrap());
        if let Some(note) = card.note {
            ui.add(egui::Label::new(note).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::drawn_shape::tests::evaluate_exact;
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

    fn app(source: &str) -> KetchupApp {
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
    fn face(app: &KetchupApp, point: [f64; 3], normal: [f64; 3]) -> TopologicalPickLocator {
        let scene = app.document.current().scene_query();
        face_of(app, scene.first().expect("part"), point, normal)
    }

    fn face_of(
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

    /// Which of the described bodies the window names, title and note together.
    fn shown(app: &mut KetchupApp) -> Vec<&'static str> {
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        [SLOT, CABLE, LEVER, HOOK]
            .into_iter()
            .filter_map(|[title, note]| {
                let line = harness.state().catalog.format(
                    "selection-clicked-feature",
                    &BTreeMap::from([("name", title.to_owned())]),
                );
                let titled = harness.query_by_label(&line).is_some();
                assert_eq!(titled, harness.query_by_label(note).is_some(), "{title}");
                titled.then_some(title)
            })
            .collect()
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

    #[test]
    fn a_face_shared_by_two_bodies_names_neither() {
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
}
