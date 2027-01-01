//! Cutting plans (topic cutting): the made parts of a material with stock()
//! laid on bars of stock lengths or on sheets, with the kerf between pieces,
//! the trimmed edges and what no stock holds. The 1D plans are worked by hand
//! in each test.

use ketchup_program::bom::bom;
use ketchup_program::cutting::{CuttingPlan, Layout, StockKind, cutting_table};
use ketchup_program::table::DecimalSeparator;
use std::collections::BTreeMap;

fn plans(source: &str) -> Vec<CuttingPlan> {
    let model = ketchup_program::evaluate("cutting.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    bom(&model).cutting
}

fn refused(source: &str) -> String {
    match ketchup_program::evaluate("cutting.star", source, &BTreeMap::new()) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => format!("{error:#}"),
    }
}

fn names(layout: &Layout) -> Vec<&str> {
    layout
        .pieces
        .iter()
        .map(|piece| piece.part.as_str())
        .collect()
}

/// A bar along x of `section` (width, height) and `length`.
fn bar(name: &str, length: f64, section: (f64, f64), y: f64) -> String {
    format!(
        "member(\"{name}\", (0, {y}, 0), ({length}, {y}, 0), ({}, {}), material = \"KVH\")\n",
        section.0, section.1
    )
}

#[test]
fn bars_are_cut_longest_first_into_the_fullest_bar_that_still_holds_the_piece() {
    let mut source = "bar_stock(\"KVH\", [3000, 6000], kerf = 4)\n".to_owned();
    for (index, length) in [1000.0, 2500.0, 1000.0, 3200.0, 1000.0, 2500.0, 7000.0]
        .into_iter()
        .enumerate()
    {
        source += &bar(
            &format!("s{index}"),
            length,
            (60.0, 120.0),
            200.0 * index as f64,
        );
    }
    source += &bar("rail", 2000.0, (60.0, 200.0), 5000.0);
    let plans = plans(&source);
    assert_eq!(plans.len(), 2, "one plan per cross-section: {plans:#?}");
    // Sections sort by their keys: 120 x 60 before 200 x 60.
    let studs = &plans[0];
    assert_eq!(studs.kind, StockKind::Lengths);
    assert_eq!(studs.section_mm, [120.0, 60.0]);
    // 3200 opens bar 1 (3200); 2500 joins it (3200 + 4 + 2500 = 5704 <= 6000);
    // the second 2500 opens bar 2; each 1000 fits bar 1 no more (6708), so bar
    // 2 takes all three: 2500 + 3 x (4 + 1000) = 5512.
    assert_eq!(studs.layouts.len(), 2);
    assert_eq!(names(&studs.layouts[0]), ["s3", "s1"]);
    assert_eq!(names(&studs.layouts[1]), ["s5", "s0", "s2", "s4"]);
    assert_eq!(studs.layouts[0].stock_mm, [6000.0]);
    assert_eq!(studs.layouts[0].pieces[1].at_mm, [3204.0]);
    // 6000 - (3200 + 4 + 2500 + 4) = 292 left after the cut behind the last piece.
    assert_eq!(studs.layouts[0].offcut_mm, Some(292.0));
    assert_eq!(studs.layouts[1].offcut_mm, Some(484.0));
    assert_eq!(studs.layouts[0].used_percent, 95.0);
    assert_eq!(studs.layouts[1].used_percent, 91.7);
    // 11200 of 12000 mm.
    assert_eq!(studs.used_percent, 93.3);
    assert_eq!(studs.stock.len(), 1);
    assert_eq!(
        (studs.stock[0].size_mm.clone(), studs.stock[0].count),
        (vec![6000.0], 2)
    );
    assert_eq!(studs.unplaced.len(), 1);
    assert_eq!(studs.unplaced[0].part, "s6");
    assert!(
        studs.unplaced[0]
            .reason
            .contains("longer than the longest stock length 6000")
    );
    // A bar of 2000 is cut from the shorter stock length.
    let rail = &plans[1];
    assert_eq!(rail.layouts.len(), 1);
    assert_eq!(rail.layouts[0].stock_mm, [3000.0]);
    assert_eq!(rail.layouts[0].offcut_mm, Some(996.0));
}

/// Review 2026-10-29 PG-64: bars were packed on the longest stock length and only then
/// shortened, so 7 x 2 900 on [3 000, 13 000] took 2 x 13 m (78 %) where 3 m bars waste
/// least. Each bar is now the stock length its pieces fill best.
#[test]
fn each_bar_is_the_stock_length_its_pieces_fill_best() {
    let mut source = "bar_stock(\"KVH\", [3000, 13000], kerf = 4)\n".to_owned();
    for index in 0..7 {
        source += &bar(
            &format!("s{index}"),
            2900.0,
            (60.0, 120.0),
            200.0 * f64::from(index),
        );
    }
    // A 13 m bar takes 4 x 2 900 and three kerfs, 11 612 of 13 000.
    source += "bar_stock(\"BSH\", [3000, 13000], kerf = 4)\n";
    for index in 0..4 {
        source += &format!(
            "member(\"r{index}\", (0, {y}, 0), (2900, {y}, 0), (60, 200), material = \"BSH\")\n",
            y = 3000 + 200 * index
        );
    }
    source += "member(\"long\", (0, 4000, 0), (9000, 4000, 0), (60, 200), material = \"BSH\")\n";
    let plans = plans(&source);
    let kvh = plans.iter().find(|plan| plan.material == "KVH").unwrap();
    assert!(
        kvh.layouts
            .iter()
            .all(|layout| layout.stock_mm == [3000.0] && layout.pieces.len() == 1),
        "{kvh:#?}"
    );
    assert_eq!(kvh.layouts.len(), 7);
    assert_eq!(kvh.used_percent, 96.7);
    // 9 000 + 4 + 2 900 + 4 is 11 908 of one 13 m bar (91.6 %) and the other three
    // take a 3 m bar each (96.7 %), where 9 000 alone on 13 m is 69 %.
    let bsh = plans.iter().find(|plan| plan.material == "BSH").unwrap();
    assert_eq!(bsh.layouts.len(), 4, "{bsh:#?}");
    assert_eq!(bsh.layouts[0].stock_mm, [13000.0]);
    assert_eq!(names(&bsh.layouts[0]), ["long", "r0"]);
    assert!(
        bsh.layouts[1..]
            .iter()
            .all(|layout| layout.stock_mm == [3000.0])
    );
}

