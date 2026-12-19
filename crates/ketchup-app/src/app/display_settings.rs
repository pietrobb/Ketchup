//! How the window looks, kept between starts in `display.txt` beside the
//! user's other settings: the color scheme and how light the drawing area is
//! in each one, whether Ortho is on, whether the lines of drawings are as wide as
//! their weights, and the style new dimensions are drawn in. A value this window cannot
//! read is left at
//! its default, and a key it does not know kept.

use crate::KetchupApp;
use crate::recent_files::user_settings::SettingsFile;
use crate::theme::ThemeKind;
use eframe::egui;
use std::collections::BTreeMap;

const FILE_NAME: &str = "display.txt";
const THEME: &str = "theme";
/// The brightness of the drawing area of each theme, by [`ThemeKind::index`].
const BACKGROUND: [&str; 4] = [
    "background-graphite",
    "background-paper",
    "background-blueprint",
    "background-ketchup",
];
const BRIGHTNESS: std::ops::RangeInclusive<i8> = -100..=100;
/// Whether Ortho is on (bod 7), `true` or `false`.
const ORTHO: &str = "ortho";
/// Whether the lines of drawings are as wide as their real weights (bod 6).
const LINEWEIGHTS: &str = "lineweights";
const THIN_BLACK_EDGES: &str = "thin-black-edges";

/// The user's file of display choices, when the platform names a folder for it.
pub(crate) fn of_user() -> Option<SettingsFile> {
    SettingsFile::of_user_named(FILE_NAME)
}

/// The last `true` or `false` kept under `key`; `None` for none or another word.
fn kept_flag(file: &SettingsFile, key: &str) -> Option<bool> {
    match file.values(key).pop()?.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// The stable name of a color scheme, e.g. "paper".
fn theme_name(theme: ThemeKind) -> &'static str {
    theme.label_key().trim_start_matches("theme-")
}

impl KetchupApp {
    /// Each key of the display choices and its value as kept.
    fn display_keyed(&self) -> Vec<(&'static str, String)> {
        let mut keyed = vec![(THEME, theme_name(self.window.theme).to_owned())];
        keyed.extend(
            BACKGROUND
                .into_iter()
                .zip(self.window.background_brightness)
                .map(|(key, percent)| (key, percent.to_string())),
        );
        keyed.push((ORTHO, self.window.ortho.to_string()));
        keyed.push((LINEWEIGHTS, self.window.lineweights.to_string()));
        keyed.push((THIN_BLACK_EDGES, self.window.thin_black_edges.to_string()));
        keyed.extend(self.window.dimension.keyed());
        keyed
    }

    /// Takes the display choices kept in `file` and keeps them there from now on.
    pub(crate) fn keep_display_settings_in(&mut self, file: SettingsFile) {
        if let Some(theme) = file.values(THEME).pop().and_then(|kept| {
            ThemeKind::ALL
                .into_iter()
                .find(|theme| theme_name(*theme) == kept.trim())
        }) {
            self.window.theme = theme;
        }
        for (key, percent) in BACKGROUND
            .into_iter()
            .zip(&mut self.window.background_brightness)
        {
            if let Some(kept) = file
                .values(key)
                .pop()
                .and_then(|kept| kept.trim().parse::<i8>().ok())
                .filter(|kept| BRIGHTNESS.contains(kept))
            {
                *percent = kept;
            }
        }
        if let Some(ortho) = kept_flag(&file, ORTHO) {
            self.window.ortho = ortho;
        }
        if let Some(lineweights) = kept_flag(&file, LINEWEIGHTS) {
            self.window.lineweights = lineweights;
        }
        self.window.thin_black_edges = kept_flag(&file, THIN_BLACK_EDGES) == Some(true);
        self.window.dimension.read_from(&file);
        self.window.display_saving.kept = self.display_keyed();
        self.window.display_settings = Some(file);
    }

    /// How much lighter (positive) or darker the drawing area is than the
    /// theme shown paints it, in percent.
    #[must_use]
    pub fn background_brightness(&self) -> i8 {
        self.window.background_brightness[self.window.theme.index()]
    }

    /// Make the drawing area of the theme shown lighter (positive `percent`)
    /// or darker, up to 100; the other themes keep theirs.
    pub fn set_background_brightness(&mut self, percent: i8) {
        let percent = percent.clamp(*BRIGHTNESS.start(), *BRIGHTNESS.end());
        self.window.background_brightness[self.window.theme.index()] = percent;
        self.remember_display_settings();
    }

