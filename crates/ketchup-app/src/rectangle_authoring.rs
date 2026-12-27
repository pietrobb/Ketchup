//! The drawn rectangle. Like every other drawn shape it is a closed profile
//! with a placement, on the ground and upright, so Push/Pull cuts with it and
//! extrudes it the same way. Only inside an opened component, whose geometry
//! has no placement of its own, an upright one is a sketch on a workplane.
use super::*;
use crate::app::new_outline::ShapeRefusal;
use crate::transform_operation::resolved;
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
        // A typed 30 is stored as 30, not as what is left of it between two corners.
        let steps_per_mm = ROUNDING.recip().round();
        let size = |from: f64, to: f64| ((to - from).abs() * steps_per_mm).round() / steps_per_mm;
        let (width, depth) = (size(a.x, c.x), size(a.y, c.y));
        if !(width > limits::MIN_LENGTH_MM && depth > limits::MIN_LENGTH_MM) {
            return self.refuse_shape(if width.max(depth) > limits::MIN_LENGTH_MM {
                ShapeRefusal::NoArea
            } else {
                ShapeRefusal::TooSmall
            });
        }
        let ground = WorkplaneFrame::principal(PrincipalPlane::Xy);
        let upright = frame.normal != ground.normal;
        let origin = drawing_plane::world_point(frame, Vec3::new(a.x.min(c.x), a.y.min(c.y), 0.0));
        let world = self.drawing_transform(origin);
        let context = self.selection.edit_context.last().filter(|_| upright);
        let created = match context.cloned() {
            Some(EditContext::Definition {
                definition_id,
                instance_path,
            }) => {
                let Some(batch) = self.component_rectangle_batch(
                    definition_id,
                    &instance_path,
                    frame,
                    [[a.x, a.y], [c.x, c.y]],
                ) else {
                    self.digest = self.catalog.text("error-preview-stale");
                    return false;
                };
                let created = self.apply_drawing_batch(&batch, false);
                if created {
                    self.reconcile_selection();
                    self.clear_ephemeral_edit_state();
                }
                created
            }
            _ => self.create_segment_profile_at(
                world,
                polygon_segments(&[[0.0, 0.0], [width, 0.0], [width, depth], [0.0, depth]]),
                true,
                "model-default-box",
                "model-default-profile",
            ),
        };
        if created {
            self.gesture.sketch.start = None;
            self.gesture.sketch.cursor = None;
            self.value_box.input = [width, depth].map(format_height).join(";");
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
        let snapshot = self.drawing_base();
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
        let component = resolved(&snapshot, &instance_path.owner_occurrence())?;
        let inverse = component.world_transform.rigid_inverse()?;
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
        let support = [PrincipalPlane::Xy, PrincipalPlane::Xz, PrincipalPlane::Yz]
            .into_iter()
            .find(|plane| local_frame == WorkplaneFrame::principal(*plane))
            .map_or(WorkplaneSupport::Free, WorkplaneSupport::Principal);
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
