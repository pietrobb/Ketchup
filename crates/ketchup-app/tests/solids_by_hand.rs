//! Solids made by hand from drawn shapes and picked edges: the window is
//! driven like a user does and every result is evaluated again from the
//! document by the exact worker, so its volume and bounds count, not what the
//! status line says (review 2026-12-23 og, steps 2 and 3).

use crate::group_shapes_ui::drawn_outlines;
use crate::harness;

use eframe::egui::{Key, Pos2};
use harness::Shell;
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_application::evaluation::{publish_exact_products, start_exact_evaluation};
use ketchup_geometry::sketch::{
    PrincipalPlane, SketchEntity, SketchEntityId, SketchSpec, WorkplaneFrame, WorkplaneSpec,
    WorkplaneSupport,
};
use ketchup_interaction::Vec3;
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, FeatureId, FeatureKind,
    OccurrenceId, RuleProgramSource, Snapshot, Transform,
};
use ketchup_model::exact_product::{ExactBodyPackage, ExactResultRegistry};
use ketchup_model::persistence::ContainerData;
use std::f64::consts::PI;

pub(crate) type Bounds = [[f64; 3]; 2];

pub(crate) fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

pub(crate) fn worker() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_ketchup-performance-exact-worker"))
}

/// Lets every exact solid of the window arrive.
pub(crate) fn idle(shell: &mut Shell) {
    let done = shell.wait_until(|shell| {
        shell.settle();
        !shell.app().exact_evaluation_running()
    });
    assert!(done, "the exact solids did not arrive");
}

/// The window as shipped, holding the default 100 x 60 x 20 box.
pub(crate) fn boxed_with(dialogs: ScriptedFileDialogs) -> Shell {
    boxed_in(Shell::with_dialogs(dialogs.always_discard()))
}

fn boxed_in(mut shell: Shell) -> Shell {
    shell.app_mut().set_manual_cad_tools_visible(false);
    shell.app_mut().connect_exact_worker(worker()).unwrap();
    let ready = shell.wait_until(|shell| {
        shell.settle();
        shell.app().exact_render_body_count() == 1
    });
    assert!(ready, "the default box has an exact solid");
    shell
}

pub(crate) fn boxed() -> Shell {
    boxed_with(ScriptedFileDialogs::new())
}

/// The default box in the Slovak window.
fn slovak_box() -> Shell {
    boxed_in(Shell::with_catalog_and_dialogs(
        ketchup_interaction::LocaleCatalog::slovak(),
        ScriptedFileDialogs::new().always_discard(),
    ))
}

pub(crate) fn empty() -> Shell {
    emptied(boxed())
}

fn emptied(mut shell: Shell) -> Shell {
    shell.click_menu_command("menu-file", AppCommand::New);
    idle(&mut shell);
    shell
}

/// The status line of a solid that was not made: the message `key` of the window's language and
/// nothing else, so no words of the kernel. Review 2026-12-23 og, SE-16.
fn refused(shell: &Shell, key: &str, largest: Option<&str>) -> String {
    let largest = largest.map(|value| ("largest", value.to_owned()));
    let reason = shell.catalog().format(key, &largest.into_iter().collect());
    shell.catalog().format(
        "digest-exact-refused",
        &std::collections::BTreeMap::from([("reason", reason)]),
    )
}

/// The default box, made by a program that owns the document.
pub(crate) fn program_box() -> Shell {
    program_document("box(\"part\", (100, 60, 20))\n", 1)
}

/// The document of the program `source`, which makes `parts` parts of different sizes.
pub(crate) fn program_document(source: &str, parts: usize) -> Shell {
    program_document_of(source, parts, parts)
}

/// The same where only `solids` of the `parts` are solid.
pub(crate) fn program_document_of(source: &str, parts: usize, solids: usize) -> Shell {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.ketchup");
    let mut session = ketchup_application::DocumentSession::new(Default::default());
    session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "part.star".into(),
                source: source.into(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap();
    session.save(&path, Default::default()).unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new().queue_open(&path));
    // The window keeps saving its recovery copy beside the file.
    std::mem::forget(directory);
    shell.click_menu_command("menu-file", AppCommand::Open);
    let ready = shell.wait_until(|shell| {
        shell.settle();
        shell.app().document_snapshot().occurrences().count() == parts
            && !shell.app().exact_evaluation_running()
            && shell.app().exact_render_body_count() == solids
    });
    assert!(ready, "the program's parts have exact solids");
    shell
}

pub(crate) fn program_owns_the_document(shell: &Shell) -> bool {
    !shell.paints_text(&shell.catalog().text("program-detached-title"))
}

pub(crate) fn at(shell: &Shell, point: Vec3) -> Pos2 {
    let position = shell.app().viewport_position(point).unwrap();
    assert!(shell.viewport_rect().contains(position), "{point:?}");
    position
}

pub(crate) fn point_at(shell: &mut Shell, point: Vec3) {
    let position = at(shell, point);
    shell.move_pointer(position);
    shell.settle();
}

pub(crate) fn click(shell: &mut Shell, point: Vec3) {
    point_at(shell, point);
    let position = at(shell, point);
    shell.click_at(position);
}

