//! A part machined from both its faces gets two woodWOP programs (#2706), as
//! JAF Holz programmed the studio table top: A, laid underside up, machines
//! its underside; B, laid top up, machines its top, its edges, what is cut
//! through it and its outline. The B program is named by the part's
//! production code with its last letter A turned to B.
use crate::operations_support::worker;
use crate::timber_btlx_program::{apply, fabrication};
use ketchup_manufacturing::fabrication::{GeneralFabricationError, WoodwopMprOptions};
use ketchup_model::document::{CanonicalCommand, CommandBatch, Snapshot};

const ROUTER: WoodwopMprOptions = WoodwopMprOptions {
    vertical_pocket_tool_number: Some(101),
};

/// A 29 mm board drilled into its underside and its top, with a hole through
/// it, its only part coded `code`.
fn two_sided_board(code: &str) -> Snapshot {
    let snapshot = apply(
        "top = board('top', (800, 400, 29))\n\
         hole(top, 'z-', at = (100, 100), diameter = 8, depth = 20)\n\
         hole(top, 'z+', at = (700, 300), diameter = 8, depth = 12)\n\
         hole(top, 'z+', at = (400, 200), diameter = 30, depth = 29, through = True)\n",
    );
    let top = snapshot.scene_query()[0].instance_path.clone();
    snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: top,
                code: Some(code.into()),
            },
        ]))
        .unwrap()
}

#[test]
fn a_part_machined_from_both_faces_gets_programs_a_and_b() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = two_sided_board("STOL2611P01A");
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    for programs in [
        projection
            .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
            .unwrap_or_else(|error| panic!("{error}")),
        projection
            .woodwop_mpr_4_0_partial_production_package(&snapshot, ROUTER)
            .unwrap_or_else(|error| panic!("{error}"))
            .programs,
    ] {
        let names = programs
            .iter()
            .map(|program| program.program_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["STOL2611P01A", "STOL2611P01B"]);
        let [a, b] = [0, 1].map(|index| {
            String::from_utf8(programs[index].mpr.clone())
                .unwrap()
                .replace("\r\n", "\n")
        });
        // A: laid underside up, drills the underside only.
        assert_eq!(a.matches("\\BohrVert\\").count(), 1, "{a}");
        assert!(a.contains("TI=\"20\""), "{a}");
        assert!(!a.contains("<112 "), "{a}");
        // B: laid top up, drills the top and mills the hole through it.
        assert_eq!(b.matches("\\BohrVert\\").count(), 1, "{b}");
        assert!(b.contains("TI=\"12\""), "{b}");
        assert!(
            b.contains("LA=\"30\"\nBR=\"30\"\nRD=\"15\"\nWI=\"0\"\nTI=\"28\"\n"),
            "{b}"
        );
        // The label of A, not its program, says to lay the part underside up.
        let [label_a, label_b] =
            [0, 1].map(|index| String::from_utf8(programs[index].barcode_svg.clone()).unwrap());
        assert!(label_a.contains("underside"), "{label_a}");
        assert!(!label_b.contains("underside"), "{label_b}");
        assert!(
            !a.contains("underside") && !b.contains("underside"),
            "{a}\n{b}"
        );
    }
    // One program file, or the job's single setup, cannot hold both faces;
    // they say where both are programmed.
    let refused = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("both its top and its bottom face") && refused.contains("ends in A"),
        "{refused}"
    );
}

/// Machine X runs along the part's longest side even when the model draws
/// that side along Y. JAF laid their 731×810 panels (P02/P03) with X=731; the
/// operator chose to keep the longest side (#3079), so the program needs no
/// per-part setting and goes to the machine as exported.
#[test]
fn machine_x_runs_along_the_longest_side_of_the_part() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "side = board('side', (731, 810, 29))\n\
         hole(side, 'z+', at = (100, 700), diameter = 8, depth = 12)\n",
    );
    let side = snapshot.scene_query()[0].instance_path.clone();
    let snapshot = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: side,
                code: Some("STOL2611P02A".into()),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let programs = projection
        .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let [program] = programs.as_slice() else {
        panic!("{programs:?}");
    };
    let mpr = String::from_utf8(program.mpr.clone())
        .unwrap()
        .replace("\r\n", "\n");
    assert!(mpr.contains("_BSX=810\n_BSY=731\n_BSZ=29\n"), "{mpr}");
}

/// The second program needs a name: a code that does not end in A has no B.
#[test]
fn a_two_sided_part_needs_a_code_ending_in_a() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = two_sided_board("000000000001");
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let package = projection
        .woodwop_mpr_4_0_partial_production_package(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(package.programs.is_empty());
    let [refused] = package.not_programmed.as_slice() else {
        panic!("{package:?}");
    };
    assert_eq!(refused.part, "top");
    assert!(
        matches!(
            &refused.reason,
            GeneralFabricationError::TwoSidedCodeWithoutSide { code, .. } if code == "000000000001"
        ),
        "{}",
        refused.reason
    );
    assert!(
        refused.reason.to_string().contains("end in A"),
        "{}",
        refused.reason
    );
}
