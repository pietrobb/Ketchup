//! What the declared tools can make: each warning names the part, the place,
//! the measured value and the limit, and nothing is said without a declaration.
use ketchup_program::{Issue, Severity, run};
use std::collections::BTreeMap;

const KINDS: [&str; 5] = [
    "drill_missing",
    "tool_too_short",
    "cutter_too_wide",
    "inner_corner_too_tight",
    "wall_too_thin",
];
const PLATE: &str = "p=box('plate',(200,100,18),at=(1000,0,0),material='MDF')\n";
const SHOP: &str = "workshop(drills=[(5,40),(8,12)],cutters=[(8,20),(12,40)])\n";

fn report(source: &str) -> (Vec<Issue>, Vec<String>) {
    let report = run("workshop.star", source, &BTreeMap::new()).unwrap().1;
    let found = (report.issues.into_iter())
        .filter(|issue| KINDS.contains(&issue.kind))
        .collect();
    (found, report.bom.tools_unverified)
}

fn only(source: &str) -> Issue {
    let (mut found, _) = report(source);
    assert_eq!(found.len(), 1, "{found:?}");
    let issue = found.remove(0);
    assert_eq!(issue.severity, Severity::Warning);
    assert_eq!(issue.parts, ["plate"]);
    assert!(!issue.hint.is_empty());
    issue
}

fn says(issue: &Issue, kind: &str, words: &[&str]) {
    assert_eq!(issue.kind, kind, "{issue:?}");
    for word in words {
        assert!(issue.message.contains(word), "{word}: {issue:?}");
    }
}

#[test]
fn without_tools_nothing_is_wrong_and_the_part_is_unverified() {
    let hole = "hole(p,'z+',at=(50,50),diameter=7,depth=10)\n";
    let (found, open) = report(&format!("{PLATE}{hole}"));
    assert_eq!(found, []);
    assert_eq!(open, ["plate"]);
    let (_, open) = report(&format!("{SHOP}{PLATE}{hole}"));
    assert_eq!(open, Vec::<String>::new());
    // Tools of another material do not check this one.
    let (found, open) = report(&format!(
        "workshop(drills=[(5,40)],materials='steel')\n{PLATE}{hole}"
    ));
    assert_eq!((found.len(), open.len()), (0, 1));
}

/// Review run 1712: a recess made by subtract() got no warning and its part was
/// not listed either, so the tools counted as checked.
#[test]
fn a_part_shaped_by_an_unjudged_operation_is_unverified() {
    let recess = "subtract(p,box('t',(60,40,10),at=(1050,30,9),tool=True),name='seat')\n";
    let hole = "hole(p,'z+',at=(20,20),diameter=5,depth=10)\n";
    for source in [
        format!("{SHOP}{PLATE}{recess}"),
        format!("{SHOP}{PLATE}{recess}{hole}"),
        format!("{SHOP}{PLATE}{hole}{recess}"),
        format!("{PLATE}{recess}"),
        format!("{SHOP}{PLATE}shell(p,thickness=3,open=['z+'])\n"),
        format!("{SHOP}{PLATE}push_pull(p,face='z+',distance=4,name='raise')\n"),
    ] {
        assert_eq!(
            report(&source),
            (vec![], vec!["plate".to_owned()]),
            "{source}"
        );
    }
    // The same recess as a pocket is judged; a plain board has nothing to check.
    let pocket = format!("{SHOP}{PLATE}pocket(p,'z+',rect=(50,30,110,70),depth=9,id='seat')\n");
    says(&only(&pocket), "inner_corner_too_tight", &["seat"]);
    assert_eq!(report(&pocket).1, Vec::<String>::new());
    assert_eq!(report(&format!("{SHOP}{PLATE}")).1, Vec::<String>::new());
}

#[test]
fn a_hole_needs_its_drill_or_a_cutter_no_wider_that_reaches() {
    let hole = |diameter: f64, depth: f64| {
        format!(
            "{SHOP}{PLATE}hole(p,'z+',at=(50,50),diameter={diameter},depth={depth},id='bore')\n"
        )
    };
    let missing = only(&hole(7.0, 10.0));
    says(&missing, "drill_missing", &["bore", "d7", "d5", "d8"]);
    assert_eq!(
        missing.where_mm,
        Some(([1050., 50., 8.], [1050., 50., 18.]))
    );
    // The d8 drill reaches 12 mm, but the d8 cutter reaches 20.
    assert_eq!(report(&hole(8.0, 14.0)).0, []);
    // Milled by the d8 cutter, though no d10 drill is there.
    assert_eq!(report(&hole(10.0, 14.0)).0, []);
    assert_eq!(report(&hole(5.0, 14.0)).0, []);
    let deep = only(
        "workshop(drills=[5],depth_ratio=2)\np=box('plate',(200,100,18))\nhole(p,'z+',at=(50,50),diameter=5,depth=14)\n",
    );
    says(&deep, "tool_too_short", &["14 mm deep", "2.8 x", "10 mm"]);
}

#[test]
fn like_holes_are_one_warning_that_names_them() {
    let issue = only(&format!(
        "{SHOP}{PLATE}for i in range(12):\n    hole(p,'z+',at=(10+15*i,50),diameter=7,depth=10,id='h%d' % i)\n"
    ));
    says(&issue, "drill_missing", &["h0, h1", "and 4 more"]);
}

#[test]
fn a_closed_pocket_keeps_the_radius_of_the_cutter_that_reaches() {
    let pocket = |extra: &str, rect: &str, depth: f64| {
        format!(
            "workshop(cutters=[(8,10),(12,40)]{extra})\n{PLATE}pocket(p,'z+',rect={rect},depth={depth},id='seat')\n"
        )
    };
    let closed = "(50,30,110,70)";
    let shallow = only(&pocket("", closed, 9.0));
    says(
        &shallow,
        "inner_corner_too_tight",
        &["seat", "4 inner corners", "radius 0 mm", "leaves 4 mm"],
    );
    assert_eq!(
        shallow.where_mm,
        Some(([1050., 30., 9.], [1110., 70., 18.]))
    );
    says(
        &only(&pocket("", closed, 12.0)),
        "inner_corner_too_tight",
        &["leaves 6 mm"],
    );
    assert_eq!(report(&pocket(",corner_radius=4", closed, 9.0)).0, []);
    assert_eq!(report(&pocket(",corner_radius=4", closed, 12.0)).0.len(), 1);
    // A groove running out at both ends and a rebate have no inner corner.
    assert_eq!(report(&pocket("", "(-1,30,201,40)", 9.0)).0, []);
    assert_eq!(report(&pocket("", "(-1,90,201,101)", 9.0)).0, []);
    // Out at one end: two corners.
    says(
        &only(&pocket("", "(-1,30,100,60)", 9.0)),
        "inner_corner_too_tight",
        &["2 inner corners"],
    );
    says(
        &only(&pocket("", "(-1,30,201,36)", 9.0)),
        "cutter_too_wide",
        &["6 mm wide", "d8, d12"],
    );
    says(
        &only(&pocket("", "(-1,30,201,40)", 12.0)),
        "tool_too_short",
        &["12 mm deep", "reach 10 mm"],
    );
}

#[test]
fn a_cut_is_judged_by_its_corners_arcs_and_width() {
    let shop = "workshop(drills=[(30,20)],cutters=[(8,20),(12,40)])\n";
    let cut =
        |profile: &str| format!("{shop}{PLATE}cut(p,profile={profile},through=True,name='win')\n");
    let window = "[(50,20),(110,20),(110,60),(50,60)]";
    says(
        &only(&cut(window)),
        "inner_corner_too_tight",
        &["win", "4 inner corners", "leaves 4 mm"],
    );
    // Drawn the other way round, and a notch open at the edge.
    says(
        &only(&cut("[(50,60),(110,60),(110,20),(50,20)]")),
        "inner_corner_too_tight",
        &["4 inner corners"],
    );
    says(
        &only(&cut("[(-5,-5),(30,-5),(30,30),(-5,30)]")),
        "inner_corner_too_tight",
        &["1 inner corner of"],
    );
    let slot = |radius: f64| {
        let (low, mid, high) = (20.0, 20.0 + radius, 20.0 + 2.0 * radius);
        cut(&format!(
            "[['a',[50,{low}],[100,{low}]],['b',[100,{low}],[100,{high}],{{'center':(100,{mid}),'clockwise':False}}],\
             ['c',[100,{high}],[50,{high}]],['d',[50,{high}],[50,{low}],{{'center':(50,{mid}),'clockwise':False}}]]"
        ))
    };
    assert_eq!(report(&slot(5.0)).0, []);
    // A drill as wide as a slot makes a hole of it, not the slot.
    let drill = slot(5.0).replace("(30,20)],cutters=[(8,20),", "(10,20)],cutters=[");
    says(&only(&drill), "cutter_too_wide", &["10 mm wide", "(d12)"]);
    says(&only(&slot(3.0)), "cutter_too_wide", &["6 mm wide"]);
    let round = "[['a',[65,50],[35,50],{'center':(50,50),'clockwise':False}],\
                  ['b',[35,50],[65,50],{'center':(50,50),'clockwise':False}]]";
    assert_eq!(report(&cut(round)).0, []);
    // A mirror carries the pocket and its open end on.
    let mirrored = only(&format!(
        "{shop}{PLATE}pocket(p,'z+',rect=(-1,30,100,60),depth=9,id='seat')\nmirror(p,axis='x')\n"
    ));
    says(&mirrored, "inner_corner_too_tight", &["2 inner corners"]);
    assert_eq!(
        mirrored.where_mm,
        Some(([1100., 30., 9.], [1201., 60., 18.]))
    );
}

/// Review run 1743: a bent cut was as wide as the rectangle around it, so an L
/// of 6 mm grooves passed as made by a d8 cutter.
#[test]
fn a_cut_is_as_wide_as_its_narrowest_passage() {
    let shop = "workshop(cutters=[(8,20)],corner_radius=4,min_wall=4)\n";
    let cut = |profile: &str, how: &str| {
        format!("{shop}{PLATE}cut(p,profile={profile},{how},name='win')\n")
    };
    let ell = "[(40,20),(120,20),(120,26),(46,26),(46,80),(40,80)]";
    let through = "through=True";
    for (profile, width) in [
        (ell, "6 mm"),
        // Drawn the other way round, and with every corner rounded.
        (
            "[(40,80),(46,80),(46,26),(120,26),(120,20),(40,20)]",
            "6 mm",
        ),
        (
            "round_corners([(40,20),(120,20),(120,26),(46,26),(46,80),(40,80)],2)",
            "6 mm",
        ),
        // A U with one narrow leg, and an L that runs out of the part.
        (
            "[(40,20),(120,20),(120,80),(115,80),(115,32),(52,32),(52,80),(40,80)]",
            "5 mm",
        ),
        (
            "[(-5,20),(120,20),(120,80),(114,80),(114,26),(-5,26)]",
            "6 mm",
        ),
        // A window with a slot, and two joined by a neck or by two points.
        (
            "[(40,20),(100,20),(100,45),(140,45),(140,51),(100,51),(100,80),(40,80)]",
            "6 mm",
        ),
        (
            "[(40,20),(80,20),(80,45),(100,45),(100,20),(140,20),(140,80),(100,80),(100,51),(80,51),(80,80),(40,80)]",
            "6 mm",
        ),
        (
            "[(40,20),(90,47),(140,20),(140,80),(90,53),(40,80)]",
            "6 mm",
        ),
        // A groove along an arc, and a triangle: its largest disc.
        (
            "[['a',(130,20),(70,20),{'center':(100,20),'clockwise':False}],['b',(70,20),(76,20)],\
             ['c',(76,20),(124,20),{'center':(100,20),'clockwise':True}],['d',(124,20),(130,20)]]",
            "6 mm",
        ),
        ("[(50,20),(62,20),(56,30.392305)]", "6.928 mm"),
    ] {
        let issue = only(&cut(profile, through));
        let words = [&format!(": {width} wide at its narrowest"), "win", "d8"];
        says(&issue, "cutter_too_wide", &words);
    }
    // The place is across the passage, in a blind cut and a mirrored part too.
    let blind = cut(ell, "depth=6");
    for (source, z) in [
        (blind.clone(), [12., 18.]),
        (format!("{blind}mirror(p,axis='z')\n"), [0., 6.]),
    ] {
        let (low, high) = only(&source).where_mm.unwrap();
        assert_eq!([low[2], high[2]], z);
        assert!(
            (high[0] - low[0]).max(high[1] - low[1]) <= 6.0,
            "{low:?} {high:?}"
        );
    }
    let accepted = format!(
        "{}accept_limit(p,'win',kind='cutter_too_wide',value=6,reason='sawn')\n",
        cut(ell, through)
    );
    assert_eq!(report(&accepted).0, []);
    // Wide enough for the cutter; a corner, a step, a shallow notch or a sharp
    // tip is no passage, nor is a leg open along the part's edge.
    for profile in [
        "[(40,20),(120,20),(120,28),(48,28),(48,80),(40,80)]",
        "round_corners([(40,20),(120,20),(120,28),(48,28),(48,80),(40,80)],4)",
        "[(41,20),(99,20),(100,21),(100,80),(40,80),(40,21)]",
        "[(40,20),(70,20),(70,21),(100,21),(100,80),(40,80)]",
        "[(40,20),(100,20),(100,45),(101,45),(101,51),(100,51),(100,80),(40,80)]",
        "[(40,30),(140,50),(40,70)]",
        "[['a',(40,30),(140,30)],['b',(140,30),(40,30),{'through':(90,50)}]]",
        "[(-5,-5),(150,-5),(150,6),(6,6),(6,80),(-5,80)]",
    ] {
        assert_eq!(report(&cut(profile, through)).0, [], "{profile}");
    }
}

