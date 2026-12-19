//! Rule programs, DWG and SketchUp files are read in a worker process of their own,
//! in a job with a memory limit. A program that takes all the memory or never ends,
//! or a file that declares a section of hundreds of gigabytes, costs that worker,
//! not the editor window: the worker is killed on cancel and at the deadline, and a
//! failed allocation aborts only the worker.
//!
//! The worker stays between requests, so an edit pays no process start; a new
//! one starts after the last was killed or died.
//!
//! The worker is `ketchup-program-worker`, not the exact worker, so the exact
//! worker that every model evaluation starts carries neither the interpreter nor
//! the DWG and SketchUp readers.
use crate::protocol::{
    ANY_FRAME_BYTES, DwgInput, DwgOutcome, Frame, MAX_REPLY_FRAME_BYTES, ProgramInput, RefineInput,
    RefineOutcome, ReportOutcome, SkpInput, SkpOutcome, UnderlayInput, UnderlayOutcome,
    UnderlayRead, UnderlayWriteInput, UnderlayWriteOutcome, UnderlayWritten, WorkerFailure,
    WorkerReply, WorkerRequest, protocol_identity, read_frame, write_frame,
};
pub use crate::protocol::{DwgRefusal, SkpRefusal};
use crate::underlay_reading::{UnderlayReadError, read_underlay, write_underlay};
use crate::worker_client::WORKER_START_UP_TIMEOUT;
use crate::{ExactWorkerClient, WorkerError, exact_worker_identity, verify_exact_worker_identity};
use ketchup_dwg::DwgDrawing;
use ketchup_model::graph::sha256_hex;
use ketchup_program::{
    CancelToken, EVALUATION_HEAP_BYTES, EVALUATION_TIME, Evaluated, ExactShapes, ProgramError,
    ProgramModel, Refined, Report,
};
use ketchup_skp::SkpModel;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Memory one program worker may commit: the interpreter's own heap limit, and
/// as much again for the library, the model and its copy on the wire.
pub const PROGRAM_WORKER_MEMORY_BYTES: usize = 2 * EVALUATION_HEAP_BYTES;

/// The interpreter looks at its clock only between statements; one builtin call
/// can run far past it, so the parent stops the worker a little later.
const DEADLINE_MARGIN: Duration = Duration::from_secs(5);

pub use ketchup_program::CHECK_TIME as PROGRAM_CHECK_TIME;

/// One deadline for evaluating a program, its report, the exact check and the
/// refined report: each step gets only the time the earlier ones left, so a
/// program that is cheap to evaluate but costly to check still stops at one
/// predictable time (review 2026-10-15 S3).
#[derive(Clone, Copy, Debug)]
pub struct CheckDeadline {
    until: Instant,
    total: Duration,
}

impl CheckDeadline {
    /// [`PROGRAM_CHECK_TIME`] from now.
    #[must_use]
    pub fn start() -> Self {
        Self::after(PROGRAM_CHECK_TIME)
    }

    #[must_use]
    pub fn after(total: Duration) -> Self {
        Self {
            until: Instant::now() + total,
            total,
        }
    }

    /// Time left; zero once the deadline has passed.
    #[must_use]
    pub fn remaining(self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// The time a request may take, or the stop when none is left.
    fn request_time(self) -> Result<Duration, Stopped> {
        let left = self.remaining();
        if left.is_zero() {
            Err(Stopped::TimeLimit(self.total))
        } else {
            Ok(left)
        }
    }

    /// A request stopped at the time left was stopped at the whole deadline.
    fn stopped(self, stopped: Stopped) -> Stopped {
        match stopped {
            Stopped::TimeLimit(_) => Stopped::TimeLimit(self.total),
            other => other,
        }
    }

    /// The time a worker may take to start: its own limit, or what is left if less.
    fn start_up(self) -> Result<Duration, Stopped> {
        Ok(self.request_time()?.min(WORKER_START_UP_TIMEOUT))
    }

    /// A worker start within `start` that stopped. Its time limit is the deadline's
    /// only when the deadline cut the start short; at the worker's own limit no
    /// program ran, so the worker did not start (R1124og-PG-909).
    fn not_started(self, start: Duration, stopped: Stopped) -> Stopped {
        match stopped {
            Stopped::TimeLimit(_) if start < WORKER_START_UP_TIMEOUT => {
                Stopped::TimeLimit(self.total)
            }
            Stopped::TimeLimit(after) => Stopped::NotStarted(after),
            other => other,
        }
    }
}

/// Reading one DWG file, or one drawing as an underlay, has no deadline: it ends, is
/// cancelled by the user, or stops at the worker's memory limit. A century stands in
/// for "never" where the worker client wants a time.
const UNTIL_CANCELLED: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// Why the worker gave no answer.
enum Stopped {
    Cancelled,
    TimeLimit(Duration),
    /// A new worker did not answer within its own start-up time; no request ran.
    NotStarted(Duration),
    MemoryLimit,
    Failed(WorkerError),
}

/// Why a DWG file was not read as DXF.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DwgConversionError {
    /// The DWG reader refused the file.
    Refused(DwgRefusal),
    Cancelled,
    /// Reading needed more memory than the worker may commit.
    MemoryLimit,
    /// The worker could not be started or stopped otherwise.
    WorkerFailed(WorkerError),
    /// No directory could be made for the DXF text the worker writes.
    OutputDirectory(std::io::ErrorKind),
    /// The DXF text the worker wrote could not be read back, for example for lack of memory.
    Output(WorkerError),
    /// The DXF text read back is not the text the worker wrote.
    OutputDigestMismatch,
}

