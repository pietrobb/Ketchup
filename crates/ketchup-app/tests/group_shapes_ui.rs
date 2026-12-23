//! Shapes drawn on parts of groups and components, closed and opened: the pocket is where
//! the shape was drawn and the shape belongs to the opened group (review R1223og-PP-3,
//! R1223og-DR-3). Results are evaluated again from the document by the exact worker.
use crate::harness;
use crate::solids_by_hand::{
    Bounds, assert_close, bounds_of, boxed_with, click, idle, placed_solids, point_at, typed, v,
};
use crate::turned_group_ui::{mirror_x, turn};

use eframe::egui::{Key, Modifiers};
use harness::Shell;
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_interaction::Vec3;
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId, FeatureKind,
    GroupId, OccurrenceId, ProfileSegment, Transform,
};
use ketchup_model::persistence;

const BOX: [f64; 3] = [100.0, 60.0, 20.0];
const BOX_MM3: f64 = 100.0 * 60.0 * 20.0;

fn moved(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_translation(x, y, z).unwrap()
}

/// (name, placement of the inner group in the outer one, placement of the outer one)
fn placements() -> [(&'static str, Transform, Transform); 7] {
    [
        ("not moved", Transform::identity(), Transform::identity()),
        (
            "moved along X",
            moved(20.0, 0.0, 0.0),
            Transform::identity(),
        ),
        ("moved up", moved(0.0, 0.0, 30.0), Transform::identity()),
        ("turned", turn(90.0), Transform::identity()),
        ("turned askew", turn(30.0), moved(0.0, 15.0, 5.0)),
        ("mirrored", mirror_x(), moved(120.0, 0.0, 0.0)),
        ("nested", turn(-30.0), turn(120.0)),
    ]
}

/// Two boxes sharing a definition, at x = 0 and 150 in a group placed by `inner` in one
/// placed by `outer`; and where the group puts a point.
fn grouped(inner: Transform, outer: Transform) -> (tempfile::TempDir, Shell, Transform) {
    let [width, depth, height] = BOX;
    let outline = [[0.0, 0.0], [width, 0.0], [width, depth], [0.0, depth]];
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DefinitionId(1),
            name: "Board".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(1),
            definition_id: DefinitionId(1),
            name: "Profile".to_owned(),
            kind: FeatureKind::polygon(&outline),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(2),
            definition_id: DefinitionId(1),
            name: "Extrusion".to_owned(),
            kind: FeatureKind::extrusion(FeatureId(1), Dimension::new("20", height).unwrap()),
        },
        CanonicalCommand::CreateGroup {
            id: GroupId(1),
            name: "Outer".to_owned(),
            transform: outer,
            parent: None,
        },
        CanonicalCommand::CreateGroup {
            id: GroupId(2),
            name: "Inner".to_owned(),
            transform: inner,
            parent: Some(GroupId(1)),
        },
    ];
    for (id, x) in [(1, 0.0), (2, 150.0)] {
        commands.push(CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: DefinitionId(1),
            name: format!("Board {id}"),
            transform: moved(x, 0.0, 0.0),
            parent: Some(GroupId(2)),
            tags: Default::default(),
            visible: true,
        });
    }
    let mut store = DocumentStore::default();
    store.apply_batch(&CommandBatch::new(commands)).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("grouped.ketchup");
    persistence::save_atomic(&path, &store.current()).unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    assert!(shell.app_mut().open_document_path(&path));
    idle(&mut shell);
    shell.key(Key::Z, Modifiers::SHIFT);
    shell.settle();
    (directory, shell, outer.compose(inner))
}

fn placed(world: Transform, x: f64, y: f64, z: f64) -> Vec3 {
    let [x, y, z] = world.transform_point([x, y, z]);
    v(x, y, z)
}

/// Draws the shape of `tool` in the plane at height `z` around a middle point.
fn draw(shell: &mut Shell, tool: Key, middle: Vec3) {
    shell.press_key(tool);
    match tool {
        Key::R => {
            click(shell, middle - v(10.0, 10.0, 0.0));
            point_at(shell, middle + v(10.0, 10.0, 0.0));
            typed(shell, "20;20");
        }
        Key::L => {
            let corners = [v(-9.0, -7.0, 0.0), v(9.0, -7.0, 0.0), v(0.0, 9.0, 0.0)];
            for corner in corners.iter().chain(&corners[..1]) {
                click(shell, middle + *corner);
            }
            idle(shell);
        }
        _ => {
            click(shell, middle);
            point_at(shell, middle + v(8.0, 0.0, 0.0));
            typed(shell, "8");
        }
    }
}

