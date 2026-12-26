//! A hatch picked alone in a drawing (Peťo 2026-12-08, bod 11): under the Properties card a
//! Hatch card shows its pattern, scale and angle. The pattern is chosen from a solid fill,
//! ANSI31, ANSI37 and those read from an AutoCAD `.PAT` file (kept in the style library for
//! every document) or made in the card's pattern editor; Apply gives the hatch what was
//! chosen, one Undo step.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_hatch_editor::{OwnHatchPattern, show_hatch_pattern_editor};
use super::underlay_text_card::{parse_decimal, round_to};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::hatch_pattern::{HatchPattern, parse_pat, standard_patterns};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::rehatch::{
    Hatch, hatch_of, is_kept_as_read, plan_underlay_hatch_edit,
};

/// The largest `.PAT` file read; AutoCAD's own `acadiso.pat` is about 50 KiB.
const MAX_PAT_BYTES: u64 = 4 << 20;

/// What the card offers a hatch to be drawn in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HatchChoice {
    /// The pattern the drawing gives it, one Kečup does not know: it stays as read.
    AsRead(String),
    Solid,
    /// The offered pattern of this name.
    Pattern(String),
}

/// What a hatch is drawn in: its pattern (none paints it solid), scale and angle.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HatchStyle {
    pub(crate) pattern: Option<HatchPattern>,
    pub(crate) scale: f64,
    pub(crate) angle_deg: f64,
}

/// What the Hatch card holds while a hatch is picked alone.
pub(crate) struct HatchDraft {
    pub(crate) underlay: UnderlayId,
    pub(crate) object: u32,
    /// The hatch as it was when the card was filled; when it changes otherwise (Undo, a
    /// grip), the card is filled again.
    current: Hatch,
    /// The drawing's own pattern of the hatch, when Kečup does not know it.
    read_name: Option<String>,
    pub(crate) choice: HatchChoice,
    pub(crate) scale: String,
    pub(crate) angle: String,
    /// The pattern editor's text; it stays while other hatches are picked.
    pub(crate) own: OwnHatchPattern,
}

impl KetchupApp {
    /// The patterns a hatch can be given: ANSI31, ANSI37 and those of the style library.
    pub(crate) fn offered_hatch_patterns(&self) -> Vec<HatchPattern> {
        let mut offered = standard_patterns();
        offered.extend(self.window.styles.hatch_patterns.iter().cloned());
        offered
    }

    /// The hatch picked alone in a drawing, what it is now, and the name of its pattern
    /// when the drawing gives it one Kečup does not offer.
    pub(crate) fn picked_underlay_hatch(&self) -> Option<(UnderlayId, u32, Hatch, Option<String>)> {
        let (underlay, ids) = self.picked_underlay_objects()?;
        let [object] = ids[..] else {
            return None;
        };
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let lines = self.cached_underlay_lines(found)?;
        let offered = self.offered_hatch_patterns();
        let hatch = hatch_of(&lines, &found.edits, object, &offered)?;
        // The drawing's own pattern, which its file defines: drawn anew at any scale.
        // One of an offered name but other lines is the drawing's own too.
        if let Some(own) = (hatch.pattern.as_ref()).filter(|own| {
            !(offered.iter()).any(|known| known.name == own.name && known.lines == own.lines)
        }) {
            let name = own.name.clone();
            return Some((underlay, object, hatch, Some(name)));
        }
        let read_name = (usize::try_from(object).ok())
            .and_then(|index| lines.objects().objects.get(index))
            .filter(|read| is_kept_as_read(read, &hatch))
            .and_then(|read| match &read.detail {
                ObjectDetail::Hatch { pattern, .. } => Some(pattern.clone()),
                _ => None,
            });
        Some((underlay, object, hatch, read_name))
    }

