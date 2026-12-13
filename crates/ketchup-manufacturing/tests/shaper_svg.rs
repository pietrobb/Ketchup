//! Shaper Origin SVG: each face of a made panel as one 1:1 millimetre SVG whose
//! shapes carry their cut type and depth (operator 2026-11-28, the kitchen).

use crate::fabrication_validation::{
    FABRICATION_ROLE_DIMENSION, GRAPH_BASE_BODY, GRAPH_BASE_PROFILE, GRAPH_DEFINITION, GRAPH_LEFT,
    GRAPH_RIGHT, MANUFACTURED_ITEM_CATEGORY, exact_graph_document_fabrication_projection,
    rectangular_profile_cut_fabrication_projection,
};
use ketchup_manufacturing::fabrication::{
    FABRICATION_ROLE_DIMENSION_V1, GeneralFabricationError, MANUFACTURED_ITEM_ROLE_V1,
    SHAPER_REPORT, ShaperFace, ShopElement, ShopFormat,
};
use ketchup_model::document::{
    BooleanOperation, CanonicalCommand, ChamferMode, CommandBatch, Dimension, DocumentStore,
    EdgeFinishKind, EdgeRef, FeatureId, FeatureKind, OccurrenceId, ProfileEdgeReference,
    ProfileFaceReference, ProfileSegment, Transform,
};

const SINK_PROFILE: FeatureId = FeatureId(60);
const SINK_CUT: FeatureId = FeatureId(61);
const HOLE_PROFILE: FeatureId = FeatureId(62);
const HOLE_CUT: FeatureId = FeatureId(63);
const POCKET_PROFILE: FeatureId = FeatureId(64);
const POCKET_CUT: FeatureId = FeatureId(65);

fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> ProfileSegment {
    ProfileSegment::Line { start_mm, end_mm }
}

fn circle(center: [f64; 2], radius: f64) -> Vec<ProfileSegment> {
    let east = [center[0] + radius, center[1]];
    let north = [center[0], center[1] + radius];
    let west = [center[0] - radius, center[1]];
    let south = [center[0], center[1] - radius];
    [(east, north), (north, west), (west, south), (south, east)]
        .into_iter()
        .map(|(start_mm, end_mm)| ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm: center,
            clockwise: false,
        })
        .collect()
}

/// A 600 x 400 x 18 mm worktop drawn on its bottom face and extruded up, with
/// one corner rounded R50, a sink opening cut through, a 20 mm hole through
/// and a 5 mm pocket milled down from its top face; two copies placed by
/// `transform` 1000 mm apart.
fn worktop_document(transform: impl Fn(f64) -> Transform) -> DocumentStore {
    turned_worktop_document(transform, 0.0)
}

/// `segment` turned by `degrees` anticlockwise about the profile origin.
fn turned(segment: ProfileSegment, degrees: f64) -> ProfileSegment {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let turn = |[x, y]: [f64; 2]| [x * cos - y * sin, x * sin + y * cos];
    match segment {
        ProfileSegment::Line { start_mm, end_mm } => line(turn(start_mm), turn(end_mm)),
        ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => ProfileSegment::CircularArc {
            start_mm: turn(start_mm),
            end_mm: turn(end_mm),
            center_mm: turn(center_mm),
            clockwise,
        },
        other => other,
    }
}

/// The worktop with all its profiles drawn turned by `degrees` in the plane
/// it is drawn on, as a worktop along a wall that is not square is.
fn turned_worktop_document(transform: impl Fn(f64) -> Transform, degrees: f64) -> DocumentStore {
    worktop_with_pocket(transform, degrees, [[400.0, 50.0], [500.0, 100.0]])
}

/// The worktop with its 5 mm pocket drawn over `pocket` (low and high corner).
fn worktop_with_pocket(
    transform: impl Fn(f64) -> Transform,
    degrees: f64,
    pocket: [[f64; 2]; 2],
) -> DocumentStore {
    worktop_of(transform, degrees, pocket, "18", "Worktop")
}

