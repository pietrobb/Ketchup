//! How each MCP tool call becomes a live bridge request.
//!
//! The window validates every request itself and explains rejections
//! (`reason`, `fix_hint`); this layer only routes, renames a few arguments and
//! keeps one connection to the attached window.
use crate::{
    bridge::{BridgeError, Cancel, Connection, MAX_REQUEST_BYTES, Reply},
    discovery::{self, Window},
    docs, stage,
};
use ketchup_rejection::{Reason, dropped};
use serde_json::{Map, Value, json};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

/// The window owns every response deadline; the client waits this much longer
/// so a timeout answer from the window still arrives.
const DELIVERY_MARGIN: Duration = Duration::from_secs(5);
const DEFAULT_WAIT: Duration = crate::DEFAULT_RESPONSE_WAIT.saturating_add(DELIVERY_MARGIN);
const APPLY_PROGRAM_WAIT: Duration = crate::PROGRAM_RESPONSE_WAIT.saturating_add(DELIVERY_MARGIN);
const OPEN_WAIT: Duration = crate::OPEN_RESPONSE_WAIT.saturating_add(DELIVERY_MARGIN);
const DRAWINGS_WAIT: Duration = crate::DRAWINGS_RESPONSE_WAIT.saturating_add(DELIVERY_MARGIN);
const DEFAULT_APPLY_AND_VERIFY_MS: u64 = 60_000;
const DEFAULT_PLUGIN_MS: u64 = 30_000;
/// What `windows` says when another AI client holds a window.
const TAKEOVER_NOTE: &str = "connect takes such a window over at once; the other AI client is \
    disconnected and told so. Do it when the user wants this client to work in that window; \
    there is nothing to wait for.";

/// How long the client waits for a verified edit of `timeout_ms`.
fn apply_and_verify_wait(timeout_ms: u64) -> Duration {
    crate::apply_and_verify_response_wait(timeout_ms) + DELIVERY_MARGIN
}
/// How long the client waits for importing the file `args` names.
fn import_wait(args: &Map<String, Value>) -> Duration {
    let path = args.get("path").and_then(Value::as_str).unwrap_or_default();
    crate::import_response_wait(path) + DELIVERY_MARGIN
}
/// How long the client waits for the `file` tool's `action`.
fn file_wait(action: &str, args: &Map<String, Value>) -> Duration {
    match action {
        "import" => import_wait(args),
        "open" | "export" => OPEN_WAIT,
        "export_drawings" => DRAWINGS_WAIT,
        _ => DEFAULT_WAIT,
    }
}
const IMAGE_PROTOCOL_VERSION: u32 = 4;
const WINDOW_START_TIMEOUT: Duration = Duration::from_secs(30);

/// A window started with a document opens it before it reports ready, so it
/// gets as long as `open` gives the same document in a running window.
fn window_start_wait(document: Option<&str>) -> Duration {
    if document.is_some() {
        OPEN_WAIT
    } else {
        WINDOW_START_TIMEOUT
    }
}

/// Fields of a model query that the bridge nests under `query`.
const QUERY_FIELDS: &[&str] = &[
    "kind",
    "limit",
    "search",
    "definition_id",
    "tag_id",
    "classification_dimension_id",
    "classification_category_id",
    "world_bounds_mm",
    "cursor",
    "compact",
    "direction",
    "min_draft_degrees",
];
/// Rejections after which this connection is no longer usable.
const CONNECTION_ENDING_CODES: &[&str] = &[
    "unauthorized",
    "invalid_request",
    "unsupported_version",
    "queue_unavailable",
];

#[derive(Debug)]
pub struct ToolError {
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
}

impl ToolError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    fn output(self) -> ToolOutput {
        let mut value = json!({"error": self.code, "message": self.message});
        if let Some(details) = self.details {
            value["details"] = details;
        }
        ToolOutput::error(value)
    }
}

pub struct ToolOutput {
    pub content: Vec<Value>,
    pub is_error: bool,
}

impl ToolOutput {
    fn text(value: &Value) -> Self {
        Self {
            content: vec![json!({"type": "text", "text": value.to_string()})],
            is_error: false,
        }
    }

    fn error(value: Value) -> Self {
        Self {
            is_error: true,
            ..Self::text(&value)
        }
    }
}

/// The window's image reply as tool content. A reply without PNG data is an
/// error: it used to be a successful image with `data: null` (review
/// 2026-10-17 P3).
pub(crate) fn image_output(stamp: Value, mut result: Value) -> ToolOutput {
    let data = result
        .as_object_mut()
        .and_then(|result| result.remove("data"))
        .filter(|data| data.as_str().is_some_and(|data| !data.is_empty()));
    let Some(data) = data else {
        return ToolError::new(
            "image_missing",
            "The window answered without image data, so there is no picture of the view; \
             call view image again.",
        )
        .output();
    };
    let summary = json!({
        "stamp": stamp,
        "width": result["width"],
        "height": result["height"],
        "framing": result["framing"],
        "view": result["view"],
        "selection": result["selection"],
    });
    ToolOutput {
        content: vec![
            json!({"type": "image", "data": data, "mimeType": "image/png"}),
            json!({"type": "text", "text": summary.to_string()}),
        ],
        is_error: false,
    }
}

