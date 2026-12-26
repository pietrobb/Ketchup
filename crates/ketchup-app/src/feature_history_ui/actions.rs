//! What the buttons of the feature and revision history do.

use super::*;

impl KetchupApp {
    /// Does what a control of the feature history asks for: a choice of what is shown at once, a
    /// preview or an edit in its turn.
    pub(super) fn do_feature_history_action(&mut self, action: FeatureHistoryUiAction) {
        match action {
            FeatureHistoryUiAction::SelectDefinition(id) => {
                self.feature_history.definition = Some(id);
                self.feature_history.selected_body = None;
                self.feature_history.selected_feature = None;
                self.feature_history.selected_parameter = None;
                self.feature_history.parameter_source = None;
                self.feature_history.replacement_target = None;
            }
            FeatureHistoryUiAction::SelectBody(id) => {
                self.feature_history.selected_body = Some(id);
                self.feature_history.selected_feature = None;
                self.feature_history.selected_parameter = None;
                self.feature_history.parameter_source = None;
                self.digest = self.catalog.format(
                    "feature-history-selected-body",
                    &BTreeMap::from([("id", id.0.to_string())]),
                );
            }
            FeatureHistoryUiAction::SelectFeature(id) => {
                self.feature_history.selected_feature = Some(id);
                self.feature_history.selected_sketch_entity = None;
                self.feature_history.selected_sketch_constraint = None;
                self.feature_history.selected_parameter = None;
                self.feature_history.parameter_source = None;
                self.digest = self.catalog.format(
                    "feature-history-selected-feature",
                    &BTreeMap::from([("id", id.0.to_string())]),
                );
            }
            FeatureHistoryUiAction::SelectSketchEntity(entity_id) => {
                self.feature_history.selected_sketch_entity = Some(entity_id);
            }
            FeatureHistoryUiAction::SelectSketchConstraint(constraint_id) => {
                self.feature_history.selected_sketch_constraint = Some(constraint_id);
            }
            FeatureHistoryUiAction::SelectParameter(target) => {
                self.feature_history.selected_parameter = Some(target);
                self.feature_history.parameter_source = None;
            }
            FeatureHistoryUiAction::SelectReplacementTarget(target) => {
                self.feature_history.replacement_target = Some(target);
            }
            edit => self.choice_in_turn(move |app| app.do_feature_history_edit(edit)),
        }
    }

    fn do_feature_history_edit(&mut self, action: FeatureHistoryUiAction) {
        match action {
            FeatureHistoryUiAction::PreviewEdit => {
                self.prepare_feature_history_edit();
            }
            FeatureHistoryUiAction::PreviewMove => {
                self.prepare_feature_profile_translation();
            }
            FeatureHistoryUiAction::PreviewSuppress => {
                if let Some(feature_id) = self.feature_history.selected_feature {
                    self.prepare_feature_history_mutation(BodyHistoryMutation::SuppressFrom(
                        feature_id,
                    ));
                }
            }
            FeatureHistoryUiAction::PreviewResume => {
                self.prepare_feature_history_mutation(BodyHistoryMutation::Resume);
            }
            FeatureHistoryUiAction::PreviewReplacement => {
                self.prepare_component_replacement();
            }
            FeatureHistoryUiAction::PreviewSketchConstruction(construction) => {
                self.prepare_sketch_construction(construction);
            }
            FeatureHistoryUiAction::PreviewCreateSketchConstraint => {
                self.prepare_create_sketch_constraint();
            }
            FeatureHistoryUiAction::PreviewReplaceSketchConstraint => {
                self.prepare_replace_sketch_constraint();
            }
            FeatureHistoryUiAction::PreviewDeleteSketchConstraint => {
                self.prepare_delete_sketch_constraint();
            }
            FeatureHistoryUiAction::SetHoleThread { feature_id, remove } => {
                self.set_hole_thread(feature_id, remove);
            }
            FeatureHistoryUiAction::Confirm => {
                self.confirm_feature_history_preview();
            }
            FeatureHistoryUiAction::Cancel => self.cancel_feature_history_preview(),
            FeatureHistoryUiAction::SelectDefinition(_)
            | FeatureHistoryUiAction::SelectBody(_)
            | FeatureHistoryUiAction::SelectFeature(_)
            | FeatureHistoryUiAction::SelectSketchEntity(_)
            | FeatureHistoryUiAction::SelectSketchConstraint(_)
            | FeatureHistoryUiAction::SelectParameter(_)
            | FeatureHistoryUiAction::SelectReplacementTarget(_) => {}
        }
    }

    pub(super) fn create_named_checkpoint(&mut self) {
        let current = self.document.current();
        let expected_revision = current.revision_id();
        let expected_digest = current.canonical_digest();
        let checkpoint = self.feature_history.checkpoint_input.clone();
        match self.complete_mutation_with_work_recovery(|document| {
            document.create_checkpoint(expected_revision, &expected_digest, &checkpoint)
        }) {
            Ok(()) => {
                self.feature_history.checkpoint_input.clear();
                self.digest = self.catalog.format(
                    "revision-history-checkpoint-created",
                    &BTreeMap::from([(
                        "limit",
                        ketchup_model::tolerance::limits::UNDO_REVISIONS.to_string(),
                    )]),
                );
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "revision-history-error",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
    }

    pub(super) fn roll_back_to(&mut self, rollback: u64) {
        let current = self.document.current();
        let expected_revision = current.revision_id();
        let expected_digest = current.canonical_digest();
        match self.complete_mutation_with_work_recovery(|document| {
            document.rollback_to_revision(
                expected_revision,
                &expected_digest,
                rollback,
                ProposalPrincipal::ManualClient,
            )
        }) {
            Ok(_) => {
                self.invalidate_pending_import_reviews();
                self.clear_ephemeral_edit_state();
                self.parameter.editor_node = None;
                self.parameter.provenance = None;
                self.parameter.last_recomputed_nodes.clear();
                self.reconcile_selection();
                self.digest = self.catalog.format(
                    "revision-history-rolled-back",
                    &BTreeMap::from([("revision", rollback.to_string())]),
                );
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "revision-history-error",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
    }
}
