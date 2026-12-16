//! The title block in the lower right corner of a drawing sheet and the ISO A
//! sheet formats with their frame.

pub use ketchup_model::drawing::SheetLanguage;
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod logo;
mod template;
pub use logo::{LogoError, MAX_LOGO_BYTES, MAX_LOGO_SIDE};
pub use template::{
    CellField, FreeField, LOGO_FIELD, StampFrame, TITLE_BLOCK_SCHEMA_V1, TemplateCell, TemplateRow,
    TitleBlockTemplate, TitleTemplateError,
};

/// A field of the title block. `Scale`, `Format` and `Sheet` come from the sheet itself.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleField {
    /// Who made the drawings: office or company.
    Office,
    /// The responsible (authorised) designer.
    Designer,
    /// Who drew it.
    Author,
    CheckedBy,
    Client,
    Project,
    Location,
    /// What the sheet shows.
    Drawing,
    /// Project stage, e.g. a building permit design.
    Stage,
    Date,
    DrawingNumber,
    JobNumber,
    Scale,
    Format,
    /// The sheet's number in its set, "n / N".
    Sheet,
}

impl TitleField {
    pub const ALL: [Self; 15] = [
        Self::Office,
        Self::Designer,
        Self::Author,
        Self::CheckedBy,
        Self::Client,
        Self::Project,
        Self::Location,
        Self::Drawing,
        Self::Stage,
        Self::Date,
        Self::DrawingNumber,
        Self::JobNumber,
        Self::Scale,
        Self::Format,
        Self::Sheet,
    ];

    /// The fields a user fills in, in the order a form lists them.
    pub const EDITABLE: [Self; 12] = [
        Self::Project,
        Self::Location,
        Self::Client,
        Self::Drawing,
        Self::DrawingNumber,
        Self::Stage,
        Self::Date,
        Self::JobNumber,
        Self::Office,
        Self::Designer,
        Self::Author,
        Self::CheckedBy,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Office => "office",
            Self::Designer => "designer",
            Self::Author => "author",
            Self::CheckedBy => "checked_by",
            Self::Client => "client",
            Self::Project => "project",
            Self::Location => "location",
            Self::Drawing => "drawing",
            Self::Stage => "stage",
            Self::Date => "date",
            Self::DrawingNumber => "drawing_number",
            Self::JobNumber => "job_number",
            Self::Scale => "scale",
            Self::Format => "format",
            Self::Sheet => "sheet",
        }
    }
}

/// Field values by field; a missing field leaves its cell empty.
pub type TitleBlock = BTreeMap<TitleField, String>;

