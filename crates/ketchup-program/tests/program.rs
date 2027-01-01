use ketchup_program::model::{ProgramModel, ProgramPartBody};
use ketchup_program::{COLLISION_UNVERIFIED, Severity, run, validate};
use std::collections::BTreeMap;

const CABINET: &str = include_str!("../../../examples/programs/cabinet.star");

fn eval(source: &str) -> ProgramModel {
    run("test.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"))
        .0
        .model
}

#[test]
fn groups_preserve_part_frames_and_reject_ambiguous_membership() {
    let base = "a = box(\"a\", (10,20,30), at=(100,200,300))\n";
    let model = eval(&format!(
        "{base}g = group(\"inner\", [a])\ngroup(\"outer\", [g])\n"
    ));
    assert_eq!(model.part("a").unwrap().at_mm, [100.0, 200.0, 300.0]);
    assert_eq!(model.groups[0].members, ["a"]);
    assert_eq!(model.groups[1].members, ["inner"]);
    for (suffix, message) in [
        ("group(\"g\", [a,a])", "twice"),
        (
            "group(\"g\", [\"missing\"])",
            "declare the part or group first",
        ),
        (
            "group(\"g\", [a])\ngroup(\"other\", [a])",
            "only one parent",
        ),
        ("group(\"a\", [])", "unique part or group name"),
        ("group(\"g\", [])\nbox(\"g\", (1,1,1))", "must be unique"),
        ("group(\"g\", [\"g\"])", "declare the part or group first"),
    ] {
        let error = run("groups.star", &format!("{base}{suffix}"), &BTreeMap::new()).unwrap_err();
        assert!(error.message.contains(message), "{error}");
    }
}

#[test]
fn a_part_is_described_beside_its_name_and_the_cut_list_does_not_change() {
    let base = "a = box(\"a\", (10,20,30), material=\"oak\")\n";
    let described = format!(
        "{base}describe(a, title=\"Leg\")\ndescribe(\"a\", note=\" Holds the top.\\nFront left. \")\n\
         k = component(\"k\", [a])\ninstance(\"k2\", k, at=(500,0,0))\n"
    );
    let model = eval(&described);
    for name in ["a", "k2/a"] {
        let part = model.part(name).unwrap();
        assert_eq!(part.title(), Some("Leg"), "{name}");
        assert_eq!(part.note(), Some("Holds the top.\nFront left."), "{name}");
    }
    let table = |model: &ProgramModel| {
        ketchup_program::cut_list::cut_list_table(model, |name| name == "a")
            .csv(ketchup_program::table::DecimalSeparator::Point)
    };
    assert_eq!(table(&model), table(&eval(base)));
    for (suffix, message) in [
        ("describe(a)", "give title=, note= or both"),
        ("describe(a, title=\" \")", "describe() title"),
        ("describe(a, note=\" \")", "note must be"),
        ("describe(\"b\", note=\"x\")", "unknown part \"b\""),
        (
            "box(\"b\", (1,1,1), attributes={\"card:note\": \"x\"})",
            "describe(part, title=, note=)",
        ),
        (
            "component(\"k\", [a])\ndescribe(a, note=\"x\")",
            "changed after component()",
        ),
    ] {
        let error = run("card.star", &format!("{base}{suffix}"), &BTreeMap::new()).unwrap_err();
        assert!(error.message.contains(message), "{error}");
    }
}

#[test]
fn a_hole_a_pocket_and_a_cut_are_described_by_what_they_return() {
    let base = "a = box(\"a\", (100,60,10), material=\"oak\")\n\
                h = hole(a, \"z+\", at=(20,20), diameter=4, depth=6, id=\"screw\")\n\
                p = pocket(a, \"z+\", rect=(50,20,80,26), depth=4, id=\"groove\")\n\
                c = cut(a, profile=[[\"s\",(10,40),(30,40)],[\"e\",(30,40),(30,50)],[\"n\",(30,50),(10,50)],[\"w\",(10,50),(10,40)]], name=\"window\", through=True)\n";
    let described = format!(
        "{base}describe(h, title=\"Screw hole\", note=\"Holds the lid.\")\n\
         describe(p, title=\"Groove\")\ndescribe(c, note=\"Lets the light in.\")\n\
         copy(a, \"b\")\n"
    );
    let model = eval(&described);
    for name in ["a", "b"] {
        let part = model.part(name).unwrap();
        assert!(part.has_features(), "{name}");
        assert_eq!((part.title(), part.note()), (None, None), "{name}");
        let told = (part.with_features_told().booleans())
            .map(|boolean| {
                let tool = &boolean.tool;
                let text = |text: Option<&str>| text.map(str::to_owned);
                (tool.name.clone(), text(tool.title()), text(tool.note()))
            })
            .collect::<Vec<_>>();
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            told,
            [
                (
                    "screw".to_owned(),
                    some("Screw hole"),
                    some("Holds the lid.")
                ),
                ("groove".to_owned(), some("Groove"), None),
                ("window".to_owned(), None, some("Lets the light in.")),
            ],
            "{name}"
        );
    }
    let plain = eval(&format!("{base}copy(a, \"b\")\n"));
    let bare = plain.part("a").unwrap().with_features_told();
    assert_eq!(bare.booleans().count(), 3);
    assert!(bare.booleans().all(|boolean| !boolean.tool.is_described()));
    let (own, bare) = (model.part("a").unwrap(), plain.part("a").unwrap());
    assert!(own.solid_shapes_like(bare));
    let table = |model: &ProgramModel| {
        ketchup_program::cut_list::cut_list_table(model, |_| true)
            .csv(ketchup_program::table::DecimalSeparator::Point)
    };
    assert_eq!(table(&model), table(&plain));
}

/// Review run 1923: trim() and split() left an end told as a removed body nothing is said of.
/// One operation alone is said to be the part itself, unless it is described after all.
#[test]
fn a_trimmed_or_split_end_is_the_part_itself_and_what_was_cut_before_is_not() {
    let model = eval(
        "a = box(\"a\", (100,60,40))\nhole(a, \"z+\", at=(20,20), diameter=4, depth=6, id=\"screw\")\n\
         subtract(a, box(\"slot\", (4,60,4), tool=True), name=\"slot\")\n\
         trim(a, (0,0,30), (0,0,1), name=\"top\")\nsplit(a, (50,0,0), (1,0,0), name=\"b\")\n\
         trim(a, (0,50,0), (0,1,0), name=\"bevel\")\n\
         describe(struct(part=\"a\", id=\"bevel\"), title=\"Bevel\")\n\
         bore = hole(\"b\", \"x+\", at=(20,20), diameter=4, depth=6, id=\"bore\")\n\
         describe(bore, whole=True)\n",
    );
    for (name, expected) in [
        ("a", vec!["screw", "slot", "Bevel"]),
        ("b", vec!["screw", "slot"]),
    ] {
        let part = model.part(name).unwrap().with_features_told();
        let told = (part.booleans())
            .filter(|boolean| !boolean.tool.is_part_itself())
            .map(|boolean| boolean.tool.title().unwrap_or(&boolean.name).to_owned())
            .collect::<Vec<_>>();
        // The kernel's name of a hole ends with its id.
        assert_eq!(told.len(), expected.len(), "{name}: {told:?}");
        for (told, expected) in told.iter().zip(expected) {
            assert!(told.contains(expected), "{name}: {told}");
        }
    }
}

/// The helpers built on hole(), pocket(), subtract() and union() pass on what is said of
/// their feature, never of the whole part.
#[test]
fn a_feature_made_by_a_library_helper_is_described_and_the_part_is_not() {
    let square = "[(40,20),(50,20),(50,30),(40,30)]";
    let model = eval(&format!(
        "a = box(\"a\", (100,60,20), material=\"oak\")\n\
         describe(groove(a, \"z+\", along=\"x\", width=4, depth=5, offset=50), title=\"groove\")\n\
         describe(rabbet(a, \"z+\", \"v-\", width=4, depth=5), title=\"rabbet\")\n\
         for h in hole_row(a, \"z+\", start=(10,10), step=10, count=2, diameter=3, depth=5):\n    \
             describe(h, title=\"pin\")\n\
         pocket_shape(a, \"z+\", {square}, 5, title=\"slot\", note=\"Lets the heat out.\")\n\
         boss(a, \"x+\", [(5,5),(15,5),(15,15),(5,15)], 8, title=\"lever\")\n\
         countersunk_hole(a, \"z+\", (80,30), 4, 10, 8, note=\"Holds the lid.\")\n\
         pocket_shape(a, \"y-\", {square}, 1, name=\"plain\")\n"
    ));
    let part = model.part("a").unwrap();
    assert_eq!((part.title(), part.note()), (None, None));
    let mut told = (part.with_features_told().booleans())
        .filter_map(|boolean| {
            let text = [boolean.tool.title(), boolean.tool.note()];
            text.iter()
                .any(Option::is_some)
                .then(|| text.map(|text| text.unwrap_or("-").to_owned()))
        })
        .collect::<Vec<_>>();
    told.sort();
    assert_eq!(
        told,
        [
            ["-", "Holds the lid."],
            ["groove", "-"],
            ["lever", "-"],
            ["pin", "-"],
            ["pin", "-"],
            ["rabbet", "-"],
            ["slot", "Lets the heat out."],
        ]
    );
}

#[test]
fn a_member_joins_a_group_declared_before_it() {
    let base = "a = box(\"a\", (10,20,30))\ng = group(\"g\", [a])\n\
                b = box(\"b\", (10,20,30), at=(10,0,0))\n";
    let model = eval(&format!(
        "{base}h = group(\"h\", [b])\nadd_to_group(g, [h])\n\
         c = box(\"c\", (1,1,1), at=(20,0,0))\nadd_to_group(\"h\", [c])\n\
         k = component(\"k\", [g])\ninstance(\"k2\", k, at=(0,500,0))"
    ));
    let members = |name: &str| {
        let group = model.groups.iter().find(|group| group.name == name);
        group.unwrap().members.clone()
    };
    assert_eq!(members("g"), ["a", "h"]);
    assert_eq!(members("h"), ["b", "c"]);
    assert_eq!(members("k2/h"), ["k2/b", "k2/c"]);
    for (suffix, message) in [
        ("add_to_group(\"nope\", [b])", "unknown group \"nope\""),
        ("add_to_group(g, [\"nope\"])", "unknown member \"nope\""),
        ("add_to_group(g, [a])", "only one parent"),
        ("add_to_group(g, [b, b])", "only one parent"),
        ("add_to_group(g, [g])", "cannot lie in itself"),
        (
            "h = group(\"h\", [g])\nadd_to_group(g, [h])",
            "cannot lie in itself",
        ),
        (
            "component(\"k\", [g])\nadd_to_group(g, [b])",
            "belongs to component(\"k\")",
        ),
        (
            "instance(\"i\", component(\"k\", [g]), at=(0,500,0))\nadd_to_group(\"i\", [b])",
            "belongs to instance(\"i\")",
        ),
    ] {
        let error = run("groups.star", &format!("{base}{suffix}"), &BTreeMap::new()).unwrap_err();
        assert!(error.message.contains(message), "{suffix}: {error}");
    }
}

fn kinds(source: &str) -> Vec<&'static str> {
    validate(&eval(source))
        .into_iter()
        .map(|issue| issue.kind)
        .collect()
}

fn world_holes(model: &ProgramModel, part: &str, prefix: &str) -> Vec<[i64; 3]> {
    let part = model.part(part).unwrap();
    let mut points: Vec<[i64; 3]> = part
        .finished_holes()
        .filter(|(hole, _)| hole.id.starts_with(prefix))
        .map(|(_, (entry, _))| {
            let world = part.to_world(entry);
            #[allow(clippy::cast_possible_truncation)]
            world.map(|value| (value * 1000.0).round() as i64)
        })
        .collect();
    points.sort_unstable();
    points
}

#[test]
fn cabinet_evaluates_without_issues_and_lists_parts_and_hardware() {
    let (_, report) = run("cabinet.star", CABINET, &BTreeMap::new()).unwrap();
    assert!(report.ok, "{:#?}", report.issues);
    assert_eq!(report.warnings, 0, "{:#?}", report.issues);
    assert_eq!(report.bom.total_parts, 7);
    assert_eq!(report.bom.hardware.len(), 1);
    assert_eq!(report.bom.hardware[0].item, "dowel 8x30");
    assert_eq!(report.bom.hardware[0].count, 8);
    let sides = report
        .bom
        .cut_list
        .iter()
        .find(|row| row.dimensions_mm == [720.0, 350.0, 18.0])
        .unwrap();
    assert_eq!(sides.count, 2);
}

/// A joint that names its fastener without positions (one hanger per joint)
/// used to put 0 pieces in the hardware list.
#[test]
fn a_named_fastener_without_positions_counts_one_piece_per_joint() {
    let source = "a = box(\"a\", (100, 100, 18))\n\
         b = box(\"b\", (100, 100, 18), at = (0, 0, 18))\n\
         c = box(\"c\", (100, 100, 18), at = (0, 0, 36))\n\
         joint(b, a, kind = \"hanger\", fastener = \"hanger 60\")\n\
         joint(c, b, kind = \"hanger\", fastener = \"hanger 60\")\n";
    let (_, report) = run("t.star", source, &BTreeMap::new()).unwrap();
    assert_eq!(report.bom.hardware.len(), 1);
    assert_eq!(report.bom.hardware[0].item, "hanger 60");
    assert_eq!(report.bom.hardware[0].count, 2);
}

