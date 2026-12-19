//! "Connect AI": Kečup has no built-in chat. Any MCP client (Claude Code,
//! Codex, …) starts `ketchup --mcp` and drives this window after the user
//! approves it here; this section shows the status, what each known client
//! (Claude Code, Codex, Claude Desktop, Supervisor) starts as `ketchup` with a
//! Connect button that writes its configuration, and, folded away, the set-up
//! to copy into any other client.

use crate::live_bridge::mcp_setup::{Environment, Harness, HarnessRow, Registration, entry_point};
use crate::*;

impl KetchupApp {
    pub(crate) fn show_connect_ai(&mut self, ui: &mut egui::Ui) {
        section_header(ui, self.palette(), &self.catalog.text("connect-ai-title"));
        ui.label(
            egui::RichText::new(
                self.connected_ai_text()
                    .unwrap_or_else(|| self.catalog.text("connect-ai-waiting")),
            )
            .strong(),
        );
        ui.label(self.catalog.text("connect-ai-description"));
        if let Some(id) = self.live_consent_instance_id() {
            ui.weak(self.catalog.format(
                "connect-ai-this-window",
                &BTreeMap::from([("name", ketchup_mcp::short_name(id))]),
            ));
            // Picking the window is separate from setting up a client: the
            // client's file is shared by every window and set up only once.
            if ui
                .button(self.catalog.text("connect-ai-use-this-window"))
                .clicked()
            {
                self.live.chosen_window_error = self.mark_chosen_window().err();
            }
        }
        let server = match mcp_server_command() {
            Ok(server) => server,
            Err(error) => {
                ui.weak(
                    self.catalog
                        .text_because("connect-ai-executable-unknown", error),
                );
                return;
            }
        };
        let attached = self.ai_attached();
        let set_up = attached
            || self.live.harnesses.as_ref().is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.registration == Registration::ThisKetchup)
            });
        for (key, done) in [
            ("connect-ai-step-connect", set_up),
            ("connect-ai-step-restart", attached),
            ("connect-ai-step-attached", attached),
        ] {
            self.show_step(ui, key, done);
        }
        self.show_written_files(ui);
        self.show_harnesses(ui, Path::new(&server));
        ui.add_space(6.0);
        // Copying is the fallback for a client Connect does not know.
        egui::CollapsingHeader::new(self.catalog.text("connect-ai-manual"))
            .id_salt("connect-ai-manual")
            .default_open(false)
            .show(ui, |ui| {
                for (label, text) in client_setups(&server) {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.strong(self.catalog.text(label));
                        if ui
                            .small_button(self.catalog.text("connect-ai-copy"))
                            .clicked()
                        {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                    ui.add(egui::Label::new(egui::RichText::new(text).monospace().small()).wrap());
                }
            });
    }

    /// The answer of the rows' work, once it came: the rows read, or the row
    /// of a client just set up.
    pub(crate) fn take_harness_answer(&mut self) {
        let Some(work) = &self.live.harness_work else {
            return;
        };
        let answer = match work.answer.try_recv() {
            Ok(answer) => answer,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                ketchup_rejection::log!("the Connect AI rows' worker ended without an answer");
                HarnessAnswer::Rows(Vec::new())
            }
        };
        self.live.harness_work = None;
        match answer {
            HarnessAnswer::Rows(rows) => self.live.harnesses = Some(rows),
            HarnessAnswer::SetUp(rows) => {
                for (index, row) in rows {
                    if let Some(slot) = self
                        .live
                        .harnesses
                        .as_mut()
                        .and_then(|rows| rows.get_mut(index))
                    {
                        *slot = row;
                    }
                }
            }
        }
    }

    /// One line per configuration file of a harness (one per Supervisor
    /// instance): what it starts as `ketchup`, and Set up when that is not
    /// this Kečup. The environment, which lists the running Supervisors, is
    /// read only when the rows are, not every frame, and off the window's
    /// thread (review 2026-11-08 UI-240).
    fn show_harnesses(&mut self, ui: &mut egui::Ui, executable: &Path) {
        self.take_harness_answer();
        if self.live.harnesses.is_none() && self.live.harness_work.is_none() {
            let (read, executable) = (self.live.harness_rows, executable.to_owned());
            self.live.harness_work =
                HarnessWork::start(ui.ctx(), move || HarnessAnswer::Rows(read(&executable)));
            if self.live.harness_work.is_none() {
                self.live.harnesses = Some(Vec::new());
            }
        }
        let Some(rows) = self.live.harnesses.clone() else {
            ui.weak(self.catalog.text("connect-ai-checking"));
            return;
        };
        let mut set_up = None;
        for (index, row) in rows.iter().enumerate() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong(row.harness.name());
                ui.label(self.harness_state(row));
                if let Some(file) = &row.file
                    && row.registration != Registration::NotInstalled
                {
                    ui.weak(file.display().to_string());
                }
                let action = match row.registration {
                    Registration::NotInstalled
                    | Registration::ThisKetchup
                    | Registration::Unreadable { .. }
                    | Registration::InstancesUnlisted { .. } => None,
                    Registration::NotSetUp => Some("connect-ai-set-up"),
                    Registration::Elsewhere { .. }
                    | Registration::Unknown { .. }
                    | Registration::Off { .. } => Some("connect-ai-replace"),
                };
                if let Some(action) = action
                    && ui.button(self.catalog.text(action)).clicked()
                {
                    set_up = Some(index);
                }
            });
            if let Some(error) = &row.setup_error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    self.catalog.text_because("connect-ai-set-up-failed", error),
                );
            }
        }
        if self.live.harness_work.is_some() {
            ui.weak(self.catalog.text("connect-ai-checking"));
        } else if ui
            .small_button(self.catalog.text("connect-ai-check-again"))
            .clicked()
        {
            self.live.harnesses = None;
        }
        if set_up.is_some() {
            self.live.chosen_window_error = self.mark_chosen_window().err();
        }
        if let Some(error) = &self.live.chosen_window_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                self.catalog
                    .text_because("connect-ai-mark-window-failed", error),
            );
        }
        if let Some(index) = set_up
            && self.live.harness_work.is_none()
        {
            self.set_up_harnesses(ui.ctx(), &[index], executable);
        }
    }

    /// Set up the clients at `indices` of the rows to start `executable`, off
    /// the window's thread; a row stays as it was when the environment is unknown.
    pub(crate) fn set_up_harnesses(
        &mut self,
        context: &egui::Context,
        indices: &[usize],
        executable: &Path,
    ) {
        let Some(rows) = &self.live.harnesses else {
            return;
        };
        let chosen: Vec<(usize, HarnessRow)> = indices
            .iter()
            .filter_map(|&index| Some((index, rows.get(index)?.clone())))
            .collect();
        let executable = executable.to_owned();
        self.live.harness_work = HarnessWork::start(context, move || {
            let environment = Environment::current();
            HarnessAnswer::SetUp(
                chosen
                    .into_iter()
                    .map(|(index, row)| match &environment {
                        Some(environment) => (index, environment.set_up_row(row, &executable)),
                        None => (index, row),
                    })
                    .collect(),
            )
        });
    }

    /// One numbered step, marked done or not from what the window sees.
    fn show_step(&self, ui: &mut egui::Ui, key: &str, done: bool) {
        let (mark, color, state) = if done {
            ("✔", self.palette().code().ok, "connect-ai-step-done")
        } else {
            ("✖", self.palette().faint, "connect-ai-step-not-done")
        };
        let text = self.catalog.text(key);
        let response = ui
            .horizontal(|ui| {
                ui.colored_label(color, mark);
                ui.label(&text);
            })
            .response;
        // A screen reader hears the step and whether it is done, not a glyph.
        let spoken = format!("{text} {}", self.catalog.text(state));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &spoken));
    }

    /// "Connected AI: <name>" while an AI holds the window, "(before: <name>)"
    /// after it when it took the window over from another (owner decision R2).
    fn connected_ai_text(&self) -> Option<String> {
        if !self.ai_attached() {
            return None;
        }
        let connected = match &self.live.client_name {
            Some(name) => self
                .catalog
                .format("ai-connected", &BTreeMap::from([("client", name.clone())])),
            None => self.catalog.text("ai-connected-unnamed"),
        };
        Some(match &self.live.previous_client {
            Some(previous) => self.catalog.format(
                "ai-connected-after",
                &BTreeMap::from([("connected", connected), ("previous", previous.clone())]),
            ),
            None => connected,
        })
    }

    /// What the AI wrote, the newest first: when, how big, where, and Open
    /// folder (owner decision R1: a list instead of a question before each).
    fn show_written_files(&mut self, ui: &mut egui::Ui) {
        let files = self.live.write_log.files();
        let plugins = self.live.write_log.plugins();
        let mut shown = None;
        egui::CollapsingHeader::new(self.catalog.format(
            "connect-ai-written",
            &BTreeMap::from([("count", (files.len() + plugins.len()).to_string())]),
        ))
        .id_salt("connect-ai-written")
        .default_open(true)
        .show(ui, |ui| {
            if files.is_empty() && plugins.is_empty() {
                ui.weak(self.catalog.text("connect-ai-written-none"));
            }
            if let Some(pair) = self.live.write_log.previous() {
                ui.label(pair.primary().display().to_string());
                ui.label(pair.companion().display().to_string());
                if ui.button(self.catalog.text("connect-ai-restore")).clicked() {
                    self.digest = match self.live.write_log.restore(&pair) {
                        Ok(()) => {
                            self.forget_restored_approvals([pair.primary(), pair.companion()]);
                            self.catalog.text("connect-ai-restored")
                        }
                        Err(error) => self
                            .catalog
                            .text_because("connect-ai-restore-blocked", error),
                    };
                }
            }
            for entry in &plugins {
                self.show_plugin_entry(ui, entry);
            }
            for file in &files {
                ui.horizontal(|ui| {
                    let size = if file.removed {
                        self.catalog.text("connect-ai-written-removed")
                    } else {
                        file.bytes.map_or_else(
                            || self.catalog.text("connect-ai-written-folder"),
                            crate::live_bridge::write_log::shown_size,
                        )
                    };
                    ui.label(
                        egui::RichText::new(format!("{}  MCP / Live  {size}", file.at)).small(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(file.path.display().to_string())
                                .monospace()
                                .small(),
                        )
                        .wrap(),
                    );
                    if ui
                        .small_button(self.catalog.text("connect-ai-open-folder"))
                        .clicked()
                    {
                        shown = Some(file.path.clone());
                    }
                });
                let show_hash = |ui: &mut egui::Ui, label, hash: &Option<String>| {
                    let text = format!(
                        "{}: {}",
                        self.catalog.text(label),
                        hash.as_deref().unwrap_or("—")
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace().small())
                            .wrap()
                            .selectable(true),
                    );
                };
                if let Some(overwrite) = &file.overwrite {
                    use crate::live_bridge::write_log::Decision;
                    ui.label(self.catalog.text(match overwrite.decision {
                        Decision::Approved => "connect-ai-approved",
                        Decision::Declined => "connect-ai-declined",
                        Decision::Automatic => "connect-ai-automatic",
                    }));
                    show_hash(ui, "connect-ai-before", &overwrite.before);
                }
                if file.bytes.is_some() || file.overwrite.is_some() {
                    show_hash(ui, "connect-ai-after", &file.after);
                }
            }
        });
        if let Some(path) = shown {
            let folder = if path.is_dir() {
                path
            } else {
                path.parent().map_or(path.clone(), Path::to_path_buf)
            };
            if let Err(error) = self.dialogs.show_folder(&folder) {
                self.digest = self.catalog.text_because("connect-ai-open-folder", error);
            }
        }
    }

    fn show_plugin_entry(
        &self,
        ui: &mut egui::Ui,
        entry: &crate::live_bridge::write_log::PluginEntry,
    ) {
        use crate::dialogs::one_line;
        use crate::live_bridge::write_log::PluginDecision;
        let text = |key| self.catalog.text(key);
        let decision = text(match entry.decision {
            PluginDecision::Approved => "connect-plugin-approved",
            PluginDecision::Reused => "connect-plugin-reused",
            PluginDecision::Declined => "connect-plugin-declined",
        });
        ui.separator();
        ui.strong(format!("{}  {decision}", entry.at));
        ui.label(self.catalog.format(
            "connect-plugin-target",
            &BTreeMap::from([
                ("id", entry.document_id.to_string()),
                ("revision", entry.revision.to_string()),
            ]),
        ));
        if !matches!(entry.decision, PluginDecision::Declined) {
            if let Some(error) = &entry.error {
                ui.label(format!(
                    "{}: {}",
                    text("connect-plugin-failed"),
                    one_line(error)
                ));
            } else if entry.published {
                ui.label(text("plugins-published"));
            } else {
                ui.label(text("plugins-unchanged"));
            }
        }
        let identity = &entry.identity;
        for (path, hash) in &identity.sources {
            ui.label(one_line(path));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("SHA-256 {hash}"))
                        .monospace()
                        .small(),
                )
                .wrap()
                .selectable(true),
            );
        }
        ui.small(format!(
            "{} {}  {} {}  {} {}",
            text("live-plugin-consent-principal"),
            identity.principal,
            text("live-plugin-consent-capabilities"),
            one_line(&identity.capabilities),
            text("live-plugin-consent-operations"),
            one_line(&identity.operations),
        ));
    }

    /// The status line's always visible part of the connection: which AI holds
    /// the window, and Disconnect.
    pub(crate) fn show_connected_ai(&mut self, ui: &mut egui::Ui) {
        let Some(text) = self.connected_ai_text() else {
            return;
        };
        ui.label(egui::RichText::new(text).color(self.palette().accent));
        if ui
            .small_button(self.catalog.text("ai-disconnect"))
            .clicked()
        {
            self.disconnect_ai();
        }
    }

    pub(crate) fn harness_state(&self, row: &HarnessRow) -> String {
        match &row.registration {
            Registration::NotInstalled => self.catalog.text("connect-ai-not-installed"),
            Registration::NotSetUp => self.catalog.text("connect-ai-not-set-up"),
            Registration::ThisKetchup => self.catalog.text("connect-ai-set-up-here"),
            Registration::Elsewhere { command, exists } => {
                let key = if *exists {
                    "connect-ai-starts-another"
                } else {
                    "connect-ai-starts-missing"
                };
                self.catalog
                    .format(key, &BTreeMap::from([("path", command.clone())]))
            }
            Registration::Unknown { command, project } => {
                let mut text = self.catalog.format(
                    "connect-ai-unverified",
                    &BTreeMap::from([("path", command.clone())]),
                );
                if let Some(folder) = project {
                    text.push('\n');
                    text.push_str(&self.catalog.format(
                        "connect-ai-project",
                        &BTreeMap::from([("project", folder.clone())]),
                    ));
                }
                text
            }
            Registration::Off { entry } => self.catalog.format(
                "connect-ai-off",
                &BTreeMap::from([("entry", entry.clone())]),
            ),
            Registration::Unreadable { reason } => {
                self.catalog.text_because("connect-ai-unreadable", reason)
            }
            Registration::InstancesUnlisted { reason } => self
                .catalog
                .text_because("connect-ai-instances-unlisted", reason),
        }
    }
}