/// What a document keeps for its drawing sheets: the format (automatic when
/// absent), the title block, the height of the plan cut and the scale the
/// automatic format is chosen for.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SheetSettings {
    #[serde(default)]
    pub format: Option<SheetFormat>,
    #[serde(default)]
    pub title_block: TitleBlock,
    /// Height of the plan cut above the floor, whole millimetres;
    /// [`DEFAULT_PLAN_CUT_ABOVE_FLOOR_MM`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_cut_above_floor_mm: Option<u32>,
    /// The coarsest scale 1:N the automatic format may use;
    /// [`DEFAULT_COARSEST_SCALE`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coarsest_scale: Option<u32>,
    /// The language the sheets are titled in; the window's when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<SheetLanguage>,
    /// The height of ±0,000 in whole millimetres; the ground floor when
    /// absent (review 2026-11-04 MF-141).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_level_mm: Option<i32>,
    /// The storeys, as the designer gives them (review 2026-11-08 MF-241):
    /// when any is given, the plans, ±0,000 and the level marks are read from
    /// them, not from the faces of the model, which a layered floor or a
    /// ceiling lining under the floor structure misleads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub storeys: Vec<StoreyLevels>,
    /// The altitude of ±0,000 in whole millimetres above sea level (Bpv in
    /// Czechia and Slovakia), written beside its level mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_altitude_mm: Option<i32>,
    /// The direction of north in the plan, in tenths of a degree
    /// counter-clockwise from the model's +y (review 2026-11-08 §5.2): the
    /// plans draw a north arrow and the elevations are named by the side of
    /// the world they show; none when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north_tenths_deg: Option<i32>,
    /// The revisions of the set, oldest first (review 2026-11-08 §5.3):
    /// every sheet lists them beside its title block.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<crate::revision_table::SheetRevision>,
    /// The values of the title block template's free fields (permit roadmap
    /// WP-1.8), such as the parcel number, by the field's key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub free_fields: BTreeMap<String, String>,
    /// The office's own title block template (`ketchup.title-block.v1` JSON,
    /// its logo inside), drawn on every sheet in place of the library's for
    /// the sheet language; the library's when absent (permit roadmap WP-1.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_template: Option<String>,
    /// The named rooms (permit roadmap WP-1.5): each plan measures and labels
    /// those of its storey.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<crate::project_drawings::Room>,
    /// Where the user placed views on their sheets (permit roadmap WP-1.9), kept so
    /// that every export lays them out alike.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_places: Vec<crate::project_drawings::ViewPlace>,
    /// The scales the user gives plans, sections and elevations of their own (permit
    /// roadmap WP-1.9), kept so that every export draws them alike.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_scales: Vec<crate::project_drawings::ViewScale>,
    /// Whether the set ends with its drawing register (permit roadmap
    /// WP-1.9), as ticked in the drawings window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drawing_register: bool,
}

impl SheetSettings {
    /// Whether a released Kečup would read these settings with fields
    /// missing and drop them at its next Save: Kečup 0.2.0 to 0.3.1 know only
    /// the format, the title block, the plan cut and the coarsest scale, 0.3.2
    /// no storeys, altitude, north or revisions either (review 2026-11-10
    /// REL-404), and none a template's free fields, rooms, view places, view scales or drawing register. A document keeping them is written so that every release
    /// refuses it as newer. A new field must be added here.
    #[must_use]
    pub fn lost_by_released_readers(&self) -> bool {
        let Self {
            format: _,
            title_block: _,
            plan_cut_above_floor_mm: _,
            coarsest_scale: _,
            language,
            zero_level_mm,
            storeys,
            zero_altitude_mm,
            north_tenths_deg,
            revisions,
            free_fields,
            title_template,
            rooms,
            view_places,
            view_scales,
            drawing_register,
        } = self;
        language.is_some()
            || zero_level_mm.is_some()
            || !storeys.is_empty()
            || zero_altitude_mm.is_some()
            || north_tenths_deg.is_some()
            || !revisions.is_empty()
            || !free_fields.is_empty()
            || title_template.is_some()
            || !rooms.is_empty()
            || !view_places.is_empty()
            || !view_scales.is_empty()
            || *drawing_register
    }

    /// The title block template of the sheets: the kept one, else the
    /// library's for `language`.
    ///
    /// # Errors
    /// The kept template no longer reads, or the library's does not.
    pub fn title_template(
        &self,
        language: SheetLanguage,
    ) -> Result<TitleBlockTemplate, TitleTemplateError> {
        self.title_template.as_deref().map_or_else(
            || TitleBlockTemplate::standard(language),
            TitleBlockTemplate::from_json,
        )
    }

    /// [`Self::north_tenths_deg`] in degrees.
    #[must_use]
    pub fn north_deg(&self) -> Option<f64> {
        self.north_tenths_deg.map(|tenths| f64::from(tenths) / 10.0)
    }
}

/// One storey of the table of storeys, whole millimetres of the model: the
/// top of its finished floor, which its plan is cut above, and the top of the
/// structure the floor lies on.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct StoreyLevels {
    pub finished_floor_mm: i32,
    pub structural_mm: i32,
}

