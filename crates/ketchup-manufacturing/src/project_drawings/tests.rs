use super::*;

/// The twelve triangles of an axis-aligned box.
fn cuboid(name: &str, min: Point, max: Point) -> DrawingSolid {
    let corner = |index: usize| -> Point {
        std::array::from_fn(|axis| {
            if index & (1 << axis) == 0 {
                min[axis]
            } else {
                max[axis]
            }
        })
    };
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let triangles = quads
        .iter()
        .flat_map(|[a, b, c, d]| {
            [
                [corner(*a), corner(*b), corner(*c)],
                [corner(*a), corner(*c), corner(*d)],
            ]
        })
        .collect();
    DrawingSolid {
        name: name.to_owned(),
        color: [200, 160, 110],
        hatch: None,
        material: None,
        triangles,
        faces: (0..6).flat_map(|face| [face, face]).collect(),
        threads: Vec::new(),
    }
}

/// A closed cylinder about z, its side meshed in `segments` facets: the
/// side is face 0, the bottom face 1, the top face 2.
fn cylinder(radius: f64, height: f64, segments: u32) -> DrawingSolid {
    let rim = |index: u32, z: f64| -> Point {
        let angle = f64::from(index % segments) * std::f64::consts::TAU / f64::from(segments);
        [radius * angle.cos(), radius * angle.sin(), z]
    };
    let (mut triangles, mut faces) = (Vec::new(), Vec::new());
    for index in 0..segments {
        let (a, b) = (rim(index, 0.0), rim(index + 1, 0.0));
        let (c, d) = (rim(index + 1, height), rim(index, height));
        triangles.extend([[a, b, c], [a, c, d]]);
        faces.extend([0, 0]);
        triangles.push([[0.0, 0.0, 0.0], b, a]);
        faces.push(1);
        triangles.push([[0.0, 0.0, height], d, c]);
        faces.push(2);
    }
    DrawingSolid {
        name: "pin".to_owned(),
        color: [200, 160, 110],
        hatch: None,
        material: None,
        triangles,
        faces,
        threads: Vec::new(),
    }
}

/// P3-V: a cylinder meshed coarser than the old 20° fold limit (the
/// display mesh steps up to 0.35 rad, just over 20°) drew a line at every
/// facet of its side; only its two rims are edges.
#[test]
fn a_coarsely_meshed_cylinder_shows_only_its_rims() {
    let edges = solid_edges(&cylinder(50.0, 100.0, 17)).features;
    assert_eq!(edges.len(), 2 * 17, "{edges:?}");
    assert!(
        edges
            .iter()
            .all(|[a, b]| a[2] == b[2] && (a[2] == 0.0 || a[2] == 100.0)),
        "{edges:?}"
    );
}

/// MF-16: a round column seen from the side shows its two vertical
/// outlines, not only its rims, and seen from above no line of its side.
#[test]
fn a_cylinder_seen_from_the_side_shows_its_outline() {
    let column = cylinder(50.0, 100.0, 17);
    let edges = vec![solid_edges(&column)];
    let frames = view_frames([-50.0, -50.0, 0.0], [50.0, 50.0, 100.0], 200.0, false);
    let (view, front) = frames[3];
    assert_eq!(view, ProjectView::Front);
    let drawn = draw_view(view, front, std::slice::from_ref(&column), &edges);
    let mut sides = drawn
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Edge([a, b]) if (a[0] - b[0]).abs() < 1e-9 => Some(a[0]),
            _ => None,
        })
        .collect::<Vec<_>>();
    sides.sort_by(f64::total_cmp);
    sides.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    assert_eq!(sides.len(), 2, "{sides:?}");
    assert!(
        sides[0] < -49.0 && (sides[1] - 50.0).abs() < 1e-9,
        "{sides:?}"
    );
    assert_eq!(outline_edges(&edges[0], frames[0].1.depth).count(), 0);
}

/// P3-V: two faces of a shallow roof meeting at 10° still show their ridge,
/// because it is an edge of the model, however small the fold.
#[test]
fn a_shallow_fold_between_two_faces_is_drawn() {
    let pitch = 5_f64.to_radians().tan() * 1000.0;
    let (south_west, south_east) = ([0.0, 0.0, 0.0], [3000.0, 0.0, 0.0]);
    let (north_west, north_east) = ([0.0, 2000.0, 0.0], [3000.0, 2000.0, 0.0]);
    let (ridge_west, ridge_east) = ([0.0, 1000.0, pitch], [3000.0, 1000.0, pitch]);
    let roof = DrawingSolid {
        name: "roof".to_owned(),
        color: [200, 160, 110],
        hatch: None,
        material: None,
        triangles: vec![
            [south_west, south_east, ridge_east],
            [south_west, ridge_east, ridge_west],
            [ridge_west, ridge_east, north_east],
            [ridge_west, north_east, north_west],
        ],
        faces: vec![0, 0, 1, 1],
        threads: Vec::new(),
    };
    let edges = solid_edges(&roof).features;
    assert!(
        edges.contains(&[ridge_west, ridge_east]) || edges.contains(&[ridge_east, ridge_west]),
        "{edges:?}"
    );
    assert_eq!(
        edges.len(),
        7,
        "the ridge and the six outline edges: {edges:?}"
    );
}

/// A 6 × 3 m room: a floor slab and four 150 mm walls 2.5 m high.
fn room() -> Vec<DrawingSolid> {
    vec![
        cuboid("floor", [0.0, 0.0, 0.0], [6000.0, 3000.0, 200.0]),
        cuboid("south", [0.0, 0.0, 200.0], [6000.0, 150.0, 2700.0]),
        cuboid("north", [0.0, 2850.0, 200.0], [6000.0, 3000.0, 2700.0]),
        cuboid("west", [0.0, 150.0, 200.0], [150.0, 2850.0, 2700.0]),
        cuboid("east", [5850.0, 150.0, 200.0], [6000.0, 2850.0, 2700.0]),
    ]
}

use crate::title_block::{FRAME_LEFT_MM, FRAME_MM, StoreyLevels, TitleBlock, TitleField};
use ketchup_model::sheet_pdf::PdfInfo;

fn plans(storeys: Vec<Storey>) -> Vec<PlanSheet> {
    storeys
        .into_iter()
        .enumerate()
        .map(|(index, storey)| PlanSheet {
            storey,
            view_title: format!("Floor plan {}", index + 1),
            sheet_title: format!("Plan {}", index + 1),
        })
        .collect()
}

fn options(solids: &[DrawingSolid], cut_mm: Option<f64>) -> DrawingSetOptions {
    let storeys = match cut_mm {
        Some(cut_mm) => vec![Storey {
            floor_mm: None,
            cut_mm,
        }],
        None => storeys(solids, 1200.0),
    };
    DrawingSetOptions {
        plans: plans(storeys),
        sheet_titles: SheetTitles {
            sections: "Sections".to_owned(),
            elevations: "Elevations".to_owned(),
            details: "Details".to_owned(),
        },
        title_labels: BTreeMap::from([(TitleField::Project, "Stavba".to_owned())]),
        title_block: TitleBlock::from([(TitleField::Project, "Room <A>".to_owned())]),
        ..DrawingSetOptions::default()
    }
}

fn room_set(cut_mm: Option<f64>) -> DrawingSet {
    drawing_set(&room(), &options(&room(), cut_mm)).unwrap()
}

fn texts(page: &Page) -> Vec<&str> {
    page.texts().collect()
}

fn sheet_of(set: &DrawingSet, kind: SheetKind) -> &SetSheet {
    set.sheets.iter().find(|sheet| sheet.kind == kind).unwrap()
}

fn summary(set: &DrawingSet, view: ProjectView) -> &ViewSummary {
    set.sheets
        .iter()
        .flat_map(|sheet| &sheet.views)
        .find(|summary| summary.view == view)
        .unwrap()
}

/// Měchenice MECH-6: the sections and elevations mark ±0,000 at the floor,
/// the top above it and the underside of the floor slab below it (review
/// 2026-11-04 MF-141); the plans mark no level.
#[test]
fn sections_and_elevations_mark_their_levels_against_the_floor() {
    let options = DrawingSetOptions {
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        ..options(&room(), None)
    };
    let set = drawing_set(&room(), &options).unwrap();
    for view in [ProjectView::LongitudinalSection, ProjectView::Front] {
        assert_eq!(
            summary(&set, view).levels,
            ["-0,200", "±0,000", "+2,500"],
            "{view:?}"
        );
    }
    assert!(summary(&set, ProjectView::Plan).levels.is_empty());
    for kind in [SheetKind::Sections, SheetKind::Elevations] {
        let sheet = sheet_of(&set, kind);
        assert!(texts(&sheet.page).contains(&"+2,500"), "{kind:?}");
        assert!(texts(&sheet.lines).contains(&"±0,000"), "{kind:?} DXF");
    }
}

/// Review 2026-11-04 MF-141: ±0,000 was the lowest floor, so a basement
/// was ±0,000 and the ground floor +3,000; the foundations were never
/// marked, nor an attic floor or a gallery without a plan of its own, a
/// gallery not even after the first fix, under half the floor's area
/// (review finding run 480). ±0,000 is the
/// ground floor, the lowest at or above z = 0, unless the sheet sets it;
/// every floor and the bottom below ±0,000 are marked.
#[test]
fn zero_is_the_ground_floor_and_every_level_below_and_above_is_marked() {
    let mut house = room();
    for mut solid in room() {
        solid.name.push_str(" basement");
        for corner in solid.triangles.iter_mut().flatten() {
            corner[2] -= 3000.0;
        }
        house.push(solid);
    }
    // An attic floor 200 mm above the walls under a 600 mm knee wall:
    // too low under the top for a plan of its own.
    house.push(cuboid(
        "attic",
        [0.0, 0.0, 2700.0],
        [6000.0, 3000.0, 2900.0],
    ));
    house.push(cuboid("knee", [0.0, 0.0, 2900.0], [6000.0, 150.0, 3500.0]));
    // Galleries and a landing well under half the floor's area, floors all
    // the same: 2 × 3 m, 1.2 m wide along 4 m, and a square of 1.8 m
    // (capability finding 482).
    for gallery_corner in [
        [2000.0, 3000.0, 1600.0],
        [4000.0, 1200.0, 1600.0],
        [1800.0, 1800.0, 1600.0],
    ] {
        let mut house = house.clone();
        house.push(cuboid("gallery", [0.0, 0.0, 1400.0], gallery_corner));
        let mut options = DrawingSetOptions {
            decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
            ..options(&house, None)
        };
        let levels = |options: &DrawingSetOptions| {
            let set = drawing_set(&house, options).unwrap();
            summary(&set, ProjectView::LongitudinalSection)
                .levels
                .clone()
        };
        assert_eq!(
            levels(&options),
            ["-3,200", "-3,000", "±0,000", "+1,400", "+2,700", "+3,300"],
            "gallery to {gallery_corner:?}"
        );
        // The basement floor set as ±0,000.
        options.zero_level_mm = Some(-2800.0);
        assert_eq!(
            levels(&options),
            ["-0,200", "±0,000", "+3,000", "+4,400", "+5,700", "+6,300"],
            "gallery to {gallery_corner:?}"
        );
    }
}

/// The room with the tiny house's layered ceiling (a lining 2700 – 2712,
/// joists to 2932, OSB to 2954) and walls of an upper storey on it to 5454.
fn layered_house() -> Vec<DrawingSolid> {
    let mut house = room();
    house.push(cuboid(
        "lining",
        [0.0, 0.0, 2700.0],
        [6000.0, 3000.0, 2712.0],
    ));
    house.push(cuboid(
        "joists",
        [0.0, 0.0, 2712.0],
        [6000.0, 3000.0, 2932.0],
    ));
    house.push(cuboid("osb", [0.0, 0.0, 2932.0], [6000.0, 3000.0, 2954.0]));
    for wall in room().into_iter().skip(1) {
        let mut upper = wall;
        upper.name.push_str(" upper");
        for corner in upper.triangles.iter_mut().flatten() {
            corner[2] += 2754.0;
        }
        house.push(upper);
    }
    house
}

/// Review 2026-11-08 MF-241: the layered ceiling of the tiny house (a lining
/// 2500 – 2512, joists with insulation to 2732, OSB to 2754) made levels of
/// +2,512 and +2,732 and an upper storey on 2512 cut at 3712. Given in the
/// table of storeys, ±0,000, the plans and the level marks are the
/// designer's. Review 2026-11-10 r2 MF-500: found from the faces, they still
/// were, though the window filled the table with the OSB: a face a solid
/// covers all of is no floor there either.
#[test]
fn a_table_of_storeys_gives_the_plans_and_levels_a_layered_floor_hides() {
    let house = layered_house();
    let comma = ketchup_model::annotation::DecimalMark::Comma;
    let levels = |options: &DrawingSetOptions| {
        let set = drawing_set(&house, options).unwrap();
        summary(&set, ProjectView::LongitudinalSection)
            .levels
            .clone()
    };
    // Without a table the faces decide: the upper storey stands on the OSB,
    // the lining and the joists under it are covered.
    let found = DrawingSetOptions {
        decimal_separator: comma,
        ..options(&house, None)
    };
    assert_eq!(levels(&found), ["-0,200", "±0,000", "+2,754", "+5,254"]);
    assert_eq!(
        found
            .plans
            .iter()
            .map(|plan| (plan.storey.floor_mm, plan.storey.cut_mm))
            .collect::<Vec<_>>(),
        [(Some(200.0), 1400.0), (Some(2954.0), 4154.0)]
    );
    assert_eq!(
        storeys(&house, 1200.0),
        table_storeys(&ModelFloors::of(&house).unwrap().table(1200.0), 1200.0)
    );
    assert!(matches!(
        super::storeys_until(&house, 1200.0, &AtomicBool::new(true)),
        Err(ProjectDrawingError::Cancelled)
    ));
    // The table: the ground floor on its slab at 200, the upper one on the OSB over
    // the joists; ±0,000 at 245,300 m above sea level.
    let table = [
        StoreyLevels {
            finished_floor_mm: 2954,
            structural_mm: 2932,
        },
        StoreyLevels {
            finished_floor_mm: 200,
            structural_mm: 200,
        },
    ];
    let given = DrawingSetOptions {
        decimal_separator: comma,
        plans: plans(table_storeys(&table, 1200.0)),
        storeys: table.to_vec(),
        zero_altitude: Some("= 245,300 m n. m. Bpv".to_owned()),
        ..options(&house, None)
    };
    assert_eq!(
        given
            .plans
            .iter()
            .map(|plan| (plan.storey.floor_mm, plan.storey.cut_mm))
            .collect::<Vec<_>>(),
        [(Some(200.0), 1400.0), (Some(2954.0), 4154.0)]
    );
    assert_eq!(
        levels(&given),
        [
            "-0,200",
            "±0,000 = 245,300 m n. m. Bpv",
            "+2,732",
            "+2,754",
            "+5,254"
        ]
    );
    let set = drawing_set(&house, &given).unwrap();
    assert_eq!(set.zero_level_mm, 200.0);
    // A ground floor laid 50 mm over the slab is ±0,000 itself.
    let laid = [StoreyLevels {
        finished_floor_mm: 250,
        structural_mm: 200,
    }];
    let laid = DrawingSetOptions {
        decimal_separator: comma,
        storeys: laid.to_vec(),
        ..options(&house, None)
    };
    assert_eq!(drawing_set(&house, &laid).unwrap().zero_level_mm, 250.0);
    assert_eq!(levels(&laid)[..3], ["-0,250", "-0,050", "±0,000"]);
}

/// R1223og-AN-9: a floor halfway between two millimetres was a millimetre lower in the table
/// than the dimension of the same height on the sheet.
#[test]
fn a_floor_halfway_between_millimetres_is_in_the_table_as_its_dimension_reads() {
    let floors = ModelFloors {
        floors_mm: vec![0.0, 2450.5],
        storey_floors_mm: vec![0.0, 2450.5],
        bottom_mm: 0.0,
        top_mm: 5000.0,
    };
    let table = floors.table(1200.0);
    let written = table.iter().map(|row| row.finished_floor_mm.to_string());
    assert_eq!(
        written.collect::<Vec<_>>(),
        [super::whole_mm(0.0), super::whole_mm(2450.5)]
    );
    assert_eq!(table[1].structural_mm, 2451);
}

/// Review 2026-11-09 MF-300: the table of storeys was taken as given. Its
/// structure over its floor was marked "+2,900", two equal rows drew the same
/// plan twice, a storey over the roof a plan cutting nothing, a basement
/// under the model was left out and the plans numbered from 2, and a table
/// of 0/3500 against the floors at 200 and 2954 printed +3,300 and +3,500.
/// A table the model contradicts is refused, naming the row and why; one
/// whose floors the model only does not bear out is reported with the
/// drawings (review 2026-11-10 R1110-MF-400).
#[test]
fn a_table_of_storeys_the_model_contradicts_is_refused_by_its_row() {
    let house = layered_house();
    let row = |finished_floor_mm, structural_mm| StoreyLevels {
        finished_floor_mm,
        structural_mm,
    };
    let refused = |table: &[StoreyLevels]| {
        let options = DrawingSetOptions {
            plans: plans(table_storeys(table, 1200.0)),
            storeys: table.to_vec(),
            ..options(&house, None)
        };
        match drawing_set(&house, &options) {
            Err(ProjectDrawingError::StoreyTable(error)) => Some((error.storey, error.problem)),
            Ok(set) => set
                .storey_table_issues
                .first()
                .map(|issue| (issue.storey, issue.problem)),
            Err(other) => panic!("{other}"),
        }
    };
    let ground = row(200, 200);
    assert_eq!(refused(&[ground, row(2954, 2932)]), None);
    assert_eq!(
        refused(&[ground, row(2954, 3100)]),
        Some((2, StoreyTableProblem::StructureAboveFloor))
    );
    // Named by its plan sheet, as the window numbers the rows: the third row
    // entered is the second floor up (review 2026-11-10 R1110-MF-401).
    assert_eq!(
        refused(&[ground, row(2954, 2932), row(200, 200)]),
        Some((2, StoreyTableProblem::SameFloorAs(1)))
    );
    assert_eq!(
        refused(&[row(2954, 3100), ground]),
        Some((2, StoreyTableProblem::StructureAboveFloor))
    );
    assert_eq!(
        refused(&[ground, row(6000, 6000)]),
        Some((2, StoreyTableProblem::OutsideModel))
    );
    assert_eq!(
        refused(&[row(-3000, -3000), ground]),
        Some((1, StoreyTableProblem::OutsideModel))
    );
    // 0 is the slab's underside, 3500 is in the air over the OSB at 2954.
    assert_eq!(
        refused(&[row(0, 0), row(3500, 3500)]),
        Some((1, StoreyTableProblem::NoFloorInModel))
    );
    assert_eq!(
        refused(&[ground, row(3500, 3500)]),
        Some((2, StoreyTableProblem::NoFloorInModel))
    );
    // The tops of the lining and of the joists look up, but the joists and
    // the OSB lie on them: nobody stands there; and a finished floor is not
    // under the OSB 22 mm over it.
    for covered in [2712, 2932] {
        assert_eq!(
            refused(&[ground, row(covered, covered)]),
            Some((2, StoreyTableProblem::NoFloorInModel)),
            "{covered}"
        );
    }
    // A finished floor laid on its structure, not modelled, is within
    // NEAR_FLOOR_MM of it.
    assert_eq!(refused(&[row(250, 200), row(2954, 2932)]), None);
    let error = StoreyTableError {
        storey: 2,
        levels: row(3500, 3500),
        problem: StoreyTableProblem::NoFloorInModel,
    };
    assert_eq!(
        error.to_string(),
        "storey 2 of the table of storeys, its finished floor at 3500 mm, has no face of the model to stand on from 50 mm under its structure at 3500 mm up to it"
    );
    assert!(!StoreyTableProblem::NoFloorInModel.refuses());
    assert!(StoreyTableProblem::OutsideModel.refuses());
}

/// Review 2026-11-10 R1110-MF-400: a row was taken only with a face of the
/// model up to 50 mm under its finished floor, its structure ignored, so a
/// right table of a model of slabs alone (a screed of 80 – 180 mm not
/// modelled) refused the drawings, and so did a row under a modelled finish.
/// A row stands on a face from 50 mm under its structure up to its finished
/// floor; one the model does not bear out is reported with the drawings,
/// which are written (§3: drawings are no production export).
#[test]
fn a_floor_build_up_the_model_leaves_out_is_taken_and_one_it_contradicts_reported() {
    let house = layered_house();
    let row = |finished_floor_mm, structural_mm| StoreyLevels {
        finished_floor_mm,
        structural_mm,
    };
    let issues = |table: &[StoreyLevels]| {
        let options = DrawingSetOptions {
            plans: plans(table_storeys(table, 1200.0)),
            storeys: table.to_vec(),
            ..options(&house, None)
        };
        drawing_set(&house, &options)
            .unwrap()
            .storey_table_issues
            .iter()
            .map(|issue| (issue.storey, issue.problem))
            .collect::<Vec<_>>()
    };
    // A screed of 100 or 60 mm on the slab at 200, and on the OSB at 2954.
    for screed in [row(300, 200), row(260, 200)] {
        assert_eq!(issues(&[screed, row(3054, 2954)]), [], "{screed:?}");
    }
    // A finished floor at 2932 under the OSB laid to 2954, and one in the air:
    // neither covers the upper storey on the OSB, which is left out.
    assert_eq!(
        issues(&[row(200, 200), row(2932, 2932), row(3500, 3500)]),
        [
            (2, StoreyTableProblem::NoFloorInModel),
            (3, StoreyTableProblem::NoFloorInModel),
            (2, StoreyTableProblem::NotInTable)
        ]
    );
    // The structure named more than 50 mm over the face it lies on, which no
    // row then covers.
    assert_eq!(
        issues(&[row(300, 260), row(2954, 2932)]),
        [
            (1, StoreyTableProblem::NoFloorInModel),
            (1, StoreyTableProblem::NotInTable)
        ]
    );
}

