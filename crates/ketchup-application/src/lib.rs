//! GUI-independent CAD planning, exact evaluation, validation and document sessions.

mod append_feature;
pub mod batch_task;
pub mod cam_workflow;
#[cfg(test)]
mod cancel_ratchet_tests;
mod collision;
mod contact_joints;
pub mod contents;
mod copied_shapes;
pub mod copies;
mod creation;
pub mod diagnostics;
pub mod draft_analysis;
mod drill_holes;
pub mod evaluation;
pub mod explode;
pub mod fea_workflow;
pub mod frame_member;
pub mod gravity_loads;
mod gravity_program_joints;
mod group_connectivity;
pub mod load_cases;
pub mod mass_properties;
pub mod measurement;
pub mod mechanism_workflow;
pub mod mesh_conversion;
pub mod model_query;
pub mod operation_loads;
mod part_role;
pub mod pdm_workflow;
mod planner;
mod plugin;
mod product_change;
pub mod program_delete;
pub mod program_group_copy;
pub mod program_group_name;
pub mod program_imports;
pub mod program_isolation;
mod program_part_change;
mod program_part_edit;
mod program_part_lines;
pub mod program_variants;
pub mod rejections;
mod rule_appearance;
mod rule_assembly_members;
mod rule_components;
mod rule_continuity;
mod rule_exact_collisions;
mod rule_groups;
mod rule_instances;
mod rule_metadata;
mod rule_motion;
mod rule_operations;
mod rule_part_batch;
mod rule_program;
mod rule_sheets;
mod rule_support;
mod rule_tags;
mod rule_threads;
mod sketch;
mod structure_change;
pub mod surface_control_net;
pub mod thermal_workflow;
pub mod threads;
pub mod topology;
pub mod transforms;
pub mod unused_definitions;
pub mod validation;
pub mod validation_rules;
mod worker_pool;
pub mod workflow_trace;

pub use collision::{
    ExactMotionPair, ProgramMotionCheck, exact_motion_pair_with_worker,
    verify_rule_program_assembly, verify_rule_program_motion, verify_rule_program_tool_access,
};
pub use ketchup_program::SourceLines;
pub use planner::deletion::plan_delete_selected;
pub use planner::{
    AssistantCadProgramPlan, AssistantCadResolvedProgramOutput, plan_assistant_cad_edit_program,
    plan_assistant_cad_edit_program_with_outputs, plan_part_batch, plan_rule_part_batch,
};
pub use program_part_change::{
    PartChange, RewrittenProgram, rewrite_rule_program_parts, rewrite_rule_program_parts_from,
};
pub use rule_exact_collisions::{
    ExactBaseline, ProgramEdit, apply_exact_pairs, exact_check_past_deadline, refresh_hidden_parts,
    verify_rule_program_all, verify_rule_program_exact, verify_rule_program_exact_since,
};
pub use rule_groups::plan_rule_model_batch;
pub use rule_instances::{made_parts, rule_program_part_name};
pub use rule_program::{
    RuleProgramApplyError, RuleProgramApplyResult, RuleProgramChange, RuleProgramPlan,
    plan_rule_program, plan_rule_program_cancellable, plan_rule_program_from,
    plan_rule_program_reading,
};
pub use worker_pool::on_pooled_worker;

mod session;
pub use plugin::PluginApplyError;
pub use session::{DocumentSession, RecoveryState, SaveOptions, SessionError, SessionSettings};
pub use validation::{
    AssistantValidationSelection, StructuralValidationScope, scoped_static_load_report,
};

pub use ketchup_assistant::sidecar::{AssistantCadEditOperation, AssistantCadEditProgram};
