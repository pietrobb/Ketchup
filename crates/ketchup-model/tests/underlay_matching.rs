//! Peťo 2026-12-08, bod 16: the brush gives objects of an underlay's drawing the layer,
//! color, linetype and lineweight of a source object, one Undo step, written back as the
//! entity's groups 8, 62, 6, 48 and 370.
use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::underlay::by_layer::{COLOR, LINETYPE, WEIGHT};
use ketchup_model::underlay::colors::{ObjectColor, plan_underlay_color};
use ketchup_model::underlay::dimension::{
    DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::edits::UnderlayObjectError;
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::linetypes::{
    GivenLinetype, ObjectLinetype, plan_underlay_linetype, standard_linetypes,
};
use ketchup_model::underlay::matching::plan_underlay_match;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::rehatch::{Hatch, plan_underlay_hatch_drawing};
use ketchup_model::underlay::weights::{BY_LAYER as WEIGHT_BY_LAYER, plan_underlay_lineweight};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line and a text on layer walls and a line on layer doors, DXF 2004.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nLINE\n5\n11\n100\nAcDbEntity\n8\ndoors\n100\nAcDbLine\n10\n0\n20\n50\n11\n100\n21\n50\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     0\nENDSEC\n0\nEOF\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The groups of the entity with handle `handle` in `written`, one `code\nvalue` a line.
fn entity(written: &[u8], handle: &str) -> String {
    let text = String::from_utf8(written.to_vec()).unwrap();
    let lines = text.lines().map(str::trim).collect::<Vec<_>>();
    let start = (0..lines.len() - 1)
        .find(|at| lines[*at] == "5" && lines[at + 1] == handle)
        .unwrap();
    let end = (start..lines.len())
        .step_by(2)
        .find(|at| lines[*at] == "0")
        .unwrap();
    (lines[start..end].chunks(2))
        .map(|pair| format!("{}\n", pair.join("=")))
        .collect()
}

#[test]
fn the_brush_gives_objects_the_source_s_layer_color_linetype_and_lineweight() {
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(DRAWING.as_bytes(), options()).unwrap();
    let names = read.layers.clone();
    let read = read.lines;
    let [wall, door, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    let mut document = DocumentStore::new();
    let (batch, id): (_, UnderlayId) = plan_underlay(
        &document.current(),
        "plan",
        &names,
        &[],
        sha256_bytes(&read.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let (dashed, definition) = standard_linetypes().remove(0);
    // Each planned on what the one before made.
    let color = ObjectColor::Index(1);
    let batch = plan_underlay_color(&document.current(), id, &read, &[door], color);
    document.apply_batch(&batch.unwrap()).unwrap();
    let batch = plan_underlay_lineweight(&document.current(), id, &read, &[door], 50);
    document.apply_batch(&batch.unwrap()).unwrap();
    let given = GivenLinetype {
        name: Some(dashed.to_owned()),
        definition: Some(definition),
        scale: Some(2.0),
    };
    let batch = plan_underlay_linetype(&document.current(), id, &read, &[door], &given);
    document.apply_batch(&batch.unwrap()).unwrap();
    let steps = document.visible_undo_steps();

    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        door,
        &[wall, text, door],
        &[],
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        edits.layered_objects.get(&wall).map(String::as_str),
        Some("doors")
    );
    assert_eq!(
        edits.layered_objects.get(&text).map(String::as_str),
        Some("doors")
    );
    assert_eq!(
        edits.colored_objects.get(&wall),
        Some(&ObjectColor::Index(1))
    );
    assert_eq!(edits.weighted_objects.get(&wall), Some(&50));
    assert_eq!(
        edits.linetyped_objects.get(&wall),
        Some(&ObjectLinetype {
            name: Some("DASHED".to_owned()),
            scale: 2.0
        })
    );
    // As MATCHPROP, a text takes the color too (Peťo #16428 k44459, bod 16).
    assert_eq!(
        edits.colored_objects.get(&text),
        Some(&ObjectColor::Index(1))
    );
    assert_eq!(
        plan_underlay_match(
            &document.current(),
            id,
            &drawn(&document),
            door,
            &[wall, text],
            &[]
        )
        .unwrap_err(),
        UnderlayObjectError::NothingToMatch
    );

    // Written back, the line has the door's groups.
    let underlay = document.current().underlay(id).unwrap().clone();
    let written = write_edited_dxf(DRAWING.as_bytes(), options(), &read, &underlay.edits)
        .unwrap()
        .dxf;
    let line = entity(&written, "10");
    for group in ["8=doors", "62=1", "370=50", "6=DASHED", "48=2"] {
        assert!(line.lines().any(|kept| kept == group), "{group}: {line}");
    }

    // A text as the source gives its layer alone; the line is on it already.
    assert_eq!(
        plan_underlay_match(
            &document.current(),
            id,
            &drawn(&document),
            text,
            &[wall],
            &[]
        )
        .unwrap_err(),
        UnderlayObjectError::NothingToMatch
    );

    // Undone, the line is as read; as the source, it gives the door how it is drawn: the
    // foreground, continuous, at the default 0.25 mm. Its layer is none the drawing
    // defines, so its ByLayer is not kept (a drawing that defines it: below).
    document.undo().unwrap();
    assert!(
        !document
            .current()
            .underlay(id)
            .unwrap()
            .edits
            .layered_objects
            .contains_key(&wall)
    );
    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        wall,
        &[door],
        &[],
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        edits.layered_objects.get(&door).map(String::as_str),
        Some("walls")
    );
    assert_eq!(
        edits.colored_objects.get(&door),
        Some(&ObjectColor::Index(7))
    );
    assert_eq!(edits.weighted_objects.get(&door), Some(&25));
    assert_eq!(
        edits.linetyped_objects.get(&door),
        Some(&ObjectLinetype {
            name: Some("CONTINUOUS".to_owned()),
            scale: 1.0
        })
    );
}

/// Layer slabs blue at 0.35 mm and walls red at 0.25 mm; a line on each naming none of
/// its color, linetype and lineweight, and one on walls green at 0.50 mm. DXF 2004.
const LAYERED: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nTABLES\n\
     0\nTABLE\n2\nLAYER\n\
     0\nLAYER\n2\nslabs\n70\n0\n62\n5\n6\nCONTINUOUS\n370\n35\n\
     0\nLAYER\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n370\n25\n\
     0\nENDTAB\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n20\n100\nAcDbEntity\n8\nslabs\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nLINE\n5\n21\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n50\n11\n100\n21\n50\n\
     0\nLINE\n5\n22\n100\nAcDbEntity\n8\nwalls\n62\n3\n370\n50\n\
     100\nAcDbLine\n10\n0\n20\n90\n11\n100\n21\n90\n\
     0\nENDSEC\n0\nEOF\n";

/// The brush from a line ByLayer leaves a target ByLayer, so it follows its new layer, on
/// screen and in the DWG/DXF written back, as AutoCAD's Match Properties does (capability
/// review 2026-12-09, run 1452).
#[test]
fn the_brush_from_a_source_by_layer_leaves_targets_by_layer() {
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(LAYERED.as_bytes(), options()).unwrap();
    let names = read.layers.clone();
    // As a document keeps it: what is ByLayer survives the blob.
    let read = UnderlayLines::decode(&read.lines.encode(), names.len()).unwrap();
    let [source, plain, green] = [0x20, 0x21, 0x22].map(|handle| id_of(&read, handle));
    assert_eq!(
        read.objects().read_by_layer(plain),
        COLOR | LINETYPE | WEIGHT
    );
    assert_eq!(read.objects().read_by_layer(green), LINETYPE);
    let mut document = DocumentStore::new();
    let (batch, id): (_, UnderlayId) = plan_underlay(
        &document.current(),
        "plan",
        &names,
        &[],
        sha256_bytes(&read.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let batch =
        plan_underlay_match(&document.current(), id, &read, source, &[plain, green], &[]).unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    let edits = &underlay.edits;
    // The plain line only moves to slabs; it stays ByLayer as it was read.
    assert_eq!(
        edits.layered_objects.get(&plain).map(String::as_str),
        Some("slabs")
    );
    assert!(!edits.colored_objects.contains_key(&plain), "{edits:?}");
    assert!(!edits.weighted_objects.contains_key(&plain), "{edits:?}");
    assert!(!edits.linetyped_objects.contains_key(&plain), "{edits:?}");
    // The green one is set ByLayer.
    assert_eq!(
        edits.colored_objects.get(&green),
        Some(&ObjectColor::ByLayer)
    );
    assert_eq!(edits.weighted_objects.get(&green), Some(&WEIGHT_BY_LAYER));
    assert!(!edits.linetyped_objects.contains_key(&green), "{edits:?}");

    // Drawn, both take slabs' blue and 0.35 mm.
    let drawn = read.clone().edited(edits, &underlay.layers);
    let index = ObjectIndex::new(&drawn);
    for object in [plain, green] {
        let styles = index.own_polyline_styles(object);
        assert!(!styles.is_empty(), "{object}");
        for style in styles {
            let style = drawn.style(style);
            assert_eq!(style.color, Some([0, 0, 255]), "{object}");
            assert_eq!(style.weight_hmm, 35, "{object}");
        }
    }

    // Written back, both are on slabs naming no color or lineweight of their own.
    let written = write_edited_dxf(LAYERED.as_bytes(), options(), &read, edits)
        .unwrap()
        .dxf;
    let line = entity(&written, "21");
    assert!(line.lines().any(|kept| kept == "8=slabs"), "{line}");
    let own = |line: &str, code: &str| {
        line.lines()
            .find_map(|kept| kept.strip_prefix(&format!("{code}=")).map(str::to_owned))
    };
    assert_eq!(own(&line, "62"), None, "{line}");
    assert_eq!(own(&line, "370"), None, "{line}");
    let line = entity(&written, "22");
    assert!(line.lines().any(|kept| kept == "8=slabs"), "{line}");
    assert!(
        matches!(own(&line, "62").as_deref(), None | Some("256")),
        "{line}"
    );
    assert!(
        matches!(own(&line, "370").as_deref(), None | Some("-1")),
        "{line}"
    );
}

/// A red dashed line of 0.50 mm and a plain line, DXF 2004 with its tables.
const STYLED: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nTABLES\n\
     0\nTABLE\n2\nLTYPE\n0\nLTYPE\n2\nDASHED\n73\n2\n49\n12.7\n49\n-6.35\n0\nENDTAB\n\
     0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n62\n1\n6\nDASHED\n370\n50\n\
     100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n50\n11\n100\n21\n50\n\
     0\nENDSEC\n0\nEOF\n";

/// A source not changed in Kečup gives the color, linetype and lineweight the drawing
/// gives it, not those the target was read with (capability review run 1450).
#[test]
fn the_brush_gives_what_a_source_not_changed_is_drawn_with() {
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(STYLED.as_bytes(), options()).unwrap();
    let names = read.layers.clone();
    let read = read.lines;
    let [red, plain] = [0x10, 0x11].map(|handle| id_of(&read, handle));
    let mut document = DocumentStore::new();
    let (batch, id): (_, UnderlayId) = plan_underlay(
        &document.current(),
        "plan",
        &names,
        &[],
        sha256_bytes(&read.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let batch = plan_underlay_match(&document.current(), id, &read, red, &[plain], &[]).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        edits.colored_objects.get(&plain),
        Some(&ObjectColor::Index(1))
    );
    assert_eq!(edits.weighted_objects.get(&plain), Some(&50));
    assert_eq!(
        edits.linetyped_objects.get(&plain),
        Some(&ObjectLinetype {
            name: Some("DASHED".to_owned()),
            scale: 1.0
        })
    );
    let written = write_edited_dxf(STYLED.as_bytes(), options(), &read, &edits)
        .unwrap()
        .dxf;
    let line = entity(&written, "11");
    for group in ["62=1", "370=50", "6=DASHED"] {
        assert!(line.lines().any(|kept| kept == group), "{group}: {line}");
    }
    // Drawn so now, it is given nothing more.
    let drawn = read
        .clone()
        .edited(&edits, &document.current().underlay(id).unwrap().layers);
    assert_eq!(
        plan_underlay_match(&document.current(), id, &drawn, red, &[plain], &[]).unwrap_err(),
        UnderlayObjectError::NothingToMatch
    );
}

/// A line and two texts, 10 and 20 high, on layer walls, DXF 2004.
const KINDS: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     0\nTEXT\n5\n31\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n120\n40\n20\n1\nKU\n\
     0\nENDSEC\n0\nEOF\n";

#[test]
fn the_brush_matches_properties_across_kinds_and_its_own_between_one_kind() {
    // Peťo #16428 k44459, bod 16: a line's color and lineweight go to a hatch, a text and a
    // dimension, as AutoCAD's MATCHPROP gives them; a hatch gives a hatch its pattern, a
    // text a text its height, a dimension a dimension its style.
    let read = read_dxf_underlay(KINDS.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let names = read.layers.clone();
    let read = read.lines;
    let [line, small, large] = [0x10, 0x30, 0x31].map(|handle| id_of(&read, handle));
    let mut document = DocumentStore::new();
    let (batch, id): (_, UnderlayId) = plan_underlay(
        &document.current(),
        "plan",
        &names,
        &[],
        sha256_bytes(&read.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let patterns = standard_patterns();
    let square = |x: f64| {
        vec![vec![
            [x, 200.0],
            [x + 100.0, 200.0],
            [x + 100.0, 300.0],
            [x, 300.0],
        ]]
    };
    let mut striped = Hatch::solid(square(0.0));
    striped.pattern = Some(patterns[0].clone());
    let mut crossed = Hatch::solid(square(200.0));
    crossed.pattern = Some(patterns[1].clone());
    crossed.scale = 2.0;
    crossed.angle_deg = 30.0;
    for hatch in [striped, crossed] {
        let lines = drawn(&document);
        let batch =
            plan_underlay_hatch_drawing(&document.current(), id, &lines, "walls", hatch, false);
        document.apply_batch(&batch.unwrap()).unwrap();
    }
    for scale in [50.0, 100.0] {
        let dimension = LinearDimension::new(
            [0.0, -100.0 * scale / 50.0],
            [100.0 * scale / 50.0, -100.0 * scale / 50.0],
            [0.0, -150.0 * scale / 50.0],
            0.0,
            DimensionStyle::for_scale(scale),
        );
        let batch = plan_underlay_dimension(&document.current(), id, "walls", dimension);
        document.apply_batch(&batch.unwrap()).unwrap();
    }
    let lines = drawn(&document);
    let added = |nth: u32| {
        let at = (lines.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.added_by == Some(nth))
            .unwrap();
        u32::try_from(at).unwrap()
    };
    let [striped, crossed, dimension, wide] = [0, 1, 2, 3].map(added);
    let batch = plan_underlay_color(
        &document.current(),
        id,
        &lines,
        &[line],
        ObjectColor::Index(1),
    );
    document.apply_batch(&batch.unwrap()).unwrap();
    let batch = plan_underlay_lineweight(&document.current(), id, &lines, &[line], 50);
    document.apply_batch(&batch.unwrap()).unwrap();

    // The line to a hatch, a text and a dimension.
    let steps = document.visible_undo_steps();
    let targets = [striped, small, dimension];
    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        line,
        &targets,
        &patterns,
    );
    document.apply_batch(&batch.unwrap()).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let edits = document.current().underlay(id).unwrap().edits.clone();
    for target in targets {
        assert_eq!(
            edits.colored_objects.get(&target),
            Some(&ObjectColor::Index(1))
        );
        assert_eq!(edits.weighted_objects.get(&target), Some(&50));
    }
    // Drawn so, the text's letters and the dimension's are red.
    let now = drawn(&document);
    let red = Some([255, 0, 0]);
    let text_colors = (now.layers().iter())
        .flat_map(|layer| layer.texts())
        .filter(|text| text.text == "WC" || text.text == "100")
        .map(|text| now.style(text.style).color)
        .collect::<Vec<_>>();
    assert_eq!(text_colors, vec![red, red], "{text_colors:?}");
    // Written back, the text has the line's groups.
    let options = DxfImportOptions::new(None);
    let written = write_edited_dxf(KINDS.as_bytes(), options, &read, &edits)
        .unwrap()
        .dxf;
    let text = entity(&written, "30");
    for group in ["62=1", "370=50"] {
        assert!(text.lines().any(|kept| kept == group), "{group}: {text}");
    }

    // A hatch to a hatch: its pattern, scale and angle, its area kept.
    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        crossed,
        &[striped],
        &patterns,
    );
    document.apply_batch(&batch.unwrap()).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let hatch = &edits.rehatched_objects[&striped];
    assert_eq!(hatch.pattern_name(), patterns[1].name);
    assert_eq!((hatch.scale, hatch.angle_deg), (2.0, 30.0));
    assert_eq!(hatch.rings_mm, square(0.0));

    // A text to a text: its height, its letters kept.
    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        large,
        &[small],
        &patterns,
    );
    document.apply_batch(&batch.unwrap()).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let text = &edits.retexted_objects[&small];
    assert_eq!((text.text.as_str(), text.height_mm), ("WC", 20.0));

    // A dimension to a dimension: its style, what it measures kept.
    let batch = plan_underlay_match(
        &document.current(),
        id,
        &drawn(&document),
        wide,
        &[dimension],
        &patterns,
    );
    document.apply_batch(&batch.unwrap()).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let now = drawn(&document)
        .linear_dimension(&edits, dimension)
        .unwrap();
    assert_eq!(now.style, DimensionStyle::for_scale(100.0));
    assert_eq!(
        (now.first_mm, now.second_mm),
        ([0.0, -100.0], [100.0, -100.0])
    );
}
