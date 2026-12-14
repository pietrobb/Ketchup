//! The legend of a sheet (permit roadmap WP-1.7): a piece of each kind of line its views
//! draw and a swatch of each hatch its cuts are drawn with, and what each is, in the band
//! beside the title block that the views keep free.

use std::collections::BTreeMap;

use ketchup_model::drawing_pens::{PenRole, PenTable};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use ketchup_model::underlay::hatch_pattern::{MAX_DRAWN_DASHES, PatternError, band_pieces};

use ketchup_model::annotation::DecimalMark;

use super::buildups::{BuildUp, thickness_text};
use super::openings::draw_mark;
use super::view_page::hatch_lines;
use super::{DrawnView, Hatch, Item};
use crate::title_block::{SheetFormat, TITLE_BLOCK_MM, drawing_area};

/// A swatch on paper: as wide as a hatch reads, as high as a row allows.
const SWATCH_MM: [f64; 2] = [12.0, 4.0];
/// A membrane is a single heavy line, so its swatch is one.
// not a tolerance: the height of a swatch on paper.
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
/// The swatch of a hatch too dense to draw.
const BARE_SWATCH_COLOR: [u8; 3] = [128, 128, 128];

/// One thing the legend shows: what the sheet calls it and its sample.
pub(super) struct LegendEntry<'a> {
    pub label: String,
    pub sample: Sample<'a>,
}