pub(crate) fn typed(shell: &mut Shell, value: &str) {
    for character in value.chars() {
        shell.type_text(&character.to_string());
    }
    shell.press_key(Key::Enter);
    idle(shell);
}

/// Volume and world bounds of every solid of the document, evaluated anew;
/// the reason when one of them cannot be evaluated.
pub(crate) fn solids(shell: &Shell) -> Result<Vec<(f64, Bounds)>, String> {
    solids_of(&shell.app().document_snapshot())
}

fn solids_of(snapshot: &Snapshot) -> Result<Vec<(f64, Bounds)>, String> {
    Ok(placed_solids(snapshot)?
        .into_iter()
        .map(|solid| {
            let bounds = bounds_of(&solid.points).unwrap();
            (solid.volume_mm3, bounds)
        })
        .collect())
}

/// Bounds of `points`; `None` without any.
pub(crate) fn bounds_of(points: &[[f64; 3]]) -> Option<Bounds> {
    points
        .iter()
        .map(|point| [*point, *point])
        .reduce(|[low, high], [point, _]| {
            [
                std::array::from_fn(|axis| low[axis].min(point[axis])),
                std::array::from_fn(|axis| high[axis].max(point[axis])),
            ]
        })
}

/// A solid evaluated anew from the document, where it stands in the model.
pub(crate) struct PlacedSolid {
    pub(crate) name: String,
    pub(crate) volume_mm3: f64,
    pub(crate) points: Vec<[f64; 3]>,
}

/// Every solid of the document, parts inside components included.
pub(crate) fn placed_solids(snapshot: &Snapshot) -> Result<Vec<PlacedSolid>, String> {
    placed_solids_of(snapshot, &ContainerData::default())
}

/// [`placed_solids`] of a document that keeps imported files in `container`.
pub(crate) fn placed_solids_of(
    snapshot: &Snapshot,
    container: &ContainerData,
) -> Result<Vec<PlacedSolid>, String> {
    let mut document = DocumentStore::from_snapshot(snapshot).unwrap();
    let (mut render, mut topology) = (
        ExactResultRegistry::default(),
        ExactResultRegistry::default(),
    );
    let task = start_exact_evaluation(
        snapshot.clone(),
        container,
        &render,
        &topology,
        Some(worker()),
        || {},
    );
    let products = task
        .wait(harness::WAIT_DEADLINE)
        .map_err(|error| error.to_string())?;
    let report = publish_exact_products(&mut document, &mut render, &mut topology, &task, products)
        .map_err(|error| error.to_string())?;
    if !report.producers.is_empty() && !report.complete {
        return Err(format!("{report:?}"));
    }
    let snapshot = document.current();
    Ok(snapshot
        .scene_query()
        .into_iter()
        .filter_map(|occurrence| {
            let package = render.get_render(&snapshot, occurrence.definition_id)?;
            let ExactBodyPackage::Graph(graph) = package.as_ref() else {
                return None;
            };
            Some(PlacedSolid {
                name: occurrence.occurrence_name,
                volume_mm3: graph.volume_mm3,
                points: package
                    .vertices()
                    .iter()
                    .map(|vertex| occurrence.transform.transform_point(vertex.position_mm))
                    .collect(),
            })
        })
        .collect())
}

#[track_caller]
pub(crate) fn assert_close(actual: f64, expected: f64, relative: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= expected.abs() * relative,
        "{what}: {actual} instead of {expected}"
    );
}

#[track_caller]
fn assert_span(bounds: Bounds, axis: usize, span: [f64; 2], what: &str) {
    assert!(
        (bounds[0][axis] - span[0]).abs() < 1e-6 && (bounds[1][axis] - span[1]).abs() < 1e-6,
        "{what}: axis {axis} spans {:?} instead of {span:?}",
        [bounds[0][axis], bounds[1][axis]]
    );
}

/// Whether the hint card shows the whole of what the status line says; the
/// status line itself has other fields painted over its end.
pub(crate) fn hint_card_shows(shell: &Shell, status: &str) -> bool {
    shell.paints_text(status)
}

fn occurrences(shell: &Shell) -> usize {
    shell.app().document_snapshot().occurrences().count()
}

/// The point `across` and `up` from the origin in the upright plane of `key`.
pub(crate) fn upright(key: Key, across: f64, up: f64) -> Vec3 {
    if key == Key::ArrowLeft {
        v(across, 0.0, up)
    } else {
        v(0.0, across, up)
    }
}

/// Draws one closed shape of `tool` in the upright plane of `key` on the empty
/// ground and answers its area.
pub(crate) fn draw_upright(shell: &mut Shell, tool: Key, key: Key) -> f64 {
    shell.press_key(tool);
    shell.press_key(key);
    click(shell, upright(key, 0.0, 0.0));
    match tool {
        Key::R => {
            point_at(shell, upright(key, 20.0, 20.0));
            typed(shell, "30;24");
            30.0 * 24.0
        }
        Key::E => {
            click(shell, upright(key, 20.0, 0.0));
            point_at(shell, upright(key, 0.0, 10.0));
            typed(shell, "10");
            PI * 200.0
        }
        Key::N => {
            point_at(shell, upright(key, 15.0, 4.0));
            typed(shell, "15");
            1.5 * 3.0_f64.sqrt() * 225.0
        }
        _ => {
            point_at(shell, upright(key, 15.0, 4.0));
            typed(shell, "15");
            PI * 225.0
        }
    }
}

