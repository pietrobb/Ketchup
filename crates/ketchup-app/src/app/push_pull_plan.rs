//! What a Push/Pull of the selected face does to the document, or the reason it cannot.

use super::profile_extrusion::local_box_face;
use crate::*;

/// Why a Push/Pull makes no preview and no edit.
#[derive(Debug)]
pub(crate) enum PushPullRefusal {
    /// More than one face is selected.
    SeveralFaces,
    /// The exact solid the face belongs to is still being evaluated.
    ExactPending,
    ZeroDistance,
    /// The part would have no thickness left.
    TooFar {
        distance_mm: f64,
    },
    /// The face is not one a Push/Pull moves.
    NotSupported,
    /// The document changed under the preview.
    Stale,
    /// The document does not take the edit.
    Edit(Rejection),
}

impl PushPullRefusal {
    pub(crate) fn rejection(self, catalog: &LocaleCatalog) -> Rejection {
        catalog.refusal(match self {
            Self::SeveralFaces => "error-push-pull-several-faces",
            Self::ExactPending => "status-exact-pending",
            Self::ZeroDistance => "digest-push-pull-invalid-distance",
            Self::TooFar { distance_mm } => {
                return catalog.refusal_with(
                    "digest-push-pull-not-possible",
                    &BTreeMap::from([("distance", format_signed_mm(distance_mm))]),
                );
            }
            Self::NotSupported => "error-push-pull-not-supported",
            Self::Stale => "error-preview-stale",
            Self::Edit(refusal) => return refusal,
        })
    }
}

type Planned = (PushPullPreviewPlan, CommandBatch, SmartPushPullProposal);

impl KetchupApp {
    /// Says why the Push/Pull does nothing; the answer of the function that asked.
    pub(crate) fn refuse_push_pull(&mut self, refusal: PushPullRefusal) -> bool {
        self.status_key = match &refusal {
            // A typed value waits for this status to pass.
            PushPullRefusal::ExactPending => "status-exact-pending",
            _ => "error-preview-stale",
        };
        match refusal {
            PushPullRefusal::Edit(refusal) => self.report_exact_refusal(&refusal),
            refusal => {
                self.digest = (refusal.rejection(&self.catalog).reason_text()).to_owned();
            }
        }
        false
    }

    /// The face to move of a part whose exact solid is not there yet, or that has none.
    fn no_exact_face(&self) -> PushPullRefusal {
        if self.exact.task.is_some() {
            PushPullRefusal::ExactPending
        } else {
            PushPullRefusal::NotSupported
        }
    }

    /// What the status line says of the Push/Pull `plan`: the size it gives the part where
    /// that is known, for an exact face only how far it goes.
    pub(crate) fn push_pull_digest(&self, plan: &PushPullPreviewPlan, committed: bool) -> String {
        let key = match (plan.changes_height(), committed) {
            _ if plan.source.topological_reference.is_some() => "digest-push-pull-face-live",
            (true, false) => "digest-push-pull-live",
            (true, true) => "digest-push-pull-committed-height",
            (false, false) => "digest-push-pull-profile-live",
            (false, true) => "digest-push-pull-committed-profile",
        };
        let extent = format_height(f64::from_bits(plan.new_extent_mm_bits).abs());
        let said = self.catalog.format(
            key,
            &BTreeMap::from([
                (
                    "distance",
                    format_signed_mm(f64::from_bits(plan.distance_mm_bits)),
                ),
                ("height", extent.clone()),
                ("extent", extent),
                ("count", plan.shared_count.to_string()),
            ]),
        );
        self.with_outline_at_the_edge(said)
    }

    /// `said`, and that all of the face moves although an outline is drawn on it.
    pub(crate) fn with_outline_at_the_edge(&self, said: String) -> String {
        if self.push_pull.reached_by_outline {
            format!("{said} {}", self.catalog.text("digest-ring-reaches-edge"))
        } else {
            said
        }
    }

    pub(crate) fn prepare_smart_push_pull_proposal(
        &self,
        batch: CommandBatch,
        principal: ProposalPrincipal,
    ) -> Result<Proposal, PushPullRefusal> {
        let context = match principal {
            ProposalPrincipal::ManualClient => ProposalContext::canonical_preview(),
            ProposalPrincipal::LocalAssistant => ProposalContext::local_assistant_model(),
            _ => return Err(PushPullRefusal::NotSupported),
        };
        self.prepare_smart_push_pull_proposal_with_context(batch, context)
            .map_err(|error| PushPullRefusal::Edit(failed("push_pull.prepare", error)))
    }

