//! The room a part has in the recess of another (capability review 1942).
use super::hand_calculation::run;
use ketchup_program::play::Play;
use ketchup_program::{Relation, Report};
use std::collections::BTreeMap;

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn report(source: &str) -> Report {
    run("play.star", source, &BTreeMap::new()).unwrap().1
}

fn pair(source: &str) -> Relation {
    (report(source).relations.into_iter())
        .find(|relation| relation.parts == ["plate", "block"])
        .unwrap_or_else(|| panic!("no relation of the two in {source}"))
}

fn play(axis: [f64; 3], against: Option<f64>, along: Option<f64>) -> Play {
    Play {
        axis,
        sides_mm: [against, along],
    }
}

/// A 39.8 mm block on the floor of a 10 mm deep pocket of an 18 mm plate.
fn seated(rect: &str) -> String {
    format!(
        "p = box('plate', (200, 100, 18), grounded=True)
pocket(p, 'z+', rect=({rect}), depth=10, id='seat')
box('block', (39.8, 39.8, 30), at=(30.1, 30.1, 8))
"
    )
}

#[test]
fn a_part_in_its_pocket_tells_the_room_on_each_side() {
    let floor = play(Z, Some(0.0), None);
    for (rect, x, y) in [
        ("30, 30, 70, 70", [0.1, 0.1], [0.1, 0.1]),
        ("29, 29, 71, 71", [1.1, 1.1], [1.1, 1.1]),
        ("30.1, 25, 70, 70", [0.0, 0.1], [5.1, 0.1]),
    ] {
        let relation = pair(&seated(rect));
        assert_eq!(
            relation.play,
            [
                play(X, Some(x[0]), Some(x[1])),
                play(Y, Some(y[0]), Some(y[1])),
                floor.clone()
            ],
            "{rect}"
        );
        assert!(!relation.play_unmeasured, "{rect}");
    }
}

/// A wall over 20 mm away is not measured, and that is said: the pocket may be
/// made wider still without a number telling.
#[test]
fn a_wall_far_off_is_said_to_be_unmeasured() {
    let relation = pair(&seated("30, 30, 100, 70"));
    assert_eq!(relation.play[0], play(X, Some(0.1), None));
    assert!(relation.play_unmeasured);
}

/// The same groove milled and subtracted.
#[test]
fn the_room_is_read_off_the_solids_whatever_made_the_recess() {
    let block = "b = box('block', (20, 60, 40), at=(50, 20, 6))\n";
    let plate = "p = box('plate', (200, 100, 18), grounded=True)\n";
    let walls = [
        play(X, Some(2.0), Some(3.0)),
        play(Y, Some(1.0), Some(4.0)),
        play(Z, Some(0.0), None),
    ];
    for cut in [
        "pocket(p, 'z+', rect=(48, 19, 73, 84), depth=12, id='seat')",
        "subtract(p, box('t', (25, 65, 12), at=(48, 19, 6), tool=True))",
    ] {
        let relation = pair(&format!("{plate}{cut}\n{block}"));
        assert_eq!(relation.play, walls, "{cut}");
        assert!(!relation.play_unmeasured, "{cut}");
    }
}

/// Parts side by side have no recess to be loose in.
#[test]
fn parts_side_by_side_have_no_play() {
    let relation = pair(
        "box('plate', (100, 100, 18), grounded=True)\nbox('block', (20, 20, 20), at=(40, 40, 18))\n",
    );
    assert_eq!((relation.play, relation.play_unmeasured), (vec![], false));
}