struct Attached {
    connection: Connection,
    window: Window,
}

pub struct Tools {
    app_executable: Option<PathBuf>,
    discovery_root: Option<PathBuf>,
    attached: Option<Attached>,
    /// The window this server last worked with: after a lost connection it
    /// reconnects only to this one, never silently to another window.
    window_id: Option<String>,
    /// Another client took that window over; only connect or open_window ends this.
    taken_over: bool,
    /// Stops the window request of a call the client cancelled.
    cancel: Cancel,
    client: ClientName,
}

/// The name the MCP client gave in `initialize`; each window it attaches to
/// is told it, to show which AI holds the window (#2687).
pub type ClientName = Arc<Mutex<Option<String>>>;

impl Tools {
    pub fn new(app_executable: Option<PathBuf>, discovery_root: Option<PathBuf>) -> Self {
        Self {
            app_executable,
            discovery_root,
            attached: None,
            window_id: None,
            taken_over: false,
            cancel: Cancel::default(),
            client: ClientName::default(),
        }
    }

    /// Where `initialize` puts the client's name, set from another thread.
    pub fn client_name(&self) -> ClientName {
        Arc::clone(&self.client)
    }

    /// Tells the window just attached which AI this is. A window too old to
    /// know `hello` answers an error and keeps the connection.
    fn introduce(&mut self) {
        let client = self
            .client
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(client) = client else {
            return;
        };
        let name = Map::from_iter([("client".to_owned(), Value::from(client))]);
        if let Err(error) = self.request("hello", name, DEFAULT_WAIT) {
            eprintln!(
                "ketchup-mcp: the window was not told which AI attached: {}",
                error.message
            );
        }
    }

    /// Blocks up to `wait` until the attached window's last frame (or end of
    /// connection) is readable here.
    #[cfg(test)]
    pub(crate) fn wait_for_window_frame(&self, wait: std::time::Duration) {
        let attached = self.attached.as_ref().expect("attached to a window");
        attached
            .connection
            .wait_readable(wait)
            .expect("the window's frame arrives");
    }

    /// Cancels the call in progress from another thread; cleared by the
    /// caller before each call.
    pub fn cancel(&self) -> Cancel {
        self.cancel.clone()
    }

    pub fn call(&mut self, name: &str, mut arguments: Map<String, Value>) -> ToolOutput {
        // Clients send absent optional arguments as null; the window expects them omitted.
        arguments.retain(|_, value| !value.is_null());
        declared_only(name, &arguments)
            .and_then(|()| self.dispatch(name, arguments))
            .unwrap_or_else(ToolError::output)
    }

