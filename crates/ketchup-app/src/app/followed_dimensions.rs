//! The dimensions on the model where what they measure is now, for the window, the clients
//! and the exports: worked out once for each revision and each change of the evaluated
//! bodies, not in every frame.

use crate::*;
use ketchup_model::annotation::follow::{
    DimensionState, FollowedAnnotations, LostAnchor, LostWhy, followed,
};
use ketchup_model::annotation::{Annotation, dimension_text};
use ketchup_rejection::{Rejection, RejectionPhase};

/// Most lost dimensions a client is told of by name; the count is complete.
const NAMED_LOST: usize = 100;

/// The document, its revision, the evaluated bodies and whether more are awaited.
type FollowedKey = (DocumentId, u64, [u64; 2], bool);

pub(crate) struct FollowedCache {
    key: FollowedKey,
    /// As the bodies are now.
    current: Arc<FollowedAnnotations>,
    /// The same, with a dimension whose part is being evaluated as it was before.
    shown: Arc<FollowedAnnotations>,
}

impl KetchupApp {
    /// The document's annotations with every dimension where what it measures is now.
    pub(crate) fn followed_annotations(&self) -> Arc<FollowedAnnotations> {
        self.read_followed(|cache| Arc::clone(&cache.current))
    }

    /// [`Self::followed_annotations`] as the window draws them: while a part is being
    /// evaluated, a dimension on it stays as it was instead of blinking with `?`.
    pub(crate) fn shown_annotations(&self) -> Arc<FollowedAnnotations> {
        self.read_followed(|cache| Arc::clone(&cache.shown))
    }

    /// Whether the bodies of `snapshot` are being evaluated or about to be; not when that
    /// failed, as it is only tried again then.
    pub(crate) fn awaits_bodies(&self, snapshot: &Snapshot) -> bool {
        let evaluated = self.exact.source.as_ref().is_some_and(|source| {
            source.document_id() == snapshot.document_id()
                && source.source_revision() == snapshot.revision_id()
        });
        self.exact.task.is_some() || (!evaluated && self.exact.retry_at.is_none())
    }

    /// The evaluated bodies of `snapshot`, also those hidden in their part: hiding a body
    /// changes nothing about what is measured on it.
    pub(crate) fn bodies_to_measure(&self, snapshot: &Snapshot) -> ExactResultRegistry {
        let mut registry = ExactResultRegistry::default();
        let mut held = BTreeSet::new();
        let evaluated = [
            self.topology_results_for_snapshot(snapshot),
            self.exact_results_for_snapshot(snapshot),
        ];
        for evaluated in evaluated.into_iter().flatten() {
            let bodies = match evaluated.body_values(snapshot) {
                Ok(bodies) => bodies,
                Err(error) => {
                    ketchup_rejection::log!("Dimensions follow no exact body: {error}");
                    continue;
                }
            };
            for body in bodies.into_values() {
                if held.insert((body.definition_id(), body.producer_feature_id()))
                    && let Err(error) = registry.insert_current(snapshot, Arc::clone(body))
                {
                    ketchup_rejection::log!("Dimensions follow a body as not evaluated: {error}");
                }
            }
        }
        registry
    }

    fn read_followed<T>(&self, read: impl FnOnce(&FollowedCache) -> T) -> T {
        let snapshot = self.document.current();
        let awaited = self.awaits_bodies(&snapshot);
        let key = (
            snapshot.document_id(),
            snapshot.revision_id(),
            [
                self.exact.results.contents_stamp(),
                self.exact.topology_results.contents_stamp(),
            ],
            awaited,
        );
        let mut cache = self.exact.followed.borrow_mut();
        let cache = match cache.take() {
            Some(held) if held.key == key => cache.insert(held),
            before => {
                let follows = snapshot.annotations().iter().any(|a| a.anchors().is_some());
                // The bodies are gathered only for a dimension that asks for them.
                let bodies = if follows {
                    self.bodies_to_measure(&snapshot)
                } else {
                    ExactResultRegistry::default()
                };
                let current = Arc::new(followed(&snapshot, &bodies));
                let before = before.filter(|before| awaited && before.key.0 == key.0);
                let shown = before.map_or_else(
                    || Arc::clone(&current),
                    |before| Arc::new(current.until_evaluated(&before.shown)),
                );
                cache.insert(FollowedCache {
                    key,
                    current,
                    shown,
                })
            }
        };
        read(cache)
    }

