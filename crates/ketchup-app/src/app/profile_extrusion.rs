//! Push/Pull of a drawn profile that is no solid yet. The profile lies in a
//! plane of its own, which may stand upright, so the distance is measured from
//! that plane along its normal; the sides of its box in the model say nothing
//! about it (review R1223og-PP-5).
use crate::*;

/// A drawn profile before its first extrusion, placed in the model.
pub(crate) struct DrawnProfile {
    feature_id: FeatureId,
    world: Transform,
    /// The unit normal of the profile's plane in the model.
    pub(crate) normal: Vec3,
    /// A point of the profile's plane, the middle of the profile's bounds.
    pub(crate) middle: Vec3,
    /// Millimetres in the model per millimetre of the definition along the normal.
    scale: f64,
    bounds: [[f64; 2]; 2],
}

/// The unit direction in the model of the definition's direction `local`, and
/// its length there.
pub(crate) fn placed_direction(world: Transform, local: [f64; 3]) -> Option<(Vec3, f64)> {
    let direction = Vec3::from(world.transform_vector(local));
    let scale = length(direction);
    (scale > ROUNDING).then(|| (direction * (1.0 / scale), scale))
}

/// Where the part at `path` stands in the model.
fn placement(snapshot: &Snapshot, path: &InstancePath) -> Option<Transform> {
    snapshot
        .scene_query()
        .into_iter()
        .find(|occurrence| occurrence.instance_path == *path)
        .map(|occurrence| occurrence.transform)
}

/// The side of a definition's own box that looks where the model's `axis` and
/// `side` do; `None` when the part is turned so that no side does.
pub(crate) fn local_box_face(world: Transform, axis: Axis, side: Side) -> Option<(Axis, Side)> {
    let outward = axis_vector(axis, if side == Side::Maximum { 1.0 } else { -1.0 });
    [Axis::X, Axis::Y, Axis::Z].into_iter().find_map(|local| {
        let (direction, _) = placed_direction(world, axis_vector(local, 1.0).into())?;
        let cosine = dot(direction, outward);
        (cosine.abs() >= 1.0 - ROUNDING).then_some((
            local,
            if cosine > 0.0 {
                Side::Maximum
            } else {
                Side::Minimum
            },
        ))
    })
}

impl PushPullPreviewPlan {
    /// Whether this makes the first solid of a drawn outline.
    pub(crate) fn extrudes_profile(&self) -> bool {
        self.source.topological_reference.is_none()
            && self.source.target_box.extrusion_feature_id.is_none()
    }

    /// Whether the status line speaks of a height, not of a profile's edge.
    pub(crate) fn changes_height(&self) -> bool {
        self.extrudes_profile()
            || matches!(
                self.source.target.element,
                ElementId::Face { axis: Axis::Z, .. }
            )
    }
}

impl KetchupApp {
    /// The drawn profile `target` names in `snapshot`; `None` once it is a solid.
    pub(crate) fn drawn_profile(
        &self,
        snapshot: &Snapshot,
        target: &SelectionId,
    ) -> Option<DrawnProfile> {
        let [feature_id] = snapshot.definition(target.definition_id)?.feature_ids() else {
            return None;
        };
        let FeatureKind::Profile { segments, .. } = snapshot.feature(*feature_id)?.kind() else {
            return None;
        };
        let bounds = segments.iter().map(ProfileSegment::bounds_mm).reduce(
            |[low, high], [next_low, next_high]| {
                [
                    [0, 1].map(|axis| low[axis].min(next_low[axis])),
                    [0, 1].map(|axis| high[axis].max(next_high[axis])),
                ]
            },
        )?;
        let world = placement(snapshot, &target.instance_path)?;
        let (normal, scale) = placed_direction(world, [0.0, 0.0, 1.0])?;
        let [x, y] = [0, 1].map(|axis| (bounds[0][axis] + bounds[1][axis]) * 0.5);
        Some(DrawnProfile {
            feature_id: *feature_id,
            world,
            normal,
            middle: transform_model_point(world, Vec3::new(x, y, 0.0)),
            scale,
            bounds,
        })
    }

