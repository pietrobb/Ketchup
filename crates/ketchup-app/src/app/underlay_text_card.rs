//! A text picked alone in a drawing (Peťo 2026-12-08, bod 10): under the Properties card a
//! Text card shows its letters, height, angle, font, bold and italic, and Apply gives it
//! what was written there, one Undo step. A double-click of Select on a text picks it and
//! puts the cursor in its letters.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::retext::{
    TextEdit, TextFont, attribute_texts, plan_underlay_text_edit, text_edit_of,
};

/// What the Text card holds while a text is picked alone: the text, what it is now and
/// what is written on the card.
pub(crate) struct TextDraft {
    pub(crate) underlay: UnderlayId,
    pub(crate) object: u32,
    /// The text as it was when the card was filled; when it changes otherwise (Undo, a
    /// grip), the card is filled again.
    current: TextEdit,
    pub(crate) edit: TextEdit,
    pub(crate) height: String,
    pub(crate) angle: String,
    /// The text of a leader, which stays level: the card offers no angle.
    level: bool,
    /// The letters take the keyboard the next frame.
    focus_letters: bool,
    /// Of an insert picked alone, its attributes that draw a text, with their tags; the
    /// card offers them to choose from (capability review 1496).
    attributes: Vec<(u32, String)>,
}

/// The text a Text card is of, what it is now, and the attributes it offers with their tags.
type CardText = (u32, TextEdit, Vec<(u32, String)>);

/// The fonts offered, in the order of the list.
pub(super) const FONTS: [TextFont; 4] = [
    TextFont::AsRead,
    TextFont::Sans,
    TextFont::Serif,
    TextFont::Technical,
];

/// The rows of letters the card shows before they scroll.
const LETTER_ROWS: f32 = 8.0;

impl KetchupApp {
    /// The text picked alone in a drawing and what it is now: of an insert picked alone, its
    /// attribute chosen on the card (capability review 1496).
    #[cfg(test)]
    pub(crate) fn picked_underlay_text(&self) -> Option<(UnderlayId, u32, TextEdit)> {
        let (underlay, ids) = self.picked_underlay_objects()?;
        let [object] = ids[..] else {
            return None;
        };
        let (text, edit, _) = self.underlay_text_of(underlay, object)?;
        Some((underlay, text, edit))
    }

    /// The text object `object` of `underlay` is, or the attribute of it chosen on the card,
    /// what that is now, and the attributes it offers with their tags (none but of an
    /// insert).
    fn underlay_text_of(&self, underlay: UnderlayId, object: u32) -> Option<CardText> {
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let lines = self.cached_underlay_lines(found)?;
        if let Some(edit) = text_edit_of(&lines, &found.edits, object) {
            return Some((object, edit, Vec::new()));
        }
        let attributes = attribute_texts(&lines, object);
        let chosen = (self.dock.text_attribute)
            .filter(|chosen| attributes.iter().any(|(id, _)| id == chosen))
            .or_else(|| attributes.first().map(|(id, _)| *id))?;
        let edit = text_edit_of(&lines, &found.edits, chosen)?;
        Some((chosen, edit, attributes))
    }

    /// A double-click of Select on `object` of `underlay`: when it is a text, or an insert
    /// with attributes, picks it alone and opens the dock with the cursor in its letters.
    /// False for another object.
    pub(crate) fn double_click_underlay_text(&mut self, underlay: UnderlayId, object: u32) -> bool {
        if self.underlay_text_of(underlay, object).is_none() {
            return false;
        }
        self.pick_underlay_object_id(underlay, object, false);
        self.dock.text_draft = None;
        self.dock.focus_text = true;
        self.open_picked_underlay_properties();
        true
    }

    /// The draft of the Text card for the text picked alone, filled again when another text
    /// is picked or this one changed otherwise; `None` with no text picked alone.
    fn text_draft(&mut self) -> Option<&mut TextDraft> {
        let picked = (self.picked_underlay_objects()).and_then(|(underlay, ids)| match ids[..] {
            [object] => Some((underlay, self.underlay_text_of(underlay, object)?)),
            _ => None,
        });
        let Some((underlay, (object, current, attributes))) = picked else {
            self.dock.text_draft = None;
            return None;
        };
        let stale = !(self.dock.text_draft.as_ref()).is_some_and(|draft| {
            draft.underlay == underlay && draft.object == object && draft.current == current
        });
        if stale {
            let number = |value: f64| self.user_decimal(format!("{}", round_to(value, 4)));
            let snapshot = self.document.current();
            let level = (snapshot.underlay(underlay)).is_some_and(|found| {
                (self.cached_underlay_lines(found))
                    .is_some_and(|lines| lines.leader(&found.edits, object).is_some())
            });
            self.dock.text_draft = Some(TextDraft {
                underlay,
                object,
                height: number(current.height_mm),
                angle: number(current.rotation_deg),
                level,
                edit: current.clone(),
                current,
                focus_letters: false,
                attributes,
            });
        }
        // Said here, a frame after the double-click, as its click's pick says its own.
        if std::mem::take(&mut self.dock.focus_text) {
            self.digest = self.catalog.text("digest-underlay-text-opened");
            if let Some(draft) = self.dock.text_draft.as_mut() {
                draft.focus_letters = true;
            }
        }
        self.dock.text_draft.as_mut()
    }

