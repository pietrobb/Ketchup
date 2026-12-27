//! Linetype of the objects picked in a drawing (Peťo 2026-12-08, bod 7b): the viewport's
//! right-click menu offers ByLayer, continuous, dashed, dash-dot, divide and the linetypes
//! the drawing was given before; its last row opens the Linetype window, which sets the
//! linetype scale, reads an AutoCAD `.LIN` file to choose from, and makes a pattern of
//! dashes, gaps and dots in millimetres. Each choice gives the lines, arcs, circles and
//! polylines picked that linetype, one Undo step; texts and dimensions keep theirs. One of
//! a `.LIN` file or made here is kept in the user's style library and offered in every
//! document from then on ([`super::style_library`]).

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::view_context_menu::submenu;
use crate::length_input::DecimalSeparator;
use crate::*;
use ketchup_model::underlay::linetypes::{
    BY_LAYER, CONTINUOUS, GivenLinetype, Linetype, parse_lin, plan_underlay_linetype,
};

/// The largest `.LIN` file read: AutoCAD's own are some 20 KB.
const MAX_LIN_BYTES: u64 = 1 << 20;

/// The Linetype window: the scale typed, the linetypes of the `.LIN` file read, and the
/// pattern being made.
#[derive(Clone, Debug, Default)]
pub(crate) struct PendingLinetype {
    pub(crate) scale: String,
    pub(crate) file: Vec<(String, Linetype)>,
    pub(crate) name: String,
    pub(crate) pattern: String,
}

