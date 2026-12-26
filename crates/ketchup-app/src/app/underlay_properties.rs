//! Properties of the objects picked in a drawing (Peťo 2026-12-08, bod 8): a card on top of
//! the right dock tells how many are picked, their layer, color, linetype and lineweight,
//! their length and, of those that close, their area; layer, color, linetype and
//! lineweight are changed by choosing from a list, one Undo step each. Where the objects
//! differ the card says so. The right-click menu's Properties opens the dock to it.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_loose_dimensions::DrawingEdited;
use super::underlay_text_card::{parse_decimal, round_to};
use crate::*;
use ketchup_model::underlay::colors::{OFFERED_INDEXES, ObjectColor, plan_underlay_color};
use ketchup_model::underlay::drawn_style::drawn_style;
use ketchup_model::underlay::layering::plan_underlay_layer;
use ketchup_model::underlay::linetypes::{
    BY_LAYER as LINETYPE_BY_LAYER, CONTINUOUS, GivenLinetype, Linetype, standard_linetypes,
};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::weights::{BY_LAYER, OFFERED_HMM};
use ketchup_model::underlay::{Underlay, UnderlayLines};

/// One value of the objects picked: the same for all, or not.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shared<T> {
    One(T),
    Varies,
}

impl<T: PartialEq> Shared<T> {
    fn of(mut values: impl Iterator<Item = T>) -> Option<Self> {
        let first = values.next()?;
        Some(if values.all(|value| value == first) {
            Self::One(first)
        } else {
            Self::Varies
        })
    }
}

/// What the card shows of the objects picked. A color, linetype or lineweight `None` is
/// the one the object was read with where it draws no polyline itself, or a pattern no
/// linetype known draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickedProperties {
    pub(crate) count: usize,
    pub(crate) layer: Shared<String>,
    pub(crate) color: Shared<Option<ObjectColor>>,
    pub(crate) linetype: Shared<Option<String>>,
    /// How many times Kečup draws their pattern larger than they were read with, 1 where
    /// it was not changed (Peťo #16414 bod 7b).
    pub(crate) linetype_scale: Shared<f64>,
    pub(crate) weight: Shared<Option<i16>>,
    /// Of all the lines they draw, in millimetres of the document.
    pub(crate) length_mm: f64,
    /// Of those whose one polyline closes, in square millimetres of the document.
    pub(crate) area_mm2: Option<f64>,
}

/// The properties of objects `ids` of `underlay`, whose lines as drawn now are `lines`;
/// `None` when none of them is there. One not changed in Kečup tells how it is drawn, a
/// pattern by the drawing's linetypes, AutoCAD's standard ones or those of `library`.
pub(crate) fn picked_properties(
    underlay: &Underlay,
    lines: &UnderlayLines,
    ids: &[u32],
    library: &[(String, Linetype)],
) -> Option<PickedProperties> {
    let index = ObjectIndex::new(lines);
    let present = (ids.iter())
        .filter_map(|id| Some((*id, index.object(*id)?)))
        .collect::<Vec<_>>();
    let edits = &underlay.edits;
    let standard = standard_linetypes();
    let drawn = (present.iter())
        .map(|(id, _)| {
            let known = (edits.linetypes.iter())
                .map(|(name, linetype)| (name.as_str(), linetype))
                .chain(standard.iter().map(|(name, linetype)| (*name, linetype)))
                .chain(
                    library
                        .iter()
                        .map(|(name, linetype)| (name.as_str(), linetype)),
                );
            drawn_style(lines, edits, &index, *id, known)
        })
        .collect::<Vec<_>>();
    let layer = Shared::of(
        (present.iter()).map(|(_, object)| lines.objects().layer_name(object).to_owned()),
    )?;
    let color = Shared::of(present.iter().zip(&drawn).map(|((id, _), drawn)| {
        (edits.colored_objects.get(id).copied()).or_else(|| Some(drawn.as_ref()?.color))
    }))?;
    let linetype = Shared::of(present.iter().zip(&drawn).map(|((id, _), drawn)| {
        (edits
            .linetyped_objects
            .get(id)
            .and_then(|given| given.name.clone()))
        .or_else(|| drawn.as_ref()?.linetype.clone())
    }))?;
    let linetype_scale = Shared::of(
        present
            .iter()
            .map(|(id, _)| (edits.linetyped_objects.get(id)).map_or(1.0, |given| given.scale)),
    )?;
    let weight = Shared::of(present.iter().zip(&drawn).map(|((id, _), drawn)| {
        (edits.weighted_objects.get(id).copied()).or_else(|| Some(drawn.as_ref()?.weight))
    }))?;
    let scale = underlay.scale();
    let mut length_mm = 0.0;
    let mut area_mm2 = None::<f64>;
    for (id, _) in &present {
        let polylines = index.own_polylines(*id);
        for polyline in &polylines {
            length_mm += polyline_length(polyline) * scale;
        }
        if let [polyline] = polylines[..]
            && let Some(area) = closed_area(polyline)
        {
            *area_mm2.get_or_insert(0.0) += area * scale * scale;
        }
    }
    Some(PickedProperties {
        count: present.len(),
        layer,
        color,
        linetype,
        linetype_scale,
        weight,
        length_mm,
        area_mm2,
    })
}

