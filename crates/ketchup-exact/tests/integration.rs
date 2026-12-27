//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod backend;
mod boundary_surface;
mod crmath;
mod display_mesh;
mod face_measurement;
mod finish_census;
mod loft_rail;
mod mitred_sweep;
mod naming;
mod network_surface;
mod pair_query;
mod surface_blend;
mod surface_control_points;
mod sweep_into_itself;
mod thread_groove;

#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
