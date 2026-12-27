//! #2687 (d): Connect AI end to end, from a profile no AI client has used
//! with Kečup: Connect writes the client's settings, the client starts the
//! server they name, and its tool call reaches this window. A second client
//! then takes the window over while the first one's request is stuck in it:
//! still queued, or begun and published without an answer (MECH-1).
use crate::harness::{Shell, WAIT_DEADLINE, poll_until};
use eframe::egui;
use ketchup_app::ViewFlag;
use ketchup_app::live_bridge::mcp_setup::{Environment, Harness, Registration};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

/// The variable both the window and the server find their windows under.
const RUNTIME_DIRECTORY: &str = if cfg!(windows) {
    "LOCALAPPDATA"
} else if cfg!(target_os = "macos") {
    "TMPDIR"
} else {
    "XDG_RUNTIME_DIR"
};

/// An MCP client: the server its settings name, spoken to line by line.
struct Client {
    child: Child,
    input: ChildStdin,
    lines: mpsc::Receiver<Value>,
    next_id: u64,
}

impl Client {
    /// Starts what `settings` (a client's JSON settings file) names for
    /// `ketchup`, finding windows under `runtime`, and introduces itself as `name`.
    fn start(shell: &mut Shell, settings: &Path, runtime: &Path, name: &str) -> Self {
        let settings: Value =
            serde_json::from_str(&std::fs::read_to_string(settings).unwrap()).unwrap();
        let server = &settings["mcpServers"]["ketchup"];
        let args: Vec<&str> = server["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap())
            .collect();
        let mut child = Command::new(server["command"].as_str().unwrap())
            .args(args)
            .env(RUNTIME_DIRECTORY, runtime)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str(&line) else {
                    continue;
                };
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            input,
            lines,
            next_id: 1,
        };
        let initialized = client.ask(
            shell,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": name, "version": "1"}}),
        );
        assert!(
            initialized["result"]["serverInfo"].is_object(),
            "{initialized}"
        );
        writeln!(
            client.input,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        client
    }

    /// Sends one request without running the window; returns its id.
    fn send(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.input, "{request}").unwrap();
        id
    }

    /// Sends one request and runs the window until its answer arrives.
    fn ask(&mut self, shell: &mut Shell, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        self.answer(shell, id, method)
    }

    /// Runs the window until the answer to request `id` arrives.
    fn answer(&mut self, shell: &mut Shell, id: u64, method: &str) -> Value {
        let mut answer = None;
        let answered = poll_until(WAIT_DEADLINE, || {
            shell.step();
            while let Ok(message) = self.lines.try_recv() {
                if message["id"] == id {
                    answer = Some(message);
                }
            }
            answer.is_some()
        });
        assert!(answered, "no answer to {method} within {WAIT_DEADLINE:?}");
        answer.unwrap()
    }

    /// A tool call's result, as the agent reads it.
    fn call(&mut self, shell: &mut Shell, tool: &str, arguments: Value) -> (bool, Value) {
        let answer = self.ask(
            shell,
            "tools/call",
            json!({"name": tool, "arguments": arguments}),
        );
        tool_result(&answer)
    }
}

/// A tool call's answer as the agent reads it: whether it failed, and its text.
fn tool_result(answer: &Value) -> (bool, Value) {
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().unwrap();
    (
        result["isError"] == true,
        serde_json::from_str(text).unwrap(),
    )
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.child.kill().is_err() {
            // The client has already exited; it is reaped all the same.
        }
        if let Err(error) = self.child.wait() {
            eprintln!("the test client was not reaped: {error}");
        }
    }
}

/// How long a request sent to the server may take to reach the window.
const REQUEST_ARRIVAL: Duration = Duration::from_secs(20);

