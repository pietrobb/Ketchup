//! The Hatch card of a hatch picked alone in a drawing, in a headless window (Peťo
//! 2026-12-08, bod 11): a solid hatch of a DXF is given ANSI31 at scale 10 from the card in
//! one Undo step and Undo puts it back; a `.PAT` file's pattern is offered and given too.
use super::underlay_hatch_card::HatchChoice;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::shell_of;
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use ketchup_model::underlay::rehatch::is_hatch;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// A solid hatch of a 100 mm square on layer `walls`.
pub(super) const SQUARE: &str = concat!(
    "0\nHATCH\n8\nwalls\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n",
    "92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n",
    "10\n0\n20\n100\n97\n0\n75\n0\n76\n1\n98\n0\n",
);

/// The 100 mm square hatched in HONEYISH, a pattern Kečup does not know by name but the file
/// defines, at scale 2 and 30°: lines 20 mm apart.
const OWN_PATTERN: &str = concat!(
    "0\nHATCH\n8\nwalls\n10\n0\n20\n0\n30\n0\n2\nHONEYISH\n70\n0\n71\n0\n91\n1\n",
    "92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n",
    "10\n0\n20\n100\n97\n0\n75\n0\n76\n1\n52\n30\n41\n2\n77\n0\n78\n1\n",
    "53\n30\n43\n0\n44\n0\n45\n-10\n46\n17.32050807568877\n79\n0\n98\n0\n",
);

#[test]
fn a_hatch_in_a_pattern_the_drawing_defines_takes_another_scale_and_angle() {
    // Peťo 2026-12-11, bod 11: on a hatch of a DWG the scale and angle were grey.
    let mut harness = shell_of(imported_alone_with(OWN_PATTERN));
    let hatch = pick_hatch(&mut harness);
    let (_, _, now, read_name) = harness.state().picked_underlay_hatch().unwrap();
    assert_eq!(read_name.as_deref(), Some("HONEYISH"));
    assert!((now.scale - 2.0).abs() < 1e-9 && (now.angle_deg - 30.0).abs() < 1e-9);
    // Drawn anew at any scale, it keeps its grips: four corners, four sides.
    let (.., grips) = harness.state().underlay_grips().expect("its grips");
    assert_eq!(grips.len(), 8);
    let draft = harness.state().dock.hatch_draft.as_ref().unwrap();
    assert_eq!(draft.choice, HatchChoice::AsRead("HONEYISH".into()));
    assert_eq!((draft.scale.as_str(), draft.angle.as_str()), ("2", "30"));
    let scale = harness.state().catalog.text("hatch-card-scale");
    assert!(
        !harness
            .get_by_role_and_label(Role::TextInput, &scale)
            .accesskit_node()
            .is_disabled(),
        "the scale can be typed"
    );
    let undo = harness.state().undo_step_count();
    {
        let draft = harness.state_mut().dock.hatch_draft.as_mut().unwrap();
        draft.scale = "4".into();
        draft.angle = "120".into();
    }
    let apply = harness.state().catalog.text("hatch-card-apply");
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let given = (state.document.current().underlays().next().unwrap())
        .edits
        .rehatched_objects
        .get(&hatch)
        .cloned()
        .expect("the hatch changed");
    assert_eq!(given.pattern_name(), "HONEYISH");
    assert!((given.scale - 4.0).abs() < 1e-9 && (given.angle_deg - 120.0).abs() < 1e-9);
    assert!(!given.dashes().unwrap().is_empty(), "drawn in lines");
    // Still offered as the drawing's own pattern.
    assert_eq!(
        state.dock.hatch_draft.as_ref().unwrap().choice,
        HatchChoice::AsRead("HONEYISH".into())
    );
}

/// A Czech concrete pattern as a `.PAT` file of one writes it.
const CSN_BETON: &str = "*CSN_BETON, Beton\n45, 0,0, 0,4, 3,-1.5\n135, 1,0, 2,4, 0,-2.5\n";

/// Picks the hatch alone and returns its object id.
pub(super) fn pick_hatch(harness: &mut Harness<'_, KetchupApp>) -> u32 {
    let state = harness.state();
    let snapshot = state.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = state.cached_underlay_lines(underlay).unwrap();
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && is_hatch(object))
        .expect("the hatch read");
    let (id, object) = (underlay.id, u32::try_from(index).unwrap());
    harness
        .state_mut()
        .pick_underlay_object_id(id, object, false);
    settle(harness);
    object
}

