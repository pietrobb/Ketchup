//! A drawn outline swept along what is picked in the window, driven like a user does: the
//! solid is evaluated again from the document, so its volume and bounds count
//! (R1223og-PP-G2, R1223og-PP-11).

use crate::finish_live_ui::{shows, volumes};
use crate::harness;
use crate::program_delete_ui::Program;
use crate::solids_by_hand::{
    assert_close, boxed_with, click, empty, hint_card_shows, idle, point_at,
    program_owns_the_document, solids, typed, v, worker,
};
use eframe::egui::Key;
use harness::{Shell, ctrl};
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_geometry::linalg::cross;
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, FeatureId, FeatureKind, GroupId,
    OccurrenceId, ProfileSegment, SpatialPathSegment, Transform,
};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// A part placed with its local x along `x` and y along `y`.
pub(crate) fn placed(origin: [f64; 3], x: [f64; 3], y: [f64; 3]) -> Transform {
    let z = cross(x, y);
    let mut matrix = *Transform::identity().matrix();
    for row in 0..3 {
        matrix[row * 4] = x[row];
        matrix[row * 4 + 1] = y[row];
        matrix[row * 4 + 2] = z[row];
        matrix[row * 4 + 3] = origin[row];
    }
    Transform::from_matrix(matrix).unwrap()
}

/// Upright and square to the world x axis: local x runs along y, local y up.
fn across_x(origin: [f64; 3]) -> Transform {
    placed(origin, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])
}

pub(crate) fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> ProfileSegment {
    ProfileSegment::Line { start_mm, end_mm }
}

pub(crate) fn arc(start_mm: [f64; 2], end_mm: [f64; 2], center_mm: [f64; 2]) -> ProfileSegment {
    ProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        clockwise: false,
    }
}

pub(crate) fn polygon(points: &[[f64; 2]]) -> Vec<ProfileSegment> {
    let ends = points.iter().cycle().skip(1);
    points.iter().zip(ends).map(|(a, b)| line(*a, *b)).collect()
}