/// Review run 1744: a straight groove made with `cut()` was silent as soon as it
/// ran out at the part's edge, though `pocket()` told the same one.
#[test]
fn a_groove_cut_out_at_the_edge_is_as_narrow_as_a_closed_one() {
    let source = |cut: &str| {
        format!("workshop(cutters=[(8,20)],corner_radius=4,min_wall=4)\n{PLATE}{cut}\n")
    };
    let cut = |profile: &str| source(&format!("cut(p,profile={profile},depth=9,name='win')"));
    let across = "[(-1,30),(201,30),(201,36),(-1,36)]";
    let short = "[(50,-900),(56,-900),(56,4),(50,4)]";
    for (profile, words) in [
        (across, "6 mm wide, narrower"),
        ("[(50,-5),(56,-5),(56,40),(50,40)]", "6 mm wide, narrower"),
        // The other way round, a side in two pieces, a rounded end, turned.
        ("[(50,40),(56,40),(56,-5),(50,-5)]", "6 mm wide, narrower"),
        (
            "[(50,-5),(56,-5),(56,20),(56,40),(50,40)]",
            "6 mm wide, narrower",
        ),
        (
            "[['a',(50,-5),(56,-5)],['b',(56,-5),(56,40)],\
             ['c',(56,40),(50,40),{'center':(53,40),'clockwise':False}],['d',(50,40),(50,-5)]]",
            "6 mm wide, narrower",
        ),
        (
            "[(52.4,-12),(57.2,-15.6),(87.2,24.4),(82.4,28)]",
            "6 mm wide, narrower",
        ),
        // Shorter in the part than it is wide, drawn far past the edge; a
        // half round; a mouth narrower than the inside.
        (short, "6 mm wide, narrower"),
        ("[(50,-1),(56,-1),(56,3),(50,3)]", "6 mm wide, narrower"),
        (
            "[(97,0),(97,-1),(103,-1),(103,0),(110,12),(90,12)]",
            "6 mm wide at its narrowest",
        ),
        // So shallow that a cutter a little wider still reaches its end.
        (
            "[(50,-1),(56,-1),(56,2),(50,2)]",
            "6.5 mm across is the widest cutter that reaches the end",
        ),
    ] {
        says(&only(&cut(profile)), "cutter_too_wide", &["win", words]);
    }
    // The place is in the part, where the sides stand, and is mirrored with it.
    for (mirror, y) in [("", [0., 4.]), ("\nmirror(p,axis='y')", [96., 100.])] {
        let issue = only(&format!("{}{mirror}\n", cut(short).trim_end()));
        let (low, high) = issue.where_mm.unwrap();
        assert_eq!([low[0], high[0], low[2], high[2]], [1050., 1056., 9., 18.]);
        assert!(y[0] <= low[1] && high[1] <= y[1], "{low:?} {high:?}");
    }
    // Into a pocket as deep as it is, it is told; inside that pocket it is air.
    let seat = "pocket(p,'z+',rect=(60,20,120,80),depth=9,id='seat')\n";
    let groove = |from: i32| {
        source(&format!(
            "{seat}cut(p,profile=[({from},40),(80,40),(80,46),({from},46)],depth=9,name='win')"
        ))
    };
    says(&only(&groove(-1)), "cutter_too_wide", &["win", "6 mm wide"]);
    assert_eq!(report(&groove(70)).0, []);
    // The gap it leaves in the wall of a wide recess makes that one no narrower.
    for seat in [
        "[(60,20),(120,20),(120,80),(60,80)]",
        "[(60,20),(120,20),(120,80),(60,80),(60,46),(60,40)]",
        "[['a',(120,50),(80,50),{'center':(100,50),'clockwise':False}],\
          ['b',(80,50),(120,50),{'center':(100,50),'clockwise':False}]]",
    ] {
        let issue = only(&source(&format!(
            "cut(p,profile={seat},depth=9,name='seat')\npocket(p,'z+',rect=(-1,40,85,46),depth=9,id='win')"
        )));
        says(&issue, "cutter_too_wide", &["win in plate", "6 mm wide"]);
    }
    // Wide enough; a rebate, a notch off a corner, one that the cutter's round
    // reaches the end of, and a half round of the cutter's own radius.
    for profile in [
        "[(-1,30),(201,30),(201,38),(-1,38)]",
        "[(50,-5),(58,-5),(58,40),(50,40)]",
        "[(50,-1),(58,-1),(58,4),(50,4)]",
        "[(-1,-1),(201,-1),(201,6),(-1,6)]",
        "[(-1,-1),(6,-1),(6,6),(-1,6)]",
        "[(50,-1),(56,-1),(56,1),(50,1)]",
        "[(50,-1),(110,-1),(110,3),(50,3)]",
        "[['a',(96,-1),(104,-1)],['b',(104,-1),(104,0)],\
         ['c',(104,0),(96,0),{'center':(100,0),'clockwise':False}],['d',(96,0),(96,-1)]]",
    ] {
        assert_eq!(report(&cut(profile)).0, [], "{profile}");
    }
}

/// Review run 1745: a pocket's notch at the edge, shorter in the part than it is
/// wide, was silent, or told by how far past the edge its rectangle was drawn.
#[test]
fn a_notch_pocketed_at_the_edge_is_as_narrow_as_the_same_one_cut_out() {
    let pocket = |face: &str, rect: &str| {
        format!(
            "workshop(cutters=[(8,20)],corner_radius=4,min_wall=4)\n{PLATE}pocket(p,'{face}',rect={rect},depth=9,id='win')\n"
        )
    };
    let wide = "6 mm wide, narrower";
    for (face, rect, words) in [
        ("z+", "(50,-1,56,3)", wide),
        ("z+", "(50,-5,56,3)", wide),
        ("z+", "(50,0,56,4)", wide),
        ("z-", "(50,-1,56,3)", wide),
        ("z+", "(-1,50,3,56)", wide),
        ("z+", "(197,50,201,56)", wide),
        // In a side face, out at its long edge, and across all of it.
        ("y-", "(50,-1,56,3)", wide),
        ("y+", "(50,15,56,19)", wide),
        ("x-", "(50,-1,56,3)", wide),
        ("x+", "(50,-1,56,19)", wide),
        ("y-", "(-1,6,201,12)", wide),
        // Closed all round, and one that a wider cutter reaches the end of.
        ("y-", "(50,6,90,12)", wide),
        (
            "z+",
            "(50,-1,56,2)",
            "6.5 mm across is the widest cutter that reaches the end",
        ),
        (
            "y-",
            "(50,-1,56,2)",
            "6.5 mm across is the widest cutter that reaches the end",
        ),
    ] {
        let source = pocket(face, rect);
        let (found, _) = report(&source);
        let told: Vec<_> = (found.iter())
            .filter(|issue| issue.kind == "cutter_too_wide")
            .collect();
        assert_eq!(told.len(), 1, "{face} {rect}: {found:?}");
        says(told[0], "cutter_too_wide", &["win", words]);
        let mirrored = report(&format!("{source}mirror(p,axis='y')\nmirror(p,axis='z')\n")).0;
        assert_eq!(mirrored.len(), found.len(), "{face} {rect}: {mirrored:?}");
        let again = mirrored.iter().find(|issue| issue.kind == told[0].kind);
        assert_eq!(again.map(|issue| &issue.message), Some(&told[0].message));
    }
    // In a slanted side of an extruded part.
    for (rect, told) in [("(50,-1,56,3)", true), ("(50,-1,58,4)", false)] {
        let (found, _) = report(&format!(
            "workshop(cutters=[(8,20)],corner_radius=4)\np=extrude('plate',profile=[(0,0),(200,0),(150,100),(0,100)],distance=18)\npocket(p,'segment1',rect={rect},depth=9,id='win')\n"
        ));
        assert_eq!(found.len(), usize::from(told), "{rect}: {found:?}");
        (found.iter()).for_each(|issue| says(issue, "cutter_too_wide", &["win", wide]));
    }
    // The place is in the part, between the sides that stand.
    for (face, rect, low, high) in [
        ("z+", "(50,-900,56,4)", [1050., 0., 9.], [1056., 4., 18.]),
        ("y-", "(50,-900,56,4)", [1050., 0., 0.], [1056., 9., 4.]),
    ] {
        let (from, to) = only(&pocket(face, rect)).where_mm.unwrap();
        assert_eq!((from[0], to[0]), (low[0], high[0]));
        assert!(
            (0..3).all(|axis| low[axis] <= from[axis] && to[axis] <= high[axis]),
            "{face}: {from:?} {to:?}"
        );
    }
    // Wide enough, a rebate, a notch off a corner, one too shallow to matter.
    for (face, rect) in [
        ("z+", "(50,-1,58,4)"),
        ("z+", "(-1,-1,201,6)"),
        ("z+", "(-1,-1,6,6)"),
        ("z+", "(50,-1,56,1)"),
        ("z+", "(50,-1,110,3)"),
        ("y-", "(50,-1,58,4)"),
        ("y-", "(-1,-1,201,6)"),
        ("y-", "(50,-1,56,1)"),
        ("y-", "(50,-1,58,19)"),
    ] {
        assert_eq!(report(&pocket(face, rect)).0, [], "{face} {rect}");
    }
}

#[test]
fn a_thin_wall_is_measured_beside_under_and_between() {
    let shop = "workshop(min_wall=4)\n";
    let edge = only(&format!(
        "{shop}{PLATE}hole(p,'z+',at=(6,50),diameter=8,depth=10,id='edge')\n"
    ));
    says(
        &edge,
        "wall_too_thin",
        &["edge", "2 mm of material", "at least 4 mm"],
    );
    let (low, high) = edge.where_mm.unwrap();
    assert_eq!((low[0], high[0]), (1000., 1002.));
    assert_eq!(
        report(&format!(
            "{shop}{PLATE}hole(p,'z+',at=(8,50),diameter=8,depth=10)\n"
        ))
        .0,
        []
    );
    let between = only(&format!(
        "{shop}{PLATE}hole(p,'z+',at=(50,50),diameter=8,depth=10,id='a')\nhole(p,'z+',at=(61,50),diameter=8,depth=10,id='b')\n"
    ));
    says(
        &between,
        "wall_too_thin",
        &["a and b", "3 mm of material is left between"],
    );
    // A counterbore is one shape with its hole.
    assert_eq!(
        report(&format!(
            "{shop}{PLATE}hole(p,'z+',at=(50,50),diameter=5,depth=18,through=True)\nhole(p,'z+',at=(50,50),diameter=10,depth=5)\n"
        ))
        .0,
        []
    );
    says(
        &only(&format!(
            "{shop}{PLATE}pocket(p,'z+',rect=(50,30,110,70),depth=16,id='seat')\n"
        )),
        "wall_too_thin",
        &["seat", "2 mm of material is left under"],
    );
    says(
        &only(&format!(
            "{shop}{PLATE}pocket(p,'z+',rect=(50,3,110,70),depth=9,id='seat')\n"
        )),
        "wall_too_thin",
        &["seat", "3 mm of material is left beside"],
    );
}

/// Review run 1719: the material behind a blind hole and between holes from
/// opposite sides was held to 3 mm only, whatever `min_wall` was declared.
#[test]
fn the_declared_wall_is_kept_behind_a_blind_hole_and_between_opposing_ones() {
    let walls = |shop: &str, machining: &str| {
        let source = format!("{shop}{PLATE}{machining}");
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        assert_eq!(report.bom.tools_unverified, Vec::<String>::new());
        (report.issues.into_iter())
            .filter(|issue| issue.kind.contains("wall_too_thin"))
            .collect::<Vec<_>>()
    };
    let shop = "workshop(drills=[(5,40)],cutters=[(8,20)],corner_radius=4,min_wall=6)\n";
    let bore = |depth: f64| format!("hole(p,'z+',at=(50,50),diameter=5,depth={depth},id='bore')\n");
    let facing = "hole(p,'z+',at=(50,50),diameter=5,depth=7,id='a')\nhole(p,'z-',at=(50,50),diameter=5,depth=7,id='b')\n";
    for (machining, kind, words) in [
        (
            bore(14.0),
            "hole_wall_too_thin",
            ["bore", "leaving 4 mm", "at least 6 mm"],
        ),
        // Under 3 mm it is still one warning, with the declared limit.
        (
            bore(16.0),
            "hole_wall_too_thin",
            ["bore", "leaving 2 mm", "at least 6 mm"],
        ),
        // Down to a pocket in the back, not to the far face.
        (
            format!(
                "pocket(p,'z-',rect=(30,30,70,70),depth=4,id='seat')\n{}",
                bore(10.0)
            ),
            "hole_wall_too_thin",
            ["bore", "leaving 4 mm", "at least 6 mm"],
        ),
        (
            facing.to_owned(),
            "opposing_holes_wall_too_thin",
            ["a and b", "leave 4 mm", "at least 6 mm"],
        ),
    ] {
        let found = walls(shop, &machining);
        assert_eq!(found.len(), 1, "{machining}: {found:?}");
        says(&found[0], kind, &words);
        assert_eq!(found[0].severity, Severity::Warning);
    }
    assert_eq!(walls(shop, &bore(12.0)), []);
    // Without a declared wall, or with a thinner one, 3 mm are kept.
    for shop in [
        "workshop(drills=[(5,40)])\n",
        "workshop(drills=[(5,40)],min_wall=1)\n",
    ] {
        assert_eq!(walls(shop, &bore(14.0)), []);
        assert_eq!(walls(shop, facing), []);
        says(
            &walls(shop, &bore(16.0))[0],
            "hole_wall_too_thin",
            &["leaving 2 mm", "at least 3 mm"],
        );
    }
}