/// PP-5: an upright circle came out 50 mm long for a typed 20, a clicked
/// polygon was squashed instead of extruded.
#[test]
fn an_upright_shape_is_pulled_by_exactly_the_typed_distance_along_its_own_normal() {
    // The normal of the left-arrow plane points towards -y, of the right-arrow one to +x.
    for (key, axis, normal) in [(Key::ArrowLeft, 1, -1.0_f64), (Key::ArrowRight, 0, 1.0)] {
        for tool in [Key::C, Key::N, Key::E, Key::R] {
            for (distance, clicked) in [(20.0_f64, false), (20.0, true), (-20.0, false)] {
                let what = format!("{tool:?} {key:?} {distance} clicked {clicked}");
                let mut shell = empty();
                let area = draw_upright(&mut shell, tool, key);
                let undo = shell.app().undo_step_count();
                assert_eq!(undo, 1, "{what}: drawn in one step");
                shell.press_key(Key::P);
                if clicked {
                    click(&mut shell, upright(key, 5.0, 4.0));
                }
                typed(&mut shell, &distance.to_string());
                let status = shell.app().action_digest().to_owned();
                assert_eq!(shell.app().undo_step_count(), 2, "{what}: {status}");
                let solids = solids(&shell).unwrap();
                let [(volume, bounds)] = solids[..] else {
                    panic!("{what}: {solids:?} {status}")
                };
                let far = distance * normal;
                assert_span(bounds, axis, [far.min(0.0), far.max(0.0)], &what);
                assert_close(volume, area * 20.0, 2e-3, &what);
            }
        }
    }
}

/// PP-5: the same with the mouse, where the polygon was squashed too, and to
/// the other side of the ground for a circle, which was refused.
#[test]
fn a_shape_follows_the_pointer_along_its_normal_and_goes_below_the_ground() {
    let mut shell = empty();
    let area = draw_upright(&mut shell, Key::N, Key::ArrowLeft);
    shell.press_key(Key::P);
    click(&mut shell, v(5.0, 0.0, 4.0));
    click(&mut shell, v(5.0, -30.0, 4.0));
    idle(&mut shell);
    let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    let length = -bounds[0][1];
    assert_span(bounds, 1, [-length, 0.0], "pulled with the mouse");
    assert!((25.0..35.0).contains(&length), "{length}");
    assert_close(volume, area * length, 1e-6, "pulled with the mouse");

    let mut shell = empty();
    shell.press_key(Key::C);
    click(&mut shell, v(0.0, 0.0, 0.0));
    point_at(&mut shell, v(15.0, 4.0, 0.0));
    typed(&mut shell, "15");
    shell.press_key(Key::P);
    typed(&mut shell, "-10");
    let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_span(bounds, 2, [-10.0, 0.0], "below the ground");
    assert_close(volume, PI * 2250.0, 1e-5, "below the ground");
}

/// DR-2: in an opened group the upright rectangle is one of its parts and cuts
/// into another one.
#[test]
fn an_upright_rectangle_in_an_opened_group_is_pushed_into_its_part() {
    let mut shell = boxed();
    // Two parts make a group.
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert!(shell.app_mut().copy_selected(v(150.0, 0.0, 0.0)));
    idle(&mut shell);
    shell.key(Key::A, harness::ctrl());
    shell.click_menu_command("menu-model", AppCommand::Group);
    idle(&mut shell);
    let top = shell.top_face_centre(1);
    shell.double_click_at(top);
    assert_eq!(shell.app().edit_context_depth(), 1);
    draw_on_front(&mut shell, Key::R);
    let snapshot = shell.app().document_snapshot();
    let group = snapshot.groups().next().unwrap().id();
    assert_eq!(snapshot.occurrences().count(), 3);
    assert!(
        snapshot
            .occurrences()
            .all(|occurrence| occurrence.parent() == Some(group))
    );
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    // The rectangle is used up, and both copies of the part have the pocket.
    let solids = solids(&shell).unwrap();
    assert_eq!(solids.len(), 2, "{}", shell.app().action_digest());
    for (volume, _) in solids {
        assert_close(volume, 119_000.0, 1e-9, "pocket in the group's part");
    }
}

/// PP-5: a side face of a drawn box keeps resizing the box's own profile.
#[test]
fn a_side_of_a_pulled_upright_rectangle_moves_only_that_side() {
    let mut shell = empty();
    draw_upright(&mut shell, Key::R, Key::ArrowLeft);
    shell.press_key(Key::P);
    typed(&mut shell, "20");
    shell.press_key(Key::Space);
    shell.press_key(Key::P);
    click(&mut shell, v(15.0, -10.0, 24.0));
    typed(&mut shell, "6");
    let solids = solids(&shell).unwrap();
    let [(volume, bounds)] = solids[..] else {
        panic!("{solids:?} {}", shell.app().action_digest())
    };
    assert_eq!(
        bounds.map(|p| p.map(f64::round)),
        [[0.0, -20.0, 0.0], [30.0, 0.0, 30.0]]
    );
    assert_close(volume, 30.0 * 20.0 * 30.0, 1e-6, "raised top");
}