    /// The View menu's slider of how light the drawing area is.
    pub(super) fn background_brightness_slider(&mut self, ui: &mut egui::Ui) {
        let label = self.catalog.text("view-background-brightness");
        let mut percent = self.background_brightness();
        let palette = self.palette();
        // Peťo #16414 bod 3: egui paints the rail in the color the menu is painted in, so
        // it showed nothing to slide along.
        let slider = ui
            .scope(|ui| {
                ui.visuals_mut().widgets.inactive.bg_fill = palette.faint;
                ui.add(
                    egui::Slider::new(&mut percent, BRIGHTNESS)
                        .step_by(5.0)
                        .trailing_fill(true)
                        .text(&label),
                )
            })
            .inner;
        if slider.changed() {
            self.set_background_brightness(percent);
        }
    }

    /// Keep the display choices for the next start, on a worker.
    pub(super) fn remember_display_settings(&mut self) {
        let keyed = self.display_keyed();
        self.window.display_saving.keep(
            self.window.display_settings.as_ref(),
            &keyed,
            self.file.activity.context.clone(),
        );
    }

    /// Once the worker keeping the display choices is done, tells the digest
    /// when they could not be kept, and keeps them again if they changed.
    pub(super) fn poll_display_saving(&mut self) {
        if let Some(done) = self.window.display_saving.done(false) {
            self.display_kept(done);
        }
    }

    fn display_kept(&mut self, (saved, again): (std::io::Result<()>, bool)) {
        if let Err(error) = saved {
            self.digest = self.catalog.format(
                "digest-display-not-remembered",
                &BTreeMap::from([("error", error.to_string())]),
            );
        }
        if again {
            self.remember_display_settings();
        }
    }

    /// Waits for the worker keeping the display choices, and for the one
    /// keeping them again after it.
    #[cfg(test)]
    pub(crate) fn display_saved(&mut self) {
        while let Some(done) = self.window.display_saving.done(true) {
            self.display_kept(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Peťo Brieda 2026-12-08, point 2: the color scheme went back to
    /// Graphite at each start.
    #[test]
    fn the_color_scheme_is_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut first = KetchupApp::new();
        first.keep_display_settings_in(file.clone());
        assert_eq!(first.theme(), ThemeKind::Graphite);
        first.set_theme(ThemeKind::Blueprint);
        first.display_saved();
        assert_eq!(file.values(THEME), ["blueprint"]);

        let mut second = KetchupApp::new();
        second.keep_display_settings_in(file.clone());
        assert_eq!(second.theme(), ThemeKind::Blueprint);

        std::fs::write(folder.path().join(FILE_NAME), "theme=neon\nfuture=1\n").unwrap();
        let mut third = KetchupApp::new();
        third.keep_display_settings_in(file.clone());
        assert_eq!(third.theme(), ThemeKind::Graphite, "unread is the default");
        third.set_theme(ThemeKind::Paper);
        third.display_saved();
        assert_eq!(file.values(THEME), ["paper"]);
        assert_eq!(
            file.values("future"),
            ["1"],
            "a key it does not know is kept"
        );
    }

    /// Peťo Brieda 2026-12-08, point 3.
    #[test]
    fn the_background_brightness_of_each_scheme_is_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut first = KetchupApp::new();
        first.keep_display_settings_in(file.clone());
        first.set_background_brightness(30);
        first.set_theme(ThemeKind::Paper);
        first.set_background_brightness(-120);
        first.display_saved();
        assert_eq!(file.values("background-graphite"), ["30"]);
        assert_eq!(file.values("background-paper"), ["-100"], "clamped");
        assert!(
            file.values("background-blueprint").is_empty(),
            "a scheme left as it was is not written"
        );

        let mut second = KetchupApp::new();
        second.keep_display_settings_in(file.clone());
        assert_eq!(second.background_brightness(), -100);
        second.set_theme(ThemeKind::Graphite);
        assert_eq!(second.background_brightness(), 30);
        // Its worker keeping the switch must not overwrite the file written below.
        second.display_saved();

        std::fs::write(
            folder.path().join(FILE_NAME),
            "background-graphite=500\nbackground-ketchup=x\nbackground-paper=-15\n",
        )
        .unwrap();
        let mut third = KetchupApp::new();
        third.keep_display_settings_in(file);
        assert_eq!(
            third.background_brightness(),
            0,
            "out of range is the default"
        );
        third.set_theme(ThemeKind::Ketchup);
        assert_eq!(third.background_brightness(), 0, "unread is the default");
        third.set_theme(ThemeKind::Paper);
        assert_eq!(third.background_brightness(), -15);
    }

    /// Peťo #16414, point 3 (attachment 26340): the brightness slider of the View menu
    /// showed no rail, its rail painted in the menu's own color; in every scheme it shows
    /// one now.
    #[test]
    fn the_brightness_slider_shows_its_rail_in_every_scheme() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let differs = |a: egui::Color32, b: egui::Color32| {
            let [a, b] = [a, b].map(|color| color.to_array().map(i16::from));
            (0..3).map(|at| (a[at] - b[at]).abs()).max().unwrap_or(0) >= 40
        };
        for kind in ThemeKind::ALL {
            let mut harness = super::super::underlay_transform_tests::shell();
            harness.state_mut().set_theme(kind);
            harness.run();
            let view = harness.state().catalog.text("menu-view");
            harness.get_by_role_and_label(Role::Button, &view).click();
            harness.run();
            let label = harness.state().catalog.text("view-background-brightness");
            let slider = harness
                .get_by_role_and_label(Role::Slider, &label)
                .rect()
                .expand(2.0);
            let surface = crate::theme::Palette::of(kind).surface;
            let rails = (harness.output().shapes.iter())
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if slider.contains_rect(rect.rect)
                            && rect.rect.width() > 40.0
                            && rect.rect.height() <= 8.0 =>
                    {
                        Some(rect.fill)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(!rails.is_empty(), "{kind:?}: no rail painted");
            assert!(
                rails.iter().any(|fill| differs(*fill, surface)),
                "{kind:?}: the rail {rails:?} is the menu's {surface:?}"
            );
        }
    }

    /// Peťo Brieda 2026-12-08, point 7: Ortho stays as it was left.
    #[test]
    fn ortho_is_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut first = KetchupApp::new();
        first.keep_display_settings_in(file.clone());
        first.set_ortho(true);
        first.display_saved();
        assert_eq!(file.values(ORTHO), ["true"]);

        let mut second = KetchupApp::new();
        second.keep_display_settings_in(file.clone());
        assert!(second.ortho());

        std::fs::write(folder.path().join(FILE_NAME), "ortho=maybe\n").unwrap();
        let mut third = KetchupApp::new();
        third.keep_display_settings_in(file);
        assert!(!third.ortho(), "unread is the default");
    }

