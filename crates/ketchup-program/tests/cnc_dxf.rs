//! CNC DXF of the made flat parts (R9-C step 19): every file is read back
//! with Kečup's own DXF reader, and its outline, holes and pockets are checked
//! against the part as the program wrote it.

use ketchup_model::document::ProfileSegment;
use ketchup_model::import::{DxfImportOptions, inspect_dxf, read_dxf_underlay};
use ketchup_program::cnc_dxf::{CncExport, CncPart, Entity, cnc_parts};
use std::collections::BTreeMap;

const PROGRAM: &str = r#"
side = board("Bočnica ľavá", [18, 400, 720], material = "DTD")
hole(side, "x+", world = (18, 37, 32), diameter = 5, depth = 13, id = "shelf pin")
hole(side, "x-", world = (0, 200, 360), diameter = 8, depth = 18, through = True, id = "bolt")
hole(side, "y-", world = (9, 0, 300), diameter = 8, depth = 30, id = "dowel")
pocket(side, "x+", rect = (0, 0, 400, 8), depth = 6, id = "back groove")
top = extrude("top", profile = round_corners([(0, 0), (600, 0), (600, 300), (0, 300)], 20),
              distance = 18, at = (0, 0, 720), attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})
cut(top, profile = [["s1", [200, 150], [100, 150], {"center": (150, 150)}],
                    ["s2", [100, 150], [200, 150], {"center": (150, 150)}]], through = True, name = "grommet")
cut(top, profile = [(400, 100), (500, 100), (500, 200), (400, 200)], depth = 5, name = "inlay")
member("rail", (0, 1000, 0), (2000, 1000, 0), (60, 120))
box("plain", [100, 100, 18], at = (0, 2000, 0))
bent = board("bent", [400, 300, 18], at = (0, 3000, 0))
mirror(bent, axis = "x")
"#;

fn export() -> CncExport {
    let model = ketchup_program::evaluate("cnc.star", PROGRAM, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    cnc_parts(&model)
}

fn part<'a>(export: &'a CncExport, name: &str) -> &'a CncPart {
    export
        .parts
        .iter()
        .find(|part| part.part == name)
        .unwrap_or_else(|| panic!("no drawing of {name}: {export:#?}"))
}

/// The profiles the DXF reader finds, by layer, each as its segments' start
/// points rounded to a hundredth.
fn profiles(dxf: &[u8]) -> BTreeMap<String, Vec<Vec<ProfileSegment>>> {
    let read = inspect_dxf(dxf, DxfImportOptions::new(None))
        .unwrap_or_else(|error| panic!("{error}\n{}", String::from_utf8_lossy(dxf)));
    let mut by_layer = BTreeMap::<String, Vec<Vec<ProfileSegment>>>::new();
    for profile in read.profiles() {
        by_layer
            .entry(profile.layer().to_owned())
            .or_default()
            .push(profile.segments().to_vec());
    }
    by_layer
}

fn start(segment: &ProfileSegment) -> [f64; 2] {
    let point = match segment {
        ProfileSegment::Line { start_mm, .. } | ProfileSegment::CircularArc { start_mm, .. } => {
            *start_mm
        }
        other => panic!("unexpected {other:?}"),
    };
    point.map(|value| (value * 100.0).round() / 100.0)
}