/// Review 2026-10-09 (BOM-1, §5.2 step 10): the cut list counted the concept
/// bodies next to the construction, and furniture with them. production()
/// names the parts that are made; the cut list, hardware, machining and the
/// takeoff count only those.
#[test]
fn only_production_parts_reach_the_cut_list_hardware_machining_and_takeoff() {
    let source = format!(
        "{}tag([side, shelf], \"construction\")\n\
         box(\"concept wall\", (18, 450, 600), tags = \"concept\")\n\
         bed = box(\"bed\", (900, 450, 200), at = (0, 0, 1000))\n\
         mattress = box(\"mattress\", (900, 450, 150), at = (0, 0, 1200))\n\
         joint(mattress, bed, kind = \"strap\", fastener = \"strap\")\n\
         production(tags = [\"construction\"])\n",
        side_and_shelf(18.0, "8x30")
    );
    let (evaluated, report) = run("t.star", &source, &BTreeMap::new()).unwrap();
    fn made(rows: Vec<&String>) -> Vec<&str> {
        let mut rows: Vec<_> = rows.into_iter().map(String::as_str).collect();
        rows.sort_unstable();
        rows
    }
    assert_eq!(
        made(
            report
                .bom
                .cut_list
                .iter()
                .flat_map(|row| &row.parts)
                .collect()
        ),
        ["shelf", "side"]
    );
    assert_eq!(report.bom.total_parts, 2);
    assert_eq!(
        made(report.bom.hardware.iter().map(|row| &row.item).collect()),
        ["dowel 8x30"]
    );
    assert_eq!(
        made(report.bom.machining.iter().map(|row| &row.part).collect()),
        ["shelf", "side"]
    );
    let model = &evaluated.model;
    let takeoff = ketchup_program::takeoff::material_takeoff_of_all(model);
    assert_eq!(takeoff.counted_parts, 2);
    assert_eq!(takeoff.excluded_parts, 3);
    assert_eq!(takeoff.outside_program_parts, 0);
    let table = ketchup_program::cut_list::cut_list_table(model, |_| true);
    let csv = table.csv(ketchup_program::table::DecimalSeparator::Point);
    assert!(csv.contains("side") && csv.contains("shelf"), "{csv}");
    assert!(
        !csv.contains("concept") && !csv.contains("mattress"),
        "{csv}"
    );

    // Without production() every part is made, as before.
    let everything = source.replace("production(tags = [\"construction\"])\n", "");
    let (_, report) = run("t.star", &everything, &BTreeMap::new()).unwrap();
    assert_eq!(report.bom.total_parts, 5);
    assert_eq!(report.bom.hardware.len(), 2);

    let error = run(
        "t.star",
        "box(\"a\", (1, 1, 1))\nproduction(tags = [])\n",
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(error.message.contains("name at least one tag"), "{error}");
}

/// Review 2026-10-14 (SCOPE-1): production(tags=) silently dropped the bought
/// parts and bars that carry none of its tags (every rod, nut, washer and bar
/// of the anchored beam), and a misspelled tag emptied the cut list without a
/// word. Both are now issues; what is made does not change.
#[test]
fn a_production_scope_names_the_bought_parts_it_leaves_out_and_a_tag_no_part_carries() {
    let beam = include_str!("../../../examples/programs/anchored-beam.star");
    let issue = |issues: &[ketchup_program::Issue], kind: &str| {
        issues
            .iter()
            .find(|issue| issue.kind == kind)
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} in {issues:#?}"))
    };
    let scoped = format!(
        "{beam}tag([footing, plate, beam] + fins, \"construction\")\n\
         production(tags = [\"construction\"])\n"
    );
    let (evaluated, report) = run("t.star", &scoped, &BTreeMap::new()).unwrap();
    assert!(report.bom.hardware.is_empty(), "{:#?}", report.bom.hardware);
    let left_out = issue(&report.issues, "production_leaves_out_ordered_parts");
    assert_eq!(left_out.severity, Severity::Warning);
    let ordered = evaluated
        .model
        .parts
        .iter()
        .filter(|part| !part.made())
        .map(|part| part.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(ordered.len(), 4 * 3 + 2 * 3 + 8, "{ordered:?}");
    assert_eq!(left_out.parts, ordered);
    assert!(
        left_out.message.contains("18 bought parts") && left_out.message.contains("8 bars"),
        "{}",
        left_out.message
    );
    assert!(
        report
            .issues
            .iter()
            .all(|issue| issue.kind != "production_tag_unused")
    );

    // Tagged, they are ordered and nothing is reported.
    let ordered_too = scoped.replace(
        "production(",
        &format!("tag({ordered:?}, \"construction\")\nproduction("),
    );
    let (_, report) = run("t.star", &ordered_too, &BTreeMap::new()).unwrap();
    assert!(!report.bom.hardware.is_empty());
    assert!(
        report
            .issues
            .iter()
            .all(|issue| !issue.kind.starts_with("production_")),
        "{:#?}",
        report.issues
    );

    // A misspelled tag: nothing is made, which is an error.
    let misspelled = scoped.replace(
        "production(tags = [\"construction\"])",
        "production(tags = [\"construktion\"])",
    );
    let (_, report) = run("t.star", &misspelled, &BTreeMap::new()).unwrap();
    assert_eq!(report.bom.total_parts, 0);
    let unused = issue(&report.issues, "production_tag_unused");
    assert_eq!(unused.severity, Severity::Error);
    assert!(
        unused.message.contains("\"construktion\"") && unused.hint.contains("\"construction\""),
        "{unused:?}"
    );
    assert!(!report.ok);

    // One of two tags misspelled: the other still makes parts, a warning.
    let one_of_two = scoped.replace(
        "production(tags = [\"construction\"])",
        "production(tags = [\"construction\", \"hardwear\"])",
    );
    let (_, report) = run("t.star", &one_of_two, &BTreeMap::new()).unwrap();
    let unused = issue(&report.issues, "production_tag_unused");
    assert_eq!(unused.severity, Severity::Warning);
    assert!(unused.message.contains("\"hardwear\""), "{unused:?}");
}

/// Review 2026-10-31 PG-85: without production() the simple and the
/// detailed copy of one beam (alternatives()) both went to the cutting plan
/// and the quote, 4 m priced for 2 m, without a word.
#[test]
fn counting_more_than_one_alternative_representation_is_a_warning() {
    let source = "box(\"beam simple\", (2000, 100, 200), material = \"KVH\", tags = [\"simple\"])\n\
         box(\"beam detailed\", (2000, 100, 200), material = \"KVH\", tags = [\"detailed\"])\n\
         alternatives([\"simple\", \"detailed\"])\n";
    let (_, report) = run("t.star", source, &BTreeMap::new()).unwrap();
    let counted = report
        .issues
        .iter()
        .find(|issue| issue.kind == "production_counts_alternatives")
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert_eq!(counted.severity, Severity::Warning);
    assert_eq!(counted.parts, ["beam simple", "beam detailed"]);
    assert!(
        counted.message.contains("\"detailed\", \"simple\""),
        "{}",
        counted.message
    );

    let made = format!("{source}production(tags = [\"detailed\"])\n");
    let (_, report) = run("t.star", &made, &BTreeMap::new()).unwrap();
    assert_eq!(report.bom.total_parts, 1);
    assert!(
        report
            .issues
            .iter()
            .all(|issue| issue.kind != "production_counts_alternatives"),
        "{:#?}",
        report.issues
    );
}

/// Review 2026-11-01 PG-104: the hint said to name the representation made in
/// production(tags=[…]); followed, it left every other part out of production unsaid. It
/// names the tags of the other parts made too, and the parts that carry no tag.
#[test]
fn the_hint_for_alternatives_keeps_the_other_parts_made() {
    let source = "box(\"beam simple\", (2000, 100, 200), material = \"KVH\", tags = [\"simple\"])\n\
         box(\"beam detailed\", (2000, 100, 200), material = \"KVH\", tags = [\"detailed\"])\n\
         box(\"plate\", (2000, 100, 20), at = (0, 0, 300), material = \"KVH\", tags = [\"frame\"])\n\
         box(\"post\", (100, 100, 2000), at = (0, 500, 0), material = \"KVH\")\n\
         alternatives([\"simple\", \"detailed\"])\n";
    let (_, report) = run("t.star", source, &BTreeMap::new()).unwrap();
    let counted = report
        .issues
        .iter()
        .find(|issue| issue.kind == "production_counts_alternatives")
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert!(
        counted
            .hint
            .contains("production(tags = [\"detailed\", \"frame\"])"),
        "{}",
        counted.hint
    );
    assert!(counted.hint.contains("post"), "{}", counted.hint);

    // A tag the other representation carries too would bring it back.
    let shared = source.replace("[\"simple\"])\n", "[\"simple\", \"frame\"])\n");
    let (_, report) = run("t.star", &shared, &BTreeMap::new()).unwrap();
    let hint = &(report.issues.iter())
        .find(|issue| issue.kind == "production_counts_alternatives")
        .unwrap_or_else(|| panic!("{:#?}", report.issues))
        .hint;
    assert!(hint.contains("production(tags = [\"detailed\"])"), "{hint}");
    assert!(
        hint.ends_with("give them one of their own first: plate."),
        "{hint}"
    );
}

/// A part of both representations is made once beside either of them.
#[test]
fn a_part_of_both_alternatives_is_not_counted_twice() {
    let source = |first: &str| {
        format!(
            "box('door', (900, 40, 2000), material = 'MDF', tags = [{first}])
box('wall', (900, 100, 2000), at = (0, 500, 0), material = 'KVH', tags = ['detailed'])
alternatives(['simple', 'detailed'])"
        )
    };
    let told = |first: &str| {
        let (_, report) = run("t.star", &source(first), &BTreeMap::new()).unwrap();
        (report.issues.iter()).any(|issue| issue.kind == "production_counts_alternatives")
    };
    assert!(!told("'simple', 'detailed'"));
    assert!(told("'simple'"));
}

#[test]
fn the_cut_list_gives_the_blank_a_push_pull_grew() {
    let (_, report) = run(
        "test.star",
        "top = board(\"top\", (600, 400, 20))\n\
         push_pull(top, face = \"x+\", distance = 30, name = \"longer\")\n",
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(report.bom.cut_list[0].dimensions_mm, [630.0, 400.0, 20.0]);
}

#[test]
fn a_wider_cabinet_recomputes_every_dependent_part_and_hole() {
    let overrides = BTreeMap::from([("width".to_owned(), 700.0)]);
    let (evaluated, report) = run("cabinet.star", CABINET, &overrides).unwrap();
    assert!(report.ok, "{:#?}", report.issues);
    let model = evaluated.model;
    assert_eq!(
        model.part("carcass/bottom").unwrap().size_mm,
        [664.0, 350.0, 18.0]
    );
    assert_eq!(
        model.part("carcass/right").unwrap().at_mm,
        [682.0, 0.0, 0.0]
    );
    assert_eq!(model.part("shelves/1").unwrap().size_mm[0], 662.0);
    // The right side's dowel holes moved with it and still meet the bottom's.
    assert_eq!(
        world_holes(&model, "carcass/right", "dowel:carcass/bottom"),
        world_holes(&model, "carcass/bottom", "dowel:carcass/right"),
    );
    assert_eq!(
        world_holes(&model, "carcass/right", "dowel:carcass/bottom")[0][0],
        682_000
    );
}

#[test]
fn changing_the_dowel_margin_moves_the_holes_in_both_boards() {
    let moved = CABINET.replace(
        "dowels(panel, side, dowel = \"8x30\", margin = 50,",
        "dowels(panel, side, dowel = \"8x30\", margin = 80,",
    );
    assert_ne!(moved, CABINET);
    let before = eval(CABINET);
    let after = eval(&moved);
    let left_after = world_holes(&after, "carcass/left", "dowel:carcass/bottom");
    assert_eq!(
        left_after,
        world_holes(&after, "carcass/bottom", "dowel:carcass/left")
    );
    assert_ne!(
        left_after,
        world_holes(&before, "carcass/left", "dowel:carcass/bottom")
    );
    let ys: Vec<i64> = left_after.iter().map(|point| point[1]).collect();
    assert_eq!(ys, vec![80_000, 270_000]);
}

#[test]
fn dowel_holes_enter_the_shared_face_of_each_board() {
    let model = eval(CABINET);
    let side = model.part("carcass/left").unwrap();
    let bottom = model.part("carcass/bottom").unwrap();
    let side_hole = side
        .holes()
        .find(|hole| hole.id.starts_with("dowel:"))
        .unwrap();
    let bottom_hole = bottom
        .holes()
        .find(|hole| hole.id.starts_with("dowel:carcass/left"))
        .unwrap();
    assert_eq!(side_hole.face, "x+");
    assert_eq!(bottom_hole.face, "x-");
    // 8x30 into the face of an 18 mm side: 12 mm leaves a third; the bottom's
    // edge takes the rest of the dowel, both with 1.5 mm clearance.
    assert!((side_hole.depth_mm - 12.0).abs() < 1e-9);
    assert!((bottom_hole.depth_mm - 21.0).abs() < 1e-9);
    assert!((side_hole.diameter_mm - 8.0).abs() < 1e-9);
}

fn side_and_shelf(thickness: f64, dowel: &str) -> String {
    format!(
        "side = board(\"side\", ({thickness}, 450, 600))\n\
         shelf = board(\"shelf\", (564, 450, {thickness}))\n\
         on(shelf, side, face = \"x+\", align = [\"y-\"])\n\
         move(shelf, by = (0, 0, 200))\n\
         dowels(side, shelf, dowel = \"{dowel}\")\n"
    )
}

fn dowel_depths(model: &ProgramModel) -> (f64, f64) {
    let depth = |part: &str| {
        let part = model.part(part).unwrap();
        let depths: Vec<f64> = part.holes().map(|hole| hole.depth_mm).collect();
        assert!(
            depths.windows(2).all(|pair| pair[0] == pair[1]),
            "{depths:?}"
        );
        depths[0]
    };
    (depth("side"), depth("shelf"))
}

#[test]
fn a_dowel_goes_shallow_into_a_board_face_and_deep_into_the_other_edge() {
    for thickness in [18.0, 19.0] {
        let model = eval(&side_and_shelf(thickness, "8x35"));
        let (face, edge) = dowel_depths(&model);
        assert!(face <= 13.0, "{thickness} mm face hole {face}");
        assert!(thickness - face >= thickness / 3.0 - 1e-9, "{face}");
        assert!(edge > face, "{face} {edge}");
        // Room for the whole dowel plus clearance at both ends.
        assert!(face + edge >= 35.0 + 2.0 * 1.5 - 1e-9, "{face} + {edge}");
        let issues = validate(&model);
        assert!(issues.is_empty(), "{issues:#?}");
    }
    let (face, edge) = dowel_depths(&eval(&side_and_shelf(18.0, "8x35")));
    assert_eq!((face, edge), (12.0, 26.0));
}

#[test]
fn a_dowel_too_long_for_two_board_faces_reports_numbers_without_aborting() {
    let source = "\
a = board(\"a\", (400, 300, 18))
b = board(\"b\", (400, 300, 18))
on(b, a)
dowels(a, b, dowel = \"8x35\")
";
    let (evaluated, report) = run("test.star", source, &BTreeMap::new()).unwrap();
    assert!(!report.ok);
    assert!(evaluated.model.joints.is_empty());
    assert!(
        evaluated
            .model
            .parts
            .iter()
            .all(|part| part.holes().count() == 0)
    );
    let error = report
        .issues
        .iter()
        .map(|issue| issue.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for needed in [
        "8x35",
        "35 mm",
        "18 mm thick",
        "at most 12 mm",
        "shorter dowel",
    ] {
        assert!(error.contains(needed), "{needed:?} missing in {error}");
    }
}

/// A 600 x 450 x 600 carcass of 18 mm boards and one door over its front.
fn cabinet_with_door(door: &str) -> String {
    format!(
        "left = board(\"left\", (18, 450, 600))
right = board(\"right\", (18, 450, 600), at = (582, 0, 0))
bottom = board(\"bottom\", (564, 450, 18), at = (18, 0, 0))
top = board(\"top\", (564, 450, 18), at = (18, 0, 582))
dowels(left, bottom)
dowels(right, bottom)
dowels(left, top)
dowels(right, top)
{door}
cups = hinge(door, left)
"
    )
}

fn holes_of<'a>(model: &'a ProgramModel, part: &str) -> Vec<&'a ketchup_program::model::Hole> {
    model
        .part(part)
        .unwrap()
        .holes()
        .filter(|hole| hole.id.starts_with("hinge:"))
        .collect()
}

#[test]
fn hinges_hang_an_inset_door_across_its_reveal() {
    // Inset: 2 mm reveal all round, front flush with the carcass front.
    let source = cabinet_with_door("door = board(\"door\", (560, 18, 560), at = (20, 0, 20))");
    let (evaluated, report) = run("test.star", &source, &BTreeMap::new()).unwrap();
    assert!(report.issues.is_empty(), "{:#?}", report.issues);
    let model = evaluated.model;
    let cups = holes_of(&model, "door");
    assert_eq!(cups.len(), 2);
    for cup in &cups {
        assert_eq!(cup.face, "y+", "the cups face into the carcass");
        assert!((cup.diameter_mm - 35.0).abs() < 1e-9 && (cup.depth_mm - 13.0).abs() < 1e-9);
        // 4 mm from the hinge edge to the rim: centre 21.5 mm in.
        assert!((cup.at_mm[0] - 21.5).abs() < 1e-9, "{}", cup.at_mm[0]);
    }
    let heights: Vec<f64> = cups.iter().map(|cup| cup.at_mm[1]).collect();
    assert_eq!(heights, vec![100.0, 460.0]);
    let plates = holes_of(&model, "left");
    assert_eq!(plates.len(), 4);
    for plate in &plates {
        assert_eq!(plate.face, "x+", "plates sit on the side's inner face");
        // 37 mm behind the door's inner face (y = 18).
        assert!((plate.at_mm[0] - 55.0).abs() < 1e-9, "{}", plate.at_mm[0]);
    }
    let mut plate_heights: Vec<f64> = plates.iter().map(|plate| plate.at_mm[1]).collect();
    plate_heights.sort_by(f64::total_cmp);
    assert_eq!(plate_heights, vec![104.0, 136.0, 464.0, 496.0]);
    let hinges = report
        .bom
        .hardware
        .iter()
        .find(|row| row.item.starts_with("hinge"))
        .unwrap();
    assert_eq!(
        (hinges.item.as_str(), hinges.count),
        ("hinge 35 mm with plate", 2)
    );
}

/// `hinge()` takes the reveal it finds, so its joint does not say that a hair
/// of one is meant (capability review 1777).
#[test]
fn a_hinged_door_a_hair_from_a_side_is_named_on_either_side() {
    let near = |x: f64, more: &str| {
        let door = format!("door = board(\"door\", (561.7, 18, 560), at = ({x}, 0, 20))");
        let source = cabinet_with_door(&door) + more;
        let (_, report) = run("test.star", &source, &BTreeMap::new()).unwrap();
        (report.issues.iter())
            .map(|issue| {
                format!(
                    "{} {}: {}",
                    issue.kind,
                    issue.parts.join("+"),
                    issue.message
                )
            })
            .collect::<Vec<_>>()
    };
    for (x, side) in [(18.3, "left"), (20.0, "right")] {
        let issues = near(x, "");
        assert_eq!(issues.len(), 1, "{side}: {issues:#?}");
        assert!(
            issues[0].starts_with("near_gap") && issues[0].contains(&format!("{side}+door")),
            "{side}: {issues:#?}"
        );
    }
    let stated = near(18.3, "expect_gap(door, left, 0.3)\n");
    assert!(stated.is_empty(), "{stated:#?}");
}

#[test]
fn hinges_hang_an_overlay_door_on_the_carcass_front() {
    let source = cabinet_with_door("door = board(\"door\", (598, 18, 598), at = (1, -18, 1))");
    let (evaluated, report) = run("test.star", &source, &BTreeMap::new()).unwrap();
    assert!(report.issues.is_empty(), "{:#?}", report.issues);
    let model = evaluated.model;
    for cup in holes_of(&model, "door") {
        assert_eq!(cup.face, "y+");
        assert!((cup.at_mm[0] - 21.5).abs() < 1e-9, "{}", cup.at_mm[0]);
    }
    for plate in holes_of(&model, "left") {
        assert_eq!(plate.face, "x+");
        assert!((plate.at_mm[0] - 37.0).abs() < 1e-9, "{}", plate.at_mm[0]);
    }
}

#[test]
fn a_door_too_far_from_its_side_is_refused_with_the_distance() {
    let source = cabinet_with_door("door = board(\"door\", (550, 18, 560), at = (30, 0, 20))");
    let Err(error) = run("test.star", &source, &BTreeMap::new()) else {
        panic!("a 12 mm reveal is not a hinge");
    };
    assert!(error.to_string().contains("12 mm from the side"), "{error}");
}

#[test]
fn distribute_spaces_shelves_into_equal_compartments() {
    let source = "\
bottom = board(\"bottom\", (564, 450, 18))
top = board(\"top\", (564, 450, 18), at = (0, 0, 582))
shelves = [board(\"shelf %d\" % i, (564, 430, 18), at = (0, 20, 1000)) for i in (1, 2)]
gap = distribute(shelves, bottom, top)
if gap != 176:
    fail(\"gap %s\" % gap)
left = board(\"left\", (18, 450, 600), at = (-18, 0, 0))
right = board(\"right\", (18, 450, 600), at = (564, 0, 0))
dividers = [board(\"divider %d\" % i, (18, 430, 176), at = (900, 20, 18)) for i in (1, 2, 3)]
distribute(dividers, left, right, face = \"x+\")
";
    let model = eval(source);
    let min = |name: &str| model.part(name).unwrap().world_bounds().0;
    assert_eq!((min("shelf 1")[2], min("shelf 2")[2]), (194.0, 388.0));
    // Other directions are kept.
    assert_eq!(min("shelf 1")[1], 20.0);
    // 564 mm less three 18 mm dividers: four gaps of 127.5 mm.
    let xs: Vec<f64> = (1..=3).map(|i| min(&format!("divider {i}"))[0]).collect();
    assert_eq!(xs, vec![127.5, 273.0, 418.5]);
}

#[test]
fn distribute_refuses_parts_that_do_not_fit_with_the_numbers() {
    let source = "\
bottom = board(\"bottom\", (564, 450, 18))
top = board(\"top\", (564, 450, 18), at = (0, 0, 60))
shelves = [board(\"shelf %d\" % i, (564, 430, 18), at = (0, 20, 1000)) for i in (1, 2, 3)]
distribute(shelves, bottom, top)
";
    let Err(error) = run("test.star", source, &BTreeMap::new()) else {
        panic!("54 mm of shelves do not fit into 42 mm");
    };
    assert!(
        error
            .to_string()
            .contains("54 mm thick together but only 42 mm"),
        "{error}"
    );
}

#[test]
fn a_blind_hole_leaving_too_little_material_is_a_warning() {
    let source = "\
p = box(\"p\", (200, 100, 18))
hole(p, \"z+\", at = (100, 50), diameter = 8, depth = 16)
hole(p, \"z+\", at = (150, 50), diameter = 8, depth = 12)
";
    let issues = validate(&eval(source));
    assert_eq!(issues.len(), 1, "{issues:#?}");
    assert_eq!(issues[0].kind, "hole_wall_too_thin");
    assert!(
        issues[0].message.contains("leaving 2 mm"),
        "{}",
        issues[0].message
    );
}

#[test]
fn overlapping_parts_are_reported_with_both_names_and_the_region() {
    let issues = validate(&eval(
        "a = box(\"a\", (100, 100, 18))\nb = box(\"b\", (100, 100, 18), at = (50, 0, 0))\n",
    ));
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, "collision");
    assert_eq!(issues[0].severity, Severity::Error);
    assert_eq!(issues[0].parts, vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(
        issues[0].where_mm,
        Some(([50.0, 0.0, 0.0], [100.0, 100.0, 18.0]))
    );
}

#[test]
fn a_part_seated_in_a_groove_is_not_a_collision() {
    let source = "\
side = board(\"side\", (18, 300, 600))
groove(side, \"x+\", along = \"z\", width = 4, depth = 8, offset = 280)
back = board(\"back\", (4, 4, 600), at = (10, 280, 0))
";
    assert_eq!(kinds(source), Vec::<&str>::new());
    let unseated = source.replace("offset = 280", "offset = 200");
    // The groove lies 80 mm off the back, so it removes none of the
    // 4 x 4 x 600 mm the boxes share (R1126og-PG-1102).
    assert_eq!(kinds(&unseated), vec!["collision"]);
}

/// PRG-4 (review 2026-10-15): the groove of a part turned 45° is a thin
/// diagonal slot, not its world bounding box. A block in the solid wood
/// beside it, inside that box, still collides; a part seated in the turned
/// groove still does not.
#[test]
fn a_groove_of_a_turned_part_seats_only_what_lies_in_the_groove() {
    let side = "\
side = board(\"side\", (18, 300, 600))
groove(side, \"x+\", along = \"z\", width = 4, depth = 8, offset = 280)
rotate(side, axis = (0, 0, 1), angle = 45)
";
    let beside = format!("{side}box(\"pin\", (1.8, 1.8, 100), at = (-187.3, 205.3, 100))\n");
    assert_eq!(kinds(&beside), vec!["collision_unverified"]);
    let seated = format!(
        "{side}back = board(\"back\", (4, 4, 600), at = (10, 280, 0))\n\
         rotate(back, axis = (0, 0, 1), angle = 45)\n"
    );
    assert_eq!(kinds(&seated), Vec::<&str>::new());
}

#[test]
fn a_joint_between_parts_that_do_not_touch_is_an_error() {
    let source = "\
a = box(\"a\", (100, 100, 18))
b = box(\"b\", (100, 100, 18), at = (0, 0, 30))
joint(a, b, kind = \"glue\")
";
    assert!(kinds(source).contains(&"joint_without_contact"));
    let pins = source.replace("kind = \"glue\"", "kind = \"pins\", max_gap = 12");
    assert!(!kinds(&pins).contains(&"joint_without_contact"));
}

#[test]
fn holes_that_break_through_or_leave_the_face_are_errors() {
    let source = "\
p = box(\"p\", (200, 100, 18))
hole(p, \"z+\", at = (100, 50), diameter = 8, depth = 20)
hole(p, \"z+\", at = (2, 50), diameter = 8, depth = 10)
";
    let issues = kinds(source);
    assert!(issues.contains(&"hole_breaks_through"));
    assert!(issues.contains(&"hole_outside_face"));
}

#[test]
fn parts_that_touch_nothing_supported_are_warnings() {
    let issues = validate(&eval(
        "box(\"floor\", (100, 100, 18))\nbox(\"floating\", (100, 100, 18), at = (0, 0, 500))\n",
    ));
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, "floating_part");
    assert_eq!(issues[0].severity, Severity::Warning);
}

/// Review 2026-11-09 PG-245: `check --set Snow_SK=1.5` ended as the program
/// without it would, though it was not evaluated as asked.
#[test]
fn a_set_of_no_parameter_ends_with_exit_code_2_and_names_the_parameter_meant() {
    let directory = std::env::temp_dir().join(format!("ketchup-set-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("box.star");
    std::fs::write(
        &file,
        "s = param(\"snow_sk\", 1.0, min = 0, max = 5)\nbox(\"a\", (10, 10, 10))\n",
    )
    .unwrap();
    let check = |set: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
            .arg("check")
            .arg(&file)
            .args(["--summary", "--set", set])
            .output()
            .unwrap()
    };
    let asked = check("snow_sk=1.5");
    let mistyped = check("Snow_SK=1.5");
    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(asked.status.code(), Some(0), "{asked:?}");
    assert_eq!(mistyped.status.code(), Some(2), "{mistyped:?}");
    assert!(
        String::from_utf8_lossy(&mistyped.stderr).contains("did you mean snow_sk?"),
        "{mistyped:?}"
    );
}

/// Review 2026-11-24 og PG-908: `ketchup-program check` past its deadline said only
/// "checking the program took longer than 60 s", with no cause and nothing to change
/// (AGENTS §2). It is the error the window's worker gives at the same deadline.
#[test]
fn checks_past_their_deadline_name_the_deadline_the_causes_and_what_to_change() {
    let error = ketchup_program::check_time_limit(ketchup_program::CHECK_TIME);
    assert_eq!(error.code, "time_limit");
    for said in [
        "took longer than 60 s together",
        "shorten the program's loops",
        "within 20 mm of many others",
        "a loop that does not move its parts",
    ] {
        assert!(error.message.contains(said), "{said}: {error}");
    }
}

#[test]
fn params_take_overrides_report_unknown_ones_and_check_ranges() {
    let source = "n = param(\"count\", 2, min = 1, max = 4)\nfor i in range(n):\n    box(\"p%d\" % i, (10, 10, 10), at = (20 * i, 0, 0))\n";
    let overrides = BTreeMap::from([("count".to_owned(), 3.0), ("typo".to_owned(), 1.0)]);
    let (evaluated, report) = run("t.star", source, &overrides).unwrap();
    assert_eq!(evaluated.model.parts.len(), 3);
    assert_eq!(report.unused_overrides, vec!["typo".to_owned()]);
    // A default outside its own range is the program's, so it runs and is reported.
    let (_, report) = run(
        "t.star",
        "n = param(\"count\", 5, min = 1, max = 4)\n",
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == "param_out_of_range")
    );
}

/// Review 2026-11-04 r19 (rest of WB-42): an override above `max` was reported only as
/// an issue of the finished model, so `--set shelves=5000` built 5000 shelves for over
/// two minutes first. It is refused where the program declares the parameter, naming it
/// and its range, before anything uses it; the loop below would build 10^6 boxes.
///
/// Review 2026-11-06 P3: refusing it stopped the whole program, so a document
/// saved with a value its program has since narrowed the range of no longer
/// opened. The program uses the default instead, and the override is an error
/// of the model naming it, its range and the default.
#[test]
fn an_override_outside_its_range_is_never_used_and_the_default_is_reported() {
    let source = "n = param(\"shelves\", 4, min = 1, max = 20, whole = True, unit = \"\")\n\
                  d = param(\"depth\", 300, min = 100)\n\
                  for i in range(n):\n    box(\"s%d\" % i, (600, d, 18), at = (0, 0, 20 * i))\n";
    for (name, value, range, default) in [
        ("shelves", 1_000_000.0, "[1, 20]", 4.0),
        ("shelves", 0.0, "[1, 20]", 4.0),
        ("depth", 50.0, "[100, inf]", 300.0),
    ] {
        let overrides = BTreeMap::from([(name.to_owned(), value)]);
        let (evaluated, report) = run("t.star", source, &overrides).unwrap();
        assert_eq!(evaluated.model.parts.len(), 4);
        let param = (evaluated.model.params.iter())
            .find(|param| param.name == name)
            .unwrap();
        assert_eq!(param.value, default);
        let issue = (report.issues.iter())
            .find(|issue| issue.kind == "param_out_of_range")
            .unwrap_or_else(|| panic!("{:#?}", report.issues));
        assert_eq!(issue.severity, Severity::Error);
        assert!(
            issue.message.contains(&format!(
                "param {name} = {value} is outside {range}; the default {default} is used"
            )),
            "{}",
            issue.message
        );
        assert!(!report.ok);
    }
}

/// Review 2026-11-06 PG-182: NaN passed `param()`, as every comparison with it
/// is false; the list showed `f: null` and `box()` failed naming no parameter.
#[test]
fn a_param_that_is_not_finite_is_refused_by_its_name() {
    let source = "f = param(\"f\", 100.0, min = 10, max = 200)\nbox(\"b\", (f, 10, 10))\n";
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let overrides = BTreeMap::from([("f".to_owned(), value)]);
        let error = format!("{:#}", run("t.star", source, &overrides).unwrap_err());
        assert!(error.contains("param f = "), "{error}");
        assert!(error.contains("finite"), "{error}");
    }
    for declared in [
        "param(\"f\", float(\"inf\"))",
        "param(\"f\", 1, min = float(\"nan\"))",
        "param(\"f\", 1, max = float(\"-inf\"))",
    ] {
        let error = format!(
            "{:#}",
            run("t.star", &format!("{declared}\n"), &BTreeMap::new()).unwrap_err()
        );
        assert!(error.contains("param(\"f\")"), "{declared}: {error}");
        assert!(error.contains("finite"), "{declared}: {error}");
    }
}

/// Review 2026-11-06 P3: `min = 5, max = 1` was taken, and the hint to choose
/// a value inside it could not be followed.
#[test]
fn a_param_whose_min_is_above_its_max_is_refused_where_it_is_declared() {
    let error = format!(
        "{:#}",
        run(
            "t.star",
            "param(\"f\", 3, min = 5, max = 1)\n",
            &BTreeMap::new()
        )
        .unwrap_err()
    );
    assert!(
        error.contains("param(\"f\"): min 5 is above max 1"),
        "{error}"
    );
}

/// Review 2026-11-04 r19 (rest of WB-42): `whole = True` with a default written `3.0`
/// gave the program a float, so `range()` failed on it naming no parameter.
#[test]
fn a_whole_param_is_an_int_whatever_its_default_is_written_as() {
    let source = "n = param(\"count\", 3.0, whole = True, unit = \"\")\n\
                  for i in range(n):\n    box(\"p%d\" % i, (10, 10, 10), at = (20 * i, 0, 0))\n";
    let (evaluated, _) = run("t.star", source, &BTreeMap::new()).unwrap();
    assert_eq!(evaluated.model.parts.len(), 3);
    let overrides = BTreeMap::from([("count".to_owned(), 2.0)]);
    let (evaluated, _) = run("t.star", source, &overrides).unwrap();
    assert_eq!(evaluated.model.parts.len(), 2);
}

/// Review 2026-10-26 WB-42: a switch param(…, min = 0, max = 1) took the override 0.001
/// and a count 2.5 without a word. A param declared whole = True takes whole numbers only.
/// Review 2026-11-02 WB-42 (rest): it was an issue of the finished model, so a count used
/// in range() failed there first, with a general error naming no parameter. The value is
/// refused where the program declares the parameter, before anything uses it.
#[test]
fn a_whole_param_refuses_a_fraction() {
    let source = "n = param(\"count\", 2, min = 1, max = 4, whole = True, unit = \"\")\n\
                  s = param(\"switch\", 0, min = 0, max = 1, whole = True, unit = \"\")\n\
                  w = param(\"width\", 0, min = 0, max = 1)\n\
                  for i in range(n):\n    box(\"p%d\" % i, (10, 10, 10), at = (20 * i, 0, 0))\n";
    // Review 2026-11-06 r23 P3: it failed the whole program, while one outside
    // the range was only reported, so a document opened no more once its
    // program said whole = True. It is refused as that one is: reported, and
    // the default used.
    let refused = |source: &str, name: &str, value: f64, written: &str| {
        let overrides = BTreeMap::from([(name.to_owned(), value)]);
        let (evaluated, report) = run("t.star", source, &overrides).unwrap();
        let param = evaluated
            .model
            .params
            .iter()
            .find(|param| param.name == name)
            .unwrap();
        assert_eq!(param.value, param.default, "{name} = {value}");
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.kind == "param_out_of_range"
                    && issue.message.contains(&format!(
                        "param {name} = {written} takes whole numbers under 1e9 only"
                    ))),
            "{:?}",
            report.issues
        );
        evaluated
    };
    for (name, value) in [("count", 2.5), ("switch", 0.001)] {
        let evaluated = refused(source, name, value, &value.to_string());
        assert_eq!(evaluated.model.parts.len(), 2);
    }
    // Review 2026-11-07 P3: one outside the range too was told of whole numbers
    // only, and to drop whole = True, which takes it no more. Review r26 P3:
    // then to widen the range, which takes no fraction either; it is told the
    // whole number of the range nearest it.
    for (value, written, nearest) in [(-0.5, "-0.5", 1), (4.5, "4.5", 4), (1e9, "1000000000", 4)] {
        let overrides = BTreeMap::from([("count".to_owned(), value)]);
        let (_, report) = run("t.star", source, &overrides).unwrap();
        let issue = report
            .issues
            .iter()
            .find(|issue| issue.kind == "param_out_of_range")
            .unwrap();
        assert!(
            issue.message.contains(&format!(
                "param count = {written} is outside [1, 4] and takes whole numbers under 1e9 only"
            )),
            "{}",
            issue.message
        );
        assert_eq!(
            issue.hint,
            format!("Set a whole number inside [1, 4], as {nearest}.")
        );
    }
    // Review 2026-11-04 (rest of WB-42): 1e300 is whole but no int, so range()
    // failed on it with a general type error. (Outside a range, the default is
    // used instead, review 2026-11-06 P3.)
    let unbounded = "n = param(\"count\", 2, whole = True, unit = \"\")\nrange(n)\n";
    for (value, written) in [(1e300, "1e300"), (-1e300, "-1e300"), (3.0e9, "3000000000")] {
        refused(unbounded, "count", value, written);
    }
    let overrides = BTreeMap::from([("count".to_owned(), 3.0), ("width".to_owned(), 0.5)]);
    let (evaluated, report) = run("t.star", source, &overrides).unwrap();
    assert_eq!(evaluated.model.parts.len(), 3);
    assert!(
        report
            .issues
            .iter()
            .all(|issue| issue.kind != "param_not_whole")
    );
    let whole_default = run(
        "t.star",
        "n = param(\"count\", 2.5, whole = True)\n",
        &BTreeMap::new(),
    );
    assert!(
        whole_default
            .unwrap_err()
            .to_string()
            .contains("whole = True needs a whole default")
    );
}

/// Review 2026-11-08 P3 nit: `--set width=1e-320` was told back as a decimal
/// of 378 characters. A number in a message too small or too large to read
/// as a decimal is written with an exponent, as the value given.
#[test]
fn a_tiny_or_huge_param_value_is_written_with_an_exponent_in_its_message() {
    let messages = |source: &str, overrides: BTreeMap<String, f64>| -> Vec<String> {
        let (_, report) = run("t.star", source, &overrides).unwrap();
        report
            .issues
            .into_iter()
            .filter(|issue| issue.kind == "param_out_of_range")
            .map(|issue| issue.message)
            .collect()
    };
    let width = "w = param(\"width\", 1200, min = 600, max = 2400)\nbox(\"a\", (w, 100, 18))\n";
    for (value, written) in [(1e-320, "1e-320"), (-2.5e-12, "-2.5e-12"), (0.25, "0.25")] {
        let found = messages(width, BTreeMap::from([("width".to_owned(), value)]));
        assert!(
            found.iter().any(|message| message
                == &format!(
                    "param width = {written} is outside [600, 2400]; the default 1200 is used"
                )),
            "{found:?}"
        );
    }
    let tiny = "t = param(\"tiny\", 1e-320, min = 1e-9, max = 1000)\nbox(\"a\", (100, 100, 18))\n";
    let found = messages(tiny, BTreeMap::new());
    assert_eq!(found, ["param tiny = 1e-320 is outside [1e-9, 1000]"]);
    let huge = "t = param(\"huge\", 10, max = 1e20)\nbox(\"a\", (100, 100, 18))\n";
    let error = run("t.star", huge, &BTreeMap::new()).unwrap_err();
    assert!(error.message.contains("got 1e20\n"), "{}", error.message);
}

/// PRG-3 (review 2026-10-15): a boolean records a copy of its tool with the
/// tool's own booleans, so two parts cutting each other in turn double in
/// size like a Fibonacci series. The copy is refused at a named bound long
/// before it can exhaust memory; the part as it was stays usable.
#[test]
fn parts_cutting_each_other_in_turn_stop_at_the_boolean_body_bound() {
    let source = "box(\"a\", (40, 40, 10))\nbox(\"b\", (40, 40, 10), at = (20, 0, 0))\n\
                  for i in range(12):\n    subtract(\"a\", \"b\", name = \"a%d\" % i)\n    \
                  subtract(\"b\", \"a\", name = \"b%d\" % i)\n";
    let Err(error) = ketchup_program::evaluate("feud.star", source, &BTreeMap::new()) else {
        panic!("the alternating booleans must be refused");
    };
    let message = error.to_string();
    assert!(
        message.contains(&ketchup_program::eval::MAX_BOOLEAN_BODIES.to_string()),
        "{message}"
    );

    let few = source.replace("range(12)", "range(3)");
    ketchup_program::evaluate("feud.star", &few, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
}

/// Review 2026-10-15 N-6: the per-part bound let each part of a model hold
/// up to `MAX_BOOLEAN_BODIES`; the whole model is bounded too, by name. A tool
/// of 100 bodies cut 99 times from a part gives it 9 901 bodies, under the
/// per-part bound: ten such parts fit the model, eleven do not.
#[test]
fn many_heavily_cut_parts_stop_at_the_model_body_bound() {
    let program = |parts: usize| {
        format!(
            "box(\"tool\", (1, 1, 1), at = (0, 0, -10))\n\
             for i in range(99):\n    box(\"c%d\" % i, (1, 1, 1), at = (0, 0, -20))\n    \
             subtract(\"tool\", \"c%d\" % i, name = \"t%d\" % i)\n\
             for p in range({parts}):\n    box(\"p%d\" % p, (10, 10, 10), at = (20 * p, 0, 0))\n    \
             for j in range(99):\n        subtract(\"p%d\" % p, \"tool\", name = \"p%d_%d\" % (p, j))\n"
        )
    };
    ketchup_program::evaluate("cuts.star", &program(10), &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let Err(error) = ketchup_program::evaluate("cuts.star", &program(11), &BTreeMap::new()) else {
        panic!("eleven parts must pass the model body bound");
    };
    let message = error.to_string();
    assert!(
        message.contains(&ketchup_program::eval::MAX_MODEL_BODIES.to_string()),
        "{message}"
    );
}

/// Review 2026-10-15 N-7: a chain of parts each cut by the one before nests
/// one boolean per part; past the depth bound it is refused by name.
#[test]
fn a_boolean_chain_stops_at_the_depth_bound() {
    let bound = ketchup_program::eval::MAX_BOOLEAN_DEPTH;
    let chain = |depth: usize| {
        format!(
            "box(\"p0\", (10, 10, 10))\nfor i in range(1, {}):\n    \
             box(\"p%d\" % i, (10, 10, 10), at = (20 * i, 0, 0))\n    \
             subtract(\"p%d\" % i, \"p%d\" % (i - 1))\n",
            depth + 1
        )
    };
    let Err(error) = ketchup_program::evaluate("chain.star", &chain(bound + 1), &BTreeMap::new())
    else {
        panic!("the chain past the bound must be refused");
    };
    let message = error.to_string();
    assert!(
        message.contains("nest") && message.contains(&bound.to_string()),
        "{message}"
    );
    ketchup_program::evaluate("chain.star", &chain(bound), &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
}

/// A program at the part limit still evaluates and still refuses a name
/// that a part, a tool or a group already has, at any position.
#[test]
fn a_program_of_the_maximum_part_count_keeps_part_names_unique() {
    let parts = ketchup_program::eval::MAX_PARTS - 2;
    let source = format!(
        "for i in range({parts}):\n    box(\"part %d\" % i, (1, 1, 1), at = (2 * i, 0, 0))\n\
         box(\"cutter\", (1, 1, 1), tool = True)\ngroup(\"set\", [\"part 0\", \"part 1\"])\n"
    );
    let started = std::time::Instant::now();
    let evaluated = ketchup_program::evaluate("many.star", &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    eprintln!("evaluated {parts} parts in {:?}", started.elapsed());
    assert_eq!(evaluated.model.parts.len(), parts);
    assert_eq!(
        evaluated
            .model
            .part(&format!("part {}", parts - 1))
            .map(|part| part.at_mm),
        Some([2.0 * (parts - 1) as f64, 0.0, 0.0])
    );
    for taken in ["part 0", &format!("part {}", parts - 1), "cutter", "set"] {
        let error = ketchup_program::evaluate(
            "many.star",
            &format!("{source}box(\"{taken}\", (1, 1, 1))\n"),
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert!(
            error.message.contains("already exists"),
            "{taken}: {}",
            error.message
        );
    }
}

/// Each operation joins the feature tree where a full rebuild lists it
/// (operations in order, then the holes, then the pockets), whatever order
/// the program writes them in.
#[test]
fn the_feature_tree_grown_one_operation_at_a_time_equals_a_rebuilt_one() {
    let source = "p = box(\"p\", (200, 100, 30))\n\
        hole(p, \"z+\", at = (20, 20), diameter = 5, depth = 8, id = \"a\")\n\
        pocket(p, \"z+\", rect = (100, 10, 140, 40), depth = 5, id = \"q\")\n\
        cut(p, profile = [(150, 60), (180, 60), (180, 90), (150, 90)], depth = 4, name = \"slot\")\n\
        hole(p, \"z+\", at = (40, 20), diameter = 5, depth = 8, id = \"b\")\n\
        fillet(p, edges = [[\"z+\", \"x+\"]], radius = 2, name = \"round\")\n\
        push_pull(p, face = \"y+\", distance = 10, name = \"longer\")\n\
        pocket(p, \"z+\", rect = (100, 50, 140, 70), depth = 5, id = \"r\")\n\
        hole(p, \"z+\", at = (60, 20), diameter = 5, depth = 8, id = \"c\")\n\
        mirror(p, axis = \"x\")\n\
        chamfer(p, edges = [[\"z+\", \"y-\"]], distance = 1, name = \"bevel\")\n";
    let evaluated = ketchup_program::evaluate("tree.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let part = evaluated.model.part("p").expect("p");
    let mut rebuilt = part.clone();
    rebuilt.refresh_feature_tree();
    assert_eq!(part.features, rebuilt.features);
    let names = part
        .features
        .iter()
        .map(|feature| feature.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "p transform",
            "p sketch",
            "p feature",
            "slot sketch",
            "slot",
            "round",
            "longer",
            "bevel",
            "p hole a workplane",
            "p hole a",
            "p hole a pocket",
            "p hole b workplane",
            "p hole b",
            "p hole b pocket",
            "p hole c workplane",
            "p hole c",
            "p hole c pocket",
            "p pocket q workplane",
            "p pocket q",
            "p pocket q cut",
            "p pocket r workplane",
            "p pocket r",
            "p pocket r cut",
        ]
    );
}

/// A board drilled 4000 times checks in moments: neither listing a hole nor
/// checking it walks the holes before it (review PRG-7, where 1000 holes
/// took minutes and 4000 never finished). The check still finds a hole off
/// its face.
#[test]
fn a_board_with_thousands_of_holes_checks_in_linear_time() {
    let holes = 4000;
    let source = format!(
        "p = box(\"p\", (4000, 4000, 18))\nfor i in range({holes}):\n    \
         hole(p, \"z+\", at = (20 + (i % 190) * 20, 20 + (i // 190) * 20), diameter = 5, \
         depth = 8, id = \"h%d\" % i)\n\
         hole(p, \"z+\", at = (3998, 50), diameter = 10, depth = 8, id = \"edge\")\n"
    );
    let (evaluated, report) =
        run("holes.star", &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
    let part = evaluated.model.part("p").expect("p");
    assert_eq!(part.holes().count(), holes + 1);
    assert_eq!(part.features.len(), 3 + 3 * (holes + 1));
    assert_eq!(
        report
            .issues
            .iter()
            .map(|issue| issue.kind)
            .collect::<Vec<_>>(),
        ["hole_outside_face"],
        "{:?}",
        report.issues
    );
}

/// The board above in release, nightly: before the fix its check ran for over
/// 25 minutes there.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_a_board_with_thousands_of_holes_checks_in_seconds() {
    let started = std::time::Instant::now();
    a_board_with_thousands_of_holes_checks_in_linear_time();
    let elapsed = started.elapsed();
    assert!(
        elapsed < ketchup_test_env::perf_budget(std::time::Duration::from_secs(30)),
        "{elapsed:?}"
    );
}

#[test]
fn errors_name_the_line_and_the_cause() {
    let error = run(
        "broken.star",
        "a = box(\"a\", (1, 2, 3))\nb = box(\"a\", (1, 2, 3))\n",
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert_eq!(error.code, "evaluation_error");
    assert!(error.message.contains("broken.star:2"), "{}", error.message);
    assert!(
        error.message.contains("already exists"),
        "{}",
        error.message
    );

    let error = run("syntax.star", "box(\"a\", (1, 2, 3)\n", &BTreeMap::new()).unwrap_err();
    assert_eq!(error.code, "syntax_error");

    let error = run(
        "dowel.star",
        "a = box(\"a\", (10, 10, 10))\nb = box(\"b\", (10, 10, 10), at = (50, 0, 0))\ndowels(a, b, dowel=\"unknown\")\n",
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(error.message.contains("unknown dowel"), "{}", error.message);
}

/// R1122ac-PG-1103: a few kilobytes nesting thousands deep, a list in a list
/// or a sum of thousands of terms, overflowed the interpreter's stack and
/// killed the process without an answer. It is refused as a syntax error
/// naming its line; nesting a program really uses still runs.
#[test]
fn a_program_nesting_thousands_deep_is_refused_with_its_line() {
    let deep_list = format!(
        "a = box(\"a\", (1, 2, 3))\nx = {}0{}\n",
        "[".repeat(3000),
        "]".repeat(3000)
    );
    let long_sum = format!(
        "a = box(\"a\", (1, 2, 3))\n\nx = 0{}\n",
        " + 1".repeat(5000)
    );
    let indexed = format!("y = [0]\nx = y{}\n", "[0]".repeat(3000));
    let chained = format!(
        "x = 1\nif x == 0:\n    pass\n{}else:\n    pass\n",
        "elif x == 1:\n    pass\n".repeat(3000)
    );
    for (source, line) in [(deep_list, 2), (long_sum, 3), (indexed, 2)] {
        let error = run("deep.star", &source, &BTreeMap::new()).unwrap_err();
        assert_eq!(error.code, "syntax_error", "{}", error.message);
        assert!(
            error.message.contains(&format!("deep.star:{line}:")),
            "{}",
            error.message
        );
        assert_eq!(error.location.map(|at| at.at.line), Some(line));
    }
    let error = run("deep.star", &chained, &BTreeMap::new()).unwrap_err();
    assert_eq!(error.code, "syntax_error", "{}", error.message);

    let nested = format!(
        "x = {}0{}\nbox(\"a\", (1, 2, 3 + len(x)))\n",
        "[".repeat(100),
        "]".repeat(100)
    );
    let shallow = format!("x = 0{}\nbox(\"a\", (1, 2, x))\n", " + 1".repeat(150));
    let branches = format!(
        "x = 1\nif x == 0:\n    pass\n{}else:\n    pass\nbox(\"a\", (1, 2, 3))\n",
        "elif x == 1:\n    pass\n".repeat(100)
    );
    let table = format!(
        "x = [{}]\nbox(\"a\", (1, 2, len(x)))\n",
        "(1 + 2) * 3, ".repeat(5000)
    );
    let notes = format!(
        "{}def far():\n    # note\n    return 1  # note\nx = [\n{}]\nbox(\"a\", (1, 2, far() + len(x)))\n",
        "# note\n".repeat(3000),
        "    # note\n    1,\n".repeat(3000)
    );
    for source in [nested, shallow, branches, table, notes] {
        run("fine.star", &source, &BTreeMap::new()).unwrap();
    }
}

/// R1124og-PG-905: nesting built while the program runs, not written in its
/// source, still overflowed the stack and killed the process with no answer:
/// `json.encode` of a list in a list a thousand deep, and a garbage collection
/// copying a list put in a list 600 000 times. `json.encode` refuses it with
/// the line; the collection copies it whole.
#[test]
fn nesting_built_while_the_program_runs_does_not_overflow_the_stack() {
    for (kind, value) in [("list", "[x]"), ("dict", "{\"k\": x}")] {
        let source = format!(
            "x = []\nfor i in range(1000):\n    x = {value}\ns = json.encode(x)\nbox(\"a\", (1, 2, 3))\n"
        );
        let error = run("deep.star", &source, &BTreeMap::new()).unwrap_err();
        assert!(
            error
                .message
                .contains("more than 200 deep to convert to JSON"),
            "{kind}: {}",
            error.message
        );
        assert_eq!(error.location.map(|at| at.at.line), Some(4), "{kind}");
    }
    let shallow = "x = 1\nfor i in range(150):\n    x = [x]\nbox(\"a\", (1, 2, 2 + len(json.encode(x)) // 1000))\n";
    run("shallow.star", shallow, &BTreeMap::new()).unwrap();

    let chain = "x = []\nt = ()\nfor i in range(600000):\n    x = [x]\n    t = (t, i)\nbox(\"a\", (1, 2, 3))\n";
    let (evaluated, _) = run("chain.star", chain, &BTreeMap::new()).unwrap();
    assert_eq!(evaluated.model.parts.len(), 1);
}

#[test]
fn a_tapped_hole_drills_the_tap_drill_and_the_machining_report_names_the_thread() {
    let (evaluated, report) = run(
        "tapped.star",
        "p = box(\"p\", (60, 40, 20))\n\
         hole(p, \"z+\", at = (10, 10), depth = 15, thread = (\"M5\", 10))\n\
         hole(p, \"z+\", at = (30, 10), diameter = 6.8, depth = 19, thread = (\"M8\", 12))\n\
         hole(p, \"z+\", at = (50, 30), diameter = 5, depth = 15)\n",
        &BTreeMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let holes: Vec<_> = evaluated.model.part("p").unwrap().holes().collect();
    assert!((holes[0].diameter_mm - 4.2).abs() < 1e-9, "{holes:?}");
    assert_eq!(holes[1].diameter_mm, 6.8);
    let thread = holes[1].thread.as_ref().unwrap();
    assert_eq!((thread.size.as_str(), thread.pitch_mm), ("M8", 1.25));
    assert_eq!(holes[2].thread, None);
    let labels: Vec<_> = report.bom.machining[0]
        .operations
        .iter()
        .map(|operation| operation.thread.as_deref())
        .collect();
    assert_eq!(
        labels,
        [Some("M5×0.8 depth 10"), Some("M8×1.25 depth 12"), None]
    );
}

#[test]
fn a_thread_that_does_not_fit_its_hole_is_refused_by_name() {
    for (arguments, expected) in [
        (
            "diameter = 7, depth = 15, thread = (\"M8\", 12)",
            "its 6.8 mm tap drill hole",
        ),
        ("depth = 15, thread = (\"M7\", 5)", "no thread \"M7\""),
        (
            "depth = 15, thread = (\"M5\", 20)",
            "needs a blind hole at least 24.2 mm deep",
        ),
        // At the rule's own tolerance, as every export checks it: neither a
        // hole 0.055 mm off the tap drill nor a thread 5 µm deeper than the
        // blind hole takes passes here to be refused by the machine file.
        (
            "diameter = 6.855, depth = 19, thread = (\"M8\", 12)",
            "its 6.8 mm tap drill hole",
        ),
        (
            "depth = 18.195, thread = (\"M8\", 12)",
            "needs a blind hole at least 18.2 mm deep",
        ),
        ("depth = 15", "give diameter="),
        (
            "depth = 15, thread = \"M5\"",
            "thread must be (size, depth)",
        ),
    ] {
        let error = run(
            "tapped.star",
            &format!("p = box(\"p\", (60, 40, 20))\nhole(p, \"z+\", at = (10, 10), {arguments})\n"),
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert!(
            error.message.contains(expected),
            "{arguments}: {}",
            error.message
        );
    }
}

/// The collision issues of a M5 cap screw seated on top of a plate, over a
/// hole tapped `hole_thread` `thread_depth` mm deep at `hole_at`.
fn screw_collisions(hole_thread: &str, thread_depth: &str, hole_at: &str) -> Vec<String> {
    let source = format!(
        "L = bolt_lengths(\"M5\", norm = \"ISO 4762\")[0]\n\
         p = box(\"p\", (40, 40, 30))\n\
         hole(p, \"z+\", world = ({hole_at}, 30), depth = L + 5, thread = (\"{hole_thread}\", {thread_depth}))\n\
         bolt(\"s\", \"M5\", L, norm = \"ISO 4762\", at = (20, 20, 30))\n"
    );
    let (_, report) =
        run("screw.star", &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
    report
        .issues
        .iter()
        .filter(|issue| issue.kind.starts_with("collision"))
        .map(|issue| format!("{}: {}", issue.kind, issue.message))
        .collect()
}

#[test]
fn a_screw_in_a_hole_tapped_with_its_thread_engages_it_instead_of_colliding() {
    assert_eq!(screw_collisions("M5", "L", "20, 20"), Vec::<String>::new());
    let (_, report) = run(
        "screw.star",
        "L = bolt_lengths(\"M5\", norm = \"ISO 4762\")[0]\n\
         p = box(\"p\", (40, 40, 30))\n\
         hole(p, \"z+\", world = (20, 20, 30), depth = L + 5, thread = (\"M5\", L))\n\
         bolt(\"s\", \"M5\", L, norm = \"ISO 4762\", at = (20, 20, 30))\n",
        &BTreeMap::new(),
    )
    .unwrap();
    let relation = report
        .relations
        .iter()
        .find(|relation| relation.parts.contains(&"s".to_owned()))
        .unwrap();
    assert_eq!(
        relation.status,
        Some(ketchup_program::OverlapStatus::Thread)
    );
}

#[test]
fn a_screw_past_the_thread_of_another_size_or_off_its_axis_still_collides() {
    for (thread, depth, at) in [
        ("M5", "L - 2", "20, 20"),
        ("M4", "L", "20, 20"),
        ("M5", "L", "21, 20"),
    ] {
        assert!(
            !screw_collisions(thread, depth, at).is_empty(),
            "{thread} {depth} at {at}"
        );
    }
}

/// GE-N4: the thread attributes alone do not make a part a fastener of that
/// size; a rod thicker than the thread it names still collides.
#[test]
fn a_rod_thicker_than_the_thread_it_names_still_collides_in_the_tapped_hole() {
    let collisions = |radius: f64| {
        let source = format!(
            "p = box(\"p\", (40, 40, 30))\n\
             hole(p, \"z+\", world = (20, 20, 30), depth = 25, thread = (\"M5\", 20))\n\
             extrude(\"rod\", profile = [[\"c\", ({radius}, 0), (-{radius}, 0), {{\"center\": (0, 0)}}],\n\
                 [\"c_back\", (-{radius}, 0), ({radius}, 0), {{\"center\": (0, 0)}}]],\n\
                 distance = 30, at = (20, 20, 10), material = \"steel\",\n\
                 attributes = {{\"thread\": \"M5\", \"thread_from_mm\": \"0\", \"thread_to_mm\": \"20\"}})\n"
        );
        let (_, report) =
            run("rod.star", &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
        report
            .issues
            .iter()
            .filter(|issue| issue.kind.starts_with("collision"))
            .count()
    };
    assert_eq!(collisions(2.5), 0, "an M5 rod engages the M5 thread");
    assert_eq!(collisions(10.0), 1, "a 20 mm rod named M5 is no M5 screw");
}

#[test]
fn the_plain_shank_of_an_iso_4014_bolt_in_a_tapped_hole_collides() {
    // M8x80 ISO 4014 is threaded b = 22 mm from the tip, ISO 4017 all 80 mm.
    let collisions = |norm: &str, depth: u32| {
        let source = format!(
            "p = box(\"p\", (40, 40, 40))\n\
             hole(p, \"z+\", world = (20, 20, 40), diameter = 6.75, depth = {depth} + 6.2, thread = (\"M8\", {depth}))\n\
             bolt(\"s\", \"M8\", 80, norm = \"{norm}\", at = (20, 20, {}))\n",
            40 + 80 - depth
        );
        let (_, report) =
            run("bolt.star", &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
        report
            .issues
            .iter()
            .filter(|issue| issue.kind.starts_with("collision"))
            .count()
    };
    assert_eq!(collisions("ISO 4014", 22), 0, "the thread alone engages");
    assert_eq!(collisions("ISO 4014", 30), 1, "8 mm of plain shank");
    assert_eq!(collisions("ISO 4017", 30), 0, "threaded to the head");
}

#[test]
fn a_screw_head_sunk_into_the_tapped_part_still_collides() {
    // The tapped thread reaches past the shank, so only the head decides.
    let (_, report) = run(
        "screw.star",
        "L = bolt_lengths(\"M5\", norm = \"ISO 4762\")[0]\n\
         p = box(\"p\", (40, 40, 30))\n\
         hole(p, \"z+\", world = (20, 20, 30), depth = L + 8, thread = (\"M5\", L + 3))\n\
         bolt(\"s\", \"M5\", L, norm = \"ISO 4762\", at = (20, 20, 27))\n",
        &BTreeMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind.starts_with("collision")),
        "{:?}",
        report.issues
    );
}

#[test]
fn a_value_that_is_not_a_list_names_the_expected_shape_and_the_starlark_reason() {
    let error = run("size.star", "a = box(\"a\", 18)\n", &BTreeMap::new()).unwrap_err();
    assert_eq!(error.code, "evaluation_error");
    assert!(
        error
            .message
            .contains("must be a list or tuple of 3 numbers: ")
            && error.message.contains("int"),
        "{}",
        error.message
    );
}

#[test]
fn fmt_mm_prints_clean_dimensions_at_the_requested_precision() {
    let source = r#"
print(fmt_mm(1601.8000000000002))
print(fmt_mm(-1601.8000000000002))
print(fmt_mm(18))
print(fmt_mm(-0.04))
print(fmt_mm(1.25), fmt_mm(-1.25))
print(fmt_mm(9.99), fmt_mm(-9.99))
print(fmt_mm(12.5, decimals = 0), fmt_mm(-12.5, decimals = 0))
print(fmt_mm(0.005, decimals = 2), fmt_mm(-0.005, decimals = 2))
print(fmt_mm(12.34001, decimals = 3))
print(fmt_mm(0.000000001, decimals = 9))
print(type(fmt_mm(18)))
"#;
    let (evaluated, report) = run("format.star", source, &BTreeMap::new()).unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        evaluated.log,
        [
            "1601.8",
            "-1601.8",
            "18",
            "0",
            "1.3 -1.3",
            "10 -10",
            "13 -13",
            "0.01 -0.01",
            "12.34",
            "0.000000001",
            "string"
        ]
    );
}

#[test]
fn fmt_mm_rejects_invalid_precision_with_a_fix() {
    for precision in ["-1", "10", "1.5", "True", "\"two\""] {
        let source = format!("print(fmt_mm(18, decimals = {precision}))\n");
        let error = run("format.star", &source, &BTreeMap::new()).unwrap_err();
        assert!(
            error
                .message
                .contains("decimals must be an integer from 0 to 9"),
            "{}",
            error.message
        );
    }
}

#[test]
fn divide_splits_a_span_into_rounded_fields_that_add_up() {
    let source = "fields = divide(4930, 12)\nprint(fields)\nprint(sum(fields))\n";
    let (evaluated, _) = run("divide.star", source, &BTreeMap::new()).unwrap();
    assert_eq!(evaluated.log[1], "4930");
}

#[test]
fn named_profile_segments_are_preserved_and_must_be_unique() {
    let model = eval(
        "extrude(\"angle\", profile=[[\"bottom\", [0, 0], [40, 0]], [\"outer\", [40, 0], [40, 10]], [\"top\", [40, 10], [0, 10]], [\"back\", [0, 10], [0, 0]]], distance=18)",
    );
    let ProgramPartBody::Extrusion { segments, .. } = &model.part("angle").unwrap().body else {
        panic!("expected extrusion");
    };
    assert_eq!(
        segments
            .iter()
            .map(|segment| segment.name.as_str())
            .collect::<Vec<_>>(),
        ["bottom", "outer", "top", "back"]
    );

    let error = run(
        "duplicate.star",
        "extrude(\"angle\", profile=[[\"side\", [0, 0], [40, 0]], [\"side\", [40, 0], [40, 10]], [\"top\", [40, 10], [0, 0]]], distance=18)",
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.message.contains("unique printable names"),
        "{}",
        error.message
    );
}

#[test]
fn part_operations_carry_holes_and_pockets_in_part_coordinates() {
    let model = eval(CABINET);
    let operations = ketchup_program::cad::part_operations(&model);
    assert_eq!(operations.len(), 7);
    let ketchup_assistant::sidecar::AssistantCadEditOperation::CreatePart {
        name,
        feature: ketchup_assistant::sidecar::AssistantCadPartFeature::Extrusion { .. },
        holes,
        pockets,
        translation_mm,
        ..
    } = &operations[1]
    else {
        panic!("expected an extruded create_part");
    };
    assert_eq!(name, "carcass/right");
    assert_eq!(*translation_mm, [582.0, 0.0, 0.0]);
    assert_eq!(pockets.len(), 1);
    assert_eq!(pockets[0].inward_unit_local, [1.0, 0.0, 0.0]);
    assert_eq!(pockets[0].min_local_mm[0], 0.0);
    assert!(holes.iter().all(|hole| hole.entry_local_mm[0] == 0.0));
}

#[test]
fn an_unclosed_bracket_at_the_end_names_its_line() {
    for source in ["a = 1\nb = (1, 2\n", "a = 1\nb = [1,\n\n# end\n"] {
        let error = run("t.star", source, &BTreeMap::new()).unwrap_err();
        assert_eq!(error.code, "syntax_error");
        assert!(!error.message.contains("t.star:1:1"), "{}", error.message);
        assert!(error.message.contains("t.star:2:") || error.message.contains("t.star:4:"));
    }
}

/// A failure inside the library is located at the user's own line that led
/// there, with the lines around it and the calls on the way.
#[test]
fn a_failure_names_the_users_line_column_excerpt_and_call_stack() {
    let source = "a = box(\"a\", (10, 10, 10))\nb = box(\"b\", (10, 10, 10), at = (50, 0, 0))\ndef join(x, y):\n    dowels(x, y, dowel=\"unknown\")\n\njoin(a, b)\n";
    let error = run("dowel.star", source, &BTreeMap::new()).unwrap_err();
    let location = error
        .location
        .expect("the failure has a line in dowel.star");
    assert_eq!(
        (
            location.at.file.as_str(),
            location.at.line,
            location.at.column
        ),
        ("dowel.star", 4, 5)
    );
    let excerpt = location
        .excerpt
        .iter()
        .map(|line| (line.line, line.text.as_str()))
        .collect::<Vec<_>>();
    let lines = source.lines().collect::<Vec<_>>();
    assert_eq!(
        excerpt,
        (2..=6)
            .map(|line| (line, lines[line - 1]))
            .collect::<Vec<_>>()
    );
    let calls = location
        .call_stack
        .iter()
        .map(|frame| (frame.function.as_str(), frame.at.line))
        .collect::<Vec<_>>();
    assert_eq!(&calls[..2], &[("join", 6), ("dowels", 4)], "{calls:?}");

    let error = run("t.star", "a = 1\nb = (1, 2\n", &BTreeMap::new()).unwrap_err();
    let location = error.location.expect("a syntax error has a position");
    assert_eq!(location.at.line, 2, "{location:?}");
    assert!(location.excerpt.iter().any(|line| line.text == "b = (1, 2"));
}

/// Review 2026-10-09 §5.1 (4): every issue names the program lines of its
/// parts, also after the issues are replaced by an exact check.
#[test]
fn every_issue_names_the_program_lines_of_its_parts() {
    let source = "a = box(\"a\", (10, 10, 10))\n\nb = box(\"b\", (10, 10, 10), at = (5, 0, 0))\n";
    let (_, mut report) = run("t.star", source, &BTreeMap::new()).unwrap();
    let collision = report
        .issues
        .iter()
        .find(|issue| issue.kind == "collision")
        .expect("the boxes overlap");
    let lines = |issue: &ketchup_program::Issue| {
        issue
            .source_lines
            .iter()
            .map(|lines| (lines.first, lines.last))
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(collision), [(1, 1), (3, 3)]);
    let json = serde_json::to_value(collision).unwrap();
    assert_eq!(json["source_lines"][1]["first"], 3, "{json}");

    let mut replaced = report.issues.clone();
    for issue in &mut replaced {
        issue.source_lines.clear();
    }
    report.set_issues(replaced);
    let collision = report
        .issues
        .iter()
        .find(|issue| issue.kind == "collision")
        .unwrap();
    assert_eq!(lines(collision), [(1, 1), (3, 3)]);
}

#[test]
fn the_interpreter_leaves_workspace_json_parsing_intact() {
    // serde_json's `arbitrary_precision` is unified into every crate of a
    // build and makes tagged enums reject plain numbers.
    #[derive(serde::Deserialize)]
    #[serde(tag = "kind")]
    enum Tagged {
        Length { mm: f64 },
    }
    let Tagged::Length { mm } = serde_json::from_str(r#"{"kind":"Length","mm":1.5}"#).unwrap();
    assert_eq!(mm, 1.5);
}

#[test]
fn every_part_knows_the_program_lines_that_define_it() {
    let source = r#"top = board("top", (600, 400, 18), at = (0, 0, 382))
def leg(name, x):
    return board(name, (50, 50, 382), at = (x, 0, 0))
left = leg("left leg", 0)
right = leg("right leg", 550)
dowels(
    left,
    top,
    count = 2,
    margin = 10,
    spacing = 25,
)
"#;
    let (evaluated, _) = run("table.star", source, &BTreeMap::new()).unwrap();
    let lines = |part: &str| -> Vec<(usize, usize)> {
        evaluated.part_sources[part]
            .iter()
            .map(|lines| (lines.first, lines.last))
            .collect()
    };
    // Prelude frames are not program lines; the call inside the user's helper
    // and the call of that helper both are.
    assert_eq!(lines("top"), [(1, 1), (6, 12)]);
    assert_eq!(lines("left leg"), [(3, 3), (4, 4), (6, 12)]);
    assert_eq!(lines("right leg"), [(3, 3), (5, 5)]);
    assert_eq!(evaluated.part_sources.len(), 3);
}

const SPLAYED_STOOL: &str = r#"
H = 450
seat = extrude("seat", profile = [(-200, -200), (200, -200), (200, 200), (-200, 200)], distance = 30, at = (0, 0, H))
for i, angle in enumerate([90, 210, 330]):
    a = math.radians(angle)
    foot = (230 * math.cos(a), 230 * math.sin(a), 0)
    top = (120 * math.cos(a), 120 * math.sin(a), H)
    member("leg%d" % (i + 1), foot, top, (40, 40))
"#;

fn assert_close(actual: [f64; 3], expected: [f64; 3]) {
    assert!(
        (0..3).all(|axis| (actual[axis] - expected[axis]).abs() < 1.0e-9),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn members_run_from_point_to_point_and_rotated_bounds_follow_them() {
    let model = eval(SPLAYED_STOOL);
    let leg = model.part("leg1").unwrap();
    let length = 110.0_f64.hypot(450.0);
    assert!((leg.size_mm[2] - length).abs() < 1.0e-9);
    assert!(leg.is_rotated());
    // The centre line ends exactly at the requested points.
    assert_close(leg.to_world([20.0, 20.0, 0.0]), [0.0, 230.0, 0.0]);
    assert_close(leg.to_world([20.0, 20.0, length]), [0.0, 120.0, 450.0]);
    let (min, max) = leg.world_bounds();
    assert!(
        min[2] < 0.0 && max[2] > 450.0,
        "square ends of a tilted bar stick out"
    );
    assert!((min[0] + 20.0).abs() < 1.0e-9 && (max[0] - 20.0).abs() < 1.0e-9);
}

#[test]
fn tilted_parts_collide_exactly_not_by_their_world_bounds() {
    // The legs reach into the seat; nothing else overlaps.
    let issues = validate(&eval(SPLAYED_STOOL));
    let collisions: Vec<_> = issues
        .iter()
        .filter(|issue| issue.kind == "collision")
        .collect();
    assert_eq!(collisions.len(), 3, "{issues:#?}");
    assert!(
        collisions
            .iter()
            .all(|issue| issue.parts.contains(&"seat".to_owned()))
    );
    // Differently tilted bars whose world bounds overlap in both cases.
    let bars = |end: &str| {
        format!(
            "member(\"a\", (0, 0, 0), (500, 500, 0), (20, 20))\n\
             member(\"b\", (300, 0, 0), {end}, (20, 20))\n"
        )
    };
    assert!(!kinds(&bars("(500, 100, 0)")).contains(&"collision"));
    assert!(kinds(&bars("(100, 400, 0)")).contains(&"collision"));
}

#[test]
fn rotate_turns_a_part_about_a_world_axis_and_pivot() {
    let model = eval(
        "p = box(\"p\", (100, 10, 10), at = (50, 0, 0))\n\
         rotate(p, axis = (0, 0, 1), angle = 90, pivot = (0, 0, 0))\n\
         rotate(p, axis = (0, 0, 1), angle = 90)\n",
    );
    let part = model.part("p").unwrap();
    assert_close(part.at_mm, [0.0, 50.0, 0.0]);
    assert_close(part.to_world([100.0, 0.0, 0.0]), [-100.0, 50.0, 0.0]);
}

const ROUND_STOOL: &str = include_str!("../../../examples/programs/round_stool.star");

#[test]
fn booleans_cut_parts_with_tools_that_are_never_built_or_listed() {
    let (evaluated, report) = run("stool.star", ROUND_STOOL, &BTreeMap::new()).unwrap();
    let model = evaluated.model;
    assert_eq!(model.parts.len(), 7);
    assert_eq!(model.tools.len(), 6, "two trim tools per leg");
    assert_eq!(report.bom.total_parts, 7);
    assert!(report.ok, "{:#?}", report.issues);
    assert_eq!(report.warnings, 0, "{:#?}", report.issues);
    let seat = model.part("seat").unwrap();
    assert_eq!(seat.booleans().count(), 3);
    // The seat subtracts each leg as it was then: trimmed twice and notched by two rails.
    assert_eq!(seat.booleans().next().unwrap().tool.booleans().count(), 4);
    let (min, max) = seat.world_bounds();
    assert!((min[2] - 420.0).abs() < 1.0e-9 && (max[2] - 450.0).abs() < 1.0e-9);
    assert!((max[0] - 180.0).abs() < 1.0e-9);
}

#[test]
fn a_part_still_collides_with_what_it_did_not_subtract() {
    // The round seat fills only part of its box, so boxes cannot decide these
    // overlaps; they wait for the exact solids instead of being called collisions.
    let without_seat_holes = ROUND_STOOL.replace("    subtract(seat, leg)\n", "    pass\n");
    let issues = validate(&eval(&without_seat_holes));
    let unverified: Vec<_> = issues
        .iter()
        .filter(|issue| issue.kind == COLLISION_UNVERIFIED)
        .collect();
    assert_eq!(unverified.len(), 3, "{issues:#?}");
    assert!(unverified.iter().all(
        |issue| issue.severity == Severity::Warning && issue.parts.contains(&"seat".to_owned())
    ));
    assert!(!issues.iter().any(|issue| issue.kind == "collision"));
    // Intersecting with a tool keeps only what b shares with it; a collision
    // remains only where that kept piece still reaches into a.
    let kept = "a = box(\"a\", (100, 100, 100))\nb = box(\"b\", (100, 100, 100), at = (50, 0, 0))\n\
                keep = box(\"keep\", (40, 100, 100), at = (40, 0, 0), tool = True)\nintersect(b, keep)\n";
    assert!(
        kinds(kept).contains(&"collision"),
        "the kept piece reaches into a"
    );
    let missed = kept.replace("at = (40, 0, 0), tool", "at = (110, 0, 0), tool");
    assert!(!kinds(&missed).contains(&"collision"));
}

#[test]
fn boxes_decide_only_what_boxes_can_decide() {
    let post = "post = box(\"post\", (40, 40, 400))\n";
    // A rectangle extruded is exactly its box: an overlap is a collision.
    let square = format!(
        "{post}s = extrude(\"s\", profile = [(0, 0), (100, 0), (100, 100), (0, 100)], distance = 20, at = (20, 20, 100))\n"
    );
    assert!(kinds(&square).contains(&"collision"));
    // A triangle fills half its box: only the exact solids can tell.
    let triangle = format!(
        "{post}t = extrude(\"t\", profile = [(0, 0), (100, 0), (0, 100)], distance = 20, at = (20, 20, 100))\n"
    );
    let found = kinds(&triangle);
    assert!(
        found.contains(&COLLISION_UNVERIFIED) && !found.contains(&"collision"),
        "{found:?}"
    );
    // Two notches that each miss part of the overlap may still cover it together.
    let rail = "rail = box(\"rail\", (300, 20, 30), at = (20, 10, 200))\n";
    let notches = "a = box(\"a\", (12, 20, 30), at = (20, 10, 200), tool = True)\n\
                   b = box(\"b\", (20, 20, 30), at = (28, 10, 200), tool = True)\n\
                   subtract(post, a)\nsubtract(post, b)\n";
    let found = kinds(&format!("{post}{rail}{notches}"));
    assert!(
        found.contains(&COLLISION_UNVERIFIED) && !found.contains(&"collision"),
        "{found:?}"
    );
}

/// A leg with a rail let into it: the rail reaches 20 mm into the leg.
fn notched_leg(notch: &str, turn: bool) -> String {
    let mut source = format!(
        "leg = box(\"leg\", (40, 40, 400))\n\
         rail = box(\"rail\", (300, 20, 30), at = (20, 10, 200))\n\
         notch = box(\"notch\", {notch}, at = (20, 10, 200), tool = True)\n\
         subtract(leg, notch)\n"
    );
    if turn {
        // The notch was cut before the turn; it turns with the leg.
        for part in ["leg", "rail"] {
            source.push_str(&format!(
                "rotate({part}, axis = (1, 2, 3), angle = 37, pivot = (0, 0, 0))\n"
            ));
        }
    }
    source
}

#[test]
fn a_notch_cut_by_a_tool_makes_room_for_the_part_that_sits_in_it() {
    for turn in [false, true] {
        let fits = kinds(&notched_leg("(20, 20, 30)", turn));
        assert!(!fits.contains(&"collision"), "turned {turn}: {fits:?}");
        let shallow = kinds(&notched_leg("(20, 20, 20)", turn));
        assert!(shallow.contains(&"collision"), "turned {turn}: {shallow:?}");
    }
    // Without the notch the rail collides with the leg.
    let solid = notched_leg("(20, 20, 30)", false).replace("subtract(leg, notch)\n", "");
    assert!(kinds(&solid).contains(&"collision"));
    // place() carries the cut along too: it stays put in the leg's own frame.
    let cut_in_leg = |source: &str| {
        let model = eval(source);
        let leg = model.part("leg").unwrap();
        leg.frame_of(&leg.booleans().next().unwrap().tool)
    };
    let before = cut_in_leg(&notched_leg("(20, 20, 30)", false));
    let after = cut_in_leg(&format!(
        "{}place(leg, origin = (100, 50, 0), z = (1, 0, 1), x = (0, 1, 0))\n",
        notched_leg("(20, 20, 30)", false)
    ));
    assert!(
        before
            .iter()
            .zip(after)
            .all(|(a, b)| (a - b).abs() < 1.0e-9),
        "{before:?} != {after:?}"
    );
}

/// A notch cut before a mirror is mirrored with the part: the volume where
/// the tool stood is solid again, so a part there is no longer let in, and a
/// part in the mirrored notch sits in it on boxes alone: the tool's box stands
/// where the mirror carried it (review 2026-10-15 §5 S4).
#[test]
fn a_notch_mirrored_after_its_cut_no_longer_makes_room_where_the_tool_stood() {
    let notched = |extra: &str| {
        format!(
            "p = box(\"p\", (100, 20, 20))\n\
             cut = box(\"cut\", (20, 20, 20), tool = True)\n\
             subtract(p, cut)\n{extra}\
             q = box(\"q\", (20, 20, 20))\n"
        )
    };
    assert!(kinds(&notched("")).is_empty(), "q sits in the notch");
    let mirrored = kinds(&notched("mirror(p, axis = \"x\")\n"));
    assert!(
        mirrored.contains(&COLLISION_UNVERIFIED) || mirrored.contains(&"collision"),
        "the notch moved to x 80-100, q at x 0-20 is in solid wood: {mirrored:?}"
    );
    let in_notch = notched("mirror(p, axis = \"x\")\n").replace(
        "q = box(\"q\", (20, 20, 20))",
        "q = box(\"q\", (20, 20, 20), at = (80, 0, 0))",
    );
    assert!(kinds(&in_notch).is_empty(), "{:?}", kinds(&in_notch));
}

/// A screw mirrored end for end has its head where its shank was: the head,
/// thicker than the thread, does not engage the tapped hole.
#[test]
fn a_screw_mirrored_end_for_end_puts_its_head_in_the_tapped_hole() {
    let collisions = |extra: &str| {
        let source = format!(
            "L = bolt_lengths(\"M5\", norm = \"ISO 4762\")[0]\n\
             p = box(\"p\", (40, 40, 30))\n\
             hole(p, \"z+\", world = (20, 20, 30), depth = L + 5, thread = (\"M5\", L))\n\
             s = bolt(\"s\", \"M5\", L, norm = \"ISO 4762\", at = (20, 20, 30))\n{extra}"
        );
        let (_, report) =
            run("screw.star", &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
        report
            .issues
            .iter()
            .filter(|issue| issue.kind.starts_with("collision"))
            .count()
    };
    assert_eq!(collisions(""), 0, "the shank engages the thread");
    assert_eq!(collisions("mirror(s, axis = \"z\")\n"), 1);
}

/// A side and a shelf doweled together, optionally turned as one unit.
fn doweled_shelf(turn: bool) -> String {
    let mut source = String::from(
        "side = box(\"side\", (18, 400, 600))\n\
         shelf = box(\"shelf\", (500, 400, 18), at = (18, 0, 300))\n",
    );
    if turn {
        source.push_str(
            "for p in (side, shelf):\n\
             \x20   rotate(p, axis = (0, 0, 1), angle = 30, pivot = (0, 0, 0))\n\
             \x20   rotate(p, axis = (1, 0, 0), angle = 10, pivot = (0, 0, 0))\n",
        );
    }
    source.push_str(
        "c = contact(side, shelf)\n\
         if (c.face_a, c.face_b) != (\"x+\", \"x-\"):\n\
         \x20   fail(\"faces %s %s\" % (c.face_a, c.face_b))\n\
         dowels(side, shelf, dowel = \"8x30\")\n",
    );
    source
}

#[test]
fn contact_and_dowels_work_on_rotated_parts_in_their_own_frames() {
    let (flat, flat_report) = run("flat.star", &doweled_shelf(false), &BTreeMap::new()).unwrap();
    let (turned, turned_report) =
        run("turned.star", &doweled_shelf(true), &BTreeMap::new()).unwrap();
    assert!(flat_report.ok, "{:#?}", flat_report.issues);
    assert!(turned_report.ok, "{:#?}", turned_report.issues);
    assert_eq!(turned_report.warnings, 0, "{:#?}", turned_report.issues);
    for name in ["side", "shelf"] {
        let flat: Vec<_> = flat.model.part(name).unwrap().holes().collect();
        let turned: Vec<_> = turned.model.part(name).unwrap().holes().collect();
        assert_eq!(flat.len(), 2);
        assert_eq!(flat.len(), turned.len());
        for (a, b) in flat.iter().zip(turned) {
            assert_eq!(a.face, b.face);
            assert!(
                (a.at_mm[0] - b.at_mm[0]).abs() < 1.0e-6
                    && (a.at_mm[1] - b.at_mm[1]).abs() < 1.0e-6
            );
        }
    }
    assert_eq!(turned.model.joints.len(), 1);
}

#[test]
fn contact_between_faces_turned_in_their_plane_is_the_overlap_polygon() {
    let model = eval(
        "base = box(\"base\", (200, 200, 20))\n\
         top = box(\"top\", (100, 100, 20), at = (50, 50, 20))\n\
         rotate(top, axis = (0, 0, 1), angle = 45, pivot = (100, 100, 0))\n",
    );
    let (base, top) = (model.part("base").unwrap(), model.part("top").unwrap());
    let contact = ketchup_program::contact::contact(base, top).unwrap();
    assert_eq!([contact.face_a, contact.face_b], ["z+", "z-"]);
    assert_eq!(contact.points_mm.len(), 4);
    let half_diagonal = 50.0 * std::f64::consts::SQRT_2;
    assert_close(
        contact.origin_mm,
        [100.0 - half_diagonal, 100.0 - half_diagonal, 20.0],
    );
    assert!((contact.size_mm[0] - 2.0 * half_diagonal).abs() < 1.0e-9);
    // Turned further out, the top overhangs the base and the patch is clipped.
    let overhang = eval(
        "base = box(\"base\", (100, 100, 20))\n\
         top = box(\"top\", (100, 100, 20), at = (0, 0, 20))\n\
         rotate(top, axis = (0, 0, 1), angle = 45, pivot = (50, 50, 0))\n",
    );
    let clipped = ketchup_program::contact::contact(
        overhang.part("base").unwrap(),
        overhang.part("top").unwrap(),
    )
    .unwrap();
    assert_eq!(
        clipped.points_mm.len(),
        8,
        "a square cut by a turned square"
    );
    assert!(
        !kinds(
            "base = box(\"base\", (100, 100, 20))\n\
         top = box(\"top\", (100, 100, 20), at = (0, 0, 20))\n\
         rotate(top, axis = (0, 0, 1), angle = 45, pivot = (50, 50, 0))\n"
        )
        .contains(&"floating_part")
    );
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1.0e-9
}

#[test]
fn a_tilted_back_stands_on_a_turned_seat_flush_and_centred_without_coordinates() {
    let source = r#"
seat = box("seat", (400, 380, 30), at = (100, 50, 420))
rotate(seat, axis = (0, 0, 1), angle = 30)
back = box("back", (360, 20, 400))
rotate(back, axis = (1, 0, 0), angle = -12)
rotate(back, axis = (0, 0, 1), angle = 30)
on(back, seat, align = "y+", center = "x")
r = distance(back, seat)
if not r.touching or r.overlap != 0 or r.distance != 0:
    fail("back does not rest on the seat: %r" % r)
if nearest(back).name != "seat":
    fail("nearest part is not the seat")
"#;
    let model = eval(source);
    let (seat, back) = (model.part("seat").unwrap(), model.part("back").unwrap());
    let axis = |index: usize| std::array::from_fn::<f64, 3, _>(|row| seat.rotation[row][index]);
    let minus = |v: [f64; 3]| v.map(|value| -value);
    let (x, y, z) = (axis(0), axis(1), axis(2));
    // Lowest point of the back lies on the seat top ...
    assert!(close(-back.reach(minus(z)), seat.reach(z)));
    // ... its back edge is level with the seat's back edge ...
    assert!(close(back.reach(y), seat.reach(y)));
    // ... and it is centred across the seat.
    let middle = |part: &ketchup_program::model::Part, d: [f64; 3]| {
        (part.reach(d) - part.reach(minus(d))) / 2.0
    };
    assert!(close(middle(back, x), middle(seat, x)));
    // The tilt was kept: the back is still turned relative to the seat.
    assert!(!ketchup_program::frame::same_orientation(
        &back.rotation,
        &seat.rotation
    ));
    assert!(!kinds(source).contains(&"collision"));
}

#[test]
fn distance_is_exact_between_boxes_that_are_apart_diagonally_or_overlap() {
    let model = eval(
        r#"
a = box("a", (100, 100, 100))
b = box("b", (100, 100, 100), at = (110, 110, 0))
c = box("c", (100, 100, 100), at = (95, 0, 0))
d = box("d", (100, 100, 100), at = (0, 0, 300))
rotate(d, axis = (0, 0, 1), angle = 45, pivot = (50, 50, 0))
ab = distance(a, b)
if abs(ab.distance - 10 * math.sqrt(2)) > 1e-9 or ab.overlap != 0 or ab.touching:
    fail("a-b %r" % ab)
ac = distance(a, c)
if abs(ac.overlap - 5) > 1e-9 or ac.distance != 0 or ac.direction != (1.0, 0.0, 0.0):
    fail("a-c %r" % ac)
ad = distance(a, d)
if abs(ad.distance - 200) > 1e-9:
    fail("a-d %r" % ad)
n = nearest(a, among = [b, d])
if n.name != "b":
    fail("nearest %r" % n)
if abs(reach(d, (1, 0, 0)) - (50 + 50 * math.sqrt(2))) > 1e-9:
    fail("reach of a turned box %r" % reach(d, (1, 0, 0)))
"#,
    );
    assert_eq!(model.parts.len(), 4);
}

#[test]
fn reach_follows_round_and_extruded_bodies_not_their_boxes() {
    let model = eval(
        r#"
seat = revolve("seat", profile = [(0, 0), (180, 0), (180, 30), (0, 30)], axis = [(0, 0), (0, 1)], at = (0, 0, 420))
rotate(seat, axis = (1, 0, 0), angle = 90)
wedge = extrude("wedge", profile = [(0, 0), (100, 0), (0, 50)], distance = 20, at = (500, 0, 0))
mirror(extrude("flipped", profile = [(0, 0), (100, 0), (0, 50)], distance = 20, at = (1000, 0, 0)), axis = "x")
mirror(union(box("host", (100, 50, 20), at = (2000, 0, 0)), extrude("ridge", profile = [(0, 0), (100, 0), (0, 50)], distance = 20, at = (2000, 0, 20))), axis = "x")
leg = box("leg", (30, 30, 300))
on(leg, seat, face = "y-", center = "xz")
hanger = box("hanger", (10, 10, 10))
on(hanger, seat, face = (0, 0, -1))
"#,
    );
    let seat = model.part("seat").unwrap();
    let diagonal = [
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
        0.0,
    ];
    assert!(
        close(seat.reach(diagonal), 180.0),
        "not the corner of its box"
    );
    assert!(close(seat.reach([0.0, 0.0, 1.0]), 450.0));
    let wedge = model.part("wedge").unwrap();
    // The slanted side lies 100·50/√(100²+50²) from the origin corner.
    let slant = [0.5 / 1.25f64.sqrt(), 1.0 / 1.25f64.sqrt(), 0.0];
    assert!(close(
        wedge.reach(slant) - 500.0 * slant[0],
        50.0 / 1.25f64.sqrt()
    ));
    // Mirrored across x = 50, the far corners are (100, 50) and the ridge's (100, 50, 40).
    let flipped = model.part("flipped").unwrap().reach(slant) - 1000.0 * slant[0];
    let steep = [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0];
    let host = model.part("host").unwrap().reach(steep) - 2000.0 / 3.0;
    assert!(close(flipped, 100.0 / 1.25f64.sqrt()) && close(host, 280.0 / 3.0));
    // The turned seat's bottom is its own y- face; world directions work too.
    let leg = model.part("leg").unwrap();
    assert_close(leg.at_mm, [-15.0, -15.0, 120.0]);
    assert!(close(model.part("hanger").unwrap().at_mm[2], 410.0));
}

#[test]
fn table_legs_placed_by_relations_match_the_coordinate_table() {
    const TABLE: &str = include_str!("../../../examples/programs/table.star");
    let relational = r#"
WIDTH = param("width", 1200, min = 600, max = 2400)
DEPTH = param("depth", 700, min = 400, max = 1200)
HEIGHT = param("height", 720, min = 400, max = 1100)
TOP = param("top_thickness", 25, min = 15, max = 60)
LEG = param("leg_size", 70, min = 40, max = 120)
INSET = param("leg_inset", 45, min = 20, max = 150)

top = board("table/top", (WIDTH, DEPTH, TOP), at = (0, 0, HEIGHT))
for name, faces in [("front-left", ["x-", "y-"]), ("front-right", ["x+", "y-"]),
                    ("back-left", ["x-", "y+"]), ("back-right", ["x+", "y+"])]:
    leg = board("table/leg-" + name, (LEG, LEG, HEIGHT))
    on(leg, top, face = "z-")
    for face in faces:
        flush(leg, top, face, offset = INSET)
    dowels(top, leg, dowel = "8x40", margin = 15)
"#;
    for overrides in [
        BTreeMap::new(),
        BTreeMap::from([("width".to_owned(), 1500.0), ("leg_inset".to_owned(), 80.0)]),
    ] {
        let (expected, _) = run("table.star", TABLE, &overrides).unwrap();
        let (actual, report) = run("relational.star", relational, &overrides).unwrap();
        assert!(report.ok, "{:#?}", report.issues);
        assert_eq!(actual.model.parts.len(), expected.model.parts.len());
        for part in &expected.model.parts {
            let placed = actual.model.part(&part.name).unwrap();
            assert_close(placed.at_mm, part.at_mm);
            assert_eq!(
                placed.holes().count(),
                part.holes().count(),
                "{}",
                part.name
            );
        }
    }
}

#[test]
fn split_halves_only_touch_but_trims_that_overlap_still_collide() {
    let block = "a = box(\"a\", [100, 60, 40])\n";
    for plane in [
        "point=[30, 0, 0], normal=[1, 0, 0]",
        "point=[50, 30, 20], normal=[1, 1, 1]",
    ] {
        let halves = kinds(&format!("{block}split(a, {plane})"));
        assert!(halves.is_empty(), "{plane}: {halves:?}");
    }
    let overlapping = kinds(&format!(
        "{block}b = copy(a, \"b\")\ntrim(a, point=[60, 0, 0], normal=[1, 0, 0])\ntrim(b, point=[30, 0, 0], normal=[-1, 0, 0])"
    ));
    // The trims remove 40 and 30 of the 100 mm the copies share, which
    // leaves 30 x 60 x 40 mm certainly in both (R1126og-PG-1102).
    assert_eq!(overlapping, ["collision"]);
}

#[test]
fn every_body_takes_material_color_and_attributes() {
    let model = eval(concat!(
        "square = [(0, 0), (40, 0), (40, 40), (0, 40)]\n",
        "box(\"a\", [10, 10, 10], material=\"steel\", color=[200, 10, 0], attributes={\"finish\": \"brushed\"})\n",
        "extrude(\"b\", profile=square, distance=5, at=[50, 0, 0], material=\"oak\", attributes={\"grade\": \"A\", \"note\": None})\n",
        "revolve(\"c\", profile=[(0, 0), (10, 0), (10, 20), (0, 20)], axis=[(0, 0), (0, 1)], at=[100, 0, 0], color=[1, 2, 3])\n",
        "sweep(\"d\", profile=[(-2, -2), (2, -2), (2, 2), (-2, 2)], path=[(0, 0, 0), (0, 0, 30)], at=[150, 0, 0], material=\"pvc\")\n",
        "loft(\"e\", sections=[(square, 0), (square, 10)], at=[200, 0, 0], material=\"cast\")\n",
        "board(\"f\", [100, 50, 18], at=[0, 100, 0], grain=\"x\")\n",
    ));
    let part = |name: &str| model.part(name).unwrap();
    assert_eq!(part("a").material.as_deref(), Some("steel"));
    assert_eq!(part("a").color, Some([200, 10, 0]));
    assert_eq!(part("a").attributes["finish"], "brushed");
    assert_eq!(part("b").material.as_deref(), Some("oak"));
    assert_eq!(
        part("b").attributes.iter().collect::<Vec<_>>(),
        [(&"grade".to_owned(), &"A".to_owned())]
    );
    assert_eq!(part("c").color, Some([1, 2, 3]));
    assert_eq!(part("d").material.as_deref(), Some("pvc"));
    assert_eq!(part("e").material.as_deref(), Some("cast"));
    assert_eq!(part("f").material.as_deref(), Some("board"));
    assert_eq!(part("f").attributes["grain"], "x");
    assert_eq!(part("f").attributes["material:axis"], "x");
    let error = run(
        "bad.star",
        "board(\"g\", [10, 10, 10], grain=\"w\")",
        &BTreeMap::new(),
    )
    .err()
    .unwrap()
    .to_string();
    assert!(error.contains("grain must be"), "{error}");
}