/// The rows of the clients here: what each starts as `ketchup`, read from
/// their files and the running Supervisors.
pub(crate) fn read_harness_rows(executable: &Path) -> Vec<HarnessRow> {
    Environment::current().map_or_else(Vec::new, |environment| environment.rows(executable))
}

/// The Connect AI rows read, or a client set up, on a thread of their own
/// (review 2026-11-08 UI-240): listing the running programs and looking at
/// each command's file, one on `\\nas\` too, held the window as long as the
/// share took to answer.
pub(crate) struct HarnessWork {
    pub(crate) answer: std::sync::mpsc::Receiver<HarnessAnswer>,
}

pub(crate) enum HarnessAnswer {
    Rows(Vec<HarnessRow>),
    /// The rows of the clients just set up, by their index.
    SetUp(Vec<(usize, HarnessRow)>),
}

impl HarnessWork {
    /// `work` on its own thread, the window repainted when it ends; none,
    /// logged, when no thread starts.
    pub(crate) fn start(
        context: &egui::Context,
        work: impl FnOnce() -> HarnessAnswer + Send + 'static,
    ) -> Option<Self> {
        use crate::delivery::Deliver as _;
        let (sender, answer) = std::sync::mpsc::sync_channel(1);
        let repaint = context.clone();
        let started = std::thread::Builder::new()
            .name("ketchup-connect-ai".into())
            .spawn(move || {
                sender.deliver(work());
                repaint.request_repaint();
            });
        match started {
            Ok(_) => Some(Self { answer }),
            Err(error) => {
                ketchup_rejection::log!("the Connect AI rows are not read: {error}");
                None
            }
        }
    }
}