/// Draws a shape on the front face of the default box: `tool` R, C or L.
pub(crate) fn draw_on_front(shell: &mut Shell, tool: Key) -> f64 {
    shell.press_key(tool);
    if tool == Key::L {
        // Corners and middles of the front face, so the loop lies on it.
        for point in [
            v(0.0, 0.0, 20.0),
            v(100.0, 0.0, 20.0),
            v(50.0, 0.0, 0.0),
            v(0.0, 0.0, 20.0),
        ] {
            click(shell, point);
        }
        idle(shell);
        return 1000.0;
    }
    shell.press_key(Key::ArrowLeft);
    if tool == Key::R {
        click(shell, v(40.0, 0.0, 5.0));
        point_at(shell, v(60.0, 0.0, 15.0));
        typed(shell, "20;10");
        200.0
    } else {
        click(shell, v(50.0, 0.0, 10.0));
        point_at(shell, v(56.0, 0.0, 10.0));
        typed(shell, "6");
        PI * 36.0
    }
}

/// DR-2, DR-14, PP-5: a shape on the side of a part is pushed in and pulled
/// out right after drawing, also with the pointer resting on the part's face.
#[test]
fn a_shape_on_the_side_of_a_part_is_pushed_in_and_pulled_out() {
    for tool in [Key::R, Key::C, Key::L] {
        for clicked in [false, true] {
            let mut shell = boxed();
            let area = draw_on_front(&mut shell, tool);
            if clicked {
                // The pointer leaves the shape before the tool is taken.
                point_at(&mut shell, v(-40.0, 0.0, 0.0));
            }
            shell.press_key(Key::P);
            if clicked {
                click(&mut shell, v(50.0, 0.0, 10.0));
            }
            typed(&mut shell, "-5");
            let what = format!(
                "{tool:?} -5 clicked {clicked}: {}",
                shell.app().action_digest()
            );
            assert_eq!(occurrences(&shell), 1, "{what}: the shape is used up");
            let pushed = solids(&shell).unwrap();
            let [(volume, bounds)] = pushed[..] else {
                panic!("{what}: {pushed:?}")
            };
            assert_span(bounds, 1, [0.0, 60.0], &what);
            assert_close(volume, 120_000.0 - area * 5.0, 1e-5, &what);
        }

        let mut shell = boxed();
        let area = draw_on_front(&mut shell, tool);
        shell.press_key(Key::P);
        typed(&mut shell, "10");
        let what = format!("{tool:?} +10: {}", shell.app().action_digest());
        let mut pulled = solids(&shell).unwrap();
        pulled.sort_by(|a, b| a.0.total_cmp(&b.0));
        let [(volume, bounds), (part, _)] = pulled[..] else {
            panic!("{what}: {pulled:?}")
        };
        assert_span(bounds, 1, [-10.0, 0.0], &what);
        assert_close(volume, area * 10.0, 2e-3, &what);
        assert_close(part, 120_000.0, 1e-9, &what);
    }
}

/// The window with a file open whose upright rectangle is still a workplane and
/// a sketch.
fn old_rectangle() -> Shell {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("old-rectangle.ketchup");
    let corners = [[0.0, 0.0], [30.0, 0.0], [30.0, 24.0], [0.0, 24.0]];
    let feature = |id, kind| CanonicalCommand::CreateFeature {
        id: FeatureId(id),
        definition_id: DefinitionId(1),
        name: format!("feature {id}"),
        kind,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Rectangle".into(),
            },
            feature(
                1,
                FeatureKind::Workplane(WorkplaneSpec {
                    support: WorkplaneSupport::Principal(PrincipalPlane::Xz),
                    frame: WorkplaneFrame::principal(PrincipalPlane::Xz),
                }),
            ),
            feature(
                2,
                FeatureKind::Sketch(SketchSpec {
                    workplane: FeatureId(1),
                    entities: (0..4)
                        .map(|index| SketchEntity::Line {
                            id: SketchEntityId(index as u64 + 1),
                            start_mm: corners[index],
                            end_mm: corners[(index + 1) % 4],
                        })
                        .collect(),
                    constraints: Vec::new(),
                }),
            ),
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1),
                definition_id: DefinitionId(1),
                name: "Rectangle #1".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    ketchup_model::persistence::save_atomic(&path, &document.current()).unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new().queue_open(&path));
    // The window keeps saving its recovery copy beside the file.
    std::mem::forget(directory);
    shell.click_menu_command("menu-file", AppCommand::Open);
    idle(&mut shell);
    shell
}

/// DR-2: a file whose upright rectangle is still a workplane and a sketch
/// opens and pulls as before.
#[test]
fn an_upright_rectangle_of_an_older_file_still_pulls() {
    let mut shell = old_rectangle();
    shell.press_key(Key::P);
    click(&mut shell, v(15.0, 0.0, 12.0));
    typed(&mut shell, "20");
    let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_span(bounds, 1, [-20.0, 0.0], "old rectangle");
    assert_close(volume, 30.0 * 24.0 * 20.0, 1e-9, "old rectangle");
}