/// Review run 1721: the floor of a recess was measured at five fixed places
/// along its walls, so 2 mm left where two grooves cross went unseen.
#[test]
fn the_wall_between_two_recesses_is_measured_wherever_they_come_near() {
    let shop = "workshop(drills=[(5,120),(40,20)],cutters=[(4,20)],corner_radius=4,min_wall=4)\n";
    let top = "pocket(p,'z+',rect=(-1,30,201,40),depth=10,id='top')\n";
    for left in (5..190).step_by(9) {
        let bottom = format!(
            "pocket(p,'z-',rect=({left},-1,{},101),depth=6,id='bottom')\n",
            left + 10
        );
        let source = format!("{shop}{PLATE}{top}{bottom}");
        says(
            &only(&source),
            "wall_too_thin",
            &["top", "bottom", "2 mm of material", "at least 4 mm"],
        );
        assert_eq!(report(&source).1, Vec::<String>::new());
        let (low, high) = only(&source).where_mm.unwrap();
        let left = f64::from(left);
        assert_eq!(low, [1000. + left, 30., 6.]);
        assert_eq!(high, [1010. + left, 40., 8.]);
    }
    let pocket = |id: &str, face: &str, rect: &str, depth: f64| {
        format!("pocket(p,'{face}',rect={rect},depth={depth},id='{id}')\n")
    };
    let cut = |id: &str, profile: &str, depth: f64| {
        format!("cut(p,profile={profile},depth={depth},name='{id}')\n")
    };
    let hole = |id: &str, face: &str, at: &str, diameter: f64, depth: f64| {
        format!("hole(p,'{face}',at={at},diameter={diameter},depth={depth},id='{id}')\n")
    };
    let long = "(20,20,180,40)";
    for (machining, names, wall) in [
        // Side by side: a short pocket next to a long one, off its middle.
        (
            pocket("a", "z+", long, 9.0) + &pocket("b", "z+", "(70,42,80,60)", 9.0),
            "a and b",
            "2 mm",
        ),
        // Corner to corner: 1.5 mm aside each way, or aside and in depth.
        (
            pocket("a", "z+", long, 9.0) + &pocket("b", "z+", "(181.5,41.5,195,60)", 9.0),
            "a and b",
            "2.121 mm",
        ),
        (
            pocket("a", "z+", long, 9.0) + &pocket("b", "z-", "(70,41.5,80,60)", 7.0),
            "a and b",
            "2.5 mm",
        ),
        // A slanted cut over a groove in the back.
        (
            pocket("a", "z-", "(-1,30,201,40)", 6.0)
                + &cut("b", "[(60,10),(75,10),(95,60),(80,60)]", 10.0),
            "a and b",
            "2 mm",
        ),
        // A hole beside a pocket, off its middle, and one drilled from the edge
        // that passes under a narrow groove.
        (
            pocket("a", "z+", long, 9.0) + &hole("h", "z+", "(73,45)", 5.0, 9.0),
            "h and a",
            "2.5 mm",
        ),
        (
            pocket("a", "z+", "(62,-1,71,101)", 5.0) + &hole("h", "x-", "(50,9)", 5.0, 100.0),
            "h and a",
            "1.5 mm",
        ),
        // A small pocket behind a wide blind hole, between its axis and rim.
        (
            pocket("a", "z-", "(58,48,66,52)", 6.0) + &hole("h", "z+", "(50,50)", 40.0, 10.0),
            "h and a",
            "2 mm",
        ),
    ] {
        let machining = machining.as_str();
        // Mirrored, the same wall is found on the other side.
        for turned in ["", "mirror(p,axis='z')\n", "mirror(p,axis='x')\n"] {
            let source = format!("{shop}{PLATE}{machining}{turned}");
            let issue = only(&source);
            says(
                &issue,
                "wall_too_thin",
                &[&format!(
                    "{names} in plate: {wall} of material is left between"
                )],
            );
        }
    }
    // Two that meet are one shape, and 4 mm are enough.
    for machining in [
        pocket("a", "z+", long, 9.0) + &pocket("b", "z+", "(70,40,80,60)", 9.0),
        pocket("a", "z+", long, 9.0) + &pocket("b", "z+", "(70,30,80,60)", 12.0),
        pocket("a", "z+", long, 9.0) + &pocket("b", "z+", "(70,44,80,60)", 9.0),
        pocket("a", "z+", long, 9.0) + &pocket("b", "z-", "(70,-1,80,101)", 5.0),
        pocket("a", "z+", long, 9.0) + &hole("h", "z+", "(73,30)", 5.0, 13.0),
        // The groove ends in a wedge at a slanted edge; it has no thin wall.
        cut("a", "[(150,-1),(201,-1),(201,60)]", 13.0) + &pocket("b", "z+", "(-1,30,201,40)", 9.0),
    ] {
        assert_eq!(
            report(&format!("{shop}{PLATE}{machining}")).0,
            [],
            "{machining}"
        );
    }
    // Nor at a slanted edge of the part itself; a pocket near that edge has.
    let mitred = |rect: &str| {
        format!(
            "{shop}p=extrude('plate',profile=[(0,0),(200,0),(140,100),(0,100)],distance=18)\npocket(p,'end',rect={rect},depth=9,id='a')\n"
        )
    };
    assert_eq!(report(&mitred("(-1,30,201,40)")).0, []);
    // 4.5 mm along the plate, 4.5·100/√(60² + 100²) across the wall.
    let slanted = only(&mitred("(20,30,159.5,60)"));
    says(
        &slanted,
        "wall_too_thin",
        &["a in plate: 3.859 mm", "beside it"],
    );
    // Where a third recess opens the thinnest place, the wall beside it counts.
    let opened = pocket("a", "z+", "(20,20,60,40)", 9.0)
        + &pocket("b", "z+", "(20,42,60,60)", 9.0)
        + &pocket("c", "z+", "(30,35,50,45)", 9.0);
    says(
        &only(&format!("{shop}{PLATE}{opened}")),
        "wall_too_thin",
        &["a and b in plate: 2 mm"],
    );
    let gone = opened.replace("(30,35,50,45)", "(19,35,61,45)");
    assert_eq!(report(&format!("{shop}{PLATE}{gone}")).0, []);
}

/// Review run 1728: the wall between a face bore and an edge dowel was measured
/// by no check, and nothing said so.
#[test]
fn the_wall_between_holes_at_an_angle_is_measured_where_they_come_nearest() {
    let shop = "workshop(drills=[(5,40),(8,120)],cutters=[(4,20)],corner_radius=4,min_wall=4)\n";
    let bore = |depth: f64| format!("hole(p,'z+',at=(50,50),diameter=5,depth={depth},id='bore')\n");
    let dowel = |across: f64, depth: f64| {
        format!("hole(p,'x-',at=({across},9),diameter=8,depth={depth},id='dowel')\n")
    };
    let thin = |machining: &str, wall: &str| {
        for turned in ["", "mirror(p,axis='z')\n", "mirror(p,axis='x')\n"] {
            let issue = only(&format!("{shop}{PLATE}{machining}{turned}"));
            let words = format!("in plate: {wall} mm of material is left between them");
            says(&issue, "wall_too_thin", &["bore", "dowel", &words]);
        }
    };
    // Side by side, whichever is written first.
    thin(&(bore(10.0) + &dowel(57.5, 60.0)), "1");
    thin(&(dowel(57.5, 60.0) + &bore(10.0)), "1");
    let place = only(&format!("{shop}{PLATE}{}{}", bore(10.0), dowel(57.5, 60.0)));
    assert_eq!(place.where_mm, Some(([1050., 52.5, 9.], [1050., 53.5, 9.])));
    // The dowel under the floor of the bore, and ending before its side.
    thin(&(bore(3.0) + &dowel(50.0, 60.0)), "2");
    thin(&(bore(14.0) + &dowel(50.0, 45.0)), "2.5");
    // Rim to rim: 1.5 mm along and, from 13 to 15, 2 mm up.
    thin(&(bore(3.0) + &dowel(50.0, 46.0)), "2.5");
    // They meet, or keep the wall.
    for machining in [
        bore(14.0) + &dowel(50.0, 60.0),
        bore(14.0) + &dowel(55.0, 60.0),
        bore(10.0) + &dowel(60.5, 60.0),
        bore(14.0) + &dowel(50.0, 43.5),
        bore(1.0) + &dowel(50.0, 60.0),
    ] {
        assert_eq!(
            report(&format!("{shop}{PLATE}{machining}")).0,
            [],
            "{machining}"
        );
    }
    // A groove takes the thinnest place away; the wall under it is left.
    let groove = "pocket(p,'z+',rect=(20,49,80,54),depth=9,id='groove')\n";
    let opened = report(&format!(
        "{shop}{PLATE}{groove}{}{}",
        bore(16.0),
        dowel(57.5, 60.0)
    ))
    .0;
    assert_eq!(opened.len(), 1, "{opened:?}");
    let wall = opened[0].message.strip_prefix("bore and dowel in plate: ");
    let wall: f64 = wall.unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!((1.0..1.2).contains(&wall), "{opened:?}");
    assert!(opened[0].where_mm.unwrap().1[2] <= 9.0, "{opened:?}");
    // Through the two arms of an angle, passing each other in its opening: past
    // the arms there is no wall, whether they would meet there or not.
    let angle = |a: &str, b: &str| {
        let source = format!(
            "{shop}p=extrude('plate',profile=[(0,0),(100,0),(100,40),(40,40),(40,100),(0,100)],\
             distance=40)\n\
             hole(p,'segment6',world=(0,{a}),diameter=8,depth=100,through=True,id='a')\n\
             hole(p,'segment1',world=({b}),diameter=8,depth=100,through=True,id='b')\n"
        );
        report(&source).0
    };
    assert_eq!(angle("60,10", "70,0,21"), []);
    assert_eq!(angle("60,20", "70,0,20"), []);
    // Round the inner corner of the angle a thin web is left between them.
    let web = angle("45,20", "45,0,20");
    assert_eq!(web.len(), 1, "{web:?}");
    says(
        &web[0],
        "wall_too_thin",
        &["a and b in plate", "between them"],
    );
}

/// Review run 1722: without `min_wall` the thin floor of a pocket went unsaid.
#[test]
fn machined_parts_without_a_declared_wall_are_listed() {
    let open = |source: &str| {
        let report = run("workshop.star", source, &BTreeMap::new()).unwrap().1;
        report.bom.walls_unverified
    };
    let pocket = "pocket(p,'z+',rect=(50,30,110,70),depth=17.5,id='seat')\n";
    let hole = "hole(p,'z+',at=(50,50),diameter=5,depth=10)\n";
    let cut = "cut(p,profile=[(50,20),(110,20),(110,60)],through=True,name='win')\n";
    for machining in [pocket, hole, cut] {
        assert_eq!(open(&format!("{SHOP}{PLATE}{machining}")), ["plate"]);
    }
    let steel = "workshop(drills=[(5,40)],min_wall=4,materials='steel')\n";
    let board = "workshop(cutters=[(8,20)],materials='MDF')\n";
    assert_eq!(
        open(&format!("{steel}{board}{PLATE}{pocket}")),
        ["plate"],
        "the limit of another material is not this part's"
    );
    for source in [
        format!("workshop(min_wall=4)\n{PLATE}{pocket}"),
        format!("{SHOP}{PLATE}"),
        // Without a workshop the part is unverified as a whole.
        format!("{PLATE}{pocket}"),
    ] {
        assert_eq!(open(&source), Vec::<String>::new(), "{source}");
    }
}

