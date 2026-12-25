//! An AI client set up for a Kečup that is gone, told when the window opens
//! (feedback 2026-11-10): after a move to another folder (Manual Alpha to the
//! release), Claude Code still started the deleted `Ketchup.exe` and every
//! Kečup tool failed with "file not found", while Connect AI, which says so
//! and offers the replacement, was never opened. The window now reads the
//! clients once at start-up and asks before writing any of them.

use crate::app::connect_ai::{HarnessAnswer, HarnessWork, mcp_server_command};
use crate::live_bridge::mcp_setup::{HarnessRow, Registration};
use crate::*;

/// Where the start-up check of the AI clients is.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) enum StaleClientCheck {
    /// No check: a window made by a test or a script, not the user's.
    #[default]
    Off,
    /// The user's window, its clients not read yet.
    Due,
    /// The clients at these rows start a program that no longer exists.
    Offered(Vec<usize>),
    /// One inaccessible program, never grouped with confirmed deletions.
    Unverified(usize),
    /// They are being set up to start this Kečup.
    Fixing(Vec<usize>),
    /// Set up; how it went for each.
    Fixed(Vec<usize>),
    /// Nothing to tell, or the user closed it.
    Done,
}

const UNVERIFIED_TITLE: &str = "unverified-ai-title";
const STALE_TITLE: &str = "stale-ai-title";
const FIXED_TITLE: &str = "connect-ai-title";
/// The titles the notice can have.
pub(crate) const STALE_AI_TITLES: [&str; 3] = [UNVERIFIED_TITLE, STALE_TITLE, FIXED_TITLE];

impl KetchupApp {
    /// Puts the notice off as its Later and Close do; false when none is open.
    pub(crate) fn dismiss_stale_ai_clients(&mut self) -> bool {
        let clients = &mut self.live.stale_clients;
        let open = matches!(
            clients,
            StaleClientCheck::Offered(_)
                | StaleClientCheck::Unverified(_)
                | StaleClientCheck::Fixed(_)
        );
        if open {
            *clients = StaleClientCheck::Done;
        }
        open
    }

    pub(crate) fn show_stale_ai_clients(&mut self, context: &egui::Context) {
        if matches!(
            self.live.stale_clients,
            StaleClientCheck::Off | StaleClientCheck::Done
        ) {
            return;
        }
        // Connect AI shares the rows and their work; either takes the answer.
        self.take_harness_answer();
        let server = match mcp_server_command() {
            Ok(server) => server,
            Err(error) => {
                ketchup_rejection::log!("the AI clients are not checked at start-up: {error}");
                self.live.stale_clients = StaleClientCheck::Done;
                return;
            }
        };
        let executable = PathBuf::from(server);
        match std::mem::take(&mut self.live.stale_clients) {
            StaleClientCheck::Off | StaleClientCheck::Done => {}
            StaleClientCheck::Due => self.check_ai_clients(context, &executable),
            StaleClientCheck::Offered(stale) => self.offer_fix(context, stale, &executable),
            StaleClientCheck::Unverified(index) => {
                self.offer_unverified(context, index, &executable)
            }
            StaleClientCheck::Fixing(stale) => {
                self.live.stale_clients = if self.live.harness_work.is_some() {
                    StaleClientCheck::Fixing(stale)
                } else {
                    StaleClientCheck::Fixed(stale)
                };
            }
            StaleClientCheck::Fixed(stale) => self.show_fixed(context, stale),
        }
    }

