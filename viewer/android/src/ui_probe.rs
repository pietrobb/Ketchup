//! Development builds only (feature `ui-probe`): writes the controls the
//! Viewer laid out — kind, label, text, state and place on the screen in
//! pixels — and what it shows to `ui-tree.txt` beside the pushed package, so
//! `viewer/android/tests/customer_steps.py` taps controls by name through
//! adb and reads what came of it. Off in the Viewer customers install.
//!
//! egui keeps the label of each widget only in debug builds with its
//! interactive-widgets debug switch on, and paints that debug view at the end
//! of the pass: the switch is on while the Viewer lays out and off again
//! before the pass ends, so nothing extra is drawn. eframe offers AccessKit
//! on Android only with GameActivity; the Viewer is a NativeActivity.

use eframe::egui;

pub(crate) struct UiProbe {
    path: std::path::PathBuf,
    written: String,
}

impl UiProbe {
    pub(crate) fn new(dir: &std::path::Path) -> Self {
        Self {
            path: dir.join("ui-tree.txt"),
            written: String::new(),
        }
    }

    /// Before the Viewer lays out: egui records each widget's label.
    pub(crate) fn begin(ctx: &egui::Context) {
        ctx.style_mut(|style| style.debug.show_interactive_widgets = true);
    }

    /// After the Viewer laid out: writes what it laid out when that changed,
    /// replacing the file whole so adb never reads half of it.
    pub(crate) fn write(&mut self, ctx: &egui::Context, app: &ketchup_viewer::app::ViewerApp) {
        ctx.style_mut(|style| style.debug.show_interactive_widgets = false);
        let widgets = ctx.viewport(|viewport| {
            let widgets = &viewport.this_pass.widgets;
            widgets
                .layers()
                .flat_map(|(layer, rects)| rects.iter().map(move |rect| (*layer, rect)))
                .filter_map(|(layer, rect)| Some((layer, *rect, widgets.info(rect.id)?.clone())))
                .collect::<Vec<_>>()
        });
        let pixels_per_point = ctx.pixels_per_point();
        let mut lines: Vec<String> = widgets
            .into_iter()
            .filter_map(|(layer, rect, info)| {
                let rect = ctx
                    .layer_transform_to_global(layer)
                    .map_or(rect, |transform| rect.transform(transform));
                line(&rect, pixels_per_point, &info)
            })
            .collect();
        lines.sort();
        lines.dedup();
        let text = format!("{}\n{}\n", status(app), lines.join("\n"));
        if text == self.written {
            return;
        }
        let temporary = self.path.with_extension("tmp");
        match std::fs::write(&temporary, &text)
            .and_then(|()| std::fs::rename(&temporary, &self.path))
        {
            Ok(()) => self.written = text,
            Err(error) => log::error!("Writing {} failed: {error}", self.path.display()),
        }
    }
}

/// `status components=N scenes=N comments=N notes=N dimensions=N unsaved=B error=CODE`.
fn status(app: &ketchup_viewer::app::ViewerApp) -> String {
    // Nothing opened yet: no components, scenes or comments.
    let [components, scenes, comments] = app.opened_counts().unwrap_or([0; 3]);
    let drawn = app.drawn();
    format!(
        "status components={components} scenes={scenes} comments={comments} notes={} dimensions={} unsaved={} error={}",
        drawn.notes,
        drawn.dimensions,
        app.has_unsaved_comments(),
        app.error().map_or("none", |error| error.code()),
    )
}

/// `y0 x0 y1 x1<TAB>kind<TAB>label<TAB>text<TAB>hint<TAB>flags`, pixels, for a
/// widget with a label, a text or a hint: the part of it on screen, flagged
/// `clipped` when a scroll area cuts it, or all of it flagged `hidden` when
/// none of it shows.
fn line(
    widget: &egui::WidgetRect,
    pixels_per_point: f32,
    info: &egui::WidgetInfo,
) -> Option<String> {
    if !widget.rect.is_positive()
        || (info.label.is_none() && info.current_text_value.is_none() && info.hint_text.is_none())
    {
        return None;
    }
    let mut flags = Vec::new();
    let rect = if !widget.interact_rect.is_positive() {
        flags.push("hidden");
        widget.rect
    } else {
        if widget.interact_rect != widget.rect {
            flags.push("clipped");
        }
        widget.interact_rect
    } * pixels_per_point;
    match (info.typ, info.selected) {
        (egui::WidgetType::Checkbox, Some(true)) => flags.push("on"),
        (egui::WidgetType::Checkbox, Some(false)) => flags.push("off"),
        (_, Some(true)) => flags.push("selected"),
        _ => {}
    }
    if !info.enabled {
        flags.push("disabled");
    }
    let clean = |text: &Option<String>| text.as_deref().unwrap_or("").replace(['\t', '\n'], " ");
    Some(format!(
        "{:05.0} {:05.0} {:05.0} {:05.0}\t{:?}\t{}\t{}\t{}\t{}",
        rect.min.y,
        rect.min.x,
        rect.max.y,
        rect.max.x,
        info.typ,
        clean(&info.label),
        clean(&info.current_text_value),
        clean(&info.hint_text),
        flags.join(" "),
    ))
}