/// Review run 1723: the walls were measured to the edge before its chamfer, so
/// 0.7 mm left between a pocket and a bevel gave no warning.
#[test]
fn a_chamfered_or_rounded_edge_thins_the_wall_beside_machining() {
    let shop = "workshop(drills=[(8,40)],cutters=[(4,20)],corner_radius=4,min_wall=4)\n";
    let bevel = "chamfer(p,edges=[['z-','y-']],distance=10,name='bevel')\n";
    let seat = "pocket(p,'z+',rect=(50,6.5,110,40),depth=13.5,id='seat')\n";
    // The lower edge of the pocket to the plane y + z = 10.
    for source in [
        format!("{shop}{PLATE}{bevel}{seat}"),
        format!("{shop}{PLATE}{seat}{bevel}"),
        format!("{shop}{PLATE}{seat}{bevel}mirror(p,axis='z')\n"),
        // The coordinates on a face are mirrored with it.
        format!("{shop}{PLATE}{bevel}mirror(p,axis='y')\n{seat}"),
    ] {
        let issue = only(&source);
        says(
            &issue,
            "wall_too_thin",
            &["seat and bevel in plate: 0.707 mm", "at least 4 mm"],
        );
    }
    let place = only(&format!("{shop}{PLATE}{bevel}{seat}")).where_mm;
    let (low, high) = place.unwrap();
    assert_eq!((low[1], low[2]), (6., 4.));
    assert_eq!((high[1], high[2]), (6.5, 4.5));
    // The same pocket without the bevel, and a bevel far from it.
    for machining in [
        seat.to_owned(),
        seat.to_owned() + &bevel.replace("y-", "y+"),
    ] {
        assert_eq!(report(&format!("{shop}{PLATE}{machining}")).0, []);
    }
    // Rounded: 10 mm from the axis at y = z = 10 to the surface.
    let round = bevel
        .replace("chamfer", "fillet")
        .replace("distance", "radius");
    let close = seat.replace("6.5,", "5,").replace("13.5", "14");
    says(
        &only(&format!("{shop}{PLATE}{round}{close}")),
        "wall_too_thin",
        // 10 - |(10, 10) - (5, 4)| = 2.19
        &["seat and bevel in plate: 2.1"],
    );
    // A hole beside a bevelled corner: (10 + 10 - 10) / √2 - 4.
    let corner = "chamfer(p,edges=[['x-','y-']],distance=10,name='bevel')\n";
    let bore = |at: f64| {
        format!("{shop}{PLATE}{corner}hole(p,'z+',at=({at},{at}),diameter=8,depth=9,id='h')\n")
    };
    says(
        &only(&bore(10.0)),
        "wall_too_thin",
        &["h and bevel in plate: 3.071 mm"],
    );
    assert_eq!(report(&bore(12.0)).0, []);
    // Beside a dowel hole in the middle of an edge, rounding takes 2 of 5 mm.
    let dowel = "hole(p,'x-',at=(50,9),diameter=8,depth=30,id='h')\n";
    let eased = |radius: f64| {
        format!("{shop}{PLATE}{dowel}fillet(p,edges=[['x-','z+']],radius={radius},name='ease')\n")
    };
    says(
        &only(&eased(2.0)),
        "wall_too_thin",
        &["h and ease in plate: 3 mm"],
    );
    assert_eq!(report(&eased(1.0)).0, []);
    // A groove running out through a bevel is one shape with it.
    let groove = "pocket(p,'z+',rect=(-1,30,201,40),depth=9,id='groove')\n";
    let ends = "chamfer(p,edges=[['z+','x-'],['z+','x+']],distance=3,name='ends')\n";
    assert_eq!(report(&format!("{shop}{PLATE}{groove}{ends}")).0, []);
    // The bevelled rim of a cut takes 3 of the 6 mm to a pocket beside it.
    let window = "cut(p,profile=[['low',[50,20],[110,20]],['right',[110,20],[110,60]],\
                  ['top',[110,60],[50,60]],['left',[50,60],[50,20]]],through=True,name='win')\n\
                  chamfer(p,edges=[['z+','win.low']],distance=3,name='rim')\n";
    says(
        &only(&format!(
            "{shop}{PLATE}{window}pocket(p,'z+',rect=(50,5,110,14),depth=5,id='seat')\n"
        )),
        "wall_too_thin",
        &["seat and rim in plate: 3 mm"],
    );
    // And the rim of a round part 3 of the 5 mm beside a hole.
    let disc = "p=extrude('plate',profile=[['a',[100,50],[0,50],{'center':(50,50),'clockwise':False}],\
                ['b',[0,50],[100,50],{'center':(50,50),'clockwise':False}]],distance=18)\n\
                hole(p,'end',at=(91,50),diameter=8,depth=9,id='h')\n";
    assert_eq!(report(&format!("{shop}{disc}")).0, []);
    // Either half of a circle names the whole of its one face.
    for half in ["a", "b"] {
        let issue = only(&format!(
            "{shop}{disc}chamfer(p,edges=[['end','{half}']],distance=3,name='rim')\n"
        ));
        let wall = issue.message.strip_prefix("h and rim in plate: ").unwrap();
        let wall: f64 = wall.split(' ').next().unwrap().parse().unwrap();
        assert!((wall - 2.0).abs() < 0.02, "{issue:?}");
    }
}

/// Review run 1724: the kernel carries a finish on round smooth corners, but
/// the walls were measured to the named side alone, so 2 mm went unsaid.
#[test]
fn a_finish_runs_on_round_smooth_corners() {
    let shop = "workshop(drills=[(8,40)],min_wall=4)\n";
    let plate = |radii: &str| {
        format!(
            "p=extrude('plate',profile=round_corners([[0,0],[200,0],[200,100],[0,100]],{radii}),\
             distance=18)\n"
        )
    };
    let hole =
        |face: &str, x: f64| format!("hole(p,'{face}',at=({x},50),diameter=8,depth=9,id='h')\n");
    let found = |source: &str| {
        let report = run("workshop.star", source, &BTreeMap::new()).unwrap().1;
        let thin: Vec<_> = (report.issues.iter())
            .filter(|issue| issue.kind == "wall_too_thin")
            .map(|issue| issue.message.clone())
            .collect();
        (thin, report.bom.finishes_unverified)
    };
    let thin = |source: &str| {
        let (thin, open) = found(source);
        assert_eq!(
            (thin.len(), open.len()),
            (1, 0),
            "{source}: {thin:?} {open:?}"
        );
        assert!(
            thin[0].starts_with("h and ease in plate: 2 mm"),
            "{source}: {thin:?}"
        );
    };
    let none = |source: &str| assert_eq!(found(source), (vec![], vec![]), "{source}");
    let open = |source: &str, name: &str| {
        assert_eq!(found(source).1, [format!("{name} in plate")], "{source}");
    };
    let finish = |kind: &str, edge: &str, size: f64, name: &str| {
        let measure = if kind == "fillet" {
            "radius"
        } else {
            "distance"
        };
        format!("{kind}(p,edges=[{edge}],{measure}={size},name='{name}')\n")
    };
    for kind in ["fillet", "chamfer"] {
        let ease = |edge: &str| finish(kind, edge, 3.0, "ease");
        let front = ease("['end','segment1']");
        let rounded = plate("20");
        thin(&format!("{shop}{rounded}{front}{}", hole("end", 191.0)));
        thin(&format!("{shop}{rounded}{front}{}", hole("end", 9.0)));
        none(&format!("{shop}{rounded}{}", hole("end", 191.0)));
        none(&format!("{shop}{rounded}{front}{}", hole("end", 180.0)));
        // It stops at a sharp corner, whichever way round it comes.
        none(&format!(
            "{shop}{}{front}{}",
            plate("0"),
            hole("end", 191.0)
        ));
        let half = plate("[20,0,0,20]");
        thin(&format!("{shop}{half}{front}{}", hole("end", 9.0)));
        none(&format!("{shop}{half}{front}{}", hole("end", 191.0)));
        // Review run 1725: one contact hid the walls to the rest of the run.
        let groove = |rect: &str| {
            format!("{shop}{rounded}{front}pocket(p,'end',rect=({rect}),depth=9,id='h')\n")
        };
        thin(&groove("20,45,195,55"));
        thin(&groove("-1,45,195,55"));
        none(&groove("-1,45,201,55"));
        none(&groove("-1,45,190,55"));
        let cut = |outline: &str| {
            format!("{shop}{rounded}{front}cut(p,profile=[{outline}],depth=9,name='h')\n")
        };
        // Out over the edge, and then beside the same straight edge.
        thin(&cut("(-1,30),(15,30),(15,80),(5,80),(5,40),(-1,40)"));
        // At a slant the wall grows from nothing: no thickness to tell.
        open(&cut("(-1,30),(9,30),(22.4,80),(12.4,80)"), "ease");
        // At a slant, and then beside it: the thin wall told, or accepted,
        // does not hide that a thinner one was not measured.
        let both = cut("(-1,30),(15,30),(15,80),(5,80),(5,60),(-1,40)");
        assert_eq!(found(&both).0.len(), 1, "{both}");
        open(&both, "ease");
        // Out over the edge, and then past the inner corner the finish ends at.
        let (messages, unsure) = found(&format!(
            "{shop}p=extrude('plate',profile=[[0,0],[200,0],[200,100],[100,100],[100,50],[0,50]],\
             distance=18)\n{}cut(p,profile=[(20,51),(20,10),(112,10),(112,46),(102,46),(102,20),\
             (30,20),(30,51)],depth=9,name='h')\n",
            ease("['end','segment5']")
        ));
        assert_eq!((messages.len(), unsure.len()), (1, 0), "{messages:?}");
        // From (102, 46) to (100, 47).
        assert!(messages[0].starts_with("h and ease in plate: 2.236 mm"));
        // A turn at the kernel's limit is not told from a smooth joint.
        let bent = plate("0").replace("[200,0]", "[100,-5.0137],[200,0]");
        open(
            &format!("{shop}{bent}{front}{}", hole("end", 191.0)),
            "ease",
        );

        // A box corner is smooth once it was rounded, not when bevelled.
        let (front, bored) = (ease("['z+','y-']"), hole("z+", 191.0));
        let corner = |kind: &str| finish(kind, "['y-','x+']", 20.0, "corner");
        let (round, bevel) = (corner("fillet"), corner("chamfer"));
        thin(&format!("{shop}{PLATE}{round}{front}{bored}"));
        none(&format!("{shop}{PLATE}{bevel}{front}{bored}"));
        none(&format!("{shop}{PLATE}{front}{bored}"));
        // An edge that ends at an earlier finish runs on round it, off its faces.
        open(&format!("{shop}{PLATE}{front}{round}{bored}"), "corner");
        let next = finish(kind, "['z+','x-']", 3.0, "next");
        open(&format!("{shop}{PLATE}{front}{next}{bored}"), "next");
        // Finishes that do not meet, or are made at once, stay where they are.
        let back = finish(kind, "['z+','y+']", 3.0, "back");
        none(&format!("{shop}{PLATE}{front}{back}{bored}"));
        let both = ease("['z+','y-'],['z+','x-']");
        none(&format!("{shop}{PLATE}{both}{bored}"));
    }
    // The rim of a cut with rounded corners, all round: 6 - 3 mm.
    let window = "cut(p,profile=round_corners([[50,20],[110,20],[110,60],[50,60]],8),through=True,\
                  name='win')\nfillet(p,edges=[['z+','win.segment1']],radius=3,name='rim')\n";
    let beside = "hole(p,'z+',at=(120,40),diameter=8,depth=9,id='h')\n";
    let (thin, open) = found(&format!("{shop}{PLATE}{window}{beside}"));
    assert_eq!((thin.len(), open.len()), (1, 0), "{thin:?} {open:?}");
    assert!(thin[0].contains("h and rim in plate: 3 mm"), "{thin:?}");
}

