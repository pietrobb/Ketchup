# Roadmap: from a model to a building-permit submission

**Goal.** One person goes from a Ketchup model of a house (timber frame first, then any building)
to a set of documents a Slovak or Czech building office accepts. Partners must be able to work on
the drawings in AutoCAD, BricsCAD or DraftSight without redrawing them. That partner may be an
architect, a structural engineer, or a specialist in fire safety or building services. In short:
model it, export the set, send it to the office, done.

Ketchup does not replace the authorised designer. It produces the documents, and the authorised
designer checks, stamps and signs them. Every report it writes says which checks it made and which
it did not.

This plan is ordered. Each work package (WP) states:
- where the code goes;
- what "done" means;
- its rough size: S is up to a few days, M about a week, L several weeks.

The rules of `AGENTS.md` apply throughout:
- The core gets only generic operations. Hatch patterns, a labelled region with an area, layer
  mapping and level marks are generic.
- Domain content lives in the program library or in data files, not in Rust. That covers material
  names, a room-name list, the office title-block template and default layer names.
- Validators against a standard are allowed. A thermal check after STN/CSN 73 0540-2 is one.

## 0. State at `8d781633` (0.3.2), checked against the code

The drawing set (`ketchup-manufacturing/src/project_drawings*`) already has these sheets:
- one plan per storey;
- a longitudinal and a cross section;
- four elevations;
- a window and door schedule;
- shop drawings of walls and floors;
- cutting plans.

What the sheets carry today:
- **Frame and title block.** An ISO A frame and a title block with 12 user fields
  (`title_block.rs`).
- **Language.** Sheet language `cs`, `sk` or `en`.
- **Zero level.** A zero level (`zero_level_mm`).
- **Program annotations.** Texts, dimensions with ticks, and leaders (`project_drawings/annotations.rs`).

Gaps that matter for a permit set:

| Area | Today | Needed |
|---|---|---|
| Parts cut by the plane | Solid fill plus heavy outline (`sheet_pdf::Mark::Fill`) | Material hatching per ISO 128-50 / STN 01 3420 |
| Sheet DXF | AutoCAD R12 (`sheet_dxf.rs`) | DXF 2013 or later, so that AutoCAD users can work on it |
| Sheet DXF content | LINE per pen layer, fill outlines on CUT, TEXT; no HATCH, DIMENSION, blocks or paper space | All of these (section 2) |
| Sheet DWG | Converted from that DXF | The same content |
| Dimensions | Overall dimensions per view, plus what the program annotates | Chains of openings, walls and overall size; parapet heights |
| Levels | Derived from floor areas (heuristic; wrong for layered floors, review 2026-11-08 MF-241) | A storey table entered as data |
| Rooms | None | Number, name, area, floor finish, clear height; a room table |
| Plan symbols | No section markers, north arrow or material legend | All three |
| Site plan | None | A site plan on the cadastral map in S-JTSK |
| Reports | EC5 member checks in the program output | A printable statics report, a thermal assessment and area statements |
| PDF | Vector PDF | PDF/A, ready for a qualified electronic signature |

The underlay editor can already delete, move, rotate, mirror, trim, extend and offset. It draws
lines, rectangles, circles, arcs and text. It writes a DXF/DWG back with every unchanged object as
it was. Section 3 builds on it.

## Phase 0. Correctness first (blocks everything below)

A permit set with a wrong level or an unearned "pass" is worse than no set. These come from
review 2026-11-08 and must be fixed before the drawings are promoted for permits.

- **WP-0.1 (M).** Make the statics edge rule and joint kinds explicit:
  - PG-240: a side ledger counts as holding the top edge;
  - PG-141(b): sloped extrusions;
  - PG-241: any non-English joint kind fastens;
  - PG-243.

  Done when:
  - an unknown joint kind is `not_verified`;
  - the probes of that review end on the safe side;
  - the house golden runs at pitches 30/40/50 with snow.
- **WP-0.2 (M).** Storeys as data (MF-241); this replaces the level heuristic. For each storey the
  sheet settings hold:
  - name;
  - finished-floor level;
  - structural level;
  - the absolute height of +/-0.000 (Bpv).

  Done when tiny-house shows +/-0.000 at the finished floor and the upper storey cut at its own
  finished floor plus the cut height.