/// One message per frame asked of `context` at once, as a connection does
/// right after it queued a request for the window. egui tells only of a
/// request sooner than the one it already has, so `context` must have run
/// until it asks for no frame.
#[track_caller]
fn frame_requests(context: &egui::Context) -> mpsc::Receiver<()> {
    assert!(
        !context.has_requested_repaint(),
        "a frame is still asked for"
    );
    let (sender, requests) = mpsc::channel();
    context.set_request_repaint_callback(move |info| {
        if info.delay.is_zero() && sender.send(()).is_err() {
            // The test is over and no longer counts repaints.
        }
    });
    requests
}

/// Runs `context`, which nothing paints on, until it asks for no frame.
fn settle(context: &egui::Context) {
    for _ in 0..8 {
        if !context.has_requested_repaint() {
            return;
        }
        let painted = context.run(egui::RawInput::default(), |_| {});
        drop(painted);
    }
}

fn connected_label(shell: &Shell, client: &str) -> String {
    shell.catalog().format(
        "ai-connected",
        &BTreeMap::from([("client", client.to_owned())]),
    )
}

/// A window Claude Code drives through the settings Connect wrote, and Codex
/// started on the same settings, which sees the window held. Clients first:
/// each one's server ends before the window and the profile go.
struct TwoClients {
    first: Client,
    second: Client,
    shell: Shell,
    /// The context the window's attach requests wake.
    consent: egui::Context,
    /// The stamp the first client read after it connected.
    stamp: Value,
    /// The window's prompts; the user lets the second client take it over.
    dialogs: ketchup_app::dialogs::ScriptedFileDialogs,
    profile: tempfile::TempDir,
}

fn two_clients() -> TwoClients {
    let profile = tempfile::tempdir().unwrap();
    let home = profile.path().join("home");
    let runtime = profile.path().join("runtime");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&runtime).unwrap();
    // Claude Code has run here once, never with Kečup.
    std::fs::write(home.join(".claude.json"), "{}").unwrap();
    let environment = Environment::in_home(home);
    let executable = Path::new(env!("CARGO_BIN_EXE_ketchup-app"));
    assert_eq!(
        environment.registration(Harness::ClaudeCode, executable),
        Registration::NotSetUp
    );
    let row = environment.set_up(Harness::ClaudeCode, executable);
    assert_eq!(row.setup_error, None);
    assert_eq!(row.registration, Registration::ThisKetchup);
    let settings = environment.config_file(Harness::ClaudeCode).unwrap();

    let dialogs = ketchup_app::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(7);
    let mut shell = Shell::with_dialogs(dialogs.clone());
    let consent = egui::Context::default();
    shell
        .app_mut()
        .enable_live_consent_broker_in(&consent, &runtime.join("Ketchup").join("live-instances"))
        .unwrap();

    let mut first = Client::start(&mut shell, &settings, &runtime, "claude-code");
    let (failed, connected) = first.call(&mut shell, "connect", json!({}));
    assert!(!failed, "{connected}");
    let (failed, status) = first.call(&mut shell, "inspect", json!({"action": "status"}));
    assert!(!failed, "{status}");
    assert_eq!(status["stamp"], json!(shell.app().live_bridge_stamp()));
    assert!(
        shell.has_visible_label(&connected_label(&shell, "Claude Code")),
        "the status line names the AI"
    );

    let mut second = Client::start(&mut shell, &settings, &runtime, "codex");
    let (failed, windows) = second.call(&mut shell, "windows", json!({}));
    assert!(!failed, "{windows}");
    assert_eq!(
        windows["windows"][0]["used_by_another_client"], true,
        "{windows}"
    );
    assert!(windows["used_by_another_client"].is_string(), "{windows}");
    TwoClients {
        first,
        second,
        shell,
        consent,
        stamp: status["stamp"].clone(),
        dialogs,
        profile,
    }
}

