//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod brace_joints;
mod brace_load_duration;
mod bracing_edge;
mod buildup;
mod calculation;
mod calculation_texts;
mod certain_overlaps;
mod changes;
mod cnc_dxf;
mod components;
mod connectivity;
mod contact_review;
mod cutting;
mod declared_bracing_bypasses;
mod declared_bracing_doubts;
mod deep_values;
mod document;
mod drill_finished;
mod drill_material;
mod edge_finish_fit;
mod exact_shapes;
mod example_programs;
mod expect;
mod face_at;
mod faces;
mod fasteners;
mod free_space;
mod ground_paths;
mod hand_calculation;
mod joint_links;
mod joint_ratings;
mod load_path;
mod loop_overwrites;
mod material_hatch;
mod member_design;
mod member_loads;
mod member_orientation;
mod motion;
mod near_gap;
mod openings;
mod opposing_holes;
mod overlapping_parts;
mod play;
mod profile_arcs;
mod program;
mod purchased;
mod quote;
mod relations;
mod report_before_exact;
mod report_material;
mod revolve_bounds;
mod shop_golden;
mod site;
mod snap_fit;
mod support;
mod sweep_loft;
mod takeoff_house;
mod thermal;
mod unverified_report;
mod workshop;

#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
