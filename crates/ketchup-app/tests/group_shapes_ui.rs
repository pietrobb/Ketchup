//! Shapes drawn on parts of groups and components, closed and opened: the pocket is where
//! the shape was drawn and the shape belongs to the opened group (review R1223og-PP-3,
//! R1223og-DR-3). Results are evaluated again from the document by the exact worker.
use crate::harness;
use crate::solids_by_hand::{
    Bounds, PlacedSolid, assert_close, bounds_of, boxed_with, click, idle, placed_solids, point_at,
    program_document, program_owns_the_document, typed, v,
};
use crate::turned_group_ui::{mirror_x, turn};

use eframe::egui::{Key, Modifiers};
use harness::Shell;
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_geometry::linalg::CubicBezier;
use ketchup_interaction::Vec3;
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId, FeatureKind,
    GroupId, OccurrenceId, ProfileSegment, Transform,
};
use ketchup_model::persistence;

pub(crate) const INNER: Option<GroupId> = Some(GroupId(2));
pub(crate) const BOX: [f64; 3] = [100.0, 60.0, 20.0];
pub(crate) const BOX_MM3: f64 = 100.0 * 60.0 * 20.0;

pub(crate) fn moved(x: f64, y: f64, z: f64) -> Transform {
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
pub(crate) fn grouped(inner: Transform, outer: Transform) -> (tempfile::TempDir, Shell, Transform) {
    let inside = [([0.0, 0.0], INNER), ([150.0, 0.0], INNER)];
    boards(inner, outer, &inside)
}

/// Boxes sharing a definition, each at its (x, y) in a group (the inner one is 2, the outer
/// one 1), or in the model.
pub(crate) fn boards(
    inner: Transform,
    outer: Transform,
    boards: &[([f64; 2], Option<GroupId>)],
) -> (tempfile::TempDir, Shell, Transform) {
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
    for (id, ([x, y], parent)) in (1..).zip(boards) {
        commands.push(CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: DefinitionId(1),
            name: format!("Board {id}"),
            transform: moved(*x, *y, 0.0),
            parent: *parent,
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

pub(crate) fn placed(world: Transform, x: f64, y: f64, z: f64) -> Vec3 {
    let [x, y, z] = world.transform_point([x, y, z]);
    v(x, y, z)
}

/// Draws the shape of `tool` in the plane at height `z` around a middle point.
pub(crate) fn draw(shell: &mut Shell, tool: Key, middle: Vec3) {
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

/// Points along a side of a drawn outline, its end left out.
fn along(segment: &ProfileSegment) -> Vec<[f64; 2]> {
    const STEPS: u32 = 1024;
    if let ProfileSegment::CubicBezier {
        start_mm,
        control_1_mm,
        control_2_mm,
        end_mm,
    } = segment
    {
        let curve = CubicBezier::new([*start_mm, *control_1_mm, *control_2_mm, *end_mm]);
        let at = |step| curve.eval(f64::from(step) / f64::from(STEPS));
        return (0..STEPS).map(at).collect();
    }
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
pub(crate) fn drawn_outline(shell: &Shell) -> (f64, Bounds, OccurrenceId) {
    let [outline] = drawn_outlines(shell)[..] else {
        panic!("one drawn outline: {}", shell.app().action_digest())
    };
    outline
}

/// The area, the bounds in the model and the part of every drawn outline, in the order
/// they were drawn.
pub(crate) fn drawn_outlines(shell: &Shell) -> Vec<(f64, Bounds, OccurrenceId)> {
    let snapshot = shell.app().document_snapshot();
    let outlines = snapshot.occurrences().filter_map(|occurrence| {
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
        let ends = segments.last().map(ProfileSegment::end_mm);
        let outline = (segments.iter().flat_map(along))
            .chain(ends)
            .collect::<Vec<_>>();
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
    outlines.collect()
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
pub(crate) fn assert_pocket(shell: &Shell, area: f64, outline: Bounds, what: &str) {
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
            shell.double_click_at(open);
            assert_eq!(shell.app().edit_context_depth(), 2, "{what}");
            let middle = placed(world, 40.0, 25.0, 20.0);
            draw(&mut shell, tool, middle);
            let (area, outline, id) = drawn_outline(&shell);
            let snapshot = shell.app().document_snapshot();
            let parent = snapshot.occurrence(id).unwrap().parent();
            assert_eq!(parent, Some(GroupId(2)), "{what}");
            // A rectangle is square to the board, turned about its first corner.
            let reach = if tool == Key::R { 20.0 } else { 10.0 };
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
    // The outer group, the inner one and the part itself.
    for depth in 1..=3 {
        let top = shell.top_face_centre(1);
        shell.double_click_at(top);
        assert_eq!(shell.app().edit_context_depth(), depth);
    }
    draw(&mut shell, Key::C, v(50.0, 90.0, 0.0));
    shell.press_key(Key::P);
    typed(&mut shell, "5");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("error-push-pull-outside-context")
    );
}

/// Opens as many `levels` of groups as the part at `at` lies in, one by a double-click.
pub(crate) fn open_groups(shell: &mut Shell, at: Vec3, levels: usize) {
    for depth in 1..=levels {
        let position = shell.app().viewport_position(at).unwrap();
        shell.double_click_at(position);
        assert_eq!(shell.app().edit_context_depth(), depth);
    }
}

/// Esc ends the tool and drops the selection before it leaves the groups.
fn leave_groups(shell: &mut Shell) {
    for _ in 0..4 {
        if shell.app().edit_context_depth() > 0 {
            shell.press_key(Key::Escape);
        }
    }
    assert_eq!(shell.app().edit_context_depth(), 0);
}

/// The outline of a closed group is clicked itself, not its group, as a face of a part is.
#[test]
fn a_shape_drawn_in_a_group_is_pushed_after_the_group_is_left() {
    for (case, inner, outer) in placements() {
        let (_directory, mut shell, world) = grouped(inner, outer);
        open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
        let middle = placed(world, 40.0, 25.0, 20.0);
        draw(&mut shell, Key::C, middle);
        let (area, outline, _) = drawn_outline(&shell);
        leave_groups(&mut shell);
        shell.press_key(Key::P);
        click(&mut shell, middle);
        typed(&mut shell, "-5");
        assert_pocket(&shell, area, outline, case);
    }
}

/// The rectangles around the triangles of a turned board reach over its neighbour; the
/// shape was then cut out of the first board, which it does not touch.
#[test]
fn a_shape_beside_a_part_of_a_turned_group_is_cut_into_the_part_it_lies_on() {
    let turned = [
        ("turned", turn(30.0)),
        ("mirrored", turn(30.0).compose(mirror_x())),
    ];
    for (case, inner) in turned {
        let inside = [([0.0, 0.0], INNER), ([0.0, 70.0], INNER)];
        let (_directory, mut shell, world) = boards(inner, Transform::identity(), &inside);
        draw(&mut shell, Key::R, placed(world, 20.0, 100.0, 20.0));
        let (area, outline, _) = drawn_outline(&shell);
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        assert_pocket(&shell, area, outline, case);
    }
}

/// A part outside the opened group is left alone and named, also when it comes first.
#[test]
fn a_shape_drawn_in_an_opened_group_does_not_cut_a_part_outside_it() {
    let far = [([0.0, 0.0], None), ([150.0, 0.0], INNER)];
    let (_directory, mut shell, world) = boards(Transform::identity(), Transform::identity(), &far);
    open_groups(&mut shell, placed(world, 220.0, 45.0, 20.0), 2);
    draw(&mut shell, Key::R, v(40.0, 25.0, 20.0));
    let revision = shell.app().document_snapshot().revision_id();
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert_eq!(shell.app().document_snapshot().revision_id(), revision);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().format(
            "error-drawn-shape-part-outside-context",
            &std::collections::BTreeMap::from([("part", "Board 1".to_owned())]),
        )
    );
    // Left with Esc, as the message says, the shape is pushed into that part.
    let (area, outline, _) = drawn_outline(&shell);
    leave_groups(&mut shell);
    shell.press_key(Key::P);
    click(&mut shell, v(40.0, 25.0, 20.0));
    typed(&mut shell, "-5");
    assert_pocket(&shell, area, outline, "after leaving the group");
}

/// What a subgroup of the opened group holds is in the opened group too.
#[test]
fn a_shape_on_a_part_of_a_subgroup_of_the_opened_group_is_cut_into_it() {
    let nested = [([0.0, 0.0], Some(GroupId(1))), ([0.0, 0.0], INNER)];
    let (_directory, mut shell, world) =
        boards(moved(150.0, 0.0, 0.0), Transform::identity(), &nested);
    open_groups(&mut shell, v(70.0, 45.0, 20.0), 1);
    draw(&mut shell, Key::R, placed(world, 40.0, 25.0, 20.0));
    let (area, outline, id) = drawn_outline(&shell);
    let parent = shell.app().document_snapshot();
    let parent = parent.occurrence(id).unwrap().parent();
    assert_eq!(parent, Some(GroupId(1)), "the outer group is open");
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert_pocket(&shell, area, outline, "subgroup");
}

/// A shape that reaches over a part beside the one it lies on is cut into the one it lies
/// on, not into the one that comes first, and the other is named (R1223og-PP-19).
#[test]
fn of_two_flush_parts_the_one_with_most_of_the_shape_is_cut_and_the_other_is_named() {
    for by_program in [true, false] {
        let mut shell = two_flush_boxes(by_program);
        draw(&mut shell, Key::R, v(105.0, 25.0, 20.0));
        let (_, outline, _) = drawn_outline(&shell);
        assert!(outline[0][0] < 98.0 && outline[1][0] > 112.0, "{outline:?}");
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        let [left, right] = left_and_right(&shell);
        let what = format!("program {by_program}: {}", shell.app().action_digest());
        assert_close(left.volume_mm3, BOX_MM3, 1e-9, &what);
        let cut = (outline[1][0] - 100.0) * 20.0 * 5.0;
        assert_close(right.volume_mm3, BOX_MM3 - cut, 1e-6, &what);
        assert!(names_uncut(&shell, &left.name), "{what}");
    }
}

/// A shape that only touches the part beside names none.
#[test]
fn a_shape_that_only_touches_the_part_beside_names_nobody() {
    for by_program in [true, false] {
        let mut shell = two_flush_boxes(by_program);
        shell.press_key(Key::R);
        click(&mut shell, v(100.0, 60.0, 20.0));
        click(&mut shell, v(140.0, 30.0, 20.0));
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        let [left, right] = left_and_right(&shell);
        assert!(right.volume_mm3 < BOX_MM3 - 5000.0);
        assert!(!names_uncut(&shell, &left.name), "program {by_program}");
    }
}

/// Two default boxes side by side along x, of a program or made by hand.
fn two_flush_boxes(by_program: bool) -> Shell {
    if by_program {
        const PARTS: &str =
            "box(\"a\", (100, 60, 20))\nbox(\"b\", (100, 60, 20.0), at=(100, 0, 0))\n";
        return program_document(PARTS, 2);
    }
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert!(shell.app_mut().copy_selected(v(100.0, 0.0, 0.0)));
    shell.settle();
    shell.click_menu_command("menu-model", AppCommand::MakeUnique);
    idle(&mut shell);
    shell
}

/// The two solids of the document by where they begin.
fn left_and_right(shell: &Shell) -> [PlacedSolid; 2] {
    let mut solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let low = |solid: &PlacedSolid| bounds_of(&solid.points).unwrap()[0][0];
    solids.sort_by(|a, b| low(a).total_cmp(&low(b)));
    solids.try_into().unwrap_or_else(|solids: Vec<_>| {
        panic!("{} solids: {}", solids.len(), shell.app().action_digest())
    })
}

fn names_uncut(shell: &Shell, part: &str) -> bool {
    let parts = std::collections::BTreeMap::from([("parts", part.to_owned())]);
    let uncut = (shell.catalog()).format("digest-drawn-shape-left-uncut", &parts);
    shell.app().action_digest().ends_with(&uncut)
}

/// An L whose box covers the part in its notch is not cut for a shape on that part.
#[test]
fn a_shape_on_a_part_in_the_notch_of_a_program_part_is_cut_into_that_part() {
    const PARTS: &str = "extrude(\"l\", profile=[(0, 0), (100, 0), (100, 20), (20, 20), \
        (20, 90), (0, 90)], distance=20)\nbox(\"in\", (70, 60, 20), at=(25, 25, 0))\n";
    const L_MM3: f64 = (100.0 * 20.0 + 20.0 * 70.0) * 20.0;
    let mut shell = program_document(PARTS, 2);
    draw(&mut shell, Key::R, v(60.0, 55.0, 20.0));
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    assert_eq!(solids.len(), 2, "{}", shell.app().action_digest());
    for solid in &solids {
        let expected = if solid.name == "l" {
            L_MM3
        } else {
            70.0 * 60.0 * 20.0 - 2000.0
        };
        assert_close(solid.volume_mm3, expected, 1e-6, &solid.name);
    }
    assert!(program_owns_the_document(&shell));
}

/// A component's part and its copy in an instance share a name in the document. Hiding the
/// copy must not make the visible part count as hidden: the pocket then went into the
/// document behind the program's back, which stopped owning it.
#[test]
fn a_hidden_copy_of_a_component_does_not_hide_the_part_it_copies() {
    const PARTS: &str = "a = box(\"a\", (100, 60, 20))\n\
        b = box(\"b\", (90, 60, 20), at=(0, 100, 0))\n\
        c = component(\"c\", [a, b])\ninstance(\"second\", c, at=(200, 0, 0))\n";
    let mut shell = program_document(PARTS, 2);
    draw(&mut shell, Key::R, v(40.0, 25.0, 20.0));
    shell.press_key(Key::Space);
    let snapshot = shell.app().document_snapshot();
    let mut copies = snapshot.occurrences();
    let copy = copies.find(|item| item.name() == "second").unwrap().id();
    assert!(shell.app_mut().headless_select_occurrence(copy));
    hide(&mut shell);
    assert!(shell.app().hidden_occurrence_count() > 0);
    let before = placed_solids(&shell.app().document_snapshot()).unwrap();
    shell.press_key(Key::P);
    click(&mut shell, v(40.0, 25.0, 20.0));
    typed(&mut shell, "-5");
    let after = placed_solids(&shell.app().document_snapshot()).unwrap();
    assert!(
        program_owns_the_document(&shell),
        "{}",
        shell.app().action_digest()
    );
    // The program refuses machining a part after component(); nothing is cut.
    assert_eq!(after.len(), before.len(), "{}", shell.app().action_digest());
    for (before, after) in before.iter().zip(&after) {
        assert_close(after.volume_mm3, before.volume_mm3, 1e-9, &after.name);
    }
}

/// A value typed after a pocket sets its depth again. It was refused, lately with the
/// message about a group nobody had opened.
#[test]
fn a_value_typed_after_a_pocket_sets_its_depth_again() {
    for opened in [false, true] {
        let (_directory, mut shell, world) = grouped(turn(30.0), Transform::identity());
        if opened {
            open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
        }
        draw(&mut shell, Key::C, placed(world, 40.0, 25.0, 20.0));
        let (area, _, _) = drawn_outline(&shell);
        let undo_steps = shell.app().undo_step_count();
        shell.press_key(Key::P);
        for depth in [5.0, 8.0, 3.0] {
            let what = format!("opened={opened} {depth}");
            typed(&mut shell, &format!("-{depth}"));
            let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
            assert_eq!(solids.len(), 2, "{what}: {}", shell.app().action_digest());
            for solid in &solids {
                assert_close(solid.volume_mm3, BOX_MM3 - area * depth, 1e-6, &what);
            }
            assert_eq!(shell.app().undo_step_count(), undo_steps + 1, "{what}");
        }
        let revision = shell.app().document_snapshot().revision_id();
        typed(&mut shell, "0");
        assert_eq!(shell.app().document_snapshot().revision_id(), revision);
        assert_eq!(
            shell.app().action_digest(),
            shell.catalog().text("digest-push-pull-invalid-distance")
        );
    }
}

/// Hides the selected part and closes the menu, which else takes the next click.
fn hide(shell: &mut Shell) {
    shell.click_menu_command("menu-view", AppCommand::Hide);
    shell.close_menu("menu-view");
}

/// A hidden part is neither cut nor pushed, and the message says that it is hidden.
#[test]
fn a_hidden_part_is_not_cut_and_not_pushed() {
    let (_directory, mut shell, world) = grouped(turn(30.0), Transform::identity());
    open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
    let middle = placed(world, 40.0, 25.0, 20.0);
    draw(&mut shell, Key::C, middle);
    let (area, _, _) = drawn_outline(&shell);
    shell.press_key(Key::Space);
    click(&mut shell, placed(world, 70.0, 45.0, 20.0));
    hide(&mut shell);
    shell.press_key(Key::P);
    typed(&mut shell, "5");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("error-push-pull-hidden")
    );
    click(&mut shell, middle);
    typed(&mut shell, "-5");
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    assert_eq!(solids.len(), 3, "{}", shell.app().action_digest());
    for solid in &solids {
        let board = solid.name.starts_with("Board");
        let expected = if board { BOX_MM3 } else { area * 5.0 };
        assert_close(solid.volume_mm3, expected, 1e-4, &solid.name);
    }
}

/// The same in a document a program owns: a part outside the opened group is named and left
/// alone, a hidden one is not written a pocket.
#[test]
fn a_program_part_outside_the_opened_group_or_hidden_is_not_cut() {
    const PROGRAM: &str = "a = box(\"a\", (100, 60, 20))\n\
        b = box(\"b\", (90, 60, 20), at=(150, 0, 0))\ngroup(\"G\", [b])\n";
    let sizes = [("a", BOX_MM3), ("b", 90.0 * 60.0 * 20.0)];
    let assert_solids = |shell: &Shell, cut: &[(&str, f64)], what: &str| {
        let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
        for (name, full) in sizes {
            let solid = solids.iter().find(|solid| solid.name == name).unwrap();
            let less = cut.iter().filter(|(part, _)| *part == name);
            let less = less.map(|(_, volume)| volume).sum::<f64>();
            assert_close(solid.volume_mm3, full - less, 1e-6, what);
        }
        solids.len()
    };
    let on_a = v(40.0, 25.0, 20.0);

    let mut shell = program_document(PROGRAM, 2);
    open_groups(&mut shell, v(200.0, 45.0, 20.0), 1);
    draw(&mut shell, Key::R, on_a);
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    let refused = shell.catalog().format(
        "error-drawn-shape-part-outside-context",
        &std::collections::BTreeMap::from([("part", "a".to_owned())]),
    );
    assert_eq!(shell.app().action_digest(), refused);
    assert_eq!(assert_solids(&shell, &[], "refused"), 2);
    leave_groups(&mut shell);
    shell.press_key(Key::P);
    click(&mut shell, on_a);
    typed(&mut shell, "-5");
    assert_eq!(assert_solids(&shell, &[("a", 2000.0)], "left"), 2);

    let mut shell = program_document(PROGRAM, 2);
    draw(&mut shell, Key::R, on_a);
    shell.press_key(Key::Space);
    click(&mut shell, v(90.0, 50.0, 20.0));
    hide(&mut shell);
    shell.press_key(Key::P);
    click(&mut shell, on_a);
    typed(&mut shell, "-5");
    let made = assert_solids(&shell, &[], "hidden");
    assert_eq!(made, 3, "{}", shell.app().action_digest());
}

/// A placement that makes what it places `x`, `y` and `z` times as large.
fn scaled(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_matrix([
        x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

/// R1223og-PP-18: the shape is cut where and as large as it is drawn, whatever the scale
/// of the group. A part of its own appeared inside the board instead.
#[test]
fn a_shape_on_a_part_of_a_scaled_group_is_cut_as_large_as_it_is_drawn() {
    let placements = [
        ("twice", scaled(2.0, 2.0, 2.0), Transform::identity(), 2.0),
        ("half", scaled(0.5, 0.5, 0.5), Transform::identity(), 0.5),
        (
            "turned and mirrored",
            turn(30.0).compose(mirror_x()),
            scaled(1.5, 1.5, 1.5),
            1.5,
        ),
    ];
    for (case, inner, outer, scale) in placements {
        let scale: f64 = scale;
        for (tool, open) in [(Key::R, false), (Key::C, false), (Key::C, true)] {
            let what = format!("{case} {tool:?} in an open group: {open}");
            let (_directory, mut shell, world) = grouped(inner, outer);
            if open {
                open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
            }
            draw(&mut shell, tool, placed(world, 50.0, 30.0, 20.0));
            let (_, outline, _) = drawn_outline(&shell);
            // The world area: the drawing itself may be scaled.
            let side = if tool == Key::R { 20.0 } else { 16.0 };
            let area = if tool == Key::R {
                side * side
            } else {
                std::f64::consts::PI * side * side / 4.0
            };
            shell.press_key(Key::P);
            typed(&mut shell, "-5");
            let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
            let digest = shell.app().action_digest().to_owned();
            assert_eq!(solids.len(), 2, "{what}: {digest}");
            for solid in &solids {
                let expected = BOX_MM3 - area * 5.0 / scale.powi(3);
                assert_close(solid.volume_mm3, expected, 1e-4, &what);
            }
            let floor_z = outline[0][2] - 5.0;
            let under = outline.map(|[x, y, _]| [x, y, floor_z]);
            let floor = solids.iter().find_map(|solid| {
                let inside = |point: &&[f64; 3]| {
                    (point[2] - floor_z).abs() < 1e-6
                        && (0..2).all(|axis| {
                            point[axis] > under[0][axis] - 0.1 && point[axis] < under[1][axis] + 0.1
                        })
                };
                let floor: Vec<_> = solid.points.iter().filter(inside).copied().collect();
                bounds_of(&floor)
            });
            let floor = floor.unwrap_or_else(|| panic!("{what}: no pocket floor"));
            assert_same_bounds(floor, under, 0.1, &what);
        }
    }
}

#[test]
fn a_shape_on_a_part_of_an_unevenly_stretched_group_is_refused_by_name() {
    let (_directory, mut shell, world) = grouped(scaled(2.0, 1.0, 1.0), Transform::identity());
    draw(&mut shell, Key::R, placed(world, 40.0, 25.0, 20.0));
    let before = shell.app().canonical_digest();
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert_eq!(shell.app().canonical_digest(), before);
    let part = shell.app().action_digest().contains("Board 1");
    assert!(part, "{}", shell.app().action_digest());
}

/// R1223og-MV-16: the part pulled from a shape drawn in an open group of a program is
/// written into that group.
#[test]
fn a_solid_pulled_in_an_open_group_of_a_program_belongs_to_the_group() {
    let source = "a = box(\"a\", (100, 60, 20))\nb = box(\"b\", (100, 60, 20), at=(150, 0, 0))\n\
        group(\"G\", [a, b])\n";
    let mut shell = program_document(source, 2);
    open_groups(&mut shell, v(70.0, 45.0, 20.0), 1);
    let steps = shell.app().undo_step_count();
    draw(&mut shell, Key::R, v(50.0, 110.0, 0.0));
    shell.press_key(Key::P);
    typed(&mut shell, "12");
    let snapshot = shell.app().document_snapshot();
    assert_eq!(
        snapshot.occurrences().count(),
        3,
        "{}",
        shell.app().action_digest()
    );
    let group = snapshot.groups().next().unwrap();
    assert_eq!(group.name(), "G");
    for part in snapshot.occurrences() {
        assert_eq!(part.parent(), Some(group.id()), "{}", part.name());
    }
    assert!(program_owns_the_document(&shell));
    assert!(shell.app().undo_step_count() <= steps + 2);
}

/// Grouping parts of a program by hand takes the document over from the program,
/// so a part pulled in the new group is made there and not written at the top level.
#[test]
fn a_solid_pulled_in_a_hand_made_group_in_a_program_group_stays_in_it() {
    let source = "a = box(\"a\", (100, 60, 20))\nb = box(\"b\", (100, 60, 20), at=(150, 0, 0))\n\
        c = box(\"c\", (100, 60, 20), at=(0, 200, 0))\ngroup(\"G\", [a, b, c])\n";
    let mut shell = program_document(source, 3);
    open_groups(&mut shell, v(70.0, 45.0, 20.0), 1);
    let at = |shell: &Shell, x| shell.app().viewport_position(v(x, 45.0, 20.0)).unwrap();
    let (a, b) = (at(&shell, 70.0), at(&shell, 220.0));
    shell.click_at(a);
    shell.click_at_with(b, harness::shift());
    shell.key(Key::G, harness::ctrl());
    assert!(!program_owns_the_document(&shell));
    shell.double_click_at(a);
    assert_eq!(shell.app().edit_context_depth(), 2);
    draw(&mut shell, Key::R, v(50.0, 110.0, 0.0));
    shell.press_key(Key::P);
    typed(&mut shell, "12");
    let snapshot = shell.app().document_snapshot();
    let said = shell.app().action_digest();
    assert_eq!(snapshot.occurrences().count(), 4, "{said}");
    let inner = (snapshot.groups())
        .find(|group| group.parent().is_some())
        .unwrap();
    let inside = (snapshot.occurrences()).filter(|part| part.parent() == Some(inner.id()));
    assert_eq!(inside.count(), 3, "{said}");
}