    pub(crate) fn prepare_smart_push_pull_proposal_with_context(
        &self,
        batch: CommandBatch,
        context: ProposalContext,
    ) -> Result<Proposal, ProposalPrepareError> {
        self.document.prepare_proposal_with_context(batch, context)
    }

    pub(crate) fn prepare_manual_push_pull_proposal(
        &self,
        batch: CommandBatch,
    ) -> Result<SmartPushPullProposal, PushPullRefusal> {
        match self.push_pull.smart_planning.as_ref() {
            Some(SmartPushPullPlanning::TipReplacement(parent)) => self
                .document
                .prepare_tip_replacement_proposal(
                    parent,
                    batch,
                    ProposalContext::canonical_preview(),
                )
                .map(SmartPushPullProposal::TipReplacement)
                .map_err(|error| PushPullRefusal::Edit(failed("push_pull.prepare", error))),
            _ => self
                .prepare_smart_push_pull_proposal(batch, ProposalPrincipal::ManualClient)
                .map(SmartPushPullProposal::Append),
        }
    }

    pub(crate) fn push_pull_planning_plan(&self) -> Option<PushPullPlanningPlan> {
        match self.push_pull.smart_planning.as_ref()? {
            SmartPushPullPlanning::Append => Some(PushPullPlanningPlan::Append),
            SmartPushPullPlanning::TipReplacement(parent) => {
                Some(PushPullPlanningPlan::TipReplacement {
                    document_id: parent.document_id(),
                    parent_revision: parent.parent_revision(),
                    parent_digest: parent.parent_digest().to_owned(),
                    superseded_revision: parent.superseded_revision(),
                    superseded_digest: parent.superseded_digest().to_owned(),
                })
            }
        }
    }

    pub(crate) fn push_pull_source_plan(
        &self,
        target: &SelectionId,
    ) -> Result<PushPullSourcePlan, PushPullRefusal> {
        let planning = self
            .push_pull_planning_plan()
            .ok_or(PushPullRefusal::Stale)?;
        let snapshot = self.document.current();
        let planning_snapshot = self.push_pull_planning_snapshot();
        let (topological_selection, topological_reference) =
            match self.selection.topological.as_slice() {
                [] => (None, None),
                [(_, topological)] => {
                    // Correcting an exact-face Push/Pull plans against its parent,
                    // as that Push/Pull was planned; the face is bound to the parent.
                    if let Some((source, _)) = self.corrected_push_pull_face(target) {
                        return Ok(PushPullSourcePlan {
                            source_document_id: snapshot.document_id(),
                            source_revision: snapshot.revision_id(),
                            source_digest: snapshot.canonical_digest(),
                            source_primary: self.selection.primary.clone(),
                            source_groups: self.selection.groups.clone(),
                            edit_context: self.selection.edit_context.clone(),
                            planning,
                            // The pushed face as it is selected now; the plan
                            // keeps the face it was taken from in the parent.
                            target: target.clone(),
                            ..source.clone()
                        });
                    }
                    let resolved = topological
                        .resolve_current(&snapshot, &self.exact.topology_results)
                        .map_err(|error| match self.no_exact_face() {
                            PushPullRefusal::ExactPending => PushPullRefusal::ExactPending,
                            _ => PushPullRefusal::Edit(failed("push_pull.face", error)),
                        })?;
                    if resolved.instance_path != target.instance_path
                        || resolved.reference.definition_id != target.definition_id
                        || resolved.reference.kind != TopologicalElementKind::Face
                        || self
                            .topological_push_pull_face_element(&snapshot, &resolved.reference)
                            .as_ref()
                            != Some(&target.element)
                    {
                        return Err(PushPullRefusal::Stale);
                    }
                    (Some(topological.clone()), Some(resolved.reference))
                }
                _ => return Err(PushPullRefusal::SeveralFaces),
            };
        let target_box = self.planar_source_box(target).or_else(|| {
            self.active_boxes_for_snapshot(&planning_snapshot)
                .into_iter()
                .find(|item| item.instance_path == target.instance_path)
                .or_else(|| {
                    self.topological_push_pull_box(
                        &snapshot,
                        target,
                        topological_reference.as_ref()?,
                    )
                })
        });
        let target_box = target_box.ok_or_else(|| self.no_exact_face())?;
        if target_box.definition_id != target.definition_id {
            return Err(PushPullRefusal::Stale);
        }
        Ok(PushPullSourcePlan {
            source_document_id: snapshot.document_id(),
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            planning,
            target: target.clone(),
            topological_selection,
            topological_reference,
            target_box,
        })
    }

