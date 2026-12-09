app-title = Ketchup
sheet-annotate = Annotate sheet
sheet-angular = Angular
sheet-radius = Radius
sheet-diameter = Diameter
sheet-datum = Datum
sheet-frame = Feature control frame
sheet-place = Place annotation
sheet-hole-callouts = Generate hole callouts
sheet-callouts-removed = Removed callouts whose source holes no longer exist; review the updated sheet.
drawings-export-sheet-svg = Export SVG…
drawings-export-sheet-pdf = Export sheet PDF…
digest-exported-drawing-sheet-svg = Drawing sheet { $name } exported to { $path } as SVG
digest-exported-drawing-sheet-pdf = Drawing sheet { $name } exported to { $path } as PDF
sheet-view = View
sheet-line = Edge
sheet-line-two = Second edge
sheet-circle = Circle
sheet-offset-x = Offset X (paper mm)
sheet-offset-y = Offset Y (paper mm)
sheet-arc = Arc radius (paper mm)
sheet-angle = Leader angle (degrees)
sheet-tolerance = Symmetric tolerance (0 = none)
sheet-label = Datum label
sheet-datums = Datum references (comma separated)
sheet-characteristic = Geometric characteristic
sheet-zone = Diameter tolerance zone
sheet-material = Material condition
sheet-selected = Selected geometry is highlighted; select edges or circles from the current exact view.
live-consent-untitled = Untitled
live-consent-failed = The AI could not connect: { $reason }
ai-previous-unnamed = an AI without a name
ai-connected = Connected AI: { $client }
ai-connected-unnamed = AI connected
ai-connected-after = { $connected } (before: { $previous })
ai-disconnect = Disconnect
connect-ai-title = Connect AI
connect-ai-waiting = No AI is connected.
connect-ai-description = Ketchup has no built-in chat; the AI you use drives it. One AI controls the window at a time; connecting another one disconnects the first.
connect-ai-step-connect = 1. Click Connect next to your AI below.
connect-ai-step-restart = 2. Close the AI, open it again and ask it to work in Ketchup.
connect-ai-step-attached = 3. The AI is connected to this window.
connect-ai-step-done = done
connect-ai-step-not-done = not yet
connect-ai-executable-unknown = The path of the Ketchup program could not be determined (the MCP server is the Ketchup program started with the --mcp argument)
connect-ai-copy = Copy
connect-ai-written = Files the AI wrote ({ $count })
connect-ai-written-none = The AI has written no file yet.
connect-ai-written-folder = folder
connect-ai-written-removed = removed
connect-ai-open-folder = Open folder
connect-ai-claude-code = Claude Code
connect-ai-codex = Codex
connect-ai-json = Other client (JSON configuration)
connect-ai-not-installed = not installed on this computer
connect-ai-not-set-up = installed, Ketchup not set up yet
connect-ai-set-up-here = starts this Ketchup
connect-ai-starts-another = starts another program: { $path }
connect-ai-starts-missing = starts a program that no longer exists, so its tools fail with “connection closed”: { $path }
connect-ai-off = its ketchup entry starts no program: it is turned off or a network server: { $entry }
connect-ai-unreadable = what it starts cannot be told, because its file cannot be read
connect-ai-instances-unlisted = the running instances could not be listed
connect-ai-set-up = Connect
connect-ai-replace = Use this Ketchup
connect-ai-set-up-failed = Set-up failed
connect-ai-mark-window-failed = The AI will ask which window to use, because this one could not be marked
connect-ai-check-again = Check again
connect-ai-checking = Checking the AI clients…
connect-ai-this-window = The AI knows this window as { $name }. With several windows open it connects to the one you last clicked Connect or Use this window in.
connect-ai-use-this-window = Use this window
connect-ai-manual = Another AI: set up by hand
stale-ai-title = An AI client starts a Ketchup that no longer exists
stale-ai-description = These AI clients start a Ketchup program that was moved or deleted, so their Ketchup tools fail. Ketchup can set them up to start this one; nothing else in their settings changes.
stale-ai-later = Not now
stale-ai-fixed = Done. Close { $clients } and open it again, so it starts this Ketchup.
stale-ai-close = Close
live-plugin-consent-title = Allow this plugin to run?
live-plugin-consent-description = The plugin runs as a local program with your user rights and may change the model with the permissions below. A changed file or a further permission asks again.
live-plugin-consent-files = Files:
live-plugin-consent-name = Plugin:
live-plugin-consent-folder = Plugin folder, every file under it:
live-plugin-consent-command = Command line:
live-plugin-consent-principal = Principal:
live-plugin-consent-capabilities = Permissions:
live-plugin-consent-operations = Operations:
viewport-label = 3D viewport
tool-select = Select
tool-create = Create
action-create-box = Create Box
scene-box-count = Boxes: { $count }
model-default-box = Box-{ $number }
model-default-profile = Rectangle
model-default-line = Line-{ $number }
model-line-profile = Line
model-default-circle = Circle-{ $number }
model-circle-profile = Circle
model-default-polygon = Polygon-{ $number }
model-polygon-profile = Polygon
model-default-ellipse = Ellipse-{ $number }
model-ellipse-profile = Ellipse
model-default-spline = Spline-{ $number }
model-spline-curve = Spline
model-default-arc = Arc-{ $number }
model-arc-profile = Arc
model-default-extrusion = Extrusion
model-default-occurrence = { $name } #1
model-copy-occurrence = { $name } #{ $number }
tool-sketch = Rectangle solid
field-sketch-height = Height (mm)
action-rectangle-solid = Draw Rectangle
action-cancel-sketch = Cancel Rectangle
help-sketch-active = Click two opposite corners on the ground plane.
tool-transform = Transform
help-move = Move selected object by millimetres
action-move = Move
action-rotate-90 = Rotate 90°
action-delete = Delete
tool-push-pull = Push/Pull
help-push-pull = Select any face, then drag it or enter its exact extent.
action-push-pull-preview = Change the selected face extent
help-camera = Orbit: middle-drag · Pan: right-drag · Zoom: wheel
selection-none = No face selected
selection-top-face = Top face selected — ready for Push/Pull
selection-other-face = Face selected — choose an unambiguous source operation
selection-face-ready = Face selected — ready to transform or Push/Pull
field-height = Push/Pull distance (mm)
action-preview = Preview
action-confirm = Confirm
action-cancel = Cancel
file-activity-read-estimate = About { $percent } % · about { $seconds } s left (estimated from the file size)
file-activity-read-overdue = Taking longer than estimated · { $seconds } s so far
action-undo = Undo
action-redo = Redo
action-copy = Copy
action-cut = Cut
action-paste = Paste
action-duplicate = Duplicate
help-history = Ctrl+Z: Undo · Ctrl+Y: Redo
status-ready = Ready
status-recovery = Recovery copy — Save As required
error-migrate-document = Migration was not confirmed: { $reason }
digest-migrated-document = Confirmed migration saved as { $path }; source preserved
status-preview = Preview — confirm or cancel
status-program-planning = Planning… the program is being evaluated
status-undo = Last change undone
status-redo = Last change restored
status-box-created = Box created and selected
status-object-moved = Selected occurrence moved
status-object-copied = Shared occurrence copied
status-object-rotated = Selected object rotated 90°
status-object-scaled = Selected object scaled
status-object-deleted = Selected object deleted
status-measure-first-point = Click the first measured point · hold Ctrl over an edge to read its length
status-measure-second-point = Click the second measured point
status-fit-underlay-first-line = Click the first point on a line of the underlay
status-underlay-trim = Click the piece of a drawing line to cut away
status-underlay-extend = Click a drawing line near the end to extend
status-underlay-offset-line = Click the drawing line to offset
status-underlay-text-start = Type the text, then click where its baseline starts
status-underlay-text-height = Click the top of the letters, or type the height and press Enter
status-underlay-offset-side = Click the side, or type the distance and click the side
status-underlay-extrude = Type the height, then click inside a closed area of the drawing
status-underlay-mirror-first = Click the first point of the mirror line
status-underlay-mirror-second = Click the second point of the mirror line; Ctrl keeps the originals
status-fit-underlay-second-line = Click the second point on a line of the same underlay
status-fit-underlay-first-model = Click the model point the first underlay point should land on
status-fit-underlay-second-model = Click the model point the second underlay point should land on
status-sketch-first-point = Click the first rectangle corner
status-sketch-second-point = Click the opposite rectangle corner
status-sketch-created = Rectangle solid created
status-line-start = Click the line start point
status-line-end = Click the line end point or type the exact length
status-line-created = Exact open line created
status-line-closed = Closed line profile created
status-circle-center = Click the circle centre
status-circle-radius = Click a radius point or type the exact radius
status-circle-created = Exact circle profile created
status-polygon-center = Click the polygon centre, or type the number of sides + Enter first
status-polygon-corner = Click a corner or type the exact radius
status-polygon-created = Exact polygon profile created
status-ellipse-center = Click the ellipse centre
status-ellipse-major = Click the end of the first half-axis or type its length
status-ellipse-minor = Click how far the second half-axis reaches or type its length
status-ellipse-created = Exact ellipse profile created
status-spline-start = Click the first point the spline passes through
status-spline-next = Click the next point or type its distance from the last one
status-spline-close = Click the next point; click the first point or press Enter to close the spline, Esc drops it
status-spline-created = Exact closed spline created
status-mirror-face = Click the face whose plane mirrors the selection, or type its offset + Enter
status-hole-face = Type the hole (6, 6 10 or M8 12), then click the face where it goes
status-draft-neutral = Select the faces to draft, type the angle, then click the neutral face
status-arc-start = Click the arc start endpoint
status-arc-end = Click the arc end endpoint
status-arc-bulge = Click the bulge point or type the exact bulge
status-arc-created = Exact arc profile created
status-pocket-created = Pocket created
status-revolve-axis-start = Click the first axis point in the selected profile plane
status-revolve-axis-end = Click a distinct second axis point
status-revolve-angle = Type the exact angle and press Enter
status-revolve-preview = Revolve preview — press Enter to commit or Esc to cancel
status-planar-offset-preview = Planar Offset preview — move the pointer or type the signed distance; click or Enter commits, Esc cancels
status-helix-preview = Helix preview — adjust the parameters and create it, or press Esc to cancel
status-sweep-inputs-selected = Sweep profile and path selected
status-sweep-preview = Sweep preview — Enter commits, Esc cancels
status-loft-inputs-selected = Ordered spline profiles selected
status-loft-preview = Loft preview — Enter commits, Esc cancels
status-general-finish-preview = Exact feature preview — press Enter to commit or Esc to cancel
status-solid-tool-target = Click the target solid
status-solid-tool-tool = Click the tool solid; hold Ctrl to keep it
status-solid-split-tool = Click the splitter solid; it is always preserved
status-solid-tool-preview = Solid Tool preview — press Enter to commit or Esc to cancel
status-exact-pending = Computing exact result…
action-smart-push-pull-height = Change { $feature } height from { $from } mm to { $to } mm
error-push-pull-selection-required = Select a face before using Smart Push/Pull
error-preview-stale = The model changed; start the preview again
error-drawn-shape-curve = A drawn curve cannot be pushed into a program part yet; draw it with lines and arcs
error-drawn-shape-tool-length = Cannot make a tool { $length } long
error-drawn-shape-not-buildable = The drawn shape cannot be cut into part { $part } yet
error-drawn-shape-program-fails = The program does not evaluate: { $reason }
part-authoring-title = PARAMETRIC PART AUTHORING
part-authoring-plate-dimensions = Plate length, width, height (mm)
part-authoring-pocket-dimensions = Pocket width, depth (mm)
part-authoring-fastener-dimensions = Fastener diameter, source height, target height (mm)
part-authoring-preview = Preview current authoring step
part-authoring-confirm = Confirm authoring proposal
part-authoring-cancel = Cancel authoring proposal
part-authoring-preview-summary = Observational preview: { $count ->
        [one] { $count } canonical command
       *[other] { $count } canonical commands
    }; the document is unchanged.
