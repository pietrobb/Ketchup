//! Transport owns sockets and bounded messages only, never the GUI/store.
use super::admission::{AUTHENTICATED, EVICTED, PENDING, Pending};
use super::*;
use crate::delivery::Deliver;
use ketchup_model::persistence::ContainerData;
use ketchup_rejection::{Reason, dropped};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::AtomicU8,
    time::{Duration, Instant},
};

const IO_DEADLINE: Duration = Duration::from_secs(2);
const STOP_POLL: Duration = Duration::from_millis(25);
const MAX_CONNECTIONS: usize = 4;

pub(super) fn start(context: egui::Context) -> io::Result<LiveBridge> {
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
    start_with_token(context, token)
}
pub(super) fn start_with_token(context: egui::Context, token: String) -> io::Result<LiveBridge> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let (sender, queue) = mpsc::sync_channel(QUEUE_CAPACITY);
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&stopped);
    let superseded = Arc::new(OnceLock::new());
    let taken_over = Arc::clone(&superseded);
    let active_connections = Arc::new(AtomicUsize::new(0));
    let connection_count = Arc::clone(&active_connections);
    let secret = token.clone();
    let worker = std::thread::Builder::new()
        .name("ketchup-live-bridge".into())
        .spawn(move || {
            let mut session = 0_u64;
            let mut pending = Pending::default();
            while !stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, peer)) if peer.ip().is_loopback() => {
                        let Some((permit, authenticated)) =
                            pending.admit(&connection_count, MAX_CONNECTIONS)
                        else {
                            continue;
                        };
                        let Some(next) = session.checked_add(1) else {
                            break;
                        };
                        session = next;
                        let secret = secret.clone();
                        let sender = sender.clone();
                        let stop = Arc::clone(&stop);
                        let taken_over = Arc::clone(&taken_over);
                        let context = context.clone();
                        let spawned = std::thread::Builder::new()
                            .name(format!("ketchup-live-client-{session}"))
                            .spawn(move || {
                                let _permit = permit;
                                let served = serve(
                                    stream,
                                    session,
                                    &secret,
                                    &sender,
                                    Shutdown {
                                        stop: &stop,
                                        superseded: &taken_over,
                                    },
                                    &context,
                                    &authenticated,
                                );
                                // A client that hung up or broke the protocol is
                                // disconnected below like one that said goodbye.
                                dropped(served, Reason::NobodyWaiting);
                                if authenticated.load(Ordering::Acquire) == AUTHENTICATED {
                                    let (reply, _receiver) = mpsc::sync_channel(1);
                                    sender.deliver(Queued {
                                        session,
                                        id: 0,
                                        request: Request::Disconnect {},
                                        connection_closed: true,
                                        cancelled: Arc::new(AtomicBool::new(false)),
                                        reply,
                                    });
                                    context.request_repaint();
                                }
                            });
                        if let Err(error) = spawned {
                            // The connection closes unserved; the client may try again.
                            ketchup_rejection::log!("a live connection was not served: {error}");
                        }
                    }
                    Ok(_) => {}
                    Err(error) => std::thread::sleep(accept_failure_pause(error.kind())),
                }
            }
        })?;
    Ok(assemble(
        address,
        token,
        stopped,
        superseded,
        Some(worker),
        queue,
        #[cfg(test)]
        active_connections,
    ))
}

/// How long the listener waits after `accept` failed before it accepts again.
/// No failure stops it: a connection reset or aborted before it was accepted
/// (any local process can cause one) is that connection's failure only, and a
/// failure of the listener itself, such as running out of file handles, may
/// pass, so it is tried again after a pause (review 2026-10-31 SEC-80).
fn accept_failure_pause(kind: io::ErrorKind) -> Duration {
    match kind {
        io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::Interrupted => Duration::ZERO,
        io::ErrorKind::WouldBlock => Duration::from_millis(10),
        _ => Duration::from_millis(100),
    }
}

/// A bridge without a socket for the jobs the window itself starts, such as a
/// plugin run from the Plugins menu.
pub(super) fn local() -> LiveBridge {
    let (_sender, queue) = mpsc::sync_channel(1);
    let mut bridge = assemble(
        SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
        String::new(),
        Arc::new(AtomicBool::new(true)),
        Arc::new(OnceLock::new()),
        None,
        queue,
        #[cfg(test)]
        Arc::new(AtomicUsize::new(0)),
    );
    bridge.serves_window = true;
    bridge
}

fn assemble(
    address: SocketAddr,
    token: String,
    stopped: Arc<AtomicBool>,
    superseded: Arc<OnceLock<Takeover>>,
    worker: Option<JoinHandle<()>>,
    queue: mpsc::Receiver<Queued>,
    #[cfg(test)] active_connections: Arc<AtomicUsize>,
) -> LiveBridge {
    LiveBridge {
        address,
        token,
        stopped,
        superseded,
        started: BTreeMap::new(),
        worker,
        #[cfg(test)]
        active_connections,
        queue,
        query: ModelQuery::default(),
        observed: None,
        session: 0,
        client_states: BTreeMap::new(),
        pending: None,
        next_proposal: 1,
        apply_and_verify_job: None,
        program_check_job: None,
        document_epoch: 0,
        program_report: None,
        program_baseline: None,
        exact_baseline: None,
        #[cfg(test)]
        apply_and_verify_fault: None,
        batch_jobs: VecDeque::new(),
        batch_job_key: RandomState::new(),
        next_batch_job: 1,
        image: image::ImageState::default(),
        serves_window: false,
        program_folder: Default::default(),
    }
}

/// Envelope whose request body is parsed only after authentication, so a
/// malformed body can be answered on the same connection with its id.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnvelope {
    version: u32,
    id: u64,
    token: String,
    /// Kept as text: a stranger's body never becomes a JSON tree.
    request: Box<serde_json::value::RawValue>,
}

use ketchup_mcp::{DEFAULT_RESPONSE_WAIT, SUPERSEDED_BY_ANOTHER_CLIENT};