impl KetchupApp {
    /// The Linetype submenu of the right-click menu for objects picked in a drawing.
    pub(super) fn context_menu_linetype_rows(&mut self, ui: &mut egui::Ui) {
        submenu(ui, self.catalog.text("context-linetype"), |ui| {
            // The menu is only shown for objects picked in a drawing.
            let choices = match self.picked_underlay_objects() {
                Some((underlay, _)) => self.offered_linetypes(underlay),
                None => Vec::new(),
            };
            for (name, definition) in choices {
                if ui.button(self.linetype_label(&name)).clicked() {
                    let given = GivenLinetype {
                        name: Some(name),
                        definition,
                        scale: None,
                    };
                    self.choice_in_turn(move |app| app.give_picked_underlay_linetype(&given));
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button(self.catalog.text("context-linetype-more"))
                .clicked()
            {
                self.modal.open(PendingLinetype {
                    scale: "1".to_owned(),
                    ..PendingLinetype::default()
                });
                ui.close();
            }
        });
    }

    /// Gives the lines picked in a drawing linetype `given`, one Undo step; they stay
    /// picked.
    pub(crate) fn give_picked_underlay_linetype(&mut self, given: &GivenLinetype) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        let given_now = given.clone();
        let result = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_linetype(s, underlay, lines, &ids, &given_now)
        });
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                let given = given.clone();
                self.await_followed_regions(batch, move |app| {
                    app.give_picked_underlay_linetype(&given);
                });
                true
            }
            Ok(_) => {
                let snapshot = self.document.current();
                let count = snapshot.underlay(underlay).map_or(0, |found| {
                    (ids.iter())
                        .filter(|id| found.edits.linetyped_objects.contains_key(id))
                        .count()
                });
                self.digest = match (&given.name, given.scale) {
                    (Some(name), _) => self.catalog.format(
                        "digest-underlay-linetype",
                        &BTreeMap::from([("count", count.to_string()), ("linetype", name.clone())]),
                    ),
                    (None, scale) => self.catalog.format(
                        "digest-underlay-linetype-scale",
                        &BTreeMap::from([
                            ("count", count.to_string()),
                            ("scale", self.decimal_text(scale.unwrap_or(1.0))),
                        ]),
                    ),
                };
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

    /// `value` in the user's number format.
    fn decimal_text(&self, value: f64) -> String {
        let text = value.to_string();
        match self.window.decimal {
            DecimalSeparator::Comma => text.replace('.', ","),
            DecimalSeparator::Point => text,
        }
    }

    /// Reads the AutoCAD `.LIN` file at `path` into the Linetype window, to choose from;
    /// the linetypes it has with shapes or texts are named in the digest, not read.
    pub(crate) fn load_linetype_file(&mut self, path: &std::path::Path) -> bool {
        let file = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let read = std::fs::File::open(path).and_then(|opened| {
            let mut text = Vec::new();
            std::io::Read::read_to_end(
                &mut std::io::Read::take(opened, MAX_LIN_BYTES + 1),
                &mut text,
            )?;
            Ok(text)
        });
        let parsed = match read {
            Ok(bytes) if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_LIN_BYTES) => {
                Err(self.catalog.text("linetype-file-too-large"))
            }
            // AutoCAD writes its .LIN files in a code page; their names and patterns are
            // ASCII, so what is not is read lossily.
            Ok(bytes) => match parse_lin(&String::from_utf8_lossy(&bytes)) {
                Ok(parsed) => Ok(parsed),
                Err(error) => Err(error.to_string()),
            },
            Err(error) => Err(error.to_string()),
        };
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(reason) => {
                self.digest = self.catalog.format(
                    "digest-linetype-file-failed",
                    &BTreeMap::from([("reason", reason)]),
                );
                return false;
            }
        };
        let mut values = BTreeMap::from([
            ("count", parsed.linetypes.len().to_string()),
            ("file", file),
        ]);
        self.digest = if parsed.complex.is_empty() {
            self.catalog.format("digest-linetypes-loaded", &values)
        } else {
            values.insert("names", parsed.complex.join(", "));
            self.catalog.format("digest-linetypes-complex", &values)
        };
        match self.modal.get_mut::<PendingLinetype>() {
            Some(pending) => pending.file = parsed.linetypes,
            None => self.modal.open(PendingLinetype {
                scale: "1".to_owned(),
                file: parsed.linetypes,
                ..PendingLinetype::default()
            }),
        }
        true
    }

    pub(crate) fn show_linetype_window(&mut self, context: &egui::Context) {
        let Some(pending) = self.modal.get::<PendingLinetype>().cloned() else {
            return;
        };
        let mut edited = pending.clone();
        let mut open = true;
        let mut chosen = None::<GivenLinetype>;
        let mut load = false;
        let mut close = false;
        let mut forget = None::<String>;
        egui::Window::new(self.catalog.text("dialog-linetype-title"))
            .id(egui::Id::new("underlay-linetype"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                let scale_label = self.catalog.text("dialog-linetype-scale");
                let scale = parse_decimal(&edited.scale).filter(|scale| *scale > 0.0);
                ui.horizontal(|ui| {
                    ui.label(&scale_label);
                    let input =
                        ui.add(egui::TextEdit::singleline(&mut edited.scale).desired_width(60.0));
                    input.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &scale_label)
                    });
                    if ui
                        .add_enabled(
                            scale.is_some(),
                            egui::Button::new(self.catalog.text("dialog-linetype-apply-scale")),
                        )
                        .clicked()
                    {
                        chosen = Some(GivenLinetype {
                            name: None,
                            definition: None,
                            scale,
                        });
                    }
                });
                ui.separator();
                load = ui
                    .button(self.catalog.text("dialog-linetype-load"))
                    .clicked();
                if !edited.file.is_empty() {
                    ui.label(self.catalog.text("dialog-linetype-file"));
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for (name, linetype) in &edited.file {
                                ui.horizontal(|ui| {
                                    if ui.button(name).clicked() {
                                        chosen = Some(GivenLinetype {
                                            name: Some(name.clone()),
                                            definition: Some(linetype.clone()),
                                            scale: None,
                                        });
                                    }
                                    pattern_preview(ui, &linetype.pattern);
                                    ui.label(&linetype.description);
                                });
                            }
                        });
                }
                if !self.window.styles.linetypes.is_empty() {
                    ui.separator();
                    ui.label(self.catalog.text("dialog-linetype-library"));
                    egui::ScrollArea::vertical()
                        .id_salt("linetype-library")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for (name, linetype) in &self.window.styles.linetypes {
                                ui.horizontal(|ui| {
                                    pattern_preview(ui, &linetype.pattern);
                                    let remove = self.catalog.format(
                                        "dialog-linetype-forget",
                                        &BTreeMap::from([("linetype", name.clone())]),
                                    );
                                    if ui.button(remove).clicked() {
                                        forget = Some(name.clone());
                                    }
                                });
                            }
                        });
                }
                ui.separator();
                ui.label(self.catalog.text("dialog-linetype-own"));
                let name_label = self.catalog.text("dialog-linetype-name");
                let pattern_label = self.catalog.text("dialog-linetype-pattern");
                for (label, text) in [
                    (&name_label, &mut edited.name),
                    (&pattern_label, &mut edited.pattern),
                ] {
                    ui.label(label);
                    let input = ui.add(egui::TextEdit::singleline(text));
                    input.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label)
                    });
                }
                let own = own_linetype(&edited.name, &edited.pattern);
                if let Some((_, linetype)) = &own {
                    pattern_preview(ui, &linetype.pattern);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            own.is_some(),
                            egui::Button::new(self.catalog.text("dialog-linetype-apply")),
                        )
                        .clicked()
                        && let Some((name, linetype)) = own.clone()
                    {
                        chosen = Some(GivenLinetype {
                            name: Some(name),
                            definition: Some(linetype),
                            scale: None,
                        });
                    }
                    close = ui
                        .button(self.catalog.text("dialog-linetype-close"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingLinetype>() {
            *pending = edited;
        }
        if close || !open {
            self.modal.close::<PendingLinetype>();
            return;
        }
        if let Some(given) = chosen {
            self.choice_in_turn(move |app| {
                // A linetype of a .LIN file or made here is kept for every document.
                if app.give_picked_underlay_linetype(&given)
                    && let (Some(name), Some(linetype)) = (&given.name, &given.definition)
                {
                    app.keep_linetype_in_library(name, linetype);
                }
            });
        }
        if let Some(name) = forget {
            self.forget_library_linetype(&name);
        }
        if load {
            let label = self.catalog.text("file-filter-linetypes");
            if let Some(path) = self.dialogs.pick_review_path(&label, &["lin"]) {
                self.load_linetype_file(&path);
            }
        }
    }
}

