//! The area a Push/Pull moves: what a flat face of a part or a drawn outline borders, without
//! the closed outlines drawn inside it and the holes of the face, which stay as they are.
use super::flat_loop::{FlatLoop, Relation};
use super::overlap::FlatArea;
use super::tool_bodies::axes_of;
use super::{DrawnShapeRefusal, FlatShape, inverse_of, loop_polygon};
use crate::app::flat_face::frame_along;
use crate::app::picked_face::PickedBodyRefusal;
use crate::app::profile_source::{drawn_outline, holds_spline};
use crate::planar_push_pull::{face_ordinal, planar_face};
use crate::*;
use ketchup_model::exact_face_outline::{FaceOutline, FaceOutlineRefusal, face_outline};
use ketchup_model::path_chain::{PlaneAxes, drawn_piece, placed};

/// A closed outline and where it stands.
#[derive(Clone, Debug)]
pub(super) struct PlacedLoop {
    shape: LoopShape,
    world: Transform,
}

#[derive(Clone, Debug)]
enum LoopShape {
    /// Drawn in the plane z = 0.
    Drawn(Vec<ProfileSegment>),
    /// Round a face of a body, in the coordinates of the body.
    Border(Vec<SpatialPathSegment>),
}

impl PlacedLoop {
    pub(super) fn drawn(segments: Vec<ProfileSegment>, world: Transform) -> Self {
        Self {
            shape: LoopShape::Drawn(segments),
            world,
        }
    }

    /// A point of its plane in the model.
    fn point(&self) -> Vec3 {
        let point = match &self.shape {
            LoopShape::Border(pieces) if !pieces.is_empty() => pieces[0].start_mm(),
            _ => [0.0; 3],
        };
        self.world.transform_point(point).into()
    }

    /// The lines and curves where `to` takes them from the model; `None` when an arc is
    /// stretched to none.
    pub(super) fn pieces(&self, to: &Transform) -> Option<Vec<SpatialPathSegment>> {
        let placement = to.compose(self.world);
        match &self.shape {
            LoopShape::Drawn(segments) => (segments.iter())
                .map(|segment| drawn_piece(segment, &placement))
                .collect(),
            LoopShape::Border(pieces) => (pieces.iter())
                .map(|piece| placed(piece, &placement))
                .collect(),
        }
    }

    /// Its corners in the plane of `axes`, curves in steps; `None` when it does not lie in
    /// that plane within `reach_mm`.
    fn in_plane(&self, axes: &PlaneAxes, normal: Vec3, reach_mm: f64) -> Option<FlatLoop> {
        let height = |point: Vec3| dot(point - Vec3::from(axes.origin_mm), normal).abs();
        // Most outlines of a large model are drawn elsewhere, which one point tells.
        if height(self.point()) > reach_mm {
            return None;
        }
        let corners = match &self.shape {
            LoopShape::Drawn(segments) => loop_polygon(segments)
                .unwrap_or_else(|| corners_of(segments))
                .into_iter()
                .map(|[x, y]| self.world.transform_point([x, y, 0.0]))
                .collect::<Vec<_>>(),
            LoopShape::Border(_) => {
                let pieces = self.pieces(&Transform::identity())?;
                let flat = pieces.iter().map(|piece| axes.flattened(piece));
                return Some(FlatLoop::new(loop_polygon(&flat.collect::<Vec<_>>())?));
            }
        };
        (corners.iter())
            .all(|corner| height(Vec3::from(*corner)) <= reach_mm)
            .then(|| FlatLoop::new(corners.iter().map(|corner| axes.local(*corner)).collect()))
    }
}

/// The normal `out` of a face where `placement` puts the face, out of the body as before.
fn placed_normal(out: [f64; 3], placement: &Transform) -> Option<Vec3> {
    let face = FaceOutline {
        normal: out,
        outer: Vec::new(),
        holes: Vec::new(),
    };
    face.placed(placement).map(|face| face.normal.into())
}

/// The points a spline of an older file runs through.
fn corners_of(segments: &[ProfileSegment]) -> Vec<[f64; 2]> {
    let points = |segment: &ProfileSegment| match segment {
        ProfileSegment::Spline { points_mm } => points_mm.clone(),
        other => vec![other.start_mm()],
    };
    segments.iter().flat_map(points).collect()
}

/// What an area ends at outside.
#[derive(Clone, Debug)]
pub(super) enum AreaBorder {
    Outline,
    /// The border of a face of `part`, which the feature `target` makes.
    Face {
        part: Box<SceneOccurrence>,
        target: FeatureId,
    },
}