    pub(crate) fn derive_push_pull_preview_plan(
        &self,
        source: &PushPullSourcePlan,
        principal: ProposalPrincipal,
        distance_expression: &str,
        distance_mm: f64,
    ) -> Result<Planned, PushPullRefusal> {
        if self.push_pull_source_plan(&source.target)? != *source {
            return Err(PushPullRefusal::Stale);
        }
        let too_far = || PushPullRefusal::TooFar { distance_mm };
        let planning_snapshot = self.push_pull_planning_snapshot();
        if let Some(profile) = self.drawn_profile(&planning_snapshot, &source.target) {
            return self.derive_profile_extrusion(
                source,
                &profile,
                principal,
                distance_expression,
                distance_mm,
            );
        }
        if source.topological_reference.is_some() {
            return self.derive_planar_preview(source, principal, distance_expression, distance_mm);
        }
        let current_extent_mm = face_extent(&source.target_box, Some(&source.target.element))
            .ok_or(PushPullRefusal::NotSupported)?;
        let new_extent = computed_length(current_extent_mm + distance_mm).ok_or_else(too_far)?;
        let new_extent_mm = new_extent.millimetres();
        let preview_box =
            resize_box_from_face(&source.target_box, &source.target.element, new_extent_mm)
                .ok_or_else(too_far)?;
        let batch = push_pull_batch(
            &planning_snapshot,
            &source.target,
            &source.target_box,
            source.topological_reference.as_ref(),
            PushPullAmount {
                distance_mm,
                new_extent_mm,
                source_token: new_extent.source_token().to_owned(),
            },
            &self.catalog,
        )?;
        let proposal = self.push_pull_proposal(&batch, principal)?;
        let shared_count = planning_snapshot
            .scene_query()
            .into_iter()
            .find(|candidate| candidate.instance_path == source.target.instance_path)
            .map_or(1, |candidate| candidate.shared_occurrence_count);
        Ok((
            PushPullPreviewPlan {
                source: source.clone(),
                principal,
                distance_expression: distance_expression.to_owned(),
                distance_mm_bits: distance_mm.to_bits(),
                current_extent_mm_bits: current_extent_mm.to_bits(),
                new_extent_mm_bits: new_extent_mm.to_bits(),
                commands: batch.commands().to_vec(),
                preview_box,
                shared_count,
            },
            batch,
            proposal,
        ))
    }

    pub(crate) fn prepare_box_push_pull_preview(
        &mut self,
        selection: SelectionId,
        distance_mm: f64,
        principal: ProposalPrincipal,
    ) -> bool {
        let distance_expression = self.push_pull.distance_input.clone();
        let planned = self.push_pull_source_plan(&selection).and_then(|source| {
            self.derive_push_pull_preview_plan(
                &source,
                principal,
                &distance_expression,
                distance_mm,
            )
        });
        let (plan, batch, proposal) = match planned {
            Ok(planned) => planned,
            Err(refusal) => return self.refuse_push_pull(refusal),
        };
        let digest = proposal.command_digest().to_owned();
        self.push_pull.smart_proposal = Some(proposal);
        self.tool_preview.close::<OccurrenceOperationPreview>();
        let changed = (self.tool_preview.get::<EphemeralBoxPreview>())
            .is_none_or(|preview| preview.plan != plan);
        let said = self.push_pull_digest(&plan, false);
        let preview = EphemeralBoxPreview { plan, batch };
        // Derived just now from this state, so its check need not derive it again.
        let key = self.preview_check_key(&self.document.current(), &preview);
        *self.push_pull.preview_check.borrow_mut() = Some((key, Some(digest)));
        self.tool_preview.open(preview);
        if changed {
            self.preview_changed();
        }
        self.status_key = "status-preview";
        self.digest = said;
        true
    }
}

/// How far a Push/Pull moves a face: the distance, the extent it gives a sketch or
/// extrusion, and the text the user typed for that extent.
pub(crate) struct PushPullAmount {
    pub(crate) distance_mm: f64,
    pub(crate) new_extent_mm: f64,
    pub(crate) source_token: String,
}

