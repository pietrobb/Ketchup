# Ketchup

<p align="center">
  <img src="pic/splash.png" alt="Ketchup — AI-native 2D/3D parametric modeler" width="100%">
</p>

<p align="center">
  <strong>Design anything you want to build, check it, and get the drawings, cut lists and CNC files to make it.</strong>
</p>

<p align="center">
  Open source · Exact geometry (Open CASCADE) · Rule programs · Safe, undoable AI over MCP · Windows, macOS and Linux · Apache-2.0
</p>

Ketchup is a 2D/3D modeler for anyone who designs things to be made: furniture, cabinets, a garden studio, a timber-frame house, a machine part. You can draw by hand, describe the model in a few lines of a rule program, or let the AI assistant you already use build it for you. Every change, by hand or by AI, goes through the same checks and the same Undo. When the design is ready, Ketchup gives you drawing sets, cut lists, material takeoffs, quotes and files for CNC machines, and a Viewer package you can send to a customer.

## A studio desk designed by voice

A musician described the desk they wanted, right down to the pull-out piano tray. We used [VoiceJar](https://voicejar.net/) to record and transcribe the spoken instructions. **An AI assistant built the entire Ketchup model from that text. Nobody drew or edited it by hand.** JAF Holz CNC-milled and delivered the parts.

<table>
  <tr>
    <th width="30%">Ketchup model</th>
    <th width="30%">Finished desk</th>
    <th width="40%">Desk in use</th>
  </tr>
  <tr>
    <td><img src="pic/studio-desk-model.png" alt="Perspective view of the Ketchup model showing the recessed shelf and cable openings"></td>
    <td><img src="pic/studio-desk-built.jpg" alt="The assembled oak desk before the equipment was installed"></td>
    <td><img src="pic/studio-desk-in-use.jpg" alt="The desk with the piano keyboard pulled out and a monitor between the speakers"></td>
  </tr>
</table>

The musician designed the desk around their own equipment. After assembly, we added just one part: a low board across the back to stop the desk swaying from side to side.

[Explore the model in your browser](https://voicejar.net/studio-desk/) or [download it for Ketchup Viewer](viewer/samples/studio-desk.ketchup-view). The second scene shows all 14 parts laid out separately.

> [!NOTE]
> Ketchup is young and changes quickly. It is usable for the jobs described below, but expect rough edges, and keep copies of important work: the file format can still change between versions. What it does not do yet is listed [near the end](#what-ketchup-does-not-do-yet).

## What's new in 0.7.3

- **Edits of a program:** the answer to an edit no longer says that a problem was put right when the edit only deleted its check, stated the problem as meant or left nothing to measure. A renamed part keeps its joints, gaps and conditions instead of showing them as removed and added.
- **Numbers for your AI assistant:** most measured problems, such as a thin wall, a small gap or a blocked motion, give the measured value, its unit and what is required as numbers, before and after an edit.
- **Notes and descriptions:** copies of a described part, and parts put into a component, still say what they are for. A note you typed stays with its part through Union, Subtract, Trim, Split and the other hand tools.
- **Free space:** a round or otherwise shaped part is measured on its exact shape, and the answer says how far it has to move to be out of the space.

### Highlights from 0.7.2

- **What you clicked:** a click through a slot, window or large hole says what the opening is. Bought parts, cut ends and parts joined by hand with Union say what they are, and with the side panel folded the answer shows over the model.
- **Edits of a program:** the answer to an edit no longer says that a problem was put right when its check was only deleted, eased or could not be made. It also tells a changed joint and how much room a part has in its pocket.
- **Speed:** thousands of parts placed on one spot by mistake are checked in seconds again.

### Highlights from 0.7.1

- **What you clicked:** a click on a lever or button that ends flush with its part, or on a hole or slot made by hand, says what it is instead of naming only the part.
- **Motion checks:** a motion no longer passes when a part fastened to the moving one stays behind, or when the moving part runs into one that was only meant to touch it.
- **Solids:** two round bodies of one radius set end to end can be joined.

### Highlights from 0.7.0

- **Groups and components:** a click takes the whole group and a double-click opens it. Move, copy, rotate, mirror, align and delete work on whole groups, also nested ones.
- **Drawing and solids:** draw on the flat face under the pointer, also a sloped one. Fillet, Chamfer and Shell show the finished shape before you apply it. Offset, Sweep along a clicked path, guides and typed steps are new or work in more places.
- **What a part is for:** click a part, a hole or a slot and Ketchup says what it is and what it is for, when the program describes it, and says so when nothing does. The list of parts can be searched.
- **Snap-fits:** `snap_fit()` estimates whether a printed plastic tongue can be snapped in and opened without breaking.
- **Checks:** parts that almost touch, loops that overwrite a variable and machining outside the limits of the workshop are reported instead of passed.
- **DXF and DWG:** dimensions, marks and notes follow the lines they measure, and a dimension in a scaled drawing shows the size of the model.

Files that use some of the new features need this version or newer; [CHANGELOG.md](CHANGELOG.md) names them.

### Highlights from 0.6.7

**File > Export > SKP (SketchUp 2017)** writes a native SketchUp model without SketchUp installed. SketchUp 2017 and newer open it (checked in SketchUp 2018 and 2023) in millimetres, with equal parts as shared components that keep their Ketchup names, positions and colours.

### Highlights from 0.6.6

Ketchup and Ketchup Viewer are now available in German and Romanian. Choose **Deutsch** or **Română** in **Window > Language** in Ketchup or **Settings** in the Viewer.

### Highlights from 0.6.5

- **Drafting:** copy and paste lines and arcs between drawings while keeping their layers and geometry; place them together and undo the placement in one step.
- **JAF woodWOP:** setup drawings mark the same front edge for machining both faces, with a different turn-over convention from the separate HOMAG package.
- **Furniture checks:** see when the fastenings needed to estimate lateral stiffness are not confirmed.
- **Project drawings and reports:** export drawing sets as PDF/A-2b and see which engineering checks could not be completed because inputs are missing.

See the [release notes and downloads](https://github.com/pietrobb/Ketchup/releases/latest) and [CHANGELOG.md](CHANGELOG.md).

## What people make with it

<p align="center">
  <img src="pic/house-project-viewer.png" alt="A timber-frame house of about 1,850 parts on concrete footings, shown in Ketchup Viewer" width="100%">
</p>

<p align="center">
  <em>A timber-frame house of about 1,850 parts — studs, plates, rafters, a chimney and concrete footings — generated from <a href="examples/programs/house-project.star"><code>house-project.star</code></a> and opened in Ketchup Viewer, the free reader you send to your customer.</em>
</p>

<table>
  <tr>
    <td colspan="2"><img src="pic/tiny-house-viewer.png" alt="A tiny house with cladding, a metal roof, windows, a door, a deck and a flue, in Ketchup Viewer"></td>
  </tr>
  <tr>
    <td colspan="2"><em>A tiny house of about 750 parts from <a href="examples/programs/tiny-house.star"><code>tiny-house.star</code></a>: a timber frame with insulation under the cladding, and a concept version on its own layer.</em></td>
  </tr>
  <tr>
    <td colspan="2"><img src="pic/wardrobe-chair-table.png" alt="A wardrobe with shelves and drawers, a chair and a table in the Ketchup editor"></td>
  </tr>
  <tr>
    <td colspan="2"><em>A wardrobe, a chair and a table in the Ketchup editor: 82 bodies with hundreds of drilled holes for dowels and hardware.</em></td>
  </tr>
</table>

## What you can do with it

### Describe a piece of furniture in a few lines

A model can be a short [Starlark](https://github.com/bazelbuild/starlark) rule program. This is the whole [`table.star`](examples/programs/table.star) example:

```python
# Parametric table for the Starlark model-state GUI trial.
WIDTH = param("width", 1200, min = 600, max = 2400)
DEPTH = param("depth", 700, min = 400, max = 1200)
HEIGHT = param("height", 720, min = 400, max = 1100)
TOP = param("top_thickness", 25, min = 15, max = 60)
LEG = param("leg_size", 70, min = 40, max = 120)
INSET = param("leg_inset", 45, min = 20, max = 150)

top = board("table/top", (WIDTH, DEPTH, TOP), at = (0, 0, HEIGHT))
legs = (
    board("table/leg-front-left", (LEG, LEG, HEIGHT), at = (INSET, INSET, 0)),
    board("table/leg-front-right", (LEG, LEG, HEIGHT), at = (WIDTH - INSET - LEG, INSET, 0)),
    board("table/leg-back-left", (LEG, LEG, HEIGHT), at = (INSET, DEPTH - INSET - LEG, 0)),
    board("table/leg-back-right", (LEG, LEG, HEIGHT), at = (WIDTH - INSET - LEG, DEPTH - INSET - LEG, 0)),
)
for leg in legs:
    dowels(top, leg, dowel = "8x40", margin = 15,
           title = "Dowel hole", note = "Takes an 8 x 40 mm dowel that holds the top on the leg.")

# A click on a part or a hole shows what it is and what it is for.
describe(top, title = "Table top", note = "The surface to sit at; it holds the four legs in place.")
for leg in legs:
    describe(leg, title = "Leg", note = "Carries the top; dowels hold them together.")
```

Each `param()` becomes a field in the parameter panel, and the dowel holes follow when you change the width. Parts can be placed by relation (`on`, `flush`, `between`, `distribute`), machined with holes, pockets, grooves, rebates and booleans, and joined with dowels, hardware and standard fasteners (ISO and DIN nuts, bolts, washers, threaded rods, reinforcing bars). Saved variants keep several sizes of one design; **Export all variants** writes the cut list and material takeoff of each.

You do not have to give up the mouse. Moving, turning, mirroring, deleting, renaming or recolouring a part in the window, or typing a new value for it, is written back into the program, so the model stays parametric. An edit the program cannot express, such as scaling, detaches the program and says which part and why. The language is described in [docs/program-language.md](docs/program-language.md).

### Design a timber-frame house and check it

[`house-project.star`](examples/programs/house-project.star) and [`tiny-house.star`](examples/programs/tiny-house.star) generate whole houses: footings, floors, stud walls with openings, rafters and roof build-ups. Ketchup checks what it builds: collisions and clearances, parts that rest on nothing, load paths with self-weight, imposed and snow loads, and timber members after EN 1995-1-1 (EC5), including lateral-torsional buckling with the bracing it can actually see. Checks list issues; they never stop you from editing.

From the same model you get a numbered drawing set (**File → Drawings (PDF, DXF, DWG)…**): a floor plan of each storey, sections, elevations, a shop drawing of each wall or floor build-up with its pieces numbered and dimensioned, and a schedule of windows and doors, as one PDF or as DXF/DWG sheets. Timber members go to Hundegger BTLx 2.3.1, and the takeoff window exports the material list, a cutting plan on the bars and sheets you buy, and a quote from your own price list.

### Make it: cut lists and CNC files

- Cut lists, hardware lists, bar schedules and material takeoff as CSV or XLSX.
- Cutting plans of every piece on bars and sheets, with kerf, trim and offcuts (`bar_stock`, `sheet_stock`), and quotes from a `price_list`. Ketchup has no prices of its own.
- HOMAG woodWOP programs, one per piece in a ZIP; Hundegger BTLx for timber.
- 2.5D CAM programs for metal and plastic parts: select a face of the part in the window (File → Manufacturing), or name it from a connected AI or a script, and Ketchup reads the outline, pocket or hole from the exact model, then plans an outside or inside contour one cutter radius off it, a pocket cleared around its islands, or drilling to the hole's depth. You give the tool, feeds and stock. Each program is checked by an exact material-removal simulation before it is written, for ISO, FANUC, Grbl or LinuxCNC controllers. The controllers are data in `crates/ketchup-model/library/cam-gcode-dialects.json`, so another controller is one more entry there, not new code.
- Every flat part as an AutoCAD R12 DXF in a ZIP, with its outline, cut-outs, holes and pockets on named layers, for any CNC router.
- Sheet-metal flat patterns with bend tables, and weldment cut lists.
- Exports for production refuse to write a file from stale or failed geometry, and say what to fix.

### Work with DXF and DWG drawings

**File → Import → DXF/DWG as underlay…** keeps a site plan or a floor plan under the model. You can snap to it, fit it by two points, and edit it in 2D: delete, move, rotate, mirror, trim, extend, offset, and draw lines, rectangles, circles, arcs and text. **Tools → Export drawing to DXF…** (or **to DWG…**) writes it back with the header, layers, blocks, dimensions and hatches kept, and every unchanged object as it was; the source file is never overwritten. National grid coordinates such as S-JTSK keep their precision. **Tools → Pull drawing area up** turns a room or a parcel into a solid that follows the drawing when it changes.

### Show it to your customer with Ketchup Viewer

Export a `.ketchup-view` package and send it. **Ketchup Viewer** opens it read-only: your customer can orbit the model, switch your saved scenes, pick a part to see its name, material, size and notes, show your dimensions, measure between points, and add comments with arrows and the camera position, then save them in a small file to send back to you, all without being able to change the geometry. The package carries geometry, materials and notes, not your design history or programs.

On Windows the Viewer is installed with Ketchup and is also available as `Ketchup-Viewer-<version>-Portable.zip`; on a Mac it is a separate `Ketchup-Viewer-<version>-macOS.dmg` download. An Android app and a static web version share its code in `viewer/`. To build and host the web version, follow the [hosting guide](viewer/web/HOSTING.md); it is not included in the 0.7.3 downloads.

### Let your AI assistant model it

Ketchup has no built-in chat. You connect the AI harness you already use — Claude Code, Codex, Claude Desktop, Cursor — over the [Model Context Protocol](https://modelcontextprotocol.io), and it works in your open Ketchup window. It can write and patch the rule program, set parameters, inspect and measure parts, render the viewport, import and export files, and edit drawings. Every AI edit goes through the same validation and Undo as yours, so you can always step back.

See [Connect your AI harness](#connect-your-ai-harness-mcp) below for the one-click setup.

### Model mechanical parts and assemblies

- Sketches on any plane with lines, arcs, circles, polygons, ellipses and splines, and constraints (horizontal, vertical, coincident, distance, radius, parallel, perpendicular, tangent, angle, equal, symmetric, concentric, collinear, midpoint, point on curve).
- Exact solids: Push/Pull of a face, an outline or the area between outlines, pockets, holes with ISO metric threads, revolve, sweep along drawn lines, edges or the border of a face with mitred corners, loft (in programs and for AI clients), helix, shell, fillet, chamfer, draft, offset of an outline or the border of a face, and Boolean cut, union, intersect and split, with an ordered, editable feature history.
- Assemblies with mates, fixed, revolute, prismatic and helical joints, travel limits, gear, belt, chain, rack and lead-screw couplings, swept collision checks and motion studies. The [`hettich-quadro-v6-drawer.ketchup`](examples/hettich-quadro-v6-drawer.ketchup) example is a drawer on real runners you can open and pull.
- Drawing sheets with front, top, right, isometric, auxiliary, section and detail views. Place angular, radius and diameter dimensions, datums and GD&T frames, or generate grouped hole and cosmetic-thread callouts, from the drawing window, MCP or a rule program. Sheets keep their annotations through Save/Open and edits can be undone; export as SVG, DXF, PDF or DWG.
- Construction guides set out from any edge or corner at a typed distance, measurement of distances, volume, mass, centre of mass and moments of inertia, a linear FEA of a part or a joined assembly for its stiffness, stresses and lowest natural frequencies, and steady heat conduction through a part: hold faces at temperatures, heat them or cool them by convection, and read the temperatures and the heat that flows, with the material's conductivity and its source.
- Exchange: STEP and IGES in and out as exact geometry (STEP keeps assembly structure, names and colours), STL, 3MF, Blender GLB, SketchUp `.skp` files (read, 2013 and newer; written as SketchUp 2017 files, which SketchUp 2017 and newer open) without SketchUp installed, COLLADA for SketchUp, and the `.kscene` SketchUp bridge.

## Download and try it

1. Download **`Ketchup-<version>-Setup.exe`** from the [latest release](https://github.com/pietrobb/Ketchup/releases/latest) and run it. It installs for the current user only, without administrator rights, into `%LOCALAPPDATA%\Programs\Ketchup` and adds **Ketchup** and **Ketchup Viewer** to the Start menu. If you prefer not to install anything, use `Ketchup-<version>-Portable.zip`, or `Ketchup-Viewer-<version>-Portable.zip` for just the Viewer.
2. Download **`Ketchup-<version>-Examples.zip`** from the same release, unpack it, and double-click any `.ketchup` file to open it in Ketchup. Double-click `kitchen.ketchup-view` to open it in Ketchup Viewer.
3. Optional: connect your AI harness (below) and ask it to *"model a 120 × 60 cm desk with two drawers"*.

Requires Windows 10 or 11 x64. The Visual C++ runtime comes with the programs (only the older 0.3.1 also needs the [Microsoft Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist) for x64, 14.29 or later). The installer and the programs are signed by AEON GROUP spol. s r.o. No account, API key or Python is needed. What changed in each release is in [CHANGELOG.md](CHANGELOG.md).

**On a Mac**: download **`Ketchup-<version>-macOS.dmg`** from the latest release, open it and drag **Ketchup** into Applications. **`Ketchup-Viewer-<version>-macOS.dmg`** holds **Ketchup Viewer** the same way. Ketchup needs a Mac with Apple Silicon (M1 or newer) and macOS 11 or later; the Viewer also runs on Intel Macs. Both are signed by CENTAURY Plus s.r.o. and notarized by Apple. The examples are in the same release.

**On Linux** (since 0.4.0): download **`Ketchup-<version>-Linux-x86_64.tar.gz`** from the release, unpack it anywhere and run `ketchup-app` (Ketchup) or `ketchup-viewer` (Ketchup Viewer) in the folder; the workers and the OCCT libraries are beside them, nothing is installed. It needs an x86-64 Linux with glibc 2.39 or later (Ubuntu 24.04, Debian 13, Fedora 40 or newer), Vulkan drivers and X11 or Wayland: on Ubuntu the packages in [`scripts/linux/runtime-packages.txt`](scripts/linux/runtime-packages.txt). `sha256sum -c SHA256SUMS.txt --ignore-missing` checks the download.

## Examples you can open right away

The examples are in `Ketchup-<version>-Examples.zip` on the [release page](https://github.com/pietrobb/Ketchup/releases/latest) and in the [`examples`](examples) folder. Double-click a file or use **File → Open**.

| Example | Try it for |
|---|---|
| [`table.ketchup`](examples/programs/table.ketchup) | The table program above. A good first model to edit by hand or with AI: your edits are written into the program saved inside the document; [`table.star`](examples/programs/table.star) is that program as it ships, to read. |
| [`wardrobe-chair-table.ketchup`](examples/wardrobe-chair-table.ketchup) | Furniture with 82 bodies and hundreds of drilled holes. |
| [`hettich-quadro-v6-drawer.ketchup`](examples/hettich-quadro-v6-drawer.ketchup) | A drawer assembly with exact STEP hardware, joints, travel limits and a motion study. |
| [`house-project.ketchup`](examples/house-project.ketchup) | The large timber-frame house from [`house-project.star`](examples/programs/house-project.star). Try the drawing set and the material takeoff (**Tools**). |
| [`tiny-house.ketchup`](https://github.com/pietrobb/Ketchup/releases/download/sample-files/tiny-house.ketchup) | The tiny house from [`tiny-house.star`](examples/programs/tiny-house.star), with layers, takeoff and project drawings. A 25 MB download from the [sample files](https://github.com/pietrobb/Ketchup/releases/tag/sample-files) release. |
| [`garden-studio-colored.ketchup`](examples/garden-studio-colored.ketchup) | A coloured garden studio built from exact solids. |
| [`grooved-beam-array.ketchup`](examples/grooved-beam-array.ketchup) | 480 occurrences of 24 shared definitions, to try the viewport, selection, the Outliner and instancing. |
| [`kitchen.ketchup-view`](viewer/samples/kitchen.ketchup-view) | A package for **Ketchup Viewer**, where you can review a model and save comments. |

More programs you can run on an empty model are in [`examples/programs`](examples/programs): a cabinet, a modular doweled cabinet, shelves on a shared partition, a round stool and an anchored beam. An AI harness can read them and use them as templates.

## Connect your AI harness (MCP)

Your harness keeps its own model, account and subscription; Ketchup doesn't need an API key. `Ketchup.exe --mcp` runs an MCP server on stdio, and a connected harness works in the Ketchup window you have open. Besides modeling, it can import STEP, IGES, STL, DXF, DWG, GLB, SketchUp `.skp` and SketchUp scene files, read a drawing as objects, closed regions (rooms) and parallel line pairs (wall thicknesses), edit it (remove, draw, move, trim, extend, offset), and export everything the window can, including project drawings as PDF.

Set it up once, in any of these ways:

- **Installer:** keep *Connect your AI clients to Ketchup* checked on its last page.
- **Window:** the **Connect AI** section of the side panel lists Claude Code, Codex, Claude Desktop and Supervisor. **Connect** writes this Ketchup into the client's own configuration (`.claude.json`, `.codex\config.toml`, `claude_desktop_config.json`, Supervisor's `skills\mcp_servers.json`), so it works even when the client's command is not on the window's PATH; **Use this Ketchup** replaces an entry that starts another program, for example a deleted development build.
- **Terminal:** `& "$env:LOCALAPPDATA\Programs\Ketchup\Ketchup.exe" --mcp-setup | Out-Host` sets up every client it finds and prints what each starts now.
- **By hand**, with the default installation:

Claude Code (PowerShell). `--scope user` makes the server available in every folder:

```powershell
claude mcp add --scope user ketchup -- "$env:LOCALAPPDATA\Programs\Ketchup\Ketchup.exe" --mcp
```

Codex (PowerShell):

```powershell
codex mcp add ketchup -- "$env:LOCALAPPDATA\Programs\Ketchup\Ketchup.exe" --mcp
```

Other harnesses take the same command in their MCP configuration. Replace `<you>` with your Windows user name:

```json
{ "mcpServers": { "ketchup": { "command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\Ketchup\\Ketchup.exe", "args": ["--mcp"] } } }
```

On a Mac, with Ketchup in Applications, the command is the program inside the app (in 0.3.3 the app was named `Kečup.app`, so the path was `/Applications/Kečup.app/...`):

```sh
claude mcp add --scope user ketchup -- "/Applications/Ketchup.app/Contents/MacOS/ketchup-app" --mcp
```

Then start a new session of the harness and ask, for example, to *"open tiny-house.ketchup in Ketchup and make the house 1 m longer"*.

The tools connect to the open window by themselves (with several windows open the agent picks one); if none is open, the agent can start one. A newly connected client replaces the previous one. While a client is connected, the status line names it (*Connected AI: Claude Code*) next to a **Disconnect** button. Documents the agent opens or saves join **File → Open Recent**.

When an agent also develops Ketchup in this checkout, use `scripts\ketchup-mcp-server.cmd` as the command instead. It runs the server from `target\mcp-server` and the windows it opens from copies of the newest build under `target\mcp-windows`, so `cargo build --release` can replace `target\release` while those windows stay open. **Connect** and `--mcp-setup` in a window built in this checkout register it. By hand, from the checkout root (PowerShell):

```powershell
claude mcp add --scope user ketchup -- "$PWD\scripts\ketchup-mcp-server.cmd"
codex mcp add ketchup -- "$PWD\scripts\ketchup-mcp-server.cmd"
```

If the server does not start, the script writes the reason to stderr, which the harness shows in its MCP log; for example, there is no `target\release\ketchup-app.exe` yet because `cargo build --release` has not run.

## How a change reaches the model

```mermaid
flowchart LR
    UI[Manual tools] --> CMD[Canonical command batch]
    AI[AI client over MCP] --> PLAN[Bounded proposal]
    SDK[Plugin / script] --> PLAN
    PROG[Rule program] --> CMD
    PLAN --> CMD
    CMD --> CHECK[Validate identity, limits, and revision]
    CHECK --> DOC[Immutable document revision]
    DOC --> GRAPH[ExactBRepGraph]
    GRAPH --> WORKER[Isolated OCCT worker]
    WORKER --> RESULT[Verified exact result]
    DOC --> VIEW[Viewport and Outliner]
    RESULT --> VIEW
    RESULT --> EXPORT[Exports and production files]
    DOC --> UNDO[Undo / Redo]
```

Manual tools, rule programs, plugins and AI all change the model through one command path: every accepted change is validated, atomic and one Undo step. Stale, invalid, oversized, timed-out or disconnected AI proposals are rejected without replacing the last valid model. Exact geometry is computed by Open CASCADE Technology in a supervised worker process, so a crash there cannot take your document with it; a crash of the window leaves a work-recovery copy beside the file.

## What Ketchup does not do yet

Honest limits, so you know where it stands next to a mature mechanical CAD such as SolidWorks:

- **Automatic hole callouts read one bore per hole.** A callout describes what the exact part has: a through hole or a flat or drilled bottom, counterbores, a countersink, and a cosmetic or modeled metric thread, grouping equal holes as `4×`. A hole whose wall another cut breaks, that widens below its entry (an undercut or a groove), or that carries two threads is reported with the cut's name and the reason, not guessed; use a reviewed manual note for it. Each callout has a leader to one of its holes in a view that shows the hole as a circle; a hole no view shows as a circle is reported. After a source changes, regenerate its callouts before exporting.
- **No native SolidWorks or Parasolid files.** Use STEP or IGES (exact) for CAD exchange. SketchUp `.skp` files are read and written; a written `.skp` holds triangles merged into faces, not exact B-Rep or parametric history.
- **The catalogue of standard mechanical parts is small.** Rule programs can place deep-groove ball bearings 6000 to 6012 and 6200 to 6212, HIWIN MGN9, MGN12 and MGN15 carriages and the mounting holes of their rails, and DIN 69051 ball screw nuts and shafts, NEMA 17 and 23 stepper motors, with the supplier's dimensions, and the outer size of Motedis 20, 30 and 40 mm slot profiles. The library has no rail or slot-profile cross-section: the catalogues do not dimension them and the HIWIN and Motedis terms do not allow their CAD files to be published, so you supply the section from the supplier's CAD file. Ball tracks and seals are not modelled, and other sizes and suppliers come in as STEP.
- **Simulation is linear.** Load paths, EC5 timber checks, a linear FEA (trusses, frame elements and tetrahedra, up to 65,536 tetrahedra per mesh of an exact part and as many elements as fit 512 MiB of solver memory) and steady heat conduction through one exact part of one material. The FEA finds the stiffness and stresses of a part, or of an assembly whose parts are joined at faces or at their face-to-face mates, and its lowest natural frequencies. A joint is rigid or a spring whose stiffness you give; bolts, contact and friction are not modelled. Not nonlinear, transient thermal, radiation, thermal stress, transient or forced-vibration, or fatigue analysis.
- **CAM is 2.5D.** Contours, pockets and drilling are cut from the top with one tool per program; there is no 3D surface machining, no adaptive clearing and no tool library. The window's CAM review machines one selected face per program; a connected AI or the headless SDK can list several. Faces bounded by B-spline or ellipse edges are refused, and so is an inside corner whose radius equals the cutter's. woodWOP mills the outline of a blank that is not a rectangle from the rectangle sawn around it, and mills a hole or an opening through a part, round or a rectangle with or without rounded corners, as a pocket that leaves 1 mm to finish by hand (a notch at the edge with only its inner corners rounded runs the pocket past that edge); its production package programs a part machined from both faces as two setups, A underside up and B top up.
- **Exact operations are bounded.** Fillet, shell, sweep, loft and Booleans cover tested cases and fail with an explanation rather than produce doubtful geometry. Freeform surfaces are lofts through sections, optionally along a guide and stretched to a rail, patches filled into one closed loop of curves and through a network of up to 64 curves inside it, blends between two surfaces meeting each in position, tangent plane or curvature, and surfaces reshaped by moving one control point while chosen seams keep their continuity. A surface that would miss its curves, or a move that would break a kept seam, is refused with what it measured.
- **Undo history lives in memory** for the session and reaches back 30 edits; Save writes only the current revision. A work-recovery copy keeps your edits and their Undo steps through a crash.
- **Windows, macOS and Linux x86-64 are the desktop platforms.** Ketchup on macOS needs Apple Silicon. The Linux package is an archive to unpack, not signed and without a menu entry or file associations.
- **No stable public API or long-term file-format promise yet.** A newer Ketchup opens older files. A document without underlays and annotations whose imports stay within the limits of 0.2.0 (at most 1 024 objects made by one import, a DXF source of at most 8 MiB, other sources of at most 32 MiB) is saved so that 0.2.0 opens it too. Ketchup 0.2.0 and later refuse a file a newer version saved and change nothing. A document whose drawing sheets keep a language, a ±0,000 level or its altitude, a table of storeys, a north or revisions is saved so that every released version refuses it; 0.3.3 saved it so that 0.3.2 and earlier opened it and dropped those settings at their next Save. **Do not open files saved by a later version in 0.1.0:** it takes them for damaged files and may open an older `.recovery` copy instead, and saving there can overwrite the newer file.

## Where it goes next

The next steps that would move Ketchup furthest toward a full production CAD:

1. Broader exact modeling: more fillet and shell cases.

With these, Ketchup could design a machine like its own CNC router end to end: frame from aluminium profiles, ball screws and linear-guide carriages from the parts library (a first set of sizes is there) on rails whose cross-section comes from the supplier's CAD file, drawings with tolerances for the machined plates, and toolpaths to make those plates.

## Build and run

The supported development platforms are **Windows x86-64** and **macOS on Apple Silicon**, both with Rust 1.97.0 and OCCT 8.0.1. See the [Windows toolchain guide](docs/toolchain/WINDOWS.md) for the pinned native environment on Windows; building on a Mac is described below, after Linux.

```powershell
cargo build --locked --release
target\release\ketchup-app.exe
```

The release build includes the exact and program workers the window starts beside itself.

Validate the workspace with the commands of [AGENTS.md](AGENTS.md) §6 and §8:

```powershell
cargo test --locked --workspace --all-targets
cargo test --locked --workspace --all-targets -- --ignored large_house
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
Get-ChildItem scripts\check_*.py | ForEach-Object { python $_.FullName }
python scripts\run_production_tests.py
```

Filter a run after `--` (for example `-- member_design::`). The last command runs the Python tests that drive the built headless CLI and fails on any skip. Install the pre-push hook, which runs fmt, the checks and Clippy, once per clone with `git config core.hooksPath scripts/hooks`.

The Rust workspace also builds on Linux, against the pinned OCCT 8.0.1 built by `scripts/linux/build-occt.sh` (it needs CMake, Ninja and clang). A system or distribution OCCT does not work: the build links CORE-MATH (`third_party/crmath`, [ADR 0010](docs/adr/0010-correctly-rounded-libm.md)) into every OCCT library and installs `libketchup_crmath.a` beside them, so OCCT computes the same bits as on Windows and macOS instead of calling glibc's `sin`, `pow` and the like. Make the libraries loadable with an rpath:

```bash
git clone https://github.com/Open-Cascade-SAS/OCCT.git third_party/occt-src
git -C third_party/occt-src checkout b8f597c677811d1f9f4d8a97f5ae2825c0353a42
scripts/linux/build-occt.sh
export RUSTFLAGS="-C link-arg=-Wl,-rpath,$PWD/third_party/occt-install-r0-v1/lib"
cargo build --locked --release
scripts/linux/build-package.sh        # Ketchup-<version>-Linux-x86_64.tar.gz in artifacts/linux-package/<version>
```

`build-package.sh` (it also needs patchelf and cargo-about) puts the programs, the workers and the OCCT libraries they load into one folder, points the programs at `lib/` beside them, and checks the archive with `scripts/linux/check-package.sh`: every library is in it or on the system, each worker answers its Hello, the app verifies its install and reads a document, the Viewer opens a package. For a release, pushing the tag `v<version>` runs the **Linux package** workflow, which builds the archive and checks it again in a clean Ubuntu 24.04 container that has only the packages of `scripts/linux/runtime-packages.txt`; its artifact `linux-package` holds the archive and its `SHA256SUMS.txt`. Download it, check it (`sha256sum -c SHA256SUMS.txt` in its folder, in Git Bash), and give it to the Windows release script beside the macOS packages, so the release's `SHA256SUMS.txt` names it:

```powershell
gh run download (gh run list --workflow linux-package.yml --branch v<version> --limit 1 --json databaseId -q ".[0].databaseId") --name linux-package --dir artifacts\linux-package\<version>
scripts\windows\build-installer.ps1 -Sign -MacPackages <app.dmg>,<viewer.dmg> -LinuxPackage artifacts\linux-package\<version>\Ketchup-<version>-Linux-x86_64.tar.gz
```

The same script builds `Ketchup-Viewer-<version>-Web.zip`, the web Viewer for a manufacturer's site, with `scripts/windows/build-web-viewer-zip.ps1` (it needs wasm-bindgen-cli 0.2.126 and Python with Playwright and Pillow). Before the zip goes into `SHA256SUMS.txt`, `viewer/web/tests/web_zip_check.py` unzips it, serves it on `127.0.0.1` and checks in headless Chromium that the sample kitchen opens by its shared link and in `embed-test.html`, and that a cut-short package is refused.

On an Apple Silicon Mac, with the Xcode command line tools, CMake and Ninja, `scripts/macos/build-occt.sh` builds the same pinned OCCT 8.0.1 with CORE-MATH linked in (arm64; `KETCHUP_OCCT_ARCHS` for others). The libraries carry their install path, so `cargo build` and `cargo test` find them without an rpath:

```bash
git clone https://github.com/Open-Cascade-SAS/OCCT.git third_party/occt-src
git -C third_party/occt-src checkout b8f597c677811d1f9f4d8a97f5ae2825c0353a42
scripts/macos/build-occt.sh
cargo build --locked --release
scripts/macos/build-app.sh            # Ketchup.app and a .dmg in artifacts/macos-app/<version>
scripts/macos/build-viewer-app.sh     # Ketchup Viewer.app (arm64 + x86_64) and a .dmg
```

Both app scripts write the third-party notices with `scripts/third_party_notices.py`, which needs Python 3 and cargo-about 0.9.2, the version CI pins (`cargo install cargo-about --version 0.9.2 --locked`); so do the Windows packages. Both sign ad hoc, for this Mac; `--sign "Developer ID Application: …"` signs for other Macs, and notarization is a separate step.

Notarization is not scripted, as it needs the Apple developer account of CENTAURY Plus s.r.o.; whoever makes the release runs it on the Mac for each signed `.dmg`, before the Windows release script takes them with `-MacPackages` and sums them into `SHA256SUMS.txt` (stapling changes the file). That script refuses a `.dmg` not signed with the Developer ID of CENTAURY Plus s.r.o. or without its notarization ticket stapled:

```bash
xcrun notarytool store-credentials ketchup-notary --apple-id <Apple ID> --team-id <team ID>   # once
dmg=artifacts/macos-app/<version>/Ketchup-<version>-macOS.dmg   # then the Viewer's, in artifacts/macos-viewer
xcrun notarytool submit "$dmg" --keychain-profile ketchup-notary --wait   # "status: Accepted"
xcrun stapler staple "$dmg"
spctl --assess --type open --context context:primary-signature -v "$dmg"   # "source=Notarized Developer ID"
```

`KETCHUP_OCCT_ROOT` points the build at an install elsewhere. CI builds and tests the crates with OCCT on Linux and Windows on every pull request, and on macOS builds the app bundle and runs the live tests against it.

## Architecture

Ketchup has one canonical, revisioned document and one validated mutation gateway. Geometry workers, rendering, picking, drawings, validation, imports, exports, UI, plugins and AI are projections or clients of that authority rather than parallel model stores.

Read project authority in this order:

1. [`AGENTS.md`](AGENTS.md): the working rules for every contributor and coding agent. Generic geometry only in the core; validators report instead of blocking; only data-protecting checks.
2. [Accepted ADRs](docs/adr) for the decisions they own. [ADR 0009](docs/adr/0009-rule-programs-and-a-generic-core.md) sets the current direction: rule programs and a generic core, with named-product code paths removed and kept out by `scripts/check_no_named_products.py`.
3. The [interaction specification](docs/design/README.md) and [implementation plan](docs/design/IMPLEMENTATION_PLAN.md) for UI behavior.

Earlier specifications, dated code reviews and working notes are kept in [`docs/archive`](docs/archive) for history only; they are not binding.

## License

Ketchup is licensed under the [Apache License 2.0](LICENSE).