/// Review 2026-11-10 r2 MF-501: a table of the upper storey alone was taken
/// as it was: the ground floor's plan was left out and ±0,000 moved up to
/// 2954 unsaid. A storey of the model no row covers is reported.
#[test]
fn a_storey_of_the_model_the_table_leaves_out_is_reported() {
    let house = layered_house();
    let row = |finished_floor_mm, structural_mm| StoreyLevels {
        finished_floor_mm,
        structural_mm,
    };
    let issues = |table: &[StoreyLevels]| {
        let options = DrawingSetOptions {
            plans: plans(table_storeys(table, 1200.0)),
            storeys: table.to_vec(),
            ..options(&house, None)
        };
        drawing_set(&house, &options).unwrap().storey_table_issues
    };
    let upper = issues(&[row(2954, 2932)]);
    assert_eq!(
        upper,
        [StoreyTableError {
            storey: 1,
            levels: row(200, 200),
            problem: StoreyTableProblem::NotInTable,
        }]
    );
    assert_eq!(
        upper[0].to_string(),
        "storey 1 of the model, its floor at 200 mm, is in no row of the table of storeys, so it has no plan"
    );
    assert!(!StoreyTableProblem::NotInTable.refuses());
    // The ground storey alone leaves out the upper one.
    assert_eq!(
        issues(&[row(200, 200)])
            .iter()
            .map(|issue| (issue.storey, issue.levels.finished_floor_mm, issue.problem))
            .collect::<Vec<_>>(),
        [(2, 2954, StoreyTableProblem::NotInTable)]
    );
    // A row covers the floor from 50 mm under its structure up to it.
    assert_eq!(issues(&[row(250, 200), row(3054, 2954)]), []);
}

/// Review 2026-11-12 P3: since R1110-MF-400 rows of 2 900 over 200 and 3 054
/// over 200, a storey's height typed as the build-up, stood on the slab at 200
/// and passed unreported. Review 2026-11-10 R1110-MF-401: a roof terrace, its
/// floor the top of the model, was refused, and Cancel did not stop the check.
#[test]
fn a_storey_height_as_build_up_is_reported_a_roof_terrace_taken_and_the_check_stops() {
    let row = |finished_floor_mm, structural_mm| StoreyLevels {
        finished_floor_mm,
        structural_mm,
    };
    let set = |house: &[DrawingSolid], table: &[StoreyLevels], stop: &AtomicBool| {
        let options = DrawingSetOptions {
            plans: plans(table_storeys(table, 1200.0)),
            storeys: table.to_vec(),
            ..options(house, None)
        };
        drawing_set_until(house, &options, stop)
    };
    let never = AtomicBool::new(false);
    let issues = |house: &[DrawingSolid], table: &[StoreyLevels]| {
        set(house, table, &never)
            .unwrap()
            .storey_table_issues
            .iter()
            .map(|issue| (issue.storey, issue.problem))
            .collect::<Vec<_>>()
    };
    let house = layered_house();
    // 2 900 stops short of the upper floor at 2954, so that storey is left out
    // too; 3 054 over 200 covers it.
    assert_eq!(
        issues(&house, &[row(2900, 200)]),
        [
            (1, StoreyTableProblem::ThickBuildUp),
            (2, StoreyTableProblem::NotInTable)
        ]
    );
    assert_eq!(
        issues(&house, &[row(3054, 200)]),
        [(1, StoreyTableProblem::ThickBuildUp)]
    );
    // A raised floor of a metre is a build-up still.
    assert_eq!(issues(&house, &[row(1200, 200), row(2954, 2932)]), []);
    let error = StoreyTableError {
        storey: 1,
        levels: row(2900, 200),
        problem: StoreyTableProblem::ThickBuildUp,
    };
    assert_eq!(
        error.to_string(),
        "storey 1 of the table of storeys, its finished floor at 2900 mm, lies more than 1000 mm over its structure at 200 mm"
    );
    assert!(!StoreyTableProblem::ThickBuildUp.refuses());

    // A roof slab over the upper walls, walked on: its top is the model's.
    let mut terrace = house.clone();
    terrace.push(cuboid("roof", [0.0, 0.0, 5454.0], [6000.0, 3000.0, 5654.0]));
    let table = [row(200, 200), row(2954, 2954), row(5654, 5654)];
    assert_eq!(issues(&terrace, &table), []);
    // Its decking of 80 mm not modelled, the floor over the model's top
    // (review 2026-11-13 P3: it was refused as outside the model).
    let decked = [row(200, 200), row(2954, 2954), row(5734, 5654)];
    assert_eq!(issues(&terrace, &decked), []);
    assert!(matches!(
        set(&terrace, &[row(200, 200), row(5655, 5655)], &never),
        Err(ProjectDrawingError::StoreyTable(StoreyTableError {
            storey: 2,
            problem: StoreyTableProblem::OutsideModel,
            ..
        }))
    ));

    // The check itself stops, not only the drawing after it.
    let stopped = AtomicBool::new(true);
    assert!(matches!(
        super::storey_table::check(&[row(200, 200)], &house, None, &stopped),
        Err(ProjectDrawingError::Cancelled)
    ));
    assert!(super::storey_table::check(&[row(200, 200)], &house, None, &never).is_ok());
}

/// Review 2026-11-09 MF-300: "Add a storey" in an empty table made one row
/// of 0/0, which threw away the other plans and moved ±0,000. The table is
/// filled from the storeys found instead, each at its floor, for the designer
/// to correct. Capability review of PR #54: it held the top of the lining at
/// 2712, under the joists, for the upper floor on the OSB at 2954, and the
/// check passed it, so the plans marked +2,512 for +2,754. A face a solid lies
/// on is no floor: the table holds the OSB.
#[test]
fn the_table_of_storeys_filled_from_the_model_holds_the_storeys_found() {
    let house = layered_house();
    let floors = ModelFloors::of(&house).unwrap();
    assert_eq!(floors.ground(), 200.0);
    let found = floors.table(1200.0);
    assert_eq!(
        found,
        [
            StoreyLevels {
                finished_floor_mm: 200,
                structural_mm: 200
            },
            StoreyLevels {
                finished_floor_mm: 2954,
                structural_mm: 2954
            }
        ]
    );
    let options = DrawingSetOptions {
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        plans: plans(table_storeys(&found, 1200.0)),
        storeys: found,
        ..options(&house, None)
    };
    let set = drawing_set(&house, &options).unwrap();
    let levels = &summary(&set, ProjectView::LongitudinalSection).levels;
    assert!(levels.contains(&"+2,754".to_owned()), "{levels:?}");
    assert!(!levels.contains(&"+2,512".to_owned()), "{levels:?}");
    assert_eq!(ModelFloors::of(&[]), None);
    // A model with no floor below its top fills no row.
    let block = [cuboid("block", [0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0])];
    assert!(ModelFloors::of(&block).unwrap().table(1200.0).is_empty());
}

/// Review 2026-11-04 r19 MF-161 and P3: every top 1 m wide was a level,
/// so a bed, a dining table and a kitchen island were marked; a gallery
/// of 140 mm planks or of OSB strips never was, each piece measured on
/// its own, nor a landing 900 mm wide. A raised level is one a person
/// stands on: as wide as a flight of stairs, the pieces that touch
/// measured as one, and high enough over the level below to stand under.
#[test]
fn furniture_is_no_level_and_a_gallery_of_planks_and_a_narrow_landing_are() {
    let levels = |solids: &[DrawingSolid]| {
        let options = DrawingSetOptions {
            decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
            ..options(solids, None)
        };
        let set = drawing_set(solids, &options).unwrap();
        summary(&set, ProjectView::LongitudinalSection)
            .levels
            .clone()
    };
    let bare = ["-0,200", "±0,000", "+2,500"];
    assert_eq!(levels(&room()), bare);
    // On the floor (its top at 200): a bed 2000 × 1400 at +450, a table
    // top 2000 × 1000 at +750 and an island 2400 × 1200 at +900.
    let mut furnished = room();
    furnished.extend([
        cuboid("bed", [300.0, 300.0, 200.0], [2300.0, 1700.0, 650.0]),
        cuboid("table", [2600.0, 300.0, 900.0], [4600.0, 1300.0, 950.0]),
        cuboid("island", [3000.0, 1500.0, 200.0], [5400.0, 2700.0, 1100.0]),
    ]);
    assert_eq!(levels(&furnished), bare, "furniture");
    let raised = ["-0,200", "±0,000", "+1,400", "+2,500"];
    // A gallery of 14 planks 140 mm wide, every other one shorter, their
    // tops at +1,400; a desk on it is furniture again.
    let mut planks = room();
    for index in 0..14_u32 {
        let y = 150.0 + f64::from(index) * 140.0;
        let end = if index % 2 == 0 { 2150.0 } else { 1950.0 };
        planks.push(cuboid(
            "plank",
            [150.0, y, 1500.0],
            [end, y + 140.0, 1600.0],
        ));
    }
    planks.push(cuboid(
        "desk",
        [300.0, 300.0, 2300.0],
        [1900.0, 1200.0, 2350.0],
    ));
    assert_eq!(levels(&planks), raised, "planks");
    // Three OSB strips 625 mm wide.
    let mut strips = room();
    for index in 0..3_u32 {
        let y = 150.0 + f64::from(index) * 625.0;
        strips.push(cuboid(
            "osb",
            [150.0, y, 1578.0],
            [2650.0, y + 625.0, 1600.0],
        ));
    }
    assert_eq!(levels(&strips), raised, "OSB strips");
    // A landing 900 mm wide.
    let mut landing = room();
    landing.push(cuboid(
        "landing",
        [4950.0, 150.0, 1400.0],
        [5850.0, 1350.0, 1600.0],
    ));
    assert_eq!(levels(&landing), raised, "landing");
    // One strip alone, 625 mm, is no more a level than the top of a wall.
    let mut strip = room();
    strip.push(cuboid(
        "osb",
        [150.0, 150.0, 1578.0],
        [2650.0, 775.0, 1600.0],
    ));
    assert_eq!(levels(&strip), bare, "one strip");
    // Review 2026-11-06 P3: planks laid with 5 mm joints did not touch,
    // so each was measured alone and the gallery went unmarked.
    let mut jointed = room();
    for index in 0..14_u32 {
        let y = 150.0 + f64::from(index) * 145.0;
        jointed.push(cuboid(
            "plank",
            [150.0, y, 1500.0],
            [2150.0, y + 140.0, 1600.0],
        ));
    }
    assert_eq!(levels(&jointed), raised, "planks with joints");
}

/// Review 2026-11-06 MF-180: a raised level was measured against the last
/// level marked anywhere in the model, so a landing at +1,800 on the way up
/// unmarked the gallery at +2,700 across the hall, 2,700 over the floor
/// under it. It is measured against the highest marked level under it in
/// plan; a landing 900 over the floor is still none.
#[test]
fn a_gallery_is_measured_against_the_level_under_it_not_a_landing_elsewhere() {
    let hall = vec![
        cuboid("floor", [0.0, 0.0, -200.0], [8000.0, 6000.0, 0.0]),
        cuboid("roof", [0.0, 0.0, 5000.0], [8000.0, 6000.0, 5200.0]),
        cuboid("landing 1", [6000.0, 0.0, 800.0], [7200.0, 1200.0, 900.0]),
        cuboid(
            "landing 2",
            [6000.0, 1500.0, 1700.0],
            [7200.0, 2700.0, 1800.0],
        ),
        cuboid("gallery", [0.0, 0.0, 2500.0], [3000.0, 6000.0, 2700.0]),
    ];
    let options = DrawingSetOptions {
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        ..options(&hall, None)
    };
    let set = drawing_set(&hall, &options).unwrap();
    assert_eq!(
        summary(&set, ProjectView::LongitudinalSection).levels,
        ["-0,200", "±0,000", "+1,800", "+2,700", "+5,200"]
    );
}

/// Review 2026-11-06 r23 MF-200: "under it in plan" was measured by the
/// box around each solid's faces, so an L-shaped gallery round a stair,
/// with the landing at +1,800 in its free corner, or a gallery whose edge
/// lies 100 mm over a landing, was measured against the landing and went
/// unmarked. Its faces are measured, against the level under the most of
/// it. Two tables beside the floor, under none of it, are no level (P3).
#[test]
fn a_gallery_round_a_stair_is_measured_against_the_floor_under_most_of_it() {
    let hall = |gallery: Vec<DrawingSolid>| {
        let mut hall = vec![
            cuboid("floor", [0.0, 0.0, -200.0], [8000.0, 6000.0, 0.0]),
            cuboid("roof", [0.0, 0.0, 5000.0], [8000.0, 6000.0, 5200.0]),
            cuboid(
                "landing",
                [5000.0, 1500.0, 1700.0],
                [6200.0, 2700.0, 1800.0],
            ),
            // Two tables outside the hall, 10 mm apart.
            cuboid("table", [8500.0, 0.0, 700.0], [9100.0, 1200.0, 740.0]),
            cuboid("table", [9110.0, 0.0, 700.0], [9710.0, 1200.0, 740.0]),
        ];
        hall.extend(gallery);
        let options = DrawingSetOptions {
            decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
            ..options(&hall, None)
        };
        let set = drawing_set(&hall, &options).unwrap();
        summary(&set, ProjectView::LongitudinalSection)
            .levels
            .clone()
    };
    let expected = ["-0,200", "±0,000", "+1,800", "+2,700", "+5,200"];
    // One solid in the shape of an L, the landing in its free corner.
    let mut l_shaped = cuboid("gallery", [0.0, 0.0, 2500.0], [4000.0, 6000.0, 2700.0]);
    l_shaped.triangles.extend(
        cuboid(
            "gallery",
            [4000.0, 3000.0, 2500.0],
            [8000.0, 6000.0, 2700.0],
        )
        .triangles,
    );
    assert_eq!(hall(vec![l_shaped]), expected, "L-shaped");
    // Its edge 100 mm over the landing.
    let over_the_edge = cuboid("gallery", [0.0, 0.0, 2500.0], [5100.0, 6000.0, 2700.0]);
    assert_eq!(
        hall(vec![over_the_edge]),
        expected,
        "over the landing's edge"
    );
}

/// Review 2026-11-07 P3: a top was measured against the level under the
/// most of it, so a table 800 mm wide at +3,440, 500 mm of it past the
/// gallery's edge, and a bed over the stair's opening in the gallery were
/// measured against the floor and marked; so was a desk on the gallery
/// over a floor laid twice (finish and board of one top), counted twice.
/// A platform at +2,400 beside the hall, nothing under it, was measured
/// against the landing at +1,800 elsewhere and went unmarked. A top is
/// measured against the highest level under a quarter of it, else the
/// highest floor below it.
#[test]
fn a_top_is_measured_against_the_highest_level_under_a_quarter_of_it() {
    let hall = |extra: Vec<DrawingSolid>| {
        let mut hall = vec![
            cuboid("floor", [0.0, 0.0, -200.0], [8000.0, 6000.0, 0.0]),
            cuboid("roof", [0.0, 0.0, 5000.0], [8000.0, 6000.0, 5200.0]),
            cuboid(
                "landing",
                [5000.0, 1500.0, 1700.0],
                [6200.0, 2700.0, 1800.0],
            ),
            // The stair's opening between y = 2000 and 3000.
            cuboid("gallery", [0.0, 0.0, 2500.0], [3000.0, 2000.0, 2700.0]),
            cuboid("gallery", [0.0, 3000.0, 2500.0], [3000.0, 6000.0, 2700.0]),
        ];
        hall.extend(extra);
        let options = DrawingSetOptions {
            decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
            ..options(&hall, None)
        };
        let set = drawing_set(&hall, &options).unwrap();
        summary(&set, ProjectView::LongitudinalSection)
            .levels
            .clone()
    };
    let expected = ["-0,200", "±0,000", "+1,800", "+2,700", "+5,200"];
    assert_eq!(hall(Vec::new()), expected, "bare");
    let table = cuboid("table", [2700.0, 3500.0, 3400.0], [3500.0, 4500.0, 3440.0]);
    assert_eq!(hall(vec![table]), expected, "table past the edge");
    let bed = cuboid("bed", [500.0, 1800.0, 2900.0], [2500.0, 3200.0, 3150.0]);
    assert_eq!(hall(vec![bed]), expected, "bed over the opening");
    let doubled = vec![
        cuboid("finish", [0.0, 0.0, -20.0], [8000.0, 6000.0, 0.0]),
        cuboid("desk", [500.0, 4000.0, 3400.0], [2000.0, 5000.0, 3440.0]),
    ];
    assert_eq!(hall(doubled), expected, "floor laid twice");
    let platform = cuboid("platform", [9000.0, 0.0, 2300.0], [11000.0, 2000.0, 2400.0]);
    assert_eq!(
        hall(vec![platform]),
        ["-0,200", "±0,000", "+1,800", "+2,400", "+2,700", "+5,200"],
        "platform beside the hall"
    );
}

/// Three floors of 100 × 100 tiles 50 mm square, 20 000 top triangles each.
fn tiled_floors() -> Vec<DrawingSolid> {
    let mut tiles = Vec::new();
    for top in [0.0, 1500.0, 3000.0] {
        for index in 0..10_000_u32 {
            let [x, y] = [f64::from(index % 100) * 50.0, f64::from(index / 100) * 50.0];
            tiles.push(cuboid(
                "tile",
                [x, y, top - 10.0],
                [x + 50.0, y + 50.0, top],
            ));
        }
    }
    tiles
}

/// Review 2026-11-07 P3: the levels' triangles were overlapped each with
/// each, and nothing stopped it.
#[test]
fn the_triangles_of_many_levels_are_overlapped_and_can_be_stopped() {
    let tiles = tiled_floors();
    assert_eq!(
        marked_floor_levels(&tiles, &AtomicBool::new(false)),
        Some(vec![0.0, 1500.0, 3000.0])
    );
    assert_eq!(marked_floor_levels(&tiles, &AtomicBool::new(true)), None);
}

/// Review 2026-11-07 P3: 3 s for three levels of 20 000 triangles, tens
/// for more (50 s in a debug build).
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_the_triangles_of_many_levels_are_overlapped_in_a_second() {
    let tiles = tiled_floors();
    let started = std::time::Instant::now();
    assert!(marked_floor_levels(&tiles, &AtomicBool::new(false)).is_some());
    let took = started.elapsed();
    assert!(
        took < ketchup_test_env::perf_budget(std::time::Duration::from_secs(1)),
        "{took:?}"
    );
}

/// `solids` moved `by` in plan, as a model placed in national coordinates.
fn moved(mut solids: Vec<DrawingSolid>, by: [f64; 2]) -> Vec<DrawingSolid> {
    for corner in solids
        .iter_mut()
        .flat_map(|solid| solid.triangles.iter_mut().flatten())
    {
        corner[0] += by[0];
        corner[1] += by[1];
    }
    solids
}

/// Review 2026-11-07 r26 MF-240: a solid's winding was summed from the
/// world coordinates of its corners, terms of 1e27 at 1e9 mm, so in
/// S-JTSK about half the tiles came out inside out and their undersides
/// became false levels. A model far from the origin is drawn as at it.
#[test]
fn a_model_in_national_coordinates_is_drawn_as_at_the_origin() {
    let near = room();
    let tiles = || {
        (0..400_u32).map(|index| {
            let [x, y] = [f64::from(index % 20) * 50.0, f64::from(index / 20) * 50.0];
            cuboid("tile", [x, y, 190.0], [x + 50.0, y + 50.0, 200.0])
        })
    };
    let near_set = drawing_set(&near, &options(&near, None)).unwrap();
    for by in [[-1.2e9, -5.0e8], [5.0e9, 5.0e9]] {
        let far = moved(near.clone(), by);
        let far_tiles = moved(tiles().collect(), by);
        assert!(
            far.iter()
                .chain(&far_tiles)
                .all(|solid| !winds_inward(solid)),
            "{by:?}"
        );
        assert_eq!(
            marked_floor_levels(&far_tiles, &AtomicBool::new(false)),
            marked_floor_levels(&tiles().collect::<Vec<_>>(), &AtomicBool::new(false)),
            "{by:?}"
        );
        let far_set = drawing_set(&far, &options(&far, None)).unwrap();
        for view in ProjectView::ALL {
            let (far_view, near_view) = (summary(&far_set, view), summary(&near_set, view));
            assert_eq!(far_view.levels, near_view.levels, "{by:?} {view:?}");
            assert_eq!(far_view.cut_solids, near_view.cut_solids, "{by:?} {view:?}");
            for axis in 0..2 {
                assert!(
                    (far_view.extent_mm[axis] - near_view.extent_mm[axis]).abs() < 1e-3,
                    "{by:?} {view:?} {:?} {:?}",
                    far_view.extent_mm,
                    near_view.extent_mm
                );
            }
        }
        let triangle = [[by[0], by[1]], [by[0] + 3.0, by[1]], [by[0], by[1] + 2.0]];
        assert!((polygon_area(&triangle) - 3.0).abs() < 1e-9, "{by:?}");
    }
}

/// Review 2026-11-06 r23 MF-203: with the model's origin on the ground,
/// the terrace 150 mm below it was ±0,000 under the floor at +450, the
/// floor nearest z = 0. A floor at or above z = 0 by less than a storey
/// comes first.
#[test]
fn zero_is_the_floor_over_the_ground_not_the_terrace_below_it() {
    let house = vec![
        cuboid("terrace", [-3000.0, 0.0, -350.0], [0.0, 6000.0, -150.0]),
        cuboid("floor", [0.0, 0.0, 250.0], [6000.0, 6000.0, 450.0]),
        cuboid("roof", [0.0, 0.0, 3000.0], [6000.0, 6000.0, 3200.0]),
    ];
    assert_eq!(ground_floor(&house), 450.0);
}

/// Review 2026-11-06 P3: ±0,000 was the lowest floor at or above z = 0, so
/// a ground floor modelled 1 mm or 150 mm below it made the floor above
/// ±0,000. A floor less than a storey below z = 0 is the ground floor; a
/// basement is still below it.
#[test]
fn a_ground_floor_just_below_zero_is_still_zero() {
    for below in [1.0, 150.0] {
        let mut house = room();
        for corner in house
            .iter_mut()
            .flat_map(|solid| solid.triangles.iter_mut().flatten())
        {
            corner[2] -= 200.0 + below;
        }
        house.push(cuboid(
            "upper floor",
            [0.0, 0.0, 2500.0 - 200.0 - below],
            [6000.0, 3000.0, 2700.0 - 200.0 - below],
        ));
        assert_eq!(ground_floor(&house), -below, "{below} mm below");
    }
    let mut house = room();
    for mut solid in room() {
        for corner in solid.triangles.iter_mut().flatten() {
            corner[2] -= 3000.0;
        }
        house.push(solid);
    }
    assert_eq!(ground_floor(&house), 200.0, "the basement");
}