part-authoring-preview-ready = Parametric authoring proposal ready; confirm or cancel
part-authoring-invalid = Authoring request refused; dimensions, source state, or exact support are invalid
part-authoring-complete = Plate, Pocket, reused source and compatible target definitions are authored
part-authoring-plate-name = Capstone plate
part-authoring-plate-body = Plate body
part-authoring-plate-sketch = Constrained plate rectangle
part-authoring-plate-pad = Plate Pad
part-authoring-face-workplane = Plate top face
part-authoring-pocket-sketch = Constrained pocket rectangle
part-authoring-pocket = Plate Pocket
part-authoring-shared-fastener = Shared fastener
part-authoring-target-fastener = Compatible target fastener
part-authoring-fastener-body = { $name } body
part-authoring-fastener-sketch = Constrained fastener circle
part-authoring-fastener-pad = Fastener Pad
part-authoring-fastener-a = Fastener A
part-authoring-fastener-b = Fastener B
part-authoring-plate-committed = Plate Workplane, constrained Sketch and Pad committed as one Undo step
part-authoring-pocket-support-committed = Face Workplane and constrained Sketch committed as one Undo step
part-authoring-pocket-committed = Pocket committed as one Undo step
part-authoring-fasteners-committed = Reused source occurrences and compatible target definition committed as one Undo step
assembly-title = ASSEMBLY
assembly-definition = Existing definition
assembly-default-occurrence-name = { $definition } #{ $number }
assembly-occurrence-name = Occurrence name
assembly-preview-insert = Preview occurrence insertion
assembly-preview-selection-drawing = Preview drawing from selection
assembly-selection-drawing-part-name = { $name } drawing
assembly-selection-drawing-name = Selection drawing ({ $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    })
assembly-preview-capstone = Preview bounded capstone assembly
assembly-preview-capstone-drawing = Preview Front/Top/Right capstone drawing
assembly-capstone-drawing-name = Capstone assembly
assembly-occurrences = Occurrences and remaining DOF
assembly-occurrence-row = { $name } · occurrence { $id } · DOF { $dof }
assembly-dof-pending = pending solve
assembly-preview-ground = Preview grounding { $name }
assembly-preview-unground = Preview ungrounding { $name }
assembly-use-endpoint-a = Use { $name } as target (endpoint A)
assembly-use-endpoint-b = Use { $name } as moving source (endpoint B)
assembly-kinematics-title = Joints and motion studies from two selected occurrences
assembly-joint-kind = Joint type
assembly-joint-kind-prismatic = Prismatic
assembly-joint-kind-helical = Helical / screw
assembly-joint-position = Joint position (mm or degrees)
assembly-joint-lead = Helical lead (mm/revolution)
assembly-preview-joint = Preview create or update joint from selection
assembly-drag-title = Interactive mechanism drag by stable joint ID
assembly-drag-joint = Driven joint ID
assembly-drag-joint-unavailable = No movable joint
assembly-drag-position = Drag target position (mm or degrees)
assembly-drag-clamp = Clamp direct target to joint limits
assembly-drag-check-collisions = Check swept collisions during drag
assembly-drag-allow-contact = Allow detected contact
assembly-preview-drag = Preview mechanism drag
assembly-drag-result = Joint { $id } · requested { $requested } · applied { $applied } · { $limited }
assembly-drag-limited = clamped to limits
assembly-drag-not-limited = within limits
assembly-drag-clearance-minimum = Minimum clearance { $clearance } mm between occurrences { $first } and { $second } at progress { $progress }
assembly-drag-clearance-safe = Swept path is collision-free
assembly-drag-clearance-unresolved = Rotational clearance between occurrences { $first } and { $second } is unresolved from progress { $start } to { $end }; confirmation blocked
assembly-drag-clearance-contact = First contact between occurrences { $first } and { $second } at progress { $progress } · { $policy }
assembly-drag-contact-blocked = confirmation blocked
assembly-drag-contact-allowed = contact explicitly allowed
assembly-error-drag-collision-unavailable = Swept collision checking requires at least two visible bodies with valid geometry
assembly-coupling-title = Motion coupling between two joint IDs
assembly-coupling-kind = Motion coupling type
assembly-coupling-kind-gear = Gear pair
assembly-coupling-kind-belt = Belt
assembly-coupling-kind-chain = Chain
assembly-coupling-kind-rack = Rack and pinion
assembly-coupling-kind-screw = Lead screw
assembly-coupling-input-joint = Input joint ID
assembly-coupling-output-joint = Output joint ID
assembly-coupling-joint-unavailable = No compatible joint
assembly-coupling-input-reference = Input reference position
assembly-coupling-output-reference = Output reference position
assembly-coupling-input-teeth = Input gear teeth
assembly-coupling-output-teeth = Output gear teeth
assembly-coupling-input-diameter = Input pulley pitch diameter (mm)
assembly-coupling-output-diameter = Output pulley pitch diameter (mm)
assembly-coupling-input-sprocket-teeth = Input sprocket teeth
assembly-coupling-output-sprocket-teeth = Output sprocket teeth
assembly-coupling-pinion-diameter = Pinion pitch diameter (mm)
assembly-coupling-lead = Lead (mm/revolution)
assembly-coupling-internal-mesh = Internal gear mesh
assembly-coupling-crossed-belt = Crossed belt
assembly-coupling-opposite-direction = Opposite rack direction
assembly-coupling-left-handed = Left-handed screw
assembly-preview-coupling = Preview create or update motion coupling
assembly-coupling-row = Motion coupling { $id } · { $kind }
assembly-edit-coupling = Edit motion coupling { $id }
assembly-motion-name = Motion study name
assembly-motion-position = Motion study target position (mm)
assembly-preview-motion-study = Preview create or update motion study
assembly-mate-kind = Mate type
assembly-mate-coincident = Coincident planar
assembly-mate-concentric = Concentric axial
assembly-mate-distance = Distance
assembly-mate-angle = Angle
assembly-distance-value = Distance or offset (mm)
assembly-angle-value = Angle (degrees)
assembly-reversed = Reverse orientation
assembly-reference-a = Target face or reference A
assembly-reference-b = Moving source face or reference B
assembly-reference-unavailable = No current compatible stable reference
assembly-placement-semantics = One-time placement moves source B onto target A using these exact faces, orientation, reverse and offset. It creates neither a persistent mate nor a Boolean union.
assembly-preview-placement = Preview one-time placement
assembly-preview-create-mate = Preview persistent mate creation
assembly-preview-update-mate = Preview mate update
assembly-mate-row = Mate { $id }
assembly-edit-mate = Edit mate { $id }
assembly-remove-mate = Preview removing mate { $id }
assembly-preview-solve = Preview rigid solve
assembly-solve-under = under-constrained
assembly-solve-fully = fully constrained
assembly-solve-over = over-constrained
assembly-solve-failed = failed
assembly-solve-summary = Solve: { $status } · remaining DOF { $dof } · current source { $current }
assembly-kinematic-under = under-constrained
assembly-kinematic-fully = fully constrained
assembly-kinematic-summary = Kinematics: { $status } · remaining DOF { $dof }
assembly-kinematic-joint-diagnostic = Joint { $id } · remaining DOF { $dof } · drivers { $drivers }
assembly-kinematic-redundant-drivers = Redundant motion drivers on joints { $ids }
assembly-preview-observational = Preview: { $action }. The canonical model is unchanged until confirmation.
assembly-confirm-preview = Confirm assembly proposal
assembly-cancel-preview = Cancel assembly proposal
assembly-action-insert = insert occurrence
assembly-action-selection-drawing = create a drawing from the current selection
assembly-action-capstone = compose bounded capstone assembly
assembly-action-capstone-drawing = create Front/Top/Right capstone drawing
assembly-action-ground = ground occurrence
assembly-action-unground = unground occurrence
assembly-action-create-mate = create persistent mate
assembly-action-edit-mate = edit mate
assembly-action-place = place the moving part once by exact faces
assembly-action-remove-mate = remove mate
assembly-action-create-joint = create joint
assembly-action-edit-joint = edit joint
assembly-action-create-coupling = create motion coupling
assembly-action-edit-coupling = edit motion coupling
assembly-action-drag-joint = drag mechanism by joint
assembly-action-create-motion-study = create motion study
assembly-action-edit-motion-study = edit motion study
assembly-action-solve = publish rigid solve
assembly-error = Assembly request refused: { $reason }
assembly-error-definition = Select an existing definition
assembly-error-name = Enter a non-empty occurrence name
assembly-error-drawing-selection = Select one part occurrence or a rigid set of assembly occurrences
assembly-error-endpoints = Select two different existing occurrences
assembly-error-references = Both endpoints require current compatible stable references
assembly-error-value = The mate value is outside its supported bounded range
assembly-error-place-grounded = The moving source is grounded; unground it before one-time placement
assembly-error-place-constrained = The moving source already has a persistent mate; edit or remove that mate instead of bypassing it
assembly-error-place-editing-mate = Finish editing the persistent mate before starting one-time placement
assembly-error-place-no-change = The selected faces, orientation and offset already match the current placement
assembly-error-joint-selection = Select exactly two existing occurrences for a joint or motion study
assembly-error-joint-position = Enter a finite joint position within the selected joint limits
assembly-error-joint-lead = Enter a finite positive helical lead in mm/revolution
assembly-error-coupling-joints = Select two different compatible joint IDs for this coupling type
assembly-error-coupling-parameter = Enter finite positive coupling dimensions or non-zero bounded tooth counts
assembly-error-motion-joint = Create a joint for the selected occurrences first
assembly-error-motion-position = Enter a finite motion target within the selected joint limits
assembly-error-motion-name = Enter a non-empty motion study name
assembly-error-drag-joint = Select an existing movable joint ID
assembly-error-drag-position = Enter a finite drag target position
assembly-error-drag-missing-joint = Drag joint { $id } no longer exists
assembly-error-drag-fixed-joint = Joint { $id } is fixed and cannot be dragged
assembly-error-drag-unreachable = Drag target for joint { $id } is outside its valid range
assembly-error-drag-no-change = Drag target equals the current mechanism position
assembly-error-kinematic-conflict-joint = Motion drivers conflict on joint { $id }
assembly-error-kinematic-conflict-coupling = Motion coupling { $id } conflicts with another driver or coupling
assembly-error-kinematic-limit-joint = Motion coupling drives joint { $id } outside its limits
assembly-error-solve-refused = Conflicting, over-constrained, or failed solve cannot be published
assembly-preview-ready = Assembly proposal ready: { $action }
assembly-solve-current = Rigid solve is current; no transform publication is needed
assembly-committed = Assembly proposal committed as one Undo step: { $action }
assembly-cancelled = Assembly proposal cancelled; canonical model unchanged
body-title = BODIES
body-definition = Part definition
body-list = Bodies in this definition
body-row = { $name } · body { $id } · { $state } · { $visibility }
body-state-active = active
body-state-inactive = inactive
body-state-consumed = consumed by feature { $feature }
body-select = Select body { $name }
body-preview-activate = Preview activating { $name }
body-preview-hide = Preview hiding { $name }
body-preview-show = Preview showing { $name }
body-create-title = New body with existing Pad/Extrusion
body-name = New body name
body-feature-name = New feature name
body-source-feature = Existing Pad/Extrusion operation
body-default-name = Body { $number }
body-default-feature-name = Body extrusion
body-preview-create = Preview body and feature creation
body-combine-title = Boolean combine existing bodies
body-target = Target body
body-tool = Tool body
body-none = No compatible body
body-operation = Boolean operation
body-boolean-cut = Cut
body-boolean-union = Union
body-boolean-intersect = Intersect
body-consume-tool = Consume tool body
body-preview-combine = Preview Boolean combine
body-preview-observational = Preview: { $action }. The canonical model is unchanged until confirmation.
body-confirm-preview = Confirm body proposal
body-cancel-preview = Cancel body proposal
body-action-create = create { $name } with an existing operation
body-action-activate = activate { $name }
body-action-hide = hide { $name }
body-action-show = show { $name }
body-action-combine = { $operation } selected bodies
body-default-result-name = { $operation } { $number }
body-error = Body request refused: { $reason }
body-error-source = Select a current Pad or Extrusion from this definition
body-error-name = Body and feature names must not be empty
body-error-operands = Select two distinct current bodies
body-error-terminal = Both bodies require distinct terminal Pad/Extrusion features with resolved references
body-preview-ready = Body proposal ready: { $action }
body-committed = Body proposal committed as one Undo step: { $action }
body-cancelled = Body proposal cancelled; canonical model unchanged
body-selected = Selected body { $id }; canonical model unchanged
feature-history-title = FEATURE HISTORY
revision-history-title = REVISION CATALOG
revision-history-checkpoint-name = Checkpoint name
revision-history-create-checkpoint = Create checkpoint
revision-history-checkpoint-created = Named checkpoint created: Save now to keep it with the file. Save keeps only the current model, so after another edit it lasts for this session only, and { $limit } newer edits drop it from Undo
revision-history-entry = Revision { $revision } · { $origin } · checkpoint { $checkpoint } { $current }
revision-history-current = · current
revision-history-origin-initial = initial document
revision-history-origin-manual = user
revision-history-origin-assistant = Assistant
revision-history-origin-human = human
revision-history-origin-plugin = plugin
revision-history-origin-rollback = rollback to revision { $revision }
revision-history-compare = Compare revisions
revision-history-no-changes = no structural changes
revision-history-diff = Structural diff: { $changes }
revision-history-rollback-target = Revision to restore
revision-history-rollback = Restore as new revision
revision-history-rolled-back = Restored revision { $revision } as one new Undo step
revision-history-error = Revision history request refused: { $reason }
feature-history-definition = Part definition
feature-history-bodies = Bodies
feature-history-select-body = { $name } · body { $id } · { $status }
feature-history-body-active = active
feature-history-body-visible = visible
feature-history-body-hidden = hidden
feature-history-body-consumed = consumed
feature-history-features = Ordered features
feature-history-select-feature = { $name } · feature { $id } · { $status }
feature-history-state-active = active
feature-history-state-suppressed = rollback-suppressed
feature-history-provenance = Feature { $feature } · order { $index } · depends on [{ $dependencies }] · used by [{ $dependents }] · input bodies [{ $inputs }] · output body { $output }
feature-history-subshape-provenance = Subshape { $role } · source { $source } · lineage { $lineage }
feature-history-parameter = Exact parameter
feature-history-parameter-offset = Workplane offset
feature-history-parameter-extent = Extent
feature-history-parameter-depth = Depth
feature-history-parameter-constraint = Sketch constraint { $id }
feature-history-sketch-entity = Sketch entity
feature-history-sketch-entity-label = Entity { $id }
feature-history-sketch-projected-read-only = Projected construction geometry is read-only
feature-history-sketch-constraint = Sketch constraint
feature-history-sketch-constraint-label = Constraint { $id }
feature-history-preview-add-horizontal-constraint = Preview add horizontal constraint
feature-history-preview-replace-constraint = Preview replace with horizontal/vertical constraint
feature-history-preview-delete-constraint = Preview delete constraint
feature-history-sketch-diagnostic-under = Sketch is under-constrained: { $dof ->
        [one] { $dof } DOF remains
       *[other] { $dof } DOF remain
    } on entities { $entities }
feature-history-sketch-diagnostic-fully = Sketch is fully constrained
feature-history-sketch-diagnostic-conflicting = Sketch has conflicting constraints { $constraints } on entities { $entities }
feature-history-exact-value = Exact value
feature-history-move-profile-value = Move hole/slot by DX, DY (mm)
feature-history-no-parameter = This feature has no supported exact parameter
feature-history-preview-edit = Preview exact edit
feature-history-preview-move-profile = Preview moving hole/slot
feature-history-thread = Thread and its depth, such as M8 12
feature-history-change-thread = Change thread
feature-history-remove-thread = Remove thread
feature-history-preview-suppress = Preview suppress from selected feature
feature-history-preview-resume = Preview resume suppressed suffix
feature-history-preview = Observational preview: { $action } · affected features [{ $affected }] · suppressed features [{ $suppressed }]. Canonical history is unchanged.
feature-history-change-scope = Occurrence change
feature-history-change-scope-shared = Shared — update every reused occurrence
feature-history-change-scope-make-unique = Make Unique — fork only the selected occurrence
feature-history-change-scope-replace-component = Replace Component — repoint only the selected occurrence
feature-history-change-scope-select-occurrence = Select exactly one visible occurrence for Make Unique or Replace Component.
feature-history-replacement-target = Compatible target definition
feature-history-preview-replace-component = Preview component replacement
feature-history-preview-make-construction = Preview construction geometry
feature-history-preview-make-geometry = Preview profile geometry
feature-history-fork-impact-title = MAKE UNIQUE IMPACT
feature-history-fork-impact-identity = Selected occurrence { $occurrence }: source definition { $source } → fork definition { $fork }
feature-history-fork-impact-siblings = Unaffected sibling occurrences: { $items }
feature-history-fork-impact-diagnostics = Diagnostics: current revision { $revision }, source definition { $source }, deterministic fork definition { $fork }; canonical history remains unchanged until confirm.
feature-history-replacement-impact-title = REPLACE COMPONENT IMPACT
feature-history-replacement-impact-identity = Selected occurrence { $occurrence }: source definition { $source } → target definition { $target }
feature-history-replacement-impact-bodies = Compatible body map (source→target): { $items }
feature-history-replacement-impact-features = Compatible feature map (source→target): { $items }
feature-history-replacement-impact-subshapes = Compatible subshape map (role: source→target producer): { $items }
feature-history-replacement-impact-siblings = Unaffected source/target siblings: { $items }
feature-history-replacement-impact-jobs = Current target exact jobs (definition:body:feature): { $items }
feature-history-replacement-impact-diagnostics = Diagnostics: current revision { $revision }, candidate digest { $candidate }; canonical history and derived outputs remain unchanged until confirm.
feature-history-shared-impact-title = SHARED CHANGE IMPACT
feature-history-shared-impact-occurrence = occurrence { $id } ({ $visibility })
feature-history-shared-impact-visible = visible
feature-history-shared-impact-hidden = hidden
feature-history-shared-impact-occurrences = Affected occurrences: { $items }
feature-history-shared-impact-bodies = Affected bodies: { $items }
feature-history-shared-impact-mates = Rigid-mate references: { $items }
feature-history-shared-impact-views = Drawing views: { $items }
feature-history-shared-impact-view-front = Front
feature-history-shared-impact-view-top = Top
feature-history-shared-impact-view-right = Right
feature-history-shared-impact-view-isometric = Isometric
feature-history-shared-impact-view-auxiliary = Auxiliary
feature-history-shared-impact-view-section = Section
feature-history-shared-impact-view-detail = Detail
feature-history-shared-impact-jobs = Exact recompute jobs (body:feature): { $items }
feature-history-shared-impact-exports = Export eligibility: { $items }
feature-history-shared-impact-export-step = STEP
feature-history-shared-impact-export-stl = STL
feature-history-shared-impact-export-pending = pending exact recompute
feature-history-shared-impact-export-current = current exact
feature-history-shared-impact-export-none = no visible occurrence product
feature-history-shared-impact-diagnostics = Diagnostics: current revision { $revision }, reused definition { $definition }, reviewed atomic change; canonical history remains unchanged until confirm.
feature-history-confirm = Confirm history proposal
feature-history-cancel = Cancel history proposal
feature-history-action-edit = exact parameter edit
feature-history-action-move-profile = hole/slot reposition
feature-history-action-suppress = suffix suppression
feature-history-action-resume = suffix resume
feature-history-action-replace-component = compatible component replacement
feature-history-action-make-construction = convert to construction geometry
feature-history-action-make-geometry = convert to profile geometry
feature-history-action-add-constraint = add horizontal sketch constraint
feature-history-action-replace-constraint = replace sketch constraint
feature-history-action-delete-constraint = delete sketch constraint
feature-history-preview-ready = Feature-history proposal ready: { $action }
feature-history-exact-running = Computing the exact bodies of the change...
feature-history-exact-timed-out = The exact bodies of the change took too long; nothing was changed.
feature-history-exact-failed = Computing the exact bodies of the change failed; nothing was changed.
feature-history-committed = Feature-history proposal committed as one Undo step: { $action }
feature-history-cancelled = Feature-history proposal cancelled; canonical model unchanged
feature-history-selected-body = Selected history body { $id }; canonical model unchanged
feature-history-selected-feature = Selected history feature { $id }; canonical model unchanged
feature-history-error = Feature-history request refused: { $reason }
feature-history-error-no-sketch-entity = Select a valid editable sketch entity
feature-history-error-no-sketch-constraint = Select a valid editable sketch constraint
feature-history-error-line-constraint = Horizontal and vertical direct editing requires a line entity
feature-history-error-no-parameter = Select a supported exact parameter
feature-history-error-invalid-value = Enter a finite supported exact value
feature-history-error-invalid-move = Enter two finite non-zero offsets as DX, DY
feature-history-error-no-body = Select a current body
feature-history-error-select-occurrence = Select exactly one visible occurrence before Make Unique or Replace Component
feature-history-error-no-replacement-target = Select one compatible target definition
feature-history-unavailable = Feature history is unavailable for this definition
selection-error-nested-instance-paths = Nested instance selection ({ $paths }) is preserved but this operation only accepts root occurrences; select the component root or enter a supported component-edit workflow.
selection-error-mixed-instance-paths = Mixed root and nested instance selection ({ $paths }) is ambiguous for this root-occurrence operation; select only root occurrences or use a supported component-edit workflow.

brand-mark = K
document-untitled = Untitled.ketchup
document-title-clean = { $name }
document-title-dirty = { $name } *
unit-mm = mm
theme-light = Light
theme-graphite = Graphite
theme-paper = Paper
theme-blueprint = Blueprint
theme-ketchup = Ketchup
status-unsaved = Unsaved changes
view-previous = Previous view
view-home = Home view
view-iso = Iso
view-top = Top
view-bottom = Bottom
view-front = Front
view-back = Back
view-right = Right
view-left = Left
view-zoom-fit = Zoom fit
view-zoom-selection = Zoom selection
view-center-selection = Center selection
view-zoom-window = Zoom window
view-zoom-in = Zoom in
view-zoom-out = Zoom out
view-grid = Grid
view-axes = Axes
view-white-background = White background
view-background-brightness = Background lighter / darker
view-shadows = Shadows
view-fog = Fog
view-hidden-objects = Hidden objects
view-xray = X-Ray
occurrence-color-title = Object color
occurrence-color-mixed = Mixed colors
occurrence-color-apply = Apply color
occurrence-color-reset = Reset color
program-source-title = Starlark
program-source-part-missing = The program does not create “{ $part }”; it was added manually.
program-source-error = The program cannot be evaluated: { $error }
program-source-lines = { $part } — lines { $lines }
program-source-select-hint = Click a part to highlight the lines that create it.
program-source-current = Shown source = current model
program-source-revision = rev { $revision }
program-source-copy = Copy the program
program-source-parts = { $count } parts
dock-tab-layers = Layers
dock-fold = Hide side panel
dock-unfold = Show side panel
dock-side-panel = Side panel
dock-tab-program = Program
dock-tab-checks = Checks
dock-tab-views = Views
dock-tab-ai = AI
dock-tab-checks-issues = Issues: { $count }
dock-tab-ai-connected = An AI is connected
dock-tab-ai-not-connected = No AI connected
dock-program-none = This model has no program. Window ▸ Manual CAD panels shows how it is built.
selection-source-hint = Show these lines in the program
selection-size-w = W
selection-size-d = D
selection-size-h = H
selection-measures-title = Selection
selection-measures-parts = Selected parts: { $count }
selection-measures-size = Size X × Y × Z: { $size } mm
selection-measures-own-size = Own size (turned part): { $size } mm
selection-measures-world-box = Bounding box X × Y × Z: { $size } mm
selection-measures-position = Lowest corner: X { $x }, Y { $y }, Z { $z } mm
selection-measures-volume = Volume: { $litres } dm³ ({ $cubic } m³)
selection-measures-volume-pending = Volume: being computed…
selection-measures-volume-refused = Volume: not measured, the placement of occurrence { $occurrence } scales or shears the part; placements may only move and rotate
selection-mass = Mass: { $kg } kg
selection-mass-partial = Mass (incomplete, { $counted } of { $total } parts): { $kg } kg
selection-mass-pending = Mass: being computed…
selection-mass-unknown = Mass: cannot be determined
selection-mass-centre = Centre of mass: X { $x }, Y { $y }, Z { $z } mm
selection-mass-inertia = Principal moments of inertia: { $moments } kg·m²
selection-mass-missing = Without mass: { $name } – { $reason }
selection-mass-more-missing = …and { $count ->
        [one] { $count } more part
       *[other] { $count } more parts
    } without mass
