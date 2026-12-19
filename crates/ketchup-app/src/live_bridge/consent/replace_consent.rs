//! The user's answer to a client replacing a file its export did not write,
//! asked in the window once the client's request is answered (Vratimov
//! VRAT-8b). Asked while the request waited, a user away from the window held
//! it until the client gave up after 15 minutes with `response_timeout`, which
//! said nothing of the question. The client now hears at once that the window
//! asks, and the user's agreement holds for its requests for that file, as
//! long as the file is unchanged since and for [`ANSWER_HOLDS`] at most.

use crate::KetchupApp;
use ketchup_rejection::{Rejection, RejectionPhase};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long the user's answer waits for the client to send its export again.
pub(in crate::live_bridge) const ANSWER_HOLDS: Duration = Duration::from_secs(10 * 60);

/// The code of the rejection telling a client's export that the window asks
/// the user whether to replace a file (VRAT-8c).
pub(crate) const AWAITING_USER: &str = "side_effect.awaiting_user";

/// What a client asks the user to agree to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::live_bridge) enum Replacing {
    /// Replace the file at the path.
    File(PathBuf),
    /// Take over another project's set listed at `list`, replacing `files`.
    Set { list: PathBuf, files: Vec<PathBuf> },
}

impl Replacing {
    /// The file the question is about.
    fn path(&self) -> &Path {
        match self {
            Self::File(path) => path,
            Self::Set { list, .. } => list,
        }
    }
}

/// Where the user's agreement to a client's replace stands.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::live_bridge) enum Consent {
    /// The user agreed to replacing the file as it is now.
    Agreed,
    /// The window asks the user once this request is answered.
    Asking,
    /// The user did not agree, for this reason.
    Declined(String),
}

struct Asked {
    replacing: Replacing,
    /// The SHA-256 of the file asked about when it was asked; none for one
    /// that does not read.
    sha256: Option<String>,
}

struct Answer {
    asked: Asked,
    agreed: Result<(), Rejection>,
    at: Instant,
}

/// The questions clients left for the user, and the user's answers.
#[derive(Default)]
pub(crate) struct ReplaceAsks {
    waiting: Vec<Asked>,
    answers: Vec<Answer>,
}

fn file_sha256(path: &Path) -> Option<String> {
    crate::export_bundle::export_target_sha256(path)
        .ok()
        .flatten()
}

impl KetchupApp {
    /// The user's answer to `replacing`, given for the file as it is now;
    /// without one, the window asks once the request is answered. An agreement
    /// holds until the file changes or [`ANSWER_HOLDS`] passes, so a request that
    /// also waits on the question of another file, and writes nothing, finds it
    /// again when it comes back (review 2026-11-27 R1127-OW-1: it was taken by
    /// the first request, and two files out of step were asked about in turn
    /// for ever). A refusal is told once.
    pub(in crate::live_bridge) fn client_replace_consent(
        &mut self,
        replacing: Replacing,
    ) -> Consent {
        let sha256 = file_sha256(replacing.path());
        let asks = &mut self.live.replace_asks;
        // A file changed since the user answered is asked about again.
        asks.answers.retain(|answer| {
            answer.at.elapsed() < ANSWER_HOLDS
                && (answer.asked.replacing != replacing || answer.asked.sha256 == sha256)
        });
        if let Some(at) = asks
            .answers
            .iter()
            .position(|answer| answer.asked.replacing == replacing)
        {
            if asks.answers[at].agreed.is_ok() {
                if let Some(request) = &self.live.client_export {
                    self.live.write_log.authorized(
                        request,
                        replacing.path(),
                        sha256,
                        crate::live_bridge::write_log::Decision::Approved,
                    );
                }
                return Consent::Agreed;
            }
            if let Err(declined) = asks.answers.remove(at).agreed {
                return Consent::Declined(declined.reason_text().to_owned());
            }
        }
        if !asks
            .waiting
            .iter()
            .any(|asked| asked.replacing == replacing)
        {
            asks.waiting.push(Asked { replacing, sha256 });
        }
        Consent::Asking
    }

