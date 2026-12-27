//! A DXF drawing read as an underlay: every line, arc and curve it draws, by layer, as
//! polylines, without making profiles of them, its texts and its hatches
//! ([`super::hatch`]), each in the color, linetype and lineweight the drawing gives it
//! ([`super::style`]), seen from above: heights,
//! elevations and thicknesses are dropped and counted once. An entity it cannot read is
//! left out and counted in the report. A drawing whose coordinates leave the canonical
//! envelope, such as one in national grid coordinates, is moved near the origin by an
//! offset the report names and the underlay keeps.
//!
//! The drawing is read line by line, never whole: a first pass finds its text encoding, a
//! second checks its sections and keeps its header, tables and blocks, and a third reads its
//! entities one at a time (with the vertices or attributes that follow one) straight into
//! the lines. Memory grows with the lines kept, not with the size of the file.

use super::block::InsertedBlocks;
use super::*;
use crate::underlay::style::LineStyle;
use crate::underlay::{UnderlayLines, UnderlayLinesBuilder};
use std::io::{BufRead, Seek, SeekFrom};
use std::ops::Range;

/// The lines of a DXF drawing and what reading it reported.
#[derive(Clone, Debug, PartialEq)]
pub struct DxfUnderlay {
    pub units: ImportUnitDecision,
    /// The names of the layers of `lines`, in their order.
    pub layers: Vec<String>,
    /// The layers of `layers` the drawing turned off or froze: kept, but shown only when
    /// asked to.
    pub hidden_layers: Vec<String>,
    pub lines: UnderlayLines,
    /// What `lines` were moved by from the drawing's own coordinates
    /// ([`UnderlayLines::move_near_origin`]).
    pub offset_mm: [f64; 2],
    pub diagnostics: Vec<ImportDiagnostic>,
}

/// Reads every drawn entity of `source` into underlay lines, without the limits of a
/// profile import; run it where memory and time are bounded, in the program worker.
pub fn read_dxf_underlay(
    source: &[u8],
    options: DxfImportOptions,
) -> Result<DxfUnderlay, DxfImportError> {
    read_dxf_underlay_from(std::io::Cursor::new(source), options)
}

/// [`read_dxf_underlay`] of a drawing read line by line from `source`, such as a buffered
/// file, which is read three times from its start.
pub fn read_dxf_underlay_from(
    source: impl BufRead + Seek,
    options: DxfImportOptions,
) -> Result<DxfUnderlay, DxfImportError> {
    read_underlay(source, options, false)
}

/// [`read_dxf_underlay`] that also reads a drawing with nothing drawn in it: the one a
/// drawing made in Kečup with no file of its own is written back from (capability review
/// 2026-12-09 run 1444).
pub(super) fn read_dxf_underlay_or_empty(
    source: &[u8],
    options: DxfImportOptions,
) -> Result<DxfUnderlay, DxfImportError> {
    read_underlay(std::io::Cursor::new(source), options, true)
}

