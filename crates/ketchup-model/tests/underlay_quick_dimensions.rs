//! Quick dimensions of a drawing (Peťo 2026-12-08, bod 9, T4.4): the objects picked give
//! the corners, ends and centres a chain of dimensions measures along X or Y, as the point
//! for its line lies, drawn as one Undo step; the values worked out by hand.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
use ketchup_model::underlay::dimension::DimensionStyle;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::plan_underlay;
use ketchup_model::underlay::quick_dimension::{
    dimensioned_points, plan_underlay_dimensions, quick_dimensions,
};

/// A wall 6000 long on the X axis (0), a polyline of straight sides up from x = 1000 and
/// along y = 2000 to x = 3500 (1), a circle of radius 300 about (4500, 1000) (2), an arc
/// of radius 500 about (0, 3000) from 0° to 90° (3) and a text (4).
const PLAN: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n8\nwalls\n10\n0\n20\n0\n11\n6000\n21\n0\n",
    "0\nLWPOLYLINE\n8\nwalls\n90\n3\n70\n0\n10\n1000\n20\n0\n10\n1000\n20\n2000\n10\n3500\n20\n2000\n",
    "0\nCIRCLE\n8\nwalls\n10\n4500\n20\n1000\n40\n300\n",
    "0\nARC\n8\nwalls\n10\n0\n20\n3000\n40\n500\n50\n0\n51\n90\n",
    "0\nTEXT\n8\nwalls\n10\n100\n20\n100\n40\n100\n1\nKitchen\n",
    "0\nENDSEC\n0\nEOF\n",
);

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

#[test]
fn the_picked_objects_give_their_corners_ends_and_centres_and_the_chain_measures_them() {
    let read = read_dxf_underlay(PLAN.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "plan",
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    let index = ObjectIndex::new(&lines);
    let points = |object| dimensioned_points(&index, &lines, &underlay.edits, object);

    let wall = points(0);
    assert_eq!(wall.len(), 2, "{wall:?}");
    assert!(close(wall[0], [0.0, 0.0]) && close(wall[1], [6000.0, 0.0]));
    let corners = points(1);
    assert_eq!(corners.len(), 3, "{corners:?}");
    assert!(close(corners[1], [1000.0, 2000.0]), "{corners:?}");
    let centre = points(2);
    assert_eq!(centre.len(), 1, "{centre:?}");
    assert!((centre[0][0] - 4500.0).abs() < 1e-3 && (centre[0][1] - 1000.0).abs() < 1e-3);
    // The arc gives its two ends, not the points along it.
    let ends = points(3);
    assert_eq!(ends.len(), 2, "{ends:?}");
    assert!(
        ends.iter().any(|end| close(*end, [500.0, 3000.0])),
        "{ends:?}"
    );
    assert!(
        ends.iter().any(|end| close(*end, [0.0, 3500.0])),
        "{ends:?}"
    );
    assert!(points(4).is_empty(), "a text gives no point");

    let picked: Vec<[f64; 2]> = (0..3).flat_map(points).collect();
    let style = DimensionStyle::for_scale(1.0);
    // The line 1000 below: along X, at x = 0, 1000, 3500, 4500 and 6000 — 1000, 2500,
    // 1000 and 1500, together the 6000 of the wall.
    let chain = quick_dimensions(&picked, [3000.0, -1000.0], style);
    let measured: Vec<f64> = chain.iter().map(|d| d.measurement()).collect();
    assert_eq!(chain.len(), 4, "{measured:?}");
    for (got, want) in measured.iter().zip([1000.0, 2500.0, 1000.0, 1500.0]) {
        assert!((got - want).abs() < 1e-3, "{measured:?}");
    }
    for dimension in &chain {
        assert_eq!(dimension.angle_deg, 0.0);
        let [start, end] = dimension.ends();
        assert!((start[1] + 1000.0).abs() < 1e-9 && (end[1] + 1000.0).abs() < 1e-9);
    }
    // Of the corner (1000, 0) and (1000, 2000) the one nearer the line is measured from.
    assert!(close(chain[0].second_mm, [1000.0, 0.0]), "{:?}", chain[0]);
    // Each one starts where the last ended.
    for pair in chain.windows(2) {
        assert!(close(pair[0].second_mm, pair[1].first_mm));
    }

    // The line beside them on the right: along Y, at y = 0, 1000 and 2000.
    let up = quick_dimensions(&picked, [8000.0, 500.0], style);
    let measured: Vec<f64> = up.iter().map(|d| d.measurement()).collect();
    assert_eq!(measured.len(), 2, "{measured:?}");
    assert!(
        measured.iter().all(|m| (m - 1000.0).abs() < 1e-3),
        "{measured:?}"
    );
    assert!(up.iter().all(|d| d.angle_deg == 90.0));
    // One place, or none, measures nothing.
    assert!(quick_dimensions(&[[5.0, 5.0], [5.0, 5.0]], [0.0, -10.0], style).is_empty());
    assert!(quick_dimensions(&[], [0.0, -10.0], style).is_empty());

    // The chain drawn: one Undo step, a dimension of each, in order.
    let batch = plan_underlay_dimensions(&document.current(), id, "walls", chain.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    let after = document.current();
    let drawn: Vec<_> = (after.underlay(id).unwrap().edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Dimension { layer, dimension } if layer == "walls" => {
                Some(dimension.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(drawn, chain);
    // None, an unknown layer or a broken one is refused.
    assert!(plan_underlay_dimensions(&document.current(), id, "walls", Vec::new()).is_err());
    assert!(plan_underlay_dimensions(&document.current(), id, "none", chain.clone()).is_err());
    let mut broken = chain[0].clone();
    broken.line_mm[0] = f64::NAN;
    assert!(plan_underlay_dimensions(&document.current(), id, "walls", vec![broken]).is_err());
}