fn polyline_length(points: &[[f64; 2]]) -> f64 {
    (points.windows(2))
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum()
}

/// The area a polyline encloses when it ends where it starts.
fn closed_area(points: &[[f64; 2]]) -> Option<f64> {
    let (first, last) = (points.first()?, points.last()?);
    let closes = points.len() >= 4
        && (first[0] - last[0]).hypot(first[1] - last[1]) <= ketchup_model::tolerance::ROUNDING;
    closes.then(|| {
        let twice = (points.windows(2))
            .map(|pair| pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1])
            .sum::<f64>();
        twice.abs() / 2.0
    })
}

impl KetchupApp {
    /// The properties of the objects picked in a drawing, while there are any.
    pub(crate) fn picked_underlay_properties(&self) -> Option<PickedProperties> {
        let (underlay, ids) = self.picked_underlay_objects()?;
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let lines = self.cached_underlay_lines(found)?;
        picked_properties(found, &lines, &ids, &self.window.styles.linetypes)
    }

    /// The right-click menu's Properties: opens the dock, whose top shows them.
    pub(crate) fn open_picked_underlay_properties(&mut self) {
        self.window.panes.dock_collapsed = false;
        self.dock.reveal_properties = true;
    }

    /// The Properties card on top of the right dock, while objects of a drawing are picked.
    pub(crate) fn show_underlay_properties_card(&mut self, ui: &mut egui::Ui) {
        let Some(properties) = self.picked_underlay_properties() else {
            return;
        };
        let Some((underlay, _)) = self.picked_underlay_objects() else {
            return;
        };
        let snapshot = self.document.current();
        let Some(found) = snapshot.underlay(underlay) else {
            return;
        };
        let layers: Vec<String> = found
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        let palette = self.palette();
        ui.add_space(4.0);
        let title = ui.label(
            egui::RichText::new(self.catalog.text("properties-title").to_uppercase())
                .size(SHELL_SECTION_SIZE)
                .color(palette.dim),
        );
        if std::mem::take(&mut self.dock.reveal_properties) {
            title.scroll_to_me(Some(egui::Align::TOP));
        }
        let varies = self.catalog.text("properties-varies");
        let as_drawn = self.catalog.text("properties-as-drawn");
        let mut chosen = None::<Change>;
        egui::Grid::new("underlay-properties")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(self.catalog.text("properties-count"));
                ui.label(properties.count.to_string());
                ui.end_row();

                let shown = |value: &Shared<String>| match value {
                    Shared::One(value) => value.clone(),
                    Shared::Varies => varies.clone(),
                };
                let label = self.catalog.text("properties-layer");
                ui.label(&label);
                let layer_text = shown(&properties.layer);
                egui::ComboBox::from_id_salt("properties-layer")
                    .selected_text(layer_text.as_str())
                    .show_ui(ui, |ui| {
                        for name in &layers {
                            if ui.button(name).clicked() {
                                chosen = Some(Change::Layer(name.clone()));
                            }
                        }
                    })
                    .response
                    .widget_info(|| list_info(&label, &layer_text));
                ui.end_row();

                let label = self.catalog.text("properties-color");
                ui.label(&label);
                let color_text = match &properties.color {
                    Shared::One(Some(color)) => self.color_label(*color),
                    Shared::One(None) => as_drawn.clone(),
                    Shared::Varies => varies.clone(),
                };
                egui::ComboBox::from_id_salt("properties-color")
                    .selected_text(color_text.as_str())
                    .show_ui(ui, |ui| {
                        let offered = std::iter::once(ObjectColor::ByLayer)
                            .chain(OFFERED_INDEXES.map(ObjectColor::Index));
                        for color in offered {
                            if ui.button(self.color_label(color)).clicked() {
                                chosen = Some(Change::Color(color));
                            }
                        }
                    })
                    .response
                    .widget_info(|| list_info(&label, &color_text));
                ui.end_row();

                let label = self.catalog.text("properties-linetype");
                ui.label(&label);
                let linetype_text = match &properties.linetype {
                    Shared::One(Some(name)) => self.linetype_label(name),
                    Shared::One(None) => as_drawn.clone(),
                    Shared::Varies => varies.clone(),
                };
                egui::ComboBox::from_id_salt("properties-linetype")
                    .selected_text(linetype_text.as_str())
                    .show_ui(ui, |ui| {
                        for (name, definition) in self.offered_linetypes(underlay) {
                            if ui.button(self.linetype_label(&name)).clicked() {
                                chosen = Some(Change::Linetype(GivenLinetype {
                                    name: Some(name),
                                    definition,
                                    scale: None,
                                }));
                            }
                        }
                    })
                    .response
                    .widget_info(|| list_info(&label, &linetype_text));
                ui.end_row();

                // Peťo #16414 bod 7b: the pattern fitted to the drawing's scale, as a
                // hatch's; a continuous line has none to fit.
                if properties.linetype != Shared::One(Some(CONTINUOUS.to_owned())) {
                    let label = self.catalog.text("dialog-linetype-scale");
                    ui.label(&label);
                    let shown = match properties.linetype_scale {
                        Shared::One(scale) => self.user_decimal(format!("{}", round_to(scale, 4))),
                        Shared::Varies => String::new(),
                    };
                    let field = ui.make_persistent_id("properties-linetype-scale");
                    let draft = field.with("draft");
                    let mut text = ui
                        .data(|data| data.get_temp::<String>(draft))
                        .unwrap_or_else(|| shown.clone());
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(field)
                            .hint_text(varies.as_str())
                            .desired_width(80.0),
                    );
                    input.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label)
                    });
                    if input.has_focus() {
                        ui.data_mut(|data| data.insert_temp(draft, text.clone()));
                    } else {
                        ui.data_mut(|data| data.remove::<String>(draft));
                    }
                    if input.lost_focus() && text.trim() != shown {
                        chosen = Some(match parse_decimal(&text) {
                            Some(scale) if scale > 0.0 => Change::Linetype(GivenLinetype {
                                name: None,
                                definition: None,
                                scale: Some(scale),
                            }),
                            _ => Change::BadScale,
                        });
                    }
                    ui.end_row();
                }

                let label = self.catalog.text("properties-lineweight");
                ui.label(&label);
                let weight_text = match &properties.weight {
                    Shared::One(Some(weight)) => self.lineweight_label(*weight),
                    Shared::One(None) => as_drawn.clone(),
                    Shared::Varies => varies.clone(),
                };
                // Peťo's whole list at once, as the right-click menu shows it.
                egui::ComboBox::from_id_salt("properties-lineweight")
                    .selected_text(weight_text.as_str())
                    .height(f32::INFINITY)
                    .show_ui(ui, |ui| {
                        for weight in std::iter::once(BY_LAYER).chain(OFFERED_HMM) {
                            if ui.button(self.lineweight_label(weight)).clicked() {
                                chosen = Some(Change::Weight(weight));
                            }
                        }
                    })
                    .response
                    .widget_info(|| list_info(&label, &weight_text));
                ui.end_row();

                ui.label(self.catalog.text("properties-length"));
                ui.label(format!(
                    "{} mm",
                    self.user_decimal(format!("{:.2}", properties.length_mm))
                ));
                ui.end_row();

                if let Some(area) = properties.area_mm2 {
                    ui.label(self.catalog.text("properties-area"));
                    ui.label(format!(
                        "{} m²",
                        self.user_decimal(format!("{:.2}", area / 1e6))
                    ));
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        ui.separator();
        match chosen {
            Some(Change::Layer(layer)) => {
                self.choice_in_turn(move |app| app.layer_picked_underlay_objects(&layer));
            }
            Some(Change::Color(color)) => {
                self.choice_in_turn(move |app| app.color_picked_underlay_objects(color));
            }
            Some(Change::Linetype(given)) => {
                self.choice_in_turn(move |app| app.give_picked_underlay_linetype(&given));
            }
            Some(Change::Weight(weight)) => {
                self.choice_in_turn(move |app| app.weigh_picked_underlay_objects(weight));
            }
            Some(Change::BadScale) => {
                self.digest = self.catalog.text("digest-underlay-linetype-scale-number");
            }
            None => {}
        }
    }

    /// The linetypes offered: ByLayer, continuous, AutoCAD's standard ones, those of the
    /// user's library and those the drawing was given before. One the drawing defines
    /// already keeps its definition there.
    pub(crate) fn offered_linetypes(
        &self,
        underlay: ketchup_model::underlay::UnderlayId,
    ) -> Vec<(String, Option<ketchup_model::underlay::linetypes::Linetype>)> {
        let mut offered = vec![
            (LINETYPE_BY_LAYER.to_owned(), None),
            (CONTINUOUS.to_owned(), None),
        ];
        for (name, linetype) in ketchup_model::underlay::linetypes::standard_linetypes() {
            offered.push((name.to_owned(), Some(linetype)));
        }
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay);
        for (name, linetype) in &self.window.styles.linetypes {
            let defined = found.is_some_and(|found| found.edits.linetypes.contains_key(name));
            offered.push((name.clone(), (!defined).then(|| linetype.clone())));
        }
        if let Some(found) = found {
            for name in found.edits.linetypes.keys() {
                if !offered.iter().any(|(known, _)| known == name) {
                    offered.push((name.clone(), None));
                }
            }
        }
        offered
    }

    /// Linetype `name` as the menus name it.
    pub(crate) fn linetype_label(&self, name: &str) -> String {
        let key = match name {
            LINETYPE_BY_LAYER => "linetype-by-layer".to_owned(),
            CONTINUOUS => "linetype-continuous".to_owned(),
            name => format!("linetype-{}", name.to_ascii_lowercase()),
        };
        if self.catalog.contains(&key) {
            self.catalog.text(&key)
        } else {
            name.to_owned()
        }
    }

    /// `color` as the card names it: ByLayer, an index's name, or a true color's RGB.
    pub(crate) fn color_label(&self, color: ObjectColor) -> String {
        match color {
            ObjectColor::ByLayer => self.catalog.text("color-by-layer"),
            ObjectColor::Index(aci @ 1..=9) => self.catalog.text(&format!("color-index-{aci}")),
            ObjectColor::Index(aci) => format!("{aci}"),
            ObjectColor::True([red, green, blue]) => format!("{red},{green},{blue}"),
        }
    }

    /// Gives the lines picked in a drawing color `color`, one Undo step; they stay picked.
    pub(crate) fn color_picked_underlay_objects(&mut self, color: ObjectColor) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_color(s, underlay, lines, &ids, color)
        });
        let count = |app: &Self| {
            app.document
                .current()
                .underlay(underlay)
                .map_or(0, |found| {
                    (ids.iter())
                        .filter(|id| found.edits.colored_objects.get(id) == Some(&color))
                        .count()
                })
        };
        let label = self.color_label(color);
        self.report_property_change(result, "color", label, count, move |app| {
            app.color_picked_underlay_objects(color);
        })
    }

    /// Moves the objects picked in a drawing to its layer `layer`, one Undo step; they stay
    /// picked.
    pub(crate) fn layer_picked_underlay_objects(&mut self, layer: &str) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_layer(s, underlay, lines, &ids, layer)
        });
        let count = |app: &Self| {
            app.document
                .current()
                .underlay(underlay)
                .map_or(0, |found| {
                    (ids.iter())
                        .filter(|id| {
                            found.edits.layered_objects.get(id).map(String::as_str) == Some(layer)
                        })
                        .count()
                })
        };
        let again = layer.to_owned();
        self.report_property_change(result, "layer", layer.to_owned(), count, move |app| {
            app.layer_picked_underlay_objects(&again);
        })
    }

    /// Says in the digest what a change of `property` to `value` did; when the regions of
    /// the drawing are still being found, `retry` makes it once they are.
    fn report_property_change(
        &mut self,
        result: Result<DrawingEdited, UnderlayEditError>,
        property: &str,
        value: String,
        count: impl Fn(&Self) -> usize,
        retry: impl FnOnce(&mut Self) + 'static,
    ) -> bool {
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, retry);
                true
            }
            Ok(_) => {
                self.digest = self.catalog.format(
                    &format!("digest-underlay-{property}"),
                    &BTreeMap::from([("count", count(self).to_string()), ("value", value)]),
                );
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

/// What was chosen on the card.
enum Change {
    Layer(String),
    Color(ObjectColor),
    Linetype(GivenLinetype),
    Weight(i16),
    /// A linetype scale typed that is no number above zero.
    BadScale,
}

/// A list of the card as AccessKit names it: `label`, showing `shown`.
fn list_info(label: &str, shown: &str) -> egui::WidgetInfo {
    let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label);
    info.current_text_value = Some(shown.to_owned());
    info
}