/// DR-8: the drawn shapes that detached the program from its document.
#[test]
fn drawing_an_upright_rectangle_or_a_line_loop_leaves_the_program_in_charge() {
    for looped in [false, true] {
        let mut shell = program_box();
        if looped {
            shell.press_key(Key::L);
            for point in [
                v(20.0, 10.0, 20.0),
                v(60.0, 10.0, 20.0),
                v(60.0, 40.0, 20.0),
                v(20.0, 10.0, 20.0),
            ] {
                click(&mut shell, point);
            }
        } else {
            draw_on_front(&mut shell, Key::R);
        }
        idle(&mut shell);
        assert_eq!(occurrences(&shell), 2, "{}", shell.app().action_digest());
        assert!(program_owns_the_document(&shell), "loop {looped}");
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        let what = format!("loop {looped}: {}", shell.app().action_digest());
        assert_eq!(occurrences(&shell), 1, "{what}");
        assert!(program_owns_the_document(&shell), "{what}");
        let cut = if looped { 600.0 } else { 200.0 };
        let [(volume, _)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        assert_close(volume, 120_000.0 - cut * 5.0, 1e-5, &what);
    }
}

fn finish(shell: &mut Shell, command: AppCommand, value: &str) {
    shell.press_key(Key::Space);
    let picked = if command == AppCommand::Shell {
        v(50.0, 30.0, 20.0)
    } else {
        v(50.0, 0.0, 20.0)
    };
    click(shell, picked);
    shell.click_menu_command("menu-model", command);
    typed(shell, value);
}

/// PP-1: a radius that does not fit was reported as done and the part vanished.
#[test]
fn a_finish_the_exact_worker_refuses_commits_nothing_and_says_why() {
    let (round, chamfer) = ("error-exact-round-largest", "error-exact-chamfer-largest");
    for (program, command, value, key, largest) in [
        (false, AppCommand::Fillet, "30", round, Some("19.9")),
        (false, AppCommand::Fillet, "1000", round, Some("19.9")),
        (false, AppCommand::Chamfer, "2000", chamfer, Some("19.9")),
        (false, AppCommand::Chamfer, "30", chamfer, Some("19.9")),
        (false, AppCommand::Shell, "40", "error-exact-shell", None),
        (true, AppCommand::Fillet, "30", round, Some("19.9")),
    ] {
        let mut shell = if program { program_box() } else { slovak_box() };
        let before = shell.app().canonical_digest();
        let undo = shell.app().undo_step_count();
        finish(&mut shell, command, value);
        let status = shell.app().action_digest().to_owned();
        let what = format!("{command:?} {value} program {program}: {status}");
        assert_eq!(shell.app().canonical_digest(), before, "{what}");
        assert_eq!(shell.app().undo_step_count(), undo, "{what}");
        assert_eq!(shell.app().exact_render_body_count(), 1, "{what}");
        assert_eq!(shell.app().value_input(), value, "{what}: the value stays");
        assert!(program_owns_the_document(&shell), "{what}");
        assert!(hint_card_shows(&shell, &status), "{what}: shown");
        if program {
            // The program refuses its own line first and names the value that fits.
            assert!(status.contains("less than 19.99 mm"), "{what}");
        } else {
            assert_eq!(status, refused(&shell, key, largest), "{what}");
        }

        // The tool is still open on the same edge: the value it names is applied.
        if let Some(largest) = largest {
            typed(&mut shell, largest);
            let what = format!("then {largest}: {}", shell.app().action_digest());
            assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
            let [(volume, _)] = solids(&shell).unwrap()[..] else {
                panic!("{what}")
            };
            let corner = if command == AppCommand::Fillet {
                1.0 - PI / 4.0
            } else {
                0.5
            };
            let removed = 19.9 * 19.9 * corner * 100.0;
            assert_close(volume, 120_000.0 - removed, 1e-5, &what);
        }
    }
}

/// A worker that greets and then never answers.
#[cfg(unix)]
pub(crate) fn hanging_worker(directory: &std::path::Path) -> std::path::PathBuf {
    greeting_worker(directory, "hanging-worker", "; exec sleep 20")
}

/// A worker that greets and ends when it is asked for something.
#[cfg(unix)]
pub(crate) fn quitting_worker(directory: &std::path::Path) -> std::path::PathBuf {
    greeting_worker(directory, "quitting-worker", "; exec head -c 1 >/dev/null")
}

/// Only the greeting reaches the real worker, then its input does what `onward` says.
#[cfg(unix)]
fn greeting_worker(directory: &std::path::Path, name: &str, onward: &str) -> std::path::PathBuf {
    use ketchup_scheduler::protocol::{MAX_REQUEST_FRAME_BYTES, WorkerRequest, encode_frame};
    use std::os::unix::fs::PermissionsExt as _;
    let greeting = encode_frame(&WorkerRequest::Hello, MAX_REQUEST_FRAME_BYTES).unwrap();
    let path = directory.join(name);
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\n(head -c {}{onward}) | '{}'\n",
            greeting.len(),
            worker().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A worker that starts once the file `go` is in `directory`.
#[cfg(unix)]
pub(crate) fn gated_worker(directory: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = directory.join("gated-worker");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.02; done\nexec '{}'\n",
            directory.join("go").display(),
            worker().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// PP-1: a solid the worker did not finish in time was committed as done, and
/// the part disappeared.
#[cfg(unix)]
#[test]
fn a_solid_the_exact_worker_does_not_finish_commits_nothing_and_says_so() {
    let directory = tempfile::tempdir().unwrap();
    for (program, pocket) in [(false, false), (true, false), (false, true)] {
        let mut shell = if program { program_box() } else { boxed() };
        if pocket {
            draw_on_front(&mut shell, Key::R);
            shell.press_key(Key::P);
        } else {
            click(&mut shell, v(50.0, 0.0, 20.0));
            shell.click_menu_command("menu-model", AppCommand::Fillet);
        }
        let before = shell.app().canonical_digest();
        let undo = shell.app().undo_step_count();
        shell
            .app_mut()
            .headless_force_exact_worker_path(hanging_worker(directory.path()));
        shell
            .app_mut()
            .headless_set_exact_confirmation_wait(std::time::Duration::from_secs(2));
        let value = if pocket { "-5" } else { "5" };
        typed(&mut shell, value);
        let status = shell.app().action_digest().to_owned();
        let what = format!("program {program} pocket {pocket}: {status}");
        assert_eq!(shell.app().canonical_digest(), before, "{what}");
        assert_eq!(shell.app().undo_step_count(), undo, "{what}");
        assert_eq!(shell.app().exact_render_body_count(), 1, "{what}");
        assert_eq!(shell.app().value_input(), value, "{what}: the value stays");
        assert_eq!(
            status,
            shell.catalog().format(
                "digest-exact-refused",
                &std::collections::BTreeMap::from([(
                    "reason",
                    shell.catalog().text("error-exact-out-of-time")
                )]),
            )
        );
        assert!(hint_card_shows(&shell, &status), "{what}: shown");

        // With a worker that answers, the same value typed again is applied.
        shell.app_mut().headless_force_exact_worker_path(worker());
        shell
            .app_mut()
            .headless_set_exact_confirmation_wait(harness::WAIT_DEADLINE);
        typed(&mut shell, value);
        let what = format!("{what}, then: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let [(volume, _)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        let removed = if pocket {
            1000.0
        } else {
            (25.0 - PI * 25.0 / 4.0) * 100.0
        };
        assert_close(volume, 120_000.0 - removed, 1e-5, &what);
    }
}

const SPLINE: [[f64; 2]; 4] = [[70.0, 30.0], [50.0, 50.0], [30.0, 30.0], [50.0, 10.0]];

fn draw_spline(shell: &mut Shell, points: &[[f64; 2]], z: f64) {
    shell.press_key(Key::S);
    for [x, y] in points {
        click(shell, v(*x, *y, z));
    }
    shell.press_key(Key::Enter);
    idle(shell);
}

/// PP-2: a pocket from a closed spline removed the whole part from view, and
/// alone it answered that the model had changed.
#[test]
fn a_closed_spline_is_pushed_into_a_part_and_pulled_on_its_own() {
    let mut areas = Vec::new();
    for clicked in [false, true] {
        let mut shell = boxed();
        draw_spline(&mut shell, &SPLINE, 20.0);
        shell.press_key(Key::P);
        if clicked {
            click(&mut shell, v(55.0, 28.0, 20.0));
        }
        typed(&mut shell, "-5");
        let what = format!("clicked {clicked}: {}", shell.app().action_digest());
        assert_eq!(occurrences(&shell), 1, "{what}");
        let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        assert_span(bounds, 2, [0.0, 20.0], &what);
        areas.push((120_000.0 - volume) / 5.0);

        let mut shell = empty();
        draw_spline(&mut shell, &SPLINE, 0.0);
        shell.press_key(Key::P);
        if clicked {
            click(&mut shell, v(55.0, 28.0, 0.0));
        }
        typed(&mut shell, "20");
        let what = format!("alone clicked {clicked}: {}", shell.app().action_digest());
        let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        assert_span(bounds, 2, [0.0, 20.0], &what);
        // The curve runs through every placed point.
        for (axis, span) in [[30.0, 70.0], [10.0, 50.0]].into_iter().enumerate() {
            // A click lands within a tenth of a micrometre.
            assert!(
                (bounds[0][axis] - span[0]).abs() < 1e-4
                    && (bounds[1][axis] - span[1]).abs() < 1e-4,
                "{what}: {bounds:?}"
            );
        }
        areas.push(volume / 20.0);
    }
    // The smooth curve through four points on a circle of radius 20 leaves each
    // along the circle with control points 10 away, which encloses 3.05 r².
    for area in &areas {
        assert_close(*area, 3.05 * 400.0, 1e-5, "one outline");
    }
}

/// PP-2: a shape crossing itself has no solid; the part it lies on stays.
#[test]
fn a_shape_the_exact_worker_cannot_cut_leaves_the_part_and_says_why() {
    for (on_part, program, distance) in [
        (true, false, "-5"),
        (true, true, "-5"),
        (false, false, "20"),
    ] {
        let mut shell = match (on_part, program) {
            (true, true) => program_box(),
            (true, false) => slovak_box(),
            (false, _) => emptied(slovak_box()),
        };
        let z = if on_part { 20.0 } else { 0.0 };
        draw_spline(
            &mut shell,
            &[[20.0, 10.0], [70.0, 45.0], [70.0, 10.0], [20.0, 45.0]],
            z,
        );
        let undo = shell.app().undo_step_count();
        shell.press_key(Key::P);
        typed(&mut shell, distance);
        let status = shell.app().action_digest().to_owned();
        assert_eq!(shell.app().undo_step_count(), undo, "{status}");
        assert_eq!(
            shell.app().exact_render_body_count(),
            usize::from(on_part),
            "{status}"
        );
        assert_eq!(shell.app().value_input(), distance, "{status}");
        assert_eq!(status, refused(&shell, "error-exact-outline", None));
        assert!(hint_card_shows(&shell, &status), "{status}");
    }
}

/// PP-2: a file from before splines were stored as cubics opens, and
/// Push/Pull names the spline instead of claiming that the model changed.
#[test]
fn an_old_spline_profile_opens_and_push_pull_names_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("old-spline.ketchup");
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Spline".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: DefinitionId(1),
                name: "Spline".into(),
                kind: FeatureKind::closed_spline(&SPLINE),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1),
                definition_id: DefinitionId(1),
                name: "Spline #1".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    ketchup_model::persistence::save_atomic(&path, &document.current()).unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new().queue_open(&path));
    shell.click_menu_command("menu-file", AppCommand::Open);
    idle(&mut shell);
    assert_eq!(occurrences(&shell), 1);
    assert!(shell.app_mut().headless_select_occurrence(OccurrenceId(1)));
    shell.press_key(Key::P);
    typed(&mut shell, "20");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("error-drawn-shape-spline")
    );
    assert_eq!(shell.app().undo_step_count(), 0);
}