/// The second client connects while the first one's request is stuck in the
/// window, which runs only for the connect from now on; the connect is
/// answered as a takeover. That it does not wait for the stuck request the
/// caller shows by that request's outcome, not by a time (review 2026-11-04 P3).
fn take_over(clients: &mut TwoClients) {
    let TwoClients {
        second,
        shell,
        consent,
        dialogs,
        ..
    } = clients;
    assert!(dialogs.high_risk_prompts().is_empty());
    settle(consent);
    let connect_queued = frame_requests(consent);
    let connect = second.send("tools/call", json!({"name": "connect", "arguments": {}}));
    connect_queued
        .recv_timeout(REQUEST_ARRIVAL)
        .expect("the connect reaches the window");
    let taken = second.answer(shell, connect, "connect");
    let (failed, taken) = tool_result(&taken);
    assert!(!failed, "the window is taken over, not refused: {taken}");
    // Unasked (owner decision R2); the status line names the new AI and the
    // one it took the window from.
    assert!(dialogs.high_risk_prompts().is_empty());
    let after = shell.catalog().format(
        "ai-connected-after",
        &BTreeMap::from([
            ("connected", connected_label(shell, "Codex")),
            ("previous", "Claude Code".to_owned()),
        ]),
    );
    assert!(shell.has_visible_label(&after), "{after}");
    assert!(!shell.has_visible_label(&connected_label(shell, "Claude Code")));
}

#[test]
fn invalid_undo_leaves_the_document_and_its_undo_step_intact() {
    let mut clients = two_clients();
    let shell = &mut clients.shell;
    let (failed, error) = clients.first.call(
        shell,
        "view",
        json!({"action":"save_view", "name":"Plan", "visible":false}),
    );
    assert_eq!(
        json!(shell.app().live_bridge_stamp()),
        clients.stamp,
        "{error}"
    );
    assert!(failed, "{error}");
    assert_eq!(error["error"], "invalid_arguments", "{error}");
    let (failed, saved) =
        clients
            .first
            .call(shell, "view", json!({"action":"save_view", "name":"Plan"}));
    assert!(!failed, "{saved}");
    let before = shell.app().live_bridge_stamp();
    assert_ne!(json!(before), clients.stamp);
    let (failed, error) = clients.first.call(
        shell,
        "edit",
        json!({"action":"undo", "proposal_id":1, "expected":before}),
    );
    assert_eq!(shell.app().live_bridge_stamp(), before, "{error}");
    assert!(failed, "{error}");
    assert_eq!(error["error"], "invalid_arguments", "{error}");
    let (failed, undone) =
        clients
            .first
            .call(shell, "edit", json!({"action":"undo", "expected":before}));
    assert!(!failed, "{undone}");
    assert_ne!(shell.app().live_bridge_stamp(), before);
    let (failed, views) = clients
        .first
        .call(shell, "view", json!({"action":"saved_views"}));
    assert!(!failed, "{views}");
    assert_eq!(views["result"]["saved_views"], json!([]), "{views}");
}

#[test]
fn connect_writes_the_settings_whose_server_drives_this_window_and_a_new_client_takes_over() {
    let mut clients = two_clients();
    // MECH-1, a request still queued: the window is not run while the first
    // client's save waits for it, so the save is queued but never begun. Its
    // user starts over with the second client. The save asks the window for a
    // frame once it is queued; the test waits for that, then for the connect
    // to be queued too, before the window runs again: it grants the attach
    // before it reads the save, as after a long load.
    let saved = clients.profile.path().join("frozen.ketchup");
    let before = clients.shell.app().live_bridge_stamp();
    // A background thread may ask for a frame just after the window settles.
    let quiet = poll_until(REQUEST_ARRIVAL, || {
        clients.shell.settle();
        !clients.shell.context().has_requested_repaint()
    });
    assert!(quiet, "the window keeps asking for frames");
    let save_queued = frame_requests(clients.shell.context());
    let save = clients.first.send(
        "tools/call",
        json!({"name": "file", "arguments": {"action": "save_as",
               "path": saved.to_str().unwrap(), "expected": clients.stamp}}),
    );
    save_queued
        .recv_timeout(REQUEST_ARRIVAL)
        .expect("the save reaches the window");
    take_over(&mut clients);
    let TwoClients {
        mut first,
        mut second,
        mut shell,
        ..
    } = clients;

    // The first agent learns its save never ran and what the document is now.
    let (failed, told) = tool_result(&first.answer(&mut shell, save, "file"));
    assert!(failed, "{told}");
    assert_eq!(told["error"], "connection_taken_over", "{told}");
    let message = told["message"].as_str().unwrap();
    assert!(message.contains("did not change"), "{message}");
    assert_eq!(told["details"]["stamp"], json!(before), "{told}");
    assert_eq!(shell.app().live_bridge_stamp(), before);
    assert!(!saved.exists(), "the save that waited never ran");

    let (failed, told) = first.call(&mut shell, "inspect", json!({"action": "status"}));
    assert!(failed);
    assert_eq!(told["error"], "connection_taken_over", "{told}");
    let (failed, status) = second.call(&mut shell, "inspect", json!({"action": "status"}));
    assert!(!failed, "{status}");
}

