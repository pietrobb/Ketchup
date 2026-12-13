//! The room table (permit roadmap WP-1.5): every room the plans measure,
//! storey by storey, each storey's floor area under its rooms and the usable
//! floor area of the building under them all, on a sheet of the set and as the
//! rows a spreadsheet takes. A space the walls close that no room names, and a
//! room a plan cannot measure, are rows of their own: the usable floor area is
//! the floor the walls close, never silently the named rooms' alone.

use super::rooms::{MeasuredRoom, NotMeasured, PlanRooms, UnnamedSpace, area_text};
use super::table::{draw_table, table_format};
use crate::title_block::{SheetFormat, drawing_area};
use ketchup_model::annotation::DecimalMark;
use ketchup_model::sheet_pdf::Page;
use serde::Serialize;

/// How the room table is captioned; a blank caption keeps the English one.
#[derive(Clone, Debug, Default)]
pub struct RoomTableCaptions {
    /// What its sheet shows, in its title block.
    pub title: String,
    /// The number, name, floor finish, clear height, perimeter and area columns.
    pub columns: [String; 6],
    /// Written before a plan's caption on the row of its storey's area.
    pub storey_sum: String,
    /// The caption of the last row, the usable floor area.
    pub total: String,
    /// The name column of a space the walls close that no room names.
    pub unnamed: String,
    /// The name column of a room its plan cannot measure.
    pub not_measured: String,
}

const ENGLISH_TITLE: &str = "Rooms";
const ENGLISH_COLUMNS: [&str; 6] = ["No.", "Room", "Floor", "Clear height", "Perimeter", "Area"];
const ENGLISH_STOREY_SUM: &str = "Total";
const ENGLISH_TOTAL: &str = "Usable floor area";
const ENGLISH_UNNAMED: &str = "Unnamed space";
const ENGLISH_NOT_MEASURED: &str = "Not measured";

/// `text`, or `english` when it is blank.
fn or_english(text: &str, english: &str) -> String {
    if text.trim().is_empty() {
        english.to_owned()
    } else {
        text.to_owned()
    }
}

impl RoomTableCaptions {
    /// The sheet's title.
    #[must_use]
    pub fn title(&self) -> String {
        or_english(&self.title, ENGLISH_TITLE)
    }

    /// The column captions.
    #[must_use]
    pub fn columns(&self) -> [String; 6] {
        std::array::from_fn(|column| or_english(&self.columns[column], ENGLISH_COLUMNS[column]))
    }

    /// The caption of the row of `storey`'s area.
    #[must_use]
    pub fn storey_sum(&self, storey: &str) -> String {
        format!(
            "{} {storey}",
            or_english(&self.storey_sum, ENGLISH_STOREY_SUM)
        )
    }

    /// The caption of the usable floor area's row.
    #[must_use]
    pub fn total(&self) -> String {
        or_english(&self.total, ENGLISH_TOTAL)
    }

    /// The name column of an unnamed space's row.
    #[must_use]
    pub fn unnamed(&self) -> String {
        or_english(&self.unnamed, ENGLISH_UNNAMED)
    }

    /// The name column of an unmeasured room's row.
    #[must_use]
    pub fn not_measured(&self) -> String {
        or_english(&self.not_measured, ENGLISH_NOT_MEASURED)
    }
}

/// The rooms one plan measures, the spaces its walls close that no room names
/// and the rooms named on it it cannot measure.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StoreyRooms {
    /// The plan's caption.
    pub storey: String,
    pub rooms: Vec<MeasuredRoom>,
    pub unnamed_spaces: Vec<UnnamedSpace>,
    pub rooms_not_measured: Vec<NotMeasured>,
    /// The floor its walls close: the sum of its rooms' and unnamed spaces'
    /// areas as the table writes them, square metres.
    pub area_m2: f64,
}

/// The rooms of every plan, in the plans' order.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RoomTable {
    pub storeys: Vec<StoreyRooms>,
    /// The usable floor area the table states: the sum of its storeys' areas,
    /// square metres.
    pub area_m2: f64,
    /// The sum of the named rooms' areas as the table writes them, square
    /// metres: short of [`Self::usable_area_m2`] by every unnamed space.
    pub rooms_area_m2: f64,
    /// The floor the plans' walls close, named or not, its areas unrounded,
    /// square metres to the hundredth.
    pub usable_area_m2: f64,
}

