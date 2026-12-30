//! The titles and notes a program gave its parts and their features, once an edit by hand
//! detached it: the parts are still there and still for the same thing. They are read from
//! the last revision the program owned and kept beside the model, since the Undo history
//! lets go of that revision after some edits. Bound to the instance path, never to a
//! matching name.
use super::part_card::ProgramCard;
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_model::document::Revision;
use serde::{Deserialize, Serialize};

const NAMESPACE: &str = "org.ketchup.program";
const PATH: &str = "part-cards-v1.json";
const FEATURES_PATH: &str = "part-features-v1.json";

#[derive(Default, Serialize, Deserialize)]
struct KeptCards {
    /// The revision they were read from, the last one the program owned.
    revision: u64,
    cards: Vec<KeptCard>,
}

/// Which revision the kept cards were read from, without reading the cards.
#[derive(Deserialize)]
struct KeptFrom {
    revision: u64,
}

#[derive(Serialize, Deserialize)]
struct KeptCard {
    path: InstancePath,
    title: Option<String>,
    note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    designation: Option<String>,
    /// The revision that drew another part under the ID of this deleted one. Undo to
    /// before it shows the card again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced_at: Option<u64>,
}

/// Whether what is kept of a part is shown at `revision`; see [`KeptCard::replaced_at`].
fn shown_at(replaced_at: Option<u64>, revision: u64) -> bool {
    replaced_at.is_none_or(|replaced| revision < replaced)
}

/// Brings `replaced_at` of what is kept for `path` up to an edit; `true` when it changed.
fn follow_edit(
    path: &InstancePath,
    replaced_at: &mut Option<u64>,
    before: &Snapshot,
    after: &Snapshot,
) -> bool {
    let was = before.resolve_instance_path(path).is_ok();
    let now = if was && shown_at(*replaced_at, before.revision_id()) {
        None
    } else if !was && after.resolve_instance_path(path).is_ok() {
        Some(after.revision_id())
    } else {
        *replaced_at
    };
    std::mem::replace(replaced_at, now) != now
}

/// The parts with holes, cuts or joined bodies, as the program made them: which of those a face
/// comes from is only told once it is clicked.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct KeptFeatures {
    shapes: Vec<KeptShape>,
    places: Vec<KeptPlace>,
}

#[derive(Serialize, Deserialize)]
struct KeptShape {
    /// The features of the solid the program made of `part`.
    built: Vec<String>,
    part: ketchup_program::model::Part,
}

/// One part of the model and which of the shapes it has.
#[derive(Serialize, Deserialize)]
struct KeptPlace {
    path: InstancePath,
    shape: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced_at: Option<u64>,
}

/// The features the solid of `definition` is made of, each as its content.
fn built_of(snapshot: &Snapshot, definition: DefinitionId) -> Vec<String> {
    (snapshot.definition(definition).into_iter())
        .flat_map(|definition| definition.feature_ids())
        .filter_map(|id| snapshot.feature_canonical_fingerprint(*id))
        .collect()
}

impl KeptFeatures {
    fn read(snapshot: &Snapshot, evaluated: &ketchup_program::Evaluated) -> Self {
        let parts = evaluated.model.parts_by_name();
        let mut kept = Self::default();
        if !parts.values().any(|part| part.has_features()) {
            return kept;
        }
        let mut shapes = BTreeMap::<DefinitionId, usize>::new();
        for item in snapshot.scene_query() {
            let path = item.instance_path;
            let Some(part) = ketchup_application::rule_program_part_name(snapshot, &path)
                .and_then(|name| parts.get(name.as_str()))
                .filter(|part| part.has_features())
            else {
                continue;
            };
            let part = part.for_features();
            // Copies share a solid, and mostly what is said of its features.
            let shared = (shapes.get(&item.definition_id).copied()).filter(|shape| {
                let kept = &kept.shapes[*shape].part;
                kept.booleans().eq(part.booleans()) && kept.machining_described_like(&part)
            });
            let shape = shared.unwrap_or_else(|| {
                kept.shapes.push(KeptShape {
                    built: built_of(snapshot, item.definition_id),
                    part,
                });
                kept.shapes.len() - 1
            });
            shapes.insert(item.definition_id, shape);
            kept.places.push(KeptPlace {
                path,
                shape,
                replaced_at: None,
            });
        }
        kept
    }

