//! The fabrication role of each occurrence: the BOM item it is, the role name
//! no fabrication knows, or the made item a production scope implies; and its
//! material name, the user's own text, which every writer escapes for its own
//! syntax.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BomOccurrenceMetadata {
    pub(super) item_kind: GeneralBomItemKind,
    pub(super) material_key: String,
}

/// The fabrication role of an occurrence that has one: the BOM item it is, or
/// the role name no fabrication knows.
pub(super) enum BomRole {
    Item(BomOccurrenceMetadata),
    Unknown(String),
}

/// The role of every occurrence that has one. An occurrence in `implied` with
/// no role of its own is a made item: the program's `production(tags=…)`
/// already says it is made, so the operator does not mark it a second time
/// (operator kitchen 2026-11-28). Without the role dimension no other part has
/// a role, and the first made part is named with how to give it one.
pub(super) fn bom_occurrence_metadata(
    snapshot: &Snapshot,
    implied: &BTreeSet<OccurrenceId>,
) -> Result<BTreeMap<OccurrenceId, BomRole>, GeneralFabricationError> {
    let role_dimension = snapshot.classification_dimension_named(FABRICATION_ROLE_DIMENSION_V1)?;
    let material_dimension = snapshot.classification_dimension_named(MATERIAL_DIMENSION_V1)?;

    let mut metadata = BTreeMap::new();
    for occurrence in snapshot.occurrences() {
        let role = role_dimension.and_then(|dimension| {
            snapshot
                .occurrence_classification(occurrence.id(), dimension.id())
                .map(|category_id| (dimension, category_id))
        });
        let item_kind = match role {
            Some((dimension, category_id)) => {
                let Some(role_category) = dimension.category(category_id) else {
                    return Err(GeneralFabricationError::InvalidBomMetadata);
                };
                match role_category.name() {
                    TIMBER_MEMBER_ROLE_V1 => GeneralBomItemKind::Timber,
                    MANUFACTURED_ITEM_ROLE_V1 => GeneralBomItemKind::Manufactured,
                    PURCHASED_ITEM_ROLE_V1 => GeneralBomItemKind::Purchased,
                    SITE_BUILT_ITEM_ROLE_V1 => GeneralBomItemKind::SiteBuilt,
                    unknown => {
                        metadata.insert(occurrence.id(), BomRole::Unknown(unknown.to_owned()));
                        continue;
                    }
                }
            }
            None if implied.contains(&occurrence.id()) => GeneralBomItemKind::Manufactured,
            None => continue,
        };
        let classified = material_dimension
            .and_then(|material_dimension| {
                snapshot
                    .occurrence_classification(occurrence.id(), material_dimension.id())
                    .map(|category_id| {
                        material_dimension
                            .category(category_id)
                            .map(|category| category.name().to_owned())
                            .ok_or(GeneralFabricationError::InvalidBomMetadata)
                    })
            })
            .transpose()?;
        let material_key = classified.unwrap_or_else(|| {
            if item_kind == GeneralBomItemKind::Timber {
                TIMBER_MATERIAL_V1.to_owned()
            } else {
                UNSPECIFIED_MATERIAL_V1.to_owned()
            }
        });
        if material_key.is_empty() || material_key.chars().any(char::is_control) {
            let part = if occurrence.name().is_empty() {
                snapshot
                    .definition(occurrence.definition_id())
                    .map_or("", |definition| definition.name())
            } else {
                occurrence.name()
            };
            return Err(GeneralFabricationError::MaterialNameUnusable {
                part: part.to_owned(),
                material: material_key,
            });
        }
        metadata.insert(
            occurrence.id(),
            BomRole::Item(BomOccurrenceMetadata {
                item_kind,
                material_key,
            }),
        );
    }
    Ok(metadata)
}

/// `value` as one field of a `key=value;…` line (the bill of materials and
/// the cut list): `%`, `;` and `=` are written `%25`, `%3B` and `%3D`, so a
/// material name holding them stays one field and reads back unchanged. A
/// name without them is written as it is.
pub(super) fn record_field(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.contains(['%', ';', '=']) {
        return value.into();
    }
    let mut field = String::with_capacity(value.len() + 6);
    for character in value.chars() {
        match character {
            '%' => field.push_str("%25"),
            ';' => field.push_str("%3B"),
            '=' => field.push_str("%3D"),
            other => field.push(other),
        }
    }
    field.into()
}
