//! The Dimension style window (Peťo 2026-12-08, bod 9): a slanted tick or an arrow at the
//! ends of the dimension line, the height of the text on the paper, the text above, on or
//! below the line, and the scale the drawing is plotted at. The Dimension tool draws each
//! new dimension in it; it is kept with the display choices for the next start
//! ([`super::display_settings`]).

use crate::recent_files::user_settings::SettingsFile;
use crate::*;
use ketchup_model::underlay::Underlay;
use ketchup_model::underlay::dimension::{DimensionMark, DimensionStyle, DimensionTextPlace};
use ketchup_model::underlay::dimension_value::ValueFormat;
use ketchup_model::underlay::leader::LeaderMark;

const MARK: &str = "dimension-mark";
const LEADER_MARK: &str = "leader-mark";
const TEXT_HEIGHT: &str = "dimension-text-height";
const TEXT_PLACE: &str = "dimension-text-place";
const SCALE: &str = "dimension-scale";
/// The heights of text offered, in millimetres on the paper.
const TEXT_HEIGHTS: std::ops::RangeInclusive<f64> = 0.5..=50.0;
/// The scales offered, 1 : 1 to 1 : 10 000.
const SCALES: std::ops::RangeInclusive<f64> = 1.0..=10_000.0;

const MARKS: [(DimensionMark, &str); 2] = [
    (DimensionMark::Tick, "tick"),
    (DimensionMark::Arrow, "arrow"),
];
const LEADER_MARKS: [(LeaderMark, &str); 3] = [
    (LeaderMark::Arrow, "arrow"),
    (LeaderMark::Dot, "dot"),
    (LeaderMark::Tick, "tick"),
];
const PLACES: [(DimensionTextPlace, &str); 3] = [
    (DimensionTextPlace::Above, "above"),
    (DimensionTextPlace::On, "on"),
    (DimensionTextPlace::Below, "below"),
];

/// How a new dimension is drawn, as measured on the paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DimensionSettings {
    pub(crate) mark: DimensionMark,
    /// The height of the text's capitals on the paper, in millimetres.
    pub(crate) text_height_mm: f64,
    pub(crate) text_place: DimensionTextPlace,
    /// The drawing is plotted at 1 : `scale`.
    pub(crate) scale: f64,
    /// What marks the point a new leader points at.
    pub(crate) leader_mark: LeaderMark,
}

impl Default for DimensionSettings {
    /// Peťo's: slanted ticks, text 2.5 mm high above the line, at 1 : 50; leaders with
    /// an arrow.
    fn default() -> Self {
        Self {
            mark: DimensionMark::Tick,
            text_height_mm: 2.5,
            text_place: DimensionTextPlace::Above,
            scale: 50.0,
            leader_mark: LeaderMark::Arrow,
        }
    }
}

impl DimensionSettings {
    /// The style of a dimension drawn into a drawing whose line one millimetre long spans
    /// `line_mm` millimetres of the document, in the millimetres of its lines, showing the
    /// length of the document.
    pub(crate) fn style(&self, line_mm: f64) -> DimensionStyle {
        let line_mm = if line_mm.is_finite() && line_mm > 0.0 {
            line_mm
        } else {
            1.0
        };
        let per_paper_mm = self.scale / line_mm;
        DimensionStyle {
            mark: self.mark,
            text_height_mm: self.text_height_mm * per_paper_mm,
            text_place: self.text_place,
            value: ValueFormat::default().scaled(line_mm),
            ..DimensionStyle::for_scale(per_paper_mm)
        }
    }