    /// The proposal of a Push/Pull `batch` made for `principal`.
    pub(crate) fn push_pull_proposal(
        &self,
        batch: &CommandBatch,
        principal: ProposalPrincipal,
    ) -> Result<SmartPushPullProposal, PushPullRefusal> {
        if principal == ProposalPrincipal::ManualClient {
            self.prepare_manual_push_pull_proposal(batch.clone())
        } else {
            self.prepare_smart_push_pull_proposal(batch.clone(), principal)
                .map(SmartPushPullProposal::Append)
        }
    }

    /// Extrudes `profile` by `distance_mm` along its normal, a negative one to
    /// its other side.
    pub(crate) fn derive_profile_extrusion(
        &self,
        source: &PushPullSourcePlan,
        profile: &DrawnProfile,
        principal: ProposalPrincipal,
        distance_expression: &str,
        distance_mm: f64,
    ) -> Result<(PushPullPreviewPlan, CommandBatch, SmartPushPullProposal), PushPullRefusal> {
        if distance_mm.abs() < limits::MIN_LENGTH_MM {
            return Err(PushPullRefusal::ZeroDistance);
        }
        let snapshot = self.push_pull_planning_snapshot();
        let height = computed_length(distance_mm / profile.scale)
            .ok_or(PushPullRefusal::TooFar { distance_mm })?;
        let height_mm = height.millimetres();
        let last = snapshot.features().map(|feature| feature.id().0).max();
        let id = FeatureId(last.unwrap_or(0).saturating_add(1));
        let batch = CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id,
            definition_id: source.target.definition_id,
            name: self.catalog.text("model-default-extrusion"),
            kind: FeatureKind::extrusion(profile.feature_id, height),
        }]);
        let proposal = self.push_pull_proposal(&batch, principal)?;
        let [low, high] = profile.bounds;
        let base = Vec3::new(low[0], low[1], height_mm.min(0.0));
        let [minimum, maximum] = bounds_of(
            box_corners(high[0] - low[0], high[1] - low[1], height_mm.abs())
                .into_iter()
                .map(|corner| transform_model_point(profile.world, base + corner)),
        )
        .ok_or(PushPullRefusal::NotSupported)?;
        let shared_count = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.definition_id == source.target.definition_id)
            .count();
        Ok((
            PushPullPreviewPlan {
                source: source.clone(),
                principal,
                distance_expression: distance_expression.to_owned(),
                distance_mm_bits: distance_mm.to_bits(),
                current_extent_mm_bits: 0.0_f64.to_bits(),
                new_extent_mm_bits: distance_mm.to_bits(),
                commands: batch.commands().to_vec(),
                preview_box: RenderBox {
                    origin_mm: minimum,
                    size_mm: maximum - minimum,
                    ..source.target_box.clone()
                },
                shared_count,
            },
            batch,
            proposal,
        ))
    }

    /// Selects the face a drawn outline was just pulled to, so the next
    /// Push/Pull moves that face of the new solid.
    pub(crate) fn select_pulled_face(&mut self, plan: &PushPullPreviewPlan) {
        if !plan.extrudes_profile() {
            return;
        }
        let snapshot = self.document.current();
        let drawn = snapshot
            .feature(plan.source.target_box.profile_feature_id)
            .is_some_and(|feature| matches!(feature.kind(), FeatureKind::Profile { .. }));
        let normal = placement(&snapshot, &plan.source.target.instance_path)
            .filter(|_| drawn)
            .and_then(|world| placed_direction(world, [0.0, 0.0, 1.0]));
        if let Some((normal, _)) = normal {
            let outward = normal * f64::from_bits(plan.distance_mm_bits).signum();
            self.selection.select_exact(
                SelectionId {
                    element: face_element_from_normal(outward),
                    ..plan.source.target.clone()
                },
                false,
            );
        }
    }

    /// Where a point moving along `normal` from `position` goes on screen and
    /// how many points a millimetre is; straight up for a normal seen end on.
    pub(crate) fn direction_on_screen(
        &self,
        position: Vec3,
        normal: Vec3,
        rect: Rect,
    ) -> (Vec2, f32) {
        let projected = self.project(position + normal, rect) - self.project(position, rect);
        let pixels_per_mm = projected.length();
        if pixels_per_mm > SCREEN_ROUNDING_PX {
            return (projected / pixels_per_mm, pixels_per_mm);
        }
        let fallback = self.camera.zoom * rect.width().min(rect.height()) / 420.0;
        (Vec2::new(0.0, -1.0), fallback.max(SCREEN_ROUNDING_PX))
    }
}
