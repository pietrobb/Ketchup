//! A feature of one definition written for a copy of it, in another definition or under
//! other ids.
use super::*;

impl FeatureKind {
    /// This feature as feature `id` of `definition`, where `mapping` names what the
    /// features it is built from are called there.
    ///
    /// # Errors
    /// `mapping` leaves one of them out.
    pub fn for_copy(
        &self,
        definition: DefinitionId,
        id: FeatureId,
        mapping: &BTreeMap<FeatureId, FeatureId>,
    ) -> Result<Self, CanonicalError> {
        remapped_kind(self, definition, id, mapping)
    }
}

pub(super) fn remapped_kind(
    kind: &FeatureKind,
    new_definition_id: DefinitionId,
    new_id: FeatureId,
    mapping: &BTreeMap<FeatureId, FeatureId>,
) -> Result<FeatureKind, CanonicalError> {
    Ok(match kind {
        FeatureKind::Workplane(spec) => {
            let mut cloned = spec.clone();
            match &mut cloned.support {
                WorkplaneSupport::Free | WorkplaneSupport::Principal(_) => {}
                WorkplaneSupport::Offset { base, .. }
                | WorkplaneSupport::ConstructionPlane { feature: base } => {
                    *base = *mapping.get(base).ok_or(CanonicalError::InvalidFeatureMap)?;
                }
                WorkplaneSupport::PlanarFace { reference, .. } => {
                    **reference =
                        remap_body_subshape_reference(reference, new_definition_id, mapping)?;
                }
            }
            FeatureKind::Workplane(cloned)
        }
        FeatureKind::Sketch(spec) => {
            let mut cloned = spec.clone();
            cloned.workplane = remapped(mapping, &spec.workplane)?;
            FeatureKind::Sketch(cloned)
        }
        kind @ (FeatureKind::Profile { .. }
        | FeatureKind::SpatialPath { .. }
        | FeatureKind::ConstructionPoint { .. }
        | FeatureKind::ConstructionAxis { .. }
        | FeatureKind::ConstructionPlane { .. }) => kind.clone(),
        FeatureKind::Pad(spec) => {
            let mut cloned = spec.with_features(|id| {
                mapping
                    .get(&id)
                    .copied()
                    .ok_or(CanonicalError::InvalidFeatureMap)
            })?;
            if let PadOperation::Cut {
                start: CutStart::Support(support),
                ..
            } = &mut cloned.operation
            {
                **support = remap_body_subshape_reference(support, new_definition_id, mapping)?;
            }
            remap_feature_extent(&mut cloned.extent, new_definition_id, mapping)?;
            FeatureKind::Pad(cloned)
        }
        FeatureKind::Revolve {
            profile,
            axis_start_mm,
            axis_end_mm,
            angle_degrees,
        } => FeatureKind::Revolve {
            profile: remapped(mapping, profile)?,
            axis_start_mm: *axis_start_mm,
            axis_end_mm: *axis_end_mm,
            angle_degrees: *angle_degrees,
        },
        FeatureKind::Shell {
            target,
            removed_faces,
            thickness,
            direction,
        } => FeatureKind::Shell {
            target: remapped(mapping, target)?,
            removed_faces: remap_face_refs(removed_faces, new_definition_id, mapping)?,
            thickness: thickness.clone(),
            direction: *direction,
        },
        FeatureKind::EdgeFinish {
            target,
            edges,
            kind,
            amount,
            fillet_radius_stations,
            chamfer_mode,
            chamfer_edge_sides,
        } => FeatureKind::EdgeFinish {
            target: remapped(mapping, target)?,
            edges: edges
                .iter()
                .map(|edge| remap_edge_ref(edge, new_definition_id, mapping))
                .collect::<Result<Vec<_>, _>>()?,
            kind: *kind,
            amount: amount.clone(),
            fillet_radius_stations: fillet_radius_stations.clone(),
            chamfer_mode: chamfer_mode.clone(),
            chamfer_edge_sides: remap_chamfer_edge_sides(
                chamfer_edge_sides,
                new_definition_id,
                mapping,
            )?,
        },
        FeatureKind::FaceOffset {
            target,
            face,
            distance,
        } => FeatureKind::FaceOffset {
            target: remapped(mapping, target)?,
            face: remap_face_ref(face, new_definition_id, mapping)?,
            distance: distance.clone(),
        },
        FeatureKind::Draft(spec) => FeatureKind::Draft(DraftSpec {
            target: remapped(mapping, &spec.target)?,
            faces: remap_face_refs(&spec.faces, new_definition_id, mapping)?,
            neutral: remap_face_ref(&spec.neutral, new_definition_id, mapping)?,
            angle_degrees: spec.angle_degrees,
        }),
        FeatureKind::Boolean {
            operation,
            target,
            tool,
        } => FeatureKind::Boolean {
            operation: *operation,
            target: remapped(mapping, target)?,
            tool: *mapping.get(tool).ok_or(CanonicalError::InvalidFeatureMap)?,
        },
        FeatureKind::PlanarOffset { profile, distance } => FeatureKind::PlanarOffset {
            profile: remapped(mapping, profile)?,
            distance: distance.clone(),
        },
        FeatureKind::Sweep { profile, path, up } => FeatureKind::Sweep {
            profile: remapped(mapping, profile)?,
            path: *mapping.get(path).ok_or(CanonicalError::InvalidFeatureMap)?,
            up: *up,
        },
        FeatureKind::WeldmentMember(spec) => FeatureKind::WeldmentMember(WeldmentMemberSpec {
            profile: remapped(mapping, &spec.profile)?,
            path: remapped(mapping, &spec.path)?,
            orientation_degrees: spec.orientation_degrees,
        }),
        FeatureKind::WeldmentJoint(spec) => FeatureKind::WeldmentJoint(WeldmentJointSpec {
            first_member: remapped(mapping, &spec.first_member)?,
            second_member: remapped(mapping, &spec.second_member)?,
            policy: spec.policy,
            primary: spec.primary,
        }),
        surface @ (FeatureKind::SurfaceBody(_)
        | FeatureKind::SurfaceTrim { .. }
        | FeatureKind::SurfaceExtend { .. }
        | FeatureKind::SurfaceThicken { .. }
        | FeatureKind::SurfaceKnit { .. }) => remapped_surface(surface, mapping)?,
        loft @ FeatureKind::Loft { .. } => remap_loft(loft, mapping)?,
        FeatureKind::SheetMetal(spec) => FeatureKind::SheetMetal(spec.clone()),
        FeatureKind::ImportedExactBody(spec) => FeatureKind::ImportedExactBody(spec.clone()),
        kind @ (FeatureKind::RigidTransform { target, .. } | FeatureKind::Scale { target, .. }) => {
            retargeted(kind, remapped(mapping, target)?)
        }
        FeatureKind::MeshBody(spec) => {
            let mut spec = spec.clone();
            if let MeshAuthority::ExactConversion(conversion) = &mut spec.authority {
                conversion.destination_definition_id = new_definition_id;
                conversion.destination_feature_id = new_id;
            }
            FeatureKind::MeshBody(spec)
        }
    })
}