    fn dispatch(
        &mut self,
        name: &str,
        mut args: Map<String, Value>,
    ) -> Result<ToolOutput, ToolError> {
        match name {
            "windows" => {
                no_more(&args)?;
                Ok(self.windows())
            }
            "connect" => {
                let instance_id = take_text(&mut args, "instance_id")?;
                no_more(&args)?;
                self.connect(instance_id.as_deref())
            }
            "open_window" => {
                let document = take_text(&mut args, "document_path")?;
                no_more(&args)?;
                self.open_window(document.as_deref())
            }
            "list_validators" => {
                no_more(&args)?;
                self.send("list_validators", args, DEFAULT_WAIT)
            }
            "program" => self.program(args),
            "inspect" => self.inspect(args),
            "model" => self.model(args),
            "edit" => {
                let action = take_action(&mut args, &["propose", "commit", "undo", "redo"])?;
                self.send(&action, args, DEFAULT_WAIT)
            }
            "file" => {
                let action = take_action(
                    &mut args,
                    &[
                        "save",
                        "save_as",
                        "open",
                        "import",
                        "remove_underlay",
                        "fit_underlay",
                        "export",
                        "export_drawings",
                    ],
                )?;
                let wait = file_wait(&action, &args);
                self.send(&action, args, wait)
            }
            "drawing" => {
                let action = take_action(
                    &mut args,
                    &[
                        "remove",
                        "discard_refused",
                        "draw",
                        "dimension",
                        "leader",
                        "retext",
                        "rooms",
                        "move",
                        "trim",
                        "extend",
                        "offset",
                        "export",
                        "extrude",
                        "view",
                        "solid_from_views",
                        "sheet",
                        "annotate",
                    ],
                )?;
                // An export reads the source drawing again in the program worker; an
                // extrusion, or a view a program follows, may be planned as a program.
                let wait = match action.as_str() {
                    "export" => OPEN_WAIT,
                    "extrude" | "rooms" | "view" | "solid_from_views" => APPLY_PROGRAM_WAIT,
                    _ => DEFAULT_WAIT,
                };
                self.send(&format!("drawing_{action}"), args, wait)
            }
            "view" => self.view(args),
            "batch" => self.batch(args),
            "run_plugin" => {
                let timeout_ms = args
                    .get("timeout_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(DEFAULT_PLUGIN_MS);
                let wait = crate::run_plugin_response_wait(timeout_ms, DEFAULT_APPLY_AND_VERIFY_MS)
                    + DELIVERY_MARGIN;
                self.send("run_plugin", args, wait)
            }
            _ => Err(ToolError::new(
                "unknown_tool",
                format!("There is no tool {name}; list the tools again."),
            )),
        }
    }

    fn program(&mut self, mut args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        match take_action(
            &mut args,
            &[
                "read",
                "apply",
                "patch",
                "check",
                "set_params",
                "save_variant",
                "use_variant",
                "delete_variant",
                "export_variants",
                "report",
                "docs",
                "validate",
                "from_underlay",
            ],
        )?
        .as_str()
        {
            "read" => {
                let piece = ["lines", "search", "part"]
                    .iter()
                    .any(|key| args.contains_key(*key));
                let mode = take_text(&mut args, "mode")?.unwrap_or_else(|| "source".into());
                match mode.as_str() {
                    "source" if piece => self.send("program_piece", args, DEFAULT_WAIT),
                    "outline" if !piece => {
                        args.insert("outline".into(), json!(true));
                        self.send("program_piece", args, DEFAULT_WAIT)
                    }
                    _ if piece => Err(ToolError::new(
                        "invalid_arguments",
                        "lines, search and part read a piece of the source; give one of them without mode.",
                    )),
                    "full" => self.send("program", args, DEFAULT_WAIT),
                    "source" | "selection" => {
                        args.insert("selection_context".into(), json!(mode == "selection"));
                        self.send("program_context", args, DEFAULT_WAIT)
                    }
                    _ => Err(ToolError::new(
                        "invalid_arguments",
                        "Read mode must be source, selection, outline or full.",
                    )),
                }
            }
            "patch" => self.send("patch_program", args, APPLY_PROGRAM_WAIT),
            "set_params" => self.send("set_program_params", args, APPLY_PROGRAM_WAIT),
            "use_variant" => self.send("use_program_variant", args, APPLY_PROGRAM_WAIT),
            "save_variant" => self.send("save_program_variant", args, APPLY_PROGRAM_WAIT),
            "delete_variant" => self.send("delete_program_variant", args, DEFAULT_WAIT),
            "export_variants" => self.send("export_program_variants", args, APPLY_PROGRAM_WAIT),
            "report" => {
                args.entry("limit").or_insert(json!(50));
                self.send("program_report", args, APPLY_PROGRAM_WAIT)
            }
            "validate" => self.send("validate_program", args, APPLY_PROGRAM_WAIT),
            "from_underlay" => self.send("program_from_underlay", args, APPLY_PROGRAM_WAIT),
            action @ ("apply" | "check") => {
                // Only this server names the folder, from source_path: one a
                // client gave would be looked at by the window (review
                // 2026-11-26 R1126ac-SEC-1200).
                if args.contains_key("source_folder") {
                    return Err(ToolError::new(
                        "invalid_arguments",
                        "source_folder is not an argument: bought parts' STEP files are read from the folder of source_path; give source_path.",
                    ));
                }
                if let Some(path) = take_text(&mut args, "source_path")? {
                    if args.contains_key("source") {
                        return Err(ToolError::new(
                            "invalid_arguments",
                            "Give either source or source_path, not both.",
                        ));
                    }
                    let source = read_program_source(Path::new(&path))?;
                    args.insert("source".into(), source.into());
                    // Its bought parts' STEP files are read from its folder,
                    // by a check as by an apply (R1124og-STEP-902).
                    if let Some(folder) = Path::new(&path).parent() {
                        args.insert("source_folder".into(), folder.display().to_string().into());
                    }
                }
                let method = if action == "check" {
                    "check_program"
                } else {
                    "apply_program"
                };
                self.send(method, args, APPLY_PROGRAM_WAIT)
            }
            _ => {
                let name = take_text(&mut args, "name")?;
                let detail = take_text(&mut args, "detail")?.unwrap_or_else(|| "concise".into());
                no_more(&args)?;
                Ok(ToolOutput::text(&docs::library_detail(
                    name.as_deref(),
                    &detail,
                )?))
            }
        }
    }

    fn inspect(&mut self, mut args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        let action = take_action(
            &mut args,
            &[
                "status",
                "summary",
                "operations",
                "query",
                "detail",
                "workset_create",
                "workset_status",
                "measure",
                "mass",
                "surface_control_net",
                "underlay_snap",
                "underlay_objects",
                "underlay_regions",
                "underlay_parallel",
            ],
        )?;
        match action.as_str() {
            "measure" => return self.send("measure_faces", args, APPLY_PROGRAM_WAIT),
            // The answer waits for the program's evaluation, as a report does.
            "mass" => return self.send("mass", args, APPLY_PROGRAM_WAIT),
            // The exact worker builds the surface, as a face measurement does.
            "surface_control_net" => {
                return self.send("surface_control_net", args, APPLY_PROGRAM_WAIT);
            }
            "operations" => rename(&mut args, "operation", "name"),
            "workset_status" => rename(&mut args, "workset_handle", "handle"),
            "query" | "workset_create" => {
                let query: Map<String, Value> = QUERY_FIELDS
                    .iter()
                    .filter_map(|field| args.remove_entry(*field))
                    .collect();
                args.insert("query".into(), Value::Object(query));
            }
            "status" => {
                // The program serving MCP beside the window's own version: an
                // AI client may start an older Kečup from a stale path.
                return Ok(match self.request(&action, args, DEFAULT_WAIT)? {
                    Reply::Done { stamp, result } => ToolOutput::text(
                        &json!({"stamp": stamp, "result": result, "server_version": crate::VERSION}),
                    ),
                    rejected => self.output(rejected),
                });
            }
            _ => {}
        }
        self.send(&action, args, DEFAULT_WAIT)
    }

    fn model(&mut self, mut args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        let action = take_action(&mut args, &["edit_context", "apply_and_verify"])?;
        let timeout_ms = args
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_APPLY_AND_VERIFY_MS);
        let wait = if action == "apply_and_verify" {
            apply_and_verify_wait(timeout_ms)
        } else {
            DEFAULT_WAIT
        };
        self.send(&action, args, wait)
    }