/// An area Push/Pull moves.
#[derive(Clone, Debug)]
pub(super) struct PushedArea {
    pub(super) border: AreaBorder,
    outer: PlacedLoop,
    kept: Vec<PlacedLoop>,
    /// The way a positive distance goes in the model: out of the part, or as the outline is
    /// drawn.
    pub(super) normal: Vec3,
    /// The drawn outlines it uses up.
    pub(super) used: BTreeSet<OccurrenceId>,
    /// Another one runs to its border or across it and does not divide it.
    reaches_border: bool,
}

impl PushedArea {
    /// The text that tells of an outline that does not divide it.
    pub(super) fn note(&self) -> Option<&'static str> {
        let key = match self.border {
            AreaBorder::Outline => "digest-ring-reaches-outline",
            AreaBorder::Face { .. } => "digest-ring-reaches-border",
        };
        self.reaches_border.then_some(key)
    }

    /// Whether something inside its border stays.
    pub(super) fn is_ring(&self) -> bool {
        !self.kept.is_empty()
    }

    /// Its border as it is drawn and where `to` puts that drawing, so that a circle keeps the
    /// exact centre it was given; `None` round a face and where the drawing is scaled.
    pub(super) fn drawing(&self, to: &Transform) -> Option<(&[ProfileSegment], Transform)> {
        let placement = to.compose(self.outer.world);
        match &self.outer.shape {
            LoopShape::Drawn(segments) if placement.is_rigid() => Some((segments, placement)),
            _ => None,
        }
    }

    /// It in the coordinates its outline is drawn in, where `to_drawing` takes them from the
    /// model; `None` when that is no outline that can be cut, or no drawn one.
    pub(super) fn flat(&self, to_drawing: &Transform, plane_mm: f64) -> Option<FlatArea> {
        let LoopShape::Drawn(outer) = &self.outer.shape else {
            return None;
        };
        let axes = axes_of(&Transform::identity());
        let kept = self.kept.iter().map(|kept| {
            let pieces = kept.pieces(to_drawing)?;
            let flat = pieces.iter().map(|piece| axes.flattened(piece));
            FlatShape::new(&flat.collect::<Vec<_>>(), plane_mm)
        });
        Some(FlatArea::new(
            FlatShape::new(outer, plane_mm)?,
            kept.collect::<Option<_>>()?,
        ))
    }

    /// Its border and, as holes, what stays, where `to` takes them from the model; `None`
    /// when an arc is stretched to none.
    pub(super) fn outlines(&self, to: &Transform) -> Option<FaceOutline> {
        Some(FaceOutline {
            normal: placed_normal(self.normal.into(), to)?.into(),
            outer: self.outer.pieces(to)?,
            holes: (self.kept.iter())
                .map(|kept| kept.pieces(to))
                .collect::<Option<_>>()?,
        })
    }
}

/// What the outlines drawn on a face make of it.
#[derive(Debug)]
pub(super) enum DividedFace {
    Area(Box<PushedArea>),
    /// The whole face moves, as an outline drawn on it runs to its border.
    ReachedByOutline,
    Whole,
}

/// A drawn closed outline of the model.
struct LooseOutline {
    id: OccurrenceId,
    placed: PlacedLoop,
    /// Stored as one spline by an older version.
    spline: bool,
}

/// The outlines inside a border.
#[derive(Default)]
struct Inside {
    kept: Vec<PlacedLoop>,
    used: BTreeSet<OccurrenceId>,
    /// Another one runs to the border or across it.
    reaches_border: bool,
}

/// Whether one of `loose` lies on `part` in the plane of its face `ordinal`.
fn lies_on(
    snapshot: &Snapshot,
    loose: &[LooseOutline],
    (part, body): (&SceneOccurrence, &ExactBodyPackage),
    ordinal: u32,
) -> bool {
    let reach_mm = snapshot.tolerance().linear_mm();
    let face = (body.topological_references().iter())
        .find(|face| face_ordinal(body, face) == Some(ordinal))
        .and_then(|face| planar_face(body, face, part.transform));
    let Some(face) = face else {
        return false;
    };
    loose.iter().any(|outline| {
        let LoopShape::Drawn(segments) = &outline.placed.shape else {
            return false;
        };
        dot(outline.placed.point() - face.origin, face.normal).abs() <= reach_mm
            && FlatShape::new(segments, reach_mm)
                .zip(inverse_of(outline.placed.world))
                .is_some_and(|(shape, to_shape)| {
                    let shared = shape.shared_with(body, to_shape.compose(part.transform));
                    shared.iter().any(|area| *area > 0.0)
                })
    })
}