/// A surface feature through `mapping`; any other as it is.
fn remapped_surface(
    kind: &FeatureKind,
    mapping: &BTreeMap<FeatureId, FeatureId>,
) -> Result<FeatureKind, CanonicalError> {
    Ok(match kind {
        FeatureKind::SurfaceBody(spec) => {
            FeatureKind::SurfaceBody(remap_surface_body(spec, mapping)?)
        }
        FeatureKind::SurfaceTrim { target, cutter } => FeatureKind::SurfaceTrim {
            target: remapped(mapping, target)?,
            cutter: remapped(mapping, cutter)?,
        },
        FeatureKind::SurfaceExtend { target, distance } => FeatureKind::SurfaceExtend {
            target: remapped(mapping, target)?,
            distance: distance.clone(),
        },
        FeatureKind::SurfaceThicken {
            target,
            thickness,
            direction,
        } => FeatureKind::SurfaceThicken {
            target: remapped(mapping, target)?,
            thickness: thickness.clone(),
            direction: *direction,
        },
        FeatureKind::SurfaceKnit {
            surfaces,
            tolerance,
            make_solid,
        } => FeatureKind::SurfaceKnit {
            surfaces: surfaces
                .iter()
                .map(|surface| {
                    mapping
                        .get(surface)
                        .copied()
                        .ok_or(CanonicalError::InvalidFeatureMap)
                })
                .collect::<Result<_, _>>()?,
            tolerance: tolerance.clone(),
            make_solid: *make_solid,
        },
        other => other.clone(),
    })
}
