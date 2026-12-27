//! Every error code a Kečup host answers a client with, as the shared
//! [`Rejection`]: what the code means, which request field it is about and what
//! the client should change. This table is the one source of the codes; the
//! Python SDK's accepted codes are checked against it.

use ketchup_rejection::{Rejection, RejectionPhase};

/// One host error code with its meaning and repair.
pub struct HostRejection {
    pub code: &'static str,
    pub phase: RejectionPhase,
    pub target: &'static str,
    pub reason: &'static str,
    pub fix_hint: &'static str,
}

impl HostRejection {
    #[must_use]
    pub fn rejection(&self) -> Rejection {
        Rejection::new(self.code, self.phase)
            .target(self.target)
            .reason(self.reason)
            .fix_hint(self.fix_hint)
    }
}

const fn entry(
    code: &'static str,
    phase: RejectionPhase,
    target: &'static str,
    reason: &'static str,
    fix_hint: &'static str,
) -> HostRejection {
    HostRejection {
        code,
        phase,
        target,
        reason,
        fix_hint,
    }
}

use RejectionPhase::{Commit, Evaluation, Io, Planning, Request, Validation, Verification};

/// Every host error code, sorted by code.
pub const HOST_REJECTIONS: &[HostRejection] = &[
    entry(
        "apply_and_verify_busy",
        Validation,
        "window",
        "Another apply_and_verify job is still running in this window.",
        "Wait for its answer, then send the edit again.",
    ),
    entry(
        "apply_and_verify_worker_disconnected",
        Io,
        "window",
        "The apply_and_verify job stopped before it answered.",
        "Re-read status to see whether the edit was published before sending it again.",
    ),
    entry(
        "awaiting_user_confirmation",
        Validation,
        "path",
        "The export was sent with replace or take_over for a file it did not write, and the window now asks the user whether to replace it; the reason names the file. Nothing was written.",
        "Tell the user to answer the question in the Kečup window, then send the same export again within 10 minutes; drawings_replace_declined answers it if they did not agree.",
    ),
    entry(
        "batch_cancelled",
        Commit,
        "job_handle",
        "The batch job was cancelled; its remaining steps did not run.",
        "Start a new batch job for the occurrences that still need the change.",
    ),
    entry(
        "batch_job_ids_exhausted",
        Planning,
        "job_handle",
        "No more batch job handles are available on this connection.",
        "Disconnect and attach again.",
    ),
    entry(
        "batch_job_limit",
        Validation,
        "job_handle",
        "Too many batch jobs are open at once.",
        "Finish or cancel an open batch job, then start the new one.",
    ),
    entry(
        "batch_job_not_found",
        Validation,
        "job_handle",
        "No open batch job has that handle.",
        "Use the handle returned by batch_job_start on this connection.",
    ),
    entry(
        "batch_transaction_failed",
        Commit,
        "job_handle",
        "The batch step could not be published to the document.",
        "Re-read status and start the batch job again.",
    ),
    entry(
        "busy",
        Validation,
        "window",
        "The window is busy with an earlier request or a user interaction.",
        "Wait until it finishes, then send the request again.",
    ),
    entry(
        "candidate_rejected",
        Verification,
        "program",
        "The planned edit would leave the document invalid; nothing was published.",
        "Change the program so every reference, dimension and placement stays valid.",
    ),
    entry(
        "capability_gap",
        Planning,
        "program",
        "The program asks for a result the modeler cannot build yet; nothing was published.",
        "Express the change with other operations, or report the missing capability.",
    ),
    entry(
        "commit_rejected",
        Commit,
        "proposal_id",
        "The proposal could not be published to the document.",
        "Re-read status, propose again and commit the new proposal.",
    ),
    entry(
        "cross_query_cursor",
        Request,
        "cursor",
        "The cursor belongs to a different query.",
        "Send the cursor with the unchanged query that returned it, or drop the cursor.",
    ),
    entry(
        "discard_declined",
        Validation,
        "document",
        "The window has unsaved changes and the user kept them; nothing was opened.",
        "Save the document first, or ask the user to discard the changes.",
    ),
    entry(
        "drawing_edit_not_writable",
        Validation,
        "underlay_id",
        "A change made to an object of the drawing does not go into its file; caused_by names the object and why (it has no handle, its handle is not in the file, its kind cannot be moved there, or its entity reads otherwise in the file than when imported: what differs, where it lay and lies now). Nothing was written.",
        "Discard those edits with drawing action=discard_refused (object_ids from details, the default), which keeps the other edits, or undo the change of each object caused_by names; then export again. Only an object of a kind that cannot be moved there may be removed instead.",
    ),
    entry(
        "drawing_sheet_not_found",
        Validation,
        "sheet_id",
        "The document has no drawing sheet with that id.",
        "Read inspect action=summary for the drawing_sheets of the document, or make one with create_drawing, then export again.",
    ),
    entry(
        "drawing_source_unavailable",
        Validation,
        "source",
        "The file the drawing was imported from is not known in this window, cannot be read, or is not that drawing as it was imported; caused_by names which. Nothing was written.",
        "Pass as source the DXF or DWG the drawing was imported from, unchanged since; if it changed, import it again and repeat the changes, then export again.",
    ),
    entry(
        "drawing_source_unwritable",
        Validation,
        "source",
        "The file the drawing was imported from is the right one, but it cannot be written back: its groups do not pair up into sections and entities, or it is larger than the writer holds; caused_by names which and the limit. Nothing was written.",
        "Save the drawing again from the program that made it, as a smaller DXF if it is too large, import that, repeat the changes, then export again.",
    ),
    entry(
        "drawing_text_too_long",
        Validation,
        "source",
        "A text of the drawing, or several, would be longer than a DXF line holds as the drawing is written; caused_by names each entity, its length and why: before DXF 2007 a character its code page has not is written as \\U+XXXX, seven characters. Nothing was written.",
        "Shorten those texts or take them out of the drawing; where caused_by names \\U+XXXX, saving the source as DXF 2007 or later (UTF-8) from the program that made it and importing that helps too. Then export again.",
    ),
    entry(
        "drawing_worker_failed",
        Io,
        "window",
        "The process that writes drawings back could not start, or stopped before it finished (out of its time or memory); caused_by names which. Nothing was written.",
        "Check that ketchup-program-worker is installed beside Kečup and export again; a drawing that keeps stopping it is too large to write back.",
    ),
    entry(
        "drawings_replace_declined",
        Validation,
        "path",
        "The export was sent with replace or take_over, and the user, asked in the window, did not agree to replace the file there; the reason names it. Nothing was written.",
        "Export to another path, or ask the user again before sending it again.",
    ),
    entry(
        "drawings_set_of_another_project",
        Request,
        "path",
        "The DXF or DWG drawing set at the path was exported from another project, or from another copy of this one since; the reason names its list and the project file it came from.",
        "Export to another folder or file name, or export again with take_over: true and the window asks the user whether to take that set over for this project.",
    ),
    entry(
        "drawings_target_exists",
        Request,
        "path",
        "A file already exists at the drawing path that this request may not replace (a file named like a sheet that this project's earlier export did not write, or the drawing being edited); the reason names it.",
        "Ask the user: rename or move that file, write to another folder or file name, or, for a PDF, a drawing sheet or an edited drawing, export again with replace: true and the window asks the user whether to replace it.",
    ),
    entry(
        "drawings_target_in_use",
        Io,
        "path",
        "Another program holds the drawing file open (a PDF viewer or a CAD program), so it cannot be replaced; the reason names the file. Nothing was written and the file is as it was.",
        "Ask the user to close the file in that program, then export again.",
    ),
    entry(
        "drawings_unavailable",
        Validation,
        "document",
        "There are no visible exact solids to draw yet.",
        "Show at least one layer and wait until inspect action=status reports the exact evaluation complete, then export again.",
    ),
    entry(
        "drawings_write_failed",
        Io,
        "path",
        "The drawing could not be written.",
        "Choose a writable absolute path (.pdf, .dxf or .dwg for the project drawings, .dxf or .dwg for a drawing sheet or an edited drawing) and export again.",
    ),
    entry(
        "dwg_conversion_failed",
        Io,
        "path",
        "The drawing sheet or the edited drawing did not convert to DWG, or a sheet of the project drawings could not be written as DXF or DWG; the cause names the step of the writer that failed. Nothing was written.",
        "Export it in the other format (.dxf or .dwg), or report the cause.",
    ),
    entry(
        "entity_not_found",
        Validation,
        "entity_id",
        "No entity with that id exists in the current document.",
        "Query the current document for ids and send the request again.",
    ),
    entry(
        "exact_evaluation_incomplete",
        Evaluation,
        "program",
        "Some changed parts were not evaluated exactly before the deadline.",
        "Send the edit again with a larger timeout_ms.",
    ),
    entry(
        "exact_evaluation_rejected",
        Evaluation,
        "program",
        "The exact solids of the edit could not be built; nothing was published.",
        "Give the changed parts valid solids: positive sizes and closed, non-crossing profiles.",
    ),
    entry(
        "exact_reference_rejected",
        Commit,
        "program",
        "The exact evidence of an edited part could not be recorded.",
        "Re-read status and send the edit again.",
    ),
    entry(
        "exact_worker_disconnected",
        Io,
        "exact_worker",
        "The exact geometry worker stopped during the job.",
        "Send the request again; simplify the changed parts if the worker keeps stopping.",
    ),
    entry(
        "exact_worker_unavailable",
        Io,
        "exact_worker",
        "The exact geometry worker could not be started.",
        "Check that the worker executable is installed beside the app, then retry.",
    ),
    entry(
        "export_declined",
        Validation,
        "path",
        "The user declined the export in the Kečup window; nothing was written.",
        "Ask the user whether to export, then export again; do not repeat it unasked.",
    ),
    entry(
        "export_failed",
        Io,
        "path",
        "The files could not be written or checked; caused_by names why (for example an existing file never replaced from outside the window, a full disk, or the model changed while the user was asked).",
        "Fix what caused_by names, or export to another path; nothing was written.",
    ),
    entry(
        "export_refused",
        Validation,
        "export_format",
        "The model holds something this format cannot carry, or nothing it writes; caused_by names the part and what it lacks (for example a blank that is not a rectangle, a piece without a production code, or nothing to machine). Nothing was written.",
        "Change the model as caused_by says (a part whose exact result is still being made exports once it is ready), or export another format; another path does not help.",
    ),
    entry(
        "export_replace_declined",
        Validation,
        "path",
        "The variants were exported with replace, and the user, asked in the window, did not agree to replace the file there; the reason names it. Nothing was written.",
        "Export to another path, or ask the user again before sending it again.",
    ),
    entry(
        "hidden_viewport",
        Validation,
        "capture_mode",
        "The viewport is hidden, minimized or off screen, so it cannot be captured visibly.",
        "Show the window on screen, or request capture_mode offscreen.",
    ),
    entry(
        "image_requires_frame_callback",
        Request,
        "method",
        "Images are captured during the window's paint cycle, not by this call.",
        "Request the image with the image method.",
    ),
    entry(
        "image_timeout",
        Evaluation,
        "image",
        "The window did not paint the requested image in time.",
        "Keep the window open and not minimized, then request the image again.",
    ),
    entry(
        "image_too_detailed",
        Request,
        "view",
        "The view draws more lines and shapes than an image holds.",
        "Ask for style shaded, which the graphics card draws whole, or hide parts with tag_visibility first.",
    ),
    entry(
        "image_unavailable",
        Io,
        "image",
        "The window could not prepare an image capture.",
        "Request the image again; restart the window if it keeps failing.",
    ),
    entry(
        "import_failed",
        Validation,
        "path",
        "The file could not be imported; caused_by names why. Nothing was changed.",
        "Fix what caused_by names (for a DXF without units pass unit), or convert the file to a supported format.",
    ),
    entry(
        "incomplete_image",
        Evaluation,
        "image",
        "The rendered image has pixels the renderer did not cover.",
        "Request the image again after the window finishes painting.",
    ),
    entry(
        "incomplete_workset",
        Validation,
        "workset_handle",
        "The workset does not hold every occurrence its query matched.",
        "Create the workset again with a narrower query.",
    ),
    entry(
        "invalid_cursor",
        Request,
        "cursor",
        "The cursor is not one this host issued.",
        "Send the next_cursor from the previous page unchanged, or drop the cursor.",
    ),
    entry(
        "invalid_image_callback",
        Evaluation,
        "image",
        "The renderer answered with a frame that does not match the request.",
        "Request the image again.",
    ),
    entry(
        "invalid_image_dimensions",
        Request,
        "max_side_px",
        "The requested image size is outside the supported range.",
        "Choose max_side_px inside the range the image method documents.",
    ),
    entry(
        "invalid_image_framing",
        Request,
        "framing",
        "The framing has nothing to frame: the selection is empty or the detail is unknown.",
        "Select occurrences for selection framing, or pass a detail from a topology query for detail_selection.",
    ),
    entry(
        "invalid_image_view",
        Request,
        "view",
        "The image cannot look the way it was asked to.",
        "Pass view or look_from, not both, with capture_mode offscreen.",
    ),
    entry(
        "invalid_job_timeout",
        Request,
        "timeout_ms",
        "The job timeout is zero or above the supported maximum.",
        "Pass a positive timeout_ms inside the documented maximum.",
    ),
    entry(
        "invalid_params",
        Request,
        "params",
        "The request parameters do not match the method's schema.",
        "Fix the parameter named in the reason and send the request again.",
    ),
    entry(
        "invalid_path",
        Request,
        "path",
        "The path is empty or not absolute.",
        "Pass an explicit absolute path.",
    ),
    entry(
        "invalid_program",
        Validation,
        "program",
        "The edit program breaks a rule of one of its operations.",
        "Fix the operation named in the reason; the operations method lists every field.",
    ),
    entry(
        "invalid_push_pull",
        Validation,
        "distance",
        "A Push/Pull distance must be finite and not zero.",
        "Send a non-zero finite distance in millimetres.",
    ),
    entry(
        "invalid_request",
        Request,
        "request",
        "The frame is not a valid bridge request envelope.",
        "Send one JSON envelope with version, id, token, method and params per frame.",
    ),
    entry(
        "invalid_selection",
        Request,
        "selection",
        "The selection lists a zero id or more ids than one request may carry.",
        "List existing root occurrence ids from status or query.",
    ),
    entry(
        "invalid_sheet_format",
        Request,
        "format",
        "The sheet format is not one of auto, A3, A2, A1 or A0.",
        "Pass format as auto, A3, A2, A1 or A0, or omit it to keep the document's format.",
    ),
    entry(
        "job_timeout",
        Evaluation,
        "timeout_ms",
        "The job did not finish before its deadline.",
        "Re-read status to see what was published, then retry with a larger timeout_ms or a smaller change.",
    ),
    entry(
        "job_worker_unavailable",
        Io,
        "window",
        "The window could not start a background job.",
        "Send the request again; restart the window if it keeps failing.",
    ),
    entry(
        "missing_workset_identity",
        Validation,
        "workset_handle",
        "An occurrence of the workset no longer has the identity it was collected with.",
        "Create the workset again from the current document.",
    ),
    entry(
        "not_a_document",
        Validation,
        "path",
        "The file is not a Kečup document; nothing was locked and the active model was not changed.",
        "Pass the path of a .ketchup document; bring drawings and models in with file action=import.",
    ),
    entry(
        "open_rejected",
        Validation,
        "path",
        "The file could not be opened as a Kečup document; the window status names why.",
        "Pass a readable Kečup document, or a file that needs no migration review.",
    ),
    entry(
        "output_too_large",
        Io,
        "query",
        "The answer is larger than one response may be.",
        "Lower the limit or narrow the query, then send it again.",
    ),
    entry(
        "planning_rejected",
        Planning,
        "program",
        "No edit could be planned for the program; nothing was published.",
        "Change the operation named in the reason as its hint says.",
    ),
    entry(
        "plugin_consent_required",
        Validation,
        "executable",
        "The user has not allowed this plugin file with these permissions in the window; nothing ran and nothing was published.",
        "Ask the user to allow the plugin in the window prompt; a changed file or more permissions need a new consent.",
    ),
    entry(
        "plugin_failed",
        Io,
        "executable",
        "The plugin process did not start, crashed, timed out or broke the plugin protocol; nothing was published.",
        "Fix the plugin as the cause says, then run it again.",
    ),
    entry(
        "plugin_manifest_invalid",
        Validation,
        "plugin",
        "The plugin folder has no valid plugin.json, its files cannot all be read, or the inputs do not match the inputs it declares; nothing ran.",
        "Fix plugin.json or the folder as the reason says, or send only the declared inputs with their types.",
    ),
    entry(
        "plugin_refused",
        Validation,
        "capabilities",
        "The plugin asked for something its grant does not allow (a capability, an operation or a budget); nothing was published.",
        "Grant what the cause names, or change the plugin to stay within its grant.",
    ),
    entry(
        "program_length_not_positive",
        Validation,
        "value",
        "The typed length leaves the part's extrusion no length above 0; nothing was published.",
        "Type a longer length, or shorten the part's other Push/Pulls in the program.",
    ),
    entry(
        "program_length_not_written",
        Planning,
        "program line",
        "The push_pull() that sets the part's length is not a line of its own, so it cannot be written again.",
        "Put that push_pull() on a line of its own, or change the length in the program.",
    ),
    entry(
        "program_owned_document",
        Planning,
        "program",
        "A typed edit would detach the Starlark program that owns this document; nothing was published.",
        "Change the parts through program action=apply, or repeat without strict to detach the program.",
    ),
    entry(
        "program_parameter_not_driven",
        Planning,
        "program line",
        "Neither a single param() nor one number of the part's own call sets the value alone, so it cannot be written into the program.",
        "Change the value on the program line named in the target, or make it a param() of the program.",
    ),
    entry(
        "program_parameter_out_of_range",
        Validation,
        "value",
        "The param() that sets the value would have to leave the range the program declares for it.",
        "Type a value within that range, or widen the range of the param() in the program.",
    ),
    entry(
        "program_parameter_shared",
        Planning,
        "program line",
        "The param() that sets the value also changes other parts or values.",
        "Set that parameter to change them all, or change the part on the program line named in the target.",
    ),
    entry(
        "program_parameter_unknown",
        Validation,
        "value",
        "The part has no such value in its program.",
        "Read the part's features and set one of their values.",
    ),
    entry(
        "program_part_call_not_found",
        Planning,
        "part",
        "The line of the program that makes the part was not found.",
        "Make the change in the program source and apply it.",
    ),
    entry(
        "program_part_change_mismatch",
        Verification,
        "program line",
        "The rewritten program did not make the part as the edit asked; nothing was published.",
        "Make the change on the program line named in the target and apply the program.",
    ),
    entry(
        "program_part_computed_name",
        Planning,
        "program line",
        "The part's name comes from an expression, so a rename cannot be written as its name.",
        "Rename the part in the expression on the program line named in the target.",
    ),
    entry(
        "program_part_in_condition",
        Planning,
        "program line",
        "The part is made under an if, so deleting its line alone could leave the if without a body.",
        "Delete the part's line under the if named in the target, or the whole if, in the program.",
    ),
    entry(
        "program_part_in_function",
        Planning,
        "program line",
        "A function of the program makes the part, so a change of this part alone cannot be written there.",
        "Change the function, or the arguments of its call on the program line named in the target.",
    ),
    entry(
        "program_part_in_loop",
        Planning,
        "program line",
        "The part is made in a loop together with other parts.",
        "Change the loop on the program line named in the target, or make the part outside it.",
    ),
    entry(
        "program_part_made_with_others",
        Planning,
        "program line",
        "One call makes the part together with other parts or changes another part, as window() makes a frame and a pane and cuts its wall, so a change of this part alone cannot be written there.",
        "Change the arguments of the call on the program line named in the target, or move the parts it changes together.",
    ),
    entry(
        "program_part_mirror",
        Validation,
        "copy",
        "The mirrored copy needs a name no part has and a plane with a direction.",
        "Choose a new name for the copy and a non-zero plane normal.",
    ),
    entry(
        "program_part_name_elsewhere",
        Planning,
        "program line",
        "Other lines read the old name not as the part's name, so a rename alone would change what the program makes.",
        "Change the lines named in the reason in the program, then rename the part.",
    ),
    entry(
        "program_part_name_taken",
        Validation,
        "name",
        "The program already makes a part with that name, or the name is empty.",
        "Choose a name no part of the program has.",
    ),
    entry(
        "program_part_referenced",
        Planning,
        "program line",
        "Another line of the program still uses the part.",
        "Delete or change the program line named in the target first.",
    ),
    entry(
        "program_part_shared_line",
        Planning,
        "program line",
        "The part is made on a line together with other values.",
        "Put the part's call on a line of its own in the program.",
    ),
    entry(
        "program_rejected",
        Validation,
        "program",
        "The program was rejected; nothing was published.",
        "Fix the line named in the reason and send the whole program again.",
    ),
    entry(
        "program_transform_not_rigid",
        Validation,
        "transform",
        "Only a move or a turn of program parts can be written into the program.",
        "Change the part's size in the program, or detach the program.",
    ),
    entry(
        "program_worker_disconnected",
        Io,
        "program",
        "The program planner stopped before returning a result; nothing was published.",
        "Send the request again; simplify the program if the planner keeps stopping.",
    ),
    entry(
        "proposal_ids_exhausted",
        Planning,
        "proposal_id",
        "No more proposal ids are available on this connection.",
        "Disconnect and attach again.",
    ),
    entry(
        "proposal_not_found",
        Validation,
        "proposal_id",
        "No pending proposal has that id.",
        "Propose again and commit the proposal_id it returns.",
    ),
    entry(
        "queue_unavailable",
        Io,
        "window",
        "The window stopped accepting requests.",
        "Attach again; the window may be closing.",
    ),
    entry(
        "read_only_document",
        Validation,
        "document",
        "A recovered document is open for review and cannot be edited.",
        "Accept or discard the recovered document in the window first.",
    ),
    entry(
        "recovery_rejected",
        Commit,
        "document",
        "The change could not be recorded for crash recovery, so it was not published.",
        "Free disk space or fix the permissions of the recovery folder, then send the change again.",
    ),
    entry(
        "redo_unavailable",
        Validation,
        "document",
        "There is nothing to redo.",
        "Check status before redoing.",
    ),
    entry(
        "request_cancelled",
        Request,
        "request",
        "The request was cancelled or its connection closed before it ran.",
        "Send the request again on an open connection.",
    ),
    entry(
        "response_limit",
        Io,
        "response",
        "The answer does not fit in one response frame. With details.applied=true the request already ran.",
        "With details.applied=true read status instead of sending it again; otherwise narrow the request (smaller limit, fewer targets or a smaller image) and send it again.",
    ),
    entry(
        "response_timeout",
        Io,
        "window",
        "The window did not answer in time: it is still loading or evaluating, or a dialog in the window is waiting for the user. The request was revoked unless it had already started.",
        "The connection stays open: read inspect action=status (it answers once the window is free) before sending the request again.",
    ),
    entry(
        "save_declined",
        Validation,
        "save",
        "The user refused to overwrite the file or to save without the Undo history.",
        "Ask the user, or save as a new path; nothing was written.",
    ),
    entry(
        "save_path_required",
        Validation,
        "save",
        "The window has no file bound to this document.",
        "Save with save_as and an explicit absolute path.",
    ),
    entry(
        "save_rejected",
        Io,
        "save",
        "The document could not be written; the window status names why.",
        "Choose a writable path and save again.",
    ),
    entry(
        "selection_changed",
        Validation,
        "selection",
        "The window selection differs from the asserted selection.",
        "Re-read status and assert the current selection, or omit selection.",
    ),
    entry(
        "selection_hidden",
        Validation,
        "occurrence_ids",
        "An occurrence lies on a hidden layer (tag) or is hidden, so it cannot be selected, nor deleted with the current selection.",
        "Show its layer with view action=tag_visibility first, or leave it out. Selector roots with group_ids deletes a whole group with its hidden parts.",
    ),
    entry(
        "selection_limit",
        Validation,
        "selection",
        "The window selection holds more occurrences than one request may carry.",
        "Select fewer occurrences in the window, or omit selection.",
    ),
    entry(
        "stale_batch_task",
        Validation,
        "job_handle",
        "The document changed since the batch job started.",
        "Cancel the job and start a new one from the current document.",
    ),
    entry(
        "stale_cursor",
        Validation,
        "cursor",
        "The document changed since the cursor was issued.",
        "Send the query again without a cursor.",
    ),
    entry(
        "stale_document",
        Validation,
        "expected",
        "The document changed since that stamp.",
        "Re-read status and send its stamp as expected.",
    ),
    entry(
        "stale_image",
        Validation,
        "expected",
        "The model or view changed while the image was being rendered.",
        "Re-read status and request the image again.",
    ),
    entry(
        "stale_workset",
        Validation,
        "workset_handle",
        "The document changed since the workset was created.",
        "Create the workset again from the current document.",
    ),
    entry(
        "storey_table_contradicts_model",
        Validation,
        "storeys",
        "A row of the table of storeys does not describe the model, so the plans and level marks drawn from it would be wrong: its structure is above its finished floor, its floor is another row's, it lies under the model or not under its top, or the model has no face to stand on (looking up, with no solid lying on it) up to 50 mm under it. The details name the row (from 1), its levels and which. Nothing was written.",
        "Correct or remove that row of storeys, or pass storeys: auto to find the storeys from the model, then export again.",
    ),
    entry(
        "superseded_by_another_client",
        Io,
        "window",
        "Another AI client attached to this window and took it over; this connection ended. The stamp is the document at the takeover; for a request that was running, document_changed says whether the document changed while it ran.",
        "Connect again only if the user wants this client back, then read inspect action=status before changing anything.",
    ),
    entry(
        "system_folder",
        Validation,
        "path",
        "The file would be written into a place of the system's that no user keeps files in: a folder that starts programs at login, the Windows or Program Files folder, or the root of the system drive. Nothing was written; details.place names which.",
        "Write the file into a folder of the user's, such as the document's or Documents; any other folder is written unasked.",
    ),
    entry(
        "title_value_does_not_fit",
        Validation,
        "title_block",
        "A title block value does not fit its cell even in lines of 1.6 mm; it is never cut short, so nothing was written. The details name the field, the lines the cell holds and how many characters of the value they hold.",
        "Shorten that title_block value to the characters that fit, then export again.",
    ),
    entry(
        "unauthorized",
        Request,
        "token",
        "The session token does not belong to this window.",
        "Attach again to receive a token for this window.",
    ),
    entry(
        "undo_unavailable",
        Validation,
        "document",
        "There is nothing to undo.",
        "Check status before undoing.",
    ),
    entry(
        "unknown_operation",
        Request,
        "operation",
        "No operation has that name.",
        "List the operations with the operations method and use one of their names.",
    ),
    entry(
        "unknown_validator",
        Request,
        "validators",
        "A validator id is not known.",
        "Use validator ids from the validators discovery.",
    ),
    entry(
        "unsupported_format",
        Request,
        "path",
        "The file extension or export_format is not one Kečup imports or exports.",
        "Use a format the reason lists.",
    ),
    entry(
        "unsupported_image_protocol",
        Request,
        "image_protocol_version",
        "The image protocol version is not the one this window speaks.",
        "Send the image protocol version reported by status.",
    ),
    entry(
        "unsupported_image_renderer",
        Evaluation,
        "image",
        "The renderer painted the frame more than once, so the capture is ambiguous.",
        "Request the image again.",
    ),
    entry(
        "unsupported_selection_scope",
        Validation,
        "selection",
        "The selection contains nested instances; only root occurrences can be asserted.",
        "Select root occurrences only, or omit selection.",
    ),
    entry(
        "unsupported_version",
        Request,
        "version",
        "The request protocol version is not supported.",
        "Send protocol version 1.",
    ),
    entry(
        "unsupported_workset_scope",
        Validation,
        "workset_handle",
        "Worksets hold root occurrences or instances only.",
        "Create the workset from an occurrences or instances query.",
    ),
    entry(
        "validation_failed",
        Verification,
        "validators",
        "A validator reported issues; with strict the edit was not published.",
        "Fix the issues listed in details and send the edit again.",
    ),
    entry(
        "validation_incomplete",
        Verification,
        "validators",
        "Not every validator could finish; with strict the edit was not published.",
        "Send the edit again with a larger timeout_ms, or without strict.",
    ),
    entry(
        "view_unavailable",
        Validation,
        "view",
        "The view command is not available right now.",
        "Wait until the window shows a document with no dialog open, then retry.",
    ),
    entry(
        "workset_not_found",
        Validation,
        "workset_handle",
        "No workset has that handle.",
        "Use the handle returned by workset_create on this connection.",
    ),
];