/// The program an MCP client starts: this executable in server mode, or in a
/// development checkout its server script. The error says why it is unknown
/// (review 2026-11-04 P3: the window said only that it was).
pub(crate) fn mcp_server_command() -> std::io::Result<String> {
    let program = entry_point(&std::env::current_exe()?);
    program.into_os_string().into_string().map_err(|program| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "its path is not Unicode text a client can start: {}",
                Path::new(&program).display()
            ),
        )
    })
}

/// What to paste into each client, keyed by its label.
fn client_setups(executable: &str) -> [(&'static str, String); 3] {
    let json = serde_json::json!({
        "mcpServers": {"ketchup": {"command": executable, "args": ["--mcp"]}}
    });
    [
        (
            "connect-ai-claude-code",
            Harness::ClaudeCode.add_command_line("claude", executable),
        ),
        (
            "connect-ai-codex",
            Harness::Codex.add_command_line("codex", executable),
        ),
        (
            "connect-ai-json",
            serde_json::to_string_pretty(&json).unwrap_or_default(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::client_setups;
    use crate::KetchupApp;
    use crate::live_bridge::mcp_setup::{Harness, HarnessRow, Registration, RowError};
    use eframe::egui;
    use egui_kittest::{Harness as Kittest, kittest::Queryable as _};

    fn open_section(app: KetchupApp) -> Kittest<'static, KetchupApp> {
        let mut harness = Kittest::builder()
            .with_size(egui::Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        harness.step();
        // The empty document's exact evaluation repaints the window and shows
        // its progress until it ends; wait for it so it neither exceeds a
        // `run` nor moves the tab's rows under a click.
        crate::tests::shell::step_until(
            &mut harness,
            std::time::Duration::from_secs(60),
            "the empty document's exact evaluation never ended",
            |app| app.exact.task.is_none(),
        );
        harness.run();
        crate::tests::shell::open_dock_tab(&mut harness, crate::DockTab::Ai);
        harness
    }

    /// Frames until the rows are read and no client is being set up.
    fn settle(harness: &mut Kittest<'_, KetchupApp>) {
        while let Some(work) = harness.state_mut().live.harness_work.take() {
            // The answer, waited for, goes back for the next frame to take.
            let answer = work
                .answer
                .recv_timeout(std::time::Duration::from_secs(30))
                .expect("the rows' work did not end");
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            sender.send(answer).unwrap();
            harness.state_mut().live.harness_work = Some(super::HarnessWork { answer: receiver });
            harness.run();
        }
        assert!(harness.state().live.harnesses.is_some());
    }

    /// Review 2026-11-08 UI-240: the rows were read on the window's thread,
    /// which lists every running program and looks at each command's file, so
    /// a command on `\\nas\` held the window as long as the share took. They
    /// are read on a thread of their own; the window draws meanwhile.
    #[test]
    fn the_rows_are_read_off_the_windows_thread_while_it_draws() {
        use std::sync::{Mutex, PoisonError};
        // The share answers once the test lets go of it.
        static SHARE: Mutex<()> = Mutex::new(());
        fn slow_share(_: &std::path::Path) -> Vec<HarnessRow> {
            drop(SHARE.lock().unwrap_or_else(PoisonError::into_inner));
            vec![HarnessRow {
                harness: Harness::Codex,
                file: None,
                registration: Registration::NotSetUp,
                setup_error: None,
            }]
        }
        let held = SHARE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut app = KetchupApp::new();
        app.live.harness_rows = slow_share;
        let mut harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        for _ in 0..5 {
            harness.step();
        }
        harness.get_by_label(&catalog.text("connect-ai-checking"));
        assert!(harness.state().live.harnesses.is_none());
        drop(held);
        settle(&mut harness);
        assert!(
            harness
                .query_by_label(&catalog.text("connect-ai-checking"))
                .is_none()
        );
        harness.get_by_label(&catalog.text("connect-ai-set-up"));
    }

    /// Review 2026-11-19 CI-808: the click goes where the header was drawn
    /// last frame. The rows were read from this machine and could come in
    /// between, push the header down and take the click from it; the rows are
    /// fixed and read before the click.
    #[test]
    fn the_section_shows_the_status_and_folds_away_three_set_ups_to_copy() {
        fn one_row(_: &std::path::Path) -> Vec<HarnessRow> {
            vec![HarnessRow {
                harness: Harness::Codex,
                file: None,
                registration: Registration::NotSetUp,
                setup_error: None,
            }]
        }
        let mut app = KetchupApp::new();
        app.live.harness_rows = one_row;
        let mut harness = open_section(app);
        settle(&mut harness);
        let waiting = harness.state().catalog.text("connect-ai-waiting");
        harness.get_by_label(&waiting);
        let copy = harness.state().catalog.text("connect-ai-copy");
        assert_eq!(harness.query_all_by_label(&copy).count(), 0);
        let manual = harness.state().catalog.text("connect-ai-manual");
        harness.get_by_label(&manual).click();
        harness.run();
        assert_eq!(harness.get_all_by_label(&copy).count(), 3);
    }

    #[test]
    fn every_known_client_has_a_row_and_one_not_set_up_offers_connect() {
        let mut app = KetchupApp::new();
        let row = |harness, registration| HarnessRow {
            harness,
            file: None,
            registration,
            setup_error: None,
        };
        app.live.harnesses = Some(vec![
            row(Harness::ClaudeCode, Registration::ThisKetchup),
            row(Harness::Codex, Registration::NotInstalled),
            row(Harness::ClaudeDesktop, Registration::NotInstalled),
            row(Harness::Supervisor, Registration::NotSetUp),
        ]);
        let harness = open_section(app);
        for client in Harness::ALL {
            harness.get_by_label(client.name());
        }
        let connect = harness.state().catalog.text("connect-ai-set-up");
        assert_eq!(harness.get_all_by_label(&connect).count(), 1);
        // Claude Code starts this Kečup, but no AI has attached yet.
        let catalog = &harness.state().catalog;
        let step =
            |key: &str, state: &str| format!("{} {}", catalog.text(key), catalog.text(state));
        harness.get_by_label(&step("connect-ai-step-connect", "connect-ai-step-done"));
        harness.get_by_label(&step("connect-ai-step-restart", "connect-ai-step-not-done"));
        harness.get_by_label(&step(
            "connect-ai-step-attached",
            "connect-ai-step-not-done",
        ));
    }

    /// #2687 P1 (points 4, 9, 10): which AI holds the window stays in the
    /// status line next to Disconnect, and every step is done.
    #[test]
    fn an_attached_ai_is_named_in_the_status_line_with_disconnect() {
        let mut app = KetchupApp::new();
        app.live.consent_attached = true;
        app.live.client_name = Some("Claude Code".to_owned());
        app.live.harnesses = Some(Vec::new());
        let mut harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        let named = catalog.format(
            "ai-connected",
            &std::collections::BTreeMap::from([("client", "Claude Code".to_owned())]),
        );
        assert_eq!(
            harness.get_all_by_label(&named).count(),
            2,
            "status line and AI tab"
        );
        let done = catalog.text("connect-ai-step-done");
        for key in [
            "connect-ai-step-connect",
            "connect-ai-step-restart",
            "connect-ai-step-attached",
        ] {
            harness.get_by_label(&format!("{} {done}", catalog.text(key)));
        }

        harness.get_by_label(&catalog.text("ai-disconnect")).click();
        harness.run();
        assert!(!harness.state().ai_attached());
        assert!(harness.query_by_label(&named).is_none());
        harness.get_by_label(&catalog.text("connect-ai-waiting"));
    }

    /// Owner decision R2 of review 2026-11-19 og: an AI that took the window
    /// over unasked is named with the one it took it from, in the status line
    /// and the AI tab.
    #[test]
    fn an_ai_that_took_the_window_over_is_named_with_the_one_before() {
        let mut app = KetchupApp::new();
        app.live.consent_attached = true;
        app.live.client_name = Some("Claude Code".to_owned());
        app.live.previous_client = Some("Codex".to_owned());
        app.live.harnesses = Some(Vec::new());
        let harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        let connected = catalog.format(
            "ai-connected",
            &std::collections::BTreeMap::from([("client", "Claude Code".to_owned())]),
        );
        let named = catalog.format(
            "ai-connected-after",
            &std::collections::BTreeMap::from([
                ("connected", connected),
                ("previous", "Codex".to_owned()),
            ]),
        );
        assert_eq!(named, "Connected AI: Claude Code (before: Codex)");
        assert_eq!(
            harness.get_all_by_label(&named).count(),
            2,
            "status line and AI tab"
        );
    }

    /// Owner decision R1 of review 2026-11-19 og: instead of a question before
    /// each write, the AI tab lists what the AI wrote, when and how big, and
    /// Open folder shows the folder it is in.
    #[test]
    fn the_ai_tab_lists_the_files_the_ai_wrote_with_open_folder() {
        let folder = tempfile::tempdir().unwrap();
        let written = folder.path().join("house.dxf");
        std::fs::write(&written, vec![b'x'; 2_048]).unwrap();
        let dialogs = crate::dialogs::ScriptedFileDialogs::new();
        let probe = dialogs.clone();
        let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
        app.live.harnesses = Some(Vec::new());
        let mut harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        harness.get_by_label(&catalog.text("connect-ai-written-none"));

        harness.state().live.write_log.record(&written);
        harness.run();
        harness.get_by_label(&catalog.format(
            "connect-ai-written",
            &std::collections::BTreeMap::from([("count", "1".to_owned())]),
        ));
        harness.get_by_label(&written.display().to_string());
        harness.get_by_label_contains("2.0 kB");
        // By the button's id, not its place: on the Windows runner the tab's
        // rows moved after the frame the place was read in, and the click
        // missed (twice in CI, on #138 and #150).
        harness
            .get_by_label(&catalog.text("connect-ai-open-folder"))
            .click_accesskit();
        harness.run();
        assert_eq!(probe.shown_folders(), [folder.path().to_path_buf()]);
    }

    /// #2687 P1 (point 3): before anything is set up the AI tab lists steps
    /// 1, 2, 3 top to bottom, each heard as not done.
    #[test]
    fn the_steps_are_numbered_top_to_bottom_and_none_is_done_before_set_up() {
        let mut app = KetchupApp::new();
        app.live.harnesses = Some(Vec::new());
        let harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        let not_done = catalog.text("connect-ai-step-not-done");
        let tops: Vec<f32> = [
            "connect-ai-step-connect",
            "connect-ai-step-restart",
            "connect-ai-step-attached",
        ]
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let text = catalog.text(key);
            assert!(text.starts_with(&format!("{}.", index + 1)), "{text}");
            harness
                .get_by_label(&format!("{text} {not_done}"))
                .rect()
                .min
                .y
        })
        .collect();
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
        let done = catalog.text("connect-ai-step-done");
        assert!(
            harness
                .query_by_label_contains(&format!(" {done}"))
                .is_none()
        );
    }

    /// #2687 P1 (points 4, 9): with another tab open the status line still
    /// names the attached AI next to Disconnect, and Disconnect detaches it.
    #[test]
    fn the_attached_ai_and_disconnect_stay_visible_with_the_ai_tab_closed() {
        let mut app = KetchupApp::new();
        app.live.consent_attached = true;
        app.live.client_name = Some("Codex".to_owned());
        let mut harness = Kittest::builder()
            .with_size(egui::Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        harness.run();
        let catalog = harness.state().catalog.clone();
        assert!(
            harness
                .query_by_label(&catalog.text("connect-ai-title"))
                .is_none(),
            "the AI tab is not open"
        );
        let named = catalog.format(
            "ai-connected",
            &std::collections::BTreeMap::from([("client", "Codex".to_owned())]),
        );
        assert_eq!(harness.get_all_by_label(&named).count(), 1);
        harness.get_by_label(&catalog.text("ai-disconnect")).click();
        harness.run();
        assert!(!harness.state().ai_attached());
        assert!(harness.query_by_label(&named).is_none());
        assert!(
            harness
                .query_by_label(&catalog.text("ai-disconnect"))
                .is_none()
        );
    }

    /// #2687 P1: the running Supervisors are listed (a scan of every process)
    /// when the AI tab first shows its rows and on Check again, not on every
    /// frame: rows already read stay as they are while the tab repaints.
    #[test]
    fn the_rows_are_read_once_and_on_check_again_not_every_frame() {
        let mut app = KetchupApp::new();
        app.live.harness_rows = |_| Vec::new();
        let mut harness = open_section(app);
        settle(&mut harness);
        assert!(harness.state().live.harnesses.is_some());
        let marker = std::path::PathBuf::from(r"C:\not-read-from-disk\config.toml");
        harness.state_mut().live.harnesses = Some(vec![HarnessRow {
            harness: Harness::Codex,
            file: Some(marker.clone()),
            registration: Registration::NotSetUp,
            setup_error: None,
        }]);
        let files = |harness: &Kittest<'_, KetchupApp>| -> Vec<Option<std::path::PathBuf>> {
            let rows = harness.state().live.harnesses.as_ref();
            rows.map(|rows| rows.iter().map(|row| row.file.clone()).collect())
                .unwrap_or_default()
        };
        for _ in 0..10 {
            harness.step();
        }
        assert_eq!(files(&harness), vec![Some(marker.clone())]);
        let again = harness.state().catalog.text("connect-ai-check-again");
        harness.get_by_label(&again).click();
        harness.run();
        assert!(!files(&harness).contains(&Some(marker)));
    }

    /// #2687 point 16: Connect in this window's AI tab makes it the window a
    /// `connect` without an id goes to, and the tab shows the short name the
    /// AI lists this window by.
    #[test]
    fn connect_marks_this_window_for_a_connect_without_an_id() {
        let folder = tempfile::tempdir().unwrap();
        let discovery = folder.path().join("live-instances");
        let mut app = KetchupApp::new();
        app.enable_live_consent_broker_in(&egui::Context::default(), &discovery)
            .unwrap();
        let id = app.live_consent_instance_id().unwrap().to_owned();
        let config = folder.path().join("mcp_servers.json");
        app.live.harnesses = Some(vec![HarnessRow {
            harness: Harness::Supervisor,
            file: Some(config.clone()),
            registration: Registration::NotSetUp,
            setup_error: None,
        }]);
        let mut harness = open_section(app);
        let catalog = harness.state().catalog.clone();
        assert_eq!(ketchup_mcp::chosen_window(&discovery).unwrap(), None);
        harness
            .get_by_label(&catalog.text("connect-ai-set-up"))
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(
            ketchup_mcp::chosen_window(&discovery).unwrap().as_deref(),
            Some(id.as_str())
        );
        assert!(harness.state().live.chosen_window_error.is_none());
        assert!(config.is_file(), "Connect still writes the client's file");
        let name = catalog.format(
            "connect-ai-this-window",
            &std::collections::BTreeMap::from([("name", ketchup_mcp::short_name(&id))]),
        );
        assert!(name.contains(&ketchup_mcp::short_name(&id)), "{name}");
        harness.get_by_label(&name);
    }

    /// #2687 point 16 once a client is set up: its file is shared by every
    /// window, so window B shows the client as starting this Kečup and has
    /// nothing to set up, yet the user still picks B over A, where Connect
    /// was clicked earlier.
    #[test]
    fn a_second_window_is_picked_after_the_client_is_already_set_up() {
        let folder = tempfile::tempdir().unwrap();
        let discovery = folder.path().join("live-instances");
        let mut first = KetchupApp::new();
        first
            .enable_live_consent_broker_in(&egui::Context::default(), &discovery)
            .unwrap();
        first.mark_chosen_window().unwrap();
        let first_id = first.live_consent_instance_id().unwrap().to_owned();
        let mut second = KetchupApp::new();
        second
            .enable_live_consent_broker_in(&egui::Context::default(), &discovery)
            .unwrap();
        let second_id = second.live_consent_instance_id().unwrap().to_owned();
        assert_ne!(first_id, second_id);
        second.live.harnesses = Some(vec![HarnessRow {
            harness: Harness::ClaudeCode,
            file: None,
            registration: Registration::ThisKetchup,
            setup_error: None,
        }]);
        let mut harness = open_section(second);
        let catalog = harness.state().catalog.clone();
        assert!(
            harness
                .query_by_label(&catalog.text("connect-ai-set-up"))
                .is_none(),
            "the client is already set up"
        );
        let pick = catalog.text("connect-ai-use-this-window");
        assert!(
            harness.query_by_label(&pick).is_some(),
            "window B offers no way to be picked; `connect` stays with A"
        );
        harness.get_by_label(&pick).click();
        harness.run();
        assert_eq!(
            ketchup_mcp::chosen_window(&discovery).unwrap().as_deref(),
            Some(second_id.as_str())
        );
        assert!(harness.state().live.chosen_window_error.is_none());
        drop(first);
    }

    #[test]
    fn a_harness_starting_a_deleted_build_is_named_with_its_path_and_offered_a_replacement() {
        let mut app = KetchupApp::new();
        let gone = r"C:\Sources\Ketchup\target\release\ketchup-app.exe";
        app.live.harnesses = Some(vec![
            HarnessRow {
                harness: Harness::ClaudeCode,
                file: None,
                registration: Registration::Elsewhere {
                    command: gone.to_owned(),
                    exists: false,
                },
                setup_error: None,
            },
            HarnessRow {
                harness: Harness::Codex,
                file: None,
                registration: Registration::NotInstalled,
                setup_error: None,
            },
        ]);
        let harness = open_section(app);
        let catalog = &harness.state().catalog;
        let missing = catalog.format(
            "connect-ai-starts-missing",
            &std::collections::BTreeMap::from([("path", gone.to_owned())]),
        );
        assert!(missing.contains(gone), "{missing}");
        harness.get_by_label(&missing);
        harness.get_by_label(&catalog.text("connect-ai-not-installed"));
        assert_eq!(
            harness
                .get_all_by_label(&catalog.text("connect-ai-replace"))
                .count(),
            1
        );
        assert!(
            harness
                .query_by_label(&catalog.text("connect-ai-set-up"))
                .is_none()
        );
    }

    /// Review 2026-11-04 P3: a file that cannot be read, and Supervisors that
    /// could not be listed, say why and offer no Connect that would fail.
    #[test]
    fn an_unreadable_file_and_unlisted_instances_say_why_without_connect() {
        let mut app = KetchupApp::new();
        let row = |harness, registration| HarnessRow {
            harness,
            file: None,
            registration,
            setup_error: None,
        };
        let reason = |text: &str| -> RowError { std::io::Error::other(text.to_owned()).into() };
        app.live.harnesses = Some(vec![
            row(
                Harness::Codex,
                Registration::Unreadable {
                    reason: reason("TOML parse error at line 1, column 21"),
                },
            ),
            row(
                Harness::Supervisor,
                Registration::InstancesUnlisted {
                    reason: reason("Access is denied. (os error 5)"),
                },
            ),
        ]);
        let harness = open_section(app);
        let catalog = &harness.state().catalog;
        harness.get_by_label(&catalog.text_because(
            "connect-ai-unreadable",
            "TOML parse error at line 1, column 21",
        ));
        harness.get_by_label(&catalog.text_because(
            "connect-ai-instances-unlisted",
            "Access is denied. (os error 5)",
        ));
        for action in ["connect-ai-set-up", "connect-ai-replace"] {
            assert!(harness.query_by_label(&catalog.text(action)).is_none());
        }
    }

    #[test]
    fn every_client_setup_starts_this_executable_in_server_mode() {
        let executable = r"C:\Program Files\Kečup\ketchup-app.exe";
        let [claude, codex, json] = client_setups(executable);
        assert_eq!(
            claude.1,
            r#"claude mcp add --scope user ketchup -- "C:\Program Files\Kečup\ketchup-app.exe" --mcp"#
        );
        assert!(
            codex
                .1
                .starts_with("codex mcp add ketchup -- \"C:\\Program Files")
        );
        let parsed: serde_json::Value = serde_json::from_str(&json.1).unwrap();
        assert_eq!(parsed["mcpServers"]["ketchup"]["command"], executable);
        assert_eq!(parsed["mcpServers"]["ketchup"]["args"][0], "--mcp");
    }
}
