//! The titles and notes a program gave its parts and their features, once an edit by hand
//! detached it: the parts are still there and still for the same thing. They are read from
//! the last revision the program owned and kept beside the model, since the Undo history
//! lets go of that revision after some edits. Bound to the instance path, never to a
//! matching name.
use super::copied_cards::CopiedPart;
use super::part_card::ProgramCard;
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_model::document::Revision;
use serde::{Deserialize, Serialize};

const NAMESPACE: &str = "org.ketchup.program";
const PATH: &str = "part-cards-v1.json";
const FEATURES_PATH: &str = "part-features-v1.json";

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct KeptCards {
    /// The revision they were read from, the last one the program owned.
    pub(super) revision: u64,
    cards: Vec<KeptCard>,
}

impl KeptCards {
    /// What the program that owned `snapshot` says of its parts.
    pub(super) fn read(snapshot: &Snapshot, evaluated: &ketchup_program::Evaluated) -> Self {
        Self {
            revision: snapshot.revision_id(),
            cards: (described(snapshot, evaluated).into_iter())
                .map(|(path, card)| KeptCard {
                    path,
                    title: card.title,
                    note: card.note,
                    designation: card.designation,
                    replaced_at: None,
                })
                .collect(),
        }
    }

    pub(super) fn retain(&mut self, keeps: impl Fn(&InstancePath) -> bool) {
        self.cards.retain(|card| keeps(&card.path));
    }

    /// The cards of the parts there were at `revision`.
    pub(super) fn at(&self, revision: u64) -> impl Iterator<Item = (&InstancePath, ProgramCard)> {
        (self.cards.iter())
            .filter(move |card| self.revision <= revision && shown_at(card.replaced_at, revision))
            .map(|card| {
                let told = ProgramCard {
                    title: card.title.clone(),
                    note: card.note.clone(),
                    designation: card.designation.clone(),
                };
                (&card.path, told)
            })
    }
}

/// Which revision the kept cards were read from, without reading the cards.
#[derive(Deserialize)]
struct KeptFrom {
    revision: u64,
}

#[derive(Clone, Serialize, Deserialize)]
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
pub(super) fn shown_at(replaced_at: Option<u64>, revision: u64) -> bool {
    replaced_at.is_none_or(|replaced| revision < replaced)
}

