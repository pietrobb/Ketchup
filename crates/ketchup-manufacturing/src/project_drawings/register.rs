//! The drawing register (permit roadmap WP-1.9): a sheet listing every sheet
//! of the set with its number, title, scale and format.

use ketchup_model::sheet_pdf::Page;

use super::table::{draw_table, table_size};
use crate::title_block::{SheetFormat, TITLE_BLOCK_MM, drawing_area};

/// How the register sheet is titled and its columns captioned.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DrawingRegister {
    /// What the sheet shows, in its title block and its own row.
    pub title: String,
    /// Captions of the number, title, scale and format columns.
    pub columns: [String; 4],
}

impl DrawingRegister {
    /// Its title, or the English one when blank.
    pub(super) fn title_or_own(&self) -> String {
        if self.title.trim().is_empty() {
            "Drawing register".to_owned()
        } else {
            self.title.clone()
        }
    }
}

/// The requested format, or the smallest whose drawing area above the title
/// block holds the table of `rows` and the register's own row titled
/// `title`; `None` when it does not hold it.
pub(super) fn register_format(
    register: &DrawingRegister,
    rows: &[Vec<String>],
    title: &str,
    requested: Option<SheetFormat>,
) -> Option<SheetFormat> {
    // The register's own row, its format named as the widest format's name
    // until it is chosen.
    let mut rows = rows.to_vec();
    rows.push(vec![
        String::new(),
        title.to_owned(),
        "–".to_owned(),
        SheetFormat::A0.name().to_owned(),
    ]);
    let [width, height] = table_size(&register.columns, &rows);
    requested
        .map_or_else(|| SheetFormat::ALL.to_vec(), |format| vec![format])
        .into_iter()
        .find(|format| {
            let [[left, top], [right, bottom]] = drawing_area(*format);
            width <= right - left && height <= bottom - top - TITLE_BLOCK_MM[1]
        })
}

/// Draws the table at the top left of the drawing area.
pub(super) fn draw_register(
    page: &mut Page,
    format: SheetFormat,
    register: &DrawingRegister,
    rows: &[Vec<String>],
) {
    draw_table(page, drawing_area(format)[0], &register.columns, rows);
}