    /// The part at `path`, of `definition` now, as the program made it, and whether its solid
    /// is still that one.
    pub(super) fn of(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
        definition: DefinitionId,
    ) -> Option<(&ketchup_program::model::Part, bool)> {
        let place = self.places.iter().find(|place| place.path == *path)?;
        if !shown_at(place.replaced_at, snapshot.revision_id()) {
            return None;
        }
        let shape = self.shapes.get(place.shape)?;
        let as_built = built_of(snapshot, definition) == shape.built;
        Some((&shape.part, as_built))
    }

    /// The part that was at `path` at `revision`, as the program made it.
    pub(super) fn part_at(
        &self,
        path: &InstancePath,
        revision: u64,
    ) -> Option<&ketchup_program::model::Part> {
        let place = self.places.iter().find(|place| place.path == *path)?;
        let shape = self.shapes.get(place.shape)?;
        shown_at(place.replaced_at, revision).then_some(&shape.part)
    }
}

/// Why the cards of a detached program cannot be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardsUnread {
    /// The program is being evaluated for them.
    Pending,
    /// The program no longer evaluates.
    Failed,
}

/// What the program says about the parts of `snapshot`, which it owned.
pub(super) fn described(
    snapshot: &Snapshot,
    evaluated: &ketchup_program::Evaluated,
) -> BTreeMap<InstancePath, ProgramCard> {
    let parts = evaluated.model.parts_by_name();
    if (parts.values()).all(|part| ProgramCard::of(part) == ProgramCard::default()) {
        return BTreeMap::new();
    }
    (snapshot.scene_query().into_iter())
        .filter_map(|item| {
            let name = ketchup_application::rule_program_part_name(snapshot, &item.instance_path)?;
            let card = ProgramCard::of(parts.get(name.as_str())?);
            (card != ProgramCard::default()).then_some((item.instance_path, card))
        })
        .collect()
}

impl KetchupApp {
    pub(super) fn kept_entry<T: serde::de::DeserializeOwned>(&self, path: &str) -> Option<T> {
        let entry = (self.file.container_data.extensions())
            .find(|entry| entry.namespace() == NAMESPACE && entry.path() == path)?;
        serde_json::from_slice(entry.bytes())
            .inspect_err(|error| {
                ketchup_rejection::log!("the kept part descriptions cannot be read: {error}");
            })
            .ok()
    }

    pub(super) fn store_kept(&mut self, path: &str, kept: &impl Serialize) {
        let bytes = match serde_json::to_vec(kept) {
            Ok(bytes) => bytes,
            Err(error) => {
                ketchup_rejection::log!("the part descriptions are not kept: {error}");
                return;
            }
        };
        match ketchup_model::persistence::ExtensionEntry::new(NAMESPACE, path, false, bytes) {
            Ok(entry) => {
                self.file.container_data.set_extension(entry);
                // The recovery copy written with the edit is without it: the next frame writes it.
                self.file.work_recovery_digest = None;
            }
            Err(error) => ketchup_rejection::log!("the part descriptions are not kept: {error}"),
        }
    }

    /// The last revision a program owned, while its cards are not kept yet.
    pub(super) fn part_cards_to_read(&self) -> Option<Arc<Revision>> {
        let owned = self.document.detached_rule_program_revision()?;
        let kept = self.kept_entry::<KeptFrom>(PATH);
        (kept.map(|kept| kept.revision) != Some(owned.id())).then(|| Arc::clone(owned))
    }

    /// The last revision the detached program owned, which its cards and features are read from.
    pub(super) fn program_owned_until(&self) -> Option<u64> {
        let unread = self.part_cards_to_read().map(|owned| owned.id());
        unread.or_else(|| Some(self.kept_entry::<KeptFrom>(PATH)?.revision))
    }