    /// Read the clients once, unless Connect AI already has; then offer the
    /// fix if any starts a program that is gone.
    fn check_ai_clients(&mut self, context: &egui::Context, executable: &Path) {
        let Some(rows) = &self.live.harnesses else {
            if self.live.harness_work.is_none() {
                let (read, executable) = (self.live.harness_rows, executable.to_owned());
                self.live.harness_work =
                    HarnessWork::start(context, move || HarnessAnswer::Rows(read(&executable)));
            }
            self.live.stale_clients = if self.live.harness_work.is_some() {
                StaleClientCheck::Due
            } else {
                StaleClientCheck::Done
            };
            return;
        };
        let stale: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| starts_a_deleted_program(row))
            .map(|(index, _)| index)
            .collect();
        self.live.stale_clients = if !stale.is_empty() {
            StaleClientCheck::Offered(stale)
        } else if let Some(index) = rows
            .iter()
            .position(|row| matches!(row.registration, Registration::Unknown { .. }))
        {
            StaleClientCheck::Unverified(index)
        } else {
            StaleClientCheck::Done
        };
    }

    fn offer_unverified(&mut self, context: &egui::Context, index: usize, executable: &Path) {
        let Some(row) = self
            .live
            .harnesses
            .as_ref()
            .and_then(|rows| rows.get(index))
            .filter(|row| matches!(row.registration, Registration::Unknown { .. }))
        else {
            self.live.stale_clients = StaleClientCheck::Done;
            return;
        };
        let state = self.harness_state(row);
        let name = row.harness.name();
        let file = row.file.clone();
        let (mut replace, mut later) = (false, false);
        self.notice_window(context, UNVERIFIED_TITLE, |app, ui| {
            ui.strong(name);
            if let Some(file) = file {
                ui.monospace(file.display().to_string());
            }
            ui.label(state);
            ui.label(app.catalog.text("unverified-ai-description"));
            ui.horizontal(|ui| {
                later = ui.button(app.catalog.text("stale-ai-later")).clicked();
                replace = ui
                    .add_enabled(
                        app.live.harness_work.is_none(),
                        egui::Button::new(app.catalog.text("connect-ai-replace")),
                    )
                    .clicked();
            });
        });
        self.live.stale_clients = if replace {
            self.set_up_harnesses(context, &[index], executable);
            StaleClientCheck::Fixing(vec![index])
        } else if later {
            StaleClientCheck::Done
        } else {
            StaleClientCheck::Unverified(index)
        };
    }

    fn offer_fix(&mut self, context: &egui::Context, stale: Vec<usize>, executable: &Path) {
        let lines: Vec<String> = self
            .live
            .harnesses
            .iter()
            .flatten()
            .enumerate()
            .filter(|(index, row)| stale.contains(index) && starts_a_deleted_program(row))
            .filter_map(|(_, row)| match &row.registration {
                Registration::Elsewhere { command, .. } => {
                    Some(format!("{}: {command}", row.harness.name()))
                }
                _ => None,
            })
            .collect();
        // Connect can refresh the shared rows while this offer is open.
        if lines.len() != stale.len() {
            self.live.stale_clients = StaleClientCheck::Done;
            return;
        }
        let (mut fix, mut later) = (false, false);
        self.notice_window(context, STALE_TITLE, |app, ui| {
            ui.label(app.catalog.text("stale-ai-description"));
            for line in &lines {
                ui.monospace(line);
            }
            ui.horizontal(|ui| {
                // Connect AI may be setting a client up; the fix waits for it.
                fix = ui
                    .add_enabled(
                        app.live.harness_work.is_none(),
                        egui::Button::new(app.catalog.text("connect-ai-replace")),
                    )
                    .clicked();
                later = ui.button(app.catalog.text("stale-ai-later")).clicked();
            });
        });
        self.live.stale_clients = if fix {
            self.set_up_harnesses(context, &stale, executable);
            StaleClientCheck::Fixing(stale)
        } else if later {
            StaleClientCheck::Done
        } else {
            StaleClientCheck::Offered(stale)
        };
    }

    /// Which clients now start this Kečup, and why any other could not be set up.
    fn show_fixed(&mut self, context: &egui::Context, stale: Vec<usize>) {
        let rows: Vec<HarnessRow> = self
            .live
            .harnesses
            .iter()
            .flatten()
            .enumerate()
            .filter(|(index, _)| stale.contains(index))
            .map(|(_, row)| row.clone())
            .collect();
        let fixed: Vec<&str> = rows
            .iter()
            .filter(|row| row.registration == Registration::ThisKetchup)
            .map(|row| row.harness.name())
            .collect();
        let mut close = false;
        self.notice_window(context, FIXED_TITLE, |app, ui| {
            if !fixed.is_empty() {
                ui.label(app.catalog.format(
                    "stale-ai-fixed",
                    &BTreeMap::from([("clients", fixed.join(", "))]),
                ));
            }
            for row in rows
                .iter()
                .filter(|row| row.registration != Registration::ThisKetchup)
            {
                let reason = match &row.setup_error {
                    Some(error) => app.catalog.text_because("connect-ai-set-up-failed", error),
                    None => app.harness_state(row),
                };
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("{}: {reason}", row.harness.name()),
                );
            }
            close = ui.button(app.catalog.text("stale-ai-close")).clicked();
        });
        self.live.stale_clients = if close {
            StaleClientCheck::Done
        } else {
            StaleClientCheck::Fixed(stale)
        };
    }

    fn notice_window(
        &mut self,
        context: &egui::Context,
        title: &str,
        content: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        egui::Window::new(self.catalog.text(title))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
            .show(context, |ui| content(self, ui));
    }
}