impl KetchupApp {
    /// The seen closed outlines in what is open but `own` and those a program makes.
    fn loose_outlines(
        &self,
        snapshot: &Snapshot,
        own: Option<OccurrenceId>,
    ) -> Result<Vec<LooseOutline>, DrawnShapeRefusal> {
        let closed = |id| {
            drawn_outline(snapshot, id)
                .filter(|(segments, closed)| *closed && !segments.is_empty())
                .map(|(segments, _)| segments)
        };
        let drawn = (snapshot.occurrences())
            .filter(|part| Some(part.id()) != own && closed(part.definition_id()).is_some())
            .map(|part| InstancePath::root(part.id()))
            .collect::<BTreeSet<_>>();
        if drawn.is_empty() {
            return Ok(Vec::new());
        }
        let program = (self.document.current_rule_program())
            .map(|program| self.evaluated_program(program))
            .transpose()?;
        let made = |name: &str| {
            (program.as_ref()).is_some_and(|made| made.part_sources.contains_key(name))
        };
        let reach = self.push_pull_reach(snapshot);
        Ok((snapshot.scene_query().into_iter())
            .filter(|part| part.visible && drawn.contains(&part.instance_path))
            .filter(|part| reach.holds(&part.instance_path) && !made(&part.occurrence_name))
            .filter_map(|part| {
                let segments = closed(part.definition_id)?;
                Some(LooseOutline {
                    id: part.instance_path.root_occurrence(),
                    spline: holds_spline(segments),
                    placed: PlacedLoop::drawn(segments.to_vec(), part.transform),
                })
            })
            .collect())
    }

    /// The outlines of `loose` inside `border` that lie in no other one, and the `holes` of the
    /// face no outline is around.
    fn outlines_inside(
        &self,
        snapshot: &Snapshot,
        loose: Vec<LooseOutline>,
        (border, normal): (&PlacedLoop, Vec3),
        holes: Vec<PlacedLoop>,
    ) -> Result<Inside, DrawnShapeRefusal> {
        let reach_mm = snapshot.tolerance().linear_mm();
        let mut inside = Inside::default();
        let origin = border.point();
        let frame = frame_along(normal, &[], origin);
        let axes = PlaneAxes {
            origin_mm: frame.origin_mm,
            x_axis: frame.x_axis,
            y_axis: frame.y_axis,
        };
        let flat = |placed: &PlacedLoop| placed.in_plane(&axes, normal, reach_mm);
        let Some(border) = flat(border) else {
            return Ok(inside);
        };
        let holes = (holes.into_iter())
            .filter_map(|hole| Some((flat(&hole)?, hole)))
            .collect::<Vec<_>>();
        let mut found = Vec::new();
        for outline in loose {
            let Some(flat) = flat(&outline.placed) else {
                continue;
            };
            match border.relation(&flat) {
                Relation::Holds => {}
                Relation::Meets => {
                    inside.reaches_border |= border.is_entered_by(&flat) || border.crosses(&flat);
                    continue;
                }
                Relation::LiesIn | Relation::Apart => continue,
            }
            if (holes.iter()).any(|(hole, _)| hole.wraps(&flat)) {
                continue;
            }
            if outline.spline {
                return Err(DrawnShapeRefusal::Spline);
            }
            found.push((flat, outline));
        }
        // Of two alike the first is around the other.
        let outermost = (0..found.len())
            .map(|index| {
                let inner = &found[index].0;
                !(found.iter().enumerate()).any(|(other, (outer, _))| {
                    other != index && outer.wraps(inner) && (other < index || !inner.wraps(outer))
                })
            })
            .collect::<Vec<_>>();
        let mut keep = outermost.iter();
        found.retain(|_| keep.next() == Some(&true));
        for (index, (outline, _)) in found.iter().enumerate() {
            if (found[index + 1..].iter()).any(|(other, _)| outline.crosses(other)) {
                return Err(DrawnShapeRefusal::OutlinesCross);
            }
        }
        if found.is_empty() {
            return Ok(inside);
        }
        let holes = (holes.into_iter())
            .filter(|(hole, _)| !(found.iter()).any(|(outline, _)| outline.wraps(hole)))
            .map(|(_, hole)| hole);
        inside.kept.extend(holes);
        for (_, outline) in found {
            inside.used.insert(outline.id);
            inside.kept.push(outline.placed);
        }
        Ok(inside)
    }