view-shaded = Shaded
view-wireframe = Wireframe
view-monochrome = Monochrome
view-hidden-line = Hidden line
view-edges = Edges
view-profiles = Profiles
view-halos = Halos
view-depth-cue = Depth cue
view-fade-distant-edges = Fade distant edges
view-high-contrast-edges = High contrast edges
view-selection-halo = Selection halo
view-endpoints = Endpoints
view-midpoints = Midpoints
view-extensions = Extensions
view-jitter = Jitter
view-dashes = Dashes
view-color-by-axis = Color by axis
view-draft-analysis = Draft Analysis
view-modeled-threads = Modelled threads
hint-modeled-threads = Cut threads as helical geometry instead of drawing them on the plain cylinder. Slower; a thread's own choice still wins.
view-projection = Switch projection
view-projection-perspective = Perspective
view-projection-parallel = Parallel
menu-file = File
menu-edit = Edit
menu-view = View
menu-draw = Draw
menu-tools = Tools
menu-model = Model
menu-window = Window
menu-language = Language
menu-help = Help
menu-plugins = Plugins
plugins-open-folder = Open plugins folder
plugins-refresh = Refresh list
plugins-reading = Reading the plugin folders…
plugins-none = No plugins in { $folder }
plugins-unavailable = { $name } (unavailable)
plugins-running = Running { $name }…
plugins-run = Run
plugins-cancel = Cancel
plugins-close = Close
plugins-published = The plugin changed the model in one Undo step.
plugins-unchanged = The plugin finished without changing the model.
command-search = Command search
command-search-placeholder = Search commands…
command-search-empty = No matching command
command-unavailable-nothing-to-undo = Not available now: there is nothing to undo.
command-unavailable-nothing-to-redo = Not available now: there is nothing to redo.
command-unavailable-nothing-to-paste = Not available now: copy something first.
command-unavailable-no-previous-view = Not available now: the view has not changed yet.
command-unavailable-zoom-limit = Not available now: the zoom is at its limit.
command-unavailable-nothing-hidden = Not available now: nothing is hidden.
command-unavailable-already-shaded = Not available now: the view is already shaded.
command-unavailable-nothing-unused = Not available now: nothing is unused.
command-unavailable-two-solids = Not available now: select two solids first.
command-unavailable-selection = Not available now: select what the command works on first.
command-unavailable-open-group = Not available inside an opened group: leave it with Esc first.
menu-command = { $label }    { $shortcut }
file-new = New model
file-open = Open…
file-save = Save
file-save-as = Save As…
file-open-recent = Open Recent
file-recent-empty = No recent files
file-recent-clear = Clear List
file-recent-missing-name = { $path } (not found)
digest-recent-missing = { $path } no longer exists; it was removed from Open Recent.
file-recent-unavailable-name = { $path } (not available)
digest-recent-unavailable = { $path } cannot be reached now: its folder does not answer, as when a server or disk is offline. It stays in Open Recent.
digest-recent-checking = Checking whether { $path } can be reached; it opens when its folder answers.
digest-recent-not-remembered = The list of recent files could not be saved: { $error }
menu-file-import = Import
menu-file-export = Export
menu-file-viewer = Viewer
menu-file-manufacturing = Manufacturing
menu-tools-analysis = Analysis
file-short-stl = STL mesh…
file-short-dxf-2d = DXF/DWG 2D drawing…
file-short-dxf-underlay = DXF/DWG as underlay…
file-short-dxf-revision = Revision of the underlay (DXF/DWG)…
file-short-step = STEP…
file-short-iges = IGES…
file-short-sketchup = SketchUp scene…
file-short-glb = GLB (Blender)…
file-short-3mf = 3MF print package…
file-short-dae = DAE (SketchUp)…
file-short-presentation-image = Presentation image (PNG)…
file-short-dxf-profiles = 2D profiles (DXF)…
file-short-viewer-export = Export package…
file-short-viewer-comments = Open comments…
file-short-general-fabrication = BOM and drawings…
file-short-cut-list = Weldment cut list…
file-short-sheet-metal = Sheet-metal flat pattern…
file-short-homag-mpr = HOMAG MPR…
file-short-cam = CAM program…
file-short-btlx = Hundegger BTLx…
file-short-btlx-options = Groove strategy
file-short-workshop-package = Send to workshop (ZIP)…
file-short-shaper-origin = Shaper Origin (SVG in ZIP)…
file-short-static-fea = Linear-static FEA…
file-short-local-pdm = PDM releases…
file-filter-ketchup = Ketchup model
file-filter-step = STEP exact model
file-filter-stl = STL mesh
file-filter-3mf = 3MF print package
file-filter-glb = Blender glTF 2.0 binary
file-filter-glb-skp = Blender glTF 2.0 binary or SketchUp model
file-filter-dae = COLLADA 1.4.1 for SketchUp
file-filter-general-bom = General fabrication BOM
file-filter-cut-list-xlsx = Cut list workbook
file-filter-cam-gcode = Reviewed ISO metric CAM program
file-filter-homag-mpr = HOMAG woodWOP MPR program
file-filter-homag-mpr-zip = HOMAG woodWOP MPR programs, one per piece (ZIP)
file-filter-btlx = Hundegger BTLx 2.3.1
file-filter-workshop-package = Workshop package (ZIP)
file-filter-shaper-origin = Shaper Origin SVG package (ZIP)
file-import-stl = Import STL mesh…
dialog-import-stl-title = Import STL mesh
dialog-import-stl-source = Source: { $path }
dialog-import-stl-units = Declare the length unit used by this unitless STL file. Geometry will not be repaired.
dialog-import-stl-confirm = Import
dialog-import-stl-cancel = Cancel
unit-millimetre = Millimetres
unit-centimetre = Centimetres
unit-metre = Metres
unit-inch = Inches
unit-foot = Feet
unit-decimetre = Decimetres
unit-kilometre = Kilometres
unit-yard = Yards
unit-mile = Miles
digest-imported-stl = Imported canonical STL mesh from { $path }
error-import-stl = STL import from { $path } was refused: { $reason }
file-filter-dxf = DXF 2D drawing subset
file-filter-dxf-dwg = DXF or DWG 2D drawing
file-import-dxf = Import DXF/DWG 2D subset…
file-import-underlay = Import DXF/DWG or image as underlay…
file-import-underlay-revision = Compare a revision of the underlay (DXF/DWG)…
file-filter-underlay = DXF or DWG drawing, PNG or JPEG image (orthophoto)
dialog-import-dxf-title = Review bounded DXF import
dialog-import-dxf-source = Source: { $path }
dialog-import-dxf-dwg = Read from a DWG file (version { $version }) through its DXF conversion.
dialog-import-dxf-dwg-skipped = The DWG reader could not decode { $count ->
        [one] { $count } { $record } record; it is left out of the import.
       *[other] { $count } { $record } records; they are left out of the import.
    }
dialog-import-dxf-summary = Canonical profiles: { $profiles } · source layers: { $layers }
dialog-import-dxf-origin = WCS XY coordinates are preserved; INSBASE is reported as metadata and is never silently applied.
dialog-import-dxf-layers = Layers: { $layers }
dialog-import-dxf-units = This DXF has no authoritative units. Declare its source length unit.
dialog-import-dxf-file-units = File-declared units: { $unit }
dialog-import-dxf-losses = Complete supported-subset and loss report
dialog-import-dxf-diagnostic-info = Information
dialog-import-dxf-diagnostic-warning = Warning/loss
dialog-import-dxf-subset-warning = Only bounded LINE, ARC, and LWPOLYLINE-bulge geometry will be imported. This is not full DXF fidelity or round-trip support.
dialog-import-dxf-confirm = Import supported subset
dialog-import-dxf-cancel = Cancel
digest-imported-dxf = Imported canonical DXF 2D subset from { $path }
error-import-dxf = DXF import from { $path } was refused: { $reason }
digest-imported-underlay = Imported { $path } as an underlay: { $layers } layers, { $lines } lines, { $texts } texts
error-import-image = Image underlay import from { $path } was refused: { $reason }
digest-imported-raster-underlay = Imported { $path } as an image underlay: { $width } × { $height } pixels of { $pixel } mm, { $placed }
digest-raster-world-file = laid out by its world file { $world }
digest-raster-no-world-file = without a world file, so one pixel is one unit from the origin; place it with Fit underlay to model
digest-imported-underlay-not-beside = It lies { $km } km from underlay { $first } in the same coordinates, too far for the model to hold both where they are drawn, so it is placed at its own middle; place it with Fit underlay to model if needed.
underlay-revision-changed = Changed
underlay-revision-added = Added
underlay-revision-removed = Removed
underlay-revision-name = { $underlay } · changes in { $revision }
digest-underlay-revision = Compared with the underlay entity by entity: { $changed } changed, { $added } added, { $removed } removed, { $unchanged } alike. The changes lie on it as an underlay of their own, changed in orange, added in green, removed in red.
digest-underlay-revision-same = Compared with the underlay entity by entity: nothing changed, { $unchanged } alike.
digest-underlay-revision-select = Select the underlay the drawing is a revision of, then compare.
digest-underlay-revision-refused = The revision was not compared: { $reason }
error-underlay-lines = The lines of underlay { $name } cannot be shown: { $reason }
dialog-underlay-unit-title = Underlay units
dialog-underlay-unit-text = { $path } declares no length unit. Choose the unit it is drawn in:
dialog-underlay-unit-confirm = Import underlay
dialog-underlay-code-page-title = Underlay code page
dialog-underlay-code-page-text = { $path } names code page { $named }, but its texts may have been written in another; they were read in { $read } and read so:
dialog-underlay-code-page-choose = Code page
dialog-underlay-code-page-read-again = Read again in this code page
dialog-underlay-code-page-keep = Keep as read
file-import-step = Import exact STEP B-Rep…
dialog-import-step-title = Review exact STEP import
dialog-import-step-source = Source: { $path }
dialog-import-step-summary = Exact solids: { $solids } · volume: { $volume } mm³
dialog-import-step-preserved = The exact B-Rep and original source bytes are preserved; source parametric feature history is not reconstructed.
dialog-import-step-root-warning = Supported assembly hierarchy, repeated instances, and rigid placements are preserved canonically.
dialog-import-step-metadata-warning = Source names and colors are preserved when available; generated or unavailable metadata is reported in the import receipt.
dialog-import-step-repaired = Repaired and imported as exact geometry, each with what was wrong and what was done:
dialog-import-step-refused = Not imported, each with the reason (the rest of the file imports):
dialog-import-step-confirm = Import exact B-Rep
dialog-import-step-cancel = Cancel
digest-imported-step = Imported exact STEP B-Rep from { $path }
digest-imported-left-out = { $imported }; left out of the file: { $parts } parts and { $solids } solids, missing from { $placements } placements (the import review named why)
error-import-step = STEP import from { $path } was refused: { $reason }
file-filter-iges = IGES exact B-Rep
file-import-iges = Import exact IGES B-Rep…
dialog-import-iges-title = Review exact IGES import
dialog-import-iges-source = Source: { $path }
dialog-import-iges-summary = Exact solids: { $solids } · volume: { $volume } mm³
dialog-import-iges-preserved = Independent exact B-Rep roots, available names and colors, world placement, and original source bytes are preserved; source parametric feature history is not reconstructed.
dialog-import-iges-loss-warning = IGES cannot preserve assembly hierarchy, shared definitions, or local transforms; occurrences become independent canonical roots with world placement baked into exact geometry.
dialog-import-iges-repaired = Repaired and imported as exact geometry, each with what was wrong and what was done:
dialog-import-iges-refused = Not imported, each with the reason (the rest of the file imports):
dialog-import-iges-confirm = Import exact B-Rep
dialog-import-iges-cancel = Cancel
digest-imported-iges = Imported exact IGES B-Rep from { $path }
error-import-iges = IGES import from { $path } was refused: { $reason }
file-filter-sketchup-scene = Ketchup SketchUp scene bridge
file-import-sketchup-scene = Import SketchUp scene bridge…
dialog-import-sketchup-scene-title = Review SketchUp scene bridge import
dialog-import-sketchup-scene-source = Source: { $path }
dialog-import-sketchup-scene-summary = Shared definitions: { $definitions } · placed instances: { $instances } · triangles: { $triangles }
dialog-import-sketchup-scene-preserved = Component sharing, shared-definition and solid-instance names, composed placement transforms, instance visibility, and SketchUp's internal inch scale are preserved.
dialog-import-sketchup-scene-losses = Bridge and loss report
dialog-import-sketchup-scene-diagnostic-info = Information
dialog-import-sketchup-scene-diagnostic-warning = Warning/loss
dialog-import-sketchup-scene-warning = This imports an open .kscene bridge package, not a native .skp file. Nested container hierarchy is flattened and names of containers without solid geometry are omitted. Hidden face geometry is omitted; materials, textures/UVs, tags, scenes, styles, and plugin attributes are not canonicalized.
dialog-import-sketchup-scene-confirm = Import SketchUp scene
dialog-import-sketchup-scene-cancel = Cancel
digest-imported-sketchup-scene = Imported canonical SketchUp scene bridge from { $path }
error-import-sketchup-scene = SketchUp scene bridge import from { $path } was refused: { $reason }
file-import-blender-glb = Import from Blender (GLB) or SketchUp (SKP)…
dialog-import-glb-title = Review Blender GLB mesh import
dialog-import-glb-source = Source: { $path }
dialog-import-glb-summary = Mesh primitives: { $meshes } · hierarchy nodes: { $nodes } · placed instances: { $instances } · triangles: { $triangles }
dialog-import-glb-preserved = Metre scale, Y-up orientation, names, hierarchy, transforms, shared mesh instances, and opaque base colors are converted to canonical Ketchup mesh bodies.
dialog-import-glb-losses = Supported-subset and loss report
dialog-import-glb-diagnostic-info = Information
dialog-import-glb-diagnostic-warning = Warning/loss
dialog-import-glb-warning = Imported objects remain meshes. Exact CAD features, constraints, analytic topology, textures, animation, and manufacturing exports are not reconstructed; exact and manufacturing operations stay blocked until an explicit verified conversion.
dialog-import-glb-confirm = Import Blender mesh scene
dialog-import-glb-cancel = Cancel
digest-imported-glb = Imported canonical Blender GLB mesh scene from { $path }
error-import-glb = Blender GLB import from { $path } was refused: { $reason }
model-convert-mesh-exact = Convert selected mesh to exact…
dialog-mesh-conversion-title = Review verified exact conversion
dialog-mesh-conversion-progress = { $stage } ({ $completed }/{ $total })
dialog-mesh-conversion-stage-recognizing = Recognizing bounded mesh geometry…
dialog-mesh-conversion-stage-evaluating = Evaluating exact geometry…
dialog-mesh-conversion-stage-verifying = Verifying mesh-to-exact agreement…
dialog-mesh-conversion-kind = Recognized shape: { $kind }
dialog-mesh-conversion-kind-box = Box
dialog-mesh-conversion-kind-cylinder = Cylinder
dialog-mesh-conversion-kind-extrusion = Linear extrusion
dialog-mesh-conversion-tolerance = Recognition tolerance: { $tolerance } mm
dialog-mesh-conversion-recognition = Maximum recognition residual: { $recognition } mm
dialog-mesh-conversion-exact = Verified mesh-to-exact distance: { $source_to_exact } mm · exact-to-mesh distance: { $exact_to_source } mm
dialog-mesh-conversion-warning = Confirm replaces the source mesh definition with editable exact features for every shared instance in one Undo step.
dialog-mesh-conversion-confirm = Confirm exact conversion
dialog-mesh-conversion-cancel = Cancel
digest-mesh-conversion-verified = Exact worker verified the selected mesh; review is ready for explicit confirmation
digest-mesh-conversion-committed = Converted the selected mesh to verified editable exact features
error-mesh-conversion = Mesh-to-exact conversion was refused: { $reason }
file-export-dxf = Export 2D profiles (DXF)…
file-export-exact = Export exact (STEP)…
file-export-iges = Export exact (IGES)…
file-export-mesh = Export mesh (STL)…
file-export-print-3mf = Export print package (3MF)…
file-export-blender-glb = Export to Blender (GLB)…
file-export-sketchup-dae = Export to SketchUp (DAE)…
file-export-presentation-image = Save a presentation image (PNG)…
file-export-viewer = Export for Viewer (.ketchup-view)…
file-open-viewer-comments = Open Viewer Comments…
file-filter-viewer-comments = Viewer comments or commented Viewer package
viewer-received-comments-title = Customer comments
viewer-received-comment-anonymous = Customer
viewer-received-comment-changed = Model changed since export
viewer-received-comment-missing = { $count ->
        [one] { $count } commented part
       *[other] { $count } commented parts
    } no longer in the model
