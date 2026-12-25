//! A copy keeps its shape: what a program made and lost since, as after a cut, is made again
//! with its bodies, threads and the parts of a component.
use ketchup_application::copies::{CopyRoots, CopySource, plan_copies};
use ketchup_application::{DocumentSession, SessionSettings};
use ketchup_model::document::{
    CommandBatch, Definition, DocumentStore, LocalOccurrenceKey, RuleProgramSource, Snapshot,
    Transform,
};
use std::collections::BTreeSet;

/// A block with a notch cut by a tool body and a tapped hole, and a component of two parts,
/// one of them coloured, placed twice.
const MACHINE: &str = "block = box(\"block\", [100, 60, 40])\n\
    notch = box(\"notch\", [20, 60, 10], at=[0, 0, 30], tool=True)\n\
    subtract(block, notch)\n\
    hole(block, \"z+\", at=(50, 30), depth=20, id=\"m\", thread=(\"M5\", 10))\n\
    a = box(\"a\", (20, 60, 40), at=(200, 0, 0), color=(1, 2, 3))\n\
    b = box(\"b\", (20, 60, 40), at=(220, 0, 0))\n\
    inner = group(\"inner\", [b])\n\
    door = component(\"door\", [a, inner])\n\
    instance(\"second\", door, at=(400, 0, 0))\n";

fn machine() -> Snapshot {
    let mut session = DocumentSession::new(SessionSettings::default());
    let source = RuleProgramSource {
        variants: Default::default(),
        file_name: "machine.star".to_owned(),
        source: MACHINE.to_owned(),
        overrides: Default::default(),
    };
    session.apply_rule_program(source, false).unwrap();
    session.snapshot()
}

fn everything(snapshot: &Snapshot) -> CopySource {
    let roots = CopyRoots {
        parts: snapshot.occurrences().map(|part| part.id()).collect(),
        groups: BTreeSet::new(),
    };
    CopySource::new(snapshot, roots).unwrap()
}

/// The parts of `source` copied into `into` where they stood.
fn copied(into: &Snapshot, source: &CopySource) -> Snapshot {
    let plan = plan_copies(into, source, &[Transform::identity()], None).unwrap();
    into.preview_batch(&CommandBatch::new(plan.commands))
        .unwrap()
}

/// What a definition is but for its IDs.
fn outline(snapshot: &Snapshot, definition: &Definition) -> impl PartialEq + std::fmt::Debug {
    let features: Vec<_> = (definition.feature_ids().iter())
        .map(|id| {
            let feature = snapshot.feature(*id).unwrap();
            let bodies = definition.feature_body_ownership(*id).cloned();
            let tapped = snapshot.hole_threads().find(|(hole, _)| hole == id);
            let tapped = tapped.map(|(_, thread)| thread.clone());
            (feature.name().to_owned(), bodies, tapped)
        })
        .collect();
    let bodies: Vec<_> = (definition.bodies())
        .map(|body| {
            let name = body.name().to_owned();
            (name, body.visible(), body.consumed_by().is_some())
        })
        .collect();
    let inside: Vec<_> = (snapshot.scene_query().into_iter())
        .filter(|item| item.definition_id == definition.id())
        .map(|item| format!("{:?} {:?}", item.transform, item.color))
        .collect();
    (definition.name().to_owned(), features, bodies, inside)
}

#[test]
fn a_shape_made_again_is_the_copied_one() {
    let machine = machine();
    let source = everything(&machine);
    let made = copied(&DocumentStore::new().current(), &source);
    let definitions = |snapshot: &Snapshot| snapshot.definitions().cloned().collect::<Vec<_>>();
    assert_eq!(definitions(&made), definitions(&machine));
    for feature in machine.features() {
        assert_eq!(made.feature(feature.id()), Some(feature));
    }
    assert_eq!(made.hole_threads().count(), machine.hole_threads().count());
    assert!(machine.hole_threads().count() > 0);
    for definition in machine.definitions() {
        for local_id in definition.local_occurrence_ids() {
            let key = LocalOccurrenceKey {
                definition_id: definition.id(),
                local_id: *local_id,
            };
            assert_eq!(made.local_occurrence(key), machine.local_occurrence(key));
        }
    }
    assert!(machine.scene_query().len() > machine.occurrences().count());
    assert_eq!(made.scene_query().len(), machine.scene_query().len());
}

/// The model another program made since has its own shapes under the IDs of the copied ones.
#[test]
fn a_shape_made_again_steps_over_the_ids_taken_since() {
    let machine = machine();
    let source = everything(&machine);
    let mut other = DocumentSession::new(SessionSettings::default());
    let names: Vec<_> = (0..12)
        .map(|n| format!("box(\"x{n}\", (9, 9, 9), at=({n} * 20, 0, 0))\n"))
        .collect();
    let program = RuleProgramSource {
        variants: Default::default(),
        file_name: "other.star".to_owned(),
        source: names.concat(),
        overrides: Default::default(),
    };
    other.apply_rule_program(program, false).unwrap();
    let before = other.snapshot();
    let made = copied(&before, &source);
    for definition in before.definitions() {
        assert_eq!(made.definition(definition.id()), Some(definition));
    }
    let new = made
        .definitions()
        .filter(|made| before.definition(made.id()).is_none());
    let new: Vec<_> = new.map(|definition| outline(&made, definition)).collect();
    let was: Vec<_> = (machine.definitions())
        .map(|definition| outline(&machine, definition))
        .collect();
    assert_eq!(new.len(), was.len());
    assert!(
        was.iter().all(|shape| new.contains(shape)),
        "{new:#?}\n{was:#?}"
    );
}
