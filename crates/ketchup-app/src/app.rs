//! `KetchupApp` methods grouped by responsibility. Each child module adds one
//! `impl KetchupApp` block next to the free helpers it needs; the state stays
//! in the crate root.

pub(crate) mod annotations_view;
#[cfg(test)]
#[path = "app/annotations_view_tests.rs"]
mod annotations_view_tests;
pub(crate) mod arrange;
pub(crate) mod blank_drawing;
#[cfg(test)]
#[path = "app/blank_drawing_tests.rs"]
mod blank_drawing_tests;
pub(crate) mod btlx_settings;
mod cad_program;
mod cam_export;
pub(crate) mod clipboard;
mod command_reasons;
#[cfg(test)]
#[path = "app/command_reasons_tests.rs"]
mod command_reasons_tests;
mod command_words;
pub(crate) mod commands;
mod component_authoring;
#[cfg(test)]
#[path = "app/component_authoring_tests.rs"]
pub(crate) mod component_authoring_tests;
pub(crate) mod connect_ai;
mod copied_cards;
pub(crate) mod copy_selection;
pub(crate) mod dialog_keys;
pub(crate) mod dimension_style;
pub(crate) mod dimensions_ui;
#[cfg(test)]
#[path = "app/dimensions_ui_tests.rs"]
mod dimensions_ui_tests;
mod direction_paint;
pub(crate) mod directions;
#[cfg(test)]
#[path = "app/directions_tests.rs"]
mod directions_tests;
pub(crate) mod display_settings;
pub(crate) mod dock;
mod dock_fold;
#[cfg(test)]
#[path = "app/dock_fold_tests.rs"]
mod dock_fold_tests;
mod document;
pub(crate) mod draft;
mod drawing;
#[cfg(test)]
#[path = "app/drawing_document_tests.rs"]
mod drawing_document_tests;
pub(crate) mod drawing_export_activity;
pub(crate) mod drawing_sheet_export;
#[cfg(test)]
#[path = "app/drawing_sheet_export_tests.rs"]
mod drawing_sheet_export_tests;
pub(crate) mod drawn_preview;
pub(crate) mod dwg_import;
#[cfg(test)]
#[path = "app/dwg_import_tests.rs"]
mod dwg_import_tests;
mod edge_drawing;
mod exact;
pub(crate) mod exact_candidate;
pub(crate) mod exact_confirmation;
pub(crate) mod exact_import_activity;
#[cfg(test)]
#[path = "app/exact_import_activity_tests.rs"]
mod exact_import_activity_tests;
pub(crate) mod exchange_export;
mod export;
mod fabrication_projection;
mod fea_review;
pub(crate) mod feature_card;
pub(crate) mod file_activity;
mod file_menu;
mod finish_commit;
mod finish_pick;
pub(crate) mod flat_face;
pub(crate) mod followed_dimensions;
#[cfg(test)]
pub(crate) mod followed_dimensions_tests;
pub(crate) mod frame_bounds;
mod grouping;
pub(crate) mod guide_tool;
#[cfg(test)]
#[path = "app/guide_tool_tests.rs"]
mod guide_tool_tests;
pub(crate) mod guides_view;
mod hand_cut;
#[cfg(test)]
#[path = "app/hidden_selection_tests.rs"]
mod hidden_selection_tests;
pub(crate) mod hole;
mod hover_choice;
mod hover_readout;
#[cfg(test)]
#[path = "app/icon_button_tests.rs"]
mod icon_button_tests;
mod import;
pub(crate) mod import_file;
#[cfg(test)]
#[path = "app/interactive_house_tests.rs"]
mod interactive_house_tests;
mod joined_bodies;
pub(crate) mod joints_ui;
#[cfg(test)]
#[path = "app/joints_ui_tests.rs"]
mod joints_ui_tests;
mod kept_cards;
pub(crate) mod lineweights;
#[cfg(test)]
#[path = "app/lineweights_tests.rs"]
mod lineweights_tests;
pub(crate) mod live_exact_preview;
mod local_edit;
mod local_outliner;
pub(crate) mod local_time;
pub(crate) mod loose_edges;
pub(crate) mod measure_axis;
pub(crate) mod mesh_export_activity;
pub(crate) mod mesh_overlay;
mod mirror;
mod model_dimension_tool;
#[cfg(test)]
#[path = "app/model_dimension_tool_tests.rs"]
mod model_dimension_tool_tests;
mod moved_parts;
pub(crate) mod new_outline;
pub(crate) mod object_pick;
#[cfg(test)]
#[path = "app/object_pick_tests.rs"]
mod object_pick_tests;
pub(crate) mod occurrence_overlay;
mod opening_view;
pub(crate) mod ortho;
#[cfg(test)]
#[path = "app/ortho_tests.rs"]
mod ortho_tests;
pub(crate) mod outline_offset;
mod outliner;
pub(crate) mod overlay_edges;
mod part_card;
mod part_search;
pub(crate) mod patterns;
pub(crate) mod pdm_activity;
pub(crate) mod picked_face;
pub(crate) mod picked_mark;
mod polygon_tool;
pub(crate) mod presentation_dialog;
pub(crate) mod presentation_export;
pub(crate) mod print_window;
#[cfg(test)]
#[path = "app/print_window_tests.rs"]
mod print_window_tests;
#[cfg(test)]
#[path = "app/production_export_tests.rs"]
mod production_export_tests;
pub(crate) mod profile_extrusion;
pub(crate) mod profile_source;
#[cfg(test)]
#[path = "app/program_isolation_tests.rs"]
mod program_isolation_tests;
#[cfg(test)]
#[path = "program_outliner_tests.rs"]
mod program_outliner_tests;
pub(crate) mod project_drawings;
#[cfg(test)]
#[path = "app/project_drawings_tests.rs"]
mod project_drawings_tests;
pub(crate) mod push_pull_gesture;
#[cfg(test)]
#[path = "app/push_pull_house_tests.rs"]
mod push_pull_house_tests;
pub(crate) mod push_pull_plan;
pub(crate) mod raster_underlay;
pub(crate) mod received_comments;
pub(crate) mod rename;
mod revision_rows;
pub(crate) mod room_table_file;
mod save_activity;
pub(crate) mod saved_views;
mod scale_grips;
mod scale_shape;
pub(crate) mod scene_plan;
#[cfg(test)]
#[path = "app/scene_tabs_tests.rs"]
mod scene_tabs_tests;
pub(crate) mod screen_projector;
mod section;
mod selection;
pub(crate) mod selection_history;
pub(crate) mod selection_position_ui;
mod shape_correction;
mod shaper_export;
mod sheet_annotations;
#[cfg(test)]
mod sheet_annotations_tests;
mod sheet_annotations_ui;
pub(crate) mod sheet_preview;
#[cfg(test)]
mod sheet_preview_tests;
mod shell;
mod skp_export;
pub(crate) mod skp_import;
pub(crate) mod spaces_ui;
#[cfg(test)]
#[path = "app/spaces_ui_tests.rs"]
mod spaces_ui_tests;
pub(crate) mod stale_ai_clients;
mod startup_arguments;
pub(crate) mod stl_import_activity;
#[cfg(test)]
#[path = "app/stl_import_activity_tests.rs"]
mod stl_import_activity_tests;
mod storey_table;
mod structure;
pub(crate) mod style_library;
pub(crate) mod sweep_path;
pub(crate) mod sweep_tool;
#[cfg(test)]
#[path = "app/tag_toggle_tests.rs"]
mod tag_toggle_tests;
mod tags;
mod takeoff;
#[cfg(test)]
#[path = "app/takeoff_tests.rs"]
mod takeoff_tests;
mod thermal_review;
mod thread_display;
#[cfg(test)]
#[path = "app/thread_display_tests.rs"]
mod thread_display_tests;
mod through_opening;
pub(crate) mod tool_gesture;
mod tool_rail;
mod tool_snaps;
mod topological_hit;
mod transform;
mod typed_notes;
mod ui_fonts;
pub(crate) mod underlay;
mod underlay_angular_dimension_tool;
#[cfg(test)]
#[path = "app/underlay_angular_dimension_tool_tests.rs"]
mod underlay_angular_dimension_tool_tests;
mod underlay_arc_grips;
#[cfg(test)]
#[path = "app/underlay_arc_grips_tests.rs"]
mod underlay_arc_grips_tests;
mod underlay_brush;
#[cfg(test)]
#[path = "app/underlay_brush_tests.rs"]
mod underlay_brush_tests;
#[cfg(test)]
#[path = "app/underlay_copy_again_tests.rs"]
mod underlay_copy_again_tests;
#[cfg(test)]
#[path = "app/underlay_ctrl_z_tests.rs"]
mod underlay_ctrl_z_tests;
pub(crate) mod underlay_dimension_card;
#[cfg(test)]
#[path = "app/underlay_dimension_card_tests.rs"]
mod underlay_dimension_card_tests;
#[cfg(test)]
#[path = "app/underlay_dimension_line_tests.rs"]
mod underlay_dimension_line_tests;
#[cfg(test)]
#[path = "app/underlay_dimension_scale_tests.rs"]
mod underlay_dimension_scale_tests;
pub(crate) mod underlay_dimension_tool;
#[cfg(test)]
#[path = "app/underlay_dimension_tool_tests.rs"]
mod underlay_dimension_tool_tests;
pub(crate) mod underlay_draw;
#[cfg(test)]
#[path = "app/underlay_draw_layer_tests.rs"]
mod underlay_draw_layer_tests;
pub(crate) mod underlay_edit;
#[cfg(test)]
#[path = "app/underlay_edit_tests.rs"]
mod underlay_edit_tests;
mod underlay_elevation_mark_tool;
#[cfg(test)]
#[path = "app/underlay_elevation_mark_tool_tests.rs"]
mod underlay_elevation_mark_tool_tests;
pub(crate) mod underlay_export;
pub(crate) mod underlay_extrude;
pub(crate) mod underlay_fit_tool;
pub(crate) mod underlay_grips;
#[cfg(test)]
#[path = "app/underlay_grips_tests.rs"]
mod underlay_grips_tests;
mod underlay_groups;
#[cfg(test)]
#[path = "app/underlay_groups_tests.rs"]
mod underlay_groups_tests;
pub(crate) mod underlay_hatch_card;
#[cfg(test)]
#[path = "app/underlay_hatch_card_tests.rs"]
mod underlay_hatch_card_tests;
mod underlay_hatch_editor;
#[cfg(test)]
#[path = "app/underlay_hatch_editor_tests.rs"]
mod underlay_hatch_editor_tests;
#[cfg(test)]
#[path = "app/underlay_hatch_grips_tests.rs"]
mod underlay_hatch_grips_tests;
pub(crate) mod underlay_hatch_tool;
#[cfg(test)]
#[path = "app/underlay_hatch_tool_tests.rs"]
mod underlay_hatch_tool_tests;
#[cfg(test)]
#[path = "app/underlay_kept_as_read_tests.rs"]
mod underlay_kept_as_read_tests;
mod underlay_leader_tool;
#[cfg(test)]
#[path = "app/underlay_leader_tool_tests.rs"]
mod underlay_leader_tool_tests;
mod underlay_line_tool;
pub(crate) mod underlay_linetypes;
#[cfg(test)]
#[path = "app/underlay_linetypes_tests.rs"]
mod underlay_linetypes_tests;
pub(crate) mod underlay_loose_dimensions;
#[cfg(test)]
#[path = "app/underlay_loose_dimensions_tests.rs"]
mod underlay_loose_dimensions_tests;
mod underlay_preselect;
#[cfg(test)]
#[path = "app/underlay_preselect_tests.rs"]
mod underlay_preselect_tests;
#[cfg(test)]
#[path = "app/underlay_prompts_tests.rs"]
mod underlay_prompts_tests;
mod underlay_properties;
#[cfg(test)]
#[path = "app/underlay_properties_tests.rs"]
mod underlay_properties_tests;
mod underlay_quick_dimension_tool;
#[cfg(test)]
#[path = "app/underlay_quick_dimension_tool_tests.rs"]
mod underlay_quick_dimension_tool_tests;
mod underlay_radial_dimension_tool;
#[cfg(test)]
#[path = "app/underlay_radial_dimension_tool_tests.rs"]
mod underlay_radial_dimension_tool_tests;
mod underlay_selection_commands;
#[cfg(test)]
#[path = "app/underlay_selection_commands_tests.rs"]
mod underlay_selection_commands_tests;
pub(crate) mod underlay_snapping;
#[cfg(test)]
#[path = "app/underlay_snapping_tests.rs"]
mod underlay_snapping_tests;
#[cfg(test)]
#[path = "app/underlay_tests.rs"]
mod underlay_tests;
pub(crate) mod underlay_text_card;
#[cfg(test)]
#[path = "app/underlay_text_card_tests.rs"]
mod underlay_text_card_tests;
pub(crate) mod underlay_transform;
#[cfg(test)]
#[path = "app/underlay_transform_tests.rs"]
mod underlay_transform_tests;
mod underlay_view;
mod underlay_weights;
#[cfg(test)]
#[path = "app/underlay_weights_tests.rs"]
mod underlay_weights_tests;
#[cfg(test)]
#[path = "app/underlay_window_tests.rs"]
mod underlay_window_tests;
mod view_context_menu;
mod view_drag;
pub(crate) mod view_place_history;
mod viewer_export;
mod viewer_export_activity;
pub(crate) mod viewer_settings;
#[cfg(test)]
#[path = "app/viewer_settings_tests.rs"]
mod viewer_settings_tests;
#[cfg(test)]
#[path = "app/viewer_workflow_tests.rs"]
mod viewer_workflow_tests;
mod viewport;
mod viewport_paint;
pub(crate) mod waiting_input;
pub(crate) mod work_recovery_activity;
mod workshop_export;
pub(crate) mod written_drawings;

pub(crate) use cam_export::{CamExportDialog, CamProgramRun, Machining};
pub(crate) use commands::*;
pub(crate) use copied_cards::ToldParts;
pub(crate) use document::SaveFailure;
pub(crate) use drawing::*;
pub(crate) use fea_review::FeaReviewDialog;
pub(crate) use local_edit::LocalEdit;
pub(crate) use object_pick::PickedObject;
pub(crate) use overlay_edges::ProjectedEdge;
pub(crate) use push_pull_plan::{PushPullAmount, PushPullRefusal, push_pull_batch};
pub(crate) use scale_grips::{ScaleInput, axis_drives};
#[cfg(test)]
pub(crate) use section::SECTION_COLOR;
pub(crate) use section::{plane_at, section_json};
pub(crate) use shell::*;
pub(crate) use structure::*;
pub(crate) use thermal_review::ThermalReviewDialog;
pub(crate) use transform::*;
pub(crate) use viewport::*;