/// Two boxes 20 mm apart and the gap the program expects between them, which
/// only the exact check measures: the window publishes the program, then
/// answers once that check ends.
const GAP_PROGRAM: &str =
    "a = box('a', (10, 10, 10))\nb = box('b', (10, 10, 10), at = (30, 0, 0))\nexpect_gap(a, b, 20)";

#[test]
fn a_client_whose_program_the_window_published_but_never_answered_is_told_it_was_probably_applied()
{
    let mut clients = two_clients();
    // MECH-1, a request begun: the window plans and publishes the first
    // client's program, and is not run on while its answer waits for the
    // exact check, as if that check hung. Its user starts over with the
    // second client.
    let before = clients.shell.app().live_bridge_stamp();
    let apply = clients.first.send(
        "tools/call",
        json!({"name": "program", "arguments": {"action": "apply", "source": GAP_PROGRAM,
               "file_name": "gap.star", "replace_document": true}}),
    );
    let lines = &clients.first.lines;
    let mut early = None;
    let published = clients.shell.wait_until(|shell| {
        shell.step();
        while let Ok(message) = lines.try_recv() {
            if message["id"] == apply {
                early = Some(message);
            }
        }
        early.is_some() || shell.app().live_bridge_stamp() != before
    });
    assert!(published, "the window publishes the program");
    assert!(early.is_none(), "answered before the takeover: {early:?}");
    let after = clients.shell.app().live_bridge_stamp();
    take_over(&mut clients);
    let TwoClients {
        mut first,
        mut second,
        mut shell,
        ..
    } = clients;

    // The first agent learns its program probably went in, and the document now.
    let (failed, told) = tool_result(&first.answer(&mut shell, apply, "program"));
    assert!(failed, "the takeover came before the answer: {told}");
    assert_eq!(told["error"], "connection_taken_over", "{told}");
    let message = told["message"].as_str().unwrap();
    assert!(message.contains("probably applied"), "{message}");
    assert_eq!(told["details"]["stamp"], json!(after), "{told}");

    // It did: the second client reads the published program.
    let (failed, status) = second.call(&mut shell, "inspect", json!({"action": "status"}));
    assert!(!failed, "{status}");
    assert_eq!(status["stamp"], json!(after), "{status}");
    let (failed, read) = second.call(&mut shell, "program", json!({"action": "read"}));
    assert!(!failed, "{read}");
    assert!(read.to_string().contains("expect_gap"), "{read}");
}