/// `value` to the hundredth.
fn hundredths(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

impl RoomTable {
    /// The table of `plans`, each a plan's caption and what it reads of its
    /// rooms; a plan reading nothing has no rows.
    pub(super) fn of(plans: Vec<(String, PlanRooms)>) -> Self {
        let storeys = plans
            .into_iter()
            .filter(|(_, plan)| {
                !(plan.measured.is_empty()
                    && plan.unnamed.is_empty()
                    && plan.not_measured.is_empty())
            })
            .map(|(storey, plan)| StoreyRooms {
                storey,
                area_m2: hundredths(
                    plan.measured.iter().map(|room| room.area_m2).sum::<f64>()
                        + plan.unnamed.iter().map(|space| space.area_m2).sum::<f64>(),
                ),
                rooms: plan.measured,
                unnamed_spaces: plan.unnamed,
                rooms_not_measured: plan.not_measured,
            })
            .collect::<Vec<_>>();
        let enclosed_mm2 = storeys
            .iter()
            .flat_map(|storey| {
                storey
                    .rooms
                    .iter()
                    .map(|room| room.area_mm2)
                    .chain(storey.unnamed_spaces.iter().map(|space| space.area_mm2))
            })
            .sum::<f64>();
        Self {
            area_m2: hundredths(storeys.iter().map(|storey| storey.area_m2).sum()),
            rooms_area_m2: hundredths(
                storeys
                    .iter()
                    .flat_map(|storey| &storey.rooms)
                    .map(|room| room.area_m2)
                    .sum(),
            ),
            usable_area_m2: (enclosed_mm2 / 1e4).round() / 100.0,
            storeys,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.storeys.is_empty()
    }

    /// Whether every space the walls close is a measured room and every room
    /// named is measured: then the rooms' areas sum to the usable floor area.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.storeys
            .iter()
            .all(|storey| storey.unnamed_spaces.is_empty() && storey.rooms_not_measured.is_empty())
    }

    /// Its rows as the sheet writes them: a row per room, per unnamed space
    /// (numbered `?`) and per unmeasured room (its area `?`), then one with its
    /// storey's area, and last the usable floor area.
    #[must_use]
    pub fn cells(&self, captions: &RoomTableCaptions, separator: DecimalMark) -> Vec<Vec<String>> {
        let metres = |value: f64| format!("{} m", separator.written(&format!("{value:.2}")));
        let sum = |caption: String, area_m2: f64| {
            vec![
                String::new(),
                caption,
                String::new(),
                String::new(),
                String::new(),
                area_text(area_m2, separator),
            ]
        };
        let mut rows = Vec::new();
        for storey in &self.storeys {
            rows.extend(storey.rooms.iter().map(|room| {
                vec![
                    room.number.clone(),
                    room.name.clone(),
                    room.floor_finish.clone(),
                    room.clear_height_mm
                        .map_or_else(String::new, |mm| metres(f64::from(mm) / 1000.0)),
                    metres(room.perimeter_m),
                    area_text(room.area_m2, separator),
                ]
            }));
            rows.extend(storey.unnamed_spaces.iter().map(|space| {
                let mut row = sum(captions.unnamed(), space.area_m2);
                row[0] = "?".to_owned();
                row
            }));
            rows.extend(storey.rooms_not_measured.iter().map(|room| {
                let mut row = sum(captions.not_measured(), 0.0);
                row[0] = room.number().to_owned();
                row[5] = "?".to_owned();
                row
            }));
            rows.push(sum(captions.storey_sum(&storey.storey), storey.area_m2));
        }
        rows.push(sum(captions.total(), self.area_m2));
        rows
    }
}

/// The requested format, or the smallest whose drawing area above the title
/// block holds the table; `None` when it does not hold it.
pub(super) fn room_table_format(
    cells: &[Vec<String>],
    captions: &RoomTableCaptions,
    requested: Option<SheetFormat>,
) -> Option<SheetFormat> {
    table_format(&captions.columns(), cells, requested)
}

/// Draws the table at the top left of the drawing area.
pub(super) fn draw_room_table(
    page: &mut Page,
    format: SheetFormat,
    cells: &[Vec<String>],
    captions: &RoomTableCaptions,
) {
    draw_table(page, drawing_area(format)[0], &captions.columns(), cells);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn room(number: &str, area_mm2: f64) -> MeasuredRoom {
        MeasuredRoom {
            number: number.to_owned(),
            name: format!("Room {number}"),
            floor_finish: String::new(),
            clear_height_mm: None,
            fields: BTreeMap::new(),
            area_m2: (area_mm2 / 1e4).round() / 100.0,
            area_mm2,
            perimeter_m: 10.0,
            at: [0.0, 0.0],
        }
    }

    fn plan(measured: Vec<MeasuredRoom>) -> PlanRooms {
        PlanRooms {
            measured,
            ..PlanRooms::default()
        }
    }

    #[test]
    fn each_storey_sums_its_rooms_and_the_last_row_sums_the_storeys() {
        let table = RoomTable::of(vec![
            (
                "Ground floor".to_owned(),
                plan(vec![room("1.01", 12_344_000.0), room("1.02", 7_695_000.0)]),
            ),
            ("Cellar".to_owned(), plan(Vec::new())),
            ("Attic".to_owned(), plan(vec![room("2.01", 20_004_000.0)])),
        ]);
        assert_eq!(
            table
                .storeys
                .iter()
                .map(|storey| (storey.storey.as_str(), storey.area_m2))
                .collect::<Vec<_>>(),
            [("Ground floor", 20.04), ("Attic", 20.0)]
        );
        assert!((table.area_m2 - 40.04).abs() < 1e-9, "{table:?}");
        // 40.043 m² unrounded: the table's sum is within its roundings of it.
        assert!((table.usable_area_m2 - 40.04).abs() < 1e-9, "{table:?}");
        let captions = RoomTableCaptions {
            storey_sum: "Spolu".to_owned(),
            ..RoomTableCaptions::default()
        };
        let cells = table.cells(&captions, DecimalMark::Comma);
        let column = |index: usize| {
            cells
                .iter()
                .map(|row| row[index].as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            column(1),
            [
                "Room 1.01",
                "Room 1.02",
                "Spolu Ground floor",
                "Room 2.01",
                "Spolu Attic",
                "Usable floor area"
            ]
        );
        assert_eq!(
            column(5),
            [
                "12,34 m²",
                "7,70 m²",
                "20,04 m²",
                "20,00 m²",
                "20,00 m²",
                "40,04 m²"
            ]
        );
        assert_eq!(column(4)[0], "10,00 m");
    }

    /// A space no room names and a room not measured are rows of their own:
    /// the storey's and the usable floor area take the unnamed space in, and
    /// the named rooms alone fall short of it.
    #[test]
    fn an_unnamed_space_and_an_unmeasured_room_are_rows_and_the_rooms_fall_short() {
        let mut ground = plan(vec![room("1.01", 7_695_000.0)]);
        ground.unnamed.push(UnnamedSpace {
            at: [4000.0, 1000.0],
            area_m2: 7.43,
            area_mm2: 7_425_000.0,
        });
        ground.not_measured.push(NotMeasured::InWall {
            number: "1.02".to_owned(),
        });
        let table = RoomTable::of(vec![("Ground floor".to_owned(), ground)]);
        assert!(!table.is_complete());
        assert!((table.storeys[0].area_m2 - 15.13).abs() < 1e-9, "{table:?}");
        assert!((table.area_m2 - 15.13).abs() < 1e-9, "{table:?}");
        assert!((table.usable_area_m2 - 15.12).abs() < 1e-9, "{table:?}");
        assert!((table.rooms_area_m2 - 7.7).abs() < 1e-9, "{table:?}");
        let cells = table.cells(&RoomTableCaptions::default(), DecimalMark::Point);
        let rows = cells
            .iter()
            .map(|row| (row[0].as_str(), row[1].as_str(), row[5].as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                ("1.01", "Room 1.01", "7.70 m²"),
                ("?", "Unnamed space", "7.43 m²"),
                ("1.02", "Not measured", "?"),
                ("", "Total Ground floor", "15.13 m²"),
                ("", "Usable floor area", "15.13 m²"),
            ]
        );
    }

    #[test]
    fn a_set_without_rooms_has_an_empty_table() {
        let table = RoomTable::of(vec![("Ground floor".to_owned(), plan(Vec::new()))]);
        assert!(table.is_empty());
    }
}
