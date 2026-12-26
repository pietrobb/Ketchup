//! What Sweep reads its section and its path from: a drawn outline, drawn lines and arcs,
//! edges of solids and the borders of their flat faces, all as lines and arcs in the model,
//! and why something cannot be one (R1223og-PP-G2).
use super::picked_face::PickedBodyRefusal;
use super::profile_source::{drawn_outline, holds_spline};
use crate::*;
use ketchup_interaction::exact_projection::{
    SnapshotBoundTopologicalSelection, TopologicalPickError,
};
use ketchup_model::exact_face_outline::{FaceOutlineRefusal, edge_pieces, face_outline};
use ketchup_model::mitred_path::SelfOverlap;
use ketchup_model::path_chain::{
    ChainRefusal, PathChain, drawn_piece, order_chain, placed, unbranched_chain,
};
use ketchup_model::sweep_placement::{SweepPlacementRefusal, SweepSection};
use ketchup_model::tolerance::PICK_MATCH_MM;

/// What a click takes as the path or a part of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PathSource {
    /// A drawn line or arc with those that go on from it, as far as they do not branch.
    Lines(InstancePath),
    /// A drawn closed outline.
    Outline(InstancePath),
    /// An edge of a solid.
    Edge(Box<SnapshotBoundTopologicalSelection>),
    /// The border of a flat face of a solid.
    Face(Box<SnapshotBoundTopologicalSelection>),
}

impl PathSource {
    pub(crate) fn part(&self) -> &InstancePath {
        match self {
            Self::Lines(part) | Self::Outline(part) => part,
            Self::Edge(pick) | Self::Face(pick) => &pick.target().instance_path,
        }
    }

    /// Whether others may be added to it: an outline and a border are whole paths.
    pub(crate) const fn goes_on(&self) -> bool {
        matches!(self, Self::Lines(_) | Self::Edge(_))
    }

    /// The same thing in `snapshot`, a later revision of the document.
    pub(crate) fn carried_to(
        &self,
        snapshot: &Snapshot,
        results: &ExactResultRegistry,
    ) -> Result<Self, TopologicalPickError> {
        let carried = |pick: &SnapshotBoundTopologicalSelection| {
            pick.carried_to(snapshot, results).map(Box::new)
        };
        Ok(match self {
            Self::Lines(_) | Self::Outline(_) => self.clone(),
            Self::Edge(pick) => Self::Edge(carried(pick)?),
            Self::Face(pick) => Self::Face(carried(pick)?),
        })
    }
}

/// One thing picked for the path and its lines and arcs in the model.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PathPick {
    pub(crate) source: PathSource,
    pub(crate) pieces: Vec<SpatialPathSegment>,
}

/// Why something is no section or no path, or why the two do not fit.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SweepRefusal {
    OpenSection,
    /// The outline is a spline from an older file.
    Spline,
    /// The outline is inside a component, which other copies share.
    SectionInComponent,
    SameShape,
    PartOutsideContext {
        part: String,
    },
    PartStretched {
        part: String,
    },
    /// The exact solid is still being evaluated.
    Pending,
    /// The edge or face picked is no longer there.
    Gone(TopologicalPickError),
    FaceNotFlat,
    CurvedPath,
    Branches,
    Apart,
    Placement(SweepPlacementRefusal),
}