/// A finish of an edge whose place is not worked out leaves the walls open.
#[test]
fn a_finish_the_walls_are_not_measured_to_is_named() {
    let open = |source: &str| {
        let report = run("workshop.star", source, &BTreeMap::new()).unwrap().1;
        report.bom.finishes_unverified
    };
    let half = "p=extrude('plate',profile=[['bow',[100,0],[0,0],{'center':(50,0),'clockwise':False}],\
                ['flat',[0,0],[100,0]]],distance=18)\n\
                fillet(p,edges=[['bow','flat']],radius=2,name='ease')\n";
    let hole = "hole(p,'end',at=(50,20),diameter=5,depth=9)\n";
    let shop = "workshop(drills=[(5,40)],min_wall=4)\n";
    assert_eq!(open(&format!("{shop}{half}{hole}")), ["ease in plate"]);
    for source in [
        // No machining, no limit, or an edge whose place is known.
        format!("{shop}{half}"),
        format!("workshop(drills=[(5,40)])\n{half}{hole}"),
        format!("{shop}{half}{hole}").replace("['bow','flat']", "['end','flat']"),
    ] {
        assert_eq!(open(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn tools_are_declared_completely_and_once() {
    for (source, words) in [
        ("workshop()", "give drills="),
        ("workshop(drills=[5])", "depth_ratio"),
        ("workshop(drills=[(0,5)])", "positive"),
        ("workshop(min_wall=1)\nworkshop(min_wall=2)", "given before"),
        (
            "workshop(min_wall=1,materials='a')\nworkshop(min_wall=2,materials=['b','a'])",
            "given before",
        ),
    ] {
        let error = run("workshop.star", source, &BTreeMap::new()).unwrap_err();
        assert!(error.to_string().contains(words), "{source}: {error}");
    }
}

/// Review run 1730: a deviation that is meant could be stated for no limit of
/// the workshop. The warning's hint gives the declaration that accepts it.
#[test]
fn a_meant_deviation_is_accepted_down_to_its_value() {
    let shop = "workshop(drills=[(5,12),(6,40)],cutters=[(8,6)],corner_radius=1,min_wall=4)\n";
    let bore = |x: f64, diameter: f64, depth: f64| {
        format!("hole(p,'z+',at=({x},50),diameter={diameter},depth={depth},id='bore')\n")
    };
    let seat = |width: f64, depth: f64| {
        format!(
            "pocket(p,'z+',rect=(50,30,90,{}),depth={depth},id='seat')\n",
            30.0 + width
        )
    };
    // Open at both ends, so without inner corners.
    let groove = |width: f64| {
        format!(
            "pocket(p,'z+',rect=(-1,30,201,{}),depth=5,id='seat')\n",
            30.0 + width
        )
    };
    let pair = |x: f64| {
        format!(
            "{}hole(p,'z+',at=({x},50),diameter=5,depth=8,id='next')\n",
            bore(50.0, 5.0, 8.0)
        )
    };
    let facing = |depth: f64| {
        format!(
            "{}hole(p,'z-',at=(50,50),diameter=5,depth={depth},id='back')\n",
            bore(50.0, 5.0, 7.5)
        )
    };
    let warnings = |machining: &str, accept: &str| {
        let source = format!("{shop}{PLATE}{machining}{accept}");
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        assert_eq!(report.errors, 0, "{:?}", report.issues);
        let found = (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>();
        (found, report.bom)
    };
    // Machining that misses one limit, and the same one missing it by more.
    for (kind, meant, worse) in [
        ("drill_missing", bore(50.0, 7.0, 8.0), bore(50.0, 7.5, 8.0)),
        (
            "tool_too_short",
            bore(50.0, 5.0, 13.0),
            bore(50.0, 5.0, 13.5),
        ),
        ("cutter_too_wide", groove(6.0), groove(5.0)),
        ("wall_too_thin", bore(4.5, 5.0, 8.0), bore(4.0, 5.0, 8.0)),
        ("wall_too_thin", pair(58.0), pair(57.0)),
        (
            "hole_wall_too_thin",
            bore(50.0, 6.0, 15.0),
            bore(50.0, 6.0, 16.0),
        ),
        ("opposing_holes_wall_too_thin", facing(7.5), facing(8.5)),
    ] {
        let (found, _) = warnings(&meant, "");
        assert_eq!(found.len(), 1, "{kind}: {found:?}");
        assert_eq!(found[0].kind, kind);
        let hint = &found[0].hint;
        let start = hint.find("accept_limit(").unwrap();
        let accept = hint[start..]
            .trim_end_matches('.')
            .replace('…', "'agreed with the client'");
        let (left, bom) = warnings(&meant, &accept);
        assert_eq!(left, [], "{accept}");
        assert!(bom.limits_missed.is_empty(), "{:?}", bom.limits_missed);
        assert_eq!(bom.limits_accepted.len(), 1, "{accept}");
        let accepted = &bom.limits_accepted[0];
        assert_eq!(accepted.measured_mm, accepted.accepted.value_mm);
        assert_eq!(accepted.accepted.reason, "agreed with the client");

        let (left, bom) = warnings(&worse, &accept);
        assert_eq!(left.len(), 1, "{accept}: {left:?}");
        says(&left[0], kind, &["mm was accepted"]);
        assert_eq!(bom.limits_missed.len(), 1);
        assert_eq!(bom.limits_accepted, []);
    }
    // The radius a cutter leaves in one pocket, not in the whole workshop.
    let corners =
        "accept_limit(p,'seat',kind='inner_corner_too_tight',value=4,reason='rounded insert')\n";
    assert_eq!(warnings(&seat(40.0, 5.0), corners).0, []);
    let tighter = corners.replace("value=4", "value=3");
    says(
        &warnings(&seat(40.0, 5.0), &tighter).0[0],
        "inner_corner_too_tight",
        &["leaves 4 mm", "3 mm was accepted"],
    );
    // A thin floor that is meant leaves the wall beside it checked.
    let near = "pocket(p,'z+',rect=(50,2,90,40),depth=5,id='seat')\n";
    let floor =
        "accept_limit(p,'seat',kind='wall_too_thin',side='under',value=1,reason='window')\n";
    let (left, _) = warnings(near, &format!("{corners}{floor}"));
    assert_eq!(left.len(), 2, "{left:?}");
    says(
        &left[1],
        "accepted_limit_unused",
        &["seat in plate", "wall_too_thin under it"],
    );
    says(
        &left[0],
        "wall_too_thin",
        &["2 mm of material is left beside"],
    );
}

/// Review run 1731: accepting that no cutter gets in or reaches the floor ended
/// the checks of the pocket, and its sharp corners were passed unseen. They are
/// judged by the cutter that is taken for granted, which is listed.
#[test]
fn an_accepted_cutter_leaves_the_corners_checked() {
    let check = |cutters: &str, machining: &str| {
        let source = format!(
            "workshop(drills=[(5,40)],cutters=[{cutters}],corner_radius=1,min_wall=4)\n{PLATE}{machining}"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        assert_eq!(report.errors, 0, "{:?}", report.issues);
        let found = (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>();
        (found, report.bom.limits_accepted)
    };
    let accept = |kind: &str, value: f64| {
        format!("accept_limit(p,'seat',kind='{kind}',value={value},reason='borrowed')\n")
    };
    let seat = |width: u32| {
        format!(
            "pocket(p,'z+',rect=(50,30,110,{}),depth=12,id='seat')\n",
            30 + width
        )
    };
    for (cutters, width, kind, value, tool, left) in [
        (
            "(8,10)",
            40,
            "tool_too_short",
            12.0,
            "a d8 cutter that reaches 12 mm",
            4.0,
        ),
        // The one nearest to the floor, not the narrowest.
        (
            "(8,10),(4,6)",
            40,
            "tool_too_short",
            12.0,
            "a d8 cutter that reaches 12 mm",
            4.0,
        ),
        (
            "(8,20)",
            6,
            "cutter_too_wide",
            6.0,
            "a d6 cutter that reaches 12 mm",
            3.0,
        ),
    ] {
        let (first, corners) = (accept(kind, value), accept("inner_corner_too_tight", left));
        // One warning until the first miss is accepted.
        let (found, _) = check(cutters, &seat(width));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, kind);

        let (found, accepted) = check(cutters, &format!("{}{first}", seat(width)));
        assert_eq!(found.len(), 1, "{found:?}");
        says(
            &found[0],
            "inner_corner_too_tight",
            &["4 inner corners", tool, &format!("leaves {left} mm")],
        );
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].assumes.as_deref(), Some(tool));

        let (found, accepted) = check(cutters, &format!("{}{first}{corners}", seat(width)));
        assert_eq!((found, accepted.len()), (vec![], 2));
        // The corners' acceptance is not called unused while the first is open.
        let (found, _) = check(cutters, &format!("{}{corners}", seat(width)));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, kind);
    }
    let bore = "hole(p,'z+',at=(50,50),diameter=7,depth=8,id='seat')\n";
    let (found, accepted) = check("(8,20)", &format!("{bore}{}", accept("drill_missing", 7.0)));
    assert_eq!(found, []);
    let drill = accepted[0].assumes.as_deref();
    assert_eq!(drill, Some("a d7 drill that reaches 8 mm"));
}

/// The wall past a hole's end to a pocket aside of it was left to the check of
/// the material straight behind the hole, which does not see it.
#[test]
fn a_thin_wall_aside_of_a_holes_end_is_told() {
    let check = |left: f64, accept: &str| {
        let source = format!(
            "workshop(drills=[(5,40)],cutters=[(2,20)],corner_radius=1,min_wall=4)\n{PLATE}\
             hole(p,'z+',at=(50,50),diameter=5,depth=15,id='bore')\n\
             pocket(p,'z-',rect=({left},40,80,60),depth=2,id='seat')\n{accept}"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>()
    };
    let accept = |value: f64| {
        format!("accept_limit(p,'bore',kind='hole_wall_too_thin',value={value},reason='x')\n")
    };
    // 1 mm aside and 1 mm below the hole's end.
    for (accept, count) in [(String::new(), 2), (accept(3.0), 1)] {
        let found = check(53.5, &accept);
        assert_eq!(found.len(), count, "{found:?}");
        let aside = (found.iter()).find(|issue| issue.kind == "wall_too_thin");
        says(
            aside.unwrap(),
            "wall_too_thin",
            &["bore", "seat", "1.414 mm"],
        );
    }
    // Straight behind the hole it is one wall, and one warning.
    let found = check(40.0, "");
    assert_eq!(found.len(), 1, "{found:?}");
    says(&found[0], "hole_wall_too_thin", &["leaving 1 mm"]);
    assert_eq!(check(40.0, &accept(1.0)), []);
}

/// One recess both straight behind a hole's end and nearer to it aside: the
/// wall straight behind stood for the thinner one (review run 1732).
#[test]
fn a_recess_behind_a_hole_and_nearer_aside_is_told_twice() {
    let check = |face: f64, accept: &str| {
        let source = format!(
            "workshop(drills=[(5,40)],cutters=[(8,20)],corner_radius=4,min_wall=4)\n\
             p=box('plate',(200,100,18),grounded=True)\n\
             hole(p,'x-',at=(50,9),diameter=5,depth=30,id='bore')\n\
             cut(p,profile=[({face},30),(60,30),(60,70),(31,70),(31,53.5),({face},53.5)],through=True,name='win')\n{accept}"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>()
    };
    let straight = "accept_limit(p,'bore',kind='hole_wall_too_thin',value=3,reason='x')\n";
    // The leg's corner is 1 mm past the hole's end and 1 mm aside of its rim.
    for (face, accept, count) in [(40.0, "", 1), (33.0, "", 2), (33.0, straight, 1)] {
        let found = check(face, accept);
        assert_eq!(found.len(), count, "{face} {accept}: {found:?}");
        let aside = (found.iter()).find(|issue| issue.kind == "wall_too_thin");
        says(
            aside.unwrap(),
            "wall_too_thin",
            &["bore", "win", "1.414 mm"],
        );
    }
    let both = format!(
        "{straight}accept_limit(p,['bore','win'],kind='wall_too_thin',value=1.414,reason='x')\n"
    );
    assert_eq!(check(33.0, &both), []);
}

/// A hole that crosses a slot and ends before a second recess, or before the
/// part's own outer side: the wall there was taken as told by the check of the
/// material behind the hole, which past the slot reads the outer side alone
/// (review run 1733).
#[test]
fn a_wall_past_a_slot_the_hole_crosses_is_told_once() {
    let slot = "cut(p,profile=[(10,40),(20,40),(20,60),(10,60)],through=True,name='slot')\n";
    let win = "cut(p,profile=[(32,40),(60,40),(60,60),(32,60)],through=True,name='win')\n";
    let across = "hole(p,'x-',at=(50,9),diameter=5,depth=30,id='bore')\n";
    // From above, across a pocket in the plate's end, to one in its back.
    let down = "hole(p,'z+',at=(10,50),diameter=5,depth=14,id='bore')\n\
                pocket(p,'x-',rect=(40,6,60,14),depth=16,id='slot')\n\
                pocket(p,'z-',rect=(4,40,30,60),depth=2,id='win')\n";
    let check = |length: f64, machining: &str| {
        let source = format!(
            "workshop(drills=[(5,40)],cutters=[(8,20)],corner_radius=4,min_wall=4)\n\
             p=box('plate',({length},100,18),grounded=True)\n{machining}"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        let missed = report.bom.limits_missed.clone();
        let found = (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>();
        (found, missed)
    };
    let behind = "hole_wall_too_thin";
    let between = "wall_too_thin";
    let left = ["bore", "leaving 2 mm"];
    for (length, machining, kind, texts) in [
        (200.0, format!("{across}{win}"), behind, left),
        (32.0, format!("{across}{slot}"), behind, left),
        (
            200.0,
            format!("{across}{slot}{win}"),
            between,
            ["win", "2 mm"],
        ),
        (200.0, down.to_owned(), between, ["win", "2 mm"]),
    ] {
        let (found, missed) = check(length, &machining);
        assert_eq!(found.len(), 1, "{length} {machining}: {found:?}");
        says(&found[0], kind, &texts);
        assert_eq!(missed[kind], ["plate"]);
    }
}

/// A hole that runs into one leg of a cut can still leave a thin wall to
/// another leg of it, past its end or beside it: the contact ended the
/// measuring of the whole cut (review run 1735). So it did to a leg that leans
/// away behind a rounded corner (review run 1736), and that then bends to run
/// flatter (review run 1737), or that follows a slanted side the hole runs
/// into at a sharp corner (review run 1741).
#[test]
fn a_wall_to_another_leg_of_a_cut_the_hole_meets_is_told() {
    let check = |hole: &str, profile: &str| {
        let source = format!(
            "workshop(drills=[(5,40)],cutters=[(8,20)],corner_radius=4,min_wall=4)\n\
             p=box('plate',(200,100,18),grounded=True)\n\
             hole(p,{hole},diameter=5,id='bore')\n\
             cut(p,profile={profile},through=True,name='win')\n"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        let missed = report.bom.limits_missed.clone();
        let found = (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>();
        (found, missed)
    };
    let across = "'x-',at=(50,9),depth=30";
    let down = "'z+',at=(22,50),depth=18,through=True";
    for (hole, profile, wall) in [
        // Past the hole's end.
        (
            across,
            "[(10,40),(20,40),(20,70),(32,70),(32,40),(60,40),(60,80),(10,80)]",
            "2 mm",
        ),
        // Beside the hole, past the leg it crosses.
        (
            across,
            "[(10,40),(20,40),(20,54.5),(60,54.5),(60,70),(10,70)]",
            "2 mm",
        ),
        // The same with the corner between them rounded.
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(60,54.5),(60,70),(10,70)],1.5)",
            "2 mm",
        ),
        // The leg leans away from the hole: behind a sharp corner, a rounded
        // one, one so round that the hole meets it, and on the other side.
        (
            across,
            "[(10,40),(20,40),(20,54.5),(60,60),(60,70),(10,70)]",
            "2 mm",
        ),
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(60,60),(60,70),(10,70)],1.5)",
            "2.178 mm",
        ),
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(60,60),(60,70),(10,70)],5)",
            "2.594 mm",
        ),
        (
            across,
            "round_corners([(10,60),(20,60),(20,45.5),(60,40),(60,30),(10,30)],1.5)",
            "2.178 mm",
        ),
        (
            down,
            "round_corners([(10,30),(21,30),(21,54.5),(60,60),(60,70),(10,70)],1.5)",
            "2.191 mm",
        ),
        // The leaning leg then bends to run along the hole, further off than
        // the limit: sharp, rounded, on the other side, a short leg.
        (
            across,
            "[(10,40),(20,40),(20,54.5),(28,57),(60,57),(60,70),(10,70)]",
            "2 mm",
        ),
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(28,57),(60,57),(60,70),(10,70)],1.5)",
            "2.329 mm",
        ),
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(28,57),(60,57),(60,70),(10,70)],5)",
            "3.096 mm",
        ),
        (
            across,
            "round_corners([(10,60),(20,60),(20,45.5),(28,43),(60,43),(60,30),(10,30)],1.5)",
            "2.329 mm",
        ),
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(23,55.4),(60,57),(60,70),(10,70)],1.5)",
            "2.321 mm",
        ),
        // The leg behind the rounded corner is an arc itself.
        (
            across,
            "[['a',(10,40),(20,40)],['b',(20,40),(20,53)],\
              ['r',(20,53),(21.1,54.45),{'through':(20.35,53.95)}],\
              ['c',(21.1,54.45),(40,57),{'through':(30.4,56.4)}],['d',(40,57),(60,57)],\
              ['e',(60,57),(60,70)],['f',(60,70),(10,70)],['g',(10,70),(10,40)]]",
            "1.95 mm",
        ),
        // The hole runs into a slanted side, which turns less sharply onto the
        // leg: on both sides, rounded, onto an arc, past the hole's end, and
        // beside a hole along the cut.
        (
            across,
            "[(10,40),(12,40),(20,54.5),(28,57),(60,57),(60,70),(10,70)]",
            "2 mm",
        ),
        (
            across,
            "[(10,60),(12,60),(20,45.5),(28,43),(60,43),(60,30),(10,30)]",
            "2 mm",
        ),
        (
            across,
            "round_corners([(10,40),(12,40),(20,54.5),(28,57),(60,57),(60,70),(10,70)],0.5)",
            "2.06 mm",
        ),
        (
            across,
            "[['a',(10,40),(12,40)],['b',(12,40),(20,54.5)],['c',(20,54.5),(40,58),{'through':(29.8,57.05)}],\
              ['d',(40,58),(60,58)],['e',(60,58),(60,70)],['f',(60,70),(10,70)],['g',(10,70),(10,40)]]",
            "2 mm",
        ),
        (
            across,
            "[(24,30),(24,42),(32,51.4),(34.5,59.3),(34.5,70),(60,70),(60,30)]",
            "2 mm",
        ),
        (
            down,
            "[(10,40),(14,40),(22,54.5),(30,57),(60,57),(60,70),(10,70)]",
            "2 mm",
        ),
        // Beside a hole along the cut, on the edge of its first leg.
        (
            down,
            "[(10,40),(20,40),(20,70),(26.5,70),(26.5,40),(60,40),(60,80),(10,80)]",
            "2 mm",
        ),
    ] {
        let (found, missed) = check(hole, profile);
        assert!(
            (found.iter()).any(|issue| issue.kind == "wall_too_thin"
                && issue.message.contains("bore")
                && issue.message.contains(&format!(" {wall}"))),
            "{profile}: {found:?}"
        );
        assert_eq!(missed["wall_too_thin"], ["plate"]);
    }
    // The hole and the cut are one shape where they meet, and no wall.
    for (hole, profile) in [
        // It ends inside the cut, whole or by a part of its width.
        (across, "[(20,30),(60,30),(60,70),(20,70)]"),
        (across, "[(20,51),(31,51),(31,70),(20,70)]"),
        // It crosses a slot that ends just aside of it, square or slanted.
        (across, "[(10,40),(20,40),(20,53),(10,53)]"),
        (across, "[(8,30),(18,30),(24,70),(14,70)]"),
        (down, "[(10,40),(21,40),(21,53),(10,53)]"),
        // The same slot with its corners rounded.
        (
            across,
            "round_corners([(10,40),(20,40),(20,54),(10,54)],4.9)",
        ),
        // Past the corner the cut only opens out.
        (
            across,
            "round_corners([(10,40),(20,40),(20,54.5),(40,94),(10,94)],1.5)",
        ),
        // Past the corner it opens out faster than on the side the hole meets.
        (
            across,
            "[(10,40),(10,50.5),(20,54.5),(40,66),(40,70),(10,70)]",
        ),
        // It runs through the side of a round opening.
        (
            across,
            "[['a',(12,60),(29,60),{'through':(20.5,51.5)}],['b',(29,60),(12,60),{'through':(20.5,68.5)}]]",
        ),
        (
            down,
            "[['a',(23,50),(40,50),{'through':(31.5,41.5)}],['b',(40,50),(23,50),{'through':(31.5,58.5)}]]",
        ),
    ] {
        let (found, _) = check(hole, profile);
        assert!(
            !(found.iter()).any(|issue| issue.kind == "wall_too_thin"),
            "{profile}: {found:?}"
        );
    }
}

