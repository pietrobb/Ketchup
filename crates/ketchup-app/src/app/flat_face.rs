//! The plane the drawing tools, Move, Rotate and the Dimension tool work in: that of the
//! flat face under the pointer, or, when the ground is seen from its edge as in the Front
//! view, the upright one facing the view (R1223og-DR-5, DR-6, MV-3, MV-9, SN-4).
use crate::*;
use ketchup_geometry::sketch::PrincipalPlane;
use ketchup_interaction::exact_projection::SnapshotBoundTopologicalSelection;
use ketchup_model::document::Transform;
use ketchup_model::exact_face_outline::border_loops;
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
    face: HitFace,
}

impl SurfaceHit {
    /// Whether `point` is behind the face.
    pub(crate) fn hides(&self, point: Vec3) -> bool {
        dot(point - self.point, self.normal) < -DEFAULT_LINEAR_TOLERANCE_MM
    }

    /// The face hit; `None` on a mesh and where the exact body does not name it.
    pub(crate) fn exact_face(&self) -> Option<&SnapshotBoundTopologicalSelection> {
        match &self.face {
            HitFace::Exact(face) => face.as_deref(),
            HitFace::Facet => None,
        }
    }
}

/// What a hit says about the face it is on.
enum HitFace {
    /// A face of an exact body; none when the body does not name it.
    Exact(Option<Box<SnapshotBoundTopologicalSelection>>),
    /// A triangle of a mesh, or a side of a box whose exact body is not there yet.
    Facet,
}

/// The plane a shape in progress is drawn in, by its directions.
#[derive(Clone, Copy)]
pub(crate) struct ShapePlane {
    pub(crate) frame: WorkplaneFrame,
    /// It is that of a face, not the ground, the plane of the view or a pinned one.
    pub(crate) on_face: bool,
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
        // A hair off level, the world's x is not quite in the plane.
        let world = Vec3::new(1.0, 0.0, 0.0);
        world - normal * dot(world, normal)
    } else {
        cross(up, normal)
    };
    let x = x * (1.0 / length(x));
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

