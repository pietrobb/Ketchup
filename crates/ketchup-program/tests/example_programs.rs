//! Every example program is a golden test. Its whole evaluation report (parts,
//! issues, relations, bill of materials) is computed here and compared with
//! `examples/programs/<name>.expected.json`: short lists stay verbatim, a list
//! longer than [`VERBATIM_ITEMS`] keeps its length and its count per `kind`. A
//! change in the evaluator that moves an example shows up as a readable diff of
//! that file, without committing megabytes of generated report (review REPO-1).
//! Regenerate with `KETCHUP_UPDATE_GOLDEN=1 cargo test -p ketchup-program --test
//! integration -- --include-ignored example_program` (the houses are ignored in a step); set
//! `KETCHUP_TEST_REPORT_DIR` as well to get the full reports for comparison.
use ketchup_program::model::Part;
use ketchup_program::{FeatureKind, run};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Lists up to this long are kept whole in the expected report.
const VERBATIM_ITEMS: usize = 24;
/// An expected report larger than this has kept a generated report in the repository.
const EXPECTED_MAX_BYTES: usize = 32 * 1024;

/// The two house programs are the large-house documents (AGENTS.md §6): their golden
/// test is ignored in a step and runs in the full suite.
const LARGE: [&str; 2] = ["house-project.star", "tiny-house.star"];

fn examples(large: bool) -> Vec<PathBuf> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/programs");
    let mut programs = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "star")
                && path
                    .file_name()
                    .is_some_and(|name| LARGE.iter().any(|house| name == *house))
                    == large
        })
        .collect::<Vec<_>>();
    programs.sort();
    programs
}

