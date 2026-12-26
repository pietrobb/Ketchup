//! Project drawings of the timber-frame house: the set carries the floor plan,
//! both sections and four elevations with a title block on every sheet,
//! follows the visible layers and is written as PDF.
use crate::app::project_drawings::ProjectDrawingsError;
use crate::tests::shell::step_until;
use crate::*;
use ketchup_manufacturing::project_drawings::{
    DrawingSet, MarkRole, ModelFloors, PlanSide, ProjectView, ViewSummary,
};
use ketchup_manufacturing::title_block::{SheetFormat, SheetLanguage, TitleField};
use ketchup_model::sheet_pdf::Mark;
use std::time::Duration;

const HOUSE: &str = include_str!("../../../../examples/programs/tiny-house.star");

/// The views of every sheet of the set.
fn views(set: &DrawingSet) -> impl Iterator<Item = &ViewSummary> {
    set.sheets.iter().flat_map(|sheet| &sheet.views)
}

/// The marks of every sheet of the set.
fn marks(set: &DrawingSet) -> impl Iterator<Item = &Mark> {
    set.sheets.iter().flat_map(|sheet| &sheet.page.marks)
}

/// The texts of every sheet of the set.
fn texts(set: &DrawingSet) -> Vec<&str> {
    set.sheets
        .iter()
        .flat_map(|sheet| sheet.page.texts())
        .collect()
}

fn cut_solids(set: &DrawingSet, view: ProjectView) -> usize {
    views(set)
        .find(|summary| summary.view == view)
        .map_or(0, |summary| summary.cut_solids)
}

/// Adds a visible 1000 x 200 x 2500 mm box named `name` at `x_mm`.
pub(super) fn add_box(app: &mut KetchupApp, id: u64, name: &str, x_mm: f64) {
    app.document
        .apply_batch(&crate::app::drawing::create_box_batch(
            DefinitionId(id),
            [FeatureId(id * 10), FeatureId(id * 10 + 1)],
            OccurrenceId(id),
            [name, "profile", "extrusion", name],
            Vec3::new(x_mm, 0.0, 0.0),
            Vec3::new(1000.0, 200.0, 2500.0),
        ))
        .unwrap();
}

fn drawn(app: &KetchupApp, name: &str) -> usize {
    app.visible_drawing_solids(&app.document.current())
        .unwrap()
        .iter()
        .filter(|solid| solid.name == name)
        .count()
}

#[test]
fn every_visible_body_is_drawn_and_a_part_without_its_exact_solid_stops_the_sheet() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    // A second body in the same part: a 300 x 200 x 3000 mm post.
    let post = crate::app::drawing::create_box_batch(
        DefinitionId(901),
        [FeatureId(9101), FeatureId(9102)],
        OccurrenceId(901),
        ["wall A", "post profile", "post extrusion", "wall A"],
        Vec3::ZERO,
        Vec3::new(300.0, 200.0, 3000.0),
    );
    app.document
        .apply_batch(&CommandBatch::new(
            [
                CanonicalCommand::CreateBody {
                    definition_id: DefinitionId(901),
                    id: BodyId(2),
                    name: "post".to_owned(),
                    visible: true,
                },
                CanonicalCommand::SetActiveBody {
                    definition_id: DefinitionId(901),
                    id: BodyId(2),
                },
            ]
            .into_iter()
            .chain(post.commands()[1..3].iter().cloned())
            .collect(),
        ))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(
        drawn(&app, "wall A"),
        2,
        "both bodies of the part are drawn"
    );
    assert!(app.project_drawings().is_ok());

    // A part added after the evaluation has no exact solid yet.
    add_box(&mut app, 902, "wall B", 2000.0);
    let error = app.project_drawings().unwrap_err();
    let ProjectDrawingsError::NotEvaluated(parts) = &error else {
        panic!("the sheet must not leave wall B out: {error:?}");
    };
    assert!(parts.contains(&"wall B".to_owned()), "{parts:?}");
    assert!(app.project_drawings_error_text(&error).contains("wall B"));
    let path = std::env::temp_dir().join(format!(
        "ketchup-drawings-missing-{}.pdf",
        std::process::id()
    ));
    assert!(!app.export_project_drawings_to(&path));
    assert!(!path.exists(), "no sheet is written without wall B");

    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(drawn(&app, "wall B"), 1);
}

/// Review 2026-11-06 r23 P3: the question before taking another project's set
/// over said only how many sheets it deletes, and "1 sheets". It names the
/// first five, in the plural of the window's language.
#[test]
fn the_question_to_take_a_set_over_names_its_sheets() {
    let refused = |sheets: &[&str]| ProjectDrawingsError::SetOfAnotherProject {
        list: PathBuf::from("house.dxf.sheets.txt"),
        project: Some("barn.ketchup".to_owned()),
        sheets: sheets.iter().map(|&sheet| sheet.to_owned()).collect(),
    };
    let english = KetchupApp::with_catalog(LocaleCatalog::english());
    let text = english.project_drawings_error_text(&refused(&["house-01.dxf"]));
    assert!(
        text.contains("It has 1 sheet, house-01.dxf: taking it over replaces it and"),
        "{text}"
    );
    let slovak = KetchupApp::with_catalog(LocaleCatalog::slovak());
    let seven: Vec<String> = (1..=7)
        .map(|sheet| format!("house-{sheet:02}.dxf"))
        .collect();
    let seven: Vec<&str> = seven.iter().map(String::as_str).collect();
    let text = slovak.project_drawings_error_text(&refused(&seven));
    assert!(
        text.contains(
            "Má 7 listov, house-01.dxf, house-02.dxf, house-03.dxf, house-04.dxf, house-05.dxf, …;"
        ),
        "{text}"
    );
    let text = slovak.project_drawings_error_text(&refused(&seven[..3]));
    assert!(text.contains("Má 3 listy, house-01.dxf"), "{text}");
    // Review 2026-11-07 P3: a list of no sheets read "It has 0 sheets, :
    // taking it over replaces them", and a name of a list on a share was
    // shown however long.
    let text = english.project_drawings_error_text(&refused(&[]));
    assert!(text.contains("It has no sheets listed"), "{text}");
    assert!(!text.contains(", :"), "{text}");
    let text = slovak.project_drawings_error_text(&refused(&[]));
    assert!(text.contains("Nemá žiadny list"), "{text}");
    let long = "a".repeat(10_000);
    let text = english.project_drawings_error_text(&refused(&[&long]));
    assert!(text.len() < 1_000, "{} characters", text.len());
}

/// Review 2026-10-19 P3: a drawing number too long for its corner cell ran
/// out of the title block. It stops the export, naming the field and what
/// fits in the window's language, and is never cut short.
#[test]
fn a_title_value_too_long_for_its_cell_stops_the_export_and_says_what_fits() {
    let mut app = KetchupApp::with_catalog(LocaleCatalog::slovak());
    add_box(&mut app, 903, "wall", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut settings = app.sheet_settings();
    settings
        .title_block
        .insert(TitleField::DrawingNumber, "D-2026-".repeat(40));
    app.store_sheet_settings(settings);
    let error = app.project_drawings().unwrap_err();
    let ProjectDrawingsError::Drawing(
        ketchup_manufacturing::project_drawings::ProjectDrawingError::TitleValueDoesNotFit(refused),
    ) = &error
    else {
        panic!("the drawing number must not be drawn past its cell: {error:?}");
    };
    assert_eq!(refused.field, TitleField::DrawingNumber.key());
    assert_eq!(refused.lines, 3, "a 12 mm row holds three lines of 1.6 mm");
    assert_eq!(refused.length, 280);
    let text = app.project_drawings_error_text(&error);
    for wanted in [
        app.catalog.text("title-field-drawing_number"),
        format!(
            "na 3 riadkoch sa zmestí {} znakov z 280",
            refused.characters
        ),
    ] {
        assert!(text.contains(&wanted), "{wanted:?} not in {text:?}");
    }
    let path = std::env::temp_dir().join(format!(
        "ketchup-drawings-long-title-{}.pdf",
        std::process::id()
    ));
    assert!(!app.export_project_drawings_to(&path));
    assert!(
        !path.exists(),
        "no sheet is written with the value cut short"
    );
}

/// Review 2026-11-10 R1110-MF-400: a row of the table of storeys with no
/// face of the model under it refused the drawings (§3: drawings are no
/// production export). They are written, and the message after the export
/// names the row.
#[test]
fn a_storey_the_model_does_not_bear_out_is_written_and_named_after_the_export() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 903, "wall", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut settings = app.sheet_settings();
    settings.storeys = vec![ketchup_manufacturing::title_block::StoreyLevels {
        finished_floor_mm: 1000,
        structural_mm: 1000,
    }];
    app.store_sheet_settings(settings);
    let path = std::env::temp_dir().join(format!(
        "ketchup-drawings-storey-in-the-air-{}.pdf",
        std::process::id()
    ));
    assert!(app.export_project_drawings_to(&path), "{}", app.digest);
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
    for wanted in ["Storey 1 of the table", "at 1000 mm", "Correct the row"] {
        assert!(
            app.digest.contains(wanted),
            "{wanted:?} not in {:?}",
            app.digest
        );
    }
}

/// P3-V: a visible part whose bodies cannot be told apart (two independent
/// extrusions both ending in its one body) stops the sheet, naming the part;
/// it was left off the sheet without a word.
#[test]
fn a_part_whose_bodies_do_not_resolve_stops_the_sheet() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 903, "wall C", 0.0);
    let post = crate::app::drawing::create_box_batch(
        DefinitionId(903),
        [FeatureId(9301), FeatureId(9302)],
        OccurrenceId(903),
        ["wall C", "post profile", "post extrusion", "wall C"],
        Vec3::new(2000.0, 0.0, 0.0),
        Vec3::new(300.0, 200.0, 3000.0),
    );
    app.document
        .apply_batch(&CommandBatch::new(post.commands()[1..3].to_vec()))
        .unwrap();
    let snapshot = app.document.current();
    assert!(
        ketchup_model::exact_product::exact_body_terminal_features(&snapshot, DefinitionId(903))
            .is_err(),
        "the fixture must make the part's bodies unresolvable"
    );
    let error = app.visible_drawing_solids(&snapshot).unwrap_err();
    // Review 2026-10-19 P3 (0c7c426): the cause was dropped and the part
    // reported as one waiting for its exact solid, which no wait would bring.
    let ProjectDrawingsError::UnresolvedBodies(part, cause) = &error else {
        panic!("the sheet must not leave wall C out: {error:?}");
    };
    assert_eq!(part, "wall C");
    assert!(
        matches!(
            cause,
            ketchup_model::exact_product::ExactProductError::ConflictingBodyTerminals { .. }
        ),
        "{cause:?}"
    );
    let text = app.project_drawings_error_text(&error);
    assert!(
        text.contains("wall C") && text.contains(&cause.to_string()),
        "{text}"
    );
}

/// Review 2026-11-04 r19 MF-161: the bodies of a definition are resolved
/// once for all its placements; one hidden placement met first, whose bodies
/// only help find ±0,000, must not let a drawn one of the same part through
/// without its bodies.
#[test]
fn a_hidden_placement_met_first_does_not_let_unresolved_bodies_through() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 903, "wall C", 0.0);
    let post = crate::app::drawing::create_box_batch(
        DefinitionId(903),
        [FeatureId(9301), FeatureId(9302)],
        OccurrenceId(903),
        ["wall C", "post profile", "post extrusion", "wall C"],
        Vec3::new(2000.0, 0.0, 0.0),
        Vec3::new(300.0, 200.0, 3000.0),
    );
    let mut commands = post.commands()[1..3].to_vec();
    commands.push(CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(900),
        definition_id: DefinitionId(903),
        name: "wall C hidden".to_owned(),
        transform: Transform::from_translation(0.0, 5000.0, 0.0).unwrap(),
        parent: None,
        tags: Default::default(),
        visible: false,
    });
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
    let snapshot = app.document.current();
    let names = snapshot
        .scene_query()
        .iter()
        .map(|occurrence| occurrence.occurrence_name.clone())
        .collect::<Vec<_>>();
    let at = |name: &str| names.iter().position(|named| named == name);
    assert!(
        at("wall C hidden") < at("wall C"),
        "the hidden placement is met first: {names:?}"
    );
    let error = app.visible_drawing_solids(&snapshot).unwrap_err();
    let ProjectDrawingsError::UnresolvedBodies(part, _) = &error else {
        panic!("the sheet must not leave wall C out: {error:?}");
    };
    assert_eq!(part, "wall C");
}

