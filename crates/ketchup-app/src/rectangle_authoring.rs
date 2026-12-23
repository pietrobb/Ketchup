//! The drawn rectangle. Like every other drawn shape it is a closed profile
//! with a placement, on the ground and upright, so Push/Pull cuts with it and
//! extrudes it the same way. Only inside an opened component, whose geometry
//! has no placement of its own, an upright one is a sketch on a workplane.
use super::*;
use ketchup_geometry::sketch::{
    SketchConstraint, SketchConstraintId, SketchConstraintKind, SketchEntity, SketchEntityId,
    SketchPointKind, SketchPointRef, SketchSpec, WorkplaneSpec, WorkplaneSupport,
};

impl KetchupApp {
    /// Finishes the rectangle between two opposite corners in the drawing
    /// plane, as one Undo step, and leaves it selected for Push/Pull.
    pub(crate) fn complete_rectangle_sketch(&mut self, start: Vec3, end: Vec3) -> bool {
        if let Some(drawn) =
            self.finish_into_underlay(|app| app.draw_underlay_rectangle(start, end))
        {
            return drawn;
        }
        if self.sketch_source_is_stale() {
            return false;
        }
        let frame = self.drawing_frame(Some(start));
        let [a, c] = [start, end].map(|point| drawing_plane::local_point(frame, point));
        let (width, depth) = ((c.x - a.x).abs(), (c.y - a.y).abs());
        if !(width > limits::MIN_LENGTH_MM && depth > limits::MIN_LENGTH_MM) {
            return false;
        }
        let upright = self.face_workflow_datum() != PrincipalPlane::Xy;
        let origin = drawing_plane::world_point(frame, Vec3::new(a.x.min(c.x), a.y.min(c.y), 0.0));
        let world = self.drawing_transform(origin);
        let context = self.selection.edit_context.last().filter(|_| upright);
        let created = match context.cloned() {
            Some(EditContext::Definition {
                definition_id,
                instance_path,
            }) => {
                let batch = self.component_rectangle_batch(
                    definition_id,
                    &instance_path,
                    frame,
                    [[a.x, a.y], [c.x, c.y]],
                );
                let created =
                    batch.is_some_and(|batch| self.apply_batch_with_work_recovery(&batch).is_ok());
                if created {
                    self.clear_ephemeral_edit_state();
                } else {
                    self.digest = self.catalog.text("error-preview-stale");
                }
                created
            }
            context => {
                // An upright rectangle belongs to the opened group.
                let parent = match context {
                    Some(EditContext::Group(id)) => Some(id),
                    _ => None,
                };
                let placed = match parent {
                    Some(id) => self
                        .document
                        .current()
                        .world_transform_for_group(id)
                        .and_then(Transform::rigid_inverse)
                        .map(|to_group| to_group.compose(world)),
                    None => Some(world),
                };
                placed.is_some_and(|transform| {
                    self.create_segment_profile_in(
                        parent,
                        transform,
                        polygon_segments(&[[0.0, 0.0], [width, 0.0], [width, depth], [0.0, depth]]),
                        true,
                        ["model-default-box", "model-default-profile"],
                    )
                })
            }
        };
        if created {
            self.gesture.sketch.armed = self.uses_drawing_plane();
            self.gesture.sketch.start = None;
            self.gesture.sketch.cursor = None;
            self.value_box.input.clear();
            self.status_key = "status-sketch-first-point";
            self.digest = self.catalog.format(
                "digest-exact-rectangle",
                &BTreeMap::from([
                    ("width", format_height(width)),
                    ("depth", format_height(depth)),
                ]),
            );
        }
        created
    }

