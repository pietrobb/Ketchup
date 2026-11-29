//! Physical contact declarations, not kinematic constraints.
use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ContactJoint {
    pub name: String,
    pub parts: [InstancePath; 2],
    pub max_gap_mm: f64,
    /// Whether the joint's kind is one the catalogue knows to fasten its parts,
    /// so that one can carry the other. Files written before it, and kinds the
    /// catalogue does not know, carry nothing: a false "supported" is worse
    /// than a false "unsupported" (GRAV-1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fastens: bool,
}

impl Snapshot {
    pub fn contact_joints(&self) -> &[ContactJoint] {
        &self.product.contact_joints
    }
}

pub(super) fn validate(
    product: &ProductModel,
    joints: &[ContactJoint],
) -> Result<(), CanonicalError> {
    for joint in joints {
        if !joint.max_gap_mm.is_finite() || joint.max_gap_mm < 0.0 {
            return Err(CanonicalError::DimensionOutsideEnvelope);
        }
        for path in &joint.parts {
            if resolve_product_instance_path(product, path).is_none() {
                return Err(CanonicalError::ContactJointPartNotFound {
                    joint: joint.name.clone(),
                    path: path.clone(),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn set(
    product: &mut ProductModel,
    joints: &[ContactJoint],
) -> Result<(), CanonicalError> {
    validate(product, joints)?;
    product.contact_joints = joints.to_vec();
    Ok(())
}

pub(super) fn prune(product: &mut ProductModel) {
    product.contact_joints = product
        .contact_joints
        .iter()
        .filter(|joint| {
            joint
                .parts
                .iter()
                .all(|path| resolve_product_instance_path(product, path).is_some())
        })
        .cloned()
        .collect();
}

pub(super) fn dependencies(
    snapshot: &Snapshot,
    joints: &[ContactJoint],
    dependencies: &mut BTreeSet<AuthoritativeDependency>,
) {
    for joint in joints.iter().chain(snapshot.contact_joints()) {
        for path in &joint.parts {
            support::add_path_dependencies(snapshot, path, dependencies);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::stable_digest::digest_product;
    use super::*;

    /// A joint as files stored it before GRAV-1 added `fastens`.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Before {
        name: String,
        parts: [InstancePath; 2],
        max_gap_mm: f64,
    }

    /// GRAV-1: a joint that does not fasten is written, and so digested, as
    /// before; an older file reads as not fastening.
    #[test]
    fn a_joint_that_does_not_fasten_keeps_the_digest_and_file_form_it_had() {
        let parts = [OccurrenceId(1), OccurrenceId(2)].map(InstancePath::root);
        let before = Before {
            name: "shelf on side".into(),
            parts: parts.clone(),
            max_gap_mm: 0.5,
        };
        let mut joint = ContactJoint {
            name: before.name.clone(),
            parts,
            max_gap_mm: before.max_gap_mm,
            fastens: false,
        };
        assert_eq!(digest_product(&[&joint]), digest_product(&[&before]));
        let mut bytes = Vec::new();
        ciborium::into_writer(&before, &mut bytes).unwrap();
        let read: ContactJoint = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert_eq!(read, joint);
        joint.fastens = true;
        assert_ne!(digest_product(&[&joint]), digest_product(&[&before]));
    }
}
