//! File > Manufacturing > Shaper Origin (operator 2026-11-28): the menu writes
//! one ZIP of the SVGs Origin cuts each made part from, after the same consent
//! as every release of a shop file.

use super::interchange::open_file_submenu;
use super::*;

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn the_shaper_origin_file_command_writes_the_svgs_and_the_report_in_a_zip() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("shaper.zip");
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_export(&path)
        .always_confirm_high_risk_as(84);
    let script = dialogs.clone();
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ClassificationDimensionId(100),
                name: ketchup_manufacturing::fabrication::FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(
                    ClassificationCategoryId(101),
                    ketchup_manufacturing::fabrication::TIMBER_MEMBER_ROLE_V1.to_owned(),
                )],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: OccurrenceId(1),
                dimension_id: ClassificationDimensionId(100),
                category_id: Some(ClassificationCategoryId(101)),
            },
        ]))
        .unwrap();
    install_initial_graph_result(&mut app);
    let digest = app.document.current().canonical_digest();
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run();
    open_file_submenu(&mut harness, "menu-file-manufacturing");
    let export = harness
        .state()
        .command_label(AppCommand::ExportShaperOrigin);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, &export)
        .click();
    harness.run();

    assert_eq!(
        harness.state().document.current().canonical_digest(),
        digest,
        "an export does not change the model"
    );
    let zip = std::fs::read(&path).unwrap_or_else(|_| panic!("{}", harness.state().digest));
    assert!(
        zip.starts_with(b"PK")
            && contains(&zip, " A.svg")
            && contains(&zip, ketchup_manufacturing::fabrication::SHAPER_REPORT)
            && contains(&zip, "shaper:cutType=\"outside\""),
        "the package holds face A of the part and the report"
    );
    assert!(
        harness.state().digest.contains(&path.display().to_string()),
        "{}",
        harness.state().digest
    );
    assert_eq!(script.export_requests()[0].extension, "zip");
    let receipt = harness.state().last_side_effect_receipt().unwrap();
    assert_eq!(
        receipt.scope().class(),
        HighRiskClass::ReleaseManufacturingExportWithWarnings
    );
    assert_eq!(receipt.operation(), "release-shaper-origin");

    // A second export asks before it replaces the package, and a destination
    // that is not a ZIP is refused.
    assert!(
        harness
            .state_mut()
            .export_current_shaper_origin_to(&path)
            .is_ok()
    );
    assert_eq!(
        harness.state().side_effect_receipts[1].scope().class(),
        HighRiskClass::Overwrite
    );
    assert_eq!(std::fs::read(&path).unwrap(), zip);
    assert!(
        harness
            .state_mut()
            .export_current_shaper_origin_to(&directory.path().join("shaper.svg"))
            .is_err()
    );
}