/// The plan cut height and the scale of the automatic format are document
/// settings, not constants: changing them moves the cut and the scale.
#[test]
fn the_plan_cut_height_and_the_automatic_scale_follow_the_sheet_settings() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    add_box(&mut app, 902, "wall B", 9000.0);
    // The floor the walls stand on: its top at 0.
    app.document
        .apply_batch(&crate::app::drawing::create_box_batch(
            DefinitionId(903),
            [FeatureId(9030), FeatureId(9031)],
            OccurrenceId(903),
            ["slab", "profile", "extrusion", "slab"],
            Vec3::new(0.0, 0.0, -200.0),
            Vec3::new(10_000.0, 3000.0, 200.0),
        ))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let plan_cut = |set: &DrawingSet| {
        views(set)
            .find(|summary| summary.view == ProjectView::Plan)
            .and_then(|summary| summary.cut_at_mm)
    };
    let default = app.project_drawings().unwrap();
    assert_eq!(plan_cut(&default), Some(1200.0));
    assert_eq!(default.scale, 50);

    let mut settings = app.sheet_settings();
    settings.plan_cut_above_floor_mm = Some(900);
    settings.coarsest_scale = Some(100);
    app.store_sheet_settings(settings);
    let stored = app.stored_sheet_settings().unwrap();
    assert_eq!(
        (stored.plan_cut_above_floor_mm, stored.coarsest_scale),
        (Some(900), Some(100))
    );
    let set = app.project_drawings().unwrap();
    assert_eq!(plan_cut(&set), Some(900.0));
    assert!(set.scale > 50 && set.scale <= 100, "{}", set.scale);
    assert!(
        set.sheets[0].format <= default.sheets[0].format,
        "{:?}",
        set.sheets[0].format
    );
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_the_house_sheet_has_plan_sections_and_elevations_of_the_visible_layers() {
    let worker = ketchup_application::evaluation::exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "tiny-house.star".into(),
            source: HOUSE.into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    app.headless_force_exact_worker_path(&worker);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    step_until(
        &mut harness,
        Duration::from_secs(300),
        "exact house never finished",
        |app| app.exact.task.is_none() && app.exact.source.is_some(),
    );

    let concept = harness.state().project_drawings().unwrap();
    for view in ProjectView::ALL {
        assert!(
            views(&concept).any(|summary| summary.view == view),
            "{view:?} missing"
        );
    }
    let texts = texts(&concept);
    for key in [
        "drawings-view-longitudinal",
        "drawings-view-cross",
        "drawings-view-front",
        "drawings-sheet-sections",
        "drawings-sheet-elevations",
        "title-field-client",
    ] {
        let title = harness.state().catalog.text(key);
        assert!(
            texts.iter().any(|text| text.contains(title.as_str())),
            "{key} missing"
        );
    }
    assert!(
        texts.contains(&"tiny-house.star"),
        "the project defaults to the document"
    );
    for view in [
        ProjectView::Plan,
        ProjectView::LongitudinalSection,
        ProjectView::CrossSection,
    ] {
        assert!(cut_solids(&concept, view) > 0, "{view:?} cuts nothing");
    }
    // Permit roadmap WP-1.3: the plan's sides carry their chains, a facade with
    // windows all three, and each chain adds up to the overall size of its side.
    let plan = views(&concept)
        .find(|summary| summary.view == ProjectView::Plan)
        .unwrap();
    assert_eq!(
        plan.dimension_chains.len(),
        4,
        "{:?}",
        plan.dimension_chains
    );
    assert!(
        plan.dimension_chains
            .iter()
            .any(|side| side.chains.len() == 3),
        "{:?}",
        plan.dimension_chains
    );
    for side in &plan.dimension_chains {
        let overall = side.chains.last().unwrap();
        for chain in &side.chains {
            let total = chain.windows(2).map(|pair| pair[1] - pair[0]).sum::<f64>();
            assert!(
                (total - (overall[1] - overall[0])).abs() < 1e-6,
                "{side:?}: {chain:?}"
            );
            assert_eq!([chain[0], chain[chain.len() - 1]], [overall[0], overall[1]]);
        }
    }
    // Inside, each room measures its clear width and depth, within the walls.
    let [x, y] = [PlanSide::Bottom, PlanSide::Left].map(|side| {
        plan.dimension_chains
            .iter()
            .find(|chains| chains.side == side)
            .map(|chains| chains.chains.last().unwrap().clone())
            .unwrap()
    });
    assert!(
        [0, 1].into_iter().all(|axis| plan
            .room_dimensions
            .iter()
            .any(|room| (room.to[axis] - room.from[axis]).abs() > 0.0)),
        "{:?}",
        plan.room_dimensions
    );
    for room in &plan.room_dimensions {
        assert!(
            room.length() >= 300.0
                && [room.from, room.to].iter().all(|point| x[0] < point[0]
                    && point[0] < x[1]
                    && y[0] < point[1]
                    && point[1] < y[1]),
            "{room:?} outside {x:?} {y:?}"
        );
    }

    let app = harness.state_mut();
    let tag = app
        .document
        .current()
        .tags()
        .find(|tag| tag.name() == "koncept")
        .map(|tag| tag.id())
        .unwrap();
    assert!(app.set_tag_visibility(tag, false));
    let construction = app.project_drawings().unwrap();
    let (all, without_concept) = (
        cut_solids(&concept, ProjectView::Plan),
        cut_solids(&construction, ProjectView::Plan),
    );
    assert!(
        without_concept > 50 && without_concept < all,
        "hiding the concept layer leaves the studs and layers: {without_concept} of {all}"
    );

    // The title block and format the user sets are kept in the document.
    assert!(!app.drawings.unsaved, "drawing the sheet changes nothing");
    let mut settings = app.sheet_settings();
    settings.format = Some(SheetFormat::A0);
    settings
        .title_block
        .insert(TitleField::Client, "Ján Novák".to_owned());
    app.store_sheet_settings(settings);
    assert!(app.drawings.unsaved && app.is_dirty());
    assert_eq!(
        app.stored_sheet_settings().unwrap().title_block[&TitleField::Client],
        "Ján Novák"
    );

    let path = std::env::temp_dir().join(format!("ketchup-drawings-{}.pdf", std::process::id()));
    assert!(app.export_project_drawings_to(&path));
    let written = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert!(written.starts_with(b"%PDF-"));
    assert!(written.windows(10).any(|window| window == b"/FontFile2"));
    let set = app.project_drawings().unwrap();
    for sheet in &set.sheets {
        assert_eq!(sheet.format, SheetFormat::A0);
        assert!(sheet.page.texts().any(|text| text == "Ján Novák"));
        assert!(sheet.page.texts().any(|text| text == "A0"));
    }
    assert!(
        app.digest.contains(&path.display().to_string()),
        "{}",
        app.digest
    );
}

/// WP-1.2: every solid the sheets of both houses cut is drawn with its
/// material's hatch, none as a shade — read from the solids the sheet is
/// drawn from, not from the program's parts.
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_every_drawn_solid_of_both_houses_has_its_hatch() {
    let worker = ketchup_application::evaluation::exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    for (file_name, source) in [
        ("tiny-house.star", HOUSE),
        (
            "house-project.star",
            include_str!("../../../../examples/programs/house-project.star"),
        ),
    ] {
        let mut app = KetchupApp::new();
        app.apply_program_source(
            ketchup_model::document::RuleProgramSource {
                variants: Default::default(),
                file_name: file_name.into(),
                source: source.into(),
                overrides: BTreeMap::new(),
            },
            true,
        )
        .unwrap();
        app.headless_force_exact_worker_path(&worker);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(Vec2::new(1600.0, 1200.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        step_until(
            &mut harness,
            Duration::from_secs(900),
            "exact house never finished",
            |app| app.exact.task.is_none() && app.exact.source.is_some(),
        );
        let app = harness.state();
        let solids = app.visible_drawing_solids(&app.document.current()).unwrap();
        let unhatched = solids
            .iter()
            .filter(|solid| solid.hatch.is_none())
            .map(|solid| solid.name.as_str())
            .collect::<Vec<_>>();
        assert!(solids.len() > 100, "{file_name}: {} solids", solids.len());
        assert!(
            unhatched.is_empty(),
            "{file_name}: {} of {} drawn solids have no hatch: {:?}",
            unhatched.len(),
            solids.len(),
            &unhatched[..unhatched.len().min(40)]
        );

        // And the sheet keeps them: no cut of a view falls back to its shade (a
        // fill other than the black of a solid hatch) and every view that cuts
        // draws hatch lines. Read from the DXF page, whose runs are placed.
        let set = harness.state_mut().project_drawings().unwrap();
        let mut cut_views = 0;
        let mut shaded = Vec::new();
        for sheet in &set.sheets {
            for placed in &sheet.placed {
                let run = |role: MarkRole| {
                    placed
                        .marks
                        .iter()
                        .filter(move |(of, _)| *of == role)
                        .flat_map(|(_, range)| &sheet.lines.marks[range.clone()])
                };
                if run(MarkRole::Cut).next().is_none() {
                    continue;
                }
                cut_views += 1;
                let fallen_back = run(MarkRole::Cut)
                    .filter(|mark| matches!(mark, Mark::Fill { color, .. } if *color != [0, 0, 0]))
                    .count();
                if fallen_back > 0 || run(MarkRole::Hatch).next().is_none() {
                    shaded.push(format!("{} {:?}", sheet.title, placed.view));
                }
            }
        }
        assert!(cut_views >= 3, "{file_name}: {cut_views} views cut");
        assert!(
            shaded.is_empty(),
            "{file_name}: views that drop a hatch to its shade: {shaded:?}"
        );
    }
}

/// A plate tapped M8 from its top and an M8 × 40 bolt lying along x.
const BOLTED: &str = "p = box('plate', (60, 40, 20))\n\
    hole(p, 'z+', at = (10, 10), diameter = 6.8, depth = 17, id = 'a', thread = ('M8', 10))\n\
    bolt('s', 'M8', 40, at = (100, 10, 5), axis = (1, 0, 0))\n";

/// Threads reach the sheet as ISO 6410 lines: the tapped hole's root at its
/// major diameter, the bolt's at its minor one, placed in the world; and the
/// sheet waits for the program rather than leaving the bolt's thread out.
#[test]
fn tapped_holes_and_bolts_are_drawn_with_their_threads() {
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "bolted.star".into(),
        source: BOLTED.into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let solids = app.visible_drawing_solids(&app.document.current()).unwrap();
    let threads = |name: &str| {
        solids
            .iter()
            .filter(|solid| solid.name == name)
            .flat_map(|solid| solid.threads.clone())
            .collect::<Vec<_>>()
    };
    let close = |left: [f64; 3], right: [f64; 3]| {
        (0..3).all(|axis| (left[axis] - right[axis]).abs() < 1e-6)
    };

    let [hole] = threads("plate").try_into().unwrap();
    assert!(hole.internal);
    assert!(close(hole.start_mm, [10.0, 10.0, 20.0]) && close(hole.direction, [0.0, 0.0, -1.0]));
    assert!((hole.length_mm - 10.0).abs() < 1e-9);
    assert!((hole.root_diameter_mm - 8.0).abs() < 1e-9);

    let [bolt] = threads("s").try_into().unwrap();
    assert!(!bolt.internal);
    assert!(close(bolt.start_mm, [60.0, 10.0, 5.0]) && close(bolt.direction, [1.0, 0.0, 0.0]));
    assert!((bolt.length_mm - 40.0).abs() < 1e-9);
    assert!((bolt.major_diameter_mm - 8.0).abs() < 1e-9);
    assert!((bolt.root_diameter_mm - (8.0 - 1.226_869 * 1.25)).abs() < 1e-9);

    let set = app.project_drawings().unwrap();
    let thin = marks(&set)
        .filter(|mark| {
            matches!(mark, Mark::Line { stroke, .. }
                if (stroke.width_mm - 0.13).abs() < 1e-9)
        })
        .count();
    assert!(thin > 0, "the sheet draws no thread root lines");

    app.program_evaluations.forget();
    assert!(matches!(
        app.project_drawings(),
        Err(ProjectDrawingsError::ProgramPlanning)
    ));
    app.program_evaluations.get_blocking(&program).unwrap();
    assert!(app.project_drawings().is_ok());
}

/// A 4 m wall with a door and two equal windows cut into it.
const WALLED: &str = "wall = box('wall', (4000, 200, 2600))\n\
    door('entry', (0, 200, 0), (1, 0, 0), (0, 0, 1), 200, 200, 0, 900, 2100, cut = wall)\n\
    window('win', (0, 200, 0), (1, 0, 0), (0, 0, 1), 200, 1400, 900, 1200, 1250, cut = wall)\n\
    window('win 2', (0, 200, 0), (1, 0, 0), (0, 0, 1), 200, 2750, 900, 1200, 1250, cut = wall)\n";

/// R9-C step 14: the plan marks each window and door, a mark per type, and
/// the set's last sheet lists every type with the designation and count of
/// its row in the hardware list; each sheet also goes out as a DXF.
#[test]
fn the_plan_marks_each_opening_and_the_schedule_sheet_is_the_hardware_list() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "walled.star".into(),
        source: WALLED.into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let set = app.project_drawings().unwrap();

    let mark = |kind: &str| {
        app.catalog.format(
            &format!("drawings-mark-{kind}"),
            &BTreeMap::from([("number", "1".to_owned())]),
        )
    };
    let (door, window) = (mark("door"), mark("window"));
    assert_eq!(
        set.sheets[0].openings,
        [door.clone(), window.clone(), window.clone()]
    );
    for page in [&set.sheets[0].page, &set.sheets[0].lines] {
        let count = |wanted: &str| page.texts().filter(|text| *text == wanted).count();
        assert_eq!((count(&door), count(&window)), (1, 2));
    }

    let schedule = set.sheets.last().unwrap();
    assert_eq!(schedule.kind, SheetKind::Openings);
    assert_eq!(schedule.number, set.sheets.len());
    let total = format!("{0} / {0}", set.sheets.len());
    let texts = schedule.page.texts().collect::<Vec<_>>();
    assert!(texts.contains(&total.as_str()), "{texts:?}");
    let evaluated = app.program_evaluations.get_blocking(&program).unwrap();
    let hardware = ketchup_program::bom(&evaluated.model).hardware;
    assert_eq!(hardware.len(), 2, "{hardware:?}");
    for row in &hardware {
        let at = texts
            .iter()
            .position(|text| *text == row.item)
            .unwrap_or_else(|| panic!("{} not in the schedule: {texts:?}", row.item));
        assert_eq!(texts[at + 1], row.count.to_string(), "{}", row.item);
    }
    assert_eq!(set.dxf().unwrap().len(), set.sheets.len());
}

/// A 3 m timber-frame wall panel sheathed with OSB, a window 900 x 1200 in it.
const PANEL: &str = "buildup('wall S', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3000, height = 2500,\n\
    layers = [{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625},\n\
              {'name': 'osb', 'thickness': 15, 'material': 'OSB'}],\n\
    openings = [(1000, 800, 900, 1200)])\n";

/// WP-1.7: a wall the program builds in two buildup() calls, plasterboard and a frame
/// filled with wool, then a facade board outside it, is one build-up where the cross
/// section cuts it, read from the facade in, each layer by the material of the program's
/// part; the slab inside it is none.
#[test]
fn the_cross_section_calls_out_a_wall_built_in_two_parts_as_one_build_up() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let source = "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3000, height = 2500,\n\
        layers = [{'name': 'board', 'thickness': 12.5, 'material': 'plasterboard'},\n\
                  {'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625,\n\
                   'infill': 'mineral wool'}])\n\
        buildup('facade', (0, -152.5, 0), (1, 0, 0), (0, 0, 1), 3000, height = 2500,\n\
        layers = [{'name': 'boards', 'thickness': 30, 'material': 'wood fibre board'}])\n\
        extrude('slab', profile = [[0, 0], [3000, 0], [3000, 3000], [0, 3000]], distance = 200,\n\
        material = 'concrete')\n";
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "wall.star".into(),
        source: source.to_owned(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let set = app.project_drawings().unwrap();
    let sections = set
        .sheets
        .iter()
        .find(|sheet| sheet.kind == SheetKind::Sections)
        .expect("a sheet of sections");
    let [buildup] = sections.buildups.as_slice() else {
        panic!("{:#?}", sections.buildups);
    };
    let layers = buildup
        .layers
        .iter()
        .map(|layer| (layer.material.as_str(), layer.thickness_mm))
        .collect::<Vec<_>>();
    assert_eq!(layers.len(), 3, "{layers:?}");
    assert_eq!(layers[0], ("wood fibre board", 30.0));
    // The cut passes through a stud or the wool between two.
    assert!(
        ["mineral wool", "C24"].contains(&layers[1].0) && layers[1].1 == 140.0,
        "{layers:?}"
    );
    assert_eq!(layers[2], ("plasterboard", 12.5));
    assert_eq!(buildup.tag, "S1");
}

/// R9-C step 17: with stock for its materials, the set ends (before any
/// schedule) with the cutting plans: every bar and sheet of the report's plan
/// captioned, and every piece on it labelled or listed as too small.
#[test]
fn the_set_carries_a_cutting_plan_of_every_material_with_stock() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let mut app = KetchupApp::new();
    // The OSB laid from whole boards (capability review run 349): without
    // "sheet" its wall-high columns fit no sheet and were all left unplanned.
    // On the documented stock with its default trim (run 352): the boards as
    // long as the sheet keep its factory edges.
    let panel = PANEL.replace(
        "'material': 'OSB'}",
        "'material': 'OSB', 'sheet': (1250, 2500), 'grain': 'v'}",
    );
    let source = format!(
        "{panel}bar_stock('C24', [3000, 5000])\nsheet_stock('OSB', [(2500, 1250)], grain = True)\n"
    );
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "panel.star".into(),
        source,
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let set = app.project_drawings().unwrap();
    let evaluated = app.program_evaluations.get_blocking(&program).unwrap();
    let plans = ketchup_program::bom(&evaluated.model).cutting;
    assert_eq!(
        plans
            .iter()
            .map(|plan| plan.material.as_str())
            .collect::<Vec<_>>(),
        ["C24", "OSB"],
        "{plans:#?}"
    );
    let osb = &plans[1];
    assert_eq!(osb.unplaced, [], "{osb:#?}");
    let sawn = osb
        .layouts
        .iter()
        .flat_map(|layout| &layout.pieces)
        .map(|piece| piece.size_mm[0] * piece.size_mm[1])
        .sum::<f64>();
    assert!(
        (sawn - (3000.0 * 2500.0 - 900.0 * 1200.0)).abs() < 1e-3,
        "{sawn}"
    );

    let kinds = set
        .sheets
        .iter()
        .map(|sheet| sheet.kind)
        .collect::<Vec<_>>();
    let first = kinds
        .iter()
        .position(|kind| matches!(kind, SheetKind::Cutting { .. }))
        .unwrap_or_else(|| panic!("no cutting plan: {kinds:?}"));
    assert!(
        matches!(kinds[first - 1], SheetKind::Shop { .. }),
        "{kinds:?}"
    );
    let total = format!("{0} / {0}", set.sheets.len());
    for (index, plan) in plans.iter().enumerate() {
        let sheets = set
            .sheets
            .iter()
            .filter(|sheet| matches!(sheet.kind, SheetKind::Cutting { plan, .. } if plan == index))
            .collect::<Vec<_>>();
        assert!(!sheets.is_empty(), "{}", plan.material);
        assert!(
            sheets[0].title.contains(&plan.material),
            "{}",
            sheets[0].title
        );
        let summaries = sheets
            .iter()
            .map(|sheet| sheet.cutting.clone().unwrap())
            .collect::<Vec<_>>();
        let captions = summaries
            .iter()
            .map(|summary| summary.stock.len())
            .sum::<usize>();
        assert_eq!(captions, plan.layouts.len(), "{}", plan.material);
        let pieces = plan
            .layouts
            .iter()
            .map(|layout| layout.pieces.len())
            .sum::<usize>();
        let shown = summaries
            .iter()
            .map(|summary| summary.labels + summary.unlabelled.len())
            .sum::<usize>();
        assert_eq!(shown, pieces, "{}", plan.material);
        // Every piece of the plan is labelled with its part name somewhere.
        let texts = sheets
            .iter()
            .flat_map(|sheet| sheet.page.texts())
            .collect::<Vec<_>>();
        for piece in plan.layouts.iter().flat_map(|layout| &layout.pieces) {
            let named = texts
                .iter()
                .any(|text| text.starts_with(&format!("{} ", piece.part)))
                || summaries.iter().any(|summary| {
                    summary
                        .unlabelled
                        .iter()
                        .any(|label| label.starts_with(&format!("{} ", piece.part)))
                });
            assert!(named, "{} is not on the plan", piece.part);
        }
    }
    let last = set.sheets.last().unwrap();
    assert!(
        last.page.texts().any(|text| text == total),
        "numbered n / N"
    );
    assert_eq!(set.dxf().unwrap().len(), set.sheets.len());
}

