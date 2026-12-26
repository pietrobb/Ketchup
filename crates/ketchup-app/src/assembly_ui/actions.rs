//! What the buttons of the assembly editor do.

use super::*;

impl KetchupApp {
    /// Does what a control of the editor asks for: the choice of an endpoint at once, a
    /// preview in its turn.
    pub(super) fn do_assembly_action(&mut self, action: AssemblyUiAction) {
        match action {
            AssemblyUiAction::SelectEndpointA(id) => {
                self.assembly_editor.endpoint_a = Some(id);
                self.assembly_editor.reference_a = None;
            }
            AssemblyUiAction::SelectEndpointB(id) => {
                self.assembly_editor.endpoint_b = Some(id);
                self.assembly_editor.reference_b = None;
            }
            edit => self.choice_in_turn(move |app| app.do_assembly_edit(edit)),
        }
    }

    fn do_assembly_edit(&mut self, action: AssemblyUiAction) {
        match action {
            AssemblyUiAction::Insert => {
                self.preview_insert_occurrence();
            }
            AssemblyUiAction::CreateSelectionDrawing => {
                self.preview_selection_drawing();
            }
            AssemblyUiAction::Ground(id, grounded) => {
                self.preview_ground_occurrence(id, grounded);
            }
            AssemblyUiAction::EditMate(id) => self.edit_assembly_mate(id),
            AssemblyUiAction::RemoveMate(id) => {
                self.preview_remove_assembly_mate(id);
            }
            AssemblyUiAction::PreviewMate => {
                self.preview_editor_mate();
            }
            AssemblyUiAction::PreviewPlacement => {
                self.preview_editor_placement();
            }
            AssemblyUiAction::PreviewJoint => {
                self.preview_assembly_joint_from_selection();
            }
            AssemblyUiAction::PreviewCoupling => {
                self.preview_assembly_coupling();
            }
            AssemblyUiAction::EditCoupling(id) => {
                self.edit_assembly_coupling(id);
            }
            AssemblyUiAction::PreviewDrag => {
                self.preview_assembly_drag();
            }
            AssemblyUiAction::PreviewMotionStudy => {
                self.preview_assembly_motion_study_from_selection();
            }
            AssemblyUiAction::Solve => {
                self.preview_assembly_solve();
            }
            AssemblyUiAction::SelectEndpointA(_) | AssemblyUiAction::SelectEndpointB(_) => {}
        }
    }
}