/// The worktop `thickness_mm` thick, its definition named `name`.
fn worktop_of(
    transform: impl Fn(f64) -> Transform,
    degrees: f64,
    pocket: [[f64; 2]; 2],
    thickness_mm: &str,
    name: &str,
) -> DocumentStore {
    let profile = |id, name: &str, segments: Vec<ProfileSegment>| CanonicalCommand::CreateFeature {
        id,
        definition_id: GRAPH_DEFINITION,
        name: name.to_owned(),
        kind: FeatureKind::Profile {
            segments: segments
                .into_iter()
                .map(|segment| turned(segment, degrees))
                .collect(),
            closed: true,
        },
    };
    let rectangle = |[x0, y0]: [f64; 2], [x1, y1]: [f64; 2]| {
        vec![
            line([x0, y0], [x1, y0]),
            line([x1, y0], [x1, y1]),
            line([x1, y1], [x0, y1]),
            line([x0, y1], [x0, y0]),
        ]
    };
    let occurrence = |id: OccurrenceId, x_mm| CanonicalCommand::CreateOccurrence {
        id,
        definition_id: GRAPH_DEFINITION,
        name: format!("Worktop {}", id.0),
        transform: transform(x_mm),
        parent: None,
        tags: Default::default(),
        visible: true,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: name.to_owned(),
            },
            profile(
                GRAPH_BASE_PROFILE,
                "worktop outline",
                vec![
                    line([0.0, 0.0], [600.0, 0.0]),
                    line([600.0, 0.0], [600.0, 350.0]),
                    ProfileSegment::CircularArc {
                        start_mm: [600.0, 350.0],
                        end_mm: [550.0, 400.0],
                        center_mm: [550.0, 350.0],
                        clockwise: false,
                    },
                    line([550.0, 400.0], [0.0, 400.0]),
                    line([0.0, 400.0], [0.0, 0.0]),
                ],
            ),
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "18 mm worktop".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal(thickness_mm).unwrap(),
                ),
            },
            profile(
                SINK_PROFILE,
                "sink opening",
                rectangle([100.0, 100.0], [300.0, 250.0]),
            ),
            CanonicalCommand::CreateFeature {
                id: SINK_CUT,
                definition_id: GRAPH_DEFINITION,
                name: "sink cut".to_owned(),
                kind: FeatureKind::through_cut(GRAPH_BASE_BODY, SINK_PROFILE),
            },
            profile(HOLE_PROFILE, "tap hole", circle([450.0, 200.0], 10.0)),
            CanonicalCommand::CreateFeature {
                id: HOLE_CUT,
                definition_id: GRAPH_DEFINITION,
                name: "tap hole cut".to_owned(),
                kind: FeatureKind::through_cut(SINK_CUT, HOLE_PROFILE),
            },
            profile(
                POCKET_PROFILE,
                "hinge pocket",
                rectangle(pocket[0], pocket[1]),
            ),
            CanonicalCommand::CreateFeature {
                id: POCKET_CUT,
                definition_id: GRAPH_DEFINITION,
                name: "5 mm hinge pocket".to_owned(),
                kind: FeatureKind::pocket(
                    HOLE_CUT,
                    POCKET_PROFILE,
                    Dimension::from_decimal("5").unwrap(),
                ),
            },
            occurrence(GRAPH_LEFT, 0.0),
            occurrence(GRAPH_RIGHT, 1000.0),
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(
                    MANUFACTURED_ITEM_CATEGORY,
                    MANUFACTURED_ITEM_ROLE_V1.to_owned(),
                )],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_LEFT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(MANUFACTURED_ITEM_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(MANUFACTURED_ITEM_CATEGORY),
            },
        ]))
        .unwrap();
    document.discard_history_before_current();
    document
}

/// The shapes of one SVG: cut type, depth and the bounding box of the shape
/// in SVG millimetres (y down).
fn shapes(svg: &str) -> Vec<(String, Option<String>, [f64; 4])> {
    let attribute = |element: &str, name: &str| {
        let start = element.find(&format!(" {name}=\""))? + name.len() + 3;
        let end = element[start..].find('"')? + start;
        Some(element[start..end].to_owned())
    };
    svg.split('<')
        .filter(|element| element.starts_with("path ") || element.starts_with("circle "))
        .map(|element| {
            let bounds = if element.starts_with("circle ") {
                let value = |name| attribute(element, name).unwrap().parse::<f64>().unwrap();
                let (cx, cy, r) = (value("cx"), value("cy"), value("r"));
                [cx - r, cy - r, cx + r, cy + r]
            } else {
                let path = attribute(element, "d").unwrap();
                let mut numbers = Vec::new();
                let mut command = ' ';
                for token in path.split_whitespace() {
                    match token.parse::<f64>() {
                        Ok(number) => numbers.push((command, number)),
                        Err(_) => command = token.chars().next().unwrap(),
                    }
                }
                // An arc's end point is the last two of its seven numbers.
                let mut points = Vec::new();
                let mut index = 0;
                while index < numbers.len() {
                    let take = if numbers[index].0 == 'A' { 7 } else { 2 };
                    let group = &numbers[index..index + take];
                    points.push([group[take - 2].1, group[take - 1].1]);
                    index += take;
                }
                points.iter().fold(
                    [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ],
                    |[x0, y0, x1, y1], [x, y]| [x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y)],
                )
            };
            (
                attribute(element, "shaper:cutType").unwrap(),
                attribute(element, "shaper:cutDepth"),
                bounds,
            )
        })
        .collect()
}

