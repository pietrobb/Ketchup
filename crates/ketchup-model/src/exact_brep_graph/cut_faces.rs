//! Which cut of a body made one of its faces, read from the graph the body is built by. The names
//! of the faces do not tell: after a cut every face of the body is of the last one.
use super::bounds::{planar_geometry_contains, planar_geometry_distance};
use super::{
    ExactBRepBooleanOperation, ExactBRepGraph, ExactBRepLinearInterval, ExactBRepNodeId,
    ExactBRepOperation, ExactBRepPlanarGeometry, ExactBRepProfile, ExactBRepProfileId,
};
use crate::document::{FeatureId, Transform};
use ketchup_geometry::linalg::{dot, sub};

/// A cut that made a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutOfFace {
    /// The feature that cuts.
    pub feature_id: FeatureId,
    /// Of a round cut, in the measure it was made in.
    pub diameter_mm: Option<f64>,
    /// `None` through the whole body.
    pub depth_mm: Option<f64>,
    /// Whether the body was stretched afterwards, so that these are not its sizes now.
    pub stretched: bool,
}

/// `corners` before the body was placed by `matrix_bits`.
fn placed_back(corners: &[[f64; 3]], matrix_bits: &[u64; 16]) -> Option<Vec<[f64; 3]>> {
    let matrix = Transform::from_matrix(matrix_bits.map(f64::from_bits)).ok()?;
    let back = matrix.inverse()?;
    Some((corners.iter().map(|corner| back.transform_point(*corner))).collect())
}

impl ExactBRepGraph {
    /// The latest cut with a wall or a floor the whole face with these `corners` lies on, in the
    /// coordinates of the definition; `None` for a face of the body itself.
    #[must_use]
    pub fn cut_of_face(&self, corners: &[[f64; 3]], tolerance_mm: f64) -> Option<CutOfFace> {
        let last = self.nodes.last()?.id;
        (!corners.is_empty()).then(|| self.cut_within(last, corners.to_vec(), tolerance_mm))?
    }

    fn cut_within(
        &self,
        mut at: ExactBRepNodeId,
        mut corners: Vec<[f64; 3]>,
        tolerance_mm: f64,
    ) -> Option<CutOfFace> {
        let mut stretched = false;
        loop {
            let node = self.nodes.get(at.index())?;
            let cut = |diameter_mm, depth_mm| CutOfFace {
                feature_id: FeatureId(node.source_feature_id),
                diameter_mm,
                depth_mm,
                stretched,
            };
            match &node.operation {
                ExactBRepOperation::ProfileCut {
                    profile,
                    depth_bits,
                    interval,
                    ..
                } if self.swept(
                    *profile,
                    *interval,
                    depth_bits.is_some(),
                    &corners,
                    tolerance_mm,
                ) =>
                {
                    let diameter = match self.profile(*profile)?.geometry {
                        ExactBRepPlanarGeometry::Circle { radius_bits, .. } => {
                            Some(f64::from_bits(radius_bits) * 2.0)
                        }
                        _ => None,
                    };
                    return Some(cut(diameter, depth_bits.map(f64::from_bits)));
                }
                ExactBRepOperation::Boolean {
                    operation, tool, ..
                } => {
                    let found = if *operation == ExactBRepBooleanOperation::Cut {
                        (self.is_on_sweep(*tool, &corners, tolerance_mm)).then(|| cut(None, None))
                    } else {
                        self.cut_within(*tool, corners.clone(), tolerance_mm)
                    };
                    if let Some(found) = found {
                        return Some(CutOfFace {
                            stretched: stretched || found.stretched,
                            ..found
                        });
                    }
                }
                ExactBRepOperation::RigidTransform { matrix_bits, .. } => {
                    corners = placed_back(&corners, matrix_bits)?;
                }
                ExactBRepOperation::Scale { matrix_bits, .. } => {
                    corners = placed_back(&corners, matrix_bits)?;
                    stretched = true;
                }
                _ => {}
            }
            // The body it changes comes first.
            at = *node.operation.dependencies().first()?;
        }
    }

    /// Whether the face lies on a side or an end of the extruded body `at`, or of one it is made
    /// of.
    fn is_on_sweep(&self, at: ExactBRepNodeId, corners: &[[f64; 3]], tolerance_mm: f64) -> bool {
        let Some(node) = self.nodes.get(at.index()) else {
            return false;
        };
        match &node.operation {
            ExactBRepOperation::Extrude {
                profile, interval, ..
            } => self.swept(*profile, *interval, true, corners, tolerance_mm),
            ExactBRepOperation::ProfileCut {
                target,
                profile,
                depth_bits,
                interval,
                ..
            } => {
                let blind = depth_bits.is_some();
                self.swept(*profile, *interval, blind, corners, tolerance_mm)
                    || self.is_on_sweep(*target, corners, tolerance_mm)
            }
            ExactBRepOperation::Boolean { target, tool, .. } => [target, tool]
                .into_iter()
                .any(|body| self.is_on_sweep(*body, corners, tolerance_mm)),
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } => placed_back(corners, matrix_bits)
                .is_some_and(|corners| self.is_on_sweep(*target, &corners, tolerance_mm)),
            _ => false,
        }
    }

    fn profile(&self, id: ExactBRepProfileId) -> Option<&ExactBRepProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Whether the face lies on the wall `profile` sweeps along `interval` or, when it is
    /// `blind`, on an end of it.
    fn swept(
        &self,
        profile: ExactBRepProfileId,
        interval: ExactBRepLinearInterval,
        blind: bool,
        corners: &[[f64; 3]],
        tolerance_mm: f64,
    ) -> bool {
        let Some(profile) = self.profile(profile) else {
            return false;
        };
        let [origin, x_axis, y_axis, _] = profile.frame().to_vectors();
        let (start, end) = (interval.start_mm(), interval.end_mm());
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut on_outline, mut inside) = (true, true);
        for corner in corners {
            let relative = sub(*corner, origin);
            let along = dot(relative, interval.direction());
            (low, high) = (low.min(along), high.max(along));
            let local = [dot(relative, x_axis), dot(relative, y_axis)];
            let near = planar_geometry_distance(&profile.geometry, local)
                .is_some_and(|distance| distance <= tolerance_mm);
            on_outline &= near;
            inside &= near || planar_geometry_contains(&profile.geometry, local);
        }
        let within = !blind || (low >= start - tolerance_mm && high <= end + tolerance_mm);
        let is_level = high - low <= tolerance_mm;
        let at_an_end = blind
            && is_level
            && [start, end]
                .iter()
                .any(|at| (low - at).abs() <= tolerance_mm);
        (within && on_outline && !is_level) || (at_an_end && inside)
    }
}