/// How long the connection waits for the UI thread's answer. A verified edit
/// may legitimately run up to its own `timeout_ms`, so the connection must not
/// give up (and cancel it) before the job's deadline does.
fn response_wait(request: &Request) -> Duration {
    match request {
        Request::ApplyAndVerify { timeout_ms, .. } => {
            ketchup_mcp::apply_and_verify_response_wait(*timeout_ms)
        }
        // The user allows it, the plugin runs, then its program is published like apply_and_verify.
        Request::RunPlugin(request) => ketchup_mcp::run_plugin_response_wait(
            request.timeout_ms,
            super::DEFAULT_APPLY_VERIFY_TIMEOUT_MS,
        ),
        Request::ApplyProgram { .. }
        | Request::PatchProgram { .. }
        | Request::SetProgramParams { .. }
        | Request::UseProgramVariant { .. }
        | Request::ProgramFromUnderlay { .. }
        | Request::DrawingExtrude { .. }
        | Request::DrawingRooms(_)
        | Request::DrawingView { .. }
        | Request::DrawingSolidFromViews { .. }
        | Request::SaveProgramVariant { .. }
        | Request::DeleteProgramVariant { .. }
        | Request::ExportProgramVariants { .. }
        | Request::CheckProgram { .. }
        | Request::ValidateProgram { .. }
        | Request::ProgramReport { .. }
        | Request::MeasureFaces { .. }
        | Request::SurfaceControlNet { .. }
        | Request::Mass { .. } => ketchup_mcp::PROGRAM_RESPONSE_WAIT,
        // A large document loads; imports and exports run the exact worker.
        Request::Import { path, .. } => ketchup_mcp::import_response_wait(path),
        Request::Open { .. } | Request::Export(_) | Request::DrawingExport { .. } => {
            ketchup_mcp::OPEN_RESPONSE_WAIT
        }
        Request::ExportDrawings(_) => ketchup_mcp::DRAWINGS_RESPONSE_WAIT,
        _ => DEFAULT_RESPONSE_WAIT,
    }
}

/// Whether answering `request` means something already changed: the document,
/// a file, the window or this connection's handles. Its answer must never ask
/// the client to send it again.
fn has_effect(request: &Request) -> bool {
    match request {
        Request::Status {}
        | Request::Summary {}
        | Request::ListValidators {}
        | Request::Operations { .. }
        | Request::EditContext { .. }
        | Request::Query { .. }
        | Request::Detail { .. }
        | Request::Mass { .. }
        | Request::SurfaceControlNet { .. }
        | Request::WorksetStatus { .. }
        | Request::BatchJobStatus { .. }
        | Request::Program { .. }
        | Request::ProgramContext { .. }
        | Request::ProgramPiece { .. }
        | Request::ProgramReport { .. }
        | Request::CheckProgram { .. }
        | Request::MeasureFaces { .. }
        | Request::ValidateProgram { .. }
        | Request::SavedViews { .. }
        | Request::DrawingSheet(_)
        | Request::UnderlaySnap { .. }
        | Request::UnderlayObjects { .. }
        | Request::UnderlayRegions { .. }
        | Request::UnderlayParallel { .. }
        | Request::Hello { .. }
        | Request::Image(_) => false,
        Request::WorksetCreate { .. }
        | Request::BatchJobStart { .. }
        | Request::BatchJobStep { .. }
        | Request::BatchJobCancel { .. }
        | Request::Propose { .. }
        | Request::Commit { .. }
        | Request::ApplyAndVerify { .. }
        | Request::RunPlugin(_)
        | Request::PatchProgram { .. }
        | Request::SetProgramParams { .. }
        | Request::UseProgramVariant { .. }
        | Request::ProgramFromUnderlay { .. }
        | Request::SaveProgramVariant { .. }
        | Request::DeleteProgramVariant { .. }
        | Request::ExportProgramVariants { .. }
        | Request::ApplyProgram { .. }
        | Request::Undo { .. }
        | Request::Redo { .. }
        | Request::Save { .. }
        | Request::SaveAs { .. }
        | Request::Open { .. }
        | Request::ExportDrawings(_)
        | Request::Import { .. }
        | Request::RemoveUnderlay { .. }
        | Request::FitUnderlay { .. }
        | Request::DrawingRemove { .. }
        | Request::DrawingDiscardRefused(_)
        | Request::DrawingDraw { .. }
        | Request::DrawingDimension(_)
        | Request::DrawingLeader(_)
        | Request::DrawingRetext(_)
        | Request::DrawingRooms(_)
        | Request::DrawingAnnotate(_)
        | Request::DrawingMove { .. }
        | Request::DrawingTrim { .. }
        | Request::DrawingExtend { .. }
        | Request::DrawingOffset { .. }
        | Request::DrawingExport { .. }
        | Request::DrawingExtrude { .. }
        | Request::DrawingView { .. }
        | Request::DrawingSolidFromViews { .. }
        | Request::Export(_)
        | Request::Selection { .. }
        | Request::View { .. }
        | Request::SaveView { .. }
        | Request::ShowView { .. }
        | Request::TagVisibility { .. }
        | Request::Section { .. }
        | Request::Disconnect {} => true,
    }
}

fn authenticated(supplied: &str, expected: &str) -> bool {
    if supplied.len() != 64 {
        return false;
    }
    supplied
        .bytes()
        .zip(expected.bytes())
        .fold(0_u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "frame timeout"))
}

