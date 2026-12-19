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

// The synthetic panel has one pocket on either side of the underside drill's Y.
// Both are cut only on B; check their offsets from the A drill after turning.
#[test]
fn jaf_pockets_register_with_the_underside_drill_after_turning() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "p = board('panel', (1200, 470, 25))\n\
         hole(p, 'z-', at = (137, 321.5), diameter = 8, depth = 16)\n\
         hole(p, 'z+', at = (927, 119), diameter = 8, depth = 11)\n\
         hole(p, 'z+', at = (383, 213), diameter = 36, depth = 25, through = True)\n\
         hole(p, 'z+', at = (863, 387), diameter = 48, depth = 25, through = True)\n",
    );
    let snapshot = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: snapshot.scene_query()[0].instance_path.clone(),
                code: Some("TEST0000003A".into()),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &snapshot).unwrap();
    let pair = projection
        .woodwop_mpr_4_0_jaf_package(&snapshot, ROUTER)
        .unwrap();
    let [a, b] = [0, 1].map(|i| std::str::from_utf8(&pair[i].mpr).unwrap());
    assert!(!a.contains("<112 "));
    assert_eq!(b.matches("<112 ").count(), 2);
    let [ax, ay] = ["XA", "YA"].map(|key| macro_value(a, "<102 ", 0, key));
    assert_eq!([ax, ay], [1063.0, 321.5]);
    assert_eq!(
        ["XA", "YA"].map(|key| macro_value(b, "<102 ", 0, key)),
        [927.0, 119.0]
    );
    for (diameter, model, from_a) in [
        (36.0, [383.0, 213.0], [817.0, 213.0]),
        (48.0, [863.0, 387.0], [337.0, 387.0]),
    ] {
        let i = (0..2)
            .find(|&n| macro_value(b, "<112 ", n, "LA") == diameter)
            .unwrap();
        let [x, y] = ["XA", "YA"].map(|key| macro_value(b, "<112 ", i, key));
        assert_eq!([x, y], model);
        assert_eq!(macro_value(b, "<112 ", i, "RD"), diameter / 2.0);
        assert_eq!([1200.0 - x, y], from_a);
        assert_eq!(
            [ax - (model[0] - 137.0), ay + (model[1] - 321.5)],
            from_a,
            "D{diameter}"
        );
    }
    assert_eq!(470.0 - ay, 148.5);
    let [da, db] =
        [0, 1].map(|i| std::str::from_utf8(pair[i].setup_dxf.as_ref().unwrap()).unwrap());
    assert!(da.contains("CIRCLE\n8\nDRILL_D8_Z16\n10\n1063\n20\n321.5\n"));
    assert!(db.contains("CIRCLE\n8\nDRILL_D8_Z11\n10\n927\n20\n119\n"));
    assert!(!da.contains("POCKET_Z"));
    let svg_b = std::str::from_utf8(pair[1].setup_drawing_svg.as_ref().unwrap()).unwrap();
    for (x, y, r) in [(383, 213, 18), (863, 387, 24)] {
        assert!(db.contains(&format!(
            "CIRCLE\n8\nPOCKET_Z24\n10\n{x}\n20\n{y}\n30\n0\n40\n{r}\n"
        )));
        assert!(svg_b.contains(&format!(
            "data-feature=\"pocket\" data-x=\"{x}\" data-y=\"{y}\""
        )));
    }
    for (program, dxf, end) in [(&pair[0], da, "right"), (&pair[1], db, "left")] {
        let svg = std::str::from_utf8(program.setup_drawing_svg.as_ref().unwrap()).unwrap();
        let label = std::str::from_utf8(&program.barcode_svg).unwrap();
        for text in [dxf, svg, label] {
            assert!(text.contains("front on both supports at Y=0; back Y=470"));
            assert!(text.contains(&format!("front-{end} at right stop: X=0 Y=0")));
            assert!(text.contains("X left, Y down"));
        }
        assert!(dxf.contains("LINE\n8\nSETUP_EDGE_FRONT\n10\n0\n20\n0\n30\n0\n11\n1200\n21\n0\n"));
    }
}