    fn batch(&mut self, mut args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        let action = take_action(&mut args, &["start", "status", "step", "cancel"])?;
        if action != "start" {
            rename(&mut args, "job_handle", "handle");
        }
        self.send(&format!("batch_job_{action}"), args, DEFAULT_WAIT)
    }

    fn view(&mut self, mut args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        let action = take_action(
            &mut args,
            &[
                "selection",
                "view",
                "image",
                "saved_views",
                "save_view",
                "show_view",
                "tag_visibility",
                "section",
                "close_section",
            ],
        )?;
        if action == "tag_visibility" {
            args.retain(|key, value| {
                (key == "expected" || key == "name" || key == "visible") && is_set(value)
            });
            return self.send(&action, args, DEFAULT_WAIT);
        }
        if matches!(action.as_str(), "section" | "close_section") {
            // A cut changes only the viewport; closing it ignores any defaulted plane fields.
            // An offset of 0 is a real plane through the origin, so it stays with a normal.
            let has_normal = action == "section" && args.get("normal").is_some_and(is_set);
            args.retain(|key, value| match key.as_str() {
                "expected" => is_set(value),
                "normal" => has_normal,
                "offset_mm" => has_normal && value.is_number(),
                _ => false,
            });
            return self.send("section", args, DEFAULT_WAIT);
        }
        if matches!(action.as_str(), "saved_views" | "save_view" | "show_view") {
            // Clients often fill every schema field with its default; a saved-view
            // action reads only the view name and the stamp guard, save_view also viewer.
            args.retain(|key, value| {
                (key == "expected"
                    || (key == "name" && action != "saved_views")
                    || (key == "viewer" && action == "save_view"))
                    && is_set(value)
            });
            return self.send(&action, args, DEFAULT_WAIT);
        }
        if action != "image" {
            return self.send(&action, args, DEFAULT_WAIT);
        }
        args.retain(|_, value| is_set(value));
        let detail: Map<String, Value> = [
            ("detail_occurrence_id", "occurrence_id"),
            ("detail_kind", "kind"),
            ("detail_entity_id", "entity_id"),
        ]
        .into_iter()
        .filter_map(|(from, to)| args.remove(from).map(|value| (to.to_owned(), value)))
        .collect();
        // Clients often send every schema field with its default (0, ""); a
        // detail only means something for detail framing, so it is dropped
        // for the others instead of turning them into an invalid request.
        let framing = args
            .get("framing")
            .and_then(Value::as_str)
            .unwrap_or(if detail.is_empty() {
                "viewport"
            } else {
                "detail_selection"
            })
            .to_owned();
        if framing == "detail_selection" {
            args.insert("detail_target".into(), Value::Object(detail));
        }
        args.insert(
            "image_protocol_version".into(),
            IMAGE_PROTOCOL_VERSION.into(),
        );
        args.entry("capture_mode").or_insert("offscreen".into());
        args.entry("max_side_px").or_insert(512.into());
        args.insert("framing".into(), framing.into());
        match self.request("image", args, DEFAULT_WAIT)? {
            Reply::Done { stamp, result } => Ok(image_output(stamp, result)),
            rejected => Ok(self.output(rejected)),
        }
    }

    fn windows(&self) -> ToolOutput {
        let connected = self
            .attached
            .as_ref()
            .map(|a| a.window.instance_id.as_str());
        let chosen = self.chosen_window();
        let chosen_id = match &chosen {
            Ok(Some(id)) => Some(id.as_str()),
            _ => None,
        };
        let windows: Vec<Value> = self
            .list_windows()
            .iter()
            .map(|window| {
                let ours = connected == Some(window.instance_id.as_str());
                json!({
                    "instance_id": window.instance_id,
                    "short_name": discovery::short_name(&window.instance_id),
                    "document": window.document,
                    "connected": ours,
                    "chosen": chosen_id == Some(window.instance_id.as_str()),
                    "used_by_another_client": window.in_use && !ours,
                })
            })
            .collect();
        let mut listed = listed_windows(windows);
        if let Err(error) = &chosen {
            listed["chosen_unreadable"] = error.to_string().into();
        }
        ToolOutput::text(&listed)
    }

    fn connect(&mut self, instance_id: Option<&str>) -> Result<ToolOutput, ToolError> {
        self.attached = None;
        let window = match instance_id {
            Some(id) => self
                .list_windows()
                .into_iter()
                .find(|window| window.instance_id == id)
                .ok_or_else(|| {
                    ToolError::new(
                        "window_not_found",
                        format!("No open Kečup window has instance_id {id}; call windows."),
                    )
                })?,
            None => self.sole_window()?,
        };
        self.attach(window)?;
        self.send("status", Map::new(), DEFAULT_WAIT)
    }

