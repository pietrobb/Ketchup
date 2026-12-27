//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod assembly_contract;
mod assembly_ground_contacts;
mod assembly_joint_types;
mod assembly_kinematics_contract;
mod assembly_motion_couplings;
mod assembly_recipe;
mod assembly_springs;
mod body_contract;
mod cam_plan;
mod component_replacement_impact;
mod component_replacement_impact_verifier;
mod digest_formats;
mod dimension_anchors;
mod document_revisions;
mod drawing_pens;
mod dxf_import;
mod dxf_layer_names;
mod dxf_resilience;
mod dxf_revision_overlay;
mod exact_brep_graph;
mod exact_brep_graph_resources;
mod exact_parameter_editing;
mod exact_parameter_editing_verifier;
mod face_ref_migration;
mod feature_history;
mod feature_history_verifier;
mod format_golden;
mod free_workplane;
mod generic_sketch_pocket;
mod group_conversion;
mod guides;
mod human_confirmation;
mod import_contract;
mod joint_format_migration;
mod large_document_history;
mod legacy_migration;
mod mechanical_contract;
mod mechanism_catalogue;
mod mesh_recognition;
mod mitred_sweep;
mod native_persistence;
mod occurrence_fork_impact;
mod orthographic_drawing;
mod pad_migration;
mod pad_pocket;
mod parameter_graph;
mod parser_fuzz;
mod pdfa_validation;
mod product_document;
mod production_codes;
mod profile_migration;
mod proposal_instance_path_collections;
mod shared_change_impact;
mod sketch_dof;
mod sketchup_scene_import;
mod state_view;
mod stl_import;
mod suffix_suppress_resume;
mod suffix_suppress_resume_verifier;
mod topology_identity;
mod underlay;
mod underlay_angular_dimensions;
mod underlay_attribute_texts;
mod underlay_colors;
mod underlay_curves;
mod underlay_dimensions;
mod underlay_dimensions_follow;
mod underlay_dxf_draw_order;
mod underlay_dxf_write;
mod underlay_edits;
mod underlay_elevation_marks;
mod underlay_fill;
mod underlay_groups;
mod underlay_hatches;
mod underlay_kept_as_read;
mod underlay_layering;
mod underlay_leaders;
mod underlay_linetypes;
mod underlay_matching;
mod underlay_moves;
mod underlay_objects;
mod underlay_print_window;
mod underlay_quick_dimensions;
mod underlay_radial_dimensions;
mod underlay_read_dimensions;
mod underlay_released_readers;
mod underlay_snap;
mod underlay_style;
mod underlay_text;
mod underlay_texts;
mod underlay_weights;
mod workplane_sketch;

#[path = "support/integration_support.rs"]
mod integration_support;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
