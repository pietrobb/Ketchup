//! A window of a drawing printed to a PDF sheet at a scale (Peťo 2026-12-08, bod 14): what
//! lies inside at 1:50 on A4 landscape, every position worked out by hand, with each line's
//! weight on paper and its dashes at the scale; nothing outside the window or of a hidden
//! layer; a window larger than the paper refused.

use ketchup_model::sheet_pdf::{Anchor, Mark, Page, pages_pdf};
use ketchup_model::underlay::print::{
    PAPER_FORMATS, PrintWindow, PrintWindowError, PrintedDrawing, print_window,
};
use ketchup_model::underlay::style::LineStyle;
use ketchup_model::underlay::text::UnderlayText;
use ketchup_model::underlay::{UnderlayLines, UnderlayLinesBuilder};

const IDENTITY: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// Layer "STENY": a dashed line 0.50 mm from (1000, 1000) to (4000, 1000), a line from
/// (-2000, 2500) to (2000, 2500) half outside the window, one wholly outside, a text
/// "+3,150" 250 high at (5000, 2500) and a fill of the square (9000, 4000)–(11000, 6000).
/// Layer "SKRYTA": a line across the window, hidden.
fn drawing(scale: f64) -> UnderlayLines {
    let mut builder = UnderlayLinesBuilder::default();
    builder.set_style(&LineStyle {
        weight_hmm: 50,
        pattern_mm: vec![500.0, -250.0],
        ..LineStyle::default()
    });
    let at = |point: [f64; 2]| [point[0] / scale, point[1] / scale];
    builder.add_polyline("STENY", &[at([1000.0, 1000.0]), at([4000.0, 1000.0])]);
    builder.set_style(&LineStyle {
        weight_hmm: 25,
        ..LineStyle::default()
    });
    builder.add_polyline("STENY", &[at([-2000.0, 2500.0]), at([2000.0, 2500.0])]);
    builder.add_polyline("STENY", &[at([20000.0, 0.0]), at([30000.0, 0.0])]);
    builder.add_text(
        "STENY",
        UnderlayText::new("+3,150", at([5000.0, 2500.0]), 250.0 / scale),
    );
    builder.add_fill(
        "STENY",
        &[vec![
            at([9000.0, 4000.0]),
            at([11000.0, 4000.0]),
            at([11000.0, 6000.0]),
            at([9000.0, 6000.0]),
        ]],
    );
    builder.add_polyline("SKRYTA", &[at([0.0, 0.0]), at([10000.0, 5000.0])]);
    builder.finish().1
}

fn a4_landscape() -> [f64; 2] {
    let [width, height] = PAPER_FORMATS[0].1;
    [height, width]
}