    /// The draft of the Hatch card for the hatch picked alone, filled again when another
    /// hatch is picked or this one changed otherwise; `None` with no hatch picked alone.
    fn hatch_draft(&mut self) -> Option<&mut HatchDraft> {
        let Some((underlay, object, current, read_name)) = self.picked_underlay_hatch() else {
            self.dock.hatch_draft = None;
            return None;
        };
        let stale = !(self.dock.hatch_draft.as_ref()).is_some_and(|draft| {
            draft.underlay == underlay && draft.object == object && draft.current == current
        });
        if stale {
            let own = (self.dock.hatch_draft.take()).map_or_else(Default::default, |old| old.own);
            let number = |value: f64| self.user_decimal(format!("{}", round_to(value, 4)));
            let choice = match (&current.pattern, &read_name) {
                (_, Some(name)) => HatchChoice::AsRead(name.clone()),
                (Some(pattern), None) => HatchChoice::Pattern(pattern.name.clone()),
                (None, None) => HatchChoice::Solid,
            };
            self.dock.hatch_draft = Some(HatchDraft {
                underlay,
                object,
                scale: number(current.scale),
                angle: number(current.angle_deg),
                current,
                read_name,
                choice,
                own,
            });
        }
        self.dock.hatch_draft.as_mut()
    }