#[test]
fn a_part_on_its_side_is_drawn_on_its_face_with_its_holes_and_pockets_on_their_layers() {
    let export = export();
    let side = part(&export, "Bočnica ľavá");
    // 18 x 400 x 720 seen along x as woodWOP lays it: the 720 (z) to the
    // right, the 400 (y) up from the far edge.
    assert_eq!(side.thickness_mm, 18.0);
    assert_eq!(side.size_mm, [720.0, 400.0]);
    assert_eq!(side.file, "Bocnica_lava.dxf");
    let dxf = side.dxf();
    assert!(dxf.is_ascii(), "the file is ASCII");
    let text = String::from_utf8(dxf.clone()).expect("ASCII");
    assert!(text.contains("$ACADVER\n1\nAC1009\n"), "R12");
    assert!(!text.contains("BLOCK"), "no blocks");
    let read = profiles(&dxf);
    let contour = &read["CONTOUR"];
    assert_eq!(contour.len(), 1);
    assert_eq!(
        contour[0].iter().map(start).collect::<Vec<_>>(),
        [[0.0, 0.0], [720.0, 0.0], [720.0, 400.0], [0.0, 400.0]]
    );
    // The shelf pin from the face seen; the bolt goes through, so it is as
    // deep as the part whichever face it is drilled from.
    let circle_center = |profile: &Vec<ProfileSegment>| match profile[0] {
        ProfileSegment::CircularArc { center_mm, .. } => center_mm,
        ref other => panic!("not a circle: {other:?}"),
    };
    assert_eq!(read["DRILL_D5_Z13"].len(), 1);
    assert_eq!(circle_center(&read["DRILL_D5_Z13"][0]), [32.0, 363.0]);
    assert_eq!(circle_center(&read["DRILL_D8_Z18"][0]), [360.0, 200.0]);
    // The groove runs along the left edge of the face seen, 8 wide.
    let groove = &read["POCKET_Z6"][0];
    let mut corners = groove.iter().map(start).collect::<Vec<_>>();
    corners.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert_eq!(
        corners,
        [[0.0, 0.0], [0.0, 400.0], [8.0, 0.0], [8.0, 400.0]]
    );
    // The dowel into the top edge (local y = 0): a line from y = 400 down
    // 30 mm, at mid-thickness.
    let Some(Entity::Line {
        layer,
        start_mm,
        end_mm,
    }) = side
        .entities
        .iter()
        .find(|entity| matches!(entity, Entity::Line { .. }))
    else {
        panic!("no edge hole: {side:#?}");
    };
    assert_eq!(layer, "HDRILL_D8_Z30_H9");
    assert_eq!((*start_mm, *end_mm), ([300.0, 400.0], [300.0, 370.0]));
    assert_eq!(
        read["HDRILL_D8_Z30_H9"].len(),
        1,
        "the reader finds the line"
    );
    // The name comes back with its accents.
    let underlay = read_dxf_underlay(&dxf, DxfImportOptions::new(None))
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(underlay.layers.iter().any(|layer| layer == "PART_NAME"));
    // The name and what X and Y are measured from.
    assert_eq!(underlay.lines.text_count(), 2);
    assert!(text.contains("Bo\\U+010Dnica \\U+013Eav\\U+00E1"), "{text}");
}