/// The window (0, 0)–(10000, 5000) at 1:50 is 200 × 100 mm, centred on 297 × 210 mm: its
/// middle (5000, 2500) at (148.5, 105), y down.
fn window() -> PrintWindow {
    PrintWindow {
        corners_mm: [[10000.0, 5000.0], [0.0, 0.0]],
        paper_mm: a4_landscape(),
        scale: 50.0,
        monochrome: true,
    }
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

fn check_sheet(lines: &UnderlayLines, to_document: [[f64; 3]; 2], dash: [f64; 2]) {
    let page = print_window(
        &[PrintedDrawing {
            lines,
            to_document,
            shown_layers: vec![true, false],
        }],
        &window(),
    )
    .expect("the window prints");
    assert_eq!(page.size_mm, [297.0, 210.0]);
    let strokes = page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Line { points, stroke, .. } => Some((points.clone(), stroke.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(strokes.len(), 2, "{strokes:?}");
    // (1000, 1000): 148.5 + (1000 - 5000) / 50 = 68.5, 105 - (1000 - 2500) / 50 = 135;
    // (4000, 1000): 128.5, 135. 3 m at 1:50 is 60 mm, 0.50 mm wide.
    let (dashed, stroke) = &strokes[0];
    assert!(close(dashed[0], [68.5, 135.0]), "{dashed:?}");
    assert!(close(dashed[1], [128.5, 135.0]), "{dashed:?}");
    assert!((stroke.width_mm - 0.5).abs() < 1e-12);
    assert_eq!(stroke.color, [0, 0, 0]);
    assert_eq!(stroke.dash_mm.len(), 2);
    assert!(
        (stroke.dash_mm[0] - dash[0]).abs() < 1e-9,
        "{:?}",
        stroke.dash_mm
    );
    assert!(
        (stroke.dash_mm[1] - dash[1]).abs() < 1e-9,
        "{:?}",
        stroke.dash_mm
    );
    // Cut at the window's left edge: (0, 2500) at 48.5, (2000, 2500) at 88.5, both at 105.
    let (cut, stroke) = &strokes[1];
    assert_eq!(cut.len(), 2);
    assert!(close(cut[0], [48.5, 105.0]), "{cut:?}");
    assert!(close(cut[1], [88.5, 105.0]), "{cut:?}");
    assert!((stroke.width_mm - 0.25).abs() < 1e-12);
    assert!(stroke.dash_mm.is_empty());

    let texts = page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Text {
                at,
                text,
                height_mm,
                anchor,
                angle_deg,
                ..
            } => Some((*at, text.clone(), *height_mm, *anchor, *angle_deg)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(texts.len(), 1);
    let (at, text, height, anchor, angle) = &texts[0];
    assert!(close(*at, [148.5, 105.0]), "{at:?}");
    assert_eq!(text, "+3,150");
    // 250 at 1:50 is 5 mm.
    assert!((height - 5.0).abs() < 1e-9);
    assert_eq!(*anchor, Anchor::Start);
    assert!(angle.abs() < 1e-9);

    let fills = page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Fill { loops, .. } => Some(loops.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(fills.len(), 1);
    // Cut to (9000, 4000)–(10000, 5000): x 228.5 to 248.5, y 75 to 55.
    let ring = &fills[0][0];
    assert_eq!(ring.len(), 4, "{ring:?}");
    for corner in [[228.5, 75.0], [248.5, 75.0], [248.5, 55.0], [228.5, 55.0]] {
        assert!(
            ring.iter().any(|point| close(*point, corner)),
            "{corner:?} in {ring:?}"
        );
    }
}

#[test]
fn a_window_prints_at_its_scale_centred_with_weights_and_dashes() {
    // A dash of 500 and a gap of 250 at 1:50: 10 and 5 mm.
    check_sheet(&drawing(1.0), IDENTITY, [10.0, 5.0]);
}

#[test]
fn a_drawing_placed_twice_as_large_prints_where_it_lies_in_the_document() {
    // Its lines are half as long and placed at twice their size: the same sheet, the
    // linetype's pattern twice as long in the document, 20 and 10 mm on paper.
    let to_document = [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
    check_sheet(&drawing(2.0), to_document, [20.0, 10.0]);
}

#[test]
fn the_sheet_is_a_pdf_of_the_paper_size() {
    let lines = drawing(1.0);
    let page = print_window(
        &[PrintedDrawing {
            lines: &lines,
            to_document: IDENTITY,
            shown_layers: Vec::new(),
        }],
        &window(),
    )
    .expect("the window prints");
    let pdf = pages_pdf(&[&page], &Default::default());
    let text = String::from_utf8_lossy(&pdf);
    // 297 × 210 mm in points: 841.89 × 595.276.
    assert!(text.contains("/MediaBox [0 0 841.89 595.276]"), "{text}");
    // The 0.50 mm line is 0.5 wide in the page's millimetres, in its deflated content.
    let content = inflated_streams(&pdf);
    assert!(content.lines().any(|line| line == "0.5 w"), "{content}");
}

/// Every deflated stream of a PDF, inflated and joined.
fn inflated_streams(pdf: &[u8]) -> String {
    let mut joined = String::new();
    let mut rest = pdf;
    while let Some(start) = rest
        .windows(b"stream\n".len())
        .position(|window| window == b"stream\n")
    {
        let body = &rest[start + b"stream\n".len()..];
        let end = body
            .windows(b"\nendstream".len())
            .position(|window| window == b"\nendstream")
            .expect("every stream ends");
        if let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib(&body[..end]) {
            joined.push_str(&String::from_utf8_lossy(&data));
        }
        // Past the whole `endstream`, whose own `stream` must not start another.
        rest = &body[end + b"\nendstream".len()..];
    }
    joined
}

#[test]
fn a_window_larger_than_the_paper_or_holding_nothing_is_refused() {
    let lines = drawing(1.0);
    let drawings = [PrintedDrawing {
        lines: &lines,
        to_document: IDENTITY,
        shown_layers: vec![true, false],
    }];
    // At 1:20 the window is 500 × 250 mm, larger than A4.
    let too_large = PrintWindow {
        scale: 20.0,
        ..window()
    };
    assert_eq!(
        print_window(&drawings, &too_large),
        Err(PrintWindowError::LargerThanPaper {
            on_paper_mm: [500.0, 250.0],
            paper_mm: [297.0, 210.0],
        })
    );
    let empty = PrintWindow {
        corners_mm: [[50000.0, 50000.0], [60000.0, 55000.0]],
        ..window()
    };
    assert_eq!(
        print_window(&drawings, &empty),
        Err(PrintWindowError::Empty)
    );
    let no_area = PrintWindow {
        corners_mm: [[0.0, 0.0], [10000.0, 0.0]],
        ..window()
    };
    assert_eq!(
        print_window(&drawings, &no_area),
        Err(PrintWindowError::NoArea)
    );
}

/// Peťo 2026-12-08, bod 10: a text in the technical lettering (ISOCP and ISOCT of a DWG
/// too) prints as Kečup's own ISO 3098 strokes, as the window draws it, each stroke a tenth
/// of the capitals' height wide as type B's: no font stands in for it.
#[test]
fn technical_lettering_prints_as_its_strokes() {
    use ketchup_model::underlay::retext::TextFont;
    use ketchup_model::underlay::text::TextHorizontal;
    let print_face = |horizontal: TextHorizontal, bold: bool| {
        let mut builder = UnderlayLinesBuilder::default();
        let mut text = UnderlayText::new("H", [5000.0, 2500.0], 250.0);
        text.face.font = TextFont::Technical;
        text.face.bold = bold;
        text.horizontal = horizontal;
        builder.add_text("STENY", text);
        let lines = builder.finish().1;
        print_window(
            &[PrintedDrawing {
                lines: &lines,
                to_document: IDENTITY,
                shown_layers: vec![true],
            }],
            &window(),
        )
        .expect("the window prints")
    };
    let print = |horizontal| print_face(horizontal, false);
    let strokes_of = |page: &Page| {
        page.marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { points, stroke, .. } => Some((points.clone(), stroke.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let page = print(TextHorizontal::Left);
    assert!(page.texts().next().is_none());
    let strokes = strokes_of(&page);
    // H of type B 5 mm high at 1:50: stems 3 mm apart from (148.5, 105) up to y 100, the
    // bar half way; strokes 0.5 mm wide.
    assert_eq!(strokes.len(), 3, "{strokes:?}");
    for ((points, stroke), [from, to]) in strokes.iter().zip([
        [[148.5, 105.0], [148.5, 100.0]],
        [[151.5, 105.0], [151.5, 100.0]],
        [[148.5, 102.5], [151.5, 102.5]],
    ]) {
        assert!(close(points[0], from) && close(points[1], to), "{points:?}");
        assert!((stroke.width_mm - 0.5).abs() < 1e-12);
    }
    // Capability review 1486: bold (ISOCT) prints the same strokes 1.6 times as wide.
    let bold = strokes_of(&print_face(TextHorizontal::Left, true));
    assert_eq!(bold.len(), 3, "{bold:?}");
    for ((points, stroke), (regular, _)) in bold.iter().zip(&strokes) {
        assert_eq!(points, regular);
        assert!((stroke.width_mm - 0.8).abs() < 1e-6, "{}", stroke.width_mm);
    }
    // Centred: the letter and its gap, 4 mm, about the anchor.
    let centred = print(TextHorizontal::Center);
    let Some(Mark::Line { points, .. }) = centred.marks.first() else {
        panic!("a stroke")
    };
    assert!(close(points[0], [146.5, 105.0]), "{points:?}");
}