    /// The annotations for a file, or why it has to wait: a shown dimension measures a part
    /// that is being evaluated, so its value is not known yet.
    pub(crate) fn annotations_to_export(&self) -> Result<Arc<FollowedAnnotations>, Rejection> {
        let annotations = self.followed_annotations();
        let snapshot = self.document.current();
        let waiting = annotations
            .unchecked()
            .find(|annotation| snapshot.tags_visible(&annotation.tags));
        match waiting {
            Some(dimension) if self.awaits_bodies(&snapshot) => Err(Rejection::new(
                "export.dimension_not_evaluated",
                RejectionPhase::Validation,
            )
            .target(dimension.name.clone())
            .reason("The geometry this dimension measures is still being computed.")
            .fix_hint("Export again when it is finished.")),
            _ => Ok(annotations),
        }
    }

    /// Whether the program of the document makes annotation `name`; one it does not
    /// evaluate for makes none that is known.
    pub(crate) fn program_makes_annotation(&self, name: &str) -> bool {
        use crate::program_evaluation::Lookup;
        (self.document.current_rule_program()).is_some_and(|program| {
            matches!(
                self.program_evaluations.try_get(program),
                Lookup::Ready(Ok(evaluated))
                    if evaluated.model.annotations.iter().any(|a| a.name == name)
            )
        })
    }

    /// What the status line says of the picked `annotation`.
    pub(crate) fn picked_annotation_text(
        &self,
        annotations: &FollowedAnnotations,
        annotation: &Annotation,
    ) -> String {
        let name = annotation.name.clone();
        let said = |key, extra: Vec<(&str, String)>| {
            let mut words = BTreeMap::from([("name", name.clone())]);
            words.extend(extra);
            self.catalog.format(key, &words)
        };
        // As the dimension writes it in the view.
        let mark = ketchup_model::annotation::DecimalMark::Point;
        let Some(text) = annotations.text(annotation, mark) else {
            return said("digest-annotation-line-picked", Vec::new());
        };
        match annotations.state(&annotation.name) {
            Some(DimensionState::Lost(lost)) => said(
                "digest-annotation-lost",
                vec![
                    ("why", self.lost_dimension_reason(lost)),
                    ("value", dimension_text(lost.drawn_mm)),
                ],
            ),
            Some(DimensionState::Fixed) if !self.program_makes_annotation(&annotation.name) => {
                said("digest-annotation-fixed", vec![("text", text)])
            }
            _ => said("digest-annotation-picked", vec![("text", text)]),
        }
    }

    fn lost_dimension_reason(&self, lost: &LostAnchor) -> String {
        let key = match lost.why {
            LostWhy::PartDeleted => "annotation-lost-part-deleted",
            LostWhy::PointGone => "annotation-lost-point-gone",
            LostWhy::Ambiguous => "annotation-lost-ambiguous",
            LostWhy::PointsMeet => "annotation-lost-points-meet",
        };
        self.catalog
            .format(key, &BTreeMap::from([("part", lost.part_name.clone())]))
    }

    /// How dimension `name` follows what it measures, for a client; none for another
    /// annotation.
    pub(crate) fn dimension_summary(
        &self,
        name: &str,
    ) -> Option<(&'static str, Option<serde_json::Value>)> {
        Some(match self.followed_annotations().state(name)? {
            DimensionState::Attached => ("attached", None),
            DimensionState::Fixed => ("fixed", None),
            DimensionState::Unchecked if self.awaits_bodies(&self.document.current()) => {
                ("computing", None)
            }
            DimensionState::Unchecked => ("not_evaluated", None),
            DimensionState::Lost(lost) => ("lost", Some(lost_summary(lost))),
        })
    }

    /// The dimensions of the document for a client: how many, and those that measure
    /// nothing any more, by name with the reason.
    pub(crate) fn model_dimensions_summary(&self) -> serde_json::Value {
        let annotations = self.followed_annotations();
        let dimensions = annotations.iter().filter(|a| a.kind() == "dimension");
        let lost: Vec<_> = annotations.lost().collect();
        let named = lost.iter().take(NAMED_LOST).map(|(annotation, lost)| {
            let mut said = lost_summary(lost);
            said["name"] = annotation.name.clone().into();
            said
        });
        serde_json::json!({
            "count": dimensions.count(),
            "lost_count": lost.len(),
            "lost_complete": lost.len() <= NAMED_LOST,
            "lost": named.collect::<Vec<_>>(),
        })
    }
}

/// Which end of a dimension measures nothing, on which part and why, for a client.
fn lost_summary(lost: &LostAnchor) -> serde_json::Value {
    serde_json::json!({
        "end": lost.end.code(),
        "part": lost.part_name,
        "reason": lost.why.code(),
        "drawn_mm": lost.drawn_mm,
    })
}