/// PP-13: Revolve refused every upright profile, so nothing could be turned
/// about a standing axis.
#[test]
fn an_upright_profile_is_revolved_about_an_axis_in_its_own_plane() {
    for key in [Key::ArrowLeft, Key::ArrowRight] {
        let mut shell = empty();
        shell.press_key(Key::R);
        shell.press_key(key);
        click(&mut shell, upright(key, 10.0, 0.0));
        point_at(&mut shell, upright(key, 20.0, 20.0));
        typed(&mut shell, "10;30");
        let undo = shell.app().undo_step_count();
        shell.click_menu_command("menu-model", AppCommand::Revolve);
        click(&mut shell, upright(key, 0.0, 0.0));
        click(&mut shell, upright(key, 0.0, 30.0));
        typed(&mut shell, "360");
        let what = format!("{key:?}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        let inner = shell.app().document_snapshot();
        assert_eq!(inner.occurrences().count(), 1);
        assert_span(bounds, 2, [0.0, 30.0], &what);
        assert_close(volume, PI * 300.0 * 30.0, 2e-2, &what);
    }
}

/// PP-13: a selected profile that is not taken says why.
#[test]
fn offset_and_revolve_say_why_a_selected_profile_is_not_taken() {
    let mut shell = empty();
    shell.press_key(Key::L);
    click(&mut shell, v(0.0, 0.0, 0.0));
    click(&mut shell, v(40.0, 0.0, 0.0));
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
    assert!(shell.app_mut().headless_select_occurrence(OccurrenceId(1)));
    shell.press_key(Key::F);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("command-unavailable-open-outline")
    );
}