/// The frame through `point` of a plane with this normal, turned to the direction most of
/// `edges` run in.
pub(crate) fn frame_along(normal: Vec3, edges: &[Vec3], point: Vec3) -> WorkplaneFrame {
    WorkplaneFrame {
        origin_mm: point.to_array(),
        ..frame_facing(normal, direction_of_edges(normal, edges))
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
    let triangles = planar_push_pull::face_triangles(package, reference)
        .into_iter()
        .map(|triangle| triangle.map(Vec3::to_array))
        .collect::<Vec<_>>();
    let mut edges = Vec::new();
    for mut corners in border_loops(&triangles) {
        corners.extend(corners.first().copied());
        let corners = corners
            .into_iter()
            .map(|corner| transform_model_point(transform, Vec3::from(corner)))
            .collect::<Vec<_>>();
        edges.extend(corners.windows(2).map(|side| side[1] - side[0]));
    }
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
        let projection = self.exact_projection(&snapshot);
        let exact = projection
            .exact_surface_picks(ray)
            .into_iter()
            .find(|hit| self.section_keeps(hit.position_mm))
            .map(|hit| {
                let surface = SurfaceHit {
                    point: hit.position_mm,
                    normal: hit.outward_normal,
                    face: HitFace::Exact(hit.topological_target.map(Box::new)),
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
            // The mesh of a part with an exact body only repeats its faces, without
            // naming them.
            .find(|hit| {
                self.section_keeps(hit.position_mm)
                    && !projection.contains_occurrence(&hit.instance_path)
            })
            .map(|hit| {
                let surface = SurfaceHit {
                    point: hit.position_mm,
                    normal: hit.outward_normal,
                    face: HitFace::Facet,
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
                face: HitFace::Facet,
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

    /// The plane of a flat face, `None` on a curved one.
    pub(crate) fn plane_of_face(&self, hit: &SurfaceHit) -> Option<WorkplaneFrame> {
        let normal = self.flat_face_of(hit)?.normal;
        Some(frame_through(frame_facing(normal, None), hit.point))
    }

    pub(crate) fn flat_face_of(&self, hit: &SurfaceHit) -> Option<FlatFace> {
        let selection = match &hit.face {
            HitFace::Exact(selection) => selection.as_deref()?,
            HitFace::Facet => {
                return Some(FlatFace {
                    normal: hit.normal,
                    along: None,
                });
            }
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
                // A part may show several bodies; the face is one of theirs.
                let projection = self.exact_projection(&snapshot);
                let bodies = projection.render_packages(part.definition_id).iter();
                let package = bodies.into_iter().find(|package| {
                    let references = package.topological_references();
                    references.contains(&target.reference)
                })?;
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

    /// The axis of the Rotate guide before a turn begins. A typed angle corrects the last
    /// turn about its own axis, whatever the view is now.
    pub(crate) fn shown_turning_axis(&self) -> Axis {
        self.transform_tool
            .correction
            .as_ref()
            .filter(|session| self.correction_session_is_current(session))
            .and_then(|session| match &session.operation {
                CorrectionOperation::Rotate(last) => Some(last.axis),
                _ => None,
            })
            .unwrap_or_else(|| self.turning_axis())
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

    /// The plane drawn in beside every part: the one facing the view, or the ground.
    pub(crate) fn plane_beside_parts(&self) -> WorkplaneFrame {
        self.plane_facing_view()
            .unwrap_or_else(|| WorkplaneFrame::principal(PrincipalPlane::Xy))
    }

    /// Whether shapes take their plane from what is pointed at: not in a drawing, nor with
    /// a plane pinned, which a line has none of, as the arrow keys lock its direction.
    pub(crate) fn plane_is_automatic(&self) -> bool {
        self.underlay_draw_target().is_none()
            && (!self.uses_drawing_plane() || self.pinned_drawing_plane().is_none())
    }

    /// The plane a shape begun under the pointer is drawn in: the one pinned with an arrow
    /// key, that of the face there, the one facing the view, or the ground.
    pub(crate) fn plane_to_draw_in(&self, pointer: Pos2, rect: Rect) -> ShapePlane {
        if !self.plane_is_automatic() {
            let pinned = self.pinned_drawing_plane();
            let pinned = pinned.filter(|_| self.underlay_draw_target().is_none());
            return ShapePlane {
                frame: WorkplaneFrame::principal(pinned.unwrap_or(PrincipalPlane::Xy)),
                on_face: false,
            };
        }
        let face = self.face_frame_at_screen(pointer, rect);
        ShapePlane {
            on_face: face.is_some(),
            frame: face.map_or_else(|| self.plane_beside_parts(), |(frame, _)| frame),
        }
    }

    /// The automatic plane of a shape begun at `start` as things are now: that of the face
    /// pointed at when the point is on it, else the one beside the parts.
    pub(crate) fn automatic_plane_through(&self, start: Vec3) -> Option<ShapePlane> {
        if !self.plane_is_automatic() {
            return None;
        }
        let face = self
            .hover
            .pointer
            .zip(self.camera.viewport_rect)
            .and_then(|(pointer, rect)| self.face_frame_at_screen(pointer, rect))
            .map(|(frame, _)| frame)
            .filter(|frame| drawing_plane::point_in_frame(start, *frame));
        Some(ShapePlane {
            on_face: face.is_some(),
            frame: face.unwrap_or_else(|| self.plane_beside_parts()),
        })
    }

    /// Whether the shape being drawn still takes its plane from what is pointed at: it has
    /// one point.
    fn plane_still_free(&self) -> bool {
        let sketch = &self.gesture.sketch;
        self.draws_shape()
            && sketch.start.is_some()
            && sketch.end.is_none()
            && sketch.chain_points.len() <= 1
            && self.plane_is_automatic()
    }

    /// A first point on an edge or a corner is on several faces, and on the ground or level
    /// with it: the shape goes where the pointer then moves, onto the face there when the
    /// point lies on it, else beside the part. Along the edge of the plane it is in, and
    /// over a corner of it, it stays in that one.
    pub(crate) fn follow_face_plane(&mut self, pointer: Pos2, rect: Rect) {
        let Some(start) = self
            .gesture
            .sketch
            .start
            .filter(|_| self.plane_still_free())
        else {
            return;
        };
        let now = self.drawing_frame(Some(start));
        let normal = Vec3::from(now.normal);
        let on_face = self.gesture.sketch.plane.is_some_and(|plane| plane.on_face);
        let next = if let Some((frame, at)) = self.face_frame_at_screen(pointer, rect) {
            let on_plane = at - normal * dot(at - start, normal);
            let away = self
                .project(at, rect)
                .distance(self.project(on_plane, rect));
            let level = dot(normal, Vec3::from(frame.normal)).abs() >= 1.0 - APPROXIMATION;
            let other = away > drawing_plane::DRAWING_SNAP_PIXELS || (level && !on_face);
            (other && drawing_plane::point_in_frame(start, frame)).then_some(ShapePlane {
                frame,
                on_face: true,
            })
        } else {
            let leaves = on_face
                && self.gesture.sketch.start_on_edge
                && self.face_hit_at_screen(pointer, rect).is_none()
                && self
                    .scene_snap_at_screen(
                        pointer,
                        rect,
                        drawing_plane::DRAWING_SNAP_PIXELS,
                        Some(now),
                    )
                    .is_none();
            leaves.then(|| ShapePlane {
                frame: self.plane_beside_parts(),
                on_face: false,
            })
        };
        if next.is_some() {
            self.gesture.sketch.plane = next;
        }
    }

    /// Takes the plane and the kind of point a shape begins with under the pointer.
    pub(crate) fn begin_shape_plane(&mut self, pointer: Pos2, rect: Rect) {
        self.gesture.sketch.plane = Some(self.plane_to_draw_in(pointer, rect));
        self.gesture.sketch.start_on_edge = self
            .scene_snap_at_screen(pointer, rect, drawing_plane::DRAWING_SNAP_PIXELS, None)
            .is_some();
    }

    /// [`Self::datum_snap_at_screen`] without the origin and the parts of the axes hidden
    /// behind the face pointed at, which would take the shape off it. A pinned plane is
    /// often meant to go through them, so there they count.
    pub(crate) fn seen_datum_snap_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        frame: Option<WorkplaneFrame>,
    ) -> Option<(Vec3, Option<Axis>)> {
        let (point, axis) = self.datum_snap_at_screen(pointer, rect, frame)?;
        (!self.hidden_from_drawing(point, pointer, rect)).then_some((point, axis))
    }

    /// Whether `point` of an axis is behind the face pointed at and the plane drawn in is
    /// not pinned.
    pub(crate) fn hidden_from_drawing(&self, point: Vec3, pointer: Pos2, rect: Rect) -> bool {
        self.plane_is_automatic()
            && (self.face_hit_at_screen(pointer, rect)).is_some_and(|hit| hit.hides(point))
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
        if !self.draws_shape() || self.gesture.sketch.start.is_some() {
            return;
        }
        let frame = self.plane_to_draw_in(pointer, rect).frame;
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

    /// Its frame was skewed by as much as the face was off level, so the shape's placement
    /// counted as sheared.
    #[test]
    fn a_plane_a_hair_off_level_is_square() {
        for tilt in [1e-9, 1e-8, 1e-7, 1e-6, 1e-5, 4e-5, 1e-4, 1e-3_f64] {
            for normal in [
                Vec3::new(tilt.sin(), 0.0, tilt.cos()),
                Vec3::new(0.0, tilt.sin(), tilt.cos()),
            ] {
                let frame = frame_facing(normal, None);
                let axes = [frame.x_axis, frame.y_axis, frame.normal].map(Vec3::from);
                for (index, axis) in axes.into_iter().enumerate() {
                    assert!((length(axis) - 1.0).abs() < 1e-12, "{tilt}");
                    assert!(dot(axis, axes[(index + 1) % 3]).abs() < 1e-12, "{tilt}");
                }
            }
        }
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