fn shape<'a>(
    shapes: &'a [(String, Option<String>, [f64; 4])],
    cut: &str,
    bounds: [f64; 4],
) -> &'a (String, Option<String>, [f64; 4]) {
    shapes
        .iter()
        .find(|(kind, _, found)| {
            kind == cut
                && found
                    .iter()
                    .zip(bounds)
                    .all(|(found, expected)| (found - expected).abs() < 1e-6)
        })
        .unwrap_or_else(|| panic!("no {cut} shape at {bounds:?} in {shapes:?}"))
}

/// The worktop placed upright: the two copies 1000 mm apart.
fn upright(x_mm: f64) -> Transform {
    Transform::from_translation(x_mm, 0.0, 0.0).unwrap()
}

/// The worktop turned over about its length, its drawn face up.
fn upside_down(x_mm: f64) -> Transform {
    Transform::from_matrix([
        1.0, 0.0, 0.0, x_mm, //
        0.0, -1.0, 0.0, 400.0, //
        0.0, 0.0, -1.0, 18.0, //
        0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

#[test]
fn a_worktop_is_one_svg_of_its_top_face_with_its_cut_types_and_depths() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_document(upright),
        "shaper-worktop-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    let faces = export
        .files
        .iter()
        .map(|file| {
            (
                file.file_name.as_str(),
                file.part.as_str(),
                file.face,
                file.quantity,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(faces, [("01 Worktop A.svg", "Worktop", ShaperFace::A, 2)]);

    // Face A is the top face, seen from above: the outline, the sink opening
    // and the hole cut through the 18 mm, and the pocket milled 5 mm into it.
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    assert!(
        top.contains("xmlns:shaper=\"http://www.shapertools.com/namespaces/shaper\"")
            && top.contains("width=\"600mm\" height=\"400mm\" viewBox=\"0 0 600 400\""),
        "{top}"
    );
    let top_shapes = shapes(top);
    assert_eq!(top_shapes.len(), 4, "{top_shapes:?}");
    let outline = shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    assert_eq!(outline.1.as_deref(), Some("18mm"));
    // The rounded corner at the far right of the model is at the top right of
    // the sheet, drawn anticlockwise as the model draws it.
    assert!(top.contains("A 50 50 0 0 0 550 0"), "{top}");
    let sink = shape(&top_shapes, "inside", [100.0, 150.0, 300.0, 300.0]);
    assert_eq!(sink.1.as_deref(), Some("18mm"));
    let hole = shape(&top_shapes, "inside", [440.0, 190.0, 460.0, 210.0]);
    assert_eq!(hole.1.as_deref(), Some("18mm"));
    let pocket = shape(&top_shapes, "pocket", [400.0, 300.0, 500.0, 350.0]);
    assert_eq!(pocket.1.as_deref(), Some("5mm"));
    // Origin reads the cut type from the colours too, so they must agree.
    for paint in [
        "fill=\"#000000\" stroke=\"#000000\" stroke-width=\"0.2\" shaper:cutType=\"outside\"",
        "fill=\"#FFFFFF\" stroke=\"#000000\" stroke-width=\"0.2\" shaper:cutType=\"inside\"",
        "fill=\"#7F7F7F\" stroke=\"none\" shaper:cutType=\"pocket\"",
    ] {
        assert!(top.contains(paint), "{paint} in {top}");
    }

    let report = export.report();
    assert!(
        report.contains("01 Worktop, 2 pieces, 600 x 400 x 18 mm")
            && report.contains("face A: 1 outside 18 mm, 2 inside 18 mm, 1 pocket 5 mm"),
        "{report}"
    );
    let zip = export.zip().unwrap();
    for name in ["01 Worktop A.svg", SHAPER_REPORT] {
        assert!(
            zip.windows(name.len())
                .any(|window| window == name.as_bytes()),
            "{name} is not in the package"
        );
    }
}

/// A worktop drawn at a slant, along a wall that is not square, is laid out
/// along its own edges: its sheet and reported size are 600 x 400, not the
/// slanted box around it, and its cuts keep their places on it (operator
/// kitchen 2026-11-28: worktops 0.54 degrees off the axes).
#[test]
fn a_worktop_drawn_at_a_slant_is_laid_out_along_its_own_edges() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        turned_worktop_document(upright, 3.0),
        "shaper-slanted-worktop-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    assert_eq!(export.files.len(), 1);
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    assert!(
        top.contains("width=\"600mm\" height=\"400mm\" viewBox=\"0 0 600 400\""),
        "{top}"
    );
    let top_shapes = shapes(top);
    assert_eq!(top_shapes.len(), 4, "{top_shapes:?}");
    shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    shape(&top_shapes, "inside", [100.0, 150.0, 300.0, 300.0]);
    shape(&top_shapes, "inside", [440.0, 190.0, 460.0, 210.0]);
    shape(&top_shapes, "pocket", [400.0, 300.0, 500.0, 350.0]);
    assert!(
        export
            .report()
            .contains("01 Worktop, 2 pieces, 600 x 400 x 18 mm"),
        "{}",
        export.report()
    );
}

/// A pocket drawn past the worktop's edge, as a connector pocket drawn across
/// a joint is, is cut only where the worktop is: its shape ends at the edge
/// (operator kitchen 2026-11-28: K TOP pockets ran 50 mm off the worktops).
#[test]
fn a_pocket_drawn_past_the_edge_is_cut_only_on_the_part() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_with_pocket(upright, 0.0, [[400.0, -30.0], [500.0, 100.0]]),
        "shaper-edge-pocket-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    let top_shapes = shapes(top);
    assert_eq!(top_shapes.len(), 4, "{top_shapes:?}");
    let pocket = shape(&top_shapes, "pocket", [400.0, 300.0, 500.0, 400.0]);
    assert_eq!(pocket.1.as_deref(), Some("5mm"));
}

/// Review R1202ac §4: a pocket drawn round the worktop's R50 corner is cut
/// only to the rounding; clipped to the plan rectangle, it ran on into the
/// corner the rounding takes away.
#[test]
fn a_pocket_drawn_round_a_rounded_corner_ends_at_the_rounding() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_with_pocket(upright, 0.0, [[560.0, 300.0], [620.0, 420.0]]),
        "shaper-corner-pocket-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    let pocket = shapes(top)
        .into_iter()
        .find(|(kind, _, _)| kind == "pocket")
        .unwrap_or_else(|| panic!("no pocket in {top}"));
    assert_eq!(pocket.1.as_deref(), Some("5mm"));
    // Seen from above (y down from the top edge at 400 mm), the rounding
    // leaves the pocket's corner at x 560 at 400 - (350 + sqrt(50² - 10²)).
    let top_edge = 400.0 - (350.0 + (50.0_f64 * 50.0 - 10.0 * 10.0).sqrt());
    let [x0, y0, x1, y1] = pocket.2;
    assert!(
        (x0 - 560.0).abs() < 1e-3 && (x1 - 600.0).abs() < 1e-3 && (y1 - 100.0).abs() < 1e-3,
        "{pocket:?}"
    );
    assert!((y0 - top_edge).abs() < 1e-3, "{pocket:?} {top}");
}

/// Review R1202ac §4: Origin cuts an opening only with a bit narrower than
/// it, and which bit Origin holds is not known here, so the report names each
/// part's narrowest opening: a 2.5 mm slot needs a bit under 2.5 mm.
#[test]
fn a_part_s_narrowest_opening_is_named_in_the_report() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_with_pocket(upright, 0.0, [[400.0, 50.0], [402.5, 100.0]]),
        "shaper-slot-pocket-result",
        POCKET_CUT,
    );
    let report = projection.shaper_origin_svgs(&snapshot).unwrap().report();
    assert!(report.contains("; narrowest opening 2.5 mm\n"), "{report}");
    // The 20 mm tap hole is narrower than the sink and the 100 x 50 pocket.
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_document(upright),
        "shaper-worktop-opening-result",
        POCKET_CUT,
    );
    let report = projection.shaper_origin_svgs(&snapshot).unwrap().report();
    assert!(report.contains("; narrowest opening 20 mm\n"), "{report}");
}