fn read_underlay(
    mut source: impl BufRead + Seek,
    options: DxfImportOptions,
    empty_read: bool,
) -> Result<DxfUnderlay, DxfImportError> {
    let _any_coordinate_guard = AnyFiniteCoordinate::new();
    let encoding = text_encoding(&mut source, options)?;
    let mut diagnostics = DiagnosticCounts::new(UNDERLAY_READING);
    diagnostics.code_page_read(&encoding)?;
    let sections = read_sections(
        PairReader::new(&mut source, encoding.code_page)?,
        &mut diagnostics,
    )?;
    let header = sections.header.pairs();
    let (units, _) = parse_header(&header, options, &mut diagnostics)?;
    let styles =
        style::DrawingStyles::read(&sections.tables.pairs(), &header, units, &mut diagnostics)?;
    diagnostics.frozen_layers = hidden_layers(&sections.tables.pairs(), false);
    let mut entity_count = 0;
    let blocks = parse_blocks(
        &sections.blocks.pairs(),
        &sections.inserted,
        units,
        &mut entity_count,
        &mut diagnostics,
    )?;
    if !sections.entities {
        return Err(DxfImportError::MissingEntitiesSection);
    }
    let mut reader = PairReader::new(&mut source, encoding.code_page)?;
    let mut builder = UnderlayLinesBuilder::default();
    let mut layers = BTreeSet::new();
    let mut entity = PairBuffer::default();
    let mut line_types = BTreeMap::new();
    let mut arcs = BTreeMap::new();
    let mut circles = BTreeMap::new();
    let mut bulges = BTreeMap::new();
    let mut dimension_factors = BTreeMap::new();
    let mut read_entity = |entity: &mut PairBuffer, diagnostics: &mut DiagnosticCounts| {
        let mut parsed = ParsedEntities::default();
        parse_entities(
            &entity.pairs(),
            units,
            Some(&blocks),
            &mut entity_count,
            &mut parsed,
            diagnostics,
        )?;
        parsed.report_xrefs(diagnostics)?;
        // The objects read here are numbered after those of the entities before.
        let first = builder.object_count();
        if let [o] = parsed.objects.as_slice()
            && o.kind.name() == "LWPOLYLINE"
            && let [profile] = parsed.explicit_profiles.as_slice()
        {
            if let Some(lt) = profile.style.line_linetype() {
                line_types.insert(object_index(first, 0), lt);
            }
            // Keep the arcs produced by segment_from_bulge before the display tessellation.
            let mut at = 0;
            for segment in &profile.segments {
                if let ProfileSegment::CircularArc { center_mm, .. } = segment
                    && let Some([radius, _, sweep]) = crate::underlay::arc_turn(segment)
                {
                    let last = at + crate::underlay::arc_chords(radius, sweep);
                    bulges
                        .entry(object_index(first, 0))
                        .or_insert_with(Vec::new)
                        .push(crate::underlay::BulgeArc {
                            first: at,
                            last,
                            center: *center_mm,
                            sweep,
                        });
                    at = last;
                } else {
                    at += crate::underlay::straight_points(segment);
                }
            }
        }
        for object in parsed.objects.drain(..) {
            let parent = object.parent.map(|parent| object_index(first, parent));
            let id = object_index(builder.object_count(), 0);
            dimension_factors.extend(object.dimension_factor.map(|factor| (id, factor)));
            builder.add_object(
                object.kind,
                object.handle,
                &object.layer,
                parent,
                object.detail,
            );
        }
        let object = |style: &super::style::EntityStyle| {
            (style.object != super::style::UNCLAIMED).then(|| object_index(first, style.object))
        };
        let by_layer = |builder: &mut UnderlayLinesBuilder, style: &super::style::EntityStyle| {
            if let Some(id) = object(style) {
                builder.set_read_by_layer(id, style.by_layer());
            }
        };
        for (i, arc) in parsed.read_arcs {
            if let Some(id) = parsed.loose.get(i).and_then(|s| object(&s.style))
                && arc.is_valid()
            {
                let crate::underlay::drawn::DrawnShape::Arc {
                    center_mm: [x, y],
                    radius_mm,
                    start_deg,
                    end_deg,
                } = arc
                else {
                    return Err(DxfImportError::AmbiguousGeometry);
                };
                arcs.insert(id, [x, y, radius_mm, start_deg, end_deg]);
            }
        }
        for loose in &parsed.loose {
            if let Some(id) = object(&loose.style)
                && let Some(lt) = loose.style.line_linetype()
            {
                line_types.insert(id, lt);
            }
            by_layer(&mut builder, &loose.style);
            builder.set_object(object(&loose.style));
            builder.set_style(&styles.line_style(&loose.style, &loose.layer, diagnostics)?);
            builder.add_loose(&loose.layer, &loose.segment);
        }
        for (i, circle) in parsed.read_circles {
            if let Some(profile) = parsed.explicit_profiles.get(i)
                && let Some(id) = object(&profile.style)
                && circle.is_valid()
            {
                if let Some(lt) = profile.style.line_linetype() {
                    line_types.insert(id, lt);
                }
                let crate::underlay::drawn::DrawnShape::Circle {
                    center_mm: [x, y],
                    radius_mm,
                } = circle
                else {
                    return Err(DxfImportError::AmbiguousGeometry);
                };
                circles.insert(id, [x, y, radius_mm]);
            }
        }
        for profile in &parsed.explicit_profiles {
            by_layer(&mut builder, &profile.style);
            builder.set_object(object(&profile.style));
            builder.set_style(&styles.line_style(&profile.style, &profile.layer, diagnostics)?);
            builder.add(&profile.layer, &profile.segments);
        }
        for text in parsed.texts.drain(..) {
            builder.set_object(object(&text.style));
            builder.set_style(&styles.line_style(&text.style, &text.layer, diagnostics)?);
            builder.add_text(&text.layer, text.text);
        }
        for fill in &parsed.fills {
            builder.set_object(object(&fill.style));
            // A hatch is painted, and its pattern drawn, continuous: its own dashes
            // are the pattern's.
            let style = styles.line_style(&fill.style, &fill.layer, diagnostics)?;
            builder.set_style(&LineStyle {
                pattern_mm: Vec::new(),
                ..style
            });
            builder.add_fill(&fill.layer, &fill.rings);
            builder.add_pieces(&fill.layer, &fill.pattern);
        }
        layers.append(&mut parsed.layers);
        entity.clear();
        Ok::<_, DxfImportError>(())
    };
    reader.skip_to_section("ENTITIES")?;
    reader.in_drawing = true;
    let mut value = String::new();
    // An entity ends where the next begins, unless it waits for its SEQEND: a POLYLINE
    // always, an INSERT whose own record has group 66 = 1 (as the profile import reads
    // them, every entity up to the SEQEND belongs to it).
    let (mut awaits_seqend, mut in_head) = (false, false);
    loop {
        let code = reader
            .next_pair(&mut value)?
            .ok_or(DxfImportError::MalformedSections)?;
        if code == 0 && value.eq_ignore_ascii_case("ENDSEC") {
            break;
        }
        if code == 0 && awaits_seqend {
            awaits_seqend = !value.eq_ignore_ascii_case("SEQEND");
            in_head = false;
        } else if code == 0 {
            if !entity.is_empty() {
                read_entity(&mut entity, &mut diagnostics)?;
            }
            awaits_seqend = value.eq_ignore_ascii_case("POLYLINE");
            in_head = true;
        } else if code == 66 && in_head && entity.is_head("INSERT") {
            // Waiting too long only joins whole entities into one read; ending too early
            // would cut one.
            awaits_seqend |= value.parse::<i64>() == Ok(1);
        }
        entity.push_flat(code, &value);
    }
    if !entity.is_empty() {
        read_entity(&mut entity, &mut diagnostics)?;
    }
    let flattened = entity.flattened + sections.blocks.flattened;
    if flattened > 0 {
        diagnostics.add(
            ImportDiagnosticSeverity::Info,
            "dxf.height-flattened",
            None,
            u32::try_from(flattened).unwrap_or(u32::MAX),
        )?;
    }
    let (layer_names, mut lines) = builder.finish();
    lines.read_arcs = arcs;
    circles.retain(|&id, _| {
        lines
            .objects()
            .objects
            .get(crate::underlay::objects::index(id))
            .is_some_and(|o| o.kind.name() == "CIRCLE" && o.parent.is_none())
    });
    lines.read_circles = circles;
    lines.read_bulges = bulges;
    let moved = lines.move_near_origin(options.geo_origin_mm());
    lines.set_read_groups(&sections.groups.groups);
    lines.set_pattern_unit_mm(styles.pattern_unit_mm());
    lines.set_layer_styles(|layer| styles.layer_style(layer));
    lines.keep_unused_layer_styles(styles.paste_layer_styles());
    line_types.retain(|&id, _| {
        lines
            .objects()
            .objects
            .get(crate::underlay::objects::index(id))
            .is_some_and(|o| {
                o.kind.name() == "LINE"
                    || lines.read_arc(id).is_some()
                    || lines.read_circle(id).is_some()
                    || (o.kind.name() == "LWPOLYLINE" && o.parent.is_none())
            })
    });
    lines.set_dimension_factors(dimension_factors);
    lines.read_linetypes.set_named_lines(line_types);
    lines.read_linetypes.definitions = styles.simple_linetypes();
    let offset_mm = moved.offset_mm;
    for (code, outside) in [
        ("dxf.lines-outside-envelope", moved.segments_outside),
        ("dxf.texts-outside-envelope", moved.texts_outside),
        ("dxf.fills-outside-envelope", moved.fills_outside),
    ] {
        if outside > 0 {
            diagnostics.add(
                ImportDiagnosticSeverity::Warning,
                code,
                None,
                u32::try_from(outside).unwrap_or(u32::MAX),
            )?;
        }
    }
    if !empty_read
        && lines.segment_count() == 0
        && lines.text_count() == 0
        && lines.fill_count() == 0
    {
        return Err(diagnostics.nothing_left());
    }
    let diagnostics = finish_report(diagnostics, &layers, units, offset_mm)?;
    let hidden = hidden_layers(&sections.tables.pairs(), true);
    let hidden_layers = layer_names
        .iter()
        .filter(|layer| hidden.contains(&layer.to_ascii_uppercase()))
        .cloned()
        .collect();
    Ok(DxfUnderlay {
        units,
        hidden_layers,
        layers: layer_names,
        lines,
        offset_mm,
        diagnostics,
    })
}