/// Points along a line or an arc of a drawn outline, its end left out.
fn along(segment: &ProfileSegment) -> Vec<[f64; 2]> {
    const STEPS: u32 = 1024;
    let ProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm: [cx, cy],
        clockwise,
    } = segment
    else {
        return vec![segment.start_mm()];
    };
    let angle = |[x, y]: [f64; 2]| (y - cy).atan2(x - cx);
    let radius = (start_mm[0] - cx).hypot(start_mm[1] - cy);
    let sweep = (angle(*end_mm) - angle(*start_mm)).rem_euclid(std::f64::consts::TAU);
    let sweep = if *clockwise {
        sweep - std::f64::consts::TAU
    } else {
        sweep
    };
    (0..STEPS)
        .map(|step| {
            let at = angle(*start_mm) + sweep * f64::from(step) / f64::from(STEPS);
            [cx + radius * at.cos(), cy + radius * at.sin()]
        })
        .collect()
}

/// Area and world bounds of the one drawn outline that is no solid yet.
fn drawn_outline(shell: &Shell) -> (f64, Bounds, OccurrenceId) {
    let snapshot = shell.app().document_snapshot();
    let mut outlines = snapshot.occurrences().filter_map(|occurrence| {
        let [feature] = snapshot
            .definition(occurrence.definition_id())?
            .feature_ids()
        else {
            return None;
        };
        let FeatureKind::Profile { segments, .. } = snapshot.feature(*feature)?.kind() else {
            return None;
        };
        let world = snapshot.world_transform_for_occurrence(occurrence.id())?;
        let outline = segments.iter().flat_map(along).collect::<Vec<_>>();
        let area = (0..outline.len())
            .map(|index| {
                let ([ax, ay], [bx, by]) = (outline[index], outline[(index + 1) % outline.len()]);
                (ax * by - bx * ay) / 2.0
            })
            .sum::<f64>();
        let points = outline
            .iter()
            .map(|[x, y]| world.transform_point([*x, *y, 0.0]))
            .collect::<Vec<_>>();
        Some((area.abs(), bounds_of(&points)?, occurrence.id()))
    });
    let outline = outlines.next().expect("a drawn outline");
    assert!(outlines.next().is_none(), "one drawn outline");
    outline
}

#[track_caller]
fn assert_same_bounds(actual: Bounds, expected: Bounds, tolerance: f64, what: &str) {
    for end in 0..2 {
        for axis in 0..3 {
            assert!(
                (actual[end][axis] - expected[end][axis]).abs() <= tolerance,
                "{what}: {actual:?} instead of {expected:?}"
            );
        }
    }
}

/// Asserts that both boxes have a pocket 5 mm deep of the drawn `area`, and that one of
/// them has it under the drawn `outline`.
#[track_caller]
fn assert_pocket(shell: &Shell, area: f64, outline: Bounds, what: &str) {
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    assert_eq!(solids.len(), 2, "{what}: {}", shell.app().action_digest());
    for solid in &solids {
        assert_close(solid.volume_mm3, BOX_MM3 - area * 5.0, 1e-6, what);
    }
    let floor_z = outline[0][2] - 5.0;
    let floors = solids.iter().filter_map(|solid| {
        let floor = solid
            .points
            .iter()
            .filter(|point| (point[2] - floor_z).abs() < 1e-6)
            .copied()
            .collect::<Vec<_>>();
        bounds_of(&floor)
    });
    let under = outline.map(|[x, y, _]| [x, y, floor_z]);
    let nearest = floors
        .min_by(|a, b| {
            let away =
                |floor: &Bounds| (floor[0][0] - under[0][0]).hypot(floor[0][1] - under[0][1]);
            away(a).total_cmp(&away(b))
        })
        .unwrap_or_else(|| panic!("{what}: no pocket floor at {floor_z}"));
    assert_same_bounds(nearest, under, 0.05, what);
}

/// PP-3: the placement of the group counts, whether the part is clicked or a value typed.
#[test]
fn a_shape_on_a_part_of_a_placed_group_is_cut_where_it_is_drawn() {
    for (case, inner, outer) in placements() {
        for tool in [Key::R, Key::C] {
            let what = format!("{case} {tool:?}");
            let (_directory, mut shell, world) = grouped(inner, outer);
            draw(&mut shell, tool, placed(world, 40.0, 25.0, 20.0));
            let (area, outline, _) = drawn_outline(&shell);
            shell.press_key(Key::P);
            typed(&mut shell, "-5");
            assert_pocket(&shell, area, outline, &what);
        }
    }
}