/// The face turned up in the model is face A: a worktop placed upside down
/// has its pocket in the face turned down, which face B holds, seen from
/// below, with the outline as a guide to line the part up.
#[test]
fn a_pocket_in_the_face_turned_down_is_cut_from_face_b() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_document(upside_down),
        "shaper-upside-down-worktop-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    let faces = export
        .files
        .iter()
        .map(|file| (file.file_name.as_str(), file.face))
        .collect::<Vec<_>>();
    assert_eq!(
        faces,
        [
            ("01 Worktop A.svg", ShaperFace::A),
            ("01 Worktop B.svg", ShaperFace::B)
        ]
    );
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    let top_shapes = shapes(top);
    assert_eq!(top_shapes.len(), 3, "{top_shapes:?}");
    shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    shape(&top_shapes, "inside", [100.0, 100.0, 300.0, 250.0]);
    shape(&top_shapes, "inside", [440.0, 190.0, 460.0, 210.0]);

    let bottom = std::str::from_utf8(&export.files[1].svg).unwrap();
    let bottom_shapes = shapes(bottom);
    assert_eq!(bottom_shapes.len(), 2, "{bottom_shapes:?}");
    let guide = shape(&bottom_shapes, "guide", [0.0, 0.0, 600.0, 400.0]);
    assert_eq!(guide.1, None, "a guide is not cut");
    // Seen from below the rounded corner is mirrored to the left.
    assert!(bottom.contains("A 50 50 0 0 0 50 400"), "{bottom}");
    let pocket = shape(&bottom_shapes, "pocket", [100.0, 50.0, 200.0, 100.0]);
    assert_eq!(pocket.1.as_deref(), Some("5mm"));
    assert!(
        bottom.contains(
            "fill=\"none\" stroke=\"#0068FF\" stroke-width=\"0.2\" shaper:cutType=\"guide\"/>"
        ),
        "{bottom}"
    );
    let report = export.report();
    assert!(
        report.contains("face A: 1 outside 18 mm, 2 inside 18 mm; face B: 1 pocket 5 mm"),
        "{report}"
    );
}