/// The usual plan cut: at window-sill height, 1.2 m above the floor.
pub const DEFAULT_PLAN_CUT_ABOVE_FLOOR_MM: u32 = 1200;
/// Building drawings are read at 1:50.
pub const DEFAULT_COARSEST_SCALE: u32 = 50;

impl SheetSettings {
    #[must_use]
    pub fn plan_cut_above_floor_mm(&self) -> f64 {
        f64::from(
            self.plan_cut_above_floor_mm
                .unwrap_or(DEFAULT_PLAN_CUT_ABOVE_FLOOR_MM),
        )
    }

    #[must_use]
    pub fn coarsest_scale(&self) -> u32 {
        self.coarsest_scale.unwrap_or(DEFAULT_COARSEST_SCALE)
    }
}

/// ISO 216 A sheets, used in landscape.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum SheetFormat {
    A3,
    A2,
    A1,
    A0,
}

impl SheetFormat {
    pub const ALL: [Self; 4] = [Self::A3, Self::A2, Self::A1, Self::A0];

    /// Width and height in landscape.
    #[must_use]
    pub const fn size_mm(self) -> [f64; 2] {
        match self {
            Self::A3 => [420.0, 297.0],
            Self::A2 => [594.0, 420.0],
            Self::A1 => [841.0, 594.0],
            Self::A0 => [1189.0, 841.0],
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::A3 => "A3",
            Self::A2 => "A2",
            Self::A1 => "A1",
            Self::A0 => "A0",
        }
    }
}

/// The frame margins (ISO 5457): a 20 mm filing margin on the left, 10 mm elsewhere.
pub const FRAME_LEFT_MM: f64 = 20.0;
pub const FRAME_MM: f64 = 10.0;
/// The title block with its stamp frame: at most as wide as the 190 mm front leaf of a
/// sheet folded to A4 leaves inside the frame (DIN 824), and the band views keep clear of.
pub const TITLE_BLOCK_MM: [f64; 2] = [180.0, 49.0];

/// The drawing area inside the frame: min and max corner.
#[must_use]
pub fn drawing_area(format: SheetFormat) -> [[f64; 2]; 2] {
    let [width, height] = format.size_mm();
    [
        [FRAME_LEFT_MM, FRAME_MM],
        [width - FRAME_MM, height - FRAME_MM],
    ]
}

const LABEL_MM: f64 = 1.6;
/// The smallest value height, and the step it shrinks by, in tenths of a millimetre.
const SMALLEST_VALUE_TENTHS: u32 = 16;
/// Baseline to baseline of a wrapped value, per millimetre of its height.
const LINE_PITCH: f64 = 1.5;
/// What a cell keeps free of value lines: the label above them and a margin below.
const VALUE_MARGINS_MM: f64 = 3.8;

/// A title block value that does not fit its cell even in lines of the
/// smallest height: the export would lose part of it, so it is refused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TitleValueDoesNotFit {
    /// The field's key: a [`TitleField::key`] or a template's free field.
    pub field: String,
    /// The lines of the smallest height the cell holds.
    pub lines: usize,
    /// The characters of the value those lines hold.
    pub characters: usize,
    /// The characters of the whole value.
    pub length: usize,
}

impl std::fmt::Display for TitleValueDoesNotFit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the title block value {} does not fit its cell: {} lines of {LABEL_MM} mm hold {} of its {} characters",
            self.field, self.lines, self.characters, self.length
        )
    }
}

impl std::error::Error for TitleValueDoesNotFit {}

/// How many lines of `height` a cell `cell_height` high holds below its label.
fn lines_in_cell(cell_height: f64, height: f64) -> usize {
    let room = cell_height - VALUE_MARGINS_MM;
    let mut lines = 0;
    let mut block = height;
    while block <= room {
        lines += 1;
        block += LINE_PITCH * height;
    }
    lines
}

