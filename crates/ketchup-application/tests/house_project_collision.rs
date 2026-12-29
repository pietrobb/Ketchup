//! The demo house (examples/programs/house-project.star, 1855 parts, 1813 timber members) has
//! no overlap in the exact collision check: every joint is cut into the receiving
//! member. Every timber member exports to BTLx as a stock box with its cuts.
use ketchup_application::{DocumentSession, SessionSettings, verify_rule_program_all};
use ketchup_model::document::RuleProgramSource;
use ketchup_model::persistence::ContainerData;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

const HOUSE: &str = include_str!("../../../examples/programs/house-project.star");

const BUDGET: Duration = Duration::from_secs(if cfg!(debug_assertions) { 1200 } else { 300 });

#[test]
#[ignore = "release-only: about a minute of exact geometry; run with --ignored"]
fn the_demo_house_has_no_collisions_in_the_exact_check() {
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "house-project.star".to_owned(),
                source: HOUSE.to_owned(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap();
    let mut report = applied.report;
    let summary = verify_rule_program_all(
        &applied.snapshot,
        &applied.model,
        &mut report,
        &ContainerData::default(),
        None,
        ketchup_application::program_isolation::CheckDeadline::after(BUDGET),
        Arc::new(AtomicBool::new(false)),
    )
    .expect("the house has a collision summary");
    assert_eq!(summary["state"], "verified", "{summary:#}");
    assert_eq!(summary["collisions"], 0, "{summary:#}");
    assert_eq!(summary["unresolved"], 0, "{summary:#}");
}

/// Every timber member of the house is a stock box with cuts that BTLx describes,
/// and the export of the whole house passes its own collision check.
#[test]
#[ignore = "release-only: exact geometry of the whole house; run with --ignored"]
fn the_demo_house_exports_every_timber_member_to_btlx() {
    let mut session = DocumentSession::new(SessionSettings::default());
    let snapshot = session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "house-project.star".to_owned(),
                source: HOUSE.to_owned(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap()
        .snapshot;
    assert_every_member_exports_to_btlx(&snapshot);
}

/// The sample users open, examples/house-project.ketchup, is the house of the
/// current program and exports like it.
#[test]
#[ignore = "release-only: exact geometry of the whole house; run with --ignored"]
fn the_house_sample_is_the_current_program_and_exports_to_btlx() {
    let session = current_sample("house-project.ketchup", HOUSE);
    assert_every_member_exports_to_btlx(&session.snapshot());
}

/// Review run 1915: a click tells what the program in the sample says, not the file beside it.
#[test]
fn the_table_sample_is_the_current_program() {
    let table = include_str!("../../../examples/programs/table.star");
    current_sample("programs/table.ketchup", table);
}

/// Opens a copy of a sample in `examples`, which must hold the program `source`.
/// `KETCHUP_UPDATE_GOLDEN=1` applies the program to the sample (keeping its scenes and
/// tags) and saves it first.
fn current_sample(sample: &str, source: &str) -> DocumentSession {
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(sample);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.ketchup");
    std::fs::copy(&sample, &path).unwrap();
    let mut session = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    if ketchup_test_env::update_golden() {
        let mut program = session.rule_program().unwrap().clone();
        program.source = source.replace("\r\n", "\n");
        session.apply_rule_program(program, false).unwrap();
        session
            .save(&path, ketchup_application::SaveOptions { overwrite: true })
            .unwrap();
        std::fs::copy(&path, &sample).unwrap();
    }
    assert_eq!(
        session.rule_program().unwrap().source.replace("\r\n", "\n"),
        source.replace("\r\n", "\n"),
        "regenerate the sample with KETCHUP_UPDATE_GOLDEN=1"
    );
    session
}

fn assert_every_member_exports_to_btlx(snapshot: &ketchup_model::document::Snapshot) {
    use ketchup_application::validation::fabrication_collision_validation_with_worker;
    use ketchup_manufacturing::fabrication::{
        BtlxExportOptions, BtlxProfileProcessingRequest, GeneralBomItemKind,
        project_general_fabrication,
    };
    use ketchup_model::exact_brep_graph::ExactBRepGraph;
    use ketchup_model::exact_product::{ExactBodyPackage, ExactResultRegistry};
    use ketchup_model::exact_validation::GeneralBodyParticipant;

    let mut worker = crate::operations_support::worker();
    let occurrences = snapshot.scene_query();
    let packages = occurrences
        .iter()
        .map(|occurrence| {
            let definition = snapshot.definition(occurrence.definition_id).unwrap();
            let graph = ExactBRepGraph::from_snapshot(
                snapshot,
                occurrence.definition_id,
                *definition.feature_ids().last().unwrap(),
            )
            .unwrap();
            std::sync::Arc::new(ExactBodyPackage::from(
                worker.evaluate_exact_brep_graph(&graph).unwrap(),
            ))
        })
        .collect::<Vec<_>>();
    let registry = ExactResultRegistry::accept(snapshot, packages).unwrap();
    let tolerance = snapshot.tolerance();
    let participants = occurrences
        .iter()
        .map(|occurrence| {
            GeneralBodyParticipant::accept(
                snapshot,
                &registry,
                occurrence.instance_path.clone(),
                tolerance,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let validation = fabrication_collision_validation_with_worker(
        snapshot,
        &participants,
        &ContainerData::default(),
        None,
        BUDGET,
    )
    .unwrap();
    assert_eq!(validation.cases.len(), participants.len() - 1);
    let projection = project_general_fabrication(
        snapshot,
        &registry,
        &validation.cases,
        &validation.report,
        tolerance,
        &ketchup_manufacturing::fabrication::shown_parts(snapshot),
    )
    .unwrap();
    assert!(
        projection.manufacturing.unresolved_sources.is_empty(),
        "{} members are not a stock box with cuts",
        projection.manufacturing.unresolved_sources.len()
    );
    let timber = projection
        .bom
        .rows
        .iter()
        .filter(|row| row.item_kind == GeneralBomItemKind::Timber)
        .map(|row| row.quantity)
        .sum::<usize>();
    // The program's own count of timber members, not a number kept by hand.
    let members = ketchup_program::evaluate("house-project.star", HOUSE, &Default::default())
        .unwrap()
        .model
        .parts
        .iter()
        .filter(|part| {
            part.attributes
                .get("classification:ketchup.fabrication-role.v1")
                .is_some_and(|role| role == "fabrication.timber-member.v1")
        })
        .count();
    assert!(members > 1800, "{members}");
    assert_eq!(timber, members);
    // The concrete footings and the chimney are site-built BOM items, not left
    // out and not machined (review 2026-10-19 MF-15).
    let parts = occurrences.len();
    let site_built = projection
        .bom
        .rows
        .iter()
        .filter(|row| row.item_kind == GeneralBomItemKind::SiteBuilt)
        .map(|row| row.quantity)
        .sum::<usize>();
    assert_eq!(site_built, parts - members, "{parts} parts");
    // the house is larger than the unscoped collision scene (512 occurrences)
    assert_eq!(
        validation.report.state,
        ketchup_model::validation::ValidationState::Passed,
        "{:?}",
        validation.report.unresolved_conditions
    );
    let btlx = projection
        .btlx_2_3_1_export_with_options(
            snapshot,
            BtlxExportOptions {
                profile_processing_request: BtlxProfileProcessingRequest::PortableFreeContour,
                ..Default::default()
            },
        )
        .unwrap();
    let xml = String::from_utf8(btlx).unwrap();
    let pieces = xml
        .split("<Part ")
        .skip(1)
        .map(|part| {
            let part = format!(" {part}");
            let start = part.find(" Count=\"").unwrap() + 8;
            part[start..start + part[start..].find('"').unwrap()]
                .parse::<usize>()
                .unwrap()
        })
        .sum::<usize>();
    assert_eq!(pieces, members);
    // Every processing lies in its blank up to the air of a through cut. A
    // cutter that is a neighbouring member's whole section (a clamp against
    // a sloped rafter, a horizontal beam notch in a rafter) is not clipped to
    // the member it cuts and reaches further out; each of those is pinned
    // with its overshoot. A processing in a wrong frame leaves the blank by a
    // large part of a member dimension or changes a pinned overshoot.
    let pinned = crate::btlx_blank::btlx_machining_overshoots(&xml)
        .into_iter()
        .filter(|(_, _, overshoot)| *overshoot > crate::btlx_blank::HOUSE_CUTTER_MARGIN_MM)
        .map(|(designation, ordinal, overshoot)| {
            format!("{designation}\t{ordinal}\t{overshoot:.1}\n")
        })
        .collect::<String>();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/house-project-btlx-overshoots.tsv");
    if ketchup_test_env::update_golden() {
        std::fs::write(&path, &pinned).unwrap();
    }
    assert_eq!(
        pinned,
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n"),
        "processings reaching more than {} mm out of their blank",
        crate::btlx_blank::HOUSE_CUTTER_MARGIN_MM
    );
}