#[test]
fn trim_comes_off_each_end_of_a_bar_before_the_first_piece() {
    let mut source = "bar_stock(\"KVH\", [4000], kerf = 5, trim = 10)\n".to_owned();
    source += &bar("a", 1990.0, (60.0, 120.0), 0.0);
    source += &bar("b", 1985.0, (60.0, 120.0), 200.0);
    source += &bar("c", 1986.0, (60.0, 120.0), 400.0);
    let plans = plans(&source);
    // 3980 usable: 1986 does not join a (3981); 1985 fits both bars and goes
    // to the fuller one, a's, exactly: 1990 + 5 + 1985 = 3980.
    assert_eq!(plans[0].layouts.len(), 2, "{plans:#?}");
    assert_eq!(names(&plans[0].layouts[0]), ["a", "b"]);
    assert_eq!(names(&plans[0].layouts[1]), ["c"]);
    assert_eq!(plans[0].layouts[0].offcut_mm, Some(0.0));
    assert_eq!(plans[0].layouts[0].pieces[0].at_mm, [10.0]);
    assert_eq!(plans[0].layouts[0].pieces[1].at_mm, [2005.0]);
}

/// A piece as long as a stock bar, or longer than the bar less its trim at both
/// ends, keeps the bar's factory end at its start and is cut to length at most,
/// as a sheet piece keeps the sheet's factory edge: a 3 000 mm piece on 3 000 mm
/// bars trimmed 10 was not planned, 3 000 against 2 980 usable.
#[test]
fn a_piece_as_long_as_a_bar_keeps_its_factory_ends() {
    let mut source = "bar_stock(\"KVH\", [3000], kerf = 4, trim = 10)\n".to_owned();
    source += &bar("whole", 3000.0, (60.0, 120.0), 0.0);
    source += &bar("near", 2990.0, (60.0, 120.0), 200.0);
    source += &bar("short", 1000.0, (60.0, 120.0), 400.0);
    source += &bar("long", 3001.0, (60.0, 120.0), 600.0);
    let plan = &plans(&source)[0];
    let bar_of = |part: &str| {
        plan.layouts
            .iter()
            .find(|layout| names(layout).contains(&part))
            .unwrap_or_else(|| panic!("{part} not laid out: {plan:#?}"))
    };
    let whole = bar_of("whole");
    assert_eq!(names(whole), ["whole"], "{plan:#?}");
    assert_eq!(whole.stock_mm, [3000.0]);
    assert_eq!(whole.pieces[0].at_mm, [0.0]);
    assert_eq!(whole.used_percent, 100.0);
    assert_eq!(whole.offcut_mm, Some(0.0));
    let near = bar_of("near");
    assert_eq!(names(near), ["near"], "{plan:#?}");
    assert_eq!(near.pieces[0].at_mm, [0.0]);
    // A piece the trimmed bar holds is still cut inside the trim.
    let short = bar_of("short");
    assert_eq!(short.pieces[0].at_mm, [10.0]);
    assert_eq!(plan.layouts.len(), 3, "{plan:#?}");
    assert_eq!(plan.unplaced.len(), 1, "{plan:#?}");
    assert_eq!(plan.unplaced[0].part, "long");
    assert!(
        plan.unplaced[0]
            .reason
            .contains("3001 mm is longer than the longest stock length 3000 mm"),
        "{plan:#?}"
    );
}

/// Every piece lies inside the trimmed sheet, a kerf clear of the others.
fn assert_sheet_cuttable(layout: &Layout, kerf: f64, trim: f64) {
    let [length, width] = [layout.stock_mm[0], layout.stock_mm[1]];
    for (index, piece) in layout.pieces.iter().enumerate() {
        let [x, y] = [piece.at_mm[0], piece.at_mm[1]];
        let [l, w] = [piece.size_mm[0], piece.size_mm[1]];
        assert!(x >= trim - 1e-6 && y >= trim - 1e-6, "{piece:?}");
        assert!(
            x + l <= length - trim + 1e-6 && y + w <= width - trim + 1e-6,
            "{piece:?} on {length} x {width}"
        );
        for other in &layout.pieces[index + 1..] {
            let [ox, oy] = [other.at_mm[0], other.at_mm[1]];
            let [ol, ow] = [other.size_mm[0], other.size_mm[1]];
            let apart = x + l + kerf <= ox + 1e-6
                || ox + ol + kerf <= x + 1e-6
                || y + w + kerf <= oy + 1e-6
                || oy + ow + kerf <= y + 1e-6;
            assert!(apart, "{piece:?} and {other:?} are less than a kerf apart");
        }
    }
}

#[test]
fn sheets_take_the_pieces_with_kerf_and_trim_and_shrink_to_the_smallest_stock_that_holds_them() {
    let mut source =
        "sheet_stock(\"OSB\", [(2500, 1250), (1250, 1250)], kerf = 4, trim = 10)\n".to_owned();
    // 2 x 1204 = 2408 along and 2 x 604 = 1208 across fit 2484 x 1234: four a sheet.
    for index in 0..5 {
        source += &format!(
            "board(\"p{index}\", (1200, 600, 18), at = (0, 0, {}), material = \"OSB\")\n",
            30 * index
        );
    }
    source += "board(\"thin\", (800, 300, 12), at = (0, 0, 500), material = \"OSB\")\n";
    source += "board(\"big\", (2600, 1000, 18), at = (0, 0, 600), material = \"OSB\")\n";
    let plans = plans(&source);
    assert_eq!(plans.len(), 2, "one plan per thickness: {plans:#?}");
    let thin = &plans[0];
    assert_eq!(thin.section_mm, [12.0]);
    assert_eq!(thin.layouts[0].stock_mm, [1250.0, 1250.0]);
    let thick = &plans[1];
    assert_eq!(thick.kind, StockKind::Sheets);
    assert_eq!(thick.layouts.len(), 2);
    assert_eq!(thick.layouts[0].pieces.len(), 4);
    assert_eq!(thick.layouts[0].stock_mm, [2500.0, 1250.0]);
    // 4 x 0.72 of 3.125 m2.
    assert_eq!(thick.layouts[0].used_percent, 92.2);
    // The fifth piece alone fits the smaller sheet.
    assert_eq!(thick.layouts[1].stock_mm, [1250.0, 1250.0]);
    for layout in plans.iter().flat_map(|plan| &plan.layouts) {
        assert_sheet_cuttable(layout, 4.0, 10.0);
    }
    assert_eq!(thick.unplaced.len(), 1);
    assert_eq!(thick.unplaced[0].part, "big");
    assert!(
        thick.unplaced[0]
            .reason
            .contains("does not fit any stock sheet less its trim: 2500 x 1250, 1250 x 1250 mm"),
        "{:?}",
        thick.unplaced
    );
}