    fn open_window(&mut self, document: Option<&str>) -> Result<ToolOutput, ToolError> {
        let executable = self.app_executable.clone().ok_or_else(|| {
            ToolError::new(
                "open_unavailable",
                "This server cannot start Kečup windows.",
            )
        })?;
        if let Some(path) = document
            && !(crate::path_policy::local_absolute_path(path) && Path::new(path).is_file())
        {
            return Err(ToolError::new(
                "invalid_path",
                format!(
                    "document_path must be an absolute path of an existing file on a local drive (no network share or device): {path}"
                ),
            ));
        }
        let failed = |error| {
            ToolError::new(
                "open_failed",
                format!("Cannot start {}: {error}", executable.display()),
            )
        };
        let token = discovery::nonce().map_err(failed)?;
        let staged = stage::window_executable(&executable).map_err(failed)?;
        let mut child = spawn_window(&staged, document).map_err(failed)?;
        let launched = launch_connection(&mut child, token, document, &self.cancel);
        let (window, connection) = match launched {
            Ok(launched) => launched,
            Err(error) => {
                // Only our failed child is stopped; never select or touch another window.
                // The launch's error is the one reported.
                // It has exited already; the wait reaps it.
                dropped(child.kill(), Reason::AlreadyEnded);
                // Nothing is left to reap.
                dropped(child.wait(), Reason::AlreadyEnded);
                return Err(failed(error));
            }
        };
        self.window_id = Some(window.instance_id.clone());
        self.taken_over = false;
        self.attached = Some(Attached { window, connection });
        self.introduce();
        self.send("status", Map::new(), DEFAULT_WAIT)
    }

    fn list_windows(&self) -> Vec<Window> {
        self.discovery_root
            .as_deref()
            .map(discovery::list_windows)
            .unwrap_or_default()
    }

    fn sole_window(&self) -> Result<Window, ToolError> {
        let mut windows = self.list_windows();
        let chosen = self.chosen_window();
        // #2687 point 16: of several, the one Connect was clicked in, while open.
        if windows.len() > 1
            && let Ok(Some(chosen)) = &chosen
            && let Some(index) = windows.iter().position(|w| &w.instance_id == chosen)
        {
            return Ok(windows.swap_remove(index));
        }
        match windows.len() {
            0 => Err(ToolError::new(
                "no_window",
                "No Kečup window is open. Ask the user to open Kečup, or call open_window.",
            )),
            1 => Ok(windows.remove(0)),
            _ => {
                let listed: Vec<Value> = windows
                    .iter()
                    .map(|w| {
                        json!({"instance_id": w.instance_id,
                               "short_name": discovery::short_name(&w.instance_id),
                               "document": w.document})
                    })
                    .collect();
                let mut details = json!({"windows": listed});
                if let Err(error) = &chosen {
                    details["chosen_unreadable"] = error.to_string().into();
                }
                Err(ToolError::new(
                    "choose_window",
                    "Several Kečup windows are open and Connect was not clicked in any of them; \
                     ask the user which one (each window shows its short_name in its AI tab), \
                     then call connect with its instance_id.",
                )
                .with_details(details))
            }
        }
    }

    /// The window Connect was last clicked in, open or not.
    fn chosen_window(&self) -> std::io::Result<Option<String>> {
        match self.discovery_root.as_deref() {
            Some(root) => discovery::chosen_window(root),
            None => Ok(None),
        }
    }

    fn attach(&mut self, window: Window) -> Result<(), ToolError> {
        let failed = |error: std::io::Error| {
            let hint = if matches!(
                error.kind(),
                std::io::ErrorKind::PermissionDenied
                    | std::io::ErrorKind::WouldBlock
                    | std::io::ErrorKind::ResourceBusy
            ) {
                ""
            } else {
                "; it may have closed. Call windows."
            };
            ToolError::new(
                "attach_failed",
                format!("Cannot attach to the Kečup window ({error}){hint}"),
            )
        };
        let client = self
            .client
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let grant = discovery::attach(&window, client.as_deref()).map_err(failed)?;
        let connection = Connection::open(grant.address, grant.token).map_err(failed)?;
        self.window_id = Some(window.instance_id.clone());
        self.taken_over = false;
        self.attached = Some(Attached { connection, window });
        self.introduce();
        Ok(())
    }

    /// The window a call without a connection goes to: the one this server
    /// worked with, or with no history the only open window.
    fn reconnect_window(&self) -> Result<Window, ToolError> {
        let Some(id) = self.window_id.as_deref() else {
            return self.sole_window();
        };
        if self.taken_over {
            return Err(taken_over(None));
        }
        self.list_windows()
            .into_iter()
            .find(|window| window.instance_id == id)
            .ok_or_else(|| {
                ToolError::new(
                    "window_closed",
                    format!(
                        "The Kečup window this server worked with ({id}) is no longer open. \
                         Call windows, then connect to the window to use."
                    ),
                )
            })
    }