impl SweepRefusal {
    /// The refusal in the user's language; its code is the catalog key.
    pub(crate) fn rejection(&self, catalog: &LocaleCatalog) -> Rejection {
        let part = |key, part: &String| {
            catalog.refusal_with(key, &BTreeMap::from([("part", part.clone())]))
        };
        match self {
            Self::OpenSection => catalog.refusal("error-sweep-open-section"),
            Self::Spline => catalog.refusal("error-drawn-shape-spline"),
            Self::SectionInComponent => catalog.refusal("error-sweep-section-in-component"),
            Self::SameShape => catalog.refusal("error-sweep-same-shape"),
            Self::PartOutsideContext { part: name } => {
                part("error-sweep-part-outside-context", name)
            }
            Self::PartStretched { part: name } => part("error-sweep-part-stretched", name),
            Self::Pending => catalog.refusal("status-exact-pending"),
            Self::Gone(error) => catalog.refusal("error-preview-stale").caused_by(*error),
            Self::FaceNotFlat => catalog.refusal("error-sweep-path-face"),
            Self::CurvedPath | Self::Placement(SweepPlacementRefusal::CurvedPath) => {
                catalog.refusal("error-sweep-path-curve")
            }
            Self::Branches => catalog.refusal("error-sweep-path-branches"),
            Self::Apart => catalog.refusal("error-sweep-path-apart"),
            Self::Placement(SweepPlacementRefusal::NotSquare) => {
                catalog.refusal("error-sweep-not-square")
            }
            Self::Placement(SweepPlacementRefusal::Corner { degrees, .. }) => catalog.refusal_with(
                "error-sweep-corner",
                &BTreeMap::from([
                    ("angle", format_height(*degrees)),
                    ("most", format_height(limits::MITRE_TURN_DEGREES)),
                ]),
            ),
            Self::Placement(SweepPlacementRefusal::ShortSide {
                length_mm,
                needed_mm,
            }) => catalog.refusal_with(
                "error-sweep-side-short",
                &BTreeMap::from([
                    ("length", format_height(*length_mm)),
                    ("needed", format_height(*needed_mm)),
                ]),
            ),
            Self::Placement(SweepPlacementRefusal::RunsIntoItself(SelfOverlap::TightBend {
                radius_mm,
                reach_mm,
                ..
            })) => catalog.refusal_with(
                "error-sweep-bend-tight",
                &BTreeMap::from([
                    ("radius", format_height(*radius_mm)),
                    ("reach", format_height(*reach_mm)),
                ]),
            ),
            Self::Placement(SweepPlacementRefusal::RunsIntoItself(SelfOverlap::Legs {
                ..
            })) => catalog.refusal("error-sweep-comes-back"),
            Self::Placement(SweepPlacementRefusal::TooLong { pieces }) => catalog.refusal_with(
                "error-sweep-path-too-long",
                &BTreeMap::from([
                    ("count", pieces.to_string()),
                    ("most", limits::PATH_SEGMENTS.to_string()),
                ]),
            ),
        }
    }
}

impl From<PickedBodyRefusal> for SweepRefusal {
    fn from(refusal: PickedBodyRefusal) -> Self {
        match refusal {
            PickedBodyRefusal::Pending => Self::Pending,
            PickedBodyRefusal::Gone(error) => Self::Gone(error),
        }
    }
}

impl From<FaceOutlineRefusal> for SweepRefusal {
    fn from(refusal: FaceOutlineRefusal) -> Self {
        match refusal {
            FaceOutlineRefusal::NotPlanar => Self::FaceNotFlat,
            FaceOutlineRefusal::NotEvaluated => Self::Pending,
            FaceOutlineRefusal::CurvedEdge { .. } => Self::CurvedPath,
        }
    }
}

/// The one path all that is picked makes.
pub(crate) fn chain_of(picks: &[PathPick]) -> Result<PathChain, SweepRefusal> {
    let pieces = picks
        .iter()
        .flat_map(|pick| pick.pieces.iter().cloned())
        .collect::<Vec<_>>();
    order_chain(&pieces, PICK_MATCH_MM).map_err(|refusal| match refusal {
        ChainRefusal::Disconnected => SweepRefusal::Apart,
        ChainRefusal::Branches { .. } => SweepRefusal::Branches,
    })
}

/// The lines and arcs of a drawn part, or why it has none in the model.
fn drawn_pieces(
    snapshot: &Snapshot,
    part: &SceneOccurrence,
) -> Result<Vec<SpatialPathSegment>, SweepRefusal> {
    let (segments, _) =
        drawn_outline(snapshot, part.definition_id).ok_or(SweepRefusal::CurvedPath)?;
    if holds_spline(segments) {
        return Err(SweepRefusal::Spline);
    }
    segments
        .iter()
        .map(|segment| drawn_piece(segment, &part.transform))
        .collect::<Option<_>>()
        .ok_or_else(|| SweepRefusal::PartStretched {
            part: part.occurrence_name.clone(),
        })
}

impl KetchupApp {
    /// Whether a drawn closed outline is there to be swept.
    pub(crate) fn holds_a_sweep_section(&self) -> bool {
        let snapshot = self.document.current();
        let is_section = |id| {
            drawn_outline(&snapshot, id)
                .is_some_and(|(segments, closed)| closed && !holds_spline(segments))
        };
        let mut drawn = (snapshot.occurrences())
            .filter(|part| is_section(part.definition_id()))
            .map(|part| part.id())
            .peekable();
        drawn.peek().is_some() && {
            let reach = self.pick_reach(&snapshot);
            drawn.any(|id| reach.contains(&InstancePath::root(id)))
        }
    }