#[test]
fn a_hatch_is_given_a_pattern_scale_and_angle_on_the_hatch_card_in_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(SQUARE));
    let title = harness
        .state()
        .catalog
        .text("hatch-card-title")
        .to_uppercase();
    assert!(harness.query_by_label(&title).is_none());
    let hatch = pick_hatch(&mut harness);
    harness.get_by_label(&title);
    let (_, picked, now, read_name) = harness.state().picked_underlay_hatch().unwrap();
    assert_eq!(picked, hatch);
    assert!(now.pattern.is_none() && read_name.is_none(), "read solid");
    assert_eq!(
        harness.state().dock.hatch_draft.as_ref().unwrap().choice,
        HatchChoice::Solid
    );
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();

    // A scale that is no number changes nothing.
    harness.state_mut().dock.hatch_draft.as_mut().unwrap().scale = "veľa".into();
    let apply = harness.state().catalog.text("hatch-card-apply");
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo);
    assert_eq!(
        harness.state().digest,
        harness.state().catalog.text("digest-underlay-hatch-number")
    );

    // ANSI31 from the list, scale 10, angle 15,5 with a decimal comma: one Undo step.
    {
        let draft = harness.state_mut().dock.hatch_draft.as_mut().unwrap();
        draft.scale = "10".into();
        draft.angle = "15,5".into();
    }
    let list = harness.state().catalog.text("hatch-card-pattern");
    harness.get_by_role_and_label(Role::ComboBox, &list).click();
    settle(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "ANSI31")
        .click();
    settle(&mut harness);
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let given = (state.document.current().underlays().next().unwrap())
        .edits
        .rehatched_objects
        .get(&hatch)
        .cloned()
        .expect("the hatch changed");
    assert_eq!(given.pattern_name(), "ANSI31");
    assert!((given.scale - 10.0).abs() < 1e-9);
    assert!((given.angle_deg - 15.5).abs() < 1e-9);
    assert!(!given.dashes().unwrap().is_empty(), "drawn in lines");
    // It stays picked and the card shows it as it is now.
    let (_, _, now, _) = state.picked_underlay_hatch().unwrap();
    assert_eq!(now, given);
    assert_eq!(
        state.dock.hatch_draft.as_ref().unwrap().choice,
        HatchChoice::Pattern("ANSI31".into())
    );

    // The plans of a PDF draw its pattern's lines beneath the model.
    let printed = |state: &KetchupApp| {
        let snapshot = state.document.current();
        state.drawing_underlay(&snapshot).unwrap().len()
    };
    let dashes = given.dashes().unwrap().len();
    assert!(printed(state) >= dashes, "{} < {dashes}", printed(state));

    // Undo puts it back, solid.
    let patterned = printed(harness.state());
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(harness.state().canonical_digest(), digest);
    let (_, _, now, _) = harness.state().picked_underlay_hatch().unwrap();
    assert!(now.pattern.is_none());
    assert!(printed(harness.state()) + dashes <= patterned);

    // A .PAT file's pattern is offered from then on and chosen; Apply gives it.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("csn.pat");
    std::fs::write(&file, CSN_BETON).unwrap();
    assert!(harness.state_mut().load_hatch_pattern_file(&file));
    assert!(
        harness.state().digest.contains("csn.pat"),
        "{}",
        harness.state().digest
    );
    assert!(
        (harness.state().offered_hatch_patterns().iter()).any(|known| known.name == "CSN_BETON")
    );
    settle(&mut harness);
    assert_eq!(
        harness.state().dock.hatch_draft.as_ref().unwrap().choice,
        HatchChoice::Pattern("CSN_BETON".into())
    );
    harness.get_by_role_and_label(Role::Button, &apply).click();
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let given = (state.document.current().underlays().next().unwrap())
        .edits
        .rehatched_objects
        .get(&hatch)
        .cloned()
        .expect("the hatch changed");
    assert_eq!(given.pattern_name(), "CSN_BETON");

    // A file that is no pattern file is told and changes nothing.
    std::fs::write(&file, "nothing here\n").unwrap();
    assert!(!harness.state_mut().load_hatch_pattern_file(&file));
    assert!(
        harness.state().digest.contains("not read"),
        "{}",
        harness.state().digest
    );
}
