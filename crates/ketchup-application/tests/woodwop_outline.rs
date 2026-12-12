//! A part whose blank is not a rectangle gets a woodWOP program that mills its
//! outline with the router (#2706): set up on the rectangle around it, sawn
//! first, with contour macro 105 for each run of the outline off that
//! rectangle, as JAF Holz programmed the studio table top by hand.
use crate::operations_support::worker;
use crate::timber_btlx_program::{apply, fabrication};
use ketchup_manufacturing::fabrication::{GeneralFabricationError, WoodwopMprOptions};

const ROUTER: WoodwopMprOptions = WoodwopMprOptions {
    vertical_pocket_tool_number: Some(101),
};

/// JAF table top P01, 2200 x 970 x 29 mm with corners rounded R 50: the
/// straight edges are sawn, each corner arc is its own contour, milled
/// anticlockwise with the tool outside the part and through it.
#[test]
fn a_rounded_table_top_mills_each_corner_arc_from_the_sawn_rectangle() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "extrude('top', profile = round_corners([[0, 0], [2200, 0], [2200, 970], [0, 970]], 50), \
         distance = 29, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert!(mpr.contains("_BSX=2200\n_BSY=970\n_BSZ=29\n"), "{mpr}");
    // The first corner as JAF wrote it: from the front edge round to the right one.
    assert!(
        mpr.contains(
            "]1\n$E0\nKP\nX=2150\nY=0\nZ=29\nKO=00\n.X=2150.0000\n.Y=0.0000\n.Z=29.0000\n\n\
             $E1\nKA\nX=2200\nY=50\nZ=29\nI=2150\nJ=50\nDS=1\nR=50\n.X=2200.0000\n.Y=50.0000\n\
             .Z=29.0000\n.I=2150.0000\n.J=50.0000\n.DS=1\n.R=50.0000\n\n]2\n$E0\nKP\nX=2200\nY=920\n"
        ),
        "{mpr}"
    );
    assert!(mpr.contains("]4\n$E0\nKP\nX=0\nY=50\n"), "{mpr}");
    assert!(!mpr.contains("]5\n") && !mpr.contains("\nKL\n"), "{mpr}");
    assert!(mpr.find("]1\n") < mpr.find("<100 \\WerkStck\\"), "{mpr}");
    for corner in 1..=4 {
        assert!(
            mpr.contains(&format!(
                "<105 \\Konturfraesen\\\nEA=\"{corner}:0\"\nMDA=\"TAN\"\nRK=\"WRKR\"\nEE=\"{corner}:1\"\nMDE=\"TAN_AB\"\nEM=\"0\"\nRI=\"1\"\nTNO=\"101\"\n"
            )),
            "{mpr}"
        );
    }
    assert_eq!(mpr.matches("ZA=\"-0.3\"").count(), 4, "{mpr}");
}

/// An L-shaped shelf: the two edges of its notch are one contour of lines; the
/// rest of its outline lies on the rectangle and is sawn.
#[test]
fn the_notch_of_an_l_shaped_shelf_is_one_contour_of_lines() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "extrude('shelf', profile = [[0, 0], [800, 0], [800, 200], [300, 200], [300, 500], [0, 500]], \
         distance = 18, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert!(
        mpr.contains(
            "]1\n$E0\nKP\nX=800\nY=200\nZ=18\nKO=00\n.X=800.0000\n.Y=200.0000\n.Z=18.0000\n\n\
             $E1\nKL\nX=300\nY=200\nZ=18\n.X=300.0000\n.Y=200.0000\n.Z=18.0000\n\n\
             $E2\nKL\nX=300\nY=500\nZ=18\n.X=300.0000\n.Y=500.0000\n.Z=18.0000\n\n<100 \\WerkStck\\"
        ),
        "{mpr}"
    );
    assert!(mpr.contains("EE=\"1:2\""), "{mpr}");
    assert_eq!(mpr.matches("<105 ").count(), 1, "{mpr}");
}

/// Without a router tool the rounded top is not milled: it has nothing else
/// to machine. An outline drawn on the part's edge is refused by name, as the
/// router mills from the face.
#[test]
fn an_outline_needs_the_router_and_a_face_to_be_milled_from() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "extrude('top', profile = round_corners([[0, 0], [800, 0], [800, 500], [0, 500]], 40), \
         distance = 18, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        projection
            .woodwop_mpr_4_0_machining_export(&snapshot, WoodwopMprOptions::default())
            .unwrap_err(),
        GeneralFabricationError::NothingToMachine { part: "top".into() }
    );
    let snapshot = apply(
        "extrude('rail', profile = round_corners([[0, 0], [18, 0], [18, 80], [0, 80]], 5), \
         distance = 600, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let GeneralFabricationError::CannotCarry { part, reason, .. } = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_err()
    else {
        panic!("an outline drawn on the edge must be refused");
    };
    assert_eq!(part, "rail");
    assert!(reason.contains("drawn on its edge"), "{reason}");
}
