//! The plane the drawing tools, Move, Rotate and the Dimension tool work in: that of the
//! flat face under the pointer, or, when the ground is seen from its edge as in the Front
//! view, the upright one facing the view (R1223og-DR-5, DR-6, MV-3, MV-9, SN-4).
use crate::*;
use ketchup_geometry::sketch::PrincipalPlane;
use ketchup_interaction::exact_projection::SnapshotBoundTopologicalSelection;
use ketchup_model::document::Transform;
use std::f64::consts::FRAC_PI_2;

/// Below this sine of the angle between the view and the ground, some six degrees, the
/// ground is seen from its edge: a pixel up the screen would run far into the depth.
const EDGE_ON: f64 = 0.1;

/// The share of a face's outline its straight edges must have in one direction, or square
/// to it, for a shape drawn on the face to be turned to them. The chords of a round
/// outline have far less.
const TURNING_SHARE: f64 = 0.25;

/// Half the side of the square that shows the plane at the pointer, in points.
const MARK_POINTS: f64 = 11.0;

/// The nearest surface under the pointer.
pub(crate) struct SurfaceHit {
    pub(crate) point: Vec3,
    /// The outward normal there.
    pub(crate) normal: Vec3,
    /// The face of the exact body it is on; none on a mesh.
    face: Option<SnapshotBoundTopologicalSelection>,
}

/// The outward normal of a flat face and the direction most of its outline runs in.
#[derive(Clone, Copy)]
pub(crate) struct FlatFace {
    normal: Vec3,
    along: Option<Vec3>,
}

/// The last face looked up under the pointer and what it was, `None` for a curved one.
pub(crate) type FlatFaceMemo = Option<(SnapshotBoundTopologicalSelection, Option<FlatFace>)>;

/// The frame of a plane with this normal. Its x axis is horizontal, or the world's in a
/// level plane, turned by less than half a right angle to run along or square to `along`.
fn frame_facing(normal: Vec3, along: Option<Vec3>) -> WorkplaneFrame {
    let normal = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ]
    .into_iter()
    .flat_map(|axis| [axis, axis * -1.0])
    .find(|axis| length(normal - *axis) <= ACCUMULATED_ROUNDING)
    .unwrap_or(normal);
    let up = Vec3::new(0.0, 0.0, 1.0);
    let x = if normal.z.abs() >= 1.0 - ROUNDING {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        let level = cross(up, normal);
        level * (1.0 / length(level))
    };
    let y = cross(normal, x);
    let turn = along.map_or(0.0, |along| {
        let angle = dot(along, y).atan2(dot(along, x));
        angle - (angle / FRAC_PI_2).round() * FRAC_PI_2
    });
    let x = if turn.abs() <= ACCUMULATED_ROUNDING {
        x
    } else {
        x * turn.cos() + y * turn.sin()
    };
    WorkplaneFrame {
        origin_mm: [0.0; 3],
        x_axis: x.to_array(),
        y_axis: cross(normal, x).to_array(),
        normal: normal.to_array(),
    }
}

/// `frame` moved along its normal to pass through `point`.
pub(crate) fn frame_through(mut frame: WorkplaneFrame, point: Vec3) -> WorkplaneFrame {
    let offset = dot(point, Vec3::from(frame.normal));
    frame.origin_mm = frame.normal.map(|value| value * offset);
    frame
}

/// The direction most of the straight `edges` run in, those square to it counted with it;
/// none when the outline has no such direction or is level and upright as it is.
fn direction_of_edges(normal: Vec3, edges: &[Vec3]) -> Option<Vec3> {
    let frame = frame_facing(normal, None);
    let (x, y) = (Vec3::from(frame.x_axis), Vec3::from(frame.y_axis));
    let mut turned = edges
        .iter()
        .map(|edge| {
            let angle = dot(*edge, y).atan2(dot(*edge, x));
            let turn = angle - (angle / FRAC_PI_2).round() * FRAC_PI_2;
            (turn, length(*edge), *edge)
        })
        .collect::<Vec<_>>();
    turned.sort_by(|a, b| a.0.total_cmp(&b.0));
    let outline = turned.iter().map(|(_, length, _)| length).sum::<f64>();
    let runs = turned.chunk_by(|a, b| b.0 - a.0 <= APPROXIMATION);
    let total = |run: &[(f64, f64, Vec3)]| run.iter().map(|(_, length, _)| length).sum::<f64>();
    let square =
        |run: &[(f64, f64, Vec3)]| run.iter().any(|(turn, ..)| turn.abs() <= APPROXIMATION);
    let (mut most, mut most_mm, mut square_mm) = (None, 0.0, 0.0);
    for run in runs {
        let run_mm = total(run);
        if square(run) {
            square_mm = run_mm;
        } else if run_mm > most_mm {
            (most, most_mm) = (Some(run), run_mm);
        }
    }
    let most = most.filter(|_| most_mm > square_mm && most_mm >= outline * TURNING_SHARE)?;
    most.iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(_, _, edge)| *edge)
}

