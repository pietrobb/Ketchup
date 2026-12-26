//! Make component and Explode in the window: what they keep, what they leave selected, and
//! the reason the user reads when they cannot run.
use crate::*;
use ketchup_model::document::CollectionId;

const LEFT: OccurrenceId = OccurrenceId(1);
const RIGHT: OccurrenceId = OccurrenceId(2);
const LOOSE: OccurrenceId = OccurrenceId(3);

/// Three boxes, the first two in a group.
fn boxes() -> (KetchupApp, GroupId) {
    let mut app = KetchupApp::new();
    assert!(app.create_box());
    assert!(app.create_box());
    app.select_from_outliner(InstancePath::root(LEFT), false);
    app.select_from_outliner(InstancePath::root(RIGHT), true);
    assert!(app.group_selected());
    let group = app.selection.single_group().unwrap();
    (app, group)
}

fn apply(app: &mut KetchupApp, commands: Vec<CanonicalCommand>) {
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
}

fn collect(ids: Vec<OccurrenceId>) -> Vec<CanonicalCommand> {
    vec![
        CanonicalCommand::CreateCollection {
            id: CollectionId(1),
            name: "Order 7".into(),
        },
        CanonicalCommand::SetCollectionOccurrences {
            id: CollectionId(1),
            occurrence_ids: ids,
        },
    ]
}

/// The name and world place of every part, components themselves left out.
pub(crate) fn parts(app: &KetchupApp) -> Vec<(String, Transform)> {
    let snapshot = app.document.current();
    let whole = |item: &SceneOccurrence| {
        let definition = snapshot.definition(item.definition_id).unwrap();
        definition.local_occurrence_ids().is_empty()
    };
    let mut parts = snapshot
        .scene_query()
        .into_iter()
        .filter(whole)
        .map(|item| (item.occurrence_name, item.transform))
        .collect::<Vec<_>>();
    parts.sort_by(|left, right| left.0.cmp(&right.0));
    parts
}

/// The command is off, says `key` where it is pointed at and in the status line when it is
/// asked for, and changes nothing.
fn refused(app: &mut KetchupApp, key: &str, arguments: &[(&str, &str)]) {
    let arguments = arguments
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect();
    let reason = app.catalog.format(key, &arguments);
    let before = app.canonical_digest();
    assert!(!app.command_enabled(AppCommand::MakeComponent), "{key}");
    assert_eq!(
        app.command_unavailable_reason(AppCommand::MakeComponent),
        reason
    );
    assert!(!app.make_component());
    assert_eq!(app.action_digest(), reason);
    assert_eq!(app.canonical_digest(), before);
}

#[test]
fn a_component_explodes_into_a_selected_group_with_its_parts_where_they_stood() {
    let (mut app, _) = boxes();
    let before = parts(&app);
    assert!(app.make_component());
    let component = app.canonical_digest();
    let id = *app.selected_occurrence_ids().first().unwrap();
    let steps = app.undo_step_count();

    app.select_from_outliner(InstancePath::root(id), false);
    assert!(app.ungroup_selected());

    assert_eq!(parts(&app), before);
    let group = app.selection.single_group().unwrap();
    assert_eq!(app.selection_count(), 2);
    assert_eq!(app.undo_step_count(), steps + 1);
    let name = app
        .document
        .current()
        .group(group)
        .unwrap()
        .name()
        .to_owned();
    assert_eq!(
        app.action_digest(),
        app.catalog.format(
            "digest-exploded-component",
            &BTreeMap::from([("name", name), ("count", "2".to_owned())]),
        )
    );
    // Pressed again, the same command frees the parts.
    assert!(app.command_enabled(AppCommand::Ungroup));
    assert!(app.undo());
    assert_eq!(app.canonical_digest(), component);
}

