//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod batch_task;
mod cad_program;
mod collision_access;
mod collision_assembly;
mod collision_brep;
mod collision_motion;
mod contact_joints;
mod copied_shapes;
mod copies;
mod dimension_operations;
mod document_session;
mod evaluation_deadline;
mod explode;
mod frame_member;
mod free_spaces;
mod group_connectivity;
mod house_collision;
mod house_panel_validation;
mod house_project_collision;
mod incremental_exact;
mod joint_operations;
mod mechanism_frame_members;
mod mechanism_workflow;
mod mesh_conversion;
mod mitred_sweep;
mod model_query;
mod model_query_catalogs;
mod motion_conditions;
mod operations_support;
mod plan_dxf_export;
mod plugin_apply;
mod program_delete;
mod program_group_copy;
mod program_isolation;
mod rule_exact_assemblies;
mod rule_exact_collisions;
mod rule_exact_measurements;
mod rule_program_annotations;
mod rule_program_ball_screw_nuts;
mod rule_program_bearings;
mod rule_program_cabinet;
mod rule_program_cabinet_height;
mod rule_program_colors;
mod rule_program_components;
mod rule_program_continuity;
mod rule_program_extras;
mod rule_program_face_shapes;
mod rule_program_groups;
mod rule_program_instances;
mod rule_program_linear_guides;
mod rule_program_local_groups;
mod rule_program_members;
mod rule_program_metadata;
mod rule_program_modeled_threads;
mod rule_program_motion;
mod rule_program_motors;
mod rule_program_named_topology;
mod rule_program_nested;
mod rule_program_operations;
mod rule_program_purchased;
mod rule_program_review;
mod rule_program_sheet_annotations;
mod rule_program_slot_profiles;
mod rule_program_split_union;
mod rule_program_support;
mod rule_program_tapped_holes;
mod rule_program_threads;
mod rule_program_through;
mod space_operations;
mod structure_operation;
mod swept_paths;
mod thermal_review;
mod timber_btlx_program;
mod typed_ops_review_and_commit;
mod validation_selection;
mod woodwop_outline;
mod woodwop_sides;
mod woodwop_through;
mod workflow_trace;

#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[path = "../../ketchup-manufacturing/tests/support/btlx_blank.rs"]
#[allow(dead_code)] // the in-blank assertions serve the exact goldens only
mod btlx_blank;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