/// The flat face `reference` of `package` placed by `transform`; `None` when it is curved.
fn flat_face(
    package: &ExactBodyPackage,
    reference: &TopologicalElementRef,
    transform: Transform,
) -> Option<FlatFace> {
    let face = planar_push_pull::planar_face(package, reference, transform)?;
    // The edges only one triangle of the face has are its outline.
    let mut sides = BTreeMap::<[[u64; 3]; 2], (usize, [Vec3; 2])>::new();
    for [a, b, c] in planar_push_pull::face_triangles(package, reference) {
        for ends in [[a, b], [b, c], [c, a]] {
            let mut key = ends.map(|end| end.to_array().map(f64::to_bits));
            key.sort_unstable();
            sides.entry(key).or_insert((0, ends)).0 += 1;
        }
    }
    let edges = sides
        .into_values()
        .filter(|(count, _)| *count == 1)
        .map(|(_, ends)| {
            let [from, to] = ends.map(|end| transform_model_point(transform, end));
            to - from
        })
        .collect::<Vec<_>>();
    Some(FlatFace {
        normal: face.normal,
        along: direction_of_edges(face.normal, &edges),
    })
}

impl KetchupApp {
    /// The nearest exact or mesh surface under the pointer that the section keeps.
    pub(crate) fn surface_hit_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<SurfaceHit> {
        let ray = self.view_ray(pointer, rect)?;
        let snapshot = self.document.current();
        let exact = self
            .exact_projection(&snapshot)
            .exact_surface_picks(ray)
            .into_iter()
            .find(|hit| self.section_keeps(hit.position_mm))
            .map(|hit| {
                let surface = SurfaceHit {
                    point: hit.position_mm,
                    normal: hit.outward_normal,
                    face: hit.topological_target,
                };
                (hit.ray_distance_mm, surface)
            });
        let mut mesh_cache = self.hover.mesh_projection_cache.borrow_mut();
        mesh_cache.take_if(|projection| !projection.is_current(&snapshot));
        let mesh = mesh_cache.get_or_insert_with(|| {
            MeshInteractionProjection::from_snapshot_sharing(
                &snapshot,
                |_| true,
                &self.hover.mesh_share,
            )
        });
        if self.mesh_still_indexing(mesh, ray, 0.0) {
            return None;
        }
        let mesh = mesh
            .exact_surface_picks(ray)
            .into_iter()
            .find(|hit| self.section_keeps(hit.position_mm))
            .map(|hit| {
                let surface = SurfaceHit {
                    point: hit.position_mm,
                    normal: hit.outward_normal,
                    face: None,
                };
                (hit.ray_distance_mm, surface)
            });
        [exact, mesh]
            .into_iter()
            .flatten()
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, surface)| surface)
    }

    /// [`Self::surface_hit_at_screen`], or the side of a box whose exact body is not there
    /// yet.
    pub(crate) fn face_hit_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<SurfaceHit> {
        self.surface_hit_at_screen(pointer, rect).or_else(|| {
            let pick = self.pick_result_at_screen(pointer, rect, 0.0)?.primary;
            let ElementId::Face { axis, side } = pick.reference.element else {
                return None;
            };
            let away = if side == Side::Maximum { 1.0 } else { -1.0 };
            Some(SurfaceHit {
                point: pick.position_mm,
                normal: axis_vector(axis, away),
                face: None,
            })
        })
    }

    pub(crate) fn surface_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        self.surface_hit_at_screen(pointer, rect)
            .map(|hit| hit.point)
            .or_else(|| {
                self.pick_result_at_screen(pointer, rect, 8.0)
                    .map(|pick| pick.primary.position_mm)
            })
    }

    /// The plane of the flat face under the pointer, as seen from this side, and the point
    /// there; `None` beside every part and on a curved face.
    fn face_frame_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<(WorkplaneFrame, Vec3)> {
        let hit = self.face_hit_at_screen(pointer, rect)?;
        let face = self.flat_face_of(&hit)?;
        let sight = self.view_ray(pointer, rect)?.direction;
        let towards_viewer = if dot(face.normal, sight) > 0.0 {
            -1.0
        } else {
            1.0
        };
        let frame = frame_facing(face.normal * towards_viewer, face.along);
        Some((frame_through(frame, hit.point), hit.point))
    }

    fn flat_face_of(&self, hit: &SurfaceHit) -> Option<FlatFace> {
        let Some(selection) = &hit.face else {
            return Some(FlatFace {
                normal: hit.normal,
                along: None,
            });
        };
        if let Some((known, face)) = self.hover.flat_face.borrow().as_ref()
            && known == selection
        {
            return *face;
        }
        let snapshot = self.document.current();
        let target = selection.target();
        let found = snapshot
            .resolve_instance_path(&target.instance_path)
            .ok()
            .and_then(|part| {
                let results = self.topology_results_for_snapshot(&snapshot)?;
                let package = results.get_render(&snapshot, part.definition_id)?;
                flat_face(package, &target.reference, part.world_transform)
            });
        *self.hover.flat_face.borrow_mut() = Some((selection.clone(), found));
        found
    }

    /// The upright plane facing the view when the ground is seen from its edge, as in the
    /// Front, Back, Left and Right views; `None` while the ground can be pointed at. Its
    /// normal is the world axis pointing at the viewer.
    pub(crate) fn plane_facing_view(&self) -> Option<WorkplaneFrame> {
        let (_, _, forward) = self.camera_basis();
        (forward.z.abs() < EDGE_ON).then(|| {
            let normal = if forward.y.abs() >= forward.x.abs() {
                Vec3::new(0.0, -forward.y.signum(), 0.0)
            } else {
                Vec3::new(-forward.x.signum(), 0.0, 0.0)
            };
            frame_facing(normal, None)
        })
    }

    /// The axis Rotate turns about: the one pinned with an arrow key, a drawing's own, the
    /// one seen end-on where the ground is seen from its edge, else blue Z.
    pub(crate) fn turning_axis(&self) -> Axis {
        if let Some(pinned) = self.gesture.transform.rotate_axis_lock {
            return pinned;
        }
        let along = |normal: [f64; 3]| {
            [Axis::X, Axis::Y, Axis::Z]
                .into_iter()
                .find(|axis| dot(axis_direction(*axis), Vec3::from(normal)).abs() > 0.5)
        };
        let drawing = self.selected_underlay().and_then(|id| {
            let seen_along = self.document.current().underlay(id)?.seen_along();
            [Axis::X, Axis::Y, Axis::Z].get(seen_along).copied()
        });
        drawing
            .or_else(|| along(self.plane_facing_view()?.normal))
            .unwrap_or(Axis::Z)
    }

    /// Where a move grabbed at `start` takes its target under the pointer: the plane facing
    /// the view when the level one it otherwise slides on is seen from its edge, with the
    /// two axes it goes along. A profile inside a part stays in its own plane.
    pub(crate) fn upright_move_target(
        &self,
        drag: &MoveDrag,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(Vec3, [Vec3; 2], Option<WorkplaneFrame>)> {
        let frame = self
            .plane_facing_view()
            .filter(|_| drag.profile_target.is_none())?;
        let frame = frame_through(frame, drag.pointer_start_world);
        let world = self.screen_to_workplane(pointer, rect, frame)?;
        let axes = [frame.x_axis, frame.y_axis].map(Vec3::from);
        Some((world, axes, Some(frame)))
    }

    /// The plane a shape begun under the pointer is drawn in: the one pinned with an arrow
    /// key, that of the face there, the one facing the view, or the ground.
    pub(crate) fn plane_to_draw_in(&self, pointer: Pos2, rect: Rect) -> WorkplaneFrame {
        let ground = WorkplaneFrame::principal(PrincipalPlane::Xy);
        if self.underlay_draw_target().is_some() {
            return ground;
        }
        // A line has no pinned plane: the arrow keys lock its direction.
        let pinned = self
            .pinned_drawing_plane()
            .filter(|_| self.uses_drawing_plane());
        if let Some(plane) = pinned {
            return WorkplaneFrame::principal(plane);
        }
        self.face_frame_at_screen(pointer, rect)
            .map(|(frame, _)| frame)
            .or_else(|| self.plane_facing_view())
            .unwrap_or(ground)
    }

    /// Whether the shape being drawn still takes its plane from the face pointed at: it has
    /// one point, no plane is pinned and it does not go into a drawing.
    fn plane_still_free(&self) -> bool {
        let sketch = &self.gesture.sketch;
        sketch.armed
            && sketch.start.is_some()
            && sketch.end.is_none()
            && sketch.chain_points.len() <= 1
            && self.underlay_draw_target().is_none()
            && (!self.uses_drawing_plane() || self.pinned_drawing_plane().is_none())
    }

    /// A first point on an edge or a corner is on several faces: the shape goes onto the one
    /// the pointer then moves over, as long as the point lies on it. Along the edge between
    /// it and the face the shape is on, it stays on that one.
    pub(crate) fn follow_face_plane(&mut self, pointer: Pos2, rect: Rect) {
        let Some(start) = self
            .gesture
            .sketch
            .start
            .filter(|_| self.plane_still_free())
        else {
            return;
        };
        let Some((frame, at)) = self.face_frame_at_screen(pointer, rect) else {
            return;
        };
        let now = Vec3::from(self.drawing_frame(Some(start)).normal);
        let on_plane = at - now * dot(at - start, now);
        let away = self
            .project(at, rect)
            .distance(self.project(on_plane, rect));
        if away > drawing_plane::DRAWING_SNAP_PIXELS && drawing_plane::point_in_frame(start, frame)
        {
            self.gesture.sketch.frame = Some(frame);
        }
    }

    /// A small square at the pointer in the plane the next shape begins in, unless that is
    /// the ground or level with it.
    pub(crate) fn paint_plane_mark(
        &self,
        painter: &egui::Painter,
        pointer: Option<Pos2>,
        rect: Rect,
    ) {
        let Some(pointer) = pointer.filter(|pointer| rect.contains(*pointer)) else {
            return;
        };
        if !self.gesture.sketch.armed || self.gesture.sketch.start.is_some() {
            return;
        }
        let frame = self.plane_to_draw_in(pointer, rect);
        let level = frame.normal[2].abs() >= 1.0 - ROUNDING;
        if level && frame.x_axis[1].abs() <= ACCUMULATED_ROUNDING {
            return;
        }
        let Some(at) = self.screen_to_workplane(pointer, rect, frame) else {
            return;
        };
        let reach = MARK_POINTS / self.view_scale(rect).max(ROUNDING);
        let (x, y) = (Vec3::from(frame.x_axis), Vec3::from(frame.y_axis));
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(u, v)| self.project(at + x * (u * reach) + y * (v * reach), rect));
        painter.add(egui::Shape::closed_line(
            corners.to_vec(),
            Stroke::new(1.5_f32, self.palette().accent),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(actual: [f64; 3], expected: [f64; 3]) {
        assert!(
            length(Vec3::from(actual) - Vec3::from(expected)) < 1e-9,
            "{actual:?} instead of {expected:?}"
        );
    }

    #[test]
    fn an_upright_plane_is_level_and_right_handed_seen_from_outside() {
        let front = frame_facing(Vec3::new(0.0, -1.0, 0.0), None);
        near(front.x_axis, [1.0, 0.0, 0.0]);
        near(front.y_axis, [0.0, 0.0, 1.0]);
        let back = frame_facing(Vec3::new(0.0, 1.0, 0.0), None);
        near(back.x_axis, [-1.0, 0.0, 0.0]);
        near(back.y_axis, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_plane_turns_to_the_edges_by_less_than_half_a_right_angle() {
        let up = Vec3::new(0.0, 0.0, 1.0);
        let (sin, cos) = 30.0_f64.to_radians().sin_cos();
        for along in [
            Vec3::new(cos, sin, 0.0),
            Vec3::new(-sin, cos, 0.0),
            Vec3::new(-cos, -sin, 0.0),
        ] {
            near(frame_facing(up, Some(along)).x_axis, [cos, sin, 0.0]);
        }
    }

    #[test]
    fn only_edges_that_make_up_the_outline_turn_the_plane() {
        let up = Vec3::new(0.0, 0.0, 1.0);
        let turned = |angle: f64, length: f64| {
            let (sin, cos) = angle.to_radians().sin_cos();
            Vec3::new(cos * length, sin * length, 0.0)
        };
        // A board turned by 30 degrees.
        let board = [30.0, 120.0, 210.0, 300.0].map(|angle| turned(angle, 100.0));
        assert!(direction_of_edges(up, &board).is_some());
        // A gable: a level foot, two upright sides and two slopes.
        let gable = [
            (0.0, 80.0),
            (90.0, 30.0),
            (150.0, 46.0),
            (210.0, 46.0),
            (270.0, 30.0),
        ];
        let gable = gable.map(|(angle, length)| turned(angle, length));
        assert!(direction_of_edges(up, &gable).is_none());
        // The chords of a circle.
        let circle = (0..64).map(|step| turned(f64::from(step) * 5.625 + 1.0, 5.0));
        assert!(direction_of_edges(up, &circle.collect::<Vec<_>>()).is_none());
    }
}