/// Vratimov VRAT-11: an air-supported hall stands on the ground with no floor
/// of its own; the flat crown of its membrane, the only level looking up as
/// large as half the largest, was ±0,000, so the sections marked the crown
/// ±0,000 and the ground -9,990. The top of a model that reaches more than a
/// storey below it is its roof: ±0,000 is z = 0, the crown +9,990. A slab
/// alone still has ±0,000 on its top.
#[test]
fn the_crown_of_a_hall_with_no_floor_is_not_its_zero() {
    let hall = vec![
        cuboid("membrane", [0.0, 0.0, 0.0], [52_800.0, 34_800.0, 9990.0]),
        cuboid("burner", [-2600.0, 4600.0, 0.0], [-1000.0, 8050.0, 1600.0]),
    ];
    assert_eq!(ground_floor(&hall), 0.0);
    assert_eq!(ModelFloors::of(&hall).unwrap().ground(), 0.0);
    let options = DrawingSetOptions {
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        ..options(&hall, None)
    };
    let set = drawing_set(&hall, &options).unwrap();
    assert_eq!(set.zero_level_mm, 0.0);
    let levels = &summary(&set, ProjectView::LongitudinalSection).levels;
    assert_eq!(
        levels.first().map(String::as_str),
        Some("±0,000"),
        "{levels:?}"
    );
    assert_eq!(
        levels.last().map(String::as_str),
        Some("+9,990"),
        "{levels:?}"
    );
    assert!(
        levels.iter().all(|level| !level.starts_with('-')),
        "{levels:?}"
    );
    let slab = [cuboid("slab", [0.0, 0.0, 450.0], [6000.0, 3000.0, 650.0])];
    assert_eq!(ground_floor(&slab), 650.0);
}

/// Vratimov VRAT-10: the views of a hall painted its membrane piece by piece
/// of its mesh, 755 821 paths and 49 MB on the sections sheet alone. On paper
/// a view is its visible lines over the cut fills: the faces of a finely
/// meshed solid add no fill, and the sheet holds about as many marks as with
/// a coarse mesh.
#[test]
fn a_fine_mesh_does_not_fill_the_views() {
    fn finer(solid: &DrawingSolid) -> DrawingSolid {
        let mid = |a: Point, b: Point| lerp(a, b, 0.5);
        let (mut triangles, mut faces) = (Vec::new(), Vec::new());
        for (&[a, b, c], &face) in solid.triangles.iter().zip(&solid.faces) {
            let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
            triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            faces.extend([face; 4]);
        }
        DrawingSolid {
            triangles,
            faces,
            ..solid.clone()
        }
    }
    let coarse = vec![cuboid("hall", [0.0, 0.0, 0.0], [12_000.0, 8000.0, 6000.0])];
    let fine = vec![(0..4).fold(coarse[0].clone(), |solid, _| finer(&solid))];
    assert_eq!(fine[0].triangles.len(), 12 * 256);
    let marks = |solids: &[DrawingSolid], kind: SheetKind| {
        let set = drawing_set(solids, &options(solids, None)).unwrap();
        let page = &sheet_of(&set, kind).page;
        let faces = page
            .marks
            .iter()
            .filter(|mark| matches!(mark, Mark::Fill { outline: Some(stroke), .. } if stroke.width_mm != CUT_STROKE_MM))
            .count();
        (page.marks.len(), faces)
    };
    for kind in [
        SheetKind::Plan { storey: 0 },
        SheetKind::Sections,
        SheetKind::Elevations,
    ] {
        let (coarse_marks, _) = marks(&coarse, kind);
        let (fine_marks, faces) = marks(&fine, kind);
        assert_eq!(faces, 0, "{kind:?}");
        assert!(
            fine_marks <= coarse_marks + 10,
            "{kind:?}: {fine_marks} > {coarse_marks}"
        );
    }
}

/// Měchenice MECH-6: a vertical dimension of the program has no length in plan;
/// the sections and elevations draw it where they show its true length, a
/// section only beyond its cut. A horizontal one stays in the plan.
#[test]
fn sections_and_elevations_draw_the_vertical_dimensions() {
    use ketchup_model::annotation::AnnotationMark;
    let dimension = |name: &str, from_mm, to_mm| Annotation {
        name: name.to_owned(),
        tags: std::collections::BTreeSet::new(),
        mark: AnnotationMark::Dimension {
            from_mm,
            to_mm,
            offset_mm: 500.0,
            height_mm: 2.5,
            across: None,
            anchors: None,
        },
    };
    let mut options = options(&room(), None);
    options.annotations = vec![
        dimension("length", [0.0, -500.0, 0.0], [6000.0, -500.0, 0.0]),
        // Beyond both cuts (y 1500, x 3000).
        dimension("beyond", [6000.0, 2000.0, 200.0], [6000.0, 2000.0, 2350.0]),
        // In front of both cuts.
        dimension("before", [1000.0, 1000.0, 200.0], [1000.0, 1000.0, 1200.0]),
    ]
    .into();
    let set = drawing_set(&room(), &options).unwrap();
    let counts = |kind| &sheet_of(&set, kind).annotations;
    let plan = counts(SheetKind::Plan { storey: 0 });
    assert_eq!((plan.dimensions, plan.outside_plan), (1, 2));
    assert_eq!(counts(SheetKind::Sections).dimensions, 2);
    // Each on the elevation of its own half, front or back and left or
    // right, not on the opposite one too (review 2026-11-04).
    assert_eq!(counts(SheetKind::Elevations).dimensions, 4);
    let elevations = sheet_of(&set, SheetKind::Elevations);
    assert!(texts(&elevations.page).contains(&"2150"));
    assert!(texts(&elevations.lines).contains(&"2150"), "DXF");
}

/// A dimension whose part was deleted prints `?` in the plan and in an elevation, not the
/// size it had, and the set names it once (R1223og-SN-2).
#[test]
fn a_dimension_of_a_deleted_part_prints_a_question_mark_and_is_named() {
    use ketchup_model::annotation::AnnotationMark;
    use ketchup_model::annotation::anchor::{DimensionAnchors, Place, PointAnchor, Side};
    use ketchup_model::annotation::follow::followed;
    use ketchup_model::document::{CanonicalCommand, CommandBatch, DocumentStore};
    let gone = |local_mm| {
        Some(PointAnchor {
            part: None,
            part_name: "Post".to_owned(),
            body: None,
            local_mm,
            sides: [Side::Free; 3],
            place: Place::Corner,
        })
    };
    let dimension = |name: &str, from_mm, to_mm| Annotation {
        name: name.to_owned(),
        tags: std::collections::BTreeSet::new(),
        mark: AnnotationMark::Dimension {
            from_mm,
            to_mm,
            offset_mm: 500.0,
            height_mm: 2.5,
            across: None,
            anchors: Some(Box::new(DimensionAnchors {
                from: gone(from_mm),
                to: gone(to_mm),
            })),
        },
    };
    let mut document = DocumentStore::new();
    let annotations = vec![
        dimension("length", [0.0, -500.0, 0.0], [5432.0, -500.0, 0.0]),
        dimension("height", [6000.0, 2000.0, 200.0], [6000.0, 2000.0, 1987.0]),
    ];
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
            annotations,
        }]))
        .unwrap();
    let mut options = options(&room(), None);
    options.annotations = followed(&document.current(), &Default::default());
    let set = drawing_set(&room(), &options).unwrap();
    for (kind, name) in [
        (SheetKind::Plan { storey: 0 }, "length"),
        (SheetKind::Elevations, "height"),
    ] {
        let sheet = sheet_of(&set, kind);
        assert_eq!(sheet.annotations.lost, [name], "{kind:?}");
        for page in [&sheet.page, &sheet.lines] {
            let texts = texts(page);
            assert!(texts.contains(&"?"), "{kind:?}: {texts:?}");
            assert!(!texts.contains(&"5432") && !texts.contains(&"1787"));
        }
    }
    let mut lost = set.annotations().lost;
    lost.sort();
    assert_eq!(lost, ["height", "length"]);
}

/// MF-4: a half millimetre rounds up, as a drawing reads, not to the even neighbour.
#[test]
fn overall_dimensions_round_a_half_millimetre_up() {
    let block = [cuboid("block", [0.0, 0.0, 0.0], [2450.5, 1000.0, 2.5])];
    let set = drawing_set(&block, &options(&block, None)).unwrap();
    let texts = set
        .sheets
        .iter()
        .flat_map(|sheet| sheet.page.texts())
        .collect::<Vec<_>>();
    assert!(texts.contains(&"2451"), "{texts:?}");
    assert!(texts.contains(&"3"), "{texts:?}");
    assert!(!texts.contains(&"2450"), "{texts:?}");
}

#[test]
fn a_plan_cut_below_the_origin_reports_its_height_with_its_sign() {
    // The room lowered by 1 m: its walls stand from -800 to 1700.
    let lowered = room()
        .into_iter()
        .map(|mut solid| {
            for corner in solid.triangles.iter_mut().flatten() {
                corner[2] -= 1000.0;
            }
            solid
        })
        .collect::<Vec<_>>();
    let set = drawing_set(&lowered, &options(&lowered, Some(-300.0))).unwrap();
    assert_eq!(summary(&set, ProjectView::Plan).cut_at_mm, Some(-300.0));
    // Its slab top at -800: the storey is cut 1.2 m above it.
    assert_eq!(storeys(&lowered, 1200.0)[0].cut_mm, 400.0);
}

/// The room is a set of three sheets at 1:50: its plan, its sections and
/// its elevations, numbered 1 / 3 to 3 / 3, each with the frame and the
/// title block, saying what it shows.
#[test]
fn the_set_has_a_plan_a_sections_and_an_elevations_sheet_each_numbered_and_titled() {
    let set = room_set(Some(1200.0));
    assert_eq!(set.scale, 50, "a room is drawn at the building scale");
    assert_eq!(
        set.sheets
            .iter()
            .map(|sheet| (sheet.kind, sheet.number, sheet.title.as_str(), sheet.format))
            .collect::<Vec<_>>(),
        [
            (SheetKind::Plan { storey: 0 }, 1, "Plan 1", SheetFormat::A3),
            (SheetKind::Sections, 2, "Sections", SheetFormat::A3),
            (SheetKind::Elevations, 3, "Elevations", SheetFormat::A3),
        ]
    );
    for sheet in &set.sheets {
        let texts = texts(&sheet.page);
        let number = format!("{} / 3", sheet.number);
        for wanted in [
            sheet.title.as_str(),
            number.as_str(),
            "1:50",
            "A3",
            "Room <A>",
            "Stavba",
        ] {
            assert!(
                texts.contains(&wanted),
                "{wanted} on sheet {}: {texts:?}",
                sheet.number
            );
        }
        // The frame and the title block in its lower right corner on every
        // sheet, in its painted and its line drawing alike.
        for page in [&sheet.page, &sheet.lines] {
            // The stamp frame left of the block, both on the 190 mm leaf right of the
            // last fold at 230 mm, which lies in front when the sheet is folded to A4.
            for (min, max, width_mm) in [
                ([20.0, 10.0], [410.0, 287.0], 0.7),
                ([275.0, 238.0], [410.0, 287.0], 0.5),
                ([230.0, 238.0], [275.0, 287.0], 0.5),
            ] {
                assert!(
                    page.marks.contains(&Mark::Line {
                        points: vec![min, [max[0], min[1]], max, [min[0], max[1]]],
                        closed: true,
                        stroke: Stroke::solid(width_mm),
                    }),
                    "sheet {}",
                    sheet.number
                );
            }
            // Folding to A4 after DIN 824 form A: 125 mm, 105 mm and the front 190 mm,
            // ticked at the top.
            for x in [125.0, 230.0] {
                assert!(
                    page.marks.contains(&Mark::Line {
                        points: vec![[x, 0.0], [x, 5.0]],
                        closed: false,
                        stroke: Stroke::solid(0.25),
                    }),
                    "fold at {x} on sheet {}",
                    sheet.number
                );
            }
        }
    }
    let pdf = set.pdf(&PdfInfo::default());
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(
        pdf.windows(b"/Type /Page /".len())
            .filter(|window| *window == b"/Type /Page /")
            .count(),
        3,
        "a page per sheet"
    );
}

/// Review 2026-11-08 §5.2: with north set, each plan draws its north arrow
/// and each elevation is named by the side of the world it shows; without
/// it, neither.
#[test]
fn with_north_the_plan_has_an_arrow_and_each_elevation_is_named_by_its_side() {
    let facing_titles = CompassSide::ALL
        .into_iter()
        .map(|side| (side, format!("{side:?} elevation")))
        .collect::<BTreeMap<_, _>>();
    // The room runs along x; north turned 90° points along -x.
    let north = DrawingSetOptions {
        north_deg: Some(90.0),
        north_letter: "S".to_owned(),
        facing_titles: facing_titles.clone(),
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &north).unwrap();
    assert!(summary(&set, ProjectView::Plan).north_arrow);
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    for page in [&plan.page, &plan.lines] {
        assert!(texts(page).contains(&"S"), "{:?}", texts(page));
    }
    for (view, side) in [
        (ProjectView::Front, CompassSide::West),
        (ProjectView::Back, CompassSide::East),
        (ProjectView::Left, CompassSide::North),
        (ProjectView::Right, CompassSide::South),
    ] {
        let elevation = summary(&set, view);
        assert_eq!(elevation.facing, Some(side), "{view:?}");
        assert_eq!(elevation.title, format!("{side:?} elevation"));
        assert!(!elevation.north_arrow);
    }
    let elevations = sheet_of(&set, SheetKind::Elevations);
    assert!(texts(&elevations.page).contains(&"West elevation"));
    // The sections keep their names.
    assert_eq!(summary(&set, ProjectView::CrossSection).facing, None);

    let without = drawing_set(
        &room(),
        &DrawingSetOptions {
            facing_titles,
            ..options(&room(), Some(1200.0))
        },
    )
    .unwrap();
    assert!(!summary(&without, ProjectView::Plan).north_arrow);
    let front = summary(&without, ProjectView::Front);
    assert_eq!((front.facing, front.title.as_str()), (None, "Front"));
}

/// Permit WP-1.6: a plan draws a graphic scale beside its title, metres over a bar its
/// sheet's scale makes long enough to read, so a sheet printed at another size still
/// measures; the sections and elevations draw none.
#[test]
fn a_plan_draws_a_graphic_scale_its_sheet_measures_and_the_other_views_none() {
    let set = drawing_set(&room(), &options(&room(), Some(1200.0))).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    let metres = plan.views[0].scale_bar_m.expect("the plan has a scale bar");
    let paper_mm = metres * 1000.0 / f64::from(set.scale);
    assert!(
        (15.0..=60.0).contains(&paper_mm),
        "{metres} m at 1:{}",
        set.scale
    );
    let end = format!("{metres} m");
    for page in [&plan.page, &plan.lines] {
        assert!(texts(page).contains(&"0"), "{:?}", texts(page));
        assert!(texts(page).contains(&end.as_str()), "{:?}", texts(page));
    }
    for view in [ProjectView::CrossSection, ProjectView::Front] {
        assert_eq!(summary(&set, view).scale_bar_m, None, "{view:?}");
    }
}

#[test]
fn a_scale_bar_is_the_longest_that_fits_its_room_and_none_when_nothing_does() {
    assert_eq!(scale_bar::bar_for(100.0, 200.0), Some((5.0, 5)));
    assert_eq!(scale_bar::bar_for(50.0, 200.0), Some((2.0, 4)));
    assert_eq!(scale_bar::bar_for(100.0, 25.0), Some((2.0, 4)));
    assert_eq!(scale_bar::bar_for(100.0, 10.0), None);
}

/// Review 2026-11-08 §5.2: the plan of a set with sections marks where they
/// cut it, A along the model and B across it, each letter at both ends, and
/// the sections are titled with their letters; a set of plans alone marks
/// none.
#[test]
fn the_plan_marks_where_sections_a_and_b_cut_it_and_they_carry_the_letters() {
    let set = room_set(Some(1200.0));
    assert_eq!(summary(&set, ProjectView::Plan).section_marks, ["A", "B"]);
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    for page in [&plan.page, &plan.lines] {
        let texts = texts(page);
        for letter in ["A", "B"] {
            let count = texts.iter().filter(|&&text| text == letter).count();
            assert_eq!(count, 2, "{letter} in {texts:?}");
        }
    }
    let section = summary(&set, ProjectView::LongitudinalSection);
    assert!(section.title.ends_with(" A-A"), "{}", section.title);
    let cross = summary(&set, ProjectView::CrossSection);
    assert!(cross.title.ends_with(" B-B"), "{}", cross.title);
    assert!(summary(&set, ProjectView::Front).section_marks.is_empty());

    let plans = drawing_set(
        &room(),
        &DrawingSetOptions {
            plan_only: true,
            ..options(&room(), Some(1200.0))
        },
    )
    .unwrap();
    assert!(summary(&plans, ProjectView::Plan).section_marks.is_empty());
}

/// Review 2026-11-08 §5.3: every sheet of the set, its PDF page and its DXF
/// alike, lists the revisions of the set beside its title block; too many to
/// list refuse the set rather than drop one.
#[test]
fn every_sheet_lists_the_revisions_of_the_set() {
    use crate::revision_table::{RevisionCaptions, SheetRevision};
    let revision = |index: &str, date: &str, change: &str| SheetRevision {
        index: index.to_owned(),
        date: date.to_owned(),
        change: change.to_owned(),
        by: "Ing. Brieda".to_owned(),
    };
    let revised = DrawingSetOptions {
        revisions: vec![
            revision("A", "8. 11. 2026", "Vydanie pre stavebné povolenie"),
            revision("B", "9. 11. 2026", "Zväčšené okno v obývačke"),
        ],
        revision_captions: RevisionCaptions {
            index: "Index".to_owned(),
            date: "Dátum".to_owned(),
            change: "Popis zmeny".to_owned(),
            by: "Vypracoval".to_owned(),
        },
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &revised).unwrap();
    assert_eq!(set.sheets.len(), 3);
    for (sheet, dxf) in set.sheets.iter().zip(set.dxf().unwrap()) {
        let dxf = String::from_utf8(dxf).unwrap();
        for text in [
            "Popis zmeny",
            "A",
            "B",
            "Zväčšené okno v obývačke",
            "Vypracoval",
            "Ing. Brieda",
        ] {
            assert!(
                texts(&sheet.page).contains(&text),
                "{text} on {}",
                sheet.number
            );
            assert!(
                texts(&sheet.lines).contains(&text),
                "{text} on {}",
                sheet.number
            );
        }
        assert!(dxf.contains("\r\nPopis zmeny\r\n"));
        for revision in &revised.revisions {
            let row = [
                revision.index.as_str(),
                revision.date.as_str(),
                revision.change.as_str(),
            ];
            for page in [&sheet.page, &sheet.lines] {
                assert!(
                    texts(page).windows(row.len()).any(|cells| cells == row),
                    "{row:?} on sheet {}",
                    sheet.number
                );
            }
            for text in row {
                assert!(
                    dxf.lines().any(|line| line == text),
                    "{text:?} in the DXF of {}",
                    sheet.number
                );
            }
        }
    }
    let crowded = DrawingSetOptions {
        revisions: (1..=12)
            .map(|index| revision(&index.to_string(), "9. 11. 2026", "Zmena"))
            .collect(),
        ..revised
    };
    assert!(matches!(
        drawing_set(&room(), &crowded),
        Err(ProjectDrawingError::RevisionsDoNotFit(refused)) if refused.revisions == 12
    ));
}

/// Permit roadmap WP-1.8: every sheet lays its title block out by the
/// template, writes the free fields under the template's captions, keeps the
/// frame for the authorised stamp empty and the revisions left of it; a
/// user's own layout replaces the standard one.
#[test]
fn every_sheet_draws_the_title_block_template_with_its_free_fields_and_stamp_frame() {
    use crate::title_block::{SheetLanguage, TitleBlockTemplate};
    let slovak = TitleBlockTemplate::standard(SheetLanguage::Slovak).unwrap();
    let stamp = slovak.stamp.clone().unwrap();
    let templated = DrawingSetOptions {
        title_template: Some(slovak),
        title_free_values: BTreeMap::from([
            ("parcel".to_owned(), "1234/5".to_owned()),
            ("cadastral_area".to_owned(), "Vratimov".to_owned()),
        ]),
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &templated).unwrap();
    for sheet in &set.sheets {
        let written = texts(&sheet.page);
        for text in [
            "Parcela č.",
            "1234/5",
            "Katastrálne územie",
            "Vratimov",
            stamp.label.as_str(),
        ] {
            assert!(written.contains(&text), "{text} on {}", sheet.number);
        }
    }
    let user = TitleBlockTemplate::from_json(
        r#"{"schema": "ketchup.title-block.v1",
            "free_fields": [{"key": "permit", "label": "Povolenie č."}],
            "rows": [{"height_mm": 12, "cells": [
                {"field": "project", "width_mm": 100},
                {"field": "permit", "width_mm": 40},
                {"field": "scale", "width_mm": 40}]}]}"#,
    )
    .unwrap();
    let own = DrawingSetOptions {
        title_template: Some(user),
        title_free_values: BTreeMap::from([("permit".to_owned(), "OU-123/2026".to_owned())]),
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &own).unwrap();
    let written = texts(&set.sheets[0].page);
    assert!(written.contains(&"Povolenie č.") && written.contains(&"OU-123/2026"));
    assert!(
        !written.contains(&"Parcela č."),
        "the user's layout replaces the standard one"
    );
}

#[test]
fn plan_and_sections_fill_the_parts_the_plane_cuts() {
    let set = room_set(Some(1200.0));
    let plan = summary(&set, ProjectView::Plan);
    assert_eq!(plan.cut_solids, 4, "the four walls, not the floor");
    assert_eq!(plan.cut_at_mm, Some(1200.0));
    assert_eq!(plan.title, "Floor plan 1");
    assert_eq!(
        summary(&set, ProjectView::LongitudinalSection).cut_at_mm,
        Some(1500.0),
        "the room's middle across"
    );
    assert_eq!(plan.extent_mm, [6000.0, 3000.0]);
    // Along the 6 m length: floor plus the two end walls; across: floor and side walls.
    assert_eq!(
        summary(&set, ProjectView::LongitudinalSection).cut_solids,
        3
    );
    assert_eq!(summary(&set, ProjectView::CrossSection).cut_solids, 3);
    assert_eq!(
        summary(&set, ProjectView::CrossSection).extent_mm,
        [3000.0, 2700.0]
    );
    assert_eq!(summary(&set, ProjectView::Front).cut_solids, 0);
    assert_eq!(
        summary(&set, ProjectView::Front).extent_mm,
        [6000.0, 2700.0]
    );
    let cut_fills = |sheet: &SetSheet| {
        sheet
            .page
            .marks
            .iter()
            .filter(|mark| {
                matches!(mark, Mark::Fill { outline: Some(stroke), .. } if stroke.width_mm == CUT_STROKE_MM)
            })
            .count()
    };
    assert_eq!(cut_fills(sheet_of(&set, SheetKind::Plan { storey: 0 })), 4);
    assert_eq!(cut_fills(sheet_of(&set, SheetKind::Sections)), 6);
    assert_eq!(cut_fills(sheet_of(&set, SheetKind::Elevations)), 0);
    let elevations = texts(&sheet_of(&set, SheetKind::Elevations).page);
    assert!(elevations.contains(&"6000"));
    assert!(elevations.contains(&"2700"));
}

