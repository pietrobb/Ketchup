//! Corner grips of a hatch of a drawing picked alone, dragged in a headless window (Peťo
//! 2026-12-08, bod 11): a corner of its boundary goes where it is let go, straight with
//! Ortho on, the hatch keeping its pattern, one Undo step; a hatch in a pattern of the
//! drawing Kečup cannot draw anew shows none.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_hatch_card_tests::{SQUARE, pick_hatch};
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::shell_of;
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::rehatch::hatch_of;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// The corner grips shown, rounded to 1e-6 mm and sorted.
fn corners(harness: &Harness<'_, KetchupApp>) -> Vec<[f64; 2]> {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return Vec::new();
    };
    let round = |[x, y]: [f64; 2]| [(x * 1e6).round() / 1e6, (y * 1e6).round() / 1e6];
    let mut corners = grips
        .iter()
        .filter_map(|grip| match grip {
            UnderlayGrip::HatchCorner { at, .. } => Some(round(*at)),
            _ => None,
        })
        .collect::<Vec<_>>();
    corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    corners
}

#[test]
fn a_corner_grip_of_a_picked_hatch_moves_that_corner_keeping_its_pattern() {
    let mut harness = shell_of(imported_alone_with(SQUARE));
    let hatch = pick_hatch(&mut harness);
    // Given ANSI31 at scale 10 first, which a moved corner keeps.
    let (underlay, _, mut given, _) = harness.state().picked_underlay_hatch().unwrap();
    given.pattern =
        (harness.state().offered_hatch_patterns().into_iter()).find(|known| known.name == "ANSI31");
    given.scale = 10.0;
    assert!(
        harness
            .state_mut()
            .rehatch_underlay_object(underlay, hatch, given)
    );
    settle(&mut harness);
    assert_eq!(
        corners(&harness),
        vec![[0.0, 0.0], [0.0, 100.0], [100.0, 0.0], [100.0, 100.0]]
    );
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();

    // Its top right corner onto the end of the upper axis: one Undo step, still ANSI31.
    drag(
        &mut harness,
        Vec3::new(100.0, 100.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        corners(&harness),
        vec![[0.0, 0.0], [0.0, 100.0], [100.0, 0.0], [240.0, 120.0]]
    );
    let (_, picked, now, _) = app.picked_underlay_hatch().expect("it stays picked");
    assert_eq!(picked, hatch);
    assert_eq!(now.pattern_name(), "ANSI31");
    assert!((now.scale - 10.0).abs() < 1e-9);
    assert!(!now.dashes().unwrap().is_empty(), "drawn in lines");

    // Undo puts the corner back.
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(harness.state().canonical_digest(), digest);
    assert_eq!(
        corners(&harness),
        vec![[0.0, 0.0], [0.0, 100.0], [100.0, 0.0], [100.0, 100.0]]
    );

    // With Ortho on the same drag takes it only across, along the axis it went furthest.
    harness.state_mut().set_ortho(true);
    drag(
        &mut harness,
        Vec3::new(100.0, 100.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let corners = corners(&harness);
    let moved = (corners.iter())
        .find(|at| at[0] > 150.0)
        .expect("the moved corner");
    assert!(
        (moved[1] - 100.0).abs() < 1e-6,
        "straight across: {corners:?}"
    );
}

/// The same square drawn in CSN_BETON, a pattern Kečup has not been given and the file
/// names without defining it.
const UNKNOWN: &str = concat!(
    "0\nHATCH\n8\nwalls\n10\n0\n20\n0\n30\n0\n2\nCSN_BETON\n70\n0\n71\n0\n91\n1\n",
    "92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n",
    "10\n0\n20\n100\n97\n0\n75\n0\n76\n1\n52\n0\n41\n1\n77\n0\n78\n0\n98\n0\n",
);

#[test]
fn a_hatch_in_a_pattern_kecup_cannot_draw_anew_shows_no_grips() {
    let mut harness = shell_of(imported_alone_with(UNKNOWN));
    pick_hatch(&mut harness);
    let (.., read_name) = harness.state().picked_underlay_hatch().unwrap();
    assert_eq!(read_name.as_deref(), Some("CSN_BETON"));
    assert!(harness.state().underlay_grips().is_none());
}

/// Peťo 2026-12-11, bod 11: with the polyline around a hatch hidden, its boundary is moved
/// through the hatch itself, by a corner or by the middle of a side.
#[test]
fn a_side_grip_of_a_picked_hatch_moves_that_side() {
    let mut harness = shell_of(imported_alone_with(SQUARE));
    pick_hatch(&mut harness);
    let undo = harness.state().undo_step_count();
    // The middle of its right side, 60 mm further right.
    drag(
        &mut harness,
        Vec3::new(100.0, 50.0, 0.0),
        Vec3::new(160.0, 50.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    // Its two right corners moved by the same way, about where let go; the left stay.
    let corners = corners(&harness);
    assert_eq!(&corners[..2], &[[0.0, 0.0], [0.0, 100.0]], "{corners:?}");
    let [low, high] = [corners[2], corners[3]];
    assert!(
        (low[0] - 160.0).abs() < 3.0 && low[1].abs() < 3.0,
        "{corners:?}"
    );
    assert!(
        (high[0] - low[0]).abs() < 1e-6 && (high[1] - low[1] - 100.0).abs() < 1e-6,
        "{corners:?}"
    );
}

/// The 100 mm square of [`SQUARE`] drawn as a closed polyline too, around its hatch.
const BOUNDED: &str = concat!(
    "0\nLWPOLYLINE\n8\nwalls\n90\n4\n70\n1\n",
    "10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n10\n0\n20\n100\n",
    "0\nHATCH\n8\nwalls\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n",
    "92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n",
    "10\n0\n20\n100\n97\n0\n75\n0\n76\n1\n98\n0\n",
);

/// Peťo 2026-12-11, bod 11: a corner of the polyline around a hatch moved by its grip takes
/// the hatch's corner along, in the same Undo step.
#[test]
fn a_hatch_follows_a_moved_corner_of_the_polyline_around_it() {
    let mut harness = shell_of(imported_alone_with(BOUNDED));
    let hatch = pick_hatch(&mut harness);
    let state = harness.state();
    let snapshot = state.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = state.cached_underlay_lines(underlay).unwrap();
    let polyline = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.kind.name() == "LWPOLYLINE")
        .expect("the polyline read");
    let id = underlay.id;
    harness
        .state_mut()
        .pick_underlay_object_id(id, u32::try_from(polyline).unwrap(), false);
    settle(&mut harness);
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();

    drag(
        &mut harness,
        Vec3::new(100.0, 100.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let ring = |app: &KetchupApp| {
        let snapshot = app.document.current();
        let underlay = snapshot.underlays().next().unwrap();
        let lines = app.cached_underlay_lines(underlay).unwrap();
        let mut ring = hatch_of(&lines, &underlay.edits, hatch, &[])
            .unwrap()
            .rings_mm[0]
            .clone();
        ring.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        ring
    };
    assert_eq!(
        ring(app),
        vec![[0.0, 0.0], [0.0, 100.0], [100.0, 0.0], [240.0, 120.0]]
    );

    // Undo puts both back.
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(harness.state().canonical_digest(), digest);
    assert_eq!(
        ring(harness.state()),
        vec![[0.0, 0.0], [0.0, 100.0], [100.0, 0.0], [100.0, 100.0]]
    );
}