/// How a legend entry is drawn: a piece of a kind of line, a swatch of a hatch, the boxed
/// tag of a build-up the sections call out, or nothing (a layer with no hatch).
pub(super) enum Sample<'a> {
    Line(Stroke),
    Hatch(&'a Hatch),
    Tag(&'a str),
    Blank,
}

/// The kinds of line the views draw, once each in the order of their roles, labelled as
/// `line_labels` says or as the pen table does in English, when there is more than one
/// kind to tell apart; then the hatches their cuts are drawn with, once each by their name
/// in the hatch table, labelled as `hatch_labels` (hatch name → label) says or by that
/// name, in the order of their labels; last each build-up its sections call out under its
/// tag, `caption` and thickness, then its layers from the outside in, each its material
/// and thickness by its hatch.
pub(super) fn legend_entries<'a>(
    views: &'a [DrawnView],
    line_labels: &BTreeMap<PenRole, String>,
    hatch_labels: &BTreeMap<String, String>,
    pens: &PenTable,
    (buildups, caption, separator): (&'a [BuildUp], &str, DecimalMark),
) -> Vec<LegendEntry<'a>> {
    let drawn = |role: PenRole| {
        views.iter().any(|view| match role {
            PenRole::CutOutline => !view.cuts.is_empty(),
            PenRole::VisibleEdge => view
                .items
                .iter()
                .any(|item| matches!(item, Item::Edge(_) | Item::Thread { .. })),
            PenRole::Axis => !view.sections.is_empty() || !view.detail_crops.is_empty(),
            PenRole::Underlay => !view.underlay.is_empty(),
            // Dimensions and lettering explain themselves, and hatches have their own
            // swatches; no view draws a hidden edge yet.
            PenRole::HiddenEdge | PenRole::Dimension | PenRole::Text | PenRole::Hatch => false,
        })
    };
    let roles = PenRole::ALL
        .into_iter()
        .filter(|role| drawn(*role))
        .collect::<Vec<_>>();
    let mut lines = Vec::new();
    if roles.len() > 1 {
        lines.extend(roles.into_iter().map(|role| {
            LegendEntry {
                label: line_labels
                    .get(&role)
                    .cloned()
                    .unwrap_or_else(|| pens.label(role, "en").to_owned()),
                sample: Sample::Line(pens.stroke(role)),
            }
        }));
    }
    let mut by_name = BTreeMap::new();
    for (_, _, hatch) in views.iter().flat_map(|view| &view.cuts) {
        if let Some(named) = hatch {
            by_name.entry(named.name.as_str()).or_insert(&named.hatch);
        }
    }
    let mut hatches = by_name
        .into_iter()
        .map(|(name, hatch)| LegendEntry {
            label: hatch_labels
                .get(name)
                .cloned()
                .unwrap_or_else(|| name.to_owned()),
            sample: Sample::Hatch(hatch),
        })
        .collect::<Vec<_>>();
    hatches.sort_by(|a, b| a.label.cmp(&b.label));
    lines.extend(hatches);
    let mm = |value: f64| format!("{} mm", thickness_text(value, separator));
    for buildup in buildups {
        lines.push(LegendEntry {
            label: format!("{caption} {}", mm(buildup.thickness_mm()))
                .trim()
                .to_owned(),
            sample: Sample::Tag(&buildup.tag),
        });
        lines.extend(buildup.layers.iter().map(|layer| {
            LegendEntry {
                label: format!("{} {}", layer.material, mm(layer.thickness_mm)),
                sample: layer
                    .hatch
                    .as_ref()
                    .map_or(Sample::Blank, |named| Sample::Hatch(&named.hatch)),
            }
        }));
    }
    lines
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
    // Where the legend must end, and how wide a column is without the gap after it.
    let end = right - beside_mm - GAP_MM;
    let widest = entries
        .iter()
        .map(|entry| font.width_mm(&entry.label, TEXT_MM))
        .fold(0.0, f64::max);
    let column_mm = SWATCH_MM[0] + LABEL_GAP_MM + widest;
    let first_row = top + MARGIN_MM + CAPTION_MM + MARGIN_MM;
    let [mut x, mut y] = [left + MARGIN_MM, first_row];
    let mut fit = 0;
    for entry in entries {
        if y + ROW_MM > bottom {
            [x, y] = [x + column_mm + GAP_MM, first_row];
        }
        if x + column_mm > end || y + ROW_MM > bottom {
            break;
        }
        let swatch_top = y + (ROW_MM - SWATCH_MM[1]) / 2.0;
        match &entry.sample {
            Sample::Hatch(hatch) => swatch(page, [x, swatch_top], hatch, pens),
            Sample::Line(stroke) => {
                let middle = swatch_top + SWATCH_MM[1] / 2.0;
                page.line(
                    vec![[x, middle], [x + SWATCH_MM[0], middle]],
                    stroke.clone(),
                );
            }
            Sample::Tag(tag) => draw_mark(
                page,
                [x + SWATCH_MM[0] / 2.0, swatch_top + SWATCH_MM[1] / 2.0],
                tag,
                false,
            ),
            Sample::Blank => {}
        }
        page.text(
            [
                x + SWATCH_MM[0] + LABEL_GAP_MM,
                swatch_top + (SWATCH_MM[1] + TEXT_MM) / 2.0,
            ],
            &entry.label,
            TEXT_MM,
            Anchor::Start,
        );
        y += ROW_MM;
        fit += 1;
    }
    let (shown, left_out) = entries.split_at(fit);
    let caption_at = [left + MARGIN_MM, top + MARGIN_MM + CAPTION_MM];
    if !shown.is_empty() && caption_at[0] + font.width_mm(caption, CAPTION_MM) <= end {
        page.marks.push(Mark::Text {
            at: caption_at,
            text: caption.to_owned(),
            height_mm: CAPTION_MM,
            anchor: Anchor::Start,
            angle_deg: 0.0,
            bold: true,
        });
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
    let drawn = match hatch {
        Hatch::Lines(lines) => hatch_lines(rings, lines, MAX_DRAWN_DASHES),
        Hatch::Band => band_pieces(rings, MAX_DRAWN_DASHES),
        Hatch::Solid | Hatch::Membrane => Ok(Vec::new()),
    };
    // A hatch too dense to draw leaves the swatch grey, as it leaves a cut a shade of its
    // colour.
    let (lines, fill) = match drawn {
        Ok(lines) => {
            let solid = matches!(hatch, Hatch::Solid | Hatch::Membrane);
            (lines, solid.then_some([0, 0, 0]))
        }
        Err(
            PatternError::StackedLines
            | PatternError::TooManyLines { .. }
            | PatternError::TooManyDashes { .. },
        ) => (Vec::new(), Some(BARE_SWATCH_COLOR)),
    };
    let outline = pens.stroke(PenRole::CutOutline);
    match fill {
        Some(color) => page.marks.push(Mark::Fill {
            loops: vec![ring],
            color,
            outline: Some(outline),
        }),
        None => page.marks.push(Mark::Line {
            points: ring,
            closed: true,
            stroke: outline,
        }),
    }
    for [a, b] in lines {
        page.line(vec![a, b], pens.stroke(PenRole::Hatch));
    }
}
