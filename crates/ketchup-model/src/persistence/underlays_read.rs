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
