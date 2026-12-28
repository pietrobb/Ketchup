//! A variable a loop overwrites by mistake reaches the report (Industruino's box, 2026-12-27:
//! a loop over the LEDs took over `LY`, the axis of the DIN rail, and the rail stood 21 mm off).
use ketchup_program::changes::Renames;
use ketchup_program::exact::ExactShapes;
use ketchup_program::{
    Evaluated, Issue, LOOP_OVERWRITES_VARIABLE, ProgramError, Report, ReportChanges, Severity,
    evaluate, refine, report, report_before_exact,
};
use std::collections::BTreeMap;

const BOX: &str = "def hp(ref):
    return {\"D1\": (20, 81), \"D2\": (30, 81)}[ref]
WIDTH = 120
LY = WIDTH / 2
LF0, LF1 = LY - 17.5, LY + 17.5
box(\"base\", (200, WIDTH, 5), grounded=True)
for ref in (\"D1\", \"D2\"):
    LX, LY = hp(ref)
    box(ref, (2, 2, 5), at=(LX, LY, 5))
box(\"rail\", (200, 27, 1), at=(0, LY - 13.5, 5))
";

fn evaluated(source: &str) -> Evaluated {
    evaluate("box.star", source, &BTreeMap::new()).unwrap()
}

fn told(report: &Report) -> Vec<&Issue> {
    (report.issues.iter())
        .filter(|issue| issue.kind == LOOP_OVERWRITES_VARIABLE)
        .collect()
}

#[test]
fn the_rail_axis_a_loop_took_over_is_told_with_its_name_and_lines_and_blocks_nothing() {
    let evaluated = evaluated(BOX);
    let rail = (evaluated.model.parts.iter()).find(|part| part.name == "rail");
    assert_eq!(rail.unwrap().at_mm[1], 67.5, "21 mm off its place, 46.5");
    let report = report(&evaluated);
    let told = told(&report);
    assert_eq!(told.len(), 1, "{:#?}", report.issues);
    assert_eq!(told[0].severity, Severity::Warning);
    assert_eq!(
        told[0].message,
        "LY is set at line 4, but the loop at line 7 gives it another value at line 8, and line 10 uses what the loop left in it"
    );
    let lines: Vec<_> = (told[0].source_lines.iter())
        .map(|lines| lines.first)
        .collect();
    assert_eq!(lines, [4, 7, 8, 10]);
}

#[test]
fn a_name_of_its_own_in_the_loop_ends_the_warning() {
    let own = BOX.replace("LX, LY = hp(ref)", "LEDX, LEDY = hp(ref)");
    let own = own.replace("at=(LX, LY, 5)", "at=(LEDX, LEDY, 5)");
    let evaluated = evaluated(&own);
    let rail = (evaluated.model.parts.iter()).find(|part| part.name == "rail");
    assert_eq!(rail.unwrap().at_mm[1], 46.5);
    assert_eq!(told(&report(&evaluated)), Vec::<&Issue>::new());
}

/// The exact check and checks that stop look at the model, which no longer tells it.
#[test]
fn the_warning_stays_after_the_exact_check_and_when_the_checks_stop() {
    let evaluated = evaluated(BOX);
    let mut before = report_before_exact(&evaluated);
    assert_eq!(told(&before).len(), 1);
    before.apply_refined(refine(&evaluated.model, &ExactShapes::default()));
    assert_eq!(told(&before).len(), 1, "{:#?}", before.issues);
    assert_eq!(before, report(&evaluated));
    let stopped = ProgramError {
        code: "time_limit",
        message: "the checks ran out of time".to_owned(),
        location: None,
    };
    assert_eq!(told(&Report::unfinished(&evaluated, &stopped)).len(), 1);
}

#[test]
fn an_edit_tells_the_warning_it_brings_and_not_one_whose_lines_it_only_moved() {
    let whole = |source: &str| report(&evaluated(source));
    let of = |before: &str, after: &str| {
        ReportChanges::between(&whole(before), &Renames::new(), &whole(after))
            .issues
            .into_iter()
            .filter(|change| change.about == LOOP_OVERWRITES_VARIABLE)
            .map(|change| (change.before.is_some(), change.after.is_some()))
            .collect::<Vec<_>>()
    };
    let without = BOX.replace("LX, LY = hp(ref)", "LX = hp(ref)[0]");
    assert_eq!(of(&without, BOX), [(false, true)]);
    assert_eq!(of(BOX, &without), [(true, false)]);
    assert_eq!(of(BOX, &format!("# The box.\n{BOX}")), []);
}

/// None of the programs shipped with Ketchup, and not its library, is told wrongly.
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_and_the_other_example_programs_overwrite_no_variable() {
    let programs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/programs");
    let mut seen = 0;
    for entry in std::fs::read_dir(programs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "star") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        // One that needs its files beside it is not for this test.
        if let Ok(evaluated) = evaluate(name, &source, &BTreeMap::new()) {
            assert_eq!(evaluated.loop_overwrites, [], "{name}");
            seen += 1;
        }
    }
    assert!(seen > 3, "{seen} programs");
}
