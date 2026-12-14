//! Windows and doors on the drawing set: each plan marks the openings of its
//! storey where they stand, and a schedule sheet lists every mark with the
//! designation it is bought by and how many openings carry it, as the
//! hardware list counts them.

use super::table::{RULE_MM, draw_table, table_size};
use super::{DrawingSolid, Point};
use crate::title_block::{SheetFormat, TITLE_BLOCK_MM, drawing_area};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use serde::Serialize;

const MARK_TEXT_MM: f64 = 3.5;
const MARK_PAD_MM: f64 = 1.0;
const SIZE_TEXT_MM: f64 = 2.5;
/// The line pitch of the size lines, in their text heights.
const SIZE_LEADING: f64 = 1.3;

/// One window or door: the mark the plans and the schedule show it by, the
/// designation it is bought by and the names of the solids it is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingOpening {
    pub mark: String,
    pub designation: String,
    pub parts: Vec<String>,
}

/// The openings and how their schedule sheet is titled.
#[derive(Clone, Debug, Default)]
pub struct OpeningSchedule {
    pub openings: Vec<DrawingOpening>,
    /// What the sheet shows, in its title block.
    pub title: String,
    /// Captions of the mark, designation and count columns.
    pub columns: [String; 3],
    /// What a plan writes before an opening's sill height ("parapet").
    pub sill: String,
}

/// One row of the schedule: the openings of one mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScheduleRow {
    pub mark: String,
    pub designation: String,
    pub count: usize,
}

impl ScheduleRow {
    fn cells(&self) -> [String; 3] {
        [
            self.mark.clone(),
            self.designation.clone(),
            self.count.to_string(),
        ]
    }
}

impl OpeningSchedule {
    /// One row per mark and designation, in the order they first come.
    #[must_use]
    pub fn rows(&self) -> Vec<ScheduleRow> {
        let mut rows: Vec<ScheduleRow> = Vec::new();
        for opening in &self.openings {
            match rows
                .iter_mut()
                .find(|row| row.mark == opening.mark && row.designation == opening.designation)
            {
                Some(row) => row.count += 1,
                None => rows.push(ScheduleRow {
                    mark: opening.mark.clone(),
                    designation: opening.designation.clone(),
                    count: 1,
                }),
            }
        }
        rows
    }
}

/// Where the mark of each opening stands: the middle of its solids in plan,
/// at their lowest point. An opening none of whose solids is drawn has none.
pub(super) fn opening_points(
    openings: &[DrawingOpening],
    solids: &[DrawingSolid],
) -> Vec<(String, Point)> {
    openings
        .iter()
        .filter_map(|opening| {
            let (min, max) = opening_box(opening, solids)?;
            Some((
                opening.mark.clone(),
                [
                    f64::midpoint(min[0], max[0]),
                    f64::midpoint(min[1], max[1]),
                    min[2],
                ],
            ))
        })
        .collect()
}

/// The lowest and the highest corner of each opening's solids; an opening none
/// of whose solids is drawn has none.
pub(super) fn opening_boxes(
    openings: &[DrawingOpening],
    solids: &[DrawingSolid],
) -> Vec<(Point, Point)> {
    openings
        .iter()
        .filter_map(|opening| opening_box(opening, solids))
        .collect()
}

/// Every corner of each opening's solids, in the order of [`opening_boxes`]:
/// an opening none of whose solids is drawn has none.
pub(super) fn opening_corners(
    openings: &[DrawingOpening],
    solids: &[DrawingSolid],
) -> Vec<Vec<Point>> {
    openings
        .iter()
        .map(|opening| {
            solids
                .iter()
                .filter(|solid| opening.parts.contains(&solid.name))
                .flat_map(|solid| solid.triangles.iter().flatten().copied())
                .collect::<Vec<_>>()
        })
        .filter(|corners| !corners.is_empty())
        .collect()
}

