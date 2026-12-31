//! `free_space()`: what the boxes leave open of a part near a kept-free space
//! is settled on the exact solids with every check of the program.
use ketchup_application::{
    DocumentSession, SessionSettings, program_isolation::CheckDeadline, verify_rule_program_exact,
};
use ketchup_model::document::RuleProgramSource;
use ketchup_program::Issue;
use serde_json::{Value, json};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

/// The free-space issues of `source` after an exact check with `time` for it, its
/// exit code and what the check says of the spaces.
fn checked(source: &str, time: Duration) -> (Vec<Issue>, u8, Value) {
    let mut session = DocumentSession::new(SessionSettings::default());
    let program = RuleProgramSource {
        variants: Default::default(),
        file_name: "landing.star".into(),
        source: source.to_owned(),
        overrides: Default::default(),
    };
    session.apply_rule_program(program, false).unwrap();
    let held = session.rule_program().expect("a program owns the document");
    let (evaluated, mut report) =
        ketchup_program::run(&held.file_name, &held.source, &held.overrides).unwrap();
    let exact = verify_rule_program_exact(
        &session.snapshot(),
        &evaluated.model,
        &mut report,
        session.container_data(),
        None,
        CheckDeadline::after(time),
        Arc::new(AtomicBool::new(false)),
    );
    let code = report.exit_code();
    let issues = (report.issues.into_iter())
        .filter(|issue| issue.kind.starts_with("free_space"))
        .collect();
    let spaces = exact.map_or(Value::Null, |exact| exact["free_spaces"].clone());
    (issues, code, spaces)
}

const LONG: Duration = Duration::from_secs(600);
const SQUARE: &str = "post=box('post',(200,200,2000),grounded=True)\n";
const ROUNDED: &str = "post=extrude('post',profile=round_corners([[0,0],[200,0],[200,200],[0,200]],20),distance=2000,grounded=True)\n";
const LANDING: &str = "free_space('landing',(900,900,2000),at=(-350,-350,0))\n";

/// Review run 2022: a post with rounded corners in the middle of a landing was
/// only a warning without a number, the same as one that left the space free.
#[test]
fn a_rounded_post_in_a_landing_is_an_error_with_the_way_out_like_a_square_one() {
    let _turn = crate::integration_support::file_turn();
    let mut way_out = json!({"value": 550.0, "unit": "mm",
        "required": {"comparison": "<=", "value": 0.0}});
    for (post, said) in [(SQUARE, None), (ROUNDED, Some("failed"))] {
        let (issues, code, spaces) = checked(&format!("{post}{LANDING}"), LONG);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].kind, "free_space_occupied", "{issues:?}");
        assert_eq!(issues[0].parts, ["post"]);
        assert_eq!(json!(issues[0].measured), way_out, "{post}");
        assert_eq!(code, 1);
        // The boxes settle the square post, the solids the rounded one.
        assert_eq!(spaces["state"].as_str(), said, "{spaces}");
        way_out["bound"] = json!("at_most");
    }
}

/// What the rounding, a hole or a trim took off the part leaves the space free,
/// and so does a face the part only touches it with.
#[test]
fn a_space_only_the_box_of_a_part_reaches_into_is_free() {
    let _turn = crate::integration_support::file_turn();
    let bored = format!("{SQUARE}hole(post,'z+',at=(100,100),diameter=20,depth=50)\n");
    let two_bodies = format!(
        "{ROUNDED}far=extrude('far',profile=round_corners([[0,0],[80,0],[80,80],[0,80]],20),distance=500,at=(1000,0,0),grounded=True)\n"
    );
    for (part, space, occupied) in [
        (ROUNDED, "(4,4,2000),at=(0,0,0)", &[][..]),
        (ROUNDED, "(40,40,2000),at=(0,0,0)", &["post"]),
        (ROUNDED, "(300,300,300),at=(200,0,0)", &[]),
        (&bored, "(8,8,30),at=(96,96,1960)", &[]),
        (&bored, "(8,8,60),at=(96,96,1930)", &["post"]),
        // Each part has its own answer.
        (&two_bodies, "(804,4,400),at=(200,0,0)", &[]),
        (&two_bodies, "(850,50,400),at=(196,0,0)", &["post", "far"]),
    ] {
        let source = format!("{part}free_space('kept',{space})\n");
        let (issues, code, spaces) = checked(&source, LONG);
        let mut found: Vec<_> = issues.iter().map(|issue| issue.parts[0].as_str()).collect();
        found.sort_unstable_by_key(|part| *part == "far");
        assert_eq!(found, occupied, "{source}{issues:?} {spaces}");
        assert!(
            (issues.iter()).all(|issue| issue.kind == "free_space_occupied"),
            "{issues:?}"
        );
        assert_eq!(code, u8::from(!occupied.is_empty()), "{source}");
    }
}

/// A check that did not get to the space leaves it open and says why, and `ignore=`
/// asks for none.
#[test]
fn a_space_the_check_did_not_get_to_stays_open() {
    let _turn = crate::integration_support::file_turn();
    let (issues, code, _) = checked(&format!("{ROUNDED}{LANDING}"), Duration::ZERO);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].kind, "free_space_unverified");
    assert!(issues[0].measured.is_none());
    assert!(
        issues[0].hint.contains("did not finish (time_limit)"),
        "{issues:?}"
    );
    assert_eq!(code, 3);
    let ignored = LANDING.replace("0))", "0),ignore=[post])");
    let (issues, code, spaces) = checked(&format!("{ROUNDED}{ignored}"), LONG);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!((code, spaces), (0, Value::Null));
}
