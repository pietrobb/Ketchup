//! File > Print window to PDF (Peťo 2026-12-08, bod 14): two clicks mark a window on the
//! drawings seen from above, a dialog takes the paper (A4 to A0 upright or across, or a
//! size of one's own) and the scale, and the window is written to a PDF at that scale,
//! centred on one sheet, with each line's weight and linetype
//! ([`ketchup_model::underlay::print`]). A window larger at the scale than the paper is
//! refused with its size, never folded.

use crate::app::drawing_sheet_export::{drawing_sheet_target, publish_drawing_sheet};
use crate::*;
use ketchup_model::sheet_pdf::{Page, PdfInfo, pages_pdf};
use ketchup_model::underlay::print::{
    PAPER_FORMATS, PrintWindow, PrintWindowError, PrintedDrawing, print_window,
};

/// The paper format chosen past the A formats: a size of one's own.
pub(crate) const CUSTOM_FORMAT: usize = PAPER_FORMATS.len();
/// The sides a paper of one's own may have, in millimetres: a PDF page reaches 200 inches.
const PAPER_SIDES_MM: std::ops::RangeInclusive<f64> = 10.0..=5000.0;
/// The scales offered, 1 : 1 to 1 : 10 000.
const SCALES: std::ops::RangeInclusive<f64> = 1.0..=10_000.0;

/// The Print window dialog: the window marked, the choices as being made, the numbers as
/// typed.
#[derive(Clone, Debug)]
pub(crate) struct PendingPrintWindow {
    /// Two opposite corners in the document, in millimetres.
    pub(crate) corners_mm: [[f64; 2]; 2],
    /// An index of [`PAPER_FORMATS`], or [`CUSTOM_FORMAT`].
    pub(crate) format: usize,
    pub(crate) landscape: bool,
    pub(crate) custom_width: String,
    pub(crate) custom_height: String,
    /// N of 1 : N.
    pub(crate) scale: String,
    pub(crate) monochrome: bool,
}

/// `text` as a number within `range`, with a decimal comma or point.
fn number_in(text: &str, range: &std::ops::RangeInclusive<f64>) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| range.contains(value))
}

impl PendingPrintWindow {
    /// The paper's width and height; `None` while a side typed is not one offered.
    pub(crate) fn paper_mm(&self) -> Option<[f64; 2]> {
        let [short, long] = match PAPER_FORMATS.get(self.format) {
            Some((_, size)) => *size,
            None => {
                return Some([
                    number_in(&self.custom_width, &PAPER_SIDES_MM)?,
                    number_in(&self.custom_height, &PAPER_SIDES_MM)?,
                ]);
            }
        };
        Some(if self.landscape {
            [long, short]
        } else {
            [short, long]
        })
    }

    /// What is printed; `None` while a number typed is not one offered.
    pub(crate) fn window(&self) -> Option<PrintWindow> {
        Some(PrintWindow {
            corners_mm: self.corners_mm,
            paper_mm: self.paper_mm()?,
            scale: number_in(&self.scale, &SCALES)?,
            monochrome: self.monochrome,
        })
    }

    /// The smallest A format the window fits at the scale, upright or across as it is
    /// wider or taller; A0 when none does.
    fn fit_format(&mut self) {
        let Some(scale) = number_in(&self.scale, &SCALES) else {
            return;
        };
        let [a, b] = self.corners_mm;
        let on_paper = [(a[0] - b[0]).abs() / scale, (a[1] - b[1]).abs() / scale];
        self.landscape = on_paper[0] > on_paper[1];
        let needed = [on_paper[0].min(on_paper[1]), on_paper[0].max(on_paper[1])];
        self.format = PAPER_FORMATS
            .iter()
            .position(|(_, [short, long])| needed[0] <= *short && needed[1] <= *long)
            .unwrap_or(PAPER_FORMATS.len() - 1);
    }
}

impl KetchupApp {
    /// The Print window tool taken up: the next two clicks mark the window.
    pub(crate) fn begin_print_window(&mut self) {
        self.gesture.print_window_from = None;
        self.status_key = "status-print-window-first";
    }

    /// A click of the Print window tool at `pointer`: the first marks one corner, the
    /// second the opposite one and opens the dialog.
    pub(crate) fn click_print_window(&mut self, pointer: Pos2, rect: Rect) {
        let Some(point) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        let Some(first) = self.gesture.print_window_from.take() else {
            self.gesture.print_window_from = Some(point);
            self.status_key = "status-print-window-second";
            return;
        };
        self.active_tool = ActiveTool::Select;
        self.status_key = "status-ready";
        self.open_print_window([[first.x, first.y], [point.x, point.y]]);
    }

