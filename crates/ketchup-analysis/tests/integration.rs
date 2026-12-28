//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod fea;
mod fea_bar;
mod fea_coupling;
mod fea_frame;
mod fea_modal;
mod fea_plane;
mod fea_sparse;
mod fea_thermal;
mod mechanism;
mod mechanism_frames;
mod mechanism_slope;
mod signed_validator_packages;

#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