    /// The Text card under the Properties card, while a text of a drawing is picked alone.
    pub(crate) fn show_underlay_text_card(&mut self, ui: &mut egui::Ui) {
        let labels = TextLabels::of(&self.catalog);
        let font_names = FONTS.map(|font| self.catalog.text(font_key(font)));
        let palette = self.palette();
        let Some(draft) = self.text_draft() else {
            return;
        };
        ui.label(
            egui::RichText::new(labels.title.to_uppercase())
                .size(SHELL_SECTION_SIZE)
                .color(palette.dim),
        );
        let mut chosen = None;
        if !draft.attributes.is_empty() {
            ui.label(&labels.attribute);
            let shown = (draft.attributes.iter())
                .find(|(id, _)| *id == draft.object)
                .map_or_else(String::new, |(_, tag)| tag.clone());
            egui::ComboBox::from_id_salt("underlay-text-attribute")
                .selected_text(shown.as_str())
                .show_ui(ui, |ui| {
                    for (id, tag) in &draft.attributes {
                        if ui.button(tag).clicked() {
                            chosen = Some(*id);
                        }
                    }
                })
                .response
                .widget_info(|| {
                    let mut info = egui::WidgetInfo::labeled(
                        egui::WidgetType::ComboBox,
                        true,
                        &labels.attribute,
                    );
                    info.current_text_value = Some(shown.clone());
                    info
                });
        }
        ui.label(&labels.letters);
        // A long text scrolls in its field, so the card keeps Apply in sight (Peťo bod 10).
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let letters = egui::ScrollArea::vertical()
            .id_salt("underlay-text-letters")
            .max_height(LETTER_ROWS * row)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut draft.edit.text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        letters.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &labels.letters)
        });
        if std::mem::take(&mut draft.focus_letters) {
            letters.request_focus();
        }
        let mut apply = false;
        egui::Grid::new("underlay-text")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let rows = [
                    (&labels.height, &mut draft.height),
                    (&labels.angle, &mut draft.angle),
                ];
                for (label, value) in rows.into_iter().take(if draft.level { 1 } else { 2 }) {
                    ui.label(label);
                    let input = ui.add(egui::TextEdit::singleline(value).desired_width(80.0));
                    input.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label)
                    });
                    apply |= input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.end_row();
                }

                ui.label(&labels.font);
                let shown = font_names[font_index(draft.edit.font)].clone();
                egui::ComboBox::from_id_salt("underlay-text-font")
                    .selected_text(shown.as_str())
                    .show_ui(ui, |ui| {
                        for (font, name) in FONTS.iter().zip(&font_names) {
                            if ui.button(name).clicked() {
                                draft.edit.font = *font;
                            }
                        }
                    })
                    .response
                    .widget_info(|| {
                        let mut info = egui::WidgetInfo::labeled(
                            egui::WidgetType::ComboBox,
                            true,
                            &labels.font,
                        );
                        info.current_text_value = Some(shown.clone());
                        info
                    });
                ui.end_row();
            });
        ui.horizontal(|ui| {
            // Bold is a font's: in the drawing's own font it may have none.
            let bold_offered = draft.edit.font != TextFont::AsRead;
            if !bold_offered {
                draft.edit.bold = false;
            }
            ui.add_enabled(
                bold_offered,
                egui::Checkbox::new(&mut draft.edit.bold, &labels.bold),
            );
            ui.checkbox(&mut draft.edit.italic, &labels.italic);
        });
        apply |= ui.button(&labels.apply).clicked();
        ui.add_space(6.0);
        ui.separator();
        if let Some(chosen) = chosen {
            self.dock.text_attribute = Some(chosen);
            return;
        }
        if apply {
            let parsed = (parse_decimal(&draft.height), parse_decimal(&draft.angle));
            let (underlay, object) = (draft.underlay, draft.object);
            let mut edit = draft.edit.clone();
            match parsed {
                (Some(height), Some(angle)) => {
                    edit.height_mm = height;
                    edit.rotation_deg = angle;
                    self.in_turn(move |app| app.retext_underlay_object(underlay, object, edit));
                }
                _ => self.digest = self.catalog.text("digest-underlay-text-number"),
            }
        }
    }

    /// Gives text `object` of the drawing of `underlay` `edit`, one Undo step; it stays
    /// picked.
    pub(crate) fn retext_underlay_object(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        edit: TextEdit,
    ) -> bool {
        let given = edit.clone();
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_text_edit(s, underlay, lines, object, given)
        });
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.retext_underlay_object(underlay, object, edit);
                });
                true
            }
            Ok(_) => {
                self.digest = self.catalog.text("digest-underlay-text-changed");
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
struct TextLabels {
    title: String,
    letters: String,
    attribute: String,
    height: String,
    angle: String,
    font: String,
    bold: String,
    italic: String,
    apply: String,
}

impl TextLabels {
    fn of(catalog: &LocaleCatalog) -> Self {
        Self {
            title: catalog.text("text-card-title"),
            letters: catalog.text("text-card-letters"),
            attribute: catalog.text("text-card-attribute"),
            height: catalog.text("text-card-height"),
            angle: catalog.text("text-card-angle"),
            font: catalog.text("text-card-font"),
            bold: catalog.text("text-card-bold"),
            italic: catalog.text("text-card-italic"),
            apply: catalog.text("text-card-apply"),
        }
    }
}

pub(super) fn font_key(font: TextFont) -> &'static str {
    match font {
        TextFont::AsRead => "text-font-as-read",
        TextFont::Sans => "text-font-sans",
        TextFont::Serif => "text-font-serif",
        TextFont::Technical => "text-font-technical",
    }
}

fn font_index(font: TextFont) -> usize {
    FONTS
        .iter()
        .position(|offered| *offered == font)
        .unwrap_or(0)
}

pub(super) fn round_to(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
}

/// `text` as a number, with a decimal comma or point.
pub(super) fn parse_decimal(text: &str) -> Option<f64> {
    (text.trim().replace(',', "."))
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}