/// A pocket milled into the end of a 100 x 50 timber enters through no face a
/// handheld router stands on: the part's outline is cut, and the report names
/// the end cut as left to other means, as a worktop's end groove is
/// (operator kitchen 2026-11-28).
#[test]
fn a_cut_into_the_end_of_a_member_is_named_as_left_to_other_means() {
    let (snapshot, projection) = rectangular_profile_cut_fabrication_projection();
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert_eq!(export.files.len(), 1);
    let svg = std::str::from_utf8(&export.files[0].svg).unwrap();
    assert_eq!(shapes(svg).len(), 1, "only the outline: {svg}");
    // The 50 mm deep outline is also deeper than Origin reaches (R1202ac §4).
    let elements = export
        .losses
        .iter()
        .map(|loss| (loss.part.as_str(), loss.element.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        elements,
        [
            (
                "Timber with rectangular profile cut",
                ShopElement::CutNotFromAFace
            ),
            (
                "Timber with rectangular profile cut",
                ShopElement::CutDeeperThanOriginReaches
            )
        ]
    );
    let report = export.report();
    assert!(
        report.contains(
            "Cut without:\n- Timber with rectangular profile cut: a cut that does not enter \
             through a face of the part: Origin stands on a face"
        ),
        "{report}"
    );
}

/// R1202ac §4: a 50 mm board gave `shaper:cutDepth="50mm"` without a word, though
/// Origin cuts at most 43 mm deep. The SVG keeps the model's depths; the report names
/// each cut deeper than Origin reaches.
#[test]
fn a_cut_deeper_than_origin_reaches_is_named_in_the_report() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_of(
            upright,
            0.0,
            [[400.0, 50.0], [500.0, 100.0]],
            "50",
            "Worktop",
        ),
        "shaper-thick-worktop-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    let svg = std::str::from_utf8(&export.files[0].svg).unwrap();
    let outline = shape(&shapes(svg), "outside", [0.0, 0.0, 600.0, 400.0]).clone();
    assert_eq!(outline.1.as_deref(), Some("50mm"));
    let deep = export
        .losses
        .iter()
        .filter(|loss| loss.element == ShopElement::CutDeeperThanOriginReaches)
        .count();
    assert_eq!(
        deep, 3,
        "the outline, the sink and the hole: {:?}",
        export.losses
    );
    let report = export.report();
    assert!(
        report.contains("- Worktop: a cut deeper than 43 mm: Origin cuts at most 43 mm deep"),
        "{report}"
    );
}

/// R1202ac §4: a control character in a part's name made its SVG unreadable XML.
#[test]
fn a_part_name_with_a_control_character_still_gives_readable_xml() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_of(
            upright,
            0.0,
            [[400.0, 50.0], [500.0, 100.0]],
            "18",
            "Work\u{1}top\u{FFFE}",
        ),
        "shaper-control-name-result",
        POCKET_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    let svg = std::str::from_utf8(&export.files[0].svg).unwrap();
    assert!(
        svg.contains("<title>01 Work\u{FFFD}top\u{FFFD}, face A</title>"),
        "{svg}"
    );
    assert!(
        !svg.chars()
            .any(|character| character == '\u{1}' || character == '\u{FFFE}'),
        "{svg:?}"
    );
}

const FINISH: FeatureId = FeatureId(66);

/// The worktop with an `amount` mm chamfer of the `edges` named on its outline.
fn chamfered_worktop(
    edges: Vec<(ProfileFaceReference, ProfileFaceReference)>,
    amount: &str,
) -> DocumentStore {
    let mut document = worktop_document(upright);
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id: FINISH,
            definition_id: GRAPH_DEFINITION,
            name: format!("{amount} mm chamfer"),
            kind: FeatureKind::EdgeFinish {
                target: POCKET_CUT,
                edges: edges
                    .into_iter()
                    .map(|(first, second)| EdgeRef::Named(ProfileEdgeReference { first, second }))
                    .collect(),
                kind: EdgeFinishKind::Chamfer,
                amount: Dimension::from_decimal(amount).unwrap(),
                fillet_radius_stations: Vec::new(),
                chamfer_mode: ChamferMode::Symmetric,
                chamfer_edge_sides: Vec::new(),
            },
        }]))
        .unwrap();
    document
}

