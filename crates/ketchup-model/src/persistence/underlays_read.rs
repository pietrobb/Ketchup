//! What an open puts right of the underlays of a file: what the document no longer takes,
//! and the numbers an earlier Kečup drew into a drawing placed with a scale.

use std::sync::Arc;

use super::LoadNotice;
use crate::document::ProductModel;
use crate::underlay::Underlay;

/// The first format whose dimensions and elevation marks of a drawing placed with a scale
/// show the size of the model (R1223og-AN-6); before it they showed that of the lines.
const NUMBERS_OF_THE_MODEL: u16 = 136;

/// Puts the underlays of `product`, read from `format`, right; what was done for each, and
/// the digest the writer of the file had for it: `digest`, or that of `product` as read when
/// this changes it.
pub(super) fn settle(
    format: u16,
    product: &mut ProductModel,
    digest: Option<String>,
) -> (Vec<LoadNotice>, Option<String>) {
    let mut notices = Vec::new();
    let mut settled = Vec::new();
    for (id, underlay) in &product.underlays {
        let mut now = Underlay::clone(underlay);
        let reset = now.reset_what_the_document_cannot_hold();
        if !reset.is_empty() {
            notices.push(LoadNotice::UnderlayReset {
                name: now.name.clone(),
                reason: reset.join("; "),
            });
        }
        if format < NUMBERS_OF_THE_MODEL {
            let count = now.count_drawn_numbers_in_the_model();
            if count > 0 {
                notices.push(LoadNotice::UnderlayNumbersOfModel {
                    name: now.name.clone(),
                    count,
                });
            }
        }
        if now != **underlay {
            settled.push((*id, Arc::new(now)));
        }
    }
    if settled.is_empty() {
        return (notices, digest);
    }
    let digest = digest.unwrap_or_else(|| crate::document::digest_product(product));
    product.underlays.extend(settled);
    (notices, Some(digest))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::{ContainerData, MAGIC, load_history_snapshot, save};
    use crate::document::DocumentStore;
    use crate::import::dxf::{DxfImportOptions, read_dxf_underlay};
    use crate::underlay::dimension::{DimensionStyle, LinearDimension, plan_underlay_dimension};
    use crate::underlay::placement::plan_underlay_fit;
    use crate::underlay::plan_underlay;

    /// A revision of a checkpoint an earlier Kečup left, whose dimensions this one puts
    /// right, is still one to return to: the unsaved work it is of is not given up.
    #[test]
    fn a_revision_whose_numbers_are_put_right_is_no_damaged_history() {
        let source = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nwalls\n10\n0\n20\n0\n11\n100\n21\n0\n\
                      0\nENDSEC\n0\nEOF\n";
        let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
        let blob = read.lines.encode();
        let mut container = ContainerData::default();
        let hash = crate::graph::sha256_bytes(&blob);
        container.insert_blob(blob).unwrap();
        let mut document = DocumentStore::new();
        let (batch, id) = plan_underlay(
            &document.current(),
            "plan",
            &read.layers,
            &[],
            hash,
            [0.0, 0.0],
            None,
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
        let [from, to] = [100.0, 5000.0].map(|length| [[0.0, 0.0], [length, 0.0]]);
        let (batch, _) = plan_underlay_fit(&document.current(), id, from, to, true).unwrap();
        document.apply_batch(&batch).unwrap();
        let style = DimensionStyle::for_scale(1.0);
        let drawn = LinearDimension::new([0.0, 0.0], [20.0, 0.0], [0.0, -10.0], 0.0, style);
        let batch = plan_underlay_dimension(&document.current(), id, "walls", drawn).unwrap();
        document.apply_batch(&batch).unwrap();

        let mut old = save(&document.current());
        old[MAGIC.len()..MAGIC.len() + 2].copy_from_slice(&130_u16.to_le_bytes());
        let (validated, digest) =
            load_history_snapshot(&old, &container, &mut BTreeMap::new()).unwrap();
        assert_eq!(digest, document.current().canonical_digest());
        let added = &validated.snapshot().underlay(id).unwrap().edits.added;
        assert_eq!(added[0].number().as_deref(), Some("1000"));
    }
}