fn report(program: &Path) -> Value {
    let source = std::fs::read_to_string(program).unwrap();
    let name = program.file_name().unwrap().to_string_lossy();
    let (_, report) =
        run(&name, &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{name}: {error}"));
    assert!(
        report.ok,
        "{name} must evaluate without errors: {:#?}",
        report.issues
    );
    serde_json::to_value(&report).unwrap()
}

fn condense(value: &Value) -> Value {
    match value {
        Value::Array(items) if items.len() > VERBATIM_ITEMS => {
            let mut kinds = BTreeMap::<&str, usize>::new();
            for kind in items.iter().filter_map(|item| item.get("kind")?.as_str()) {
                *kinds.entry(kind).or_default() += 1;
            }
            let mut condensed = Map::new();
            condensed.insert("count".into(), json!(items.len()));
            if !kinds.is_empty() {
                condensed.insert("kinds".into(), json!(kinds));
            }
            Value::Object(condensed)
        }
        Value::Array(items) => Value::Array(items.iter().map(condense).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, field)| (key.clone(), condense(field)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

#[test]
fn every_example_program_matches_its_expected_report() {
    let programs = examples(false);
    assert!(programs.len() >= 3, "the example programs are missing");
    assert_expected_reports(programs);
}

#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_example_programs_match_their_expected_reports() {
    let programs = examples(true);
    assert_eq!(
        programs.len(),
        LARGE.len(),
        "the house programs are missing"
    );
    assert_expected_reports(programs);
}

fn assert_expected_reports(programs: Vec<PathBuf>) {
    let update = ketchup_test_env::update_golden();
    let mut changed = Vec::new();
    for program in programs {
        let report = report(&program);
        let stem = program.file_stem().unwrap().to_string_lossy().into_owned();
        if let Some(path) = ketchup_test_env::report_path(&format!("{stem}.report.json")) {
            std::fs::write(path, pretty(&report)).unwrap();
        }
        let actual = pretty(&condense(&report));
        assert!(
            actual.len() <= EXPECTED_MAX_BYTES,
            "{stem}: expected report of {} bytes keeps too much of the generated report",
            actual.len()
        );
        let golden = program.with_extension("expected.json");
        if update {
            std::fs::write(&golden, &actual).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&golden)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if expected != actual {
            changed.push(golden.display().to_string());
        }
    }
    assert!(
        changed.is_empty(),
        "example reports changed; review and regenerate with KETCHUP_UPDATE_GOLDEN=1: {changed:#?}"
    );
}

/// The features of `body` a click tells no title or no purpose of; those of the part itself
/// when `whole`, else those of a described body cut out of it or joined to it.
fn untold_features(body: &Part, whole: bool, at: &str, untold: &mut Vec<String>) {
    for boolean in body.booleans() {
        let feature = &boolean.tool;
        if feature.is_part_itself() {
            continue;
        }
        // An undescribed piece of a described body is told as that body.
        let told_as_itself = whole
            || feature.is_described()
            || matches!(
                feature.feature_kind(),
                Some(
                    FeatureKind::Hole
                        | FeatureKind::ThroughHole
                        | FeatureKind::Pocket
                        | FeatureKind::Cut
                )
            );
        let at = format!("{at}: {}", feature.name);
        if told_as_itself && (feature.title().is_none() || feature.note().is_none()) {
            untold.push(at);
        } else {
            untold_features(feature, false, &at, untold);
        }
    }
}

/// Review run 1915: a click in the examples, which people open first and an AI takes as
/// templates, told nothing of their openings and mostly nothing of their parts. The two houses
/// are not described yet.
#[test]
fn every_part_and_opening_of_the_small_examples_says_what_it_is_for() {
    let mut untold = Vec::new();
    for program in examples(false) {
        let source = std::fs::read_to_string(&program).unwrap();
        let name = program.file_name().unwrap().to_string_lossy();
        let (evaluated, _) = run(&name, &source, &BTreeMap::new()).unwrap();
        for part in &evaluated.model.parts {
            let at = format!("{name}: {}", part.name);
            if part.title().is_none() || part.note().is_none() {
                untold.push(at.clone());
            }
            untold_features(&part.with_features_told(), true, &at, &mut untold);
        }
    }
    assert!(untold.is_empty(), "{}: {untold:#?}", untold.len());
}

/// Review 2026-10-29: no example used `bar_stock`, `sheet_stock`, `price`,
/// `connector()` or a buildup's `"sheet"`, so the cutting plan, the quote and
/// the catalogued connector had unit tests only. The sheathed wall uses them
/// all: its studs and boards are cut from the declared stock with nothing left
/// unplanned, the quote prices everything it counts and nothing else, and the
/// joist hangs on an SAE380 hanger rated from its ETA.
#[test]
fn an_example_cuts_from_stock_prices_its_quote_and_hangs_a_joist_on_a_connector() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/programs/sheathed-wall.star");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let evaluation = ketchup_program::evaluate("sheathed-wall.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let bom = ketchup_program::bom::bom(&evaluation.model);
    let mut planned = bom
        .cutting
        .iter()
        .map(|plan| {
            assert_eq!(plan.unplaced, [], "{}", plan.material);
            assert!(!plan.layouts.is_empty(), "{}", plan.material);
            plan.material.as_str()
        })
        .collect::<Vec<_>>();
    planned.sort();
    planned.dedup();
    assert_eq!(planned, ["KVH C24", "OSB"]);
    let quote = bom.quote.expect("the example declares prices");
    assert_eq!(quote.unpriced, [], "{quote:?}");
    assert_eq!(quote.unused_prices, Vec::<String>::new(), "{quote:?}");
    assert!(quote.total > 0.0, "{quote:?}");
    assert!(
        quote
            .lines
            .iter()
            .any(|line| line.item == "OSB" && line.basis.as_deref() == Some("stock")),
        "{quote:?}"
    );
    let (_, report) = run("sheathed-wall.star", &source, &BTreeMap::new()).unwrap();
    let hanger = report
        .joints
        .iter()
        .find(|check| check.fastener.as_deref() == Some("SAE380"))
        .unwrap_or_else(|| panic!("{:?}", report.joints));
    let rating = hanger.rating.as_ref().expect("catalogued");
    assert!(rating.source.contains("ETA-06/0270"), "{}", rating.source);
}

#[test]
fn a_long_list_keeps_its_count_and_kinds() {
    let items = (0..=VERBATIM_ITEMS)
        .map(|index| json!({ "kind": if index % 2 == 0 { "contact" } else { "gap" } }))
        .collect::<Vec<_>>();
    let short = json!({ "relations": items[..VERBATIM_ITEMS] });
    assert_eq!(condense(&short), short);
    assert_eq!(
        condense(&json!({ "relations": items })),
        json!({ "relations": { "count": VERBATIM_ITEMS + 1, "kinds": { "contact": 13, "gap": 12 } } })
    );
    let plain = (0..=VERBATIM_ITEMS).collect::<Vec<_>>();
    assert_eq!(
        condense(&json!({ "values": plain })),
        json!({ "values": { "count": VERBATIM_ITEMS + 1 } })
    );
}