/// Brings `replaced_at` of what is kept for `path` up to an edit; `true` when it changed.
pub(super) fn follow_edit(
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
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct KeptFeatures {
    shapes: Vec<KeptShape>,
    places: Vec<KeptPlace>,
}

#[derive(Clone, Serialize, Deserialize)]
struct KeptShape {
    /// The features of the solid the program made of `part`.
    built: Vec<String>,
    part: ketchup_program::model::Part,
}

/// One part of the model and which of the shapes it has.
#[derive(Clone, Serialize, Deserialize)]
struct KeptPlace {
    path: InstancePath,
    shape: usize,
    /// The revision that made it as a copy of another part; it is not stored.
    #[serde(skip)]
    copied_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced_at: Option<u64>,
}

impl KeptPlace {
    fn is_at(&self, revision: u64) -> bool {
        self.copied_at <= revision && shown_at(self.replaced_at, revision)
    }
}

/// The features the solid of `definition` is made of, each as its content.
fn built_of(snapshot: &Snapshot, definition: DefinitionId) -> Vec<String> {
    (snapshot.definition(definition).into_iter())
        .flat_map(|definition| definition.feature_ids())
        .filter_map(|id| snapshot.feature_canonical_fingerprint(*id))
        .collect()
}

impl KeptFeatures {
    pub(super) fn read(snapshot: &Snapshot, evaluated: &ketchup_program::Evaluated) -> Self {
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
                copied_at: 0,
                replaced_at: None,
            });
        }
        kept
    }

    pub(super) fn retain(&mut self, keeps: impl Fn(&InstancePath) -> bool) {
        self.places.retain(|place| keeps(&place.path));
        if self.places.is_empty() {
            self.shapes.clear();
        }
    }

    /// Adds the parts `copies` made of parts of `earlier`, which an earlier program made.
    pub(super) fn add_copies_of(&mut self, earlier: Self, copies: &[CopiedPart]) {
        let mut earlier = earlier;
        let (made, shapes) = (earlier.places.len(), self.shapes.len());
        earlier.add_copies(copies);
        self.shapes.extend(earlier.shapes);
        let copied = earlier.places.into_iter().skip(made);
        self.places.extend(copied.map(|place| KeptPlace {
            shape: place.shape + shapes,
            ..place
        }));
    }

    /// Adds the parts `copies` made, each with the shape its original had.
    pub(super) fn add_copies(&mut self, copies: &[CopiedPart]) {
        let mut places = BTreeMap::<OccurrenceId, Vec<&KeptPlace>>::new();
        for place in &self.places {
            let root = place.path.root_occurrence();
            places.entry(root).or_default().push(place);
        }
        let copied = (copies.iter())
            .flat_map(|copy| {
                let of = places.get(&copy.original_root()).into_iter().flatten();
                of.filter(|place| shown_at(place.replaced_at, copy.original_at))
                    .filter_map(|place| {
                        Some(KeptPlace {
                            path: copy.path_of(&place.path)?,
                            shape: place.shape,
                            copied_at: copy.made_at,
                            replaced_at: copy.replaced_at,
                        })
                    })
            })
            .collect::<Vec<_>>();
        self.places.extend(copied);
    }

    /// The shape of each part there was at `revision`.
    pub(super) fn shapes_at(&self, revision: u64) -> impl Iterator<Item = (&InstancePath, usize)> {
        (self.places.iter())
            .filter(move |place| place.is_at(revision))
            .map(|place| (&place.path, place.shape))
    }

    fn place(&self, path: &InstancePath, revision: u64) -> Option<&KeptPlace> {
        (self.places.iter())
            .filter(|place| place.path == *path && place.is_at(revision))
            .max_by_key(|place| place.copied_at)
    }

    /// The part at `path`, of `definition` now, as the program made it, and whether its solid
    /// is still that one.
    pub(super) fn of(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
        definition: DefinitionId,
    ) -> Option<(&ketchup_program::model::Part, bool)> {
        let place = self.place(path, snapshot.revision_id())?;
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
        let place = self.place(path, revision)?;
        Some(&self.shapes.get(place.shape)?.part)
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

    /// The same, empty when nothing is kept or it cannot be read, which the log says.
    pub(super) fn kept_or_empty<T: serde::de::DeserializeOwned + Default>(&self, path: &str) -> T {
        let Some(kept) = self.kept_entry(path) else {
            return T::default();
        };
        kept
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
        let kept = self.cards_of_the_program()?;
        let mut cards = (kept.at(revision))
            .map(|(path, card)| (path.clone(), card))
            .collect::<BTreeMap<_, _>>();
        self.add_copied_cards(&kept, revision, &mut cards);
        Ok(cards)
    }

    /// The cards of the parts the detached program made, without those of their copies.
    pub(super) fn cards_of_the_program(&self) -> Result<KeptCards, CardsUnread> {
        if let Some(owned) = self.part_cards_to_read()
            && let Some(program) = owned.rule_program()
        {
            return match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => Ok(KeptCards::read(owned.snapshot(), &evaluated)),
                Lookup::Ready(Err(_)) => Err(CardsUnread::Failed),
                Lookup::Pending => Err(CardsUnread::Pending),
            };
        }
        Ok(self.kept_or_empty(PATH))
    }

    /// The parts of the detached program with features, and their copies.
    pub(super) fn detached_features(&self) -> Result<KeptFeatures, CardsUnread> {
        let mut kept = self.features_of_the_program()?;
        self.add_copied_features(&mut kept);
        Ok(kept)
    }

    fn features_of_the_program(&self) -> Result<KeptFeatures, CardsUnread> {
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
        Ok(self.kept_or_empty(FEATURES_PATH))
    }

    /// Keeps the cards of a detached program beside the model as soon as they can be read.
    pub(super) fn keep_part_cards(&mut self) {
        // A save under way compares the companion data it writes with the window's.
        if self.file.activity.saving.is_some() {
            return;
        }
        if self.part_cards_to_read().is_none() {
            return;
        }
        let read = (self.cards_of_the_program(), self.features_of_the_program());
        let (cards, features) = match read {
            (Ok(cards), Ok(features)) => (cards, features),
            // The card says so; the next frame asks again.
            (Err(CardsUnread::Pending | CardsUnread::Failed), _)
            | (_, Err(CardsUnread::Pending | CardsUnread::Failed)) => return,
        };
        self.store_kept(FEATURES_PATH, &features);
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