/// The underlay's index of the object `local` of an entity whose objects start at `first`.
fn object_index(first: usize, local: u32) -> u32 {
    usize::try_from(local)
        .ok()
        .and_then(|local| u32::try_from(first + local).ok())
        .expect("an underlay count fits the blob's u32")
}

/// Group codes and values, the values in one text so a section or an entity costs a
/// few allocations, not one per value.
#[derive(Default)]
struct PairBuffer {
    text: String,
    pairs: Vec<(i16, Range<usize>)>,
    /// Whether the entity being pushed had a height dropped.
    flattening: bool,
    /// How many entities had a Z, an elevation or a thickness dropped.
    flattened: usize,
}

impl PairBuffer {
    fn push(&mut self, code: i16, value: &str) {
        let start = self.text.len();
        self.text.push_str(value);
        self.pairs.push((code, start..self.text.len()));
    }

    /// [`Self::push`] of an entity seen from above: an underlay is a plan, so a Z
    /// coordinate (groups 30-37), an elevation (38) or a thickness (39) is read as 0,
    /// as a surveyed drawing in national grid coordinates carries one on nearly every
    /// line. An extrusion direction other than Â±Z is still refused by the entity.
    fn push_flat(&mut self, code: i16, value: &str) {
        // The vertices and attributes that follow an entity are part of it.
        let follows = ["VERTEX", "ATTRIB", "SEQEND"]
            .iter()
            .any(|kind| value.eq_ignore_ascii_case(kind));
        if code == 0 && !follows {
            self.flattening = false;
        }
        let height = (30..=39).contains(&code)
            && value
                .trim()
                .parse::<f64>()
                .is_ok_and(|height| height != 0.0);
        if !height {
            return self.push(code, value);
        }
        if !self.flattening {
            self.flattening = true;
            self.flattened += 1;
        }
        self.push(code, "0");
    }