/// Review 2026-10-31 PG-80: a sheet was opened on the stock size of the
/// largest area alone, so a 2 900 x 900 piece that fits a 3 000 x 1 000 sheet
/// was "not fitting the largest sheet 2 500 x 1 250" and quoted as a blank.
#[test]
fn a_piece_opens_a_sheet_of_any_stock_size_it_fits() {
    let source = "sheet_stock(\"OSB\", [(2500, 1250), (3000, 1000)], kerf = 4, trim = 10)\n\
                  board(\"long\", (2900, 900, 18), material = \"OSB\")\n\
                  board(\"small\", (600, 400, 18), at = (0, 0, 30), material = \"OSB\")\n";
    let plans = plans(source);
    let plan = &plans[0];
    assert!(plan.unplaced.is_empty(), "{plan:#?}");
    let long = plan
        .layouts
        .iter()
        .find(|layout| names(layout).contains(&"long"))
        .unwrap();
    assert_eq!(long.stock_mm, [3000.0, 1000.0]);
    for layout in &plan.layouts {
        assert_sheet_cuttable(layout, 4.0, 10.0);
    }
}

/// Review 2026-10-31 PG-81: a sheet keeping a factory edge took only pieces
/// spanning it too, so one 2 490 x 600 piece and four of 550 x 550 on a
/// 2 500 x 1 250 sheet trimmed 10 took two sheets where one holds them all.
/// The other pieces go on its trimmed part.
#[test]
fn a_sheet_keeping_a_factory_edge_takes_other_pieces_inside_its_trim() {
    let mut source = "sheet_stock(\"OSB\", [(2500, 1250)], kerf = 4, trim = 10)\n\
                      board(\"long\", (2490, 600, 18), material = \"OSB\")\n"
        .to_owned();
    for index in 0..4 {
        source += &format!(
            "board(\"s{index}\", (550, 550, 18), at = (0, 0, {}), material = \"OSB\")\n",
            30 * (index + 1)
        );
    }
    let plans = plans(&source);
    let plan = &plans[0];
    assert!(plan.unplaced.is_empty(), "{plan:#?}");
    assert_eq!(plan.layouts.len(), 1, "{plan:#?}");
    assert_eq!(plan.layouts[0].pieces.len(), 5);
    assert_cuttable_keeping_factory_edges(&plan.layouts[0], 4.0, 10.0);
}

/// Review 2026-11-01 PG-102: a piece inside the trim, laid before a second
/// piece spanning the sheet, took the factory edge from the whole rest of
/// the sheet, so 2 500 x 600, 800 x 500 and 2 500 x 120 took two sheets
/// where one holds them. Review 2026-11-02 PG-102 (rest): with a narrower
/// second size of the same length they still took two or three sheets, each
/// piece keeping the edge opening the smallest it spans.
#[test]
fn a_piece_inside_the_trim_leaves_the_factory_edge_to_the_pieces_spanning_the_sheet() {
    for sizes in [
        "[(2500, 1250)]",
        "[(2500, 1250), (2500, 625)]",
        "[(2500, 900), (2500, 1250)]",
        "[(2500, 1250), (2500, 750)]",
        "[(2510, 1250), (2500, 1250)]",
        "[(2500, 1250), (2800, 2070)]",
    ] {
        let source = format!(
            "sheet_stock(\"OSB\", {sizes}, kerf = 4, trim = 10)\n\
             board(\"wide\", (2500, 600, 18), material = \"OSB\")\n\
             board(\"panel\", (800, 500, 18), at = (0, 0, 30), material = \"OSB\")\n\
             board(\"strip\", (2500, 120, 18), at = (0, 0, 60), material = \"OSB\")\n"
        );
        let plans = plans(&source);
        let plan = &plans[0];
        assert!(plan.unplaced.is_empty(), "{sizes}: {plan:#?}");
        assert_eq!(plan.layouts.len(), 1, "{sizes}: {plan:#?}");
        assert_eq!(
            plan.layouts[0].stock_mm,
            [2500.0, 1250.0],
            "{sizes}: {plan:#?}"
        );
        assert_cuttable_keeping_factory_edges(&plan.layouts[0], 4.0, 10.0);
    }
}

/// Review 2026-11-03 PG-143 / 2026-11-08 PG-244: a piece the size of a stock sheet
/// opened the larger size it fits trimmed, and the sheet could not shrink back as the
/// piece lay inside the trim: two 2 500 x 1 250 panels took two 2 800 x 1 250 sheets
/// (7.0 m² for 6.25 m², +12 % in the quote). A piece that is a whole sheet takes one.
#[test]
fn a_piece_the_size_of_a_stock_sheet_takes_that_sheet_not_a_larger_one() {
    for sizes in [
        "[(2500, 1250), (2800, 1250)]",
        "[(2800, 1250), (2500, 1250)]",
    ] {
        let source = format!(
            "sheet_stock(\"OSB\", {sizes}, kerf = 4, trim = 10)\n\
             board(\"a\", (2500, 1250, 18), material = \"OSB\")\n\
             board(\"b\", (2500, 1250, 18), at = (0, 0, 30), material = \"OSB\")\n"
        );
        let plans = plans(&source);
        let plan = &plans[0];
        assert!(plan.unplaced.is_empty(), "{sizes}: {plan:#?}");
        assert_eq!(plan.layouts.len(), 2, "{sizes}: {plan:#?}");
        for layout in &plan.layouts {
            assert_eq!(layout.stock_mm, [2500.0, 1250.0], "{sizes}: {plan:#?}");
            assert_cuttable_keeping_factory_edges(layout, 4.0, 10.0);
        }
    }
}

#[test]
fn many_sheet_pieces_stay_cuttable_and_never_overlap() {
    let mut source = "sheet_stock(\"MDF\", [(2800, 2070)], kerf = 3.2, trim = 8)\n".to_owned();
    let mut index = 0;
    for (l, w, count) in [
        (720.0, 560.0, 9),
        (560.0, 300.0, 14),
        (1800.0, 400.0, 5),
        (450.0, 450.0, 7),
    ] {
        for _ in 0..count {
            source += &format!(
                "board(\"m{index}\", ({l}, {w}, 19), at = (0, 0, {}), material = \"MDF\")\n",
                25 * index
            );
            index += 1;
        }
    }
    let plans = plans(&source);
    let placed: usize = plans[0]
        .layouts
        .iter()
        .map(|layout| layout.pieces.len())
        .sum();
    assert_eq!(placed, index, "{plans:#?}");
    assert!(plans[0].unplaced.is_empty());
    for layout in &plans[0].layouts {
        assert_sheet_cuttable(layout, 3.2, 8.0);
    }
    // 11.0 m2 of pieces on 5.796 m2 sheets: two would need 95 %.
    assert_eq!(plans[0].layouts.len(), 3, "{plans:#?}");
}