/// R9-C step 15: the set has a shop drawing of the panel. Every piece carries
/// its position number, the running dimensions give the edges of every stud
/// and of the window, and the table counts each position as the program does.
#[test]
fn a_panel_has_a_shop_drawing_dimensioning_its_studs_and_its_window() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "panel.star".into(),
        source: PANEL.into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let set = app.project_drawings().unwrap();
    let evaluated = app.program_evaluations.get_blocking(&program).unwrap();
    let model = &evaluated.model;

    let shops = set
        .sheets
        .iter()
        .filter(|sheet| matches!(sheet.kind, SheetKind::Shop { .. }))
        .collect::<Vec<_>>();
    let [sheet] = shops[..] else {
        panic!(
            "one shop drawing: {:?}",
            set.sheets.iter().map(|s| s.kind).collect::<Vec<_>>()
        )
    };
    assert!(sheet.title.contains("wall S"), "{}", sheet.title);
    // The OSB covers the framing on the side the sheet looks at, so it has a
    // view of its own beside the framing's, which would otherwise be hidden.
    assert_eq!(
        sheet
            .views
            .iter()
            .map(|view| view.title.clone())
            .collect::<Vec<_>>(),
        [sheet.title.clone(), format!("{} - OSB", sheet.title)]
    );
    let shop = sheet.shop.as_ref().unwrap();
    let pieces = model
        .parts
        .iter()
        .filter(|part| part.name.starts_with("wall S/"))
        .collect::<Vec<_>>();
    assert_eq!(shop.marks.len(), pieces.len());
    let edges = |axis: usize, piece: &str| {
        pieces
            .iter()
            .filter(|part| part.name.contains(piece))
            .flat_map(|part| {
                let (min, max) = part.world_bounds();
                [min[axis].round(), max[axis].round()]
            })
            .collect::<Vec<_>>()
    };
    let studs = edges(0, "/stud ");
    assert!(studs.len() >= 10, "{studs:?}");
    for edge in studs.iter().chain(&[1000.0, 1900.0]) {
        assert!(
            shop.across.contains(edge),
            "{edge} not in {:?}",
            shop.across
        );
    }
    for edge in edges(2, "/header ")
        .iter()
        .chain(&edges(2, "/sill "))
        .chain(&[800.0, 2000.0])
    {
        assert!(shop.up.contains(edge), "{edge} not in {:?}", shop.up);
    }

    let positions = ketchup_program::shop_drawing::shop_drawings(model);
    let [drawing] = &positions[..] else {
        panic!("{positions:?}")
    };
    assert_eq!(
        drawing
            .positions
            .iter()
            .map(|position| position.parts.len())
            .sum::<usize>(),
        pieces.len()
    );
    let texts = sheet.page.texts().collect::<Vec<_>>();
    // Each table row: position, material, size, count.
    for (index, position) in drawing.positions.iter().enumerate() {
        let row = [
            position.mirror_of.map_or_else(
                || (index + 1).to_string(),
                |mirrored| format!("{} (mirror of {mirrored})", index + 1),
            ),
            position.material.clone(),
            position
                .dimensions_mm
                .map(|value| format!("{:.0}", value.round()))
                .join(" x "),
            position.parts.len().to_string(),
        ];
        assert!(
            texts.windows(4).any(|cells| *cells == row),
            "{row:?} not in {texts:?}"
        );
    }
    assert_eq!(set.dxf().unwrap().len(), set.sheets.len());
}

/// An M5 × 10 bolt 7.3 mm into a plate tapped M5 10 mm deep, turned 37°.
const SCREWED: &str = "p = box('plate', (20, 20, 12))\n\
    hole(p, 'z+', at = (10, 10), depth = 12, through = True, id = 'a', thread = ('M5', 10))\n\
    s = bolt('s', 'M5', 10, at = (10, 10, 14.7))\n\
    place(s, origin = (10, 10, 14.7), z = (0, 0, 1), x = (0.7986355100472928, 0.6018150231520483, 0))\n";

/// Corners of `solids` named `name` inside a thread's groove on the axis
/// x = y = 10: between `radii` from it, within `heights` along it.
fn in_groove(
    solids: &[ketchup_manufacturing::project_drawings::DrawingSolid],
    name: &str,
    radii: (f64, f64),
    heights: (f64, f64),
) -> usize {
    solids
        .iter()
        .filter(|solid| solid.name == name)
        .flat_map(|solid| solid.triangles.iter().flatten())
        .filter(|[x, y, z]| {
            let radius = (x - 10.0).hypot(y - 10.0);
            radius > radii.0 && radius < radii.1 && *z > heights.0 && *z < heights.1
        })
        .count()
}

/// The 0.25 mm (thin) lines of a set (the solids' edges) and its filled faces.
fn edge_lines_and_faces(set: &DrawingSet) -> [usize; 2] {
    let count = |wanted: fn(&Mark) -> bool| marks(set).filter(|mark| wanted(mark)).count();
    [
        count(
            |mark| matches!(mark, Mark::Line { stroke, .. } if (stroke.width_mm - 0.25).abs() < 1e-9),
        ),
        count(|mark| matches!(mark, Mark::Fill { .. })),
    ]
}

/// A modelled thread is drawn by ISO 6410 exactly as a cosmetic one, not with
/// the edges of its helix: the sheet of the screwed bolt is the same in both
/// modes, while the modelled bodies' own triangles carry the grooves.
#[test]
fn modelled_threads_draw_the_same_sheet_as_cosmetic_ones_without_helix_edges() {
    use ketchup_manufacturing::project_drawings::{
        DrawingSetOptions, PlanSheet, drawing_set, storeys,
    };
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "screwed.star".into(),
        source: SCREWED.into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    app.program_evaluations.get_blocking(&program).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let cosmetic = app.project_drawings().unwrap();
    let cosmetic_solids = app.visible_drawing_solids(&app.document.current()).unwrap();

    assert!(app.set_modeled_threads(true));
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let snapshot = app.document.current();
    assert!(snapshot.modeled_threads());
    let modeled = app.project_drawings().unwrap();
    let drawn = app.visible_drawing_solids(&snapshot).unwrap();
    // The bodies as the exact kernel modelled them, grooves and all.
    let packages = app.exact.results.body_values(&snapshot).unwrap();
    let grooved = drawn
        .iter()
        .cloned()
        .map(|mut solid| {
            let occurrence = snapshot
                .scene_query()
                .into_iter()
                .find(|occurrence| occurrence.occurrence_name == solid.name)
                .unwrap();
            let (_, package) = packages
                .iter()
                .find(|(key, _)| key.definition_id == occurrence.definition_id)
                .unwrap();
            let vertices = package.vertices();
            solid.triangles = package
                .triangles()
                .iter()
                .map(|triangle| {
                    triangle.vertex_indices.map(|index| {
                        occurrence
                            .transform
                            .transform_point(vertices[index as usize].position_mm)
                    })
                })
                .collect();
            solid.faces = (0..package.triangles().len())
                .map(|index| package.triangle_face_ordinal(index).unwrap())
                .collect();
            solid
        })
        .collect::<Vec<_>>();

    // M5 × 0.8: the bolt's root at 2.01 mm from the axis, its crest at 2.5;
    // the hole's bore at 2.1 (4.2 drill), its 6H root at 2.5 or a little
    // past. The thread runs down the bolt's shank from z = 14.7 and down the
    // hole from z = 12.
    let bolt = ((2.05, 2.45), (5.2, 14.2));
    let hole = ((2.12, 2.6), (2.5, 11.5));
    for (solids, grooves) in [(&cosmetic_solids, false), (&drawn, false), (&grooved, true)] {
        for (part, (radii, heights)) in [("s", bolt), ("plate", hole)] {
            assert_eq!(
                in_groove(solids, part, radii, heights) > 0,
                grooves,
                "{part}: grooves {grooves}"
            );
        }
    }
    assert!(
        cosmetic == modeled,
        "the modelled sheet differs: {} vs {} marks, {:?} vs {:?} edge lines and faces",
        marks(&cosmetic).count(),
        marks(&modeled).count(),
        edge_lines_and_faces(&cosmetic),
        edge_lines_and_faces(&modeled)
    );
    let info = ketchup_model::sheet_pdf::PdfInfo::default();
    assert!(cosmetic.pdf(&info) == modeled.pdf(&info), "the PDFs differ");
    // Drawn from the grooved bodies, the sheet would carry the edges of the
    // helix (the facets of its flanks no longer go on paper, VRAT-10).
    let options = DrawingSetOptions {
        plans: storeys(&drawn, 1200.0)
            .into_iter()
            .map(|storey| PlanSheet {
                storey,
                view_title: String::new(),
                sheet_title: String::new(),
            })
            .collect(),
        ..DrawingSetOptions::default()
    };
    let [plain_edges, plain_faces] = edge_lines_and_faces(&drawing_set(&drawn, &options).unwrap());
    let [helix_edges, helix_faces] =
        edge_lines_and_faces(&drawing_set(&grooved, &options).unwrap());
    assert!(
        helix_edges > plain_edges,
        "edges {helix_edges} vs {plain_edges}, faces {helix_faces} vs {plain_faces}"
    );
}

/// Evaluating modelled threads makes only the grooved bodies: their cosmetic
/// form is made when a sheet is drawn, so without an exact worker then the
/// sheet is refused (naming the part), and with one it draws.
#[test]
fn modelled_threads_are_made_cosmetic_only_when_a_sheet_is_drawn() {
    let mut app = KetchupApp::new();
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "screwed.star".into(),
        source: SCREWED.into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program.clone(), true).unwrap();
    app.program_evaluations.get_blocking(&program).unwrap();
    assert!(app.set_modeled_threads(true));
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let snapshot = app.document.current();
    // Each evaluated body is the grooved one and nothing more.
    let drawn = app.visible_drawing_solids(&snapshot).unwrap();
    let mut grooved_bodies = 0;
    for (_, package) in app.exact.results.body_values(&snapshot).unwrap() {
        let ketchup_model::exact_product::ExactBodyPackage::Graph(package) = &**package else {
            panic!("a program part is a graph body");
        };
        if package.graph.without_thread_grooves().unwrap().is_some() {
            grooved_bodies += 1;
            assert!(
                drawn
                    .iter()
                    .all(|solid| solid.triangles.len() != package.triangles.len()),
                "a sheet draws the cosmetic body, not the evaluated one"
            );
        }
    }
    assert_eq!(grooved_bodies, 2);

    let worker = app.exact.worker_path.clone();
    app.exact.worker_path = Some(std::env::temp_dir().join("no-such-exact-worker.exe"));
    let Err(ProjectDrawingsError::CosmeticThreads(part, _)) = app.project_drawings() else {
        panic!("a sheet of modelled threads needs the exact worker");
    };
    assert!(part == "plate" || part == "s", "{part}");
    app.exact.worker_path = worker;
    assert!(app.project_drawings().is_ok());
}

