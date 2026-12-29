//! Which part a body joined to another one by hand was: Union uses that part up, and a click on
//! the body still tells what it is and what it is for. Kept beside the model by the feature that
//! joined it, since the document keeps only the shape.
use super::kept_cards::CardsUnread;
use super::part_card::ProgramCard;
use crate::*;
use ketchup_model::document::SolidToolPlan;
use serde::{Deserialize, Serialize};

const PATH: &str = "joined-bodies-v1.json";

#[derive(Serialize, Deserialize)]
pub(super) struct JoinedBodies {
    bodies: Vec<JoinedBody>,
}

#[derive(Clone, Serialize, Deserialize)]
struct JoinedBody {
    /// The Union.
    feature: FeatureId,
    /// The part it was at `revision`, the last one before the Union.
    path: InstancePath,
    revision: u64,
    name: String,
    /// Typed for the part in the window, in place of the note of the program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typed_note: Option<String>,
}

impl KetchupApp {
    /// The joined bodies there will be once `plan` is applied to `snapshot`. It copies the
    /// features of both bodies, with the bodies joined to them before.
    pub(super) fn joined_bodies_after(
        &self,
        snapshot: &Snapshot,
        plan: &SolidToolPlan,
    ) -> JoinedBodies {
        let kept = self.kept_entry::<JoinedBodies>(PATH);
        let mut kept = kept.unwrap_or(JoinedBodies { bodies: Vec::new() });
        let copies = snapshot
            .solid_tool_feature_copies(plan)
            .unwrap_or_else(|error| {
                ketchup_rejection::log!("the bodies joined before are not told: {error}");
                Vec::new()
            });
        let copied = (copies.into_iter())
            .filter_map(|(from, feature)| {
                let body = kept.bodies.iter().find(|body| body.feature == from)?;
                Some(JoinedBody {
                    feature,
                    ..body.clone()
                })
            })
            .collect::<Vec<_>>();
        // After Undo the same numbers are given again.
        (kept.bodies).retain(|body| !plan.result_feature_ids.contains(&body.feature));
        kept.bodies.extend(copied);
        if plan.operation == BooleanOperation::Union
            && let Some(feature) = plan.result_feature_ids.last()
            && let Some(tool) = snapshot.occurrence(plan.tool_occurrence_id)
        {
            let path = InstancePath::root(tool.id());
            let typed_note = (self.stored_viewer_settings().ok())
                .map(|settings| settings.occurrence_note(&path).to_owned())
                .filter(|note| !note.is_empty());
            kept.bodies.push(JoinedBody {
                feature: *feature,
                path,
                revision: snapshot.revision_id(),
                name: tool.name().to_owned(),
                typed_note,
            });
        }
        kept
    }

    pub(super) fn keep_joined_bodies(&mut self, bodies: &JoinedBodies) {
        self.store_kept(PATH, bodies);
    }

    /// The name of the part `feature` joined and what is said of it.
    pub(super) fn joined_body(&self, feature: FeatureId) -> Option<(String, ProgramCard)> {
        let kept = self.kept_entry::<JoinedBodies>(PATH)?;
        let body = (kept.bodies.into_iter()).find(|body| body.feature == feature)?;
        let mut card = match self.detached_cards_at(body.revision) {
            Ok(cards) => (cards.get(&body.path)).map_or_else(ProgramCard::default, Clone::clone),
            Err(CardsUnread::Pending | CardsUnread::Failed) => ProgramCard::default(),
        };
        card.note = body.typed_note.or(card.note);
        Some((body.name, card))
    }
}
