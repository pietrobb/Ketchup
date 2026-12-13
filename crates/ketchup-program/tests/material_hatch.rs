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

/// WP-1.2 done: every material of the two house programs is cut with a hatch of its own on
/// their plans and sections, none left a shade of its colour.
#[test]
#[ignore = "large-house: runs in full suite"]
fn large_house_programs_cut_every_material_with_its_hatch() {
    use ketchup_model::drawing_hatches::HatchTable;

    let standard = HatchTable::standard().expect("the library table reads");
    for name in ["tiny-house.star", "house-project.star"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/programs")
            .join(name);
        let source = std::fs::read_to_string(&path).unwrap();
        let (evaluated, _) =
            run(name, &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
        let table = standard
            .with_materials(evaluated.model.material_hatches.clone())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let mut unhatched = evaluated
            .model
            .parts
            .iter()
            .map(|part| part.material.as_deref().unwrap_or("(none)"))
            .filter(|material| table.for_material(material).is_none())
            .collect::<Vec<_>>();
        unhatched.sort_unstable();
        unhatched.dedup();
        assert_eq!(unhatched, Vec::<&str>::new(), "{name}");
    }
}
