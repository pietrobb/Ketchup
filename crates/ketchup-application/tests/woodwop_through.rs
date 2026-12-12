//! A hole or an opening cut through a part is milled by woodWOP with the
//! router as pocket macro 112 that leaves 1 mm at the far face, finished by
//! hand, so the vacuum table still holds the part (#2706), as JAF Holz milled
//! the holes of the studio table by hand.
use crate::operations_support::worker;
use crate::timber_btlx_program::{apply, fabrication, manufactured_worktop};
use ketchup_manufacturing::fabrication::{GeneralFabricationError, WoodwopMprOptions};

const ROUTER: WoodwopMprOptions = WoodwopMprOptions {
    vertical_pocket_tool_number: Some(101),
};

/// JAF P07: a D40 hole through a 29 mm board is a round pocket 28 deep.
#[test]
fn a_through_hole_is_a_round_pocket_leaving_one_millimetre() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "p = extrude('leg plate', profile = [[0, 0], [600, 0], [600, 400], [0, 400]], \
         distance = 29, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n\
         hole(p, 'end', at = (300, 100), diameter = 40, depth = 29, through = True)\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert_eq!(mpr.matches("<112 \\Tasche\\").count(), 1, "{mpr}");
    assert!(
        mpr.contains("LA=\"40\"\nBR=\"40\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"),
        "{mpr}"
    );
    assert!(mpr.contains("T_=\"101\""), "{mpr}");
    assert!(
        mpr.contains("KM=\"through hole D40: depth 28, 1 mm left to finish by hand\""),
        "{mpr}"
    );
    // Without the router the hole is refused as before, naming the router.
    let GeneralFabricationError::CannotCarry { reason, .. } = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, WoodwopMprOptions::default())
        .unwrap_err()
    else {
        panic!("a through hole without the router must be refused");
    };
    assert!(reason.contains("vertical pocket tool number"), "{reason}");
}

/// The openings of a 38 mm worktop, a round one D60 and a rectangle with
/// corners R20, are pockets 37 deep of their own size and corner radius.
#[test]
fn round_and_rounded_openings_of_a_worktop_are_pockets() {
    use ketchup_assistant::sidecar::AssistantSketchEntity;
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let (snapshot, projection) = manufactured_worktop(
        &mut worker,
        vec![
            AssistantSketchEntity::Circle {
                id: 5,
                center_mm: [1000.0, 300.0],
                radius_mm: 30.0,
            },
            AssistantSketchEntity::RoundedRectangle {
                segment_ids: [6, 7, 8, 9, 10, 11, 12, 13],
                center_mm: [450.0, 300.0],
                width_mm: 400.0,
                height_mm: 300.0,
                corner_radius_mm: 20.0,
                rotation_degrees: 0.0,
            },
        ],
        2,
    );
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert_eq!(mpr.matches("<112 \\Tasche\\").count(), 2, "{mpr}");
    assert!(
        mpr.contains("LA=\"60\"\nBR=\"60\"\nRD=\"30\"\nWI=\"0\"\nTI=\"37\"\n"),
        "{mpr}"
    );
    assert!(
        mpr.contains("LA=\"400\"\nBR=\"300\"\nRD=\"20\"\nWI=\"0\"\nTI=\"37\"\n"),
        "{mpr}"
    );
    assert!(
        mpr.contains("KM=\"through opening 400x300 R20: depth 37, 1 mm left"),
        "{mpr}"
    );
}

/// An opening the pocket macro cannot describe, a triangle, is refused by name.
#[test]
fn an_opening_the_pocket_cannot_describe_is_refused() {
    use ketchup_assistant::sidecar::AssistantSketchEntity;
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let corners = [[400.0, 150.0], [800.0, 150.0], [400.0, 450.0]];
    let (snapshot, projection) = manufactured_worktop(
        &mut worker,
        (0..3)
            .map(|index| AssistantSketchEntity::Line {
                id: 5 + index as u64,
                start_mm: corners[index],
                end_mm: corners[(index + 1) % 3],
            })
            .collect(),
        1,
    );
    let GeneralFabricationError::CannotCarry { reason, .. } = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_err()
    else {
        panic!("a triangular opening must be refused");
    };
    assert!(
        reason.contains("round or a rectangle along the part's edges"),
        "{reason}"
    );
}
