//! Select All, Cut and Duplicate of the objects of a drawing in a headless window, as those
//! of parts (R1223og-UL-G8).
use super::underlay_snapping_tests::{imported, imported_alone_with};
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::{Underlay, UnderlayId};

fn underlay(app: &KetchupApp) -> Underlay {
    app.document.current().underlays().next().unwrap().clone()
}

/// The top-level objects there on layer `layer`, or on all, with their least corners.
fn there(app: &KetchupApp, layer: Option<&str>) -> Vec<(u32, [f64; 2])> {
    let underlay = underlay(app);
    let lines = app.cached_underlay_lines(&underlay).unwrap();
    let index = ObjectIndex::new(&lines);
    (0..u32::try_from(index.len()).unwrap())
        .filter(|id| {
            index.object(*id).is_some_and(|object| {
                object.parent.is_none()
                    && layer.is_none_or(|layer| {
                        let drawn = object.parts[0].layer;
                        underlay.layers[drawn as usize].name == layer
                    })
            })
        })
        .map(|id| (id, index.bounds(id).unwrap()[0].map(f64::round)))
        .collect()
}

fn ids(objects: &[(u32, [f64; 2])]) -> Vec<u32> {
    objects.iter().map(|(id, _)| *id).collect()
}

fn picked(app: &KetchupApp) -> Vec<u32> {
    (app.picked_underlay_objects()).map_or_else(Vec::new, |(_, ids)| ids)
}

fn run(app: &mut KetchupApp, command: AppCommand) {
    assert!(app.command_enabled(command), "{command:?}: {}", app.digest);
    app.dispatch_command(command);
}

fn hide(app: &mut KetchupApp, layer: &str) {
    let tag = (underlay(app).layers.iter())
        .find(|own| own.name == layer)
        .unwrap()
        .tag;
    assert!(app.set_tag_visibility(tag, false), "{}", app.digest);
}

fn place_copy(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    for _ in 0..40 {
        harness.step();
    }
    point(harness, at);
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn select_all_and_cut_take_the_objects_of_the_shown_layers_and_paste_gives_them_back() {
    let mut harness = shell_of(imported_alone_with(""));
    hide(harness.state_mut(), "axes");
    let app = harness.state_mut();
    let [walls, axes] = ["walls", "axes"].map(|layer| ids(&there(app, Some(layer))));
    assert!(walls.len() >= 2 && !axes.is_empty(), "{walls:?} {axes:?}");
    // The drawing is all there is, so nothing has to be picked first.
    run(app, AppCommand::SelectAll);
    assert_eq!(picked(app), walls, "{}", app.digest);
    assert!(app.digest.contains(&walls.len().to_string()));

    let (steps, before) = (app.undo_step_count(), app.canonical_digest());
    run(app, AppCommand::Cut);
    assert_eq!(app.undo_step_count(), steps + 1, "{}", app.digest);
    assert_eq!(there(app, Some("walls")), []);
    assert_eq!(ids(&there(app, Some("axes"))), axes);
    let count = BTreeMap::from([("count", walls.len().to_string())]);
    let said = app.catalog.format("digest-underlay-objects-cut", &count);
    assert_eq!(app.digest, said);
    assert!(app.undo());
    assert_eq!(app.canonical_digest(), before);
    assert!(app.redo());

    run(app, AppCommand::Paste);
    place_copy(&mut harness, Vec3::new(20.0, -100.0, 0.0));
    let app = harness.state();
    let pasted = there(app, Some("walls")).len();
    assert_eq!(pasted, walls.len(), "{}", app.digest);
}

#[test]
fn duplicate_adds_copies_beside_the_picked_objects_and_picks_them() {
    let mut app = imported_alone_with("");
    let before = there(&app, None);
    let id = underlay(&app).id;
    app.pick_underlay_objects(id, &[before[0].0, before[1].0], false);
    let (steps, digest) = (app.undo_step_count(), app.canonical_digest());
    run(&mut app, AppCommand::Duplicate);
    assert_eq!(app.undo_step_count(), steps + 1, "{}", app.digest);
    let after = there(&app, None);
    let made = &after[before.len()..];
    let beside = [0, 1].map(|at| before[at].1.map(|value| value + 100.0));
    assert_eq!([made[0].1, made[1].1], beside);
    assert_eq!(made.len(), 2);
    assert_eq!(picked(&app), ids(made), "the copies are picked");
    // Again, the copies are what is copied.
    run(&mut app, AppCommand::Duplicate);
    let again = there(&app, None);
    assert_eq!(
        again[after.len()].1,
        before[0].1.map(|value| value + 200.0),
        "{}",
        app.digest
    );
    assert!(app.undo() && app.undo());
    assert_eq!(app.canonical_digest(), digest);
}

/// Copies 100 mm away in the model, not in the lines of a drawing placed with a scale.
#[test]
fn duplicates_in_a_scaled_drawing_lie_as_far_in_the_model() {
    let mut app = imported_alone_with("");
    let id: UnderlayId = underlay(&app).id;
    let wall = [[40., 20.], [240., 20.]];
    app.fit_underlay(id, wall, [[40., 20.], [440., 20.]], true)
        .unwrap();
    let before = there(&app, None);
    app.pick_underlay_objects(id, &[before[0].0], false);
    run(&mut app, AppCommand::Duplicate);
    let made = there(&app, None)[before.len()];
    assert_eq!(made.1, before[0].1.map(|value| value + 50.0));
}

/// With a part in the document the three commands are of the drawing only once it, or an
/// object of it, is selected.
#[test]
fn with_parts_selected_all_three_commands_work_on_the_parts() {
    let mut app = imported();
    let drawn = there(&app, None);
    let parts = app.document.current().occurrences().count();
    assert!(parts > 0);
    run(&mut app, AppCommand::SelectAll);
    assert_eq!(picked(&app), Vec::<u32>::new());
    assert_eq!(app.selected_occurrence_ids().len(), parts);
    run(&mut app, AppCommand::Duplicate);
    assert_eq!(app.document.current().occurrences().count(), parts * 2);
    run(&mut app, AppCommand::Cut);
    assert_eq!(app.document.current().occurrences().count(), parts);
    assert_eq!(there(&app, None), drawn, "the drawing stays");

    let id = underlay(&app).id;
    app.pick_underlay_objects(id, &[drawn[0].0], false);
    run(&mut app, AppCommand::SelectAll);
    assert_eq!(picked(&app), ids(&drawn));
}