    fn send(
        &mut self,
        method: &str,
        args: Map<String, Value>,
        wait: Duration,
    ) -> Result<ToolOutput, ToolError> {
        let reply = self.request(method, args, wait)?;
        Ok(self.output(reply))
    }

    fn output(&mut self, reply: Reply) -> ToolOutput {
        match reply {
            Reply::Done { stamp, result } => {
                ToolOutput::text(&json!({"stamp": stamp, "result": result}))
            }
            Reply::Rejected { code, result } => {
                if CONNECTION_ENDING_CODES.contains(&code.as_str()) {
                    self.attached = None;
                }
                let mut value = match result {
                    Value::Object(fields) => fields,
                    Value::Null => Map::new(),
                    other => Map::from_iter([("result".to_owned(), other)]),
                };
                value.insert("error".into(), code.into());
                ToolOutput::error(Value::Object(value))
            }
        }
    }

    fn request(
        &mut self,
        method: &str,
        mut args: Map<String, Value>,
        wait: Duration,
    ) -> Result<Reply, ToolError> {
        if self.attached.is_none() {
            let window = self.reconnect_window()?;
            self.attach(window)?;
        }
        let Some(attached) = self.attached.as_mut() else {
            return Err(ToolError::new(
                "no_window",
                "Not connected to a Kečup window.",
            ));
        };
        args.insert("method".into(), method.into());
        if !self.cancel.arm(&attached.connection) {
            return Err(ToolError::new(
                "cancelled",
                "The client cancelled this call; it was not sent to the window.",
            ));
        }
        let sent = attached.connection.request(Value::Object(args), wait);
        self.cancel.disarm();
        match sent {
            Ok(reply) => Ok(reply),
            Err(BridgeError::TooLarge { bytes }) => Err(ToolError::new(
                "request_too_large",
                format!(
                    "The request has {bytes} bytes; the window accepts at most {MAX_REQUEST_BYTES}. \
                     Shorten the program or split the edit."
                ),
            )),
            Err(BridgeError::Transport(error)) => {
                self.attached = None;
                Err(ToolError::new(
                    "connection_lost",
                    format!(
                        "The connection to the Kečup window failed ({error}). A change may or may \
                         not have been applied: read inspect action=status before changing \
                         anything again. The next call reconnects to the same window."
                    ),
                ))
            }
            Err(BridgeError::Closed(error)) => {
                self.attached = None;
                Err(ToolError::new(
                    "connection_lost",
                    format!(
                        "The Kečup window had ended this connection ({error}); the request was \
                         not sent. The next call reconnects to the same window."
                    ),
                ))
            }
            Err(BridgeError::Superseded {
                sent,
                document_changed,
                stamp,
            }) => {
                self.attached = None;
                self.taken_over = true;
                let request = match (sent, document_changed) {
                    (false, _) => Interrupted::NotSent,
                    (true, Some(false)) => Interrupted::Unchanged,
                    (true, Some(true)) => Interrupted::Changed,
                    (true, None) => Interrupted::Unknown,
                };
                let error = taken_over(Some(request));
                Err(if stamp.is_null() {
                    error
                } else {
                    error.with_details(json!({"stamp": stamp}))
                })
            }
        }
    }
}

/// The answer of `windows`. MCP 15: an agent that sees a window held by
/// another client is told it can take it over, instead of waiting for it.
pub(crate) fn listed_windows(windows: Vec<Value>) -> Value {
    let held = windows.iter().any(|w| w["used_by_another_client"] == true);
    let mut listed = json!({"windows": windows});
    if held {
        listed["used_by_another_client"] = TAKEOVER_NOTE.into();
    }
    listed
}

/// What became of the request in progress when another client took the window over.
#[derive(Clone, Copy)]
enum Interrupted {
    NotSent,
    Unchanged,
    Changed,
    /// An older window does not say.
    Unknown,
}

/// `request`: the call the takeover interrupted; `None` for a later call.
fn taken_over(request: Option<Interrupted>) -> ToolError {
    let request = match request {
        Some(Interrupted::NotSent) => "This request was not sent. ",
        Some(Interrupted::Unchanged) => {
            "The request in progress was stopped and the document did not change while it \
             ran (details.stamp is the document now). "
        }
        Some(Interrupted::Changed) => {
            "The document changed while the request in progress ran, so it was probably \
             applied (details.stamp is the document now); read inspect action=status before \
             repeating it. "
        }
        Some(Interrupted::Unknown) => "The request in progress may or may not have been applied. ",
        None => "",
    };
    ToolError::new(
        "connection_taken_over",
        format!(
            "Another AI client connected to this Kečup window and took it over. {request}This \
             server does not reconnect by itself: call connect only if the user wants this \
             client to take the window back (the other client is then disconnected) and read \
             inspect action=status before changing anything, or call open_window for a window \
             of its own."
        ),
    )
}