    /// While the Print window tool has its first corner, the window up to the pointer.
    pub(crate) fn paint_print_window_preview(&self, painter: &egui::Painter, rect: Rect) {
        if self.active_tool != ActiveTool::PrintWindow {
            return;
        }
        let (Some(first), Some(pointer)) = (self.gesture.print_window_from, self.hover.pointer)
        else {
            return;
        };
        painter.rect_stroke(
            Rect::from_two_pos(self.project(first, rect), pointer).intersect(rect),
            0.0,
            Stroke::new(1.5_f32, Color32::from_rgb(94, 183, 235)),
            egui::StrokeKind::Inside,
        );
    }

    /// Opens the Print window dialog on the window between `corners_mm`, at the scale new
    /// dimensions are drawn for, on the smallest A format it fits.
    pub(crate) fn open_print_window(&mut self, corners_mm: [[f64; 2]; 2]) {
        let scale = self.window.dimension.scale;
        let scale = match self.window.decimal {
            crate::length_input::DecimalSeparator::Comma => scale.to_string().replace('.', ","),
            crate::length_input::DecimalSeparator::Point => scale.to_string(),
        };
        let mut pending = PendingPrintWindow {
            corners_mm,
            format: 0,
            landscape: false,
            custom_width: "1000".to_owned(),
            custom_height: "500".to_owned(),
            scale,
            monochrome: true,
        };
        pending.fit_format();
        self.modal.open(pending);
    }

    /// The sheet `window` prints of the shown drawings lying flat, on their shown layers.
    pub(crate) fn print_window_page(&self, window: &PrintWindow) -> Result<Page, PrintWindowError> {
        let snapshot = self.document.current();
        let shown = |tag| snapshot.tag(tag).is_some_and(|tag| tag.visible());
        let kept = snapshot
            .underlays()
            .filter(|underlay| shown(underlay.tag) && underlay.lies_flat())
            .filter_map(|underlay| {
                let lines = self.cached_underlay_lines(underlay)?;
                let world = underlay.world_transform();
                let at = |x, y| {
                    let point = transform_model_point(world, Vec3::new(x, y, 0.0));
                    [point.x, point.y]
                };
                let (origin, along_x, along_y) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
                let to_document = [
                    [along_x[0] - origin[0], along_y[0] - origin[0], origin[0]],
                    [along_x[1] - origin[1], along_y[1] - origin[1], origin[1]],
                ];
                let layers = underlay.layers.iter().map(|layer| shown(layer.tag));
                Some((lines, to_document, layers.collect::<Vec<_>>()))
            })
            .collect::<Vec<_>>();
        let drawings = kept
            .iter()
            .map(|(lines, to_document, shown_layers)| PrintedDrawing {
                lines,
                to_document: *to_document,
                shown_layers: shown_layers.clone(),
            })
            .collect::<Vec<_>>();
        print_window(&drawings, window)
    }

    /// The window `pending` marks printed to a PDF where the user chooses; false when it
    /// was not written, the digest saying why.
    pub(crate) fn write_print_window(&mut self, pending: &PendingPrintWindow) -> bool {
        let Some(window) = pending.window() else {
            return false;
        };
        let page = match self.print_window_page(&window) {
            Ok(page) => page,
            Err(error) => {
                self.digest = self.print_window_error_text(&error);
                return false;
            }
        };
        let Some(path) = self.choose_export_path("pdf") else {
            return false;
        };
        let title = match path.file_stem() {
            Some(stem) => stem.to_string_lossy().into_owned(),
            None => String::new(),
        };
        let bytes = pages_pdf(
            &[&page],
            &PdfInfo {
                title,
                ..PdfInfo::default()
            },
        );
        let written = drawing_sheet_target(&path)
            .and_then(|replacing| publish_drawing_sheet(&path, &bytes, replacing.as_deref()));
        let path_text = path.display().to_string();
        let ok = written.is_ok();
        self.digest = match written {
            Ok(()) => self.catalog.format(
                "digest-print-window-written",
                &BTreeMap::from([
                    ("path", path_text),
                    ("width", format!("{:.0}", window.paper_mm[0])),
                    ("height", format!("{:.0}", window.paper_mm[1])),
                    ("scale", format!("{}", window.scale)),
                ]),
            ),
            Err(error) => self.catalog.format(
                "error-print-window",
                &BTreeMap::from([("path", path_text), ("reason", error.to_string())]),
            ),
        };
        ok
    }

    fn print_window_error_text(&self, error: &PrintWindowError) -> String {
        match error {
            PrintWindowError::LargerThanPaper {
                on_paper_mm,
                paper_mm,
            } => self.catalog.format(
                "digest-print-window-too-large",
                &BTreeMap::from([
                    ("width", format!("{:.0}", on_paper_mm[0])),
                    ("height", format!("{:.0}", on_paper_mm[1])),
                    ("paper-width", format!("{:.0}", paper_mm[0])),
                    ("paper-height", format!("{:.0}", paper_mm[1])),
                ]),
            ),
            PrintWindowError::Empty => self.catalog.text("digest-print-window-empty"),
            PrintWindowError::NoArea | PrintWindowError::NoScale | PrintWindowError::NoPaper => {
                self.catalog.text("digest-print-window-no-area")
            }
        }
    }

