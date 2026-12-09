//! Linear dimensions of a drawing as live objects (Peťo 2026-12-08, bod 9): value, what
//! they draw, the six grips and the limit of the dimension line.

use ketchup_model::underlay::dimension::{
    DimensionGrip, DimensionMark, DimensionStyle, DimensionTextPlace, LinearDimension,
};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::text::{TextHorizontal, TextVertical};

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// 3500 mm along +X, the line 1 m below the points, drawn at 1 : 50.
fn wall() -> LinearDimension {
    LinearDimension::new(
        [0.0, 0.0],
        [3500.0, 0.0],
        [0.0, -1000.0],
        0.0,
        DimensionStyle::default(),
    )
}

#[test]
fn a_dimension_measures_along_its_line_and_writes_its_value() {
    let dimension = wall();
    assert!(dimension.is_valid());
    assert!((dimension.measurement() - 3500.0).abs() < 1e-9);
    assert_eq!(dimension.text(), "3500");
    let [start, end] = dimension.ends();
    assert!(close(start, [0.0, -1000.0]) && close(end, [3500.0, -1000.0]));

    let mut slanted = dimension.clone();
    slanted.second_mm = [3500.0, 700.0];
    assert!(
        (slanted.measurement() - 3500.0).abs() < 1e-9,
        "only along it"
    );

    let mut own = dimension.clone();
    own.text_override = "<> mm".into();
    own.style.decimals = 1;
    assert_eq!(own.text(), "3500,0 mm");

    let mut flat = dimension;
    flat.second_mm = [0.0, 300.0];
    assert!(
        !flat.is_valid(),
        "two points not apart along it measure nothing"
    );
}

#[test]
fn it_draws_extension_lines_the_line_two_ticks_and_its_text_above() {
    let dimension = wall();
    let style = dimension.style;
    let drawing = dimension.drawing();
    assert!(drawing.fills.is_empty());
    // Two extension lines, the dimension line, two ticks.
    assert_eq!(drawing.lines.len(), 5);
    let first = &drawing.lines[0];
    assert!(close(first[0], [0.0, -style.extension_gap_mm]));
    assert!(close(first[1], [0.0, -1000.0 - style.extension_beyond_mm]));
    assert!(close(drawing.lines[2][0], [0.0, -1000.0]));
    assert!(close(drawing.lines[2][1], [3500.0, -1000.0]));
    // Ticks slant the same way at both ends, centred on them, mark_size long.
    for (tick, foot) in [
        (&drawing.lines[3], [0.0, -1000.0]),
        (&drawing.lines[4], [3500.0, -1000.0]),
    ] {
        let middle = [
            (tick[0][0] + tick[1][0]) / 2.0,
            (tick[0][1] + tick[1][1]) / 2.0,
        ];
        assert!(close(middle, foot));
        let [dx, dy] = [tick[1][0] - tick[0][0], tick[1][1] - tick[0][1]];
        assert!((dx.hypot(dy) - style.mark_size_mm).abs() < 1e-9);
        assert!((dx - dy).abs() < 1e-9 && dx > 0.0, "45° up to the right");
    }
    let text = &drawing.text;
    assert_eq!(text.text, "3500");
    assert_eq!(text.horizontal, TextHorizontal::Center);
    assert_eq!(text.vertical, TextVertical::Middle);
    let above = -1000.0 + style.text_gap_mm + style.text_height_mm / 2.0;
    assert!(close(text.anchor_mm, [1750.0, above]));
    assert!(text.rotation_rad.abs() < 1e-12);

    let mut arrows = wall();
    arrows.style.mark = DimensionMark::Arrow;
    let drawing = arrows.drawing();
    assert_eq!(drawing.lines.len(), 3);
    assert_eq!(drawing.fills.len(), 2);
    assert!(
        close(drawing.fills[0][0], [0.0, -1000.0]),
        "the tip at the extension line"
    );
    assert!(drawing.fills[0][1][0] > 0.0, "pointing out of the line");
}

#[test]
fn a_text_on_the_line_breaks_it_and_below_goes_under() {
    let mut on = wall();
    on.style.text_place = DimensionTextPlace::On;
    let drawing = on.drawing();
    // Two extension lines, the line in two pieces, two ticks.
    assert_eq!(drawing.lines.len(), 6);
    assert!(close(drawing.text.anchor_mm, [1750.0, -1000.0]));
    let left = &drawing.lines[2];
    let right = &drawing.lines[3];
    assert!(close(left[0], [0.0, -1000.0]) && left[1][0] < 1750.0);
    assert!(right[0][0] > 1750.0 && close(right[1], [3500.0, -1000.0]));

    let mut below = wall();
    below.style.text_place = DimensionTextPlace::Below;
    let style = below.style;
    let under = -1000.0 - style.text_gap_mm - style.text_height_mm / 2.0;
    assert!(close(below.drawing().text.anchor_mm, [1750.0, under]));
}