/// The walls beside one operation, by the face each stands to. One that runs on
/// along a side drawn in pieces is one wall, round a corner it is another.
#[test]
fn the_walls_beside_one_operation_are_told_by_face() {
    let walls = |machining: &str| {
        let source = format!("workshop(min_wall=4)\n{machining}");
        let mut told: Vec<String> = (report(&source).0.iter())
            .map(|issue| {
                let (wall, face) = issue
                    .message
                    .split_once(" mm of material is left ")
                    .unwrap();
                let wall = wall.split_once(": ").unwrap().1;
                format!("{wall} {}", face.split_once(';').unwrap().0)
            })
            .collect();
        told.sort();
        told
    };
    let bore =
        |face: &str, at: &str| format!("hole(p,'{face}',at=({at}),diameter=8,depth=10,id='h')\n");
    let rounded = "p=extrude('plate',profile=round_corners([(0,0),(200,0),(200,100),(0,100)],6),distance=18)\n";
    let split =
        "p=extrude('plate',profile=[(0,0),(60,0),(120,0),(200,0),(200,100),(0,100)],distance=18)\n";
    let ell = "p=extrude('plate',profile=[(0,0),(200,0),(200,40),(60,40),(60,100),(0,100)],distance=18)\n";
    let thin = "p=box('plate',(200,100,14))\n";
    for turned in ["", "mirror(p,axis='x')\n"] {
        for (machining, expected) in [
            // At a sharp corner, and through the thickness.
            (
                format!("{PLATE}{}", bore("z+", "6,7")),
                vec!["2 beside it to face x-", "3 beside it to face y-"],
            ),
            (
                format!("{thin}{}", bore("x-", "50,7")),
                vec!["3 beside it to face z+", "3 beside it to face z-"],
            ),
            (
                format!("{PLATE}pocket(p,'z+',rect=(1,30,60,70),depth=16,id='s')\n"),
                vec!["1 beside it to face x-", "2 under it to face z-"],
            ),
            // At a rounded one: as at a sharp one, the round is a part of either.
            (
                format!("{rounded}{}", bore("end", "6,6")),
                vec![
                    "2 beside it to face segment1",
                    "2 beside it to face segment4",
                ],
            ),
            (
                format!("{rounded}{}", bore("end", "5.5,7")),
                vec![
                    "1.5 beside it to face segment4",
                    "3.021 beside it to face segment1",
                ],
            ),
            // As thick along both sides as round the corner: accepting one of
            // them is not accepting the other.
            (
                format!(
                    "{rounded}cut(p,profile=round_corners([(2,2),(60,2),(60,60),(2,60)],4),depth=9,name='s')\n"
                ),
                vec![
                    "2 beside it to face segment1",
                    "2 beside it to face segment4",
                ],
            ),
            // One wall along a side in three pieces, and one to an inner corner.
            (
                format!("{split}pocket(p,'end',rect=(20,2,180,50),depth=9,id='s')\n"),
                vec!["2 beside it to face segment1"],
            ),
            (
                format!("{ell}{}", bore("end", "56,36")),
                vec!["1.657 beside it to face segment4"],
            ),
        ] {
            assert_eq!(
                walls(&format!("{machining}{turned}")),
                expected,
                "{machining}"
            );
        }
    }
    // Between two sides of one cut there is no face: the sides are named.
    let fin = format!(
        "{PLATE}cut(p,profile=[(20,20),(60,20),(60,80),(50,80),(50,30),(48,30),(48,80),(20,80)],\
         depth=9,name='u')\n"
    );
    assert_eq!(
        walls(&fin),
        ["2 beside it, between its sides segment4 and segment6"]
    );
    let accept = "accept_limit(p,'u',kind='wall_too_thin',side='beside',face='segment4 and segment6',value=2,reason='x')\n";
    assert_eq!(walls(&format!("{fin}{accept}")), Vec::<String>::new());
}

/// Review run 1805: one wall between two sides of a profile is one warning,
/// however many sides it runs straight along, and two walls are two.
#[test]
fn the_walls_between_the_sides_of_one_profile_are_told_by_the_sides() {
    let walls = |source: &str| -> Vec<String> {
        let source = format!("workshop(min_wall=4)\n{source}");
        let mut told: Vec<String> = (report(&source).0.iter())
            .map(|issue| {
                let (wall, sides) = issue
                    .message
                    .split_once(" mm of material is left beside it, between its sides ")
                    .unwrap_or_else(|| panic!("{issue:?}"));
                let wall = wall.split_once(": ").unwrap().1;
                format!("{wall}: {}", sides.split_once(';').unwrap().0)
            })
            .collect();
        told.sort();
        told
    };
    let drawn = |profile: &str| format!("p=extrude('plate',profile={profile},distance=18)\n");
    let bent = "[['a',(0,0),(60,0)],['b',(60,0),(72,12),{'center':(60,12)}],['c',(72,12),(72,60)],\
                ['d',(72,60),(70,60)],['e',(70,60),(70,12)],\
                ['f',(70,12),(60,2),{'center':(60,12),'clockwise':True}],['g',(60,2),(0,2)],['h',(0,2),(0,0)]]";
    let channel = |left: u32, under: u32| {
        drawn(&format!(
            "[(0,0),(60,0),(60,60),(40,60),(40,{under}),({left},{under}),({left},60),(0,60)]"
        ))
    };
    let rounded = "p=extrude('plate',profile=[['a',(10,0),(60,0)],['b',(60,0),(60,60)],['c',(60,60),(40,60)],\
                   ['d',(40,60),(40,7)],['e',(40,7),(7,7)],['f',(7,7),(7,60)],['g',(7,60),(0,60)],\
                   ['h',(0,60),(0,10)],['i',(0,10),(10,0)]],distance=18)\n\
                   fillet(p,edges=[['e','f']],radius=2,name='inner')\n";
    let fin = "p=box('plate',(200,100,18))\ncut(p,profile=[(20,20),(60,20),(60,80),(50,80),(50,30),\
               (47,30),(47,80),(20,80)],depth=9,name='u')\n";
    for turned in ["", "mirror(p,axis='x')\n", "mirror(p,axis='z')\n"] {
        for (shape, expected) in [
            // Bent by a right angle it is two, the bend a part of either.
            (drawn(bent), vec!["2: a and g", "2: c and e"]),
            // One wall: along sides in pieces, tapered over a slight bend.
            (
                drawn(
                    "[(0,0),(60,0),(60,60),(12,60),(12,20),(2,20),(2,35),(2,60),(0,60),(0,40),(0,30)]",
                ),
                vec!["2: segment6 and segment10"],
            ),
            (
                drawn("[(0,0),(60,0),(60,60),(12,60),(12,20),(3,20),(2.5,40),(2,60),(0,60)]"),
                vec!["2: segment7 and segment9"],
            ),
            // Nearest at the point of a notch.
            (
                drawn("[(0,0),(60,0),(60,60),(40,60),(30,2),(20,60),(0,60)]"),
                vec!["2: segment1 and segment4"],
            ),
            // Round a corner another wall, also when as thick.
            (
                channel(2, 3),
                vec!["2: segment6 and segment8", "3: segment1 and segment5"],
            ),
            (
                channel(3, 3),
                vec!["3: segment1 and segment5", "3: segment6 and segment8"],
            ),
            // Thin at both ends of a side that stands off in between.
            (
                drawn("[(0,0),(60,0),(60,60),(13,60),(13,20),(2,20),(12,60),(3,100),(0,100)]"),
                vec!["2: segment6 and segment9", "3: segment7 and segment9"],
            ),
            // At a corner a fillet rounds: the side it makes has no name.
            (rounded.to_owned(), vec!["3.658: corner after e and i"]),
            (fin.to_owned(), vec!["3: segment4 and segment6"]),
            // Where other machining takes the fin away there is none.
            (
                format!("{fin}cut(p,profile=[(46,25),(51,25),(51,85),(46,85)],depth=9,name='w')\n"),
                vec![],
            ),
        ] {
            assert_eq!(
                walls(&format!("{shape}{turned}")),
                expected,
                "{shape}{turned}"
            );
        }
    }
}

