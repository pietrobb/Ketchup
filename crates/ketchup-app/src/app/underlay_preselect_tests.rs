//! The object of a drawing under the pointer is preselected in a headless window while
//! Select waits for a click (Peťo 2026-12-08, bod 4): a line, a text or a hatch, whole,
//! without picking it or changing anything; it goes when the pointer leaves it or another
//! tool is taken.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{point, shell_of};
use crate::*;
use egui_kittest::Harness;

/// A room label, and a solid hatch with no boundary object, beside the plan's lines.
const LABEL_AND_FLOOR: &str = concat!(
    "0\nTEXT\n8\nlabels\n10\n120\n20\n60\n40\n10\n1\n1.02 WC\n",
    "0\nHATCH\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n",
    "72\n0\n73\n1\n93\n4\n10\n100\n20\n180\n10\n180\n20\n180\n10\n180\n20\n240\n",
    "10\n100\n20\n240\n97\n0\n75\n0\n76\n1\n98\n0\n",
);

/// The one object preselected, if exactly one is, with its kind.
fn preselected(harness: &Harness<'_, KetchupApp>) -> Option<(u32, String)> {
    let app = harness.state();
    let mut all = app.preselected_underlay_objects();
    let (underlay, objects) = all.pop()?;
    assert!(all.is_empty(), "one drawing");
    let [object] = objects[..] else {
        panic!("one object, not {objects:?}");
    };
    let snapshot = app.document.current();
    let lines = app.cached_underlay_lines(snapshot.underlay(underlay)?)?;
    let kind = lines.objects().objects[object as usize]
        .kind
        .name()
        .to_owned();
    Some((object, kind))
}

#[test]
fn the_object_under_the_pointer_is_preselected_whole_without_a_click() {
    let mut harness = shell_of(imported_alone_with(LABEL_AND_FLOOR));
    let digest = harness.state().canonical_digest();
    assert_eq!(preselected(&harness), None);

    point(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    let (wall, kind) = preselected(&harness).expect("the wall line under the pointer");
    assert_eq!(kind, "LINE");

    point(&mut harness, Vec3::new(124.0, 63.0, 0.0));
    let (label, kind) = preselected(&harness).expect("the label under the pointer");
    assert_eq!(kind, "TEXT");
    assert_ne!(label, wall);

    point(&mut harness, Vec3::new(140.0, 210.0, 0.0));
    let (_, kind) = preselected(&harness).expect("the hatch under the pointer");
    assert_eq!(kind, "HATCH");

    // Off every object nothing is; nothing was picked, and the document is as it was.
    point(&mut harness, Vec3::new(290.0, 280.0, 0.0));
    assert_eq!(preselected(&harness), None);
    assert!(harness.state().selection.underlay_objects().is_empty());
    assert_eq!(harness.state().selected_underlay(), None);
    assert_eq!(harness.state().canonical_digest(), digest);

    // Another tool picks no object with a click, so none is preselected for it.
    harness.state_mut().active_tool = ActiveTool::Line;
    point(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    assert_eq!(preselected(&harness), None);
    harness.state_mut().active_tool = ActiveTool::Select;
    point(&mut harness, Vec3::new(141.0, 20.0, 0.0));
    assert_eq!(preselected(&harness).map(|(id, _)| id), Some(wall));

    // A hidden layer's line is not.
    let tag = harness
        .state()
        .document
        .current()
        .tags()
        .find(|tag| tag.name().ends_with("walls"))
        .map(|tag| tag.id())
        .unwrap();
    harness.state_mut().set_tag_visibility(tag, false);
    point(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    assert_eq!(preselected(&harness), None);
}