fn outline_side(entity_id: u64) -> ProfileFaceReference {
    ProfileFaceReference::Segment {
        entity_id,
        source_name: "worktop outline".to_owned(),
    }
}

/// The kitchen's island top has its top and bottom edges chamfered 1 mm. The
/// chamfer leaves the outline seen from the face as it is, so Origin cuts the
/// part with square edges and the report says to bevel them afterwards; every
/// other format still refuses the part as undescribed (operator kitchen
/// 2026-11-28).
#[test]
fn a_worktop_with_chamfered_face_edges_is_cut_and_the_chamfers_are_named() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        chamfered_worktop(
            vec![
                (outline_side(1), ProfileFaceReference::End),
                (ProfileFaceReference::Start, outline_side(1)),
            ],
            "1",
        ),
        "shaper-chamfered-worktop-result",
        FINISH,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    let top = std::str::from_utf8(&export.files[0].svg).unwrap();
    let top_shapes = shapes(top);
    assert_eq!(top_shapes.len(), 4, "{top_shapes:?}");
    shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    shape(&top_shapes, "inside", [100.0, 150.0, 300.0, 300.0]);
    shape(&top_shapes, "pocket", [400.0, 300.0, 500.0, 350.0]);
    assert_eq!(
        export
            .losses
            .iter()
            .map(|loss| (loss.part.as_str(), &loss.element))
            .collect::<Vec<_>>(),
        [("Worktop", &ShopElement::EdgeFinish(1))]
    );
    let report = export.report();
    assert!(
        report.contains(
            "Cut without:\n- Worktop: a fillet or chamfer of an edge: Origin cuts the outline \
             and the cuts with square edges"
        ),
        "{report}"
    );
    let Err(GeneralFabricationError::CannotCarry { element, .. }) =
        projection.admit(&snapshot, ShopFormat::ProductionJob)
    else {
        panic!("the production job took a chamfered part it does not describe");
    };
    assert_eq!(element, ShopElement::UndescribedMachining);
    assert!(projection.manufacturing.operations.is_empty());
}

/// The kitchen's worktop A breaks the corner where its end meets its front by
/// 1 mm. Origin cuts that corner sharp and the report says to bevel it
/// afterwards (operator kitchen 2026-11-28).
#[test]
fn a_corner_broken_by_one_millimetre_is_cut_sharp_and_named() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        chamfered_worktop(vec![(outline_side(1), outline_side(2))], "1"),
        "shaper-broken-corner-result",
        FINISH,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    let top_shapes = shapes(std::str::from_utf8(&export.files[0].svg).unwrap());
    shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    assert_eq!(
        export
            .losses
            .iter()
            .map(|loss| (loss.part.as_str(), &loss.element))
            .collect::<Vec<_>>(),
        [("Worktop", &ShopElement::EdgeFinish(1))]
    );
}

/// A larger chamfer of an upright edge (where two sides of the outline meet)
/// shapes the outline seen from the face, so the part is not cut.
#[test]
fn a_chamfered_corner_of_the_outline_leaves_the_part_not_cut() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        chamfered_worktop(vec![(outline_side(1), outline_side(2))], "5"),
        "shaper-chamfered-corner-result",
        FINISH,
    );
    let Err(GeneralFabricationError::CannotCarry { element, .. }) =
        projection.shaper_origin_svgs(&snapshot)
    else {
        panic!("a chamfered corner was cut as a sharp one");
    };
    assert_eq!(element, ShopElement::UndescribedMachining);
}