/// Review run 1807: the walls between two operations, by the sides of each they
/// stand between, also when they are as thick as each other (1808).
#[test]
fn the_walls_between_two_operations_are_told_by_their_sides() {
    let walls = |machining: &str| {
        let source = format!("workshop(min_wall=4)\n{machining}");
        let mut told: Vec<String> = (report(&source).0.iter())
            .map(|issue| {
                let (wall, sides) = issue
                    .message
                    .split_once(" mm of material is left between them, at ")
                    .unwrap_or_else(|| panic!("{issue:?}"));
                let wall = wall.split_once(": ").unwrap().1;
                format!("{wall}: {}", sides.split_once(';').unwrap().0)
            })
            .collect();
        told.sort();
        told
    };
    let pocket = |id: &str, face: &str, rect: &str, depth: f64| {
        format!("pocket(p,'{face}',rect=({rect}),depth={depth},id='{id}')\n")
    };
    let cut =
        |name: &str, profile: &str| format!("cut(p,profile={profile},depth=9,name='{name}')\n");
    let legs = "[(20,20),(100,20),(100,80),(80,80),(80,40),(40,40),(40,80),(20,80)]";
    let u = cut("u", legs);
    let ring =
        "[['a',(60,30),(60,70),{'through':(80,50)}],['b',(60,70),(60,30),{'through':(40,50)}]]";
    let bevel = |edges: &str| format!("chamfer(p,edges=[{edges}],distance=3,name='ends')\n");
    for turned in ["", "mirror(p,axis='x')\n", "mirror(p,axis='z')\n"] {
        for (machining, expected) in [
            // Beside both legs and the base, three walls also when as thick.
            (
                u.clone() + &pocket("b", "z+", "42,43,77.5,80", 9.0),
                vec![
                    "2.5: b.u_max and u.segment4",
                    "2: b.u_min and u.segment6",
                    "3: b.v_min and u.segment5",
                ],
            ),
            (
                u.clone() + &pocket("b", "z+", "42,42,78,80", 9.0),
                vec![
                    "2: b.u_max and u.segment4",
                    "2: b.u_min and u.segment6",
                    "2: b.v_min and u.segment5",
                ],
            ),
            // From the back: over one leg, and aside of the other; aside of both.
            (
                u.clone() + &pocket("b", "z-", "30,50,79,80", 7.0),
                vec!["2.236: b.u_max and u.segment4", "2: b.floor and u.start"],
            ),
            (
                u.clone() + &pocket("b", "z-", "41,50,78,80", 7.0),
                vec![
                    "2.236: b.u_min and u.segment6",
                    "2.828: b.u_max and u.segment4",
                ],
            ),
            // A slanted groove over a straight one is over it alone.
            (
                pocket("a", "z-", "-1,30,201,40", 7.0)
                    + &cut("b", "[(60,28),(75,28),(80,42),(65,42)]"),
                vec!["2: a.floor and b.start"],
            ),
            // A hole between the legs, and one near the corner of them.
            (
                u.clone() + "hole(p,'z+',at=(60,60),diameter=35,depth=9,id='h')\n",
                vec!["2.5: u.segment4", "2.5: u.segment5", "2.5: u.segment6"],
            ),
            (
                u.clone() + "hole(p,'z+',at=(47,48),diameter=10,depth=9,id='h')\n",
                vec!["2: u.segment6", "3: u.segment5"],
            ),
            // Drilled from the edge under both legs, it is one wall to the floor.
            (
                u.clone() + "hole(p,'x-',at=(60,5.5),diameter=3,depth=100,id='h')\n",
                vec!["2: u.start"],
            ),
            // Beside a round cut, wherever its two halves join.
            (
                cut("r", ring) + &pocket("b", "z+", "82,45,120,55", 9.0),
                vec!["2: b.u_min and r.a"],
            ),
            (
                cut("r", ring) + &pocket("b", "z+", "55,72,65,90", 9.0),
                vec!["2: b.v_min and r.a"],
            ),
            // Two edges of one finish, and the same edge at two ends of a pocket.
            (
                bevel("['z+','x-'],['z+','x+']") + &pocket("b", "z+", "5,30,194,70", 9.0),
                vec!["2: b.u_min and ends.z+/x-", "3: b.u_max and ends.z+/x+"],
            ),
            (
                bevel("['z+','x-'],['z+','y-']")
                    + "hole(p,'z+',at=(9,10),diameter=8,depth=9,id='h')\n",
                vec!["2: ends.z+/x-", "3: ends.z+/y-"],
            ),
        ] {
            assert_eq!(
                walls(&format!("{PLATE}{machining}{turned}")),
                expected,
                "{machining}{turned}"
            );
        }
    }
    // A finish that runs on round a whole outline is told by its sides too.
    let rounded = "p=extrude('plate',profile=round_corners([(0,0),(200,0),(200,100),(0,100)],20),distance=18)\n\
                   chamfer(p,edges=[['end','segment1']],distance=3,name='ease')\n";
    assert_eq!(
        walls(&format!(
            "{rounded}{}",
            pocket("b", "end", "5,45,194,55", 9.0)
        )),
        [
            "2: b.u_min and ease.end/segment4",
            "3: b.u_max and ease.end/segment2",
        ]
    );
}

/// An acceptance for one face is of no other, and says so once it is not needed.
#[test]
fn an_accepted_wall_to_a_face_that_keeps_the_limit_is_unused() {
    let source = format!(
        "workshop(min_wall=4)\n{PLATE}hole(p,'z+',at=(6,50),diameter=8,depth=10,id='h')\n\
         accept_limit(p,'h',kind='wall_too_thin',side='beside',face='x+',value=2,reason='x')\n"
    );
    let issues = run("workshop.star", &source, &BTreeMap::new())
        .unwrap()
        .1
        .issues;
    let of = |kind: &str| issues.iter().find(|issue| issue.kind == kind).unwrap();
    says(
        of("wall_too_thin"),
        "wall_too_thin",
        &["2 mm", "to face x-"],
    );
    says(
        of("accepted_limit_unused"),
        "accepted_limit_unused",
        &["no wall_too_thin beside it to x+"],
    );
}

/// An instance is its component's part once more, and cannot be edited apart.
#[test]
fn an_accepted_limit_holds_in_every_instance_and_no_copy() {
    let source = format!(
        "workshop(cutters=[(8,20)],corner_radius=4,min_wall=4)\n{PLATE}pocket(p,'z+',rect=(50,30,110,70),depth=16,id='seat')\n\
         accept_limit(p,'seat',kind='wall_too_thin',side='under',value=2,reason='window')\n\
         component('unit',[p])\ninstance('second','unit',at=(0,500,0))\ncopy(p,'spare')\n"
    );
    let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
    assert_eq!(report.bom.limits_missed["wall_too_thin"], ["spare"]);
    let [accepted] = report.bom.limits_accepted.as_slice() else {
        panic!("{:?}", report.bom.limits_accepted);
    };
    assert_eq!(accepted.accepted.part, "plate");
    assert!(accepted.also_in.iter().eq(["second/plate"]));
}

#[test]
fn an_accepted_limit_names_what_it_accepts() {
    let refused = |accept: &str| {
        let source = format!("{SHOP}{PLATE}{accept}");
        let error = run("workshop.star", &source, &BTreeMap::new()).unwrap_err();
        error.to_string()
    };
    for (accept, word) in [
        (
            "accept_limit(p,'a',kind='collision',value=1,reason='x')",
            "kind must be one of",
        ),
        (
            "accept_limit(p,'a',kind='wall_too_thin',value=1,reason='x')",
            "side=",
        ),
        (
            "accept_limit(p,['a','b'],kind='opposing_holes_wall_too_thin',face='x+',value=1,reason='x')",
            "face=",
        ),
        (
            "accept_limit(p,['a','b'],kind='drill_missing',value=1,reason='x')",
            "one operation",
        ),
        (
            "accept_limit(p,'a',kind='drill_missing',value=0,reason='x')",
            "positive",
        ),
        (
            "accept_limit(p,'a',kind='drill_missing',value=7,reason=' ')",
            "reason=",
        ),
        (
            "accept_limit('q','a',kind='drill_missing',value=7,reason='x')",
            "unknown part",
        ),
    ] {
        let message = refused(accept);
        assert!(message.contains(word), "{accept}: {message}");
    }
}

/// So were the walls past a hole's end to the part's own outline, to a hole
/// that starts from a step there, and square to a slanted face.
#[test]
fn a_wall_past_a_holes_end_is_told_whatever_it_stands_to() {
    let check = |profile: &str, more: &str| {
        let source = format!(
            "workshop(drills=[(5,60)],cutters=[(8,20)],corner_radius=4,min_wall=4)\n\
             p=extrude('plate',profile={profile},distance=18,grounded=True)\n\
             hole(p,'segment6',at=(50,9),diameter=5,depth=30,id='bore')\n{more}"
        );
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        assert_eq!(report.errors, 0, "{:?}", report.issues);
        (report.issues.into_iter())
            .filter(|issue| issue.severity == Severity::Warning && issue.kind != "floating_part")
            .collect::<Vec<_>>()
    };
    let notched = "[(0,0),(200,0),(200,53.5),(31,53.5),(31,100),(0,100)]";
    let found = check(notched, "");
    assert_eq!(found.len(), 1, "{found:?}");
    says(&found[0], "wall_too_thin", &["bore", "1.414 mm", "beside"]);
    let accept =
        "accept_limit(p,'bore',kind='wall_too_thin',side='beside',value=1.414,reason='x')\n";
    assert_eq!(check(notched, accept), []);

    // The step is 1 mm past the hole's end, the hole in it 2 mm aside.
    let stepped = "[(0,0),(200,0),(200,100),(31,100),(31,54.5),(0,54.5)]";
    let next = "hole(p,'segment4',at=(2.5,9),diameter=5,depth=50,id='next')\n";
    let accept = "accept_limit(p,'bore',kind='wall_too_thin',side='beside',value=2,reason='x')\n";
    let found = check(stepped, &format!("{next}{accept}"));
    assert_eq!(found.len(), 1, "{found:?}");
    says(
        &found[0],
        "wall_too_thin",
        &["bore and next", "2.236 mm", "between"],
    );

    // 4.5 mm straight behind the rim, 3.182 mm square to the face.
    let slanted = "[(0,0),(87,0),(27,60),(27,100),(10,100),(0,100)]";
    let found = check(slanted, "");
    assert_eq!(found.len(), 1, "{found:?}");
    says(&found[0], "wall_too_thin", &["bore", "3.182 mm", "beside"]);
}

