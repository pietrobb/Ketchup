//! Every text the window asks its catalog for is there; a missing one is shown as its key.

use ketchup_interaction::LocaleCatalog;
use std::path::Path;

fn sources(directory: &Path, into: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            into.push(std::fs::read_to_string(path).unwrap());
        }
    }
}

/// The keys written as the first argument of `call` in `source`.
fn keys<'a>(source: &'a str, call: &str) -> Vec<&'a str> {
    (source.split(call).skip(1))
        .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split_once('"'))
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn no_text_of_the_window_is_missing() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let catalog = LocaleCatalog::english();
    let asked: Vec<&str> = files
        .iter()
        .flat_map(|source| {
            ["catalog.text(", "catalog.text_because(", "catalog.format("]
                .map(|call| keys(source, call))
        })
        .flatten()
        .collect();
    assert!(asked.len() > 500, "{} texts found", asked.len());
    let missing: Vec<&&str> = asked.iter().filter(|key| !catalog.contains(key)).collect();
    assert!(missing.is_empty(), "{missing:?}");
}