    /// The Hatch card under the Properties card, while a hatch of a drawing is picked alone.
    pub(crate) fn show_underlay_hatch_card(&mut self, ui: &mut egui::Ui) {
        // Most frames show no hatch: the texts and patterns below are copied for one only.
        if self.hatch_draft().is_none() {
            return;
        }
        let labels = HatchLabels::of(&self.catalog);
        let offered = self.offered_hatch_patterns();
        let palette = self.palette();
        let catalog = self.catalog.clone();
        let Some(draft) = self.hatch_draft() else {
            return;
        };
        let name_of = |choice: &HatchChoice| match choice {
            HatchChoice::AsRead(name) => catalog.format(
                "hatch-pattern-as-read",
                &BTreeMap::from([("name", name.clone())]),
            ),
            HatchChoice::Solid => labels.solid.clone(),
            HatchChoice::Pattern(name) => name.clone(),
        };
        let mut choices: Vec<HatchChoice> = (draft.read_name.iter())
            .map(|name| HatchChoice::AsRead(name.clone()))
            .collect();
        choices.push(HatchChoice::Solid);
        choices.extend(
            offered
                .iter()
                .map(|known| HatchChoice::Pattern(known.name.clone())),
        );

        ui.label(
            egui::RichText::new(labels.title.to_uppercase())
                .size(SHELL_SECTION_SIZE)
                .color(palette.dim),
        );
        let mut apply = false;
        let mut load = false;
        // A pattern of the drawing its file does not define stays as read.
        let as_read =
            matches!(draft.choice, HatchChoice::AsRead(_)) && draft.current.pattern.is_none();
        egui::Grid::new("underlay-hatch")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(&labels.pattern);
                let shown = name_of(&draft.choice);
                egui::ComboBox::from_id_salt("underlay-hatch-pattern")
                    .selected_text(shown.as_str())
                    .show_ui(ui, |ui| {
                        for choice in &choices {
                            if ui.button(name_of(choice)).clicked() {
                                draft.choice = choice.clone();
                            }
                        }
                    })
                    .response
                    .widget_info(|| {
                        let mut info = egui::WidgetInfo::labeled(
                            egui::WidgetType::ComboBox,
                            true,
                            &labels.pattern,
                        );
                        info.current_text_value = Some(shown.clone());
                        info
                    });
                ui.end_row();
                // Kečup cannot draw a pattern the file names but does not define anew at
                // another scale.
                for (label, value) in [
                    (&labels.scale, &mut draft.scale),
                    (&labels.angle, &mut draft.angle),
                ] {
                    ui.label(label);
                    let input = ui.add_enabled(
                        !as_read,
                        egui::TextEdit::singleline(value).desired_width(80.0),
                    );
                    input.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, !as_read, label)
                    });
                    apply |= input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.end_row();
                }
            });
        ui.horizontal(|ui| {
            apply |= ui
                .add_enabled(!as_read, egui::Button::new(&labels.apply))
                .clicked();
            load = ui.button(&labels.load).clicked();
        });
        ui.add_space(4.0);
        let saved = show_hatch_pattern_editor(ui, &catalog, draft, &offered);
        ui.add_space(6.0);
        ui.separator();
        if apply && !as_read {
            let (underlay, object) = (draft.underlay, draft.object);
            let mut hatch = draft.current.clone();
            let scale = parse_decimal(&draft.scale).filter(|scale| *scale > 0.0);
            let angle = parse_decimal(&draft.angle);
            let pattern = match &draft.choice {
                HatchChoice::Pattern(name) => {
                    offered.iter().find(|known| known.name == *name).cloned()
                }
                HatchChoice::AsRead(_) => draft.current.pattern.clone(),
                HatchChoice::Solid => None,
            };
            match (scale, angle) {
                (Some(scale), Some(angle)) => {
                    hatch.pattern = pattern;
                    hatch.scale = scale;
                    hatch.angle_deg = angle;
                    // The Hatch tool draws the next one so.
                    self.window.styles.hatch_style = Some(HatchStyle {
                        pattern: hatch.pattern.clone(),
                        scale,
                        angle_deg: angle,
                    });
                    self.in_turn(move |app| app.rehatch_underlay_object(underlay, object, hatch));
                }
                _ => self.digest = self.catalog.text("digest-underlay-hatch-number"),
            }
        }
        if load {
            let label = self.catalog.text("file-filter-hatch-patterns");
            if let Some(path) = self.dialogs.pick_review_path(&label, &["pat"]) {
                self.load_hatch_pattern_file(&path);
            }
        }
        if let Some(pattern) = saved {
            self.keep_own_hatch_pattern(pattern);
        }
    }

    /// Reads the AutoCAD `.PAT` file at `path` into the style library, offered on every
    /// Hatch card from then on; a hatch picked alone has the first of them chosen.
    pub(crate) fn load_hatch_pattern_file(&mut self, path: &std::path::Path) -> bool {
        let file = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let read = std::fs::File::open(path).and_then(|opened| {
            let mut text = Vec::new();
            std::io::Read::read_to_end(
                &mut std::io::Read::take(opened, MAX_PAT_BYTES + 1),
                &mut text,
            )?;
            Ok(text)
        });
        let parsed = match read {
            Ok(bytes) if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_PAT_BYTES) => {
                Err(self.catalog.text("hatch-pattern-file-too-large"))
            }
            // AutoCAD writes its .PAT files in a code page; their names and numbers are
            // ASCII, so what is not is read lossily.
            Ok(bytes) => match parse_pat(&String::from_utf8_lossy(&bytes)) {
                Ok(patterns) => Ok(patterns),
                Err(error) => Err(error.to_string()),
            },
            Err(error) => Err(error.to_string()),
        };
        let patterns = match parsed {
            Ok(patterns) => patterns,
            Err(reason) => {
                self.digest = self.catalog.format(
                    "digest-hatch-pattern-file-failed",
                    &BTreeMap::from([("reason", reason)]),
                );
                return false;
            }
        };
        self.keep_hatch_patterns_in_library(&patterns);
        self.digest = self.catalog.format(
            "digest-hatch-patterns-loaded",
            &BTreeMap::from([("count", patterns.len().to_string()), ("file", file)]),
        );
        if let (Some(draft), Some(first)) = (self.dock.hatch_draft.as_mut(), patterns.first()) {
            draft.choice = HatchChoice::Pattern(first.name.clone());
        }
        true
    }

    /// Gives hatch `object` of the drawing of `underlay` `hatch`, one Undo step; it stays
    /// picked.
    pub(crate) fn rehatch_underlay_object(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        hatch: Hatch,
    ) -> bool {
        let given = hatch.clone();
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_hatch_edit(s, underlay, lines, object, given)
        });
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.rehatch_underlay_object(underlay, object, hatch);
                });
                true
            }
            Ok(_) => {
                self.digest = self.catalog.text("digest-underlay-hatch-changed");
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }
}

/// The card's words, in the user's language.
struct HatchLabels {
    title: String,
    pattern: String,
    solid: String,
    scale: String,
    angle: String,
    apply: String,
    load: String,
}

impl HatchLabels {
    fn of(catalog: &LocaleCatalog) -> Self {
        Self {
            title: catalog.text("hatch-card-title"),
            pattern: catalog.text("hatch-card-pattern"),
            solid: catalog.text("hatch-pattern-solid"),
            scale: catalog.text("hatch-card-scale"),
            angle: catalog.text("hatch-card-angle"),
            apply: catalog.text("hatch-card-apply"),
            load: catalog.text("hatch-card-load"),
        }
    }
}