/// Review 2026-11-02 PG-125: the blank of a profile is the smallest rectangle
/// around it (PG-101), which may lie turned; a part whose grain runs in the
/// profile's plane had its grain follow that turned rectangle, so the board
/// cut along the sheet's grain did not have it where the part names it. Such
/// a blank stays square to the grain; a grain along the extrusion (or none)
/// leaves it free to turn.
#[test]
fn a_blank_keeps_the_grain_the_part_names_in_its_profile_plane() {
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let corner = |x: f64, y: f64| format!("({}, {})", x * c - y * s, x * s + y * c);
    let profile = format!(
        "[{}, {}, {}, {}]",
        corner(0.0, 0.0),
        corner(1000.0, 0.0),
        corner(1000.0, 300.0),
        corner(0.0, 300.0)
    );
    let blank = |grain: &str| {
        let source = format!(
            "extrude('panel', profile = {profile}, distance = 18, material = 'OSB'{grain})\n"
        );
        let model = ketchup_program::evaluate("cutting.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        bom(&model).cut_list[0].dimensions_mm
    };
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.01);
    for grain in ["", ", attributes = {'material:axis': 'z'}"] {
        assert!(
            near(blank(grain), [1000.0, 300.0, 18.0]),
            "{grain}: {:?}",
            blank(grain)
        );
    }
    for axis in ["x", "y"] {
        let box_ = [1000.0 * c + 300.0 * s, 1000.0 * s + 300.0 * c, 18.0];
        let named = blank(&format!(", attributes = {{'material:axis': '{axis}'}}"));
        assert!(near(named, box_), "{axis}: {named:?}");
    }
}

/// Review 2026-11-04 PG-143: any plain attribute whose value was "x" or "y"
/// kept the box of a turned profile as its blank. A rafter at 46° tagged
/// `grid='X'` became a blank of 2975 x 2879 x 60 instead of 4000 x 140 x 60,
/// and the cutting plan bought a 6 m lath at 2 %. Only the grain, or the
/// attribute its sheet stock keeps along the sheet, ties the blank.
#[test]
fn an_unrelated_attribute_does_not_keep_the_box_of_a_sloping_rafter() {
    let (c, s) = (46f64.to_radians().cos(), 46f64.to_radians().sin());
    let corner = |x: f64, y: f64| format!("({}, {})", x * c - y * s, x * s + y * c);
    let profile = format!(
        "[{}, {}, {}, {}]",
        corner(0.0, 0.0),
        corner(4000.0, 0.0),
        corner(4000.0, 140.0),
        corner(0.0, 140.0)
    );
    let plan = |attributes: &str, stock: &str| {
        let source = format!(
            "extrude('rafter', profile = {profile}, distance = 60, material = 'C24'{attributes})\n{stock}\n"
        );
        let model = ketchup_program::evaluate("cutting.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        let bom = bom(&model);
        (bom.cut_list[0].dimensions_mm, bom.cutting)
    };
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.01);
    for attributes in [
        "",
        ", attributes = {'grid': 'X'}",
        ", attributes = {'axis': 'y'}",
    ] {
        let (blank, cutting) = plan(attributes, "bar_stock('C24', [6000])");
        assert!(
            near(blank, [4000.0, 140.0, 60.0]),
            "{attributes}: {blank:?}"
        );
        // The section of a turned profile carries the rounding of its turn,
        // which differs between platforms' sin and cos.
        let section = &cutting[0].section_mm;
        assert!(
            section.len() == 2 && near([section[0], section[1], 0.0], [140.0, 60.0, 0.0]),
            "{attributes}: {cutting:#?}"
        );
    }
    // The attribute a sheet stock keeps along its sheets still ties the blank.
    let (blank, _) = plan(
        ", attributes = {'fibre': 'x'}",
        "stock('C24', sheets = [(5000, 5000)], along = 'fibre')",
    );
    // Its box, longest side first.
    let box_ = [4000.0 * s + 140.0 * c, 4000.0 * c + 140.0 * s, 60.0];
    assert!(near(blank, box_), "{blank:?}");
}