/// Review 2026-10-18 UI-12: editing one field of the title block in the
/// window kept the project name, the sheet title in the window's language and
/// today's date in the document too, so every later sheet carried them; and
/// a default that changed (another language, Save As, midnight) was kept as
/// an edit. Only what the user wrote is kept; defaults are filled in when a
/// sheet is drawn, and a field still showing one follows it.
#[test]
fn the_title_block_keeps_only_what_the_user_wrote_and_defaults_follow_the_document() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(
            |context, app: &mut KetchupApp| app.ui(context),
            KetchupApp::new(),
        );
    harness.state_mut().open_project_drawings_window();
    harness.step();
    assert!(!harness.state().drawings.unsaved, "opening changes nothing");

    harness
        .state_mut()
        .drawings
        .editing
        .title_block
        .insert(TitleField::Author, "Peter".to_owned());
    harness.step();
    let stored = |app: &KetchupApp| app.stored_sheet_settings().unwrap().title_block;
    assert_eq!(
        stored(harness.state()),
        BTreeMap::from([(TitleField::Author, "Peter".to_owned())])
    );
    assert!(harness.state().drawings.unsaved);

    harness
        .state_mut()
        .set_ui_language(crate::language::UiLanguage::Slovak);
    harness.state_mut().file.path = Some(PathBuf::from("Rodinný dom.ketchup"));
    harness.step();
    let app = harness.state();
    assert_eq!(
        stored(app),
        BTreeMap::from([(TitleField::Author, "Peter".to_owned())])
    );
    let shown = &app.drawings.editing.title_block;
    assert_eq!(shown[&TitleField::Project], "Rodinný dom");
    assert_eq!(
        shown[&TitleField::Drawing],
        app.catalog.text("drawings-default-sheet")
    );
    let drawn = app.sheet_settings().title_block;
    assert_eq!(drawn[&TitleField::Project], "Rodinný dom");
    assert_eq!(drawn[&TitleField::Author], "Peter");

    // A field the user wrote over its default is kept.
    harness
        .state_mut()
        .drawings
        .editing
        .title_block
        .insert(TitleField::Project, "Dom Novák".to_owned());
    harness.step();
    assert_eq!(stored(harness.state())[&TitleField::Project], "Dom Novák");
}

/// Permit roadmap WP-1.8: the window offers the free fields of the sheet
/// language's title block template under the template's labels, and the
/// document keeps what the user writes in them.
#[test]
fn the_drawings_window_offers_the_templates_free_fields_and_keeps_them() {
    use egui_kittest::kittest::Queryable;
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1400.0))
        .build_state(
            |context, app: &mut KetchupApp| app.ui(context),
            KetchupApp::new(),
        );
    harness.state_mut().open_project_drawings_window();
    harness.state_mut().drawings.editing.language = Some(SheetLanguage::Slovak);
    harness.step();
    harness.get_by_label("Parcela č.");
    harness.get_by_label("Katastrálne územie");
    harness
        .state_mut()
        .drawings
        .editing
        .free_fields
        .insert("parcel".to_owned(), "1234/5".to_owned());
    harness.step();
    let stored = harness.state().stored_sheet_settings().unwrap();
    assert_eq!(stored.free_fields["parcel"], "1234/5");

    harness.state_mut().drawings.editing.language = Some(SheetLanguage::English);
    harness.step();
    harness.get_by_label("Parcel no.");
    assert!(harness.query_by_label("Parcela č.").is_none());

    // The office's own template kept in the document offers its free fields
    // (capability review run 1630).
    let office = r#"{"schema": "ketchup.title-block.v1", "name": "Office",
        "free_fields": [{"key": "permit", "label": "Case no."}],
        "rows": [{"height_mm": 10, "cells": [
            {"field": "project", "width_mm": 120}, {"field": "permit", "width_mm": 60}]},
            {"height_mm": 12, "cells": [
            {"field": "drawing", "width_mm": 140}, {"field": "sheet", "width_mm": 40}]}]}"#;
    harness.state_mut().drawings.editing.title_template = Some(office.to_owned());
    harness.step();
    harness.get_by_label("Case no.");
    harness.get_by_label("Office");
    assert!(harness.query_by_label("Parcel no.").is_none());
    assert_eq!(
        harness
            .state()
            .stored_sheet_settings()
            .unwrap()
            .title_template
            .as_deref(),
        Some(office)
    );
}

/// Měchenice MECH-5: the user picks the language of the drawings in the
/// window; the document keeps it, and the sheet title left at its default
/// follows into that language instead of being kept in the window's.
#[test]
fn the_drawings_window_keeps_the_sheet_language_and_the_default_title_follows_it() {
    use egui_kittest::kittest::Queryable;
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(
            |context, app: &mut KetchupApp| app.ui(context),
            KetchupApp::new(),
        );
    harness.state_mut().open_project_drawings_window();
    harness.step();
    let label = harness.state().catalog.text("drawings-language");
    harness.get_by_label(&label);

    harness.state_mut().drawings.editing.language = Some(SheetLanguage::Czech);
    harness.step();
    let app = harness.state();
    let stored = app.stored_sheet_settings().unwrap();
    assert_eq!(stored.language, Some(SheetLanguage::Czech));
    assert!(stored.title_block.is_empty(), "{:?}", stored.title_block);
    assert_eq!(
        app.drawings.editing.title_block[&TitleField::Drawing],
        "Projektová dokumentace"
    );
    assert_eq!(
        app.sheet_settings().title_block[&TitleField::Drawing],
        "Projektová dokumentace"
    );
    assert!(app.drawings.unsaved);
}

/// Měchenice MECH-6: the sections the window exports mark the floor, the top
/// and the underside of the slab (review 2026-11-04 MF-141), with a decimal comma on Czech and Slovak sheets (+2,500) and a point
/// on English ones, whatever the window's language.
#[test]
fn the_level_marks_take_the_decimal_separator_of_the_sheet_language() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    // The floor the wall stands on: its top at 0.
    app.document
        .apply_batch(&crate::app::drawing::create_box_batch(
            DefinitionId(903),
            [FeatureId(9030), FeatureId(9031)],
            OccurrenceId(903),
            ["slab", "profile", "extrusion", "slab"],
            Vec3::new(0.0, 0.0, -200.0),
            Vec3::new(3000.0, 3000.0, 200.0),
        ))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    for (language, levels) in [
        (SheetLanguage::Czech, ["-0,200", "±0,000", "+2,500"]),
        (SheetLanguage::Slovak, ["-0,200", "±0,000", "+2,500"]),
        (SheetLanguage::English, ["-0.200", "±0.000", "+2.500"]),
    ] {
        let mut settings = app.sheet_settings();
        settings.language = Some(language);
        app.store_sheet_settings(settings);
        let set = app.project_drawings().unwrap();
        let section = views(&set)
            .find(|summary| summary.view == ProjectView::LongitudinalSection)
            .unwrap();
        assert_eq!(section.levels, levels, "{language:?}");
    }
}

/// Review 2026-11-04 MF-141: ±0,000 was the floor of the drawn bodies, so
/// hiding the floor slab moved it without a word. It is the ground floor of
/// every body, shown or not, or the height the sheet settings give.
#[test]
fn hiding_the_floor_slab_does_not_move_zero_and_the_sheet_can_set_it() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    // A slab beside the wall, its top 300 mm up: the ground floor.
    app.document
        .apply_batch(&crate::app::drawing::create_box_batch(
            DefinitionId(903),
            [FeatureId(9030), FeatureId(9031)],
            OccurrenceId(903),
            ["slab", "profile", "extrusion", "slab"],
            Vec3::new(2000.0, 0.0, 0.0),
            Vec3::new(3000.0, 3000.0, 300.0),
        ))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let levels = |app: &KetchupApp| {
        let set = app.project_drawings().unwrap();
        views(&set)
            .find(|summary| summary.view == ProjectView::LongitudinalSection)
            .unwrap()
            .levels
            .clone()
    };
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Czech);
    app.store_sheet_settings(settings);
    let shown = ["-0,300", "±0,000", "+2,200"];
    assert_eq!(levels(&app), shown);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility {
                id: OccurrenceId(903),
                visible: false,
            },
        ]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(levels(&app), shown, "the slab hidden");

    let mut settings = app.sheet_settings();
    settings.zero_level_mm = Some(0);
    app.store_sheet_settings(settings);
    assert_eq!(levels(&app), ["±0,000", "+2,500"]);
}

/// The ground floor the drawings window shows, once its worker has found it.
fn found_zero(app: &KetchupApp) -> Result<f64, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = app.found_zero(&app.document.current()) {
            return found.map_err(|error| app.found_zero_error_text(&error));
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the ground floor found"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Review 2026-11-04 r19 MF-161: every body found ±0,000, hidden ones too,
/// so a terrain plate on a hidden layer was the largest level, the only
/// floor, and ±0,000 went to it. The bodies on hidden tags are left out; one
/// hidden by itself still counts (MF-141).
#[test]
fn a_terrain_on_a_hidden_tag_does_not_decide_zero() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    // The ground floor slab beside the wall, its top 300 mm up, and a
    // terrain 40 × 40 m with its top 500 mm down, on a hidden tag.
    for (id, name, corner, size) in [
        (
            903,
            "slab",
            Vec3::new(2000.0, 0.0, 0.0),
            Vec3::new(3000.0, 3000.0, 300.0),
        ),
        (
            904,
            "terrain",
            Vec3::new(-20_000.0, -20_000.0, -800.0),
            Vec3::new(40_000.0, 40_000.0, 300.0),
        ),
    ] {
        app.document
            .apply_batch(&crate::app::drawing::create_box_batch(
                DefinitionId(id),
                [FeatureId(id * 10), FeatureId(id * 10 + 1)],
                OccurrenceId(id),
                [name, "profile", "extrusion", name],
                corner,
                size,
            ))
            .unwrap();
    }
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateTag {
                id: TagId(77),
                name: "Terrain".into(),
                visible: true,
            },
            CanonicalCommand::SetOccurrenceTags {
                id: OccurrenceId(904),
                tags: std::collections::BTreeSet::from([TagId(77)]),
            },
        ]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(found_zero(&app), Ok(-500.0), "the terrain shown");
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetTagVisibility {
                id: TagId(77),
                visible: false,
            },
        ]))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(found_zero(&app), Ok(300.0), "the terrain's tag hidden");
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Czech);
    app.store_sheet_settings(settings);
    let set = app.project_drawings().unwrap();
    let section = views(&set)
        .find(|summary| summary.view == ProjectView::LongitudinalSection)
        .unwrap();
    assert_eq!(section.levels, ["-0,300", "±0,000", "+2,200"]);
}

/// Review 2026-11-04 r19 MF-161: with no exact solid to find it in, the
/// window offered 0 as the ground floor found, a ±0,000 from nothing. It
/// finds none and says why.
#[test]
fn no_ground_floor_is_found_without_the_exact_solids() {
    let app = KetchupApp::new();
    let found = found_zero(&app);
    let Err(reason) = found else {
        panic!("{found:?}");
    };
    assert_eq!(
        reason,
        app.project_drawings_error_text(&ProjectDrawingsError::NotEvaluated(vec![
            app.document.current().scene_query()[0]
                .occurrence_name
                .clone()
        ]))
    );
}

/// Review 2026-11-04 r19 MF-160: in a model in absolute heights (Bpv, every
/// floor about 245 m up) the ground floor found is the lowest floor, a
/// basement there, and the height the user set was held to ±200 m. The
/// window shows the floor it found, a set height starts from it, and any
/// height is kept.
#[test]
fn the_drawings_window_shows_the_found_zero_and_keeps_any_height() {
    use egui_kittest::kittest::Queryable;
    let mut app = KetchupApp::new();
    // Only the two floors, no starter box at z = 0.
    let starter = app
        .document
        .current()
        .occurrences()
        .map(|item| CanonicalCommand::DeleteOccurrence { id: item.id() })
        .collect();
    app.document
        .apply_batch(&CommandBatch::new(starter))
        .unwrap();
    for (id, name, top) in [(911, "basement", 242_000.0), (912, "ground", 245_300.0)] {
        app.document
            .apply_batch(&crate::app::drawing::create_box_batch(
                DefinitionId(id),
                [FeatureId(id * 10), FeatureId(id * 10 + 1)],
                OccurrenceId(id),
                [name, "profile", "extrusion", name],
                Vec3::new(0.0, 0.0, top - 300.0),
                Vec3::new(8000.0, 8000.0, 300.0),
            ))
            .unwrap();
    }
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.state_mut().open_project_drawings_window();
    // Found on a worker (r19 MF-161).
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the ground floor found",
        |app| app.found_zero(&app.document.current()).is_some(),
    );
    harness.step();
    let found = harness.state().catalog.format(
        "drawings-zero-level-ground",
        &BTreeMap::from([("height", "242000".to_owned())]),
    );
    harness.get_by_label(&found).click_accesskit();
    harness.run();
    assert_eq!(
        harness.state().drawings.editing.zero_level_mm,
        Some(242_000),
        "a set height starts from the floor found"
    );
    harness.state_mut().drawings.editing.zero_level_mm = Some(245_300);
    harness.step();
    harness.step();
    let app = harness.state_mut();
    assert_eq!(app.drawings.editing.zero_level_mm, Some(245_300));
    assert_eq!(app.sheet_settings().zero_level_mm, Some(245_300));
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Czech);
    app.store_sheet_settings(settings);
    let set = app.project_drawings().unwrap();
    let section = views(&set)
        .find(|summary| summary.view == ProjectView::LongitudinalSection)
        .unwrap();
    assert_eq!(
        section.levels,
        ["-3,600", "-3,300", "±0,000"],
        "±0,000 on the ground floor, the basement and the model's bottom below it"
    );
}

