//! The features a Push/Pull adds to a part: a tool body over the area moved, smaller by a body
//! for each outline that stays inside it, cut from the part or joined to it. An outline that is
//! pulled on its own grows into a part the same way.
use super::area::{AreaBorder, PushedArea};
use super::{DrawnShapeRefusal, inverse_of};
use crate::app::picked_face::plane_of_outline;
use crate::app::profile_extrusion::placed_direction;
use crate::*;
use ketchup_model::path_chain::PlaneAxes;

/// How far a tool reaches past the material it takes away, so that no skin of it stays.
const PAST_MM: f64 = 1.0;

/// The features added to a part.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PartEdit {
    pub(super) definition_id: DefinitionId,
    /// The last of them, which makes the solid.
    made: FeatureId,
    pub(super) batch: CommandBatch,
}

/// A body made only to be cut from another or joined to it.
#[derive(Clone, Copy)]
struct Tool {
    body: BodyId,
    feature: FeatureId,
}

/// The features added to one definition, numbered on from the last ones of the document. An id
/// space used up is refused by the document as an id already taken.
struct PartFeatures<'a> {
    catalog: &'a LocaleCatalog,
    definition_id: DefinitionId,
    last_body: u64,
    last_feature: u64,
    commands: Vec<CanonicalCommand>,
}

impl<'a> PartFeatures<'a> {
    fn new(
        catalog: &'a LocaleCatalog,
        snapshot: &Snapshot,
        definition: &ketchup_model::document::Definition,
    ) -> Self {
        let bodies = definition.bodies().map(|body| body.id().0);
        let features = snapshot.features().map(|feature| feature.id().0);
        Self {
            catalog,
            definition_id: definition.id(),
            last_body: bodies.max().unwrap_or(0),
            last_feature: features.max().unwrap_or(0),
            commands: Vec::new(),
        }
    }

    fn feature(&mut self, name_key: &str, kind: FeatureKind) -> FeatureId {
        self.last_feature = self.last_feature.saturating_add(1);
        let id = FeatureId(self.last_feature);
        self.commands.push(CanonicalCommand::CreateFeature {
            id,
            definition_id: self.definition_id,
            name: self.catalog.text(name_key),
            kind,
        });
        id
    }

    fn activate(&mut self, id: BodyId) {
        self.commands.push(CanonicalCommand::SetActiveBody {
            definition_id: self.definition_id,
            id,
        });
    }

    /// A tool over `segments`, drawn in the plane z = 0 of `plane`, from `low` to `high` along
    /// its normal.
    fn prism(
        &mut self,
        segments: Vec<ProfileSegment>,
        plane: Transform,
        [low, high]: [f64; 2],
    ) -> Result<Tool, DrawnShapeRefusal> {
        const NAME: &str = "model-drawn-shape-tool";
        let length_mm = high - low;
        let refused = || DrawnShapeRefusal::ToolLength { length_mm };
        let height = Dimension::new(format_height(length_mm), length_mm).map_err(|error| {
            ketchup_rejection::log!("a tool {length_mm} mm long: {error}");
            refused()
        })?;
        let lift = Transform::from_translation(0.0, 0.0, low).map_err(|error| {
            ketchup_rejection::log!("a tool {low} mm from its outline: {error}");
            refused()
        })?;
        self.last_body = self.last_body.saturating_add(1);
        let body = BodyId(self.last_body);
        self.commands.push(CanonicalCommand::CreateBody {
            definition_id: self.definition_id,
            id: body,
            name: self.catalog.text(NAME),
            visible: false,
        });
        self.activate(body);
        let profile = FeatureKind::Profile {
            segments,
            closed: true,
        };
        let profile = self.feature(NAME, profile);
        let target = self.feature(NAME, FeatureKind::extrusion(profile, height));
        let transform = plane.compose(lift);
        let feature = self.feature(NAME, FeatureKind::RigidTransform { target, transform });
        Ok(Tool { body, feature })
    }