    fn pairs(&self) -> Vec<DxfPair<'_>> {
        self.pairs
            .iter()
            .map(|(code, range)| DxfPair {
                code: *code,
                value: &self.text[range.clone()],
            })
            .collect()
    }

    fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Whether the buffer holds an entity of `kind`.
    fn is_head(&self, kind: &str) -> bool {
        self.pairs.first().is_some_and(|(code, range)| {
            *code == 0 && self.text[range.clone()].eq_ignore_ascii_case(kind)
        })
    }

    fn clear(&mut self) {
        self.text.clear();
        self.pairs.clear();
        self.flattening = false;
    }
}

/// What the sections of a drawing hold that its entities need.
struct Sections {
    header: PairBuffer,
    /// The layers and linetypes their styles name.
    tables: PairBuffer,
    blocks: PairBuffer,
    entities: bool,
    /// The blocks the entities place, the only ones read.
    inserted: InsertedBlocks,
    groups: GroupsSeen,
}

/// The GROUPs of the OBJECTS section, each by its handle with the handles of its members
/// (340 out of a reactor group): those with none are left out, and members past
/// [`limits::DRAWING_ENTITIES`] in all are not kept.
#[derive(Default)]
struct GroupsSeen {
    groups: Vec<(u64, Vec<u64>)>,
    /// The record being read is a GROUP, with the handle and members seen so far.
    current: Option<(Option<u64>, Vec<u64>)>,
    in_reactors: bool,
    members: usize,
}