/// A cube with a plate of its own colour on every side and a knob on its top, by the side
/// each plate is seen from.
const SIDES: [(&str, [u8; 3]); 6] = [
    ("front", [220, 40, 40]),
    ("back", [40, 180, 60]),
    ("left", [40, 80, 220]),
    ("right", [230, 210, 40]),
    ("top", [40, 200, 210]),
    ("bottom", [200, 50, 200]),
];
const SIDES_PROGRAM: &str = "\
box('core', (100, 100, 100), color = (120, 120, 120), grounded = True)
box('front', (100, 2, 100), at = (0, -2, 0), color = (220, 40, 40))
box('back', (100, 2, 100), at = (0, 100, 0), color = (40, 180, 60))
box('left', (2, 100, 100), at = (-2, 0, 0), color = (40, 80, 220))
box('right', (2, 100, 100), at = (100, 0, 0), color = (230, 210, 40))
box('top', (100, 100, 2), at = (0, 0, 100), color = (40, 200, 210))
box('bottom', (100, 100, 2), at = (0, 0, -2), color = (200, 50, 200))
box('knob', (5, 5, 5), at = (10, 10, 102), color = (240, 140, 30))
";

/// How far apart two colours are in their most different channel.
fn apart(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap()
}

/// The picture a client's `view image` answers with and what is told about it.
fn picture(clients: &mut TwoClients, mut arguments: Value) -> (image::RgbImage, Value) {
    arguments["action"] = json!("image");
    let TwoClients { first, shell, .. } = clients;
    let id = first.send(
        "tools/call",
        json!({"name": "view", "arguments": arguments}),
    );
    let mut answer = None;
    let answered = poll_until(WAIT_DEADLINE, || {
        shell.step();
        shell.render_gpu();
        while let Ok(message) = first.lines.try_recv() {
            if message["id"] == id {
                answer = Some(message);
            }
        }
        answer.is_some()
    });
    assert!(answered, "no image for {arguments}");
    let result = &answer.unwrap()["result"];
    assert_eq!(result["isError"], false, "{arguments}: {result}");
    let png = crate::live_bridge_image::decode64(result["content"][0]["data"].as_str().unwrap());
    let told = serde_json::from_str(result["content"][1]["text"].as_str().unwrap()).unwrap();
    (image::load_from_memory(&png).unwrap().to_rgb8(), told)
}

fn middle(image: &image::RgbImage) -> [u8; 3] {
    image.get_pixel(image.width() / 2, image.height() / 2).0
}