- **WP-0.3 (S).** Merge the woodWOP CRLF fix (PR #33). Add a known-issue note to 0.3.2.
- **WP-0.4 (S).** Fix CD-240 (Discard shifts drawn-object ids) and SEC-241 (`--mcp-setup` under
  sudo).

## Phase 1. Drawings that follow the drawing standards (PDF)

Target conventions:
- STN 01 3420 / CSN 01 3420 (drawings of buildings);
- ISO 128 (lines, cuts, hatching);
- ISO 5457 (sheet sizes, frame, filing margin; it has no folding scheme);
- DIN 824 (folding to A4, form A with a filing margin);
- ISO 7200 (title block).

The national standard governs where it differs. The implementer reads the current edition before
coding the conventions in.

- **WP-1.1 (S). Pen table.**
  - Named pens with a width and a dash: 0.13, 0.18, 0.25, 0.35, 0.5, 0.7 and 1.0 mm.
  - Line types: continuous, dashed (hidden or above the cut), dash-dot (axes, cut planes) and
    dash-dot-dot.
  - A drawing-set setting maps each role to a pen. The roles are cut outline, visible edge, hidden
    edge, axis, dimension, text and underlay.
  - Done when the defaults match the national standard and a user file can override them.
  - **Status:** done. The standard table is `crates/ketchup-model/library/drawing-pens.json`
    (`ketchup_model::drawing_pens`), one ISO 128-20 line group (thin 0.25, thick 0.5, very
    thick 1.0 mm, 1 : 2 : 4), which `tests/drawing_pens.rs` checks as a ratio. The current
    edition of STN 01 3420 has not been read against it yet; if it names another group, only
    the library file changes. `export_drawings` takes the user's table as `pen_table`
    for one export. The PDF sheets and the DXF/DWG layers print with it. Still open: keeping
    the user's table in the document, and hidden edges, which no view draws yet.
- **WP-1.2 (M). Material hatching in cuts.**
  - A hatch is a generic property of a material: families of parallel lines (angle, spacing,
    offset, dashes), solid, or a band pattern drawn along the band's midline. The band pattern is
    the zigzag of soft insulation, laid across the thickness.
  - Spacing is in paper millimetres, so it reads the same at 1:50 and 1:100.
  - The library gives defaults per material: solid timber, glulam, CLT, OSB, gypsum and fibre
    board, mineral wool, wood fibre, EPS/XPS, concrete, reinforced concrete, masonry, gravel, soil
    and membranes. Membranes are a single thick line, not a hatch.
  - Done when every section and plan of tiny-house and house-project shows each material with its
    own hatch, and the legend (WP-1.7) lists them.
  - **Status:** done; the legend of WP-1.7 lists the hatches of each sheet. The table is
    `crates/ketchup-model/library/drawing-hatches.json` (`ketchup_model::drawing_hatches`): line
    families in paper millimetres, solid, the insulation band (`band_pieces`, a stroke from face to
    face every half thickness) and the membrane. A program names its own materials' hatches with
    `material_hatch()`; the `large_house_programs_cut_every_material_with_its_hatch` test checks
    that no material of either house is left a shade of its colour.
- **WP-1.3 (M). Dimension chains on plans.**
  - Three chains outside each facade: openings, walls and offsets, overall.
  - Room dimensions inside.
  - Opening labels with width/height and parapet height.
  - Ticks, not arrows, where the standard asks for them.
  - The chains are generated from the model on every export, and user dimensions (WP-3.2) are
    kept.
  - Done when the tiny-house plan carries all three chains and they add up to the overall
    dimension.
  - **Status:** done. Inside, each room gets its clear width and depth from wall face to wall
    face (`project_drawings/room_dimensions.rs`), read off the cut walls, not off named regions:
    parallel lines 50 mm apart cross the plan, and a gap between two walls that walls (or an
    opening) also close above and below is a room's width there. The same gap on the most lines
    is the room's; a gap an opening bounds would measure its frame and is left out; an L-shaped
    room gets a dimension for each part. The dimension stands a third of the way across the
    room, clear of its label, and is left out where its text would not fit; the export answer's
    `room_dimensions` lists them. The lines run along each direction the wall faces take (the
    eight with the most face), not along the sheet, so a building turned on its site or a wing at
    an angle keeps its room dimensions, and a window or door closes a room by the plan outline
    of its solids, not by a box square to the sheet (capability review run 1633). A room the
    walls close all round that no direction measures (no two of its walls face one another) is
    found by flooding the plan's outside on a 50 mm grid and named in `rooms_not_dimensioned` (a
    point inside it per plan, a count for the set) and in the window's export message. Under
    each opening's mark a plan writes its width/height ("1200/1250", the longer of its plan
    extents over its height, from the opening's solids) and, when it stands above the storey's
    floor (±0,000 without one), its sill ("parapet 900", `drawings-openings-sill`); a door has
    none. A slanted opening's width is the longer side of its plan box. Each side
    of a plan reads the walls it cuts from outside (`project_drawings/dimension_chains.rs`):
    nearest the plan the openings that face it (their jambs), then the walls (the corners, every
    wall meeting the facade from inside, where the material behind it runs 1 m or more into the
    house across cavities up to 300 mm, and the facade's offsets), outermost the overall size. A
    chain no finer than the next one out is left out, so a plain box draws its corners and its
    overall size. They replace a plan's two overall dimensions, with ticks, and the export
    answer's `dimension_chains` lists them per side. The
    `large_house_the_house_sheet_has_plan_sections_and_elevations_of_the_visible_layers` test
    checks that the tiny-house plan has all three on a side and that each adds up to the overall
    size. A wardrobe cut by the plan against a facade counts as a wall meeting it.
- **WP-1.4 (S). Level marks.**
  - A level mark symbol per STN 01 3420 in sections and elevations, with relative and absolute
    height (+/-0.000 = 245.300 Bpv).
  - Plans get floor-level marks.
  - Built on WP-0.2.
  - **Status:** sections and elevations mark ±0,000 with its altitude (`zero_altitude`), every
    finished floor and structural level of the table of storeys, the top and the bottom below
    ±0,000 (`project_drawings/levels.rs`). Each plan marks its floor against ±0,000 inside its
    walls (`project_drawings/floor_level.rs`): a circle with two opposite quarters filled and the
    level beside it, at the free place nearest the plan's middle that cut walls enclose on all
    four sides; a plan with no enclosed room gets none, and the export answer's `floor_level`
    says which plans got one. The symbols have not been read against the current edition of
    STN 01 3420 yet.
- **WP-1.5 (M). Rooms (generic labelled regions).**
  - A region is a closed area on a storey with these fields:
    - number;
    - name;
    - floor finish;
    - clear height;
    - free fields.
  - Its area and perimeter come from the plan cut, to the finished inner face of the walls.
  - Plans get a label for each region.
  - The room table gives per-storey and total areas and is written to the sheet and to CSV/XLSX.
  - Names and finishes come from a library list, not from code.
  - Done when tiny-house has its rooms labelled and the table's sum equals the usable floor area
    within 0.01 m2.
  - **Status (part 1):** rooms are named in the document (`rooms` of `export_drawings`: a point
    inside, number, name, floor finish, clear height, free fields) and each plan finds the space
    its cut walls, windows and doors close round the point (`project_drawings/rooms.rs`), measures
    its area and perimeter (a column in it is a hole) and writes the label there. The answer lists
    each plan's rooms, the rooms it could not measure and why, and the closed spaces no room
    names.
  - **Status (part 2):** the last sheet of a whole set tables the measured rooms storey by
    storey (number, name, floor, clear height, perimeter, area), each storey's area under its
    rooms and the usable floor area under them all (`project_drawings/room_table.rs`, captions
    in sk/cs/en). The table's sums add the areas as written; the answer's `room_table` also gives
    `usable_area_m2`, the rooms' areas summed unrounded, so the two can be compared.
  - **Status (part 3):** `room_table_path` of `export_drawings` also writes the table as CSV (the
    sheet language's decimal mark) or XLSX: a row per room with its storey, numbers as numbers in
    m and m², a column per free field, each storey's area and the usable floor area
    (`app/room_table_file.rs`). It is written with the set or not at all, and a file there the
    document did not write is replaced only once the user agrees.
  - **Status (part 4):** names and finishes come from `crates/ketchup-model/library/room-names.json`
    (`ketchup_model::room_names`): each room and floor finish named in English and labelled in
    Slovak and Czech. A room named by any of them, in any letter case, is drawn and tabled in the
    sheet language; other text as given, and the document keeps what the designer wrote.
  - **Status:** done. A window or door closes its room from jamb to jamb at the wall's inner
    face, so the reveals are no part of the floor (`rooms.rs`, `wall_gap`). A room counts only
    the floor under it: the plan also cuts the storey just under its floor level, and a part of a
    space with no slab there (a stair opening its railings leave open to the room) is no part of
    its area (`floored_areas`; capability review run 1645 found the loft counting its stair
    opening). A storey whose floor is not modelled counts its spaces whole. The tiny house names
    its two rooms ("Kitchen and living room" 20.77 m² inside the 5.80 × 3.60 m walls less the
    stairs and stove, "Sleeping loft" 17.63 m², the stair opening of 2.69 m² and the flue's no part
    of it), labels them in Slovak, and its table's 38.40 m² is the usable floor area within
    0.01 m² (`large_house_the_tiny_house_rooms_are_labelled_and_tabled`).
- **WP-1.6 (S). Plan symbols.**
  - A north arrow; the model holds the angle of north.
  - Section markers (A-A, B-B) with view direction, placed where the sections are cut.
  - A graphic scale bar.
  - Elevations named by the side they face (south, north, ...) from the north angle, in the
    sheet language.
  - **Status:** done. A plan draws its north arrow when north is set
    (`project_drawings/compass.rs`) and marks where the sections cut it (`section_marks.rs`);
    elevations are titled by their side. Each plan draws a graphic scale on its title's line (`scale_bar.rs`): black and white
    parts, the longest of 0.5 to 500 m that its sheet's scale draws 15 to 60 mm long in the room
    beside the title, metres over it; the export answer's `scale_bar_m` gives its length.
- **WP-1.7 (M). Legend and build-up callouts.**
  - A legend of the hatches and line types used on the sheet.
  - A callout for every build-up a section cuts, such as a wall, floor or roof: a leader to the
    section and a table of its layers outside-in, with material and thickness.
  - The build-ups come from the model, because the program library already describes them.
  - **Status:** done. Every sheet draws a legend (`project_drawings/legend.rs`) in the band the views keep free
    beside the title block. First a piece of each kind of line its views draw (cut outline,
    seen edge, section line, underlay) with that role's pen, when there is more than one kind
    to tell apart, labelled from the `labels` of `drawing-pens.json`; then a swatch of each
    hatch once, drawn as the cut is, labelled from the `labels` of `drawing-hatches.json`. Both
    in the sheet language; a user pen table may relabel a line. The PDF and the DXF/DWG carry
    it. What the band has no room for, beside revisions on a narrow sheet, is named in the
    sheet's `legend_left_out`, not dropped unsaid.
    The build-ups (`project_drawings/buildups.rs`) are read from the model's solids as the
    sections cut them: cuts that are long strips lying face to face are the layers of one
    build-up, so a wall the program builds in two parts (inner layers and facade) reads as one,
    and studs and the wool between them are one layer. Each distinct build-up of a sheet is
    tagged S1, S2, …; each section that cuts it draws a leader from a dot on its outer face
    across all its layers to the boxed tag, and the legend lists under the tag its thickness
    and its layers from the outside in (a wall from the face away from the building's middle,
    a floor or roof from its top), each with its material and thickness by its hatch swatch.
    The export reply lists them per sheet as `buildups`.
- **WP-1.8 (S). Title block template as data.**
  - The title block layout is a user file: its fields, their sizes and an office logo.
  - It has free fields such as parcel number, cadastral area, client address and design stage.
  - It keeps an empty frame for the authorised designer's stamp and signature.
  - The sheets carry a revision table: index, date, description, by whom.
  - Default templates for SK and CZ are in the library.
  - **Status:** done. The layout is a `ketchup.title-block.v1` JSON
    (`crates/ketchup-manufacturing/library/title-block-{sk,cs,en}.json`, read by
    `title_block/template.rs`): rows of cells, each naming a standard field or a free field of
    the template, with its width, text height and weight; free fields parcel, cadastral area and
    client address; an empty 45 mm frame for the authorised stamp left of the block, which is
    135 mm wide, so that both fit the 180 mm inside the front leaf of a sheet folded to A4
    (WP-1.9). A template is at most 49 mm high, the band the views keep clear of, so a user's
    layout never moves a view, and at most 180 mm wide with its stamp frame, so folding never
    hides it.
    The sheets take the office's own template the document keeps (`title_template` in the sheet
    settings, the template's JSON with its logo), else the library template of their language;
    the free fields' values are kept in the document (`free_fields`), only those the template
    has a cell for. The revision table has a fourth column, by whom. MCP `export_drawings` takes
    the free fields' values (`title_free_fields`, kept) and the office template
    (`title_block_template`, kept for every later export; `"standard"` goes back to the
    library's). The drawings window loads a template from a `.json` file, can go back to the
    library's, and offers the template's free fields under its labels. A template carries the office logo as a PNG or JPEG data URI
    (`logo`) for a cell of its own, the logo fitted in it with its proportions, a transparent PNG
    on white.
- **WP-1.9 (M). Sheet composition.**
  - Several views per sheet, at their own scales, placed by the user and kept between exports.
  - Detail views: a crop of a section at 1:5 to 1:20.
  - Folding marks for folding to A4 (DIN 824 form A; ISO 5457 gives the filing margin).
  - A drawing register sheet listing every sheet of the set.
  - **Status:** the drawing register is done (`project_drawings/register.rs`): asked for
    (`DrawingSetOptions::register`, MCP `export_drawings` `drawing_register: true`), it is the
    last sheet and lists every sheet, itself too, with its number as the title block writes it,
    its title, scale and format, captioned in the sheet language. The drawings window ticks it
    on and off (`SheetSettings::drawing_register`, kept in the document), so the set the window
    exports or previews ends with it too. The folding marks are done
    (`project_drawings/folding.rs`): every sheet of the set is ticked at its edges, outside
    the frame, where it folds to an A4 packet after DIN 824 form A: the width in that standard's leaves, A3 125/105/190, A2 210/192/192,
    A1 210/190/125.5/125.5/190, A0 210/109.5/109.5/4 × 190, the filing margin at the back and
    the title block with the stamp frame beside it in front, the height in 297 mm panels from the bottom, and from A2 up the
    corner fold ticked 105 mm along the top edge.
    The leaf widths are taken from published DIN 824 form A figures, not yet checked against the
    standard's own text or an STN adoption of it; until they are, the folding marks are
    implemented, not verified.
    Detail views are done
    (`project_drawings/details.rs`, `DrawingSetOptions::details`, MCP `export_drawings`
    `details`): each crops the longitudinal or cross section to two corners and draws it
    again at 1:5, 1:10 or 1:20 with its cut build-up and the level marks inside the crop, on
    a sheet of details per scale after the elevations whose title block and register state
    that scale; a CAD drawing keeps it on paper alone. The section a detail is taken from frames
    its crop with the axis pen's dash-dot line, cut to what the section draws, and marks it
    with the detail's number boxed at its upper-left corner (from 1 in the order given); the
    detail's caption on its sheet is "Detail n" in the sheet language, or "n – caption" with a
    caption of its own (`view_page.rs`, `details::draw_crop`). Placing views is done
    (`project_drawings/placement.rs`, `DrawingSetOptions::view_places`, MCP `export_drawings`
    `view_places`): the user places a view by the corner of its room, the view named by what
    it shows (`ViewId`: the site plan, a storey's plan, a section, an elevation, a detail),
    not by its sheet's number, so a sheet gained or lost before it between exports leaves the
    place to its view; the document keeps the places (`SheetSettings::view_places`) so every later export lays the sheet out
    alike, and a place that runs off the drawing area above the title block band or overlaps
    another view lays that view in its row and says why. Several views at their own scales
    on one sheet are done for details (`DetailView::beside_section`, MCP `export_drawings`
    `details[].beside_section`): such a detail is drawn on the sections sheet in rows below
    the sections at its own scale, its caption ends with that scale, the sheet's title block
    and the register state both ("1:50, 1:10"), layout and placing size it at its own scale
    (`DrawnView::paper_scale`), the answer lists it with `own_scale`, and a CAD drawing keeps
    it on paper alone while the sections stay in model space. Plans, sections and elevations
    take a scale of their own alike (`ViewScale`, `DrawingSetOptions::view_scales`, MCP
    `export_drawings` `view_scales`, kept in `SheetSettings::view_scales`): the view, named
    by its `ViewId`, is drawn at one of the standard scales on its sheet of the set's scale,
    with the same caption, title block, answer and CAD treatment; a detail keeps its own and
    the site plan its sheet's. Views are also placed by dragging them in the sheet preview
    of the drawings window (`app/sheet_preview.rs`): the view under the pointer is
    outlined, the one dragged is outlined where it would go, and dropped its place in whole
    millimetres is kept in the document in place of any earlier one and the preview drawn
    again; a place the sheet does not take is named under the hint with why the view
    stays in its row.
- **WP-1.10 (S). PDF/A.**
  - Write PDF/A-2b with embedded fonts, an output intent and document metadata.
  - Both the set as one file and one file per sheet.
  - Done when veraPDF validates the output and a qualified electronic signature (made outside
    Ketchup) can be applied without invalidating it.
  - **Status:** PDF/A-2b done. Every PDF `sheet_pdf::pages_pdf`
    writes (the drawing set, the print window) is PDF/A-2b: the catalog carries unfiltered XMP
    metadata (`pdfaid` part 2, level B, title, author and subject the same as the document
    information, which leaves out an empty one) and an sRGB output intent whose ICC v2 profile
    `sheet_pdf/pdfa.rs` builds; the trailer carries a file identifier hashed from the file, so
    the same sheets give the same bytes. The typeface was embedded whole before. veraPDF 1.30
    (PDF/A-2b profile) passes a three-sheet set (144 rules, 0 failed; main before failed
    6.1.3, 6.2.4.3 and 6.6.2.1). A PAdES signature added as an incremental update (pyHanko,
    a test certificate rather than a qualified one) covers the whole file, validates, and veraPDF
    still passes the signed file. Both are kept by the Linux CI step "sheet PDFs pass veraPDF,
    also when signed": `tests/pdfa_validation.rs` checks a sheet with every kind of mark, and
    signs a copy with `scripts/pdf_signature_check.py` (a key made for the run, pyHanko pinned
    in `tests/requirements-pdf-sign.txt`), which must be intact, trusted, cover the whole file
    with no change, and still pass veraPDF. A qualified signature from a real card stays a
    manual check, made with the same script: sign the exported set in the signer's own
    program, then `python scripts/pdf_signature_check.py --verify <exported.pdf> <signed.pdf>
    [<trusted root>...]` checks the signing only appended to the export's bytes, that the
    one signature is intact, and that after it come only what a long-term (PAdES-B-LT/B-LTA)
    signer adds — validation data and intact document timestamps — so a set signed in the
    long-term form is accepted too; `verapdf --flavour 2b <signed.pdf>` checks it is still
    PDF/A-2b. The same test checks that a file changed or added to after signing, or signed
    from another export, fails, and `--long-term` signs a copy with validation data and a
    document timestamp appended, which `--verify` must accept and veraPDF must still pass.
  - **One file per sheet:** done. The drawings window's "Export PDF (a file per sheet)" and MCP
    `export_drawings` `pdf_per_sheet: true` write a PDF of each sheet (`DrawingSet::sheet_pdfs`)
    beside the `.pdf` path, numbered and listed (`plan.pdf.sheets.txt`) as a DXF set's sheets
    are, so exporting again replaces them and removes sheets beyond the new last.

## Phase 2. DXF/DWG that an AutoCAD user can keep working on

Today's sheet DXF is a picture made of lines. Partners need a drawing they can edit. Keep the R12
writer for CNC routers, and add a DXF 2013 (AC1027) writer for drawings. The underlay writer
already writes DXF 2007 and keeps code pages, so share its encoding.

- **WP-2.1 (L). Model space and paper space.**
  - The views go into model space at 1:1 in millimetres. Plans sit in real coordinates when the
    site is placed in S-JTSK (EPSG:5514), so that a site-plan underlay lines up.
  - Each sheet becomes a paper-space layout with viewports at the sheet scale.
  - The title block is a block with attributes.
  - Done when the tiny-house set opens in AutoCAD or BricsCAD (checked by hand once) and in
    `ezdxf` with zero audit errors.
  - **Status:** written (`ketchup_dwg::sheet`, `ketchup_manufacturing::sheet_cad`).
    - Plans, sections and elevations are in model space at 1:1. A plan the sheet turns lies
      unturned and its viewport turns it. A plan's north arrow and section marks go with it
      on `MARK`; the revision table stays on paper beside the title block.
    - One layout per sheet, with viewports at the set's scale.
    - Test sheets pass the `ezdxf` audit with zero errors and render like the PDF.
    - Still open:
      - the title block as a block with attributes;
      - shop drawings and cutting plans in model space (they are on paper only);
      - S-JTSK placement from the site (WP-4.1);
      - the manual check in AutoCAD or BricsCAD.
- **WP-2.2 (M). Layers by content.**
  - Each layer stands for what it holds, not for a pen: walls cut, walls beyond, openings,
    hatching per material, dimensions, texts, levels, rooms, axes, underlay and so on.
  - Each layer has a colour, a lineweight and a line type.
  - A mapping file sets the layer names, in an office scheme or an ISO 13567-style one. A default
    ships in the library.
  - Write the LTYPE table (DASHED, CENTER, HIDDEN, PHANTOM) with `$LTSCALE`, `$PSLTSCALE` and
    `$MSLTSCALE` set, so that dashes look right in model space and in layouts.
  - **Status:** content layers written.
    - The fixed default names are `CUT`, `CUT-FILL`, `VISIBLE`, `UNDERLAY`, `ON-CUT`,
      `DIMENSION`, `LEVEL`, `MARK`, `ANNOTATION`, `VIEW-TITLE`, `SHEET` and `SHEET-TEXT`.
    - Each entity keeps its pen as a lineweight. DASHED and CENTER are written, with
      `$PSLTSCALE` on.
    - Still open:
      - the mapping file for office or ISO 13567 names;
      - a split of `VISIBLE` by building element, which needs the model's tags on the marks.
- **WP-2.3 (M). HATCH entities.**
  - Every hatch of WP-1.2 becomes a HATCH.
  - The library maps each material to a standard pattern name with its definition: ANSI31,
    ANSI37, AR-CONC, EARTH, INSUL, or SOLID. A pattern that a stock AutoCAD has not got goes into
    the file as a user-defined pattern.
  - The boundary is the cut polygon, so the hatch moves with it when edited.
  - Done when `ezdxf` and the ODA converter read every hatch back with the same pattern and
    boundary.
- **WP-2.4 (M). DIMENSION, TEXT and STYLE.**
  - Dimensions are true DIMENSION entities with a DIMSTYLE: ticks, text height by scale, decimal
    comma. Editing a dimension in AutoCAD then works.
  - Texts are TEXT/MTEXT with a STYLE on a TrueType font that has Central European characters.
  - Room labels and level marks are blocks with attributes.
- **WP-2.5 (S). Blocks for symbols.**
  - Doors with swing, windows, north arrow, section marker and level mark become blocks, each
    inserted where it is used.
- **WP-2.6 (M). Office template.**
  - Read layers, line types, dimension and text styles, and blocks from the office's own `.dwt`
    or `.dxf` template.
  - Write the set using them, so that it looks like the office's own drawings.
- **WP-2.7 (S). Round-trip tests.**
  - A golden DXF of the tiny-house set.
  - The `ezdxf` audit and a DWG round trip through the ODA converter in CI.
  - A test that a partner's edit can come back. Open the DXF as an underlay in Ketchup and
    compare it with the model, in the spirit of the architect-DXF revision overlay proposed in
    review 2026-11-08.

## Phase 3. 2D drafting

The generated views never cover a whole permit set. Details, notes and corrections have to be
drawn, and they must survive the next regeneration.

- **WP-3.1 (L). Drafting tools on sheets and on 2D drawings.**
  - Drawing: polyline with arcs, spline, rectangle, polygon, circle, arc, ellipse.
  - Hatch: pick a closed region, set pattern, scale and angle.
  - Dimensions: linear, aligned, chain, baseline, angular, radius, diameter, arc length.
  - Annotation: leader and multileader; text with styles.
  - Editing: offset, trim, extend, 2D fillet and chamfer, array, scale, stretch, match
    properties.
  - Blocks: define, insert, attributes. Layers with lineweight and line type.
  - Area measurement.
  - Existing underlay tools are reused, not duplicated (`AGENTS.md` section 6).
- **WP-3.2 (M). Annotations anchored to the model.**
  - A dimension or note on a generated view attaches to model edges or points.
  - On regeneration it follows them.
  - When its reference is gone, it is shown as orphaned and listed, never silently dropped.
- **WP-3.3 (M). Construction details.**
  - A detail sheet from a section crop at 1:5 or 1:10, with hatches, build-up callouts and the
    drafting tools.
  - Typical junctions: foundation and sill, wall and floor, wall and roof, window jamb, sill and
    head.
  - Stored with the document and regenerated from the model, as in WP-3.2.

## Phase 4. Site plan

- **WP-4.1 (M). Cadastral map and survey as underlays.**
  - Import the cadastral map as DXF/DWG: SK from the cadastral portal or ZBGIS export, CZ from
    the CUZK export. Import the surveyor's DWG too.
  - Place them in S-JTSK; the underlay keeps national-grid precision already.
  - Import spot heights as points (CSV or DXF) and build a terrain surface from them.
- **WP-4.2 (M). Site plan sheet.** At 1:200 or 1:500, it shows:
  - the building footprint on the map;
  - distances from the footprint to the parcel boundaries, as generated dimension chains to
    picked boundary lines;
  - parcel numbers and neighbouring buildings from the underlay;
  - utility connections drawn by the user;
  - north arrow, legend, and a table of the building's corner coordinates in S-JTSK.
- **WP-4.3 (S). Area statement.**
  - Built-up area, paved area, green area and parcel area, with their ratios to the parcel.
  - Computed from the footprint and from regions drawn on the site plan (WP-1.5 regions, on the
    site).
  - Written to the sheet and to CSV.
- **WP-4.4 (S). Terrain in sections and elevations.**
  - The original and finished terrain line, cut from the surface of WP-4.1.

## Phase 5. Reports for the annexes

- **WP-5.1 (L). Printable statics report** in SK/CZ, as an annex for the structural engineer.
  - For each member:
    - inputs;
    - load cases and the governing combination;
    - formula references (EN 1995-1-1 clause numbers);
    - utilisation.
  - Braced stretches name their braces.
  - It lists what was not verified.
  - National-annex factors and site snow and wind loads come from a `site(country, altitude,
    zone)` record. The zone data lives in the library with its source.
  - It requires WP-0.1.
- **WP-5.2 (M). Thermal assessment of build-ups** after STN 73 0540-2 / CSN 73 0540-2. A validator
  that, for every build-up, computes:
  - U against the required and the recommended value;
  - the internal surface temperature;
  - the annual condensation balance (Glaser method).

  Material lambda, mu and density come from the library with their sources. The result goes to a
  report and to the build-up callouts of WP-1.7.
- **WP-5.3 (S). Areas and volumes.**
  - Usable floor area per storey and in total, from the WP-1.5 regions.
  - Built-up area and enclosed volume.
  - Rules configurable per country.
- **WP-5.4 (S). Data for the specialists.** An export of what the fire-safety, energy and
  building-services specialists need:
  - rooms with areas and heights;
  - build-ups with their materials and reaction-to-fire classes, as material properties;
  - openings.

  Fire separation distances and the fire-safety design itself are out of scope for now.

## Phase 6. The submission package

- **WP-6.1 (M). A permit-set export in the File menu.** In one step it writes:
  - every sheet as PDF/A plus the combined set;
  - the drawing register;
  - the reports of phase 5;
  - the DWG/DXF set;
  - a ZIP named by the office's numbering scheme.

  Exports refuse stale or failed geometry, as production exports do.
- **WP-6.2 (S). Revisions.**
  - Sheets that changed since the last issued revision get a new revision index and a cloud or
    mark.
  - The revision table fills itself.
  - This uses the named versions proposed in the 2026-11-08 discussion: an automatic version
    before every AI task, a manual "save version" with a note, and comparison of two versions.
- **WP-6.3 (S). Submission checklist.**
  - A configurable list (library data, per country and procedure) of the parts a submission
    needs.
  - It is ticked automatically from the package, so the user sees what is missing before
    sending.
  - The content requirements follow the building act and its implementing decree:
    - SK: Act No. 25/2025 Coll. and its decree;
    - CZ: Act No. 283/2021 Coll. and Decree No. 499/2006 Coll. on construction documentation.

    The implementer confirms the current wording; it changes.

## Phase 7. IFC

- **WP-7.1 (L). IFC4 export (Reference View).**
  - Content:
    - the site, building and storeys (from WP-0.2);
    - walls, slabs, roofs, members, openings and spaces (from WP-1.5);
    - material layer sets from the build-ups;
    - properties.
  - The IFC class of a part comes from its program-library tag, not from code.
  - Done when the tiny-house IFC opens in a free viewer such as BIMvision or the BlenderBIM add-on
    with storeys, spaces and materials, and validates against the IFC4 schema.

## Order and parallel work

1. Phase 0, all of it.
2. In parallel:
   - WP-1.1, WP-1.2, WP-1.4, WP-1.6 and WP-1.8 (visible on paper, small);
   - WP-2.1 and WP-2.2 (the DXF 2013 writer, which the rest of phase 2 needs).
3. WP-1.3, WP-1.5, WP-1.7 and WP-2.3 to WP-2.5. After this the set is usable for a permit in
   practice.
4. WP-1.9, WP-1.10, WP-4.x and WP-6.1. After this a whole submission can be exported.
5. WP-3.x, WP-5.x and WP-2.6.
6. WP-6.2, WP-6.3 and WP-7.1.

**Acceptance of the whole roadmap.** `tiny-house.star` exports a permit set that an authorised
designer in SK and one in CZ review and would submit with only their stamp, signature and the
specialist annexes added. Every finding of that review becomes a test.