fn launch_connection(
    child: &mut std::process::Child,
    token: String,
    document: Option<&str>,
    cancel: &Cancel,
) -> io::Result<(Window, Connection)> {
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing child stdin"))?;
    writeln!(input, "{}", json!({"version": 1, "token": token}))?;
    drop(input);
    let mut output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing child stdout"))?;
    let wait = window_start_wait(document);
    let document = document.unwrap_or("Untitled").to_owned();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("ketchup-child-readiness".into())
        .spawn(move || {
            let ready = discovery::launched_window(&mut output, document);
            // The launch stopped waiting and reports its own timeout.
            dropped(send.send(ready), Reason::NobodyWaiting);
            // The detached window may outlive this MCP connection. Drain, never retain logs.
            // The window closed its output: nothing is left to drain.
            dropped(
                io::copy(&mut output, &mut io::sink()),
                Reason::NobodyWaiting,
            );
        })?;
    let (window, address) = wait_ready(&receive, wait, cancel)?;
    Ok((window, Connection::open(address, token)?))
}

/// How often a launch waiting for its window looks whether it was cancelled.
const READY_POLL: Duration = Duration::from_millis(100);

/// What `receive` brings within `wait`, waiting in short slices so a call the
/// client cancelled, or whose client has gone, stops waiting for the window
/// it started (review 2026-11-04 r19 MCP-161).
fn wait_ready<T>(
    receive: &std::sync::mpsc::Receiver<io::Result<T>>,
    wait: Duration,
    cancel: &Cancel,
) -> io::Result<T> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        if cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "the call was cancelled while the window started",
            ));
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match receive.recv_timeout(left.min(READY_POLL)) {
            Ok(ready) => return ready,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !left.is_zero() => {}
            Err(error) => return Err(io::Error::new(io::ErrorKind::TimedOut, error)),
        }
    }
}

/// Starts a new window detached from this server, so it outlives the AI client.
fn spawn_window(executable: &Path, document: Option<&str>) -> std::io::Result<std::process::Child> {
    let command = || {
        let mut command = Command::new(executable);
        command.arg("--supervisor-live-stdin").args(document);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let flags = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        // A client's job object may forbid breaking away; then stay inside it.
        command()
            .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
            .spawn()
            .or_else(|_: std::io::Error| command().creation_flags(flags).spawn())
    }
    // Its own process group, so Ctrl+C in the client's terminal does not reach it.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command().process_group(0).spawn()
    }
}

pub(crate) fn read_program_source(path: &Path) -> Result<String, ToolError> {
    let failed = |error: io::Error| {
        ToolError::new(
            "invalid_path",
            format!(
                "Cannot read program file {}: {error}. Choose a regular UTF-8 file.",
                path.display()
            ),
        )
    };
    if !path
        .to_str()
        .is_some_and(crate::path_policy::local_absolute_path)
    {
        return Err(ToolError::new(
            "invalid_path",
            "source_path must be an absolute regular-file path on a local drive (no network share or device).",
        ));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(failed)?;
    if !metadata.is_file() {
        return Err(ToolError::new(
            "invalid_path",
            "source_path must name a regular file, not a link, directory or device.",
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A raced-in FIFO must not block open; a final symlink must not be followed.
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the final reparse point itself and refuse it below, rather than following it.
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path).map_err(failed)?;
    let metadata = file.metadata().map_err(failed)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(ToolError::new(
            "invalid_path",
            "The opened source is not a regular file.",
        ));
    }
    if metadata.len() > MAX_REQUEST_BYTES as u64 {
        return Err(source_too_large());
    }
    read_bounded_source(file)
}

fn source_too_large() -> ToolError {
    ToolError::new(
        "request_too_large",
        format!(
            "Program source exceeds {MAX_REQUEST_BYTES} bytes; shorten the program. The escaped request envelope must also fit this limit."
        ),
    )
}

pub(crate) fn read_bounded_source(reader: impl Read) -> Result<String, ToolError> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            ToolError::new(
                "invalid_path",
                format!("Cannot read program source: {error}"),
            )
        })?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(source_too_large());
    }
    String::from_utf8(bytes).map_err(|error| {
        ToolError::new(
            "invalid_path",
            format!("Program source must be UTF-8: {error}"),
        )
    })
}

fn take_action(args: &mut Map<String, Value>, choices: &[&str]) -> Result<String, ToolError> {
    match args.remove("action") {
        Some(Value::String(action)) if choices.contains(&action.as_str()) => Ok(action),
        _ => Err(ToolError::new(
            "invalid_action",
            format!("action must be one of: {}", choices.join(", ")),
        )),
    }
}

fn take_text(args: &mut Map<String, Value>, key: &str) -> Result<Option<String>, ToolError> {
    match args.remove(key) {
        None => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(ToolError::new(
            "invalid_arguments",
            format!("{key} must be a string"),
        )),
    }
}

fn rename(args: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(value) = args.remove(from) {
        args.insert(to.into(), value);
    }
}