impl GroupsSeen {
    fn see(&mut self, code: i16, value: &str) {
        if code == 0 {
            self.end();
            self.current = value
                .eq_ignore_ascii_case("GROUP")
                .then(|| (None, Vec::new()));
            self.in_reactors = false;
            return;
        }
        let Some((handle, members)) = self.current.as_mut() else {
            return;
        };
        if code == 102 {
            self.in_reactors = value.starts_with('{');
            return;
        }
        let hex = || u64::from_str_radix(value.trim(), 16).ok();
        match code {
            5 if !self.in_reactors && handle.is_none() => *handle = hex(),
            340 if !self.in_reactors && self.members < limits::DRAWING_ENTITIES => {
                if let Some(member) = hex() {
                    members.push(member);
                    self.members += 1;
                }
            }
            _ => {}
        }
    }

    fn end(&mut self) {
        if let Some((Some(handle), members)) = self.current.take()
            && !members.is_empty()
        {
            self.groups.push((handle, members));
        }
    }
}

/// Checks the SECTION/ENDSEC/EOF structure as a profile import does, keeping the header,
/// the tables and the blocks.
fn read_sections(
    mut reader: PairReader<'_, impl BufRead>,
    diagnostics: &mut DiagnosticCounts,
) -> Result<Sections, DxfImportError> {
    let mut sections = Sections {
        header: PairBuffer::default(),
        tables: PairBuffer::default(),
        blocks: PairBuffer::default(),
        entities: false,
        inserted: InsertedBlocks::default(),
        groups: GroupsSeen::default(),
    };
    let mut names = BTreeSet::new();
    let mut value = String::new();
    loop {
        let code = reader
            .next_pair(&mut value)?
            .ok_or(DxfImportError::MalformedSections)?;
        if code == 0 && value.eq_ignore_ascii_case("EOF") {
            break;
        }
        if code != 0
            || !value.eq_ignore_ascii_case("SECTION")
            || reader.next_pair(&mut value)? != Some(2)
        {
            return Err(DxfImportError::MalformedSections);
        }
        let name = value.to_ascii_uppercase();
        reader.in_drawing = name != "HEADER";
        let mut kept = match name.as_str() {
            "HEADER" => Some(&mut sections.header),
            "TABLES" => Some(&mut sections.tables),
            "BLOCKS" => Some(&mut sections.blocks),
            _ => None,
        };
        loop {
            let code = reader
                .next_pair(&mut value)?
                .ok_or(DxfImportError::MalformedSections)?;
            if code == 0 && value.eq_ignore_ascii_case("ENDSEC") {
                break;
            }
            match kept.as_mut() {
                Some(blocks) if name == "BLOCKS" => blocks.push_flat(code, &value),
                Some(kept) => kept.push(code, &value),
                None if name == "ENTITIES" => sections.inserted.see(code, &value),
                None if name == "OBJECTS" => sections.groups.see(code, &value),
                None => {}
            }
        }
        sections.groups.end();
        if !names.insert(name.clone()) {
            return Err(DxfImportError::DuplicateSection);
        }
        match name.as_str() {
            "ENTITIES" => sections.entities = true,
            "HEADER" | "TABLES" | "BLOCKS" => {}
            _ => diagnostics.add(
                ImportDiagnosticSeverity::Warning,
                "dxf.section-ignored",
                Some(name),
                1,
            )?,
        }
    }
    let mut line = Vec::new();
    while read_line(reader.source, &mut line)? {
        if !line.iter().copied().all(super::is_trailing) {
            return Err(DxfImportError::MalformedSections);
        }
    }
    Ok(sections)
}

/// The encoding of `source`'s text, as the profile import decides it for the whole file
/// ([`TextSeen::decide`]) in the code page `options` name.
pub(super) fn text_encoding(
    source: &mut (impl BufRead + Seek),
    options: DxfImportOptions,
) -> Result<TextEncoding, DxfImportError> {
    source.seek(SeekFrom::Start(0)).map_err(read_error)?;
    let mut line = Vec::new();
    let mut seen = TextSeen::default();
    while read_line(source, &mut line)? {
        seen.see(&line);
    }
    seen.decide(options)
}