/// Where the band beside the title block, which holds the legend, begins: the views stand
/// above it.
fn legend_band_top(format: SheetFormat) -> f64 {
    let [_, [_, bottom]] = crate::title_block::drawing_area(format);
    bottom - TITLE_BLOCK_MM[1]
}

fn named_hatch(
    table: &ketchup_model::drawing_hatches::HatchTable,
    name: &str,
) -> Option<NamedHatch> {
    table.hatch(name).map(|hatch| NamedHatch {
        name: name.to_owned(),
        hatch: hatch.clone(),
    })
}

/// WP-1.2: a cut is drawn with the hatch of its part's material, lines on white paper at
/// the same spacing whatever the scale, solid black for steel; a part of no known material
/// keeps a darker shade of its colour. The DXF puts the hatch on a layer of its own over
/// the bare outline.
#[test]
fn a_cut_is_hatched_by_its_material_on_paper_and_in_the_dxf() {
    use ketchup_dwg::sheet::SheetEntity;
    use ketchup_model::drawing_hatches::HatchTable;
    use ketchup_model::drawing_pens::{PenRole, PenTable};

    let table = HatchTable::standard().expect("the library table reads");
    let hatch = |name: &str| named_hatch(&table, name);
    let mut solids = room();
    solids[1].hatch = hatch("concrete");
    solids[2].hatch = hatch("masonry");
    solids[3].hatch = hatch("steel");
    let hatch_width = PenTable::standard().unwrap().pen(PenRole::Hatch).width_mm;
    let plan_at = |scale: u32| {
        let options = DrawingSetOptions {
            scale: Some(scale),
            ..options(&solids, Some(1200.0))
        };
        drawing_set(&solids, &options).unwrap()
    };
    let set = plan_at(50);
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    // The views, not the legend beside the title block.
    let in_views = |point: [f64; 2]| point[1] < legend_band_top(plan.format);
    let fills = plan
        .page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Fill {
                color,
                outline: Some(stroke),
                loops,
            } if stroke.width_mm == CUT_STROKE_MM && in_views(loops[0][0]) => Some(*color),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fills,
        [[255, 255, 255], [255, 255, 255], [0, 0, 0], [100, 80, 55]],
        "concrete and masonry on white, steel black, the east wall its colour"
    );
    let hatching = |page: &Page| {
        page.marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { points, stroke, .. }
                    if stroke.width_mm == hatch_width && in_views(points[0]) =>
                {
                    Some([points[0], points[1]])
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let lines = hatching(&plan.page);
    assert!(!lines.is_empty());
    // On paper, y down: the 45° lines rise to the right.
    assert!(lines.iter().all(|[a, b]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        (dx + dy).abs() < 1e-6 * dx.abs().max(1.0)
    }));
    // The walls are half as long on paper at 1:100: about half as many lines, drawn as
    // far apart on paper.
    let coarser = plan_at(100);
    let fewer = hatching(&sheet_of(&coarser, SheetKind::Plan { storey: 0 }).page).len();
    assert!(
        fewer * 3 > lines.len() && fewer * 3 < lines.len() * 2,
        "{fewer} at 1:100, {} at 1:50",
        lines.len()
    );
    let at = set
        .sheets
        .iter()
        .position(|sheet| sheet.kind == SheetKind::Plan { storey: 0 })
        .unwrap();
    let plan_cad = &set.cad()[at];
    let on_hatch = plan_cad
        .model
        .iter()
        .filter(|entity| matches!(entity, SheetEntity::Polyline { layer, .. } if layer == "HATCH"))
        .count();
    assert_eq!(on_hatch, hatching(&plan.lines).len());
    assert!(on_hatch > 0);
    let white = plan_cad.model.iter().any(|entity| {
        matches!(
            entity,
            SheetEntity::Fill {
                color: Some([255, 255, 255]),
                ..
            }
        )
    });
    assert!(!white, "a DXF has no white fill under a hatch");
}