pub(crate) fn push_pull_batch(
    snapshot: &Snapshot,
    selection: &SelectionId,
    item: &RenderBox,
    topological_reference: Option<&TopologicalElementRef>,
    amount: PushPullAmount,
    catalog: &LocaleCatalog,
) -> Result<CommandBatch, PushPullRefusal> {
    let unsupported = || PushPullRefusal::NotSupported;
    let PushPullAmount {
        distance_mm,
        new_extent_mm,
        source_token,
    } = amount;
    let too_far = || PushPullRefusal::TooFar { distance_mm };
    let resolved = snapshot
        .resolve_instance_path(&selection.instance_path)
        .map_err(|error| PushPullRefusal::Edit(failed("push_pull.part", error)))?;
    if resolved.definition_id != selection.definition_id
        || item.definition_id != selection.definition_id
        || item.instance_path != selection.instance_path
    {
        return Err(unsupported());
    }
    if let Some(reference) = topological_reference {
        let producer = snapshot
            .feature(reference.producer_feature_id)
            .ok_or_else(unsupported)?;
        if producer.definition_id() == selection.definition_id
            && producer.kind().produces_body()
            && snapshot
                .definition(selection.definition_id)
                .ok_or_else(unsupported)?
                .feature_ids()
                .last()
                == Some(&reference.producer_feature_id)
            && reference.definition_id == selection.definition_id
            && reference.kind == TopologicalElementKind::Face
        {
            // Pulling the end cap of an extrusion lengthens the extrusion: one
            // smooth body instead of a second prism fused on with a seam.
            if let FeatureKind::Pad(PadSpec {
                direction: FeatureDirection::AlongNormal | FeatureDirection::OppositeNormal,
                extent: FeatureExtent::Blind(extent),
                operation: PadOperation::NewBody,
                ..
            }) = producer.kind()
                && reference.producer_element_id == ExactFaceRole::Top.semantic_role()
            {
                let length =
                    computed_length(extent.millimetres() + distance_mm).ok_or_else(too_far)?;
                if length.millimetres() <= 0.01 {
                    return Err(too_far());
                }
                return Ok(CommandBatch::new(vec![
                    CanonicalCommand::SetFeatureDimension {
                        id: reference.producer_feature_id,
                        dimension: length,
                    },
                ]));
            }
            let id = FeatureId(
                snapshot
                    .features()
                    .map(|feature| feature.id().0)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or_else(unsupported)?,
            );
            return Ok(CommandBatch::new(vec![CanonicalCommand::CreateFeature {
                id,
                definition_id: selection.definition_id,
                name: catalog.text("model-face-offset-feature"),
                kind: FeatureKind::FaceOffset {
                    target: reference.producer_feature_id,
                    face: FaceRef::from(reference.clone()),
                    distance: Dimension::new(distance_mm.to_string(), distance_mm).map_err(
                        |error| PushPullRefusal::Edit(failed("push_pull.distance", error)),
                    )?,
                },
            }]));
        }
    }
    let profile = snapshot
        .feature(item.profile_feature_id)
        .ok_or_else(unsupported)?;
    if profile.definition_id() != selection.definition_id {
        return Err(unsupported());
    }
    if let Some(extrusion_id) = item.extrusion_feature_id {
        let extrusion = snapshot.feature(extrusion_id).ok_or_else(unsupported)?;
        if extrusion.definition_id() != selection.definition_id
            || !matches!(
                extrusion.kind(),
                FeatureKind::Pad(PadSpec { profile: PadProfile::Feature(profile), extent: FeatureExtent::Blind(_), operation: PadOperation::NewBody, .. }) if *profile == item.profile_feature_id
            )
        {
            return Err(unsupported());
        }
    }
    let ElementId::Face { axis, side } = selection.element else {
        return Err(unsupported());
    };
    if let FeatureKind::Sketch(sketch) = profile.kind() {
        if item.extrusion_feature_id.is_some() || new_extent_mm <= 0.01 {
            return Err(unsupported());
        }
        let workplane = snapshot.feature(sketch.workplane).ok_or_else(unsupported)?;
        if workplane.definition_id() != selection.definition_id {
            return Err(unsupported());
        }
        let FeatureKind::Workplane(workplane) = workplane.kind() else {
            return Err(unsupported());
        };
        let expected_face = face_element_from_normal(Vec3::new(
            workplane.frame.normal[0],
            workplane.frame.normal[1],
            workplane.frame.normal[2],
        ));
        if selection.element != expected_face {
            return Err(unsupported());
        }
        let regions = sketch
            .solved_regions()
            .map_err(|error| PushPullRefusal::Edit(failed("push_pull.sketch", error)))?;
        let [region] = regions.as_slice() else {
            return Err(unsupported());
        };
        if !region.holes.is_empty() {
            return Err(unsupported());
        }
        let id = FeatureId(
            snapshot
                .features()
                .map(|feature| feature.id().0)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or_else(unsupported)?,
        );
        return Ok(CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id,
            definition_id: selection.definition_id,
            name: catalog.text("model-pad-feature"),
            kind: FeatureKind::Pad(PadSpec {
                profile: PadProfile::SketchRegion {
                    sketch: item.profile_feature_id,
                    region: region.id,
                },
                direction: FeatureDirection::AlongNormal,
                extent: FeatureExtent::Blind(
                    Dimension::new(source_token, new_extent_mm).map_err(|error| {
                        PushPullRefusal::Edit(failed("push_pull.distance", error))
                    })?,
                ),
                operation: PadOperation::NewBody,
            }),
        }]));
    }
    let extrusion_id = item.extrusion_feature_id.ok_or_else(unsupported)?;
    // The box's sides are named in the model, its features in the part's own axes.
    let world_axis = axis;
    let (axis, side) =
        local_box_face(resolved.world_transform, axis, side).ok_or_else(unsupported)?;
    let mut commands = Vec::new();
    // The side that moves when a dimension grows; the other one moves the part.
    let mut growing = Side::Maximum;
    match axis {
        Axis::Z => {
            let extruded_down = matches!(
                snapshot.feature(extrusion_id).ok_or_else(unsupported)?.kind(),
                FeatureKind::Pad(PadSpec { extent: FeatureExtent::Blind(height), .. })
                    if height.millimetres() < 0.0
            );
            let dimension = if extruded_down {
                growing = Side::Minimum;
                computed_length(-new_extent_mm).ok_or_else(too_far)?
            } else {
                Dimension::new(source_token, new_extent_mm)
                    .map_err(|error| PushPullRefusal::Edit(failed("push_pull.distance", error)))?
            };
            commands.push(CanonicalCommand::SetFeatureDimension {
                id: extrusion_id,
                dimension,
            });
        }
        Axis::X | Axis::Y => {
            let points_mm = profile.kind().polygon_points().ok_or_else(unsupported)?;
            let index = usize::from(matches!(axis, Axis::Y));
            let coordinate = |point: &[f64; 2]| point[index];
            let minimum = points_mm
                .iter()
                .map(coordinate)
                .min_by(f64::total_cmp)
                .ok_or_else(unsupported)?;
            let maximum = points_mm
                .iter()
                .map(coordinate)
                .max_by(f64::total_cmp)
                .ok_or_else(unsupported)?;
            let old_extent = maximum - minimum;
            let mut resized = points_mm.clone();
            for point in &mut resized {
                let normalized = (coordinate(point) - minimum) / old_extent;
                let value = minimum + normalized * new_extent_mm;
                point[index] = value;
            }
            commands.push(CanonicalCommand::SetProfilePoints {
                id: item.profile_feature_id,
                points_mm: resized,
            });
        }
    }
    if side != growing {
        if !selection.instance_path.is_root() {
            return Err(unsupported());
        }
        let occurrence = snapshot
            .occurrence(selection.instance_path.root_occurrence())
            .ok_or_else(unsupported)?;
        let ElementId::Face { side, .. } = selection.element else {
            return Err(unsupported());
        };
        let outward = if side == Side::Maximum { 1.0 } else { -1.0 };
        let old_extent = face_extent(item, Some(&selection.element)).ok_or_else(unsupported)?;
        let delta = axis_vector(world_axis, (new_extent_mm - old_extent) * outward);
        let (parent, local) = (occurrence.parent(), occurrence.transform());
        commands.push(CanonicalCommand::SetOccurrenceTransform {
            id: occurrence.id(),
            transform: translated_in_parent_space(snapshot, parent, local, delta)
                .ok_or_else(unsupported)?,
        });
    }
    Ok(CommandBatch::new(commands))
}