impl fmt::Display for DwgConversionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(formatter),
            Self::Cancelled => formatter.write_str("reading the DWG file was cancelled"),
            Self::MemoryLimit => write!(
                formatter,
                "reading the DWG file needed more than {} GiB of memory and was stopped; the \
                 file is damaged or declares sizes it does not hold",
                PROGRAM_WORKER_MEMORY_BYTES >> 30
            ),
            Self::WorkerFailed(error) => {
                write!(
                    formatter,
                    "the process that reads DWG files stopped: {error}"
                )
            }
            Self::Output(error) => {
                write!(
                    formatter,
                    "the DXF of the DWG drawing could not be read back: {error}"
                )
            }
            Self::OutputDirectory(kind) => write!(
                formatter,
                "no directory could be made for the DXF of the DWG drawing: {kind}"
            ),
            Self::OutputDigestMismatch => {
                formatter.write_str("the DXF file does not match the worker's digest")
            }
        }
    }
}

impl std::error::Error for DwgConversionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            Self::WorkerFailed(error) | Self::Output(error) => Some(error),
            _ => None,
        }
    }
}

/// Why a SketchUp file was not read as GLB.
#[derive(Clone, Debug, PartialEq)]
pub enum SkpConversionError {
    /// The SketchUp reader refused the file.
    Refused(SkpRefusal),
    Cancelled,
    /// Reading needed more memory than the worker may commit.
    MemoryLimit,
    /// The worker could not be started, or stopped otherwise: a file nested deeper than the
    /// reader's stack ends it too.
    WorkerFailed(WorkerError),
    /// No directory could be made for the GLB the worker writes.
    OutputDirectory(std::io::ErrorKind),
    /// The GLB the worker wrote could not be read back.
    Output(WorkerError),
    /// The GLB read back is not the one the worker wrote.
    OutputDigestMismatch,
}

impl fmt::Display for SkpConversionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(formatter),
            Self::Cancelled => formatter.write_str("reading the SketchUp file was cancelled"),
            Self::MemoryLimit => write!(
                formatter,
                "reading the SketchUp file needed more than {} GiB of memory and was stopped: \
                 the file is damaged or declares sizes it does not hold, or its model is \
                 larger than one import reads. Open it in SketchUp; if it opens, purge what \
                 it does not use (Window > Model Info > Statistics > Purge Unused) or save \
                 parts of it as separate files, then import them one by one",
                PROGRAM_WORKER_MEMORY_BYTES >> 30
            ),
            Self::WorkerFailed(error) => write!(
                formatter,
                "the process that reads SketchUp files stopped: {error}"
            ),
            Self::Output(error) => write!(
                formatter,
                "the GLB of the SketchUp model could not be read back: {error}"
            ),
            Self::OutputDirectory(kind) => write!(
                formatter,
                "no directory could be made for the GLB of the SketchUp model: {kind}"
            ),
            Self::OutputDigestMismatch => {
                formatter.write_str("the GLB file does not match the worker's digest")
            }
        }
    }
}

impl std::error::Error for SkpConversionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            Self::WorkerFailed(error) | Self::Output(error) => Some(error),
            _ => None,
        }
    }
}

pub struct ProgramWorker {
    executable: PathBuf,
    executable_sha256: String,
    deadline: Duration,
    running: Option<ExactWorkerClient>,
}

impl ProgramWorker {
    /// Checks the worker executable; the process starts with the first evaluation.
    ///
    /// # Errors
    /// The executable is not an absolute path to a bounded file.
    pub fn new(executable: impl AsRef<Path>) -> Result<Self, WorkerError> {
        let (executable, executable_sha256) = exact_worker_identity(executable.as_ref())?;
        Ok(Self {
            executable,
            executable_sha256,
            deadline: EVALUATION_TIME + DEADLINE_MARGIN,
            running: None,
        })
    }

    /// Stops an evaluation after `deadline` instead of its own limit; tests use
    /// it to reach the deadline quickly.
    #[must_use]
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    /// Process id of the worker that evaluates the next program, if one runs.
    pub fn process_id(&mut self) -> Option<u32> {
        let running = self.running.as_mut()?;
        running.is_alive().then(|| running.child.id())
    }

    /// Evaluates like [`ketchup_program::evaluate_cancellable`], in the worker.
    ///
    /// # Errors
    /// As the program itself, plus `cancelled`, `time_limit`, `memory_limit` and
    /// `worker_failed` when the worker was stopped or died.
    pub fn evaluate(
        &mut self,
        file_name: &str,
        source: &str,
        overrides: &BTreeMap<String, f64>,
        cancel: &CancelToken,
    ) -> Result<Evaluated, ProgramError> {
        self.evaluate_within(file_name, source, overrides, self.deadline, cancel)
    }