#[test]
fn a_vertical_dimension_reads_from_the_right() {
    let dimension = LinearDimension::new(
        [0.0, 0.0],
        [0.0, 2600.0],
        [-800.0, 0.0],
        90.0,
        DimensionStyle::default(),
    );
    let text = dimension.drawing().text;
    assert_eq!(text.text, "2600");
    assert!((text.rotation_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    // Above a line read from the right is to its left.
    assert!(text.anchor_mm[0] < -800.0);
}

#[test]
fn six_grips_lie_where_peto_drew_them() {
    let dimension = wall();
    let at = |grip| dimension.grip(grip);
    assert!(close(at(DimensionGrip::First), [0.0, 0.0]));
    assert!(close(at(DimensionGrip::Second), [3500.0, 0.0]));
    assert!(close(at(DimensionGrip::FirstEnd), [0.0, -1000.0]));
    assert!(close(at(DimensionGrip::SecondEnd), [3500.0, -1000.0]));
    assert!(close(at(DimensionGrip::Line), [1750.0, -1000.0]));
    assert!(close(at(DimensionGrip::Text), dimension.text_middle()));
    assert_eq!(DimensionGrip::ALL.len(), 6);
}

#[test]
fn the_line_goes_toward_the_object_only_to_where_extension_lines_start() {
    let dimension = wall();
    let gap = dimension.style.extension_gap_mm;
    let away = dimension.with_grip_at(DimensionGrip::Line, [1900.0, -5000.0]);
    assert!(
        close(away.ends()[0], [0.0, -5000.0]),
        "away without limit, only across"
    );
    let text_before = dimension.text_middle();
    let text_after = away.text_middle();
    assert!((text_after[0] - text_before[0]).abs() < 1e-9);
    assert!(
        (text_after[1] - text_before[1] + 4000.0).abs() < 1e-9,
        "the text goes with it"
    );

    let toward = dimension.with_grip_at(DimensionGrip::Line, [1750.0, -10.0]);
    assert!(
        close(toward.ends()[0], [0.0, -gap]),
        "held where extension lines start"
    );
    let past = dimension.with_grip_at(DimensionGrip::Line, [1750.0, 2000.0]);
    assert!(close(past.ends()[0], [0.0, -gap]), "never past the object");

    // With the points at different heights the nearer one holds it.
    let mut stepped = wall();
    stepped.second_mm = [3500.0, -600.0];
    let held = stepped.with_grip_at(DimensionGrip::Line, [1750.0, 0.0]);
    assert!((held.ends()[0][1] - (-600.0 - gap)).abs() < 1e-9);
}

#[test]
fn ends_slide_along_the_line_and_points_move_freely_and_the_value_follows() {
    let dimension = wall();
    let slid = dimension.with_grip_at(DimensionGrip::FirstEnd, [-500.0, -3000.0]);
    assert!(close(slid.first_mm, [-500.0, 0.0]), "only along the line");
    assert!(close(slid.line_mm, dimension.line_mm));
    assert_eq!(slid.text(), "4000");
    let slid = dimension.with_grip_at(DimensionGrip::SecondEnd, [3000.0, -900.0]);
    assert!(close(slid.second_mm, [3000.0, 0.0]));
    assert_eq!(slid.text(), "3000");

    let moved = dimension.with_grip_at(DimensionGrip::First, [-500.0, -300.0]);
    assert!(close(moved.first_mm, [-500.0, -300.0]));
    assert_eq!(moved.text(), "4000");
    let gap = moved.style.extension_gap_mm;
    let extension = &moved.drawing().lines[0];
    assert!(
        close(extension[0], [-500.0, -300.0 - gap]),
        "a shorter extension line"
    );
    assert!(close(moved.ends()[0], [-500.0, -1000.0]), "the line stays");
}

#[test]
fn the_text_moves_only_along_the_line() {
    let dimension = wall();
    let before = dimension.text_middle();
    let moved = dimension.with_grip_at(DimensionGrip::Text, [2000.0, 9999.0]);
    assert!((moved.text_shift_mm - 250.0).abs() < 1e-9);
    assert!(close(moved.text_middle(), [2000.0, before[1]]));
    // It keeps its place when the dimension grows.
    let grown = moved.with_grip_at(DimensionGrip::SecondEnd, [4500.0, -1000.0]);
    assert!((grown.text_middle()[0] - 2500.0).abs() < 1e-9);
}

#[test]
fn a_rotated_dimension_of_a_drawing_becomes_editable() {
    let detail = ObjectDetail::Dimension {
        dimension_type: 0,
        measurement: Some(3500.0),
        text_override: String::new(),
        points_mm: vec![
            (10, [3500.0, -1000.0]),
            (11, [1950.0, -900.0]),
            (13, [0.0, 0.0]),
            (14, [3500.0, 0.0]),
        ],
    };
    let dimension = LinearDimension::from_detail(&detail, DimensionStyle::default())
        .expect("a rotated dimension");
    assert!(dimension.angle_deg.abs() < 1e-9, "read left to right");
    assert_eq!(dimension.text(), "3500");
    assert!((dimension.text_shift_mm - 200.0).abs() < 1e-9);
    assert_eq!(dimension.style.text_place, DimensionTextPlace::Above);
    let longer = dimension.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    assert_eq!(longer.text(), "4200");

    // An aligned one runs along its points; an angular one is not linear.
    let aligned = ObjectDetail::Dimension {
        dimension_type: 1,
        measurement: None,
        text_override: "<>".into(),
        points_mm: vec![
            (10, [-600.0, 800.0]),
            (13, [0.0, 0.0]),
            (14, [3000.0, 4000.0]),
        ],
    };
    let aligned =
        LinearDimension::from_detail(&aligned, DimensionStyle::default()).expect("aligned");
    assert_eq!(aligned.text(), "5000");
    let angular = ObjectDetail::Dimension {
        dimension_type: 2,
        measurement: Some(90.0),
        text_override: String::new(),
        points_mm: vec![(10, [0.0, 0.0]), (13, [1.0, 0.0]), (14, [0.0, 1.0])],
    };
    assert!(LinearDimension::from_detail(&angular, DimensionStyle::default()).is_none());
}