    /// The seen part at `path`, which has to lie in what is open.
    pub(crate) fn part_in_reach(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
    ) -> Result<SceneOccurrence, SweepRefusal> {
        let part = (snapshot.scene_query().into_iter())
            .find(|part| part.visible && part.instance_path == *path)
            .ok_or(SweepRefusal::Gone(
                TopologicalPickError::OccurrenceUnavailable,
            ))?;
        if self.push_pull_reach(snapshot).holds(path) {
            Ok(part)
        } else {
            Err(SweepRefusal::PartOutsideContext {
                part: part.occurrence_name,
            })
        }
    }

    /// The outline drawn as the part at `path` as a section.
    pub(crate) fn read_sweep_section(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
    ) -> Result<SweepSection, SweepRefusal> {
        let part = self.part_in_reach(snapshot, path)?;
        if !path.is_root() {
            return Err(SweepRefusal::SectionInComponent);
        }
        if !drawn_outline(snapshot, part.definition_id).is_some_and(|(_, closed)| closed) {
            return Err(SweepRefusal::OpenSection);
        }
        let outline = drawn_pieces(snapshot, &part)?;
        let face = self.drawn_profile_face(part.definition_id, path.clone());
        let drawn = self
            .drawn_profile(snapshot, &face)
            .ok_or(SweepRefusal::OpenSection)?;
        Ok(SweepSection {
            outline,
            normal: drawn.normal.to_array(),
            middle: drawn.middle.to_array(),
        })
    }

    /// The lines and arcs of `source` in the model.
    pub(crate) fn read_sweep_path(
        &self,
        snapshot: &Snapshot,
        source: &PathSource,
    ) -> Result<Vec<SpatialPathSegment>, SweepRefusal> {
        let part = self.part_in_reach(snapshot, source.part())?;
        let (pick, reads_edge) = match source {
            PathSource::Outline(_) => return drawn_pieces(snapshot, &part),
            PathSource::Lines(_) => return self.chain_of_lines(snapshot, &part),
            PathSource::Edge(pick) => (pick, true),
            PathSource::Face(pick) => (pick, false),
        };
        let (package, ordinal) = self.picked_body(snapshot, part.definition_id, pick)?;
        let pieces = if reads_edge {
            edge_pieces(&package, ordinal)?
        } else {
            face_outline(&package, ordinal)?.outer
        };
        (pieces.iter())
            .map(|piece| placed(piece, &part.transform))
            .collect::<Option<_>>()
            .ok_or(SweepRefusal::PartStretched {
                part: part.occurrence_name,
            })
    }

    /// The drawn lines and arcs that go on from `clicked` to both sides.
    fn chain_of_lines(
        &self,
        snapshot: &Snapshot,
        clicked: &SceneOccurrence,
    ) -> Result<Vec<SpatialPathSegment>, SweepRefusal> {
        let mut pieces = drawn_pieces(snapshot, clicked)?;
        let reach = self.push_pull_reach(snapshot);
        for part in snapshot.scene_query() {
            let open = drawn_outline(snapshot, part.definition_id)
                .is_some_and(|(segments, closed)| !closed && !holds_spline(segments));
            if open
                && part.visible
                && part.instance_path != clicked.instance_path
                && reach.holds(&part.instance_path)
            {
                match drawn_pieces(snapshot, &part) {
                    Ok(more) => pieces.extend(more),
                    // The chain ends where it begins; clicked itself it says why.
                    Err(SweepRefusal::PartStretched { .. }) => {}
                    Err(refusal) => return Err(refusal),
                }
            }
        }
        Ok(unbranched_chain(&pieces, 0, PICK_MATCH_MM)
            .into_iter()
            .map(|piece| pieces[piece].clone())
            .collect())
    }

    /// `picks` as they are in `snapshot`; `None` once one of them is gone or changed.
    pub(crate) fn carried_path(
        &self,
        snapshot: &Snapshot,
        picks: &[PathPick],
    ) -> Option<Vec<PathPick>> {
        let results =
            (self.topology_results_for_snapshot(snapshot)).unwrap_or(&self.exact.topology_results);
        picks
            .iter()
            .map(|pick| {
                let carried = match pick.source.carried_to(snapshot, results) {
                    Ok(source) => self
                        .read_sweep_path(snapshot, &source)
                        .map(|pieces| PathPick { source, pieces }),
                    Err(error) => Err(SweepRefusal::Gone(error)),
                };
                match carried {
                    Ok(carried) => (carried.pieces == pick.pieces).then_some(carried),
                    Err(refusal) => {
                        ketchup_rejection::log!("the sweep path ended with the edit: {refusal:?}");
                        None
                    }
                }
            })
            .collect()
    }
}