/// Reads group-code/value pairs line by line in the drawing's text encoding.
struct PairReader<'a, R> {
    source: &'a mut R,
    encoding: Option<CodePage>,
    line: Vec<u8>,
    /// Past the header: in the blocks or entities, whose texts keep their spaces.
    in_drawing: bool,
}

impl<'a, R: BufRead + Seek> PairReader<'a, R> {
    fn new(source: &'a mut R, encoding: Option<CodePage>) -> Result<Self, DxfImportError> {
        source.seek(SeekFrom::Start(0)).map_err(read_error)?;
        if source
            .fill_buf()
            .map_err(read_error)?
            .starts_with(super::BYTE_ORDER_MARK)
        {
            source.consume(super::BYTE_ORDER_MARK.len());
        }
        Ok(Self {
            source,
            encoding,
            line: Vec::new(),
            in_drawing: false,
        })
    }
}

impl<R: BufRead> PairReader<'_, R> {
    /// The next pair's code, its value in `value`; `None` at the end of the drawing.
    /// Comments (group 999) are passed over. A value is trimmed, but out of the header
    /// the text of a text (groups 1 and 3) is not: its spaces are part of it, and an MTEXT
    /// is cut into pieces wherever 250 characters end, at a space too.
    fn next_pair(&mut self, value: &mut String) -> Result<Option<i16>, DxfImportError> {
        loop {
            if !self.next_line(value)? {
                return Ok(None);
            }
            let code = parse_integer::<i16>(value.trim())?;
            if !self.next_line(value)? {
                return Err(DxfImportError::MalformedPairs);
            }
            let trimmed = value.trim();
            if trimmed.len() != value.len() && !(self.in_drawing && matches!(code, 1 | 3)) {
                *value = trimmed.to_owned();
            }
            if code != 999 {
                return Ok(Some(code));
            }
        }
    }

    fn next_line(&mut self, text: &mut String) -> Result<bool, DxfImportError> {
        if !read_line(self.source, &mut self.line)? {
            return Ok(false);
        }
        text.clear();
        text.push_str(
            &self
                .encoding
                .unwrap_or(CodePage::Standard(encoding_rs::UTF_8))
                .decode(&self.line)
                .ok_or(DxfImportError::NonAscii)?,
        );
        if too_long(text) {
            return Err(DxfImportError::LineTooLong);
        }
        Ok(true)
    }

    /// Reads on past the start of the section `name`, in a drawing whose sections were
    /// checked.
    fn skip_to_section(&mut self, name: &str) -> Result<(), DxfImportError> {
        let mut value = String::new();
        while let Some(code) = self.next_pair(&mut value)? {
            if code == 0 && value.eq_ignore_ascii_case("SECTION") {
                self.next_pair(&mut value)?;
                if value.eq_ignore_ascii_case(name) {
                    return Ok(());
                }
                loop {
                    match self.next_pair(&mut value)? {
                        Some(0) if value.eq_ignore_ascii_case("ENDSEC") => break,
                        Some(_) => {}
                        None => return Err(DxfImportError::MalformedSections),
                    }
                }
            }
        }
        Err(DxfImportError::MissingEntitiesSection)
    }
}

/// Reads the next line of `source` into `line` without its line break, as `str::lines`
/// splits; `false` at the end. A line longer than any a DXF may hold is refused before it
/// is read on, whatever its text encoding (decoding never shortens it).
fn read_line(source: &mut impl BufRead, line: &mut Vec<u8>) -> Result<bool, DxfImportError> {
    line.clear();
    loop {
        let available = source.fill_buf().map_err(read_error)?;
        if available.is_empty() {
            return Ok(!line.is_empty());
        }
        let (take, ended) = match available.iter().position(|byte| *byte == b'\n') {
            Some(at) => (at + 1, true),
            None => (available.len(), false),
        };
        // The line break, `\r\n`, is not part of the line.
        if line.len() + take > MAX_DXF_LINE_BYTES + 2 {
            return Err(DxfImportError::LineTooLong);
        }
        line.extend_from_slice(&available[..take]);
        source.consume(take);
        if ended {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(true);
        }
    }
}

fn read_error(error: std::io::Error) -> DxfImportError {
    DxfImportError::Read(error.into())
}