    #[test]
    fn thin_black_edges_are_a_display_choice_not_a_document_edit() {
        use egui_kittest::kittest::Queryable as _;
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut app = KetchupApp::new();
        app.keep_display_settings_in(file.clone());
        let digest = app.canonical_digest();
        let mut h = super::super::underlay_transform_tests::shell_of(app);
        for on in [true, false] {
            let view = h.state().catalog.text("menu-view");
            h.get_by_label(&view).click();
            h.run();
            h.query_by_label("Thin black edges (1 px)")
                .expect("View menu switch")
                .click();
            h.run();
            h.state_mut().display_saved();
            assert_eq!(h.state().canonical_digest(), digest);
            assert!(h.state().lineweights());
            let mut reopened = KetchupApp::new();
            reopened.keep_display_settings_in(file.clone());
            for mode in [
                crate::ProjectionMode::Parallel,
                crate::ProjectionMode::Perspective,
            ] {
                reopened.camera.projection_mode = mode;
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
                let (_, edges) = reopened.projected_faces_and_edges(rect);
                assert!(!edges.is_empty());
                let ctx = egui::Context::default();
                ctx.set_pixels_per_point(2.0);
                let output = ctx.run(Default::default(), |ctx| {
                    reopened.paint_projected_edges(
                        &ctx.layer_painter(egui::LayerId::background()),
                        &edges,
                    );
                });
                let egui::Shape::LineSegment { stroke, .. } = output.shapes[0].shape else {
                    panic!("expected edge")
                };
                assert_eq!(stroke.color == egui::Color32::BLACK, on);
                assert_eq!(stroke.width, if on { 0.5 } else { 1.25 });
            }
            h.key_press(egui::Key::Escape);
            h.step();
        }
    }

    /// Peťo Brieda 2026-12-08, point 6: lineweights stay shown or not as they were left.
    #[test]
    fn lineweights_shown_are_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut first = KetchupApp::new();
        first.keep_display_settings_in(file.clone());
        assert!(first.lineweights());
        first.set_lineweights(false);
        first.display_saved();
        assert_eq!(file.values(LINEWEIGHTS), ["false"]);

        let mut second = KetchupApp::new();
        second.keep_display_settings_in(file.clone());
        assert!(!second.lineweights());

        std::fs::write(folder.path().join(FILE_NAME), "lineweights=thin\n").unwrap();
        let mut third = KetchupApp::new();
        third.keep_display_settings_in(file);
        assert!(third.lineweights(), "unread is the default");
    }

    #[test]
    fn a_color_scheme_not_kept_is_told() {
        let mut app = KetchupApp::new();
        app.window.display_saving.worker = Some(std::thread::spawn(|| {
            Err(std::io::Error::other("the disk is full"))
        }));
        app.display_saved();
        assert!(app.digest.contains("the disk is full"), "{}", app.digest);
    }
}
