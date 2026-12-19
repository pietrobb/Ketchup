//! Review 2026-10-09 MF-N2/MF-N3: the machine files make the parts of the
//! program's `production(tags=…)` scope whether their layers are shown or
//! hidden; without a scope they make the shown parts and leave hidden ones out.
use crate::*;
use ketchup_manufacturing::fabrication::GeneralBomItemKind;

const TIMBER: &str =
    "attributes = {'classification:ketchup.fabrication-role.v1': 'fabrication.timber-member.v1'}";
const BOUGHT: &str =
    "attributes = {'classification:ketchup.fabrication-role.v1': 'fabrication.purchased-item.v1'}";

/// Two floors of timber, a bought angle bracket and a concept wall through the
/// ground floor beam, each on its own layer, with the given layers hidden and
/// evaluated to exact solids.
fn house(scope: &str, hidden: &[&str]) -> KetchupApp {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "house.star".into(),
            source: format!(
                "box('prízemie/trám', (60, 140, 2000), at = (0, 0, 0), tags = ['prízemie'], {TIMBER})\n\
                 box('poschodie/trám', (60, 140, 2000), at = (0, 0, 3000), tags = ['poschodie'], {TIMBER})\n\
                 box('kovanie/uholník', (40, 40, 40), at = (500, 0, 0), tags = ['kovanie'], {BOUGHT})\n\
                 box('obal/stena', (3000, 160, 2500), at = (0, 50, 0), tags = ['koncept'], {TIMBER})\n\
                 {scope}"
            ),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    for name in hidden {
        let tag = app
            .document
            .current()
            .tags()
            .find(|tag| tag.name() == *name)
            .unwrap()
            .id();
        assert!(app.set_tag_visibility(tag, false), "{name}");
    }
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    app
}

/// The program names of the parts the machine files make, and how many
/// timber parts the BTLx file holds.
fn made(app: &mut KetchupApp) -> (Vec<String>, usize) {
    let projection = app.current_general_fabrication_projection().unwrap();
    let snapshot = app.document.current();
    let mut names = projection
        .bom
        .rows
        .iter()
        .flat_map(|row| &row.instances)
        .map(|path| ketchup_application::rule_program_part_name(&snapshot, path).unwrap())
        .collect::<Vec<_>>();
    names.sort();
    assert!(
        projection.bom_export(&snapshot).is_ok()
            && projection.manufacturing_export(&snapshot).is_ok(),
        "{:?} {:?} {:?} {:?} {:?}",
        projection.bom_export(&snapshot).err(),
        projection.manufacturing_export(&snapshot).err(),
        projection.bom.envelope.status,
        projection.manufacturing.envelope.status,
        projection.manufacturing.validation_state,
    );
    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    (names, btlx.matches("<Part ").count())
}

#[test]
fn without_a_production_scope_the_shown_floor_is_made_and_hidden_hardware_does_not_block_it() {
    let mut app = house("", &["poschodie", "kovanie", "koncept"]);
    assert_eq!(made(&mut app), (vec!["prízemie/trám".to_owned()], 1));
}

#[test]
fn a_production_scope_makes_its_hidden_parts_and_never_the_shown_concept() {
    let mut app = house(
        "production(tags = ['prízemie', 'poschodie', 'kovanie'])\n",
        &["poschodie", "kovanie"],
    );
    assert_eq!(
        made(&mut app),
        (
            vec![
                "kovanie/uholník".to_owned(),
                "poschodie/trám".to_owned(),
                "prízemie/trám".to_owned(),
            ],
            2
        )
    );
}