/// WP-1.2: the cut of soft insulation is the zigzag across its layer, from face to face,
/// whatever the scale: a 150 mm wall is 3 mm on paper at 1:50, so its 6 m run 120 mm
/// long takes a stroke every 1.5 mm.
#[test]
fn soft_insulation_is_cut_as_a_zigzag_across_its_layer() {
    use ketchup_model::drawing_hatches::{Hatch, HatchTable};
    use ketchup_model::drawing_pens::{PenRole, PenTable};

    let table = HatchTable::standard().expect("the library table reads");
    let mut solids = room();
    solids[1].hatch = named_hatch(&table, "mineral wool");
    assert_eq!(
        solids[1].hatch.as_ref().map(|named| &named.hatch),
        Some(&Hatch::Band)
    );
    let hatch_width = PenTable::standard().unwrap().pen(PenRole::Hatch).width_mm;
    let options = DrawingSetOptions {
        scale: Some(50),
        ..options(&solids, Some(1200.0))
    };
    let set = drawing_set(&solids, &options).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    let band = legend_band_top(plan.format);
    let strokes = plan
        .page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Line { points, stroke, .. }
                if stroke.width_mm == hatch_width && points[0][1] < band =>
            {
                Some([points[0], points[1]])
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(strokes.len(), 80);
    for [a, b] in &strokes {
        assert!(((b[0] - a[0]).abs() - 1.5).abs() < 1e-6, "{a:?} {b:?}");
        assert!(((b[1] - a[1]).abs() - 3.0).abs() < 1e-6, "{a:?} {b:?}");
    }
}

/// WP-1.7: a sheet's legend shows a swatch of each hatch its cuts are drawn with, once,
/// labelled in the sheet's language, in the band beside the title block that the views
/// keep free; the PDF and the DXF alike. A sheet with no hatched cut has none, and what
/// the band has no room for is named, not dropped unsaid.
#[test]
fn the_legend_shows_each_hatch_of_the_sheet_once_beside_the_title_block() {
    use ketchup_model::drawing_hatches::HatchTable;
    use ketchup_model::drawing_pens::{PenRole, PenTable};

    let table = HatchTable::standard().expect("the library table reads");
    let mut solids = room();
    solids[0].hatch = named_hatch(&table, "concrete");
    solids[1].hatch = named_hatch(&table, "concrete");
    solids[2].hatch = named_hatch(&table, "masonry");
    solids[3].hatch = named_hatch(&table, "steel");
    let hatch_labels = table
        .hatch_names()
        .map(|name| (name.to_owned(), table.label(name, "sk").to_owned()))
        .collect();
    let options = DrawingSetOptions {
        scale: Some(50),
        hatch_labels,
        legend_caption: "Legenda".to_owned(),
        ..options(&solids, Some(1200.0))
    };
    let hatches = ["murivo", "oceľ", "prostý betón"];
    let set = drawing_set(&solids, &options).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    // After the kinds of line, which the next test checks.
    assert!(
        plan.legend.ends_with(&hatches.map(str::to_owned)),
        "{:?}",
        plan.legend
    );
    assert!(plan.legend_left_out.is_empty());
    // Elevations cut nothing, so they have no legend.
    assert!(sheet_of(&set, SheetKind::Elevations).legend.is_empty());

    let band = legend_band_top(plan.format);
    let [[left, _], [right, bottom]] = crate::title_block::drawing_area(plan.format);
    for page in [&plan.page, &plan.lines] {
        let texts = page
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Text { text, at, .. } => Some((text.as_str(), *at)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for label in ["Legenda", "murivo", "oceľ", "prostý betón"] {
            let at = texts
                .iter()
                .find(|(text, _)| *text == label)
                .unwrap_or_else(|| panic!("{label} is not written: {texts:?}"))
                .1;
            assert!(
                at[1] > band && at[1] <= bottom,
                "{label} at {at:?} is not in the band"
            );
            assert!(
                at[0] > left && at[0] < right - TITLE_BLOCK_MM[0],
                "{label} at {at:?} is not left of the title block"
            );
        }
    }
    // Each swatch is hatched: lines of the hatch pen inside the band, a solid swatch of
    // steel, outlined with the cut pen.
    let hatch_width = PenTable::standard().unwrap().pen(PenRole::Hatch).width_mm;
    let swatch_lines = plan
        .page
        .marks
        .iter()
        .filter(|mark| {
            matches!(mark, Mark::Line { points, stroke, .. }
                if stroke.width_mm == hatch_width && points[0][1] > band)
        })
        .count();
    assert!(swatch_lines > 0);
    let black = plan.page.marks.iter().any(|mark| {
        matches!(mark, Mark::Fill { loops, color: [0, 0, 0], outline: Some(stroke) }
            if stroke.width_mm == CUT_STROKE_MM && loops[0][0][1] > band)
    });
    assert!(black, "steel's swatch is solid black");

    // Revisions take the band left of the title block; a legend too wide for what is
    // left names what it leaves out.
    let crowded = DrawingSetOptions {
        format: Some(SheetFormat::A3),
        line_labels: PenRole::ALL
            .into_iter()
            .map(|role| (role, format!("čiara podľa tabuľky pier: {}", role.name())))
            .collect(),
        revisions: vec![crate::revision_table::SheetRevision {
            index: "A".to_owned(),
            date: "13. 12. 2026".to_owned(),
            change: "Prvé vydanie".to_owned(),
            by: String::new(),
        }],
        ..options.clone()
    };
    let set = drawing_set(&solids, &crowded).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    let mut all = plan.legend.clone();
    all.extend(plan.legend_left_out.iter().cloned());
    all.retain(|label| hatches.contains(&label.as_str()));
    all.sort();
    assert_eq!(all, hatches);
    assert!(!plan.legend_left_out.is_empty(), "{:?}", plan.legend);
}

/// WP-1.7: the legend also draws a piece of each kind of line the views of its sheet draw,
/// with that line's pen, labelled in the sheet's language from the pen table, before the
/// hatches. A sheet drawn with one kind of line alone has nothing to tell apart, so no
/// line in its legend.
#[test]
fn the_legend_draws_each_kind_of_line_of_the_sheet_with_its_pen() {
    use ketchup_model::drawing_pens::{PenRole, PenTable};

    let pens = PenTable::standard().expect("the library table reads");
    let line_labels = PenRole::ALL
        .into_iter()
        .map(|role| (role, pens.label(role, "sk").to_owned()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        line_labels[&PenRole::CutOutline],
        "obrys konštrukcie v reze"
    );
    assert_eq!(pens.label(PenRole::Axis, "cs"), "osa, rovina řezu");
    // A language the table has no labels in reads English.
    assert_eq!(pens.label(PenRole::VisibleEdge, "de"), "visible edge");
    let options = DrawingSetOptions {
        scale: Some(50),
        line_labels: line_labels.clone(),
        legend_caption: "Legenda".to_owned(),
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &options).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    // The walls are cut, the slab is seen beyond them and the sections are marked.
    let cut = &line_labels[&PenRole::CutOutline];
    let seen = &line_labels[&PenRole::VisibleEdge];
    let axis = &line_labels[&PenRole::Axis];
    assert_eq!(plan.legend, [cut, seen, axis].map(String::as_str));
    // The elevations draw seen edges alone.
    assert!(sheet_of(&set, SheetKind::Elevations).legend.is_empty());

    let band = legend_band_top(plan.format);
    let role_of = |label: &str| {
        *line_labels
            .iter()
            .find(|(_, text)| text.as_str() == label)
            .unwrap_or_else(|| panic!("{label} is no line's label"))
            .0
    };
    for page in [&plan.page, &plan.lines] {
        for label in &plan.legend {
            let stroke = pens.stroke(role_of(label));
            let [x, y] = page
                .marks
                .iter()
                .find_map(|mark| match mark {
                    Mark::Text { text, at, .. } if text == label => Some(*at),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} is not written"));
            assert!(y > band, "{label} at {y} is not in the band");
            // Left of its label, a piece of line drawn with the pen of its kind.
            let drawn = page.marks.iter().any(|mark| {
                matches!(mark, Mark::Line { points, stroke: drawn, .. }
                    if *drawn == stroke
                        && points.len() == 2
                        && points.iter().all(|point| point[0] < x && (point[1] - y).abs() < 3.0))
            });
            assert!(drawn, "{label} has no piece of line drawn with {stroke:?}");
        }
    }
}

/// The room with west and east walls of 30 mm wood fibre board outside, 140 mm wool and
/// 12.5 mm plasterboard inside, under a ceiling of plasterboard, 220 mm wool between
/// joists and 22 mm OSB on top.
fn layered_walls() -> Vec<DrawingSolid> {
    let layer = |name: String, material: &str, min: Point, max: Point| DrawingSolid {
        material: Some(material.to_owned()),
        ..cuboid(&name, min, max)
    };
    let mut house = room();
    house.retain(|solid| solid.name != "west" && solid.name != "east");
    let wall = [
        ("boarding", "wood fibre board", 30.0),
        ("wool", "mineral wool", 140.0),
        ("board", "plasterboard", 12.5),
    ];
    for (side, outer, inward) in [("west", 0.0, 1.0), ("east", 6000.0, -1.0)] {
        let mut face: f64 = outer;
        for (name, material, thickness) in wall {
            let inner = face + inward * thickness;
            house.push(layer(
                format!("{side} {name}"),
                material,
                [face.min(inner), 150.0, 200.0],
                [face.max(inner), 2850.0, 2700.0],
            ));
            face = inner;
        }
    }
    for (name, material, low, high) in [
        ("lining", "plasterboard", 2700.0, 2712.5),
        ("joists", "mineral wool", 2712.5, 2932.5),
        ("deck", "OSB", 2932.5, 2954.5),
    ] {
        house.push(layer(
            name.to_owned(),
            material,
            [0.0, 0.0, low],
            [6000.0, 3000.0, high],
        ));
    }
    house
}

/// WP-1.7: each build-up the sections cut, layers of the model lying face to face, is
/// tagged S1, S2, … once on its sheet: in each section that cuts it a leader runs from its
/// outer face across its layers to the tag, and the legend lists its layers from the
/// outside in, a wall from its outer face and a floor from its top, each with its material
/// and thickness. One solid alone, as the room's slab, is no build-up; the plans call none
/// out.
#[test]
fn the_sections_call_out_each_build_up_they_cut_with_its_layers_outside_in() {
    let house = layered_walls();
    let options = DrawingSetOptions {
        scale: Some(50),
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        legend_caption: "Legenda".to_owned(),
        buildup_caption: "Skladba".to_owned(),
        ..options(&house, Some(1200.0))
    };
    let set = drawing_set(&house, &options).unwrap();
    let sections = sheet_of(&set, SheetKind::Sections);
    let layers = |buildup: &BuildUp| {
        buildup
            .layers
            .iter()
            .map(|layer| (layer.material.clone(), layer.thickness_mm))
            .collect::<Vec<_>>()
    };
    let wall = [
        ("wood fibre board", 30.0),
        ("mineral wool", 140.0),
        ("plasterboard", 12.5),
    ]
    .map(|(material, mm)| (material.to_owned(), mm));
    let ceiling = [
        ("OSB", 22.0),
        ("mineral wool", 220.0),
        ("plasterboard", 12.5),
    ]
    .map(|(material, mm)| (material.to_owned(), mm));
    let mut found = sections.buildups.iter().map(layers).collect::<Vec<_>>();
    found.sort_by(|a, b| a[0].0.cmp(&b[0].0));
    assert_eq!(found, [ceiling.to_vec(), wall.to_vec()]);
    let mut tags = sections
        .buildups
        .iter()
        .map(|buildup| buildup.tag.as_str())
        .collect::<Vec<_>>();
    tags.sort_unstable();
    assert_eq!(tags, ["S1", "S2"]);
    for kind in [SheetKind::Plan { storey: 0 }, SheetKind::Elevations] {
        assert!(sheet_of(&set, kind).buildups.is_empty(), "{kind:?}");
    }
    let tag_of = |first: &str| {
        sections
            .buildups
            .iter()
            .find(|buildup| buildup.layers[0].material == first)
            .unwrap()
            .tag
            .clone()
    };
    let (wall_tag, ceiling_tag) = (tag_of("wood fibre board"), tag_of("OSB"));

    let band = legend_band_top(sections.format);
    for page in [&sections.page, &sections.lines] {
        let tags_at = |tag: &str| {
            page.marks
                .iter()
                .filter_map(|mark| match mark {
                    Mark::Text { text, at, .. } if text == tag && at[1] < band => Some(*at),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // The walls only the longitudinal section cuts, west and east alike: one
        // callout; the ceiling both sections cut.
        let walls = tags_at(&wall_tag);
        assert_eq!(walls.len(), 1, "{walls:?}");
        assert_eq!(tags_at(&ceiling_tag).len(), 2);
        // A leader at least as long as the wall is thick on paper ends at the tag.
        let leader = page.marks.iter().any(|mark| match mark {
            Mark::Line { points, .. } if points.len() == 2 => {
                let [a, b] = [points[0], points[1]];
                let near = |p: [f64; 2]| (p[0] - walls[0][0]).hypot(p[1] - walls[0][1]) < 8.0;
                (b[0] - a[0]).hypot(b[1] - a[1]) >= 182.5 / 50.0 && (near(a) || near(b))
            }
            _ => false,
        });
        assert!(leader, "no leader to {wall_tag}");
        // The legend lists the layers, outside in.
        let texts = page.texts().collect::<Vec<_>>();
        let rows = |labels: [&str; 4]| {
            let at = texts
                .iter()
                .position(|text| *text == labels[0])
                .unwrap_or_else(|| panic!("{} is not written: {texts:?}", labels[0]));
            assert_eq!(texts[at..at + 4], labels, "{texts:?}");
        };
        rows([
            "Skladba 182,5 mm",
            "wood fibre board 30 mm",
            "mineral wool 140 mm",
            "plasterboard 12,5 mm",
        ]);
        rows([
            "Skladba 254,5 mm",
            "OSB 22 mm",
            "mineral wool 220 mm",
            "plasterboard 12,5 mm",
        ]);
    }
    assert!(
        sections
            .legend
            .contains(&"wood fibre board 30 mm".to_owned()),
        "{:?}",
        sections.legend
    );
}

/// A house as a permit set draws it: walls of six layers, a ground floor of six and a roof
/// deck of seven, each layer of its own material.
fn permit_house() -> Vec<DrawingSolid> {
    let layer = |name: String, material: &str, min: Point, max: Point| DrawingSolid {
        material: Some(material.to_owned()),
        ..cuboid(&name, min, max)
    };
    let mut house = room();
    house.retain(|solid| !["west", "east", "floor"].contains(&solid.name.as_str()));
    let wall = [
        ("render", "silicate render", 5.0),
        ("fibre", "wood fibre board", 60.0),
        ("studs", "mineral wool", 160.0),
        ("osb", "OSB", 15.0),
        ("service", "flax insulation", 45.0),
        ("board", "plasterboard", 12.5),
    ];
    for (side, outer, inward) in [("west", 0.0, 1.0), ("east", 6000.0, -1.0)] {
        let mut face: f64 = outer;
        for (name, material, thickness) in wall {
            let inner = face + inward * thickness;
            house.push(layer(
                format!("{side} {name}"),
                material,
                [face.min(inner), 150.0, 200.0],
                [face.max(inner), 2850.0, 2700.0],
            ));
            face = inner;
        }
    }
    let floor = [
        ("tiles", "ceramic tiles", 10.0),
        ("screed", "cement screed", 50.0),
        ("foil", "PE foil", 0.2),
        ("eps", "EPS 100", 100.0),
        ("membrane", "bitumen membrane", 4.0),
        ("slab", "reinforced concrete", 35.8),
    ];
    let roof = [
        ("lining", "gypsum fibre board", 12.5),
        ("battens", "spruce battens", 27.0),
        ("vapour", "vapour barrier", 0.5),
        ("joists", "glass wool", 220.0),
        ("deck", "softwood boarding", 24.0),
        ("underlay", "diffusion foil", 0.5),
        ("counter", "counter battens", 40.0),
    ];
    for (build_up, start) in [(&floor[..], 200.0), (&roof[..], 2700.0)] {
        let mut face: f64 = start;
        // The floor from its top down, the roof from its ceiling up.
        let step = if start < 1000.0 { -1.0 } else { 1.0 };
        for (name, material, thickness) in build_up {
            let next = face + step * thickness;
            house.push(layer(
                (*name).to_owned(),
                material,
                [0.0, 0.0, face.min(next)],
                [6000.0, 3000.0, face.max(next)],
            ));
            face = next;
        }
    }
    house
}

/// WP-1.7 (capability review run 1639): a house of three build-ups of six and seven layers
/// lists every layer of every build-up its sections call out, on a sheet larger than the
/// views alone need when the band beside an A3 title block has no room for them; an A3 the
/// caller asks for is refused rather than drawn with a tag whose layers are left out.
#[test]
fn every_layer_of_a_house_s_build_ups_is_on_its_sections_sheet() {
    let house = permit_house();
    let options = |format| DrawingSetOptions {
        scale: Some(50),
        format,
        buildup_caption: "Skladba".to_owned(),
        ..options(&house, Some(1200.0))
    };
    let set = drawing_set(&house, &options(None)).unwrap();
    let sections = sheet_of(&set, SheetKind::Sections);
    assert_eq!(sections.buildups.len(), 3, "{:?}", sections.buildups);
    assert!(sections.format > SheetFormat::A3);
    assert!(
        sections.legend_left_out.is_empty(),
        "{:?}",
        sections.legend_left_out
    );
    for page in [&sections.page, &sections.lines] {
        let texts = page.texts().collect::<Vec<_>>();
        for buildup in &sections.buildups {
            for layer in &buildup.layers {
                assert!(
                    texts.iter().any(|text| text.starts_with(&layer.material)),
                    "{} of {} is not on the sheet",
                    layer.material,
                    buildup.tag
                );
            }
        }
    }
    // The plans call out no build-up and stay on the format their views need.
    assert_eq!(
        sheet_of(&set, SheetKind::Plan { storey: 0 }).format,
        SheetFormat::A3
    );
    assert!(matches!(
        drawing_set(&house, &options(Some(SheetFormat::A3))),
        Err(ProjectDrawingError::DoesNotFit {
            scale: 50,
            format: Some(SheetFormat::A3),
        })
    ));
}

/// WP-1.1: the sheets draw each kind of line with its pen of the pen table, the standard
/// one (STN 01 3420) unless the user's file changes it, and the DXF layers print with the
/// same pens.
#[test]
fn the_pen_table_draws_the_cut_outline_and_section_line_and_a_user_file_changes_them() {
    use ketchup_dwg::sheet::{LinePattern, SheetEntity};
    use ketchup_model::drawing_pens::{LineType, PenRole, PenTable};

    let outlines = |set: &DrawingSet| {
        sheet_of(set, SheetKind::Sections)
            .page
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Fill {
                    outline: Some(stroke),
                    ..
                } => Some(stroke.width_mm),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // In the views, above the legend, which draws a piece of the section line too.
    let dashed_lines = |set: &DrawingSet| {
        let plan = sheet_of(set, SheetKind::Plan { storey: 0 });
        let band = legend_band_top(plan.format);
        plan.page
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { stroke, points, .. }
                    if !stroke.dash_mm.is_empty() && points[0][1] < band =>
                {
                    Some(stroke.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let layer = |set: &DrawingSet, name: &str| {
        set.cad()[0]
            .layers
            .iter()
            .find(|layer| layer.name == name)
            .map(|layer| (layer.lineweight, layer.pattern))
    };

    let standard = room_set(Some(1200.0));
    assert_eq!(outlines(&standard), vec![0.5; 6], "a thick cut outline");
    // The section lines A and B on the plan: thin, long dash, gap, dot, gap (ISO 128-20).
    let section_lines = dashed_lines(&standard);
    assert_eq!(section_lines.len(), 2, "{section_lines:?}");
    for stroke in &section_lines {
        assert!((stroke.width_mm - 0.25).abs() < 1e-12, "{stroke:?}");
        let expected = [24.0, 3.0, 0.5, 3.0].map(|multiple| multiple * 0.25);
        assert_eq!(stroke.dash_mm.len(), 4, "{stroke:?}");
        for (dash, want) in stroke.dash_mm.iter().zip(expected) {
            assert!((dash - want).abs() < 1e-12, "{stroke:?}");
        }
    }
    assert_eq!(layer(&standard, "CUT"), Some((50, LinePattern::Continuous)));
    assert_eq!(
        layer(&standard, "VISIBLE"),
        Some((25, LinePattern::Continuous))
    );

    let user = PenTable::standard()
        .unwrap()
        .with_user_json(
            r#"{"schema": "ketchup.drawing-pens.v1", "name": "Office",
                "pens": {"axis": {"width_mm": 0.35, "line_type": "dash_dot_dot"}},
                "roles": {"cut_outline": "very thick", "axis": "axis"}}"#,
        )
        .unwrap();
    assert_eq!(user.pen(PenRole::Axis).line_type, LineType::DashDotDot);
    let drawn = drawing_set(
        &room(),
        &DrawingSetOptions {
            pens: Some(user),
            ..options(&room(), Some(1200.0))
        },
    )
    .unwrap();
    assert_eq!(
        outlines(&drawn),
        vec![1.0; 6],
        "the office's very thick pen"
    );
    for stroke in dashed_lines(&drawn) {
        assert!((stroke.width_mm - 0.35).abs() < 1e-12, "{stroke:?}");
        assert_eq!(stroke.dash_mm.len(), 6, "dash, dot, dot: {stroke:?}");
    }
    assert_eq!(layer(&drawn, "CUT"), Some((100, LinePattern::Continuous)));
    // What the office's file leaves out keeps the standard's pen.
    assert_eq!(
        layer(&drawn, "VISIBLE"),
        Some((25, LinePattern::Continuous))
    );
    let dash_dot_dot = drawn.cad()[0]
        .model
        .iter()
        .filter(|entity| {
            matches!(entity, SheetEntity::Polyline { pen, .. } if pen.pattern == Some(LinePattern::DashDotDot))
        })
        .count();
    assert_eq!(dash_dot_dot, 2, "the section lines of the plan's DXF");
}

#[test]
fn the_default_plan_cut_is_measured_from_the_floor_not_from_the_footings() {
    // The room on four footings reaching 1312 mm below the slab.
    let mut house = room()
        .into_iter()
        .map(|mut solid| {
            for triangle in &mut solid.triangles {
                for point in triangle {
                    point[2] += 1312.0;
                }
            }
            solid
        })
        .collect::<Vec<_>>();
    for (x, y) in [(0.0, 0.0), (5400.0, 0.0), (0.0, 2400.0), (5400.0, 2400.0)] {
        house.push(cuboid(
            "footing",
            [x, y, 0.0],
            [x + 600.0, y + 600.0, 1312.0],
        ));
    }
    // Slab top at 1512: the cut is 1.2 m above it, through the walls only.
    assert_eq!(default_plan_cut_z(&house, 1200.0), Some(2712.0));
    // A height set in the sheet settings moves the cut with it.
    assert_eq!(default_plan_cut_z(&house, 900.0), Some(2412.0));
    // A model with no floor below head height is cut through its middle.
    let table = [cuboid("top", [0.0; 3], [1600.0, 800.0, 40.0])];
    assert_eq!(default_plan_cut_z(&table, 1200.0), Some(20.0));
}

/// The room with a second storey on its 200 mm ceiling slab and a flat
/// roof slab: two storeys, the roof deck is none.
fn two_storeys() -> Vec<DrawingSolid> {
    let mut house = room();
    for (name, z) in [("ceiling", 2700.0), ("roof", 5400.0)] {
        house.push(cuboid(name, [0.0, 0.0, z], [6000.0, 3000.0, z + 200.0]));
    }
    for wall in room().into_iter().skip(1) {
        let mut upper = wall;
        upper.name.push_str(" upper");
        for corner in upper.triangles.iter_mut().flatten() {
            corner[2] += 2700.0;
        }
        house.push(upper);
    }
    house
}

#[test]
fn each_storey_has_a_plan_sheet_of_its_own_with_its_annotations() {
    use ketchup_model::annotation::AnnotationMark;
    let house = two_storeys();
    assert_eq!(
        storeys(&house, 1200.0),
        [
            Storey {
                floor_mm: Some(200.0),
                cut_mm: 1400.0
            },
            Storey {
                floor_mm: Some(2900.0),
                cut_mm: 4100.0
            },
        ]
    );
    let dimension = |name: &str, z: f64| Annotation {
        name: name.to_owned(),
        tags: std::collections::BTreeSet::new(),
        mark: AnnotationMark::Dimension {
            from_mm: [0.0, -500.0, z],
            to_mm: [6000.0, -500.0, z],
            offset_mm: -500.0,
            height_mm: 2.5,
            across: None,
            anchors: None,
        },
    };
    let mut options = options(&house, None);
    options.annotations = vec![dimension("ground", 0.0), dimension("upper", 2900.0)].into();
    options
        .title_block
        .insert(TitleField::Drawing, "Rodinný dom".to_owned());
    let set = drawing_set(&house, &options).unwrap();
    assert_eq!(
        set.sheets
            .iter()
            .map(|sheet| (sheet.kind, sheet.number))
            .collect::<Vec<_>>(),
        [
            (SheetKind::Plan { storey: 0 }, 1),
            (SheetKind::Plan { storey: 1 }, 2),
            (SheetKind::Sections, 3),
            (SheetKind::Elevations, 4),
        ]
    );
    let cuts = set.sheets[..2]
        .iter()
        .map(|sheet| sheet.views[0].cut_at_mm)
        .collect::<Vec<_>>();
    assert_eq!(cuts, [Some(1400.0), Some(4100.0)]);
    // Each plan draws the dimension of its own storey only.
    for sheet in &set.sheets[..2] {
        assert_eq!(sheet.annotations.dimensions, 1, "sheet {}", sheet.number);
    }
    assert_eq!(set.annotations().dimensions, 2);
    for sheet in &set.sheets {
        let texts = texts(&sheet.page);
        let title = format!("Rodinný dom – {}", sheet.title);
        let number = format!("{} / 4", sheet.number);
        assert!(texts.contains(&title.as_str()), "{texts:?}");
        assert!(texts.contains(&number.as_str()), "{texts:?}");
    }
    // WP-1.4: each plan marks its floor against ±0,000 inside its walls.
    let floor_levels = set.sheets[..2]
        .iter()
        .map(|sheet| sheet.views[0].floor_level.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(floor_levels, [Some("±0.000"), Some("+2.700")]);
    assert!(texts(&set.sheets[1].page).contains(&"+2.700"));

    // Review 2026-10-24 MF-29: plans given by their cuts alone have no
    // floor, and each drew the annotations of every storey.
    options.plans = plans(
        [1400.0, 4100.0]
            .map(|cut_mm| Storey {
                floor_mm: None,
                cut_mm,
            })
            .to_vec(),
    );
    let set = drawing_set(&house, &options).unwrap();
    for sheet in &set.sheets[..2] {
        assert_eq!(sheet.annotations.dimensions, 1, "sheet {}", sheet.number);
    }
    assert_eq!(set.annotations().dimensions, 2);
}

#[test]
fn every_sheet_is_a_dxf_of_its_visible_lines_with_its_title_block() {
    let set = room_set(Some(1200.0));
    let files = set.dxf().unwrap();
    assert_eq!(files.len(), 3);
    let drawings = set.cad();
    for ((sheet, dxf), drawing) in set.sheets.iter().zip(&files).zip(&drawings) {
        let dxf = String::from_utf8(dxf.clone()).unwrap();
        assert!(
            dxf.contains("$ACADVER\r\n  1\r\nAC1027\r\n"),
            "AutoCAD 2013"
        );
        assert!(
            dxf.contains(&format!("\r\n{} / 3\r\n", sheet.number)),
            "{dxf}"
        );
        assert!(dxf.contains(&format!("\r\n{}\r\n", sheet.title)));
        let on = |layer: &str| {
            drawing
                .model
                .iter()
                .filter(|entity| {
                    matches!(entity, ketchup_dwg::sheet::SheetEntity::Polyline { layer: on, .. } if on == layer)
                })
                .count()
        };
        assert!(
            on(crate::sheet_cad::VISIBLE) > 0,
            "the edges, sheet {}",
            sheet.number
        );
        // No face is painted: a fill is the outline of a cut, or an
        // arrowhead of a section mark, a few millimetres long; a view's title
        // and its graphic scale stay on paper.
        let titles = sheet
            .placed
            .iter()
            .flat_map(|placed| &placed.marks)
            .filter(|(role, _)| *role == MarkRole::Title)
            .flat_map(|(_, range)| range.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let painted = |loops: &Vec<Vec<[f64; 2]>>| {
            let points = loops.iter().flatten().collect::<Vec<_>>();
            points.iter().any(|a| {
                points
                    .iter()
                    .any(|b| (a[0] - b[0]).hypot(a[1] - b[1]) > 3.0)
            })
        };
        assert!(
            sheet.lines.marks.iter().enumerate().all(|(index, mark)| {
                titles.contains(&index)
                    || !matches!(mark, Mark::Fill { outline: None, loops, .. } if painted(loops))
            }),
            "sheet {}",
            sheet.number
        );
        if sheet.kind == (SheetKind::Plan { storey: 0 }) {
            assert_eq!(
                on(crate::sheet_cad::CUT),
                4,
                "the four walls the plan cuts, outlined"
            );
        }
    }
}

/// A box behind a wall is hidden in the front elevation's lines; the part
/// of a taller box above the wall shows.
#[test]
fn the_lines_of_a_view_leave_out_what_nearer_faces_hide() {
    let wall = cuboid("wall", [0.0, 0.0, 0.0], [4000.0, 200.0, 2500.0]);
    let hidden = cuboid("hidden", [500.0, 1000.0, 0.0], [1500.0, 2000.0, 1000.0]);
    let taller = cuboid("taller", [2000.0, 1000.0, 0.0], [3000.0, 2000.0, 3000.0]);
    let solids = vec![wall, hidden, taller];
    let edges = solids.iter().map(solid_edges).collect::<Vec<_>>();
    let (min, max) = bounds(&solids).unwrap();
    let (view, front) = view_frames(min, max, 1200.0, false)[3];
    assert_eq!(view, ProjectView::Front);
    let drawn = draw_view(view, front, &solids, &edges);
    let painted_inside = drawn.items.iter().any(|item| {
        matches!(item, Item::Edge([a, b]) if a[0] > 500.0 - 1.0 && b[0] < 1500.0 + 1.0 && a[1] < 1000.0 + 1.0 && b[1] < 1000.0 + 1.0)
    });
    assert!(
        painted_inside,
        "the PDF paints the hidden box's edges, then the wall over them"
    );
    let lines = visible::visible_lines(&drawn, &std::sync::atomic::AtomicBool::new(false));
    let on = |value: f64, wanted: f64| (value - wanted).abs() < 1e-6;
    for line in &lines {
        let [a, b] = [line.points[0], line.points[1]];
        let wall_outline = (on(a[0], 0.0) && on(b[0], 0.0))
            || (on(a[0], 4000.0) && on(b[0], 4000.0))
            || (on(a[1], 0.0) && on(b[1], 0.0))
            || (on(a[1], 2500.0) && on(b[1], 2500.0));
        let above_the_wall = a[1] >= 2500.0 - 1e-6 && b[1] >= 2500.0 - 1e-6;
        assert!(
            wall_outline || above_the_wall,
            "{line:?} is hidden behind the wall"
        );
    }
    // The taller box shows its sides above the wall and its top.
    for x in [2000.0, 3000.0] {
        assert!(
            lines.iter().any(|line| on(line.points[0][0], x)
                && on(line.points[1][0], x)
                && on(line.points[0][1].min(line.points[1][1]), 2500.0)
                && on(line.points[0][1].max(line.points[1][1]), 3000.0)),
            "the side at x = {x} from 2500 to 3000: {lines:?}"
        );
    }
    assert!(
        lines
            .iter()
            .any(|line| on(line.points[0][1], 3000.0) && on(line.points[1][1], 3000.0))
    );
    // The bottom edge of the wall, split by depth slabs, is one line again.
    assert_eq!(
        lines
            .iter()
            .filter(|line| on(line.points[0][1], 0.0) && on(line.points[1][1], 0.0))
            .count(),
        1,
        "{lines:?}"
    );
}

/// A cancelled set stops removing hidden lines instead of finishing every
/// view, and is answered as cancelled, not drawn (review 2026-11-02 MCP-121).
#[test]
fn a_cancelled_set_stops_removing_hidden_lines() {
    use std::sync::atomic::AtomicBool;
    let solids = vec![
        cuboid("wall", [0.0, 0.0, 0.0], [4000.0, 200.0, 2500.0]),
        cuboid("box", [500.0, 1000.0, 0.0], [1500.0, 2000.0, 1000.0]),
    ];
    let edges = solids.iter().map(solid_edges).collect::<Vec<_>>();
    let (min, max) = bounds(&solids).unwrap();
    let (view, front) = view_frames(min, max, 1200.0, false)[3];
    let drawn = draw_view(view, front, &solids, &edges);
    assert!(!visible::visible_lines(&drawn, &AtomicBool::new(false)).is_empty());
    assert!(visible::visible_lines(&drawn, &AtomicBool::new(true)).is_empty());
    assert!(matches!(
        drawing_set_until(
            &solids,
            &options(&solids, Some(1200.0)),
            &AtomicBool::new(true)
        ),
        Err(ProjectDrawingError::Cancelled)
    ));
    assert!(
        drawing_set_until(
            &solids,
            &options(&solids, Some(1200.0)),
            &AtomicBool::new(false)
        )
        .is_ok()
    );
}

#[test]
fn every_sheet_is_drawn_at_the_scale_of_the_set_on_the_smallest_format_that_holds_it() {
    // A 24 m long hall: at 1:50 its plan needs an A2, its two sections side
    // by side an A1 and its elevations, two of 524 mm in a row, an A0.
    let hall = [
        cuboid("floor", [0.0, 0.0, 0.0], [24_000.0, 3000.0, 200.0]),
        cuboid("south", [0.0, 0.0, 200.0], [24_000.0, 150.0, 2700.0]),
    ];
    let set = drawing_set(&hall, &options(&hall, Some(1200.0))).unwrap();
    assert_eq!(set.scale, 50);
    let formats = set
        .sheets
        .iter()
        .map(|sheet| (sheet.kind, sheet.format))
        .collect::<Vec<_>>();
    assert_eq!(
        formats,
        [
            (SheetKind::Plan { storey: 0 }, SheetFormat::A2),
            (SheetKind::Sections, SheetFormat::A1),
            (SheetKind::Elevations, SheetFormat::A0),
        ]
    );
    // Allowed 1:100, the sections fit an A3 only at 1:100, so the whole
    // set is drawn at 1:100 and the elevations shrink to an A1.
    let mut coarser = options(&hall, Some(1200.0));
    coarser.coarsest_scale = Some(100);
    let coarser = drawing_set(&hall, &coarser).unwrap();
    assert_eq!(coarser.scale, 100);
    assert_eq!(
        coarser
            .sheets
            .iter()
            .map(|sheet| sheet.format)
            .collect::<Vec<_>>(),
        [SheetFormat::A3, SheetFormat::A3, SheetFormat::A1]
    );
}

#[test]
fn a_plan_cut_above_everything_shows_the_roofless_room_from_above() {
    let set = room_set(Some(5000.0));
    let plan = summary(&set, ProjectView::Plan);
    assert_eq!(plan.cut_solids, 0);
    assert_eq!(plan.extent_mm, [6000.0, 3000.0]);
    let edges = set.sheets[0]
        .page
        .marks
        .iter()
        .filter(|mark| matches!(mark, Mark::Line { stroke, .. } if stroke.color == EDGE_COLOR))
        .count();
    assert!(edges > 0, "the walls are drawn from above");
}

#[test]
fn cut_loops_close_around_each_wall() {
    let frame = ViewFrame {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        depth: [0.0, 0.0, -1.0],
        cut: Some(-1200.0),
    };
    let loops = cut_loops(&frame, &room()[1]);
    assert_eq!(loops.len(), 1);
    let area = polygon_area(&loops[0][..loops[0].len() - 1]).abs();
    assert!((area - 6000.0 * 150.0).abs() < 1.0, "{area}");
}

/// The plan sheet of the room on A3 at 1:50, worked out by hand. The frame
/// starts 20 mm from the left and 10 mm from the top and every view is
/// padded by 22 mm, half of it above; a plan by 14 mm more for its two chains a
/// side, the corners and the overall size. So the plan's 6000 mm run from x = 56
/// to 56 + 6000/50 = 176 and its 3000 mm from y = 35 to 35 + 60 = 95; the overall
/// width lies 14 mm below, the height 14 mm to the left. A section's width line
/// lies 8 mm below it, its height line 8 mm to its left. On the sections sheet the
/// cross section starts after the longitudinal one, 20 + 120 + 44 + 22 =
/// 206, and is 3000/50 = 60 wide and 2700/50 = 54 high.
#[test]
fn dimension_lines_and_the_title_block_sit_where_the_scale_puts_them() {
    let set = room_set(Some(1200.0));
    let ticks = |page: &Page| {
        page.marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { points, stroke, .. } if stroke.width_mm == 0.35 => Some([
                    f64::midpoint(points[0][0], points[1][0]),
                    f64::midpoint(points[0][1], points[1][1]),
                ]),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let text_at = |page: &Page, text: &str, at: [f64; 2]| {
        page.marks.iter().any(|mark| {
            matches!(mark, Mark::Text { text: t, at: a, .. }
                if t == text && (a[0] - at[0]).abs() < 1e-9 && (a[1] - at[1]).abs() < 1e-9)
        })
    };
    let plan = &set.sheets[0].page;
    let sections = &set.sheets[1].page;
    for (page, wanted) in [
        (
            plan,
            [[56.0, 109.0], [176.0, 109.0], [42.0, 95.0], [42.0, 35.0]],
        ),
        (
            sections,
            [[206.0, 83.0], [266.0, 83.0], [198.0, 75.0], [198.0, 21.0]],
        ),
    ] {
        let ticks = ticks(page);
        for tick in wanted {
            assert!(
                ticks
                    .iter()
                    .any(|t| (t[0] - tick[0]).abs() < 1e-9 && (t[1] - tick[1]).abs() < 1e-9),
                "no tick at {tick:?} in {ticks:?}"
            );
        }
    }
    // Each value sits over the middle of its line, 1 mm clear of it.
    assert!(text_at(plan, "6000", [116.0, 108.0]));
    assert!(text_at(plan, "3000", [41.0, 65.0]));
    assert!(text_at(sections, "3000", [236.0, 82.0]));
    assert!(text_at(sections, "2700", [197.0, 48.0]));
    // The scale and the sheet number in their cells of the 135 × 49 title
    // block in the lower right corner of the 420 × 297 sheet, its last row 8 mm high.
    assert!(plan.marks.contains(&Mark::Line {
        points: vec![
            [322.0, 279.0],
            [344.0, 279.0],
            [344.0, 287.0],
            [322.0, 287.0]
        ],
        closed: true,
        stroke: Stroke::solid(0.25),
    }));
    assert!(plan.marks.iter().any(|mark| matches!(mark,
        Mark::Text { text, at, .. } if text == "1:50" && (at[0] - 323.5).abs() < 1e-9)));
    assert!(plan.marks.iter().any(|mark| matches!(mark,
        Mark::Text { text, at, .. } if text == "1 / 3" && (at[0] - 359.5).abs() < 1e-9)));
}

#[test]
fn nothing_visible_is_an_error() {
    assert_eq!(
        drawing_set(&[], &options(&[], Some(0.0))),
        Err(ProjectDrawingError::Empty)
    );
    assert_eq!(
        drawing_set(&room(), &DrawingSetOptions::default()),
        Err(ProjectDrawingError::Empty),
        "no plan asked for"
    );
}

/// Eight points 5 m apart on the south side of a 35 m square: a number at
/// each, a chain of dimensions below them and the square's outline.
fn anchor_plan() -> Vec<Annotation> {
    use ketchup_model::annotation::AnnotationMark;
    let point = |index: u32| [f64::from(index) * 5000.0, 0.0, 0.0];
    let annotation = |name: String, mark| Annotation {
        name,
        tags: std::collections::BTreeSet::new(),
        mark,
    };
    let mut plan = (0..8)
        .map(|index| {
            annotation(
                format!("S-{:02}", index + 1),
                AnnotationMark::Text {
                    at_mm: point(index),
                    text: format!("S-{:02}", index + 1),
                    height_mm: 3.5,
                },
            )
        })
        .collect::<Vec<_>>();
    plan.extend((0..7).map(|index| {
        annotation(
            format!("d{index}"),
            AnnotationMark::Dimension {
                from_mm: point(index),
                to_mm: point(index + 1),
                offset_mm: -1500.0,
                height_mm: 2.5,
                across: None,
                anchors: None,
            },
        )
    }));
    plan.push(annotation(
        "outline".to_owned(),
        AnnotationMark::Line {
            points_mm: vec![
                [0.0, 0.0, 0.0],
                [35_000.0, 0.0, 0.0],
                [35_000.0, 35_000.0, 0.0],
                [0.0, 35_000.0, 0.0],
            ],
            closed: true,
        },
    ));
    plan
}

fn text_at<'a>(page: &'a Page, wanted: &str) -> Vec<&'a [f64; 2]> {
    page.marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Text { text, at, .. } if text == wanted => Some(at),
            _ => None,
        })
        .collect()
}

#[test]
fn a_plan_of_its_own_draws_its_annotations_at_the_scale_it_is_given() {
    let marker = cuboid("marker", [-100.0, -100.0, 5.0], [100.0, 100.0, 10.0]);
    let options = DrawingSetOptions {
        plan_only: true,
        scale: Some(250),
        annotations: anchor_plan().into(),
        ..options(std::slice::from_ref(&marker), None)
    };
    let set = drawing_set(std::slice::from_ref(&marker), &options).unwrap();
    assert_eq!(set.scale, 250);
    assert_eq!(set.sheets.len(), 1, "the plan alone");
    let sheet = &set.sheets[0];
    assert_eq!(
        sheet.views.iter().map(|view| view.view).collect::<Vec<_>>(),
        [ProjectView::Plan]
    );
    assert_eq!(
        sheet.annotations,
        AnnotationCounts {
            texts: 8,
            dimensions: 7,
            lines: 1,
            ..AnnotationCounts::default()
        }
    );
    // Every number at its point: 5 m apart is 20 mm at 1:250.
    let numbers = (1..=8)
        .map(|index| {
            let found = text_at(&sheet.page, &format!("S-{index:02}"));
            assert_eq!(found.len(), 1, "S-{index:02}");
            *found[0]
        })
        .collect::<Vec<_>>();
    for pair in numbers.windows(2) {
        assert!((pair[1][0] - pair[0][0] - 20.0).abs() < 1e-9, "{pair:?}");
        assert!((pair[1][1] - pair[0][1]).abs() < 1e-9, "{pair:?}");
    }
    // Seven measured values, each centred between its two points and below them.
    let values = text_at(&sheet.page, "5000");
    assert_eq!(values.len(), 7, "{values:?}");
    for (value, pair) in values.iter().zip(numbers.windows(2)) {
        assert!((value[0] - f64::midpoint(pair[0][0], pair[1][0])).abs() < 1e-9);
        assert!(value[1] > pair[0][1], "below the points on the sheet");
    }
    // The overall dimensions measure the marker on each side, not the annotations.
    assert_eq!(text_at(&sheet.page, "200").len(), 4);
    assert!(text_at(&sheet.page, "35000").is_empty());
    // The DXF carries the same annotations.
    assert_eq!(text_at(&sheet.lines, "5000").len(), 7);

    let annotations_alone = DrawingSetOptions {
        plans: plans(vec![Storey {
            floor_mm: None,
            cut_mm: 0.0,
        }]),
        ..options.clone()
    };
    let alone = drawing_set(&[], &annotations_alone).unwrap();
    assert_eq!(alone.sheets[0].annotations, sheet.annotations);
    assert_eq!(text_at(&alone.sheets[0].page, "5000").len(), 7);

    let too_fine = DrawingSetOptions {
        scale: Some(10),
        ..options
    };
    assert_eq!(
        drawing_set(&[marker], &too_fine),
        Err(ProjectDrawingError::DoesNotFit {
            scale: 10,
            format: None
        })
    );
}

/// Permit roadmap WP-1.3: a plan dimensions each side with its chains, nearest it the
/// openings, then the walls: the corners, the walls meeting the facade from inside and
/// its offsets; outermost the overall size. A chain no finer than the next one out is
/// not drawn, and each adds up to the overall size.
#[test]
fn a_plan_dimensions_its_sides_with_chains_that_add_up_to_the_overall_size() {
    // The 6 × 3 m room, its south wall parted by a 1.2 m window from 1.2 m, a
    // partition from 3 m, its east wall stepped out 500 mm along the north 1.5 m.
    let mut house = room();
    house.retain(|solid| solid.name != "south" && solid.name != "east");
    house.extend([
        cuboid("south-a", [0.0, 0.0, 200.0], [1200.0, 150.0, 2700.0]),
        cuboid("south-b", [2400.0, 0.0, 200.0], [6000.0, 150.0, 2700.0]),
        cuboid("w1/glass", [1200.0, 40.0, 900.0], [2400.0, 110.0, 2300.0]),
        cuboid(
            "partition",
            [3000.0, 150.0, 200.0],
            [3100.0, 2850.0, 2700.0],
        ),
        cuboid("east", [5850.0, 150.0, 200.0], [6000.0, 1500.0, 2700.0]),
        cuboid("bay", [6000.0, 1500.0, 200.0], [6500.0, 3000.0, 2700.0]),
    ]);
    let mut options = options(&house, Some(1200.0));
    options.openings.openings = vec![DrawingOpening {
        mark: "W1".to_owned(),
        designation: "window".to_owned(),
        parts: vec!["w1/glass".to_owned()],
    }];
    let set = drawing_set(&house, &options).unwrap();
    let chains = |side: PlanSide| {
        summary(&set, ProjectView::Plan)
            .dimension_chains
            .iter()
            .find(|chains| chains.side == side)
            .map(|chains| chains.chains.clone())
            .unwrap()
    };
    // South: the window's jambs; the west wall, the partition, the east wall and
    // the bay; the overall size.
    assert_eq!(
        chains(PlanSide::Bottom),
        [
            vec![
                0.0, 150.0, 1200.0, 2400.0, 3000.0, 3100.0, 5850.0, 6000.0, 6500.0
            ],
            vec![0.0, 150.0, 3000.0, 3100.0, 5850.0, 6000.0, 6500.0],
            vec![0.0, 6500.0],
        ]
    );
    // East: the south wall, the bay's offset, the north wall. North: the window
    // stands behind the south wall, so its chain is the walls'.
    assert_eq!(
        chains(PlanSide::Right),
        [vec![0.0, 150.0, 1500.0, 2850.0, 3000.0], vec![0.0, 3000.0]]
    );
    assert_eq!(
        chains(PlanSide::Top),
        [
            vec![0.0, 150.0, 3000.0, 3100.0, 6000.0, 6500.0],
            vec![0.0, 6500.0]
        ]
    );
    assert_eq!(
        chains(PlanSide::Left),
        [vec![0.0, 150.0, 2850.0, 3000.0], vec![0.0, 3000.0]]
    );
    // Inside, the west room's width and depth; the east room is 2750 wide
    // beside the east wall and 2900 where the bay steps out.
    let rooms = &summary(&set, ProjectView::Plan).room_dimensions;
    let lengths = |along: usize| {
        let mut lengths = rooms
            .iter()
            .filter(|room| room.to[along] != room.from[along])
            .map(|room| room.length().round())
            .collect::<Vec<_>>();
        lengths.sort_by(f64::total_cmp);
        lengths
    };
    assert_eq!(lengths(0), [2750.0, 2850.0, 2900.0], "{rooms:?}");
    assert_eq!(lengths(1), [2700.0, 2700.0], "{rooms:?}");
    // On paper each piece of the south chains, the overall size of both sides
    // and the rooms' dimensions.
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    let count = |wanted: &str| plan.page.texts().filter(|text| *text == wanted).count();
    for (wanted, times) in [
        ("1050", 1),
        ("1200", 1),
        ("600", 1),
        ("2750", 3),
        ("2900", 2),
        ("6500", 2),
    ] {
        assert_eq!(count(wanted), times, "{wanted}: {:?}", texts(&plan.page));
    }
}

/// Capability review 2026-12-13 (run 1633): the house of the chains above
/// turned 30° on its site measures the same rooms, along its walls, and its
/// plan names no room it could not measure (the rooms were read along the
/// sheet alone, and a turned house lost them unsaid).
#[test]
fn a_turned_house_measures_the_same_rooms_along_its_walls() {
    let mut house = room();
    house.retain(|solid| solid.name != "south" && solid.name != "east");
    house.extend([
        cuboid("south-a", [0.0, 0.0, 200.0], [1200.0, 150.0, 2700.0]),
        cuboid("south-b", [2400.0, 0.0, 200.0], [6000.0, 150.0, 2700.0]),
        cuboid("w1/glass", [1200.0, 40.0, 900.0], [2400.0, 110.0, 2300.0]),
        cuboid(
            "partition",
            [3000.0, 150.0, 200.0],
            [3100.0, 2850.0, 2700.0],
        ),
        cuboid("east", [5850.0, 150.0, 200.0], [6000.0, 1500.0, 2700.0]),
        cuboid("bay", [6000.0, 1500.0, 200.0], [6500.0, 3000.0, 2700.0]),
    ]);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let turned = house
        .iter()
        .cloned()
        .map(|mut solid| {
            for triangle in &mut solid.triangles {
                for [x, y, _] in triangle {
                    [*x, *y] = [*x * cos - *y * sin, *x * sin + *y * cos];
                }
            }
            solid
        })
        .collect::<Vec<_>>();
    let lengths = |solids: &[DrawingSolid]| {
        let mut options = options(solids, Some(1200.0));
        options.openings.openings = vec![DrawingOpening {
            mark: "W1".to_owned(),
            designation: "window".to_owned(),
            parts: vec!["w1/glass".to_owned()],
        }];
        let set = drawing_set(solids, &options).unwrap();
        let plan = summary(&set, ProjectView::Plan);
        assert!(plan.rooms_not_dimensioned.is_empty(), "{plan:?}");
        let mut lengths = plan
            .room_dimensions
            .iter()
            .map(|room| room.length().round())
            .collect::<Vec<_>>();
        lengths.sort_by(f64::total_cmp);
        lengths
    };
    assert_eq!(lengths(&house), [2700.0, 2700.0, 2750.0, 2850.0, 2900.0]);
    assert_eq!(lengths(&turned), lengths(&house));
}

/// Permit roadmap WP-1.5: each storey's plan measures the rooms named on it in
/// the spaces its walls close and labels them; their areas add up to the floor
/// the walls close, and a space no room names is listed with its area.
#[test]
fn each_plan_labels_the_rooms_of_its_storey_with_their_areas() {
    let mut house = two_storeys();
    house.push(cuboid(
        "partition",
        [3000.0, 150.0, 200.0],
        [3100.0, 2850.0, 2700.0],
    ));
    let room = |at_mm: [i32; 3], number: &str, name: &str| Room {
        at_mm,
        number: number.to_owned(),
        name: name.to_owned(),
        floor_finish: "dlažba".to_owned(),
        clear_height_mm: Some(2500),
        ..Room::default()
    };
    let mut options = options(&house, None);
    options.decimal_separator = ketchup_model::annotation::DecimalMark::Comma;
    options.rooms = vec![
        room([1000, 1000, 300], "1.01", "Obývačka"),
        room([4000, 1000, 300], "1.02", "Kuchyňa"),
        room([1000, 1000, 3000], "2.01", "Spálňa"),
    ];
    let set = drawing_set(&house, &options).unwrap();
    let plan = |storey: usize| {
        let sheet = sheet_of(&set, SheetKind::Plan { storey });
        (&sheet.views[0], sheet)
    };
    let (ground, sheet) = plan(0);
    let measured = ground
        .rooms
        .iter()
        .map(|room| (room.number.as_str(), room.area_m2, room.perimeter_m))
        .collect::<Vec<_>>();
    // 2850 × 2700 and 2750 × 2700 to the wall faces.
    assert_eq!(
        measured,
        [("1.01", 7.7, 11.1), ("1.02", 7.43, 10.9)],
        "{ground:?}"
    );
    assert!(ground.rooms_not_measured.is_empty() && ground.unnamed_spaces.is_empty());
    let written = texts(&sheet.page);
    for wanted in ["1.01", "Obývačka", "7,70 m²", "1.02", "Kuchyňa", "7,43 m²"] {
        assert!(written.contains(&wanted), "{wanted}: {written:?}");
    }
    assert!(!written.contains(&"2.01"), "{written:?}");
    // Upstairs the partition is not built: the bedroom takes the whole floor.
    let (upper, sheet) = plan(1);
    assert_eq!(upper.rooms.len(), 1);
    assert_eq!(
        (upper.rooms[0].number.as_str(), upper.rooms[0].area_m2),
        ("2.01", 15.39)
    );
    assert!(texts(&sheet.page).contains(&"15,39 m²"));
    // Without the kitchen named, its space is listed with its area.
    options.rooms.remove(1);
    let set = drawing_set(&house, &options).unwrap();
    let ground = &sheet_of(&set, SheetKind::Plan { storey: 0 }).views[0];
    assert_eq!(ground.unnamed_spaces.len(), 1, "{ground:?}");
    assert_eq!(ground.unnamed_spaces[0].area_m2, 7.43);
}

/// Permit roadmap WP-1.5: the last sheet tables the rooms of every plan, each
/// storey's area under its rooms and the usable floor area under them all,
/// which is the floor the walls close: the rooms' areas sum to it within a
/// hundredth only when every space is a named, measured room, and a space no
/// room names or a room not measured is a row of the table, never a silently
/// smaller total.
#[test]
fn the_last_sheet_tables_the_rooms_with_each_storeys_area_and_the_usable_floor_area() {
    let mut house = two_storeys();
    house.push(cuboid(
        "partition",
        [3000.0, 150.0, 200.0],
        [3100.0, 2850.0, 2700.0],
    ));
    let room = |at_mm: [i32; 3], number: &str, name: &str| Room {
        at_mm,
        number: number.to_owned(),
        name: name.to_owned(),
        floor_finish: "dlažba".to_owned(),
        clear_height_mm: Some(2500),
        ..Room::default()
    };
    let mut options = options(&house, None);
    options.decimal_separator = ketchup_model::annotation::DecimalMark::Comma;
    options.room_table.storey_sum = "Spolu".to_owned();
    options.room_table.total = "Úžitková plocha".to_owned();
    options.rooms = vec![
        room([1000, 1000, 300], "1.01", "Obývačka"),
        room([4000, 1000, 300], "1.02", "Kuchyňa"),
        room([1000, 1000, 3000], "2.01", "Spálňa"),
    ];
    let set = drawing_set(&house, &options).unwrap();
    let last = set.sheets.last().unwrap();
    assert_eq!(
        (last.kind, last.number),
        (SheetKind::Rooms, set.sheets.len())
    );
    assert_eq!(
        set.rooms
            .storeys
            .iter()
            .map(|storey| (storey.rooms.len(), storey.area_m2))
            .collect::<Vec<_>>(),
        [(2, 15.13), (1, 15.39)]
    );
    assert!((set.rooms.area_m2 - 30.52).abs() < 1e-9, "{:?}", set.rooms);
    // The floor the walls close: 2850 × 2700 + 2750 × 2700 + 5700 × 2700.
    assert!(
        (set.rooms.usable_area_m2 - 30.51).abs() < 1e-9,
        "{:?}",
        set.rooms
    );
    assert!(set.rooms.is_complete(), "{:?}", set.rooms);
    assert!(
        (set.rooms.rooms_area_m2 - set.rooms.usable_area_m2).abs() <= 0.01 + 1e-9,
        "{:?}",
        set.rooms
    );
    let written = texts(&last.page);
    for wanted in [
        "Obývačka",
        "7,70 m²",
        "Kuchyňa",
        "7,43 m²",
        "15,13 m²",
        "Spálňa",
        "15,39 m²",
        "Úžitková plocha",
        "30,52 m²",
        "2,50 m",
        "11,10 m",
    ] {
        assert!(written.contains(&wanted), "{wanted}: {written:?}");
    }
    assert!(
        written.iter().any(|text| text.starts_with("Spolu ")),
        "{written:?}"
    );
    // The kitchen unnamed, or its point in the partition: the usable floor
    // area is still the floor the walls close, the named rooms fall short of
    // it, and the sheet writes the space and the room it could not measure.
    let kitchen = options.rooms.remove(1);
    let unnamed = drawing_set(&house, &options).unwrap();
    assert!(!unnamed.rooms.is_complete());
    assert!(
        (unnamed.rooms.usable_area_m2 - 30.51).abs() < 1e-9,
        "{:?}",
        unnamed.rooms
    );
    assert!(
        (unnamed.rooms.area_m2 - 30.52).abs() < 1e-9,
        "{:?}",
        unnamed.rooms
    );
    assert!(
        (unnamed.rooms.rooms_area_m2 - 23.09).abs() < 1e-9,
        "{:?}",
        unnamed.rooms
    );
    let written = texts(&unnamed.sheets.last().unwrap().page);
    for wanted in ["Unnamed space", "7,43 m²", "30,52 m²"] {
        assert!(written.contains(&wanted), "{wanted}: {written:?}");
    }
    options.rooms.insert(
        1,
        Room {
            at_mm: [3050, 1000, 300],
            ..kitchen
        },
    );
    let in_wall = drawing_set(&house, &options).unwrap();
    assert_eq!(
        in_wall.rooms.storeys[0].rooms_not_measured,
        [NotMeasured::InWall {
            number: "1.02".to_owned()
        }]
    );
    assert!(
        (in_wall.rooms.usable_area_m2 - 30.51).abs() < 1e-9,
        "{:?}",
        in_wall.rooms
    );
    let written = texts(&in_wall.sheets.last().unwrap().page);
    for wanted in ["1.02", "Not measured", "Unnamed space", "7,43 m²"] {
        assert!(written.contains(&wanted), "{wanted}: {written:?}");
    }
    options.rooms[1].at_mm = [4000, 1000, 300];
    // No room named upstairs: its floor is still in the usable floor area,
    // as a space the sheet writes unnamed.
    let bedroom = options.rooms.remove(2);
    let upstairs = drawing_set(&house, &options).unwrap();
    assert_eq!(upstairs.rooms.storeys.len(), 2, "{:?}", upstairs.rooms);
    assert!(upstairs.rooms.storeys[1].rooms.is_empty());
    assert_eq!(upstairs.rooms.storeys[1].unnamed_spaces.len(), 1);
    assert!(!upstairs.rooms.is_complete());
    assert!(
        (upstairs.rooms.usable_area_m2 - 30.51).abs() < 1e-9,
        "{:?}",
        upstairs.rooms
    );
    assert!((upstairs.rooms.rooms_area_m2 - 15.13).abs() < 1e-9);
    let written = texts(&upstairs.sheets.last().unwrap().page);
    for wanted in ["Unnamed space", "15,39 m²", "30,52 m²"] {
        assert!(written.contains(&wanted), "{wanted}: {written:?}");
    }
    options.rooms.push(bedroom);
    // Without rooms, or for the plans alone, there is no such sheet.
    options.plan_only = true;
    let plans = drawing_set(&house, &options).unwrap();
    assert!(
        plans
            .sheets
            .iter()
            .all(|sheet| sheet.kind != SheetKind::Rooms)
    );
    assert!(!plans.rooms.is_empty());
    options.plan_only = false;
    options.rooms.clear();
    let bare = drawing_set(&house, &options).unwrap();
    assert!(bare.rooms.is_empty());
    assert!(
        bare.sheets
            .iter()
            .all(|sheet| sheet.kind != SheetKind::Rooms)
    );
}

/// R9-C step 14: the plan marks every window and door it shows, and the
/// last sheet lists each mark with its designation and how many openings
/// carry it; each sheet's DXF carries the same marks and table.
#[test]
fn the_plan_marks_windows_and_doors_and_the_last_sheet_lists_them() {
    let mut house = room();
    // Two equal windows in the south wall, a door in the east wall.
    house.extend([
        cuboid("w1/glass", [1000.0, 40.0, 1100.0], [2200.0, 110.0, 2350.0]),
        cuboid("w2/glass", [3500.0, 40.0, 1100.0], [4700.0, 110.0, 2350.0]),
        cuboid(
            "entry/leaf",
            [5890.0, 1000.0, 200.0],
            [5960.0, 1900.0, 2300.0],
        ),
    ]);
    let opening = |mark: &str, designation: &str, part: &str| DrawingOpening {
        mark: mark.to_owned(),
        designation: designation.to_owned(),
        parts: vec![part.to_owned()],
    };
    let mut options = options(&house, Some(1200.0));
    options.openings = OpeningSchedule {
        openings: vec![
            opening("W1", "window 1200 x 1250", "w1/glass"),
            opening("D1", "door 900 x 2100", "entry/leaf"),
            opening("W1", "window 1200 x 1250", "w2/glass"),
            // Hidden: listed, but no plan shows it.
            opening("W2", "window 600 x 600", "attic/glass"),
        ],
        title: "Windows and doors".to_owned(),
        columns: ["Mark", "Designation", "Count"].map(str::to_owned),
        sill: "sill".to_owned(),
    };
    let set = drawing_set(&house, &options).unwrap();
    assert_eq!(
        set.sheets
            .iter()
            .map(|sheet| (sheet.kind, sheet.number))
            .collect::<Vec<_>>(),
        [
            (SheetKind::Plan { storey: 0 }, 1),
            (SheetKind::Sections, 2),
            (SheetKind::Elevations, 3),
            (SheetKind::Openings, 4),
        ]
    );

    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    assert_eq!(plan.openings, ["W1", "D1", "W1"]);
    for page in [&plan.page, &plan.lines] {
        assert_eq!(text_at(page, "W1").len(), 2);
        assert_eq!(text_at(page, "D1").len(), 1);
        assert!(text_at(page, "W2").is_empty());
    }
    // The door's mark stands in the middle of its leaf, right of the windows'.
    let [door] = text_at(&plan.page, "D1")[..] else {
        panic!("one door mark")
    };
    assert!(text_at(&plan.page, "W1").iter().all(|w| w[0] < door[0]));
    // WP-1.3: under each mark its width/height and, for the windows, the sill
    // above the floor (±0,000 at the floor's top, 200); the door has none.
    for page in [&plan.page, &plan.lines] {
        assert_eq!(text_at(page, "1200/1250").len(), 2);
        assert_eq!(text_at(page, "sill 900").len(), 2);
        assert_eq!(text_at(page, "900/2100").len(), 1);
        assert!(!page.texts().any(|text| text == "sill 0"));
    }
    let [size] = text_at(&plan.page, "900/2100")[..] else {
        panic!("one door size")
    };
    assert!((size[0] - door[0]).abs() < 0.01 && size[1] > door[1]);

    assert_eq!(
        options.openings.rows(),
        [
            ScheduleRow {
                mark: "W1".to_owned(),
                designation: "window 1200 x 1250".to_owned(),
                count: 2
            },
            ScheduleRow {
                mark: "D1".to_owned(),
                designation: "door 900 x 2100".to_owned(),
                count: 1
            },
            ScheduleRow {
                mark: "W2".to_owned(),
                designation: "window 600 x 600".to_owned(),
                count: 1
            },
        ]
    );
    let schedule = sheet_of(&set, SheetKind::Openings);
    let texts = texts(&schedule.page);
    for wanted in [
        "Mark",
        "Designation",
        "Count",
        "window 1200 x 1250",
        "door 900 x 2100",
        "window 600 x 600",
        "2",
        "4 / 4",
        "Windows and doors",
        "Room <A>",
    ] {
        assert!(texts.contains(&wanted), "{wanted}: {texts:?}");
    }
    assert_eq!(schedule.lines, schedule.page);
    let dxf = set.dxf().unwrap();
    assert_eq!(dxf.len(), 4);
    assert!(String::from_utf8_lossy(&dxf[3]).contains("window 1200 x 1250"));

    // The plans alone have no schedule.
    options.plan_only = true;
    let plans = drawing_set(&house, &options).unwrap();
    assert_eq!(plans.sheets.len(), 1);
    assert_eq!(plans.sheets[0].openings, ["W1", "D1", "W1"]);

    // With a drawing register the schedule is the last but one.
    options.plan_only = false;
    options.register = Some(DrawingRegister::default());
    let set = drawing_set(&house, &options).unwrap();
    assert_eq!(sheet_of(&set, SheetKind::Openings).number, 4);
    assert_eq!(sheet_of(&set, SheetKind::Register).number, 5);
    let schedule = sheet_of(&set, SheetKind::Openings);
    assert!(schedule.page.texts().any(|text| text == "4 / 5"));
}

/// Permit WP-1.9: the drawing register, the last sheet, lists every sheet of
/// the set, itself too: its number as the title block writes it, its title,
/// scale and format.
#[test]
fn the_drawing_register_lists_every_sheet_of_the_set() {
    let house = room();
    let mut options = options(&house, Some(1200.0));
    options.sheet_labels = vec![SheetLabel {
        number: "D.1".to_owned(),
        title: "Ground floor".to_owned(),
        view_titles: Vec::new(),
    }];
    options.register = Some(DrawingRegister {
        title: "Drawing register".to_owned(),
        columns: ["No.", "Drawing", "Scale", "Format"].map(str::to_owned),
    });
    let set = drawing_set(&house, &options).unwrap();
    assert_eq!(
        set.sheets
            .iter()
            .map(|sheet| (sheet.kind, sheet.number))
            .collect::<Vec<_>>(),
        [
            (SheetKind::Plan { storey: 0 }, 1),
            (SheetKind::Sections, 2),
            (SheetKind::Elevations, 3),
            (SheetKind::Register, 4),
        ]
    );
    let register = sheet_of(&set, SheetKind::Register);
    assert_eq!(register.title, "Drawing register");
    let texts = texts(&register.page);
    for wanted in [
        "No.",
        "Drawing",
        "D.1",
        "Ground floor",
        "1:50",
        "4 / 4",
        "Drawing register",
        "–",
    ] {
        assert!(texts.contains(&wanted), "{wanted}: {texts:?}");
    }
    for sheet in &set.sheets {
        assert!(
            texts.contains(&sheet.title.as_str()),
            "{}: {texts:?}",
            sheet.title
        );
        assert!(texts.contains(&sheet.format.name()), "{texts:?}");
    }
    // Sheets 2 and 3 are not named by the caller: their own numbers.
    assert!(texts.contains(&"2") && texts.contains(&"3"), "{texts:?}");
    assert_eq!(register.lines, register.page);
    assert_eq!(set.dxf().unwrap().len(), 4);

    // Without a register the set ends with the elevations.
    options.register = None;
    assert_eq!(drawing_set(&house, &options).unwrap().sheets.len(), 3);
}

/// R9-C step 15: a wall panel 2000 x 2500 framed in 60 x 140 timber,
/// a window 600 x 1200 between two of its studs, sheathed with OSB.
#[test]
fn a_shop_drawing_numbers_every_piece_and_dimensions_the_studs_and_the_opening() {
    let stud = |name: &str, x: f64, top: f64| cuboid(name, [x, 0.0, 60.0], [x + 60.0, 140.0, top]);
    let lying =
        |name: &str, x: [f64; 2], z: f64| cuboid(name, [x[0], 0.0, z], [x[1], 140.0, z + 60.0]);
    let panel = vec![
        lying("p/bottom plate", [0.0, 2000.0], 0.0),
        lying("p/top plate", [0.0, 2000.0], 2440.0),
        stud("p/stud 1", 0.0, 2440.0),
        stud("p/stud 2", 600.0, 2440.0),
        stud("p/stud 3", 1940.0, 2440.0),
        stud("p/king 1", 840.0, 2000.0),
        stud("p/king 2", 1500.0, 2000.0),
        lying("p/header", [840.0, 1560.0], 2000.0),
        lying("p/sill", [900.0, 1500.0], 740.0),
        cuboid("p/osb 1", [0.0, -15.0, 0.0], [900.0, 0.0, 2500.0]),
        cuboid("p/osb 2", [1500.0, -15.0, 0.0], [2000.0, 0.0, 2500.0]),
    ];
    let position = |material: &str, dimensions_mm: [f64; 3], solids: &[&str]| ShopPosition {
        material: material.to_owned(),
        dimensions_mm,
        solids: solids.iter().map(|name| format!("p/{name}")).collect(),
        count: solids.len(),
        mirror_of: None,
    };
    let mut options = options(&panel, Some(1200.0));
    options.shop = ShopDrawings {
        sheets: vec![ShopSheet {
            title: "Panel p".to_owned(),
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            positions: vec![
                position("C24", [2000.0, 140.0, 60.0], &["bottom plate", "top plate"]),
                position(
                    "C24",
                    [2380.0, 140.0, 60.0],
                    &["stud 1", "stud 2", "stud 3"],
                ),
                position("C24", [1940.0, 140.0, 60.0], &["king 1", "king 2"]),
                position("C24", [720.0, 140.0, 60.0], &["header"]),
                position("C24", [600.0, 140.0, 60.0], &["sill"]),
                position("OSB", [2500.0, 900.0, 15.0], &["osb 1"]),
                ShopPosition {
                    mirror_of: Some(6),
                    ..position("OSB", [2500.0, 500.0, 15.0], &["osb 2"])
                },
            ],
        }],
        columns: ["Pos.", "Material", "Size", "Count"].map(str::to_owned),
        mirror_of: "mirror of".to_owned(),
    };
    let set = drawing_set(&panel, &options).unwrap();
    assert_eq!(
        set.sheets
            .iter()
            .map(|sheet| sheet.kind)
            .collect::<Vec<_>>(),
        [
            SheetKind::Plan { storey: 0 },
            SheetKind::Sections,
            SheetKind::Elevations,
            SheetKind::Shop { drawing: 0 },
        ]
    );
    let sheet = sheet_of(&set, SheetKind::Shop { drawing: 0 });
    let shop = sheet.shop.as_ref().unwrap();
    // The studs' edges, and between the kings the window's 600.
    assert_eq!(
        shop.across,
        [
            0.0, 60.0, 600.0, 660.0, 840.0, 900.0, 1500.0, 1560.0, 1940.0, 2000.0
        ]
    );
    // The plates', and the window's sill top at 800 and header at 2000.
    assert_eq!(
        shop.up,
        [0.0, 60.0, 740.0, 800.0, 2000.0, 2060.0, 2440.0, 2500.0]
    );
    assert_eq!(
        shop.marks,
        ["1", "1", "2", "2", "2", "3", "3", "4", "5", "6", "7"]
    );
    for page in [&sheet.page, &sheet.lines] {
        // Its mark on every piece, and its row in the table.
        for (number, pieces) in [("1", 2), ("2", 3), ("3", 2), ("4", 1), ("6", 1)] {
            assert!(text_at(page, number).len() > pieces, "{number}");
        }
        let texts = texts(page);
        for wanted in [
            "Pos.",
            "2380 x 140 x 60",
            "2500 x 900 x 15",
            "OSB",
            "4 / 4",
            "Panel p",
            "1560",
            "7 (mirror of 6)",
        ] {
            assert!(texts.contains(&wanted), "{wanted}: {texts:?}");
        }
    }
    // Sheet and pieces at a shop scale, not the set's.
    assert!(set.scale > 25 && sheet.page.texts().any(|text| text == "1:25"));
    assert!(String::from_utf8_lossy(&set.dxf().unwrap()[3]).contains("2500 x 500 x 15"));

    // The OSB lies in front of the framing, so it gets a view of its own
    // below: the framing view shows every stud, its edges drawn from plate
    // to plate (as the DXF carries them) and its number on it.
    assert_eq!(
        sheet
            .views
            .iter()
            .map(|view| view.title.as_str())
            .collect::<Vec<_>>(),
        ["Panel p", "Panel p - OSB"]
    );
    let shop = shop::plan_shop(
        &options.shop.sheets[0],
        &panel,
        &options.shop.columns,
        &options.shop.mirror_of,
        None,
    )
    .unwrap()
    .unwrap();
    let views = shop.visible_lines(&std::sync::atomic::AtomicBool::new(false));
    let drawn = |view: usize, x: f64, from: f64, to: f64| {
        views[view]
            .iter()
            .flat_map(|line| line.points.windows(2))
            .any(|pair| {
                (pair[0][0] - x).abs() < 0.01
                    && (pair[1][0] - x).abs() < 0.01
                    && pair[0][1].min(pair[1][1]) <= from + 0.01
                    && pair[0][1].max(pair[1][1]) >= to - 0.01
            })
    };
    for x in [0.0, 60.0, 600.0, 660.0, 1940.0, 2000.0] {
        assert!(drawn(0, x, 60.0, 2440.0), "stud edge {x}");
    }
    for x in [840.0, 900.0, 1500.0, 1560.0] {
        assert!(drawn(0, x, 60.0, 2000.0), "king edge {x}");
    }
    for x in [0.0, 900.0, 1500.0, 2000.0] {
        assert!(drawn(1, x, 0.0, 2500.0), "osb edge {x}");
    }
    let numbers = |view: &DrawnView| {
        view.marks
            .iter()
            .map(|(_, number)| number.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        numbers(&shop.view),
        ["1", "1", "2", "2", "2", "3", "3", "4", "5"]
    );
    assert_eq!(numbers(&shop.layers[0].1), ["6", "7"]);

    options.plan_only = true;
    assert_eq!(drawing_set(&panel, &options).unwrap().sheets.len(), 1);
}

/// MF-62: a strip of the sheathing no wider than the sheet is thick is
/// still sheathing, so the sheathing keeps its own view and does not hide
/// the studs, and the strip is not dimensioned as a member.
#[test]
fn a_strip_of_the_sheathing_is_not_a_member() {
    let stud = |name: &str, x: f64| cuboid(name, [x, 0.0, 60.0], [x + 60.0, 140.0, 2440.0]);
    let lying = |name: &str, z: f64| cuboid(name, [0.0, 0.0, z], [1000.0, 140.0, z + 60.0]);
    let panel = vec![
        lying("p/bottom plate", 0.0),
        lying("p/top plate", 2440.0),
        stud("p/stud 1", 0.0),
        stud("p/stud 2", 470.0),
        stud("p/stud 3", 940.0),
        // Deep, but no board: the studs beside it stay members.
        cuboid("p/header", [60.0, 0.0, 1800.0], [470.0, 140.0, 2040.0]),
        cuboid("p/osb", [0.0, -15.0, 0.0], [988.0, 0.0, 2500.0]),
        cuboid("p/strip", [988.0, -15.0, 0.0], [1000.0, 0.0, 2500.0]),
    ];
    let position = |material: &str, dimensions_mm: [f64; 3], solids: &[&str]| ShopPosition {
        material: material.to_owned(),
        dimensions_mm,
        solids: solids.iter().map(|name| format!("p/{name}")).collect(),
        count: solids.len(),
        mirror_of: None,
    };
    let sheet = ShopSheet {
        title: "Panel p".to_owned(),
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        positions: vec![
            position("C24", [1000.0, 140.0, 60.0], &["bottom plate", "top plate"]),
            position(
                "C24",
                [2380.0, 140.0, 60.0],
                &["stud 1", "stud 2", "stud 3"],
            ),
            position("C24", [410.0, 240.0, 140.0], &["header"]),
            position("OSB", [2500.0, 988.0, 15.0], &["osb"]),
            position("OSB", [2500.0, 15.0, 12.0], &["strip"]),
        ],
    };
    let columns = ["Pos.", "Material", "Size", "Count"].map(str::to_owned);
    let shop = shop::plan_shop(&sheet, &panel, &columns, "", None)
        .unwrap()
        .unwrap();
    let numbers = |view: &DrawnView| {
        view.marks
            .iter()
            .map(|(_, number)| number.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(&shop.view), ["1", "1", "2", "2", "2", "3"]);
    assert_eq!(shop.layers.len(), 1);
    assert_eq!(numbers(&shop.layers[0].1), ["4", "5"]);
    assert_eq!(
        shop.summary.across,
        [0.0, 60.0, 470.0, 530.0, 940.0, 1000.0]
    );
    assert_eq!(shop.summary.up, [0.0, 60.0, 2440.0, 2500.0]);
}

/// Vratimov VRAT-9: the office wants every sheet of a 56,6 × 37,2 × 10 m hall on A3.
/// With A3 fixed, 1:200 and 1:250 drew no set (its sections and elevations side by side
/// ran off the sheet), and 1:400 put the site plan on an A1, as 100 mm of paper around
/// the model never fit an A3.
#[test]
fn a_hall_with_a_site_plan_is_drawn_all_on_a_fixed_a3() {
    let hall = [cuboid(
        "hall",
        [0.0, 0.0, 0.0],
        [56_600.0, 37_200.0, 10_000.0],
    )];
    for scale in [200, 250] {
        let options = DrawingSetOptions {
            format: Some(SheetFormat::A3),
            scale: Some(scale),
            situation: Some(SituationSheet {
                title: "Site plan".to_owned(),
                view_title: "Site plan".to_owned(),
                to_grid_mm: [[1.0, 0.0, -742_000_000.0], [0.0, 1.0, -1_045_000_000.0]],
            }),
            ..options(&hall, Some(1200.0))
        };
        let set = drawing_set(&hall, &options).unwrap_or_else(|error| panic!("1:{scale}: {error}"));
        let sheets = set
            .sheets
            .iter()
            .map(|sheet| (sheet.kind, sheet.format))
            .collect::<Vec<_>>();
        assert!(
            sheets.iter().all(|(_, format)| *format == SheetFormat::A3),
            "1:{scale}: {sheets:?}"
        );
        let site = sheet_of(&set, SheetKind::Situation);
        assert_eq!(site.situation.as_ref().unwrap().scale, 250, "1:{scale}");
        assert!(texts(&site.page).contains(&"1:250"));
        // The two sections one under the other; the four elevations, one or two in a
        // row, on two sheets.
        let count = |kind: SheetKind| sheets.iter().filter(|(drawn, _)| *drawn == kind).count();
        assert_eq!(count(SheetKind::Sections), 1, "1:{scale}: {sheets:?}");
        assert_eq!(count(SheetKind::Elevations), 2, "1:{scale}: {sheets:?}");
        for sheet in &set.sheets {
            assert_eq!(
                marks_in_the_title_block_corner(&sheet.page),
                Vec::<String>::new(),
                "1:{scale} {:?}",
                sheet.kind
            );
        }
        let views = set
            .sheets
            .iter()
            .flat_map(|sheet| sheet.views.iter().map(|view| view.view))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(views.len(), 8, "every view is drawn once: {views:?}");
    }

    // A site that an A3 holds at no scale with 20 mm around it is refused on A3,
    // not put on a larger sheet; without a format it takes one.
    let site = [cuboid(
        "site",
        [0.0, 0.0, 0.0],
        [190_000.0, 100_000.0, 10_000.0],
    )];
    let options = DrawingSetOptions {
        format: Some(SheetFormat::A3),
        scale: Some(1000),
        situation: Some(SituationSheet {
            title: "Site plan".to_owned(),
            view_title: "Site plan".to_owned(),
            to_grid_mm: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        }),
        ..options(&site, Some(1200.0))
    };
    assert_eq!(
        drawing_set(&site, &options),
        Err(ProjectDrawingError::DoesNotFit {
            scale: 500,
            format: Some(SheetFormat::A3)
        })
    );
    let auto = DrawingSetOptions {
        format: None,
        ..options
    };
    let set = drawing_set(&site, &auto).unwrap();
    let site = sheet_of(&set, SheetKind::Situation);
    assert_eq!(site.format, SheetFormat::A0);
    assert_eq!(site.situation.as_ref().unwrap().scale, 250);
}

/// Vratimov VRAT-9: the office's sheets are numbered as the documentation is ("D.1
/// Půdorys"); the caller names each sheet's number and title, a blank one keeps its own.
#[test]
fn the_caller_names_the_number_and_title_of_a_sheet() {
    let label = |number: &str, title: &str| SheetLabel {
        number: number.to_owned(),
        title: title.to_owned(),
        ..SheetLabel::default()
    };
    let options = DrawingSetOptions {
        sheet_labels: vec![label("D.1", "Půdorys"), label(" ", "")],
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &options).unwrap();
    let titled = set
        .sheets
        .iter()
        .map(|sheet| (sheet.title.as_str(), texts(&sheet.page)))
        .collect::<Vec<_>>();
    assert_eq!(titled[0].0, "Půdorys");
    assert!(titled[0].1.contains(&"D.1") && titled[0].1.contains(&"Půdorys"));
    assert!(!titled[0].1.contains(&"1 / 3"));
    assert_eq!(titled[1].0, "Sections");
    assert!(titled[1].1.contains(&"2 / 3"));
    assert_eq!(titled[2].0, "Elevations");
    assert!(titled[2].1.contains(&"3 / 3"));
}

/// Vratimov VRAT-12: the office draws its coordination site plan "C.1 Koordinační
/// situace" as the plan titled so, and "D.1 Půdorys" as the plan. "Půdorys, řez ve
/// výšce 1200 mm" belongs under the plan alone: not under the site plan, nor under
/// a plan the caller titles as another drawing, on paper or in the CAD drawing.
#[test]
fn only_a_plan_sheet_is_captioned_as_a_plan_cut_at_a_height() {
    let hall = [cuboid(
        "hall",
        [0.0, 0.0, 0.0],
        [56_600.0, 37_200.0, 10_000.0],
    )];
    let cut = "Půdorys, řez ve výšce 1200 mm";
    let label = |number: &str, title: &str| SheetLabel {
        number: number.to_owned(),
        title: title.to_owned(),
        ..SheetLabel::default()
    };
    let drawn = |plan: SheetLabel| {
        let options = DrawingSetOptions {
            format: Some(SheetFormat::A3),
            scale: Some(250),
            situation: Some(SituationSheet {
                title: "Situace".to_owned(),
                view_title: "Situace stavby".to_owned(),
                to_grid_mm: [[1.0, 0.0, -742_000_000.0], [0.0, 1.0, -1_045_000_000.0]],
            }),
            plans: vec![PlanSheet {
                storey: Storey {
                    floor_mm: None,
                    cut_mm: 1200.0,
                },
                view_title: cut.to_owned(),
                sheet_title: "Půdorys".to_owned(),
            }],
            sheet_labels: vec![SheetLabel::default(), plan],
            ..options(&hall, Some(1200.0))
        };
        drawing_set(&hall, &options).unwrap()
    };
    let plan = SheetKind::Plan { storey: 0 };

    let set = drawn(SheetLabel {
        view_titles: vec!["Koordinační situace".to_owned()],
        ..label("C.1", "Koordinační situace")
    });
    let site = sheet_of(&set, SheetKind::Situation);
    assert!(texts(&site.page).contains(&"Situace stavby"));
    assert!(!texts(&site.page).contains(&cut), "{:?}", texts(&site.page));
    let coordination = sheet_of(&set, plan);
    for page in [&coordination.page, &coordination.lines] {
        let written = texts(page);
        assert!(written.contains(&"C.1"), "{written:?}");
        assert!(!written.contains(&cut), "{written:?}");
    }
    assert_eq!(coordination.views[0].title, "Koordinační situace");

    // The plan titled as itself or as another drawing, or left its own title,
    // keeps the height of its cut when no caption is named for its view.
    for kept in [
        label("D.1", "Půdorys"),
        label("D.1", " "),
        label("C.1", "Koordinační situace"),
        SheetLabel {
            view_titles: vec![" ".to_owned()],
            ..label("D.1", "Půdorys")
        },
    ] {
        let set = drawn(kept);
        assert!(!texts(&sheet_of(&set, SheetKind::Situation).page).contains(&cut));
        let floor = sheet_of(&set, plan);
        assert!(
            texts(&floor.page).contains(&cut),
            "{:?}",
            texts(&floor.page)
        );
        assert!(texts(&floor.lines).contains(&cut));
        assert_eq!(floor.views[0].title, cut);
    }
}

/// Review 2026-11-27 R1127-SH-1: a plan the caller retitles "Půdorys 1.NP" is still
/// a plan cut at a height; the title names the sheet, and its view keeps its caption.
#[test]
fn a_retitled_plan_keeps_the_caption_of_its_cut() {
    let cut = "Půdorys, řez ve výšce 1200 mm";
    let options = DrawingSetOptions {
        plans: vec![PlanSheet {
            storey: Storey {
                floor_mm: None,
                cut_mm: 1200.0,
            },
            view_title: cut.to_owned(),
            sheet_title: "Půdorys".to_owned(),
        }],
        sheet_labels: vec![SheetLabel {
            number: "D.1".to_owned(),
            title: "Půdorys 1.NP".to_owned(),
            ..SheetLabel::default()
        }],
        ..options(&room(), Some(1200.0))
    };
    let set = drawing_set(&room(), &options).unwrap();
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    assert_eq!(plan.title, "Půdorys 1.NP");
    assert_eq!(plan.views[0].title, cut);
    for page in [&plan.page, &plan.lines] {
        let written = texts(page);
        assert!(written.contains(&"Půdorys 1.NP"), "{written:?}");
        assert!(written.contains(&cut), "{written:?}");
    }
}

/// The marks of `page` outside its frame, or reaching into its title block from
/// outside it (the title block's own lie wholly in it).
fn marks_in_the_title_block_corner(page: &Page) -> Vec<String> {
    use crate::title_block::{FRAME_LEFT_MM, FRAME_MM, TITLE_BLOCK_MM};
    let [width, height] = page.size_mm;
    let [right, bottom] = [width - FRAME_MM, height - FRAME_MM];
    // Strictly inside with `within` > 0, else on its edge too.
    let in_block = |[x, y]: [f64; 2], within: f64| {
        (right - TITLE_BLOCK_MM[0] + within..=right - within).contains(&x)
            && (bottom - TITLE_BLOCK_MM[1] + within..=bottom - within).contains(&y)
    };
    let in_frame = |[x, y]: [f64; 2]| {
        (FRAME_LEFT_MM - 1e-6..=right + 1e-6).contains(&x)
            && (FRAME_MM - 1e-6..=bottom + 1e-6).contains(&y)
    };
    // The folding marks belong on the sheet's edge, outside the frame.
    let mut folds = Page {
        size_mm: page.size_mm,
        marks: Vec::new(),
    };
    super::folding::draw_folding_marks(&mut folds);
    page.marks
        .iter()
        .filter(|mark| !folds.marks.contains(mark))
        .filter_map(|mark| {
            let points = match mark {
                Mark::Fill { loops, .. } => loops.concat(),
                Mark::Line { points, .. } => points.clone(),
                Mark::Text { at, .. } => vec![*at],
                Mark::Image { clip, .. } => clip.map_or_else(Vec::new, |clip| clip.to_vec()),
            };
            let reaches_in = points.iter().any(|point| in_block(*point, 1e-6))
                && !points.iter().all(|point| in_block(*point, -1e-6));
            let astray = !points.iter().all(|point| in_frame(*point)) || reaches_in;
            astray.then(|| format!("{mark:?}").chars().take(200).collect())
        })
        .collect()
}

/// Permit roadmap WP-1.9: a detail crops a section to its corners and draws it again at
/// 1:5 to 1:20, on a sheet per scale after the elevations whose title block states that
/// scale; it keeps the cut build-up and the level marks inside the crop, no overall
/// dimensions of the crop, and a CAD drawing keeps it on paper alone.
#[test]
fn a_detail_crops_a_section_at_a_scale_of_its_own_on_a_sheet_after_the_elevations() {
    let house = layered_house();
    let detail = |corners: [[f64; 2]; 2], scale: u32, title: &str| DetailView {
        section: ProjectView::LongitudinalSection,
        corners,
        scale,
        title: title.to_owned(),
        beside_section: false,
    };
    // The end of the ceiling build-up over the west wall: 1 m along, 0,8 m up.
    let eaves = [[-300.0, 2400.0], [700.0, 3200.0]];
    let options = DrawingSetOptions {
        decimal_separator: ketchup_model::annotation::DecimalMark::Comma,
        details: vec![
            detail(eaves, 10, "Ceiling at the west wall"),
            detail([[-100.0, 0.0], [400.0, 400.0]], 5, ""),
            detail([[5600.0, 2600.0], [6300.0, 3100.0]], 10, ""),
        ],
        ..options(&house, None)
    };
    let set = drawing_set(&house, &options).unwrap();
    let kinds = set
        .sheets
        .iter()
        .map(|sheet| sheet.kind)
        .collect::<Vec<_>>();
    let elevations = kinds
        .iter()
        .position(|kind| *kind == SheetKind::Elevations)
        .unwrap();
    assert_eq!(
        kinds[elevations + 1..],
        [
            SheetKind::Details { scale: 5 },
            SheetKind::Details { scale: 10 }
        ],
        "a sheet per scale, finer first: {kinds:?}"
    );
    let at_ten = sheet_of(&set, SheetKind::Details { scale: 10 });
    assert_eq!(at_ten.title, "Details");
    assert!(
        texts(&at_ten.page).contains(&"1:10"),
        "{:?}",
        texts(&at_ten.page)
    );
    assert!(texts(&sheet_of(&set, SheetKind::Details { scale: 5 }).page).contains(&"1:5"));
    let captions = at_ten
        .views
        .iter()
        .map(|view| (view.view, view.title.as_str(), view.extent_mm))
        .collect::<Vec<_>>();
    assert_eq!(
        captions,
        [
            (
                ProjectView::LongitudinalSection,
                "Ceiling at the west wall",
                [1000.0, 800.0]
            ),
            (ProjectView::LongitudinalSection, "Detail 3", [700.0, 500.0]),
        ]
    );
    let ceiling = &at_ten.views[0];
    // The wall, the lining, the joists, the OSB and the upper wall are cut in the crop;
    // the floor slab is not.
    assert_eq!(ceiling.cut_solids, 5, "{ceiling:?}");
    assert_eq!(ceiling.levels, ["+2,754"]);
    assert!(texts(&at_ten.page).contains(&"+2,754"));
    let section = summary(&set, ProjectView::LongitudinalSection);
    assert_eq!(section.levels, ["-0,200", "±0,000", "+2,754", "+5,254"]);
    // Drawn at 1:10 the crop is 100 × 80 mm of paper, on the smallest format.
    assert_eq!(at_ten.format, SheetFormat::A3);
    assert!(
        at_ten.placed.is_empty(),
        "a CAD drawing keeps it on paper alone"
    );
    assert!(marks_in_the_title_block_corner(&at_ten.page).is_empty());

    // A detail must crop a section, at 1:5, 1:10 or 1:20, and draw something.
    for (wrong, error) in [
        (
            DetailView {
                section: ProjectView::Front,
                ..detail(eaves, 10, "")
            },
            DetailError::NotASection {
                detail: 0,
                view: ProjectView::Front,
            },
        ),
        (
            detail(eaves, 50, ""),
            DetailError::Scale {
                detail: 0,
                scale: 50,
            },
        ),
        (
            detail([[0.0, 0.0], [0.0, 100.0]], 10, ""),
            DetailError::EmptyCrop { detail: 0 },
        ),
        (
            detail([[20_000.0, 0.0], [21_000.0, 500.0]], 10, ""),
            DetailError::NothingInCrop { detail: 0 },
        ),
    ] {
        let options = DrawingSetOptions {
            details: vec![wrong],
            ..options.clone()
        };
        assert_eq!(
            drawing_set(&house, &options).err(),
            Some(ProjectDrawingError::Detail(error))
        );
    }
}

/// Permit roadmap WP-1.9: several views at their own scales on one sheet. A detail asked
/// beside its section is drawn on the sections sheet at its own scale, its caption and the
/// title block (and so the register) state that scale after the sheet's, and a CAD drawing
/// keeps it on paper alone; a detail not asked beside keeps its sheet of details.
#[test]
fn a_detail_beside_its_section_is_drawn_on_the_sections_sheet_at_its_own_scale() {
    let house = layered_house();
    let detail = |corners: [[f64; 2]; 2], scale: u32, beside_section: bool| DetailView {
        section: ProjectView::LongitudinalSection,
        corners,
        scale,
        title: String::new(),
        beside_section,
    };
    let eaves = [[-300.0, 2400.0], [700.0, 3200.0]];
    let options = DrawingSetOptions {
        scale: Some(50),
        details: vec![
            detail(eaves, 10, true),
            detail([[-100.0, 0.0], [400.0, 400.0]], 5, false),
            detail([[5600.0, 2600.0], [6300.0, 3100.0]], 10, true),
        ],
        ..options(&house, None)
    };
    let set = drawing_set(&house, &options).unwrap();
    let kinds = set
        .sheets
        .iter()
        .map(|sheet| sheet.kind)
        .collect::<Vec<_>>();
    let elevations = kinds
        .iter()
        .position(|kind| *kind == SheetKind::Elevations)
        .unwrap();
    assert_eq!(
        kinds[elevations + 1..],
        [SheetKind::Details { scale: 5 }],
        "only the detail not beside its section has a sheet of details: {kinds:?}"
    );
    let sections = sheet_of(&set, SheetKind::Sections);
    let views = sections
        .views
        .iter()
        .map(|view| (view.view, view.own_scale))
        .collect::<Vec<_>>();
    assert_eq!(
        views,
        [
            (ProjectView::LongitudinalSection, None),
            (ProjectView::CrossSection, None),
            (ProjectView::LongitudinalSection, Some(10)),
            (ProjectView::LongitudinalSection, Some(10)),
        ]
    );
    assert_eq!(sections.views[2].title, "Detail 1 (1:10)");
    assert_eq!(sections.views[3].title, "Detail 3 (1:10)");
    assert_eq!(sections.views[2].extent_mm, [1000.0, 800.0]);
    assert!(
        texts(&sections.page).contains(&"1:50, 1:10"),
        "the title block states both scales: {:?}",
        texts(&sections.page)
    );
    assert!(texts(&sections.page).contains(&"Detail 1 (1:10)"));
    assert_eq!(
        sections.placed.len(),
        2,
        "a CAD drawing puts the sections in model space at 1:50 and keeps the detail on paper"
    );
    // In a row of their own under the sections, each detail drawn at 1:10: the 1 m crop
    // of the first takes 100 mm of paper (20 mm at the sheet's 1:50) and its pad on both
    // sides before the next.
    let at = |view: usize| sections.views[view].place.unwrap().at_mm;
    assert!(at(2)[1] > at(0)[1], "in a row of its own");
    assert_eq!(at(3)[1], at(2)[1]);
    let room = at(3)[0] - at(2)[0];
    assert!(
        (room - 1000.0 / 10.0 - 2.0 * VIEW_PAD_MM).abs() < 0.01,
        "{room} mm of paper"
    );
}

/// Permit roadmap WP-1.9: the section a detail is taken from frames its crop with a
/// dash-dot line and marks it with the detail's number, so a reader finds the detail;
/// a crop reaching past the section is framed where it lies on it.
#[test]
fn a_section_frames_and_numbers_the_crop_of_each_of_its_details() {
    let house = layered_house();
    let detail = |section, corners| DetailView {
        section,
        corners,
        scale: 10,
        title: String::new(),
        beside_section: false,
    };
    let plain = options(&house, None);
    let options = DrawingSetOptions {
        details: vec![
            detail(
                ProjectView::LongitudinalSection,
                [[-300.0, 2400.0], [700.0, 3200.0]],
            ),
            detail(
                ProjectView::CrossSection,
                [[-1000.0, 2400.0], [0.0, 3200.0]],
            ),
            detail(
                ProjectView::LongitudinalSection,
                [[5600.0, 2600.0], [6300.0, 3100.0]],
            ),
        ],
        ..plain.clone()
    };
    use ketchup_model::drawing_pens::PenRole;
    let page_of = |options: &DrawingSetOptions| {
        let set = drawing_set(&house, options).unwrap();
        let axis = set.pens.stroke(PenRole::Axis);
        (sheet_of(&set, SheetKind::Sections).page.clone(), axis)
    };
    let ((with, axis), (without, _)) = (page_of(&options), page_of(&plain));
    let frames = |page: &Page| {
        page.marks
            .iter()
            .filter(|mark| {
                matches!(mark, Mark::Line { points, closed: true, stroke }
                    if points.len() == 4 && *stroke == axis)
            })
            .count()
    };
    let numbers = |page: &Page| {
        ["1", "2", "3"].map(|number| texts(page).iter().filter(|text| **text == number).count())
    };
    assert_eq!(frames(&with), frames(&without) + 3, "a frame per detail");
    let [one, two, three] = numbers(&without);
    assert_eq!(
        numbers(&with),
        [one + 1, two + 1, three + 1],
        "each crop marked with its detail's number"
    );
}

/// Permit roadmap WP-1.9: a view goes where the user places it on its sheet, and keeps to
/// its row where that place runs off the drawing area or overlaps another view.
#[test]
fn a_view_lies_where_the_user_places_it_unless_that_runs_off_or_overlaps() {
    let house = layered_house();
    let options = DrawingSetOptions {
        format: Some(SheetFormat::A1),
        scale: Some(100),
        ..options(&house, None)
    };
    let set = drawing_set(&house, &options).unwrap();
    let sections = sheet_of(&set, SheetKind::Sections);
    let laid = |view: &ViewSummary| view.place.unwrap();
    let [first, second] = [laid(&sections.views[0]), laid(&sections.views[1])];
    assert_eq!((first.how, second.how), (Placement::Rows, Placement::Rows));
    assert_eq!(first.at_mm, [FRAME_LEFT_MM, FRAME_MM]);
    assert!(set.view_places_unused.is_empty());
    assert_eq!(
        (sections.views[0].id, sections.views[1].id),
        (
            Some(ViewId::LongitudinalSection),
            Some(ViewId::CrossSection)
        )
    );
    let ids = [ViewId::LongitudinalSection, ViewId::CrossSection];
    let place = |view: usize, at_mm: [i32; 2]| ViewPlace {
        view: ids[view],
        at_mm,
    };
    let placed = |places: Vec<ViewPlace>| {
        let options = DrawingSetOptions {
            view_places: places,
            ..options.clone()
        };
        drawing_set(&house, &options).unwrap()
    };

    // The cross section under the longitudinal one, at the left: its drawing moves with it.
    let under = [30, 330];
    let moved = placed(vec![place(1, under)]);
    let sheet = sheet_of(&moved, SheetKind::Sections);
    let now = laid(&sheet.views[1]);
    assert_eq!(now.how, Placement::Placed, "{:?}", sheet.views);
    assert_eq!(now.at_mm, under.map(f64::from));
    assert_eq!(laid(&sheet.views[0]), first, "the other view keeps its row");
    let shift = [
        now.at_mm[0] - second.at_mm[0],
        now.at_mm[1] - second.at_mm[1],
    ];
    let [was, is] = [&sections.placed[1], &sheet.placed[1]];
    for (axis, by) in shift.into_iter().enumerate() {
        assert!(
            (is.origin[axis] - was.origin[axis] - by).abs() < 0.06,
            "{was:?} {is:?}"
        );
    }
    assert_eq!(sheet.format, SheetFormat::A1);
    assert!(marks_in_the_title_block_corner(&sheet.page).is_empty());

    // Off the sheet, into the frame margin or the title block band, or onto the other
    // view: in its row again.
    for (at_mm, how) in [
        ([5000, 30], Placement::OffDrawingArea),
        ([10, 30], Placement::OffDrawingArea),
        ([30, 560], Placement::OffDrawingArea),
        ([40, 20], Placement::OverlapsView),
    ] {
        let set = placed(vec![place(1, at_mm)]);
        let sheet = sheet_of(&set, SheetKind::Sections);
        let view = laid(&sheet.views[1]);
        assert_eq!(view.how, how, "{at_mm:?}");
        assert_eq!(view.at_mm, second.at_mm, "{at_mm:?}");
        assert_eq!(sheet.placed[1].origin, sections.placed[1].origin);
    }

    // The longitudinal section placed where the cross section lies in its row: that row
    // stays, so the place is not taken; with the cross section placed away, it is.
    let onto = second.at_mm.map(|value| value.ceil() as i32);
    let set = placed(vec![place(0, onto)]);
    let sheet = sheet_of(&set, SheetKind::Sections);
    assert_eq!(laid(&sheet.views[0]).how, Placement::OverlapsView);
    let swapped = placed(vec![place(1, under), place(0, onto)]);
    let sheet = sheet_of(&swapped, SheetKind::Sections);
    let hows = (laid(&sheet.views[0]).how, laid(&sheet.views[1]).how);
    assert_eq!(
        hows,
        (Placement::Placed, Placement::Placed),
        "{:?}",
        sheet.views
    );

    // A place of a view the set does not draw (a storey it has not, a detail it has not)
    // or a second place of a view places nothing, and is named.
    let set = placed(vec![
        place(1, under),
        ViewPlace {
            view: ViewId::Plan { storey: 9 },
            at_mm: under,
        },
        ViewPlace {
            view: ViewId::Detail { detail: 0 },
            at_mm: under,
        },
        place(1, [30, 30]),
    ]);
    assert_eq!(set.view_places_unused, [1, 2, 3]);
    let sheet = sheet_of(&set, SheetKind::Sections);
    assert_eq!(laid(&sheet.views[1]).at_mm, under.map(f64::from));
}

/// Permit roadmap WP-1.9: a place is kept by what its view shows, not by the number of
/// its sheet, so a sheet the set gains before it (a storey's plan, here) between two
/// exports leaves every view where the user placed it; a detail beside its section, at
/// its own scale, is placed alike.
#[test]
fn a_placed_view_keeps_its_place_when_the_set_gains_a_sheet_before_it() {
    let house = layered_house();
    let mut options = DrawingSetOptions {
        format: Some(SheetFormat::A1),
        scale: Some(100),
        ..options(&house, None)
    };
    let laid = |sheet: &SetSheet, id: ViewId| {
        let view = sheet.views.iter().find(|view| view.id == Some(id)).unwrap();
        view.place.unwrap()
    };
    let eaves = DetailView {
        section: ProjectView::LongitudinalSection,
        corners: [[-300.0, 2400.0], [700.0, 3200.0]],
        scale: 10,
        title: String::new(),
        beside_section: true,
    };
    let (under, aside) = ([30, 330], [400, 60]);
    let new = options.plans.len();
    options.view_places = vec![
        ViewPlace {
            view: ViewId::CrossSection,
            at_mm: under,
        },
        ViewPlace {
            view: ViewId::Plan { storey: new },
            at_mm: [40, 40],
        },
    ];
    let before = drawing_set(&house, &options).unwrap();
    assert_eq!(before.view_places_unused, [1], "no such storey yet");
    let sections = sheet_of(&before, SheetKind::Sections);
    assert_eq!(laid(sections, ViewId::CrossSection).how, Placement::Placed);
    assert_eq!(
        laid(sections, ViewId::CrossSection).at_mm,
        under.map(f64::from)
    );

    // A storey more: its plan comes before the sections, whose number grows by one.
    let upper = PlanSheet {
        view_title: "Upper floor".to_owned(),
        sheet_title: "Upper floor".to_owned(),
        ..options.plans[0].clone()
    };
    options.plans.push(upper);
    let more = drawing_set(&house, &options).unwrap();
    let sections = sheet_of(&more, SheetKind::Sections);
    assert_eq!(
        sections.number,
        sheet_of(&before, SheetKind::Sections).number + 1
    );
    assert!(more.view_places_unused.is_empty());
    assert_eq!(
        laid(sections, ViewId::CrossSection).at_mm,
        under.map(f64::from)
    );
    assert_eq!(laid(sections, ViewId::CrossSection).how, Placement::Placed);
    let plan = sheet_of(&more, SheetKind::Plan { storey: new });
    assert_eq!(laid(plan, ViewId::Plan { storey: new }).at_mm, [40.0, 40.0]);
    let lower = sheet_of(&more, SheetKind::Plan { storey: new - 1 });
    assert_eq!(
        laid(lower, ViewId::Plan { storey: new - 1 }).how,
        Placement::Rows
    );

    // A detail beside the cross section, at its own scale, placed by its number.
    options.details = vec![eaves];
    options.view_places.push(ViewPlace {
        view: ViewId::Detail { detail: 0 },
        at_mm: aside,
    });
    let with_detail = drawing_set(&house, &options).unwrap();
    assert!(with_detail.view_places_unused.is_empty());
    let sections = sheet_of(&with_detail, SheetKind::Sections);
    let beside = laid(sections, ViewId::Detail { detail: 0 });
    assert_eq!(
        (beside.how, beside.at_mm),
        (Placement::Placed, aside.map(f64::from)),
        "{:?}",
        sections.views
    );
    assert_eq!(
        laid(sections, ViewId::CrossSection).at_mm,
        under.map(f64::from)
    );
}

/// Permit roadmap WP-1.9: several views at their own scales on one sheet. A plan, a
/// section or an elevation the caller gives a scale of its own is drawn at it on its sheet,
/// its caption and the title block (and so the register) state it after the sheet's, a CAD
/// drawing keeps it on paper alone, and its place holds as any other; a scale of a view the
/// set does not draw, of a detail (which has its own), off the standard scales or a second
/// for one view is listed unused and changes nothing.
#[test]
fn a_view_given_a_scale_of_its_own_is_drawn_at_it_on_its_sheet() {
    let house = layered_house();
    let scale = |view: ViewId, scale: u32| ViewScale { view, scale };
    let options = DrawingSetOptions {
        format: Some(SheetFormat::A1),
        scale: Some(100),
        view_scales: vec![
            scale(ViewId::Plan { storey: 0 }, 50),
            scale(ViewId::CrossSection, 50),
            scale(ViewId::Front, 200),
            scale(ViewId::Plan { storey: 9 }, 50),
            scale(ViewId::CrossSection, 20),
            scale(ViewId::LongitudinalSection, 33),
            scale(ViewId::Detail { detail: 0 }, 50),
        ],
        view_places: vec![ViewPlace {
            view: ViewId::Plan { storey: 0 },
            at_mm: [40, 40],
        }],
        ..options(&house, None)
    };
    let set = drawing_set(&house, &options).unwrap();
    assert_eq!(set.view_scales_unused, [3, 4, 5, 6]);
    assert_eq!(set.scale, 100, "the set keeps its scale");

    let own = |sheet: &SetSheet| {
        sheet
            .views
            .iter()
            .map(|view| (view.id, view.own_scale))
            .collect::<Vec<_>>()
    };
    let plan = sheet_of(&set, SheetKind::Plan { storey: 0 });
    assert_eq!(own(plan), [(Some(ViewId::Plan { storey: 0 }), Some(50))]);
    assert!(
        plan.views[0].title.ends_with(" (1:50)"),
        "{}",
        plan.views[0].title
    );
    assert!(
        texts(&plan.page).contains(&"1:100, 1:50"),
        "the title block states both scales: {:?}",
        texts(&plan.page)
    );
    assert!(
        plan.placed.is_empty(),
        "a CAD drawing keeps the plan on paper"
    );
    let place = plan.views[0].place.unwrap();
    assert_eq!((place.how, place.at_mm), (Placement::Placed, [40.0, 40.0]));

    let sections = sheet_of(&set, SheetKind::Sections);
    assert_eq!(
        own(sections),
        [
            (Some(ViewId::LongitudinalSection), None),
            (Some(ViewId::CrossSection), Some(50)),
        ]
    );
    assert_eq!(sections.placed.len(), 1, "the 1:100 section in model space");
    let elevations = sheet_of(&set, SheetKind::Elevations);
    let front = elevations
        .views
        .iter()
        .find(|view| view.id == Some(ViewId::Front))
        .unwrap();
    assert_eq!(front.own_scale, Some(200));
    assert!(texts(&elevations.page).contains(&"1:100, 1:200"));

    // Drawn at its own scale: the front, first in its row, takes half the paper at 1:200
    // it takes at 1:100, so the back beside it lies that much nearer.
    let plain = drawing_set(
        &house,
        &DrawingSetOptions {
            view_scales: Vec::new(),
            ..options.clone()
        },
    )
    .unwrap();
    assert!(plain.view_scales_unused.is_empty());
    let gap = |set: &DrawingSet| {
        let sheet = sheet_of(set, SheetKind::Elevations);
        let at = |id: ViewId| {
            let view = sheet.views.iter().find(|view| view.id == Some(id)).unwrap();
            view.place.unwrap().at_mm
        };
        let (front, back) = (at(ViewId::Front), at(ViewId::Back));
        assert_eq!(front[1], back[1], "in one row");
        back[0] - front[0]
    };
    let saved = front.extent_mm[0] / 100.0 - front.extent_mm[0] / 200.0;
    assert!(
        (gap(&plain) - gap(&set) - saved).abs() < 0.01,
        "{} against {} mm",
        gap(&set),
        gap(&plain)
    );
}
