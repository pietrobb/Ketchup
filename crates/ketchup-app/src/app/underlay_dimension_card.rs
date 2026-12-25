//! A linear dimension picked alone in a drawing (Peťo #16414 bod 9): under the Properties
//! card a Dimension card shows the text it is given instead of its value, the font of its
//! text and where its text sits against its line, and Apply gives it what was chosen there,
//! one Undo step. A text given instead of the value goes once a grip changes what the
//! dimension measures.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::dimension::{
    DimensionTextPlace, LinearDimension, plan_underlay_dimension_edit,
};

use super::underlay_text_card::{FONTS, font_key};

/// What the Dimension card holds while a linear dimension is picked alone.
pub(crate) struct DimensionDraft {
    pub(crate) underlay: UnderlayId,
    pub(crate) object: u32,
    /// The dimension as it was when the card was filled; when it changes otherwise (Undo,
    /// a grip), the card is filled again.
    current: LinearDimension,
    pub(crate) edit: LinearDimension,
}

/// Where the text may sit, in the order of the list.
const PLACES: [DimensionTextPlace; 3] = [
    DimensionTextPlace::Above,
    DimensionTextPlace::On,
    DimensionTextPlace::Below,
];

impl KetchupApp {
    /// The linear dimension picked alone in a drawing, as it is now.
    pub(crate) fn picked_underlay_dimension(&self) -> Option<(UnderlayId, u32, LinearDimension)> {
        let (underlay, ids) = self.picked_underlay_objects()?;
        let [object] = ids[..] else {
            return None;
        };
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let lines = self.cached_underlay_lines(found)?;
        let dimension = lines.linear_dimension(&found.edits, object)?;
        Some((underlay, object, dimension))
    }

    /// The draft of the Dimension card, filled again when another dimension is picked or
    /// this one changed otherwise; `None` with no linear dimension picked alone.
    fn dimension_draft(&mut self) -> Option<&mut DimensionDraft> {
        let Some((underlay, object, current)) = self.picked_underlay_dimension() else {
            self.dock.dimension_draft = None;
            return None;
        };
        let stale = !(self.dock.dimension_draft.as_ref()).is_some_and(|draft| {
            draft.underlay == underlay && draft.object == object && draft.current == current
        });
        if stale {
            self.dock.dimension_draft = Some(DimensionDraft {
                underlay,
                object,
                edit: current.clone(),
                current,
            });
        }
        self.dock.dimension_draft.as_mut()
    }

    /// The Dimension card under the Properties card, while a linear dimension of a drawing
    /// is picked alone.
    pub(crate) fn show_underlay_dimension_card(&mut self, ui: &mut egui::Ui) {
        let labels = DimensionLabels::of(&self.catalog);
        let font_names = FONTS.map(|font| self.catalog.text(font_key(font)));
        let place_names = PLACES.map(|place| self.catalog.text(place_key(place)));
        let palette = self.palette();
        self.show_loose_dimension_note(ui);
        let Some(draft) = self.dimension_draft() else {
            return;
        };
        ui.label(
            egui::RichText::new(labels.title.to_uppercase())
                .size(SHELL_SECTION_SIZE)
                .color(palette.dim),
        );
        ui.label(&labels.text);
        let mut measured = draft.current.clone();
        measured.text_override.clear();
        let hint = format!("{} — {}", measured.text(), labels.hint);
        ui.add(
            egui::TextEdit::singleline(&mut draft.edit.text_override)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &labels.text));
        egui::Grid::new("underlay-dimension")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let style = &mut draft.edit.style;
                let font = FONTS.iter().position(|font| *font == style.font);
                let id = "underlay-dimension-font";
                let font = choice(ui, id, &labels.font, &font_names, font.unwrap_or(0));
                if let Some(chosen) = font {
                    style.font = FONTS[chosen];
                }
                let place = PLACES.iter().position(|place| *place == style.text_place);
                let id = "underlay-dimension-place";
                let place = choice(ui, id, &labels.place, &place_names, place.unwrap_or(0));
                if let Some(chosen) = place {
                    style.text_place = PLACES[chosen];
                }
            });
        let apply = ui.button(&labels.apply).clicked();
        ui.add_space(6.0);
        ui.separator();
        if apply {
            let (underlay, object) = (draft.underlay, draft.object);
            let mut edit = draft.edit.clone();
            edit.text_override = edit.text_override.trim().to_owned();
            self.in_turn(move |app| app.redimension_underlay_object(underlay, object, edit));
        }
    }

    /// Makes linear dimension `object` of the drawing of `underlay` `dimension`, one Undo
    /// step; it stays picked.
    pub(crate) fn redimension_underlay_object(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        dimension: LinearDimension,
    ) -> bool {
        let given = dimension.clone();
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_dimension_edit(s, underlay, lines, object, given)
        });
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.redimension_underlay_object(underlay, object, dimension);
                });
                true
            }
            Ok(_) => {
                self.digest = self.catalog.text("digest-underlay-dimension-changed");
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

/// A row of the card: `label` and a list of `names` showing the one at `shown`; the one
/// clicked, if any.
fn choice(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    names: &[String],
    shown: usize,
) -> Option<usize> {
    ui.label(label);
    let mut chosen = None;
    let current = names.get(shown).map_or("", String::as_str);
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (at, name) in names.iter().enumerate() {
                if ui.button(name).clicked() {
                    chosen = Some(at);
                }
            }
        })
        .response
        .widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label);
            info.current_text_value = Some(current.to_owned());
            info
        });
    ui.end_row();
    chosen
}

/// The card's words, in the user's language.
struct DimensionLabels {
    title: String,
    text: String,
    hint: String,
    font: String,
    place: String,
    apply: String,
}

impl DimensionLabels {
    fn of(catalog: &LocaleCatalog) -> Self {
        Self {
            title: catalog.text("dimension-card-title"),
            text: catalog.text("dimension-card-text"),
            hint: catalog.text("dimension-card-text-hint"),
            font: catalog.text("text-card-font"),
            place: catalog.text("dimension-card-place"),
            apply: catalog.text("dimension-card-apply"),
        }
    }
}

fn place_key(place: DimensionTextPlace) -> &'static str {
    match place {
        DimensionTextPlace::Above => "dialog-dimension-style-above",
        DimensionTextPlace::On => "dialog-dimension-style-on",
        DimensionTextPlace::Below => "dialog-dimension-style-below",
    }
}
