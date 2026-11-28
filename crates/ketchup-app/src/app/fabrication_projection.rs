//! The fabrication projection of the made parts: the program's production
//! scope, or the shown parts.

use crate::*;

impl KetchupApp {
    pub fn current_general_fabrication_projection(
        &mut self,
    ) -> Result<GeneralFabricationProjection, Rejection> {
        let snapshot = self.document.current();
        self.rebind_exact_results(&snapshot);
        let tolerance = snapshot.tolerance();
        // The production scope comes from the program's evaluation; the export
        // never evaluates a large program on the UI thread nor waits for one.
        let (made, scoped) = match self.document.current_rule_program() {
            Some(program) => match self.program_evaluations.try_get(program) {
                crate::program_evaluation::Lookup::Ready(evaluation) => {
                    let evaluated = evaluation
                        .map_err(|error| failed("fabrication.production_scope", error))?;
                    let scoped = !evaluated.model.production_scope.is_empty();
                    (
                        ketchup_application::made_parts(&snapshot, Some(&evaluated.model)),
                        scoped,
                    )
                }
                crate::program_evaluation::Lookup::Pending => {
                    return Err(Rejection::new(
                        "fabrication.program_planning",
                        RejectionPhase::Planning,
                    )
                    .reason("the program is still being evaluated, so its production scope is not known yet")
                    .fix_hint("Export again once the program has been evaluated."));
                }
            },
            None => (ketchup_application::made_parts(&snapshot, None), false),
        };
        let occurrences = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| made.contains(&occurrence.instance_path))
            .filter(|occurrence| {
                snapshot
                    .definition(occurrence.definition_id)
                    .is_some_and(|definition| {
                        definition.feature_ids().iter().any(|feature_id| {
                            snapshot
                                .feature(*feature_id)
                                .is_some_and(|feature| feature.kind().produces_body())
                        })
                    })
            })
            .collect::<Vec<_>>();
        if let Some(occurrence) = occurrences
            .iter()
            .find(|occurrence| definition_mesh_body(&snapshot, occurrence.definition_id).is_some())
        {
            return Err(
                Rejection::new("fabrication.mesh_body", RejectionPhase::Validation)
                    .target(format!("{:?}", occurrence.instance_path))
                    .reason("a made occurrence is a mesh body without verified exact geometry; general fabrication projection is unavailable until explicit exact conversion")
                    .fix_hint("Convert the mesh body to exact geometry first."),
            );
        }
        let participants = occurrences
            .into_iter()
            .map(|occurrence| {
                GeneralBodyParticipant::accept_made(
                    &snapshot,
                    &self.exact.results,
                    occurrence.instance_path,
                    tolerance,
                )
                .map_err(|error| failed("fabrication.participant", error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let collision_validation =
            ketchup_application::validation::fabrication_collision_validation_with_worker(
                &snapshot,
                &participants,
                &self.file.container_data,
                self.validator_worker_path(),
                Duration::from_secs(30),
            )
            .map_err(|error| failed("fabrication.collision_validation", error))?;
        // A part the production scope names is made without a role of its own
        // (operator kitchen 2026-11-28).
        let project = if scoped {
            project_production_scope_fabrication
        } else {
            project_general_fabrication
        };
        project(
            &snapshot,
            &self.exact.results,
            &collision_validation.cases,
            &collision_validation.report,
            tolerance,
            &made,
        )
        .map_err(|error| failed("fabrication.projection", error))
    }
}
