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

/// The value of `key="…"` in the `nth` macro `head` of `text` (an MPR or an SVG).
fn macro_value(text: &str, head: &str, nth: usize, key: &str) -> f64 {
    let block = text
        .split(head)
        .nth(nth + 1)
        .unwrap_or_else(|| panic!("no {head} #{nth}\n{text}"));
    let value = block
        .split(&format!("{key}=\""))
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no {key} in {head} #{nth}\n{text}"));
    value.parse().unwrap()
}

/// CENTAURY 8203: JAF turned the studio table top P01 over about its short
/// edge, while setup A had been programmed turned over about its long edge,
/// and nothing said which: the holes of the top came out at the front, those
/// of the underside at the back. Both labels say about which edge to turn the
/// part, and both setup drawings mark the same physical edge and corner: a
/// hole at the back edge in the model is at the marked edge in either setup.
#[test]
fn both_setups_mark_the_same_edge_and_say_about_which_edge_to_turn_the_part() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "top = board('top', (800, 400, 29))\n\
         hole(top, 'z-', at = (700, 390), diameter = 8, depth = 20)\n\
         hole(top, 'z+', at = (100, 390), diameter = 8, depth = 12)\n",
    );
    let top = snapshot.scene_query()[0].instance_path.clone();
    let snapshot = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: top,
                code: Some("STOL2611P01A".into()),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let programs = projection
        .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let [a, b] = programs.as_slice() else {
        panic!("{programs:?}");
    };
    let mut edges = Vec::new();
    for (program, hole_x) in [(a, 700.0), (b, 100.0)] {
        let mpr = String::from_utf8(program.mpr.clone())
            .unwrap()
            .replace("\r\n", "\n");
        let label = String::from_utf8(program.barcode_svg.clone()).unwrap();
        let drawing = String::from_utf8(
            program
                .setup_drawing_svg
                .clone()
                .unwrap_or_else(|| panic!("{} has no setup drawing", program.program_name)),
        )
        .unwrap();
        let name = &program.program_name;
        // Turned about the long edge, X stays: the hole keeps its X.
        assert_eq!(
            macro_value(&mpr, "\\BohrVert\\", 0, "XA"),
            hole_x,
            "{name}\n{mpr}"
        );
        assert!(
            label.contains("turn about long edge: X stays, Y=0 goes to Y=400"),
            "{name}\n{label}"
        );
        // The marked edge is the back edge in the model, where both holes are.
        let edge = macro_value(&drawing, "data-mark=\"reference-edge\"", 0, "data-y");
        let hole_y = macro_value(&mpr, "\\BohrVert\\", 0, "YA");
        assert_eq!(
            (hole_y - edge).abs(),
            10.0,
            "{name}: hole at Y={hole_y}, edge at Y={edge}"
        );
        assert!(drawing.contains("data-edge=\"back\""), "{name}\n{drawing}");
        assert!(
            label.contains(&format!("back edge at Y={edge}")),
            "{name}\n{label}"
        );
        // The corner of the back edge and the end at X=0 is marked in both.
        assert_eq!(
            macro_value(&drawing, "data-mark=\"reference-corner\"", 0, "data-y"),
            edge,
            "{name}\n{drawing}"
        );
        assert!(
            drawing.contains("data-corner=\"back-left\""),
            "{name}\n{drawing}"
        );
        // The drawing shows the program's hole where the program drills it.
        assert_eq!(
            macro_value(&drawing, "data-feature=\"drill\"", 0, "data-x"),
            hole_x
        );
        assert_eq!(
            macro_value(&drawing, "data-feature=\"drill\"", 0, "data-y"),
            hole_y
        );
        edges.push(edge);
    }
    // A is laid underside up, so the back edge is at Y=0; B top up, at Y=400.
    assert_eq!(edges, [0.0, 400.0]);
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