/// Review 2026-11-06 P3: ±0,000 unticked before its worker found the ground
/// floor started the height the user sets from 0. It cannot be unticked
/// until the floor is found, then starts from it.
#[test]
fn zero_is_set_from_the_floor_found_not_from_nothing() {
    use egui_kittest::kittest::Queryable;
    let mut app = KetchupApp::new();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let snapshot = app.document.current();
    let key = (
        snapshot.document_id(),
        snapshot.revision_id(),
        app.exact.results.contents_stamp(),
    );
    let (floor, finding) = std::sync::mpsc::channel();
    *app.drawings.found_zero.borrow_mut() = Some((
        key,
        crate::app::project_drawings::FoundZero::Finding(finding),
    ));
    let ground = |height: &str| {
        app.catalog.format(
            "drawings-zero-level-ground",
            &BTreeMap::from([("height", height.to_owned())]),
        )
    };
    let (being_found, found) = (ground("…"), ground("650"));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.state_mut().open_project_drawings_window();
    harness.step();
    harness.step();
    harness.get_by_label(&being_found).click_accesskit();
    harness.step();
    harness.step();
    assert_eq!(harness.state().drawings.editing.zero_level_mm, None);

    floor
        .send(Ok(Some(ModelFloors {
            floors_mm: vec![650.0],
            storey_floors_mm: vec![650.0],
            bottom_mm: 450.0,
            top_mm: 3000.0,
        })))
        .unwrap();
    harness.step();
    harness.step();
    harness.get_by_label(&found).click_accesskit();
    harness.step();
    harness.step();
    assert_eq!(harness.state().drawings.editing.zero_level_mm, Some(650));
}

/// Review 2026-11-04 MF-140: the level marks of a Czech sheet wrote a comma
/// but its dimensions and cutting captions a point ("1234.5", "využito
/// 87.5 %"), both on one sheet, in the PDF and the DXF. Every number a Czech or
/// Slovak sheet writes takes the comma.
#[test]
fn a_czech_or_slovak_sheet_writes_no_decimal_point() {
    let decimal_point = |text: &str| {
        let chars = text.chars().collect::<Vec<_>>();
        chars
            .windows(3)
            .any(|three| three[0].is_ascii_digit() && three[1] == '.' && three[2].is_ascii_digit())
    };
    let mut app = KetchupApp::new();
    let source = format!(
        "{PANEL}bar_stock('C24', [3000, 5000])\n\
         dim('length', (0, -500, 0), (1234.5, -500, 0), offset_mm=-300, tags='plan')\n\
         dim('up', (3000, -500, 0), (3000, -500, 2150.5), offset_mm=300, tags='plan')\n"
    );
    let program = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "panel.star".into(),
        source,
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(program, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    for language in [SheetLanguage::Czech, SheetLanguage::Slovak] {
        let mut settings = app.sheet_settings();
        settings.language = Some(language);
        app.store_sheet_settings(settings);
        let set = app.project_drawings().unwrap();
        let written = set
            .sheets
            .iter()
            .flat_map(|sheet| sheet.page.texts().chain(sheet.lines.texts()))
            .collect::<Vec<_>>();
        assert!(
            written.iter().any(|text| text.contains("1234,5")),
            "{language:?}: {written:?}"
        );
        let points = written
            .iter()
            .filter(|text| decimal_point(text))
            .collect::<Vec<_>>();
        assert!(points.is_empty(), "{language:?}: {points:?}");
    }
}

/// Permit WP-1.9: a set asked for with its drawing register ends with it,
/// captioned in the sheet language, listing every sheet with its scale.
#[test]
fn a_slovak_set_ends_with_its_drawing_register() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "Wall", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Slovak);
    app.store_sheet_settings(settings);
    let (set, _) = app
        .project_drawings_job_for(crate::app::project_drawings::SheetRequest {
            register: true,
            ..Default::default()
        })
        .unwrap()
        .set(true, &std::sync::atomic::AtomicBool::new(false))
        .unwrap();
    let register = set.sheets.last().unwrap();
    assert_eq!(
        register.kind,
        ketchup_manufacturing::project_drawings::SheetKind::Register
    );
    assert_eq!(register.title, "Zoznam výkresov");
    let texts = register.page.texts().collect::<Vec<_>>();
    for wanted in ["Č. výkresu", "Názov výkresu", "Mierka", "Formát"] {
        assert!(texts.contains(&wanted), "{wanted}: {texts:?}");
    }
    for sheet in &set.sheets {
        assert!(
            texts.contains(&sheet.title.as_str()),
            "{}: {texts:?}",
            sheet.title
        );
    }
    // Without it the set ends with what it draws.
    let plain = app.project_drawings().unwrap();
    assert_eq!(plain.sheets.len() + 1, set.sheets.len());
}

/// Permit WP-1.9: a detail asked for without a caption is numbered in the sheet language,
/// one with a caption has its number before it, on a sheet of details at its scale after
/// the elevations, or beside its section at its own scale.
#[test]
fn a_slovak_set_draws_a_detail_of_its_section_at_its_own_scale() {
    use ketchup_manufacturing::project_drawings::{DetailView, ProjectView, SheetKind};
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "Wall", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Slovak);
    app.store_sheet_settings(settings);
    let (set, _) = app
        .project_drawings_job_for(crate::app::project_drawings::SheetRequest {
            details: vec![
                DetailView {
                    section: ProjectView::LongitudinalSection,
                    corners: [[-100.0, 2000.0], [400.0, 2600.0]],
                    scale: 10,
                    title: String::new(),
                    beside_section: false,
                },
                DetailView {
                    section: ProjectView::LongitudinalSection,
                    corners: [[-100.0, 0.0], [400.0, 600.0]],
                    scale: 10,
                    title: " Päta steny ".to_owned(),
                    beside_section: true,
                },
            ],
            ..Default::default()
        })
        .unwrap()
        .set(true, &std::sync::atomic::AtomicBool::new(false))
        .unwrap();
    let detail = set.sheets.last().unwrap();
    assert_eq!(detail.kind, SheetKind::Details { scale: 10 });
    assert_eq!(detail.title, "Detaily");
    assert_eq!(detail.views.len(), 1);
    assert_eq!(detail.views[0].title, "Detail 1");
    assert_eq!(detail.views[0].cut_solids, 1);
    // A caption of its own follows the number its crop is marked with on the section; asked
    // beside its section, it is drawn on the sections sheet and states its own scale, as
    // that sheet's title block does after the sheet's (WP-1.9 several scales on a sheet).
    let sections = set
        .sheets
        .iter()
        .find(|sheet| sheet.kind == SheetKind::Sections)
        .unwrap();
    let beside = &sections.views[2];
    assert_eq!(beside.title, "2 – Päta steny (1:10)");
    assert_eq!(beside.own_scale, Some(10));
    let scale = set.scale;
    let both = format!("1:{scale}, 1:10");
    assert!(sections.page.texts().any(|text| text == both), "{both}");
    let texts = detail.page.texts().collect::<Vec<_>>();
    assert!(texts.contains(&"1:10"), "{texts:?}");
    assert_eq!(
        set.sheets[set.sheets.len() - 2].kind,
        SheetKind::Elevations,
        "{:?}",
        set.sheets
            .iter()
            .map(|sheet| sheet.kind)
            .collect::<Vec<_>>()
    );
}

/// Permit WP-1.9: the drawings window ticks the drawing register on; the
/// document keeps it, so the set the window exports or previews ends with it
/// until it is ticked off.
#[test]
fn the_drawings_window_ticks_the_drawing_register_on_and_off() {
    use egui_kittest::kittest::Queryable;
    use ketchup_manufacturing::project_drawings::SheetKind;
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "Wall", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.state_mut().open_project_drawings_window();
    // Keep the ground-floor lookup pending: its repaints must not block the register.
    let app = harness.state();
    let snapshot = app.document.current();
    let key = (
        snapshot.document_id(),
        snapshot.revision_id(),
        app.exact.results.contents_stamp(),
    );
    let (_floor, finding) = std::sync::mpsc::channel();
    *app.drawings.found_zero.borrow_mut() = Some((
        key,
        crate::app::project_drawings::FoundZero::Finding(finding),
    ));
    harness.step();
    let label = harness.state().catalog.text("drawings-register");
    let last_kind =
        |app: &mut KetchupApp| app.project_drawings().unwrap().sheets.last().unwrap().kind;
    assert_ne!(last_kind(harness.state_mut()), SheetKind::Register);
    harness.get_by_label(&label).click_accesskit();
    harness.step();
    assert!(harness.state().sheet_settings().drawing_register);
    assert_eq!(last_kind(harness.state_mut()), SheetKind::Register);
    harness.get_by_label(&label).click_accesskit();
    harness.step();
    assert!(!harness.state().sheet_settings().drawing_register);
    assert_ne!(last_kind(harness.state_mut()), SheetKind::Register);
    let app = harness.state();
    assert!(app.found_zero(&app.document.current()).is_none());
}

/// Review 2026-10-19 P3: the open window read the document's sheet settings
/// in every frame and wrote its own fields back whenever they differed, so
/// settings the AI wrote, or those of a document opened meanwhile, were
/// replaced by the window's in the next frame. The window takes up what
/// changed in the document and writes only what the user changes in it.
#[test]
fn the_open_drawings_window_takes_up_settings_changed_in_the_document() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1200.0))
        .build_state(
            |context, app: &mut KetchupApp| app.ui(context),
            KetchupApp::new(),
        );
    harness.state_mut().open_project_drawings_window();
    harness.step();
    let stored = |app: &KetchupApp| app.stored_sheet_settings().unwrap().title_block;

    // The AI writes a title block field while the window is open.
    let mut settings = harness.state().stored_sheet_settings().unwrap();
    settings
        .title_block
        .insert(TitleField::Author, "AI".to_owned());
    harness.state_mut().store_sheet_settings(settings);
    harness.step();
    assert_eq!(stored(harness.state())[&TitleField::Author], "AI");
    assert_eq!(
        harness.state().drawings.editing.title_block[&TitleField::Author],
        "AI"
    );

    // Another document's settings come in with its container.
    let mut container = ketchup_model::persistence::ContainerData::default();
    container.set_extension(
        ketchup_model::persistence::ExtensionEntry::new(
            "org.ketchup.drawings",
            "sheet-v1.json",
            false,
            br#"{"title_block": {"client": "Novak"}}"#.to_vec(),
        )
        .unwrap(),
    );
    harness.state_mut().file.container_data = container;
    harness.step();
    assert_eq!(
        stored(harness.state()),
        BTreeMap::from([(TitleField::Client, "Novak".to_owned())])
    );
    let shown = &harness.state().drawings.editing.title_block;
    assert_eq!(shown[&TitleField::Client], "Novak");
    assert!(shown.get(&TitleField::Author).is_none_or(String::is_empty));

    // What the user then writes in the window is kept with it.
    harness
        .state_mut()
        .drawings
        .editing
        .title_block
        .insert(TitleField::Author, "Peter".to_owned());
    harness.step();
    assert_eq!(
        stored(harness.state()),
        BTreeMap::from([
            (TitleField::Client, "Novak".to_owned()),
            (TitleField::Author, "Peter".to_owned()),
        ])
    );
}

/// The title block date is the user's: 23:30 UTC on 22 October is already 23 October
/// in Bratislava (+02:00), and still 22 October in New York (-04:00).
#[test]
fn the_drawing_date_is_the_date_on_the_users_clock() {
    use crate::app::project_drawings::date_at;
    let slovak = ketchup_interaction::LocaleCatalog::slovak();
    // 2026-10-22 23:30:00 UTC.
    let late_evening = 1_792_711_800;
    assert_eq!(date_at(&slovak, late_evening, 0), "22. 10. 2026");
    assert_eq!(date_at(&slovak, late_evening, 2 * 3_600), "23. 10. 2026");
    assert_eq!(date_at(&slovak, late_evening, -4 * 3_600), "22. 10. 2026");
    // A minute after midnight UTC on 1 January is still New Year's Eve west of it.
    assert_eq!(date_at(&slovak, 1_798_761_660, -3_600), "31. 12. 2026");
}

/// Review 2026-11-04 r19 P3: the plan DXF wrote a dimension of 1234.5 mm
/// with a point also for Czech and Slovak sheets, which write a decimal
/// comma on the PDF; it writes the separator of the sheet language.
#[test]
fn the_plan_dxf_writes_the_decimal_separator_of_the_sheet_language() {
    use ketchup_model::annotation::{Annotation, AnnotationMark};
    let mut app = KetchupApp::new().with_dialogs(Box::new(
        crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(84),
    ));
    let directory = tempfile::tempdir().unwrap();
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
            annotations: vec![Annotation {
                name: "span".to_owned(),
                tags: Default::default(),
                mark: AnnotationMark::Dimension {
                    from_mm: [0.0, -2000.0, 0.0],
                    to_mm: [1234.5, -2000.0, 0.0],
                    offset_mm: 500.0,
                    height_mm: 2.5,
                    across: None,
                    anchors: None,
                },
            }],
        }]))
        .unwrap();
    for (language, value) in [
        (SheetLanguage::Czech, "1234,5"),
        (SheetLanguage::Slovak, "1234,5"),
        (SheetLanguage::English, "1234.5"),
    ] {
        let mut settings = app.sheet_settings();
        settings.language = Some(language);
        app.store_sheet_settings(settings);
        let path = directory.path().join(format!("plan-{language:?}.dxf"));
        app.export_current_plan_dxf_to(&path, 50.0).unwrap();
        let dxf = std::fs::read_to_string(&path).unwrap();
        assert!(
            dxf.lines().any(|line| line.trim() == value),
            "{language:?} writes {value}"
        );
    }
}

/// Review 2026-11-04 r19 P3: the date of an English sheet was written
/// "5. 11. 2026", the Czech and Slovak way; it is written as the sheet's
/// language writes it, ISO 8601 on an English sheet.
#[test]
fn the_drawing_date_is_written_as_the_sheet_language_writes_it() {
    let app = KetchupApp::new();
    let date = |language| app.title_defaults(Some(language))[&TitleField::Date].clone();
    let english = date(SheetLanguage::English);
    let iso = english.split('-').map(str::len).collect::<Vec<_>>();
    assert_eq!(iso, [4, 2, 2], "{english}");
    assert!(
        english.chars().all(|c| c.is_ascii_digit() || c == '-'),
        "{english}"
    );
    for language in [SheetLanguage::Czech, SheetLanguage::Slovak] {
        let written = date(language);
        let parts = written.split(". ").collect::<Vec<_>>();
        assert_eq!(parts.len(), 3, "{written}");
        assert_eq!(parts[2], &english[..4], "{written} is the day of {english}");
    }
}

/// Review 2026-11-04 r19 MF-162 (capability review run 501): a work recovery
/// open has no file of its own, so a set its project wrote with Kečup 0.3.2,
/// whose list names the file, was another project's. The sets are of the file
/// the recovery was found for.
#[test]
fn a_recovered_session_exports_the_sets_of_the_file_it_was_found_for() {
    let mut app = KetchupApp::new();
    let requested = std::env::temp_dir().join("dom.ketchup");
    app.file.recovery_open = Some(crate::app_state::RecoveryOpenState {
        requested_path: requested.clone(),
        source_path: requested.with_extension("ketchup.recovery"),
        work_recovery_base: None,
    });
    assert_eq!(app.drawing_set_owner().file, Some(requested));
}

