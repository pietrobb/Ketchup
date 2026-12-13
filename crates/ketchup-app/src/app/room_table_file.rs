//! The room table of a drawing set as a spreadsheet (permit roadmap WP-1.5):
//! the rows of its sheet, with each room's storey in a column of its own, the
//! numbers as numbers in metres and square metres, and a column for each free
//! field the rooms fill in.

use ketchup_interaction::LocaleCatalog;
use ketchup_manufacturing::project_drawings::{RoomTable, RoomTableCaptions};
use ketchup_model::annotation::DecimalMark;
use ketchup_program::table::{Cell, DecimalSeparator, Table};
use std::collections::BTreeSet;

/// The room table's captions in the language of `catalog`.
pub(crate) fn room_table_captions(catalog: &LocaleCatalog) -> RoomTableCaptions {
    RoomTableCaptions {
        title: catalog.text("drawings-sheet-rooms"),
        columns: ["number", "name", "floor", "height", "perimeter", "area"]
            .map(|column| catalog.text(&format!("drawings-rooms-{column}"))),
        storey_sum: catalog.text("drawings-rooms-storey-sum"),
        total: catalog.text("drawings-rooms-total"),
        unnamed: catalog.text("drawings-rooms-unnamed"),
        not_measured: catalog.text("drawings-rooms-not-measured"),
    }
}

/// `rooms` as a spreadsheet captioned by `catalog`: a row per room, per unnamed
/// space and per unmeasured room, then one with its storey's area, and last the
/// usable floor area, the rows and sums the sheet states.
pub(crate) fn room_table_sheet(rooms: &RoomTable, catalog: &LocaleCatalog) -> Table {
    let captions = room_table_captions(catalog);
    let [number, name, floor, height, perimeter, area] = captions.columns();
    let free_fields = rooms
        .storeys
        .iter()
        .flat_map(|storey| &storey.rooms)
        .flat_map(|room| room.fields.keys())
        .collect::<BTreeSet<_>>();
    let mut header = vec![
        catalog.text("drawings-rooms-storey"),
        number,
        name,
        floor,
        format!("{height} [m]"),
        format!("{perimeter} [m]"),
        format!("{area} [m²]"),
    ];
    header.extend(free_fields.iter().map(|key| (*key).clone()));
    let blank = || Cell::Text(String::new());
    let sum = |storey: String, caption: String, area_m2: f64| {
        let mut row = vec![
            Cell::Text(storey),
            blank(),
            Cell::Text(caption),
            blank(),
            blank(),
            blank(),
            Cell::Decimal(area_m2, 2),
        ];
        row.extend(free_fields.iter().map(|_| blank()));
        row
    };
    let mut rows = Vec::new();
    for storey in &rooms.storeys {
        for room in &storey.rooms {
            let mut row = vec![
                Cell::Text(storey.storey.clone()),
                Cell::Text(room.number.clone()),
                Cell::Text(room.name.clone()),
                Cell::Text(room.floor_finish.clone()),
                room.clear_height_mm
                    .map_or_else(blank, |mm| Cell::Decimal(f64::from(mm) / 1000.0, 3)),
                Cell::Decimal(room.perimeter_m, 2),
                Cell::Decimal(room.area_m2, 2),
            ];
            row.extend(
                free_fields
                    .iter()
                    // A free field the room does not fill in is a blank cell.
                    .map(|key| match room.fields.get(*key) {
                        Some(value) => Cell::Text(value.clone()),
                        None => blank(),
                    }),
            );
            rows.push(row);
        }
        for space in &storey.unnamed_spaces {
            let mut row = sum(storey.storey.clone(), captions.unnamed(), space.area_m2);
            row[1] = Cell::Text("?".to_owned());
            rows.push(row);
        }
        for room in &storey.rooms_not_measured {
            let mut row = sum(storey.storey.clone(), captions.not_measured(), 0.0);
            row[1] = Cell::Text(room.number().to_owned());
            row[6] = Cell::Text("?".to_owned());
            rows.push(row);
        }
        rows.push(sum(
            storey.storey.clone(),
            captions.storey_sum(&storey.storey),
            storey.area_m2,
        ));
    }
    rows.push(sum(String::new(), captions.total(), rooms.area_m2));
    Table { header, rows }
}