/// Waits for bytes and reads those that have arrived, giving up when
/// `abandoned` says so or at `deadline`. The socket is read nonblocking,
/// never given a read timeout: on Windows a recv whose timeout fires just as
/// bytes arrive can lose them (it fails with ERROR_IO_PENDING, and the next
/// read starts past the lost bytes). Between reads it waits until bytes
/// arrive, at most [`STOP_POLL`], so they are read at once (SEC-61).
pub(super) fn read_some(
    stream: &mut TcpStream,
    buffer: &mut [u8],
    deadline: Option<Instant>,
    abandoned: impl Fn() -> bool,
) -> io::Result<usize> {
    stream.set_nonblocking(true)?;
    let read = loop {
        if abandoned() {
            break Err(io::ErrorKind::ConnectionAborted.into());
        }
        let left = match deadline.map(remaining).transpose() {
            Ok(left) => left,
            Err(error) => break Err(error),
        };
        match stream.read(buffer) {
            Ok(0) => break Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => break Ok(count),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                // A signal that cuts the wait short is no failure: read again.
                if let Err(error) =
                    wait_readable(stream, left.map_or(STOP_POLL, |left| left.min(STOP_POLL)))
                    && error.kind() != io::ErrorKind::Interrupted
                {
                    break Err(error);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => break Err(e),
        }
    };
    stream.set_nonblocking(false)?;
    read
}

/// Waits at most `time` until `stream` has bytes to read or is closed, without
/// reading them.
#[allow(unsafe_code)]
fn wait_readable(stream: &TcpStream, time: Duration) -> io::Result<()> {
    let milliseconds = i32::try_from(time.as_millis().max(1)).unwrap_or(i32::MAX);
    #[cfg(windows)]
    let ready = {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{
            POLLRDNORM, SOCKET, SOCKET_ERROR, WSAGetLastError, WSAPOLLFD, WSAPoll,
        };
        let mut watched = WSAPOLLFD {
            fd: stream.as_raw_socket() as SOCKET,
            events: POLLRDNORM,
            revents: 0,
        };
        // SAFETY: one valid WSAPOLLFD for a socket `stream` keeps open.
        match unsafe { WSAPoll(&raw mut watched, 1, milliseconds) } {
            // SAFETY: no arguments; reads this thread's last socket error.
            SOCKET_ERROR => Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() })),
            _ => Ok(()),
        }
    };
    #[cfg(unix)]
    let ready = {
        use std::os::fd::AsRawFd;
        let mut watched = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd for a descriptor `stream` keeps open.
        match unsafe { libc::poll(&raw mut watched, 1, milliseconds) } {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    };
    ready
}

fn read_until(
    stream: &mut TcpStream,
    mut buffer: &mut [u8],
    deadline: Option<Instant>,
    stop: &AtomicBool,
    state: &AtomicU8,
) -> io::Result<()> {
    while !buffer.is_empty() {
        let count = read_some(stream, buffer, deadline, || {
            stop.load(Ordering::Acquire) || state.load(Ordering::Acquire) == EVICTED
        })?;
        buffer = &mut buffer[count..];
    }
    if let Some(deadline) = deadline {
        remaining(deadline)?;
    }
    Ok(())
}

fn read_frame(
    stream: &mut TcpStream,
    session_authenticated: bool,
    stop: &AtomicBool,
    state: &AtomicU8,
) -> io::Result<Vec<u8>> {
    // Only an authenticated client may think indefinitely, and only BEFORE
    // the first byte. Header and body then share one absolute frame deadline.
    let pre_auth_deadline = (!session_authenticated).then(|| Instant::now() + IO_DEADLINE);
    let mut header = [0; 4];
    read_until(stream, &mut header[..1], pre_auth_deadline, stop, state)?;
    let deadline = pre_auth_deadline.unwrap_or_else(|| Instant::now() + IO_DEADLINE);
    read_until(stream, &mut header[1..], Some(deadline), stop, state)?;
    let length = u32::from_be_bytes(header) as usize;
    // Before its token is checked a connection gets only a small frame.
    let limit = if session_authenticated {
        MAX_REQUEST_FRAME_BYTES
    } else {
        ketchup_mcp::MAX_UNAUTHENTICATED_REQUEST_BYTES
    };
    if length == 0 || length > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length];
    read_until(stream, &mut bytes, Some(deadline), stop, state)?;
    Ok(bytes)
}

// The closure performs ONE write with the supplied remaining budget. Keeping
// deadline accounting here also permits deterministic controlled-partial-IO tests.
fn write_frame_until(
    bytes: &[u8],
    deadline: Instant,
    mut write: impl FnMut(&[u8], Duration) -> io::Result<usize>,
) -> io::Result<()> {
    let header = (bytes.len() as u32).to_be_bytes();
    for mut buffer in [header.as_slice(), bytes] {
        while !buffer.is_empty() {
            let budget = remaining(deadline)?;
            match write(buffer, budget) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => buffer = &buffer[count..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
            remaining(deadline)?;
        }
    }
    Ok(())
}

/// Writes `response` in one frame. An answer too large for it becomes
/// `response_limit`; when the request `has_effect` and succeeded, that answer
/// says the change already ran and carries the stamp after it.
fn write_response(stream: &mut TcpStream, response: Response, has_effect: bool) -> io::Result<()> {
    let result = response.result.as_ref();
    let limit =
        if result.and_then(|r| r.get("scope")).and_then(Value::as_str) == Some("cad_viewport") {
            MAX_IMAGE_FRAME_BYTES
        } else if result
            .and_then(|r| r.get("source"))
            .is_some_and(Value::is_string)
        {
            // Any program the window accepted must be readable back whole.
            MAX_REQUEST_FRAME_BYTES
        } else {
            MAX_RESPONSE_FRAME_BYTES
        };
    let mut bytes = serde_json::to_vec(&response).map_err(io::Error::other)?;
    if bytes.len() > limit {
        bytes = serde_json::to_vec(&Response::too_large(&response, has_effect))
            .map_err(io::Error::other)?;
    }
    write_frame_until(&bytes, Instant::now() + IO_DEADLINE, |buffer, budget| {
        stream.set_write_timeout(Some(budget))?;
        stream.write(buffer)
    })
}

/// Revokes the request in flight when its connection ends without an answer.
struct CancelOnDrop(Option<Arc<AtomicBool>>);
impl CancelOnDrop {
    fn answered(&mut self) {
        self.0 = None;
    }
}
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(cancelled) = &self.0 {
            cancelled.store(true, Ordering::Release);
        }
    }
}

enum Awaited {
    Answer(Response),
    /// The UI thread did not answer before the deadline (a long load or
    /// evaluation, or a dialog waiting for the user).
    TimedOut,
    /// The client closed or pipelined, the bridge stopped, or the UI dropped the request.
    Ended,
}