/// The project the sets of the MF-27 tests are drawn from.
const DOCUMENT: crate::app::project_drawings::SetOwner = crate::app::project_drawings::SetOwner {
    document: ketchup_model::document::DocumentId(7),
    file: None,
    token: None,
    written: BTreeMap::new(),
};

/// Review 2026-10-24 MF-27: a set's DXF sheets were written only as new
/// files, so exporting the set again under the same name always failed.
#[test]
fn a_set_exported_again_under_its_name_replaces_the_sheets_it_wrote() {
    use crate::app::project_drawings::{
        SetFileFormat, project_drawings_targets, publish_noted, publish_project_drawings,
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    let sheet = |number: u8| directory.path().join(format!("plan-0{number}.dxf"));
    let read = |number| std::fs::read(sheet(number)).unwrap();
    let mut document = DOCUMENT;
    let mut publish = |files: [&[u8]; 2]| {
        let targets =
            project_drawings_targets(&path, SetFileFormat::Dxf, &document, false).unwrap();
        let files = files.map(<[u8]>::to_vec);
        publish_noted(&path, SetFileFormat::Dxf, &files, &mut document).map(|_| targets)
    };
    // Files named like no sheet of this set are not taken for one.
    for other in ["plan-1.dxf", "plan-ab.dxf", "planx-01.dxf", "plan-01.pdf"] {
        std::fs::write(directory.path().join(other), b"other").unwrap();
    }
    assert!(publish([b"first 1", b"first 2"]).unwrap().is_empty());

    let replaced = publish([b"second 1", b"second 2"]).unwrap();
    assert_eq!(
        replaced.keys().cloned().collect::<Vec<_>>(),
        [
            sheet(1),
            sheet(2),
            directory.path().join("plan.dxf.sheets.txt")
        ]
    );
    assert_eq!(
        (read(1), read(2)),
        (b"second 1".to_vec(), b"second 2".to_vec())
    );

    // A sheet saved meanwhile is kept, and the one the export had already
    // replaced gets its bytes back: the set is written whole or not at all.
    let targets = project_drawings_targets(&path, SetFileFormat::Dxf, &document, false).unwrap();
    std::fs::write(sheet(2), b"saved meanwhile").unwrap();
    assert!(
        publish_project_drawings(
            &path,
            SetFileFormat::Dxf,
            &[b"third 1".to_vec(), b"third 2".to_vec()],
            &targets,
            &document,
        )
        .is_err()
    );
    assert_eq!(
        (read(1), read(2)),
        (b"second 1".to_vec(), b"saved meanwhile".to_vec())
    );
}

/// A set exported again with fewer sheets leaves none of the old sheets beyond
/// its last beside it, unless one was saved meanwhile: then the export is
/// refused and the set stays as it was (review 2026-10-24 MF-27, run 323).
#[test]
fn a_set_exported_again_with_fewer_sheets_removes_the_sheets_beyond_its_last() {
    use crate::app::project_drawings::{
        SetFileFormat, project_drawings_targets, publish_noted, publish_project_drawings,
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    let sheet = |number: u8| directory.path().join(format!("plan-0{number}.dxf"));
    let mut document = DOCUMENT;
    let mut publish = |files: &[&[u8]]| {
        let files: Vec<Vec<u8>> = files.iter().map(|file| file.to_vec()).collect();
        publish_noted(&path, SetFileFormat::Dxf, &files, &mut document)
    };
    publish(&[b"a 1", b"a 2", b"a 3", b"a 4"]).unwrap();

    let paths = publish(&[b"b 1", b"b 2", b"b 3"]).unwrap();
    assert_eq!(paths, [sheet(1), sheet(2), sheet(3)]);
    assert!(!sheet(4).exists());

    let targets = project_drawings_targets(&path, SetFileFormat::Dxf, &document, false).unwrap();
    // The write log names the old sheets a set of two removes, not its list
    // (review 2026-11-21 ac P3).
    assert_eq!(
        crate::app::project_drawings::removed_sheets(
            &path,
            SetFileFormat::Dxf,
            &targets,
            &[sheet(1), sheet(2)]
        ),
        [sheet(3)]
    );
    std::fs::write(sheet(3), b"saved meanwhile").unwrap();
    let error = publish_project_drawings(
        &path,
        SetFileFormat::Dxf,
        &[b"c 1".to_vec(), b"c 2".to_vec()],
        &targets,
        &document,
    )
    .unwrap_err();
    let crate::app::project_drawings::ProjectDrawingsError::Write(error) = error else {
        panic!("{error:?}");
    };
    assert!(error.to_string().contains("plan-03.dxf"), "{error}");
    let read = |number| std::fs::read(sheet(number)).unwrap();
    assert_eq!(
        (read(1), read(2), read(3)),
        (
            b"b 1".to_vec(),
            b"b 2".to_vec(),
            b"saved meanwhile".to_vec()
        )
    );
}

/// Review 2026-10-24 MF-27, run 325: a file named like a sheet of the set is
/// not taken for one by its name. Another project's sheets under the same name,
/// as two unsaved projects both suggest `Untitled`, sheets with no list, and a
/// sheet edited since the set listed it are each left as they are, and the
/// export is refused instead of replacing or removing them.
#[test]
fn sheets_of_another_project_under_the_same_name_are_neither_replaced_nor_removed() {
    use crate::app::project_drawings::{
        ProjectDrawingsError, SetFileFormat, SetOwner, publish_noted,
    };
    use ketchup_model::document::DocumentId;
    // Two new projects are two projects, though both are called Untitled.
    assert_ne!(
        KetchupApp::new().document.current().document_id(),
        KetchupApp::new().document.current().document_id()
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Untitled.dxf");
    let sheet = |number: u8| directory.path().join(format!("Untitled-0{number}.dxf"));
    let list = directory.path().join("Untitled.dxf.sheets.txt");
    let publish = |document: &mut SetOwner, files: &[&[u8]]| {
        let files: Vec<Vec<u8>> = files.iter().map(|file| file.to_vec()).collect();
        publish_noted(&path, SetFileFormat::Dxf, &files, document)
    };
    let mut other = SetOwner {
        document: DocumentId(8),
        file: None,
        token: None,
        written: BTreeMap::new(),
    };
    let mut this = DOCUMENT;
    publish(&mut other, &[b"A1", b"A2", b"A3", b"A4", b"A5"]).unwrap();
    let before = |count: u8| {
        (1..=count)
            .map(|number| std::fs::read(sheet(number)).unwrap())
            .collect::<Vec<_>>()
    };
    let other_sheets = before(5);
    let other_list = std::fs::read(&list).unwrap();

    // Another project's set is named as its (review 2026-11-04 r19 MF-162).
    let Err(ProjectDrawingsError::SetOfAnotherProject { list: named, .. }) =
        publish(&mut this, &[b"B1", b"B2"])
    else {
        panic!("another project's sheets were taken for this set's");
    };
    assert_eq!(named, list);
    assert_eq!(before(5), other_sheets);
    assert_eq!(std::fs::read(&list).unwrap(), other_list);

    let refused = |this: &mut SetOwner, files: &[&[u8]]| {
        let Err(ProjectDrawingsError::Write(_)) = publish(this, files) else {
            panic!("sheets not this set's were replaced");
        };
    };
    // Sheets with no list are no set's: they are kept too.
    std::fs::remove_file(&list).unwrap();
    refused(&mut this, &[b"B1", b"B2"]);
    assert_eq!(before(5), other_sheets);
    assert!(!list.exists());

    // This project's own set is replaced, but not a sheet edited since.
    for number in 1..=5 {
        std::fs::remove_file(sheet(number)).unwrap();
    }
    publish(&mut this, &[b"B1", b"B2", b"B3"]).unwrap();
    std::fs::write(sheet(3), b"edited").unwrap();
    refused(&mut this, &[b"C1", b"C2"]);
    assert_eq!(
        before(3),
        [b"B1".to_vec(), b"B2".to_vec(), b"edited".to_vec()]
    );
    std::fs::write(sheet(3), b"B3").unwrap();
    assert_eq!(
        publish(&mut this, &[b"C1", b"C2"]).unwrap(),
        [sheet(1), sheet(2)]
    );
    assert!(!sheet(3).exists());
}

/// Měchenice MECH-10 (b): an imported site drawing was in the model but on no
/// sheet. The plan draws the lines of the visible underlay layers, thin and
/// grey beneath the model, cut at the plan's extent so a large cadastral map
/// does not grow the sheet; a hidden layer or underlay draws nothing.
#[test]
fn a_plan_draws_the_visible_underlay_beneath_the_model_within_its_extent() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    use ketchup_model::sheet_pdf::{Page, Stroke};
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("site.dxf");
    std::fs::write(
        &path,
        concat!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
            "0\nSECTION\n2\nENTITIES\n",
            // The parcel line across the wall, reaching past it on both sides.
            "0\nLINE\n8\nparcel\n10\n-500\n20\n100\n30\n0\n11\n1500\n21\n100\n31\n0\n",
            // A neighbour's house 50 m away, off the plan.
            "0\nLINE\n8\nparcel\n10\n50000\n20\n50000\n30\n0\n11\n60000\n21\n50000\n31\n0\n",
            // A tree on a layer the user hides, across the wall.
            "0\nLINE\n8\ntrees\n10\n500\n20\n-300\n30\n0\n11\n500\n21\n500\n31\n0\n",
            "0\nENDSEC\n0\nEOF\n",
        ),
    )
    .unwrap();
    app.start_underlay_read(path, None, None);
    let underlay = app
        .document
        .current()
        .underlays()
        .next()
        .cloned()
        .expect("the site drawing is an underlay");
    let trees = underlay
        .layers
        .iter()
        .find(|layer| layer.name == "trees")
        .unwrap()
        .tag;
    assert!(app.set_tag_visibility(trees, false));

    // Thinner than a model edge, and a light neutral grey.
    let grey = |stroke: &Stroke| {
        let [red, green, blue] = stroke.color;
        stroke.width_mm < 0.18 && red == green && green == blue && red >= 128
    };
    let underlay_lines = |page: &Page| {
        page.marks
            .iter()
            .enumerate()
            .filter_map(|(index, mark)| match mark {
                Mark::Line { points, stroke, .. } if grey(stroke) => Some((index, points.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let set = app.project_drawings().unwrap();
    let plan = &set.sheets[0];
    assert!(
        matches!(plan.kind, SheetKind::Plan { .. }),
        "{:?}",
        plan.kind
    );
    assert_eq!(
        plan.views[0].extent_mm,
        [1000.0, 200.0],
        "the underlay does not grow the plan"
    );
    let drawn = underlay_lines(&plan.page);
    assert_eq!(drawn.len(), 1, "the parcel line alone: {drawn:?}");
    assert_eq!(plan.underlay_lines, 1, "the sheet reports it");
    let (at, points) = &drawn[0];
    let page_length = 1000.0 / f64::from(set.scale);
    assert!(
        ((points[1][0] - points[0][0]).abs() - page_length).abs() < 1e-6
            && (points[1][1] - points[0][1]).abs() < 1e-9,
        "cut at the plan's extent, {page_length} mm long: {points:?}"
    );
    let first_fill = plan
        .page
        .marks
        .iter()
        .position(|mark| matches!(mark, Mark::Fill { .. }))
        .unwrap();
    assert!(*at < first_fill, "drawn beneath the model");
    assert_eq!(
        underlay_lines(&plan.lines).len(),
        1,
        "the DXF carries it too"
    );
    for sheet in &set.sheets[1..] {
        assert!(underlay_lines(&sheet.page).is_empty(), "{:?}", sheet.kind);
    }

    assert!(app.set_tag_visibility(underlay.tag, false));
    let hidden = app.project_drawings().unwrap();
    assert!(underlay_lines(&hidden.sheets[0].page).is_empty());
}

/// Review 2026-11-04 P3: a shown underlay whose lines did not read was left
/// off the plans unsaid (`.ok()`). The set is refused and names it; hidden,
/// the plans are drawn without it.
#[test]
fn a_shown_underlay_that_does_not_read_refuses_the_set_and_is_named() {
    use crate::app::project_drawings::ProjectDrawingsError;
    let mut app = KetchupApp::new();
    add_box(&mut app, 901, "wall A", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("site.dxf");
    std::fs::write(
        &path,
        concat!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
            "0\nSECTION\n2\nENTITIES\n",
            "0\nLINE\n8\nparcel\n10\n-500\n20\n100\n30\n0\n11\n1500\n21\n100\n31\n0\n",
            "0\nENDSEC\n0\nEOF\n",
        ),
    )
    .unwrap();
    app.start_underlay_read(path, None, None);
    let underlay = app.document.current().underlays().next().cloned().unwrap();
    // The document lost the blob of its lines.
    app.file.container_data = ketchup_model::persistence::ContainerData::default();
    app.render.underlay_lines.borrow_mut().clear();
    app.render.underlay_decoded.borrow_mut().clear();

    let Err(ProjectDrawingsError::UnderlayUnreadable(name, None)) = app.project_drawings() else {
        panic!("the plans were drawn without the underlay, unsaid");
    };
    assert_eq!(name, underlay.name);
    assert!(app.set_tag_visibility(underlay.tag, false));
    assert!(app.project_drawings().is_ok());
}

/// Review 2026-11-10 REL-404: Kečup 0.3.2 opened a document with a north,
/// revisions or a table of storeys and dropped them at its next Save. Such a
/// document is written as one every release refuses as newer, also when a
/// Kečup before the mark kept the settings; one without them is not.
#[test]
fn sheet_settings_a_release_would_lose_make_the_file_newer_than_releases_read() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("north.ketchup");
    let schema = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        u16::from_le_bytes([bytes[10], bytes[11]])
    };
    let mut app = KetchupApp::new();
    add_box(&mut app, 903, "wall", 0.0);
    let mut settings = app.sheet_settings();
    settings
        .title_block
        .insert(TitleField::Author, "Peter".to_owned());
    app.store_sheet_settings(settings.clone());
    assert!(app.save_document_to(&path), "{}", app.digest);
    assert_eq!(schema(&path), 1, "every release keeps the title block");

    settings.north_tenths_deg = Some(150);
    app.store_sheet_settings(settings);
    assert!(app.save_document_to(&path), "{}", app.digest);
    assert_eq!(schema(&path), 3);

    // Kečup 0.3.3 kept the same settings unmarked.
    let bytes = app
        .file
        .container_data
        .extensions()
        .find(|entry| entry.path() == "sheet-v1.json")
        .unwrap()
        .bytes()
        .to_vec();
    let mut unmarked = ketchup_model::persistence::ContainerData::default();
    unmarked.set_extension(
        ketchup_model::persistence::ExtensionEntry::new(
            "org.ketchup.drawings",
            "sheet-v1.json",
            false,
            bytes,
        )
        .unwrap(),
    );
    let older = directory.path().join("older.ketchup");
    std::fs::write(
        &older,
        ketchup_model::persistence::save_container(&app.document.current(), &unmarked).unwrap(),
    )
    .unwrap();
    assert_eq!(schema(&older), 1);
    let mut reopened = KetchupApp::new();
    assert!(reopened.open_document_from(&older), "{}", reopened.digest);
    assert_eq!(reopened.sheet_settings().north_tenths_deg, Some(150));
    assert!(reopened.save_document_to(&older), "{}", reopened.digest);
    assert_eq!(schema(&older), 3);
}

/// Měchenice MECH-10 (c): the coordination site plan in S-JTSK was drawn outside Kečup.
/// With a shown underlay in a national grid the set opens with a site plan sheet at
/// 1:250 or 1:500: the model seen from above on the whole underlay around it, and grid
/// crosses every 100 mm of paper labelled with their S-JTSK coordinates (Y and X, as
/// positive metres) exactly where those coordinates lie on the underlay.
#[test]
fn a_site_plan_sheet_draws_the_georeferenced_underlay_with_labelled_grid_crosses() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let mut app = KetchupApp::new();
    add_box(&mut app, 902, "house", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cadastre.dxf");
    // A 20 m parcel in S-JTSK metres (EPSG:5514: x = -Y, y = -X); moved near the
    // origin, it lies around the house, within 25 m of it.
    std::fs::write(
        &path,
        concat!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n",
            "0\nSECTION\n2\nENTITIES\n",
            "0\nLWPOLYLINE\n8\nparcel\n90\n4\n70\n1\n",
            "10\n-742320\n20\n-1045220\n",
            "10\n-742300\n20\n-1045220\n",
            "10\n-742300\n20\n-1045200\n",
            "10\n-742320\n20\n-1045200\n",
            "0\nENDSEC\n0\nEOF\n",
        ),
    )
    .unwrap();
    app.start_underlay_read(path, None, None);
    assert!(app.document.current().underlays().next().is_some());

    let set = app.project_drawings().unwrap();
    let site = &set.sheets[0];
    assert_eq!(site.kind, SheetKind::Situation, "the site plan comes first");
    let summary = site.situation.as_ref().expect("it reports its grid");
    assert_eq!(summary.scale, 250, "a small house takes 1:250");
    assert!(site.page.texts().any(|text| text == "1:250"));
    assert_eq!(site.underlay_lines, 4, "the whole parcel");

    // The parcel's north-east corner (Y 742 300, X 1 045 200) on the page.
    let corner = underlay_north_east(&site.page);
    // Every 25 m at 1:250 within 25 m around the house: one stands on the corner.
    assert!(
        summary
            .crosses
            .iter()
            .any(|cross| cross.coordinates_m == [742_300.0, 1_045_200.0]),
        "{:?}",
        summary.crosses
    );
    assert!(summary.crosses.len() >= 4, "{:?}", summary.crosses);
    for cross in &summary.crosses {
        let [y, x] = cross.coordinates_m;
        assert!(y % 25.0 == 0.0 && x % 25.0 == 0.0, "{:?}", cross);
        // Y grows west (left on the sheet), X grows south (down on the sheet).
        let expected = [
            corner[0] - (y - 742_300.0) * 1000.0 / 250.0,
            corner[1] + (x - 1_045_200.0) * 1000.0 / 250.0,
        ];
        assert!(
            (cross.at_mm[0] - expected[0]).abs() < 1e-6
                && (cross.at_mm[1] - expected[1]).abs() < 1e-6,
            "Y {y} X {x} at {:?}, the underlay puts it at {expected:?}",
            cross.at_mm
        );
        let centred = |points: &[[f64; 2]]| {
            points.len() == 2
                && (0..2).all(|axis| {
                    (f64::midpoint(points[0][axis], points[1][axis]) - cross.at_mm[axis]).abs()
                        < 1e-6
                })
        };
        assert_eq!(
            site.page
                .marks
                .iter()
                .filter(|mark| matches!(mark, Mark::Line { points, .. } if centred(points)))
                .count(),
            2,
            "two arms cross at Y {y} X {x}"
        );
        let texts = site.page.texts().collect::<Vec<_>>();
        for label in [
            format!("Y = {}", group_thousands(y)),
            format!("X = {}", group_thousands(x)),
        ] {
            assert!(texts.contains(&label.as_str()), "{label} in {texts:?}");
        }
    }
    for sheet in &set.sheets[1..] {
        assert_ne!(sheet.kind, SheetKind::Situation);
    }

    // A3, kept in the document, never holds 100 mm of paper around the model: the
    // site plan keeps to A3 at 1:250 with less around it (Vratimov VRAT-9), as the
    // other sheets do.
    let mut settings = app.sheet_settings();
    settings.format = Some(SheetFormat::A3);
    app.store_sheet_settings(settings);
    let set = app.project_drawings().unwrap();
    assert_eq!(set.sheets[0].kind, SheetKind::Situation);
    assert_eq!(set.sheets[0].situation.as_ref().unwrap().scale, 250);
    for sheet in &set.sheets {
        assert_eq!(sheet.format, SheetFormat::A3, "{:?}", sheet.kind);
    }

    // A drawing in local coordinates is no site plan.
    let mut local = KetchupApp::new();
    add_box(&mut local, 903, "house", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut local);
    let set = local.project_drawings().unwrap();
    assert!(
        set.sheets
            .iter()
            .all(|sheet| sheet.kind != SheetKind::Situation)
    );
}

/// The rightmost, topmost end of the grey underlay lines of `page`.
fn underlay_north_east(page: &ketchup_model::sheet_pdf::Page) -> [f64; 2] {
    page.marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Line { points, stroke, .. } if stroke.color == [160, 160, 160] => {
                Some(points.clone())
            }
            _ => None,
        })
        .flatten()
        .reduce(|best, point| {
            if point[0] > best[0] + 1e-6 || (point[0] > best[0] - 1e-6 && point[1] < best[1]) {
                point
            } else {
                best
            }
        })
        .unwrap()
}

/// Měchenice MECH-10: the coordination site plan was drawn on an orthophoto outside
/// Kečup. An image underlay in the same S-JTSK coordinates as the cadastre prints on the
/// site plan beneath the parcel lines and the model, its corners where its world file
/// puts them, and its pixels go into the PDF.
#[test]
fn a_site_plan_prints_the_orthophoto_where_its_world_file_puts_it() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let (app, _directory) = house_on_a_parcel_with_an_orthophoto();
    let set = app.project_drawings().unwrap();
    let site = &set.sheets[0];
    assert_eq!(site.kind, SheetKind::Situation);
    assert_eq!(site.situation.as_ref().unwrap().scale, 250);
    let corner = underlay_north_east(&site.page);
    let images = site
        .page
        .marks
        .iter()
        .enumerate()
        .filter_map(|(index, mark)| match mark {
            Mark::Image { image, corners, .. } => Some((index, image, corners)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(images.len(), 1, "one orthophoto");
    let (index, image, corners) = images[0];
    assert_eq!([image.width_px, image.height_px], [4, 2]);
    assert_eq!(&image.rgb[..3], &[255, 0, 0], "the top row first");
    assert_eq!(&image.rgb[21..], &[0, 0, 255]);
    // No JPEG for the preview, which never embeds one (R1202ac §4) ...
    assert!(image.jpeg.is_none(), "the set before a PDF carries no JPEG");
    // ... but the PDF's set has one of the same pixels (Vratimov VRAT-10).
    let (printed, _) = app
        .project_drawings_job()
        .unwrap()
        .render(
            crate::app::project_drawings::SetFileFormat::Pdf,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    let printed_image = printed.sheets[0]
        .page
        .marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Image { image, .. } => Some(image),
            _ => None,
        })
        .unwrap();
    let jpeg = image::load_from_memory_with_format(
        printed_image
            .jpeg
            .as_deref()
            .expect("the printed image carries its JPEG"),
        image::ImageFormat::Jpeg,
    )
    .unwrap()
    .into_rgb8();
    assert_eq!(jpeg.dimensions(), (4, 2));
    // 20 m west of the parcel's north-east corner and 10 m south of it, at 1:250.
    let expected = [
        [corner[0] - 80.0, corner[1]],
        corner,
        [corner[0] - 80.0, corner[1] + 40.0],
    ];
    for (at, wanted) in corners.iter().zip(expected) {
        assert!(
            (at[0] - wanted[0]).abs() < 1e-6 && (at[1] - wanted[1]).abs() < 1e-6,
            "upper left, upper right, lower left {corners:?}, the parcel puts them at {expected:?}"
        );
    }
    let first_grey = site
        .page
        .marks
        .iter()
        .position(
            |mark| matches!(mark, Mark::Line { stroke, .. } if stroke.color == [160, 160, 160]),
        )
        .unwrap();
    assert!(index < first_grey, "beneath the parcel lines and the model");
    let pdf = ketchup_model::sheet_pdf::pages_pdf(&[&printed.sheets[0].page], &Default::default());
    assert!(
        pdf.windows(15).any(|window| window == b"/Subtype /Image"),
        "the PDF carries the pixels"
    );
    assert!(
        pdf.windows(10).any(|window| window == b"/DCTDecode"),
        "as a JPEG"
    );
}

/// The image marks of `page`.
fn printed_images(page: &ketchup_model::sheet_pdf::Page) -> usize {
    page.marks
        .iter()
        .filter(|mark| matches!(mark, Mark::Image { .. }))
        .count()
}

/// Měchenice MECH-10: a plan prints the orthophoto beneath the model as the site plan
/// does, once the model reaches under it; the sections and elevations do not. A DXF
/// set holds no pixels, so its sheets, and the window's digest after the export, name
/// the orthophoto they leave out.
#[test]
fn a_plan_prints_the_orthophoto_and_a_dxf_names_it_left_out() {
    use crate::app::project_drawings::SetFileFormat;
    use ketchup_manufacturing::project_drawings::SheetKind;
    let (mut app, directory) = house_on_a_parcel_with_an_orthophoto();
    let plan_of = |set: &DrawingSet| {
        set.sheets
            .iter()
            .find(|sheet| matches!(sheet.kind, SheetKind::Plan { .. }))
            .unwrap()
            .clone()
    };
    // The house stands in the parcel's south-west corner, the orthophoto covers
    // its northern half: the plan, cut at the house, does not reach it.
    let plan = plan_of(&app.project_drawings().unwrap());
    assert_eq!(
        printed_images(&plan.page),
        0,
        "the orthophoto is beyond the plan"
    );
    // A shed 15 m north of the house stands on it.
    app.document
        .apply_batch(&crate::app::drawing::create_box_batch(
            DefinitionId(905),
            [FeatureId(9050), FeatureId(9051)],
            OccurrenceId(905),
            ["shed", "profile", "extrusion", "shed"],
            Vec3::new(0.0, 15_000.0, 0.0),
            Vec3::new(1000.0, 1000.0, 2500.0),
        ))
        .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let set = app.project_drawings().unwrap();
    let plan = plan_of(&set);
    assert_eq!(
        printed_images(&plan.page),
        1,
        "the orthophoto beneath the shed"
    );
    // The plan, 1 m across, shows the western 5 m column of the 20 m orthophoto: only
    // that and a pixel of margin go into the PDF, not all of it (R1127-IMG-1).
    let printed = plan
        .page
        .marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Image { image, .. } => Some(image),
            _ => None,
        })
        .unwrap();
    assert_eq!([printed.width_px, printed.height_px], [2, 2], "{printed:?}");
    assert_eq!(
        &printed.rgb[..3],
        &[255, 0, 0],
        "from its north-west corner"
    );
    let site = &set.sheets[0];
    assert!(
        site.page.marks.iter().any(|mark| matches!(
            mark,
            Mark::Image { image, .. } if [image.width_px, image.height_px] == [4, 2]
        )),
        "the site plan shows it whole"
    );
    assert_eq!(plan.underlay_images.len(), 1);
    assert!(plan.underlay_images[0].starts_with("ortofoto"));
    for sheet in &set.sheets {
        if matches!(sheet.kind, SheetKind::Sections | SheetKind::Elevations) {
            assert_eq!(printed_images(&sheet.page), 0, "{:?}", sheet.kind);
        }
    }
    assert!(
        set.underlay_images_left_out().is_empty(),
        "a PDF leaves none out"
    );

    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let (dxf, _) = app
        .project_drawings_job()
        .unwrap()
        .render(SetFileFormat::Dxf, &cancelled)
        .unwrap();
    let left_out = dxf.underlay_images_left_out();
    assert_eq!(
        left_out, plan.underlay_images,
        "the DXF names what it leaves out"
    );
    let leaving = dxf
        .sheets
        .iter()
        .filter(|sheet| !sheet.underlay_images_left_out.is_empty())
        .map(|sheet| sheet.kind)
        .collect::<Vec<_>>();
    assert_eq!(leaving.len(), 2, "the site plan and the plan: {leaving:?}");
    assert!(
        dxf.sheets
            .iter()
            .all(|sheet| sheet.underlay_images.is_empty() && printed_images(&sheet.page) == 0)
    );

    assert!(app.export_project_drawings_to(&directory.path().join("set.dxf")));
    assert!(app.digest.contains(&left_out[0]), "{}", app.digest);
}

