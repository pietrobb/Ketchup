//! Construction guides are kept, undone and checked by the document (R1223og-SN-G2).
use ketchup_model::document::*;
use ketchup_model::guide::{Guide, GuideProblem, MAX_GUIDES};
use ketchup_model::tolerance::MAX_COORDINATE_MM;

fn set(document: &mut DocumentStore, guides: &[Guide]) -> Result<(), CanonicalError> {
    let command = CanonicalCommand::SetGuides {
        guides: guides.to_vec(),
    };
    assert!(
        command.is_view_only(),
        "guides leave a document its program"
    );
    document
        .apply_batch(&CommandBatch::new(vec![command]))
        .map(|_| ())
}

fn along_x(y_mm: f64) -> Guide {
    Guide::line([0.0, y_mm, 0.0], [250.0, 0.0, 0.0]).unwrap()
}

#[test]
fn guides_are_set_undone_and_redone_as_one_list() {
    let mut document = DocumentStore::new();
    let guides = [
        along_x(600.0),
        Guide::Point {
            at_mm: [1.0, 2.0, 3.0],
        },
    ];
    set(&mut document, &guides).unwrap();
    assert_eq!(document.current().guides(), guides);
    document.undo().unwrap();
    assert!(document.current().guides().is_empty());
    document.redo().unwrap();
    assert_eq!(document.current().guides(), guides);
    set(&mut document, &guides[1..]).unwrap();
    assert_eq!(document.current().guides(), &guides[1..]);
}

#[test]
fn a_guide_that_cannot_be_drawn_is_refused_and_the_others_stay() {
    let mut document = DocumentStore::new();
    let kept = [along_x(600.0)];
    set(&mut document, &kept).unwrap();
    let point = |x| Guide::Point {
        at_mm: [x, 0.0, 0.0],
    };
    let line = |along| Guide::Line {
        through_mm: [0.0; 3],
        along,
    };
    for (guide, expected, says) in [
        (point(f64::NAN), GuideProblem::NotFinite, "finite"),
        (
            point(MAX_COORDINATE_MM * 2.0),
            GuideProblem::OutOfRange,
            "keep its coordinates within",
        ),
        (line([0.0; 3]), GuideProblem::NoDirection, "unit vector"),
        (
            line([2.0, 0.0, 0.0]),
            GuideProblem::NoDirection,
            "unit vector",
        ),
        (
            line([f64::NAN, 0.0, 0.0]),
            GuideProblem::NoDirection,
            "unit vector",
        ),
    ] {
        let refusal = set(&mut document, &[kept[0], guide]).unwrap_err();
        assert_eq!(
            refusal,
            CanonicalError::InvalidGuide {
                index: 1,
                problem: expected
            }
        );
        let text = refusal.to_string();
        assert!(text.contains("guide 2") && text.contains(says), "{text}");
        assert_eq!(document.current().guides(), kept);
    }
    let too_many = vec![kept[0]; MAX_GUIDES + 1];
    let refusal = set(&mut document, &too_many).unwrap_err();
    assert!(refusal.to_string().contains("at most 1000"), "{refusal}");
    assert_eq!(document.current().guides(), kept);
}

#[test]
fn a_line_is_the_same_guide_through_any_of_its_points_either_way() {
    let guide = along_x(600.0);
    let same = Guide::line([-4000.0, 600.0, 0.0], [-1.0, 0.0, 0.0]).unwrap();
    assert!(guide.same_place(&same) && same.same_place(&guide));
    let at = |y_mm| Guide::Point {
        at_mm: [0.0, y_mm, 0.0],
    };
    let turned = Guide::line([0.0, 600.0, 0.0], [1.0, 0.01, 0.0]).unwrap();
    for other in [along_x(600.1), turned, at(600.0)] {
        assert!(!guide.same_place(&other), "{other:?}");
    }
    assert!(at(600.0).same_place(&at(600.0)) && !at(600.0).same_place(&at(600.1)));
    assert!(Guide::line([0.0; 3], [0.0; 3]).is_none());
    assert!(Guide::line([0.0; 3], [f64::INFINITY, 0.0, 0.0]).is_none());
}