fn opening_box(opening: &DrawingOpening, solids: &[DrawingSolid]) -> Option<(Point, Point)> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in solids
        .iter()
        .filter(|solid| opening.parts.contains(&solid.name))
        .flat_map(|solid| solid.triangles.iter().flatten())
    {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    min[0].is_finite().then_some((min, max))
}

/// Half the width and height of the box of the mark `text`, page mm.
pub(super) fn mark_half(text: &str) -> [f64; 2] {
    [
        SheetFont::standard().width_mm(text, MARK_TEXT_MM) / 2.0 + MARK_PAD_MM,
        MARK_TEXT_MM / 2.0 + MARK_PAD_MM,
    ]
}

/// The mark `text` boxed and centred at `at` (page mm); `painted` lays a white
/// ground under it, so it reads over a cut wall.
pub(super) fn draw_mark(page: &mut Page, at: [f64; 2], text: &str, painted: bool) {
    let half = mark_half(text);
    let min = [at[0] - half[0], at[1] - half[1]];
    let max = [at[0] + half[0], at[1] + half[1]];
    if painted {
        page.marks.push(Mark::Fill {
            loops: vec![vec![min, [max[0], min[1]], max, [min[0], max[1]]]],
            color: [255, 255, 255],
            outline: None,
        });
    }
    page.rect(min, max, Stroke::solid(RULE_MM));
    page.text(
        [at[0], at[1] + MARK_TEXT_MM / 2.0],
        text,
        MARK_TEXT_MM,
        Anchor::Middle,
    );
}

/// What a plan writes under an opening's mark, from the lowest and highest
/// corner of its solids: its width (the longer of its plan extents) over its
/// height as "1200/1500", then its sill above the storey's `floor` after the
/// caption `sill` when it stands above the floor, as a door does not.
pub(super) fn size_lines((low, high): (Point, Point), floor: f64, sill: &str) -> Vec<String> {
    let width = (high[0] - low[0]).max(high[1] - low[1]);
    let mut lines = vec![format!(
        "{}/{}",
        super::whole_mm(width),
        super::whole_mm(high[2] - low[2])
    )];
    let above = low[2] - floor;
    let written = super::whole_mm(above);
    if above > 0.0 && written != "0" {
        lines.push(format!("{sill} {written}"));
    }
    lines
}

/// Writes `lines` centred under the mark boxed at `at` (page mm).
pub(super) fn draw_size(page: &mut Page, at: [f64; 2], lines: &[String]) {
    let mut baseline = at[1] + MARK_TEXT_MM / 2.0 + MARK_PAD_MM;
    for line in lines {
        baseline += SIZE_TEXT_MM * SIZE_LEADING;
        page.text([at[0], baseline], line, SIZE_TEXT_MM, Anchor::Middle);
    }
}

fn cells(rows: &[ScheduleRow]) -> Vec<Vec<String>> {
    rows.iter().map(|row| row.cells().to_vec()).collect()
}

/// The requested format, or the smallest whose drawing area above the title
/// block holds the table; `None` when it does not hold it.
pub(super) fn schedule_format(
    columns: &[String; 3],
    rows: &[ScheduleRow],
    requested: Option<SheetFormat>,
) -> Option<SheetFormat> {
    let [width, height] = table_size(columns, &cells(rows));
    requested
        .map_or_else(|| SheetFormat::ALL.to_vec(), |format| vec![format])
        .into_iter()
        .find(|format| {
            let [[left, top], [right, bottom]] = drawing_area(*format);
            width <= right - left && height <= bottom - top - TITLE_BLOCK_MM[1]
        })
}

/// Draws the table at the top left of the drawing area: the captions, then a
/// row per mark, the count aligned right.
pub(super) fn draw_schedule(
    page: &mut Page,
    format: SheetFormat,
    columns: &[String; 3],
    rows: &[ScheduleRow],
) {
    draw_table(page, drawing_area(format)[0], columns, &cells(rows));
}