/// An AI looks at the model from every side, see-through, as edges and from four sides at
/// once, and the user's window keeps its camera, its display switches and its document.
#[test]
fn a_client_sees_every_side_and_style_and_the_window_keeps_its_view() {
    let mut clients = two_clients();
    clients.shell.initialize_gpu();
    let (failed, applied) = clients.first.call(
        &mut clients.shell,
        "program",
        json!({"action": "apply", "source": SIDES_PROGRAM, "file_name": "sides.star",
               "replace_document": true}),
    );
    assert!(!failed, "{applied}");
    // The window frames the new program once its exact parts are there.
    let evaluated = clients.shell.wait_until(|shell| {
        shell.step();
        !shell.app().exact_evaluation_running()
    });
    assert!(evaluated);
    clients.shell.settle();
    let window = |shell: &Shell| {
        let app = shell.app();
        (
            app.camera_orientation(),
            app.camera_zoom(),
            app.projection_mode(),
            ViewFlag::ALL.map(|flag| app.view_visible(flag)),
            app.live_bridge_stamp(),
        )
    };
    let before = window(&clients.shell);

    for (side, color) in SIDES {
        let (image, told) = picture(&mut clients, json!({"view": side}));
        assert!(apart(middle(&image), color) < 40, "{side}: {told}");
        assert_eq!(told["view"]["name"], side);
        assert_eq!(told["view"]["projection"], "Parallel");
    }
    let (image, _) = picture(&mut clients, json!({"look_from": [0.2, 3, 0]}));
    assert!(apart(middle(&image), SIDES[1].1) < 40, "from the back");

    let front = SIDES[0].1;
    let (xray, _) = picture(&mut clients, json!({"view": "front", "style": "xray"}));
    let (wireframe, _) = picture(&mut clients, json!({"view": "front", "style": "wireframe"}));
    let (plain, _) = picture(
        &mut clients,
        json!({"view": "front", "style": "hidden_line"}),
    );
    assert!(apart(middle(&xray), front) > 40, "the front is see-through");
    assert!(apart(middle(&xray), middle(&wireframe)) > 20, "and there");
    assert!(apart(middle(&plain), [214, 218, 224]) < 10, "a plain face");
    let background = wireframe.get_pixel(4, wireframe.height() / 2).0;
    assert!(apart(middle(&wireframe), background) < 40, "no face");
    assert!(
        wireframe
            .pixels()
            .any(|pixel| apart(pixel.0, background) > 60),
        "edges are drawn"
    );

    let (four, told) = picture(&mut clients, json!({"view": "four"}));
    assert_eq!(four.width().max(four.height()), 1600);
    let cells = told["view"].as_array().unwrap();
    let names: Vec<_> = cells.iter().map(|cell| cell["name"].clone()).collect();
    assert_eq!(names, ["top", "iso", "front", "right"]);
    for (cell, side) in [(0, "top"), (2, "front"), (3, "right")] {
        let px = [0, 1, 2, 3].map(|n| cells[cell]["px"][n].as_u64().unwrap() as u32);
        let seen = four.get_pixel(px[0] + px[2] / 2, px[1] + px[3] / 2).0;
        let color = SIDES.iter().find(|(name, _)| *name == side).unwrap().1;
        assert!(apart(seen, color) < 40, "{side}: {seen:?}");
    }

    let (failed, found) = clients.first.call(
        &mut clients.shell,
        "inspect",
        json!({"action": "query", "kind": "occurrences", "search": "knob", "limit": 5}),
    );
    assert!(!failed, "{found}");
    let knob = &found["result"]["items"][0]["id"];
    let (failed, selected) = clients.first.call(
        &mut clients.shell,
        "view",
        json!({"action": "selection", "occurrence_ids": [knob]}),
    );
    assert!(!failed, "{selected}");
    let (image, told) = picture(
        &mut clients,
        json!({"view": "back", "framing": "selection", "style": "shaded"}),
    );
    assert_eq!(told["framing"]["occurrence_ids"], json!([knob]));
    let top = SIDES[4].1;
    let below = image
        .get_pixel(image.width() / 2, image.height() * 23 / 24)
        .0;
    assert!(
        apart(middle(&image), top) > 40 && apart(below, top) < 40,
        "the 5 mm knob fills the image above the edge of the top plate"
    );

    assert_eq!(window(&clients.shell), before, "the window's own view");
}

/// Every edge of a see-through part is painted as segments: 720 holes have over 100 000,
/// which an image refused as an answer too large for its frame.
#[test]
fn a_client_sees_through_boards_with_hundreds_of_holes() {
    let mut clients = two_clients();
    // The window's own view is the graphics card's, as in the program.
    clients.shell.app_mut().enable_headless_instanced_scene();
    clients.shell.initialize_gpu();
    let source = "for n in range(36):\n    \
                  board = box('board ' + str(n), (110, 90, 18), at = (120 * n, 0, 0), grounded = True)\n    \
                  for i in range(5):\n        for j in range(4):\n            \
                  hole(board, 'z+', at = (15 + 20 * i, 15 + 20 * j), diameter = 8, depth = 12)\n";
    let (failed, applied) = clients.first.call(
        &mut clients.shell,
        "program",
        json!({"action": "apply", "source": source, "file_name": "holes.star",
               "replace_document": true}),
    );
    assert!(!failed, "{applied}");
    let evaluated = clients.shell.wait_until(|shell| {
        shell.step();
        !shell.app().exact_evaluation_running()
    });
    assert!(evaluated);
    clients.shell.settle();
    let (_, told) = picture(
        &mut clients,
        json!({"view": "iso", "style": "xray", "max_side_px": 512}),
    );
    assert_eq!(told["view"]["name"], "iso", "{told}");
}
