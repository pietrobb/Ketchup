//! The legend of a sheet (permit roadmap WP-1.7): a swatch of each hatch its cuts are
//! drawn with and what the hatch is, in the band beside the title block that the views
//! keep free.

use std::collections::BTreeMap;

use ketchup_model::drawing_pens::{PenRole, PenTable};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont};
use ketchup_model::underlay::hatch_pattern::{MAX_DRAWN_DASHES, band_pieces};

use super::view_page::hatch_lines;
use super::{DrawnView, Hatch};
use crate::title_block::{SheetFormat, TITLE_BLOCK_MM, drawing_area};

/// A swatch on paper: as wide as a hatch reads, as high as a row allows.
const SWATCH_MM: [f64; 2] = [12.0, 4.0];
/// A membrane is a single heavy line, so its swatch is one.
const MEMBRANE_MM: f64 = 0.8;
const ROW_MM: f64 = 5.5;
const TEXT_MM: f64 = 2.0;
const CAPTION_MM: f64 = 2.5;
/// Between a swatch and its label.
const LABEL_GAP_MM: f64 = 2.0;
/// Between two columns, and between the legend and the table right of it.
const GAP_MM: f64 = 4.0;
/// Inside the band, above the caption and left of the first column.
const MARGIN_MM: f64 = 2.0;

/// One hatch the legend shows: what the sheet calls it and how it is drawn.
pub(super) struct LegendEntry<'a> {
    pub label: String,
    pub hatch: &'a Hatch,
}

/// The hatches the cuts of `views` are drawn with, once each by their name in the hatch
/// table, labelled as `labels` (hatch name → label) says or by that name, in the order
/// of their labels.
pub(super) fn legend_entries<'a>(
    views: &'a [DrawnView],
    labels: &BTreeMap<String, String>,
) -> Vec<LegendEntry<'a>> {
    let mut by_name = BTreeMap::new();
    for (_, _, hatch) in views.iter().flat_map(|view| &view.cuts) {
        if let Some(named) = hatch {
            by_name.entry(named.name.as_str()).or_insert(&named.hatch);
        }
    }
    let mut entries = by_name
        .into_iter()
        .map(|(name, hatch)| LegendEntry {
            label: labels.get(name).cloned().unwrap_or_else(|| name.to_owned()),
            hatch,
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.label.cmp(&b.label));
    entries
}

/// What a legend drew and what it had no room for, by label.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct DrawnLegend {
    pub shown: Vec<String>,
    pub left_out: Vec<String>,
}

/// Draws `entries` under `caption` in columns, each top to bottom, left to right, in the
/// band of a `format` sheet as high as the title block, from the left of the drawing area
/// to what stands `beside_mm` left of its right edge: the title block, its stamp frame and
/// the revisions. Those it has no room for are left out, and named so.
pub(super) fn draw_legend(
    page: &mut Page,
    format: SheetFormat,
    beside_mm: f64,
    caption: &str,
    entries: &[LegendEntry<'_>],
    pens: &PenTable,
) -> DrawnLegend {
    if entries.is_empty() {
        return DrawnLegend::default();
    }
    let font = SheetFont::standard();
    let [[left, _], [right, bottom]] = drawing_area(format);
    let top = bottom - TITLE_BLOCK_MM[1];
    let room = right - beside_mm - GAP_MM - left - MARGIN_MM;
    let widest = entries
        .iter()
        .map(|entry| font.width_mm(&entry.label, TEXT_MM))
        .fold(0.0, f64::max);
    let column_mm = SWATCH_MM[0] + LABEL_GAP_MM + widest + GAP_MM;
    let first_row = top + MARGIN_MM + CAPTION_MM + MARGIN_MM;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (rows, columns) = (
        ((bottom - first_row) / ROW_MM).floor().max(0.0) as usize,
        ((room + GAP_MM) / column_mm).floor().max(0.0) as usize,
    );
    let fit = (rows * columns).min(entries.len());
    let (shown, left_out) = entries.split_at(fit);
    if !shown.is_empty() && font.width_mm(caption, CAPTION_MM) <= room {
        page.marks.push(Mark::Text {
            at: [left + MARGIN_MM, top + MARGIN_MM + CAPTION_MM],
            text: caption.to_owned(),
            height_mm: CAPTION_MM,
            anchor: Anchor::Start,
            angle_deg: 0.0,
            bold: true,
        });
    }
    for (index, entry) in shown.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let (column, row) = ((index / rows) as f64, (index % rows) as f64);
        let x = left + MARGIN_MM + column * column_mm;
        let y = first_row + row * ROW_MM + (ROW_MM - SWATCH_MM[1]) / 2.0;
        swatch(page, [x, y], entry.hatch, pens);
        page.text(
            [
                x + SWATCH_MM[0] + LABEL_GAP_MM,
                y + (SWATCH_MM[1] + TEXT_MM) / 2.0,
            ],
            &entry.label,
            TEXT_MM,
            Anchor::Start,
        );
    }
    let labels = |entries: &[LegendEntry<'_>]| {
        entries
            .iter()
            .map(|entry| entry.label.clone())
            .collect::<Vec<_>>()
    };
    DrawnLegend {
        shown: labels(shown),
        left_out: labels(left_out),
    }
}

/// A swatch of `hatch` with its top left corner at `corner`, outlined as a cut is.
fn swatch(page: &mut Page, [x, y]: [f64; 2], hatch: &Hatch, pens: &PenTable) {
    let height = if matches!(hatch, Hatch::Membrane) {
        MEMBRANE_MM
    } else {
        SWATCH_MM[1]
    };
    let y = y + (SWATCH_MM[1] - height) / 2.0;
    let ring = vec![
        [x, y],
        [x + SWATCH_MM[0], y],
        [x + SWATCH_MM[0], y + height],
        [x, y + height],
    ];
    let rings = std::slice::from_ref(&ring);
    // A swatch is a few square millimetres: no library hatch is too dense for it.
    let lines = match hatch {
        Hatch::Lines(lines) => hatch_lines(rings, lines, MAX_DRAWN_DASHES).unwrap_or_default(),
        Hatch::Band => band_pieces(rings, MAX_DRAWN_DASHES).unwrap_or_default(),
        Hatch::Solid | Hatch::Membrane => Vec::new(),
    };
    let outline = pens.stroke(PenRole::CutOutline);
    if matches!(hatch, Hatch::Solid | Hatch::Membrane) {
        page.marks.push(Mark::Fill {
            loops: vec![ring],
            color: [0, 0, 0],
            outline: Some(outline),
        });
    } else {
        page.marks.push(Mark::Line {
            points: ring,
            closed: true,
            stroke: outline,
        });
    }
    for [a, b] in lines {
        page.line(vec![a, b], pens.stroke(PenRole::Hatch));
    }
}