/// Review run 1796: a slot drawn in the outline of `extrude()` passed, though the
/// same one made with `cut()` was too narrow for every cutter.
#[test]
fn an_outline_that_turns_inwards_is_judged_as_the_same_cut_is() {
    let shop = |rest: &str| format!("workshop(drills=[(5,40)],cutters=[(8,40)]{rest})\n");
    let meant = shop(",corner_radius=4,min_wall=4");
    let drawn = |profile: &str, length: u32| {
        format!("p=extrude('plate',profile={profile},distance={length})\n")
    };
    let slot = "[(0,0),(200,0),(200,100),(103,100),(103,60),(97,60),(97,100),(0,100)]";
    let turned = "[(0,100),(97,100),(97,60),(103,60),(103,100),(200,100),(200,0),(0,0)]";
    let too_wide = ["own outline", "6 mm wide at its narrowest", "(d8)"];
    for source in [
        drawn(slot, 18),
        drawn(turned, 18),
        format!("{}mirror(p,axis='z')\n", drawn(slot, 18)),
    ] {
        let issue = only(&format!("{meant}{source}"));
        says(&issue, "cutter_too_wide", &too_wide);
        let (low, high) = issue.where_mm.unwrap();
        assert_eq!([low[0], high[0], low[2], high[2]], [97., 103., 0., 18.]);
        assert!(low[1] >= 60. && high[1] <= 100., "{low:?} {high:?}");
        assert!(
            issue
                .hint
                .contains("accept_limit(\"plate\", \"own outline\"")
        );
    }
    let accepted = "accept_limit(p,'own outline',kind='cutter_too_wide',value=6,reason='sawn')\n";
    let cut_away = "cut(p,profile=[(90,55),(110,55),(110,101),(90,101)],through=True,name='w')\n";
    for rest in [accepted, cut_away] {
        let source = format!("{meant}{}{rest}", drawn(slot, 18));
        assert_eq!(report(&source), (vec![], vec![]), "{rest}");
    }

    // An inner corner, sharp or of a curve, at its own place, as in a cut.
    let ell = "[(0,0),(200,0),(200,40),(60,40),(60,100),(0,100)]";
    let sharp = only(&format!("{}{}", shop(",min_wall=4"), drawn(ell, 18)));
    let words = ["own outline", "1 inner corner of radius 0", "leaves 4 mm"];
    says(&sharp, "inner_corner_too_tight", &words);
    assert_eq!(sharp.where_mm, Some(([60., 40., 0.], [60., 40., 18.])));
    let free = "['f',(120,100),(80,100),{'controls':((104,20),(96,20))}]";
    let dent = format!(
        "[['a',(0,0),(200,0)],['b',(200,0),(200,100)],['c',(200,100),(120,100)],{free},\
         ['d',(80,100),(0,100)],['e',(0,100),(0,0)]]"
    );
    let cut = format!(
        "p=box('plate',(200,100,18))\ncut(p,profile=[{free},['g',(80,100),(120,100)]],through=True,name='dent')\n"
    );
    let wide = "workshop(cutters=[(16,40)],corner_radius=1,min_wall=4)\n";
    for source in [drawn(&dent, 18), cut] {
        let issue = only(&format!("{wide}{source}"));
        says(&issue, "inner_corner_too_tight", &["leaves 8 mm"]);
        assert!(!issue.message.contains("radius 0 mm"), "{issue:?}");
    }

    // The wall between two sides of the outline.
    let fin = "[(0,0),(200,0),(200,100),(12,100),(12,20),(2,20),(2,100),(0,100)]";
    let thin = only(&format!("{meant}{}", drawn(fin, 18)));
    says(&thin, "wall_too_thin", &["own outline", "2 mm of material"]);
    let bevel = "chamfer(p,edges=[['end','segment1']],distance=2,name='bevel')\n";
    let near = "[(0,0),(200,0),(200,100),(16,100),(16,20),(6,20),(6,100),(0,100)]";
    for (profile, open) in [(near, vec!["bevel in plate"]), (ell, vec![])] {
        let source = format!("{meant}{}{bevel}", drawn(profile, 18));
        let bom = run("fin.star", &source, &BTreeMap::new()).unwrap().1.bom;
        assert_eq!(bom.finishes_unverified, open, "{profile}");
    }

    // An outline that only bulges out has nothing to check.
    for profile in [
        "[(0,0),(200,0),(150,100),(0,100)]",
        "round_corners([(0,0),(200,0),(200,100),(0,100)],20)",
    ] {
        let source = format!("{}{}", shop(""), drawn(profile, 900));
        assert_eq!(report(&source), (vec![], vec![]), "{profile}");
    }
}

/// Review run 1798: an inner corner rounded with `fillet()` was told as sharp,
/// and the walls beside it as if the fillet left nothing there.
#[test]
fn a_finished_inner_corner_is_judged_as_the_same_one_drawn() {
    let shop = "workshop(drills=[(5,40)],cutters=[(8,40)],min_wall=4)\n";
    let ell = "p=extrude('plate',profile=[['a',(0,0),(200,0)],['b',(200,0),(200,40)],['c',(200,40),(60,40)],\
               ['d',(60,40),(60,100)],['e',(60,100),(0,100)],['f',(0,100),(0,0)]],distance=18)\n";
    let corner = |finish: &str| format!("{shop}{ell}{finish},name='inner')\n");
    let clean = (vec![], vec![]);
    let round = corner("fillet(p,edges=[['c','d']],radius=4");
    for source in [round.clone(), format!("{round}mirror(p,axis='z')\n")] {
        assert_eq!(report(&source), clean, "{source}");
    }
    for (finish, words) in [
        // Too small a radius is told as it is; a bevel leaves two sharp corners.
        (
            "fillet(p,edges=[['d','c']],radius=2",
            "1 inner corner of radius 2 mm",
        ),
        (
            "chamfer(p,edges=[['c','d']],distance=4",
            "2 inner corners of radius 0 mm",
        ),
        // An outer corner is not the inner one.
        (
            "fillet(p,edges=[['d','e']],radius=4",
            "1 inner corner of radius 0 mm",
        ),
    ] {
        let issue = only(&corner(finish));
        says(&issue, "inner_corner_too_tight", &["own outline", words]);
    }

    let window = |name: &str, [x0, y0, x1, y1]: [u32; 4]| {
        format!(
            "cut(p,profile=[['a',({x0},{y0}),({x1},{y0})],['b',({x1},{y0}),({x1},{y1})],\
             ['c',({x1},{y1}),({x0},{y1})],['d',({x0},{y1}),({x0},{y0})]],through=True,name='{name}')\n"
        )
    };
    let rounded = |name: &str, corners: &[&str]| {
        let edges: Vec<String> = (corners.iter())
            .map(|pair| format!("['{name}.{}','{name}.{}']", &pair[..1], &pair[1..]))
            .collect();
        format!(
            "fillet(p,edges=[{}],radius=4,name='f{name}')\n",
            edges.join(",")
        )
    };
    let all = ["ab", "bc", "cd", "da"];
    let one = format!("{shop}{PLATE}{}", window("win", [50, 20, 110, 60]));
    assert_eq!(report(&format!("{one}{}", rounded("win", &all))), clean);
    says(
        &only(&format!("{one}{}", rounded("win", &all[..3]))),
        "inner_corner_too_tight",
        &["win", "1 inner corner of radius 0 mm"],
    );
    // 2.828 mm apart at sharp corners, more than 4 mm at the rounded ones.
    let two = format!(
        "{shop}{PLATE}{}{}",
        window("low", [30, 20, 80, 48]),
        window("high", [82, 50, 130, 80])
    );
    let thin = report(&two).0;
    assert!((thin.iter()).any(|issue| issue.kind == "wall_too_thin"));
    let both = format!("{two}{}{}", rounded("low", &all), rounded("high", &all));
    assert_eq!(report(&both), clean);

    // The fillet is behind a blind hole too: 4.6 mm are left, 1 mm at a sharp corner.
    let bore = "hole(p,'a',at=(66,9),diameter=5,depth=39,id='bore')\n";
    let kinds = |finish: &str| {
        let source = format!("{}{bore}", corner(finish));
        let found = run("bore.star", &source, &BTreeMap::new())
            .unwrap()
            .1
            .issues;
        (found.iter())
            .filter(|issue| issue.kind.starts_with("hole_"))
            .map(|issue| issue.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds("fillet(p,edges=[['c','d']],radius=20"),
        Vec::<&str>::new()
    );
    assert_eq!(
        kinds("fillet(p,edges=[['d','e']],radius=20"),
        ["hole_wall_too_thin"]
    );

    // Beside a curve, or of one piece of a side, the corner is not worked out:
    // neither right nor wrong, unless a sharp one is accepted.
    let open = (vec![], vec!["plate".to_owned()]);
    let bow = "cut(p,profile=[['bow',(110,30),(50,30),{'center':(80,30),'clockwise':False}],['flat',(50,30),(110,30)]],through=True,name='win')\n\
               fillet(p,edges=[['win.bow','win.flat']],radius=4)\n";
    assert_eq!(report(&format!("{shop}{PLATE}{bow}")), open);
    let accepted = shop.replace("min_wall", "corner_radius=4,min_wall");
    assert_eq!(report(&format!("{accepted}{PLATE}{bow}")), clean);
    let piece = round.replace("['c','d']", "['c#1','d']");
    assert_eq!(report(&piece), open);
}

/// A sharp notch narrower at its mouth than the cutter was silent once the
/// radius that cutter leaves in a corner was accepted.
#[test]
fn a_cutter_must_get_into_a_sharp_notch() {
    let shop = "workshop(cutters=[(8,40)],corner_radius=4,min_wall=4)\n";
    let cut = |notch: &str| {
        format!("p=box('plate',(200,100,18))\ncut(p,profile=[{notch}],through=True,name='win')\n")
    };
    let drawn = |notch: &str| {
        format!(
            "p=extrude('plate',profile=[(0,0),(200,0),(200,100),{notch},(0,100)],distance=18)\n"
        )
    };
    for notch in [
        "(102,100),(100,85),(98,100)",
        "(103.95,100),(100,70),(96.05,100)",
    ] {
        for source in [cut(notch), drawn(notch)] {
            says(
                &only(&format!("{shop}{source}")),
                "cutter_too_wide",
                &["(d8)"],
            );
        }
    }
    for notch in [
        "(104.1,100),(100,70),(95.9,100)",
        "(120,100),(100,40),(80,100)",
    ] {
        for source in [cut(notch), drawn(notch)] {
            assert_eq!(report(&format!("{shop}{source}")).0, [], "{source}");
        }
    }
}

/// What the outline check cannot tell is listed, not passed.
#[test]
fn an_outline_not_judged_leaves_its_part_unverified() {
    let shop = "workshop(drills=[(5,40)],cutters=[(8,40)],corner_radius=4,min_wall=4)\n";
    let ell = |length: u32| {
        format!(
            "p=extrude('plate',profile=[(0,0),(40,0),(40,9),(20,9),(20,18),(0,18)],distance={length})\n"
        )
    };
    let open = vec!["plate".to_owned()];
    // A rebate along a bar may be milled from the side.
    assert_eq!(
        report(&format!("{shop}{}", ell(900))),
        (vec![], open.clone())
    );
    assert_eq!(report(&format!("{shop}{}", ell(40))), (vec![], vec![]));
    // No tools for it, and no limit for its walls.
    assert_eq!(report(&ell(40)), (vec![], open.clone()));
    let drills = "workshop(drills=[(5,40)],min_wall=4)\n";
    assert_eq!(
        report(&format!("{drills}{}", ell(40))),
        (vec![], open.clone())
    );
    let source = format!("{}{}", shop.replace(",min_wall=4", ""), ell(40));
    let bom = run("ell.star", &source, &BTreeMap::new()).unwrap().1.bom;
    assert_eq!(bom.walls_unverified, open);
    // A body that is no extrusion.
    let leg =
        "revolve('plate',profile=[(0,0),(20,0),(20,300),(0,300)],axis=((0,0),(0,300)),angle=360)\n";
    assert_eq!(report(&format!("{shop}{leg}")), (vec![], open));
}

/// Review run 1845: the window called a missed limit failed and walls without a
/// `min_wall` incomplete, while the command line exited 0 for both and its
/// summary did not name the walls nobody checked.
#[test]
fn the_command_line_tells_missed_and_unchecked_limits_from_a_pass() {
    let source = |shop: &str, depth: f64, more: &str| {
        format!("{shop}{PLATE}pocket(p,'z+',rect=(50,30,110,70),depth={depth},id='seat')\n{more}")
    };
    let open = "workshop(cutters=[(8,20)],corner_radius=4)\n";
    let shop = "workshop(cutters=[(8,20)],corner_radius=4,min_wall=4)\n";
    let steel = "workshop(cutters=[(8,20)],corner_radius=4,min_wall=4,materials='steel')\n";
    let meant =
        "accept_limit(p,'seat',kind='wall_too_thin',value=0.5,side='under',reason='window')\n";
    let named = |parts: &[&str]| serde_json::json!({"count": parts.len(), "parts": parts});
    for (name, source, code, verdict) in [
        ("open", source(open, 17.5, ""), 3, Some("not_verified")),
        ("missed", source(shop, 17.5, ""), 1, Some("fail")),
        ("kept", source(shop, 10.0, ""), 0, Some("pass")),
        ("meant", source(shop, 17.5, meant), 0, Some("pass")),
        (
            "other_material",
            source(steel, 10.0, ""),
            3,
            Some("not_verified"),
        ),
        ("no_workshop", source("", 10.0, ""), 0, None),
    ] {
        let file = std::env::temp_dir().join(format!(
            "ketchup-workshop-exit-{}-{name}.star",
            std::process::id()
        ));
        std::fs::write(&file, &source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ketchup-program"))
            .arg("check")
            .arg(&file)
            .arg("--summary")
            .output()
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(output.status.code(), Some(code), "{name}: {output:?}");
        let summary: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(summary["ok"], true, "{name}");
        let tools = &summary["workshop_tools"];
        assert_eq!(tools["verdict"].as_str(), verdict, "{name}: {summary:#}");
        match name {
            "open" => assert_eq!(tools["walls_without_min_wall"], named(&["plate"])),
            "missed" => assert_eq!(
                tools["limits_missed"],
                serde_json::json!({"wall_too_thin": 1})
            ),
            "other_material" => assert_eq!(tools["tools_not_verified"], named(&["plate"])),
            _ => {}
        }
        // The calculation gives the same code and does not blame the statics.
        let report = run("workshop.star", &source, &BTreeMap::new()).unwrap().1;
        let page = ketchup_program::calculation::document(
            "workshop.star",
            &report,
            ketchup_program::calculation::Language::from_code("sk").unwrap(),
        );
        assert!(page.contains(&format!("(návratový kód {code})")), "{name}");
        assert_eq!(page.contains("dielne"), code != 0, "{name}");
        assert!(
            !page.contains("niektorý prvok alebo spoj nevyhovuje"),
            "{name}"
        );
    }
}