/// DR-3: a shape drawn in an opened group belongs to it, stands where it was drawn, and
/// Push/Pull cuts with it or makes it a part of the group.
#[test]
fn a_shape_drawn_in_an_opened_group_belongs_to_it_and_can_be_pushed_and_pulled() {
    for (case, inner, outer) in placements() {
        for tool in [Key::R, Key::C, Key::N, Key::L] {
            let what = format!("{case} {tool:?}");
            let (_directory, mut shell, world) = grouped(inner, outer);
            let open = shell
                .app()
                .viewport_position(placed(world, 70.0, 45.0, 20.0))
                .unwrap();
            shell.double_click_at(open);
            assert_eq!(shell.app().edit_context_depth(), 1, "{what}");
            let middle = placed(world, 40.0, 25.0, 20.0);
            draw(&mut shell, tool, middle);
            let (area, outline, id) = drawn_outline(&shell);
            let snapshot = shell.app().document_snapshot();
            let parent = snapshot.occurrence(id).unwrap().parent();
            assert_eq!(parent, Some(GroupId(2)), "{what}");
            let reach = if tool == Key::L { 9.0 } else { 10.0 };
            assert!(
                (outline[0][2] - middle.z).abs() < 1e-6,
                "{what}: {outline:?}"
            );
            assert!(
                outline[0][0] >= middle.x - reach - 1e-3
                    && outline[1][0] <= middle.x + reach + 1e-3,
                "{what}: {outline:?} is not around {middle:?}"
            );
            let undo_steps = shell.app().undo_step_count();
            shell.press_key(Key::P);
            typed(&mut shell, "-5");
            assert_pocket(&shell, area, outline, &what);
            assert_eq!(shell.app().undo_step_count(), undo_steps + 1, "{what}");
            // Undone and pulled out instead, the shape is a third part of the group.
            shell.key(Key::Z, harness::ctrl());
            idle(&mut shell);
            shell.press_key(Key::Space);
            shell.press_key(Key::P);
            click(&mut shell, middle);
            typed(&mut shell, "7");
            let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
            assert_eq!(solids.len(), 3, "{what}: {}", shell.app().action_digest());
            let pulled = solids.iter().find(|solid| !solid.name.starts_with("Board"));
            let pulled = pulled.unwrap_or_else(|| panic!("{what}: the drawn part"));
            assert_close(pulled.volume_mm3, area * 7.0, 1e-4, &what);
            let bounds = bounds_of(&pulled.points).unwrap();
            assert!(
                (bounds[1][2] - outline[1][2] - 7.0).abs() < 1e-6,
                "{what}: {bounds:?}"
            );
            let snapshot = shell.app().document_snapshot();
            assert!(
                snapshot
                    .occurrences()
                    .all(|occurrence| occurrence.parent() == Some(GroupId(2))),
                "{what}"
            );
        }
    }
}

/// PP-3: a part inside a component is found too; its definition is shared, so the pocket
/// is in every copy of it.
#[test]
fn a_shape_on_a_part_inside_a_component_is_cut_into_that_part() {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert!(shell.app_mut().copy_selected(v(150.0, 0.0, 0.0)));
    idle(&mut shell);
    shell.key(Key::A, harness::ctrl());
    shell.click_menu_command("menu-model", AppCommand::Group);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    let snapshot = shell.app().document_snapshot();
    let component = snapshot.occurrences().next().unwrap().id();
    assert_eq!(snapshot.occurrences().count(), 1, "one component");
    harness::translate_occurrence(shell.app_mut(), component.0, [20.0, 0.0, 10.0]);
    idle(&mut shell);
    shell.press_key(Key::Escape);
    let world = moved(20.0, 0.0, 10.0);
    draw(&mut shell, Key::R, placed(world, 40.0, 25.0, 20.0));
    let (area, outline, _) = drawn_outline(&shell);
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert_pocket(&shell, area, outline, "part of a component");
}

/// A shape drawn on the ground while a component is open is no part of it. Push/Pull used
/// to say that the model had changed.
#[test]
fn a_shape_outside_the_opened_component_is_named_as_the_reason() {
    let (_directory, mut shell, _) = grouped(Transform::identity(), Transform::identity());
    let top = shell.top_face_centre(1);
    shell.double_click_at(top);
    let top = shell.top_face_centre(1);
    shell.double_click_at(top);
    assert_eq!(shell.app().edit_context_depth(), 2);
    draw(&mut shell, Key::C, v(50.0, 90.0, 0.0));
    shell.press_key(Key::P);
    typed(&mut shell, "5");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("error-push-pull-outside-context")
    );
}