/// The client's `ketchup` starts a program that is not there any more. One
/// that exists may be another Kečup on purpose and is left to Connect AI.
fn starts_a_deleted_program(row: &HarnessRow) -> bool {
    matches!(
        row.registration,
        Registration::Elsewhere { exists: false, .. }
    )
}

#[cfg(test)]
mod tests {
    use super::StaleClientCheck;
    use crate::KetchupApp;
    use crate::app::connect_ai::HarnessWork;
    use crate::live_bridge::mcp_setup::{Harness, HarnessRow, Registration};
    use eframe::egui;
    use egui_kittest::{Harness as Kittest, kittest::Queryable as _};
    use std::collections::BTreeMap;

    const GONE: &str = r"C:\Users\someone\AppData\Local\Programs\Ketchup Manual Alpha\Ketchup.exe";

    fn row(
        harness: Harness,
        file: Option<std::path::PathBuf>,
        registration: Registration,
    ) -> HarnessRow {
        HarnessRow {
            harness,
            file,
            registration,
            setup_error: None,
        }
    }

    fn gone() -> Registration {
        Registration::Elsewhere {
            command: GONE.to_owned(),
            exists: false,
        }
    }

    /// Frames run after each step: a fixed count, not `run()`'s "until no repaint", which
    /// fails when the model's exact evaluation keeps waking the window for its progress.
    const FRAMES: usize = 4;

    fn window(app: KetchupApp) -> Kittest<'static, KetchupApp> {
        let mut harness = Kittest::builder()
            .with_size(egui::Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        harness.run_steps(FRAMES);
        harness
    }

    /// Frames until no client is being read or set up, and one more for the
    /// notice to follow.
    fn settle(harness: &mut Kittest<'_, KetchupApp>) {
        while let Some(work) = harness.state_mut().live.harness_work.take() {
            // The answer, waited for, goes back for the next frame to take.
            let answer = work
                .answer
                .recv_timeout(std::time::Duration::from_secs(30))
                .expect("the clients' work did not end");
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            sender.send(answer).unwrap();
            harness.state_mut().live.harness_work = Some(HarnessWork { answer: receiver });
            harness.run_steps(FRAMES);
        }
        harness.run_steps(FRAMES);
    }