/// `text` broken at spaces into lines no wider than `room`; a word wider than
/// `room` on its own is broken between its characters.
pub(crate) fn wrap(font: &SheetFont, text: &str, height: f64, room: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let joined = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if font.width_mm(&joined, height) <= room {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for character in word.chars() {
            line.push(character);
            if line.chars().count() > 1 && font.width_mm(&line, height) > room {
                line.pop();
                lines.push(std::mem::replace(&mut line, character.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The value heights tried, largest first: tenths of a millimetre from 10 mm
/// down to the smallest.
const LARGEST_VALUE_TENTHS: u32 = 100;

/// The lines of `value` and their height in a cell `width` × `cell_height`:
/// the largest height from `wanted_mm` down, in steps of a tenth of a
/// millimetre, at which the whole value fits, on one line when it can.
fn fit_value(
    font: &SheetFont,
    field: &str,
    value: &str,
    wanted_mm: f64,
    [width, cell_height]: [f64; 2],
) -> Result<(Vec<String>, f64), TitleValueDoesNotFit> {
    let room = width - 3.0;
    let heights = (SMALLEST_VALUE_TENTHS..=LARGEST_VALUE_TENTHS)
        .rev()
        .map(|tenths| f64::from(tenths) / 10.0)
        // not a tolerance: a height written in JSON reads back to the same double.
        .filter(|height| *height <= wanted_mm + 1e-9);
    for height in heights {
        let capacity = lines_in_cell(cell_height, height);
        if capacity == 0 {
            continue;
        }
        if font.width_mm(value, height) <= room {
            return Ok((vec![value.to_owned()], height));
        }
        let lines = wrap(font, value, height, room);
        if lines.len() <= capacity {
            return Ok((lines, height));
        }
    }
    let smallest = f64::from(SMALLEST_VALUE_TENTHS) / 10.0;
    let lines = lines_in_cell(cell_height, smallest);
    Err(TitleValueDoesNotFit {
        field: field.to_owned(),
        lines,
        characters: wrap(font, value, smallest, room)
            .iter()
            .take(lines)
            .map(|line| line.chars().count())
            .sum(),
        length: value.chars().count(),
    })
}

/// What the title block writes: the captions of the standard fields in the
/// sheet language, their values and the values of the template's free fields.
#[derive(Clone, Copy, Debug)]
pub struct TitleBlockText<'a> {
    pub labels: &'a BTreeMap<TitleField, String>,
    pub values: &'a TitleBlock,
    pub free_values: &'a BTreeMap<String, String>,
}

/// Draws the sheet frame and the title block laid out by `template`, the
/// template's stamp frame left of it.
///
/// # Errors
/// [`TitleValueDoesNotFit`] when a value does not fit its cell even in lines
/// of the smallest height; it is never cut short.
pub fn draw_frame_and_title_block(
    page: &mut Page,
    format: SheetFormat,
    template: &TitleBlockTemplate,
    text: TitleBlockText<'_>,
) -> Result<(), TitleValueDoesNotFit> {
    let font = SheetFont::standard();
    let [[left, top], [right, bottom]] = drawing_area(format);
    page.rect([left, top], [right, bottom], Stroke::solid(0.7));
    let origin = [right - template.width_mm(), bottom - template.height_mm()];
    page.rect(origin, [right, bottom], Stroke::solid(0.5));
    if let Some(stamp) = &template.stamp {
        // Left empty for the stamp, as high as the block.
        let corner = [origin[0] - stamp.width_mm, origin[1]];
        page.rect(corner, [origin[0], bottom], Stroke::solid(0.5));
        // The caption in lines inside the frame, which the stamp may not be.
        let lines = wrap(font, &stamp.label, LABEL_MM, stamp.width_mm - 2.4);
        let mut baseline = corner[1] + 2.4;
        for line in &lines {
            page.text([corner[0] + 1.2, baseline], line, LABEL_MM, Anchor::Start);
            baseline += LABEL_MM * 1.4;
        }
    }
    let mut y = origin[1];
    for row in &template.rows {
        let height = row.height_mm;
        let mut x = origin[0];
        for cell in &row.cells {
            let width = cell.width_mm;
            page.rect([x, y], [x + width, y + height], Stroke::solid(0.25));
            if cell.field == CellField::Logo {
                if let Some(logo) = &template.logo {
                    page.marks.push(logo_in_cell(logo, [x, y], [width, height]));
                }
                x += width;
                continue;
            }
            let (label, value) = match &cell.field {
                CellField::Standard(field) => (
                    cell.label.as_ref().or_else(|| text.labels.get(field)),
                    text.values.get(field),
                ),
                CellField::Free(key) => (
                    cell.label.as_ref().or_else(|| {
                        template
                            .free_fields
                            .iter()
                            .find(|free| &free.key == key)
                            .map(|free| &free.label)
                    }),
                    text.free_values.get(key),
                ),
                CellField::Logo => (None, None),
            };
            if let Some(label) = label {
                page.text([x + 1.2, y + 2.4], label, LABEL_MM, Anchor::Start);
            }
            if let Some(value) = value
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
            {
                let (lines, size) =
                    fit_value(font, cell.field.key(), value, cell.text_mm, [width, height])?;
                // The block of lines sits in the middle of the cell below its label.
                let pitch = LINE_PITCH * size;
                let block = size + lines.iter().skip(1).map(|_| pitch).sum::<f64>();
                let last = y + height - (height - 2.4 - block) / 2.0 - 0.6;
                let mut baseline = last - (block - size);
                for line in lines {
                    page.marks.push(Mark::Text {
                        at: [x + 1.5, baseline],
                        text: line,
                        height_mm: size,
                        anchor: Anchor::Start,
                        angle_deg: 0.0,
                        bold: cell.bold,
                    });
                    baseline += pitch;
                }
            }
            x += width;
        }
        y += height;
    }
    Ok(())
}

/// The space kept between a logo and the lines of its cell.
const LOGO_MARGIN_MM: f64 = 1.0;

/// `logo` as large as fits the cell at `corner` of `size` inside its margin,
/// in the middle of it, its proportions kept.
fn logo_in_cell(
    logo: &std::sync::Arc<ketchup_model::sheet_pdf::SheetImage>,
    corner: [f64; 2],
    [width, height]: [f64; 2],
) -> Mark {
    let room = [width, height].map(|side| (side - 2.0 * LOGO_MARGIN_MM).max(0.0));
    let pixels = [logo.width_px, logo.height_px].map(|side| f64::from(side.max(1)));
    let scale = (room[0] / pixels[0]).min(room[1] / pixels[1]);
    let size = pixels.map(|side| side * scale);
    let left = corner[0] + (width - size[0]) / 2.0;
    let top = corner[1] + (height - size[1]) / 2.0;
    Mark::Image {
        image: std::sync::Arc::clone(logo),
        corners: [[left, top], [left + size[0], top], [left, top + size[1]]],
        clip: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slovak() -> TitleBlockTemplate {
        TitleBlockTemplate::standard(SheetLanguage::Slovak).expect("the library template")
    }

    fn draw(
        page: &mut Page,
        values: &TitleBlock,
        free_values: &BTreeMap<String, String>,
    ) -> Result<(), TitleValueDoesNotFit> {
        let labels = BTreeMap::new();
        let text = TitleBlockText {
            labels: &labels,
            values,
            free_values,
        };
        draw_frame_and_title_block(page, SheetFormat::A3, &slovak(), text)
    }

    fn a3() -> Page {
        Page {
            size_mm: SheetFormat::A3.size_mm(),
            marks: Vec::new(),
        }
    }

    /// The parcel number goes into its cell under the template's caption, and
    /// the frame for the stamp stays empty but for its caption.
    #[test]
    fn a_free_field_is_written_in_its_cell_and_the_stamp_frame_is_left_empty() {
        let mut page = a3();
        let free = BTreeMap::from([("parcel".to_owned(), "1234/5".to_owned())]);
        draw(&mut page, &TitleBlock::new(), &free).unwrap();
        let [_, [right, bottom]] = drawing_area(SheetFormat::A3);
        // The block, right of its 45 mm stamp frame.
        let left = right - TITLE_BLOCK_MM[0] + 45.0;
        // The parcel cell: the fourth row (under 7 + 7 + 8 mm), 30 mm wide.
        let top = bottom - TITLE_BLOCK_MM[1] + 22.0;
        let inside =
            |[x, y]: [f64; 2], [x0, y0, x1, y1]: [f64; 4]| x >= x0 && x <= x1 && y >= y0 && y <= y1;
        let texts = value_lines(&page);
        let at = |wanted: &str| {
            texts
                .iter()
                .find(|(text, _, _)| text == wanted)
                .map(|(_, at, _)| *at)
                .unwrap_or_else(|| panic!("{wanted:?} is written: {texts:?}"))
        };
        let cell = [left, top, left + 30.0, top + 7.0];
        assert!(inside(at("Parcela č."), cell));
        assert!(inside(at("1234/5"), cell));
        let stamp = [left - 45.0, bottom - TITLE_BLOCK_MM[1], left, bottom];
        let in_stamp = texts
            .iter()
            .filter(|(_, at, _)| inside(*at, stamp))
            .map(|(text, _, _)| text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(in_stamp, ["Pečiatka a podpis autorizovanej osoby"]);
    }

    /// A stamp caption longer than its frame is wide goes on in lines inside it,
    /// not over the title block.
    #[test]
    fn a_long_stamp_caption_wraps_inside_its_frame() {
        let mut page = a3();
        let template = TitleBlockTemplate::standard(SheetLanguage::English).unwrap();
        let labels = BTreeMap::new();
        let text = TitleBlockText {
            labels: &labels,
            values: &TitleBlock::new(),
            free_values: &BTreeMap::new(),
        };
        draw_frame_and_title_block(&mut page, SheetFormat::A3, &template, text).unwrap();
        let font = SheetFont::standard();
        let [_, [right, bottom]] = drawing_area(SheetFormat::A3);
        let [frame_left, frame_right] = [right - TITLE_BLOCK_MM[0], right - template.width_mm()];
        let caption = value_lines(&page)
            .into_iter()
            .filter(|(_, at, _)| at[0] < frame_right && at[1] > bottom - TITLE_BLOCK_MM[1])
            .collect::<Vec<_>>();
        assert!(caption.len() > 1, "{caption:?}");
        let joined = caption
            .iter()
            .map(|(text, _, _)| text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(joined.join(" "), template.stamp.unwrap().label);
        for (line, at, height) in &caption {
            assert!(at[0] > frame_left && at[0] + font.width_mm(line, *height) < frame_right);
        }
    }

    /// The logo fills its cell inside a margin, in the middle, its proportions
    /// kept: a 4 × 1 logo in a 30 × 14 mm cell is 28 × 7 mm.
    #[test]
    fn the_logo_is_drawn_in_its_cell_with_its_proportions() {
        let template = TitleBlockTemplate::from_json(&format!(
            r#"{{"schema": "ketchup.title-block.v1", "logo": "{}",
                "rows": [{{"height_mm": 14, "cells": [{{"field": "logo", "width_mm": 30}},
                    {{"field": "project", "width_mm": 150}}]}}]}}"#,
            logo::png_logo(4, 1, [0, 0, 255, 255])
        ))
        .unwrap();
        let mut page = a3();
        let labels = BTreeMap::new();
        let text = TitleBlockText {
            labels: &labels,
            values: &TitleBlock::new(),
            free_values: &BTreeMap::new(),
        };
        draw_frame_and_title_block(&mut page, SheetFormat::A3, &template, text).unwrap();
        let [_, [right, bottom]] = drawing_area(SheetFormat::A3);
        let cell = [right - 180.0, bottom - 14.0];
        let images = page
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Image { corners, clip, .. } => Some((*corners, *clip)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(corners, clip)] = images.as_slice() else {
            panic!("one logo: {images:?}");
        };
        assert!(clip.is_none());
        let expected = [
            [cell[0] + 1.0, cell[1] + 3.5],
            [cell[0] + 29.0, cell[1] + 3.5],
            [cell[0] + 1.0, cell[1] + 10.5],
        ];
        for (corner, wanted) in corners.iter().zip(expected) {
            assert!(
                (corner[0] - wanted[0]).abs() < 1e-9 && (corner[1] - wanted[1]).abs() < 1e-9,
                "{corners:?}"
            );
        }
    }

    /// The value lines written into the title block: text, baseline and height.
    fn value_lines(page: &Page) -> Vec<(String, [f64; 2], f64)> {
        page.marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Text {
                    text,
                    at,
                    height_mm,
                    ..
                } => Some((text.clone(), *at, *height_mm)),
                _ => None,
            })
            .collect()
    }

    /// The Project cell of an A3 sheet: its left, top, right and bottom edge.
    fn project_cell() -> [f64; 4] {
        let [_, [right, bottom]] = drawing_area(SheetFormat::A3);
        let left = right - TITLE_BLOCK_MM[0] + 45.0;
        let top = bottom - TITLE_BLOCK_MM[1] + 14.0;
        [left, top, left + 70.0, top + 8.0]
    }

    #[test]
    fn a_long_value_shrinks_to_fit_its_cell() {
        let mut page = a3();
        // Two lines of 1.6 mm hold it; one line of 1.6 mm does not.
        let long = "Rodinný dom s podkrovím a garážou, prístavba a nadstavba ".repeat(2);
        let values = TitleBlock::from([(TitleField::Project, long.clone())]);
        draw(&mut page, &values, &BTreeMap::new()).expect("the project fits in lines");
        let font = SheetFont::standard();
        let [left, top, right, bottom] = project_cell();
        assert!(
            font.width_mm(long.trim(), LABEL_MM) > right - left,
            "on one line even the smallest height overflows the cell"
        );
        let lines = value_lines(&page)
            .into_iter()
            .filter(|(text, _, _)| long.contains(text.as_str()))
            .collect::<Vec<_>>();
        assert!(lines.len() > 1, "the project is wrapped: {lines:?}");
        for (text, [x, baseline], height) in &lines {
            assert!(*height >= LABEL_MM, "{text:?} is {height} mm high");
            assert!(
                *x >= left && x + font.width_mm(text, *height) <= right,
                "{text:?}"
            );
            assert!(
                baseline - height >= top + 2.4 && *baseline <= bottom,
                "{text:?}"
            );
        }
        let written: Vec<&str> = lines
            .iter()
            .flat_map(|(text, _, _)| text.split_whitespace())
            .collect();
        assert_eq!(written, long.split_whitespace().collect::<Vec<_>>());
    }

    #[test]
    fn a_value_too_long_even_for_the_smallest_lines_is_refused_not_cut_short() {
        let mut page = a3();
        let long = "Rodinný dom s podkrovím a garážou, prístavba a nadstavba ".repeat(8);
        let values = TitleBlock::from([(TitleField::Project, long.clone())]);
        let refused = draw(&mut page, &values, &BTreeMap::new())
            .expect_err("the project cannot be written whole");
        assert_eq!(refused.field, "project");
        assert_eq!(refused.lines, 2, "an 8 mm row holds two lines of 1.6 mm");
        assert_eq!(refused.length, long.trim().chars().count());
        assert!(refused.characters > 0 && refused.characters < refused.length);
        assert!(refused.to_string().contains("project"), "{refused}");
    }
}