/// Operator kitchen 2026-11-28: the boards production(tags=…) names are made
/// without a fabrication role of their own, and the bought sink outside the
/// scope is left out. Without the scope a shown board with no role is still
/// named rather than left out of the machine files.
#[test]
fn a_production_scope_makes_its_boards_without_a_fabrication_role() {
    let program = |scope: &str| {
        let mut app = KetchupApp::new();
        app.apply_program_source(
            ketchup_model::document::RuleProgramSource {
                variants: Default::default(),
                file_name: "kuchyna.star".into(),
                source: format!(
                    "box('doska A', (600, 400, 12), at = (0, 0, 0), tags = ['Vyroba HPL'])\n\
                     box('doska B', (600, 400, 12), at = (0, 1000, 0), tags = ['Vyroba HPL'])\n\
                     box('drez', (400, 400, 200), at = (2000, 0, 0), tags = ['kupované'])\n\
                     {scope}"
                ),
                overrides: BTreeMap::new(),
            },
            true,
        )
        .unwrap();
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        app
    };
    let mut scoped = program("production(tags = ['Vyroba HPL'])\n");
    let projection = scoped.current_general_fabrication_projection().unwrap();
    let snapshot = scoped.document.current();
    let mut made = projection
        .bom
        .rows
        .iter()
        .flat_map(|row| row.instances.iter().map(move |path| (path, row.item_kind)))
        .map(|(path, kind)| {
            let name = ketchup_application::rule_program_part_name(&snapshot, path).unwrap();
            (name, kind)
        })
        .collect::<Vec<_>>();
    made.sort();
    assert_eq!(
        made,
        [
            ("doska A".to_owned(), GeneralBomItemKind::Manufactured),
            ("doska B".to_owned(), GeneralBomItemKind::Manufactured),
        ]
    );
    assert!(
        projection.bom_export(&snapshot).is_ok(),
        "{:?}",
        projection.bom_export(&snapshot).err()
    );

    let mut unscoped = program("");
    let refusal = unscoped
        .current_general_fabrication_projection()
        .err()
        .unwrap();
    assert!(
        format!("{refusal:?}").contains("has no fabrication role"),
        "{refusal:?}"
    );
}

/// Review 2026-10-21 MF-18: a framed layer from buildup() and a reinforcing bar
/// had no fabrication role, so the export refused the program; a bought board
/// was made and a steel post timber. Each creator now sets its role and role=
/// (or a layer's "role") changes it.
#[test]
fn every_part_creator_gives_its_part_a_fabrication_role_and_role_changes_it() {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "roles.star".into(),
            source: "buildup('s', (0, 0, 0), (1, 0, 0), (0, 0, 1), 1200, height = 2400, layers = [\n\
                     {'name': 'rám', 'thickness': 100, 'material': 'C24', 'spacing': 600, 'infill': 'vata'},\n\
                     {'name': 'osb', 'thickness': 15, 'material': 'OSB'},\n\
                     {'name': 'sdk', 'thickness': 12.5, 'material': 'SDK', 'role': PURCHASED_ITEM}])\n\
                     board('doska', (600, 18, 400), at = (2000, 0, 0), role = PURCHASED_ITEM)\n\
                     member('stĺp', (3000, 0, 0), (3000, 0, 2400), (100, 100), material = 'steel', \
                     role = MANUFACTURED_ITEM)\n\
                     rebar('prút', 12, 1000, at = (4000, 0, 0))\n\
                     bolt('skrutka', 'M8', 40, at = (5000, 0, 0))\n"
                .into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let projection = app.current_general_fabrication_projection().unwrap();
    let snapshot = app.document.current();
    assert!(
        projection.bom_export(&snapshot).is_ok(),
        "{:?}",
        projection.bom_export(&snapshot).err()
    );
    let mut kinds = BTreeMap::<String, Vec<GeneralBomItemKind>>::new();
    for row in &projection.bom.rows {
        for path in &row.instances {
            let name = ketchup_application::rule_program_part_name(&snapshot, path).unwrap();
            // "s/rám/infill 2" -> "s/rám/infill", "s/osb" stays.
            let group = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
            let group = if group.starts_with("s/rám/") && !group.ends_with("infill") {
                "s/rám frame"
            } else {
                group
            };
            kinds
                .entry(group.to_owned())
                .or_default()
                .push(row.item_kind);
        }
    }
    use GeneralBomItemKind::{Manufactured, Purchased, SiteBuilt, Timber};
    let expected = [
        ("doska", vec![Purchased]),
        ("prút", vec![Purchased]),
        ("s/osb", vec![Manufactured]),
        // Bottom plate, top plate and three members at 0, 600 and 1140.
        ("s/rám frame", vec![Timber; 5]),
        // Insulation is fitted on site, not cut on a CNC (review 10-29 MF-60).
        ("s/rám/infill", vec![SiteBuilt; 2]),
        ("s/sdk", vec![Purchased]),
        ("skrutka", vec![Purchased]),
        ("stĺp", vec![Manufactured]),
    ];
    assert_eq!(
        kinds,
        expected
            .into_iter()
            .map(|(group, kinds)| (group.to_owned(), kinds))
            .collect()
    );
}