/// The kitchen's tongue strip: a 100 x 3 mm slot with R1.5 ends drawn on its
/// edge, extruded 10 mm, and the long edges of its `sides` (1 the bottom, 3
/// the top line of the slot) rounded `radius` mm.
fn tongue_strip(radius: &str, sides: &[u64]) -> DocumentStore {
    let slot = |entity_id: u64| ProfileFaceReference::Segment {
        entity_id,
        source_name: "tongue slot".to_owned(),
    };
    let arc = |start_mm, end_mm, center_mm| ProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        clockwise: false,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Tongue".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "tongue slot".to_owned(),
                kind: FeatureKind::Profile {
                    segments: vec![
                        line([1.5, 0.0], [98.5, 0.0]),
                        arc([98.5, 0.0], [98.5, 3.0], [98.5, 1.5]),
                        line([98.5, 3.0], [1.5, 3.0]),
                        arc([1.5, 3.0], [1.5, 0.0], [1.5, 1.5]),
                    ],
                    closed: true,
                },
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "tongue".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal("10").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: FINISH,
                definition_id: GRAPH_DEFINITION,
                name: format!("{radius} mm rounding"),
                kind: FeatureKind::EdgeFinish {
                    target: GRAPH_BASE_BODY,
                    edges: sides
                        .iter()
                        .flat_map(|side| {
                            [ProfileFaceReference::Start, ProfileFaceReference::End].map(|first| {
                                EdgeRef::Named(ProfileEdgeReference {
                                    first,
                                    second: slot(*side),
                                })
                            })
                        })
                        .collect(),
                    kind: EdgeFinishKind::Fillet,
                    amount: Dimension::from_decimal(radius).unwrap(),
                    fillet_radius_stations: Vec::new(),
                    chamfer_mode: ChamferMode::Symmetric,
                    chamfer_edge_sides: Vec::new(),
                },
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(
                    MANUFACTURED_ITEM_CATEGORY,
                    MANUFACTURED_ITEM_ROLE_V1.to_owned(),
                )],
            },
        ]))
        .unwrap();
    for (id, x_mm) in [(GRAPH_LEFT, 0.0), (GRAPH_RIGHT, 200.0)] {
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateOccurrence {
                    id,
                    definition_id: GRAPH_DEFINITION,
                    name: format!("Tongue {}", id.0),
                    transform: upright(x_mm),
                    parent: None,
                    tags: Default::default(),
                    visible: true,
                },
                CanonicalCommand::SetOccurrenceClassification {
                    occurrence_id: id,
                    dimension_id: FABRICATION_ROLE_DIMENSION,
                    category_id: Some(MANUFACTURED_ITEM_CATEGORY),
                },
            ]))
            .unwrap();
    }
    document.discard_history_before_current();
    document
}

/// The kitchen's tongue strips are drawn on their edge with rounded ends and
/// rounded 0.3 mm along their faces. Origin cuts the blank square from its
/// face, 10 x 100 mm and 3 mm deep, and the report names the roundings and
/// the rounded ends as left to finish (operator kitchen 2026-11-28).
#[test]
fn a_strip_drawn_on_its_edge_with_rounded_ends_is_cut_square_and_named() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        tongue_strip("0.3", &[1, 3]),
        "shaper-tongue-strip-result",
        FINISH,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    assert_eq!(export.files.len(), 1);
    let face = shapes(std::str::from_utf8(&export.files[0].svg).unwrap());
    assert_eq!(face.len(), 1, "{face:?}");
    let outline = shape(&face, "outside", [0.0, 0.0, 10.0, 100.0]);
    assert_eq!(outline.1.as_deref(), Some("3mm"));
    assert_eq!(
        export
            .losses
            .iter()
            .map(|loss| (loss.part.as_str(), &loss.element))
            .collect::<Vec<_>>(),
        [
            ("Tongue", &ShopElement::EdgeFinish(1)),
            ("Tongue", &ShopElement::ShapedBlank)
        ]
    );
    let report = export.report();
    assert!(
        report.contains("01 Tongue, 2 pieces, 10 x 100 x 3 mm")
            && report.contains("- Tongue: a blank that is not a rectangle: the outline"),
        "{report}"
    );
}

/// A rounding larger than an edge break of a strip drawn on its edge may
/// shape the outline seen from its face, so the strip is not cut.
#[test]
fn a_strip_drawn_on_its_edge_with_a_large_rounding_is_not_cut() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        tongue_strip("2.5", &[1]),
        "shaper-rounded-strip-result",
        FINISH,
    );
    let Err(GeneralFabricationError::CannotCarry { element, .. }) =
        projection.shaper_origin_svgs(&snapshot)
    else {
        panic!("a strip with a large rounding of its ends was cut square");
    };
    assert_eq!(element, ShopElement::EdgeFinish(1));
}

const SLOT_PROFILE: FeatureId = FeatureId(67);
const SLOT_TOOL: FeatureId = FeatureId(68);
const SLOT_PLACED: FeatureId = FeatureId(69);
const SLOT_CUT: FeatureId = FeatureId(70);