    /// Adds the rectangle between the corners `a` and `c` of `frame` to the
    /// opened component: a workplane and a sketch fixed to it.
    fn component_rectangle_batch(
        &self,
        definition_id: DefinitionId,
        instance_path: &InstancePath,
        frame: WorkplaneFrame,
        [a, c]: [[f64; 2]; 2],
    ) -> Option<CommandBatch> {
        let snapshot = self.document.current();
        let (width, depth) = ((c[0] - a[0]).abs(), (c[1] - a[1]).abs());
        let workplane = FeatureId(
            snapshot
                .features()
                .map(|f| f.id().0)
                .max()
                .unwrap_or(0)
                .checked_add(1)?,
        );
        let sketch = FeatureId(workplane.0.checked_add(1)?);
        let resolved = snapshot.resolve_instance_path(instance_path).ok()?;
        let inverse = resolved.world_transform.rigid_inverse()?;
        let local_frame = WorkplaneFrame::from_axes(
            inverse.transform_point(frame.origin_mm),
            inverse.transform_vector(frame.x_axis),
            inverse.transform_vector(frame.y_axis),
        )
        .ok()?;
        let points = [a, [c[0], a[1]], c, [a[0], c[1]]];
        let point = |entity, point| SketchPointRef {
            entity: SketchEntityId(entity),
            point,
        };
        let mut constraints = Vec::new();
        for entity in 1..=4 {
            constraints.push(SketchConstraint {
                id: SketchConstraintId(entity),
                kind: if entity % 2 == 1 {
                    SketchConstraintKind::Horizontal {
                        entity: SketchEntityId(entity),
                    }
                } else {
                    SketchConstraintKind::Vertical {
                        entity: SketchEntityId(entity),
                    }
                },
            });
            constraints.push(SketchConstraint {
                id: SketchConstraintId(entity + 4),
                kind: SketchConstraintKind::Coincident {
                    a: point(entity, SketchPointKind::End),
                    b: point(entity % 4 + 1, SketchPointKind::Start),
                },
            });
        }
        constraints.push(SketchConstraint {
            id: SketchConstraintId(9),
            kind: SketchConstraintKind::FixedPoint {
                point: point(1, SketchPointKind::Start),
                position_mm: a,
            },
        });
        for (entity, size) in [(1, width), (2, depth)] {
            constraints.push(SketchConstraint {
                id: SketchConstraintId(entity + 9),
                kind: SketchConstraintKind::Distance {
                    a: point(entity, SketchPointKind::Start),
                    b: point(entity, SketchPointKind::End),
                    value: Dimension::new(format_height(size), size).ok()?,
                },
            });
        }
        constraints.sort_by_key(|constraint| constraint.id);
        let plane = self.face_workflow_datum();
        let support = if local_frame == WorkplaneFrame::principal(plane) {
            WorkplaneSupport::Principal(plane)
        } else {
            WorkplaneSupport::Free
        };
        Some(CommandBatch::new(vec![
            CanonicalCommand::CreateFeature {
                id: workplane,
                definition_id,
                name: self.catalog.text("model-rectangle-workplane"),
                kind: FeatureKind::Workplane(WorkplaneSpec {
                    support,
                    frame: local_frame,
                }),
            },
            CanonicalCommand::CreateFeature {
                id: sketch,
                definition_id,
                name: self.catalog.text("model-default-profile"),
                kind: FeatureKind::Sketch(SketchSpec {
                    workplane,
                    entities: (0..4)
                        .map(|i| SketchEntity::Line {
                            id: SketchEntityId(i as u64 + 1),
                            start_mm: points[i],
                            end_mm: points[(i + 1) % 4],
                        })
                        .collect(),
                    constraints,
                }),
            },
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_batch_is_canonical_and_atomic() {
        let mut app = KetchupApp::new();
        let steps = app.undo_step_count();
        assert!(app.complete_rectangle_sketch(Vec3::ZERO, Vec3::new(30.0, 15.0, 0.0)));
        assert_eq!(app.undo_step_count(), steps + 1);
        let (_, segments) = app.latest_profile().unwrap();
        assert_eq!(
            segments,
            polygon_segments(&[[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [0.0, 15.0]])
        );
    }
}
