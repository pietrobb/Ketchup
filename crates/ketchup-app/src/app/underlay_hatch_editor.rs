//! The pattern editor of the Hatch card (Peťo 2026-12-08, bod 11): a hatch pattern of one's
//! own, or an offered one changed, is written as a `.PAT` file writes its families, one a
//! line `angle, x, y, step along, step across, dash, gap, ...` in millimetres, and kept in
//! the style library for every document; Save chooses it on the card.

use super::style_library::is_built_in_hatch;
use super::underlay_hatch_card::{HatchChoice, HatchDraft};
use crate::*;
use ketchup_model::underlay::hatch_pattern::{HatchPattern, PatError, parse_pat};
use ketchup_model::underlay::rehatch::SOLID;

/// What the editor holds: the pattern's name and its families, one a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnHatchPattern {
    pub(crate) name: String,
    pub(crate) lines: String,
}

/// Why what the editor holds is no pattern to keep.
#[derive(Debug)]
pub(crate) enum OwnPatternError {
    /// The name is none a drawing can hold.
    Name,
    /// The name is of a pattern every document offers already.
    BuiltIn,
    /// No family is given.
    NoLines,
    /// The families are none a pattern can have.
    Lines(PatError),
}

/// The pattern named `name` (upper case) whose families `lines` gives, one a line.
pub(crate) fn own_hatch_pattern(name: &str, lines: &str) -> Result<HatchPattern, OwnPatternError> {
    let name = name.trim().to_ascii_uppercase();
    if !ketchup_model::underlay::linetypes::is_record_name(&name) {
        return Err(OwnPatternError::Name);
    }
    if is_built_in_hatch(&name) || name == SOLID {
        return Err(OwnPatternError::BuiltIn);
    }
    if lines.trim().is_empty() {
        return Err(OwnPatternError::NoLines);
    }
    // The head line is the editor's own, so a line is told by its number in `lines`.
    let renumbered = |error: PatError| match error {
        PatError::Malformed { line } => PatError::Malformed {
            line: line.saturating_sub(1),
        },
        PatError::NotANumber { line, source } => PatError::NotANumber {
            line: line.saturating_sub(1),
            source,
        },
        other => other,
    };
    // A `*NAME` row would start another pattern.
    if let Some(at) = (lines.lines()).position(|line| line.trim_start().starts_with('*')) {
        return Err(OwnPatternError::Lines(PatError::Malformed { line: at + 1 }));
    }
    let patterns = parse_pat(&format!("*{name}\n{lines}"))
        .map_err(|error| OwnPatternError::Lines(renumbered(error)))?;
    patterns.into_iter().next().ok_or(OwnPatternError::NoLines)
}

impl KetchupApp {
    /// Keeps `pattern`, made in the editor, in the style library and chooses it on the card.
    pub(crate) fn keep_own_hatch_pattern(&mut self, pattern: HatchPattern) {
        self.keep_hatch_patterns_in_library(std::slice::from_ref(&pattern));
        if let Some(draft) = self.dock.hatch_draft.as_mut() {
            draft.choice = HatchChoice::Pattern(pattern.name.clone());
        }
        self.digest = self.catalog.format(
            "digest-hatch-pattern-saved",
            &BTreeMap::from([("name", pattern.name)]),
        );
    }
}

/// The editor's rows on the Hatch card of `draft`; the pattern Save was pressed for.
pub(crate) fn show_hatch_pattern_editor(
    ui: &mut egui::Ui,
    catalog: &LocaleCatalog,
    draft: &mut HatchDraft,
    offered: &[HatchPattern],
) -> Option<HatchPattern> {
    let name_label = catalog.text("hatch-editor-name");
    let lines_label = catalog.text("hatch-editor-lines");
    let chosen = match &draft.choice {
        HatchChoice::Pattern(name) => offered.iter().find(|known| known.name == *name),
        _ => None,
    };
    let own = &mut draft.own;
    ui.label(catalog.text("hatch-editor-title"));
    ui.label(&name_label);
    ui.add(egui::TextEdit::singleline(&mut own.name).desired_width(160.0))
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &name_label));
    ui.label(&lines_label);
    ui.add(
        egui::TextEdit::multiline(&mut own.lines)
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &lines_label));
    let made = own_hatch_pattern(&own.name, &own.lines);
    if let Err(error) = &made
        && !(own.name.trim().is_empty() && own.lines.trim().is_empty())
    {
        let hint = match error {
            OwnPatternError::Name => catalog.text("hatch-editor-no-name"),
            OwnPatternError::BuiltIn => catalog.text("hatch-editor-built-in"),
            OwnPatternError::NoLines => catalog.text("hatch-editor-no-lines"),
            OwnPatternError::Lines(reason) => catalog.format(
                "hatch-editor-bad-lines",
                &BTreeMap::from([("reason", reason.to_string())]),
            ),
        };
        ui.label(egui::RichText::new(hint).small().weak());
    }
    let mut saved = None;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                chosen.is_some(),
                egui::Button::new(catalog.text("hatch-editor-edit")),
            )
            .clicked()
            && let Some(chosen) = chosen
        {
            own.name = chosen.name.clone();
            own.lines = chosen.pat_lines().join("\n");
        }
        if ui
            .add_enabled(
                made.is_ok(),
                egui::Button::new(catalog.text("hatch-editor-save")),
            )
            .clicked()
        {
            saved = made.ok();
        }
    });
    saved
}