    /// `target` of `body` with `tool`, which is used up.
    fn combine(
        &mut self,
        operation: BooleanOperation,
        (body, target): (BodyId, FeatureId),
        tool: Tool,
        name_key: &str,
    ) -> FeatureId {
        self.activate(body);
        let kind = FeatureKind::Boolean {
            operation,
            target,
            tool: tool.feature,
        };
        let made = self.feature(name_key, kind);
        self.commands.push(CanonicalCommand::ConsumeBody {
            definition_id: self.definition_id,
            id: tool.body,
            by_feature_id: made,
        });
        made
    }

    /// `target` of `body` without the prisms over `kept`, which reach past `span` at both ends.
    fn without(
        &mut self,
        kept: Vec<Vec<ProfileSegment>>,
        plane: Transform,
        [low, high]: [f64; 2],
        (body, mut target): (BodyId, FeatureId),
        name_key: &str,
    ) -> Result<FeatureId, DrawnShapeRefusal> {
        for segments in kept {
            let inner = self.prism(segments, plane, [low - PAST_MM, high + PAST_MM])?;
            target = self.combine(BooleanOperation::Cut, (body, target), inner, name_key);
        }
        Ok(target)
    }
}

/// The plane z = 0 where `placement` puts it.
pub(super) fn axes_of(placement: &Transform) -> PlaneAxes {
    PlaneAxes {
        origin_mm: placement.transform_point([0.0; 3]),
        x_axis: placement.transform_vector([1.0, 0.0, 0.0]),
        y_axis: placement.transform_vector([0.0, 1.0, 0.0]),
    }
}

impl KetchupApp {
    /// The features that move `area` of `host` by `distance_mm` along its normal: a tool cut
    /// from the feature `target` or joined to it.
    pub(super) fn moved_area(
        &self,
        snapshot: &Snapshot,
        area: &PushedArea,
        (host, target): (&SceneOccurrence, FeatureId),
        distance_mm: f64,
        operation: BooleanOperation,
    ) -> Result<PartEdit, DrawnShapeRefusal> {
        let not_buildable = || DrawnShapeRefusal::NotBuildable {
            part: host.occurrence_name.clone(),
        };
        let stretched = || DrawnShapeRefusal::PartStretched {
            part: host.occurrence_name.clone(),
        };
        let to_host = inverse_of(host.transform).ok_or_else(not_buildable)?;
        let outlines = area.outlines(&to_host).ok_or_else(stretched)?;
        // A stretched part may lean the way out of its face in the model.
        let (along, scale) =
            placed_direction(to_host, area.normal.into()).ok_or_else(not_buildable)?;
        if length(cross(along, Vec3::from(outlines.normal))) > APPROXIMATION {
            return Err(stretched());
        }
        let drawing = area.drawing(&to_host);
        let (axes, plane) = match &drawing {
            Some((_, plane)) => (axes_of(plane), *plane),
            None => plane_of_outline(&outlines).ok_or_else(not_buildable)?,
        };
        let flat = |pieces: &[SpatialPathSegment]| {
            (pieces.iter())
                .map(|piece| axes.flattened(piece))
                .collect::<Vec<_>>()
        };
        let outer = drawing.map_or_else(|| flat(&outlines.outer), |(drawn, _)| drawn.to_vec());
        let depth = distance_mm * scale;
        let (mut low, mut high) = (depth.min(0.0), depth.max(0.0));
        // Walls around a face that is the floor of a pocket may lean over it: its own border
        // is met exactly.
        if operation == BooleanOperation::Cut && matches!(area.border, AreaBorder::Outline) {
            if depth < 0.0 {
                high += PAST_MM;
            } else {
                low -= PAST_MM;
            }
        }
        let definition = (snapshot.definition(host.definition_id)).ok_or_else(not_buildable)?;
        let mut part = PartFeatures::new(&self.catalog, snapshot, definition);
        let mut tool = part.prism(outer, plane, [low, high])?;
        tool.feature = part.without(
            outlines.holes.iter().map(|hole| flat(hole)).collect(),
            plane,
            [low, high],
            (tool.body, tool.feature),
            "model-drawn-shape-tool",
        )?;
        let name_key = if operation == BooleanOperation::Cut {
            "feature-pocket"
        } else {
            "feature-rim"
        };
        let into = (definition.active_body_id(), target);
        let made = part.combine(operation, into, tool, name_key);
        let mut commands = part.commands;
        commands.extend(super::consumed(snapshot, &area.used));
        Ok(PartEdit {
            definition_id: host.definition_id,
            made,
            batch: CommandBatch::new(commands),
        })
    }

