# Rule programs

A rule program describes a model as parameters and rules instead of a list of
finished pieces. It is written in [Starlark](https://github.com/bazelbuild/starlark/blob/master/spec.md),
a small deterministic subset of Python. Change one parameter and every part,
hole and groove that depends on it follows.

```python
W = param("width", 600, min = 300, max = 1200)
T = param("thickness", 18)

left   = board("carcass/left",   (T, 350, 720))
right  = board("carcass/right",  (T, 350, 720), at = (W - T, 0, 0))
bottom = board("carcass/bottom", (W - 2 * T, 350, T), at = (T, 0, 0))

for side in (left, right):
    dowels(bottom, side, dowel = "8x30", margin = 50)   # holes in both boards
```

The full example is [`examples/programs/cabinet.star`](../examples/programs/cabinet.star).

## Running a program

| Way | Command |
|---|---|
| Command line, no OCCT or GUI needed | `ketchup-program check cabinet.star --set width=700` |
| Quick check of a large program or an edited prelude, no build | `ketchup-program check house.star --summary --prelude crates/ketchup-program/library/prelude.star` (parts per layer, statics, issues grouped by kind); `--diff saved.json` lists what changed against a summary saved earlier; `--calculation sk` (or `cz`) prints the printable structural calculation as A4 HTML instead |
| Headless protocol | `program_check` (report only), `program_apply` (replace the document, one undo step) |
| Python SDK | `session.check_program(source, params={...})`, `session.program_document(source, ...)` |
| AI agent (MCP, `ketchup-app --mcp`) | `program` with `action=apply` in the open window; `action=docs` lists the library topics, `name=<topic>` returns one |

`ketchup-program check` exits with 0 when the program has no error-level issue and its
statics, if it has any, are verified; 1 for an error-level issue, a failing member or
joint or machining that misses a limit of `workshop()` no `accept_limit()` states as meant;
3 when nothing fails but a member or joint is not verified, machining is not checked against
the declared `workshop()` (`workshop_tools` in the summary names the parts, also those whose
`workshop()` gives no `min_wall`), a load reaches no
member (`statics_verdict` in the summary), a bought part's STEP file is not read
(`import_unread`) or a condition the program states is still open (`motion_unverified`,
`expectation_unverified`, `joint_unverified`, `free_space_unverified`: this command measures no
exact solids, the window and `program_check` do), while `ok` only says that no error was found; 2 when the program cannot be evaluated, when evaluating it and its
checks take longer than 60 s together (`time_limit`; the error names the usual causes,
loops and many parts close together, and what to change), or
not as asked: a `--set` name the program has no `param()` of is listed in
`unused_overrides` and said on stderr with the parameter it likely means, in any case
(`--set Snow_SK: the program has no parameter Snow_SK; did you mean snow_sk?`).

The CLI/headless run returns the report below. MCP apply/patch returns a concise
source diff, summary counts, bounded issue previews and `changes` (below). Retrieve complete
model-derived details with `program action=report expected=<stamp> section=...`:
`cut_list`, `hardware`, `machining`, `relations`, `changes`, or `issues`. Use `limit` (1–100,
default 50) and follow `next_offset` until null with the same stamp and section.
Cut-list pages have one row per part with `group`, `group_count`, material and
sorted dimensions; regroup by `group`. Machining pages have one operation per
row; regroup by `part`. This avoids truncating large nested lists. `basis=apply_report`
reuses the last apply report; `program_evaluation` after opening/undo is a fresh
program evaluation, not a native geometry check. Unverified is neither wrong nor passed.

`changes` compares the edited program with the last complete report before it (`since`):
`issues`, `relations` (contact, gap, overlap or joints of a pair) and `statics` (`carries`:
the first part rests on the second; the checks of `joint` and `member`). Each row says
`added`, `removed` or `changed` and holds what differs in `before` and `after`; `null` means
no such entry (parts over 20 mm apart have no relation). In a row of `issues` these are the sentences of the
issue; `measured_before` and `measured_after` are its numbers, as `measured` of the issue below, on each
side where one was measured. `gap_mm` and `depth_mm` are given
and compared to 0.001 mm, `area_mm2` of a contact, or of a part in its pocket, to 1 mm². A gap is that of the exact solids
once their check ended; `approx: true` marks a number read off the boxes of parts that are
not their boxes (a trim, a profile), and such a gap is the least one. `not_comparable` marks
a pair only one of the two reports measured on the exact solids, or neither did while the
edit changed one of its parts: how it sits now is unverified, even where both sides read the
same. So it does a part in a recess (`pocket`, `removed`, `joint`, or a `contact` or `gap` where one
part reaches into the box of the other, as in the groove of a profile or a `cut()`) with the same
numbers though the edit changed one of the two, where its `play` is missing or `play_unmeasured`.
`play` is the room of such a part in the recess: for each of its axes with a wall, `sides_mm` gives how
far it can go against `axis` and along it, to 0.001 mm, `null` where there is no wall within 20 mm. A block
with 0.1 mm around it whose pocket is made 2 mm wider goes from `[0.1, 0.1]` to `[1.1, 1.1]`. It is
read on lines in the middle, near the ends and 0.02 mm beside every corner of the two parts there, so a
rib on a part of a wall counts, and so do rounded or chamfered inner corners of an outline or a `cut()`: a
6 mm radius in the corners of a recess 2 mm wider all round leaves about 0.49 mm. What is thinner than
0.2 mm along a line beside a round or sloped face does not, and round walls are followed to about 0.002 mm.
`play_unmeasured: true` says that a wall may lie further off, or nearer between the lines (a slope along
none of the part's axes, a pin off the middle of its bore), that a finished edge there leaves material not
followed (along the floor of a cut, in a pocket, of a tool, between a side and a curve) or took off the very
place the room was read at, or that the solid is not followed there (swept, lofted, partly revolved or
imported). So it does an issue whose check one of the reports left open (`motion_unverified`,
`collision_unverified`, `snap_fit_not_evaluated`, `thermal_not_verified` and the like, as after opening or undo, when the
state before is known by its boxes only, or a motion blocked by one part and not settled for another): the row of
`motion_blocked` or `collision` has that open check on the other side,
or the open one stands alone where the other report found nothing. It may have been there before
the edit; `added` and `removed` are given where both reports settled the check, or a part of it
came or went (with a part of a `group()` deleted, those left must be known to touch: else they may be as far
apart as they were, and the row is not comparable unless a group still looks at them). So it does an issue of the `workshop()` checks (a thin wall, a tight corner, a missing or
short tool) that one of the reports could not make for the part, as after a `subtract()` on it or
without `min_wall`, or for the inner corners alone when no cutter gets in or reaches, or a finish of
one is not known: the other side says `not checked` and why. So it does an issue of a condition the
program states in only one of the two (`expect_motion()`, `expect_gap()` and the other `expect` functions, a
free space, a `joint()` whose parts are too far apart, `load_path()`, `snap_fit()`, a deleted
`thermal_check()`, a `group()` whose parts do not all touch that is deleted, split, made `kind="logical"` or
left by one of its parts), or that after the edit covers less of the travel, leaves the part out, asks for less or
allows a larger `max_gap`: deleting or easing a failing condition puts nothing right. A free space made smaller
is one of these while the part still stands in it as it was: `after` gives how far it would have to move and both
sizes. So is one as big that was moved or turned alone: `after` gives where it was and is. Where the side of a part
against it moved as it did, or all of a part as all of it did, as the stair it serves, it asks for as much and the issue is
`removed`; a part beside it that changed otherwise did not go with it. Of several free
spaces of one name each is compared with its own, and `after` names the tool body of one that is gone. So it does a failed `check()` that is not
made any more, also one made by a library helper: with `dowels()` or `arunda()` deleted,
`after` says that it is not called for these parts. With `connector()` deleted, or `anchor=` or a layer's
`hanger` from a `buildup()`, it says that `connector()` or `buildup()` does not make this check, and so it does
with the connector called a name whose geometry the library does not know: whether it fits is not checked. With `"sheet"` deleted from a layer, what it
found of the boards there, one too narrow or a joint with nothing under it, is not comparable either:
it lays no boards there and looks at none. Write `check(condition, ...)`, not `if bad: check(False, ...)`,
which reads as not made once the parts are put right. What a `check()` compares is not known: one whose own
limit was eased is `removed`. So it does an
issue whose limit the edit eased (a lower `min_wall`, a larger `corner_radius`, a `snap_fit()` no longer
`repeated`), even where the edit moved the machining too: whether the old limit is kept now is not
measured, and `after` gives both limits. So it does one the edit accepted with `accept_limit()`: `after`
gives the accepted value, the limit and the reason. So it does a `near_gap` that one of the two
programs states as meant (`expect_gap()`, a `joint()` with a `max_gap` of at most 1 mm) while the parts still
stand that close: that side gives the gap there and what states it; it is `removed` once the gap is
closed or 1 mm wide. So it does a `floating_part` that only one of the two programs declares held
(`grounded=True` on it, on its group or on what it stands on, or a `floor()` put under it): that side says what
holds it, or that nothing looked for floating parts there, as when no part is grounded or stands on the floor. It
is `removed` once the part rests on, or is joined to, one that was held before or came with the edit. So it does a
`collision` that only one of the two allows, in the volume of a `joint()` or as `alternatives()`: that side gives
how deep the parts overlap and what allows it, or `not checked` for parts that are not whole boxes. It is
`removed` once they are moved apart or into the volume the joint had already. So it does a `param()` value or
the position of a motion that only a wider range takes. A limit an edit raises brings what then fails as
`added`, and a drill or cutter that fits puts right what lacked it. So it does for `carries` when a report has `status: not_verified` there: whether that
support carries is not known (`missing` says why), so it is neither lost nor counted, and the
loads of the other supports are those without it. So too where what hangs from or leans on the
part that rests may not: its loads are those without it. And so where a load is not known (an
`area_load()` without a value, a material without a weight, a part whose load reaches no
member): the numbers leave it out, it was not taken away. And so where one of the two reports does
not look at the support though the parts were not moved apart: the part that rests is no
`load_path()` member there or is grounded, the one under it is neither a member nor a carrier nor on
the ground, or no loads are calculated. Loads that differ for that are `not_verified` too, also
under a part that is no member (the beam under a deck), and a `joint` or `member` check made with
them is `not_comparable`, with why in `missing`. `removed` is a support known to be gone; of a
`joint` or `member` it is a check no longer made.
`estimated` in `before` or `after` of a `carries` row says why `loads_n` there is only an assumed
share: supports side by side under one end of a member, or what stands under them. That the
support carries is known, how much it takes is not verified. Such a row with equal numbers is
`not_comparable`: the edit changed one of its parts, and the share may have moved.
A relation whose `joints` differ has the whole list on both sides: a joint that came or went, or
one of another kind, fastener, number of fasteners, `max_gap`, `bearing` or `axis`. Where the
fasteners sit and what a `rating` or `hardware` says are not compared there.
The answer shows the first 8 rows of each list, clashes, lost joints and lost contacts first; `counts` has the totals, `truncated` says rows
are left out, and `section=changes` pages them all. `state` is `compared`, `pending` while
the checks run, or `unknown` with the reason (a new document, a report cut short): unknown
never means unchanged. An answer without a comparison previews the first relations instead.
`incomplete` names the kinds of issues a report lists only up to a limit (over 100 near gaps or
collisions): their added or removed rows are given only where the lists prove them, while
`relations` still tells how each of those pairs sat before and after.

For a local edit, read `program action=read` (source only, no full part map), or
`mode=selection` for selected part lines and pick context. Selection lines include
two neighbours, not a dependency closure. Reuse already loaded context; request
`mode=source` only for missing dependencies (`mode=full` explicitly requests the old map).
Then send one `action=patch expected=<stamp> edits=[{"old":"...","new":"..."}]`.
All nonempty old texts must match once in the original source and must not overlap.
Stale, ambiguous or invalid patches leave the document unchanged. Patches retain
overrides, filename and program ownership, use normal validation, and publish one Undo step.

In a large program read only what you need: `mode=outline` lists the top-level `def`s,
`param(...)` lines and comment sections with their line numbers (a section reaches to `last`);
`lines=[first, last]`, `search=<text>` (ignoring case) or `part=<name>` return just those
numbered lines (at most 400 per answer; `truncated` says to read on). To change parameter
values only, send `action=set_params expected=<stamp> params={"width": 900}`: the current
source is applied again with those values, the other stored values stay, and an unknown
name is rejected with the list of declared parameters.

To try a change first, send the same `source`/`source_path` or `expected`+`edits` with
`action=check`. It plans the program on a copy of the document, builds the changed parts there
and runs the same exact check as apply, then answers like apply (`change`, `added`, `removed`,
report, `exact_collisions`) with `check_only: true`. Nothing is published: the source, the
model, the selection and the Undo history stay as they were.

A program that does not evaluate is rejected with `details.location`: `file`, `line` and
`column` (1-based) of the innermost place in your own program that led to the failure, an
`excerpt` of that line and two lines on each side from the evaluated text (after a patch,
the patched lines), and `call_stack` (each called `function` and where it was called).

Full report fields:
- `issues`: severity, kind, parts, message, location in mm, a hint, and
  `source_lines` (`first`/`last`) of the program lines that define the parts; `subject`
  names the condition, motion or free space, the same for its open and its settled issue;
  `measured` gives the number the check judged, so that no sentence has to be taken apart:
  `value` and `unit`, `required` with the `comparison` (`>=`, `<=`, `==`, `>`), the `value` and,
  of an `expect*` condition, the `tolerance` it has to keep to, and `bound` (`at_least`,
  `at_most`) where the value was read off the boxes or the thickness of the body and the solids
  may be off that way. 0.5 mm left where the workshop keeps 4 mm is
  `{"value": 0.5, "unit": "mm", "required": {"comparison": ">=", "value": 4.0}}`. It is given for
  the wall behind a blind hole (negative: how far the hole goes past the material), the depth of a
  through hole, every limit of `workshop()` (a missing drill has the hole's diameter and nothing
  required), `near_gap` (closed, the parts need not keep the 1 mm), `joint_without_contact`,
  `expectation_failed`, `motion_blocked`, a joint position out of its range,
  `free_space_occupied` (the shortest way the part has to move to be out of the space, at most 0
  allowed), `hole_outside_face` (how far the hole goes past the end of the face it goes past most,
  at most 0 allowed), `cutting_unplaced` of a bar (its length, at most the longest stock length;
  also in `unplaced` of the cutting plan), `anchorage_small` (the size of the anchorage across the
  member, at least the depth of the member), `declared_bracing_ignored` of a diaphragm that turns
  about its anchors (how far apart they hold it, at least the depth of the member; its other
  reasons have no number) and `param_out_of_range` (the value and the end of the range it
  passes, not rounded; `unit` is empty for a `param(unit="")`). Solids that overlap
  have the volume they share in mm³ and nothing required. Without `measured` nothing was measured
  or no one number tells it: an open check never has one, how deep two boxes overlap is in
  `relations`, loads have their numbers in their own list, a piece that fits no sheet has two
  sizes, which its `message` gives beside those of the stock, and a count refused for its
  fraction has its reason there. `thermal_requirement_failed` gives
  U (or R), or f_Rsi with the unit `1`, and `snap_fit_failed` the strain in %, when only that one
  fails; with two failed at once each is in the report section `thermal` or `snap_fit`;
- `relations`: how parts sit against each other, one entry per pair that
  touches, overlaps, is jointed, or is within 20 mm: `kind` `contact` (the
  touching `faces` of each part in its own frame and `area_mm2`), `touch`
  (edge or corner only), `overlap` (`depth_mm` and `status`: `subtracted`
  with `cut_in` naming the part that holds the socket and `depth_mm` how far
  the other reaches in at its deepest; `area_mm2` of a part in a recess is what it touches of
  the walls and the floor together, once the exact solids were measured; `removed`, `pocket`, `joint`,
  `collision`, `unverified`, `boxes_only`, `purchased_assembly`, `unchecked`
  when the collision check stopped listing pairs before this one,
  `alternatives` for two parts of `alternatives()`, of which only one is
  built) or `gap`
  (`gap_mm`); `direction`
  is the world unit vector from the first part towards the second; `joints`
  lists every joint declared between the two by `name`, with its `kind` and, where given,
  `fastener`, `fasteners` (how many places), `max_gap_mm`, `bearing` and `axis`; `approx` marks a pair measured on the box of a
  profile body or a cut part, whose `gap_mm` is then the least one. Report pages retrieve every relation.
- `params`: every parameter with its value, default and range;
- `bom.cut_list`: identical parts grouped by material and sorted dimensions;
- `bom.hardware`: fasteners from joints, e.g. `dowel 8x30: 8`;
- `bom.machining`: every hole and pocket per part, in face coordinates.

When the program itself is wrong, the interpreter error names the file, the
line and the cause and quotes the source.

A face or edge the user picks in the window on a program-owned part is
reported by the live `status` under `selected_context.program` in program
terms: `part`, `face` (`x-` ... `z+` on a box, `start`, `end` or a segment
name on a profile part, `null` for a face the program cannot name, e.g. a hole
wall), `on_face` (what `on(part, target, face=...)` takes), and the picked
point and outward normal in the part's frame and in the world. An edge gives
`edge`: the two faces that meet there, as `fillet`/`chamfer` `edges=` take.

A click in the window selects a whole group or component. `selected_context`
then has `selected_group_ids`, `selected_group_names` and `selected_group_id`
when it is one group, `open` with the names of the opened groups and
components, and `clicked`: the `name` of the part under the pointer and its
face in the same `program` terms, for "this face" of a closed group.

`selected_context.card` is what the window's card says about the part under the
pointer, or the one part selected: its `title` and `notes`, the `designation` a
bought part is ordered by (the window shows it in place of a missing title), and
`feature`, the body cut out of the part or joined to it, or the hole, pocket or cut, that made
the picked face or edge: `body` (its name or `id` in the program), `kind`
(`hole`, `through_hole`, `pocket`, `cut`, `removed_body`, `common_body` or
`joined_body`), `title` and `note`. Both are `null` when no `describe()` says
what it is for; the window then shows its kind and name and says so.
`feature` is `null` for a face of the part itself, also of what
`describe(..., whole=True)` said to be the part, or of several bodies at once.
`state` is `pending` while the descriptions are still being read and `failed`
when they cannot be. The card stays when an edit by hand detaches the program.

## Builtins (Rust, generic)

| Builtin | Purpose |
|---|---|
| `param(name, default, min=, max=, doc=, unit=, whole=)` | a number the caller can override; `whole=True` for a count or a switch, an int in the program even with a default written `3.0`, whose fraction stops the program at `param()`, naming the parameter. An override outside `min`/`max`, or one with a fraction (or of 1e9 or more) for a `whole=True` count, is not used: the program is built with the default and reports `param_out_of_range`, so a document saved before its program narrowed still opens. The window's field, MCP `set_params` and program `apply`/`check` with `overrides` refuse such a value outright; a default outside `min`/`max` is reported as `param_out_of_range` |
| `box(name, size, at=, material=, color=, attributes=)` | an axis-aligned part; `at` is its minimum corner. Every body (`box`, `extrude`, `revolve`, `sweep`, `loft`) takes `material=`, `color=` and `attributes=` (a dict of strings kept on the part; the library's `board(grain=)` stores `"grain"` there, and `"material:axis"`, the axis the cut list keeps its blank square to; an extrusion turned in its profile's plane needs that one to keep it) |
| `imported(name, file, part=, at=, material=, color=, attributes=, tags=, grounded=False)` | a part whose body is the STEP file `file` (`.step` or `.stp`), given relative to the folder of the program's own file and inside it (an absolute path, a drive or a `..` out of that folder is refused). `part=` takes one part of an assembly file, by its name or by the name of its placement there; without it the whole file. The file's origin and axes are the part's own, so `at=`, `move`, `rotate` and `place` move it like any part. The host reads the file after the evaluation, so the program does not know the body's size, and the part takes no operation (hole, pocket, cut, boolean) and is no tool: shape the parts it fits instead. Applied without the program's folder, a part takes the body the document holds for it only when that was read from the same path as the same `part=`; another path or part is refused until the program is applied from its file. Bought parts use the library's `purchased()` |
| `part_info(part)` | current `name`, `size`, `at`, `max` of a part |
| `face(part, name)`, `faces(part)`, `face_at(part, point)` | a flat or round face of any part in world: `kind`, `origin`, `normal`, `u`, `v`, `min`, `max`, `radius`, `center` |
| `hole(part, face, at=(u, v) or world=(x, y, z), diameter=, depth=, through=False, id=)` | a hole drilled along the face's inward normal; returns an operation reference for `joint_link` and `describe`; `face` is a name or a `face()` value; on a round face `at=(angle, v)` |
| `pocket(part, face, rect=(u0, v0, u1, v1), depth=, id=)` | a rectangular pocket in a flat face; may run off the face edges; returns an operation reference for `describe`, as `cut` does. Holes and pockets are operations like `cut` and `push_pull`: each is machined where the part is when the program writes it, in that order, and its `id` shares the part's operation names |
| `contact(a, b)` | where two parts touch: `axis`, `face_a`, `face_b`, `min`, `max`, or `None` |
| `joint(a, b, kind=, fasteners=, fastener=, volume=, max_gap=, name=, links=[], bearing=, rating=, hardware=, axis=)` | a declared connection; links explicitly associate operations and optional physical hardware; `hardware` {item: count} is what one connection is bought as when no rating counts it; sliding hardware (`kind="drawer slide"`, `"runner"` and their Slovak, Czech and German names) takes its world travel direction `axis=(x, y, z)` and holds a part up only when that lies level (within 0.5°), and never braces a member |
| `expect(name, terms=, op=, value=, tolerance=, unit=, hint=)` | a condition on the final model: a sum of `reach`/`distance`/`contact_area` measures compared with a value; the library's `expect_contact`, `expect_gap`, `expect_flush`, `expect_symmetric` and `expect_inside` are built on it |
| `expect_motion(motion, start=, end=, clearance=0, ignore=[], unchecked=[], name=, hint=)` | a condition on a named motion joint and its copies in instances: over the whole travel (by default its limits) the moving parts keep `clearance` mm to every other part of the program, shown or hidden, met within 0.01 mm (a pair of `alternatives()` is not checked, only listed); 0 lets a slide touch what it runs on but hit nothing; `ignore` names parts and groups that touch the moving ones by design: they may touch or come near, but running into one is `motion_blocked`; one let into the moving part as modelled may stay in it or leave it on the way, but more shared volume, or any in another place, is `motion_blocked` too (measured at every 1/32 of the travel; what fits the room it takes in the moving part, as a rail running on does, is let through). `unchecked` names those left out of the check, as not really there or giving way (a folding hinge arm); the result lists them, and in `touching_not_proven` each `ignore` pair measured at poses only or overlapping as modelled. A joint does not move a part: put what is fastened to the moving part in the `group()` the motion moves, or the motion stays `motion_unverified`. Every exact check of the program settles it |
| `extrude(name, profile=, distance=, at=, tool=)`, `revolve(name, profile=, axis=, angle=, at=, tool=)` | a closed profile in the local XY plane padded along local +z or turned about `axis` |
| `sweep(name, profile=, path=, bend=None, up=None, at=, tool=)`, `loft(name, sections=[(profile, z), ...], at=, tool=)` | a closed profile carried along a smooth path, or mitred at the sharp corners of a flat one given `up=` square to it; a solid through 2 to 16 stacked sections |
| `helix(radius=, pitch=, turns=, at=(0, 0, 0), axis=(0, 0, 1), start_angle=0, left=False)` | a sweep path; swept with `up=axis` the profile keeps its axial section on every turn, so a thread profile (`v_thread`, `trapezoid_thread`, `round_thread`) makes a thread |
| `fillet(part, edges=[[face_a, face_b], ...], radius=, name=)`, `chamfer(part, edges=, distance=, name=)`, `cut(part, profile=, depth=, name=, through=False)`, `push_pull(part, face=, distance=, name=)` (or `to=` instead of `distance=` on a cap of an extruded part: the part becomes that long between its caps, whatever made it as long so far) | operations on extruded and revolved parts |
| `shell(part, thickness=, open=[faces], name=)` | the part hollowed to walls `thickness` thick, open at the listed faces; the inner wall along face F is `<name>.F`. `open` lists at least one face, each once (a closed hollow is refused); `thickness` is under half the part's thinnest size; a lofted part opens at `start` and `end`, its first and last section, while a swept part has no named faces and is refused; `name` has no `#`, `,`, `(`, `)`, `.` or `:` |
| `subtract(part, tool, name=)`, `intersect(part, tool, name=)`, `union(part, other, name=)` | booleans in the order written. `union` needs the two to touch or overlap, refuses an `other` that has holes or pockets (drill and mill the joined part afterwards) and leaves one part: `other` is no longer a part of its own. A part holds at most 10 000 bodies through its booleans and its tools' booleans nest at most 32 deep, so cut from tool bodies rather than from parts that cut each other in turn |
| `copy(part, name)`, `mirror(part, axis="x", name=)` | an identical new part; the solid reflected across its own middle plane, faces keeping their names |
| `describe(part, title=, note=, whole=False)` | a readable name and what the part is for, shown under the part's name when it is selected, or clicked in a group or component, and in the Viewer, where `title` stands for the name. The search over the list of parts finds the part by both. The part keeps its name and ID, and neither text reaches the cut list. Give one or both; what is not given stays. Copies made afterwards carry them, so describe shared parts before `component()`. A body given to `subtract`, `intersect` or `union` is described the same way, before that call, which keeps it as it is then: a click on a wall of the slot, or on the lever, then shows its title and note under those of the part. A hole, a pocket and a cut are described by what they return, `describe(hole(...), title=, note=)`, as are the pocket of `groove` and `rabbet` and each hole of `hole_row`, while `pocket_shape`, `boss` and `countersunk_hole`, which return the part, take `title=` and `note=` themselves, as do `dowels` and `hinge` for the holes they drill (`plate_title=` and `plate_note=` for the mounting plates of `hinge`). A click on their wall, floor or rim, sharp or finished with `fillet` or `chamfer`, shows it, also in a body joined with `union` afterwards; so does a click into an opening that one sees through, closed all round or run out at the edge of the part, there up to the straight line between its ends: with nothing behind it selects the part the opening is in, else the part behind, and names the opening under it; of a body given to `subtract` or `intersect` only its shape and its own booleans are used, not its holes, pockets and cuts. Without a description the click shows what the feature is, its name and, for a hole, its size, and says that the program does not tell what it is for. A hole or another cut made by hand, in the window or by a connected AI, is told from the document in the same way: what it is, the size of a drilled hole, and that nothing describes its purpose. A part without a note says that too. `whole=True` says that everything cut out of the part and joined to it so far is the part itself, as the shank and the socket of a bolt: a click there shows the part alone, and what is cut or joined later is told as above. Given one operation, `describe(struct(part=, id=), whole=True)` with its `name=` or `id=`, it says so of that one; the ends `trim()` and `split()` make are the part itself this way, and a title or note given to that operation makes it told again. The bought parts of the library (`bolt`, `nut`, `washer`, the bearings, motors, guides and profiles) are made so, and one without a title is told by its designation, as `ISO 4017 M8x40`. Bodies that end flush share one flat face, and round ones of one radius and axis one wall: a click on it shows the one under the pointer. Where two of them overlap there, on an edge of that face and on a finished edge between two described bodies the click shows the part alone. A note typed in the window for one part replaces the program's for that part. All of these stay when an edit by hand detaches the program |
| `move(part, by=)`, `rotate(part, axis=, angle=, pivot=)`, `place(part, origin=, z=, x=)` | a shift by a world vector, a turn in degrees, a new frame of the part |
| `reach(part, direction)`, `material_along(part, point, direction, radius=0)`, `distance(a, b)`, `nearest(part, among=None)` | how far a part reaches along a world direction; mm of material from a point, cuts, pockets and booleans taken out, with `radius` the least on the axis and rim of a drill that wide (`None` if unknown); `distance`, `overlap`, `touching` and `direction` to another part or to the closest one (`None` without one), on each part's box in its own frame |
| `group(name, members, grounded=False)`, `add_to_group(group, members)`, `component(name, members)`, `instance(name, component, at=, x=, z=)`, `continue_part(part, was=)` | groups in the document tree, a shared assembly and its instances, a renamed part keeping its ID. `group(..., kind="logical")` groups parts only to be found, shown and hidden together (kerbs, doors, technology of a site) and is never checked for contact; an assembly group inside it still is. The default `kind="assembly"` reports members that do not touch. `add_to_group` puts parts or groups that are in no group yet into one declared before, until a `component()` takes it. `at`/`x`/`z` place the whole component about the program origin; `instance(name, component, matrix=[16 numbers])` instead takes any invertible affine map, row-major (scaled or mirrored block copies); a map that is not rigid needs members that are planar profiles without solid operations, joints or motion. A copied part is read as `"<instance>/<part>"` |
| `profile_part(name, points=[(x, y), ...], closed=False)` | a planar run of lines with no thickness, e.g. the outline of a room traced from a drawing: shown and snapped to, but not a solid, so never in the cut list, collisions or mass; `closed=True` adds the closing edge |
| `floor(z)`, `alternatives(tags)` | the support plane (z = 0 without it); tags that show the same thing in different detail, whose parts may overlap |
| `slide(axis, min, max)`, `rotate_motion(axis, min, max, pivot=)`, `assembly_step(motion, start=, end=)`, `tool_access(name, envelope=, motion=, start=, end=)` | a motion for `joint(kind="motion")` in mm or degrees; an insertion in source order; a tool envelope's approach, checked by the `assembly_path` and `tool_access` validators |
| `keep_clear(zone, name=, only=, ignore=[], hint=)`, `load_path(only=, carriers=[], fixed=[], name=, ignore=[], hint=)` | a zone no part may reach into; members that must pass their weight down (a part leaning on or hanging from them needs a `joint()` or a `fixed` tag) |
| `material_weight(material, source=, kg_m3=, kg_m2=)`, `weight_scope(tags)`, `weight_left_out(tags=None, reason=)`, `area_load(name, kind=, kn_m2=, on=[tags], projected=True, source=)` | self weight and area loads in kN/m² on the load-path members; `weight_left_out` says why the own weight of members and the parts resting on them (without tags: of all) that `self_weight()` does not cover is not counted, e.g. that a declared load holds it |
| `material_hatch(material, hatch)` | the hatch of the drawing library the cuts of a material are drawn with on the plans and sections: `solid timber`, `glulam`, `CLT`, `OSB`, `gypsum board`, `gypsum fibre board`, `wood fibre board`, `mineral wool` (the zigzag across its layer), `EPS`, `XPS`, `concrete`, `reinforced concrete`, `masonry`, `gravel`, `soil`, `timber frame` (a framed wall, floor or roof drawn as one block), `particle board`, `glass`, `upholstery`, `steel` (solid black) or `membrane` (one heavy line). A material named as a hatch, or as the library knows it (`C24`, `KVH C24`, `GL24h`, `BSH GL24h`, `OSB 3`), takes that hatch without it; any other material keeps a darker shade of its colour |
| `site(country, municipality=, altitude=, snow_zone=, sk=, source=)` | the building site, "SK" or "CZ": `.sk` the snow load on the ground from the national annex map (a Czech `snow_zone`, a Slovak `snow_zone` 1–5 with `altitude` by STN EN 1991-1-3/NA1 table NA.1, else `sk=` with `source=`), `.source`; altitude above 1000 m gives snow psi0 0.7; the design basis names it |
| `thermal_check(name, layers=, element=, theta_e=None, theta_i=None, phi_i=None, phi_e=None, monthly_climate=None)` | Checks a build-up (`buildup()` layers, inside first, with `lambda` or `r` and `mu` or `sd`, a framed layer's `infill_lambda`, `infill_mu`; layers from a `ventilated` one outward left out) as `element` (wall, steep_roof, roof, floor_over_exterior, ceiling_under_unheated, floor_on_ground). Returns `.u`, `.r`. The `thermal` report (report section `thermal`) compares U (EN ISO 6946) with the Slovak STN 73 0540-2 or Czech CSN 73 0540-2 requirement selected by `site()`, given as text in `requirement` and as numbers in `limit` (`quantity` U or R, `comparison`, `value`, `unit`), and gives `theta_si_c` (°C, R_si = 0.25 m²K/W for mould) and f_Rsi. Winter condensation needs both temperatures (°C) and both relative humidities (%); omitted values leave it `not_verified`. Optional `monthly_climate` takes 12 dictionaries in calendar order, each with `month` (1–12), `theta_i`, `theta_e` (°C), `phi_i`, `phi_e` (0–100 %). Separate from winter, `annual_balance` reports `calculated` for one condensing interface in homogeneous unventilated layers above ground. `after_layer` counts layers from inside. Its 12 `months` start dry at the first condensing month after the longest non-condensing interval (non-leap year). Each gives `month`, signed `change_mg_m2` and end stock `stored_mg_m2`; the last stock is retained, not reset. Missing inputs or unsupported cases (including no unique plane or no dry interval) give `not_verified` with a reason. This is not a compliance verdict. |
| `text(name, value, at=, height_mm=2.5, tags=)`, `dim(name, a, b, offset_mm=0, height_mm=2.5, tags=)`, `leader(name, value, point=, at=, height_mm=2.5, tags=)`, `polyline(name, points, closed=False, tags=)` | drawing annotations, no parts (never in the cut list, collisions, mass or takeoff): a text at a point, a dimension whose value Kečup measures between two points, an arrow from a point to a text, drawn lines; text height in mm on paper, the dimension offset in model mm; the library's `chain_dim(name, points, offset_mm=)` dimensions neighbouring points |
| `timber_strength(material, strength_class=, service_class=, glulam=, fm_k=, fv_k=, fc0_k=, fc90_k=, e0_mean=, e0_05=, source=, rho_k=, product=)` | the EC5 characteristic values in N/mm² of one material, behind the library's `timber_design`; `product` (solid, glulam, lvl, plywood, osb2, osb3, osb4, particleboard_p5/p6/p7) picks its kmod, kdef and gamma_M; without it (and not `glulam`) the material's members are not verified |
| `stock(material, lengths=None, sheets=None, kerf=0, trim=0, along=None)` | the stock lengths (bars) or sheets the made parts of a material are cut from, behind the library's `bar_stock` and `sheet_stock` and report section `cutting`. `along` declares which part attribute names the local axis (`"x"`, `"y"`) that runs along a sheet's length, e.g. the library's `"grain"`; for parts of that material only that attribute keeps the blank square to the axis, so name a direction attribute, never one such as `grid` |
| `workshop(drills=None, cutters=None, depth_ratio=None, corner_radius=None, min_wall=None, materials=None)` | the tools the made parts are checked against, as `(diameter, reach)` or bare diameters with `depth_ratio`; `corner_radius` is the radius accepted in sharp inner corners, `min_wall` the least material beside and under machining (without it `tools.walls` lists the machined parts as not verified), `materials` the materials these tools make. Without it no tool warning is given and report section `machining` says `tools.state = "not_verified"`, as it does for a part changed by `subtract()`, `intersect()`, `union()`, `shell()` or `push_pull()`, whose recesses are not checked, for a body that is no extrusion, and for an outline that turns inwards along more than any cutter reaches. A slot, notch or inner corner drawn in the profile of `extrude()` is checked as the same `cut()` is, under the name `own outline`; an outline that only bulges out is not checked. An inner corner is read as `fillet()` or `chamfer()` leaves it; beside a curve, or named by one piece (`a#1`) of a side, it is not worked out and the part is `not_verified` |
| `accept_limit(part, operations, kind=, value=, reason=, side=None, face=None)` | states one miss of a `workshop()` limit as meant and keeps the limit for everything else: `operations` is the id or name of the operation, or the two a wall stands between, `kind` the warning, `value` the worst measured value accepted in mm, `side` `"beside"` or `"under"` for a `wall_too_thin` at one operation, `face` the face of the part that wall ends at, or the sides it stands between: two of one operation, as `"segment4 and segment6"`, or one of each of two operations, as `"b.u_max and u.segment4"`. Without `face` only the thinnest wall on that side, or between those two operations, is accepted, and the others are still reported. The warning's hint gives the call. Sides without a name are numbered along the profile, so an edit that adds one renumbers those after it: name the sides of a profile whose walls are accepted. A worse value is reported again |
| `snap_fit(name, part, root=, tip=, bend=, deflection=, opening_deflection=None, opening_at=None, repeated=True, layers=None)` | marks a tongue of a 3D-printed part and checks that it can be snapped in and opened without breaking. `root` is a point on its surface where it leaves the body, in the middle of its width, `tip` the tip of its tooth, `bend` the direction the tip gives way in, by `deflection` mm; it is opened by `opening_deflection` (else as far) with a force at `opening_at` (else the tip). `repeated=False` is a tongue snapped in once. `layers` is the direction the layers are stacked in. The section is measured on the real part and bent by plane finite elements. Report section `snap_fit` gives the strain, and for each plastic with known values (PC-FR, PC, PETG HF, ASA, along the layers and across them, from their data sheets) the status `pass`, `fail` or `breaks`, the margin and the force, for snapping in and opening apart. The plastic of the part (`material=`) decides the verdict; what is not known leaves it `not_evaluated`. The deflection is not derived from the assembly path |
| `price(item, value, per, currency=None, source=None)` | the unit price of a material (per `m3`, `m2`, `m`, `piece`), a bought item (`piece`), a bar grade (`kg`, `m`, `piece`) or a machining operation (`operation`), behind the library's `price_list` and report section `quote` |

A box's faces are `x-`, `x+`, `y-`, `y+`, `z-` and `z+` in the part's own
frame; their coordinates `(u, v)` are measured from the part's minimum corner:
z faces use (x, y), x faces use (y, z) and y faces use (x, z). A box is an
extrusion like any other: the rectangle `y-`, `x+`, `y+`, `x-` padded from cap
`z-` to cap `z+`. An extruded or revolved profile has `start`, `end` and its
segment names; a flat side's u runs forward along its dominant axis, which is
what measures a box's sides from its minimum corner. A boolean leaves
`<operation>.<tool face>`. `face()` gives each face's frame, and faces follow
`push_pull`, `mirror`, `rotate` and `place`, so holes and pockets work in any
order with them.

## Exact drawing sheets

`drawing_sheet(name, source=part_name, hole_callouts=False)` declares a sheet of one
existing program part. `sheet_annotation(name, sheet=sheet_name, view="front", mark={...})`
adds a typed mark to an already declared sheet. Names are unique per sheet. The library
helpers in topic `sheet_annotations` provide the mark dictionaries and their defaults:

- `sheet_angular(name, sheet, view, lines, arc_radius_page_mm=8, tolerance=None)`:
  two visible line selectors and an arc radius in paper millimetres.
- `sheet_radius(name, sheet, view, circle, leader_angle_degrees=45, offset_page_mm=8, tolerance=None)`
  and `sheet_diameter(name, sheet, view, circle, leader_angle_degrees=45, offset_page_mm=8, tolerance=None)`:
  one exact circular-edge selector, a leader angle and a paper offset.
- `sheet_datum(name, sheet, view, line, label, offset_page_mm=[0, -8])`:
  a datum symbol attached to one visible line.
- `sheet_feature_control_frame(name, sheet, view, line, characteristic, tolerance_mm, offset_page_mm=[10, -12], datum_labels=[], diameter_zone=False, material_condition="None")`:
  a GD&T frame, e.g. `characteristic="flatness"` or `"position"`. Referenced datum
  labels must exist on the sheet; material condition is `"None"`, `"MaximumMaterial"`
  or `"LeastMaterial"`. This declares a tolerance, not a geometric conformance check.

Line selectors are `{"direction": [dx, dy], "through_mm": [x, y]}`; circle selectors
are `{"center_mm": [x, y], "radius_mm": r}`. Coordinates are model millimetres in the
projected view, not paper coordinates. A selector must match exactly one edge; for
parallel lines, choose a point on the intended segment. `view` is `front`, `top`,
`right`, `back`, `bottom` or `left`. Dimension `tolerance` is a symmetric deviation
in degrees for angular dimensions and millimetres for radius/diameter dimensions.

```python
box("bracket", (40, 30, 10))
drawing_sheet("Detail", source="bracket")
sheet_datum("base", sheet="Detail", view="front",
    line={"direction": [1, 0], "through_mm": [20, 0]}, label="A")
sheet_angular("corner", sheet="Detail", view="front",
    lines=[{"direction": [1, 0], "through_mm": [20, 0]},
           {"direction": [0, 1], "through_mm": [0, 5]}], tolerance=0.5)
```

`hole_callouts=True` groups equal intact circular Pad/Boolean cuts and cosmetic
metric threads, including quantities such as `4×`. Depth is the finished cylinder's
axial span, not cutter travel or proof of a blind/through hole. Each callout has a
leader to one of its holes in a sheet view that shows the hole as a circle; holes no
view shows that way are refused. The text is read from the finished exact faces:
through or a flat or drilled bottom, counterbores, a countersink, and a cosmetic or
modeled thread (called out like a cosmetic one). Threads require sufficient
blind-hole runout; a hole whose wall another cut breaks, that widens below its entry
or that has two threads, and unsupported cut provenance, are refused with the cut's
name and the reason rather than silently omitted. Reapplying the program
regenerates its sheets; removing a declaration removes its sheet. Manual sheets are
preserved and ambiguous name collisions are refused. Geometry and sheets publish in
one Undo step and survive Save/Open. Export the resulting sheet as SVG, DXF or PDF
from Drawings or MCP `file action=export_drawings` with its `sheet_id`.

## Library (Starlark, `crates/ketchup-program/library/prelude.star`)

`board`, `dowels`, `groove`, `rabbet`, `hole_row`, `spread`, `divide`, `sum`,
`round_to`, and the `DOWELS` table. New joinery, hardware or product types are
added here, never in Rust (see `AGENTS.md`).

`dowels(a, b, dowel="8x35", clearance=1.5, rest=6)` sizes each hole by the
part it enters: a hole never comes nearer the far side than `rest` or a third
of the thickness, so the face of an 18 mm board takes 12 mm. When one part
cannot take half the dowel, it gets what it can and the other part (drilled
into its edge) the rest, every hole `clearance` deeper than its dowel end
(8x35 side to shelf: 12 mm + 26 mm). Parts that cannot hold the dowel report
both parts' limits without aborting the model. A missing contact or impossible base row returns no centres, holes or hardware; correct the reported problem rather than treating the missing join as successful. An explicit row `offset` retains the requested centres and reports unsafe clearance instead of clamping them.

`timber_design(materials, service_class=1, classes=TIMBER_CLASSES)` checks every
`load_path()` member of the named materials after EN 1995-1-1 (EC5), e.g.
`{"KVH C24": "C24"}`; `TIMBER_CLASSES` holds C16, C24 (EN 338:2016), GL24h and
GL28h (EN 14080:2013). Report section `design.members` gives each member's checks
(bending, lateral_torsional, shear, shear_notch, deflection_inst, deflection_fin,
bearing and buckling of columns) with their utilization and `pass`, `fail` or
`not_verified` when an input is missing. Lateral torsional buckling counts only
parts that hold the compressed edge (the top under sagging, the bottom under
hogging), bear on a part declared `grounded=True` beside the beam (across it,
beyond its side) and are fastened to both by `joint()`;
`loads.members[].braced_by` lists them. A grounded part must be stiff sideways
(a wall, not a hinged stud). A joint's `kind` is read against a closed catalogue
in English, Slovak, Czech and German (`ketchup-program/src/joint_kind.rs`), in any
case, with `_` and `-` read as spaces, by its leading words, so a side, size or
product after them counts as it does (`vrut 6x120`, `Schraube links`, `Arunda 80 B`;
one character alone after a kind, as `screw y` or `screw ½`, is no size). Kinds such
as `none`, `contact`, `friction`, `unfastened`, `loose`, `free`, `rests`, `volne`,
`kontakt`, `dotyk`, `lose`, `frei`, `nichts` or `contact adhesive` fasten nothing;
when a kind starts with words of both catalogues (`lose Schraube`), it fastens
nothing. Kinds such as `screw`, `hanger`, `structural adhesive`, `vrut`, `spojka` or
`Balkenschuh` fasten; `glue`, `adhesive` or `lepidlo` alone say no structural
adhesive (EN 1995-1-1 3.6) and are unknown. A kind of neither is
taken to fasten and reported as `joint_kind_unknown`, and every check standing on
it (the members it joins or braces, its joint check) is `not_verified`. A load
path's `fixed` tag passes weight but braces nothing. A joint's `kind` may not be
empty; one of five letters or more that reads like a slip of a kind fastening
nothing (`contcat`, `contacts`) fastens and is reported as `joint_kind_doubtful`.
A brace holds the beam only when its material has a timber strength class
(`timber_design` or `timber_strength`, OSB with `product="osb3"`); one of mineral
wool or any undeclared material holds nothing, and the not-verified reason names
it. `design.members[].bracing` gives, for each edge something braces, what each
brace must take after EN 1995-1-1 9.2.5.2: `axial_n` = (1 - kcrit) M_d / h with
kcrit of the beam unbraced, `force_n` = N_d / 60 (solid timber) or / 80 (glulam)
and `stiffness_n_mm` = 4 N_d / a over the longest free stretch. The braces, their
anchorage and their fasteners are not checked against it, nor a bracing of
several members (9.2.5.3); the design basis says so.
Two declarations say what the geometry cannot. `diaphragm(sheets,
anchored_to=[...])` makes sheets (parts or tags), such as a deck screwed only to
its joists, one stiff plane anchored to grounded parts: when every anchor is
declared grounded and fastened where it touches one of the sheets, each sheet that
reaches an anchor through sheets fastened to each other where they touch (sheets that only touch, as a loose board over a butt joint, hold nothing; a contact ties them only under a fastener the joint names or, when it names none, as long as the thinner sheet is thick and half as wide) holds the members it is
fastened to on the edge it lies on. It holds a member only where an anchor holds
it across the member beyond its side, at places farther apart than the member is
deep (a joint naming no fasteners holds along its whole contact); a diaphragm
anchored in line with a member, on its own posts or at one small pin holds
nothing of it, nor of a member named among its own sheets. `brace(members, by=[...], edge="top",
spacing=None)` says which edge the parts `by` hold where they touch each member
(a lath on a beam's side nearer its middle than that edge holds no edge, declared or not), every `spacing`
mm (at least 10) along the contact or at the joint's fasteners there. Where the
geometry reads the other edge (a lath under the beam), that edge holds. Each
brace must still be fastened to the member and anchored: declared grounded and
reaching across the member beyond its side, mostly beside its width (a grounded
block on its top, even a little wider than it, sways with it), a sheet of a diaphragm that holds the member, or fastened to a grounded
part where they touch and across the member beyond its side. A declaration the geometry contradicts or
that holds nothing is reported as `declared_bracing_ignored` with the reason; a
joint of an unknown kind anywhere from the member through its braces to the
ground leaves the member not verified. A part's `"length_axis"` attribute names
the local axis its grain runs along (`"x"`, `"y"` or `"z"`, another value is
refused); one naming an axis ten times shorter than the part's longest side, or
one across which the part's bearings lie farther apart than the part is long
along it, leaves it not verified.
A brace anchored to a grounded part smaller across the member than the member
is deep, through a diaphragm too, is reported as `anchorage_small` and leaves the
member not verified. An anchorage holds only standing on the ground by a path
of its own: parts touching face to face (not at an edge or a corner) from it to
a grounded part standing on the floor, through no `load_path()` member, the
brace or the diaphragm's own sheets, each part on the way as deep across the
member as the member and none of them, the anchorage and the grounded part
included, slender: a bar no longer, a flat part (at least four times as wide as
thick) no wider, than 60 times its thinnest side. A free part on the floor, a
grounded rod, a nub, a second beam on its
posts or a part resting on the member is no ground, and a grounded part
standing on nothing modelled holds nothing, saying so. A brace holds the beam at its
joint's `fasteners` that lie where the two parts touch, in any of their contacts
and no deeper from it than the thinner part is thick (others hold nothing and are
reported as `fastener_off_contact`, those of hardware only in neither part), or at the middle of each place they
touch when the joint names none; a `bearing=True` joint holds nothing sideways
where its parts do not touch, and carries nothing where their finished solids are
further apart than its `max_gap` (`not_verified` where a cut or shape there is not
followed).
Sheathing or a deck fastened only to the beams braces nothing, so a usual floor
of joists under a screwed deck is `not_verified` for lateral torsional buckling
until a diaphragm can be declared. It is a computed check, not an authorized structural design.

`connector(a, b, fastener, ratings=None, fasteners=None, name=None)` joins two
parts with a bought connector rated from the catalogue `CONNECTOR_RATINGS`
(joist hangers, angle brackets, characteristic for C24): a rating with
`load_n` hangs `a` on `b` (a bearing joint for `load_path` and the joint
check), one without holds `a` down against lifting. A fastener without a rating
is refused. `connector_ratings({name: connector_rating(...) or None})` lays the
program's own ratings (another maker, a different nailing) over the catalogue
and is passed as `ratings=` to `connector()`, `connector_rating_of()` and
`buildup()`.

`buildup(name, origin, along, up, length, layers, height=, top=, openings=[],
tags=[], anchor=None)` builds a layered panel (a framed wall, floor or roof)
from a list of layer dicts with `"name"`, `"thickness"`, `"material"`,
`"color"` and `"tags"`. A framed layer adds `"spacing"`, `"stud"`, `"header"`,
`"infill"`, `"noggins"` and in a floor or roof `"hanger"`. A sheet layer is cut
around the openings, and its `"sheet": (u, v)` (the board size, e.g. `(1250,
2500)` for upright OSB) also cuts it into boards: joints running along v on
stud centres of the nearest framed layer, and along u every board height (`"tongue_and_groove": True`
says that the boards need nothing behind those). Its `"grain":
"u"` or `"v"` gives every piece the `grain` attribute that `sheet_stock(grain=True)`
keeps along the sheet. `"role"` and `"infill_role"` change the fabrication
roles below. Topic `buildup` lists every key.

`bar_stock(material, lengths, kerf=4, trim=0)` and `sheet_stock(material,
sheets, kerf=4, trim=10, grain=False)` declare what a material's made parts are
cut from. A part's blank is the box it is cut from: an extrusion's is the
smallest rectangle around its profile times its depth, so a sloping plate is
cut from a plank along its slope. Report section `cutting` (`bom.cutting`) then lays them out: lengths
on bars per cross-section, rectangles guillotine-packed on sheets per thickness
(`grain=True` keeps a part's grain along the sheet; a piece as long or as wide
as a stock sheet, like a buildup layer's whole board, keeps the sheet's factory
edges there instead of losing the trim, and a piece as long as a stock bar keeps
the bar's factory ends), each bar or sheet shrunk to
the smallest stock size holding its pieces, with used percent, offcuts and the
pieces no stock holds and why. It is a heuristic, not a proven optimum. The
drawing set draws every plan and the takeoff window exports it as CSV or XLSX.

`price_list({item: (value, per), ...}, currency=, source=)` declares unit
prices; Kečup has none of its own. Report section `quote` (`bom.quote`) prices
what the bill of materials counts: a material by its blanks, or by the bars and
sheets its cutting plan uses when it has stock; bought items per piece; bar
grades per kg, m or piece; machining operations per operation. Each line has
quantity, unit, unit price and amount, then the total. Anything counted without
a price, or priced in a unit it is not counted in, is listed under `unpriced`
and left out of the total, and `unused_prices` names prices that matched
nothing. The takeoff window exports the quote as CSV or XLSX.
[`examples/programs/sheathed-wall.star`](../examples/programs/sheathed-wall.star)
cuts a wall's studs and its OSB boards (`"sheet"`) from declared stock, hangs a
joist on a catalogued SAE380 hanger with `connector()` and prices it all.

CNC DXF: every made flat part in the production scope (fabrication role
`MANUFACTURED_ITEM`, an extrusion such as `board()` or a buildup sheet piece) is
drawn as one AutoCAD R12 DXF, ASCII without blocks, in mm from (0, 0): a box seen
on its largest face, any other profile along its extrusion, in the frame its
woodWOP program lays it in (x along the longer side; a part drilled or pocketed
only from below turned underside up). Layers: `CONTOUR`
the outline (arcs as arcs), `CUTOUT` a `cut(through=True)` or a pocket or cut as
deep as the part, `DRILL_D8_Z12` a hole
8 across and 12 deep from the face seen (a through hole, or one as deep as the
part or deeper, as deep as the part),
`DRILL_D8_Z12_BOTTOM` from the face below, `HDRILL_D8_Z30_H9` a hole into an edge
drawn as a line, its axis 9 above the face below, `TAP_M6X1_Z8` the thread of a
tapped hole, size, pitch and depth, on the same circle (`_BOTTOM` from below;
`HTAP_M6X1_Z8_H9` in an edge hole), `POCKET_Z5` a pocket or blind
cut 5 deep (`_BOTTOM` from below) and `PART_NAME` the name (accents as
`\U+XXXX`); every part says on `SETUP_NOTE`, as its woodWOP label does, that X
and Y are measured from its finished edge, edge banding included, its size not
reduced by the banding; a part laid underside up (drilled or pocketed from below
only) also says there that it is turned about its long edge, X staying, and marks on
`SETUP_EDGE`, which nothing machines, the edge and corner it is laid by: the
long edge facing back in the model, else up, else right, as its woodWOP label
and setup drawing mark it; a decimal point in a layer is `_` (`DRILL_D4_5_Z10`). A part with a
boolean, mirror, shell, face offset or edge finish, a slanted hole or a pocket in
an edge is listed as not drawn with the reason. The takeoff window exports all
drawings and `parts.csv` as one ZIP; MCP report section `cnc_dxf` pages them.

`distribute(parts, a, b, face=None)` spaces several parts between `a` and `b`
with equal clear gaps (two shelves between bottom and top make three equal
compartments) and returns the gap; parts that do not fit fail with the numbers.

`hinge(door, side, count=None, ...)` hangs a door (inset or overlay) on
concealed 35 mm cup hinges: cups in the door's inner face 4 mm from the hinge
edge, two mounting-plate holes per hinge in the side's inner face 37 mm behind
the door and 32 mm apart, and a `hinge` joint whose `max_gap` covers the
reveal, so the door is carried and not floating. The count follows the door
height (2 up to 900 mm, 3 to 1600, 4 to 2000, then 5); a door further than
`max_gap` (4 mm) from the side is refused with the distance. Each cup and its two plate holes are explicitly linked to their hinge; `dowels()` likewise links both mating holes. Generic `joint(..., links=[joint_link([operation_refs], hardware=[parts])])` records ownership without inventing it from proximity. Delete or replace the generating helper through a source patch to regenerate only its holes; deleting a metadata-only declaration does not erase independent machining. Pick context distinguishes linked solid hardware from catalog metadata. A surface not matched to supported drilling reports `machining_provenance.state=not_identified`, not an inferred owner or a claim that no cut exists.

`nut(name, size, norm="ISO 4032")` (also `DIN 934`, `ISO 7040`, `DIN 6334`),
`washer(name, size)` (ISO 7089), `bolt(name, size, length, norm="ISO 4017")`
(also `ISO 4014`, `ISO 4762`) and `threaded_rod(name, size, length)` (DIN 975)
place a simplified steel body, seated at `at` along `axis`, with `designation`
(e.g. `ISO 4017 M8x40`), `standard`, `mass_basis` and `source`; they are bought,
so report section `hardware` lists them and the cut list does not.
A size or bolt length the norm does not have is refused with the valid ones;
`bolt_lengths(size, norm)` lists the lengths. An ISO 4014 bolt is threaded only
`bolt_thread_length(size, length, norm)` from its tip (b = 2d + 6, 2d + 12 or
2d + 25 by length; M8x80: 22 mm), the rest is a plain shank of diameter d; the
view, the drawing, the modelled thread and the tapped-hole check take only that
length. ISO 4017 is threaded to the head. The dimensions come from public
catalogues, not from the text of the standards; a value of one size that only
one catalogue gives is named in that part's `source`. `rebar(name, diameter,
length)` places a straight B500B bar (EN 10080, Ø6–Ø40) as a plain cylinder of
the nominal diameter, with `grade`, `diameter_mm`, `shape` and `cut_length_mm`.
Bars are ordered as pieces of a length and shape, not by weight: any part with
`cut_length_mm` is in report section `bar_schedule` (the cutting and bending
schedule: position, diameter, grade, shape, cut length, count, total length and
the mass derived from `mass_kg`, Ø12 × 1000 mm = 0.888 kg, which the window's
mass of the solid equals), not in the hardware list or the cut list.
The parts get no holes by themselves: drill them a little wider than the shank
and subtract a bar or rod cast into concrete from the concrete.
[`examples/programs/anchored-beam.star`](../examples/programs/anchored-beam.star)
anchors a timber beam to a reinforced footing with threaded rods, washers, nuts
and bolts.

`bearing_dimensions(designation)` supplies the published mounting dimensions of
the deep-groove ball bearing series 60 and 62 from `6000`/`6200` (10 mm bore) to
`6012`/`6212` (60 mm bore), with bore, outside diameter and width in
millimetres, the `maker` whose catalogue gives them (SKF product pages for
`6000`, `6001`, `6004`, `6201` and `6204`, the NSK bearing tables for the rest)
and the catalogue URL and page in `source`. The BOM item is the maker and
designation, for example `NSK 6206`. Unlisted designations are refused as **not specified**; ball
diameter and count remain `None`, not estimated from the outside dimensions.
`bearing_envelope(name, designation, at=(0,0,0), axis=(0,0,1), tags=None)`
creates an exact annular **mounting envelope**, seated at `at` along `axis`.
It is a purchased item with its source and geometry limitation in the BOM,
not a detailed bearing, material-volume model, mass estimate or load rating.
Use `component("bearing unit", [bearing_envelope("body", "6204")])` and
`instance()` for repeated placements. Raceway, cage, ball and chamfer geometry
are not specified by this library; use a supplier model when they are needed.

`purchased(name, step, article, supplier, at=(0,0,0), z=(0,0,1), x=(1,0,0),
part=None, qty=1, tags=None)` places a supplier's STEP model (a hinge, a
runner, a push-to-open unit) as a bought part. `step` follows the rules of
`imported()`: relative to the folder of the program's file and inside it. The
file's origin goes to `at`, its z axis along `z` and its x axis along `x`, so
the part follows the parameters it is placed by. `part=` takes one part of an
assembly file by its name or by the name of its placement in the assembly, and
sits where that assembly places it. The part is listed in `bom.hardware` as
`"<supplier> <article>"` with `article` and `supplier` attributes, counted once
per call (`qty` pieces), so five calls with one article are one row of 5; it is
never in the cut list, CNC or BTLx output. An empty `article` or `supplier`, or
a `qty` below 1 or above 2147483647, stops the program. On apply the host reads each file once,
however many parts use it; a file it cannot read stops the apply with
`program_import_failed` naming the part, the file and why. Applying by source
alone, without the program's file, reuses the bodies the document already
holds. Once read, bought parts take part in the collision check of the window
like any other part; two parts of one assembly file that overlap where that
file places them are a `purchased_assembly_contact` warning, not a collision.
Their weight is the volume the file measures, not their box. A check run before
the file is read knows only where its origin goes: such a part is no
`floating_part`, and a part in `self_weight()` or under an `area_load()` is in
`loads.unassigned` and in the `missing` list of every member, which is then
`not_verified`. Its touches, joints and collisions are not checked either: the
report has an `import_unread` warning naming the part and the file, no relation
of it, and the exact check builds the other parts and lists it in
`not_evaluated` (the CLI and headless check never read STEP files). A stated motion,
insertion or tool approach it could stand in the way of, and every `expect_*`
condition on it, is unverified and names it. The window's
check reads them from the program's folder as an apply does: MCP `program check`
with `source_path` gives it that folder, and the check keeps no folder for later
applies.

```python
door_h = param("door_h", 2000, min = 1200, max = 2600)
board("door", (600, 18, door_h))
for (i, z) in enumerate([100, door_h - 100]):
    purchased("hinge %d" % i, "hettich/9237903.stp", "9237903", "Hettich",
              at = (18, 0, z), z = (-1, 0, 0), x = (0, 0, 1))
```

`ball_screw_nut_dimensions(designation)` returns the DIN 69051-5 form B single
flange nut dimensions of the [HIWIN Italy ground ballscrew catalogue](https://www.hiwin.it/images/download/documenti/ENG/catalogo%20viti.pdf),
table 6.7 on page 51, for `R16-5T3-FSI` up to `R50-10K6-FSC`: screw diameter
and lead, nut diameter and length, flange diameter, thickness and flats, and
the bolt circle, hole diameter and hole pattern (type 1 with 6 holes or type 2
with 8). Unlisted designations are refused as **not specified**; `raceway` and
`mass_kg` remain `None`. `ball_screw_nut(name, designation, at=(0,0,0),
axis=(0,0,1), tags=None)` creates the exact flange with its flats and mounting
holes and the nut body, with `at` on the back face of the flange and `axis`
pointing along the body. The bore is the nominal screw diameter, an envelope
rather than the raceway; the g6 pilot tolerance, seals and greasing hole are
not modelled. The nut is a purchased item in the BOM with its source.

`ball_screw_shaft_dimensions(designation)` returns the ground stock shaft for
the same table 6.7 designations: nominal diameter, lead, ball diameter, maximum
shaft and thread length (as printed; the `R32-10T5-FSI` row prints a thread
longer than the shaft), the 3 mm maximum incomplete thread, and the pitch
circle and core diameters from table 6.5 on pages 52-53. `raceway` and
`mass_kg` remain `None`. `ball_screw_shaft(name, designation, length,
thread_length, thread_start=None, at=(0,0,0), axis=(0,0,1), tags=None)` creates
the shaft as a cylinder at nominal diameter over its whole length, starting at
`at` and running along `axis`, like the catalogue's stock shaft drawing. The
thread zone, from `thread_start` over `thread_length`, is recorded with its
core diameter, but the helical raceway is not modelled. `thread_start` is not
in the catalogue, so it must be supplied. Lengths above the stock limits and a
thread zone outside the shaft are refused. The shaft is a purchased item in the
BOM named with its length, so a nut and its shaft can form one component.

`stepper_motor_dimensions("17HS19-2004S1")` returns dimensions from the
[STEPPERONLINE supplier drawing](https://www.omc-stepperonline.com/download/17HS19-2004S1.pdf),
not dimensions inferred from the NEMA 17 frame designation. `stepper_motor(name,
designation, at=(0,0,0), axis=(0,0,1), tags=None, mount_drill_depth=None)` builds the mounting geometry:
a maximum 42.3 × 42.3 × 48 mm housing envelope, Ø22 × 2 mm pilot, Ø5 shaft
extending 24 mm from the front with a 15 mm long flat (4.5 mm total thickness),
and four blind M3 mounting holes on a 31 mm square. `at` is the centre of the
**rear housing face**; `axis` points from the rear towards the output shaft.
The holes use the library's M3 tap drill and a **cosmetic** thread at the drawing's
minimum 4.5 mm threaded depth. The drill-bottom depth is **not specified**:
`mount_drill_depth` must be supplied from verified information; otherwise the
helper refuses to create the model. The existing blind-hole runout check still
applies. The BOM labels this depth as caller-supplied, not supplier data.
The same helpers accept `23HS22-2804S` (NEMA 23), from its
[STEPPERONLINE drawing](https://www.omc-stepperonline.com/download/23HS22-2804S.pdf):
a maximum 57.3 × 57.3 × 56 mm housing envelope, Ø38.1 × 1.6 mm pilot,
Ø6.35 shaft extending 21 mm with a 15 mm flat (5.85 mm total thickness),
and four **clearance** Ø5.2 mm holes on a 47.14 mm square, without threads.
Their termination/flange thickness is not dimensioned: `mount_drill_depth`
is required here too; the model does not assume holes through the whole motor.
For both motors, supplied depth defines a blind cylindrical cut in the housing
**envelope**, not a claim about the manufacturer's internal flange geometry.
Nominal shaft/pilot values are used; this is not a tolerance-fit check.
Unspecified housing corner cuts, recesses, internals, cable/connector geometry
and mass are not modeled or estimated. The part's `geometry_basis`, `mass_basis`
and drawing `source` travel into the hardware BOM. Unknown designations, including
bare `NEMA17`/`NEMA23`, are refused; missing catalogue detail remains `None`.
Use `component("drive", [stepper_motor("motor", "17HS19-2004S1",
mount_drill_depth=verified_depth)])` with `instance()` for repeated drives;
native Save/Open and exact STEP retain their
placement and geometry. This is a dimensioned interface model, not a complete
motor manufacturing model.

`linear_rail_dimensions("MGNR09R" | "MGNR12R" | "MGNR15R")` returns HIWIN rail
mounting dimensions from
[MG catalogue table 3.81, page 4](https://www.lineairegeleiding.nl/wp-content/uploads/2023/09/Hiwin_MG.pdf).
MGNR12R: 12 mm width, 8 mm height, Ø3.5 through holes with Ø6 × 4.5 mm
counterbores at 25 mm pitch, 35–2000 mm cut length, and 5–20 mm end distances.
MGNR09R: 9 × 6.5 mm, Ø6 × 3.5 counterbores at 20 mm pitch, 30–1200 mm, ends
5–15 mm. MGNR15R: 15 × 10 mm, Ø6 × 4.5 counterbores at 40 mm pitch,
52–2000 mm, ends 6–34 mm. MGNR07R and smaller use M2 screws and are not
included. The raceway
`section` remains `None`: the drawing does not dimension its curves, and the
[HIWIN terms of use](https://www.hiwinsupport.com/cad_download/) do not allow
its CAD models to be published, so the library cannot ship the section.
`linear_rail(name, designation, length, first_hole=None, section=None,
section_source=None, top_face="top", at=(0,0,0), axis=(0,0,1), tags=None)`
requires an explicitly supplied closed section and nonempty source reference,
not an invented rectangular replacement. The caller is responsible for the
section's fidelity; a source string is provenance, not independent certification.
The section lies in local XY, x from −W_R/2 to +W_R/2 and y from 0 to H_R; the named
planar top face must point along +Y. Extrusion follows +Z from the base centre
at the first cut end. `first_hole` is an explicit distance from that end; both
end distances must satisfy the catalogue. Holes and counterbores are applied
before placement along `axis`. The purchased-item BOM retains length, hole
layout, catalogue source and caller's section source separately. A changed cut
length recomputes the hole count. Use `component()`/`instance()` for repeats;
Save/Open and STEP retain the exact supplied section and mounting cuts.
This helper does not supply a verified raceway profile.

`linear_carriage_dimensions("MGN09C" | "MGN09H" | "MGN12C" | "MGN12H" |
"MGN15C" | "MGN15H")` returns HIWIN block dimensions
from [MG catalogue table 3.79, page 2](https://www.lineairegeleiding.nl/wp-content/uploads/2023/09/Hiwin_MG.pdf),
for example MGN12: height H 13, clearance H1 3, width W 27, length L 34.7 / 45.4,
mounting pattern B 20 × C 15 / 20 with M3 × 3.5 threads, load ratings and
catalogue weight. MGN09 (H 10, W 20, L 28.9 / 39.9, M3 × 3) runs on MGNR09R
and MGN15 (H 16, W 32, L 42.1 / 58.8, M3 × 4) on MGNR15R. `raceway_section` and `mount_drill_depth_mm` remain `None`.
`linear_carriage(name, designation, at=(0,0,0), axis=(0,0,1), tags=None,
mount_drill_depth=None)` places the block on the `linear_rail` datum: `at` is
the rail base centre under the block's first end and the block runs L along
`axis`. The solid is the catalogue envelope W × (H − H1) × L less the rail's
W_R × H_R envelope, so it never overlaps its rail. The four tapped mounts are
cosmetic threads; the drill depth is not published, so a verified value must
be supplied and must leave the DIN 76 tap runout. Raceways, balls, end seals and
the lubrication port are not modelled; the BOM keeps the rail, ratings,
catalogue weight and the caller-supplied drill depth with its basis.

`slot_profile_dimensions("Motedis-20x20-I5" | "Motedis-30x30L-I6" |
"Motedis-40x40L-I8")` returns only the outer size (20 × 20, 30 × 30, 40 × 40 mm)
from the Motedis product pages
([20](https://www.motedis.com/en/Aluminium-Profile-20x20-I-Typ-slot-5),
[30](https://www.motedis.com/en/Profile-30x30L-I-Type-slot-6),
[40](https://www.motedis.com/en/Profile-40x40L-I-Type-slot-8)); `section` and
`bore_mm` remain `None`. The slot lips, fillets, cavities and bore exist only in
the Motedis CAD files, and Motedis does not allow them to be passed on: clause 5
of the [Motedis AGB](https://www.motedis.com/en/conditions-of-use:_:3.html)
reserves all rights in its drawings and designs and says the customer may not make
them available to third parties, and the [imprint](https://www.motedis.com/en/imprint:_:4.html)
forbids copying the site's content or storing it in other electronic media
without written permission (both read 2026-11-16; the CAD ZIPs carry no licence).
So the library ships no section, as for the HIWIN rail.
`slot_profile(name, designation, length, section=None, section_source=None,
cavities=None, at=(0,0,0), axis=(0,0,1), tags=None)` requires a closed section
the caller supplies (for example from the Motedis CAD file for their own design),
a nonempty source reference, and the list of its cavities (bore and voids, cut
through; `[]` when there are none). The section lies in local XY centred on the
profile axis and must span x and y = ±width/2 from the catalogue. The caller is
responsible for the section's fidelity; a source string is provenance, not
certification. `length` must be positive; `at` is the centre of the first cut
end and `axis` is the extrusion direction. Use `component()` and `instance()`
for repeats. The purchased-item BOM carries designation, cut length, catalogue
source and the caller's section source; Save/Open and exact STEP retain the
section, cavities and placement. Other designations are rejected as unspecified.
A planar profile loop may contain up to 256 segments; the independent path
limit remains 64 and the total per planar region remains 4096 segments.
Sketches without constraints retain their validated coordinates without
numerical solving (up to the existing 4096-entity limit); the solver's
512-degree-of-freedom budget still applies to sketches with constraints.

Every made part needs a fabrication role (attribute `FABRICATION_ROLE`); the
production export refuses a part without one and names it. The roles are
`TIMBER_MEMBER` (a bar cut and machined from timber stock: BTLx and the bar
list), `MANUFACTURED_ITEM` (a part made in the shop: a panel, a steel or cut
piece; the cut list), `PURCHASED_ITEM` (bought finished: fasteners, bars,
hardware) and `SITE_BUILT_ITEM` (built on site: a cast footing, masonry; in
the BOM and on the drawings, in no machine file). `member` sets a timber member, `board` a manufactured item, the
fasteners and `rebar` a purchased item; each takes `role=` to change it (a
steel post from `member(..., role=MANUFACTURED_ITEM)`, a bought panel from
`board(..., role=PURCHASED_ITEM)`). `buildup` makes the plates, studs,
noggins, headers and sills of a framed layer timber members; sheet pieces
manufactured items, unless the layer has no `"sheet"` board size and a word
of its material says it is laid on site (`SITE_LAID_WORDS`: roofing,
membrane, cladding, krytina, obklad...): then site-built items with a
warning. The words are English, Slovak, Czech and German; a material that is
neither a board (`BOARD_WORDS`: board, osb, doska, platte...) nor laid
on site is still drawn, with a warning. Infill is site-built; a layer's `"role"` and
`"infill_role"` change them. A part from `box`, `extrude`... sets it in
`attributes={FABRICATION_ROLE: MANUFACTURED_ITEM}`. `role=` refuses any other
value at once; another value in `attributes=` stops the export, which names it.

The file is split into topics by `#@topic id: title` lines (`basics`,
`placement`, `profiles`, `machining`, `joinery`, `fasteners`, `intent`, `annotations`, `space`, `buildup`,
`openings`, `loads`, `cutting`, `workshop`, `snap_fit`, `quote`, `cnc_dxf`, `member_check`, `validation`, `report`). Each
topic holds the comments that document its builtins and the helpers that
belong to it, so an AI reads the index and then only the topics it needs;
concise topic answers contain signatures, rules and a short example; helper code is
returned only with `detail=implementation`. Named example files return runnable source. A new helper goes into the
topic it belongs to.

## Outlines from a drawing

**Tools → Pull drawing area up** in the window, `drawing action=extrude` and
`program action=from_underlay` over MCP write a closed area of an underlay
(a room found by a point or by its label, a closed polyline or hatch) or every
placement of a block into the program as a generated section:

```python
# underlay data ROOM_1_02: <where it came from>. Follows the referenced underlay.
# underlay binding {"name": "ROOM_1_02", "underlay_id": 1, "label": "1.02 WC", ...}
ROOM_1_02 = [(x, y), ...]           # the outline, document mm
ROOM_1_02_HOLES = [[(x, y), ...]]   # the closed areas inside it
component("ROOM_1_02_sketch", [profile_part("ROOM_1_02/outline", points=ROOM_1_02, closed=True)] + ...)
ROOM_1_02_SOLID = extrude("ROOM_1_02", profile = ROOM_1_02, distance = 2600)   # with a height
[cut(ROOM_1_02_SOLID, profile = hole, through = True, ...) for ... in ROOM_1_02_HOLES]
# end of underlay data ROOM_1_02
```

A block becomes one `component()` of its sampled lines as `profile_part()`s and
one `instance(..., matrix=[...])` per further placement, with each placement's
handle and attributes in a comment. The binding line records how the area was
found (point or label, layers, tolerance, helper boundaries, search box). When
the drawing is edited, moved or replaced, Kečup finds the area again and
rewrites the data lines in the same Undo step, so the outline and the solid
follow the drawing; an edit that leaves the area no closed outline is refused
with its name. The rest of the program may use `ROOM_1_02`, `ROOM_1_02_HOLES`
and the solid like any other value. To keep an outline as it is, remove its
binding line (**Tools → Unlink pulled areas from the drawing** does it for
every section): the section stays and no longer follows the drawing. Text
written between the section's first and last line is regenerated, so edit
outside it.

## Checks

| Kind | Severity | Meaning |
|---|---|---|
| `collision` | error | two parts overlap, and the overlap is neither inside a pocket of one of them nor inside a declared joint volume |
| `hole_outside_face` | error | a hole does not fit on its face; one that is round all the way has no end along its round |
| `hole_breaks_through` | error | a blind hole is as deep as the finished part is thick there, on the drill's axis and rim, after its cuts, pockets, trims and other booleans; one may end in a recess of its own part, but not where that took off the whole end; `through=True` explicitly declares intentional penetration |
| `through_hole_too_shallow` | error | the requested through depth ends before the last material of the finished part on the hole's line; numeric geometry is retained, never silently deepened |
| `hole_wall_too_thin` | warning | a blind hole leaves less than 3 mm of the finished part behind it, or less than a larger `workshop(min_wall=…)`; the summary is then no pass, unless the `min_wall` declared for the part is kept |
| `hole_unverified` | warning | how thick the part is at the named holes is not known, so none of the three checks above could judge them: a `shell()`, a `push_pull()` of a curved or already cut face, or a swept, lofted, partly revolved or imported body or tool is on their line; never a pass, and no reason to move a hole |
| `drill_missing` | warning | `workshop()` has no drill of the hole's diameter and no cutter narrow enough to mill it |
| `tool_too_short` | warning | the declared tools that fit a hole, pocket or cut do not reach its depth; the message gives both |
| `cutter_too_wide` | warning | a pocket, groove or enclosed cut is narrower than every declared cutter; each is measured where it is narrowest between two sides that both stand, however far it is drawn past the part's edge (a leg of an L, a slot off a window, a neck, a groove that runs out at the part's edge); of a notch too shallow for that, the widest cutter that still reaches its end counts; a corner is `inner_corner_too_tight` instead |
| `inner_corner_too_tight` | warning | the narrowest cutter that reaches the floor leaves a larger radius than an inner corner has, as drawn or as `fillet()` leaves it; `workshop(corner_radius=…)` accepts it |
| `wall_too_thin` | warning | machining leaves less than `workshop(min_wall=…)` beside it, under a pocket or cut, between two pockets or cuts, between one and a hole (measured where they come nearest, corner to corner too; where the hole runs into it they are one shape, and only its other sides count, from where a rounded corner there ends, not one that opens out from there at more than about 45°, or faster than the side the hole runs into), between two holes from one side or at an angle to each other, or between any of them and an edge as `chamfer()` or `fillet()` leaves it; the wall behind a blind hole is `hole_wall_too_thin`, the one between holes from opposite sides `opposing_holes_wall_too_thin`. One warning for each operation, side (`beside`, `under`) and face of the part the wall ends at, for each two sides of one cut or of the part's own outline a wall stands between, or for each side of one operation and side of another, at its thinnest place. The sides of two operations are named as in `chamfer()`: `u.segment4` of a cut and `u.start` its floor; of a pocket `b.u_min`, `b.v_min`, `b.u_max`, `b.v_max` after the values of its `rect`, and `b.floor`; of a finish the edge, `bevel.z+/x-`. A hole is round and has none, so two holes have one wall. A wall that carries on along the next face or side in about the same direction is one; round a corner it is another, also when as thick, and a rounded corner no thinner than the wall beside it is a part of that |
| `accepted_limit_unused` | warning | an `accept_limit()` matches no finding: the part keeps the limit now, or the operations, kind, side or face are not those of the warning |
| `joint_without_contact` | error | a joint connects parts whose finished solids are further apart than its `max_gap`, with the measured gap; `at least` marks the gap of their boxes, given while cut or shaped solids are not measured: they may be further apart |
| `joint_unverified` | warning | the boxes of the joined parts are within its `max_gap`, but a cut, boolean or shape may leave their solids further apart and they were not measured; never a pass (exit code 3), and no reason to move the parts: apply or validate in the window measures them |
| `free_space_occupied` | error | a part reaches into a space of `keep_clear()`, `free_space()` or a helper built on them; the message gives the overlap of their boxes, `measured` the shortest way out, `at_most` for a part that does not fill its box. Holes, pockets and cuts too small to empty that overlap do not excuse the part. A round or shaped part is measured on its exact solid; the message then gives the volume it has in the space |
| `free_space_unverified` | warning | the box of a part reaches into such a space, but its shape, holes or cuts may leave the space free; never a pass (exit code 3), and no reason to move the part: apply or validate in the window and `program_check` measure its solid, which makes it `free_space_occupied` or no issue. It stays open where that check did not finish (the hint says why) or the part's STEP file is not read |
| `param_out_of_range` | error | a parameter's default is outside its `min`/`max`, or an override is, or has a fraction for a `whole=True` count: that override is not used, the default is |
| `cutting_unplaced` | warning | a made part fits none of the `bar_stock()` or `sheet_stock()` of its material, its grain runs through its thickness, or it is past the first 5000 pieces of one stock: no cutting plan lays it out; the summary is then `failed` (exit code 1), or `incomplete` (exit code 3) for pieces past the first 5000 alone |
| `program_condition_failed` | error / warning | `check(condition, message, parts=[...], hint=...)` in the program or a library helper found a design problem; a warning with `severity="warning"`, which leaves the validation summary `incomplete`; evaluation continues and the condition is returned |
| `loop_overwrites_variable` | warning | a `for` outside the functions gives a variable set before it another value, and a later line, or a function called there, uses what the loop left in it; the message names the variable and the lines. A sum or another value the loop carries on, a variable nothing used before that it sets only in some passes or in a loop left by `break` (a search), and one that starts as `None` are meant and not told; nor is one set again before it is used |
| `floating_part` | warning | a part touches nothing that rests on z = 0; a foot that was cut away does not rest there, and the message says so where that is not known |
| `production_counts_alternatives` | warning | parts of more than one representation of `alternatives()` are made, so the cut list, cutting plan, hardware and quote count the same thing more than once; make one of them with `production(tags=…)`. A part that carries the tags of both is made once |
| `production_tag_unused` | error / warning | no part carries a tag of `production(tags=…)`; an error when therefore nothing is made, a warning when another tag still makes parts |
| `production_leaves_out_ordered_parts` | warning | bought parts (`designation`) or bars (`cut_length_mm`) carry none of the `production()` tags, so they reach no hardware list or bar schedule; `tag()` them to order them |
| `expectation_failed` | error | a stated condition (`expect*`) does not hold; the message gives the measured and the required value, for shaped solids that overlap the volume they share |
| `collision_unverified` | warning | the boxes of two parts overlap, a part is not its box, and the exact solids were not measured; two boxes of one orientation that share more than their holes, pockets and subtracted tools can remove are a `collision` instead; past the first 2 000 such pairs one issue says more were left unlisted, and the search for collisions goes on past them |
| `relations_truncated` | warning | more than 20 000 pairs of parts overlap; `relations` lists the first 20 000 and leaves the rest out |
| `purchased_assembly_contact` | warning | the solids of two different parts of one STEP assembly file overlap where that file places them (both `part=` of the same file, placed from the same frame): the maker assembled them so, and it is no collision |
| `expectation_unverified` | warning | a condition needs the distance or contact area of two solids of which one is not its box, they were not measured, and the boxes do not settle it (solids are no nearer than their boxes, but may be further apart); neither met nor failed (exit code 3): apply or validate in the window measures it, no part needs to move. Also a `reach` condition (`expect_flush`, `expect_symmetric`, `expect_inside`) on a part whose end a curved tool or another cut shaped so that the program cannot tell how far it still reaches: no check measures that, state `expect_gap` or `expect_contact` instead. Also every condition on a bought part whose STEP file is not read yet (`import_unread`): check or apply the program from its file |
| `motion_blocked` | error | a motion stated by `expect_motion()` hits another part or comes nearer to it than its clearance; the message gives both parts, `(hidden)` after one that is not shown, the position, the measured and the required value. Every part found in the way has its own row |
| `motion_unverified` | warning | the exact solids did not settle a stated motion, with the reason; never a pass (exit code 3). Beside `motion_blocked` it says that more may be in the way than those rows name. A bought part whose STEP file is not read yet leaves every motion open that does not list it in `unchecked=`, as nobody knows whether it is in the way. So does a part fastened by a joint to the moving ones that neither moves with them nor is held by the standing side |
| `motion_condition_invalid` | error | `expect_motion()` names no motion of the program, or a travel outside the limits of the motion |
| `disconnected_group` | warning | the parts of a `group()` or `component()` form sets that do not touch each other; the message lists them. A joint or `grounded=True` is no contact, so it stays an issue where one of them holds the sets, but the validation summary then does not ask about it |
| `group_contact_unverified` | warning | whether the parts of a group touch is known only from their exact solids, which were not measured |
| `near_gap` | warning | two parts lie closer than 1 mm without touching, usually a slip of a sum; the message gives the gap, `where_mm` its place. A gap that is meant is stated with `expect_gap()`, which then checks it, or by a `joint()` of the two whose `max_gap` is at most 1 mm; a wider `max_gap` (a door across its reveal, `hinge()`) only bounds the gap from above and does not say that so small a one is meant. Stated of two members of a `component()`, it is meant in every `instance()` of it too, not between an instance and the parts around it. A part standing between two opposite walls of the other with at most about 2 mm of play in all (a pin in its bore, a panel in its groove) is a fit and not asked, whichever operation made the walls; a part near one wall only (in the corner of an angle, at one side of a large cut-out) is. What stands in the hollow of a swept, lofted, partly revolved or imported part, or in one `shell()` left in a part shaped before it, is asked too, also where it fits, as the program does not know those walls; in a hole or cut-out made in such a part it is a fit as in any other; past the first 100 pairs one issue says more were left out |
| `near_gap_unverified` | warning | the boxes of two parts lie that close or meet, but a part is not its box and the exact solids gave no distance; while the exact check is open, boxes that meet are left to its state and `collision_unverified` |
| `loads_unverified` | warning | `area_load()`, `self_weight()` or `timber_design()` is declared, but no member is checked with it: the program has no `load_path()`, no part is a member of it, no part carries a tag of the load, or every part it is on stands on edge; or no part carries a tag of `load_path(only=…)`; never a pass (exit code 3) |
| `own_weight_uncounted` | warning | the own weight of `load_path()` members, or of parts whose weight comes down on one or that rest on nothing and touch, nearly meet or hang from one, also through other parts, is in no `self_weight()`: what they load is `not_verified`, never a pass (exit code 3), though a member that fails without it still fails. Name their tags in `self_weight()`, or say with `weight_left_out()` why it is not counted |
| `load_tag_unused` | warning | no part carries one tag of an `area_load()`, `self_weight()` or `load_path(only=…)`, while another tag of it is carried: the load is on fewer parts, or fewer members are checked, than the program says; never a pass (exit code 3), though a member that fails all the same still fails. Correct the tag, or leave it out of the call. A load of zero is not asked |
| `area_load_edge_on` | warning | a part an `area_load()` is on stands on edge, or slopes more than 60 degrees, so it takes none of the load and what it rests on is checked without it; never a pass (exit code 3), though a member that fails all the same still fails. Lay the part flat, put the load on the part that carries it, or, if it is meant to take none, leave its tag out of `on` or give it another tag. A load of zero is not asked |
| `fastener_off_contact` | warning | a point of `fasteners=` of a `joint()` that fastens lies away from where its two parts touch, so that fastener holds nothing; never a pass (exit code 3). Give the points where the parts touch, or move the parts there; a point in the hole drilled for the fastener is where they touch. The fasteners of hardware (a hinge, an angle bracket, a hanger) and of a kind the catalogue does not know may lie beside the contact: they are told only where they lie in neither part, and brace no `load_path()` member from there |
| `declared_bracing_ignored` | warning | a `brace()` or `diaphragm()` holds nothing of a member, or not the edge it declares; the message says why. Never a pass (exit code 3), though a member that fails all the same still fails. Put it right as the hint says, or leave the declaration out |
| `snap_fit_failed` | error | a `snap_fit()` tongue is strained more than its plastic allows, or past its elongation at break, when it is snapped in or opened; the message gives both values. An estimate, not a test |
| `snap_fit_not_evaluated` | warning | a `snap_fit()` tongue was not judged: its plastic is unknown, `layers=` is missing or lies aslant to the tongue, or its section cannot be read from the part; never a pass (exit code 3) |
| `import_unread` | warning | a bought part's STEP file is not read yet, so the part is a point: what it touches, where it collides and what it weighs are not checked; check or apply the program from its file |
| `checks_unverified` | warning | the checks did not finish within the program worker's time, memory or size limit; the edit is still applied, and no collision, relation, joint or load was checked |
| `report_truncated` | error or warning | the whole report did not fit one reply of the program worker, so it lists only its first issues (errors first) and relations; an error when an error was left out |

Of the open checks, only those of something the program states change the exit code to 3.
`collision_unverified`, `near_gap_unverified`, `group_contact_unverified` and
`hole_unverified`, which every program is checked for, leave it at 0: read them in `issues`.

Automatic checks use native solids where machining (holes, pockets, booleans)
or another shape change makes a part differ from its box near another part.
Declared minimum distances are measured even when bounds are far apart. Parts
on a hidden layer count like the shown ones; `exact_collisions.hidden_parts`
names them, so a collision with a part nobody sees can be found. Showing or
hiding a tag, saving a view and showing one change no part: the exact check an
apply left running goes on, and its answer is read with the stamp they give.
The headless commands and window use these answers for collisions, contacts,
joints, expectations and relations. `program action=validate expected=<stamp>`
checks all program parts without editing; its summary distinguishes incomplete
checks from passes. In a program with `workshop()`, `validation.workshop_tools`
names the parts its tools were not checked against, and its `walls` the parts
with holes, pockets, cuts or an outline that turns inwards whose workshop gives no `min_wall`, and as
`finishes` the chamfers and fillets the walls were not measured to (an upright
edge beside a curved side, an edge that ends at an earlier finish and runs on
round it, or one that machining runs out over at a slant below 30 degrees);
each leaves the summary `incomplete`. Machining that does not keep to what
`workshop()` declares (`drill_missing` to `wall_too_thin` above, and a wall at
a hole under `min_wall`) makes `workshop_tools` and the summary `failed`; its
`limits_missed` counts the issues by kind and names the parts. The issues stay
warnings and block no edit. One stated as meant with `accept_limit()` is no
issue; `limits_accepted` lists it with the measured value (with `bound` as in `measured`), the limit and the reason, as `wall_to` the face the wall ends at when the call names none, and as `assumes` the tool taken
for the one the workshop lacks; inner corners that one leaves too round are a
miss of their own. Without `workshop()` it lists `workshop_tools` in `not_assessed`.
A declared motion whose travel neither `expect_motion()` nor the `motion` of the
call covers from end to end is no failure, but `not_assessed` lists
`motion_travel`, and `validation.motion_travel` names the motions, their travel
and the ranges of it that were checked.
A measured `near_gap` leaves the summary `incomplete` until the gap is closed or
stated as meant; `validation.near_gaps` counts them and gives the first pairs
with the gap, the limit and the place. The issue stays a warning and blocks no edit.
So does a `floating_part`, until the part touches or is joined to one that is held, or
`grounded=True` states that it is: `validation.floating_parts` counts them and gives the
first with the place and, where one is within 20 mm, the nearest held part and the gap to it.
Without `floor()` and with no part grounded or standing on z = 0 nothing looks for floating
parts: `not_assessed` then lists `floating_parts`, which says what turns the check on.
So does a `disconnected_group`, until its parts touch, a `joint()` whose `max_gap` covers the gap
or a condition such as `expect_gap()` states that they are apart, or the group is
`kind="logical"`: `validation.disconnected_groups` counts them and gives the first with the
separate sets of parts and the place. Lines of a drawing in a group are not asked.
So does a wall under 3 mm at a hole (`hole_wall_too_thin`, `opposing_holes_wall_too_thin`) of a
part no `workshop(min_wall=…)` is declared for, until it is thicker, a `min_wall` it keeps is
declared, or `accept_limit()` states it as meant: `validation.thin_walls` counts them and gives
the first with the measured value, the limit and the place.
So do parts of `alternatives()` made more than once (`production_counts_alternatives`), until
`production(tags=…)` names the one that is made, and a tag of `production()` no part carries
(`production_tag_unused`): `validation.production` gives them as `counted_twice` and
`unused_tags`, with the parts and what to write. Bought parts and bars `production()` leaves out
may be meant, so its `not_ordered` names them and they leave the summary as it is.
So does a warning of `check(..., severity="warning")`, in the program itself or in a library
helper (a header `buildup()` was given no depth for, sheet joints with nothing under them, a
dovetail of `arunda()` no export cuts), until the condition holds: `validation.program_warnings`
counts them and gives the first with the parts and what to change or state.
So does a `loop_overwrites_variable`, until the loop uses a name of its own or the variable is
set again after it: `validation.overwritten_variables` counts them and gives the first.
So does a value in `overrides` under a name the program has no `param()` of, misspelled or kept
from before the `param()` was renamed, since the model is built without it:
`validation.unused_overrides` counts them and gives the first with the parameter each likely means.
Apply again with `overrides` that name only its parameters; they replace the stored ones.
So does a fastener a `joint()` names where its two parts do not touch (`fastener_off_contact`),
with or without `load_path()`: `validation.stray_fasteners` counts them and gives the first joints
with the parts and the points, and `joints_and_holes` is `incomplete`.
In a program with `stock()`, `validation.cutting` says `passed`, `failed` or `incomplete`
and gives the first pieces that fit no declared stock (`unplaced`), each with the reason and,
for a bar, the measured length and the longest stock. A plan that cuts one thing more than once
is `incomplete` (exit code 3), and `counted_twice` names the parts.
In a program with `snap_fit()`, `validation.snap_fit` says `passed`, `failed` or
`incomplete`, names the tongues that fail with the plastics they would hold in,
and those not evaluated with what each misses; report section `snap_fit` has the
whole table. It is an estimate until a printed piece confirms it.
In a program with `thermal_check()`, `validation.thermal` says `passed`, `failed`
or `incomplete` and names the build-ups left `not_verified` with what each
misses; an open one leaves the summary `incomplete`. So does a bought part whose
file is not read yet, or a member that only may not be carried. A `bearing=True`
joint asks for the load check also without `load_path()`: its load is then not
computed, the summary is `incomplete`, and `validation.load_capacity` names in
`joints_open` the joints left `not_verified` with what each misses. So do
`area_load()`, `self_weight()` and `timber_design()` without a `load_path()` member:
`uncalculated` there names the calls, what is missing and a hint. A load on no part
(a misspelled tag) is listed there too, also when the members pass without it, and a
`load_path()` none of whose `only` tags is carried. `tags_unused` there names each call with one
tag of several that no part carries, that tag, the others and a hint (`load_tag_unused`).
`edge_on` there counts the parts standing on edge that take none of an area load on them and gives
the first with the loads, and a hint (`area_load_edge_on`).
`ignored_bracing` there counts the `brace()` and `diaphragm()` declarations that hold nothing and
gives the first with the parts, why and a hint (`declared_bracing_ignored`).
`own_weight_uncounted` there counts and names the members and the parts resting on them, or resting on
nothing and touching, nearly meeting or hanging from them, also through other parts, whose own
weight is in no `self_weight()`, which leaves it `incomplete` (what only shows a member in other
detail, by `alternatives()`, is none of them); `own_weight_left_out`
those `weight_left_out()` states as meant, with the reason, which does not.
Standalone `ketchup-program` has no OCCT and reports that limit.

Checks report; they never stop the program from being evaluated or built.

`hole(..., through=True)` retains the explicit intent in the program and machining
report. Valid cuboid through cuts use canonical ThroughAll geometry and retain the
intent in neutral manufacturing output after Save/Open. Too-short through cuts keep
the requested depth as boolean geometry and report an issue; they cannot masquerade
as approved blind machining. Later/non-cuboid bores remain boolean operations, not
inferred machine drilling. BTLx drills a through hole, or a blind one that reaches the
far face, with `DepthLimited` `no` and the depth at which its axis leaves the stock,
never the padded cutter. woodWOP (HOMAG) export of through cuts is unsupported and
rejected rather than emitting an unverified machine cycle.

Joint fastener centres are anchored to the first endpoint when that part is moved or
rotated after the joint declaration. Moving the second endpoint does not move them
again or repair a separated joint; contact validation still reports that separation.

## Current limits

- Parts are cuboids, extruded or revolved profiles (lines and exact circular
  arcs; `round_corners` rounds a point loop), profiles swept along a path of
  lines and arcs (`sweep`, corners rounded with `bend=` or, in a flat path,
  mitred with `up=`) or lofted
  through stacked sections (`loft`), and their booleans; any part can be
  rotated. Fillet, chamfer, cut and push_pull apply to extruded and revolved
  parts only; paths are planar or spatial lines and arcs, not splines.
- A value the program builds may nest lists, tuples, dicts and structs at most 200 deep to
  become text: `str()`, `repr()`, `%`, `format` and f-strings of a deeper one, and
  `json.encode`, are refused with the line. A `fail()` message, a missing-key error and
  `print` write the part past that depth as `...`.
- The program's own text nests at most 200 levels, counted before it runs: each open
  bracket is a level and so is each operator, call or closed bracket inside it, and
  each indented block is two. A list literal therefore nests at most 196 deep and
  `if` blocks at most 98 deep inside each other; a deeper program is refused as
  `syntax_error` with its line. Give inner parts names and build the value in steps.
- Program apply/patch retains the parametrically owned source and reconciles surviving
  parts. Editing a part the program makes, in the window or by a typed edit, is written
  into the source: a move edits a literal `at=` or adds `move()`, a turn adds `rotate()`,
  delete removes the creating call, for a whole group every line that makes only its parts
  with its `group()` line and its name in other lists, a colour sets `color=` in it, rename changes the name
  and adds `continue_part()`, mirror adds `mirrored()` with the copy in the group of its original
  by `add_to_group()`, a mirrored group is a new `group()` of mirrored parts, Push/Pull, fillet and chamfer add
  their call, and a panel value one `param()` drives becomes that parameter's override.
  A part made in a loop or by the program's own function, a part another line uses, or a
  value written in the source is refused with the line to change; a whole group the program
  cannot lose alone is deleted in the document, which detaches the program. Other edits (scaling,
  copies the window makes other than mirrored ones, components, new geometry) detach the
  program, the window says why, and Undo restores ownership.
- Preserve the user's requested simple joints: do not replace dowels with screws or
  brackets without approval. Check transport envelope, access and assembly order early;
  offer a modular alternative, do not impose it. Contact/support checks do not establish
  structural load capacity or provide FEA verification.
- Distinguish a changed requirement from a defect, and an unmeasured result from an
  impossible measurement. Busy diagnostics describe backend evidence, not confirmed
  visible window state. Report changes and uncertainty briefly; do not cancel human work.