#[test]
fn grain_keeps_a_part_along_the_sheet_and_refuses_what_cannot_lie_that_way() {
    let source = "sheet_stock(\"OSB\", [(2500, 1250)], kerf = 4, trim = 10, grain = True)
board(\"along\", (600, 1200, 18), material = \"OSB\", grain = \"y\")
board(\"across\", (1200, 600, 18), at = (0, 0, 30), material = \"OSB\", grain = \"y\")
board(\"free\", (500, 400, 18), at = (0, 0, 60), material = \"OSB\")
board(\"flat\", (500, 400, 18), at = (0, 0, 90), material = \"OSB\", grain = \"z\")
board(\"wide\", (1240, 2400, 18), at = (0, 0, 120), material = \"OSB\", grain = \"x\")
";
    let plans = plans(source);
    let plan = &plans[0];
    let piece = |name: &str| {
        plan.layouts
            .iter()
            .flat_map(|layout| &layout.pieces)
            .find(|piece| piece.part == name)
            .unwrap_or_else(|| panic!("{name}: {plan:#?}"))
    };
    // Its grain (y, 1200) is its length: it lies along the sheet.
    assert_eq!(
        (piece("along").size_mm.clone(), piece("along").turned),
        (vec![1200.0, 600.0], false)
    );
    // Its grain (y, 600) is its width: it lies turned, 600 along the sheet.
    assert_eq!(
        (piece("across").size_mm.clone(), piece("across").turned),
        (vec![600.0, 1200.0], true)
    );
    piece("free");
    let unplaced: BTreeMap<&str, &str> = plan
        .unplaced
        .iter()
        .map(|piece| (piece.part.as_str(), piece.reason.as_str()))
        .collect();
    assert!(
        unplaced["flat"].contains("runs through its thickness"),
        "{unplaced:?}"
    );
    // 2400 across a 1250 sheet: it would fit only turned against its grain.
    assert!(
        unplaced["wide"].contains("laid with its grain along the sheet"),
        "{unplaced:?}"
    );
    for layout in &plan.layouts {
        assert_sheet_cuttable(layout, 4.0, 10.0);
    }
}

#[test]
fn parts_of_a_material_without_stock_are_not_planned() {
    let source = "bar_stock(\"KVH\", [5000], kerf = 4)
member(\"stud\", (0, 0, 0), (2400, 0, 0), (60, 120), material = \"KVH\")
member(\"post\", (0, 300, 0), (2400, 300, 0), (100, 100), material = \"BSH\")
";
    let plans = plans(source);
    assert_eq!(plans.len(), 1);
    assert_eq!(names(&plans[0].layouts[0]), ["stud"]);
}

#[test]
fn the_cutting_table_lists_every_piece_on_its_stock_then_what_did_not_fit() {
    let mut source = "bar_stock(\"KVH\", [6000], kerf = 4)\n".to_owned();
    source += &bar("a", 2500.0, (60.0, 120.0), 0.0);
    source += &bar("b", 6500.0, (60.0, 120.0), 200.0);
    let table = cutting_table(&plans(&source));
    assert_eq!(
        table
            .csv(DecimalSeparator::Comma)
            .lines()
            .collect::<Vec<_>>(),
        [
            "\u{feff}material;kind;section_mm;stock_no;stock_mm;part;at_mm;size_mm;turned;used_percent;offcut_mm;note",
            "KVH;lengths;120 x 60;1;6000;a;0;2500;;41,7;3496;",
            "KVH;lengths;120 x 60;;;b;;;;;;not planned: 6500 mm is longer than the longest stock length 6000 mm",
        ]
    );
}

#[test]
fn stock_refuses_what_cannot_be_cut() {
    for (source, message) in [
        ("stock(\"\", lengths = [5000])", "name the material"),
        ("stock(\"KVH\")", "give either lengths= or sheets="),
        (
            "stock(\"KVH\", lengths = [5000], sheets = [(2500, 1250)])",
            "give either lengths= or sheets=",
        ),
        ("stock(\"KVH\", lengths = [])", "at least one size"),
        (
            "stock(\"KVH\", lengths = [5000], kerf = -1)",
            "kerf must be zero or more",
        ),
        (
            "stock(\"KVH\", lengths = [15], trim = 10)",
            "longer than twice the trim",
        ),
        (
            "stock(\"KVH\", lengths = [5000], along = \"grain\")",
            "along= applies to sheets",
        ),
    ] {
        let error = refused(source);
        assert!(error.contains(message), "{source}: {error}");
    }
}

/// Review 2026-10-31 P3: a second stock() of a material silently replaced the first.
#[test]
fn a_second_stock_of_a_material_is_refused() {
    let error = refused(
        "bar_stock(\"KVH\", [5000])\n\
         sheet_stock(\"KVH\", [(2500, 1250)])\n",
    );
    assert!(error.contains("stock given before"), "{error}");
    assert!(error.contains("one stock"), "{error}");
}

/// Review 2026-10-31 P3: bars were filled one at a time, each the fullest it
/// could be, so 2 x 1 500 and 3 x 1 000 on [3 000, 5 000] with a 4 mm kerf took
/// three 3 m bars (9 m) where a 5 m bar of 1 500 + 1 500 + 1 000 and a 3 m bar
/// of 1 000 + 1 000 take 8 m.
#[test]
fn bars_take_the_least_stock_length_the_pieces_fit() {
    let mut source = "bar_stock(\"KVH\", [3000, 5000], kerf = 4)\n".to_owned();
    for (index, length) in [1500.0, 1500.0, 1000.0, 1000.0, 1000.0]
        .into_iter()
        .enumerate()
    {
        source += &bar(
            &format!("s{index}"),
            length,
            (60.0, 120.0),
            200.0 * index as f64,
        );
    }
    let plans = plans(&source);
    let bought: f64 = plans[0]
        .layouts
        .iter()
        .map(|layout| layout.stock_mm[0])
        .sum();
    assert_eq!(bought, 8000.0, "{:#?}", plans[0].layouts);
    assert!(plans[0].unplaced.is_empty());
    for layout in &plans[0].layouts {
        let used: f64 = layout
            .pieces
            .iter()
            .map(|piece| piece.size_mm[0])
            .sum::<f64>()
            + 4.0 * (layout.pieces.len() - 1) as f64;
        assert!(used <= layout.stock_mm[0], "{layout:#?}");
    }
}

/// Review 2026-10-31 P3: a piece the cutting plan could not lay out was listed
/// in the plan alone; the report had no issue for it.
#[test]
fn a_piece_no_stock_holds_is_an_issue_of_the_report() {
    let mut source = "bar_stock(\"KVH\", [6000], kerf = 4)\n".to_owned();
    source += &bar("a", 2500.0, (60.0, 120.0), 0.0);
    source += &bar("b", 6500.0, (60.0, 120.0), 200.0);
    let (_, report) = ketchup_program::run("cutting.star", &source, &BTreeMap::new()).unwrap();
    let issue = report
        .issues
        .iter()
        .find(|issue| issue.kind == "cutting_unplaced")
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert_eq!(issue.parts, ["b"]);
    assert!(issue.message.contains("6500 mm is longer"), "{issue:?}");
}

/// Review run 2040: a bar no stock holds exited 0, and neither the summary of the
/// command line nor the calculation said that anything was wrong.
#[test]
fn the_command_line_tells_a_piece_no_stock_holds_from_a_pass() {
    for (stock, length, code, verdict) in [
        ("bar_stock('KVH', [6000])\n", 6500.0, 1, Some("fail")),
        ("bar_stock('KVH', [6000])\n", 6000.0, 0, Some("pass")),
        ("", 6500.0, 0, None),
    ] {
        let source = format!("{stock}{}", bar("stud", length, (60.0, 120.0), 0.0));
        let file = std::env::temp_dir().join(format!(
            "ketchup-stock-exit-{}-{length}-{code}.star",
            std::process::id()
        ));
        std::fs::write(&file, &source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
            .arg("check")
            .arg(&file)
            .arg("--summary")
            .output()
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(output.status.code(), Some(code), "{source}{output:?}");
        let summary: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let cutting = &summary["cutting"];
        assert_eq!(cutting["verdict"].as_str(), verdict, "{summary:#}");
        if code == 1 {
            let named = serde_json::json!({"count": 1, "parts": ["stud"]});
            assert_eq!(cutting["unplaced"], named, "{summary:#}");
        }
        // The calculation gives the same code and does not blame the statics.
        let (_, report) = ketchup_program::run("stock.star", &source, &BTreeMap::new()).unwrap();
        let page = ketchup_program::calculation::document(
            "stock.star",
            &report,
            ketchup_program::calculation::Language::from_code("sk").unwrap(),
        );
        assert!(
            page.contains(&format!("(návratový kód {code})")),
            "{source}"
        );
        assert_eq!(page.contains("(stock())"), code == 1, "{source}");
        assert!(!page.contains("niektorý prvok alebo spoj nevyhovuje"));
    }
}

/// Review run 2049: a beam laid out twice, once for each of its representations,
/// exited 0 with the verdict "pass".
#[test]
fn the_command_line_tells_a_piece_cut_twice_for_one_thing_from_a_pass() {
    let beam =
        |tag: &str| format!("box('{tag}', (2000, 100, 200), material = 'KVH', tags = ['{tag}'])\n");
    let both = format!(
        "bar_stock('KVH', [6000])\n{}{}alternatives(['simple', 'detailed'])\n",
        beam("simple"),
        beam("detailed")
    );
    let one = format!("{both}production(tags = ['detailed'])\n");
    for (source, code, verdict) in [(both, 3, "not_verified"), (one, 0, "pass")] {
        let file = std::env::temp_dir().join(format!(
            "ketchup-twice-exit-{}-{code}.star",
            std::process::id()
        ));
        std::fs::write(&file, &source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
            .arg("check")
            .arg(&file)
            .arg("--summary")
            .output()
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(output.status.code(), Some(code), "{source}{output:?}");
        let summary: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(summary["cutting"]["verdict"], verdict, "{summary:#}");
        let twice = match code {
            3 => serde_json::json!({"count": 2, "parts": ["detailed", "simple"]}),
            _ => serde_json::Value::Null,
        };
        assert_eq!(summary["cutting"]["counted_twice"], twice, "{summary:#}");
        let (_, report) = ketchup_program::run("twice.star", &source, &BTreeMap::new()).unwrap();
        let page = ketchup_program::calculation::document(
            "twice.star",
            &report,
            ketchup_program::calculation::Language::from_code("sk").unwrap(),
        );
        assert_eq!(page.contains("(alternatives())"), code == 3, "{source}");
    }
}

/// A wall framed at 625 with OSB boards 1250 x 2500, grain up, on the
/// documented stock with its default kerf 4 and trim 10.
fn sheathed_wall(length: f64, height: f64, openings: &str) -> String {
    format!(
        "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), {length}, height = {height},\n\
         layers = [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625}},\n\
                   {{'name': 'osb', 'thickness': 15, 'material': 'OSB', 'sheet': (1250, 2500), 'grain': 'v'}}],\n\
         openings = [{openings}])\n\
         sheet_stock('OSB', [(2500, 1250)], grain = True)\n"
    )
}

/// Every piece lies on its sheet a kerf clear of the others and the trim
/// clear of the sheet's edges, except along a side it spans whole: a whole
/// board, or one only cut to length, keeps the factory edges there.
fn assert_cuttable_keeping_factory_edges(layout: &Layout, kerf: f64, trim: f64) {
    let stock = [layout.stock_mm[0], layout.stock_mm[1]];
    for (index, piece) in layout.pieces.iter().enumerate() {
        for axis in 0..2 {
            let (at, size) = (piece.at_mm[axis], piece.size_mm[axis]);
            if size > stock[axis] - 2.0 * trim + 1e-6 {
                assert!(at.abs() < 1e-6, "{piece:?}");
                assert!(size <= stock[axis] + 1e-6, "{piece:?} on {stock:?}");
            } else {
                assert!(at >= trim - 1e-6, "{piece:?}");
                assert!(
                    at + size <= stock[axis] - trim + 1e-6,
                    "{piece:?} on {stock:?}"
                );
            }
        }
        for other in &layout.pieces[index + 1..] {
            let apart = (0..2).any(|axis| {
                piece.at_mm[axis] + piece.size_mm[axis] + kerf <= other.at_mm[axis] + 1e-6
                    || other.at_mm[axis] + other.size_mm[axis] + kerf <= piece.at_mm[axis] + 1e-6
            });
            assert!(apart, "{piece:?} and {other:?} are less than a kerf apart");
        }
    }
}

/// Capability review runs 349 and 352: a buildup's sheathing came as
/// wall-high columns wider than any sheet and was all "not planned"; then,
/// laid from boards, the boards as long as the stock sheet still did not fit
/// it less its default trim. With "sheet" the layer is laid from boards with
/// their joints on stud centres, and the plan saws every one of them from the
/// documented stock, whole boards and boards cut only to length keeping the
/// factory edges.
#[test]
fn a_sheathed_buildup_is_cut_from_whole_sheets_with_joints_on_studs() {
    for (length, height, openings, window) in [
        (3000.0, 2500.0, "(1000, 800, 900, 1200)", 900.0 * 1200.0),
        (4000.0, 2500.0, "", 0.0),
        (2500.0, 2500.0, "", 0.0),
        (3000.0, 2400.0, "(1000, 800, 900, 1200)", 900.0 * 1200.0),
        // Review 2026-10-29 PG-63: a board longer than the sheet less its trim at both
        // ends, 2 481 to 2 499, was not planned; it keeps the factory edge at one end.
        (3000.0, 2490.0, "", 0.0),
        (2500.0, 2481.0, "(1000, 800, 900, 1200)", 900.0 * 1200.0),
    ] {
        let source = sheathed_wall(length, height, openings);
        let model = ketchup_program::evaluate("cutting.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        let osb = bom(&model)
            .cutting
            .into_iter()
            .find(|plan| plan.material == "OSB")
            .unwrap();
        assert_eq!(osb.unplaced, [], "{length}");
        let placed = osb
            .layouts
            .iter()
            .flat_map(|layout| &layout.pieces)
            .map(|piece| piece.size_mm[0] * piece.size_mm[1])
            .sum::<f64>();
        assert!(
            (placed - (length * height - window)).abs() < 1e-3,
            "{length}: {placed}"
        );
        for layout in &osb.layouts {
            assert_cuttable_keeping_factory_edges(layout, 4.0, 10.0);
        }
        // Each whole 1250 x 2500 board is one whole stock sheet.
        let whole = (length * height / (1250.0 * 2500.0)).floor();
        if height == 2500.0 && window == 0.0 {
            let full = osb
                .layouts
                .iter()
                .filter(|layout| layout.used_percent == 100.0)
                .count();
            assert_eq!(full as f64, whole, "{length}: {osb:#?}");
        }
        // Grain up the wall runs along the sheet's length: every piece lies
        // with its height on the wall along the sheet.
        for piece in osb.layouts.iter().flat_map(|layout| &layout.pieces) {
            let (min, max) = model.part(&piece.part).unwrap().world_bounds();
            assert!(
                (piece.size_mm[0] - (max[2] - min[2])).abs() < 1e-6,
                "{piece:?}"
            );
        }
        let studs = model
            .parts
            .iter()
            .filter(|part| part.name.starts_with("wall/frame/stud"))
            .map(|part| {
                let (min, max) = part.world_bounds();
                (min[0], max[0])
            })
            .collect::<Vec<_>>();
        let mut joints = Vec::new();
        for part in model
            .parts
            .iter()
            .filter(|part| part.name.starts_with("wall/osb"))
        {
            assert_eq!(part.attributes.get("grain").map(String::as_str), Some("y"));
            let (min, max) = part.world_bounds();
            assert!(max[0] - min[0] <= 1250.0 + 1e-6, "{}", part.name);
            joints.extend([min[0], max[0]]);
        }
        // A board edge that is not a panel end or an opening side sits on a
        // stud, the stud's centre on the joint.
        for u in joints {
            if u < 1.0 || u > length - 1.0 || (window > 0.0 && [1000.0, 1900.0].contains(&u)) {
                continue;
            }
            assert!(
                studs
                    .iter()
                    .any(|(low, high)| ((low + high) / 2.0 - u).abs() < 1e-6),
                "{length}: joint at u = {u} has no stud under it: {studs:?}"
            );
        }
    }
}

/// Review 2026-10-31 PG-84: build-up members named only their thickness axis,
/// so a 10 mm packer under a sill took its longer side in the plane as its
/// length, became a 140 x 10 section and bought a 3 m bar of its own; and
/// board() named none, so the thickness of a ripped strip was guessed. Each
/// member names its length axis, a board its thickness, and a packer shorter
/// than the stud is wide is a warning.
#[test]
fn members_name_their_length_and_boards_their_thickness() {
    let source = "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 2400, height = 2500,\n\
         layers = [{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 600}],\n\
         openings = [(1000, 130, 800, 1200)])\n\
         bar_stock('C24', [3000])\n\
         board('strip', (2000, 15, 18), at = (0, 0, 3000), material = 'OSB', thickness_axis = 'z')\n\
         board('panel', (600, 400, 18), at = (0, 0, 3100), material = 'OSB')\n\
         sheet_stock('OSB', [(2500, 1250)])\n";
    let (_, report) = ketchup_program::run("cutting.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let sections = |material: &str| {
        report
            .bom
            .cutting
            .iter()
            .filter(|plan| plan.material == material)
            .map(|plan| plan.section_mm.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sections("C24"),
        [vec![140.0, 60.0]],
        "{:#?}",
        report.bom.cutting
    );
    assert_eq!(sections("OSB"), [vec![18.0]], "{:#?}", report.bom.cutting);
    let packer = report
        .issues
        .iter()
        .find(|issue| issue.message.contains("10 mm long"))
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert_eq!(packer.severity, ketchup_program::Severity::Warning);
    assert!(
        packer
            .parts
            .iter()
            .all(|part| part.starts_with("wall/frame/stud")),
        "{packer:?}"
    );
    assert!(
        refused("board('b', (100, 100, 18), thickness_axis = 'w')\n")
            .contains("thickness_axis must be \"x\", \"y\" or \"z\"")
    );
}

/// Review 2026-11-01 PG-101: the sloping top plate of a 30° gable is a
/// parallelogram in the wall's plane, and its blank was its box in the wall's
/// axes, 3 000 x 1 801 x 140: the cutting plan made a 1 801 x 140 section of
/// it and the quote bought 0.975 m3 for 0.24 m3 of plates. A blank is the
/// smallest rectangle around the profile: 60 x 140 along the slope, as long
/// as the slope plus the plumb cut at the ridge. Review 2026-11-02 PG-121:
/// above 45° the long side lay nearer the wall's height than its length and
/// became the plate's width, 60 x 4 381 x 140 at 46°; the long side is the
/// length the part names, at any pitch.
#[test]
fn a_sloping_plate_is_cut_from_the_smallest_rectangle_around_it() {
    for pitch in [30f64, 46.0, 60.0] {
        let rise = 3000.0 * pitch.to_radians().tan();
        let source = format!(
            "buildup('gable', (0, 0, 0), (1, 0, 0), (0, 0, 1), 6000,\n\
             layers = [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 600}}],\n\
             top = [(0, 2600), (3000, {}), (6000, 2600)])\n\
             bar_stock('C24', [9000])\n",
            2600.0 + rise
        );
        let model = ketchup_program::evaluate("cutting.star", &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"))
            .model;
        let bom = bom(&model);
        let plates: Vec<_> = bom
            .cut_list
            .iter()
            .filter(|row| row.parts.iter().any(|part| part.contains("top plate")))
            .collect();
        assert_eq!(plates.len(), 1, "{pitch}: {plates:#?}");
        let length = 3000.0 / pitch.to_radians().cos() + 60.0 * pitch.to_radians().tan();
        let [l, w, t] = plates[0].dimensions_mm;
        assert!(
            (l - length).abs() < 0.01 && (w - 140.0).abs() < 1e-6 && (t - 60.0).abs() < 1e-6,
            "{pitch}: {plates:#?}"
        );
        let c24 = bom
            .cutting
            .iter()
            .find(|plan| plan.material == "C24")
            .unwrap();
        assert_eq!(c24.section_mm, [140.0, 60.0], "{pitch}: {c24:#?}");
        assert!(c24.unplaced.is_empty(), "{pitch}: {c24:#?}");
    }
}

/// Review 2026-11-02 PG-123 (rest of PG-108): the shop drawing took a part's
/// box in its own axes, longest first (a 46° gable plate 1 747 x 1 545 x 140
/// against 2 331 x 140 x 60 on the cut list); the exported cut list sorted the
/// blank longest first (a strip of an 18 mm board 15 mm wide as 2 000 x 18 x 15,
/// its thickness_axis "width"); the CNC drawing took the thinnest side as the
/// thickness. All four give the blank of the cut list.
#[test]
fn the_shop_drawing_cut_list_export_cutting_plan_and_cnc_give_one_blank() {
    use ketchup_program::cnc_dxf::cnc_parts;
    use ketchup_program::cut_list::cut_list_table;
    use ketchup_program::shop_drawing::shop_drawings;
    use ketchup_program::table::Cell;
    let rise = 3000.0 * 46f64.to_radians().tan();
    let source = format!(
        "buildup('gable', (0, 0, 0), (1, 0, 0), (0, 0, 1), 6000,\n\
         layers = [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 600}}],\n\
         top = [(0, 2600), (3000, {}), (6000, 2600)])\n\
         bar_stock('C24', [9000])\n\
         board('strip', [2000, 15, 18], at = (0, 9000, 0), material = 'OSB', thickness_axis = 'z')\n\
         sheet_stock('OSB', [(2500, 1250)])\n",
        2600.0 + rise
    );
    let model = ketchup_program::evaluate("cutting.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let bom = bom(&model);
    let blank = |part: &str| {
        bom.cut_list
            .iter()
            .find(|row| row.parts.iter().any(|name| name == part))
            .unwrap_or_else(|| panic!("{part} is not on the cut list"))
            .dimensions_mm
    };
    assert_eq!(blank("strip"), [2000.0, 15.0, 18.0]);
    let close = |a: &[f64], b: &[f64]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    };

    // The exported cut list, and the dimension its axis attributes name.
    let table = cut_list_table(&model, |_| true);
    let column = |name: &str| table.header.iter().position(|title| title == name).unwrap();
    let [length, thickness_axis] = [column("length_mm"), column("thickness_axis")];
    let mut exported = 0;
    for row in &table.rows {
        let Cell::Text(parts) = &row[1] else { panic!() };
        let numbers: Vec<f64> = row[length..length + 3]
            .iter()
            .map(|cell| match cell {
                Cell::Number(value) => *value,
                _ => panic!(),
            })
            .collect();
        for part in parts.split(", ") {
            assert!(
                close(&numbers, &blank(part)),
                "{part}: {numbers:?} {:?}",
                blank(part)
            );
            exported += 1;
        }
        if parts == "strip" {
            assert!(
                matches!(&row[thickness_axis], Cell::Text(axis) if axis == "thickness"),
                "{row:?}"
            );
        }
    }
    assert_eq!(
        exported,
        bom.cut_list
            .iter()
            .map(|row| row.parts.len())
            .sum::<usize>()
    );

    // The shop drawing's positions.
    let drawings = shop_drawings(&model);
    let mut drawn = 0;
    for position in drawings.iter().flat_map(|drawing| &drawing.positions) {
        for part in &position.parts {
            assert!(
                close(&position.dimensions_mm, &blank(part)),
                "{part}: {position:?}"
            );
            drawn += 1;
        }
    }
    assert!(drawn > 10, "{drawings:#?}");

    // The cutting plan's sections.
    for plan in &bom.cutting {
        for piece in plan.layouts.iter().flat_map(|layout| &layout.pieces) {
            let [l, w, t] = blank(&piece.part);
            let section: &[f64] = if plan.section_mm.len() == 2 {
                &[w, t]
            } else {
                &[t]
            };
            assert!(close(&plan.section_mm, section), "{}: {plan:?}", piece.part);
            assert!(
                (piece.size_mm[0] - l).abs() < 1e-6 || piece.turned,
                "{piece:?}"
            );
        }
    }

    // The CNC drawing's thickness and size.
    let cnc = cnc_parts(&model);
    let strip = cnc.parts.iter().find(|part| part.part == "strip");
    let strip = strip.unwrap_or_else(|| panic!("{:?}", cnc.not_drawn));
    assert_eq!(strip.thickness_mm, 18.0, "{:?}", strip.size_mm);
    let mut size = strip.size_mm;
    size.sort_by(|a, b| b.total_cmp(a));
    assert_eq!(size, [2000.0, 15.0]);
}

/// Review 2026-10-29 PG-61: the cutting plan took a part's thinnest extent
/// as a sheet's thickness and its two thinnest as a bar's section, so a
/// sheathing piece narrower than the layer was thick made a phantom
/// "OSB [10.0]" group that bought a whole extra sheet, and a spacer 80 mm
/// long cut from 60 x 120 got the section 80 x 60 and its own bar. The
/// thickness is the build-up layer's and the section the member's.
#[test]
fn a_cutting_plan_takes_the_layer_thickness_and_the_member_section() {
    let source = "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 2440, height = 2500,\n\
         layers = [{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 600},\n\
                   {'name': 'board', 'thickness': 60, 'material': 'WF', 'sheet': (1250, 2500), 'min_width': 0}],\n\
         openings = [(1230, 800, 770, 1200)])\n\
         member('rail', (0, 500, 3000), (2000, 500, 3000), (60, 120), material = 'KVH')\n\
         member('spacer', (0, 0, 3000), (80, 0, 3000), (60, 120), material = 'KVH')\n\
         sheet_stock('WF', [(2500, 1250)])\n\
         bar_stock('KVH', [3000])\n";
    let model = ketchup_program::evaluate("cutting.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    // With no minimum width the piece between the board joint at 1 200 and
    // the opening is 30 mm wide, narrower than the 60 mm board.
    assert!(model.parts.iter().any(|part| {
        let (min, max) = part.world_bounds();
        part.name.starts_with("wall/board") && (max[0] - min[0] - 30.0).abs() < 1e-6
    }));
    let plans = bom(&model).cutting;
    let sections = |material: &str| {
        plans
            .iter()
            .filter(|plan| plan.material == material)
            .map(|plan| plan.section_mm.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(sections("WF"), [vec![60.0]], "{plans:#?}");
    assert_eq!(sections("KVH"), [vec![120.0, 60.0]], "{plans:#?}");
    let kvh = plans.iter().find(|plan| plan.material == "KVH").unwrap();
    assert_eq!(kvh.layouts.len(), 1, "{kvh:#?}");
}

/// Review 2026-11-01 PG-108: the cut list gave every blank longest side first, while the
/// cutting plan of the same part took the sides its axes name: a strip 15 wide ripped from
/// an 18 mm board was 2000 x 18 x 15 in the cut list and 2000 x 15 on an 18 mm sheet in the
/// plan. Both give a blank as length, width, thickness the same way.
#[test]
fn the_cut_list_and_the_cutting_plan_give_a_blank_in_the_same_order() {
    let source = "board('strip', (2000, 15, 18), material = 'OSB', thickness_axis = 'z')\n\
         board('loose strip', (2000, 15, 18), at = (0, 100, 0), material = 'MDF', thickness_axis = 'z')\n\
         sheet_stock('OSB', [(2500, 1250)])\n";
    let (_, report) = ketchup_program::run("cutting.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let plan = &report.bom.cutting[0];
    let piece = &plan.layouts[0].pieces[0];
    assert_eq!(
        [piece.size_mm.clone(), plan.section_mm.clone()].concat(),
        [2000.0, 15.0, 18.0]
    );
    let listed = |material: &str| {
        report
            .bom
            .cut_list
            .iter()
            .find(|row| row.material == material)
            .unwrap_or_else(|| panic!("{:#?}", report.bom.cut_list))
            .dimensions_mm
    };
    // With stock or without, a part that names its thickness gives it last.
    assert_eq!(listed("OSB"), [2000.0, 15.0, 18.0]);
    assert_eq!(listed("MDF"), [2000.0, 15.0, 18.0]);
}