/// MF-63: the drawing lies as the woodWOP program lays the part: x along its
/// longest side, y along the next, the frame right-handed, and a part drilled
/// from below only turned over, its underside up.
#[test]
fn a_board_is_drawn_in_the_frame_its_woodwop_program_lays_it_in() {
    let source = "panel = board('panel', [600, 2400, 18], material = 'DTD')\n\
         hole(panel, 'z+', world = (100, 300, 18), diameter = 5, depth = 10, id = 'from above')\n\
         pocket(panel, 'z+', rect = (0, 0, 600, 8), depth = 6, id = 'groove')\n\
         under = board('under', [600, 2400, 18], at = (0, 0, 100), material = 'DTD')\n\
         hole(under, 'z-', world = (100, 300, 100), diameter = 5, depth = 10, id = 'from below')\n\
         hole(under, 'y-', world = (100, 0, 106), diameter = 8, depth = 30, id = 'dowel')\n";
    let model = ketchup_program::evaluate("frame.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let circle = |part: &CncPart| {
        part.entities
            .iter()
            .find_map(|entity| match entity {
                Entity::Circle {
                    layer, center_mm, ..
                } => Some((layer.clone(), *center_mm)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no hole: {part:#?}"))
    };

    // 600 x 2400: woodWOP X is the 2 400 (local y), Y the 600 (local x) from
    // the far edge, so the frame stays right-handed.
    let panel = part(&export, "panel");
    assert_eq!(panel.size_mm, [2400.0, 600.0]);
    assert_eq!(circle(panel), ("DRILL_D5_Z10".to_owned(), [300.0, 500.0]));
    let read = profiles(&panel.dxf());
    let mut groove = read["POCKET_Z6"][0].iter().map(start).collect::<Vec<_>>();
    groove.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert_eq!(groove, [[0.0, 0.0], [0.0, 600.0], [8.0, 0.0], [8.0, 600.0]]);

    // Drilled from below only, it lies underside up: the hole is drilled
    // from the face seen, the edge hole's height counts from the new
    // underside, and Y is no longer reversed.
    let under = part(&export, "under");
    assert_eq!(under.size_mm, [2400.0, 600.0]);
    assert_eq!(circle(under), ("DRILL_D5_Z10".to_owned(), [300.0, 100.0]));
    let edge = under
        .entities
        .iter()
        .find_map(|entity| match entity {
            Entity::Line {
                layer,
                start_mm,
                end_mm,
            } => Some((layer.as_str(), *start_mm, *end_mm)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no edge hole: {under:#?}"));
    assert_eq!(edge, ("HDRILL_D8_Z30_H12", [0.0, 100.0], [30.0, 100.0]));
}

/// CENTAURY 8203: JAF Holz got the studio table top as a DXF "in the frame of
/// the turned program A" and turned the board over about its short edge,
/// while the drawing had turned it about its long edge, and nothing said
/// which. A board laid underside up says about which edge it is turned and
/// marks the edge and corner its woodWOP label and setup drawing mark: a hole
/// 10 mm from the back edge in the model is 10 mm from the marked edge.
#[test]
fn a_board_laid_underside_up_says_about_which_edge_and_marks_its_back_edge() {
    let source = "top = board('top', [800, 400, 29], material = 'DTD')\n\
         hole(top, 'z-', world = (700, 390, 0), diameter = 8, depth = 20, id = 'from below')\n";
    let model = ketchup_program::evaluate("turned.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let top = part(&export, "top");
    let dxf = top.dxf();
    let text = String::from_utf8(dxf.clone()).expect("ASCII");
    assert!(
        text.contains("turned over: lay the part underside (as drawn) up"),
        "{text}"
    );
    assert!(
        text.contains("turn about long edge: X stays, Y=0 goes to Y=400"),
        "{text}"
    );
    assert!(
        text.contains("back edge at Y=0, back-left corner X=0 Y=0"),
        "{text}"
    );
    // The marked edge, read back: a line along the whole part at Y=0, and
    // the corner at X=0 on it.
    let read = profiles(&dxf);
    let edge = read
        .get("SETUP_EDGE")
        .unwrap_or_else(|| panic!("no SETUP_EDGE: {read:#?}"));
    let line = edge
        .iter()
        .flatten()
        .find_map(|segment| match segment {
            ProfileSegment::Line { start_mm, end_mm } => Some((*start_mm, *end_mm)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no edge line: {edge:#?}"));
    assert_eq!(line, ([0.0, 0.0], [800.0, 0.0]));
    let corner = edge
        .iter()
        .flatten()
        .find_map(|segment| match segment {
            ProfileSegment::CircularArc { center_mm, .. } => Some(*center_mm),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no corner mark: {edge:#?}"));
    assert_eq!(corner, [0.0, 0.0]);
    // Turned about the long edge, X stays; the hole lies 10 mm from the
    // marked back edge.
    let hole = top
        .entities
        .iter()
        .find_map(|entity| match entity {
            Entity::Circle {
                layer, center_mm, ..
            } if layer.starts_with("DRILL") => Some(*center_mm),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no hole: {top:#?}"));
    assert_eq!(hole[0], 700.0);
    assert_eq!((hole[1] - line.0[1]).abs(), 10.0, "{hole:?} {line:?}");
    // A board laid top up needs no turn and says none; it says only what X
    // and Y are measured from.
    let plain = "top = board('top', [800, 400, 29], material = 'DTD')\n\
         hole(top, 'z+', world = (700, 390, 29), diameter = 8, depth = 20, id = 'from above')\n";
    let model = ketchup_program::evaluate("plain.star", plain, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let plain = String::from_utf8(part(&cnc_parts(&model), "top").dxf()).expect("ASCII");
    assert!(
        !plain.contains("SETUP_EDGE") && !plain.contains("turn"),
        "{plain}"
    );
    assert!(
        plain.contains("1\nX/Y from finished edge incl. banding: 800 x 400\n"),
        "{plain}"
    );
}

/// Review 2026-10-31 MF-83: a hole drilled through a board from its edge was written as
/// deep as the board is thick: `HDRILL_D8_Z18`, a line of 18 mm across a board 400 wide.
/// Through, it goes across the board along its way in.
#[test]
fn a_hole_through_a_board_from_its_edge_crosses_the_board() {
    let source = "side = board('side', [18, 400, 720], material = 'DTD')\n\
         hole(side, 'y-', world = (9, 0, 300), diameter = 8, depth = 400, through = True, id = 'rod')\n";
    let model = ketchup_program::evaluate("edge.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let side = part(&export, "side");
    let edge = side
        .entities
        .iter()
        .find_map(|entity| match entity {
            Entity::Line {
                layer,
                start_mm,
                end_mm,
            } => Some((layer.as_str(), *start_mm, *end_mm)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no edge hole: {side:#?}"));
    assert_eq!(edge, ("HDRILL_D8_Z400_H9", [300.0, 400.0], [300.0, 0.0]));
}

fn layers(part: &CncPart) -> Vec<String> {
    part.entities
        .iter()
        .map(|entity| entity.layer().to_owned())
        .collect()
}

/// Review 2026-11-01 MF-100: a tapped hole was written as its core drill
/// alone, `DRILL_D5_Z15`, and its thread was lost without a word. The thread
/// is drawn on a layer of its own, from a face or into an edge.
#[test]
fn a_tapped_hole_draws_its_thread_on_a_layer_of_its_own() {
    let source = "plate = board('plate', [600, 400, 18], material = 'DTD')\n\
         hole(plate, 'z+', world = (100, 100, 18), diameter = 5, depth = 15, thread = ('M6', 8), id = 'tap')\n\
         hole(plate, 'z-', world = (300, 100, 0), diameter = 6.8, depth = 17, thread = ('M8', 10), id = 'below')\n\
         hole(plate, 'y-', world = (200, 0, 9), diameter = 5, depth = 30, thread = ('M6', 20), id = 'edge')\n";
    let model = ketchup_program::evaluate("tap.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let plate = part(&export, "plate");
    let layers = layers(plate);
    for layer in [
        "DRILL_D5_Z15",
        "TAP_M6X1_Z8",
        "DRILL_D6_8_Z17_BOTTOM",
        "TAP_M8X1_25_Z10_BOTTOM",
        "HDRILL_D5_Z30_H9",
        "HTAP_M6X1_Z20_H9",
    ] {
        assert!(layers.iter().any(|l| l == layer), "no {layer}: {layers:?}");
    }
    assert!(profiles(&plate.dxf()).contains_key("TAP_M6X1_Z8"));
}

/// Review 2026-11-01 MF-101: a blind hole or pocket deeper than the part was
/// written at its depth, `DRILL_D8_Z25` in an 18 mm board, so the machine
/// drilled into the table; an edge hole 600 deep into a 400 board was drawn
/// out of the outline. Each goes through the part and no further, a pocket
/// as a cutout.
#[test]
fn a_hole_or_pocket_deeper_than_the_part_goes_through_it_and_no_further() {
    let source = "plate = board('plate', [600, 400, 18], material = 'DTD')\n\
         hole(plate, 'z+', world = (100, 100, 18), diameter = 8, depth = 25, id = 'deep')\n\
         hole(plate, 'z-', world = (300, 100, 0), diameter = 8, depth = 25, id = 'deep below')\n\
         hole(plate, 'y-', world = (200, 0, 9), diameter = 8, depth = 600, id = 'long')\n\
         pocket(plate, 'z+', rect = (400, 200, 500, 300), depth = 30, id = 'deep pocket')\n";
    let model = ketchup_program::evaluate("deep.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let plate = part(&export, "plate");
    let layers = layers(plate);
    assert_eq!(
        layers.iter().filter(|l| *l == "DRILL_D8_Z18").count(),
        2,
        "{layers:?}"
    );
    assert!(
        layers.iter().any(|l| l == "HDRILL_D8_Z400_H9"),
        "{layers:?}"
    );
    assert!(layers.iter().any(|l| l == "CUTOUT"), "{layers:?}");
    for entity in &plate.entities {
        if let Entity::Line {
            start_mm, end_mm, ..
        } = entity
        {
            for point in [start_mm, end_mm] {
                assert!(
                    (0.0..=600.0).contains(&point[0]) && (0.0..=400.0).contains(&point[1]),
                    "{entity:?} leaves the outline"
                );
            }
        }
    }
}

#[test]
fn a_profile_keeps_its_arcs_and_its_cuts_are_a_cutout_or_a_pocket() {
    let export = export();
    let top = part(&export, "top");
    assert_eq!(top.thickness_mm, 18.0);
    assert_eq!(top.size_mm, [600.0, 300.0]);
    let read = profiles(&top.dxf());
    let contour = &read["CONTOUR"][0];
    let arcs = contour
        .iter()
        .filter(|segment| matches!(segment, ProfileSegment::CircularArc { .. }))
        .count();
    assert_eq!(
        (contour.len(), arcs),
        (8, 4),
        "four sides, four rounded corners"
    );
    let cutout = &read["CUTOUT"][0];
    assert!(
        cutout.iter().all(|segment| matches!(
            segment,
            ProfileSegment::CircularArc { center_mm, .. } if *center_mm == [150.0, 150.0]
        )),
        "the grommet is a circle: {cutout:?}"
    );
    assert_eq!(read["POCKET_Z5"].len(), 1);
}

/// Review 2026-10-31 P3 MF: an outline kept the turn of its profile, so a part
/// laid underside up, or a profile given clockwise, had its contour clockwise.
/// Every outline is counterclockwise, its bulges with it.
#[test]
fn every_outline_turns_counterclockwise_however_the_profile_turns_and_the_part_lies() {
    let source = "role = {FABRICATION_ROLE: MANUFACTURED_ITEM}\n\
         cw = extrude('cw', profile = round_corners([(0, 0), (0, 300), (600, 300), (600, 0)], 20),\n\
                      distance = 18, attributes = role)\n\
         cut(cw, profile = [(400, 100), (400, 200), (500, 200), (500, 100)], depth = 5, name = 'inlay')\n\
         cut(cw, profile = [['s1', [200, 150], [100, 150], {'center': (150, 150), 'clockwise': True}],\n\
                            ['s2', [100, 150], [200, 150], {'center': (150, 150), 'clockwise': True}]],\n\
             through = True, name = 'grommet')\n\
         under = extrude('under', profile = round_corners([(0, 0), (600, 0), (600, 300), (0, 300)], 20),\n\
                         distance = 18, at = (0, 1000, 0), attributes = role)\n\
         hole(under, 'start', world = (100, 1100, 0), diameter = 5, depth = 10, id = 'from below')\n";
    let model = ketchup_program::evaluate("turn.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    for name in ["cw", "under"] {
        let drawn = part(&export, name);
        let mut outlines = 0;
        for entity in &drawn.entities {
            let Entity::Outline { layer, vertices } = entity else {
                continue;
            };
            outlines += 1;
            // Twice the area: the polygon of the vertices plus each bulge's
            // circular segment, positive for a counterclockwise arc.
            let doubled: f64 = (0..vertices.len())
                .map(|index| {
                    let ((a, bulge), (b, _)) =
                        (vertices[index], vertices[(index + 1) % vertices.len()]);
                    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
                    let sweep = 4.0 * bulge.atan();
                    let segment = if bulge == 0.0 {
                        0.0
                    } else {
                        let radius = chord / (2.0 * (sweep / 2.0).sin());
                        radius * radius * (sweep - sweep.sin())
                    };
                    a[0] * b[1] - b[0] * a[1] + segment
                })
                .sum();
            assert!(
                doubled > 0.0,
                "{name} {layer} turns clockwise: {vertices:?}"
            );
        }
        assert!(outlines >= 1, "{drawn:#?}");
    }
    assert_eq!(
        part(&export, "cw")
            .entities
            .iter()
            .filter(|entity| matches!(entity, Entity::Outline { .. }))
            .count(),
        3,
        "contour, inlay and grommet"
    );
}

/// A framed wall sheathed with OSB boards: every board is drawn, 15 thick,
/// and the outlines read back cover the wall less its window.
#[test]
fn every_sheathing_piece_of_a_buildup_is_drawn_and_together_they_cover_the_wall() {
    let source = "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3000, height = 2500,\n\
         layers = [{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625},\n\
                   {'name': 'osb', 'thickness': 15, 'material': 'OSB', 'sheet': (1250, 2500), 'grain': 'v'}],\n\
         openings = [(1000, 800, 900, 1200)])\n";
    let model = ketchup_program::evaluate("wall.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    assert_eq!(export.not_drawn, [], "the framing is bars, the OSB drawn");
    let osb = model
        .parts
        .iter()
        .filter(|part| part.material.as_deref() == Some("OSB"))
        .count();
    assert!(osb > 2);
    assert_eq!(export.parts.len(), osb, "{export:#?}");
    let mut area = 0.0;
    for part in &export.parts {
        assert_eq!(part.thickness_mm, 15.0, "{}", part.part);
        let read = profiles(&part.dxf());
        let [outline] = read["CONTOUR"].as_slice() else {
            panic!("{}: {read:?}", part.part);
        };
        let points = outline.iter().map(start).collect::<Vec<_>>();
        area += (0..points.len())
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            .abs()
            / 2.0;
    }
    assert!(
        (area - (3000.0 * 2500.0 - 900.0 * 1200.0)).abs() < 1e-3,
        "{area}"
    );
}

/// MF-60: the insulation between the studs is put in on site, not cut on a
/// CNC: only the sheathing is drawn.
#[test]
fn the_infill_of_a_framed_layer_is_not_drawn() {
    let source = "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3000, height = 2500,\n\
         layers = [{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625,\n\
                    'infill': 'mineral wool'},\n\
                   {'name': 'osb', 'thickness': 15, 'material': 'OSB', 'sheet': (1250, 2500)}])\n";
    let model = ketchup_program::evaluate("wall.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    assert!(
        model
            .parts
            .iter()
            .any(|part| part.material.as_deref() == Some("mineral wool")),
        "the wall has its infill"
    );
    let export = cnc_parts(&model);
    assert_eq!(export.not_drawn, []);
    assert!(!export.parts.is_empty());
    assert!(
        export.parts.iter().all(|part| part.thickness_mm == 15.0),
        "{:?}",
        export
            .parts
            .iter()
            .map(|part| (&part.part, part.thickness_mm))
            .collect::<Vec<_>>()
    );
}

/// MF-60: roofing and cladding are laid on site, not cut from boards on a CNC.
/// A sheet layer without a role is drawn only when it is laid from boards
/// ("sheet") or its material is a board; any other layer is built on site and
/// a warning names it.
#[test]
fn roofing_and_cladding_of_a_buildup_are_not_drawn() {
    for (outer, material) in [
        (
            "{'name': 'krytina', 'thickness': 0.6, 'material': 'sheet metal roofing'}",
            "sheet metal roofing",
        ),
        (
            "{'name': 'obklad', 'thickness': 20, 'material': 'larch cladding'}",
            "larch cladding",
        ),
    ] {
        let source = format!(
            "buildup('roof', (0, 0, 0), (1, 0, 0), (0, 1, 0), 3000, height = 2500,\n\
             layers = [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625,\n\
                        'infill': 'mineral wool'}},\n\
                       {{'name': 'osb', 'thickness': 15, 'material': 'OSB', 'sheet': (1250, 2500)}},\n\
                       {{'name': 'gypsum', 'thickness': 12.5, 'material': 'gypsum board'}},\n\
                       {outer}])\n"
        );
        let model = ketchup_program::evaluate("roof.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        assert!(
            model
                .parts
                .iter()
                .any(|part| part.material.as_deref() == Some(material)),
            "the roof has its outer layer"
        );
        let export = cnc_parts(&model);
        assert_eq!(export.not_drawn, []);
        let drawn: Vec<_> = export
            .parts
            .iter()
            .map(|part| (&part.part, part.thickness_mm))
            .collect();
        assert!(
            export
                .parts
                .iter()
                .all(|part| part.thickness_mm == 15.0 || part.thickness_mm == 12.5),
            "{drawn:?}"
        );
        assert!(drawn.iter().any(|(_, t)| *t == 12.5), "{drawn:?}");
        let warnings: Vec<_> = ketchup_program::validate(&model)
            .into_iter()
            .filter(|issue| issue.severity == ketchup_program::Severity::Warning)
            .map(|issue| issue.message)
            .collect();
        assert!(
            warnings
                .iter()
                .any(|message| message.contains(material) && message.contains("built on site")),
            "{warnings:?}"
        );
    }
}

/// MF-60: boards are recognised by the words of their material, also in
/// Slovak as in the review's tiny-house, and roofing named in Slovak is not
/// drawn. A material known as neither a board nor a site-laid material is
/// still drawn, with a warning: a missing board in the shop costs more than a
/// spare drawing.
#[test]
fn boards_named_in_slovak_are_drawn_and_slovak_roofing_is_not() {
    let source = "buildup('roof', (0, 0, 0), (1, 0, 0), (0, 1, 0), 3000, height = 2500,\n\
         layers = [{'name': 'sadrokartón', 'thickness': 12.5, 'material': 'sadrokartón'},\n\
                   {'name': 'krokvy', 'thickness': 180, 'material': 'KVH C24', 'spacing': 900,\n\
                    'infill': 'minerálna vlna'},\n\
                   {'name': 'fasáda', 'thickness': 32.5, 'material': 'drevovláknitá doska'},\n\
                   {'name': 'krytina', 'thickness': 35.5, 'material': 'plechová krytina'},\n\
                   {'name': 'vrstva', 'thickness': 10, 'material': 'MgO'}])\n";
    let model = ketchup_program::evaluate("roof.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    assert_eq!(export.not_drawn, []);
    let mut drawn: Vec<_> = export.parts.iter().map(|part| part.thickness_mm).collect();
    drawn.sort_by(f64::total_cmp);
    drawn.dedup();
    assert_eq!(drawn, [10.0, 12.5, 32.5]);
    let warnings: Vec<_> = ketchup_program::validate(&model)
        .into_iter()
        .filter(|issue| issue.severity == ketchup_program::Severity::Warning)
        .map(|issue| issue.message)
        .collect();
    assert!(
        warnings.iter().any(
            |message| message.contains("plechová krytina") && message.contains("built on site")
        ),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|message| message.contains("MgO") && message.contains("neither")),
        "{warnings:?}"
    );
    assert!(
        !warnings
            .iter()
            .any(|message| message.contains("built on site")
                && (message.contains("sadrokartón") || message.contains("drevovláknitá"))),
        "{warnings:?}"
    );
}

/// MF-61: a rounded handle 60 x 40 and 3 000 long is no flat part; drawn along
/// its extrusion it would be a 60 x 40 outline 3 000 thick, its end screw a
/// drill into the face.
#[test]
fn a_profile_longer_than_it_is_wide_is_not_a_flat_part() {
    let source = "handle = extrude('handle', profile = round_corners([(0, 0), (60, 0), (60, 40), (0, 40)], 10),\n\
         distance = 3000, attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n\
         hole(handle, 'end', world = (30, 20, 3000), diameter = 8, depth = 40, id = 'end screw')\n";
    let model = ketchup_program::evaluate("handle.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    assert_eq!(export.parts, [], "{export:#?}");
    assert_eq!(export.not_drawn.len(), 1);
    assert_eq!(
        export.not_drawn[0].reason.to_string(),
        "it is not a flat part: it is 3000 mm along the axis it would be drawn along, more than across"
    );
}

#[test]
fn only_made_parts_are_drawn_and_a_shape_no_face_drawing_holds_is_named() {
    let export = export();
    let drawn = export
        .parts
        .iter()
        .map(|part| part.part.as_str())
        .collect::<Vec<_>>();
    assert_eq!(drawn, ["Bočnica ľavá", "top"], "the bar is no CNC part");
    let not_drawn = export
        .not_drawn
        .iter()
        .map(|part| (part.part.as_str(), part.reason.to_string()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(not_drawn["plain"], "it has no fabrication role");
    assert!(not_drawn["bent"].contains("mirror"), "{not_drawn:?}");
    // The archive holds every drawing and the table naming what is missing.
    let zip = export.zip();
    let csv = String::from_utf8_lossy(&zip);
    assert!(csv.contains("Bocnica_lava.dxf") && csv.contains("top.dxf"));
    assert!(csv.contains("parts.csv") && csv.contains("bent,,,,,,"));
}

/// Operator kitchen 2026-11-28: a flat part production(tags=…) names is drawn
/// without a fabrication role of its own; the scope already says it is made.
#[test]
fn a_production_scope_part_without_a_role_is_drawn() {
    let source = "doska = extrude('doska', profile = [(0, 0), (600, 0), (600, 400), (0, 400)], distance = 12)\n\
         tag(doska, 'Vyroba HPL')\n\
         extrude('drez', profile = [(0, 0), (400, 0), (400, 400), (0, 400)], distance = 200, at = (2000, 0, 0))\n\
         production(tags = ['Vyroba HPL'])\n";
    let model = ketchup_program::evaluate("scope.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let export = cnc_parts(&model);
    let drawn = export
        .parts
        .iter()
        .map(|part| part.part.as_str())
        .collect::<Vec<_>>();
    assert_eq!(drawn, ["doska"], "{export:#?}");
    assert_eq!(export.not_drawn, [], "the sink is out of the scope");
}
