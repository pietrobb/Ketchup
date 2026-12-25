//! Whole groups deleted in the program that makes them.
use ketchup_application::copies::CopyRoots;
use ketchup_application::program_delete::delete_in_program;
use ketchup_application::{DocumentSession, SessionSettings};
use ketchup_model::document::{RuleProgramSource, Snapshot};

fn source(text: &str) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "delete.star".to_owned(),
        source: text.to_owned(),
        overrides: Default::default(),
    }
}

fn document(text: &str) -> Snapshot {
    let mut session = DocumentSession::new(SessionSettings::default());
    session.apply_rule_program(source(text), false).unwrap();
    session.snapshot()
}

fn roots(snapshot: &Snapshot, names: &[&str]) -> CopyRoots {
    CopyRoots {
        parts: (snapshot.occurrences())
            .filter(|part| names.contains(&part.name()))
            .map(|part| part.id())
            .collect(),
        groups: (snapshot.groups())
            .filter(|group| names.contains(&group.name()))
            .map(|group| group.id())
            .collect(),
    }
}

/// The program `text` without `names`, or why it cannot lose them.
fn without(text: &str, names: &[&str]) -> Result<String, String> {
    let snapshot = document(text);
    delete_in_program(&source(text), None, &snapshot, roots(&snapshot, names))
        .map(|rewritten| rewritten.source.source)
        .map_err(|refusal| refusal.reason_text().to_owned())
}

const PAIR: &str = "a = box(\"a\", (20, 60, 40))\n\
    b = box(\"b\", (20, 60, 40), at=(20, 0, 0))\n\
    pair = group(\"pair\", [a, b])\n\
    c = box(\"c\", (20, 60, 40), at=(40, 0, 0))\n";

#[test]
fn a_group_goes_with_every_line_about_it() {
    let text = format!(
        "{PAIR}c2 = box(\"c2\", (20, 60, 40), at=(60, 0, 0))\n\
         row = group(\"row\", [pair, c])\n\
         add_to_group(row, [c2])\n\
         tag([a, c], \"oak\")\n\
         tag(\"b\", \"pine\")\n\
         move(a, by=(0, 0, 5))\n\
         both = [\"a\", c]\n\
         tag(both, \"both\")\n\
         joint(\"b\", c, kind=\"screw\")\n"
    );
    assert_eq!(
        without(&text, &["pair"]).unwrap(),
        "c = box(\"c\", (20, 60, 40), at=(40, 0, 0))\n\
         c2 = box(\"c2\", (20, 60, 40), at=(60, 0, 0))\n\
         row = group(\"row\", [c])\n\
         add_to_group(row, [c2])\n\
         tag([c], \"oak\")\n\
         both = [c]\n\
         tag(both, \"both\")\n"
    );
    assert_eq!(
        without(&text, &["pair", "c2"]).unwrap(),
        "c = box(\"c\", (20, 60, 40), at=(40, 0, 0))\n\
         row = group(\"row\", [c])\n\
         tag([c], \"oak\")\n\
         both = [c]\n\
         tag(both, \"both\")\n"
    );
}

#[test]
fn a_whole_loop_goes_when_all_it_makes_goes() {
    let text = format!(
        "legs = []\n\
         for x in [0, 1]:\n    \
             legs.append(box(\"leg %d\" % x, (20, 20, 40), at=(x * 20, 0, 100)))\n\
         group(\"legs\", legs)\n\
         {PAIR}"
    );
    let left = without(&text, &["legs"]).unwrap();
    assert_eq!(left, format!("legs = []\n{PAIR}"));
}

#[test]
fn a_program_that_needs_the_group_keeps_it_and_says_which_line() {
    // Made by a loop that makes the other one too.
    let doors = "for x in [0, 100]:\n    \
            leaf = box(\"leaf %d\" % x, (20, 60, 40), at=(x, 0, 0))\n    \
            group(\"door %d\" % x, [leaf])\n";
    let refusal = without(doors, &["door 0"]).unwrap_err();
    assert!(refusal.contains("line 1"), "{refusal}");
    // Another part is made from it.
    let copied = format!("{PAIR}mirrored(a, \"m\", point=(100, 0, 0), normal=(1, 0, 0))\n");
    assert!(without(&copied, &["pair"]).is_err());
    // The other branch makes something else.
    let branch = format!(
        "{PAIR}if True:\n    d = box(\"d\", (20, 60, 40), at=(60, 0, 0))\n    group(\"g\", [d])\n"
    );
    assert!(without(&branch, &["g"]).unwrap_err().contains("condition"));
    // Nothing would be left.
    assert!(without(PAIR, &["pair", "c"]).is_err());
}

/// A material named as the deleted part is not the part.
#[test]
fn a_text_that_only_reads_as_the_name_stays() {
    let text = format!("material_weight(\"a\", kg_m3=700, source=\"measured\")\n{PAIR}");
    let left = without(&text, &["pair"]).unwrap();
    assert!(
        left.starts_with("material_weight(\"a\", kg_m3=700, source=\"measured\")\n"),
        "{left}"
    );
}