pub(crate) fn rectangle([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<ProfileSegment> {
    polygon(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

pub(crate) fn circle(radius: f64) -> Vec<ProfileSegment> {
    let (left, right) = ([-radius, 0.0], [radius, 0.0]);
    vec![arc(right, left, [0.0, 0.0]), arc(left, right, [0.0, 0.0])]
}

/// A 100 x 60 outline with corners of radius 10.
pub(crate) fn rounded() -> Vec<ProfileSegment> {
    vec![
        line([10.0, 0.0], [90.0, 0.0]),
        arc([90.0, 0.0], [100.0, 10.0], [90.0, 10.0]),
        line([100.0, 10.0], [100.0, 50.0]),
        arc([100.0, 50.0], [90.0, 60.0], [90.0, 50.0]),
        line([90.0, 60.0], [10.0, 60.0]),
        arc([10.0, 60.0], [0.0, 50.0], [10.0, 50.0]),
        line([0.0, 50.0], [0.0, 10.0]),
        arc([0.0, 10.0], [10.0, 0.0], [10.0, 10.0]),
    ]
}

/// Adds a part with `kinds` as its features, numbered from the id it is given.
pub(crate) fn add(
    shell: &mut Shell,
    parent: Option<GroupId>,
    transform: Transform,
    kinds: impl FnOnce(u64) -> Vec<FeatureKind>,
) -> OccurrenceId {
    let snapshot = shell.app().document_snapshot();
    let next = |ids: &mut dyn Iterator<Item = u64>| ids.max().unwrap_or(0) + 1;
    let definition_id = DefinitionId(next(&mut snapshot.definitions().map(|d| d.id().0)));
    let first = next(&mut snapshot.features().map(|f| f.id().0));
    let id = OccurrenceId(next(&mut snapshot.occurrences().map(|o| o.id().0)));
    let mut commands = vec![CanonicalCommand::CreateDefinition {
        id: definition_id,
        name: format!("Drawn {}", id.0),
    }];
    commands.extend((first..).zip(kinds(first)).map(|(feature, kind)| {
        CanonicalCommand::CreateFeature {
            id: FeatureId(feature),
            definition_id,
            name: format!("Feature {feature}"),
            kind,
        }
    }));
    commands.push(CanonicalCommand::CreateOccurrence {
        id,
        definition_id,
        name: format!("Drawn {}", id.0),
        transform,
        parent,
        tags: Default::default(),
        visible: true,
    });
    apply(shell, commands);
    id
}

fn apply(shell: &mut Shell, commands: Vec<CanonicalCommand>) {
    let batch = CommandBatch::new(commands);
    let applied = shell.app_mut().headless_apply_batch(&batch);
    assert!(applied, "{}", shell.app().action_digest());
}

/// Draws `segments` as they lie in the plane of `transform`.
pub(crate) fn draw(
    shell: &mut Shell,
    transform: Transform,
    segments: Vec<ProfileSegment>,
    closed: bool,
) -> OccurrenceId {
    draw_in(shell, None, transform, segments, closed)
}

pub(crate) fn draw_in(
    shell: &mut Shell,
    parent: Option<GroupId>,
    transform: Transform,
    segments: Vec<ProfileSegment>,
    closed: bool,
) -> OccurrenceId {
    add(shell, parent, transform, |_| {
        vec![FeatureKind::Profile { segments, closed }]
    })
}

/// A solid 20 mm high over `segments`.
pub(crate) fn solid(shell: &mut Shell, transform: Transform, segments: Vec<ProfileSegment>) {
    add(shell, None, transform, |first| {
        vec![
            FeatureKind::Profile {
                segments,
                closed: true,
            },
            FeatureKind::extrusion(FeatureId(first), Dimension::new("20", 20.0).unwrap()),
        ]
    });
}

/// The line and the arc that goes on from it, each a part of its own as the tools draw them.
fn draw_line_and_arc(shell: &mut Shell) {
    let flat = Transform::identity();
    draw(shell, flat, vec![line([0.0, 0.0], [300.0, 0.0])], false);
    let bend = arc([300.0, 0.0], [400.0, 100.0], [300.0, 100.0]);
    draw(shell, flat, vec![bend], false);
}

/// Shows everything and starts Sweep with nothing selected.
fn sweep(shell: &mut Shell) {
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(shell);
    shell.click_menu_command("menu-model", AppCommand::Sweep);
    assert_eq!(shell.app().sweep_path_picks(), None);
}

#[track_caller]
fn assert_picks(shell: &Shell, picks: Option<usize>) {
    let digest = shell.app().action_digest();
    assert_eq!(shell.app().sweep_path_picks(), picks, "{digest}");
}

/// The status line and the hint card say `key`, a reason nothing was taken.
#[track_caller]
pub(crate) fn assert_refused(shell: &Shell, key: &str, arguments: &[(&'static str, &str)]) {
    let arguments = arguments
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()));
    let reason = shell.catalog().format(key, &arguments.collect());
    let said = shell.catalog().format(
        "digest-exact-refused",
        &BTreeMap::from([("reason", reason)]),
    );
    assert_eq!(shell.app().action_digest(), said);
    assert!(hint_card_shows(shell, &said), "{said}");
}

/// Presses Enter: one undo step makes one more solid, `volume_mm3` large.
#[track_caller]
fn makes(shell: &mut Shell, volume_mm3: f64) {
    shows(shell, volume_mm3);
    let (undo, before) = (shell.app().undo_step_count(), volumes(shell).len());
    shell.press_key(Key::Enter);
    idle(shell);
    let digest = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{digest}");
    let after = volumes(shell);
    assert_eq!(after.len(), before + 1, "{digest}");
    let made = after
        .iter()
        .any(|made| (made - volume_mm3).abs() < volume_mm3 * 1e-5);
    assert!(made, "{after:?} without {volume_mm3}");
    assert_picks(shell, None);
}

#[test]
fn an_outline_follows_a_line_and_the_arc_that_goes_on_from_it() {
    let mut shell = empty();
    let section = draw(
        &mut shell,
        across_x([0.0; 3]),
        rectangle([-5.0, -10.0], [5.0, 10.0]),
        true,
    );
    draw_line_and_arc(&mut shell);
    sweep(&mut shell);
    let before = shell.app().canonical_digest();
    assert!(hint_card_shows(&shell, &shell.catalog().text("hint-sweep")));
    click(&mut shell, v(0.0, 3.0, 6.0));
    assert_picks(&shell, Some(0));
    click(&mut shell, v(150.0, 0.0, 0.0));
    assert_picks(&shell, Some(1));
    let length = 300.0 + 50.0 * PI;
    assert_close(
        shell.app().sweep_preview_length_mm().unwrap(),
        length,
        1e-9,
        "the length of the path",
    );
    shows(&mut shell, 200.0 * length);
    assert_eq!(shell.app().canonical_digest(), before);
    makes(&mut shell, 200.0 * length);
    // The outline is used up, the lines are not.
    let snapshot = shell.app().document_snapshot();
    assert!(snapshot.occurrence(section).is_none());
    assert_eq!(snapshot.occurrences().count(), 3);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    // The tool goes on; one Ctrl+Z takes the part back.
    assert_eq!(shell.app().tool_hint_key(), "hint-sweep");
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().canonical_digest(), before);
}

/// An outline beside its path turns with it: its middle runs a shorter way around the bend.
#[test]
fn an_outline_beside_the_path_keeps_its_distance() {
    for (from, radius) in [(15.0, 80.0), (-25.0, 120.0)] {
        let mut shell = empty();
        draw(
            &mut shell,
            across_x([0.0; 3]),
            rectangle([from, 0.0], [from + 10.0, 20.0]),
            true,
        );
        draw_line_and_arc(&mut shell);
        sweep(&mut shell);
        click(&mut shell, v(0.0, from + 4.0, 12.0));
        click(&mut shell, v(150.0, 0.0, 0.0));
        makes(&mut shell, 200.0 * (300.0 + radius * PI / 2.0));
    }
}

/// The outline stands at the start, at the far end, in the middle or against the way the path
/// was drawn: it is the same solid.
#[test]
fn it_does_not_matter_where_on_the_path_the_outline_stands() {
    let corner = |turned: f64| {
        polygon(&[
            [0.0, 0.0],
            [turned * 20.0, 0.0],
            [turned * 20.0, 5.0],
            [turned * 5.0, 5.0],
            [turned * 5.0, 30.0],
            [0.0, 30.0],
        ])
    };
    let start = across_x([0.0; 3]);
    let against = placed([0.0; 3], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]);
    let end = placed([400.0, 100.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let mut found = Vec::new();
    for (transform, turned, inside) in [
        (start, 1.0, v(0.0, 2.0, 2.0)),
        (against, -1.0, v(0.0, 2.0, 2.0)),
        (end, 1.0, v(398.0, 100.0, 2.0)),
    ] {
        let mut shell = empty();
        draw(&mut shell, transform, corner(turned), true);
        draw_line_and_arc(&mut shell);
        sweep(&mut shell);
        click(&mut shell, inside);
        click(&mut shell, v(150.0, 0.0, 0.0));
        assert_picks(&shell, Some(1));
        let area_and_reach = 225.0 * 300.0 + PI / 2.0 * (100.0 * 90.0 + 125.0 * 97.5);
        makes(&mut shell, area_and_reach);
        found.push(solids(&shell).unwrap().remove(0).1);
    }
    for bounds in &found {
        for (side, first) in bounds.iter().flatten().zip(found[0].iter().flatten()) {
            assert!((side - first).abs() < 0.05, "{found:?}");
        }
    }
}

#[test]
fn an_outline_goes_around_a_drawn_circle() {
    // Square to the circle where it was started, and at a quarter of it.
    let at_start = placed([100.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let at_quarter = placed([0.0, 100.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    for (transform, inside) in [
        (at_start, v(104.0, 0.0, 2.0)),
        (at_quarter, v(0.0, 104.0, 2.0)),
    ] {
        let mut shell = empty();
        draw(
            &mut shell,
            transform,
            rectangle([-10.0, -5.0], [10.0, 5.0]),
            true,
        );
        draw(&mut shell, Transform::identity(), circle(100.0), true);
        sweep(&mut shell);
        click(&mut shell, inside);
        click(&mut shell, v(0.0, 0.0, 0.0));
        makes(&mut shell, 200.0 * 200.0 * PI);
        let [low, high] = solids(&shell).unwrap()[0].1;
        for (found, expected) in low
            .iter()
            .chain(&high)
            .zip([-110.0, -110.0, -5.0, 110.0, 110.0, 5.0])
        {
            assert!((found - expected).abs() < 0.2, "{low:?} {high:?}");
        }
    }
}

#[test]
fn an_outline_goes_around_a_flat_face_and_along_edges_picked_one_by_one() {
    let mut shell = empty();
    solid(&mut shell, Transform::identity(), rounded());
    // Outside the front edge of the top, and its middle 4 mm away from it.
    let outside = || rectangle([-6.0, -4.0], [-2.0, 0.0]);
    draw(&mut shell, across_x([50.0, 0.0, 20.0]), outside(), true);
    sweep(&mut shell);
    let section = v(50.0, -5.0, 19.0);
    click(&mut shell, section);
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert_picks(&shell, Some(1));
    makes(&mut shell, 16.0 * (240.0 + 28.0 * PI));
    shell.key(Key::Z, ctrl());

    // An edge, the round one after it and the next; the last is given back.
    click(&mut shell, section);
    click(&mut shell, v(30.0, 0.0, 20.0));
    assert_picks(&shell, Some(1));
    shows(&mut shell, 16.0 * 80.0);
    let bend = 10.0 * (PI / 4.0).sin();
    click(&mut shell, v(90.0 + bend, 10.0 - bend, 20.0));
    assert_picks(&shell, Some(2));
    shows(&mut shell, 16.0 * (80.0 + 7.0 * PI));
    click(&mut shell, v(100.0, 30.0, 20.0));
    assert_picks(&shell, Some(3));
    shows(&mut shell, 16.0 * (120.0 + 7.0 * PI));
    click(&mut shell, v(100.0, 30.0, 20.0));
    assert_picks(&shell, Some(2));
    // One that touches none of them is not taken, nor is a drawn line that branches off.
    click(&mut shell, v(50.0, 60.0, 20.0));
    assert_refused(&shell, "error-sweep-path-apart", &[]);
    assert_picks(&shell, Some(2));
    makes(&mut shell, 16.0 * (80.0 + 7.0 * PI));
}

/// The moulding round a rectangular face: 4 x 4, its middle `away` outside of the edge.
fn mitred_volume(away: f64) -> f64 {
    16.0 * (320.0 + 8.0 * away)
}

#[test]
fn an_outline_goes_around_a_rectangular_face_and_is_mitred_at_its_corners() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("moulding.ketchup");
    let mut shell = boxed_with(harness::contract::save_open_dialogs(&file));
    shell.click_menu_command("menu-file", AppCommand::New);
    idle(&mut shell);
    let outline = rectangle([0.0, 0.0], [100.0, 60.0]);
    solid(&mut shell, Transform::identity(), outline);
    let outside = rectangle([-6.0, -4.0], [-2.0, 0.0]);
    draw(&mut shell, across_x([50.0, 0.0, 20.0]), outside, true);
    sweep(&mut shell);
    let section = v(50.0, -5.0, 19.0);
    // Two edges that meet at a corner: the open path has one mitre.
    click(&mut shell, section);
    click(&mut shell, v(30.0, 0.0, 20.0));
    click(&mut shell, v(100.0, 30.0, 20.0));
    assert_picks(&shell, Some(2));
    shows(&mut shell, 16.0 * (160.0 + 8.0));
    // The face takes their place.
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert_picks(&shell, Some(1));
    makes(&mut shell, mitred_volume(4.0));

    harness::contract::assert_survives_save_open(&mut shell, "a mitred moulding");
    idle(&mut shell);
    let expected = mitred_volume(4.0);
    let after = volumes(&shell);
    let reopened = (after.iter()).any(|made| (made - expected).abs() < expected * 1e-5);
    assert!(reopened, "{after:?} without {expected}");
}

#[test]
fn an_outline_goes_around_the_end_of_a_cylinder() {
    let mut shell = empty();
    solid(&mut shell, Transform::identity(), circle(40.0));
    let upright = placed([40.0, 0.0, 20.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    draw(&mut shell, upright, rectangle([0.0, 0.0], [6.0, 4.0]), true);
    sweep(&mut shell);
    let around = 24.0 * 86.0 * PI;
    for path in [v(0.0, 0.0, 20.0), v(0.0, -40.0, 20.0)] {
        click(&mut shell, v(43.0, 0.0, 22.0));
        assert_picks(&shell, Some(0));
        click(&mut shell, path);
        makes(&mut shell, around);
        shell.key(Key::Z, ctrl());
    }
}

/// What cannot be a section or a path says why and leaves the document and the picks alone.
#[test]
fn what_does_not_fit_is_refused_with_its_reason() {
    let mut shell = empty();
    let flat = Transform::identity();
    draw(
        &mut shell,
        across_x([0.0; 3]),
        rectangle([-5.0, -10.0], [5.0, 10.0]),
        true,
    );
    // Square to the outline, then an arc that does not go on smoothly.
    draw(
        &mut shell,
        flat,
        vec![line([0.0, 0.0], [100.0, 0.0])],
        false,
    );
    draw(
        &mut shell,
        flat,
        vec![ProfileSegment::CircularArc {
            start_mm: [100.0, 0.0],
            end_mm: [140.0, 40.0],
            center_mm: [140.0, 0.0],
            clockwise: true,
        }],
        false,
    );
    // Nowhere square to it, and one that reaches no other.
    draw(
        &mut shell,
        flat,
        vec![line([0.0, 150.0], [100.0, 200.0])],
        false,
    );
    draw(
        &mut shell,
        flat,
        rectangle([150.0, 0.0], [250.0, 9.0]),
        true,
    );
    sweep(&mut shell);
    let before = (
        shell.app().canonical_digest(),
        shell.app().undo_step_count(),
    );
    let section = v(0.0, 3.0, 6.0);

    click(&mut shell, v(50.0, 0.0, 0.0));
    assert_refused(&shell, "error-sweep-open-section", &[]);
    assert_picks(&shell, None);
    click(&mut shell, section);
    click(&mut shell, section);
    assert_refused(&shell, "error-sweep-same-shape", &[]);
    click(&mut shell, v(50.0, 0.0, 0.0));
    let corner = [("angle", "90"), ("most", "150")];
    assert_refused(&shell, "error-sweep-corner", &corner);
    assert_picks(&shell, Some(0));
    // Half of the outline, 5 mm, lies inside the border and each corner takes that much.
    click(&mut shell, v(200.0, 4.5, 0.0));
    let short = [("length", "9"), ("needed", "10.01")];
    assert_refused(&shell, "error-sweep-side-short", &short);
    // Another line may still lead to the outline, so this one is kept, but makes nothing.
    click(&mut shell, v(50.0, 175.0, 0.0));
    assert_refused(&shell, "error-sweep-not-square", &[]);
    assert_picks(&shell, Some(1));
    shell.press_key(Key::Enter);
    assert_refused(&shell, "error-sweep-not-square", &[]);
    let after = (
        shell.app().canonical_digest(),
        shell.app().undo_step_count(),
    );
    assert_eq!(after, before);
}

/// A curve, a branch, too many pieces, the side of a cylinder and an outline of an older file.
#[test]
fn a_path_of_the_wrong_kind_is_refused_with_its_reason() {
    let mut shell = empty();
    let flat = Transform::identity();
    let section = rectangle([-5.0, -5.0], [5.0, 5.0]);
    draw(&mut shell, across_x([0.0; 3]), section, true);
    solid(
        &mut shell,
        placed([60.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        rectangle([0.0, 0.0], [60.0, 40.0]),
    );
    solid(
        &mut shell,
        placed([180.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        circle(30.0),
    );
    let curve = ProfileSegment::CubicBezier {
        start_mm: [0.0, 80.0],
        control_1_mm: [40.0, 80.0],
        control_2_mm: [60.0, 120.0],
        end_mm: [100.0, 120.0],
    };
    draw(&mut shell, flat, vec![curve], false);
    let steps = (0_u32..65).map(|step| f64::from(step) * 3.0);
    let long = steps.map(|x| line([x, 160.0], [x + 3.0, 160.0])).collect();
    draw(&mut shell, flat, long, false);
    let spline = ProfileSegment::Spline {
        points_mm: vec![
            [0.0, 0.0],
            [40.0, 10.0],
            [30.0, 40.0],
            [5.0, 30.0],
            [0.0, 0.0],
        ],
    };
    let beside = placed([-80.0, 60.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let old = draw(&mut shell, beside, vec![spline], true);
    let before = shell.app().canonical_digest();

    // It has no surface to click; the Outliner selects it.
    assert!(shell.app_mut().headless_select_occurrence(old));
    sweep(&mut shell);
    assert_refused(&shell, "error-drawn-shape-spline", &[]);
    click(&mut shell, v(0.0, 2.0, 2.0));
    assert_picks(&shell, Some(0));
    click(&mut shell, v(50.0, 100.0, 0.0));
    assert_refused(&shell, "error-sweep-path-curve", &[]);
    click(&mut shell, v(90.0, 160.0, 0.0));
    let count = [("count", "65"), ("most", "64")];
    assert_refused(&shell, "error-sweep-path-too-long", &count);
    let across = 30.0 * (PI / 4.0).cos();
    click(&mut shell, v(180.0 + across, -across, 10.0));
    assert_refused(&shell, "error-sweep-path-face", &[]);
    assert_picks(&shell, Some(0));
    // Three edges of one corner.
    click(&mut shell, v(90.0, 0.0, 20.0));
    click(&mut shell, v(120.0, 20.0, 20.0));
    assert_picks(&shell, Some(2));
    click(&mut shell, v(120.0, 0.0, 10.0));
    assert_refused(&shell, "error-sweep-path-branches", &[]);
    assert_picks(&shell, Some(2));
    assert_eq!(shell.app().canonical_digest(), before);
}

/// A bend narrower than the outline and a path that comes back into itself are not taken: a
/// kernel would make both, and count what lies in itself twice. A path that crosses itself
/// is found by the worker; the picks wait for another one.
#[test]
fn a_solid_that_would_run_into_itself_is_not_made_and_says_why() {
    let bend = vec![
        line([0.0, 0.0], [50.0, 0.0]),
        arc([50.0, 0.0], [53.0, 3.0], [50.0, 3.0]),
        line([53.0, 3.0], [53.0, 80.0]),
    ];
    // Half a turn and back so near that the legs lie 5 mm in each other.
    let hook = vec![
        line([0.0, 0.0], [120.0, 0.0]),
        arc([120.0, 0.0], [120.0, 60.0], [120.0, 30.0]),
        arc([120.0, 60.0], [97.5, 49.843_134_832_984_43], [120.0, 30.0]),
        ProfileSegment::CircularArc {
            start_mm: [97.5, 49.843_134_832_984_43],
            end_mm: [75.0, 39.686_269_665_968_86],
            center_mm: [75.0, 69.686_269_665_968_86],
            clockwise: true,
        },
    ];
    let crossing = vec![
        line([0.0, 0.0], [160.0, 0.0]),
        line([160.0, 0.0], [160.0, -80.0]),
        line([160.0, -80.0], [80.0, -80.0]),
        line([80.0, -80.0], [80.0, 80.0]),
    ];
    let tight = [("radius", "3"), ("reach", "10")];
    for (path, at, wide, key, arguments, picks) in [
        (
            bend.clone(),
            v(53.0, 40.0, 0.0),
            10.0,
            "error-sweep-bend-tight",
            &tight[..],
            0,
        ),
        (
            hook,
            v(60.0, 0.0, 0.0),
            25.0,
            "error-sweep-comes-back",
            &[],
            0,
        ),
        (
            crossing,
            v(120.0, -80.0, 0.0),
            10.0,
            "error-exact-sweep",
            &[],
            1,
        ),
    ] {
        for section in [rectangle([-wide, -10.0], [wide, 10.0]), circle(wide)] {
            let mut shell = empty();
            draw(&mut shell, across_x([0.0; 3]), section, true);
            draw(&mut shell, Transform::identity(), path.clone(), false);
            sweep(&mut shell);
            let before = (
                shell.app().canonical_digest(),
                shell.app().undo_step_count(),
            );
            click(&mut shell, v(0.0, 3.0, 6.0));
            click(&mut shell, at);
            if picks > 0 {
                shell.press_key(Key::Enter);
                idle(&mut shell);
            }
            assert_refused(&shell, key, arguments);
            assert_picks(&shell, Some(picks));
            let after = (
                shell.app().canonical_digest(),
                shell.app().undo_step_count(),
            );
            assert_eq!(after, before);
        }
    }
}

/// Older documents hold sweeps through themselves, which were shown. No solid is built of one
/// now, and the window names the part instead of leaving a gap; it says so once.
#[test]
fn a_part_no_solid_can_be_built_of_is_named() {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    add_a_part_without_solid(&mut shell);
    idle(&mut shell);
    let named = named_without_solid(&shell, "Drawn 2");
    assert_eq!(shell.app().action_digest(), named);
    // It goes on being asked for, but is not said again.
    shell.press_key(Key::P);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "5");
    assert!(shell.wait_until(|shell| {
        shell.settle();
        shell.app().exact_evaluation_running()
    }));
    idle(&mut shell);
    let said = shell.app().action_digest();
    assert!(said.contains("5 mm") && !said.contains("Drawn 2"), "{said}");
}

/// A sweep of a part of its own that runs into itself.
fn add_a_part_without_solid(shell: &mut Shell) -> OccurrenceId {
    let line = |start_mm, end_mm| SpatialPathSegment::Line { start_mm, end_mm };
    let bend = SpatialPathSegment::CircularArc {
        start_mm: [50.0, 0.0, 0.0],
        end_mm: [53.0, 3.0, 0.0],
        center_mm: [50.0, 3.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        clockwise: false,
    };
    let segments = vec![
        line([0.0; 3], [50.0, 0.0, 0.0]),
        bend,
        line([53.0, 3.0, 0.0], [53.0, 80.0, 0.0]),
    ];
    let aside = placed([200.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    add(shell, None, aside, |first| {
        vec![
            FeatureKind::Profile {
                segments: rectangle([-10.0, -10.0], [10.0, 10.0]),
                closed: true,
            },
            FeatureKind::SpatialPath { segments },
            FeatureKind::Sweep {
                profile: FeatureId(first),
                path: FeatureId(first + 1),
                up: None,
            },
        ]
    })
}

fn named_without_solid(shell: &Shell, part: &str) -> String {
    let parts = BTreeMap::from([("parts", part.to_owned())]);
    (shell.catalog()).format("digest-parts-without-solid", &parts)
}

/// The message goes with the last part it names, and the next document has its own.
#[test]
fn a_part_without_solid_is_named_while_it_is_there_and_in_each_document() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("through-itself.ketchup");
    let mut shell = boxed_with(
        ScriptedFileDialogs::new()
            .queue_save(&path)
            .queue_open(&path),
    );
    let part = add_a_part_without_solid(&mut shell);
    idle(&mut shell);
    let named = named_without_solid(&shell, "Drawn 2");
    assert_eq!(shell.app().action_digest(), named);
    shell.click_menu_command("menu-file", AppCommand::SaveAs);
    idle(&mut shell);
    shell.click_menu_command("menu-file", AppCommand::Open);
    let again = shell.wait_until(|shell| {
        shell.settle();
        shell.app().action_digest() == named
    });
    assert!(again, "{}", shell.app().action_digest());
    apply(
        &mut shell,
        vec![CanonicalCommand::DeleteOccurrence { id: part }],
    );
    let gone = shell.wait_until(|shell| {
        shell.settle();
        shell.app().action_digest() != named
    });
    assert!(gone, "it is still named without the part");
}

/// A worker that ends in the middle of its work says nothing about the shape: the part is no
/// word of the status line and is there as soon as one answers.
#[cfg(unix)]
#[test]
fn a_part_the_worker_did_not_get_to_is_not_called_impossible() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    let before = shell.app().action_digest().to_owned();
    shell
        .app_mut()
        .headless_force_exact_worker_path(crate::solids_by_hand::quitting_worker(directory.path()));
    let cube = rectangle([0.0; 2], [30.0; 2]);
    solid(&mut shell, moved_aside(), cube);
    // It is asked for again after a second.
    for _ in 0..2 {
        let asked = shell.wait_until(|shell| {
            shell.settle();
            shell.app().exact_evaluation_running()
        });
        assert!(asked, "it is asked for again");
        idle(&mut shell);
        assert_eq!(shell.app().exact_render_body_count(), 1);
        assert_eq!(shell.app().action_digest(), before);
    }
    shell.app_mut().headless_force_exact_worker_path(worker());
    let there = shell.wait_until(|shell| {
        shell.settle();
        shell.app().exact_render_body_count() == 2
    });
    assert!(there, "{}", shell.app().action_digest());
    assert_eq!(shell.app().action_digest(), before);
}

#[cfg(unix)]
fn moved_aside() -> Transform {
    placed([200.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
}

/// The section is taken by its line as well.
#[test]
fn a_section_is_taken_by_a_click_just_outside_its_line() {
    for outline in [circle(20.0), rectangle([-20.0; 2], [20.0; 2])] {
        for turn in [0.0_f64, 30.0, 45.0, 90.0, 135.0, 200.0, 270.0] {
            let mut shell = empty();
            draw(&mut shell, across_x([0.0; 3]), outline.clone(), true);
            sweep(&mut shell);
            let (sine, cosine) = turn.to_radians().sin_cos();
            let reach = if outline.len() == 2 {
                20.0
            } else {
                20.0 / sine.abs().max(cosine.abs())
            };
            let seen = |by: f64| {
                let point = v(0.0, by * reach * cosine, by * reach * sine);
                shell.app().viewport_position(point).unwrap()
            };
            let on_line = seen(1.0);
            let pointer = on_line + (on_line - seen(0.0)).normalized() * 2.0;
            shell.move_pointer(pointer);
            shell.settle();
            shell.click_at(pointer);
            let taken = shell.app().sweep_path_picks();
            assert_eq!(taken, Some(0), "{turn} {outline:?}");
        }
    }
}

/// An edge that makes the path longer than a document can hold is not taken: what is shown and
/// made is the path without it.
#[test]
fn an_edge_too_much_leaves_the_path_as_it_was() {
    let mut shell = empty();
    let (short, long) = (50_000.0, 960_000.0);
    let slab = rectangle([0.0; 2], [short, long]);
    solid(&mut shell, Transform::identity(), slab);
    let outline = rectangle([-10_000.0, 0.0], [0.0, 10_000.0]);
    draw(&mut shell, across_x([0.0, 0.0, 20.0]), outline, true);
    sweep(&mut shell);
    click(&mut shell, v(0.0, -5_000.0, 5_000.0));
    assert_picks(&shell, Some(0));
    click(&mut shell, v(short / 2.0, 0.0, 20.0));
    assert_picks(&shell, Some(1));
    shows(&mut shell, 1.0e8 * short);
    click(&mut shell, v(short, long / 2.0, 20.0));
    assert_refused(&shell, "error-exact-sweep", &[]);
    assert_picks(&shell, Some(1));
    makes(&mut shell, 1.0e8 * short);
}

#[test]
fn an_outline_of_a_closed_component_is_no_section() {
    let mut shell = empty();
    let upright = |x: f64| across_x([x, 0.0, 0.0]);
    for x in [0.0, 40.0] {
        let outline = rectangle([-10.0, -10.0], [10.0, 10.0]);
        draw(&mut shell, upright(x), outline, true);
    }
    shell.click_menu_command("menu-edit", AppCommand::SelectAll);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    shell.press_key(Key::Space);
    shell.press_key(Key::Escape);
    let outline = rectangle([-10.0, -10.0], [10.0, 10.0]);
    draw(&mut shell, upright(80.0), outline, true);
    sweep(&mut shell);
    click(&mut shell, v(0.0, 3.0, 6.0));
    assert_refused(&shell, "error-sweep-section-in-component", &[]);
    assert_picks(&shell, None);
    click(&mut shell, v(80.0, 3.0, 6.0));
    assert_picks(&shell, Some(0));
}

#[test]
fn esc_takes_back_the_path_then_the_outline_and_ctrl_z_ends_the_picks() {
    let mut shell = empty();
    let section = draw(
        &mut shell,
        across_x([0.0; 3]),
        rectangle([-5.0, -10.0], [5.0, 10.0]),
        true,
    );
    draw_line_and_arc(&mut shell);
    sweep(&mut shell);
    let before = (
        shell.app().canonical_digest(),
        shell.app().undo_step_count(),
    );
    let pick = |shell: &mut Shell| {
        click(shell, v(0.0, 3.0, 6.0));
        click(shell, v(150.0, 0.0, 0.0));
        assert_picks(shell, Some(1));
    };
    pick(&mut shell);
    shell.press_key(Key::Escape);
    assert_picks(&shell, Some(0));
    assert_eq!(shell.app().live_preview_volume_mm3(), None);
    shell.press_key(Key::Escape);
    assert_picks(&shell, None);
    assert_eq!(shell.app().tool_hint_key(), "hint-sweep");
    pick(&mut shell);
    shell.key(Key::Z, ctrl());
    assert_picks(&shell, None);
    let after = (
        shell.app().canonical_digest(),
        shell.app().undo_step_count(),
    );
    assert_eq!(after, before);

    // An outline selected before the tool is chosen is its section.
    shell.press_key(Key::Space);
    assert!(shell.app_mut().headless_select_occurrence(section));
    shell.click_menu_command("menu-model", AppCommand::Sweep);
    assert_picks(&shell, Some(0));
    click(&mut shell, v(150.0, 0.0, 0.0));
    // Another part changes: the picks and the solid shown stay.
    add(
        &mut shell,
        None,
        Transform::from_translation(0.0, 300.0, 0.0).unwrap(),
        |_| {
            vec![FeatureKind::Profile {
                segments: circle(5.0),
                closed: true,
            }]
        },
    );
    shell.settle();
    assert_picks(&shell, Some(1));
    makes(&mut shell, 200.0 * (300.0 + 50.0 * PI));
}

fn group(shell: &mut Shell, transform: Transform) -> GroupId {
    apply(
        shell,
        vec![CanonicalCommand::CreateGroup {
            id: GroupId(1),
            name: "Frame".to_owned(),
            transform,
            parent: None,
        }],
    );
    GroupId(1)
}

/// Drawn and picked in an opened group that stands turned and enlarged, the solid lies along
/// the path as it is seen, and belongs to the group.
#[test]
fn in_an_opened_group_the_part_belongs_to_the_group() {
    let mut shell = empty();
    let mut matrix = *placed([40.0, 20.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]).matrix();
    for row in 0..3 {
        for column in 0..3 {
            matrix[row * 4 + column] *= 2.0;
        }
    }
    let frame = group(&mut shell, Transform::from_matrix(matrix).unwrap());
    let outline = rectangle([-5.0, -10.0], [5.0, 10.0]);
    draw_in(&mut shell, Some(frame), across_x([0.0; 3]), outline, true);
    let flat = Transform::identity();
    let bent = vec![
        line([0.0, 0.0], [100.0, 0.0]),
        arc([100.0, 0.0], [150.0, 50.0], [100.0, 50.0]),
    ];
    draw_in(&mut shell, Some(frame), flat, bent, false);
    let beside = Transform::from_translation(100.0, 0.0, 0.0).unwrap();
    solid(&mut shell, beside, rounded());
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    let inside = v(34.0, 20.0, 12.0);
    point_at(&mut shell, inside);
    let position = shell.app().viewport_position(inside).unwrap();
    shell.double_click_at(position);
    sweep(&mut shell);
    assert_eq!(shell.app().edit_context_depth(), 1);
    click(&mut shell, inside);
    assert_picks(&shell, Some(0));
    // The border of a part outside the group is no path while it is open.
    click(&mut shell, v(150.0, 30.0, 20.0));
    assert_refused(
        &shell,
        "error-sweep-part-outside-context",
        &[("part", "Drawn 3")],
    );
    click(&mut shell, v(40.0, 120.0, 0.0));
    makes(&mut shell, 8.0 * 200.0 * (100.0 + 25.0 * PI));
    let snapshot = shell.app().document_snapshot();
    let made = snapshot.occurrences().max_by_key(|part| part.id()).unwrap();
    assert_eq!(made.parent(), Some(frame));
}

/// An arc in a group stretched along one axis is no arc any more.
#[test]
fn an_arc_stretched_by_its_group_is_refused() {
    let mut shell = empty();
    let mut matrix = *Transform::identity().matrix();
    matrix[0] = 2.0;
    let frame = group(&mut shell, Transform::from_matrix(matrix).unwrap());
    let flat = Transform::identity();
    draw_in(&mut shell, Some(frame), flat, circle(50.0), true);
    let upright = placed([100.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    draw(
        &mut shell,
        upright,
        rectangle([-10.0, -5.0], [10.0, 5.0]),
        true,
    );
    sweep(&mut shell);
    click(&mut shell, v(104.0, 0.0, 2.0));
    click(&mut shell, v(0.0, 0.0, 0.0));
    assert_refused(&shell, "error-sweep-part-stretched", &[("part", "Drawn 1")]);
    assert_picks(&shell, Some(0));
}

/// A closed component lends its edges and borders to the path. Opened it has no outline of
/// its own that could be used up.
#[test]
fn a_closed_component_is_a_path_and_an_opened_one_has_nothing_to_sweep() {
    let mut shell = empty();
    let moved = Transform::from_translation(20.0, 10.0, 0.0).unwrap();
    solid(&mut shell, moved, rounded());
    let beside = Transform::from_translation(20.0, 100.0, 0.0).unwrap();
    solid(&mut shell, beside, rounded());
    shell.click_menu_command("menu-edit", AppCommand::SelectAll);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    shell.press_key(Key::Space);
    shell.press_key(Key::Escape);
    let outside = rectangle([-6.0, -4.0], [-2.0, 0.0]);
    draw(&mut shell, across_x([70.0, 10.0, 20.0]), outside, true);
    sweep(&mut shell);
    click(&mut shell, v(70.0, 5.0, 19.0));
    let top = v(70.0, 40.0, 20.0);
    click(&mut shell, top);
    let volume = 16.0 * (240.0 + 28.0 * PI);
    shows(&mut shell, volume);
    // Each part of the component is a solid of its own, so the document has one more.
    makes(&mut shell, volume);
    shell.key(Key::Z, ctrl());
    shell.press_key(Key::Space);
    let position = shell.app().viewport_position(top).unwrap();
    shell.double_click_at(position);
    assert_eq!(shell.app().edit_context_depth(), 1);
    assert!(!shell.app().command_is_enabled(AppCommand::Sweep));
}

/// A program that owns the document gets a line for the part, which makes the same solid. The
/// round outline stands on a path turned by 30°, whose numbers no six decimals hold.
#[test]
fn in_a_program_the_part_is_a_line_of_it() {
    const SOURCE: &str =
        "box(\"part\", (100, 60, 20))\nbox(\"other\", (50, 30, 20), at=(0, 100, 0))\n";
    let mut program = Program::new(SOURCE);
    program
        .shell
        .app_mut()
        .connect_exact_worker(worker())
        .unwrap();
    let (sine, cosine) = (PI / 6.0).sin_cos();
    let cases = [
        (0.0, 1.0, rectangle([-5.0, -10.0], [5.0, 10.0]), 200.0),
        (sine, cosine, circle(8.0), 64.0 * PI),
    ];
    for (sine, cosine, outline, area) in cases {
        let shell = &mut program.shell;
        shell.click_menu_command("menu-view", AppCommand::ViewIso);
        let along = [cosine, sine, 0.0];
        let left = [-sine, cosine, 0.0];
        let origin = [0.0, 200.0, 0.0];
        draw(shell, placed(origin, left, [0.0, 0.0, 1.0]), outline, true);
        // An arc drawn clockwise.
        let bend = ProfileSegment::CircularArc {
            start_mm: [100.0, 0.0],
            end_mm: [150.0, -50.0],
            center_mm: [100.0, -50.0],
            clockwise: true,
        };
        let bent = vec![line([0.0, 0.0], [100.0, 0.0]), bend];
        draw(shell, placed(origin, along, left), bent, false);
        sweep(shell);
        click(shell, v(-3.0 * sine, 200.0 + 3.0 * cosine, 5.0));
        click(shell, v(50.0 * cosine, 200.0 + 50.0 * sine, 0.0));
        makes(shell, area * (100.0 + 25.0 * PI));
        assert!(program_owns_the_document(shell));
        let written = program.source().unwrap();
        let line = written.strip_prefix(SOURCE).unwrap();
        assert!(
            line.starts_with("place(sweep(\"shape 1\", profile = ["),
            "{line}"
        );
        assert_eq!(line.lines().count(), 1, "{line}");
        // The part, the path and the outline are taken back.
        for _ in 0..3 {
            program.shell.key(Key::Z, ctrl());
        }
        assert_eq!(volumes(&program.shell).len(), 2);
        assert_eq!(program.source().as_deref(), Some(SOURCE));
    }
}

#[test]
fn in_a_program_the_moulding_round_a_face_is_mitred_too() {
    const SOURCE: &str = "box(\"part\", (100, 60, 20))\n";
    let mut program = Program::new(SOURCE);
    let shell = &mut program.shell;
    shell.app_mut().connect_exact_worker(worker()).unwrap();
    shell.click_menu_command("menu-view", AppCommand::ViewIso);
    let outside = rectangle([-6.0, -4.0], [-2.0, 0.0]);
    draw(shell, across_x([50.0, 0.0, 20.0]), outside, true);
    sweep(shell);
    click(shell, v(50.0, -5.0, 19.0));
    click(shell, v(50.0, 30.0, 20.0));
    makes(shell, mitred_volume(4.0));
    assert!(program_owns_the_document(shell));
    let written = program.source().unwrap();
    assert!(written.contains("up = (0, 0, 1)"), "{written}");
}

#[test]
fn sweep_waits_for_an_outline_and_loft_is_a_function_of_programs_only() {
    let mut shell = empty();
    assert!(!shell.app().command_is_enabled(AppCommand::Sweep));
    shell.open_menu("menu-model");
    assert!(
        shell
            .menu_items()
            .iter()
            .all(|(label, ..)| !label.contains("Loft"))
    );
    shell.close_menu("menu-model");
    draw(&mut shell, Transform::identity(), circle(10.0), true);
    shell.settle();
    assert!(shell.app().command_is_enabled(AppCommand::Sweep));
}