fn await_response(
    stream: &TcpStream,
    receiver: &mpsc::Receiver<Response>,
    deadline: Instant,
    stop: &AtomicBool,
) -> io::Result<Awaited> {
    loop {
        if stop.load(Ordering::Acquire) {
            // The UI answers before it stops the bridge (Disconnect does
            // both in one frame), so a queued answer is still delivered.
            return Ok(receiver.try_recv().map_or(Awaited::Ended, Awaited::Answer));
        }
        if Instant::now() >= deadline {
            // An answer that came in during the last wait is still an answer.
            return Ok(receiver
                .try_recv()
                .map_or(Awaited::TimedOut, Awaited::Answer));
        }
        let mut byte = [0];
        match stream.peek(&mut byte) {
            // EOF revokes queued authority. Positive bytes are forbidden
            // pipelining, not a reason to leave a queued mutation alive.
            Ok(_) => return Ok(Awaited::Ended),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        match receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(response) => return Ok(Awaited::Answer(response)),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(Awaited::Ended),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// What the window knew when another client took it over.
pub(super) struct Takeover {
    /// The document at the takeover.
    stamp: Stamp,
    /// Per connection whose request had begun: that request's id, and
    /// whether the document changed since it began. A request still queued
    /// never ran, and neither did one of another id (review 2026-11-04 P3).
    changed: BTreeMap<u64, (u64, bool)>,
}

impl LiveBridge {
    /// Records the takeover for the connections' last frames; the caller then
    /// drops the bridge, which ends them. A request changed the document when
    /// its stamp or what the file keeps beside it (`container`: the sheet
    /// settings an export keeps outside Undo) differs from when it began
    /// (review 2026-11-04 MCP-141).
    pub(super) fn supersede(&mut self, now: Stamp, container: &ContainerData) {
        let mut started = std::mem::take(&mut self.started);
        // Dropping a queued request ends its connection's wait at once, so
        // the requests are dropped only after the takeover is recorded:
        // otherwise its connection ends without the last frame (MECH-1 E2E).
        let never_ran: Vec<Queued> = std::iter::from_fn(|| self.queue.try_recv().ok()).collect();
        for queued in &never_ran {
            started.remove(&queued.session);
        }
        let changed = started
            .into_iter()
            .map(|(session, (id, stamp, kept))| (session, (id, stamp != now || kept != *container)))
            .collect();
        let first = self
            .superseded
            .set(Takeover {
                stamp: now,
                changed,
            })
            .is_ok();
        debug_assert!(first, "the caller drops a bridge taken over");
        drop(never_ran);
    }
}

/// Why a connection ends: the bridge stopped, and whether another client took it over.
struct Shutdown<'a> {
    stop: &'a AtomicBool,
    superseded: &'a OnceLock<Takeover>,
}

fn serve(
    mut stream: TcpStream,
    session: u64,
    secret: &str,
    sender: &mpsc::SyncSender<Queued>,
    Shutdown { stop, superseded }: Shutdown<'_>,
    context: &egui::Context,
    authenticated_session: &AtomicU8,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut session_authenticated = false;
    // A client whose window another client took over is told so in a last
    // frame with the document then; a waiting one also whether its request
    // changed the document, so the agent need not guess.
    let tell_superseded = |stream: &mut TcpStream, id: u64| {
        if let Some(takeover) = superseded.get() {
            let mut response = Response::error(id, SUPERSEDED_BY_ANOTHER_CLIENT);
            response.stamp = Some(takeover.stamp.clone());
            if id != 0
                && let Some(Value::Object(result)) = response.result.as_mut()
            {
                // An earlier request of this connection that began says
                // nothing about this one, which had not.
                let changed = takeover
                    .changed
                    .get(&session)
                    .is_some_and(|&(begun, changed)| begun == id && changed);
                result.insert("document_changed".to_owned(), changed.into());
            }
            // The last frame is a courtesy: the connection ends either way.
            dropped(
                write_response(stream, response, false),
                Reason::NobodyWaiting,
            );
        }
    };
    while !stop.load(Ordering::Acquire) {
        let bytes = match read_frame(
            &mut stream,
            session_authenticated,
            stop,
            authenticated_session,
        ) {
            Ok(bytes) => bytes,
            Err(error) => {
                if session_authenticated {
                    tell_superseded(&mut stream, 0);
                }
                return Err(error);
            }
        };
        let envelope: RawEnvelope = match serde_json::from_slice(&bytes) {
            Ok(envelope) => envelope,
            Err(_) => {
                write_response(&mut stream, Response::error(0, "invalid_request"), false)?;
                return Ok(());
            }
        };
        if !authenticated(&envelope.token, secret) {
            write_response(
                &mut stream,
                Response::error(envelope.id, "unauthorized"),
                false,
            )?;
            return Ok(());
        }
        if envelope.version != 1 {
            write_response(
                &mut stream,
                Response::error(envelope.id, "unsupported_version"),
                false,
            )?;
            return Ok(());
        }
        // A connection evicted for a newer one meanwhile stays closed.
        if !session_authenticated
            && authenticated_session
                .compare_exchange(PENDING, AUTHENTICATED, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return Ok(());
        }
        session_authenticated = true;
        // A malformed request body from an authenticated client is a fixable
        // argument mistake, not a reason to drop the connection.
        let envelope = match serde_json::from_str::<Request>(envelope.request.get()) {
            Ok(request) => Envelope {
                version: envelope.version,
                id: envelope.id,
                token: envelope.token,
                request,
            },
            Err(error) => {
                write_response(
                    &mut stream,
                    Response::invalid_params(envelope.id, &error),
                    false,
                )?;
                continue;
            }
        };
        let disconnect = matches!(envelope.request, Request::Disconnect {});
        let has_effect = has_effect(&envelope.request);
        let response_wait = response_wait(&envelope.request);
        let (reply, receiver) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let queued = Queued {
            session,
            id: envelope.id,
            request: envelope.request,
            connection_closed: false,
            cancelled: Arc::clone(&cancelled),
            reply,
        };
        if sender.try_send(queued).is_err() {
            write_response(
                &mut stream,
                Response::error(envelope.id, "queue_unavailable"),
                false,
            )?;
            return Ok(());
        }
        let mut in_flight = CancelOnDrop(Some(cancelled));
        context.request_repaint();
        stream.set_nonblocking(true)?;
        let awaited = await_response(&stream, &receiver, Instant::now() + response_wait, stop)?;
        stream.set_nonblocking(false)?;
        let response = match awaited {
            Awaited::Answer(response) => {
                in_flight.answered();
                response
            }
            // Answer instead of dropping the connection, so the client keeps
            // its attachment; the request is revoked unless it already ran.
            Awaited::TimedOut => {
                drop(in_flight);
                Response::error(envelope.id, "response_timeout")
            }
            Awaited::Ended => {
                tell_superseded(&mut stream, envelope.id);
                return Ok(());
            }
        };
        write_response(&mut stream, response, has_effect)?;
        if disconnect {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for_connection_count(bridge: &LiveBridge, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while bridge.active_connections.load(Ordering::Acquire) != expected {
            assert!(
                Instant::now() < deadline,
                "connection registry did not reach {expected}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Review 2026-10-31 SEC-80: one connection reset before it was accepted
    /// stopped the listener for the life of the window.
    #[test]
    fn no_accept_failure_stops_the_listener() {
        for kind in [
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::Interrupted,
        ] {
            assert_eq!(accept_failure_pause(kind), Duration::ZERO, "{kind:?}");
        }
        // Out of file handles and the like: tried again after a pause.
        for kind in [io::ErrorKind::Other, io::ErrorKind::OutOfMemory] {
            assert!(accept_failure_pause(kind) > Duration::ZERO, "{kind:?}");
        }
    }

    /// Review 2026-10-31 P3: a signal that interrupted the wait for bytes
    /// (EINTR from `poll`) ended the read, and so the frame, half way.
    #[cfg(unix)]
    #[test]
    #[allow(unsafe_code)]
    fn a_signal_during_the_wait_does_not_end_the_read() {
        static HANDLED: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn count(_: libc::c_int) {
            HANDLED.fetch_add(1, Ordering::SeqCst);
        }
        // SAFETY: a handler that only counts, without SA_RESTART, so poll
        // returns EINTR.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            let handler: extern "C" fn(libc::c_int) = count;
            action.sa_sigaction = handler as libc::sighandler_t;
            libc::sigemptyset(&raw mut action.sa_mask);
            assert_eq!(
                libc::sigaction(libc::SIGUSR2, &raw const action, std::ptr::null_mut()),
                0
            );
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let (id_sender, id) = std::sync::mpsc::channel();
        let (read_sender, read) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let reader = std::thread::spawn(move || {
            // SAFETY: no arguments; this thread's own id, a number or a
            // pointer by system, sent as a number.
            id_sender
                .send(unsafe { libc::pthread_self() } as usize)
                .unwrap();
            let mut buffer = [0; 4];
            let deadline = Instant::now() + Duration::from_secs(60);
            read_sender
                .send(read_some(&mut server, &mut buffer, Some(deadline), || {
                    false
                }))
                .unwrap();
            // Alive until every signal is sent, so each finds it.
            released.recv().unwrap();
        });
        let thread = id.recv().unwrap() as libc::pthread_t;
        // The reader waits in poll nearly all the time, so most of these
        // signals cut a wait short; a read they end answers before the byte.
        let mut early = None;
        while early.is_none() && HANDLED.load(Ordering::SeqCst) < 200 {
            // SAFETY: the reader thread is alive until it is released below.
            assert_eq!(unsafe { libc::pthread_kill(thread, libc::SIGUSR2) }, 0);
            early = read.try_recv().ok();
        }
        client.write_all(b"x").unwrap();
        let answer = early.unwrap_or_else(|| read.recv().unwrap());
        release.send(()).unwrap();
        reader.join().unwrap();
        assert_eq!(answer.unwrap(), 1);
    }

    #[test]
    fn hundred_connection_cycles_and_limit_release_every_permit() {
        let bridge = start_with_token(egui::Context::default(), "a".repeat(64)).unwrap();
        for _ in 0..100 {
            let stream = TcpStream::connect(bridge.address).unwrap();
            wait_for_connection_count(&bridge, 1);
            drop(stream);
            wait_for_connection_count(&bridge, 0);
        }

        // Clients that showed the token fill every slot: a stranger is turned away.
        let token = "a".repeat(64);
        let mut live: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(bridge.address).unwrap())
            .collect();
        for stream in &mut live {
            authenticate(stream, &token);
        }
        wait_for_connection_count(&bridge, MAX_CONNECTIONS);
        let mut refused = TcpStream::connect(bridge.address).unwrap();
        assert_closed(&mut refused);
        assert_eq!(
            bridge.active_connections.load(Ordering::Acquire),
            MAX_CONNECTIONS
        );
        authenticate(&mut live[0], &token);

        drop(live);
        wait_for_connection_count(&bridge, 0);
    }

    fn assert_closed(stream: &mut TcpStream) {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut byte = [0];
        assert!(matches!(stream.read(&mut byte), Ok(0) | Err(_)));
    }

    /// SEC-6: connections that never show the token cannot keep its holder out
    /// by taking every slot; the newest connection closes the oldest of them.
    #[test]
    fn strangers_holding_every_slot_cannot_keep_the_client_out() {
        let token = "a".repeat(64);
        let bridge = start_with_token(egui::Context::default(), token.clone()).unwrap();
        let mut strangers: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(bridge.address).unwrap())
            .collect();
        wait_for_connection_count(&bridge, MAX_CONNECTIONS);

        let mut client = TcpStream::connect(bridge.address).unwrap();
        authenticate(&mut client, &token);
        assert_closed(&mut strangers[0]);
        authenticate(&mut client, &token);
        wait_for_connection_count(&bridge, MAX_CONNECTIONS);
    }

    #[test]
    fn cumulative_partial_write_deadline_includes_header_and_body() {
        let budget = Duration::from_secs(2);
        let mut budgets = Vec::new();
        let mut written = Vec::new();
        let error = write_frame_until(b"body", Instant::now() + budget, |bytes, remaining| {
            budgets.push(remaining);
            // The header is one write that leaves nearly all of the budget; the first
            // one-byte body write then takes all that remains, so the deadline passes
            // inside the body however loaded the machine is (idea #174: 45 ms writes
            // against 120 ms ran out in the header under the full suite).
            let (count, takes) = if written.is_empty() {
                (4, Duration::from_millis(1))
            } else {
                (1, remaining)
            };
            std::thread::sleep(takes);
            written.extend_from_slice(&bytes[..count]);
            Ok(count)
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(written.len() < 8);
        assert!(budgets.len() >= 2);
        assert!(budgets.windows(2).all(|pair| pair[1] < pair[0]));
        let mut complete = Vec::new();
        write_frame_until(b"body", Instant::now() + IO_DEADLINE, |bytes, _| {
            complete.push(bytes[0]);
            Ok(1)
        })
        .unwrap();
        assert_eq!(complete, [0, 0, 0, 4, b'b', b'o', b'd', b'y']);
    }

    fn exchange(stream: &mut TcpStream, value: &Value) -> Value {
        let body = serde_json::to_vec(value).unwrap();
        stream
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        stream.write_all(&body).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut header = [0; 4];
        stream.read_exact(&mut header).unwrap();
        let mut response = vec![0; u32::from_be_bytes(header) as usize];
        stream.read_exact(&mut response).unwrap();
        serde_json::from_slice(&response).unwrap()
    }

    /// Authenticates `stream` with a small request the transport answers itself.
    fn authenticate(stream: &mut TcpStream, token: &str) {
        let answer = exchange(
            stream,
            &json!({"version":1,"id":1,"token":token,"request":{"method":"no_such_method"}}),
        );
        assert_eq!(answer["error"], "invalid_params");
    }

    #[test]
    fn a_stranger_cannot_send_a_large_frame_before_it_authenticates() {
        // Before the token is checked the window reads only a small frame, so
        // another local process cannot make it parse megabytes per connection.
        let token = "a".repeat(64);
        let bridge = start_with_token(egui::Context::default(), token.clone()).unwrap();
        let large = json!({
            "version": 1,
            "id": 2,
            "token": token,
            "request": {"method": "x".repeat(ketchup_mcp::MAX_UNAUTHENTICATED_REQUEST_BYTES)},
        });
        let send = |stream: &mut TcpStream| {
            let body = serde_json::to_vec(&large).unwrap();
            stream
                .write_all(&(body.len() as u32).to_be_bytes())
                .unwrap();
            if stream.write_all(&body).is_err() {
                // The window may close a stranger's connection mid-frame.
            }
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut header = [0; 4];
            stream.read_exact(&mut header).is_ok()
        };
        let mut stranger = TcpStream::connect(bridge.address).unwrap();
        assert!(
            !send(&mut stranger),
            "the large first frame is not answered"
        );

        let mut client = TcpStream::connect(bridge.address).unwrap();
        authenticate(&mut client, &token);
        assert!(
            send(&mut client),
            "after authentication it is read and answered"
        );
    }

    #[test]
    fn requests_above_the_reply_budget_are_read_and_whole_program_sources_are_returned() {
        let token = "a".repeat(64);
        let bridge = start_with_token(egui::Context::default(), token.clone()).unwrap();
        let mut stream = TcpStream::connect(bridge.address).unwrap();
        authenticate(&mut stream, &token);
        let method = "x".repeat(MAX_RESPONSE_FRAME_BYTES * 2);
        let answer = exchange(
            &mut stream,
            &json!({"version":1,"id":9,"token":token,"request":{"method":method}}),
        );
        assert_eq!(answer["id"], 9);
        assert_eq!(answer["error"], "invalid_params");

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let read = |client: &mut TcpStream| {
            let mut header = [0; 4];
            client.read_exact(&mut header).unwrap();
            let mut body = vec![0; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).unwrap();
            serde_json::from_slice::<Value>(&body).unwrap()
        };
        let source = "#".repeat(MAX_RESPONSE_FRAME_BYTES * 2);
        let ok = |result: Value| Response {
            version: 1,
            id: 1,
            ok: true,
            stamp: None,
            result: Some(result),
            error: None,
        };
        write_response(
            &mut server,
            ok(json!({"file_name": "big.star", "source": source})),
            false,
        )
        .unwrap();
        assert_eq!(read(&mut client)["result"]["source"], source.as_str());
        write_response(&mut server, ok(json!({"rows": source})), false).unwrap();
        assert_eq!(read(&mut client)["error"], "response_limit");
    }

    #[test]
    fn malformed_request_body_is_answered_with_its_id_and_keeps_the_connection() {
        let token = "a".repeat(64);
        let bridge = start_with_token(egui::Context::default(), token.clone()).unwrap();
        let mut stream = TcpStream::connect(bridge.address).unwrap();
        let answer = exchange(
            &mut stream,
            &json!({"version":1,"id":7,"token":token,"request":{"method":"no_such_method"}}),
        );
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["error"], "invalid_params");
        let reason = answer["result"]["reason"].as_str().unwrap();
        assert!(reason.contains("no_such_method"), "{reason}");

        // The same connection still accepts a well-formed request.
        let body = serde_json::to_vec(
            &json!({"version":1,"id":8,"token":token,"request":{"method":"status"}}),
        )
        .unwrap();
        stream
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        stream.write_all(&body).unwrap();
        let queued = bridge
            .queue
            .recv_timeout(Duration::from_secs(5))
            .expect("the well-formed request reaches the UI queue");
        assert_eq!(queued.id, 8);
        assert!(matches!(queued.request, Request::Status { .. }));
    }

    fn stamp(revision: u64) -> Stamp {
        Stamp {
            document_id: 1,
            revision,
            canonical_digest: format!("d{revision}"),
            mutation_epoch: revision,
        }
    }

    /// The last frames of an idle client and of one waiting for request 5
    /// when another client takes the window over at `now`; `begun` is the
    /// document when the window began request 5, `None` if it had not.
    fn takeover_frames(begun: Option<Stamp>, now: Stamp) -> (Value, Value) {
        takeover_frames_kept(
            begun.map(|stamp| (5, stamp)),
            now,
            &ContainerData::default(),
        )
    }

    /// [`takeover_frames`] where the file keeps `container` beside the
    /// document at the takeover; the default when the request began. `begun`
    /// names the request of that connection the window began last.
    fn takeover_frames_kept(
        begun: Option<(u64, Stamp)>,
        now: Stamp,
        container: &ContainerData,
    ) -> (Value, Value) {
        let token = "a".repeat(64);
        let mut bridge = start_with_token(egui::Context::default(), token.clone()).unwrap();
        let mut idle = TcpStream::connect(bridge.address).unwrap();
        authenticate(&mut idle, &token);
        let mut waiting = TcpStream::connect(bridge.address).unwrap();
        authenticate(&mut waiting, &token);
        let body = serde_json::to_vec(
            &json!({"version":1,"id":5,"token":token,"request":{"method":"status"}}),
        )
        .unwrap();
        waiting
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        waiting.write_all(&body).unwrap();
        let queued = bridge.queue.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(queued.id, 5, "the request waits for the UI thread");
        if let Some((id, begun)) = begun {
            bridge
                .started
                .insert(queued.session, (id, begun, ContainerData::default()));
        }

        bridge.supersede(now, container);
        drop(bridge);
        let last_frame = |stream: &mut TcpStream| {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut header = [0; 4];
            stream.read_exact(&mut header).unwrap();
            let mut frame = vec![0; u32::from_be_bytes(header) as usize];
            stream.read_exact(&mut frame).unwrap();
            let mut rest = [0];
            assert_eq!(stream.read(&mut rest).unwrap(), 0, "then the stream ends");
            serde_json::from_slice::<Value>(&frame).unwrap()
        };
        let answer = last_frame(&mut waiting);
        let notice = last_frame(&mut idle);
        drop(queued);
        (answer, notice)
    }

    /// MCP-1: when another client takes the window over, each client is told
    /// so in a last frame instead of a bare end of stream, with the document
    /// then; a request the window had not begun never ran (MCP 16a).
    #[test]
    fn a_takeover_tells_the_idle_and_the_waiting_client_why_their_connection_ends() {
        let (answer, notice) = takeover_frames(None, stamp(2));
        assert_eq!(
            (answer["id"].as_u64(), answer["error"].as_str()),
            (Some(5), Some(SUPERSEDED_BY_ANOTHER_CLIENT))
        );
        assert_eq!(answer["stamp"]["revision"], 2, "{answer}");
        assert_eq!(answer["result"]["document_changed"], false, "{answer}");
        assert_eq!(
            (notice["id"].as_u64(), notice["error"].as_str()),
            (Some(0), Some(SUPERSEDED_BY_ANOTHER_CLIENT))
        );
        assert_eq!(notice["stamp"]["revision"], 2, "{notice}");
        assert!(
            notice["result"].get("document_changed").is_none(),
            "{notice}"
        );
    }

    /// MCP 16a: a request the window had begun is told whether the document
    /// changed since, so its agent knows without reading status first.
    #[test]
    fn a_takeover_tells_a_begun_request_whether_the_document_changed() {
        let (unchanged, _) = takeover_frames(Some(stamp(2)), stamp(2));
        assert_eq!(
            unchanged["result"]["document_changed"], false,
            "{unchanged}"
        );
        let (changed, _) = takeover_frames(Some(stamp(2)), stamp(3));
        assert_eq!(changed["result"]["document_changed"], true, "{changed}");
        assert_eq!(changed["stamp"]["revision"], 3, "{changed}");
        // Review 2026-11-04 MCP-141: settings kept in the file outside Undo,
        // as an export's title block, change the document too.
        let mut kept = ContainerData::default();
        kept.set_extension(
            ketchup_model::persistence::ExtensionEntry::new(
                "org.ketchup.drawings",
                "sheet-v1.json",
                false,
                b"{}".to_vec(),
            )
            .unwrap(),
        );
        let (changed, _) = takeover_frames_kept(Some((5, stamp(2))), stamp(2), &kept);
        assert_eq!(changed["result"]["document_changed"], true, "{changed}");
    }

    /// Review 2026-11-04 P3: the window kept the document as the connection's
    /// earlier request 4 found it, so a takeover while request 5 had not begun
    /// told request 5 the document changed and its agent read "probably
    /// applied" for a request that never ran.
    #[test]
    fn a_takeover_tells_a_request_not_begun_that_it_changed_nothing_after_an_earlier_one() {
        let (answer, _) =
            takeover_frames_kept(Some((4, stamp(2))), stamp(3), &ContainerData::default());
        assert_eq!(answer["id"], 5, "{answer}");
        assert_eq!(answer["result"]["document_changed"], false, "{answer}");
    }

    #[test]
    fn a_ui_thread_that_does_not_answer_times_out_instead_of_ending_the_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        server.set_nonblocking(true).unwrap();
        let stop = AtomicBool::new(false);
        let (reply, receiver) = mpsc::sync_channel(1);
        let deadline = Instant::now() + Duration::from_millis(50);
        assert!(matches!(
            await_response(&server, &receiver, deadline, &stop).unwrap(),
            Awaited::TimedOut
        ));

        reply.try_send(Response::error(3, "busy")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        assert!(matches!(
            await_response(&server, &receiver, deadline, &stop).unwrap(),
            Awaited::Answer(Response { id: 3, .. })
        ));

        drop(client);
        assert!(matches!(
            await_response(&server, &receiver, deadline, &stop).unwrap(),
            Awaited::Ended
        ));
    }

    /// Review 2026-10-29 SEC-61: a request that comes after the connection
    /// was idle is read as it arrives, not at the next of polls 25 ms apart.
    /// The byte is sent once the reader has waited six times.
    #[test]
    #[ignore = "perf: release timing budget, runs nightly"]
    fn perf_bytes_that_arrive_after_a_pause_are_read_at_once() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let (idle, idled) = mpsc::channel::<()>();
        let sender = std::thread::spawn(move || {
            let mut sent = Vec::new();
            while idled.recv().is_ok() {
                sent.push(Instant::now());
                client.write_all(b"x").unwrap();
            }
            sent
        });
        let mut read = Vec::new();
        for _ in 0..15 {
            let waits = std::cell::Cell::new(0);
            let mut byte = [0_u8; 1];
            let count = read_some(&mut server, &mut byte, None, || {
                waits.set(waits.get() + 1);
                if waits.get() == 6 {
                    idle.send(()).unwrap();
                }
                false
            });
            assert_eq!(count.unwrap(), 1);
            read.push(Instant::now());
        }
        drop(idle);
        let sent = sender.join().unwrap();
        let mut late: Vec<_> = read
            .iter()
            .zip(&sent)
            .map(|(read, sent)| read.saturating_duration_since(*sent))
            .collect();
        late.sort();
        assert!(
            late[late.len() / 2] < ketchup_test_env::perf_budget(Duration::from_millis(5)),
            "{late:?}"
        );
    }

    #[test]
    fn an_answer_that_arrives_at_the_deadline_is_delivered_not_timed_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        server.set_nonblocking(true).unwrap();
        let stop = AtomicBool::new(false);
        let (reply, receiver) = mpsc::sync_channel(1);
        reply.try_send(Response::error(4, "busy")).unwrap();
        let deadline = Instant::now();
        assert!(matches!(
            await_response(&server, &receiver, deadline, &stop).unwrap(),
            Awaited::Answer(Response { id: 4, .. })
        ));
    }

    #[test]
    fn only_an_unanswered_request_is_revoked() {
        let answered = Arc::new(AtomicBool::new(false));
        let mut guard = CancelOnDrop(Some(Arc::clone(&answered)));
        guard.answered();
        drop(guard);
        assert!(!answered.load(Ordering::Acquire));
        let abandoned = Arc::new(AtomicBool::new(false));
        drop(CancelOnDrop(Some(Arc::clone(&abandoned))));
        assert!(abandoned.load(Ordering::Acquire));
    }

    #[test]
    fn open_waits_for_the_user_and_a_large_document() {
        let open: Request =
            serde_json::from_value(json!({"method": "open", "path": "C:\\house.ketchup"})).unwrap();
        assert_eq!(response_wait(&open), ketchup_mcp::OPEN_RESPONSE_WAIT);
        assert!(response_wait(&open) > DEFAULT_RESPONSE_WAIT);
    }

    /// Review 2026-11-02 MCP-121: a drawing set or sheet is a job the transport
    /// cancels when its wait ends (nothing written, settings undone); with the
    /// default 30 s a set of a large house never exported through MCP.
    #[test]
    fn a_drawing_export_outlasts_the_default_wait() {
        for request in [
            json!({"method": "export_drawings", "path": "C:\\set.pdf"}),
            json!({"method": "export_drawings", "path": "C:\\sheet.dxf", "sheet_id": 1}),
        ] {
            let request: Request = serde_json::from_value(request).unwrap();
            assert_eq!(response_wait(&request), ketchup_mcp::DRAWINGS_RESPONSE_WAIT);
            assert!(response_wait(&request) > Duration::from_secs(10 * 60));
        }
    }

    /// Review 2026-10-21: an import was given 120 s whatever its file, then
    /// cancelled, so a DWG the worker needs longer for never imported. levoca.dwg
    /// (37 MiB) reads as an underlay in 7.1 s; a 1 GiB drawing at that rate
    /// takes over three minutes.
    #[test]
    fn an_import_is_given_time_for_its_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("site.dwg");
        std::fs::File::create(&path)
            .unwrap()
            .set_len(1 << 30)
            .unwrap();
        let import: Request =
            serde_json::from_value(json!({"method": "import", "path": path, "as_underlay": true}))
                .unwrap();
        let measured = Duration::from_secs_f64(7.1 / 37.0 * 1024.0);
        assert!(
            response_wait(&import) > measured,
            "{:?}",
            response_wait(&import)
        );
        let small: Request =
            serde_json::from_value(json!({"method": "import", "path": "C:\\missing.dwg"})).unwrap();
        assert_eq!(response_wait(&small), ketchup_mcp::OPEN_RESPONSE_WAIT);
    }

    #[test]
    fn program_response_wait_includes_planning_and_exact_check() {
        let apply: Request = serde_json::from_value(
            json!({"method":"apply_program", "source":"a=box('a',(1,1,1))"}),
        )
        .unwrap();
        let validate = Request::ValidateProgram {
            expected: None,
            validators: None,
            motion: None,
        };
        for request in [apply, validate] {
            assert_eq!(response_wait(&request), ketchup_mcp::PROGRAM_RESPONSE_WAIT);
            assert!(response_wait(&request) > DEFAULT_RESPONSE_WAIT);
        }
    }

    #[test]
    fn apply_and_verify_response_wait_covers_its_own_job_deadline() {
        let long: Request = serde_json::from_value(json!({
            "method": "apply_and_verify",
            "program": {"operations": []},
            "timeout_ms": 120_000,
        }))
        .unwrap();
        assert_eq!(response_wait(&long), Duration::from_secs(135));
        let short: Request = serde_json::from_value(json!({
            "method": "apply_and_verify",
            "program": {"operations": []},
            "timeout_ms": 1_000,
        }))
        .unwrap();
        assert_eq!(response_wait(&short), DEFAULT_RESPONSE_WAIT);
        let status: Request = serde_json::from_value(json!({"method": "status"})).unwrap();
        assert_eq!(response_wait(&status), DEFAULT_RESPONSE_WAIT);
    }
}
