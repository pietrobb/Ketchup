//! Edits of a drawing by hand, in a headless window, change what was edited and nothing
//! beside it (review R1223og §8, step 7).
use super::underlay_edit_tests::{picked, platform_copy, platform_paste};
use super::underlay_grips_tests::drag;
use super::underlay_hatch_card::HatchChoice;
use super::underlay_hatch_card_tests::pick_hatch;
use super::underlay_snapping_tests::{imported_alone_with, imported_dxf_into, imported_with};
use super::underlay_transform_tests::{click, double_click, point, press, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::colors::ObjectColor;
use ketchup_model::underlay::dimension::{
    DimensionMark, DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::linetypes::{GivenLinetype, Linetype, plan_underlay_linetype};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::{Underlay, UnderlayLines};

fn line(layer: &str, [a, b, c, d]: [i32; 4]) -> String {
    format!("0\nLINE\n8\n{layer}\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n")
}

/// The hatch of the square from (100, 100) to (200, 200) in ANSI31 at scale 5, turned by
/// 15°, which the file names without its lines.
const PATTERNED: &str = concat!(
    "0\nHATCH\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nANSI31\n70\n0\n71\n0\n91\n1\n92\n3\n",
    "72\n0\n73\n1\n93\n4\n10\n100\n20\n100\n10\n200\n20\n100\n10\n200\n20\n200\n",
    "10\n100\n20\n200\n97\n0\n75\n0\n76\n1\n52\n15\n41\n5\n77\n0\n98\n0\n",
);

fn drawn<T>(
    harness: &Harness<'_, KetchupApp>,
    look: impl FnOnce(&Underlay, &UnderlayLines) -> T,
) -> T {
    let app = harness.state();
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    look(underlay, &app.cached_underlay_lines(underlay).unwrap())
}

/// The points of what object `id` draws, rounded to a micrometre.
fn runs(harness: &Harness<'_, KetchupApp>, id: u32) -> Vec<Vec<[f64; 2]>> {
    drawn(harness, |_, lines| {
        (ObjectIndex::new(lines).own_polylines(id).into_iter())
            .map(|run| {
                run.iter()
                    .map(|at| at.map(|v| (v * 1e3).round() / 1e3 + 0.0))
                    .collect()
            })
            .collect()
    })
}

fn count(harness: &Harness<'_, KetchupApp>) -> u32 {
    drawn(harness, |_, lines| {
        u32::try_from(lines.objects().objects.len()).unwrap()
    })
}

/// R1223og-UL-4: a cutting edge trimmed itself was no edge any more, and after Undo the
/// number of its piece made another line one.
#[test]
fn a_cutting_edge_trimmed_itself_still_cuts_and_undo_makes_no_other_line_an_edge() {
    let mut h = shell_of(imported_alone_with(
        &(line("edges", [100, 180, 260, 180])
            + &line("edges", [140, 150, 140, 260])
            + &line("edges", [200, 150, 200, 260])
            + &line("edges", [240, 150, 240, 260])
            + &line("loose", [120, 230, 260, 230])),
    ));
    let id = drawn(&h, |underlay, _| underlay.id);
    let [bar, left, middle] = [4, 5, 6];
    let first = count(&h);
    h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
    for at in [[120., 180.], [140., 250.], [200., 250.]] {
        click(&mut h, Vec3::new(at[0], at[1], 0.));
    }
    let edges = [bar, left, middle].map(|object| (id, object));
    assert_eq!(h.state().gesture.trim_boundaries, edges.into());
    press(&mut h, egui::Key::Enter);

    // The bar between the first two edges: its far piece is a new object.
    click(&mut h, Vec3::new(170., 180., 0.));
    assert_eq!(runs(&h, bar), [[[100., 180.], [140., 180.]]]);
    assert_eq!(runs(&h, first), [[[200., 180.], [260., 180.]]]);
    assert!(h.state().gesture.trim_boundaries.contains(&(id, first)));
    // The line at x = 240, which only that piece crosses, is cut there.
    let undo = h.state().undo_step_count();
    click(&mut h, Vec3::new(240., 160., 0.));
    assert_eq!(
        h.state().undo_step_count(),
        undo + 1,
        "{}",
        h.state().digest
    );
    assert_eq!(runs(&h, 7), [[[240., 180.], [240., 260.]]]);

    // Undone, and a line that was not picked is cut instead: its new piece, which now has
    // the number of the bar's, is no edge.
    h.state_mut().undo();
    h.state_mut().undo();
    click(&mut h, Vec3::new(170., 230., 0.));
    assert_eq!(runs(&h, first), [[[200., 230.], [260., 230.]]]);
    assert_eq!(h.state().gesture.trim_boundaries, edges.into());
}

/// R1223og-UL-2: the line copied was deleted and the drawing moved; the paste gave a shape
/// without its style, or where the drawing had been.
#[test]
fn a_line_copied_then_deleted_pastes_as_it_was_into_the_moved_drawing() {
    let mut h = shell_of(imported_alone_with(&line("edges", [100, 200, 180, 200])));
    let id = drawn(&h, |underlay, _| underlay.id);
    click(&mut h, Vec3::new(120., 200., 0.));
    assert_eq!(picked(&h), 1);
    let red = ObjectColor::Index(1);
    assert!(h.state_mut().color_picked_underlay_objects(red));
    let text = platform_copy(&mut h);
    press(&mut h, egui::Key::Delete);
    assert!(runs(&h, 4).is_empty());
    // The whole drawing 20 up.
    let moved = Transform::from_translation(0., 20., 0.).unwrap();
    let plan = TransformPlan::underlay(&h.state().document.current(), id, moved).unwrap();
    assert!(h.state_mut().commit_transform_plan(plan).is_some());

    // Onto the end of the line across both, which lies 20 lower in the drawing.
    let at = Vec3::new(60., 170., 0.);
    for paste in 0..2 {
        let undo = h.state().undo_step_count();
        platform_paste(&mut h, &text, at);
        click(&mut h, at);
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        assert_eq!(runs(&h, 5 + paste), [[[60., 150.], [140., 150.]]]);
        drawn(&h, |underlay, lines| {
            let edits = &underlay.edits;
            assert_eq!(edits.colored_objects.get(&(5 + paste)), Some(&red));
            assert_eq!(
                edits.added[usize::try_from(paste).unwrap()].copy_of(),
                Some(4)
            );
            let object = lines.objects().objects.last().unwrap();
            assert_eq!(lines.objects().layer_name(object), "edges");
        });
    }
}

/// A dimension of a DXF as programs write it: its block draws a line, its text and the
/// three points it was measured from, which nothing shows.
const DIMENSIONED: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n",
    "0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n",
    "0\nLINE\n8\n0\n10\n100\n20\n240\n11\n180\n21\n240\n",
    "0\nTEXT\n8\n0\n10\n130\n20\n245\n40\n5\n1\n80\n",
    "0\nPOINT\n8\nDefpoints\n10\n100\n20\n200\n0\nPOINT\n8\nDefpoints\n10\n180\n20\n200\n",
    "0\nPOINT\n8\nDefpoints\n10\n180\n20\n240\n0\nENDBLK\n8\n0\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nedges\n10\n100\n20\n200\n11\n180\n21\n200\n",
    "0\nDIMENSION\n8\ndims\n2\n*D1\n10\n180\n20\n240\n70\n32\n",
    "13\n100\n23\n200\n14\n180\n24\n200\n0\nENDSEC\n0\nEOF\n",
);

/// How many lines, texts and areas the objects `ids` draw.
fn painted(harness: &Harness<'_, KetchupApp>, ids: std::ops::Range<u32>) -> [usize; 3] {
    drawn(harness, |_, lines| {
        let index = ObjectIndex::new(lines);
        ids.map(|id| {
            [
                index.own_polylines(id).len(),
                index.own_texts(id).len(),
                index.own_fills(id).len(),
            ]
        })
        .fold([0; 3], |sum, own| [0, 1, 2].map(|at| sum[at] + own[at]))
    })
}

/// R1223og-UL-3: one dimension of a DXF among what is picked and none of it could be
/// copied, for the points in its block draw nothing; and the arrows of a dimension drawn in
/// Kečup were left out.
#[test]
fn a_dimension_among_what_is_picked_is_copied_with_it() {
    let mut h = shell_of(imported_dxf_into(KetchupApp::new(), DIMENSIONED));
    let id = drawn(&h, |underlay, _| underlay.id);
    let arrows = DimensionStyle {
        mark: DimensionMark::Arrow,
        ..DimensionStyle::default()
    };
    let own = LinearDimension::new([100., 100.], [180., 100.], [180., 60.], 0., arrows);
    let batch = plan_underlay_dimension(&h.state().document.current(), id, "dims", own).unwrap();
    h.state_mut().document.apply_batch(&batch).unwrap();
    h.step();
    let all = drawn(&h, |_, lines| {
        (0..count(&h))
            .filter(|at| {
                let object = &lines.objects().objects[usize::try_from(*at).unwrap()];
                object.parent.is_none()
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(all.len(), 3);
    h.state_mut().select_underlay(id);
    h.state_mut().selection.pick_underlay_objects(&all, false);
    let from = painted(&h, 0..count(&h));
    assert_eq!(from[1..], [2, 2], "the text of each, two arrows");
    let text = platform_copy(&mut h);
    drop(h);

    let mut other = shell_of(imported_alone_with(""));
    let before = count(&other);
    let at = Vec3::new(200., 220., 0.);
    platform_paste(&mut other, &text, at);
    assert!(
        other.state().clipboard.pending.is_some(),
        "{}",
        other.state().digest
    );
    click(&mut other, at);
    assert_eq!(
        painted(&other, before..count(&other)),
        from,
        "{}",
        other.state().digest
    );
}

/// R1223og-AN-3 and AN-4: the lines of a hatch caught the pointer before the wall beside
/// them, for drawing, measuring and dimensions alike.
#[test]
fn the_pointer_catches_the_wall_and_a_click_inside_its_hatch_picks_the_hatch() {
    let mut h = shell_of(imported_with(
        &(line("floor", [100, 100, 200, 100]) + PATTERNED),
    ));
    let (outline, hatch) = (4, 5);
    assert!(runs(&h, hatch).len() > 4);
    let ends = runs(&h, hatch).into_iter().flatten().collect::<Vec<_>>();
    for [x, y] in ends {
        let at = point(&mut h, Vec3::new(x, y, 0.));
        let app = h.state();
        let rect = app.camera.viewport_rect.unwrap();
        for (reference, _, _) in app.underlay_snaps_at_screen(at, rect, 8.) {
            let ElementId::Underlay { segment, .. } = reference.element else {
                panic!("{reference:?}");
            };
            drawn(&h, |_, lines| {
                let (layer, start) = lines
                    .segment_start(usize::try_from(segment).unwrap())
                    .unwrap();
                assert_ne!(
                    ObjectIndex::new(lines).object_drawing(layer, start),
                    Some(hatch)
                );
            });
        }
    }
    let only = |h: &Harness<'_, KetchupApp>| {
        (h.state().selection.underlay_objects().iter())
            .copied()
            .collect::<Vec<_>>()
    };
    click(&mut h, Vec3::new(150., 150., 0.));
    assert_eq!(only(&h), [hatch], "{}", h.state().digest);
    click(&mut h, Vec3::new(170., 100., 0.));
    assert_eq!(only(&h), [outline], "{}", h.state().digest);
    click(&mut h, Vec3::new(270., 260., 0.));
    assert_eq!(picked(&h), 0);
    // A double click inside it takes the whole drawing, as one on a line does.
    double_click(&mut h, Vec3::new(170., 100., 0.));
    assert_eq!(picked(&h), 0);
}

/// R1223og-AN-1: the card showed scale 1 and angle 0 for a hatch the file laid at 5 and
/// 15°, and Apply gave it those.
#[test]
fn the_hatch_card_shows_the_scale_and_angle_of_the_file_and_apply_keeps_them() {
    let mut h = shell_of(imported_alone_with(PATTERNED));
    let hatch = pick_hatch(&mut h);
    let before = runs(&h, hatch);
    let draft = h.state().dock.hatch_draft.as_ref().unwrap();
    assert_eq!(draft.choice, HatchChoice::Pattern("ANSI31".into()));
    assert_eq!((draft.scale.as_str(), draft.angle.as_str()), ("5", "15"));
    let apply = h.state().catalog.text("hatch-card-apply");
    h.get_by_role_and_label(Role::Button, &apply).click();
    for _ in 0..40 {
        h.step();
    }
    let sorted = |mut runs: Vec<Vec<[f64; 2]>>| {
        for run in &mut runs {
            run.sort_by(|a, b| a.partial_cmp(b).unwrap());
        }
        runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        runs
    };
    assert_eq!(sorted(runs(&h, hatch)), sorted(before));
}

/// The grip of a dimension of a drawing in metres, dragged by the mouse, writes the number
/// as the dimension beside it does; one with a number typed over it returns to its value.
#[test]
fn a_dimension_dragged_by_its_grip_writes_as_its_drawing_does() {
    let dimension = |at: i32, shown: &str, given: &str, [y, end]: [i32; 2]| {
        let block = format!(
            "0\nBLOCK\n8\n0\n2\n*D{at}\n70\n1\n10\n0\n20\n0\n\
             0\nLINE\n8\n0\n10\n40\n20\n{y}\n11\n{end}\n21\n{y}\n\
             0\nTEXT\n8\n0\n10\n100\n20\n{y}\n40\n5\n1\n{shown}\n0\nENDBLK\n8\n0\n"
        );
        let foot = y - 30;
        let entity = format!(
            "0\nDIMENSION\n8\ndims\n2\n*D{at}\n10\n{end}\n20\n{y}\n70\n32\n\
             13\n40\n23\n{foot}\n14\n{end}\n24\n{foot}\n42\n{}\n{given}",
            end - 40
        );
        (block, entity)
    };
    for (first, second, reads) in [
        (["0,14", ""], ["0,20", ""], "0,20"),
        (["70", "1\n70\n"], ["200", ""], "200"),
    ] {
        let one = dimension(1, first[0], first[1], [100, 180]);
        let two = dimension(2, second[0], second[1], [240, 240]);
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{}{}\
             0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}0\nENDSEC\n0\nEOF\n",
            one.0, two.0, one.1, two.1
        );
        let mut h = shell_of(imported_dxf_into(KetchupApp::new(), &dxf));
        let undo = h.state().undo_step_count();
        let id = drawn(&h, |underlay, _| underlay.id);
        h.state_mut().pick_underlay_object_id(id, 0, false);
        h.step();
        drag(&mut h, Vec3::new(180., 70., 0.), Vec3::new(240., 240., 0.));
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        let text = drawn(&h, |_, lines| {
            ObjectIndex::new(lines).own_texts(0)[0].text.clone()
        });
        assert_eq!(text, reads);
    }
}

/// A paste refused for its linetype says why and what to do, and done so it goes in.
#[test]
fn a_paste_refused_for_its_linetype_says_what_to_do() {
    let both = line("edges", [100, 200, 180, 200]) + &line("edges", [100, 100, 180, 100]);
    let mut h = shell_of(imported_alone_with(&both));
    let id = drawn(&h, |underlay, _| underlay.id);
    let give = |h: &mut Harness<'_, KetchupApp>, object: u32, name: &str, dash: f64| {
        let given = GivenLinetype {
            name: Some(name.to_owned()),
            definition: Some(Linetype {
                description: String::new(),
                pattern: vec![dash, -5.],
            }),
            scale: None,
        };
        let lines = drawn(h, |_, lines| lines.clone());
        let current = h.state().document.current();
        let batch = plan_underlay_linetype(&current, id, &lines, &[object], &given).unwrap();
        h.state_mut().document.apply_batch(&batch).unwrap();
        h.step();
    };
    give(&mut h, 4, "MINE", 12.);
    click(&mut h, Vec3::new(120., 200., 0.));
    assert_eq!(picked(&h), 1);
    let text = platform_copy(&mut h);
    h.state_mut().undo();
    give(&mut h, 5, "MINE", 3.);
    let at = Vec3::new(60., 170., 0.);
    let undo = h.state().undo_step_count();
    platform_paste(&mut h, &text, at);
    click(&mut h, at);
    assert_eq!(h.state().undo_step_count(), undo);
    let said = h.state().catalog.format(
        "digest-clipboard-linetype-otherwise",
        &BTreeMap::from([("name", "MINE".to_owned())]),
    );
    assert_eq!(h.state().digest, said);
    give(&mut h, 5, "CONTINUOUS", 3.);
    platform_paste(&mut h, &text, at);
    click(&mut h, at);
    assert_eq!(
        h.state().undo_step_count(),
        undo + 2,
        "{}",
        h.state().digest
    );
    drawn(&h, |underlay, _| {
        assert_eq!(underlay.edits.linetypes["MINE"].pattern, [12., -5.]);
    });
}