/// PP-13: a drawn outline picked in the outliner, not in the view, was called
/// no selection at all.
#[test]
fn offset_and_revolve_take_an_outline_selected_as_a_part() {
    for revolve in [false, true] {
        let mut shell = empty();
        shell.press_key(Key::R);
        shell.press_key(Key::ArrowLeft);
        click(&mut shell, v(10.0, 0.0, 0.0));
        point_at(&mut shell, v(20.0, 0.0, 20.0));
        typed(&mut shell, "10;30");
        shell.press_key(Key::Space);
        let part = shell
            .app()
            .document_snapshot()
            .occurrences()
            .next()
            .unwrap()
            .id();
        assert!(shell.app_mut().headless_select_occurrence(part));
        shell.settle();
        let undo = shell.app().undo_step_count();
        if revolve {
            shell.click_menu_command("menu-model", AppCommand::Revolve);
            click(&mut shell, v(0.0, 0.0, 0.0));
            click(&mut shell, v(0.0, 0.0, 30.0));
            typed(&mut shell, "360");
        } else {
            shell.press_key(Key::F);
            typed(&mut shell, "5");
        }
        let what = format!("revolve {revolve}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        if revolve {
            let [(volume, _)] = solids(&shell).unwrap()[..] else {
                panic!("{what}")
            };
            assert_close(volume, PI * 300.0 * 30.0, 2e-2, &what);
        } else {
            let grown = 300.0 + 80.0 * 5.0 + PI * 25.0;
            assert_close(drawn_outlines(&shell)[1].0, grown, 1e-6, &what);
        }
    }
}