    /// [`Self::evaluate`] that also ends by `deadline`, the one its checks share.
    ///
    /// # Errors
    /// As [`Self::evaluate`].
    pub fn evaluate_by(
        &mut self,
        file_name: &str,
        source: &str,
        overrides: &BTreeMap<String, f64>,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<Evaluated, ProgramError> {
        let own = self.deadline;
        let input = program_input(file_name, source, overrides);
        let shared = |stopped: Stopped| deadline.stopped(stopped).checks_error();
        let start = deadline.start_up().map_err(Stopped::checks_error)?;
        let mut running = self
            .worker(cancel, start)
            .map_err(|stopped| deadline.not_started(start, stopped).checks_error())?;
        let left = match deadline.request_time() {
            Ok(left) => left,
            Err(stopped) => {
                self.running = Some(running);
                return Err(stopped.checks_error());
            }
        };
        let reply = running.evaluate_program(input, cancel.flag(), own.min(left));
        // Its own limit stays its own; a stop at the time the checks left is theirs
        // (review 2026-11-24 og PG-909).
        let answer = self.answer(running, reply);
        if left < own {
            answer.map_err(shared)?.into()
        } else {
            answer.map_err(Stopped::program_error)?.into()
        }
    }

    fn evaluate_within(
        &mut self,
        file_name: &str,
        source: &str,
        overrides: &BTreeMap<String, f64>,
        time: Duration,
        cancel: &CancelToken,
    ) -> Result<Evaluated, ProgramError> {
        let input = program_input(file_name, source, overrides);
        self.call(cancel, |client| {
            client.evaluate_program(input, cancel.flag(), time)
        })
        .map_err(Stopped::program_error)?
        .into()
    }

    /// Evaluates and reports like [`ketchup_program::run`], in the worker: the
    /// evaluation keeps its own limit, and both end by `deadline`.
    ///
    /// # Errors
    /// As [`Self::evaluate`] and [`Self::report`].
    pub fn run(
        &mut self,
        file_name: &str,
        source: &str,
        overrides: &BTreeMap<String, f64>,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<(Evaluated, Report), ProgramError> {
        let evaluated = self.evaluate_by(file_name, source, overrides, deadline, cancel)?;
        let report = self.report(&evaluated, deadline, cancel)?;
        Ok((evaluated, report))
    }

    /// [`ketchup_program::report`] of `evaluated` in the worker, under the
    /// memory limit of an evaluation, by `deadline`: on a large model the checks
    /// cost far more than the evaluation and have no bound of their own.
    ///
    /// # Errors
    /// `report_too_large`, or `cancelled`, `time_limit`, `memory_limit` and
    /// `worker_failed` when the worker was stopped or died.
    pub fn report(
        &mut self,
        evaluated: &Evaluated,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<Report, ProgramError> {
        self.report_of(evaluated, false, deadline, cancel)
    }

    /// [`ketchup_program::report_before_exact`] in the worker, like [`Self::report`].
    ///
    /// # Errors
    /// As [`Self::report`].
    pub fn report_before_exact(
        &mut self,
        evaluated: &Evaluated,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<Report, ProgramError> {
        self.report_of(evaluated, true, deadline, cancel)
    }

    fn report_of(
        &mut self,
        evaluated: &Evaluated,
        before_exact: bool,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<Report, ProgramError> {
        let input = evaluated.clone().into();
        let outcome = self
            .call_by(deadline, cancel, |client, time| {
                client.report_program(input, before_exact, cancel.flag(), time)
            })
            .map_err(Stopped::report_error)?;
        match outcome {
            ReportOutcome::Reported(report) => Ok(report.with_part_sources(evaluated)),
            ReportOutcome::Failed(error) => Err(error),
        }
    }

    /// [`ketchup_program::refine`] in the worker, under the memory limit of a
    /// report and by the deadline of the report it refines.
    ///
    /// # Errors
    /// As [`Self::report`].
    pub fn refine(
        &mut self,
        model: &ProgramModel,
        exact: &ExactShapes,
        deadline: CheckDeadline,
        cancel: &CancelToken,
    ) -> Result<Refined, ProgramError> {
        let input = RefineInput {
            model: model.clone(),
            exact: exact.clone(),
        };
        let outcome = self
            .call_by(deadline, cancel, |client, time| {
                client.refine_report(input, cancel.flag(), time)
            })
            .map_err(Stopped::report_error)?;
        match outcome {
            RefineOutcome::Refined(refined) => Ok(*refined),
            RefineOutcome::Failed(error) => Err(error),
        }
    }

    /// [`ketchup_dwg::dwg_to_dxf`] in the worker, for DXF text of any size: the worker
    /// writes it to a file of its own, read back whole here. A DXF of more than
    /// `max_pairs` group-code pairs is refused in the worker and never read here.
    ///
    /// # Errors
    /// The reader refused the file, the worker was stopped or died, or its DXF
    /// text could not be read back.
    pub fn convert_dwg(
        &mut self,
        dwg: &[u8],
        max_pairs: usize,
        cancel: &CancelToken,
    ) -> Result<DwgDrawing, DwgConversionError> {
        let directory = tempfile::tempdir()
            .map_err(|error| DwgConversionError::OutputDirectory(error.kind()))?;
        let output = directory.path().join("drawing.dxf");
        let input = DwgInput {
            dwg: dwg.to_vec(),
            output: output.clone(),
            max_pairs,
        };
        let outcome = self
            .call(cancel, |client| {
                client.convert_dwg(input, cancel.flag(), UNTIL_CANCELLED)
            })
            .map_err(Stopped::dwg_error)?;
        let (dxf_sha256, version, skipped) = match outcome {
            DwgOutcome::Converted {
                dxf_sha256,
                version,
                skipped,
            } => (dxf_sha256, version, skipped),
            DwgOutcome::Refused(refusal) => return Err(DwgConversionError::Refused(refusal)),
        };
        let dxf = crate::read_regular_file(&output, "DXF of the DWG drawing")
            .map_err(DwgConversionError::Output)?;
        if sha256_hex(&dxf) != dxf_sha256 {
            return Err(DwgConversionError::OutputDigestMismatch);
        }
        Ok(DwgDrawing {
            dxf,
            version,
            skipped: skipped
                .into_iter()
                .map(|(record_type, count)| ketchup_dwg::SkippedRecords { record_type, count })
                .collect(),
        })
    }

    /// [`ketchup_skp::skp_to_glb`] in the worker, for a GLB of at most `max_glb_bytes`: the
    /// worker writes it to a file of its own, read back whole here.
    ///
    /// # Errors
    /// The reader refused the file, the worker was stopped or died, or its GLB could not be
    /// read back.
    pub fn convert_skp(
        &mut self,
        skp: &[u8],
        max_glb_bytes: usize,
        cancel: &CancelToken,
    ) -> Result<SkpModel, SkpConversionError> {
        let directory = tempfile::tempdir()
            .map_err(|error| SkpConversionError::OutputDirectory(error.kind()))?;
        let output = directory.path().join("model.glb");
        let input = SkpInput {
            skp: skp.to_vec(),
            output: output.clone(),
            max_glb_bytes,
        };
        let outcome = self
            .call(cancel, |client| {
                client.convert_skp(input, cancel.flag(), UNTIL_CANCELLED)
            })
            .map_err(Stopped::skp_error)?;
        let (glb_sha256, version, verified, left_out, tags, node_tags, node_hidden) = match outcome
        {
            SkpOutcome::Converted {
                glb_sha256,
                version,
                verified,
                left_out,
                tags,
                node_tags,
                node_hidden,
            } => (
                glb_sha256,
                version,
                verified,
                left_out,
                tags,
                node_tags,
                node_hidden,
            ),
            SkpOutcome::Refused(refusal) => return Err(SkpConversionError::Refused(refusal)),
        };
        let glb = crate::read_regular_file(&output, "GLB of the SketchUp model")
            .map_err(SkpConversionError::Output)?;
        if sha256_hex(&glb) != glb_sha256 {
            return Err(SkpConversionError::OutputDigestMismatch);
        }
        Ok(SkpModel {
            glb,
            version,
            verified,
            left_out: left_out
                .into_iter()
                .map(|(code, count)| ketchup_skp::LeftOut { code, count })
                .collect(),
            tags: tags
                .into_iter()
                .map(|(name, visible)| ketchup_skp::SkpTag { name, visible })
                .collect(),
            node_tags,
            node_hidden,
        })
    }

    /// Reads the drawing `input` names as an underlay in the worker, which writes its
    /// lines to `input.output`.
    ///
    /// # Errors
    /// The drawing was refused, or the worker was stopped or died.
    pub fn read_underlay(
        &mut self,
        input: UnderlayInput,
        cancel: &CancelToken,
    ) -> Result<UnderlayRead, UnderlayReadError> {
        let outcome = self
            .call(cancel, |client| {
                client.read_underlay(input, cancel.flag(), UNTIL_CANCELLED)
            })
            .map_err(Stopped::underlay_error)?;
        match outcome {
            UnderlayOutcome::Read(read) => Ok(*read),
            UnderlayOutcome::Refused(refusal) => Err(UnderlayReadError::Refused(refusal)),
        }
    }

    /// Writes the drawing `input` names back as DXF with its changes, in the worker,
    /// to `input.output`, within `time`; gives the bytes written and what the read of a DWG
    /// source left out.
    ///
    /// # Errors
    /// The drawing or its changes were refused, or the worker was stopped, ran out of
    /// time or died.
    pub fn write_underlay(
        &mut self,
        input: UnderlayWriteInput,
        time: Duration,
        cancel: &CancelToken,
    ) -> Result<UnderlayWritten, UnderlayReadError> {
        let outcome = self
            .call(cancel, |client| {
                client.write_underlay(input, cancel.flag(), time)
            })
            .map_err(Stopped::underlay_error)?;
        match outcome {
            UnderlayWriteOutcome::Written(written) => Ok(written),
            UnderlayWriteOutcome::Refused(refusal) => Err(UnderlayReadError::Refused(refusal)),
        }
    }

    /// [`Self::call`] with the time `deadline` has left: starting a worker takes only
    /// what is left, and the request gets what the start left, so the check still
    /// ends by its deadline (R1122ac, review §4 P3).
    fn call_by<T>(
        &mut self,
        deadline: CheckDeadline,
        cancel: &CancelToken,
        request: impl FnOnce(&mut ExactWorkerClient, Duration) -> Result<T, WorkerError>,
    ) -> Result<T, Stopped> {
        let start = deadline.start_up()?;
        let mut running = self
            .worker(cancel, start)
            .map_err(|stopped| deadline.not_started(start, stopped))?;
        let time = match deadline.request_time() {
            Ok(time) => time,
            Err(stopped) => {
                self.running = Some(running);
                return Err(stopped);
            }
        };
        let reply = request(&mut running, time);
        self.answer(running, reply)
            .map_err(|stopped| deadline.stopped(stopped))
    }

    /// Sends one request to the running worker, starting one if none runs.
    fn call<T>(
        &mut self,
        cancel: &CancelToken,
        request: impl FnOnce(&mut ExactWorkerClient) -> Result<T, WorkerError>,
    ) -> Result<T, Stopped> {
        let mut running = self.worker(cancel, WORKER_START_UP_TIMEOUT)?;
        let reply = request(&mut running);
        self.answer(running, reply)
    }

    /// The running worker, or a new one started within `start`.
    fn worker(
        &mut self,
        cancel: &CancelToken,
        start: Duration,
    ) -> Result<ExactWorkerClient, Stopped> {
        if cancel.is_cancelled() {
            return Err(Stopped::Cancelled);
        }
        let alive = self
            .running
            .as_mut()
            .is_some_and(ExactWorkerClient::is_alive);
        match self.running.take() {
            Some(running) if alive => Ok(running),
            _ => self.spawn(cancel, start),
        }
    }

    /// Keeps the worker that answered; one that failed was killed by its client and is
    /// dropped here.
    fn answer<T>(
        &mut self,
        running: ExactWorkerClient,
        reply: Result<T, WorkerError>,
    ) -> Result<T, Stopped> {
        match reply {
            Ok(reply) => {
                self.running = Some(running);
                Ok(reply)
            }
            Err(error) => Err(stopped(error)),
        }
    }

    fn spawn(&self, cancel: &CancelToken, start: Duration) -> Result<ExactWorkerClient, Stopped> {
        let executable = verify_exact_worker_identity(&self.executable, &self.executable_sha256)
            .map_err(Stopped::Failed)?;
        let mut client =
            ExactWorkerClient::spawn_guarded_with(executable, PROGRAM_WORKER_MEMORY_BYTES)
                .map_err(Stopped::Failed)?;
        client.ping_within(cancel.flag(), start).map_err(stopped)?;
        Ok(client)
    }
}

/// The worker process: answers the handshake, evaluates programs and reads DWG
/// files until its input closes. The parent kills it to cancel or stop it, so
/// it needs no token.
pub fn run_stdio() {
    crate::child_process::exit_with_parent();
    crate::child_process::keep_memory_limit();
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    loop {
        // Any frame its length can declare: the job's memory limit bounds what this holds.
        let reply = match read_frame::<WorkerRequest>(&mut stdin, ANY_FRAME_BYTES) {
            Frame::Message(WorkerRequest::Hello) => WorkerReply::Hello {
                protocol: protocol_identity().to_owned(),
            },
            Frame::Message(WorkerRequest::EvaluateProgram(input)) => {
                WorkerReply::Program(Box::new(
                    ketchup_program::evaluate(&input.file_name, &input.source, &input.overrides)
                        .into(),
                ))
            }
            Frame::Message(WorkerRequest::ReportProgram(input)) => {
                let report = ketchup_program::report(&Evaluated::from(*input));
                WorkerReply::Report(Box::new(ReportOutcome::Reported(Box::new(report))))
            }
            Frame::Message(WorkerRequest::ReportBeforeExact(input)) => {
                let report = ketchup_program::report_before_exact(&Evaluated::from(*input));
                WorkerReply::Report(Box::new(ReportOutcome::Reported(Box::new(report))))
            }
            Frame::Message(WorkerRequest::RefineReport(input)) => {
                let refined = ketchup_program::refine(&input.model, &input.exact);
                WorkerReply::Refined(Box::new(RefineOutcome::Refined(Box::new(refined))))
            }
            Frame::Message(WorkerRequest::ConvertDwg(input)) => {
                WorkerReply::Dwg(Box::new(DwgOutcome::convert(&input)))
            }
            Frame::Message(WorkerRequest::ConvertSkp(input)) => {
                WorkerReply::Skp(Box::new(SkpOutcome::convert(&input)))
            }
            Frame::Message(WorkerRequest::ReadUnderlay(input)) => {
                WorkerReply::Underlay(Box::new(read_underlay(&input)))
            }
            Frame::Message(WorkerRequest::WriteUnderlay(input)) => {
                WorkerReply::UnderlayWritten(Box::new(write_underlay(&input)))
            }
            Frame::Message(_) | Frame::Malformed(_) => {
                WorkerReply::Failure(WorkerFailure::invalid_request())
            }
            Frame::Closed | Frame::TooLarge | Frame::Transport(_) => break,
        };
        if write_reply(&mut stdout, &reply, MAX_REPLY_FRAME_BYTES).is_err() {
            break;
        }
    }
}

/// Writes `reply`; a report or refined list larger than `max_bytes` goes with
/// only its first relations, halved until it fits, and only then with fewer
/// issues, halved as well; any other too large reply goes as its failure.
fn write_reply(
    out: &mut impl std::io::Write,
    reply: &WorkerReply,
    max_bytes: usize,
) -> std::io::Result<()> {
    let too_large = |error: &std::io::Error| error.kind() == std::io::ErrorKind::InvalidData;
    match write_frame(out, reply, max_bytes) {
        Err(error) if too_large(&error) => {}
        written => return written,
    }
    let (issues, relations) = listed(reply);
    let halved =
        |count: usize| std::iter::successors(Some(count), |k| (*k > 0).then(|| k / 2)).skip(1);
    let attempts = halved(relations)
        .map(|kept| (issues, kept))
        .chain(halved(issues).map(|kept| (kept, 0)));
    for (issues, relations) in attempts {
        let Some(first) = first_listed(reply, issues, relations) else {
            break;
        };
        match write_frame(out, &first, max_bytes) {
            Err(error) if too_large(&error) => {}
            written => return written,
        }
    }
    write_frame(out, &failed_too_large(reply), max_bytes)
}

/// How many issues and relations a report or refined list holds.
fn listed(reply: &WorkerReply) -> (usize, usize) {
    match reply {
        WorkerReply::Report(outcome) => match outcome.as_ref() {
            ReportOutcome::Reported(report) => (report.issues.len(), report.relations.len()),
            ReportOutcome::Failed(_) => (0, 0),
        },
        WorkerReply::Refined(outcome) => match outcome.as_ref() {
            RefineOutcome::Refined(refined) => (refined.issues.len(), refined.relations.len()),
            RefineOutcome::Failed(_) => (0, 0),
        },
        _ => (0, 0),
    }
}

fn first_listed(reply: &WorkerReply, issues: usize, relations: usize) -> Option<WorkerReply> {
    match reply {
        WorkerReply::Report(outcome) => match outcome.as_ref() {
            ReportOutcome::Reported(report) => Some(WorkerReply::Report(Box::new(
                ReportOutcome::Reported(Box::new(report.first(issues, relations))),
            ))),
            ReportOutcome::Failed(_) => None,
        },
        WorkerReply::Refined(outcome) => match outcome.as_ref() {
            RefineOutcome::Refined(refined) => Some(WorkerReply::Refined(Box::new(
                RefineOutcome::Refined(Box::new(refined.first(issues, relations))),
            ))),
            RefineOutcome::Failed(_) => None,
        },
        _ => None,
    }
}

/// What the worker answers instead of a reply larger than its frame.
fn failed_too_large(reply: &WorkerReply) -> WorkerReply {
    let error = || ProgramError {
        code: "report_too_large",
        message: format!(
            "the program's report does not fit one reply of {} MiB even without its issues \
             and relations; check fewer parts at a time",
            MAX_REPLY_FRAME_BYTES >> 20
        ),
        location: None,
    };
    match reply {
        WorkerReply::Report(_) => WorkerReply::Report(Box::new(ReportOutcome::Failed(error()))),
        WorkerReply::Refined(_) => WorkerReply::Refined(Box::new(RefineOutcome::Failed(error()))),
        _ => WorkerReply::Failure(WorkerFailure::code("resource_limit")),
    }
}

fn program_input(file_name: &str, source: &str, overrides: &BTreeMap<String, f64>) -> ProgramInput {
    ProgramInput {
        file_name: file_name.to_owned(),
        source: source.to_owned(),
        overrides: overrides.clone(),
    }
}

fn stopped(error: WorkerError) -> Stopped {
    match error {
        WorkerError::Cancelled => Stopped::Cancelled,
        WorkerError::RequestTimedOut(after) => Stopped::TimeLimit(after),
        WorkerError::MemoryLimit { .. } => Stopped::MemoryLimit,
        error => Stopped::Failed(error),
    }
}

impl Stopped {
    fn program_error(self) -> ProgramError {
        let (code, message) = match self {
            Self::Cancelled => (
                "cancelled",
                "program evaluation cancelled: a newer program replaced it".to_owned(),
            ),
            Self::TimeLimit(after) => (
                "time_limit",
                format!(
                    "the program ran longer than {} s and was stopped; shorten loops or split the calculation",
                    after.as_secs()
                ),
            ),
            Self::MemoryLimit => (
                "memory_limit",
                format!(
                    "the program needed more than {} GiB of memory and was stopped; build smaller strings, lists or dictionaries",
                    PROGRAM_WORKER_MEMORY_BYTES >> 30
                ),
            ),
            Self::NotStarted(after) => (
                "worker_failed",
                format!(
                    "the process that evaluates programs did not answer within {} s of starting; \
                     no program ran, so try again once the machine is less busy",
                    after.as_secs()
                ),
            ),
            Self::Failed(error) => (
                "worker_failed",
                format!("the process that evaluates programs stopped: {error}"),
            ),
        };
        ProgramError {
            code,
            message,
            location: None,
        }
    }

    /// [`Self::program_error`] of a stop at the deadline the program and its checks
    /// share: a time limit is that deadline's.
    fn checks_error(self) -> ProgramError {
        match self {
            Self::TimeLimit(total) => ketchup_program::check_time_limit(total),
            other => other.program_error(),
        }
    }

    fn report_error(self) -> ProgramError {
        let message = match &self {
            Self::TimeLimit(after) => format!(
                "checking the program's model (collisions, relations, loads) took longer than {} s \
                 and was stopped; too many parts overlap or touch one another",
                after.as_secs()
            ),
            Self::MemoryLimit => format!(
                "checking the program's model (collisions, relations, loads) needed more than {} GiB \
                 of memory and was stopped; too many parts overlap or touch one another",
                PROGRAM_WORKER_MEMORY_BYTES >> 30
            ),
            Self::Cancelled | Self::NotStarted(_) | Self::Failed(_) => {
                return self.program_error();
            }
        };
        ProgramError {
            message,
            ..self.program_error()
        }
    }

    fn dwg_error(self) -> DwgConversionError {
        match self {
            Self::Cancelled => DwgConversionError::Cancelled,
            Self::TimeLimit(after) | Self::NotStarted(after) => {
                DwgConversionError::WorkerFailed(WorkerError::RequestTimedOut(after))
            }
            Self::MemoryLimit => DwgConversionError::MemoryLimit,
            Self::Failed(error) => DwgConversionError::WorkerFailed(error),
        }
    }

    fn skp_error(self) -> SkpConversionError {
        match self {
            Self::Cancelled => SkpConversionError::Cancelled,
            Self::TimeLimit(after) | Self::NotStarted(after) => {
                SkpConversionError::WorkerFailed(WorkerError::RequestTimedOut(after))
            }
            Self::MemoryLimit => SkpConversionError::MemoryLimit,
            Self::Failed(error) => SkpConversionError::WorkerFailed(error),
        }
    }

    fn underlay_error(self) -> UnderlayReadError {
        match self {
            Self::Cancelled => UnderlayReadError::Cancelled,
            Self::TimeLimit(after) | Self::NotStarted(after) => {
                UnderlayReadError::WorkerFailed(WorkerError::RequestTimedOut(after))
            }
            Self::MemoryLimit => UnderlayReadError::MemoryLimit,
            Self::Failed(error) => UnderlayReadError::WorkerFailed(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_program::{Issue, REPORT_TRUNCATED, Severity};

    /// R1124og-PG-909: a worker that did not answer its start-up handshake within its
    /// own limit ran no program, so the shared deadline and the program are not
    /// blamed; only a start the deadline cut short is the deadline's.
    #[test]
    fn a_worker_that_did_not_start_is_not_blamed_on_the_shared_deadline() {
        let deadline = CheckDeadline::after(Duration::from_secs(60));
        let Ok(start) = deadline.start_up() else {
            panic!("time is left")
        };
        assert_eq!(start, WORKER_START_UP_TIMEOUT);
        let error = deadline
            .not_started(start, Stopped::TimeLimit(start))
            .checks_error();
        assert_eq!(error.code, "worker_failed", "{}", error.message);
        assert!(
            error
                .message
                .contains("did not answer within 30 s of starting; no program ran"),
            "{}",
            error.message
        );
        assert!(!error.message.contains("shorten"), "{}", error.message);

        let short = CheckDeadline::after(Duration::from_secs(10));
        let Ok(start) = short.start_up() else {
            panic!("time is left")
        };
        assert!(start < WORKER_START_UP_TIMEOUT);
        let error = short
            .not_started(start, Stopped::TimeLimit(start))
            .checks_error();
        let expected = ketchup_program::check_time_limit(Duration::from_secs(10));
        assert_eq!(
            (error.code, error.message),
            (expected.code, expected.message)
        );
    }

    #[test]
    fn report_loads_keep_precision_in_worker_frames_but_round_in_json() {
        use ketchup_program::loads::{JointLoad, Tension};

        let source = r#"
load_path(only = ["frame"])
self_weight(["frame"])
box("member", (3000.125, 100, 200), material = "C24", tags = ["frame"])
"#;
        let (_, mut report) = ketchup_program::run("test.star", source, &BTreeMap::new()).unwrap();
        let member = &mut report.loads.members[0];
        member.loads_n.insert("imposed".into(), 2298.650160964894);
        report.loads.joints.insert(
            "hold".into(),
            JointLoad {
                loads_n: BTreeMap::new(),
                missing: Vec::new(),
                tension: Some(Tension {
                    design_n: 15.375,
                    characteristic_n: 10.25,
                    lifted_by: vec!["wind".into()],
                }),
            },
        );
        let json = serde_json::to_value(&report).unwrap();
        let member = &json["loads"]["members"][0];
        assert_eq!(member["length_mm"], 3000.1);
        assert_eq!(member["loads_n"]["imposed"], 2298.7);
        let pull = &json["loads"]["joints"]["hold"]["tension"];
        assert_eq!(pull["design_n"], 15.4);
        assert_eq!(pull["characteristic_n"], 10.3);

        let expected = report.loads.clone();
        let reply = WorkerReply::Report(Box::new(ReportOutcome::Reported(Box::new(report))));
        let mut out = Vec::new();
        write_reply(&mut out, &reply, MAX_REPLY_FRAME_BYTES).unwrap();
        let Frame::Message(WorkerReply::Report(outcome)) =
            read_frame(&mut out.as_slice(), MAX_REPLY_FRAME_BYTES)
        else {
            panic!("expected a report reply");
        };
        let ReportOutcome::Reported(received) = *outcome else {
            panic!("expected a complete report");
        };
        assert_eq!(received.loads, expected);
    }

    /// Thirty boxes that all overlap: 435 pairs, the first of them collisions.
    fn overlapping() -> Evaluated {
        let source =
            "for i in range(30):\n    box(\"b%d\" % i, (100, 100, 100), at=(0, i * 0.01, 0))\n";
        ketchup_program::evaluate("test.star", source, &BTreeMap::new()).unwrap()
    }

    /// `reply` as written to a frame of a third of its size, and read back.
    fn written_in_a_third(reply: &WorkerReply) -> WorkerReply {
        let max_bytes = crate::protocol::encode_frame(reply, usize::MAX)
            .unwrap()
            .len()
            / 3;
        let mut out = Vec::new();
        write_reply(&mut out, reply, max_bytes).unwrap();
        match read_frame(&mut out.as_slice(), max_bytes) {
            Frame::Message(reply) => reply,
            other => panic!("{other:?}"),
        }
    }

    fn assert_names_the_rest(issues: &[Issue], whole: usize) {
        let notes: Vec<_> = issues
            .iter()
            .filter(|issue| issue.kind == REPORT_TRUNCATED)
            .collect();
        assert_eq!(notes.len(), 1, "{issues:?}");
        assert_eq!(
            notes[0].severity,
            Severity::Error,
            "collisions were left out"
        );
        assert!(
            notes[0].message.contains(&format!("of its {whole} issues")),
            "{}",
            notes[0].message
        );
    }

    /// A report too large for one reply is no longer refused whole: it lists
    /// its first issues and relations and says how many it leaves out (PRG-1).
    #[test]
    fn a_report_past_its_reply_lists_its_first_issues_and_names_the_rest() {
        let mut whole = ketchup_program::report(&overlapping());
        // The checks list the first collisions only: a report of more issues
        // is made of copies of theirs.
        let issues = whole.issues.iter().cycle().take(435).cloned().collect();
        whole.set_issues(issues);
        assert!(
            !whole.ok && whole.issues.len() > 400,
            "{}",
            whole.issues.len()
        );
        let reply = WorkerReply::Report(Box::new(ReportOutcome::Reported(Box::new(whole.clone()))));
        let WorkerReply::Report(outcome) = written_in_a_third(&reply) else {
            panic!("not a report");
        };
        let ReportOutcome::Reported(first) = *outcome else {
            panic!("{outcome:?}");
        };
        assert!(first.issues.len() < whole.issues.len());
        assert!(first.relations.len() < whole.relations.len());
        assert!(!first.ok);
        assert_eq!(first.params, whole.params);
        assert_eq!(first.bom, whole.bom);
        assert_names_the_rest(&first.issues, whole.issues.len());
    }

    /// D-3 (review 2026-10-17): relations go first, so a report too large only
    /// for its relations keeps every issue, and it counts the whole report.
    #[test]
    fn a_report_too_large_for_its_relations_leaves_out_relations_before_issues() {
        let mut whole = ketchup_program::report(&overlapping());
        let few = whole.issues[..3].to_vec();
        let relations = whole.relations.clone();
        whole.set_issues(few.clone());
        whole.relations = relations;
        assert!(whole.relations.len() > 400, "{}", whole.relations.len());
        let reply = WorkerReply::Report(Box::new(ReportOutcome::Reported(Box::new(whole.clone()))));
        let WorkerReply::Report(outcome) = written_in_a_third(&reply) else {
            panic!("not a report");
        };
        let ReportOutcome::Reported(first) = *outcome else {
            panic!("{outcome:?}");
        };
        assert!(first.relations.len() < whole.relations.len());
        for issue in &few {
            assert!(first.issues.contains(issue), "{issue:?} left out");
        }
        assert_eq!(first.issues.len(), few.len() + 1, "{:?}", first.issues);
    }

    #[test]
    fn a_refined_list_past_its_reply_keeps_its_first_issues_too() {
        let evaluated = overlapping();
        let whole = ketchup_program::refine(&evaluated.model, &ExactShapes::default());
        let reply = WorkerReply::Refined(Box::new(RefineOutcome::Refined(Box::new(whole.clone()))));
        let WorkerReply::Refined(outcome) = written_in_a_third(&reply) else {
            panic!("not a refined list");
        };
        let RefineOutcome::Refined(first) = *outcome else {
            panic!("{outcome:?}");
        };
        assert!(first.issues.len() < whole.issues.len());
        assert_names_the_rest(&first.issues, whole.issues.len());
    }
}
