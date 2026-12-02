//! Gravity support through the program's joints of a fastening kind.
use crate::collision::ExactGravityContacts;
use ketchup_model::document::InstancePath;
use ketchup_model::exact_validation::GravitySupportInput;

/// `input` with the exact contacts bound and, as its rigid connections,
/// `rigid` plus every program joint of a fastening kind the exact pass
/// measured as joined. A joint carries support only between two of the
/// input's parts.
pub(crate) fn bind(
    contacts: &ExactGravityContacts,
    input: GravitySupportInput,
    rigid: Vec<(InstancePath, InstancePath)>,
) -> GravitySupportInput {
    let is_part = |path: &InstancePath| {
        input
            .participants()
            .iter()
            .any(|participant| participant.body.instance_path() == path)
    };
    let joints = contacts
        .joined()
        .iter()
        .filter(|[first, second]| is_part(first) && is_part(second))
        .map(|[first, second]| (first.clone(), second.clone()))
        .collect::<Vec<_>>();
    contacts
        .bind(input)
        .with_rigid_connections(rigid.into_iter().chain(joints))
}