    /// The user's agreement to a client's export replacing the file at `path`,
    /// as a rejection when there is none yet: `side_effect.awaiting_user` while
    /// the window asks, once the request is answered, and `side_effect.declined`
    /// when the user did not agree (VRAT-8c: the export waited on the dialog
    /// until the client gave up after 15 minutes).
    pub(crate) fn client_overwrite_consent(&mut self, path: &Path) -> Result<(), Rejection> {
        match self.client_replace_consent(Replacing::File(path.to_path_buf())) {
            Consent::Agreed => Ok(()),
            Consent::Asking => {
                let minutes = ANSWER_HOLDS.as_secs() / 60;
                Err(Rejection::new(AWAITING_USER, RejectionPhase::Validation).reason(format!(
                    "{} is not replaced yet: the window now asks the user whether to, and nothing was written. Tell the user to answer in the Kečup window, then send the same export again within {minutes} minutes; their answer holds for the file as it is now.",
                    path.display()
                )))
            }
            Consent::Declined(reason) => Err(Rejection::new(
                "side_effect.declined",
                RejectionPhase::Validation,
            )
            .reason(format!(
                "{reason} {} was not replaced and nothing was written; export to another path, or ask the user again.",
                path.display()
            ))),
        }
    }

    /// Forgets the questions and answers of the AI that held the window, which
    /// Disconnect or another AI taking the window over ended: the next AI
    /// replaced a file unasked with the user's answer to the previous one, or
    /// heard its refusal (R1202ac §4).
    pub(crate) fn forget_client_replace_answers(&mut self) {
        self.live.replace_asks = ReplaceAsks::default();
    }

    // Undo brings back exactly the bytes an earlier approval was tied to.
    pub(crate) fn forget_restored_approvals(&mut self, paths: [&Path; 2]) {
        self.live.replace_asks.answers.retain(|answer| {
            answer.agreed.is_err() || !paths.contains(&answer.asked.replacing.path())
        });
    }

    /// How many questions wait for the window, to withdraw those a request
    /// leaves after this with [`Self::withdraw_client_replace_asks`].
    pub(crate) fn client_replace_asks_mark(&self) -> usize {
        self.live.replace_asks.waiting.len()
    }

    /// Withdraws the questions left since `mark`: a request refused because the
    /// user declined another of its files writes nothing, so the window does not
    /// ask about the rest (review R1202ac §4: it asked all the same).
    pub(crate) fn withdraw_client_replace_asks(&mut self, mark: usize) {
        self.live.replace_asks.waiting.truncate(mark);
    }

    /// Asks the user the questions clients' requests left, after those
    /// requests were answered.
    pub(crate) fn ask_client_replace(&mut self) {
        for asked in std::mem::take(&mut self.live.replace_asks.waiting) {
            let agreed = match &asked.replacing {
                Replacing::File(path) => {
                    self.authorize_overwrite(path, path.to_string_lossy().as_bytes())
                }
                Replacing::Set { list, files } => {
                    let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
                    self.authorize_set_take_over(list, &files)
                }
            };
            // A client need not retry after the user says no.
            if agreed
                .as_ref()
                .is_err_and(|error| error.code() == "side_effect.declined")
            {
                self.live
                    .write_log
                    .declined(asked.replacing.path(), asked.sha256.clone());
            }
            // The newest answer to a question is the one that holds.
            let answers = &mut self.live.replace_asks.answers;
            answers.retain(|answer| answer.asked.replacing != asked.replacing);
            answers.push(Answer {
                asked,
                agreed,
                at: Instant::now(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::ScriptedFileDialogs;

    /// R1202ac §4: the user's answer outlived the AI it was given to, so for
    /// ten minutes the next one replaced the file unasked.
    #[test]
    fn an_answer_to_replace_a_file_ends_with_the_ai_it_was_given_to() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("user.dxf");
        std::fs::write(&path, b"the user's drawing").unwrap();
        let dialogs = ScriptedFileDialogs::new()
            .queue_high_risk_approval(7)
            .queue_high_risk_approval(7);
        let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs.clone()));
        let context = eframe::egui::Context::default();
        let replacing = || Replacing::File(path.clone());
        let agreed = |app: &mut KetchupApp| {
            app.enable_live_bridge(&context).unwrap();
            assert_eq!(app.client_replace_consent(replacing()), Consent::Asking);
            app.ask_client_replace();
            assert_eq!(app.client_replace_consent(replacing()), Consent::Agreed);
        };

        agreed(&mut app);
        app.disconnect_ai();
        assert_eq!(app.client_replace_consent(replacing()), Consent::Asking);

        agreed(&mut app);
        let held = app.live.bridge.take().unwrap();
        app.enable_live_bridge(&context).unwrap();
        app.supersede_bridge(held);
        assert_eq!(app.client_replace_consent(replacing()), Consent::Asking);
        assert_eq!(dialogs.high_risk_prompts().len(), 2);
    }
}