/// An orthophoto whose bytes no longer decode stops only what prints it: the PDF
/// names it, the DXF sheets, which keep to lines, export without it.
#[test]
fn an_orthophoto_that_does_not_decode_stops_the_pdf_but_not_the_dxf() {
    use crate::app::project_drawings::{ProjectDrawingsError, SetFileFormat};
    let (app, _directory) = house_on_a_parcel_with_an_orthophoto();
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let spoiled = || {
        let mut job = app.project_drawings_job().unwrap();
        job.spoil_images();
        job
    };
    let (set, files) = spoiled()
        .render(SetFileFormat::Dxf, &cancelled)
        .unwrap_or_else(|error| panic!("the DXF does not need the image: {error:?}"));
    assert_eq!(files.len(), set.sheets.len());
    match spoiled().render(SetFileFormat::Pdf, &cancelled) {
        Err(ProjectDrawingsError::UnderlayImage(name, _)) => {
            assert!(name.starts_with("ortofoto"), "{name}");
        }
        other => panic!("the PDF names the image it cannot print: {:?}", other.err()),
    }
}

/// An orthophoto with a world file as the only georeferenced underlay still makes a
/// site plan: its crosses, and the image beneath the model, not the house alone on
/// white paper.
#[test]
fn an_orthophoto_alone_makes_a_site_plan_that_prints_it() {
    use ketchup_manufacturing::project_drawings::SheetKind;
    let (app, _directory) = house_with_an_orthophoto(false);
    let set = app.project_drawings().unwrap();
    let site = &set.sheets[0];
    assert_eq!(site.kind, SheetKind::Situation);
    assert_eq!(site.underlay_lines, 0, "no cadastre");
    assert!(!site.situation.as_ref().unwrap().crosses.is_empty());
    let images = site
        .page
        .marks
        .iter()
        .filter(|mark| matches!(mark, Mark::Image { .. }))
        .count();
    assert_eq!(images, 1, "the orthophoto is the site plan's underlay");
}