/// Review 2026-11-02 MF-120: Tools > Assign production codes gives every made
/// piece a 12-digit code in one Undo step while the program keeps owning the
/// document, so the HOMAG package passes; a second run has nothing to assign.
#[test]
fn assigning_production_codes_lets_the_homag_package_pass() {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "shelf.star".into(),
            source: "rail = member('rail', (0, 0, 0), (1000, 0, 0), (60, 80))\n\
                     hole(rail, 'y+', at = (30, 500), diameter = 8, depth = 20)\n\
                     shelf = board('shelf', (600, 300, 18), at = (0, 300, 0))\n\
                     hole(shelf, 'z+', at = (100, 150), diameter = 8, depth = 10)\n"
                .into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let zip = |app: &mut KetchupApp| {
        let projection = app.current_general_fabrication_projection().unwrap();
        projection.woodwop_mpr_4_0_production_zip(&app.document.current(), Default::default())
    };
    let refusal = zip(&mut app).unwrap_err().to_string();
    assert!(refusal.contains("has no production code"), "{refusal}");
    assert!(app.assign_production_codes(), "{}", app.digest);
    assert!(app.document.current_rule_program().is_some());
    assert_eq!(
        app.document
            .current()
            .production_codes()
            .map(|(_, code)| code.to_owned())
            .collect::<Vec<_>>(),
        ["000000000001", "000000000002"]
    );
    zip(&mut app).unwrap_or_else(|error| panic!("{error}"));
    assert!(!app.assign_production_codes());
    assert_eq!(app.digest, app.catalog.text("digest-production-codes-kept"));
}

/// After an Open or Undo the program may still be evaluated in the background:
/// the export says so instead of waiting for it on the window's thread.
#[test]
fn an_export_while_the_program_is_evaluated_does_not_wait_for_it() {
    let mut app = house("production(tags = ['prízemie'])\n", &[]);
    let program = app.document.current_rule_program().unwrap().clone();
    let _held = app.program_evaluations.hold(&program);
    let rejection = app.current_general_fabrication_projection().err().unwrap();
    assert_eq!(rejection.code(), "fabrication.program_planning");
}

/// A hidden part is still checked when it is made: a bracket inside the hidden
/// upper floor beam blocks the machine files.
#[test]
fn a_hidden_production_part_colliding_with_another_blocks_the_machine_files() {
    let mut app = house(
        &format!(
            "box('kovanie/v trame', (40, 40, 40), at = (10, 10, 3100), tags = ['kovanie'], {BOUGHT})\n\
             production(tags = ['prízemie', 'poschodie', 'kovanie'])\n"
        ),
        &["poschodie", "kovanie"],
    );
    let projection = app.current_general_fabrication_projection().unwrap();
    assert_eq!(
        projection.manufacturing.validation_state,
        ketchup_model::validation::ValidationState::Failed
    );
    assert!(
        projection
            .manufacturing_export(&app.document.current())
            .is_err()
    );
}