    /// The features that make the part `drawn`, an outline, a solid `distance_mm` high with
    /// what stays in `area` left out of it.
    pub(super) fn grown_outline(
        &self,
        snapshot: &Snapshot,
        area: &PushedArea,
        drawn: &ketchup_model::document::Occurrence,
        distance_mm: f64,
    ) -> Result<PartEdit, DrawnShapeRefusal> {
        let not_buildable = || DrawnShapeRefusal::NotBuildable {
            part: drawn.name().to_owned(),
        };
        let definition_id = drawn.definition_id();
        let definition = (snapshot.definition(definition_id)).ok_or_else(not_buildable)?;
        let [profile] = definition.feature_ids() else {
            return Err(not_buildable());
        };
        let to_drawing = snapshot
            .world_transform_for_occurrence(drawn.id())
            .and_then(inverse_of)
            .ok_or_else(not_buildable)?;
        let (_, scale) =
            placed_direction(to_drawing, area.normal.into()).ok_or_else(not_buildable)?;
        let outlines =
            (area.outlines(&to_drawing)).ok_or_else(|| DrawnShapeRefusal::PartStretched {
                part: drawn.name().to_owned(),
            })?;
        let axes = axes_of(&Transform::identity());
        let kept = outlines.holes.iter().map(|hole| {
            (hole.iter())
                .map(|piece| axes.flattened(piece))
                .collect::<Vec<_>>()
        });
        let length_mm = distance_mm * scale;
        let height = Dimension::new(format_height(length_mm), length_mm).map_err(|error| {
            ketchup_rejection::log!("an outline pulled {length_mm} mm: {error}");
            DrawnShapeRefusal::ToolLength { length_mm }
        })?;
        let mut part = PartFeatures::new(&self.catalog, snapshot, definition);
        let solid = part.feature(
            "model-default-extrusion",
            FeatureKind::extrusion(*profile, height),
        );
        let made = part.without(
            kept.collect(),
            Transform::identity(),
            [length_mm.min(0.0), length_mm.max(0.0)],
            (definition.active_body_id(), solid),
            "feature-opening",
        )?;
        let mut inside = area.used.clone();
        inside.remove(&drawn.id());
        let mut commands = part.commands;
        commands.extend(super::consumed(snapshot, &inside));
        Ok(PartEdit {
            definition_id,
            made,
            batch: CommandBatch::new(commands),
        })
    }

    /// Whether the exact evaluator knows how to build what `edit` makes.
    pub(super) fn builds_a_body(&self, edit: &PartEdit) -> bool {
        let PartEdit {
            definition_id,
            made,
            batch,
        } = edit;
        let proposal = match self.prepare_manual_push_pull_proposal(batch.clone()) {
            Ok(proposal) => proposal,
            Err(refusal) => {
                let refusal = refusal.rejection(&self.catalog);
                ketchup_rejection::log!("no Push/Pull: {}", refusal.causes().join(": "));
                return false;
            }
        };
        proposal
            .preview(&self.document)
            .is_some_and(|preview| {
                match ExactBRepGraph::from_snapshot(&preview, *definition_id, *made) {
                    Ok(_) => true,
                    Err(error) => {
                        ketchup_rejection::log!("no exact body of a Push/Pull: {error:?}");
                        false
                    }
                }
            })
    }
}