digest-viewer-comments-opened = Comments opened: { $added } new, { $updated } updated, { $unchanged } already listed
digest-viewer-comments-opened-changed = Comments opened: { $added } new, { $updated } updated, { $unchanged } already listed. The model changed since that export; check marked parts.
digest-viewer-comments-failed = Comments not opened: { $reason }
file-filter-viewer = Ketchup Viewer package
dialog-export-viewer-title = Confirm Viewer export
dialog-export-viewer-risk = export the shared components, including their hidden geometry, and the saved scenes ticked for Viewer (the opening scene first). Hidden components remain accessible in the package; untick "Share this component in Viewer" to leave one out. CAD editability, program history and dimensions without 3D anchors are omitted; see the companion loss report.
viewer-notes-title = Viewer notes and sharing
viewer-note-definition = Note for every { $name }
viewer-note-occurrence = Note for this occurrence only
viewer-component-share = Share this component in Viewer
viewer-notes-unreadable = The stored Viewer notes cannot be read; they are kept unchanged.
viewer-scene-share = Viewer
viewer-scene-share-named = Share { $name } in Viewer
viewer-scene-start = Start
viewer-scene-start-named = Open Viewer at { $name }
viewer-scene-dimensions = Dimensions
viewer-scene-dimensions-named = Show Viewer dimensions in { $name }
viewer-fit-perspective = Viewer fits the model in perspective
viewer-dimensions-title = Viewer dimensions
viewer-dimension-add = Add measured dimension ({ $value })
viewer-dimension-measure-hint = Measure two points with the Measure tool to add a dimension.
viewer-dimension-remove = Remove
viewer-dimension-remove-named = Remove dimension { $value }
dialog-export-viewer-overwrite-title = Confirm Viewer export overwrite
digest-exported-viewer = Exported Viewer package and loss report to { $path }
error-export-viewer = Viewer export to { $path } was blocked: { $reason }
file-export-general-fabrication = Export general BOM and drawings…
file-export-weldment-cut-list = Export weldment cut list and drawing…
file-export-sheet-metal-manufacturing = Export sheet-metal flat pattern and bend table…
file-export-homag-mpr = Export HOMAG woodWOP drilling program (MPR)…
file-review-cam-export = Review and export CAM program…
cam-review-title = CAM simulation and export review
cam-review-plan = CAM plan
cam-review-no-plan = No current CAM plan is available.
cam-review-not-previewed = Run exact simulation before export.
cam-review-running = Planning and simulating the program on the exact worker; Cancel stops it.
cam-review-stale = The model changed while the CAM program was simulated; preview it again.
cam-review-preview = Preview exact simulation
cam-review-confirm-export = Confirm offline export
cam-review-removed = Removed stock
cam-review-gouge = Gouge
cam-review-dialect = Controller
cam-review-operation = Operation
cam-operation-facing = Face the stock top
cam-operation-contour-outside = Contour outside the selected face
cam-operation-contour-inside = Contour inside the selected face
cam-operation-pocket = Pocket down to the selected floor
cam-operation-drill = Drill the selected hole
cam-review-face = Selected face { $face } of the part
cam-review-face-required = Select one face of the plan's part in the view.
dialog-export-cam-title = Confirm CAM program manufacturing export
dialog-export-cam-risk = release the exactly simulated CAM program for { $dialect }: removes { $removed } mm³ of stock, gouges { $gouge } mm³; check the tool, the work offset and the feeds on the machine before running it
dialog-export-cam-threads = ; the program cuts no thread, tap or turn these on their own: { $threads }
digest-exported-cam-nc = Exported the simulated CAM program to { $path }
error-export-cam-nc = CAM program export to { $path } was blocked: { $reason }
cam-review-ready = CAM simulation is safe and ready for review.
cam-review-exported = Reviewed CAM program exported without replacing an existing file.
file-review-static-fea = Review linear-static FEA…
fea-review-title = Linear-static FEA setup and review
fea-review-select-one = Select exactly one root occurrence for FEA.
fea-review-one-body = The selected occurrence must have exactly one terminal exact solid body.
fea-review-case = Case ID
fea-review-young = Young's modulus (MPa)
fea-review-poisson = Poisson ratio
fea-review-yield = Yield strength (MPa)
fea-review-fixed-face = Fixed exact face ordinals (separated by ;)
fea-review-loaded-face = Loaded exact face ordinal
fea-review-traction-x = Local X traction (N/mm²)
fea-review-traction-y = Local Y traction (N/mm²)
fea-review-traction-z = Local Z traction (N/mm²)
fea-review-coarse = Coarse mesh deflection (mm/rad)
fea-review-fine = Fine mesh deflection (mm/rad)
fea-review-limits = Linear elasticity of one isotropic material and small deformation only; no contact, plasticity, buckling, dynamics or self-weight (only the given loads act). Stress at a sharp fixed edge or corner grows with every finer mesh and need not converge; read it a little away from the edge.
fea-review-run-confirmed = Run confirmed exact FEA review
fea-review-converged = Converged
fea-review-within-limits = Within declared limits of an isotropic material
fea-review-isotropic = The material is isotropic and its von Mises stress is compared with one yield strength. That fits steel or aluminium, not timber or wood panels, whose strength differs along and across the grain: check timber members with timber_design in a program.
fea-review-ready = Exact FEA solve and refinement review completed without changing the document.
fea-review-stale = The model changed while the FEA review ran or since, so its numbers no longer describe it and were dropped. Run the review again.
fea-review-running = Meshing and solving on the exact worker; Cancel stops it.
file-short-steady-thermal = Steady heat conduction…
file-review-steady-thermal = Review steady heat conduction…
thermal-review-title = Steady heat conduction setup and review
thermal-review-hot-faces = Hot exact face ordinals (separated by ;)
thermal-review-hot-temperature = Hot face temperature (°C)
thermal-review-cold-faces = Cold exact face ordinals (separated by ;)
thermal-review-cold-temperature = Cold face temperature (°C)
thermal-review-flux-faces = Heated exact face ordinals (separated by ;, may be empty)
thermal-review-flux = Heat flux into the heated faces (W/m²)
thermal-review-convection-faces = Convection-cooled exact face ordinals (separated by ;, may be empty)
thermal-review-film = Film coefficient (W/(m²·K))
thermal-review-ambient = Ambient temperature (°C)
thermal-review-limits = Steady conduction in one material whose conductivity does not change with temperature; no radiation, contact resistance, heating over time or thermal stress. The conductivity is the part's material's (ketchup.material.v1) in the library rules.
thermal-review-material = Material
thermal-review-run-confirmed = Run confirmed exact thermal review
thermal-review-ready = Exact heat-conduction solve and refinement review completed without changing the document.
file-review-local-pdm = Review local PDM releases…
pdm-review-title = Local immutable PDM release review
pdm-repository = Repository
pdm-parent-release = Parent release ID (empty for root)
pdm-release-id = Release ID to open / compare from
pdm-compare-release = Release ID to compare to
pdm-audit-actor = Audit actor
pdm-audit-note = Audit note
pdm-dependencies = External dependencies
pdm-dependencies-help = One per line: logical/path=source/path. Assistant cannot confirm or write releases.
pdm-catalog-refresh = Verify catalog
pdm-catalog-count = Verified releases: { $count }
pdm-catalog-ready = Local PDM catalog verified without changing the document.
pdm-open-release = Verify release
pdm-open-verified = Immutable release and all objects verified.
pdm-compare-releases = Compare releases
pdm-comparison = Conflict review
pdm-comparison-ready = PDM lineage and dependency comparison completed without changing the document.
pdm-confirm-create = Confirm immutable release creation
pdm-release-created = Immutable local PDM release created without changing the document or Undo history.
file-export-hundegger-btlx = Export manufacturing (Hundegger BTLx)…
file-export-workshop-package = Send to workshop: parts list, drawings, BTLx, woodWOP and CNC DXF in one ZIP…
file-export-shaper-origin = Shaper Origin: one SVG per face of each made part, with cut types and depths, in one ZIP…
file-export-btlx-portable-contour = Portable contour only
file-export-btlx-saw-then-mill = Edge saw cuts, then mill interior
file-export-btlx-intermediate-saw-cuts = Intermediate saw cuts
file-export-btlx-largest-drill = Largest drill, mm (0: mill every round outline; declared drillings stay drilled)
dialog-export-dxf-title = Confirm lossy DXF/DWG profile export
dialog-export-dxf-risk = export planar profile geometry, layers and program annotations as DXF, or as AutoCAD 2018 DWG to a .dwg path, while omitting constraints, body topology, materials, colors, and Undo history
dialog-export-lossy-title = Confirm lossy STL export
dialog-export-lossy-risk = export a tessellated STL that cannot preserve exact editability or topology
dialog-export-blender-title = Confirm Blender GLB export
dialog-export-blender-risk = export a tessellated Blender scene that preserves instances and appearance but not exact CAD editability or topology
dialog-export-sketchup-title = Confirm lossy SketchUp DAE export
dialog-export-sketchup-risk = export tessellated COLLADA meshes for SketchUp that cannot preserve exact editability or topology
dialog-export-sketchup-overwrite-title = Confirm SketchUp DAE export overwrite
dialog-export-overwrite-title = Confirm STEP export overwrite
dialog-export-overwrite-risk = overwrite an existing export or companion report
dialog-export-iges-title = Confirm lossy IGES export
dialog-export-iges-risk = export independent exact B-Rep roots with occurrence names, colors, and baked world placement while omitting assembly hierarchy, shared definitions, local transforms, constraints, features, and Undo history
dialog-export-iges-overwrite-title = Confirm IGES export overwrite
dialog-export-general-fabrication-title = Confirm general fabrication BOM and drawing export
dialog-export-general-fabrication-risk = release a BOM and BOM-bound drawings for purchasing and manufacturing from the current validated exact revision
dialog-export-btlx-title = Confirm Hundegger BTLx manufacturing export
dialog-export-btlx-risk = release manufacturing instructions whose BTLx operation order may be changed by the concrete importer or machine
dialog-export-workshop-package-title = Confirm the workshop package
dialog-export-shaper-origin-title = Confirm the Shaper Origin files
dialog-export-workshop-package-risk = release every shop file of the model in one ZIP; not_made.txt names each output that could not be made and why, losses.csv each thread, hole of a bought part or milled round hole a made file loses, and SHA256SUMS lets the workshop check what it got
dialog-export-shaper-origin-risk = release an SVG for each face of every made part that Shaper Origin cuts, at 1:1 in millimetres with the cut type and depth of each shape; shaper_report.txt in the ZIP names each part or cut Origin does not make and why. Cut a test piece first
dialog-export-homag-mpr-title = Confirm HOMAG woodWOP MPR manufacturing export
dialog-export-homag-mpr-risk = release a woodWOP 4.0 drilling program for one rectangular workpiece; only validated axis-aligned blind circular drilling is supported
digest-exported-general-fabrication = Exported the current general BOM and BOM-bound drawings to { $path }
error-export-general-fabrication = General fabrication export to { $path } was blocked: { $reason }
digest-exported-btlx = Exported current manufacturing model and support report to { $path }
error-export-btlx = Hundegger BTLx export to { $path } was blocked: { $reason }
digest-exported-workshop-package = Exported the workshop package to { $path }; not_made.txt in it lists what could not be made
digest-exported-shaper-origin = Exported the Shaper Origin SVGs to { $path }; shaper_report.txt in it lists what Origin does not cut
error-export-workshop-package = Workshop package export to { $path } was blocked: { $reason }
error-export-shaper-origin = Shaper Origin export to { $path } was blocked: { $reason }
digest-exported-homag-mpr = Exported the current HOMAG woodWOP drilling program to { $path }
error-export-homag-mpr = HOMAG woodWOP MPR export to { $path } was blocked: { $reason }
digest-exported-dxf = Exported current 2D profiles and their loss report to { $path }
digest-exported-lost = Exported { $path }. It drills the made parts only; drill these holes into the bought parts before assembly: { $lost }
digest-exported-dxf-omitted = Exported current 2D profiles to { $path } without the parts that do not lie parallel to XY: { $parts }. The drawing export projects them onto a sheet.
digest-exported-step = Exported current exact model to { $path }
digest-exported-iges = Exported current exact IGES model and loss report to { $path }
digest-exported-stl = Exported current mesh model to { $path }
digest-exported-3mf = Exported current 3MF print package to { $path }
digest-exported-glb = Exported current Blender GLB scene to { $path }
digest-exported-presentation = Saved the presentation image to { $path }
digest-exported-presentation-plain = Saved the presentation image to { $path }. Some faces show their part's colour instead of their picture: { $pictures }
digest-exported-dae = Exported current COLLADA scene for SketchUp to { $path }
error-export-dxf = DXF profile export to { $path } was blocked: { $reason }
error-export-step = STEP export to { $path } was blocked: { $reason }
error-export-iges = IGES export to { $path } was blocked: { $reason }
error-export-stl = STL export to { $path } was blocked: { $reason }
error-export-3mf = 3MF export to { $path } was blocked: { $reason }
error-export-glb = Blender GLB export to { $path } was blocked: { $reason }
error-export-presentation = The presentation image { $path } was not saved: { $reason }
error-export-dae = COLLADA export to { $path } was blocked: { $reason }
model-group = Group
model-ungroup = Explode
model-make-component = Make component
model-make-unique = Make unique
model-replace-component = Replace component…
model-select-all-instances = Select all instances
model-assign-tag = Assign tag…
dialog-assign-tag-title = Assign tag
dialog-assign-tag-tag = Tag
dialog-assign-tag-untagged = Untagged
dialog-assign-tag-confirm = Assign
dialog-assign-tag-cancel = Cancel
digest-assigned-tag = Assigned “{ $tag }” to { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
dialog-replace-component-title = Replace component
dialog-replace-component-definition = Replacement definition
dialog-replace-component-confirm = Replace
dialog-replace-component-cancel = Cancel
digest-replaced-component = Replaced component with { $name }
model-align-occurrences = Align occurrences…
dialog-align-occurrences-title = Align occurrences
dialog-align-occurrences-semantics = The primary occurrence moves; the other selected occurrence is the reference.
dialog-align-occurrences-axis = Axis
dialog-align-occurrences-axis-x = X axis
dialog-align-occurrences-axis-y = Y axis
dialog-align-occurrences-axis-z = Z axis
dialog-align-occurrences-mode = Alignment
dialog-align-occurrences-minimum = Minimum
dialog-align-occurrences-center = Center
dialog-align-occurrences-maximum = Maximum
dialog-align-occurrences-preview = Preview
dialog-align-occurrences-confirm = Align
dialog-align-occurrences-cancel = Cancel
model-distribute-occurrences = Distribute occurrences…
dialog-distribute-occurrences-title = Distribute occurrences
dialog-distribute-occurrences-centers-semantics = The first and last occurrence centers stay fixed; centers between them are spaced evenly.
dialog-distribute-occurrences-gaps-semantics = The first and last occurrence bounds stay fixed; bounds between them receive equal gaps.
dialog-distribute-occurrences-mode = Distribution
dialog-distribute-occurrences-centers = Equal centers
dialog-distribute-occurrences-equal-gaps = Equal gaps
dialog-distribute-occurrences-axis = Axis
dialog-distribute-occurrences-axis-x = X axis
dialog-distribute-occurrences-axis-y = Y axis
dialog-distribute-occurrences-axis-z = Z axis
dialog-distribute-occurrences-preview = Preview
dialog-distribute-occurrences-confirm = Distribute
dialog-distribute-occurrences-cancel = Cancel
model-linear-pattern = Linear pattern…
dialog-linear-pattern-title = Linear pattern
dialog-linear-pattern-axis = Axis
dialog-linear-pattern-axis-x = X axis
dialog-linear-pattern-axis-y = Y axis
dialog-linear-pattern-axis-z = Z axis
dialog-linear-pattern-spacing = Spacing (mm)
dialog-linear-pattern-count = Total occurrences
dialog-linear-pattern-preview = Preview
dialog-linear-pattern-confirm = Create pattern
dialog-linear-pattern-cancel = Cancel
model-rectangular-pattern = Rectangular pattern…
dialog-rectangular-pattern-title = Rectangular pattern
dialog-rectangular-pattern-primary-axis = Primary axis
dialog-rectangular-pattern-secondary-axis = Secondary axis
dialog-rectangular-pattern-axis-x = X axis
dialog-rectangular-pattern-axis-y = Y axis
dialog-rectangular-pattern-axis-z = Z axis
dialog-rectangular-pattern-primary-spacing = Primary spacing (mm)
dialog-rectangular-pattern-primary-count = Primary occurrences
dialog-rectangular-pattern-secondary-spacing = Secondary spacing (mm)
dialog-rectangular-pattern-secondary-count = Secondary occurrences
dialog-rectangular-pattern-preview = Preview
dialog-rectangular-pattern-confirm = Create pattern
dialog-rectangular-pattern-cancel = Cancel
model-circular-pattern = Circular pattern…
dialog-circular-pattern-title = Circular pattern
dialog-circular-pattern-axis = Axis
dialog-circular-pattern-axis-x = X axis
dialog-circular-pattern-axis-y = Y axis
dialog-circular-pattern-axis-z = Z axis
dialog-circular-pattern-centre-x = World center X (mm)
dialog-circular-pattern-centre-y = World center Y (mm)
dialog-circular-pattern-centre-z = World center Z (mm)
dialog-circular-pattern-angle = Angle step (degrees)
dialog-circular-pattern-count = Total occurrences
dialog-circular-pattern-preview = Preview
dialog-circular-pattern-confirm = Create pattern
dialog-circular-pattern-cancel = Cancel
dialog-pattern-copy-limit = At most { $limit } new copies
dialog-pattern-copy-limit-exceeded = { $copies } new copies exceed the limit of { $limit }
model-ground-occurrence = Ground occurrence
model-unground-occurrence = Unground occurrence
model-rename-occurrence = Rename occurrence…
dialog-rename-occurrence-title = Rename occurrence
dialog-rename-occurrence-name = Occurrence name
dialog-rename-occurrence-confirm = Rename
dialog-rename-occurrence-cancel = Cancel
digest-renamed-occurrence = Renamed occurrence to { $name }
model-rename-definition = Rename definition…
dialog-rename-definition-title = Rename definition
dialog-rename-definition-name = Definition name
dialog-rename-definition-confirm = Rename
dialog-rename-definition-cancel = Cancel
digest-renamed-definition = Renamed definition to { $name }
digest-grounded-occurrence = Grounded occurrence
digest-ungrounded-occurrence = Ungrounded occurrence
feature-pocket = Pocket
feature-revolve = Revolve
model-revolve-feature = Revolve
feature-planar-offset = Planar Offset
model-planar-offset-feature = Planar Offset
feature-helix = Helix
model-helix-definition = Helix { $number }
feature-sweep = Sweep
model-sweep-path = Sweep path
model-sweep-feature = Sweep
feature-loft = Loft
model-loft-definition = Loft { $number }
model-spline-profile = Spline profile { $number }
model-loft-feature = Loft
feature-shell = Shell
feature-fillet = Fillet
feature-chamfer = Chamfer
model-shell-feature = Shell
model-hole-feature = Hole
model-draft-feature = Draft
model-pad-feature = Pad
model-face-offset-feature = Face Offset
model-rectangle-workplane = Rectangle workplane
model-scale-feature = Scale
model-fillet-feature = Fillet
model-chamfer-feature = Chamfer
solid-tool-subtract = Solid Tools — Subtract
solid-tool-trim = Solid Tools — Trim (keep cutter)
solid-tool-union = Solid Tools — Union
solid-tool-intersect = Solid Tools — Intersect
solid-tool-split = Solid Tools — Split
solid-tool-result-definition = { $operation } result
solid-tool-result-feature = { $operation }
solid-tool-keep-enabled = tool kept
solid-tool-keep-disabled = tool consumed
pocket-properties-title = POCKET PROPERTIES
pocket-properties-depth = Depth
pocket-properties-apply = Apply depth
parameters-title = PARAMETERS
parameters-node = Driven expression
parameters-expression = Parameter expression
parameters-expression-hint = Example: $301 * 2
parameters-expression-help = Reference evaluator nodes as $ID. Apply validates and recomputes all transitive dependents in one undoable change.
parameters-result = Current result: { $value } mm
parameters-apply = Apply and recompute

validators-pending = Validating real bodies…
validators-stale = The document changed. Previous validation was discarded; run again for the current model.
validators-run-unavailable = Validation could not finish. No collision result was confirmed; try again.
validators-no-confirmed-findings = No confirmed findings in the evaluated portion; unchecked geometry remains unknown.
validators-title = VALIDATORS
validators-run = Run selected validators
validators-not-run = No validator has been run on this document yet.
validators-summary = Result: { $state } — { $count ->
        [one] { $count } finding
       *[other] { $count } findings
    } (revision { $revision })
validators-incomplete = The evidence is incomplete — unknown or unavailable checks are not confirmed collisions and do not prove the model is collision-free.
validators-not-evaluated = { $validator }: not evaluated ({ $reason })
validators-no-findings = No findings.
validators-finding = { $validator } — { $severity } { $code }: { $parts }
validators-state-passed = passed
validators-state-failed = failed
validators-state-not_evaluated = not evaluated
validators-state-unavailable = unavailable
validator-group_connectivity-name = Group contacts
validator-group_connectivity-what = Reports separated group members and physical joints beyond their allowed gap, independently of grounding and kinematic constraints.
validator-collision-name = Collisions
validator-collision-what = Screens visible parts by bounds, then checks candidate pairs against real bodies, including holes and cuts.
validator-assembly_retention-name = Assembly retention
validator-assembly_retention-what = Reports declared rigid parts that are not held in one assembly by verified physical pins or fixed joints.
validator-gravity_support-name = Gravity support
validator-gravity_support-what = Reports parts that rest neither on the ground nor on something that does.
validator-beam_deflection-name = Beam deflection
validator-beam_deflection-what = Computes the sag of load-bearing plates under the design load, with stiffness from each part's material, and compares it to the limit.
validator-tipping-name = Tipping
validator-tipping-what = Checks whether a case is unstable and would tip forward.
validator-anchoring-name = Anchoring
validator-anchoring-what = Flags tall free-standing bodies that must be anchored to the wall.
validator-hardware_manufacturing-name = Hardware and manufacturability
validator-hardware_manufacturing-what = Checks holes, cup bores, linear hardware pairs and panel thicknesses against manufacturing limits.
validator-room_placement-name = Room placement
validator-room_placement-what = Verifies that each occupant stays inside its declared room.
validator-passage_clearance-name = Passage clearance
validator-passage_clearance-what = Measures the width and headroom of passage zones.
validator-clearance_occupancy-name = Clearance volumes
validator-clearance_occupancy-what = Finds parts that intrude into a declared clearance volume, such as a door swing.
validator-static_load-name = Static load
validator-static_load-what = Traces the load path from loaded parts down to their supports.
model-purge-unused = Purge unused definitions
model-default-group = Group { $number }
model-component-name = Component { $number }
model-unique-name = { $name } unique
dock-outliner = GROUPS AND COMPONENTS
dock-tags = LAYERS
dock-spaces = SPACES AND CLEARANCE VOLUMES
spaces-space-row = Space { $id }: { $name }    { $dimensions } mm
spaces-clearance-row = Clearance volume { $id } ({ $severity }): { $name }    { $dimensions } mm
spaces-severity-required = required
spaces-severity-advisory = advisory
spaces-rejected = Not changed: { $reason }
spaces-create-from-selection = Space from selection
spaces-create-clearance-in-front = Clearance in front of part
spaces-new-space = New space
spaces-new-clearance = In front of part
spaces-field-purpose = Purpose
spaces-field-reason = Reason
spaces-field-position = Position { $axis } (mm)
spaces-field-size = Size { $axis } (mm)
spaces-field-required = Required
spaces-apply = Apply
dock-measured-dimensions = MODEL DIMENSIONS
measured-dimension-row = { $name }:    { $value }
measured-dimension-lost = reference lost
measured-dimension-ambiguous = ambiguous reference
measured-dimension-create = Dimension { $parameter } ({ $value } mm)
measured-dimension-new-name = { $part } { $parameter }
measured-dimension-field-name = Name
measured-dimension-field-decimals = Decimal places
measured-dimension-apply = Apply
dock-joints = DECLARED JOINTS
joints-row = Joint { $id }: { $a } ↔ { $b }, overlap { $dimensions } mm
joints-rule-participant = rule { $node }
joints-create = Join the selected parts where they overlap
dock-params = PROGRAM PARAMETERS
params-field = Value of { $name }
params-range = { $min } to { $max }
params-at-least = at least { $min }
params-at-most = at most { $max }
params-set = { $name } set to { $value }.
params-refused = { $name } unchanged: { $reason }
params-not-whole = it takes whole numbers only
params-out-of-range = it takes values in { $range } only
dock-variants = VARIANTS
variants-row = { $name }: { $values }
variants-use = Use { $name }
variants-delete = Delete { $name }
variants-name = Variant name
variants-save = Save the current values as a variant
variants-export = Export all variants (cut list and material takeoff)…
variants-pending = Computing…
variants-saved = Variant { $name } saved.
variants-used = Variant { $name } in use.
variants-deleted = Variant { $name } deleted.
variants-exported = Variants written: { $count }, cut list { $name }, material takeoff beside it.
dock-dimensions = DIMENSIONS
dock-manual-cad = Manual CAD panels (feature history, bodies, assembly)
dimensions-help = Classify each selected object independently in multiple dimensions.
dimensions-name = New dimension
dimensions-name-hint = Example: Building side
dimensions-first-category = First category
dimensions-category-hint = Example: Exterior
dimensions-create = Create dimension
dimensions-empty = Create a dimension and its first category to begin.
dimensions-active = Active dimension
dimensions-new-category = New category
dimensions-add-category = Add
dimensions-category-row = { $category } ({ $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    })
dimensions-assign-selection = Assign selection
dimensions-clear-selection = Clear selection in this dimension
dimensions-unassigned = Unassigned
digest-created-dimension = Created dimension “{ $dimension }” with category “{ $category }”
digest-added-dimension-category = Added “{ $category }” to dimension “{ $dimension }”
digest-assigned-dimension-category = Set “{ $dimension }” to “{ $category }” for { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
help-shortcuts = Keyboard shortcuts
help-about = About Ketchup
window-material-takeoff = Material takeoff
takeoff-no-program = The material takeoff needs a document made by a program.
takeoff-summary = { $counted } visible parts counted, { $excluded } on hidden layers left out; { $exact } with exact solid volume.
takeoff-outside-program = { $count ->
        [one] { $count } visible part was not made by the program (drawn or imported) and is not counted.
       *[other] { $count } visible parts were not made by the program (drawn or imported) and are not counted.
    }
takeoff-export-csv = Export CSV…
takeoff-export-cut-list-csv = Cut list CSV…
takeoff-export-cut-list-xlsx = Cut list XLSX…
takeoff-export-hardware-csv = Hardware CSV…
takeoff-export-hardware-xlsx = Hardware XLSX…
takeoff-export-bar-schedule-csv = Bar schedule CSV…
takeoff-export-bar-schedule-xlsx = Bar schedule XLSX…
takeoff-export-cutting-plan-csv = Cutting plan CSV…
takeoff-export-cutting-plan-xlsx = Cutting plan XLSX…
takeoff-export-quote-csv = Quote CSV…
takeoff-export-quote-xlsx = Quote XLSX…
takeoff-export-cnc-dxf = CNC DXF of the parts (ZIP)…
takeoff-no-prices = The program declares no prices (price() or price_list()).
takeoff-materials = Totals by material
takeoff-rows = By category, material and cross-section
takeoff-category = Category
takeoff-material = Material
takeoff-section = Cross-section (mm)
takeoff-count = Pieces
takeoff-length = Length (m)
takeoff-area = Area (m²)
takeoff-volume = Volume (m³)
takeoff-basis-exact = exact
takeoff-basis-blank = blank
takeoff-basis-mixed = partly blank
digest-exported-material-takeoff = Material takeoff of the visible parts was exported to { $path }
error-export-material-takeoff = Material takeoff export to { $path } failed: { $reason }
digest-exported-cut-list = Cut list of the visible parts was exported to { $path }
error-export-cut-list = Cut list export to { $path } failed: { $reason }
digest-exported-hardware = Hardware of the program was exported to { $path }
error-export-hardware = Hardware export to { $path } failed: { $reason }
digest-exported-bar-schedule = Bar cutting and bending schedule of the program was exported to { $path }
error-export-bar-schedule = Bar schedule export to { $path } failed: { $reason }
digest-exported-cutting-plan = Cutting plan of the program's parts on their stock was exported to { $path }
error-export-cutting-plan = Cutting plan export to { $path } failed: { $reason }
digest-exported-quote = Quote of the program's materials, hardware and operations was exported to { $path }
error-export-quote = Quote export to { $path } failed: { $reason }
digest-exported-cnc-dxf = CNC DXF of { $drawn } parts was exported to { $path }; { $missing } parts could not be drawn, parts.csv in the archive says why
error-export-cnc-dxf = CNC DXF export to { $path } failed: { $reason }
about-description = Open-source AI-native 2D/3D modeler
about-version = Version { $version }
about-license = License: { $license }
about-log = Log: { $path }
about-close = Close
shortcuts-title = Keyboard shortcuts
shortcuts-row = { $command }    { $shortcut }
shortcuts-close = Close
tool-line = Line
tool-rectangle = Rectangle
tool-circle = Circle
tool-arc = Arc
tool-polygon = Polygon
tool-ellipse = Ellipse
tool-spline = Spline
tool-mirror = Mirror
tool-hole = Hole
tool-draft = Draft
tool-move = Move
tool-rotate = Rotate
tool-scale = Scale
tool-measure = Measure
tool-fit-underlay = Fit underlay to model
tool-fit-underlay-scale = Fit underlay also scales it
tool-draw-into-underlay = Draw into drawing
tool-trim-underlay-line = Trim drawing line
tool-extend-underlay-line = Extend drawing line
tool-export-underlay-dxf = Export drawing to DXF…
tool-export-underlay-dwg = Export drawing to DWG…
tool-discard-refused-underlay-edit = Discard the refused drawing edit
tool-offset-underlay-line = Offset drawing line
tool-extrude-underlay-area = Pull drawing area up
menu-underlay-view = Drawing view
underlay-view-top = Plan view
underlay-view-front = Front view
underlay-view-back = Back view
underlay-view-left = Left view
underlay-view-right = Right view
digest-underlay-view = { $name } now stands as { $plane } · 1 undo step
digest-underlay-view-failed = The drawing was not set up: { $reason }
tool-text-into-underlay = Text into drawing
tool-orbit = Orbit
tool-pan = Pan
action-deselect = Deselect
action-select-all = Select all
action-invert-selection = Invert selection
key-delete = Del
key-backspace = Backspace
key-escape = Esc
key-f1 = F1
key-f8 = F8
key-home = Home
key-space = Space
tool-tooltip = { $tool } — { $shortcut }
tool-tooltip-unavailable = { $tool } — { $shortcut }. Not available now: select what the tool works on first.
tool-icon-select = Select
context-edit = Edit group / component
context-lineweight = Lineweight
lineweight-by-layer = ByLayer
context-close-context = Close group / component
tooltip-delete = Delete selection
tooltip-delete-unavailable = Delete selection. Nothing deletable is selected.
hint-select = Click to select an object. Drag left-to-right to select only whole objects inside the blue window; drag right-to-left and the green window also selects touched objects. Shift adds to the selection. Middle-drag or right-drag to orbit, wheel to zoom.
hint-line = Click the start and end points. Arrow keys lock the direction: → red X, ← green Y, ↑ blue Z, ↓ releases it. Type the exact length and press Enter; close a coplanar chain by clicking its first point.
hint-rectangle = Click the first corner, then the opposite one. Or type “3000,2000” + Enter for an exact rectangle.
hint-circle = Click the centre, then a radius point. Endpoints and existing circle centres snap; type a radius + Enter for an exact circle.
hint-arc = Click start, end, then a bulge point. Endpoints, midpoints, circle centres and tangent points snap; type the exact bulge + Enter.
hint-polygon = Type the number of sides + Enter, click the centre, then a corner (or drag from centre to corner). Points snap; type the exact radius + Enter.
hint-ellipse = Click the centre, the end of one half-axis (or drag to it), then how far the other one reaches. Points snap; type each half-axis + Enter.
hint-spline = Click the points the curve passes through (drag from the first one to place the second). Type a distance + Enter for the next point toward the pointer. Click the first point or press Enter to close it; Esc drops it.
hint-mirror = Select parts, then click a face: mirrored copies land on its other side. Type an offset of the plane from the face + Enter. Esc cancels.
hint-revolve = Select a closed profile, click two points for its in-plane axis, then type an exact angle from 0° through 360°.
hint-planar-offset = Select a standalone closed profile. The pointer's distance from its outline is the offset (inside shrinks); click to commit, or type an exact signed distance + Enter. Esc cancels.
hint-helix = Create a smooth helix around any 3D axis with exact origin, direction, radius, pitch, turns, start angle and handedness; sweep a tooth or circle along it for an exact thread, spring or coil (Solid Union for an external thread, Solid Subtract for an internal groove).
helix-panel-title = HELIX
helix-panel-help = The axis direction may point anywhere in 3D. The yellow curve is a non-mutating live preview.
helix-use-selected-edge = Use selected edge as axis
helix-selected-edge-ready = A straight edge is selected and can define the exact 3D axis.
helix-selected-edge-missing = Select one straight edge before using geometry as the axis, or enter the axis coordinates manually.
helix-origin = Axis origin (mm)
helix-axis = Axis direction
construction-tools = Construction geometry
model-construction-point-definition = Construction point { $number }
model-construction-axis-definition = Construction axis { $number }
model-construction-plane-definition = Construction plane { $number }
action-create-construction-point = Create point
action-create-construction-axis = Create axis
action-create-construction-plane = Create plane
helix-radius = Radius (mm)
helix-pitch = Pitch (mm/revolution)
helix-turns = Turns
helix-start-angle = Start angle (degrees)
helix-handedness = Handedness
helix-right-handed = Right
helix-left-handed = Left
helix-profile = Swept profile
helix-profile-none = None (path only)
helix-profile-tooth = Tooth
helix-profile-circle = Circle
helix-tooth-depth = Tooth depth (mm)
helix-tooth-width = Tooth base width (mm)
helix-tooth-crest = Tooth crest width, 0 = pointed (mm)
helix-circle-radius = Circle radius (mm)
action-create-helix = Create Helix
hint-sweep = Select a bounded rectangular profile with its straight open path, inspect the exact preview, then press Enter. Preview never changes the document.
hint-loft = Select 2–16 bounded spline profiles in increasing elevation order, inspect the exact preview, then press Enter. Preview never changes the document.
hint-shell = Select the stable top face, enter exact wall thickness, then press Enter. Preview never changes the document.
hint-fillet = Select one edge or Shift-select more, enter the exact radius, then press Enter. The radius remains editable in Feature History.
hint-chamfer = Select one edge or Shift-select more, enter the exact distance, then press Enter. The distance remains editable in Feature History.
hint-hole = Type the diameter (6 = through), diameter and depth (6 10) or a thread and its depth (M8 12, drilled with the library's tap drill), then click a flat face of a part. Each click drills one hole · 1 undo step. Esc cancels.
hint-draft = Select the faces to draft (Shift adds more), type the angle in degrees (0.1 to 45, negative drafts outward), then click the neutral face that keeps its size. 1 undo step. Esc cancels.
hint-solid-subtract = Click the target solid, then the cutting tool. Hold Ctrl on the tool click to keep it; Enter commits one undo step.
hint-solid-trim = Click the target solid, then the cutter. Trim subtracts the overlap and always keeps the cutter; Enter commits one undo step.
hint-solid-union = Click the target solid, then the solid to join. Hold Ctrl on the tool click to keep it; Enter commits one undo step.
hint-solid-intersect = Click the target solid, then the overlapping solid. Hold Ctrl on the tool click to keep it; Enter commits the exact common volume in one undo step.
hint-solid-split = Click the target solid, then a boundary-crossing splitter. The splitter is always preserved; Enter commits the exact partition in one undo step.
hint-push-pull = To make a through hole, draw a closed profile on the box, activate Push/Pull, click inside the profile, then click the opposite face or one of its points or edges. Dragging also works; Tab cycles overlaps. Positive distance pushes outward and negative pulls inward. Confirm a typed millimetre value with Enter; Esc cancels.
hint-move = Drag an object, or click it and then click its destination; dragging an opening's inner wall moves its profile without moving the host box. Ctrl toggles Move/Copy at any time. After a copy, type ×5 to repeat it five times along the same vector, or /5 to divide the span into five equal intervals. Arrow keys pin travel to X, Y or Z; Down releases and Shift moves freely. Type a distance along the axis or the shown way, or x;y;z for an exact vector; Ctrl+C and Ctrl+V also copy and paste the selection.
hint-rotate = Select an object, then click the rotation centre, starting direction and final angle. The centre snaps to geometry and may lie outside the object. Arrow keys lock the axis: → X, ← Y, ↑ Z, ↓ releases. Angles snap to 15°; Shift is free; Ctrl toggles Rotate/Copy at any time. Type an angle and press Enter, or Esc to cancel.
hint-scale = Drag a grip on the selection: a corner scales evenly, an edge along two axes, a face along one, each about the opposite grip; hold Ctrl to scale about the centre. Click a grip, move and click again, or drag elsewhere away from the centre. Type a factor, one per axis as x;y;z, or a length with a unit for one axis, and press Enter. Arrow keys constrain scaling: → X, ← Y, ↑ Z, ↓ uniform. A commit is one Undo step; Esc cancels without changing the document.
hint-measure = Click the first point, then the second one. Arrow keys lock the measured direction: → red X, ← green Y, ↑ blue Z, ↓ releases it. The distance is a reading only — it never changes the model. Esc clears it.
hint-fit-underlay = Click two points on the lines of an underlay, then the two model points they should land on. The underlay turns and moves, and scales only when that option is on in the Tools menu. One Undo step; Esc cancels.
hint-trim-underlay-line = Click a line of a drawing: its piece between the lines that cross it there goes away
hint-extend-underlay-line = Click a line of a drawing near an end: that end reaches on to the next line it meets
hint-offset-underlay-line = Click a line of a drawing, then the side; a typed length sets the distance
hint-extrude-underlay-area = Click inside a closed area, polyline or hatch of a drawing; it becomes a solid as high as the typed height
digest-underlay-extrude-height = Type a height greater than zero
digest-underlay-extrude-no-area = No closed area of a shown drawing layer is under the pointer
digest-underlay-extrude-searching = Finding the areas of the drawing; the clicked one is pulled up once they are found
digest-underlay-extrude-changed = Nothing was pulled up: the model changed while the areas of the drawing were being found; click the area again
digest-underlay-extrude-refused = Nothing was pulled up: { $reason }
digest-underlay-extruded = Pulled the area up { $height } as { $name }; it follows the drawing
digest-underlay-extruded-part = Pulled the area up { $height } as the part { $name }
digest-underlay-extruded-left-out = { $count } holes drawn on other layers than the walls ({ $layers }) are not cut: name those layers to cut them
hint-text-into-underlay = Type the text, click where it starts, then click or type its height
hint-orbit = Drag to orbit. Wheel to zoom, Shift+middle-drag to pan.
hint-pan = Drag to pan the view.
hint-zoom-window = Drag a rectangle around the area to frame. Esc cancels.
digest-new-document = New model ready
digest-opened-document = Opened “{ $path }” — canonical identity restored
digest-opened-recovery = Warning: opened recovery source “{ $source }” because “{ $requested }” is unavailable or corrupt. The recovered document is unsaved; use Save As to preserve it safely.
digest-opened-work-recovery = Warning: restored the unsaved work of “{ $path }” from its checkpoint “{ $source }”. The restored document is unsaved; use Save As to keep it.
digest-opened-underlay-reset = Warning: the underlay “{ $underlay }” in “{ $path }” held what this version no longer takes: { $reason }. Saving keeps it so.
digest-opened-work-recovery-step-damaged = Warning: the last edits in the unsaved-work checkpoint of “{ $path }” could not be read ({ $reason }). The work up to the edit before them was restored.
digest-opened-without-work-recovery = Opened “{ $path }” without work recovery, because its folder is read-only or its recovery lock cannot be taken there: unsaved work is not checkpointed, so save it to another folder with Save As to keep it.
digest-opened-without-history = Warning: opened “{ $path }” without its Undo history ({ $reason }). The model is complete.
digest-opened-without-saved-undo = Opened “{ $path }” without the { $steps } Undo steps an earlier Ketchup saved in it: Undo is now kept only while a document is open. The model is complete.
digest-opened-work-recovery-set-aside = Warning: opened “{ $path }”. Its unsaved-work checkpoint could not be used ({ $reason }), so it was moved to “{ $set_aside }”; edits are checkpointed again from here.
error-work-recovery-set-aside = Warning: opened “{ $path }”, but its unsaved-work checkpoint could not be used ({ $reason }) nor moved aside ({ $error }). Edits cannot be kept until that file is moved or removed.
digest-saved-document = Saved “{ $path }” atomically
dialog-unsaved-title = Unsaved changes
dialog-unsaved-description = Discard the unsaved changes in the active model?
dialog-close-description = Save changes to the model and conversation before closing?
dialog-close-discard = Discard changes
error-open-document = Could not open “{ $path }”: { $reason }. The active model was not changed.
reason-open-model-changed = the model was changed while the file was read, and that change is kept; open the file again to replace it
reason-external-conflict = the file changed outside this window, or another Ketchup window has it open with its unsaved work; keep this window and use Save As to a different file, or close the other window before opening the file again
error-startup-arguments = Ketchup opens one document at a time and was started with { $count }; open the others with File > Open.
error-startup-switch = Ketchup was started with “{ $path }”, which is not a document; start it with the path of a .ketchup file.
error-startup-folder = “{ $path }” is a folder; open a document in it with File > Open.
error-startup-missing = “{ $path }” does not exist; nothing was opened.
error-startup-viewer-package = “{ $path }” is a Ketchup Viewer package for customers; open it in Ketchup Viewer. Ketchup opens .ketchup documents.
error-startup-import = “{ $path }” is a file to import, not a Ketchup document; bring it into a document with an Import command of the File menu.
error-not-document = “{ $path }” is not a Ketchup document; Ketchup opens the .ketchup documents it saves.
error-save-document = Could not save “{ $path }”: { $reason }. The active model remains unsaved.
error-edit-file-in-other-window = The edit was not made: another Ketchup window is editing “{ $path }”, and only one window at a time keeps the crash backup of a file’s unsaved work. Close the other window and open the file here again, or use Save As here to work on a copy.
digest-tool-active = Tool: { $tool }
digest-selection-cleared = Selection cleared
digest-selected-viewport = Selected occurrence of “{ $name }” · { $count ->
        [one] { $count } occurrence shares
       *[other] { $count } occurrences share
    } this definition
digest-overlap-choice = Overlap { $index } of { $count }
digest-selected-outliner = Selected { $name }
digest-selected-definition = { $count ->
        [one] Selected the only occurrence
       *[other] Selected all { $count } occurrences
    } of “{ $name }”
digest-selected-all = Selected { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
digest-inverted-selection = Inverted selection · { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } selected
digest-selected-group = Selected group “{ $name }” · { $count ->
        [one] { $count } member
       *[other] { $count } members
    }
digest-entered-group-context = Editing group · outside objects are isolated
digest-entered-component-context = Editing component definition · shared occurrences follow
digest-exited-edit-context = Exited one edit context
digest-grouped = Grouped { $count ->
        [one] { $count } occurrence without moving it
       *[other] { $count } occurrences without moving them
    } · 1 undo step
digest-ungrouped = Exploded { $count ->
        [one] { $count } item
       *[other] { $count } items
    } without moving them · 1 undo step
digest-made-component = Component “{ $name }” ready · { $count ->
        [one] { $count } shared occurrence
       *[other] { $count } shared occurrences
    }
digest-made-unique = Made unique — new definition, other occurrences untouched · 1 undo step
digest-undo = Undo — one command batch reverted
digest-redo = Redo
digest-annotation-picked = Annotation { $name }: { $text }
digest-annotation-line-picked = Drawn line { $name }
digest-deleted = Deleted { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } · 1 undo step
digest-purged-unused = Purged { $count ->
        [one] { $count } unused definition
       *[other] { $count } unused definitions
    } · 1 undo step
digest-cancelled = Cancelled
digest-exact-rectangle = Exact rectangle { $width } × { $depth } mm — Push/Pull it next
digest-exact-line = Exact open line { $length } mm · 1 undo step
digest-line-closed = Closed line profile with { $count ->
        [one] { $count } segment
       *[other] { $count } segments
    } — ready for Push/Pull · 1 undo step
digest-exact-circle = Exact circle R { $radius } mm — Push/Pull it next · 1 undo step
digest-exact-arc = Exact arc with { $bulge } mm bulge — Push/Pull it next · 1 undo step
digest-exact-polygon = Exact { $sides }-sided polygon R { $radius } mm — Push/Pull it next · 1 undo step
digest-polygon-sides = Next polygon: { $sides } sides
digest-polygon-invalid-sides = A polygon needs a whole number of sides from 3 to { $max }
digest-sketch-invalid-length = Type a length greater than zero, such as 25, 2.5 cm or 600+2*18
digest-rectangle-invalid-size = Type the width and depth as two lengths greater than zero, such as 80;60 or 8 cm x 6 cm
digest-exact-ellipse = Exact ellipse { $radius_x } × { $radius_y } mm half-axes — Push/Pull it next · 1 undo step
digest-exact-spline = Exact closed spline through { $count ->
        [one] { $count } point
       *[other] { $count } points
    } — Push/Pull it next · 1 undo step
digest-mirror-created = Mirrored copies added · 1 undo step
digest-mirror-selection-required = Select the parts to mirror first
digest-mirror-face-required = Point at the face to mirror across
digest-mirror-invalid-offset = Type the plane offset in millimetres
digest-hole-created = Hole drilled · 1 undo step
digest-hole-invalid-size = Type the hole as 6, 6 10 or M8 12
digest-hole-face-required = Click a face of a part to drill it
digest-draft-created = Faces drafted · 1 undo step
digest-draft-invalid-angle = Type the draft angle in degrees
digest-draft-faces-required = Select the faces to draft first
digest-draft-neutral-required = Click the neutral face of the part
digest-pocket-depth-edited = Pocket depth changed to { $depth } mm · 1 undo step
digest-revolve-live = Revolve preview { $angle }° · document unchanged
digest-revolve-committed = Revolve { $angle }° committed · 1 undo step
digest-revolve-invalid-angle = Revolve angle must be greater than 0° and at most 360°
digest-planar-offset-live = Planar Offset preview { $distance } mm · document unchanged
digest-planar-offset-committed = Planar Offset { $distance } mm committed · 1 undo step
digest-planar-offset-invalid-distance = Planar Offset distance must be non-zero and keep the profile from collapsing
digest-helix-live = Helix preview · document unchanged
digest-helix-axis-selection-required = Select one straight edge before using geometry as the helix axis
digest-helix-axis-selected = Selected edge loaded as the exact 3D axis · document unchanged
digest-construction-invalid = Construction geometry needs finite coordinates and a non-zero direction
digest-construction-refused = Construction geometry refused: { $reason }
digest-construction-point-committed = Construction point created · 1 undo step
digest-construction-axis-committed = Construction axis created · 1 undo step
digest-construction-plane-committed = Construction plane created · 1 undo step
digest-helix-invalid = Helix needs a finite non-zero axis, positive radius and pitch, 0.01–16 turns, and a profile narrower than the pitch
digest-helix-committed = Helix created · 1 undo step
digest-helix-body-committed = Exact helix body created · 1 undo step
digest-sweep-live = Exact Sweep preview · document unchanged
digest-sweep-committed = Sweep committed · 1 undo step
digest-sweep-invalid-inputs = Sweep requires one bounded rectangular profile and one distinct straight open path in the selected definition
digest-loft-live = Exact spline-profile Loft preview · document unchanged
digest-loft-committed = Loft committed · 1 undo step
digest-loft-invalid-inputs = Loft requires 2–16 bounded spline profiles in strictly increasing elevation order
digest-general-finish-live = Exact feature preview { $amount } mm · document unchanged
digest-general-finish-committed = Exact feature { $amount } mm committed · 1 undo step
digest-drawn-shape-pocket-live = Pocket { $amount } mm into part { $part } · Enter commits
digest-drawn-shape-boss-live = Boss { $amount } mm out of part { $part } · Enter commits
digest-drawn-shape-pocket-committed = Pocket { $amount } mm in part { $part } committed · 1 undo step
digest-drawn-shape-boss-committed = Boss { $amount } mm on part { $part } committed · 1 undo step
digest-drawn-shape-part-live = New part { $part } { $amount } mm from the drawn shape · Enter commits
digest-drawn-shape-part-committed = New part { $part } { $amount } mm committed · 1 undo step
model-drawn-shape-tool = Drawn shape tool
digest-general-finish-invalid-amount = Shell thickness, fillet radius, or chamfer distance must be positive
digest-pocket-invalid-depth = Pocket depth must be positive and smaller than the target height
digest-parameter-applied = Evaluator node { $node } recomputed to { $value } mm · 1 undo step
error-parameter-expression = Parameter expression was not applied: { $reason }
error-parameter-stale = The model changed before the parameter expression could be committed; review the current expression and try again
digest-solid-tool-target-selected = Target selected — click the tool solid; hold Ctrl to keep it
digest-solid-split-target-selected = Target selected — click the boundary-crossing splitter; it will be preserved
digest-solid-tool-distinct = Target and tool must be different solids
digest-solid-tool-invalid = These solids do not form a supported exact Solid Tool result
digest-solid-tool-live = { $operation } preview — { $tool } · Enter commits 1 undo step
digest-solid-subtract-committed = Subtract committed · tool consumed · 1 undo step
digest-solid-subtract-kept-committed = Subtract committed · tool kept · 1 undo step
digest-solid-trim-committed = Trim committed · cutter kept · 1 undo step
digest-solid-union-committed = Union committed · tool consumed · 1 undo step
digest-solid-union-kept-committed = Union committed · tool kept · 1 undo step
digest-solid-intersect-committed = Intersect committed · tool consumed · 1 undo step
digest-solid-intersect-kept-committed = Intersect committed · tool kept · 1 undo step
digest-solid-split-committed = Split committed · splitter preserved · 1 undo step
digest-push-pull-live = Push/Pull { $distance } — resulting height { $height } mm · { $count ->
        [one] { $count } occurrence follows
       *[other] { $count } occurrences follow
    }
digest-push-pull-profile-live = Smart Push/Pull { $distance } — resulting profile extent { $extent } mm
digest-push-pull-committed-height = Committed — Push/Pull { $distance }; height { $height } mm · 1 undo step
digest-push-pull-committed-profile = Committed — profile edge { $distance } · 1 undo step
digest-exact-value-applied = Exact Push/Pull applied — { $value }
digest-awaited-value-dropped = { $value } was not applied: the tool, selection or model changed while the exact result was being computed
digest-push-pull-invalid-distance = Type a distance other than zero, such as 25 to pull, -10 to push or 2.5 cm
digest-push-pull-not-possible = Push/Pull { $distance } is not possible: the face cannot move that far, for example through the whole part; nothing changed
digest-move-live = Move { $distance } mm · { $vector }
digest-copy-live = Copy { $distance } mm · { $vector } · shared definition
digest-move-committed = Moved { $distance } mm · occurrence transform only · 1 undo step
digest-copy-committed = Copied { $distance } mm · same definition, new occurrence · 1 undo step
digest-copy-array-multiplied = Copy array — { $count ->
        [one] { $count } copy
       *[other] { $count } copies
    } along the original vector · 1 undo step
digest-copy-array-divided = Copy array — span divided into { $count ->
        [one] { $count } equal interval
       *[other] { $count } equal intervals
    } · 1 undo step
digest-copy-array-invalid = Copy array count must be a whole number from 1 to { $limit }
digest-copy-array-limit-exceeded = { $copies } new copies exceed the limit of { $limit }
digest-copy-array-unavailable = Copy an object with Move first, then enter ×N or /N before changing the model or selection
digest-align-live = Align preview — { $axis } { $mode } · occurrence transform only
digest-align-committed = Aligned occurrence exactly · shared definition untouched · 1 undo step
digest-distribute-live = Distribution preview — { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } · { $spacing } mm center spacing on { $axis }
digest-distribute-gaps-live = Distribution preview — { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } · { $spacing } mm equal gaps on { $axis }
digest-distribute-committed = Distributed occurrences exactly · shared definitions untouched · 1 undo step
digest-linear-pattern-live = Linear pattern preview — { $count } total · { $spacing } mm on { $axis } · shared definition
digest-linear-pattern-committed = Linear pattern committed exactly · shared definition untouched · 1 undo step
digest-rectangular-pattern-live = Rectangular pattern preview — { $count } total · { $primary-spacing } mm on { $primary-axis } × { $secondary-spacing } mm on { $secondary-axis } · shared definition
digest-rectangular-pattern-committed = Rectangular pattern committed exactly · shared definition untouched · 1 undo step
digest-circular-pattern-live = Circular pattern preview — { $count } total · { $angle }° step about { $axis } through ({ $centre }) mm · shared definition
digest-circular-pattern-committed = Circular pattern committed exactly · shared definition untouched · 1 undo step
digest-move-anchor-set = Move anchor set — click the destination, or drag from the object
digest-move-direction-missing = Point the direction of the move first, then type its distance — or type x;y;z
digest-push-pull-anchor-set = Push/Pull anchor set — move the pointer, then click to confirm
digest-push-pull-exact-failed = Push/Pull: the exact evaluation failed, document unchanged: { $reason }
digest-move-start-missed = Move must start on an occurrence — the current selection was preserved
digest-rotate-live = Rotate { $angle }° about { $axis } · occurrence transform only
digest-rotate-copy-live = Rotate copy { $angle }° about { $axis } · shared definition
digest-rotate-committed = Rotated { $angle }° about { $axis } · occurrence transform only · 1 undo step
digest-rotate-anchor-set = Rotation centre set — click the starting direction or type an angle; arrows change the axis
digest-rotate-start-missed = Select an object to rotate, then click its rotation centre
digest-rotate-arm-too-short = Rotate must start away from the centre of the object
digest-rotate-axis-locked = Rotation axis: { $axis }
digest-move-axis-locked = Move axis: { $axis }
digest-line-axis-locked = Line direction: { $axis }
digest-rotate-invalid-angle = Type an angle in degrees between -360 and 360
digest-scale-live = Scale preview { $axis } ×{ $factor } · release or click to commit
digest-scale-committed = Scale { $axis } ×{ $factor } committed · 1 undo step
digest-scale-axis-locked = Scale mode: { $axis }
digest-scale-start-missed = Select an object before scaling
digest-scale-start-too-close = Start the Scale drag away from the selection centre
digest-scale-anchor-set = Scale pivot set · move and click to commit, or type a factor, x;y;z or a length
digest-scale-length-needs-one-axis = A typed length sets one size: drag a face grip or lock an axis first
digest-scale-invalid-factor = Type a scale factor greater than 0 and different from 1
digest-scale-refused-placement = This part's saved placement already scales it; Scale works only on parts whose placement just moves and turns them
digest-scale-refused-shared = The part shares its definition with other copies; Make Unique first, then scale it
digest-scale-refused-assembly = An assembly cannot be scaled; scale its parts instead
digest-scale-refused-no-solid = Only parts with an exact solid can be scaled
digest-scale-refused-thread = The part has a tapped hole or a modelled thread, and a scaled thread is no longer its standard size (M6 would not be M6); remove the thread or make it cosmetic first
digest-scale-refused-sheet-metal = The part is sheet metal: its flat pattern and bend table come from its thickness, bends and radii, which a scale would not change; edit those instead
digest-scale-refused-shear = Along this axis the turned part would be sheared; scale it evenly or along an axis the part is aligned with
digest-copied-to-clipboard = Copied { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } to the clipboard
digest-cut-to-clipboard = Cut { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } to the clipboard · 1 undo step
digest-pasted-from-clipboard = Pasted { $count ->
        [one] { $count } shared occurrence
       *[other] { $count } shared occurrences
    } · 1 undo step
digest-clipboard-holds-other-content = The clipboard holds something copied elsewhere; nothing was pasted. Copy the parts again to paste them.
digest-duplicated-selection = Duplicated { $count ->
        [one] { $count } shared occurrence
       *[other] { $count } shared occurrences
    } · 1 undo step
digest-exact-move-applied = Exact move applied — { $value }
digest-nothing-to-apply = Nothing to apply the value to
digest-measure-live = Measuring { $distance } mm · { $vector }
digest-measured = Distance { $distance } mm · { $vector } · reading only, no undo step
digest-measure-axis-locked = Measuring along { $axis } only
digest-measure-axis-free = Measuring in any direction
digest-measure-cleared = Measurement cleared
digest-fit-underlay-line-required = Click a point on a shown line of the underlay
digest-fit-underlay-model-required = Click a point in the model
digest-fit-underlay-done = Underlay placed: turned { $turn }°, scale { $scale }, second point off by { $mismatch } mm
digest-fit-underlay-failed = The underlay was not placed: { $reason }
digest-fit-underlay-picks-dropped = The document changed, so the picked points were dropped: click a point on a shown line of the underlay again
digest-underlay-selected = Underlay { $name } selected: Move and Rotate place it
digest-underlay-object-picked = { $kind } on layer { $layer } picked in the drawing: Delete takes it out, Move and Rotate move it (Ctrl copies), Shift+click picks more, double-click selects the whole drawing
digest-underlay-objects-picked = { $count } objects picked in the drawing: Delete takes them out, Move and Rotate move them (Ctrl copies)
digest-underlay-grouped = { $count } objects of the drawing are one group: a click picks them all, a double-click opens the group to edit it
digest-underlay-ungrouped = The group of the drawing is ended: its objects are picked one by one again
digest-underlay-lineweight = { $count } lines of the drawing have lineweight { $weight }; texts and dimensions keep theirs
digest-underlay-group-opened = Editing a group of { $count } objects: a click picks one of them, the rest of the drawing is faded; Esc or a double-click outside it closes it
digest-underlay-group-closed = The group is closed: a click picks all of it again
digest-underlay-objects-removed = { $count } objects taken out of the drawing
digest-underlay-area-followed = { $name } follows the drawing and changed: { $now } (was { $was })
digest-areas-unlinked = The pulled areas keep their outlines and no longer follow the drawing
menu-unlink-pulled-areas = Unlink pulled areas from the drawing
menu-assign-production-codes = Assign production codes
digest-production-codes-assigned = { $count } made pieces got a 12-digit production code; save the document before the HOMAG export
digest-production-codes-kept = Every made piece already has a production code a HOMAG program can be named by
digest-production-codes-failed = Production codes were not assigned: { $reason }
digest-underlay-objects-moved = { $count } objects of the drawing moved
digest-underlay-objects-copied = { $count } objects of the drawing copied
digest-underlay-whole-selected = The whole drawing is selected: Move and Rotate place it
digest-underlay-draw-on = Line, Rectangle, Circle and Arc now draw into the drawing, on layer { $layer }; Draw into drawing again ends it
digest-underlay-draw-not-plan = The drawing tools draw into a drawing lying as a plan only, on the ground or raised; lay the drawing back as a plan to draw into it
digest-underlay-draw-ended = The drawing being drawn into stands as a view or is gone, so drawing into it ended and nothing was drawn; the drawing tools draw into the model again
digest-underlay-exported = The drawing with its changes was written to { $path }
digest-underlay-exported-incomplete = The drawing with its changes was written to { $path } without { $count ->
        [one] { $count } record the DWG reader could not decode or a DWG cannot hold.
       *[other] { $count } records the DWG reader could not decode or a DWG cannot hold.
    }
digest-underlay-exported-changed-in-file = { $count } entities you did not edit read otherwise than when the drawing was imported: changed in the file since, or read differently by this Ketchup; they are written as the file has them now.
digest-underlay-exported-added-in-file = The file has { $count } entities it did not have when it was imported; they are written too.
digest-underlay-exported-removed-in-file = { $count } entities you did not edit have been deleted in the file since it was imported; they are left out, as the file has them now.
digest-underlay-exported-dwg-version = It is an AutoCAD 2018 DWG ({ $version }), whatever version the source was; for an older AutoCAD export the drawing to DXF.
digest-underlay-export-failed = The drawing was not written: { $reason }
digest-underlay-export-discard-hint = { $command } discards that edit alone; the others stay.
digest-underlay-edit-discarded = { $count ->
        [one] The edit of object { $object } was discarded
       *[other] The edits of objects { $object } were discarded
    }; export the drawing again.
digest-underlay-edit-not-discarded = The edit was not discarded: { $reason }
digest-underlay-text-required = Type the text first, then click where it starts
digest-underlay-draw-off = The drawing tools draw into the model again
digest-underlay-drawn = { $kind } drawn into the drawing on layer { $layer }
digest-underlay-line-required = Click on a line of a drawing
digest-underlay-line-trimmed = The line of the drawing is trimmed
digest-underlay-line-extended = The line of the drawing is extended
digest-underlay-line-end-moved = The end of the line of the drawing is moved
digest-underlay-corner-moved = The corner of the polyline of the drawing is moved
digest-underlay-side-moved = The side of the polyline of the drawing is moved
digest-underlay-line-offset = A parallel line is drawn beside the line of the drawing
digest-underlay-mirror-line-required = The mirror line needs two different points
digest-underlay-objects-mirrored = The picked objects of the drawing are mirrored
digest-underlay-objects-not-removed = The drawing was not changed: { $reason }
digest-underlay-edit-failed = The underlay was not moved: { $reason }
digest-underlay-edit-searching = Finding the areas that follow the drawing; the change is made once they are found
error-underlay-copy = an underlay is placed, not copied
digest-measure-edge = Edge length { $length } mm · reading only, no undo step
digest-hidden = Hid { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } · 1 undo step
digest-delete-hidden-selected = Nothing deleted: { $count ->
        [one] { $count } selected occurrence is hidden — show it or deselect it first
       *[other] { $count } selected occurrences are hidden — show them or deselect them first
    }
digest-hidden-others = Hid { $count ->
        [one] { $count } unselected occurrence
       *[other] { $count } unselected occurrences
    } · 1 undo step
digest-unhidden = Unhid { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } · 1 undo step
digest-unhidden-all = Unhid { $count ->
        [one] the { $count } hidden occurrence
       *[other] all { $count } hidden occurrences
    } · 1 undo step
digest-home-view = Home view — { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } framed
digest-previous-view = Restored the previous view
digest-view-changed = View: { $view }
digest-zoom-fit = Zoom fit — { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } framed
digest-zoom-selection = Zoom selection — { $count ->
        [one] { $count } selected occurrence
       *[other] { $count } selected occurrences
    } framed
digest-center-selection = Centered { $count ->
        [one] { $count } selected occurrence
       *[other] { $count } selected occurrences
    }
digest-zoom-window = Zoomed to the selected window
digest-zoom-in = Zoomed in
digest-zoom-out = Zoomed out
digest-grid-shown = Grid shown
digest-grid-hidden = Grid hidden
digest-axes-shown = Axes shown
digest-axes-hidden = Axes hidden
digest-white-background-shown = White background enabled
digest-white-background-hidden = White background disabled
digest-shadows-shown = Shadows enabled
digest-shadows-hidden = Shadows disabled
digest-fog-shown = Fog enabled
digest-fog-hidden = Fog disabled
digest-hidden-objects-shown = Hidden objects shown as non-interactive outlines
digest-hidden-objects-hidden = Hidden object outlines hidden
digest-xray-shown = X-Ray view enabled
digest-xray-hidden = X-Ray view disabled
digest-shaded-restored = Shaded view restored
status-program-owned = Program { $file }
status-program-detached = Program { $file } detached · Undo restores it
program-detached-title = The program no longer drives the model
program-detached-body = This edit detached the program { $file } because { $reason }. The parts stay, but changing the program or its parameters no longer changes them, and the takeoff and program panel are gone. Undo the edit to keep the model parametric.
program-detached-body-emptied = This edit detached the program { $file } because { $reason }. No part is left, and the program is kept only in the Undo history, which ends when the document is closed. Undo the edit to get the program and its parts back.
program-detached-reason-added = it added { $part }, which the program does not make
program-detached-reason-foreign = { $part } is not a part the program makes (a component or a copy of one)
program-detached-reason-scaled = it scaled { $part }, and the program can only move or turn a part
program-detached-reason-shape = it changed the shape of { $part } in a way the program cannot write
program-detached-reason-edit = the window cannot write this edit of { $part } into the program
program-detached-reason-other = it changed something the program does not describe (groups, layers, joints or drawings)
program-detached-reason-emptied = it deleted every part the program makes, and a program cannot be empty
program-detached-undo = Undo the edit and keep the program
program-detached-keep = Keep the edit
digest-language-changed = The interface is now in English
digest-language-not-remembered = The interface is now in English, but the choice could not be saved for the next start: { $error }
digest-btlx-options-not-remembered = The BTLx options are set for this window, but could not be saved for the next start: { $error }
digest-display-not-remembered = The color scheme is set for this window, but could not be saved for the next start: { $error }
digest-btlx-options-not-read = Some BTLx options in { $file } could not be read and are at their default: { $values }
digest-wireframe-shown = Wireframe view enabled
digest-wireframe-hidden = Wireframe view disabled
digest-monochrome-shown = Monochrome view enabled
digest-monochrome-hidden = Monochrome view disabled
digest-hidden-line-shown = Hidden line view enabled
digest-hidden-line-hidden = Hidden line view disabled
digest-edges-shown = Edges shown
digest-edges-hidden = Edges hidden
digest-profiles-shown = Profiles emphasized
digest-profiles-hidden = Profiles restored
digest-halos-shown = Edge halos enabled
digest-halos-hidden = Edge halos disabled
digest-depth-cue-shown = Depth cue enabled
digest-depth-cue-hidden = Depth cue disabled
digest-fade-distant-edges-shown = Distant edges faded
digest-fade-distant-edges-hidden = Distant edge fading disabled
digest-high-contrast-edges-shown = High contrast edges enabled
digest-high-contrast-edges-hidden = High contrast edges disabled
digest-selection-halo-shown = Selection halo enabled
digest-selection-halo-hidden = Selection halo disabled
digest-endpoints-shown = Endpoints shown
digest-endpoints-hidden = Endpoints hidden
digest-midpoints-shown = Midpoints shown
digest-midpoints-hidden = Midpoints hidden
digest-extensions-shown = Extensions shown
digest-extensions-hidden = Extensions hidden
digest-jitter-shown = Jitter enabled
digest-jitter-hidden = Jitter disabled
digest-dashes-shown = Dashes enabled
digest-dashes-hidden = Dashes disabled
digest-color-by-axis-shown = Edge colors follow the dominant axis
digest-color-by-axis-hidden = Axis edge colors disabled
digest-draft-analysis-shown = Draft analysis along the part's Z: green enough draft, yellow too little, orange vertical, red undercut
digest-draft-analysis-hidden = Draft analysis disabled
digest-modeled-threads-on = Threads modelled as helical geometry · 1 undo step
digest-modeled-threads-off = Threads drawn cosmetic on plain cylinders · 1 undo step
digest-modeled-threads-wait = The program is still being evaluated; switch the threads again in a moment
digest-hole-thread-changed = Hole threaded { $thread } · 1 undo step
digest-hole-thread-removed = Thread removed; the hole stays drilled · 1 undo step
digest-hole-thread-invalid = Type a library thread and its depth, such as M8 12
digest-hole-thread-refused = The thread was not changed: { $reason }
camera-readout = dist { $distance } · az { $azimuth }° · el { $elevation }°
hover-none = —
hover-mesh-indexing = Preparing the mesh for picking…
viewport-context-root = Model
viewport-exact-progress = Computing geometry { $done } / { $total }
viewport-context-outside = Model · outside groups
viewport-context-inside = EDITING · { $path } · level { $depth }
viewport-context-shared = Shared component · { $count ->
        [one] { $count } instance
       *[other] { $count } instances
    } · edits affect all
viewport-context-unique = Unique component · { $count ->
        [one] { $count } instance
       *[other] { $count } instances
    }
viewport-context-up = Up one level
viewport-next-target = Next target
viewport-snap-origin = Origin [0, 0, 0]
hover-face = { $name } · { $face } face
hover-inference = { $name } · { $face } face · { $snap } · choice { $index }/{ $count }
face-workflow-title = FACE WORKFLOW
face-workflow-datum = Rectangle datum
face-workflow-datum-xy = XY
face-workflow-datum-xz = XZ
face-workflow-datum-yz = YZ
face-workflow-snaps = Enable bounded snapping
face-workflow-target = Target: { $target }
face-workflow-xray = X-ray pick-through { $index }/{ $count }
face-workflow-overlap-hint = Target { $index }/{ $count } · Alt or Tab for next
face-workflow-pick-through-hint = Press Alt to cycle through covered faces
face-workflow-diagnostic = Diagnostic: { $message }
digest-face-workflow-datum = Rectangle datum: { $datum }
digest-face-workflow-snaps-on = Face-workflow snapping enabled
digest-face-workflow-snaps-off = Face-workflow snapping disabled
snap-endpoint = endpoint snap
snap-intersection = intersection snap
snap-midpoint = midpoint snap
snap-center = centre snap
snap-tangent = tangent snap
snap-edge = edge
snap-face = face
face-top = top
face-bottom = bottom
face-side = side
value-label-dimensions = DIMENSIONS
value-label-width-depth = WIDTH, DEPTH
value-label-radius = RADIUS
value-label-bulge = BULGE
value-label-sides = SIDES
value-label-second-radius = 2ND RADIUS
value-label-angle = ANGLE (DEG)
value-label-mirror-offset = PLANE OFFSET (MM)
value-label-hole = HOLE: Ø [DEPTH] OR M8 DEPTH
value-label-scale-factor = SCALE FACTOR
axis-name-x = red X
axis-name-y = green Y
axis-name-z = blue Z
axis-name-free = free (blue Z)
axis-name-plane = free (ground plane)
axis-name-uniform = uniform
axis-name-per-axis = per axis
value-label-thickness = THICKNESS (MM)
value-label-radius-distance = RADIUS / DISTANCE (MM)
value-label-distance = DISTANCE (MM)
value-placeholder = type exact value
value-length-preview = = { $value } mm
value-move-axis-preview = = { $value } mm ({ $direction })
value-comma-not-decimal = A comma is no decimal separator here: write 12.5, and separate values with ; x or : (80;60)
value-unreadable = not a number, length or expression
value-x-separates = x separates values, and this field takes one: to multiply, type * (3*200)
outliner-group = ▸ { $name }    { $count ->
        [one] { $count } member
       *[other] { $count } members
    }
outliner-object = { $visibility }  { $name }    { $dimensions } mm
outliner-object-grouped = { $visibility }  { $name }    { $dimensions } mm    · Group { $group }
outliner-component = { $name }    { $count }×    { $dimensions } mm
outliner-instance = { $visibility }  { $name }
outliner-instance-grouped = { $visibility }  { $name }    · Group { $group }
visibility-shown = shown
visibility-hidden = hidden
tags-visibility = { $hidden } hidden of { $total ->
        [one] { $total } occurrence
       *[other] { $total } occurrences
    }
tags-create = New tag…
tags-create-from-selection = New tag from selection…
dialog-create-tag-title = New tag
dialog-create-tag-from-selection-title = New tag from selection
dialog-create-tag-name = Name
dialog-create-tag-confirm = Create
dialog-create-tag-from-selection-confirm = Create and assign
dialog-create-tag-cancel = Cancel
digest-created-tag = Created tag “{ $name }”
digest-created-tag-from-selection = Created tag “{ $name }” for { $count ->
        [one] { $count } selected occurrence
       *[other] { $count } selected occurrences
    }
tags-row = { $name } ({ $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    })
tags-row-underlay = { $name } ({ $counts })
tags-count-lines = { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
tags-count-texts = { $count ->
        [one] { $count } text
       *[other] { $count } texts
    }
tags-count-occurrences = { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
tags-select = Select all tagged “{ $name }”
tags-assign-selection = Assign selection to “{ $name }”
tags-remove-selection = Untag “{ $name }”
tags-select-untagged = Select all untagged
tags-show-all = Show all tags
tags-hide-all = Hide all tags
tags-invert-visibility = Invert tag visibility
tags-isolate = Isolate “{ $name }”
tags-actions = What to do with “{ $name }”
tags-isolate-selection = Isolate selected tags
tags-select-matching = Select all matching selected tags
tags-select-all-tagged = Select all tagged
tags-hide-selection = Hide selected tags
tags-show-selection = Show selected tags
tags-invert-selection = Invert selected tags
digest-selected-tag = Selected { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } tagged “{ $name }”
digest-selected-untagged = Selected { $count ->
        [one] { $count } untagged occurrence
       *[other] { $count } untagged occurrences
    }
digest-removed-selected-tag = Removed “{ $tag }” from { $count ->
        [one] { $count } selected occurrence
       *[other] { $count } selected occurrences
    }
tags-clear = Remove tag from all “{ $name }” occurrences
dialog-clear-tag-title = Remove tag assignments
dialog-clear-tag-message = Remove tag “{ $name }” from { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }?
dialog-clear-tag-confirm = Remove from all
dialog-clear-tag-cancel = Cancel
digest-cleared-tag = Removed tag “{ $name }” from { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
tags-delete = Delete { $name }
dialog-delete-tag-title = Delete tag
dialog-delete-tag-message = Delete unused tag “{ $name }”?
dialog-delete-used-tag-message = Remove “{ $name }” from { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } and delete the tag?
dialog-delete-tag-confirm = Delete tag
dialog-delete-tag-cancel = Cancel
digest-deleted-tag = Deleted tag “{ $name }”
digest-deleted-used-tag = Removed “{ $name }” from { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } and deleted the tag
tags-rename = Rename { $name }
dialog-rename-tag-title = Rename tag
dialog-rename-tag-name = Name
dialog-rename-tag-confirm = Rename
dialog-rename-tag-cancel = Cancel
digest-renamed-tag = Renamed tag “{ $old_name }” to “{ $name }”
digest-tag-visibility = Tag “{ $name }” is now { $visibility }
saved-views = Saved views
saved-views-name = View name
saved-views-save = Save view
saved-views-activate = Show view “{ $name }”
saved-views-update = Replace “{ $name }” with the current view
saved-views-rename = Rename “{ $name }” to the typed name
saved-views-delete = Delete view “{ $name }”
scenes = Scenes:
scenes-add = Save the current view as a new scene
scenes-rename = Rename
scenes-tab = Scene “{ $name }” — click to show, double-click to rename
scenes-default-name = Scene { $number }
digest-saved-view-saved = Saved view “{ $name }”
digest-viewer-settings-not-stored = The Viewer settings could not keep this choice; a note in them is too long or holds a character they cannot store.
digest-saved-view-activated = Showing view “{ $name }”
digest-saved-view-renamed = Renamed the view to “{ $name }”
digest-saved-view-name-taken = A view named “{ $name }” already exists; the name was not changed
digest-saved-view-deleted = Deleted view “{ $name }”
section = Section
section-open = Cut the model open
section-axis = Cut across { $axis }
section-flip = Keep the other side
section-offset = Position
section-azimuth = Turn
section-elevation = Tilt
digest-section-shown = Section plane at { $offset } mm
digest-section-hidden = Section closed
digest-all-tags-visibility = Set { $count ->
        [one] { $count } tag
       *[other] { $count } tags
    } to { $visibility }
digest-inverted-tags-visibility = Inverted visibility for { $count ->
        [one] { $count } tag
       *[other] { $count } tags
    }
digest-isolated-tag = Isolated “{ $name }” by updating { $count ->
        [one] { $count } tag
       *[other] { $count } tags
    }
digest-isolated-selected-tags = Isolated { $tags ->
        [one] { $tags } selected tag
       *[other] { $tags } selected tags
    } by updating { $count ->
        [one] { $count } tag
       *[other] { $count } tags
    }
digest-selected-matching-tags = Selected { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } across { $tags ->
        [one] { $tags } selected tag
       *[other] { $tags } selected tags
    }
digest-selected-all-tagged = Selected { $count ->
        [one] { $count } tagged occurrence
       *[other] { $count } tagged occurrences
    }
digest-hidden-selected-tags = Hid { $count } of { $tags ->
        [one] { $tags } selected tag
       *[other] { $tags } selected tags
    }
digest-shown-selected-tags = Showed { $count } of { $tags ->
        [one] { $tags } selected tag
       *[other] { $tags } selected tags
    }
digest-inverted-selected-tags = Inverted { $count ->
        [one] { $count } selected tag
       *[other] { $count } selected tags
    }
model-hide = Hide
model-hide-others = Hide others
model-unhide = Unhide
model-unhide-all = Unhide all
status-tool = Tool: { $tool }
status-selected = { $count } selected
status-selected-hidden = { $count } of them hidden
status-editing-group = editing group { $id }
status-editing-component = editing component { $id }
status-snap-on = snap on
status-snap-off = snap off
status-grid = grid { $step } mm
status-grid-hidden = grid hidden
status-ortho = ORTHO
command-ortho = Ortho: draw, move and drag grips only along an axis
digest-ortho-on = Ortho on: lines, moves and grips go only along an axis.
digest-ortho-off = Ortho off.
status-lineweights = LWT
command-lineweights = Lineweights: lines of drawings as wide as their weights, or in whole pixels
digest-lineweights-on = Lineweights shown: each line of a drawing is as wide as its weight.
digest-lineweights-off = Lineweights in whole pixels: thin lines one pixel, heavier ones wider.
status-refs-guaranteed = A0 refs: guaranteed
status-exact-current = exact: { $bodies ->
        [one] { $bodies } current body
       *[other] { $bodies } current bodies
    } / { $refs ->
        [one] { $refs } stable ref
       *[other] { $refs } stable refs
    }
status-exact-unavailable = exact: unavailable (proxy view)
file-export-project-drawings = Drawings (PDF, DXF, DWG)…
file-filter-svg = SVG drawing
file-filter-pdf = PDF drawing
file-filter-png = PNG image
presentation-title = Presentation image
presentation-save = Save image…
presentation-smoothed-less = Edges are smoothed with { $made } samples per pixel side instead of { $asked }: the image is too large for more.
presentation-background = Background
presentation-background-white = White
presentation-background-transparent = Transparent
presentation-background-color = Colour
presentation-size = Size
presentation-shadows = Soft shadows
presentation-corners = Shading in corners
presentation-outlines = Outlines of edges
presentation-dimensions = Overall dimensions
presentation-part-labels = Label parts with their names
presentation-opacity = Opacity of materials (100 % = opaque)
file-filter-dwg = DWG drawing (AutoCAD 2018)
file-filter-cnc-dxf-zip = CNC DXF drawings (ZIP)
drawings-view-plan = Floor plan, cut at { $height } mm
drawings-view-plan-storey = Floor plan of storey { $storey }, cut at { $height } mm
drawings-sheet-plan = Floor plan
drawings-sheet-plan-storey = Floor plan of storey { $storey }
drawings-sheet-sections = Sections
# The decimal separator of the level marks on the sections and elevations (+2.850).
drawings-sheet-decimal-separator = .
drawings-sheet-zero-altitude = = { $metres } m above sea level
drawings-sheet-date = { $year }-{ $month2 }-{ $day2 }
drawings-sheet-elevations = Elevations
drawings-sheet-situation = Site plan
drawings-sheet-openings = Windows and doors
drawings-openings-mark = Mark
drawings-openings-designation = Designation
drawings-openings-count = Count
drawings-mark-window = W{ $number }
drawings-mark-door = D{ $number }
drawings-sheet-shop = Shop drawing { $name }
drawings-shop-position = Pos.
drawings-shop-material = Material
drawings-shop-size = Size (mm)
drawings-shop-count = Count
drawings-shop-mirror-of = mirror of
drawings-sheet-cutting = Cutting plan { $material } { $section }
drawings-cutting-stock = { $number }: { $size } mm, { $used } % used
drawings-view-longitudinal = Longitudinal section
drawings-view-cross = Cross section
drawings-view-front = Front elevation
drawings-view-back = Rear elevation
drawings-view-left = Left elevation
drawings-view-right = Right elevation
drawings-view-facing-north = North elevation
drawings-view-facing-north-east = North-east elevation
drawings-view-facing-east = East elevation
drawings-view-facing-south-east = South-east elevation
drawings-view-facing-south = South elevation
drawings-view-facing-south-west = South-west elevation
drawings-view-facing-west = West elevation
drawings-view-facing-north-west = North-west elevation
drawings-sheet-north-letter = N
drawings-sheet-revision-index = Rev.
drawings-sheet-revision-date = Date
drawings-sheet-revision-change = Change
drawings-view-situation = Site plan
drawings-unavailable = There are no visible exact solids to draw yet; wait until the model is evaluated.
drawings-do-not-fit = At 1:{ $scale } the views do not fit an { $format } sheet; choose a coarser scale or a larger format.
drawings-revisions-do-not-fit = The revision table beside the title block holds the newest { $fit } of the { $revisions } revisions. Shorten what they say changed or leave out the oldest; no revision is left out of the sheets on its own.
drawings-title-value-does-not-fit = The { $field } value does not fit its title block cell even at 1.6 mm: { $lines ->
        [one] { $lines } line holds
       *[other] { $lines } lines hold
    } { $characters ->
        [one] { $characters } character
       *[other] { $characters } characters
    } of { $length }. Shorten it; the value is never cut short.
drawings-parts-not-evaluated = { $count ->
        [one] { $count } visible part has no exact solid, so the sheet would leave it out: { $parts }. Fix or hide it, or wait
       *[other] { $count } visible parts have no exact solid, so the sheet would leave them out: { $parts }. Fix or hide them, or wait
    } until the model is evaluated.
drawings-settings-unreadable = The title block and sheet format stored in the document cannot be read ({ $reason }); they are kept as they are. Fill in the title block again in Project drawings to replace them.
drawings-set-of-another-project = The drawing set listed in { $list } was exported from { $project }, not from this document, so none of its sheets is replaced. It has { $sheets ->
        [0] no sheets listed, so taking it over only writes this project's set there
        [one] { $sheets } sheet, { $names }: taking it over replaces it and deletes those beyond the last sheet of this project's set
       *[other] { $sheets } sheets, { $names }: taking it over replaces them and deletes those beyond the last sheet of this project's set
    }. Export to another folder or file name, or take the set over for this project.
drawings-set-of-an-unsaved-project = a project not saved
drawings-take-over-set = Take the set over and export
drawings-underlay-image-unreadable = The image of underlay { $name } cannot be read ({ $reason }), so the site plan would leave it out. Hide that underlay or import its image again, then export again.
drawings-part-bodies-unresolved = The bodies of { $part } do not resolve to one exact solid each ({ $reason }), so the sheet would leave it out. Give each extrusion its own body, or suppress one, then export again.
drawings-exact-results-unreadable = The exact solids of the document do not read ({ $reason }), so the sheets would draw none and put ±0,000 at 0. Evaluate the model again, then export again.
drawings-zero-level-not-found = The ground floor for ±0,000 was not found ({ $reason }); set the height.
drawings-zero-level-worker-stopped = its worker stopped
drawings-cosmetic-threads-failed = The modelled threads of { $part } cannot be drawn by ISO 6410 ({ $reason }); the sheet would show every edge of their helices. Export again, or switch the threads to cosmetic.
drawings-settings-unreadable-edit = The title block stored in the document cannot be read ({ $reason }). Any change made here replaces it.
drawings-underlay-unreadable = The lines of the shown underlay { $name } cannot be read ({ $reason }), so the plans would leave it out. Import the drawing again, or hide the underlay to draw the plans without it.
digest-exported-project-drawings = Project drawings ({ $sheets ->
        [one] { $sheets } sheet
       *[other] { $sheets } sheets
    } at 1:{ $scale }) were exported to { $path }
digest-exported-project-drawings-question-marks = Project drawings ({ $sheets ->
        [one] { $sheets } sheet
       *[other] { $sheets } sheets
    } at 1:{ $scale }) were exported to { $path }, but the sheet typeface lacks the characters { $characters }: the sheets print them as "?".
digest-exported-project-drawings-images-left-out = { $digest }. DXF and DWG sheets keep to lines, so they leave out the image underlays { $names }; export a PDF to print them.
error-export-project-drawings = Project drawings export to { $path } failed: { $reason }
digest-exported-drawing-sheet-dxf = Drawing sheet { $name } was exported to { $path } as DXF
digest-exported-drawing-sheet-dwg = Drawing sheet { $name } was exported to { $path } as DWG
error-export-drawing-sheet = Drawing sheet export to { $path } failed: { $reason }
window-project-drawings = Drawings
drawings-window-hint = The drawing shows the visible layers. The title block and the format are saved in the document.
drawings-format = Sheet format
drawings-format-auto = Automatic (smallest for 1:{ $scale })
drawings-language = Language of the drawings
drawings-language-auto = The window's language
drawings-coarsest-scale = Scale of the automatic format
drawings-plan-cut-height = Plan cut above the floor
drawings-zero-level = ±0.000 level
drawings-zero-level-ground = Ground floor ({ $height } mm)
drawings-storeys = Storeys
drawings-storeys-found = Found from the floors of the model; add the storeys when a layered floor or a ceiling under the joists misleads the plans and level marks: adding fills in the storeys found, to correct.
drawings-storey-row = Storey { $storey }: finished floor
drawings-storey-structural = structure
drawings-storey-add = Add a storey
drawings-storey-zero = ±0.000
drawings-storey-remove = Remove
drawings-storey-structure-above-floor = Storey { $storey } of the table has its structure at { $structural } mm above its finished floor at { $floor } mm, which lies on it. Correct the row; the drawings were not written.
drawings-storey-same-floor = Storey { $storey } of the table has the finished floor of storey { $other }, { $floor } mm: its plan would be drawn twice. Remove one of the rows; the drawings were not written.
drawings-storey-outside-model = Storey { $storey } of the table, its finished floor at { $floor } mm, lies under the model or over its top, so its plan would cut nothing. Correct or remove the row; the drawings were not written.
drawings-storey-thick-build-up = Storey { $storey } of the table has its finished floor at { $floor } mm, more than { $most } mm over its structure at { $structural } mm, which is a storey's height, not a floor build-up. Correct the row if the model is right.
drawings-storey-no-floor-in-model = Storey { $storey } of the table has its finished floor at { $floor } mm on its structure at { $structural } mm, but the model has no face to stand on (looking up, with no solid lying on it) from { $near } mm under the structure up to the floor, so the sheets mark the table's levels, not the model's. Correct the row if the model is right.
drawings-storey-not-in-table = The model has a storey on its floor at { $floor } mm that no row of the table covers, so it has no plan and ±0,000 may be on the wrong floor. Add a row for it if the model is right.
drawings-zero-altitude = ±0.000 above sea level
drawings-zero-altitude-none = Not written
drawings-north = North, ° counter-clockwise from +Y
drawings-north-none = Not given
drawings-revisions = Revisions
drawings-revisions-none = None yet; every sheet lists the revisions beside its title block, oldest at the bottom.
drawings-revision-add = Add a revision
drawings-revision-remove = Remove
drawings-export-pdf = Export PDF…
drawings-export-set-dxf = Export DXF (a file per sheet)…
drawings-export-set-dwg = Export DWG (a file per sheet)…
drawings-preview = Preview sheets
drawings-preview-again = Draw again
window-sheet-preview = Sheet preview
drawings-document-sheets = Drawing sheets of the document
drawings-document-sheets-hint = Exact views with hidden edges on their own layer, written as DXF or as DWG (AutoCAD 2018).
drawings-document-sheets-none = No drawing sheet yet. Make one with Preview drawing from selection in the ASSEMBLY section.
drawings-export-sheet-dxf = Export DXF…
drawings-export-sheet-dwg = Export DWG…
drawing-parts-list-mirrored = mirrored
drawing-parts-list-quantity = QTY
drawings-default-sheet = Project drawings
title-field-office = Prepared by
title-field-designer = Responsible designer
title-field-author = Drawn by
title-field-checked_by = Checked by
title-field-client = Client
title-field-project = Project
title-field-location = Location
title-field-drawing = Drawing
title-field-stage = Stage
title-field-date = Date
title-field-drawing_number = Drawing no.
title-field-job_number = Job no.
title-field-scale = Scale
title-field-format = Format
title-field-sheet = Sheet