    /// The area inside the outline `drawn` as `segments` at `world`, without what is drawn
    /// inside it; a value typed to correct a step moves what the step moved, so it is `whole`.
    pub(super) fn outlined_area(
        &self,
        snapshot: &Snapshot,
        drawn: OccurrenceId,
        (segments, world): (&[ProfileSegment], Transform),
        whole: bool,
    ) -> Result<Option<PushedArea>, DrawnShapeRefusal> {
        // The outline is pulled the way its own z axis goes, in a mirror as well.
        let Some(normal) = placed_normal([0.0, 0.0, 1.0], &world) else {
            return Ok(None);
        };
        let outer = PlacedLoop::drawn(segments.to_vec(), world);
        let loose = if whole {
            Vec::new()
        } else {
            self.loose_outlines(snapshot, Some(drawn))?
        };
        let inside = self.outlines_inside(snapshot, loose, (&outer, normal), Vec::new())?;
        let mut used = inside.used;
        used.insert(drawn);
        Ok(Some(PushedArea {
            border: AreaBorder::Outline,
            outer,
            kept: inside.kept,
            normal,
            used,
            reaches_border: inside.reaches_border,
        }))
    }

    /// What the outlines drawn on the face `selection` make of it.
    pub(super) fn divided_face(
        &self,
        snapshot: &Snapshot,
        selection: &SelectionId,
    ) -> Result<DividedFace, DrawnShapeRefusal> {
        let loose = self.loose_outlines(snapshot, None)?;
        if loose.is_empty() {
            return Ok(DividedFace::Whole);
        }
        let Some((part, body, ordinal)) = self.pushed_face(snapshot, selection)? else {
            return Ok(DividedFace::Whole);
        };
        let outline = match face_outline(&body, ordinal) {
            Ok(outline) => outline,
            Err(FaceOutlineRefusal::CurvedEdge { .. })
                if lies_on(snapshot, &loose, (&part, &body), ordinal) =>
            {
                return Err(DrawnShapeRefusal::FaceCurved);
            }
            Err(
                FaceOutlineRefusal::NotPlanar
                | FaceOutlineRefusal::NotEvaluated
                | FaceOutlineRefusal::CurvedEdge { .. },
            ) => return Ok(DividedFace::Whole),
        };
        let Some(normal) = placed_normal(outline.normal, &part.transform) else {
            return Ok(DividedFace::Whole);
        };
        let border = |pieces| PlacedLoop {
            shape: LoopShape::Border(pieces),
            world: part.transform,
        };
        let outer = border(outline.outer);
        let holes = outline.holes.into_iter().map(border).collect();
        let inside = self.outlines_inside(snapshot, loose, (&outer, normal), holes)?;
        if inside.used.is_empty() {
            return Ok(if inside.reaches_border {
                DividedFace::ReachedByOutline
            } else {
                DividedFace::Whole
            });
        }
        Ok(DividedFace::Area(Box::new(PushedArea {
            border: AreaBorder::Face {
                target: body.producer_feature_id(),
                part: Box::new(part),
            },
            outer,
            kept: inside.kept,
            normal,
            used: inside.used,
            reaches_border: inside.reaches_border,
        })))
    }

    /// The part, the body and the number of the face `selection`; `None` when it is no face
    /// of an evaluated body.
    fn pushed_face(
        &self,
        snapshot: &Snapshot,
        selection: &SelectionId,
    ) -> Result<Option<(SceneOccurrence, Arc<ExactBodyPackage>, u32)>, DrawnShapeRefusal> {
        let part = (snapshot.scene_query().into_iter())
            .find(|part| part.instance_path == selection.instance_path);
        let Some(part) = part.filter(|part| part.definition_id == selection.definition_id) else {
            return Ok(None);
        };
        let bound = (self.selection.topological.iter()).find(|(bound, _)| bound == selection);
        if let Some((_, face)) = bound {
            return match self.picked_body(snapshot, part.definition_id, face) {
                Ok((body, ordinal)) => Ok(Some((part, body, ordinal))),
                Err(PickedBodyRefusal::Pending) => Err(DrawnShapeRefusal::ExactPending),
                Err(PickedBodyRefusal::Gone(_)) => Ok(None),
            };
        }
        let results = &self.exact.topology_results;
        let Some(body) = results.get_render(snapshot, part.definition_id) else {
            // Without its solid the whole face would move over what is drawn on it.
            return if self.exact.task.is_some() {
                Err(DrawnShapeRefusal::ExactPending)
            } else {
                Ok(None)
            };
        };
        let ordinal = match selection.element {
            ElementId::TopologicalFace(ordinal) => Some(ordinal),
            ElementId::Face { axis, side } => {
                let mut boxes = self.active_boxes().into_iter();
                let item = boxes.find(|item| item.instance_path == selection.instance_path);
                item.and_then(|item| self.exact_box_face(&item, axis, side))
                    .and_then(|(face, _)| match face.element {
                        ElementId::TopologicalFace(ordinal) => Some(ordinal),
                        _ => None,
                    })
            }
            _ => None,
        };
        Ok(ordinal.map(|ordinal| (part, Arc::clone(body), ordinal)))
    }
}
