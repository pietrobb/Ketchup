//! The room read off the solids alone, whatever state the exact check left the
//! pair in; `tests/play.rs` reads it from the relations.
use super::{Play, Room, Solids};
use std::collections::BTreeMap;

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// The room of the second part of `source` in the first.
fn room(source: &str) -> Room {
    let model = crate::evaluate("play.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error:?} in {source}"))
        .model;
    Solids::new(&super::finished(&model.parts)).room(0, 1)
}

fn play(axis: [f64; 3], against: impl Into<Option<f64>>, along: impl Into<Option<f64>>) -> Play {
    Play {
        axis,
        sides_mm: [against.into(), along.into()],
    }
}

/// A 20 x 60 mm peg on the floor of a cut 2 mm wider all round, whose outline
/// goes on from its last corner (48, 82) down to the first (48, 18) by `rib`.
fn seat(rib: &str, more: &str) -> String {
    format!(
        "p = box('plate', (200, 100, 18), grounded=True)
cut(p, profile=[(48, 18), (72, 18), (72, 82), (48, 82){rib}], depth=12, name='seat')
box('block', (20, 60, 40), at=(50, 20, 6))
{more}"
    )
}

/// Review run 1946: a rib on a part of a wall narrows the room, wherever it is.
#[test]
fn a_rib_on_a_part_of_a_wall_narrows_the_room() {
    for (rib, left) in [
        ("", 2.0),
        (", (48, 37), (49.5, 37), (49.5, 33), (48, 33)", 0.5),
        (", (48, 70.3), (49, 70.3), (49, 70), (48, 70)", 1.0),
        (", (48, 81.9), (49, 81.9), (49, 79.9), (48, 79.9)", 1.0),
    ] {
        let room = room(&seat(rib, ""));
        assert_eq!(
            room.play,
            [play(X, left, 2.0), play(Y, 2.0, 2.0), play(Z, 0.0, None)],
            "{rib}"
        );
        assert!(!room.unmeasured, "{rib}");
    }
}

/// A wall thinner than the step of a line is met, and where the part ends flush with the
/// outside of the other there is none.
#[test]
fn a_thin_wall_is_met_and_none_is_told_past_the_outside() {
    for (from, at, left) in [(0.07, 0.1, Some(0.03)), (-1.0, 0.0, None)] {
        let room = room(&format!(
            "p = box('plate', (200, 100, 18), grounded=True)
cut(p, profile=[({from}, 18), (30, 18), (30, 82), ({from}, 82)], depth=12, name='seat')
box('block', (20, 60, 40), at=({at}, 20, 6))
"
        ));
        assert_eq!(
            room.play,
            [
                play(X, left, 10.0 - at),
                play(Y, 2.0, 2.0),
                play(Z, 0.0, None)
            ]
        );
        assert!(!room.unmeasured);
    }
}

/// The same rib joined on, left by a mirror, and with all of it turned in space.
#[test]
fn a_rib_is_found_whatever_made_it_and_however_it_stands() {
    let joined = "union(p, box('rib', (1.5, 4, 12), at=(48, 33, 6), tool=True))\n";
    let round = "union(p, extrude('rib', profile=[['a', [49.5, 35], [46.5, 35], {'through': (48, 36.5)}], ['b', [46.5, 35], [49.5, 35], {'through': (48, 33.5)}]], distance=12, at=(0, 0, 6), tool=True))\n";
    let pointed = "union(p, extrude('rib', profile=[(48, 33), (49.5, 35), (48, 37)], distance=12, at=(0, 0, 6), tool=True))\n";
    for (rib, most) in [(joined, 0.5), (round, 0.5), (pointed, 0.52)] {
        let room = room(&seat("", rib));
        let left = room.play[0].sides_mm[0].unwrap();
        assert!((0.5 - 1.0e-9..=most).contains(&left), "{left} for {rib}");
        assert!(!room.unmeasured, "{rib}");
    }
}

/// Review run 1948: the inner corners of the recess rounded to the cutter come
/// nearer to the corners of the part than its walls do.
#[test]
fn rounded_inner_corners_of_the_recess_narrow_the_room() {
    let round = "fillet(p, edges=[['seat.segment1', 'seat.segment2'], ['seat.segment2', 'seat.segment3'], ['seat.segment3', 'seat.segment4'], ['seat.segment4', 'seat.segment1']], radius=6)\n";
    let room = room(&seat("", round));
    let sides: Vec<_> = (room.play[..2].iter())
        .flat_map(|play| play.sides_mm.map(Option::unwrap))
        .collect();
    // 54 - sqrt(6^2 - 4^2) is 49.528, and the lines run 0.02 mm beside the corner.
    assert!(
        sides.iter().all(|mm| (0.47..=0.5).contains(mm)),
        "{sides:?}, unmeasured: {}",
        room.unmeasured
    );
    assert!(!room.unmeasured);
}