/// CENTAURY 8203 (review 1667): JAF got both the woodWOP package and a DXF of
/// the table top. A part laid underside up gets the same notes, the same
/// marked edge and corner and the same hole-to-edge distance from its label,
/// its setup drawing and its DXF, also when it lies turned in the model so
/// that its long side runs along Y.
#[test]
fn label_setup_drawing_and_dxf_mark_the_same_edge_of_a_part_turned_over() {
    use ketchup_program::cnc_dxf::{Entity, cnc_parts};
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let board = "top = board('top', (800, 400, 29))\n\
         hole(top, 'z-', at = (700, 390), diameter = 8, depth = 20)\n";
    for source in [
        board.to_owned(),
        format!("{board}rotate(top, axis = (0, 0, 1), angle = 90)\n"),
    ] {
        let snapshot = apply(&source);
        let top = snapshot.scene_query()[0].instance_path.clone();
        let snapshot = snapshot
            .preview_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetProductionCode {
                    instance_path: top,
                    code: Some("STOL2611P01A".into()),
                },
            ]))
            .unwrap();
        let projection =
            fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
        let programs = projection
            .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
            .unwrap_or_else(|error| panic!("{error}"));
        let [program] = programs.as_slice() else {
            panic!("{programs:?}");
        };
        let mpr = String::from_utf8(program.mpr.clone())
            .unwrap()
            .replace("\r\n", "\n");
        let label = String::from_utf8(program.barcode_svg.clone()).unwrap();
        let drawing = String::from_utf8(program.setup_drawing_svg.clone().unwrap()).unwrap();

        let model = ketchup_program::evaluate("turned.star", &source, &Default::default())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        let export = cnc_parts(&model);
        let [part] = export.parts.as_slice() else {
            panic!("{export:#?}");
        };
        let [first, turn, edge_note, origin] = part.setup_notes.as_slice() else {
            panic!("{source}\n{part:#?}");
        };
        assert_eq!(first, "turned over: lay the part underside (as drawn) up");
        // Every note of the DXF is on the label, word for word.
        for note in [first, turn, edge_note, origin] {
            assert!(label.contains(note.as_str()), "{source}\n{note}\n{label}");
        }
        // The edge the DXF marks is the edge the setup drawing marks.
        let dxf_edge_y = part
            .entities
            .iter()
            .find_map(|entity| match entity {
                Entity::Line {
                    layer,
                    start_mm,
                    end_mm,
                } if layer == "SETUP_EDGE" => {
                    assert_eq!(start_mm[1], end_mm[1], "{part:#?}");
                    Some(start_mm[1])
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no SETUP_EDGE line: {part:#?}"));
        let drawing_edge_y = macro_value(&drawing, "data-mark=\"reference-edge\"", 0, "data-y");
        assert_eq!(dxf_edge_y, drawing_edge_y, "{source}\n{drawing}");
        let name = |key: &str| {
            drawing
                .split(&format!("{key}=\""))
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_else(|| panic!("no {key}\n{drawing}"))
                .to_owned()
        };
        let (edge, corner) = (name("data-edge"), name("data-corner"));
        assert!(
            edge_note.starts_with(&format!("{edge} edge at Y=")),
            "{edge_note} vs {drawing}"
        );
        assert!(
            edge_note.contains(&format!("{corner} corner X=0")),
            "{edge_note} vs {drawing}"
        );
        // The hole lies as far from the marked edge, at the same X, in the
        // program and in the DXF.
        let hole = part
            .entities
            .iter()
            .find_map(|entity| match entity {
                Entity::Circle {
                    layer, center_mm, ..
                } if layer.starts_with("DRILL") => Some(*center_mm),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no hole: {part:#?}"));
        let program_hole = [
            macro_value(&mpr, "\\BohrVert\\", 0, "XA"),
            macro_value(&mpr, "\\BohrVert\\", 0, "YA"),
        ];
        assert_eq!(hole[0], program_hole[0], "{source}");
        assert_eq!(
            (hole[1] - dxf_edge_y).abs(),
            (program_hole[1] - drawing_edge_y).abs(),
            "{source}"
        );
    }
}

/// CENTAURY 8203: pins of the table were 185 against 190 mm, and nothing said
/// whether a coordinate counts the edge banding. The programs of a banded
/// part take the part as modelled, banding included, and measure from its
/// finished edges; its labels, the title of each setup drawing and its DXF
/// say so in the same words.
#[test]
fn label_setup_drawing_and_dxf_say_coordinates_are_from_the_finished_banded_edge() {
    use ketchup_program::cnc_dxf::{Entity, cnc_parts};
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let source = "top = board('top', (800, 400, 29), edges = 'L1 L2 W1')\n\
         hole(top, 'z+', at = (190, 100), diameter = 8, depth = 12)\n\
         hole(top, 'z-', at = (600, 300), diameter = 8, depth = 20)\n";
    let snapshot = apply(source);
    let top = snapshot.scene_query()[0].instance_path.clone();
    let snapshot = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: top,
                code: Some("STOL2611P01A".into()),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let programs = projection
        .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let [_, b] = programs.as_slice() else {
        panic!("{programs:?}");
    };
    let note = "X/Y from finished edge incl. banding: 800 x 400";
    for program in &programs {
        let name = &program.program_name;
        let mpr = String::from_utf8(program.mpr.clone())
            .unwrap()
            .replace("\r\n", "\n");
        // The machine gets the finished size, not one less the banding.
        assert!(
            mpr.contains("_BSX=800\n_BSY=400\n_BSZ=29\n"),
            "{name}\n{mpr}"
        );
        let label = String::from_utf8(program.barcode_svg.clone()).unwrap();
        assert!(
            label.contains(&format!(">{note}</text>")),
            "{name}\n{label}"
        );
        let drawing = String::from_utf8(program.setup_drawing_svg.clone().unwrap()).unwrap();
        assert_eq!(drawing.matches(note).count(), 1, "{name}\n{drawing}");
        assert!(
            drawing.contains("data-note=\"origin\""),
            "{name}\n{drawing}"
        );
    }
    // B, top up, drills the top hole 190 from the finished edge at X=0.
    let b_mpr = String::from_utf8(b.mpr.clone())
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        macro_value(&b_mpr, "\\BohrVert\\", 0, "XA"),
        190.0,
        "{b_mpr}"
    );

    let model = ketchup_program::evaluate("banded.star", source, &Default::default())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let [part] = export.parts.as_slice() else {
        panic!("{export:#?}");
    };
    assert_eq!(part.size_mm, [800.0, 400.0]);
    assert_eq!(part.setup_notes, [note]);
    assert!(
        part.entities.iter().any(|entity| matches!(
            entity,
            Entity::Circle { layer, center_mm, .. }
                if layer.starts_with("DRILL") && !layer.ends_with("BOTTOM") && *center_mm == [190.0, 100.0]
        )),
        "{part:#?}"
    );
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