/// The bytes of `rooms` as an XLSX workbook, or as CSV with the decimal mark
/// the sheets of `catalog` write.
pub(crate) fn room_table_bytes(
    rooms: &RoomTable,
    catalog: &LocaleCatalog,
    xlsx: bool,
    decimal: DecimalMark,
) -> Vec<u8> {
    let table = room_table_sheet(rooms, catalog);
    if xlsx {
        table.xlsx()
    } else {
        table
            .csv(match decimal {
                DecimalMark::Comma => DecimalSeparator::Comma,
                DecimalMark::Point => DecimalSeparator::Point,
            })
            .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_manufacturing::project_drawings::{MeasuredRoom, StoreyRooms};
    use std::collections::BTreeMap;

    fn room(number: &str, area_m2: f64, fields: &[(&str, &str)]) -> MeasuredRoom {
        MeasuredRoom {
            number: number.to_owned(),
            name: format!("Izba {number}"),
            floor_finish: "dlažba".to_owned(),
            clear_height_mm: Some(2600),
            fields: fields
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect::<BTreeMap<_, _>>(),
            area_m2,
            area_mm2: area_m2 * 1e6,
            perimeter_m: 12.5,
            at: [0.0, 0.0],
        }
    }

    fn table() -> RoomTable {
        RoomTable {
            storeys: vec![
                StoreyRooms {
                    storey: "1.NP".to_owned(),
                    rooms: vec![
                        room("1.01", 12.34, &[("heating", "floor")]),
                        room("1.02", 5.66, &[]),
                    ],
                    unnamed_spaces: Vec::new(),
                    rooms_not_measured: Vec::new(),
                    area_m2: 18.0,
                },
                StoreyRooms {
                    storey: "2.NP".to_owned(),
                    rooms: vec![room("2.01", 9.5, &[("ventilation", "yes")])],
                    unnamed_spaces: Vec::new(),
                    rooms_not_measured: Vec::new(),
                    area_m2: 9.5,
                },
            ],
            area_m2: 27.5,
            rooms_area_m2: 27.5,
            usable_area_m2: 27.5,
        }
    }

    /// Each room is a row under its storey with numbers a spreadsheet adds up,
    /// each storey's area follows its rooms, the usable floor area comes last,
    /// and every free field any room fills in has a column.
    #[test]
    fn the_spreadsheet_has_a_row_per_room_each_storeys_area_and_the_usable_floor_area() {
        let catalog = LocaleCatalog::slovak();
        let sheet = room_table_sheet(&table(), &catalog);
        assert_eq!(
            sheet.header,
            [
                "Podlažie",
                "Č.",
                catalog.text("drawings-rooms-name").as_str(),
                catalog.text("drawings-rooms-floor").as_str(),
                &format!("{} [m]", catalog.text("drawings-rooms-height")),
                &format!("{} [m]", catalog.text("drawings-rooms-perimeter")),
                &format!("{} [m²]", catalog.text("drawings-rooms-area")),
                "heating",
                "ventilation",
            ]
        );
        assert_eq!(sheet.rows.len(), 3 + 2 + 1);
        assert_eq!(
            sheet.rows[0],
            [
                Cell::Text("1.NP".to_owned()),
                Cell::Text("1.01".to_owned()),
                Cell::Text("Izba 1.01".to_owned()),
                Cell::Text("dlažba".to_owned()),
                Cell::Decimal(2.6, 3),
                Cell::Decimal(12.5, 2),
                Cell::Decimal(12.34, 2),
                Cell::Text("floor".to_owned()),
                Cell::Text(String::new()),
            ]
        );
        assert_eq!(sheet.rows[2][2], Cell::Text("Spolu 1.NP".to_owned()));
        assert_eq!(sheet.rows[2][6], Cell::Decimal(18.0, 2));
        assert_eq!(sheet.rows[3][8], Cell::Text("yes".to_owned()));
        let last = sheet.rows.last().expect("the usable floor area");
        assert_eq!(last[2], Cell::Text(catalog.text("drawings-rooms-total")));
        assert_eq!(last[6], Cell::Decimal(27.5, 2));
        assert!(sheet.rows.iter().all(|row| row.len() == sheet.header.len()));
    }

    /// A Slovak CSV writes decimal commas between columns split on `;`; an
    /// XLSX is a workbook.
    #[test]
    fn a_csv_writes_the_sheets_decimal_mark_and_an_xlsx_is_a_workbook() {
        let catalog = LocaleCatalog::slovak();
        let csv = String::from_utf8(room_table_bytes(
            &table(),
            &catalog,
            false,
            DecimalMark::Comma,
        ))
        .expect("UTF-8");
        assert!(
            csv.contains("1.NP;1.01;Izba 1.01;dlažba;2,6;12,5;12,34;floor;\n"),
            "{csv}"
        );
        assert!(csv.ends_with(";27,5;;\n"), "{csv}");
        let xlsx = room_table_bytes(&table(), &catalog, true, DecimalMark::Comma);
        assert!(xlsx.starts_with(b"PK"));
    }
}
