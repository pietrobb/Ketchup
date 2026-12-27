//! Single integration test binary for this crate: every `tests/*.rs` file is a
//! module here, so the crate links one test executable instead of one per file.

mod annotation_delete_ui;
mod application_planner_parity;
mod arrange_ui;
mod assembly_springs_panel;
mod assembly_ui;
mod body_ui;
mod cad_programs;
mod capstone;
mod capstone_chain;
mod clipboard_ui;
mod command_line;
mod component_pose_ui;
mod confirm_in_background_ui;
mod confirm_queue_ui;
mod connect_ai_e2e;
mod copy_again_ui;
mod dialog_keys_ui;
mod directions_ui;
mod drawing_planes_ui;
mod drawing_tool_stays_ready_ui;
mod drawing_tools_ui;
mod edges_close_ui;
mod exact_house_xray;
mod explode_ui;
mod face_offset_ui;
mod face_workflow_ui;
mod feature_history_ui;
mod feature_history_ui_verifier;
mod file_workflow;
mod finish_live_ui;
mod garden_studio_source_parity;
mod gravity_support_panel;
mod group_copy_ui;
mod group_shapes_ui;
mod guide_pick_ui;
mod guide_tool_ui;
mod guides_ui;
mod harness;
mod headless_shell;
mod helix_thread_tools;
mod imported_solids_ui;
mod instanced_rendering;
mod line_spatial_ui;
mod live_bridge_bootstrap;
mod live_bridge_image;
mod live_bridge_transactions;
mod local_group_drawing_ui;
mod manual_bottle_documentation;
mod manual_workflow_ui;
mod menus_ui;
mod model_dimensions_follow_ui;
mod move_one_axis_ui;
mod move_selection_ui;
mod nested_transform_ui;
mod object_measures_ui;
mod object_members_ui;
mod object_selection_ui;
mod occurrence_color_ui;
mod outline_offset_ui;
mod outliner_ui;
mod performance_ai_house;
mod production_performance;
mod program_delete_ui;
mod program_finish_ui;
mod push_pull_again_ui;
mod push_pull_contract_ui;
mod push_pull_reasons_ui;
mod rectangle_context_ui;
mod rectangle_spatial_ui;
mod rename_ui;
mod ring_push_pull_ui;
mod scale_grips_ui;
mod scene_snapping_ui;
mod selection_window_ui;
mod shape_correction_ui;
mod shape_refusal_ui;
mod sketch_tool_contract_ui;
mod snap_points_ui;
mod solid_tool_cut_ui;
mod solids_by_hand;
mod sweep_by_hand_ui;
mod timber_frame_house;
mod transform_tool_contract_ui;
mod turned_group_ui;
mod typed_values_ui;
mod undo_selection_ui;
mod validation_context;
mod validator_panel_ui;
mod viewer_export_house;
mod viewer_reference_packages;
mod viewport_shell;
mod window_texts;
mod windows_icons;

#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[test]
fn every_test_file_is_registered() {
    integration_support::assert_every_test_file_is_registered(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")),
        include_str!("integration.rs"),
    );
}