    #[test]
    fn an_unreachable_program_is_kept_until_the_user_chooses_that_entry() {
        use crate::live_bridge::mcp_setup::Environment;
        let home = tempfile::tempdir().unwrap();
        let env = Environment::in_home(home.path().to_owned());
        #[cfg(windows)]
        let volume = crate::recent_files::presence::drive_not_in_use();
        #[cfg(not(windows))]
        let volume = std::path::Path::new("/media").join(format!("offline-{}", std::process::id()));
        let offline = volume.join("tools/ketchup.exe");
        let this = super::mcp_server_command().unwrap();
        let file = env.config_file(Harness::ClaudeCode).unwrap();
        let entry =
            serde_json::json!({"mcpServers":{"ketchup":{"command":offline,"args":["--mcp"]}}});
        let original = serde_json::json!({
            "mcpServers":{"ketchup":{"command":this,"args":["--mcp"]}},
            "projects":{"alpha":entry,"beta":entry}
        });
        let text = original.to_string();
        std::fs::write(&file, &text).unwrap();
        let mut app = KetchupApp::new();
        app.live.harnesses = Some(env.set_up_installed(std::path::Path::new(&this)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        let catalog = harness.state().catalog.clone();
        let title = catalog.text("unverified-ai-title");
        assert!(
            harness.query_by_label(&title).is_some(),
            "no choice for the unavailable drive"
        );
        harness.get_by_label_contains("alpha");
        harness.get_by_label_contains(offline.to_string_lossy().as_ref());
        harness
            .get_by_label(&catalog.text("stale-ai-later"))
            .click();
        harness.run_steps(FRAMES);
        assert!(harness.query_by_label(&title).is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        harness.state_mut().live.stale_clients = StaleClientCheck::Due;
        harness.run_steps(FRAMES);
        harness
            .get_by_label(&catalog.text("connect-ai-replace"))
            .click();
        harness.run_steps(FRAMES);
        settle(&mut harness);
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            after["projects"]["alpha"]["mcpServers"]["ketchup"]["command"],
            this
        );
        assert_eq!(after["projects"]["beta"], entry);
        assert_eq!(after["mcpServers"], original["mcpServers"]);
    }

    fn starting_a_deleted_kecup(_: &std::path::Path) -> Vec<HarnessRow> {
        vec![
            row(Harness::ClaudeCode, None, gone()),
            row(Harness::Codex, None, Registration::ThisKetchup),
            row(
                Harness::ClaudeDesktop,
                None,
                Registration::Elsewhere {
                    command: r"C:\Tools\other-ketchup.exe".to_owned(),
                    exists: true,
                },
            ),
        ]
    }

    fn all_set_up(_: &std::path::Path) -> Vec<HarnessRow> {
        vec![row(Harness::ClaudeCode, None, Registration::ThisKetchup)]
    }

    #[test]
    fn the_users_window_names_a_client_starting_a_deleted_kecup_and_offers_the_fix() {
        let mut app = KetchupApp::new();
        app.live.harness_rows = starting_a_deleted_kecup;
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        settle(&mut harness);
        let catalog = harness.state().catalog.clone();
        harness.get_by_label(&catalog.text("stale-ai-title"));
        harness.get_by_label(&format!("{}: {GONE}", Harness::ClaudeCode.name()));
        // Another Kečup that exists may be on purpose; only the missing one is named.
        assert!(
            harness
                .query_by_label_contains(r"C:\Tools\other-ketchup.exe")
                .is_none()
        );
        harness.get_by_label(&catalog.text("connect-ai-replace"));
        harness
            .get_by_label(&catalog.text("stale-ai-later"))
            .click();
        harness.run_steps(FRAMES);
        assert_eq!(harness.state().live.stale_clients, StaleClientCheck::Done);
        assert!(
            harness
                .query_by_label(&catalog.text("stale-ai-title"))
                .is_none()
        );
    }

    /// Review 2026-12-23 og, SE-10: Esc closed every window over the model but this one.
    #[test]
    fn escape_over_the_notice_puts_it_off_as_its_button_does() {
        let mut app = KetchupApp::new();
        app.live.harness_rows = starting_a_deleted_kecup;
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        settle(&mut harness);
        let title = harness.state().catalog.text("stale-ai-title");
        let notice = harness.get_by_label(&title).rect().center();
        for (pointer, open) in [(egui::pos2(800.0, 700.0), true), (notice, false)] {
            let moved = egui::Event::PointerMoved(pointer);
            harness.input_mut().events.push(moved);
            harness.run_steps(FRAMES);
            harness.key_press(egui::Key::Escape);
            harness.run_steps(FRAMES);
            assert_eq!(harness.query_by_label(&title).is_some(), open);
        }
        assert_eq!(harness.state().live.stale_clients, StaleClientCheck::Done);
    }

    #[test]
    fn refreshing_a_deleted_command_to_unknown_withdraws_the_bulk_offer() {
        let mut app = KetchupApp::new();
        app.live.harnesses = Some(starting_a_deleted_kecup(std::path::Path::new("")));
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        let replace = harness.state().catalog.text("connect-ai-replace");
        harness.get_by_label(&replace);
        harness.state_mut().live.harnesses.as_mut().unwrap()[0].registration =
            Registration::Unknown {
                command: GONE.to_owned(),
                project: None,
            };
        harness.run_steps(FRAMES);
        assert!(harness.query_by_label(&replace).is_none());
        assert!(harness.state().live.harness_work.is_none());
    }

    #[test]
    fn nothing_is_shown_when_every_client_starts_a_kecup_that_exists() {
        let mut app = KetchupApp::new();
        app.live.harness_rows = all_set_up;
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        settle(&mut harness);
        assert_eq!(harness.state().live.stale_clients, StaleClientCheck::Done);
        let catalog = harness.state().catalog.clone();
        assert!(
            harness
                .query_by_label(&catalog.text("stale-ai-title"))
                .is_none()
        );
    }

    /// A window made by a test or a script reads no client and asks nothing.
    #[test]
    fn a_window_not_made_for_the_user_reads_no_client() {
        let mut app = KetchupApp::new();
        app.live.harness_rows = starting_a_deleted_kecup;
        let mut harness = window(app);
        harness.run_steps(FRAMES);
        assert!(harness.state().live.harness_work.is_none());
        assert!(harness.state().live.harnesses.is_none());
        let catalog = harness.state().catalog.clone();
        assert!(
            harness
                .query_by_label(&catalog.text("stale-ai-title"))
                .is_none()
        );
    }

    /// The fix writes the client's file to start this Kečup, nothing else of
    /// it, and says to restart the client.
    #[test]
    fn the_fix_points_the_client_at_this_kecup_and_says_to_restart_it() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("mcp_servers.json");
        let other = serde_json::json!({"command": "python", "args": ["other.py"]});
        std::fs::write(
            &config,
            serde_json::to_vec(&serde_json::json!({"mcpServers": {
                "ketchup": {"command": GONE, "args": ["--mcp"]},
                "other": other,
            }}))
            .unwrap(),
        )
        .unwrap();
        let mut app = KetchupApp::new();
        app.live.harnesses = Some(vec![row(Harness::Supervisor, Some(config.clone()), gone())]);
        app.live.stale_clients = StaleClientCheck::Due;
        let mut harness = window(app);
        let catalog = harness.state().catalog.clone();
        harness
            .get_by_label(&catalog.text("connect-ai-replace"))
            .click();
        harness.run_steps(FRAMES);
        settle(&mut harness);
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
        let command = written["mcpServers"]["ketchup"]["command"]
            .as_str()
            .unwrap();
        assert_ne!(command, GONE);
        assert!(std::path::Path::new(command).is_file(), "{command}");
        assert_eq!(written["mcpServers"]["other"], other);
        assert_eq!(
            harness.state().live.harnesses.as_ref().unwrap()[0].registration,
            Registration::ThisKetchup
        );
        let fixed = catalog.format(
            "stale-ai-fixed",
            &BTreeMap::from([("clients", Harness::Supervisor.name().to_owned())]),
        );
        harness.get_by_label(&fixed);
        harness
            .get_by_label(&catalog.text("stale-ai-close"))
            .click();
        harness.run_steps(FRAMES);
        assert_eq!(harness.state().live.stale_clients, StaleClientCheck::Done);
    }
}