#[test]
fn make_component_works_in_an_opened_group_and_leaves_the_component_there() {
    let (mut app, group) = boxes();
    let before = parts(&app);
    assert!(app.enter_group_context(group));
    app.select_from_outliner(InstancePath::root(LEFT), false);
    app.select_from_outliner(InstancePath::root(RIGHT), true);

    assert!(app.make_component());

    assert_eq!(parts(&app), before);
    let snapshot = app.document.current();
    let component = snapshot
        .occurrences()
        .find(|part| part.parent() == Some(group))
        .unwrap();
    assert_eq!(app.selected_occurrence_ids(), [component.id()].into());
    assert_eq!(app.edit_context_depth(), 1);
}

#[test]
fn make_component_says_why_it_cannot_run_on_the_selection() {
    let (mut app, group) = boxes();
    let name = |app: &KetchupApp, id| {
        let snapshot = app.document.current();
        snapshot.occurrence(id).unwrap().name().to_owned()
    };
    app.clear_selection();
    refused(&mut app, "command-unavailable-pick-two-objects", &[]);
    app.select_from_outliner(InstancePath::root(LOOSE), false);
    refused(&mut app, "component-refused-one-part", &[]);
    app.selection.occurrences = [LEFT, LOOSE].map(InstancePath::root).into();
    refused(&mut app, "command-unavailable-group-parents", &[]);

    assert!(app.select_group(group));
    apply(&mut app, collect(vec![LEFT, LOOSE]));
    let left = name(&app, LEFT);
    let held = [("part", left.as_str()), ("holder", "Order 7")];
    refused(&mut app, "component-held-collection", &held);
}

#[test]
fn explode_says_why_a_part_stays_whole() {
    let (mut app, _) = boxes();
    assert!(app.make_component());
    let component = *app.selected_occurrence_ids().first().unwrap();
    let name = |app: &KetchupApp, id| {
        let snapshot = app.document.current();
        snapshot.occurrence(id).unwrap().name().to_owned()
    };
    app.select_from_outliner(InstancePath::root(LOOSE), false);
    let reason = app.catalog.text("command-unavailable-explode");
    assert!(!app.command_enabled(AppCommand::Ungroup));
    assert_eq!(app.command_unavailable_reason(AppCommand::Ungroup), reason);
    assert!(!app.ungroup_selected());
    assert_eq!(app.action_digest(), reason);

    apply(&mut app, collect(vec![component]));
    let before = app.canonical_digest();
    app.select_from_outliner(InstancePath::root(component), false);
    assert!(!app.ungroup_selected());
    let part = name(&app, component);
    assert_eq!(
        app.action_digest(),
        app.catalog.format(
            "component-held-collection",
            &BTreeMap::from([("part", part), ("holder", "Order 7".to_owned())]),
        )
    );
    assert_eq!(app.canonical_digest(), before);
}

#[test]
fn a_component_a_program_made_explodes_as_ungroup_does_and_detaches_the_program() {
    let mut app = KetchupApp::new();
    let source = "leg = box(\"leg\", (40, 40, 700))\n\
        top = box(\"top\", (600, 400, 20), at = (0, 0, 700))\n\
        table = component(\"table\", [group(\"legs\", [leg]), top])\n\
        instance(\"second\", table, at = (1000, 0, 0), x = (0, 1, 0))\n";
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: BTreeMap::default(),
            file_name: "table.star".into(),
            source: source.into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    let before = parts(&app);
    assert_eq!(before.len(), 4);
    let snapshot = app.document.current();
    let second = snapshot
        .occurrences()
        .find(|component| component.name() == "second")
        .unwrap()
        .id();

    app.select_from_outliner(InstancePath::root(second), false);
    assert!(app.ungroup_selected());
    let group = app.selection.single_group().unwrap();

    assert_eq!(parts(&app), before);
    let snapshot = app.document.current();
    let legs = snapshot
        .groups()
        .find(|legs| legs.parent() == Some(group))
        .unwrap();
    assert_eq!(legs.name(), "legs");
    assert!(app.document.detached_rule_program().is_some());
    assert!(app.undo());
    assert!(app.document.detached_rule_program().is_none());
}