/// #2706 review run 1587: File > Manufacturing > HOMAG MPR wrote the package
/// with no router, so the hole JAF mills through a 29 mm plate was refused and
/// a shaped blank lost its outline. The router tool chosen in the menu mills it.
#[test]
fn the_homag_package_mills_a_through_hole_with_the_router_tool_of_the_menu() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("jaf.zip");
    let dialogs = crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(84);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "plate.star".into(),
            source: [
                "plate = board('plate', (600, 400, 29))",
                "hole(plate, 'z+', at = (300, 100), diameter = 40, depth = 29, through = True)",
            ]
            .join("\n"),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert!(app.assign_production_codes(), "{}", app.digest);
    let refused = app.export_current_model_homag_mpr_to(&path).unwrap_err();
    assert!(
        refused.to_string().contains("vertical pocket tool number"),
        "{refused}"
    );
    app.window.btlx.homag_router_tool = 101;
    app.export_current_model_homag_mpr_to(&path)
        .unwrap_or_else(|error| panic!("{error}"));
    let zip = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).replace("\r\n", "\n");
    assert_eq!(zip.matches("<112 \\Tasche\\").count(), 1, "{zip}");
    assert!(zip.contains("RD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"), "{zip}");
    assert!(zip.contains("T_=\"101\""), "{zip}");
}

#[test]
fn jaf_zip_includes_both_setups_for_one_panel_without_changing_homag() {
    let directory = tempfile::tempdir().unwrap();
    let dialogs = crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(84);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs.clone()));
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "pair.star".into(),
            source: "p = board('panel', (800,400,29))\n\
                 hole(p, 'z-', at = (120,310), diameter = 8, depth = 14)\n\
                 hole(p, 'z+', at = (250,130), diameter = 8, depth = 10)\n"
                .into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert!(app.assign_production_codes(), "{}", app.digest);
    let single = directory.path().join("TEST0000001A.mpr");
    assert!(app.export_jaf_to(&single).is_err());
    assert!(!single.exists());
    let path = directory.path().join("pair.zip");
    let refused = app.export_jaf_to(&path).unwrap_err();
    assert!(
        refused.to_string().contains("does not end in A"),
        "{refused}"
    );
    assert!(!path.exists());
    let instance_path = app.document.current().scene_query()[0]
        .instance_path
        .clone();
    app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
        CanonicalCommand::SetProductionCode {
            instance_path,
            code: Some("TEST0000001A".into()),
        },
    ]))
    .unwrap();
    app.export_jaf_to(&path).unwrap();
    assert!(app.digest.contains("JAF"), "{}", app.digest);
    let prompts = dialogs.high_risk_prompts();
    assert!(
        prompts.last().unwrap().contains("same right stop"),
        "{prompts:?}"
    );
    let bytes = std::fs::read(path).unwrap();
    let zip = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    for side in ['A', 'B'] {
        for suffix in [".mpr", ".svg", "-setup.svg", ".dxf"] {
            assert!(zip.contains(&format!("{side}{suffix}")));
        }
    }
    assert!(zip.contains("XA=\"680\"\nYA=\"310\""));
    assert!(zip.contains("DRILL_D8_Z14\n10\n680\n20\n310\n"));
    let standard = directory.path().join("homag.zip");
    app.export_current_model_homag_mpr_to(&standard).unwrap();
    let bytes = std::fs::read(standard).unwrap();
    let zip = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    assert!(zip.contains("XA=\"120\"\nYA=\"90\""));
    assert!(!zip.contains(".dxf"));
}

/// A machine file names what it leaves unmade as work by hand: a slot cutter
/// groove in an edge left out of a Shaper package is not a hole to drill into
/// a bought part (kitchen worktops A, B, C, operator 2026-12-13).
#[test]
fn a_machine_file_leaves_what_it_does_not_make_for_the_hand() {
    let mut app = KetchupApp::new();
    let path = std::path::Path::new("kitchen-shaper.zip");
    let slot = "worktop A: the slot Pero 1 into an edge, not described as machining";
    app.show_lost(
        path,
        &Ok(crate::export_bundle::Written {
            lost: vec![slot.to_owned()],
            ..crate::export_bundle::Written::alone(path)
        }),
    );
    assert!(
        app.digest.contains(slot)
            && app.digest.contains("by hand")
            && !app.digest.contains("drill"),
        "{}",
        app.digest
    );
}