/// Whether a client gave a real value rather than a schema default (0, "").
fn is_set(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

/// Refuses, for every tool alike, an argument its listed schema does not declare.
fn declared_only(tool: &str, args: &Map<String, Value>) -> Result<(), ToolError> {
    let (undeclared, declared) = crate::schema::undeclared_arguments(tool, args);
    if undeclared.is_empty() {
        return Ok(());
    }
    let takes = if declared.is_empty() {
        "no arguments".to_owned()
    } else {
        declared.join(", ")
    };
    Err(ToolError::new(
        "invalid_arguments",
        format!(
            "{tool} does not take {}; it takes {takes}.",
            undeclared.join(", ")
        ),
    ))
}

fn no_more(args: &Map<String, Value>) -> Result<(), ToolError> {
    if args.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = args.keys().map(String::as_str).collect();
    Err(ToolError::new(
        "invalid_arguments",
        format!("Unexpected arguments: {}", names.join(", ")),
    ))
}

#[cfg(test)]
mod wait_tests {
    use super::*;

    /// Review 2026-11-04 r19 MCP-161: open_window waited 30 s or more for the
    /// window it started, and neither a cancellation nor the client going
    /// stopped that wait. It stops within a moment now.
    #[test]
    fn a_launch_waiting_for_its_window_stops_when_cancelled() {
        let (_never_ready, receive) = std::sync::mpsc::sync_channel::<io::Result<()>>(1);
        let cancel = Cancel::default();
        cancel.close().unwrap();
        // Without the cancellation it would wait the 30 s and time out.
        let error = wait_ready(&receive, Duration::from_secs(30), &cancel).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted, "{error}");

        // A client gone stays gone for the calls after it.
        cancel.clear();
        assert!(cancel.is_cancelled());
        let (ready, receive) = std::sync::mpsc::sync_channel(1);
        ready.send(Ok(7)).unwrap();
        assert_eq!(
            wait_ready(&receive, Duration::from_secs(1), &Cancel::default()).unwrap(),
            7
        );
        let (_never_ready, receive) = std::sync::mpsc::sync_channel::<io::Result<()>>(1);
        let error =
            wait_ready(&receive, Duration::from_millis(150), &Cancel::default()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
    }

    /// The window answers every request by its own deadline, so the client must
    /// still be listening then; otherwise a slow but answered edit looks lost.
    #[test]
    fn the_client_waits_longer_than_the_window_for_every_request() {
        for timeout_ms in [1, 1_000, 9_999, 15_000, 60_000, 120_000] {
            assert!(
                apply_and_verify_wait(timeout_ms)
                    > crate::apply_and_verify_response_wait(timeout_ms),
                "apply_and_verify with timeout_ms {timeout_ms}"
            );
        }
        assert!(DEFAULT_WAIT > crate::DEFAULT_RESPONSE_WAIT);
        assert!(APPLY_PROGRAM_WAIT > crate::PROGRAM_RESPONSE_WAIT);
        assert!(OPEN_WAIT > crate::OPEN_RESPONSE_WAIT);
        let drawing = tempfile::NamedTempFile::new().unwrap();
        drawing.as_file().set_len(1 << 30).unwrap();
        let path = drawing.path().to_str().unwrap();
        let args = json!({"path": path}).as_object().unwrap().clone();
        assert!(import_wait(&args) > crate::import_response_wait(path));
        assert!(import_wait(&args) > OPEN_WAIT);
    }

    /// A path the window would refuse is never looked up for its size, so a share
    /// path does not sign in to the share: the same large file named by a relative
    /// path gets only the base wait.
    #[test]
    fn a_refused_import_path_is_not_read_for_its_size() {
        let drawing = tempfile::Builder::new().tempfile_in(".").unwrap();
        drawing.as_file().set_len(1 << 30).unwrap();
        let relative = drawing.path().file_name().unwrap().to_str().unwrap();
        assert!(std::path::Path::new(relative).is_file());
        assert_eq!(
            crate::import_response_wait(relative),
            crate::OPEN_RESPONSE_WAIT
        );
        let args = json!({"path": relative}).as_object().unwrap().clone();
        assert_eq!(import_wait(&args), OPEN_WAIT);
    }

    /// Review 2026-11-02 MCP-121: export_drawings runs as a window job that the
    /// connection cancels when it stops waiting; given the default 30 s, a set
    /// whose hidden lines take longer was never written through MCP.
    #[test]
    fn the_client_waits_for_a_drawing_set_longer_than_the_default() {
        let args = Map::new();
        assert_eq!(file_wait("export_drawings", &args), DRAWINGS_WAIT);
        assert!(DRAWINGS_WAIT > crate::DRAWINGS_RESPONSE_WAIT);
        assert!(crate::DRAWINGS_RESPONSE_WAIT >= std::time::Duration::from_secs(10 * 60));
        assert_eq!(file_wait("save", &args), DEFAULT_WAIT);
    }

    /// A window started with a document loads it before it reports ready.
    #[test]
    fn a_window_started_with_a_document_gets_as_long_as_opening_it() {
        assert!(window_start_wait(Some("C:/house.ketchup")) >= OPEN_WAIT);
        assert!(window_start_wait(None) >= WINDOW_START_TIMEOUT);
    }
}

#[cfg(all(test, unix))]
mod detach_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn process_group(pid: u32) -> String {
        let output = Command::new("ps")
            .args(["-o", "pgid=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Ctrl+C in the AI client's terminal goes to the client's process group;
    /// the window it started must not be in it.
    #[test]
    fn a_started_window_leads_its_own_process_group() {
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("window");
        std::fs::write(&executable, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = spawn_window(&executable, None).unwrap();
        let group = process_group(child.id());
        let own_group = process_group(std::process::id());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(group, child.id().to_string());
        assert_ne!(group, own_group);
    }
}
