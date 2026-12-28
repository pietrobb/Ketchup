//! The search over the list of parts, typed into its field in the window.
use crate::*;
use egui_kittest::{Harness, kittest::Queryable as _};
use ketchup_model::document::RuleProgramSource;

const PARTS: &str = "\
a = box(\"zapadka_1\", (20, 30, 40))
describe(a, title=\"Západka dosky\", note=\"Drží dosku plošných spojov.\")
b = box(\"kryt\", (20, 30, 40), at=(100, 0, 0))
describe(b, title=\"Veko\", note=\"Chráni ŽIVÉ časti.\")
box(\"plain\", (20, 30, 40), at=(200, 0, 0))
";

fn app(source: &str) -> KetchupApp {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        RuleProgramSource {
            variants: Default::default(),
            file_name: "search.star".into(),
            source: source.into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .expect("program");
    app.set_dock_tab(DockTab::Layers);
    app
}

fn window(app: KetchupApp) -> Harness<'static, KetchupApp> {
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run_steps(3);
    harness
}

fn field_label(harness: &Harness<'_, KetchupApp>) -> String {
    harness.state().catalog.text("outliner-search")
}

/// Types `text` into the empty search field.
fn search(harness: &mut Harness<'_, KetchupApp>, text: &str) {
    harness.state_mut().dock.part_search.clear();
    harness.run_steps(1);
    let label = field_label(harness);
    harness.get_by_label(&label).focus();
    harness.run_steps(2);
    harness.get_by_label(&label).type_text(text);
    harness.run_steps(3);
    assert_eq!(harness.state().dock.part_search, text);
}

/// Which of `names` the list shows, by the eye of their rows.
fn shown<'a>(harness: &Harness<'_, KetchupApp>, names: &[&'a str]) -> Vec<&'a str> {
    let listed = |name: &str| {
        let eye = harness.state().catalog.format(
            "outliner-hide-part",
            &BTreeMap::from([("name", name.to_owned())]),
        );
        harness.query_by_label(&eye).is_some()
    };
    names.iter().copied().filter(|name| listed(name)).collect()
}

const NAMES: [&str; 3] = ["zapadka_1", "kryt", "plain"];

fn root(app: &KetchupApp, name: &str) -> InstancePath {
    let snapshot = app.document.current();
    let mut parts = snapshot.occurrences();
    InstancePath::root(parts.find(|part| part.name() == name).expect(name).id())
}

#[test]
fn a_part_is_found_by_its_name_title_and_note_without_case_and_diacritics() {
    let mut harness = window(app(PARTS));
    assert_eq!(shown(&harness, &NAMES), NAMES);
    for (text, found) in [
        ("PLAIN", "plain"),
        ("_1", "zapadka_1"),
        ("zapadka DOSKY", "zapadka_1"),
        ("vek", "kryt"),
        ("plosnych", "zapadka_1"),
        ("žive casti", "kryt"),
        // Words of the name, the title and the note together, in any order.
        ("chrani kryt veko", "kryt"),
        // The accent typed as a character of its own, as macOS writes file names.
        ("Za\u{301}padka", "zapadka_1"),
    ] {
        search(&mut harness, text);
        assert_eq!(shown(&harness, &NAMES), [found], "{text}");
    }
    let nothing = harness.state().catalog.text("outliner-search-empty");
    assert!(harness.query_by_label(&nothing).is_none());
    search(&mut harness, "veko dosky");
    assert!(shown(&harness, &NAMES).is_empty());
    assert!(harness.query_by_label(&nothing).is_some());
    search(&mut harness, "  ");
    assert_eq!(shown(&harness, &NAMES), NAMES);
}

#[test]
fn a_bought_part_is_found_by_its_designation() {
    let source = format!("{PARTS}bolt(\"skrutka\", \"M8\", 40, at=(300, 0, 0))\n");
    let mut harness = window(app(&source));
    search(&mut harness, "iso m8x40");
    let names = ["zapadka_1", "kryt", "plain", "skrutka"];
    assert_eq!(shown(&harness, &names), ["skrutka"]);
}

#[test]
fn typing_starts_no_tool_and_esc_empties_the_field_and_keeps_the_selection() {
    let mut harness = window(app(PARTS));
    let plain = root(harness.state(), "plain");
    harness
        .state_mut()
        .select_from_outliner(plain.clone(), false);
    let tool = harness.state().active_tool;
    search(&mut harness, "plm");
    assert_eq!(harness.state().active_tool, tool);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert_eq!(harness.state().dock.part_search, "");
    assert!(harness.state().selection.contains(&plain));
    assert_eq!(shown(&harness, &NAMES), NAMES);
}

#[test]
fn a_typed_note_is_found_in_place_of_the_program_s() {
    let mut app = app(PARTS);
    let part = root(&app, "zapadka_1");
    assert!(app.set_viewer_occurrence_note(&part, "Vyrobiť z hliníka"));
    let mut harness = window(app);
    search(&mut harness, "hlinika");
    assert_eq!(shown(&harness, &NAMES), ["zapadka_1"]);
    search(&mut harness, "plosnych");
    assert!(shown(&harness, &NAMES).is_empty());
}

#[test]
fn titles_and_notes_are_found_after_an_edit_detaches_the_program() {
    let mut app = app(PARTS);
    let id = root(&app, "plain").root_occurrence();
    let twice = Transform::from_matrix([
        2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .expect("scale");
    let program = (app.document.current_rule_program().expect("program")).clone();
    let evaluation = crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program);
    let held = app.program_evaluations.hold(&program);
    app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
        CanonicalCommand::SetOccurrenceTransform {
            id,
            transform: twice,
        },
    ]))
    .expect("scaled");
    assert!(app.document.current_rule_program().is_none());
    // Until the descriptions are read the list says so, not only that nothing is found.
    let mut harness = window(app);
    let pending = harness.state().catalog.text("part-card-pending");
    search(&mut harness, "veko");
    assert!(shown(&harness, &NAMES).is_empty());
    assert!(harness.query_by_label(&pending).is_some());
    held.send(evaluation).expect("evaluation");
    harness.run_steps(3);
    assert_eq!(shown(&harness, &NAMES), ["kryt"]);
    assert!(harness.query_by_label(&pending).is_none());
}

/// Copies are listed under their component, folded until opened; the found ones are shown at
/// once and the component still tells how many it has.
#[test]
fn found_copies_are_shown_without_opening_their_component() {
    let mut app = app("\
a = box(\"noha\", (20, 30, 40))
b = box(\"polica\", (50, 30, 10), at=(100, 0, 0))
component(\"celok\", [a, b])
instance(\"druhy\", \"celok\", at=(300, 0, 0))
instance(\"treti\", \"celok\", at=(600, 0, 0))
");
    let copy = root(&app, "druhy");
    assert!(app.set_viewer_occurrence_note(&copy, "Pre kuchyňu"));
    let names = ["druhy", "treti"];
    let mut harness = window(app);
    assert!(shown(&harness, &names).is_empty(), "folded");
    search(&mut harness, "kuchynu");
    assert_eq!(shown(&harness, &names), ["druhy"]);
    let entries = harness.state().outliner_query();
    let celok = (entries.iter())
        .find(|entry| {
            entry
                .occurrences
                .iter()
                .any(|part| part.instance_path == copy)
        })
        .expect("component");
    assert_eq!(celok.count, 3);
    search(&mut harness, "");
    assert!(shown(&harness, &names).is_empty(), "folded again");
}

#[test]
fn the_parts_of_an_open_component_are_searched_through_its_groups() {
    let mut app = app("\
a = box(\"noha\", (20, 30, 40))
describe(a, title=\"Predná noha\")
b = box(\"polica\", (50, 30, 10), at=(100, 0, 0))
c = box(\"zadok\", (50, 30, 10), at=(200, 0, 0))
component(\"celok\", [group(\"spodok\", [a]), group(\"vrch\", [b]), c])
instance(\"druhy\", \"celok\", at=(400, 0, 0))
");
    let opened = root(&app, "druhy");
    app.enter_occurrence_context(opened);
    let mut harness = window(app);
    let rows = |harness: &Harness<'_, KetchupApp>| {
        let row = |name: &&str| harness.query_by_label(name).is_some();
        let group = |name: &str| {
            harness.state().catalog.format(
                "outliner-group",
                &BTreeMap::from([("name", name.to_owned()), ("count", "1".to_owned())]),
            )
        };
        let (bottom, top) = (group("spodok"), group("vrch"));
        let mut found = ["noha", "polica", "zadok"].map(|name| row(&name)).to_vec();
        found.extend([row(&bottom.as_str()), row(&top.as_str())]);
        found
    };
    assert_eq!(rows(&harness), [true; 5]);
    search(&mut harness, "predna");
    assert_eq!(rows(&harness), [true, false, false, true, false]);
    // A group found by its name comes with what is in it.
    search(&mut harness, "vrch");
    assert_eq!(rows(&harness), [false, true, false, false, true]);
}

#[test]
fn a_group_is_found_by_its_name() {
    let source = format!("{PARTS}group(\"Skriňa\", [a, b])\n");
    let mut harness = window(app(&source));
    let group = harness.state().catalog.format(
        "outliner-group",
        &BTreeMap::from([("name", "Skriňa".to_owned()), ("count", "2".to_owned())]),
    );
    search(&mut harness, "skrina");
    assert!(harness.query_by_label(&group).is_some());
    search(&mut harness, "plain");
    assert!(harness.query_by_label(&group).is_none());
}

/// The field takes no line of its own, which would push the last row under the card of the
/// part, and has room beside the longest heading in the narrowest dock.
#[test]
fn the_field_stands_beside_the_heading_with_room_to_type_in_every_language() {
    for language in crate::language::UiLanguage::ALL {
        let mut app = app(PARTS);
        app.set_ui_language(language);
        let mut harness = window(app);
        let narrowest = Rect::from_min_size(egui::pos2(1220.0, 0.0), Vec2::new(380.0, 1000.0));
        harness.ctx.data_mut(|data| {
            let state = egui::containers::panel::PanelState { rect: narrowest };
            data.insert_persisted(egui::Id::new("right-dock"), state);
        });
        harness.run_steps(3);
        let title = harness.state().catalog.text("dock-outliner").to_uppercase();
        let title = harness.get_by_label(&title).rect();
        let field = harness.get_by_label(&field_label(&harness)).rect();
        assert!(title.left() >= 1220.0, "{language:?}: {title}");
        assert!(field.y_range().contains(title.center().y), "{language:?}");
        assert!(
            field.left() >= title.right(),
            "{language:?}: {title} {field}"
        );
        assert!(field.width() >= 120.0, "{language:?}: {field}");
        assert!(field.right() <= 1600.0, "{language:?}: {field}");
    }
}