/// The rest of review run 1948: where a finish leaves material that is not
/// followed the room is unmeasured; one that only takes some off, away from
/// where the room is least, leaves it measured.
#[test]
fn a_finish_leaves_the_room_measured_only_where_it_takes_nothing_from_it() {
    const ROUND: &str = "fillet(p, edges=[['seat.segment1', 'seat.segment2'], ['seat.segment2', 'seat.segment3'], ['seat.segment3', 'seat.segment4'], ['seat.segment4', 'seat.segment1']], radius=6)\n";
    let corner = "chamfer(p, edges=[['seat.segment4', 'seat.segment1']], distance=3.5)\n";
    let floor = "fillet(p, edges=[['seat.start', 'seat.segment4']], radius=1)\n";
    let mouth = "chamfer(p, edges=[['z+', 'seat.segment4']], distance=1)\n";
    let outside = "fillet(p, edges=[['x-', 'y-']], radius=5)\n";
    let peg = "fillet('block', edges=[['x-', 'y-'], ['x+', 'y-'], ['x-', 'y+'], ['x+', 'y+']], radius=3)\n";
    let bottom = "chamfer('block', edges=[['x-', 'z-']], distance=2)\n";
    let around = "chamfer('block', edges=[['x-', 'z-'], ['x+', 'z-'], ['y-', 'z-'], ['y+', 'z-']], distance=2)\n";
    let tool = "t = box('t', (30, 70, 12), at=(45, 15, 6), tool=True)\nfillet(t, edges=[['x-', 'y-']], radius=6)\nsubtract(p, t)\n";
    for (name, more, left, unmeasured) in [
        ("corner chamfered", corner.to_owned(), 0.52, false),
        ("floor", floor.to_owned(), 2.0, true),
        ("mouth", mouth.to_owned(), 2.0, false),
        ("outside", outside.to_owned(), 2.0, false),
        ("part", peg.to_owned(), 2.0, false),
        ("bottom of the part", bottom.to_owned(), 2.0, false),
        ("all round the bottom", around.to_owned(), 2.0, false),
        ("part and corners", format!("{ROUND}{peg}"), 0.49, true),
        ("tool", tool.to_owned(), 5.0, true),
    ] {
        let room = room(&seat("", &more));
        let found = room.play[0].sides_mm[0].unwrap();
        assert!((found - left).abs() < 0.02, "{name}: {found}");
        assert_eq!(room.unmeasured, unmeasured, "{name}");
    }
}

/// A block beside a slope that is not along its edges, and a pin off the middle
/// of its bore: the least room may lie between the lines, and that is said.
#[test]
fn what_the_lines_may_pass_by_is_said_to_be_unmeasured() {
    let turned = "p = box('plate', (200, 100, 18), grounded=True)
cut(p, profile=[(60, 10), (100, 50), (60, 90), (20, 50)], depth=12, name='seat')
box('block', (20, 20, 40), at=(50, 40, 6))
";
    let pin = |y: f64| {
        format!(
            "p = box('plate', (100, 100, 18), grounded=True)
hole(p, 'z+', at=(50, 50), diameter=8, depth=18, through=True)
extrude('block', profile=[['a', [53.8, {y}], [46.2, {y}], {{'through': (50, {y} + 3.8)}}], ['b', [46.2, {y}], [53.8, {y}], {{'through': (50, {y} - 3.8)}}]], distance=30, at=(0, 0, -5), grounded=True)
"
        )
    };
    let concentric = room(&pin(50.0));
    // A round pin has its least room in the middle; its outline is followed by chords.
    let sides: Vec<_> = (concentric.play.iter())
        .flat_map(|play| play.sides_mm.map(Option::unwrap))
        .collect();
    assert_eq!(sides.len(), 4);
    assert!(sides.iter().all(|mm| (mm - 0.2).abs() < 0.002), "{sides:?}");
    assert!(!concentric.unmeasured);
    for source in [turned.to_owned(), pin(50.1)] {
        assert!(room(&source).unmeasured, "{source}");
    }
}

/// A hole or a rib far from the part leaves its room measured as it was.
#[test]
fn what_is_out_of_reach_leaves_the_room_measured() {
    let far = "hole(p, 'z+', at=(150, 50), diameter=8, depth=10)
cut(p, profile=[(150, 10), (170, 30), (150, 30)], depth=5, name='far')
";
    let (near, with) = (room(&seat("", "")), room(&seat("", far)));
    assert_eq!(near.play, with.play);
    assert!(!with.unmeasured);
}

/// Where the walls are not followed there is no number.
#[test]
fn a_recess_that_is_not_followed_has_no_number() {
    let room = room(
        "p = revolve('plate', profile=[(20, 0), (40, 0), (40, 30), (20, 30)], axis=((0, 0), (0, 1)), angle=180, grounded=True)
box('block', (4, 4, 4), at=(-2, 10, 5))
",
    );
    assert_eq!(room.play, []);
    assert!(room.unmeasured);
}
