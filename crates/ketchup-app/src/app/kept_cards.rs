//! The titles and notes a program gave its parts, once an edit by hand detached it: the
//! parts are still there and still for the same thing. They are read from the last
//! revision the program owned and kept beside the model, since the Undo history lets go of
//! that revision after some edits. Bound to the instance path, never to a matching name.
use super::part_card::ProgramCard;
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_model::document::Revision;
use serde::{Deserialize, Serialize};

const NAMESPACE: &str = "org.ketchup.program";
const PATH: &str = "part-cards-v1.json";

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
    /// The revision that drew another part under the ID of this deleted one. Undo to
    /// before it shows the card again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced_at: Option<u64>,
}

impl KeptCard {
    fn shown_at(&self, revision: u64) -> bool {
        self.replaced_at.is_none_or(|replaced| revision < replaced)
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

/// What `describe()` says about the parts of `snapshot`, which the program owned.
fn described(
    snapshot: &Snapshot,
    evaluated: &ketchup_program::Evaluated,
) -> BTreeMap<InstancePath, ProgramCard> {
    let parts = evaluated.model.parts_by_name();
    if (parts.values()).all(|part| part.title().is_none() && part.note().is_none()) {
        return BTreeMap::new();
    }
    (snapshot.scene_query().into_iter())
        .filter_map(|item| {
            let name = ketchup_application::rule_program_part_name(snapshot, &item.instance_path)?;
            let part = parts.get(name.as_str())?;
            let card = ProgramCard {
                title: part.title().map(str::to_owned),
                note: part.note().map(str::to_owned),
            };
            (card != ProgramCard::default()).then_some((item.instance_path, card))
        })
        .collect()
}

impl KetchupApp {
    fn kept_cards_entry<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        let entry = (self.file.container_data.extensions())
            .find(|entry| entry.namespace() == NAMESPACE && entry.path() == PATH)?;
        serde_json::from_slice(entry.bytes())
            .inspect_err(|error| {
                ketchup_rejection::log!("the kept part descriptions cannot be read: {error}");
            })
            .ok()
    }

    fn store_kept_cards(&mut self, kept: &KeptCards) {
        let bytes = match serde_json::to_vec(kept) {
            Ok(bytes) => bytes,
            Err(error) => {
                ketchup_rejection::log!("the part descriptions are not kept: {error}");
                return;
            }
        };
        match ketchup_model::persistence::ExtensionEntry::new(NAMESPACE, PATH, false, bytes) {
            Ok(entry) => self.file.container_data.set_extension(entry),
            Err(error) => ketchup_rejection::log!("the part descriptions are not kept: {error}"),
        }
    }

    /// The last revision a program owned, while its cards are not kept yet.
    pub(super) fn part_cards_to_read(&self) -> Option<Arc<Revision>> {
        let owned = self.document.detached_rule_program_revision()?;
        let kept = self.kept_cards_entry::<KeptFrom>();
        (kept.map(|kept| kept.revision) != Some(owned.id())).then(|| Arc::clone(owned))
    }

    /// The cards of the detached program's parts, by instance path.
    pub(super) fn detached_cards(
        &self,
    ) -> Result<BTreeMap<InstancePath, ProgramCard>, CardsUnread> {
        if let Some(owned) = self.part_cards_to_read()
            && let Some(program) = owned.rule_program()
        {
            return match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => Ok(described(owned.snapshot(), &evaluated)),
                Lookup::Ready(Err(_)) => Err(CardsUnread::Failed),
                Lookup::Pending => Err(CardsUnread::Pending),
            };
        }
        let Some(kept) = self.kept_cards_entry::<KeptCards>() else {
            return Ok(BTreeMap::new());
        };
        let revision = self.document_revision();
        Ok((kept.cards.into_iter())
            .filter(|card| card.shown_at(revision))
            .map(
                |KeptCard {
                     path, title, note, ..
                 }| (path, ProgramCard { title, note }),
            )
            .collect())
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
        let cards = match self.detached_cards() {
            Ok(cards) => cards,
            // The card says so; the next frame asks again.
            Err(CardsUnread::Pending | CardsUnread::Failed) => return,
        };
        self.store_kept_cards(&KeptCards {
            revision: owned.id(),
            cards: (cards.into_iter())
                .map(|(path, ProgramCard { title, note })| KeptCard {
                    path,
                    title,
                    note,
                    replaced_at: None,
                })
                .collect(),
        });
    }

    /// After an edit from `before`: a part drawn under the ID of a deleted one does not
    /// take over its card.
    pub(super) fn part_cards_follow_edit(&mut self, before: &Snapshot) {
        let Some(mut kept) = self.kept_cards_entry::<KeptCards>() else {
            return;
        };
        let after = self.document.current();
        let mut changed = false;
        for card in &mut kept.cards {
            let was = before.resolve_instance_path(&card.path).is_ok();
            let replaced_at = if was && card.shown_at(before.revision_id()) {
                None
            } else if !was && after.resolve_instance_path(&card.path).is_ok() {
                Some(after.revision_id())
            } else {
                card.replaced_at
            };
            changed |= replaced_at != card.replaced_at;
            card.replaced_at = replaced_at;
        }
        if changed {
            self.store_kept_cards(&kept);
        }
    }
}