/// The worktop with a 4 mm slot cut by a 32 mm disc into its front edge,
/// 9 mm deep, with the round bottom the disc leaves: the half disc drawn on
/// the face, extruded 4 mm and placed by `placement`, then cut away.
fn worktop_with_edge_slot(placement: Transform) -> DocumentStore {
    let mut document = worktop_document(upright);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateFeature {
                id: SLOT_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "slot cutter".to_owned(),
                kind: FeatureKind::Profile {
                    segments: vec![
                        line([184.0, -7.0], [216.0, -7.0]),
                        ProfileSegment::CircularArc {
                            start_mm: [216.0, -7.0],
                            end_mm: [184.0, -7.0],
                            center_mm: [200.0, -7.0],
                            clockwise: false,
                        },
                    ],
                    closed: true,
                },
            },
            CanonicalCommand::CreateFeature {
                id: SLOT_TOOL,
                definition_id: GRAPH_DEFINITION,
                name: "groove tool".to_owned(),
                kind: FeatureKind::extrusion(SLOT_PROFILE, Dimension::from_decimal("4").unwrap()),
            },
            CanonicalCommand::CreateFeature {
                id: SLOT_PLACED,
                definition_id: GRAPH_DEFINITION,
                name: "groove tool placed".to_owned(),
                kind: FeatureKind::RigidTransform {
                    target: SLOT_TOOL,
                    transform: placement,
                },
            },
            CanonicalCommand::CreateFeature {
                id: SLOT_CUT,
                definition_id: GRAPH_DEFINITION,
                name: "tongue groove".to_owned(),
                kind: FeatureKind::Boolean {
                    operation: BooleanOperation::Cut,
                    target: POCKET_CUT,
                    tool: SLOT_PLACED,
                },
            },
        ]))
        .unwrap();
    document
}

/// Operator kitchen 2026-12-13: a worktop with a slot from a slot cutter in
/// its front edge (round bottom, inside the thickness) was not cut at all,
/// as no operation describes the slot. Origin does not make such a slot from
/// a face anyway: it cuts the outline, the openings and the pocket, and the
/// report names the slot to be cut otherwise. The drawing still says the part
/// is not described, and every other format still refuses it.
#[test]
fn a_slot_cutter_groove_in_an_edge_is_named_and_the_faces_are_cut() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_with_edge_slot(Transform::from_translation(0.0, 0.0, 7.0).unwrap()),
        "shaper-edge-slot-result",
        SLOT_CUT,
    );
    let export = projection.shaper_origin_svgs(&snapshot).unwrap();
    assert!(export.not_cut.is_empty(), "{:?}", export.not_cut);
    assert_eq!(export.files.len(), 1);
    let top_shapes = shapes(std::str::from_utf8(&export.files[0].svg).unwrap());
    assert_eq!(top_shapes.len(), 4, "{top_shapes:?}");
    shape(&top_shapes, "outside", [0.0, 0.0, 600.0, 400.0]);
    shape(&top_shapes, "inside", [100.0, 150.0, 300.0, 300.0]);
    shape(&top_shapes, "pocket", [400.0, 300.0, 500.0, 350.0]);
    assert_eq!(
        export
            .losses
            .iter()
            .map(|loss| (loss.part.as_str(), &loss.element))
            .collect::<Vec<_>>(),
        [(
            "Worktop",
            &ShopElement::UndescribedEdgeCut(Some("tongue groove".to_owned()))
        )]
    );
    let report = export.report();
    assert!(
        report.contains(
            "Cut without:\n- Worktop: the slot tongue groove into an edge, not described as \
             machining: Origin stands on a face"
        ),
        "{report}"
    );

    assert!(projection.manufacturing.operations.is_empty());
    let drawing = projection.admit(&snapshot, ShopFormat::Drawing).unwrap();
    assert!(
        drawing
            .iter()
            .any(|loss| loss.element == ShopElement::UndescribedMachining),
        "{drawing:?}"
    );
    for format in [
        ShopFormat::ProductionJob,
        ShopFormat::Woodwop {
            vertical_pocket_tool: true,
        },
    ] {
        let Err(GeneralFabricationError::CannotCarry { element, .. }) =
            projection.admit(&snapshot, format)
        else {
            panic!("{format:?} took a part whose slot it does not describe");
        };
        assert_eq!(element, ShopElement::UndescribedMachining);
    }
}

/// The same tool turned upright through the worktop opens both its faces:
/// left out, Origin would cut those faces wrong, so the part is not cut.
#[test]
fn an_undescribed_cut_that_opens_a_face_leaves_the_part_not_cut() {
    let upright_slot = Transform::from_matrix([
        1.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, -1.0, 11.0, //
        0.0, 1.0, 0.0, 12.0, //
        0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        worktop_with_edge_slot(upright_slot),
        "shaper-upright-slot-result",
        SLOT_CUT,
    );
    let Err(GeneralFabricationError::CannotCarry { element, .. }) =
        projection.shaper_origin_svgs(&snapshot)
    else {
        panic!("a cut through the faces was left out of them");
    };
    assert_eq!(element, ShopElement::UndescribedMachining);
}