    pub(crate) fn show_print_window_dialog(&mut self, context: &egui::Context) {
        let Some(mut edited) = self.modal.get::<PendingPrintWindow>().cloned() else {
            return;
        };
        let mut open = true;
        let mut print = false;
        let mut close = false;
        egui::Window::new(self.catalog.text("dialog-print-window-title"))
            .id(egui::Id::new("print-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(self.catalog.text("dialog-print-window-paper"));
                ui.horizontal_wrapped(|ui| {
                    for (index, (name, _)) in PAPER_FORMATS.iter().enumerate() {
                        ui.radio_value(&mut edited.format, index, *name);
                    }
                    ui.radio_value(
                        &mut edited.format,
                        CUSTOM_FORMAT,
                        self.catalog.text("dialog-print-window-custom"),
                    );
                });
                if edited.format == CUSTOM_FORMAT {
                    for (key, text) in [
                        ("dialog-print-window-width", &mut edited.custom_width),
                        ("dialog-print-window-height", &mut edited.custom_height),
                    ] {
                        labeled_field(ui, &self.catalog.text(key), text);
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.radio_value(
                            &mut edited.landscape,
                            false,
                            self.catalog.text("dialog-print-window-portrait"),
                        );
                        ui.radio_value(
                            &mut edited.landscape,
                            true,
                            self.catalog.text("dialog-print-window-landscape"),
                        );
                    });
                }
                labeled_field(
                    ui,
                    &self.catalog.text("dialog-print-window-scale"),
                    &mut edited.scale,
                );
                ui.checkbox(
                    &mut edited.monochrome,
                    self.catalog.text("dialog-print-window-monochrome"),
                );
                let window = edited.window();
                if let Some(window) = &window {
                    let on_paper = window.on_paper_mm();
                    ui.label(self.catalog.format(
                        "dialog-print-window-size",
                        &BTreeMap::from([
                            ("width", format!("{:.0}", on_paper[0])),
                            ("height", format!("{:.0}", on_paper[1])),
                            ("paper-width", format!("{:.0}", window.paper_mm[0])),
                            ("paper-height", format!("{:.0}", window.paper_mm[1])),
                        ]),
                    ));
                }
                ui.horizontal(|ui| {
                    print = ui
                        .add_enabled(
                            window.is_some(),
                            egui::Button::new(self.catalog.text("dialog-print-window-save")),
                        )
                        .clicked();
                    close = ui
                        .button(self.catalog.text("dialog-print-window-cancel"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingPrintWindow>() {
            *pending = edited.clone();
        }
        if print && self.write_print_window(&edited) {
            close = true;
        }
        if close || !open {
            self.modal.close::<PendingPrintWindow>();
        }
    }
}

/// A line of `label` and a short text field for a number, which a screen reader finds by
/// the label.
fn labeled_field(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        let input = ui.add(egui::TextEdit::singleline(text).desired_width(60.0));
        input.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(corners_mm: [[f64; 2]; 2], scale: &str) -> PendingPrintWindow {
        let mut pending = PendingPrintWindow {
            corners_mm,
            format: 0,
            landscape: false,
            custom_width: "1000".to_owned(),
            custom_height: "500".to_owned(),
            scale: scale.to_owned(),
            monochrome: true,
        };
        pending.fit_format();
        pending
    }

    #[test]
    fn the_smallest_a_format_the_window_fits_is_chosen_across_or_upright() {
        // 10 × 5 m at 1:50 is 200 × 100 mm: A4 across.
        let wide = pending([[0.0, 0.0], [10_000.0, 5_000.0]], "50");
        assert_eq!((wide.format, wide.landscape), (0, true));
        assert_eq!(wide.paper_mm(), Some([297.0, 210.0]));
        // 12 × 20 m at 1:50 is 240 × 400 mm: A3 upright.
        let tall = pending([[0.0, 0.0], [12_000.0, 20_000.0]], "50");
        assert_eq!((tall.format, tall.landscape), (1, false));
        // 100 × 60 m at 1:50 is 2000 × 1200 mm: past A0, A0 is offered.
        let huge = pending([[0.0, 0.0], [100_000.0, 60_000.0]], "50,0");
        assert_eq!(huge.format, PAPER_FORMATS.len() - 1);
    }

    #[test]
    fn a_paper_of_ones_own_and_numbers_typed_are_read() {
        let mut custom = pending([[0.0, 0.0], [1000.0, 1000.0]], "1:5");
        assert_eq!(custom.window(), None, "1:5 is not a number");
        custom.scale = "25".to_owned();
        custom.format = CUSTOM_FORMAT;
        custom.custom_width = "914,4".to_owned();
        assert_eq!(custom.paper_mm(), Some([914.4, 500.0]));
        assert_eq!(custom.window().map(|window| window.scale), Some(25.0));
        custom.custom_height = "0".to_owned();
        assert_eq!(custom.window(), None);
    }
}
