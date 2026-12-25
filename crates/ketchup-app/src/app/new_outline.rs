//! A drawn outline becoming a part: the edit that adds it and the reason it cannot be added.

use crate::*;

/// Why the points of a shape being drawn make no shape. The shape stays open: another
/// point may finish it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ShapeRefusal {
    /// The point is at the one before it, or at the centre.
    TooSmall,
    /// The points lie on one line.
    NoArea,
    Crosses,
    NotFlat,
    TooFewPoints {
        needed: usize,
    },
    /// More than [`limits::PLANAR_PROFILE_SEGMENTS`].
    TooManyEdges,
}

impl ShapeRefusal {
    fn text(self, catalog: &LocaleCatalog) -> String {
        let key = match self {
            Self::TooSmall => "digest-shape-too-small",
            Self::NoArea => "digest-shape-no-area",
            Self::Crosses => "digest-shape-crosses",
            Self::NotFlat => "digest-shape-not-flat",
            Self::TooFewPoints { needed } => {
                return catalog.format(
                    "digest-shape-too-few-points",
                    &BTreeMap::from([("count", needed.to_string())]),
                );
            }
            Self::TooManyEdges => {
                return catalog.format("digest-shape-too-many-edges", &most_edges());
            }
        };
        catalog.text(key)
    }

    /// `edge`, what is said of an edge just drawn, with why it makes no face with the edges
    /// it leads back over; edges on one line are not meant to make one.
    pub(crate) fn beside_edge(self, catalog: &LocaleCatalog, edge: String) -> String {
        let key = match self {
            Self::Crosses => "digest-edge-loop-crosses",
            Self::NotFlat => "digest-edge-loop-not-flat",
            Self::TooManyEdges => "digest-edge-loop-too-many",
            Self::NoArea | Self::TooSmall | Self::TooFewPoints { .. } => return edge,
        };
        let mut words = most_edges();
        words.insert("edge", edge);
        catalog.format(key, &words)
    }
}

/// What a text about too many edges names.
fn most_edges() -> BTreeMap<&'static str, String> {
    BTreeMap::from([("count", limits::PLANAR_PROFILE_SEGMENTS.to_string())])
}

/// Whether no point of the outline lies beside the line from its first point to the one
/// farthest from it. An arc always bulges out of its chord.
fn has_no_area(segments: &[ProfileSegment]) -> bool {
    let arc = |segment: &ProfileSegment| matches!(segment, ProfileSegment::CircularArc { .. });
    if segments.iter().any(arc) {
        return false;
    }
    let points = (segments.iter())
        .flat_map(ProfileSegment::defining_points_mm)
        .collect::<Vec<_>>();
    let length = |vector: [f64; 2]| vector[0].hypot(vector[1]);
    let from_first = |point: &[f64; 2]| [point[0] - points[0][0], point[1] - points[0][1]];
    let Some(farthest) =
        (points.iter().map(from_first)).max_by(|a, b| length(*a).total_cmp(&length(*b)))
    else {
        return true;
    };
    let reach = length(farthest);
    points
        .iter()
        .map(from_first)
        .all(|[x, y]| (farthest[0] * y - farthest[1] * x).abs() <= limits::MIN_LENGTH_MM * reach)
}

/// Parts of one outline each to add: their geometry, where they stand and what they are
/// called.
pub(crate) struct NewOutlines<'a> {
    pub(crate) outlines: Vec<Vec<ProfileSegment>>,
    pub(crate) closed: bool,
    pub(crate) transform: Transform,
    pub(crate) parent: Option<GroupId>,
    pub(crate) default_name_key: &'a str,
    pub(crate) profile_name_key: &'a str,
}

impl KetchupApp {
    /// Says why the shape is not drawn; the answer of the tool that draws it.
    pub(crate) fn refuse_shape(&mut self, refusal: ShapeRefusal) -> bool {
        self.digest = refusal.text(&self.catalog);
        false
    }

    /// Adds each of the outlines as a part of its own and takes `replaced` away with it, as
    /// one Undo step, and selects the first.
    pub(crate) fn add_outlines(
        &mut self,
        new: NewOutlines<'_>,
        replaced: Vec<CanonicalCommand>,
    ) -> bool {
        if new.closed && new.outlines.iter().any(|outline| has_no_area(outline)) {
            return self.refuse_shape(ShapeRefusal::NoArea);
        }
        let snapshot = self.drawing_base();
        // An id space used up is refused by the document as an id already taken.
        let next = |last: Option<u64>| last.unwrap_or(0).saturating_add(1);
        let mut definition_id = next(snapshot.definitions().map(|d| d.id().0).max());
        let mut profile_id = next(snapshot.features().map(|f| f.id().0).max());
        let mut occurrence_id = next(snapshot.occurrences().map(|o| o.id().0).max());
        let first = (DefinitionId(definition_id), OccurrenceId(occurrence_id));
        let mut commands = replaced;
        for segments in new.outlines {
            let name = self.catalog.format(
                new.default_name_key,
                &BTreeMap::from([("number", definition_id.to_string())]),
            );
            let occurrence_name = self.catalog.format(
                "model-default-occurrence",
                &BTreeMap::from([("name", name.clone())]),
            );
            commands.extend([
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(definition_id),
                    name,
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(profile_id),
                    definition_id: DefinitionId(definition_id),
                    name: self.catalog.text(new.profile_name_key),
                    kind: FeatureKind::Profile {
                        segments,
                        closed: new.closed,
                    },
                },
                CanonicalCommand::CreateOccurrence {
                    id: OccurrenceId(occurrence_id),
                    definition_id: DefinitionId(definition_id),
                    name: occurrence_name,
                    transform: new.transform,
                    parent: new.parent,
                    tags: Default::default(),
                    visible: true,
                },
            ]);
            for id in [&mut definition_id, &mut profile_id, &mut occurrence_id] {
                *id = next(Some(*id));
            }
        }
        if !self.apply_drawing_batch(&CommandBatch::new(commands), true) {
            return false;
        }
        self.clear_ephemeral_edit_state();
        self.select_drawn_profile(first.0, first.1);
        true
    }

    /// Adds one drawn profile, standing in the model at `world`, as a part of
    /// its own in the opened group, and selects it, as one Undo step.
    pub(crate) fn create_segment_profile_at(
        &mut self,
        world: Transform,
        segments: Vec<ProfileSegment>,
        closed: bool,
        default_name_key: &str,
        profile_name_key: &str,
    ) -> bool {
        if self.sketch_source_is_stale() {
            return false;
        }
        let Some((parent, transform)) = self.placed_in_open_group(world) else {
            self.digest = self.catalog.text("error-preview-stale");
            return false;
        };
        let created = self.add_outlines(
            NewOutlines {
                outlines: vec![segments],
                closed,
                transform,
                parent,
                default_name_key,
                profile_name_key,
            },
            Vec::new(),
        );
        if created {
            self.push_pull.distance_input.clear();
        }
        created
    }
}