#[test]
fn jaf_keeps_the_front_on_both_supports_and_changes_the_end_at_the_stop() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "top = board('top', (960, 410, 25))\n\
         hole(top, 'z-', at = (159, 283.5), diameter = 8, depth = 16)\n\
         hole(top, 'z+', at = (723, 283.5), diameter = 8, depth = 11)\n\
         hole(top, 'z+', at = (407, 89), diameter = 36, depth = 25, through = True)\n",
    );
    let snapshot = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: snapshot.scene_query()[0].instance_path.clone(),
                code: Some("TEST0000001A".into()),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &snapshot).unwrap();
    let programs = projection
        .woodwop_mpr_4_0_jaf_package(&snapshot, ROUTER)
        .unwrap();
    let [a, b] = programs.as_slice() else {
        panic!("expected two setups")
    };
    for (program, x, end) in [(a, 801.0, "right"), (b, 723.0, "left")] {
        let mpr = std::str::from_utf8(&program.mpr).unwrap();
        let xy = ["XA", "YA"].map(|key| macro_value(mpr, "<102 ", 0, key));
        assert_eq!(xy, [x, 283.5], "{}", program.program_name);
        let label = std::str::from_utf8(&program.barcode_svg).unwrap();
        let drawing = std::str::from_utf8(program.setup_drawing_svg.as_ref().unwrap()).unwrap();
        for text in [label, drawing] {
            assert!(text.contains("front on both supports at Y=0"));
            assert!(text.contains(&format!("front-{end} at right stop")));
        }
        assert_eq!(
            macro_value(drawing, "data-mark=\"reference-edge\"", 0, "data-y"),
            0.0
        );
        assert_eq!(
            ["data-x", "data-y"].map(|key| macro_value(drawing, "data-feature=\"drill\"", 0, key)),
            [x, 283.5]
        );
        assert_eq!(drawing.matches("data-mark=\"support\"").count(), 2);
        let origin = macro_value(drawing, "data-mark=\"reference-corner\"", 0, "cx");
        let drill = macro_value(drawing, "data-feature=\"drill\"", 0, "cx");
        assert!((origin - drill - 600.0 * x / 960.0).abs() < 0.1);
    }
    let b = std::str::from_utf8(&b.mpr).unwrap();
    assert_eq!(
        ["XA", "YA"].map(|key| macro_value(b, "<112 ", 0, key)),
        [407.0, 89.0]
    );
}

#[test]
fn jaf_uses_the_world_front_for_milling_and_refuses_an_ambiguous_pair() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    for angle in [180, 90] {
        let snapshot = apply(&format!(
            "p = board('panel', (800, 400, 29))\n\
             hole(p, 'z-', at = (120, 310), diameter = 8, depth = 14)\n\
             hole(p, 'z+', at = (250, 130), diameter = 8, depth = 10)\n\
             hole(p, 'z+', at = (520, 80), diameter = 30, depth = 29, through = True)\n\
             rotate(p, axis = (0, 0, 1), angle = {angle})\n",
        ));
        let snapshot = snapshot
            .preview_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetProductionCode {
                    instance_path: snapshot.scene_query()[0].instance_path.clone(),
                    code: Some("TEST0000002A".into()),
                },
            ]))
            .unwrap();
        let projection = fabrication(&mut worker, &snapshot).unwrap();
        let result = projection.woodwop_mpr_4_0_jaf_package(&snapshot, ROUTER);
        if angle == 90 {
            assert!(matches!(
                result,
                Err(GeneralFabricationError::PartExportBlocked { .. })
            ));
            assert!(
                projection
                    .woodwop_mpr_4_0_production_package(&snapshot, ROUTER)
                    .is_ok()
            );
            continue;
        }
        let programs = result.unwrap();
        let [a, b] = [0, 1].map(|i| std::str::from_utf8(&programs[i].mpr).unwrap());
        let xy = |mpr: &str, head: &str| ["XA", "YA"].map(|key| macro_value(mpr, head, 0, key));
        assert_eq!(xy(a, "<102 "), [120.0, 90.0]);
        assert_eq!(xy(b, "<102 "), [550.0, 270.0]);
        assert_eq!(xy(b, "<112 "), [280.0, 320.0]);
        let [da, db] =
            [0, 1].map(|i| std::str::from_utf8(programs[i].setup_dxf.as_ref().unwrap()).unwrap());
        assert!(da.contains("DRILL_D8_Z14\n10\n120\n20\n90\n"));
        assert!(db.contains("DRILL_D8_Z10\n10\n550\n20\n270\n"));
        assert!(db.contains("POCKET_Z28\n10\n280\n20\n320\n"));
    }
}

/// The default HOMAG setup still turns about the long edge and marks the back.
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
    assert_eq!(
        projection
            .woodwop_mpr_4_0_jaf_package(&snapshot, ROUTER)
            .unwrap(),
        programs
    );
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