/// The catalog entry of `code`, if the host knows it.
#[must_use]
pub fn host_rejection(code: &str) -> Option<&'static HostRejection> {
    HOST_REJECTIONS
        .binary_search_by(|entry| entry.code.cmp(code))
        .ok()
        .map(|index| &HOST_REJECTIONS[index])
}

/// The rejection for `code`. A code missing from the catalog still names
/// itself and tells the client how to recover.
#[must_use]
pub fn rejected(code: &str) -> Rejection {
    host_rejection(code).map_or_else(
        || {
            Rejection::new(code.to_owned(), Request)
                .target("request")
                .fix_hint("Re-read status and send the request again.")
        },
        HostRejection::rejection,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_sorted_unique_and_complete() {
        for pair in HOST_REJECTIONS.windows(2) {
            assert!(
                pair[0].code < pair[1].code,
                "{} / {}",
                pair[0].code,
                pair[1].code
            );
        }
        for entry in HOST_REJECTIONS {
            assert!(
                !entry.target.is_empty() && !entry.reason.is_empty() && !entry.fix_hint.is_empty(),
                "{} lacks a target, reason or fix hint",
                entry.code
            );
            let rejection = rejected(entry.code);
            assert_eq!(rejection.code(), entry.code);
            assert_eq!(rejection.phase(), entry.phase);
        }
    }

    #[test]
    fn an_unknown_code_still_names_a_target_and_a_fix() {
        let rejection = rejected("not_in_catalog");
        assert_eq!(rejection.code(), "not_in_catalog");
        assert!(!rejection.target_name().is_empty());
        assert!(!rejection.fix_hint_text().is_empty());
    }
}
