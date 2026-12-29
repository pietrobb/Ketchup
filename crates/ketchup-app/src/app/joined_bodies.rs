//! Which part a body joined to another one by hand was: Union uses that part up, and a click on
//! the body still tells what it is and what it is for. Kept beside the model by the feature that
//! joined it, since the document keeps only the shape.
use super::feature_card::FeatureCard;
use super::kept_cards::CardsUnread;
use super::part_card::ProgramCard;
use crate::live_bridge::program_pick;
use crate::*;
use ketchup_model::document::SolidToolPlan;
use ketchup_program::FaceSample;
use serde::{Deserialize, Serialize};

const PATH: &str = "joined-bodies-v1.json";

#[derive(Serialize, Deserialize)]
pub(super) struct JoinedBodies {
    bodies: Vec<JoinedBody>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct JoinedBody {
    /// The Union.
    pub(super) feature: FeatureId,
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

    /// The bodies joined by hand.
    pub(super) fn joined_bodies(&self) -> Vec<JoinedBody> {
        (self.kept_entry::<JoinedBodies>(PATH)).map_or_else(Vec::new, |kept| kept.bodies)
    }

    /// What is said of the part `body` was.
    pub(super) fn joined_body_card(&self, body: &JoinedBody) -> FeatureCard {
        let card = match self.detached_cards_at(body.revision) {
            Ok(cards) => (cards.get(&body.path)).map_or_else(ProgramCard::default, Clone::clone),
            Err(CardsUnread::Pending | CardsUnread::Failed) => ProgramCard::default(),
        };
        FeatureCard {
            body: body.name.clone(),
            kind: ketchup_program::FeatureKind::Joined,
            size_mm: [0.0; 3],
            title: card.title,
            note: body.typed_note.clone().or(card.note),
            by_hand: true,
        }
    }

    /// What the program says of the hole, cut or body of the part `body` was that the faces
    /// `sides` come from, both they and `point` in the frame of that part; `Some(None)` for the
    /// part itself.
    pub(super) fn feature_of_joined_body(
        &self,
        body: &JoinedBody,
        sides: &[FaceSample<'_>],
        point: Option<[f64; 3]>,
    ) -> Option<Option<FeatureCard>> {
        if self.program_owned_until()? > body.revision {
            return None;
        }
        let kept = match self.detached_features() {
            Ok(kept) => kept,
            Err(CardsUnread::Pending | CardsUnread::Failed) => return None,
        };
        let part = (kept.part_at(&body.path, body.revision)?).with_features_told();
        let feature = program_pick::feature_of_sides(&part, sides, point, false)?;
        if feature.is_part_itself() {
            return Some(None);
        }
        FeatureCard::of(feature).map(Some)
    }
}