/// The shapes of `shapes` that paint an image, by their place in the order.
fn textured(shapes: &[(Rect, egui::Shape)]) -> Vec<(usize, Arc<egui::Mesh>)> {
    shapes
        .iter()
        .enumerate()
        .filter_map(|(index, (_, shape))| match shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                Some((index, Arc::clone(mesh)))
            }
            _ => None,
        })
        .collect()
}

/// Měchenice MECH-10: the sheet preview beside the drawings window paints the site
/// plan's orthophoto beneath the parcel lines and the model, its corners where the PDF
/// puts them; the image is decoded on the preview's thread and becomes a texture once,
/// not every frame.
#[test]
fn the_sheet_preview_paints_the_orthophoto_beneath_the_site_plan() {
    let (mut app, _directory) = house_on_a_parcel_with_an_orthophoto();
    let site = app.project_drawings().unwrap().sheets[0].page.clone();
    let corners = site
        .marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Image { corners, .. } => Some(*corners),
            _ => None,
        })
        .unwrap();
    let context = egui::Context::default();
    drop(context.run(egui::RawInput::default(), |_| {}));
    app.start_sheet_preview(&context);
    app.finish_sheet_preview(&context);
    // A point of the screen for each millimetre of the sheet.
    let rect = Rect::from_min_size(
        egui::pos2(10.0, 20.0),
        egui::vec2(site.size_mm[0] as f32, site.size_mm[1] as f32),
    );
    let frame = || {
        let mut shapes = Vec::new();
        drop(context.run(egui::RawInput::default(), |context| {
            shapes = app.sheet_preview_shapes(context, rect);
        }));
        shapes
    };
    let shapes = frame();
    let images = textured(&shapes);
    assert_eq!(images.len(), 1, "the orthophoto in the preview");
    let (index, mesh) = &images[0];
    let painted = [0, 1, 3].map(|vertex| mesh.vertices[vertex].pos);
    for (at, corner) in painted.iter().zip(corners) {
        let wanted = egui::pos2(10.0 + corner[0] as f32, 20.0 + corner[1] as f32);
        assert!(
            at.distance(wanted) < 1e-3,
            "upper left, upper right, lower left {painted:?}, the sheet puts them at {corners:?}"
        );
    }
    let grey = egui::epaint::ColorMode::Solid(Color32::from_rgb(160, 160, 160));
    let first_grey = shapes
        .iter()
        .position(
            |(_, shape)| matches!(shape, egui::Shape::Path(path) if path.stroke.color == grey),
        )
        .unwrap();
    assert!(
        *index < first_grey,
        "beneath the parcel lines and the model"
    );
    let again = textured(&frame());
    assert_eq!(
        again[0].1.texture_id, mesh.texture_id,
        "the texture made once"
    );
}

/// A house on a 20 m S-JTSK parcel, the cadastre and an orthophoto over the
/// parcel's northern half as shown underlays; the directory holds their files.
fn house_on_a_parcel_with_an_orthophoto() -> (KetchupApp, tempfile::TempDir) {
    house_with_an_orthophoto(true)
}

/// The house and the orthophoto, and the cadastre too if `with_cadastre`.
fn house_with_an_orthophoto(with_cadastre: bool) -> (KetchupApp, tempfile::TempDir) {
    let mut app = KetchupApp::new();
    add_box(&mut app, 904, "house", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let directory = tempfile::tempdir().unwrap();
    let cadastre = directory.path().join("cadastre.dxf");
    std::fs::write(
        &cadastre,
        concat!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n",
            "0\nSECTION\n2\nENTITIES\n",
            "0\nLWPOLYLINE\n8\nparcel\n90\n4\n70\n1\n",
            "10\n-742320\n20\n-1045220\n",
            "10\n-742300\n20\n-1045220\n",
            "10\n-742300\n20\n-1045200\n",
            "10\n-742320\n20\n-1045200\n",
            "0\nENDSEC\n0\nEOF\n",
        ),
    )
    .unwrap();
    // 4 × 2 pixels of 5 m, the top row red and the bottom row blue, over the parcel's
    // northern half: x −742320…−742300, y −1045210…−1045200 metres.
    let ortho = directory.path().join("ortofoto.png");
    let image = image::RgbImage::from_fn(4, 2, |_, row| {
        image::Rgb(if row == 0 { [255, 0, 0] } else { [0, 0, 255] })
    });
    image.save(&ortho).unwrap();
    std::fs::write(
        directory.path().join("ortofoto.pgw"),
        "5.0\n0.0\n0.0\n-5.0\n-742317.5\n-1045202.5\n",
    )
    .unwrap();
    if with_cadastre {
        app.start_underlay_read(cadastre, None, None);
    }
    app.start_underlay_read(ortho, None, None);
    assert_eq!(
        app.document.current().underlays().count(),
        1 + usize::from(with_cadastre)
    );
    (app, directory)
}

/// `742300.0` as "742 300".
fn group_thousands(value: f64) -> String {
    let digits = format!("{value:.0}");
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    grouped
}

/// Permit roadmap WP-1.5: a room named, or floored, as in the library's room list, in any of
/// its languages and letter cases, is written in the sheet language; other words as given.
#[test]
fn rooms_named_from_the_library_list_are_written_in_the_sheet_language() {
    use ketchup_manufacturing::project_drawings::Room;
    let room = |name: &str, floor_finish: &str| Room {
        number: "1.01".to_owned(),
        name: name.to_owned(),
        floor_finish: floor_finish.to_owned(),
        ..Room::default()
    };
    let rooms = vec![
        room("obývacia izba", "Ceramic tiles"),
        room("Sauna", "Terazzo"),
    ];
    let written = |language| {
        crate::app::project_drawings::library_rooms(rooms.clone(), language)
            .unwrap()
            .into_iter()
            .map(|room| (room.name, room.floor_finish))
            .collect::<Vec<_>>()
    };
    let pair = |name: &str, finish: &str| (name.to_owned(), finish.to_owned());
    assert_eq!(
        written(SheetLanguage::Czech),
        [
            pair("Obývací pokoj", "Keramická dlažba"),
            pair("Sauna", "Terazzo")
        ]
    );
    assert_eq!(
        written(SheetLanguage::English),
        [
            pair("Living room", "Ceramic tiles"),
            pair("Sauna", "Terazzo")
        ]
    );
}

/// Permit roadmap WP-1.5, done when: the tiny house has its rooms labelled on its plans, named
/// from the library list in the sheet language, and the room table's sum is the usable floor
/// area within 0.01 m².
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_the_tiny_house_rooms_are_labelled_and_tabled() {
    use ketchup_manufacturing::project_drawings::Room;
    let worker = ketchup_application::evaluation::exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "tiny-house.star".into(),
            source: HOUSE.into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    app.headless_force_exact_worker_path(&worker);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    step_until(
        &mut harness,
        Duration::from_secs(300),
        "exact house never finished",
        |app| app.exact.task.is_none() && app.exact.source.is_some(),
    );
    let app = harness.state_mut();
    // 6.2 m by 4 m outside, 200 mm walls; the floors at 250 and 250 + 2550 + 235 mm.
    let room = |number: &str, name: &str, at_mm: [i32; 3]| Room {
        at_mm,
        number: number.to_owned(),
        name: name.to_owned(),
        floor_finish: "Wooden floor".to_owned(),
        ..Room::default()
    };
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Slovak);
    settings.rooms = vec![
        room("1.01", "Kitchen and living room", [3100, 2000, 350]),
        room("2.01", "sleeping loft", [3100, 2000, 3135]),
    ];
    app.store_sheet_settings(settings);
    let set = app.project_drawings().unwrap();
    let plans = views(&set)
        .filter(|summary| summary.view == ProjectView::Plan)
        .collect::<Vec<_>>();
    assert_eq!(plans.len(), 2);
    let measured = plans
        .iter()
        .map(|plan| {
            assert!(
                plan.rooms.len() == 1
                    && plan.rooms_not_measured.is_empty()
                    && plan.unnamed_spaces.is_empty(),
                "{plan:?}"
            );
            &plan.rooms[0]
        })
        .collect::<Vec<_>>();
    let named = measured
        .iter()
        .map(|room| (room.name.as_str(), room.floor_finish.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        named,
        [
            ("Kuchyňa s obývacou izbou", "Drevená podlaha"),
            ("Spacia galéria", "Drevená podlaha")
        ]
    );
    // The ground floor to the inner faces of its 200 mm walls, 5.80 m by 3.60 m, less
    // what stands in it (the stairs, the stove), never into the reveals of its windows.
    let ground = measured[0];
    assert!(
        ground.area_m2 <= 20.88 && ground.area_m2 > 20.0,
        "{ground:?}"
    );
    // The loft's floor inside the same walls has two openings in it, no part of its floor
    // (capability review run 1645 found them counted): the stairs', (14 - 1) x 230 by
    // 800 + 2 x 50 mm, open to the loft past its railings on the east, and the flue's,
    // 250 + 2 x 50 mm square, less the flue's 250 mm round, which stands in the room. Less
    // than that, too, what stands on the floor: the railings, the flue.
    let loft = measured[1];
    let stairs = 2.99 * 0.90;
    let flue = 0.35 * 0.35 - std::f64::consts::PI * 0.125 * 0.125;
    assert!(
        loft.area_m2 <= 20.88 - stairs - flue && loft.area_m2 > 20.88 - stairs - flue - 0.6,
        "{loft:?}"
    );
    let written = texts(&set);
    let area = |area_m2: f64| format!("{area_m2:.2} m²").replace('.', ",");
    for room in &measured {
        for wanted in [room.number.clone(), room.name.clone(), area(room.area_m2)] {
            assert!(written.contains(&wanted.as_str()), "{wanted}: {written:?}");
        }
    }
    // The room table sums the storeys to the usable floor area, and the named rooms
    // alone come within 0.01 m² of the floor the walls close (named or not), and it
    // writes it.
    let table = &set.rooms;
    let storeys = table
        .storeys
        .iter()
        .map(|storey| storey.area_m2)
        .sum::<f64>();
    assert!((table.area_m2 - storeys).abs() < 1e-9, "{table:?}");
    assert!(table.is_complete(), "{table:?}");
    assert!(
        (table.rooms_area_m2 - table.usable_area_m2).abs() <= 0.01 + 1e-9,
        "{table:?}"
    );
    let unrounded = measured.iter().map(|room| room.area_mm2).sum::<f64>() / 1e6;
    assert!(
        (table.area_m2 - unrounded).abs() <= 0.01 + 1e-9,
        "{table:?}"
    );
    assert!(
        written.contains(&area(table.area_m2).as_str()),
        "{written:?}"
    );
}

/// Asserts veraPDF (`ketchup_test_env::verapdf`) reads the file at `path` as PDF/A-2b.
fn assert_verapdf_passes(path: &std::path::Path) {
    let verapdf = ketchup_test_env::verapdf()
        .expect("KETCHUP_VERAPDF names the veraPDF launcher (verapdf or verapdf.bat)");
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd");
        command.arg("/C").arg(&verapdf);
        command
    } else {
        std::process::Command::new(&verapdf)
    };
    let output = command
        .args(["--flavour", "2b", "--format", "text"])
        .arg(path)
        .output()
        .expect("veraPDF runs");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        report.lines().any(|line| line.starts_with("PASS ")),
        "veraPDF does not pass {}:\n{report}\n{}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Permit WP-1.10 on what the user hands in: the set the export writes, through the
/// same render as the drawings window, as one PDF and as a PDF per sheet, with the
/// orthophoto printed as a JPEG, Slovak captions and the drawing register. Every file
/// is PDF/A-2b as veraPDF reads it, and still is once signed as a KEP is added (an
/// incremental update, by `scripts/pdf_signature_check.py`), the signature whole.
#[test]
#[ignore = "needs veraPDF and pyHanko: set KETCHUP_VERAPDF and KETCHUP_PYTHON and run with --ignored"]
fn pdfa_validation_the_exported_set_whole_and_per_sheet_passes_verapdf_also_signed() {
    use crate::app::project_drawings::{SetFileFormat, SheetRequest};
    let (mut app, directory) = house_on_a_parcel_with_an_orthophoto();
    let mut settings = app.sheet_settings();
    settings.language = Some(SheetLanguage::Slovak);
    app.store_sheet_settings(settings);
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/pdf_signature_check.py");
    for (format, stem) in [
        (SetFileFormat::Pdf, "set"),
        (SetFileFormat::SheetPdfs, "sheet"),
    ] {
        let (set, files) = app
            .project_drawings_job_for(SheetRequest {
                register: true,
                ..Default::default()
            })
            .unwrap()
            .render(format, &cancelled)
            .unwrap();
        assert_eq!(
            files.len(),
            if format == SetFileFormat::Pdf {
                1
            } else {
                set.sheets.len()
            }
        );
        assert!(
            files
                .iter()
                .any(|bytes| bytes.windows(10).any(|window| window == b"/DCTDecode")),
            "{stem}: the orthophoto is printed as a JPEG"
        );
        for (index, bytes) in files.iter().enumerate() {
            let unsigned = directory.path().join(format!("{stem}_{index}.pdf"));
            let signed = directory.path().join(format!("{stem}_{index}_signed.pdf"));
            std::fs::write(&unsigned, bytes).unwrap();
            assert_verapdf_passes(&unsigned);
            let output = std::process::Command::new(ketchup_test_env::python())
                .arg(&script)
                .arg(&unsigned)
                .arg(&signed)
                .output()
                .expect("Python runs the signing check");
            assert!(
                output.status.success(),
                "the signature of {} does not hold:\n{}\n{}",
                signed.display(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_verapdf_passes(&signed);
        }
    }
}
