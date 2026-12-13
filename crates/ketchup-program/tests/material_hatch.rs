//! material_hatch(): a program gives its own material names the hatches of the drawing
//! library, which the plans and sections draw their cuts with (permit set WP-1.2).
use ketchup_program::run;
use std::collections::BTreeMap;

#[test]
fn a_material_takes_a_hatch_of_the_library_and_an_unknown_hatch_is_refused_by_name() {
    let source = "box(\"slab\", (1000, 1000, 200), material = \"betón\")
material_hatch(\"betón\", \"concrete\")
";
    let (evaluated, _) =
        run("hatch.star", source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        evaluated.model.material_hatches,
        BTreeMap::from([("betón".to_owned(), "concrete".to_owned())])
    );

    let Err(error) = run(
        "hatch.star",
        "material_hatch(\"betón\", \"beton\")\n",
        &BTreeMap::new(),
    ) else {
        panic!("a hatch the library has not got was accepted");
    };
    let error = format!("{error:#}");
    assert!(error.contains("\"beton\""), "{error}");
    assert!(error.contains("reinforced concrete"), "{error}");
}