    /// Each key kept and its value.
    pub(crate) fn keyed(&self) -> [(&'static str, String); 5] {
        [
            (MARK, word_of(&MARKS, self.mark).to_owned()),
            (TEXT_HEIGHT, self.text_height_mm.to_string()),
            (TEXT_PLACE, word_of(&PLACES, self.text_place).to_owned()),
            (SCALE, self.scale.to_string()),
            (
                LEADER_MARK,
                word_of(&LEADER_MARKS, self.leader_mark).to_owned(),
            ),
        ]
    }

    /// Takes each value `file` keeps that reads; the others stay.
    pub(crate) fn read_from(&mut self, file: &SettingsFile) {
        let last = |key| file.values(key).pop();
        if let Some(mark) = last(MARK).and_then(|word| kind_of(&MARKS, &word)) {
            self.mark = mark;
        }
        if let Some(place) = last(TEXT_PLACE).and_then(|word| kind_of(&PLACES, &word)) {
            self.text_place = place;
        }
        if let Some(height) = last(TEXT_HEIGHT).and_then(|kept| number_in(&kept, &TEXT_HEIGHTS)) {
            self.text_height_mm = height;
        }
        if let Some(scale) = last(SCALE).and_then(|kept| number_in(&kept, &SCALES)) {
            self.scale = scale;
        }
        if let Some(mark) = last(LEADER_MARK).and_then(|word| kind_of(&LEADER_MARKS, &word)) {
            self.leader_mark = mark;
        }
    }
}

fn word_of<T: PartialEq>(words: &[(T, &'static str)], kind: T) -> &'static str {
    words
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("", |(_, word)| word)
}

fn kind_of<T: Copy>(words: &[(T, &'static str)], word: &str) -> Option<T> {
    words
        .iter()
        .find(|(_, known)| *known == word.trim())
        .map(|(kind, _)| *kind)
}

/// `text` as a number within `range`, with a decimal comma or point.
fn number_in(text: &str, range: &std::ops::RangeInclusive<f64>) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| range.contains(value))
}

/// The Dimension style window: the choices as being made, the numbers as typed.
#[derive(Clone, Debug)]
pub(crate) struct PendingDimensionStyle {
    pub(crate) mark: DimensionMark,
    pub(crate) text_height: String,
    pub(crate) text_place: DimensionTextPlace,
    pub(crate) scale: String,
    pub(crate) leader_mark: LeaderMark,
}

impl PendingDimensionStyle {
    /// The settings chosen; `None` while a number typed is not one offered.
    fn settings(&self) -> Option<DimensionSettings> {
        Some(DimensionSettings {
            mark: self.mark,
            text_height_mm: number_in(&self.text_height, &TEXT_HEIGHTS)?,
            text_place: self.text_place,
            scale: number_in(&self.scale, &SCALES)?,
            leader_mark: self.leader_mark,
        })
    }
}

impl KetchupApp {
    /// The style of a new dimension, of an angle or a length, of the drawing of `underlay`:
    /// that of the Dimension style window, its number the true one of the model written as
    /// the drawing's own dimensions write theirs.
    pub(crate) fn new_dimension_style(&self, underlay: &Underlay, angle: bool) -> DimensionStyle {
        let style = self.window.dimension.style(underlay.scale());
        match self.cached_underlay_lines(underlay) {
            Some(lines) => lines.new_dimension_style(angle, style),
            None => style,
        }
    }

    /// Opens the Dimension style window on the style new dimensions are drawn in.
    pub(crate) fn open_dimension_style(&mut self) {
        let shown = |value: f64| match self.window.decimal {
            crate::length_input::DecimalSeparator::Comma => value.to_string().replace('.', ","),
            crate::length_input::DecimalSeparator::Point => value.to_string(),
        };
        let settings = self.window.dimension;
        self.modal.open(PendingDimensionStyle {
            mark: settings.mark,
            text_height: shown(settings.text_height_mm),
            text_place: settings.text_place,
            scale: shown(settings.scale),
            leader_mark: settings.leader_mark,
        });
    }

    /// New dimensions are drawn in `settings` from now on, also after the next start.
    pub(crate) fn set_dimension_settings(&mut self, settings: DimensionSettings) {
        self.window.dimension = settings;
        self.remember_display_settings();
    }

    pub(crate) fn show_dimension_style_window(&mut self, context: &egui::Context) {
        let Some(mut edited) = self.modal.get::<PendingDimensionStyle>().cloned() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut close = false;
        egui::Window::new(self.catalog.text("dialog-dimension-style-title"))
            .id(egui::Id::new("dimension-style"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(self.catalog.text("dialog-dimension-style-mark"));
                ui.horizontal(|ui| {
                    for (mark, key) in [
                        (DimensionMark::Tick, "dialog-dimension-style-tick"),
                        (DimensionMark::Arrow, "dialog-dimension-style-arrow"),
                    ] {
                        ui.radio_value(&mut edited.mark, mark, self.catalog.text(key));
                    }
                });
                ui.label(self.catalog.text("dialog-dimension-style-place"));
                ui.horizontal(|ui| {
                    for (place, key) in [
                        (DimensionTextPlace::Above, "dialog-dimension-style-above"),
                        (DimensionTextPlace::On, "dialog-dimension-style-on"),
                        (DimensionTextPlace::Below, "dialog-dimension-style-below"),
                    ] {
                        ui.radio_value(&mut edited.text_place, place, self.catalog.text(key));
                    }
                });
                ui.label(self.catalog.text("dialog-dimension-style-leader-mark"));
                ui.horizontal(|ui| {
                    for (mark, key) in [
                        (LeaderMark::Arrow, "dialog-dimension-style-leader-arrow"),
                        (LeaderMark::Dot, "dialog-dimension-style-leader-dot"),
                        (LeaderMark::Tick, "dialog-dimension-style-leader-tick"),
                    ] {
                        ui.radio_value(&mut edited.leader_mark, mark, self.catalog.text(key));
                    }
                });
                for (key, text) in [
                    (
                        "dialog-dimension-style-text-height",
                        &mut edited.text_height,
                    ),
                    ("dialog-dimension-style-scale", &mut edited.scale),
                ] {
                    let label = self.catalog.text(key);
                    ui.horizontal(|ui| {
                        ui.label(&label);
                        let input = ui.add(egui::TextEdit::singleline(text).desired_width(60.0));
                        input.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label)
                        });
                    });
                }
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(
                            edited.settings().is_some(),
                            egui::Button::new(self.catalog.text("dialog-dimension-style-apply")),
                        )
                        .clicked();
                    close = ui
                        .button(self.catalog.text("dialog-dimension-style-cancel"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingDimensionStyle>() {
            *pending = edited.clone();
        }
        if apply && let Some(settings) = edited.settings() {
            self.set_dimension_settings(settings);
            self.digest = self.catalog.text("digest-dimension-style-kept");
            close = true;
        }
        if close || !open {
            self.modal.close::<PendingDimensionStyle>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_is_the_settings_at_the_scale_in_the_units_of_the_lines() {
        let settings = DimensionSettings {
            mark: DimensionMark::Arrow,
            text_height_mm: 3.5,
            text_place: DimensionTextPlace::Below,
            scale: 100.0,
            leader_mark: LeaderMark::Dot,
        };
        // Lines in metres: a millimetre on the paper at 1 : 100 is 0.1 of a line's unit.
        let style = settings.style(1000.0);
        assert_eq!(style.mark, DimensionMark::Arrow);
        assert_eq!(style.text_place, DimensionTextPlace::Below);
        assert!((style.text_height_mm - 0.35).abs() < 1e-12, "{style:?}");
        assert!((style.mark_size_mm - 0.2).abs() < 1e-12, "{style:?}");
        assert_eq!(
            DimensionSettings::default().style(1.0),
            DimensionStyle::for_scale(50.0),
            "Peťo's default is the style the tool drew in before"
        );
    }

    #[test]
    fn numbers_out_of_range_or_unread_are_not_taken() {
        let pending = |height: &str, scale: &str| PendingDimensionStyle {
            mark: DimensionMark::Tick,
            text_height: height.to_owned(),
            text_place: DimensionTextPlace::On,
            scale: scale.to_owned(),
            leader_mark: LeaderMark::Arrow,
        };
        assert_eq!(
            pending("3,5", "20")
                .settings()
                .map(|s| (s.text_height_mm, s.scale)),
            Some((3.5, 20.0))
        );
        assert_eq!(pending("0", "50").settings(), None);
        assert_eq!(pending("2.5", "x").settings(), None);
        assert_eq!(pending("2.5", "0.5").settings(), None);
    }
}