/// `text` as a number, with a decimal comma or point.
fn parse_decimal(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// The linetype named `name` (upper case) with the pattern `text` gives: lengths in
/// millimetres apart by spaces or semicolons, with a decimal comma or point (where a point
/// is, a comma parts them too); `None` while it is no linetype a drawing can hold.
pub(crate) fn own_linetype(name: &str, text: &str) -> Option<(String, Linetype)> {
    let name = name.trim().to_ascii_uppercase();
    if !ketchup_model::underlay::linetypes::is_record_name(&name)
        || name == BY_LAYER
        || name == CONTINUOUS
    {
        return None;
    }
    let apart: &[char] = if text.contains('.') {
        &[' ', '\t', ';', ',']
    } else {
        &[' ', '\t', ';']
    };
    let pattern = text
        .split(apart)
        .filter(|length| !length.is_empty())
        .map(parse_decimal)
        .collect::<Option<Vec<_>>>()?;
    let linetype = Linetype {
        description: text.trim().to_owned(),
        pattern,
    };
    linetype.is_valid().then_some((name, linetype))
}

/// A line drawn with `pattern` repeated twice across, a dot as a short dash.
fn pattern_preview(ui: &mut egui::Ui, pattern: &[f64]) {
    let width = 120.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 12.0), egui::Sense::hover());
    let total = pattern.iter().map(|length| length.abs()).sum::<f64>();
    if total <= 0.0 {
        return;
    }
    let stroke = egui::Stroke::new(1.5_f32, ui.visuals().text_color());
    let per_mm = f64::from(width) / (2.0 * total);
    let y = rect.center().y;
    let mut x = rect.left();
    'drawing: loop {
        for length in pattern {
            let [step, _, _] = crate::renderer::single_precision([length.abs() * per_mm, 0.0, 0.0]);
            let step = step.max(if *length == 0.0 { 1.5 } else { 0.0 });
            let end = (x + step).min(rect.right());
            if *length >= 0.0 {
                ui.painter()
                    .line_segment([egui::pos2(x, y), egui::pos2(end.max(x + 1.0), y)], stroke);
            }
            x = end;
            if x >= rect.right() {
                break 'drawing;
            }
        }
    }
}