/// PP-13: an outline an older version stored as a sketch is an outline, not a part.
#[test]
fn offset_and_revolve_name_an_outline_stored_as_a_sketch() {
    let mut shell = old_rectangle();
    for clicked in [true, false] {
        if clicked {
            click(&mut shell, v(15.0, 0.0, 12.0));
        } else {
            assert!(shell.app_mut().headless_select_occurrence(OccurrenceId(1)));
        }
        shell.press_key(Key::F);
        assert_eq!(
            shell.app().action_digest(),
            shell.catalog().text("command-unavailable-sketch-outline"),
            "clicked {clicked}"
        );
    }
}

/// A refusal of the kernel names what to change, not only what failed inside.
#[test]
fn a_refused_revolve_says_what_to_change() {
    let mut shell = emptied(slovak_box());
    shell.press_key(Key::L);
    for [x, y] in [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 10.0],
        [10.0, 10.0],
        [10.0, 40.0],
        [0.0, 40.0],
        [0.0, 0.0],
    ] {
        click(&mut shell, v(x, y, 0.0));
    }
    idle(&mut shell);
    let undo = shell.app().undo_step_count();
    shell.click_menu_command("menu-model", AppCommand::Revolve);
    // The axis runs through the outline.
    click(&mut shell, v(5.0, 0.0, 0.0));
    click(&mut shell, v(5.0, 40.0, 0.0));
    typed(&mut shell, "360");
    let status = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo, "{status}");
    assert_eq!(status, refused(&shell, "error-exact-revolve", None));
    assert!(hint_card_shows(&shell, &status), "{status}");
}

/// R1223og-PP-4: beside a shape just drawn the pointer rests on the face under it, and
/// Push/Pull still takes the shape.
#[test]
fn push_pull_takes_the_shape_just_drawn_with_the_pointer_beside_it() {
    let mut shell = boxed();
    shell.click_command(AppCommand::Polygon);
    click(&mut shell, v(50.0, 30.0, 20.0));
    point_at(&mut shell, v(56.0, 30.0, 20.0));
    typed(&mut shell, "6");
    let beside = at(&shell, v(56.0, 30.0, 20.0)) + eframe::egui::Vec2::new(10.0, 0.0);
    shell.move_pointer(beside);
    shell.settle();
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    let what = shell.app().action_digest().to_owned();
    let [(volume, bounds)] = solids(&shell).unwrap()[..] else {
        panic!("{what}")
    };
    assert_span(bounds, 2, [0.0, 20.0], &what);
    let hexagon = 1.5 * 3.0_f64.sqrt() * 36.0;
    assert_close(volume, 120_000.0 - hexagon * 5.0, 1e-5, &what);
}

/// R1223og-PP-8: Enter confirms the value a solid tool offers, as it confirms every
/// other preview.
#[test]
fn enter_confirms_the_value_a_solid_tool_offers() {
    for (command, expected) in [
        (AppCommand::Fillet, 120_000.0 - (1.0 - PI / 4.0) * 100.0),
        (AppCommand::Chamfer, 120_000.0 - 0.5 * 100.0),
        // Open at the top, 2 mm of wall.
        (AppCommand::Shell, 120_000.0 - 96.0 * 56.0 * 18.0),
    ] {
        let mut shell = boxed();
        let picked = if command == AppCommand::Shell {
            v(50.0, 30.0, 20.0)
        } else {
            v(50.0, 0.0, 20.0)
        };
        click(&mut shell, picked);
        shell.click_menu_command("menu-model", command);
        let undo = shell.app().undo_step_count();
        shell.press_key(Key::Enter);
        idle(&mut shell);
        let what = format!("{command:?}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let [(volume, _)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        assert_close(volume, expected, 1e-5, &what);
        shell.key(Key::Z, harness::ctrl());
        idle(&mut shell);
        let [(volume, _)] = solids(&shell).unwrap()[..] else {
            panic!("{what}")
        };
        assert_close(volume, 120_000.0, 1e-9, &what);
    }
}

#[test]
fn enter_confirms_the_revolve_and_the_offset_shown() {
    let mut shell = empty();
    shell.press_key(Key::R);
    shell.press_key(Key::ArrowLeft);
    click(&mut shell, v(10.0, 0.0, 0.0));
    point_at(&mut shell, v(20.0, 0.0, 20.0));
    typed(&mut shell, "10;30");
    let undo = shell.app().undo_step_count();
    shell.click_menu_command("menu-model", AppCommand::Revolve);
    click(&mut shell, v(0.0, 0.0, 0.0));
    click(&mut shell, v(0.0, 0.0, 30.0));
    shell.press_key(Key::Enter);
    idle(&mut shell);
    let what = format!("Revolve: {}", shell.app().action_digest());
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let [(volume, _)] = solids(&shell).unwrap()[..] else {
        panic!("{what}")
    };
    assert_close(volume, PI * 300.0 * 30.0, 2e-2, &what);

    let mut shell = empty();
    shell.press_key(Key::R);
    click(&mut shell, v(0.0, 0.0, 0.0));
    point_at(&mut shell, v(30.0, 20.0, 0.0));
    typed(&mut shell, "40;30");
    let undo = shell.app().undo_step_count();
    shell.press_key(Key::F);
    point_at(&mut shell, v(50.0, 15.0, 0.0));
    shell.press_key(Key::Enter);
    idle(&mut shell);
    let what = format!("Offset: {}", shell.app().action_digest());
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
}