    /// The cards of the detached program's parts, by instance path.
    pub(super) fn detached_cards(
        &self,
    ) -> Result<BTreeMap<InstancePath, ProgramCard>, CardsUnread> {
        self.detached_cards_at(self.document_revision())
    }

    /// The same for the parts there were at `revision`.
    pub(super) fn detached_cards_at(
        &self,
        revision: u64,
    ) -> Result<BTreeMap<InstancePath, ProgramCard>, CardsUnread> {
        if let Some(owned) = self.part_cards_to_read()
            && let Some(program) = owned.rule_program()
        {
            if owned.id() > revision {
                return Ok(BTreeMap::new());
            }
            return match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => Ok(described(owned.snapshot(), &evaluated)),
                Lookup::Ready(Err(_)) => Err(CardsUnread::Failed),
                Lookup::Pending => Err(CardsUnread::Pending),
            };
        }
        let kept = self.kept_entry::<KeptCards>(PATH);
        let Some(kept) = kept.filter(|kept| kept.revision <= revision) else {
            return Ok(BTreeMap::new());
        };
        Ok((kept.cards.into_iter())
            .filter(|card| shown_at(card.replaced_at, revision))
            .map(
                |KeptCard {
                     path,
                     title,
                     note,
                     designation,
                     ..
                 }| {
                    let card = ProgramCard {
                        title,
                        note,
                        designation,
                    };
                    (path, card)
                },
            )
            .collect())
    }

    /// The parts of the detached program with features.
    pub(super) fn detached_features(&self) -> Result<KeptFeatures, CardsUnread> {
        if let Some(owned) = self.part_cards_to_read()
            && let Some(program) = owned.rule_program()
        {
            return match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => {
                    Ok(KeptFeatures::read(owned.snapshot(), &evaluated))
                }
                Lookup::Ready(Err(_)) => Err(CardsUnread::Failed),
                Lookup::Pending => Err(CardsUnread::Pending),
            };
        }
        let Some(kept) = self.kept_entry(FEATURES_PATH) else {
            return Ok(KeptFeatures::default());
        };
        Ok(kept)
    }

    /// Keeps the cards of a detached program beside the model as soon as they can be read.
    pub(super) fn keep_part_cards(&mut self) {
        // A save under way compares the companion data it writes with the window's.
        if self.file.activity.saving.is_some() {
            return;
        }
        let Some(owned) = self.part_cards_to_read() else {
            return;
        };
        let (cards, features) = match (self.detached_cards(), self.detached_features()) {
            (Ok(cards), Ok(features)) => (cards, features),
            // The card says so; the next frame asks again.
            (Err(CardsUnread::Pending | CardsUnread::Failed), _)
            | (_, Err(CardsUnread::Pending | CardsUnread::Failed)) => return,
        };
        self.store_kept(FEATURES_PATH, &features);
        let cards = KeptCards {
            revision: owned.id(),
            cards: (cards.into_iter())
                .map(|(path, card)| KeptCard {
                    path,
                    title: card.title,
                    note: card.note,
                    designation: card.designation,
                    replaced_at: None,
                })
                .collect(),
        };
        self.store_kept(PATH, &cards);
    }

    /// After an edit from `before`: a part drawn under the ID of a deleted one does not
    /// take over its card.
    pub(super) fn part_cards_follow_edit(&mut self, before: &Snapshot) {
        let after = self.document.current();
        if let Some(mut kept) = self.kept_entry::<KeptCards>(PATH) {
            let mut changed = false;
            for card in &mut kept.cards {
                changed |= follow_edit(&card.path, &mut card.replaced_at, before, &after);
            }
            if changed {
                self.store_kept(PATH, &kept);
            }
        }
        if let Some(mut kept) = self.kept_entry::<KeptFeatures>(FEATURES_PATH) {
            let mut changed = false;
            for place in &mut kept.places {
                changed |= follow_edit(&place.path, &mut place.replaced_at, before, &after);
            }
            if changed {
                self.store_kept(FEATURES_PATH, &kept);
            }
        }
    }
}
