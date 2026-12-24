//! Clicked in a headless window: a click on a line of an underlay picks the object that drew
//! it, Shift+click picks more or drops one, Delete takes them out of the drawing in one Undo
//! step, and the drawing no longer snaps where they were.
use super::underlay_snapping_tests::{imported_alone_with, imported_with};
use super::underlay_transform_tests::{click, double_click, point, press, shell, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use ketchup_model::underlay::snap::UnderlaySnapKind;

fn shift_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    harness.input_mut().modifiers = egui::Modifiers::SHIFT;
    click(harness, world);
    harness.input_mut().modifiers = egui::Modifiers::NONE;
}

fn end_at(harness: &mut Harness<'_, KetchupApp>, at: [f64; 2]) -> bool {
    let app = harness.state();
    app.wait_for_underlay_snaps();
    let snapshot = app.document.current();
    app.underlay_snaps_near(&snapshot, at, 0.01)
        .0
        .iter()
        .any(|(_, snap)| {
            snap.kind == UnderlaySnapKind::Endpoint
                && (snap.point_mm[0] - at[0]).hypot(snap.point_mm[1] - at[1]) < 1e-6
        })
}

pub(super) fn picked(harness: &Harness<'_, KetchupApp>) -> usize {
    harness.state().selection.underlay_objects().len()
}

pub(super) fn platform_copy(h: &mut Harness<'_, KetchupApp>) -> String {
    h.input_mut().events.push(egui::Event::Copy);
    h.step();
    h.output()
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("system clipboard output")
}

pub(super) fn platform_paste(h: &mut Harness<'_, KetchupApp>, text: &str, at: Vec3) {
    point(h, at);
    h.input_mut().modifiers = egui::Modifiers::COMMAND;
    h.input_mut()
        .events
        .push(egui::Event::Paste(text.to_owned()));
    h.step();
    h.input_mut().modifiers = egui::Modifiers::NONE;
    point(h, at);
}

#[test]
fn clipboard_windows_drawing_snapshot_survives_source_delete_and_repeated_paste() {
    let mut src = shell_of(imported_alone_with(
        "0\nLINE\n8\nwalls\n10\n40\n20\n200\n11\n117\n21\n200\n",
    ));
    let mut dst = shell();
    dst.state_mut()
        .selection
        .select_occurrence(OccurrenceId(1), false);
    let old = platform_copy(&mut dst);
    let a = Vec3::new(60., 150., 0.);
    platform_paste(&mut dst, &old, a);
    assert!(dst.state().clipboard.pending.is_some());
    for bad in [
        "Ketchup object selection",
        "Ketchup selection v1 0000000000000001 {",
        "Ketchup selection v1 0000000000000001 {\"Parts\":[]}",
    ] {
        platform_paste(&mut dst, bad, a);
        assert!(dst.state().clipboard.pending.is_none());
        assert!(!dst.state().command_enabled(AppCommand::Paste));
        assert!(!dst.state().digest.is_empty());
    }
    let old = platform_copy(&mut dst);
    click(&mut src, Vec3::new(95., 200., 0.));
    assert_eq!(picked(&src), 1);
    let text = platform_copy(&mut src);
    assert_ne!(text, old);
    press(&mut src, egui::Key::Delete);
    assert!(!end_at(&mut src, [117., 200.]));
    drop(src);
    let before = dst.state().canonical_digest();
    let undo = dst.state().undo_step_count();
    platform_paste(&mut dst, &text, a);
    press(&mut dst, egui::Key::Escape);
    assert_eq!(before, dst.state().canonical_digest());
    assert_eq!(undo, dst.state().undo_step_count());
    for (i, at) in [a, Vec3::new(60., 0., 0.)].into_iter().enumerate() {
        platform_paste(&mut dst, &text, at);
        assert_eq!(undo + i, dst.state().undo_step_count());
        click(&mut dst, at);
        assert_eq!(
            undo + i + 1,
            dst.state().undo_step_count(),
            "{}",
            dst.state().digest
        );
        assert!(end_at(&mut dst, [137., at.y]));
        assert_eq!(dst.state().document.current().occurrences().count(), 1);
    }
    dst.state_mut().undo();
    assert!(!end_at(&mut dst, [137., 0.]));
    assert!(end_at(&mut dst, [137., 150.]));
    dst.state_mut().undo();
    assert_eq!(before, dst.state().canonical_digest());
}

#[test]
fn clipboard_dwg_to_dxf_copies_just_the_selected_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.dwg");
    let plan = super::dwg_import::LAYERED_DRAWING_DXF.replace(
        "0\nENDSEC\n0\nEOF",
        "0\nLINE\n8\noutline\n10\n40\n20\n200\n11\n117\n21\n200\n0\nENDSEC\n0\nEOF",
    );
    std::fs::write(&path, ketchup_dwg::dxf_to_dwg(plan.as_bytes()).unwrap()).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &path);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut src = shell_of(app);
    click(&mut src, Vec3::new(95., 200., 0.));
    assert_eq!(picked(&src), 1);
    let text = platform_copy(&mut src);
    drop(src);
    let mut dst = shell();
    let before = dst.state().canonical_digest();
    let at = Vec3::new(60., 150., 0.);
    platform_paste(&mut dst, &text, at);
    click(&mut dst, at);
    assert_eq!(drawn_shapes(&dst).len(), 1);
    assert!(end_at(&mut dst, [137., 150.]));
    dst.state_mut().undo();
    assert_eq!(before, dst.state().canonical_digest());
}

fn clipboard_drawing(entities: &str) -> Harness<'static, KetchupApp> {
    shell_of(super::underlay_snapping_tests::imported_dxf_into(
        KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false),
        &format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n"
            ),
            entities
        ),
    ))
}

#[test]
fn clipboard_imported_circle_in_same_drawing_and_dxf() {
    check_circle_target(false, CircleStyle::Dashed, false, "CONTINUOUS");
}

#[test]
fn clipboard_imported_circle_in_second_window_and_dxf() {
    check_circle_target(true, CircleStyle::Dashed, false, "CONTINUOUS");
}

#[test]
fn clipboard_imported_circle_uses_target_layer_unless_manually_continuous() {
    check_circle_target(true, CircleStyle::ByLayer, true, "DASHED");
    check_circle_target(true, CircleStyle::ManualContinuous, true, "DASHED");
}

#[test]
fn clipboard_imported_circle_first_use_of_target_layer() {
    check_circle_target(true, CircleStyle::ManualContinuous, false, "DASHED");
    check_circle_target(true, CircleStyle::ByLayer, false, "DASHED");
}

#[test]
fn clipboard_imported_circle_continuous_layer_color_and_weight() {
    for used in [true, false] {
        check_circle_target(true, CircleStyle::ByLayer, used, "CONTINUOUS");
    }
}

#[test]
fn clipboard_imported_circle_continuous_layer_keeps_manual_color_and_weight() {
    for used in [true, false] {
        check_circle_target(true, CircleStyle::ManualContinuous, used, "CONTINUOUS");
    }
}

#[test]
fn clipboard_imported_circle_first_use_inherits_color_and_weight_independently() {
    check_circle_target(true, CircleStyle::YellowOnly, false, "CONTINUOUS");
    check_circle_target(true, CircleStyle::WeightOnly, false, "CONTINUOUS");
}

enum CircleStyle {
    Dashed,
    ByLayer,
    ManualContinuous,
    YellowOnly,
    WeightOnly,
}

fn check_circle_target(other: bool, style: CircleStyle, rim_used: bool, target_type: &str) {
    use super::underlay_grips::UnderlayGrip;
    use ketchup_model::underlay::colors::ObjectColor;

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("pasted.dxf");
    let open = |path: &std::path::Path| {
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, path)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        shell_of(app)
    };
    let drawing = |name: &str, extra: &str, target: bool| {
        let path = dir.path().join(name);
        let types = if target
            && target_type == "CONTINUOUS"
            && !matches!(style, CircleStyle::Dashed)
        {
            ""
        } else {
            concat!(
                "0\nTABLE\n2\nLTYPE\n70\n1\n",
                "0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n15\n49\n10\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n"
            )
        };
        let dxf = format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nTABLES\n{}",
                "0\nTABLE\n2\nLAYER\n70\n2\n0\nLAYER\n2\nrim\n70\n0\n62\n{}\n370\n{}\n6\n{}\n",
                "0\nLAYER\n2\nunused\n70\n0\n62\n7\n370\n-3\n6\nCONTINUOUS\n",
                "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
                "0\nLWPOLYLINE\n5\nB1\n8\n{}\n90\n4\n70\n0\n10\n240\n20\n120\n10\n280\n20\n120\n10\n280\n20\n10\n10\n20\n20\n10\n",
                "{}0\nENDSEC\n0\nEOF\n"
            ),
            types,
            if target { 3 } else { 1 },
            if target { 35 } else { 50 },
            if target { target_type } else { "CONTINUOUS" },
            if target && rim_used { "rim" } else { "base" },
            extra
        );
        std::fs::write(&path, dxf).unwrap();
        open(&path)
    };
    let inspect = |h: &mut Harness<'_, KetchupApp>, [x, y]: [f64; 2], count| {
        press(h, egui::Key::Escape);
        click(h, Vec3::new(x - 30., y, 0.));
        assert_eq!(picked(h), 1);
        let (id, object, grips) = h.state().underlay_grips().expect("circle grips");
        let snapshot = h.state().document.current();
        let u = snapshot.underlay(id).unwrap();
        let lines = h.state().cached_underlay_lines(u).unwrap();
        let objects = lines.objects();
        assert_eq!(objects.objects.len(), count);
        let found = &objects.objects[object as usize];
        assert_eq!(objects.layer_name(found), "rim");
        let middle = grips
            .iter()
            .any(|g| matches!(g, UnderlayGrip::Middle(p) if near(*p, [x, y])));
        let radii = grips
            .iter()
            .filter(|g| {
                matches!(g, UnderlayGrip::Radius { at, center }
                    if near(*center, [x, y]) && ((at[0] - x).hypot(at[1] - y) - 30.).abs() < 1e-6)
            })
            .count();
        let index = ketchup_model::underlay::object_query::ObjectIndex::new(&lines);
        let style = lines.style(index.own_polyline_styles(object)[0]);
        assert_eq!(found.kind.name(), "CIRCLE");
        assert!(middle);
        assert_eq!(radii, 4);
        let lt = match found.added_by.map(|n| &u.edits.added[n as usize]) {
            Some(AddedObject::Copy { of, .. }) => lines.read_linetype(*of),
            Some(_) => u.edits.linetyped_objects.get(&object),
            None => lines.read_linetype(object),
        }
        .expect("circle linetype");
        (
            lt.name.clone(),
            lt.scale,
            style.pattern_mm.clone(),
            style.color,
            style.weight_hmm,
        )
    };
    let dashed = vec![20., -10.];
    let (imported, original) = match style {
        CircleStyle::ByLayer | CircleStyle::YellowOnly | CircleStyle::WeightOnly => {
            ("BYLAYER", vec![])
        }
        CircleStyle::Dashed | CircleStyle::ManualContinuous => ("DASHED", dashed.clone()),
    };
    let circle =
        format!("0\nCIRCLE\n5\nA1\n8\nrim\n6\n{imported}\n48\n2\n10\n80\n20\n80\n40\n30\n");
    let mut src = drawing("source.dxf", &circle, false);
    assert_eq!(
        inspect(&mut src, [80., 80.], 2),
        (
            Some(imported.to_owned()),
            2.,
            original,
            Some([255, 0, 0]),
            50
        )
    );
    if matches!(
        style,
        CircleStyle::YellowOnly | CircleStyle::ManualContinuous
    ) {
        assert!(
            src.state_mut()
                .color_picked_underlay_objects(ObjectColor::Index(2))
        );
    }
    if matches!(
        style,
        CircleStyle::WeightOnly | CircleStyle::ManualContinuous
    ) {
        assert!(src.state_mut().weigh_picked_underlay_objects(70));
    }
    let (color, weight) = match style {
        CircleStyle::YellowOnly => ([255, 255, 0], 35),
        CircleStyle::WeightOnly => ([0, 255, 0], 70),
        CircleStyle::ManualContinuous => ([255, 255, 0], 70),
        _ if other => ([0, 255, 0], 35),
        _ => ([255, 0, 0], 50),
    };
    let expected = if matches!(style, CircleStyle::ManualContinuous) {
        let continuous = ketchup_model::underlay::linetypes::GivenLinetype {
            name: Some("CONTINUOUS".to_owned()),
            definition: None,
            scale: Some(1.),
        };
        assert!(src.state_mut().give_picked_underlay_linetype(&continuous));
        (continuous.name, 1., vec![], Some(color), weight)
    } else {
        let pattern = if imported == "DASHED" || target_type == "DASHED" {
            dashed
        } else {
            vec![]
        };
        (Some(imported.to_owned()), 2., pattern, Some(color), weight)
    };
    let text = platform_copy(&mut src);
    let mut h = if other {
        let dst = drawing("other.dxf", "", true);
        let snapshot = dst.state().document.current();
        let u = snapshot.underlays().next().unwrap();
        assert_eq!(u.layers.len(), 1);
        assert_eq!(u.layers[0].name, if rim_used { "rim" } else { "base" });
        let lines = dst.state().cached_underlay_lines(u).unwrap();
        assert_eq!(lines.objects().objects.len(), 1);
        assert!(
            lines
                .objects()
                .layers
                .iter()
                .all(|name| !name.eq_ignore_ascii_case("unused"))
        );
        dst
    } else {
        src
    };
    let before = h.state().canonical_digest();
    let undo = h.state().undo_step_count();
    let at = Vec3::new(240., 120., 0.);
    platform_paste(&mut h, &text, at);
    assert!(h.state().clipboard.pending.is_some());
    assert_eq!(h.state().canonical_digest(), before);
    assert_eq!(h.state().undo_step_count(), undo);
    click(&mut h, at);
    assert!(h.state().clipboard.pending.is_none());
    assert_eq!(h.state().undo_step_count(), undo + 1);
    let count = if other { 2 } else { 3 };
    let pasted = inspect(&mut h, [210., 120.], count);
    let id = h.state().document.current().underlays().next().unwrap().id;
    h.state_mut().select_underlay(id);
    h.state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let reopened = inspect(&mut open(&output), [210., 120.], count);
    h.state_mut().undo();
    assert_eq!(h.state().undo_step_count(), undo);
    assert_eq!(h.state().canonical_digest(), before);
    assert_eq!([pasted, reopened], [expected.clone(), expected]);
}

#[test]
fn clipboard_imported_arc_stays_native_in_both_drawings_and_dxf() {
    use ketchup_model::underlay::object_query::ObjectIndex;

    let dir = tempfile::tempdir().unwrap();
    let drawing = |name: &str, extra: &str| {
        let source = dir.path().join(format!("{name}.dxf"));
        let output = dir.path().join(format!("{name}-pasted.dxf"));
        let dxf = format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n",
                "0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n15\n49\n10\n74\n0\n49\n-5\n74\n0\n",
                "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
                "0\nLWPOLYLINE\n5\nB1\n8\nbase\n90\n3\n70\n0\n10\n220\n20\n190\n10\n20\n20\n190\n10\n20\n20\n0\n",
                "{}0\nENDSEC\n0\nEOF\n"
            ),
            extra
        );
        std::fs::write(&source, dxf).unwrap();
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, &source)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        (shell_of(app), output)
    };
    let (mut src, same) = drawing(
        "same",
        "0\nARC\n5\nA1\n8\nrim\n62\n1\n370\n50\n6\nDASHED\n48\n2\n10\n150\n20\n100\n40\n50\n50\n90\n51\n270\n",
    );
    let (mut dst, other) = drawing("other", "");
    let style_of = |lines: &ketchup_model::underlay::UnderlayLines, id| {
        let index = ObjectIndex::new(lines);
        assert_eq!(index.object(id).unwrap().kind.name(), "ARC");
        let style = lines.style(index.own_polyline_styles(id)[0]);
        (style.color, style.weight_hmm, style.pattern_mm.clone())
    };
    let snapshot = src.state().document.current();
    let source = src
        .state()
        .cached_underlay_lines(snapshot.underlays().next().unwrap())
        .unwrap();
    let original = style_of(&source, 1);
    assert_eq!(original, (Some([255, 0, 0]), 50, vec![20., -10.]), "source");
    let dashed = source.read_linetype(1).unwrap();
    assert_eq!(dashed.name.as_deref(), Some("DASHED"));
    assert_eq!(dashed.scale, 2.);
    click(&mut src, Vec3::new(100., 100., 0.));
    assert_eq!(picked(&src), 1);
    let text = platform_copy(&mut src);
    click(&mut src, Vec3::new(80., 190., 0.));
    let at = Vec3::new(220., 190., 0.);
    let check = |h: &mut Harness<'_, KetchupApp>, output: &std::path::Path, text: &str, count| {
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        platform_paste(h, text, at);
        assert!(h.state().clipboard.pending.is_some());
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        click(h, at);
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        let snapshot = h.state().document.current();
        let u = snapshot.underlays().next().unwrap();
        let pasted = h.state().cached_underlay_lines(u).unwrap();
        let copied = (count == 3).then(|| {
            assert!(matches!(
                u.edits.added.as_slice(),
                [AddedObject::Copy { of: 1, .. }]
            ));
            press(h, egui::Key::Escape);
            click(h, Vec3::new(170., 140., 0.));
            assert_eq!(picked(h), 1);
            assert!(h.state().selection.underlay_objects().contains(&2));
            platform_copy(h)
        });
        h.state_mut().select_underlay(u.id);
        h.state_mut()
            .dispatch_command(AppCommand::ExportUnderlayDxf);
        let bytes = std::fs::read(output).unwrap_or_else(|_| panic!("{}", h.state().digest));
        let read = ketchup_model::import::read_dxf_underlay(
            &bytes,
            ketchup_model::import::DxfImportOptions::new(None),
        )
        .unwrap();
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        for (stage, lines) in [("pasted", pasted.as_ref()), ("reimported", &read.lines)] {
            let objects = lines.objects();
            assert_eq!(objects.objects.len(), count);
            let index = ObjectIndex::new(lines);
            let (id, arc) = objects
                .objects
                .iter()
                .enumerate()
                .find(|(i, o)| {
                    objects.layer_name(o) == "rim"
                        && index
                            .own_polylines(*i as u32)
                            .iter()
                            .any(|run| near(run[0], [220., 190.]))
                })
                .expect("pasted rim starting at the snapped point");
            let run = index.own_polylines(id as u32)[0];
            assert!(near(*run.last().unwrap(), [220., 90.]));
            assert_eq!(arc.kind.name(), "ARC", "{output:?}: {stage}");
            let shape = match arc.added_by.map(|n| &u.edits.added[n as usize]) {
                Some(AddedObject::Copy { of, map }) => {
                    lines.read_arc(*of).unwrap().transformed(map)
                }
                Some(AddedObject::Drawn { shape, .. }) => shape.clone(),
                None => lines.read_arc(id as u32).unwrap(),
                _ => panic!("unexpected ARC edit"),
            };
            let DrawnShape::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            } = shape
            else {
                panic!("{output:?}: {stage} is not a native ARC");
            };
            assert!(near(center_mm, [220., 140.]));
            assert!((radius_mm - 50.).abs() < 1e-6);
            assert!((start_deg.rem_euclid(360.) - 90.).abs() < 1e-6);
            assert!((end_deg.rem_euclid(360.) - 270.).abs() < 1e-6);
            let lt = match arc.added_by.map(|n| &u.edits.added[n as usize]) {
                Some(AddedObject::Copy { of, .. }) => lines.read_linetype(*of),
                Some(_) => u.edits.linetyped_objects.get(&(id as u32)),
                None => lines.read_linetype(id as u32),
            };
            assert_eq!(lt, Some(dashed), "{output:?}: {stage}");
            assert_eq!(style_of(lines, id as u32), original, "{output:?}: {stage}");
        }
        copied
    };
    let copied = check(&mut src, &same, &text, 3usize).unwrap();
    assert_ne!(copied, text);
    check(&mut dst, &other, &text, 2);
    let (mut second, from_copy) = drawing("from-copy", "");
    check(&mut second, &from_copy, &copied, 2);
}

#[test]
fn clipboard_imported_arc_uses_target_layer_unless_manually_styled() {
    use ketchup_model::underlay::colors::ObjectColor;
    use ketchup_model::underlay::object_query::ObjectIndex;

    let drawing = |color: u8, weight: i16, layer_type: &str| {
        let dxf = format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n",
                "0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n17\n49\n12\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n",
                "0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\nrim\n70\n0\n62\n{}\n370\n{}\n6\n{}\n0\nENDTAB\n0\nENDSEC\n",
                "0\nSECTION\n2\nENTITIES\n{}0\nARC\n5\nA1\n8\nrim\n62\n256\n370\n-1\n6\nBYLAYER\n48\n2\n",
                "10\n150\n20\n100\n40\n50\n50\n90\n51\n270\n0\nENDSEC\n0\nEOF\n"
            ),
            color, weight, layer_type, BASE_LINE
        );
        shell_of(super::underlay_snapping_tests::imported_dxf_into(
            KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false),
            &dxf,
        ))
    };
    let mut src = drawing(1, 50, "CONTINUOUS");
    let mut dst = drawing(3, 35, "DASHED");
    click(&mut src, Vec3::new(100., 100., 0.));
    let by_layer = platform_copy(&mut src);
    let at = Vec3::new(220., 190., 0.);
    platform_paste(&mut src, &by_layer, at);
    click(&mut src, at);
    press(&mut src, egui::Key::Escape);
    click(&mut src, Vec3::new(170., 140., 0.));
    assert_eq!(picked(&src), 1);
    assert!(src.state().selection.underlay_objects().contains(&2));
    let by_layer_copy = platform_copy(&mut src);
    let edit_and_copy = |h: &mut Harness<'_, KetchupApp>| {
        assert!(
            h.state_mut()
                .color_picked_underlay_objects(ObjectColor::Index(2))
        );
        assert!(h.state_mut().weigh_picked_underlay_objects(70));
        let continuous = ketchup_model::underlay::linetypes::GivenLinetype {
            name: Some("CONTINUOUS".to_owned()),
            definition: None,
            scale: Some(1.),
        };
        assert!(h.state_mut().give_picked_underlay_linetype(&continuous));
        platform_copy(h)
    };
    let edited_copy = edit_and_copy(&mut src);
    press(&mut src, egui::Key::Escape);
    click(&mut src, Vec3::new(100., 100., 0.));
    let edited = edit_and_copy(&mut src);
    for (text, expected) in [
        (by_layer, ([0, 255, 0], 35, vec![24., -10.])),
        (by_layer_copy, ([0, 255, 0], 35, vec![24., -10.])),
        (edited, ([255, 255, 0], 70, vec![])),
        (edited_copy, ([255, 255, 0], 70, vec![])),
    ] {
        platform_paste(&mut dst, &text, at);
        click(&mut dst, at);
        let snapshot = dst.state().document.current();
        let lines = dst
            .state()
            .cached_underlay_lines(snapshot.underlays().next().unwrap())
            .unwrap();
        let index = ObjectIndex::new(&lines);
        assert_eq!(index.object(2).unwrap().kind.name(), "ARC");
        let style = lines.style(index.own_polyline_styles(2)[0]);
        assert_eq!(
            (
                style.color.unwrap(),
                style.weight_hmm,
                style.pattern_mm.clone()
            ),
            expected
        );
        dst.state_mut().undo();
    }
}

#[test]
fn clipboard_mixed_trimmed_arc_and_line_keep_layers_in_one_undo() {
    let mut src = clipboard_drawing(concat!(
        "0\nCIRCLE\n5\nA1\n8\nrim\n62\n1\n370\n50\n6\nCONTINUOUS\n10\n150\n20\n100\n40\n50\n",
        "0\nLINE\n5\nA2\n8\naxis\n10\n150\n20\n0\n11\n150\n21\n200\n"
    ));
    let axis = Vec3::new(150., 100., 0.);
    src.state_mut()
        .dispatch_command(AppCommand::TrimUnderlayLine);
    click(&mut src, axis);
    press(&mut src, egui::Key::Enter);
    click(&mut src, Vec3::new(200., 100., 0.));
    press(&mut src, egui::Key::Escape);
    let trimmed = src.state().canonical_digest();
    click(&mut src, axis);
    shift_click(&mut src, Vec3::new(100., 100., 0.));
    assert_eq!(picked(&src), 2);
    let text = platform_copy(&mut src);

    check_clipboard_on_base(text, &["axis", "rim"], "ARC");
    assert_eq!(src.state().canonical_digest(), trimmed);
}

#[test]
fn clipboard_line_alone_keeps_layer_in_one_undo() {
    clipboard_lines_on_base(&["axis"]);
}

#[test]
fn clipboard_two_lines_keep_layers_in_one_undo() {
    clipboard_lines_on_base(&["axis", "rim"]);
}

const STYLED_AXIS: &str =
    "0\nLINE\n5\nA2\n8\naxis\n62\n2\n370\n70\n10\n150\n20\n0\n11\n150\n21\n200\n";
const BASE_LINE: &str =
    "0\nLINE\n5\nB1\n8\nbase\n62\n3\n370\n35\n10\n220\n20\n40\n11\n20\n21\n40\n";

#[test]
fn clipboard_line_in_same_drawing_keeps_style_and_layer_in_one_undo() {
    let mut h = clipboard_drawing(&format!("{BASE_LINE}{STYLED_AXIS}"));
    click(&mut h, Vec3::new(150., 100., 0.));
    assert_eq!(picked(&h), 1);
    let text = platform_copy(&mut h);
    click(&mut h, Vec3::new(80., 40., 0.));
    check_clipboard_placement(h, text, &["axis"], "LINE");
}

#[test]
fn clipboard_imported_dashed_line_matches_same_drawing_in_one_undo() {
    use ketchup_model::underlay::object_query::ObjectIndex;

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("pasted.dxf");
    let drawing = |file: &str, extra: &str, dash: u32| {
        let dxf = format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n",
                "0\nLTYPE\n2\nDASHED\n70\n0\n3\n__ __\n72\n65\n73\n2\n40\n{}\n49\n{}\n74\n0\n49\n-5\n74\n0\n",
                "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}0\nENDSEC\n0\nEOF\n"
            ),
            dash + 5,
            dash,
            BASE_LINE,
            extra
        );
        let path = dir.path().join(file);
        std::fs::write(&path, dxf).unwrap();
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, &path)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        shell_of(app)
    };
    let mut src = drawing(
        "source.dxf",
        "0\nLINE\n5\nA2\n8\naxis\n6\nDASHED\n48\n2\n10\n150\n20\n0\n11\n150\n21\n200\n",
        10,
    );
    let mut dst = drawing("target.dxf", "", 10);
    let pattern = |app: &KetchupApp| {
        let snapshot = app.document.current();
        let u = snapshot.underlays().next().unwrap();
        let lines = app.cached_underlay_lines(u).unwrap();
        let index = ObjectIndex::new(&lines);
        let id = (lines.objects().objects.len() - 1) as u32;
        let line = index.object(id).unwrap();
        assert_eq!(line.kind.name(), "LINE");
        assert_eq!(lines.objects().layer_name(line), "axis");
        lines
            .style(index.own_polyline_styles(id)[0])
            .pattern_mm
            .clone()
    };
    let original = pattern(src.state());
    assert_eq!(original, [20., -10.], "import");
    click(&mut src, Vec3::new(150., 100., 0.));
    let text = platform_copy(&mut src);
    click(&mut src, Vec3::new(80., 40., 0.));
    let at = Vec3::new(220., 40., 0.);
    for (label, h) in [("same", &mut src), ("other", &mut dst)] {
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        platform_paste(h, &text, at);
        assert!(h.state().clipboard.pending.is_some());
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        click(h, at);
        assert_eq!(h.state().undo_step_count(), undo + 1, "{label}");
        let pasted = pattern(h.state());
        let snapshot = h.state().document.current();
        let u = snapshot.underlays().next().unwrap();
        let lines = h.state().cached_underlay_lines(u).unwrap();
        let read = lines.read_linetype_definition("DASHED").unwrap();
        assert_eq!(read.pattern, [10., -5.]);
        let lt = if label == "same" {
            lines.read_linetype(1).unwrap()
        } else {
            assert_eq!(u.edits.linetypes.len(), 1);
            assert_eq!(u.edits.linetypes.get("DASHED"), Some(read));
            u.edits.linetyped_objects.get(&1).unwrap()
        };
        assert_eq!(lt.name.as_deref(), Some("DASHED"));
        assert_eq!(lt.scale, 2.);
        if label == "other" {
            let app = h.state_mut();
            app.select_underlay(u.id);
            app.dispatch_command(AppCommand::ExportUnderlayDxf);
            assert!(output.is_file(), "{}", app.digest);
            let dialogs =
                dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &output);
            let mut reopened =
                KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
                    .with_dialogs(Box::new(dialogs));
            reopened.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
            let snapshot = reopened.document.current();
            let drawing = snapshot.underlays().next().expect("reimport pasted.dxf");
            let lines = reopened.cached_underlay_lines(drawing).unwrap();
            let objects = lines.objects();
            assert_eq!(objects.objects.len(), 2);
            let id = objects
                .objects
                .iter()
                .position(|o| o.kind.name() == "LINE" && objects.layer_name(o) == "axis")
                .expect("pasted LINE on axis") as u32;
            let index = ObjectIndex::new(&lines);
            assert_eq!(index.own_polylines(id)[0], [[220., 40.], [220., 240.]]);
            let lt = lines
                .read_linetype(id)
                .expect("explicit linetype on pasted LINE");
            assert_eq!(lt.name.as_deref(), Some("DASHED"));
            assert_eq!(lt.scale, 2.);
            assert_eq!(
                lines.style(index.own_polyline_styles(id)[0]).pattern_mm,
                original
            );
        }
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(pasted, original, "{label}");
    }
    for mut h in [
        clipboard_drawing(BASE_LINE),
        drawing("different.dxf", "", 12),
    ] {
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        platform_paste(&mut h, &text, at);
        assert_eq!(h.state().canonical_digest(), before);
        click(&mut h, at);
        assert!(h.state().clipboard.pending.is_none());
        assert_eq!(
            h.state().digest,
            h.state().catalog.format(
                "digest-clipboard-linetype",
                &BTreeMap::from([("name", "DASHED".to_owned())])
            )
        );
        assert!(h.state().digest.contains("DASHED"));
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
    }
}

#[test]
fn clipboard_imported_bylayer_line_uses_target_layer_not_source_pattern() {
    use ketchup_model::underlay::object_query::ObjectIndex;
    let drawing = |dash: u32| {
        let dxf = format!(
            concat!(
                "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
                "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n",
                "0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n{}\n49\n{}\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n",
                "0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\naxis\n70\n0\n62\n7\n6\nDASHED\n0\nENDTAB\n0\nENDSEC\n",
                "0\nSECTION\n2\nENTITIES\n{}0\nLINE\n5\nA2\n8\naxis\n6\nBYLAYER\n48\n2\n10\n150\n20\n0\n11\n150\n21\n200\n0\nENDSEC\n0\nEOF\n"
            ),
            dash + 5,
            dash,
            BASE_LINE
        );
        shell_of(super::underlay_snapping_tests::imported_dxf_into(
            KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false),
            &dxf,
        ))
    };
    let mut src = drawing(10);
    let mut dst = drawing(12);
    click(&mut src, Vec3::new(150., 100., 0.));
    let text = platform_copy(&mut src);
    let at = Vec3::new(220., 40., 0.);
    let before = dst.state().canonical_digest();
    platform_paste(&mut dst, &text, at);
    click(&mut dst, at);
    let snapshot = dst.state().document.current();
    let u = snapshot.underlays().next().unwrap();
    assert!(u.edits.linetypes.is_empty());
    let lt = u.edits.linetyped_objects.get(&2).unwrap();
    assert_eq!(lt.name.as_deref(), Some("BYLAYER"));
    assert_eq!(lt.scale, 2.);
    let lines = dst.state().cached_underlay_lines(u).unwrap();
    let index = ObjectIndex::new(&lines);
    assert_eq!(
        lines.style(index.own_polyline_styles(2)[0]).pattern_mm,
        [24., -10.]
    );
    dst.state_mut().undo();
    assert_eq!(dst.state().canonical_digest(), before);
}

#[test]
fn clipboard_scaled_dashed_line_matches_same_drawing_in_one_undo() {
    use ketchup_model::underlay::linetypes::{GivenLinetype, standard_linetypes};
    use ketchup_model::underlay::object_query::ObjectIndex;

    let (name, definition) = standard_linetypes()
        .into_iter()
        .find(|(name, _)| *name == "DASHED")
        .unwrap();
    let mut src = clipboard_drawing(&format!("{BASE_LINE}{STYLED_AXIS}"));
    let mut dst = clipboard_drawing(BASE_LINE);
    let base = Vec3::new(80., 40., 0.);
    for (h, at, scale) in [
        (&mut src, Vec3::new(150., 100., 0.), 2.),
        (&mut dst, base, 1.),
    ] {
        click(h, at);
        assert!(h.state_mut().give_picked_underlay_linetype(&GivenLinetype {
            name: Some(name.to_owned()),
            definition: Some(definition.clone()),
            scale: Some(scale),
        }));
    }
    let text = platform_copy(&mut src);
    click(&mut src, base);
    let at = Vec3::new(220., 40., 0.);
    for (label, h) in [("same", &mut src), ("other", &mut dst)] {
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        platform_paste(h, &text, at);
        assert!(h.state().clipboard.pending.is_some());
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        click(h, at);
        assert_eq!(h.state().undo_step_count(), undo + 1, "{label}");
        let snapshot = h.state().document.current();
        let u = snapshot.underlays().next().unwrap();
        assert_eq!(u.edits.linetypes.len(), 1);
        assert_eq!(u.edits.linetypes.get(name), Some(&definition));
        let lines = h.state().cached_underlay_lines(u).unwrap();
        let index = ObjectIndex::new(&lines);
        let id = (lines.objects().objects.len() - 1) as u32;
        let line = index.object(id).unwrap();
        assert_eq!(line.kind.name(), "LINE");
        assert_eq!(lines.objects().layer_name(line), "axis");
        let pattern = &lines.style(index.own_polyline_styles(id)[0]).pattern_mm;
        let lt = u.edits.linetyped_objects.get(&id);
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(pattern.as_slice(), [25.4, -12.7], "{label}: {lt:?}");
        assert_eq!(lt.and_then(|lt| lt.name.as_deref()), Some(name));
        assert_eq!(lt.unwrap().scale, 2.);
    }
    let before = dst.state().canonical_digest();
    let undo = dst.state().undo_step_count();
    for invalid in [
        text.replace(name, "bad/name"),
        text.replace("\"scale\":2.0", "\"scale\":0.0"),
    ] {
        assert_ne!(invalid, text);
        platform_paste(&mut dst, &invalid, at);
        assert!(dst.state().clipboard.pending.is_none());
    }
    platform_paste(&mut dst, &text.replace(name, "UNDEFINED"), at);
    click(&mut dst, at);
    assert_eq!(dst.state().canonical_digest(), before);
    assert_eq!(dst.state().undo_step_count(), undo);
}

fn clipboard_lines_on_base(layers: &[&str]) {
    let mut src = clipboard_drawing(&format!(
        "{STYLED_AXIS}0\nLINE\n5\nA3\n8\nrim\n10\n100\n20\n50\n11\n100\n21\n150\n"
    ));
    let before = src.state().canonical_digest();
    click(&mut src, Vec3::new(150., 100., 0.));
    if layers.len() == 2 {
        shift_click(&mut src, Vec3::new(100., 100., 0.));
    }
    assert_eq!(picked(&src), layers.len());
    check_clipboard_on_base(platform_copy(&mut src), layers, "LINE");
    assert_eq!(src.state().canonical_digest(), before);
}

fn check_clipboard_on_base(text: String, layers: &[&str], last_kind: &str) {
    let dst = clipboard_drawing(&format!(
        "{BASE_LINE}0\nLINE\n5\nB2\n8\nbase\n62\n5\n370\n18\n10\n20\n20\n40\n11\n20\n21\n240\n"
    ));
    check_clipboard_placement(dst, text, layers, last_kind);
}

fn check_clipboard_placement(
    mut dst: Harness<'_, KetchupApp>,
    text: String,
    layers: &[&str],
    last_kind: &str,
) {
    use ketchup_model::underlay::object_query::ObjectIndex;
    let id = dst
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    assert_eq!(dst.state().underlay_draw_layer(id).as_deref(), Some("base"));
    let objects = |app: &KetchupApp| {
        let snapshot = app.document.current();
        let lines = app
            .cached_underlay_lines(snapshot.underlay(id).unwrap())
            .unwrap();
        let index = ObjectIndex::new(&lines);
        lines
            .objects()
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let style = lines.style(index.own_polyline_styles(i as u32)[0]);
                (
                    o.kind.name(),
                    lines.objects().layer_name(o).to_owned(),
                    index.own_polylines(i as u32)[0].to_vec(),
                    style.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let original = objects(dst.state());
    assert_eq!(original.len(), 2);
    let before = dst.state().canonical_digest();
    let undo = dst.state().undo_step_count();
    let at = Vec3::new(220., 40., 0.);
    platform_paste(&mut dst, &text, at);
    assert!(dst.state().clipboard.pending.is_some());
    assert_eq!(dst.state().canonical_digest(), before);
    assert_eq!(dst.state().undo_step_count(), undo);
    assert_eq!(objects(dst.state()), original);
    click(&mut dst, at);
    assert_eq!(
        dst.state().undo_step_count(),
        undo + 1,
        "{}",
        dst.state().digest
    );
    let pasted = objects(dst.state());
    let snapshot = dst.state().document.current();
    let edits = &snapshot.underlay(id).unwrap().edits;
    assert!(
        !edits.linetyped_objects.contains_key(&2),
        "LINE stays ByLayer"
    );
    let added = drawn_shapes(&dst);
    assert_eq!(pasted.len(), original.len() + layers.len());
    assert_eq!(pasted[..2], original);
    dst.state_mut().undo();
    assert_eq!(dst.state().undo_step_count(), undo);
    assert_eq!(dst.state().canonical_digest(), before);
    assert_eq!(objects(dst.state()), original);

    assert_eq!(pasted[2].0, "LINE");
    assert_eq!(pasted[2].2, [[220., 40.], [220., 240.]]);
    assert_eq!(pasted.last().unwrap().0, last_kind);
    if last_kind == "ARC" {
        let style = &pasted[3].3;
        assert_eq!((style.color, style.weight_hmm), (Some([255, 0, 0]), 50));
        assert!(
            matches!(&added[1].1, DrawnShape::Arc { center_mm, radius_mm, start_deg, end_deg }
            if near(*center_mm, [220., 140.]) && (radius_mm - 50.).abs() < 1e-6
            && (start_deg - 90.).abs() < 1e-6 && (end_deg.rem_euclid(360.) - 270.).abs() < 1e-6),
            "{added:?}"
        );
    } else if layers.len() == 2 {
        assert_eq!(pasted[3].2, [[170., 90.], [170., 190.]]);
    }
    let actual = pasted[2..].iter().map(|o| o.1.as_str()).collect::<Vec<_>>();
    assert_eq!(actual, layers);
    if last_kind == "LINE" {
        let style = &pasted[2].3;
        assert_eq!((style.color, style.weight_hmm), (Some([255, 255, 0]), 70));
    }
}

#[test]
fn clipboard_multiple_parts_keep_spacing_in_one_undo() {
    let mut src = shell();
    let offset = Vec3::new(136., 24., 16.);
    assert!(
        src.state_mut()
            .create_box_at(offset, Vec3::new(15., 25., 30.))
    );
    src.state_mut()
        .selection
        .select_occurrence(OccurrenceId(1), false);
    src.state_mut()
        .selection
        .select_occurrence(OccurrenceId(2), true);
    let text = platform_copy(&mut src);
    drop(src);
    let mut dst = shell();
    let before = dst.state().canonical_digest();
    let undo = dst.state().undo_step_count();
    let at = Vec3::new(60., 150., 0.);
    platform_paste(&mut dst, &text, at);
    click(&mut dst, at);
    assert_eq!(dst.state().undo_step_count(), undo + 1);
    let a = dst.state().occurrence_box_geometry(2).unwrap().0;
    let b = dst.state().occurrence_box_geometry(3).unwrap().0;
    assert!((b - a - offset).length() < 1e-6);
    dst.state_mut().undo();
    assert_eq!(before, dst.state().canonical_digest());
}

#[test]
fn clipboard_windows_parts_are_not_live_ids_and_wait_for_click() {
    let mut src = shell();
    assert!(
        src.state_mut()
            .create_box_at(Vec3::ZERO, Vec3::new(71., 36., 22.))
    );
    src.state_mut()
        .selection
        .select_occurrence(OccurrenceId(2), false);
    let text = platform_copy(&mut src);
    let original = src.state().canonical_digest();
    let a = Vec3::new(60., 150., 0.);
    platform_paste(&mut src, &text, a);
    assert!(src.state().clipboard.pending.is_some());
    let preview_strokes = |h: &Harness<'_, KetchupApp>| {
        h.output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == h.state().palette().accent && stroke.width == 1.7_f32 =>
                {
                    Some(*points)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let preview = preview_strokes(&src);
    assert!(preview.len() >= 12);
    point(&mut src, Vec3::new(240., 120., 0.));
    assert_ne!(preview, preview_strokes(&src));
    assert_eq!(src.state().canonical_digest(), original, "paste must wait");
    press(&mut src, egui::Key::Escape);
    assert_eq!(src.state().canonical_digest(), original);
    src.state_mut()
        .selection
        .select_occurrence(OccurrenceId(2), false);
    press(&mut src, egui::Key::Delete);
    assert!(src.state().occurrence_box_geometry(2).is_none());
    let mut dst = shell();
    dst.state_mut()
        .selection
        .select_occurrence(OccurrenceId(1), false);
    let _old = platform_copy(&mut dst);
    for h in [&mut src, &mut dst] {
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        for (i, at) in [a, Vec3::new(240., 120., 0.)].into_iter().enumerate() {
            platform_paste(h, &text, at);
            assert_eq!(undo + i, h.state().undo_step_count());
            click(h, at);
            assert_eq!(
                undo + i + 1,
                h.state().undo_step_count(),
                "{}",
                h.state().digest
            );
            let id = h
                .state()
                .document
                .current()
                .occurrences()
                .map(|o| o.id().0)
                .max()
                .unwrap();
            let (origin, size) = h.state().occurrence_box_geometry(id).unwrap();
            assert_eq!(size, Vec3::new(71., 36., 22.));
            assert!(
                (origin.x - at.x).abs() < 0.01 && (origin.y - at.y).abs() < 0.01,
                "{origin:?}"
            );
        }
        h.state_mut().undo();
        h.state_mut().undo();
        assert_eq!(before, h.state().canonical_digest());
    }
}

#[test]
fn clipboard_drawing_paste_previews_the_copied_lines_not_an_older_part() {
    let mut h = shell();
    h.state_mut()
        .selection
        .select_occurrence(OccurrenceId(1), false);
    h.input_mut().events.push(egui::Event::Copy);
    h.step();
    assert!(h.state().command_enabled(AppCommand::Paste));
    click(&mut h, Vec3::new(150.0, 20.0, 0.0));
    for _ in 0..30 {
        h.step();
    }
    shift_click(&mut h, Vec3::new(150.0, 120.0, 0.0));
    assert_eq!(picked(&h), 2);
    let digest = h.state().canonical_digest();
    let undo = h.state().undo_step_count();
    h.input_mut().events.push(egui::Event::Copy);
    h.step();
    let message = h.state().digest.clone();
    let text = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| {
            if let egui::OutputCommand::CopyText(text) = command {
                Some(text.clone())
            } else {
                None
            }
        })
        .unwrap_or_else(|| crate::app_state::SYSTEM_CLIPBOARD_TEXT.to_owned());
    h.state_mut().clear_selection();
    let target = Vec3::new(60.0, 150.0, 0.0);
    point(&mut h, target);
    h.input_mut().events.push(egui::Event::Paste(text.clone()));
    h.step();
    assert_eq!(
        h.state().undo_step_count(),
        undo,
        "copy: {message}; paste: {}",
        h.state().digest
    );
    assert_ne!(text, crate::app_state::SYSTEM_CLIPBOARD_TEXT);
    assert!(h.state().clipboard.pending.is_some());
    assert_eq!(picked(&h), 0);
    point(&mut h, target);
    assert_eq!(h.output().shapes.iter().filter(|s| matches!(&s.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==h.state().palette().accent && stroke.width==1.7_f32)).count(), 2);
    assert_eq!(h.state().canonical_digest(), digest);
    click(&mut h, target);
    assert_eq!(
        h.state().undo_step_count(),
        undo + 1,
        "{}",
        h.state().digest
    );
    assert!(end_at(&mut h, [40.0, 20.0]));
    assert!(end_at(&mut h, [260.0, 150.0]));
    assert!(end_at(&mut h, [260.0, 250.0]));
    h.state_mut().undo();
    assert_eq!(h.state().canonical_digest(), digest);
}

#[test]
fn clicked_objects_of_a_drawing_are_picked_and_deleted_in_one_undo_step() {
    let mut harness = shell();
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();

    // The axes line: the underlay is selected with that one object picked.
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    assert_eq!(harness.state().selected_underlay(), Some(id));
    assert_eq!(picked(&harness), 1);
    let app = harness.state();
    assert!(
        app.digest.contains("LINE") && app.digest.contains("axes"),
        "{}",
        app.digest
    );

    // Shift adds the wall line and the arc; Shift on the axes line again drops it.
    shift_click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    shift_click(&mut harness, Vec3::new(275.355_339, 34.644_661, 0.0));
    assert_eq!(picked(&harness), 3, "{}", harness.state().digest);
    for _ in 0..40 {
        harness.step();
    }
    shift_click(&mut harness, Vec3::new(180.0, 120.0, 0.0));
    assert_eq!(picked(&harness), 2, "{}", harness.state().digest);
    // A plain click picks one again.
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    assert_eq!(picked(&harness), 1);
    shift_click(&mut harness, Vec3::new(275.355_339, 34.644_661, 0.0));
    assert_eq!(picked(&harness), 2);
    assert_eq!(
        harness.state().canonical_digest(),
        digest,
        "picking changes nothing"
    );

    press(&mut harness, egui::Key::Delete);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.selected_underlay(), Some(id));
    assert_eq!(picked(&harness), 0);
    assert!(!end_at(&mut harness, [40.0, 20.0]), "the wall is gone");
    assert!(!end_at(&mut harness, [290.0, 70.0]), "the arc is gone");
    assert!(end_at(&mut harness, [240.0, 120.0]), "the axes line stays");

    harness.state_mut().undo();
    assert_eq!(harness.state().canonical_digest(), digest);
    assert!(end_at(&mut harness, [40.0, 20.0]));
    assert!(end_at(&mut harness, [290.0, 70.0]));
}

/// Review 2026-10-29 UI-62: every edit of a drawing decoded its blob again, once to draw
/// it, once more to pick, snap and frame it (~180 ms each at 400 000 lines). Now the
/// window decodes the blob once and applies each edit, and each Undo, to the decoded copy.
#[test]
fn edits_of_a_drawing_and_their_undo_decode_its_blob_once() {
    use super::underlay::BLOB_DECODES;
    let mut harness = shell();
    for _ in 0..4 {
        harness.step();
    }
    harness.state().wait_for_underlay_snaps();
    BLOB_DECODES.with(|decodes| decodes.set(0));
    let decoded = || BLOB_DECODES.with(std::cell::Cell::get);

    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    assert_eq!(picked(&harness), 1);
    press(&mut harness, egui::Key::Delete);
    assert!(!end_at(&mut harness, [40.0, 20.0]), "the wall is gone");
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    press(&mut harness, egui::Key::Delete);
    assert!(
        !end_at(&mut harness, [240.0, 120.0]),
        "the axes line is gone"
    );
    harness.state_mut().undo();
    for _ in 0..4 {
        harness.step();
    }
    assert!(
        end_at(&mut harness, [240.0, 120.0]),
        "the axes line is back"
    );
    assert_eq!(decoded(), 1, "the blob decoded for the first edit is kept");
}

/// Review 2026-10-29 UI-62: with objects of a drawing picked, each frame worked out the
/// children and bounds of all its objects again to paint them. Now they are worked out
/// once for the drawing as it is.
#[test]
fn objects_picked_in_a_drawing_are_painted_without_indexing_it_each_frame() {
    use super::underlay::OBJECT_TREES;
    let mut harness = shell();
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    assert_eq!(picked(&harness), 1);
    harness.step();
    OBJECT_TREES.with(|built| built.set(0));
    for _ in 0..20 {
        harness.step();
    }
    shift_click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    assert_eq!(picked(&harness), 2);
    assert_eq!(OBJECT_TREES.with(std::cell::Cell::get), 0);
}

/// A room label and a solid hatch with no boundary object draw no line to click: a click
/// on the label's letters or inside the hatch picks them, and Delete takes them out.
#[test]
fn a_clicked_text_or_hatch_of_a_drawing_is_picked_and_deleted() {
    let mut harness = shell_of(imported_with(concat!(
        "0\nTEXT\n8\nlabels\n10\n120\n20\n60\n40\n10\n1\n1.02 WC\n",
        "0\nHATCH\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n",
        "72\n0\n73\n1\n93\n4\n10\n100\n20\n180\n10\n180\n20\n180\n10\n180\n20\n240\n",
        "10\n100\n20\n240\n97\n0\n75\n0\n76\n1\n98\n0\n",
    )));
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    let label = Vec3::new(130.0, 64.0, 0.0);
    let floor = Vec3::new(140.0, 210.0, 0.0);

    click(&mut harness, label);
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    let app = harness.state();
    assert!(
        app.digest.contains("TEXT") && app.digest.contains("labels"),
        "{}",
        app.digest
    );
    click(&mut harness, floor);
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    let app = harness.state();
    assert!(
        app.digest.contains("HATCH") && app.digest.contains("floor"),
        "{}",
        app.digest
    );
    shift_click(&mut harness, label);
    assert_eq!(picked(&harness), 2, "{}", harness.state().digest);
    // Nothing there: the picks are dropped.
    click(&mut harness, Vec3::new(260.0, 250.0, 0.0));
    assert_eq!(picked(&harness), 0, "{}", harness.state().digest);

    click(&mut harness, floor);
    shift_click(&mut harness, label);
    press(&mut harness, egui::Key::Delete);
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    for at in [label, floor] {
        click(&mut harness, at);
        assert_eq!(picked(&harness), 0, "deleted, {}", harness.state().digest);
    }

    harness.state_mut().undo();
    assert_eq!(harness.state().canonical_digest(), digest);
    click(&mut harness, label);
    assert_eq!(picked(&harness), 1, "back after Undo");
}

/// 2D-2: Move and Rotate on picked objects of a drawing move those objects, not the
/// drawing, one Undo step each; with Ctrl the turn adds a copy and keeps the original.
#[test]
fn move_and_rotate_on_picked_objects_of_a_drawing_edit_only_them() {
    let mut harness = shell();
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    let wall_end = Vec3::new(240.0, 20.0, 0.0);

    // The wall line alone, its end moved onto the box's top corner: in plan by (-140, 40).
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    assert_eq!(picked(&harness), 1);
    harness.state_mut().dispatch_command(AppCommand::Move);
    click(&mut harness, wall_end);
    click(&mut harness, Vec3::new(100.0, 60.0, 20.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.selected_underlay(), Some(id));
    assert_eq!(picked(&harness), 1, "the moved wall stays picked");
    assert!(end_at(&mut harness, [100.0, 60.0]), "the wall moved");
    assert!(end_at(&mut harness, [-100.0, 60.0]));
    assert!(!end_at(&mut harness, [40.0, 20.0]));
    assert!(
        end_at(&mut harness, [240.0, 120.0]),
        "the axes line stays where it was"
    );
    let placement = harness
        .state()
        .document
        .current()
        .underlay(id)
        .unwrap()
        .placement;
    assert_eq!(*placement.matrix(), *Transform::identity().matrix());

    harness.state_mut().undo();
    assert_eq!(harness.state().canonical_digest(), digest);
    assert!(end_at(&mut harness, [40.0, 20.0]));

    // Ctrl+Rotate about the wall's end, from its middle a quarter turn: a turned copy
    // reaches down to (240, -180) and the wall stays.
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    harness.state_mut().dispatch_command(AppCommand::Rotate);
    harness.input_mut().modifiers = egui::Modifiers::COMMAND;
    click(&mut harness, wall_end);
    harness.input_mut().modifiers = egui::Modifiers::NONE;
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    click(&mut harness, Vec3::new(240.0, -80.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(end_at(&mut harness, [240.0, -180.0]), "the turned copy");
    assert!(end_at(&mut harness, [40.0, 20.0]), "the wall stays");

    // A double-click selects the whole drawing again: no object is picked.
    harness.state_mut().dispatch_command(AppCommand::Select);
    harness.step();
    double_click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    assert_eq!(harness.state().selected_underlay(), Some(id));
}

/// Review 2026-10-29 UI-63: moving objects picked in a drawing took the whole drawing out
/// of snapping, so a door could not be put on a wall of the same plan, and turning them
/// snapped to where they were. Only the lines of the picked objects are left out, once
/// they move or turn.
#[test]
fn picked_objects_moved_or_turned_snap_to_the_rest_of_their_drawing_only() {
    let mut harness = shell();
    let undo = harness.state().undo_step_count();
    let wall_end = Vec3::new(240.0, 20.0, 0.0);

    // The wall's end onto the top end of the line across, clicked a little off it: the
    // wall then runs from (-140, 150).
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    harness.state_mut().dispatch_command(AppCommand::Move);
    click(&mut harness, wall_end);
    click(&mut harness, Vec3::new(61.0, 149.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(
        end_at(&mut harness, [-140.0, 150.0]),
        "snapped to the line across"
    );
    harness.state_mut().undo();

    // A turn about the wall's end once its arm is set: the pointer by the wall's own other
    // end offers no snap where the wall was, by the line across it still does.
    harness.state_mut().dispatch_command(AppCommand::Select);
    harness.step();
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    assert_eq!(picked(&harness), 1);
    harness.state_mut().dispatch_command(AppCommand::Rotate);
    click(&mut harness, wall_end);
    click(&mut harness, Vec3::new(200.0, 120.0, 0.0));
    let snap_at = |harness: &mut Harness<'_, KetchupApp>, world: Vec3| {
        point(harness, world);
        harness
            .state()
            .hover
            .snap
            .as_ref()
            .map(|snap| snap.position_mm)
    };
    assert_ne!(
        snap_at(&mut harness, Vec3::new(41.0, 21.0, 0.0)),
        Some(Vec3::new(40.0, 20.0, 0.0)),
        "snapped to its old end"
    );
    assert_eq!(
        snap_at(&mut harness, Vec3::new(61.0, 149.0, 0.0)),
        Some(Vec3::new(60.0, 150.0, 0.0))
    );
    press(&mut harness, egui::Key::Escape);
    assert_eq!(harness.state().undo_step_count(), undo);
}

fn drawn_shapes(harness: &Harness<'_, KetchupApp>) -> Vec<(String, DrawnShape)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    underlay
        .edits
        .added
        .iter()
        .filter_map(|added| match added {
            AddedObject::Drawn { layer, shape } => Some((layer.clone(), shape.clone())),
            AddedObject::Copy { .. }
            | AddedObject::Stretched { .. }
            | AddedObject::Reshaped { .. }
            | AddedObject::Dimension { .. }
            | AddedObject::Redimensioned { .. }
            | AddedObject::Angular { .. }
            | AddedObject::Radial { .. }
            | AddedObject::Elevation { .. }
            | AddedObject::Leader { .. } => None,
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

/// 2D-2: with Draw into drawing on, Line, Circle, Rectangle and Arc draw into the drawing,
/// on the layer of the object picked in it, one Undo step each and nothing in the model;
/// turned off, they draw into the model again.
#[test]
fn the_drawing_tools_draw_into_the_drawing_on_the_picked_objects_layer() {
    let mut harness = shell();
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    let definitions = harness.state().document.current().definitions().count();
    let [axes_end, wall_end, wall_start] = [[240.0, 120.0], [240.0, 20.0], [40.0, 20.0]];
    let at = |[x, y]: [f64; 2]| Vec3::new(x, y, 0.0);

    // The axes line picked: drawing goes on its layer, with the Line tool.
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert_eq!(harness.state().active_tool, ActiveTool::Line);
    assert!(
        harness.state().digest.contains("axes"),
        "{}",
        harness.state().digest
    );

    click(&mut harness, at(axes_end));
    click(&mut harness, at(wall_end));
    press(&mut harness, egui::Key::Escape);
    harness.state_mut().dispatch_command(AppCommand::Circle);
    click(&mut harness, at(wall_end));
    click(&mut harness, at(wall_start));
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    click(&mut harness, at(wall_start));
    click(&mut harness, at(axes_end));
    harness.state_mut().dispatch_command(AppCommand::Arc);
    click(&mut harness, at(wall_start));
    click(&mut harness, at(wall_end));
    click(&mut harness, at(axes_end));

    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 4, "{}", app.digest);
    assert_eq!(app.document.current().definitions().count(), definitions);
    let shapes = drawn_shapes(&harness);
    assert_eq!(shapes.len(), 4, "{shapes:?}");
    assert!(
        shapes.iter().all(|(layer, _)| layer == "axes"),
        "{shapes:?}"
    );
    match &shapes[0].1 {
        DrawnShape::Polyline { points_mm, closed } => {
            assert!(!closed && points_mm.len() == 2);
            assert!(near(points_mm[0], axes_end) && near(points_mm[1], wall_end));
        }
        other => panic!("{other:?}"),
    }
    match &shapes[1].1 {
        DrawnShape::Circle {
            center_mm,
            radius_mm,
        } => assert!(near(*center_mm, wall_end) && (radius_mm - 200.0).abs() < 1e-6),
        other => panic!("{other:?}"),
    }
    match &shapes[2].1 {
        DrawnShape::Polyline { points_mm, closed } => {
            assert!(*closed);
            let corners = [wall_start, [240.0, 20.0], axes_end, [40.0, 120.0]];
            assert!(points_mm.iter().zip(corners).all(|(a, b)| near(*a, b)));
        }
        other => panic!("{other:?}"),
    }
    match &shapes[3].1 {
        // Through (40, 20), (240, 120) and (240, 20): about (140, 70), counterclockwise
        // from the end at (240, 20) over the top to (40, 20).
        DrawnShape::Arc {
            center_mm,
            radius_mm,
            start_deg,
            end_deg,
        } => {
            assert!(near(*center_mm, [140.0, 70.0]));
            assert!((radius_mm - 100.0_f64.hypot(50.0)).abs() < 1e-6);
            assert!((start_deg - (-50.0_f64).atan2(100.0).to_degrees()).abs() < 1e-6);
            assert!((end_deg - (-50.0_f64).atan2(-100.0).to_degrees()).abs() < 1e-6);
        }
        other => panic!("{other:?}"),
    }
    assert!(end_at(&mut harness, [40.0, 120.0]), "the rectangle snaps");

    harness.state_mut().dispatch_command(AppCommand::Select);
    for _ in 0..4 {
        harness.state_mut().undo();
    }
    assert_eq!(harness.state().canonical_digest(), digest);

    // Off again: the Line tool draws into the model.
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert!(harness.state().gesture.underlay_draw.is_none());
    harness.state_mut().dispatch_command(AppCommand::Line);
    click(&mut harness, at(axes_end));
    click(&mut harness, at(wall_end));
    assert_eq!(
        harness.state().document.current().definitions().count(),
        definitions + 1
    );
    assert!(drawn_shapes(&harness).is_empty());
}

/// UI-64: a drawing being drawn into stood up as a view, from Tools > Drawing view or by
/// the AI, is drawn into no more: drawing into it is off, said so, and the Line tool's
/// clicks on the ground add nothing to the drawing standing elsewhere. Before, the shapes
/// went into it and appeared on its vertical plane, away from where they were clicked.
#[test]
fn a_drawing_stood_up_as_a_view_is_drawn_into_no_more() {
    use ketchup_model::underlay::view::{UnderlayView, ViewPlane, plan_underlay_view};
    let at = |[x, y]: [f64; 2]| Vec3::new(x, y, 0.0);
    for by_the_window in [true, false] {
        let mut harness = shell();
        click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
        harness
            .state_mut()
            .dispatch_command(AppCommand::DrawIntoUnderlay);
        let id = harness.state().underlay_draw_target().unwrap().underlay;
        if by_the_window {
            assert!(harness.state_mut().set_underlay_view(id, ViewPlane::Front));
            let app = harness.state();
            assert!(app.gesture.underlay_draw.is_none(), "{}", app.digest);
            assert!(app.digest.contains("Front view"), "{}", app.digest);
        } else {
            let snapshot = harness.state().document.current();
            let view = UnderlayView {
                plane: ViewPlane::Front,
                at_mm: 0.0,
            };
            let batch = plan_underlay_view(&snapshot, id, view).unwrap();
            harness
                .state_mut()
                .apply_batch_with_work_recovery(&batch)
                .unwrap();
        }
        assert_eq!(harness.state().underlay_draw_target(), None);
        harness.state_mut().dispatch_command(AppCommand::Line);
        click(&mut harness, at([240.0, 120.0]));
        click(&mut harness, at([240.0, 20.0]));
        assert!(drawn_shapes(&harness).is_empty(), "{by_the_window}");
    }
}

/// Review 2026-10-29 UI-65: Undo kept the objects picked in a drawing by id, so a line
/// drawn and picked stayed picked once Undo took it away, and its id named the next shape
/// drawn, which Delete or Move then took. Undo keeps the picks still in the drawing only.
#[test]
fn undo_drops_the_picks_of_objects_it_takes_out_of_a_drawing() {
    let mut harness = shell();
    let at = |[x, y]: [f64; 2]| Vec3::new(x, y, 0.0);
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    click(&mut harness, at([240.0, 120.0]));
    click(&mut harness, at([240.0, 20.0]));
    press(&mut harness, egui::Key::Escape);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    harness.state_mut().dispatch_command(AppCommand::Select);
    assert_eq!(drawn_shapes(&harness).len(), 1);

    // The line drawn and the axes line read with the drawing, both picked.
    click(&mut harness, at([240.0, 70.0]));
    shift_click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    assert_eq!(picked(&harness), 2, "{}", harness.state().digest);

    harness.state_mut().undo();
    assert!(drawn_shapes(&harness).is_empty());
    assert_eq!(picked(&harness), 1, "only the axes line is left to pick");
    let (_, ids) = harness.state().picked_underlay_objects().unwrap();
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = harness.state().cached_underlay_lines(underlay).unwrap();
    let index = ketchup_model::underlay::object_query::ObjectIndex::new(&lines);
    assert!(ids.iter().all(|id| index.object(*id).is_some()), "{ids:?}");
}

fn type_text(harness: &mut Harness<'_, KetchupApp>, text: &str) {
    harness
        .input_mut()
        .events
        .push(egui::Event::Text(text.to_owned()));
    harness.step();
    harness.step();
}

/// `text` typed as winit sends it: a letter or digit key goes down before its text in the
/// same frame and comes up in the next.
pub(super) fn type_keys(harness: &mut Harness<'_, KetchupApp>, text: &str) {
    for character in text.chars() {
        let key = egui::Key::from_name(&character.to_ascii_uppercase().to_string());
        let modifiers = egui::Modifiers {
            shift: character.is_uppercase(),
            ..egui::Modifiers::NONE
        };
        let key_event = |pressed| egui::Event::Key {
            key: key.unwrap(),
            physical_key: key,
            pressed,
            repeat: false,
            modifiers,
        };
        let events = &mut harness.input_mut().events;
        if key.is_some() {
            events.push(key_event(true));
        }
        events.push(egui::Event::Text(character.to_string()));
        harness.step();
        if key.is_some() {
            harness.input_mut().events.push(key_event(false));
        }
        harness.step();
    }
}

/// Review 2026-10-29 UI-60: the key of a text's first letter went down before the text
/// and was left to the canvas, so "Spálňa" switched to Spline and "Chodba" to Circle. The
/// key of the letter that begins the text is the text's.
#[test]
fn a_text_beginning_with_a_tool_key_is_typed_not_its_tool() {
    let mut harness = shell();
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    for word in ["Spálňa", "Obývačka", "Chodba", "Terasa", "Altán", "Lino"] {
        harness
            .state_mut()
            .dispatch_command(AppCommand::TextIntoUnderlay);
        type_keys(&mut harness, word);
        assert_eq!(
            harness.state().active_tool,
            ActiveTool::UnderlayText,
            "{word}"
        );
        assert_eq!(harness.state().value_box.input, word);
        press(&mut harness, egui::Key::Escape);
    }
}

/// 2D-2: Text into drawing, typed and clicked: the text typed (commas and all) goes on the
/// picked object's layer where clicked, as high as typed or as the second click is from
/// the first; one Undo step each, and a click on its letters picks it.
#[test]
fn the_text_tool_writes_a_typed_text_into_the_drawing() {
    let mut harness = shell();
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    let scale = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .scale();

    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::TextIntoUnderlay);
    assert_eq!(harness.state().active_tool, ActiveTool::UnderlayText);
    // A click before any text places nothing.
    click(&mut harness, Vec3::new(140.0, 160.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo);
    assert!(harness.state().gesture.underlay_text.is_none());

    type_text(&mut harness, "1.02 WC, bath");
    assert_eq!(harness.state().value_box.input, "1.02 WC, bath");
    click(&mut harness, Vec3::new(240.0, 120.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo, "the start only");
    type_text(&mut harness, "20");
    press(&mut harness, egui::Key::Enter);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);

    // The second text's height is clicked: up the line at x = 60, 150 long.
    type_text(&mut harness, "A");
    click(&mut harness, Vec3::new(60.0, 0.0, 0.0));
    click(&mut harness, Vec3::new(60.0, 150.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);

    let shapes = drawn_shapes(&harness);
    assert_eq!(shapes.len(), 2, "{shapes:?}");
    for ((layer, shape), (expected, at, height)) in shapes.iter().zip([
        ("1.02 WC, bath", [240.0, 120.0], 20.0),
        ("A", [60.0, 0.0], 150.0),
    ]) {
        assert_eq!(layer, "axes");
        match shape {
            DrawnShape::Text {
                anchor_mm,
                height_mm,
                rotation_deg,
                text,
            } => {
                assert_eq!(text, expected);
                assert!(near(*anchor_mm, at), "{anchor_mm:?}");
                assert!((height_mm * scale - height).abs() < 1e-6, "{height_mm}");
                assert_eq!(*rotation_deg, 0.0);
            }
            other => panic!("{other:?}"),
        }
    }

    // A click on its letters picks the new text.
    harness.state_mut().dispatch_command(AppCommand::Select);
    click(&mut harness, Vec3::new(265.0, 130.0, 0.0));
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    assert!(
        harness.state().digest.contains("TEXT"),
        "{}",
        harness.state().digest
    );

    for _ in 0..2 {
        harness.state_mut().undo();
    }
    assert_eq!(harness.state().canonical_digest(), digest);
}

/// 2D-2: Trim, Extend and Offset drawing line, clicked: Trim cuts the wall back to the
/// line crossing it, Extend takes a short line up to the axes line, Offset draws a
/// parallel line a typed distance away on the side clicked, and Mirror flips a picked
/// line across a line of two clicks; one Undo step each.
#[test]
fn trim_extend_offset_and_mirror_edit_lines_of_a_drawing() {
    let mut harness = shell();
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    let digest = harness.state().canonical_digest();
    let line = |points: [[f64; 2]; 2]| DrawnShape::Polyline {
        points_mm: points.to_vec(),
        closed: false,
    };
    // Across the wall and the axes line at x = 140, and a short line at x = 180 between.
    harness
        .state_mut()
        .draw_into_underlay(
            id,
            "axes",
            vec![
                line([[140.0, 0.0], [140.0, 140.0]]),
                line([[180.0, 40.0], [180.0, 100.0]]),
            ],
            crate::app::underlay_edit::FindRegions::Here,
        )
        .unwrap();
    let undo = harness.state().undo_step_count();

    harness
        .state_mut()
        .dispatch_command(AppCommand::TrimUnderlayLine);
    press(&mut harness, egui::Key::Enter);
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    // The drawing's line at x = 60 crosses the wall too: the piece between goes.
    assert!(
        end_at(&mut harness, [60.0, 20.0]),
        "the wall is cut at x = 60"
    );
    assert!(
        end_at(&mut harness, [140.0, 20.0]),
        "the wall ends at x = 140"
    );
    assert!(end_at(&mut harness, [240.0, 20.0]));
    assert!(end_at(&mut harness, [40.0, 20.0]));

    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtendUnderlayLine);
    click(&mut harness, Vec3::new(180.0, 90.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert!(end_at(&mut harness, [180.0, 120.0]), "up to the axes line");
    assert!(end_at(&mut harness, [180.0, 40.0]), "the other end stays");

    harness
        .state_mut()
        .dispatch_command(AppCommand::OffsetUnderlayLine);
    click(&mut harness, Vec3::new(200.0, 20.0, 0.0));
    assert_eq!(
        harness.state().undo_step_count(),
        undo + 2,
        "a pick changes nothing"
    );
    harness.state_mut().value_box.input = "30".to_owned();
    click(&mut harness, Vec3::new(210.0, 70.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 3, "{}", app.digest);
    assert!(end_at(&mut harness, [140.0, 50.0]), "30 above the wall");
    assert!(end_at(&mut harness, [240.0, 50.0]));
    assert!(end_at(&mut harness, [140.0, 20.0]), "the wall stays");

    // A click off every line of the drawing changes nothing.
    harness
        .state_mut()
        .dispatch_command(AppCommand::TrimUnderlayLine);
    click(&mut harness, Vec3::new(60.0, 260.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo + 3);

    // Mirror with the short line picked: across x = 240, through the ends of the wall and
    // its offset, it goes to x = 300.
    harness.state_mut().dispatch_command(AppCommand::Select);
    click(&mut harness, Vec3::new(180.0, 60.0, 0.0));
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    harness.state_mut().dispatch_command(AppCommand::Mirror);
    assert_eq!(harness.state().active_tool, ActiveTool::Mirror);
    click(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click(&mut harness, Vec3::new(240.0, 50.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 4, "{}", app.digest);
    assert!(end_at(&mut harness, [300.0, 120.0]), "mirrored");
    assert!(end_at(&mut harness, [300.0, 40.0]));
    assert!(!end_at(&mut harness, [180.0, 40.0]), "moved, not copied");

    harness.state_mut().dispatch_command(AppCommand::Select);
    for _ in 0..5 {
        harness.state_mut().undo();
    }
    assert_eq!(harness.state().canonical_digest(), digest);
}

#[test]
fn trim_circle_and_polyline_in_both_roles_save_reopen_and_export() {
    trim_and_export_with_layers(concat!(
        "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n",
        "0\nLAYER\n5\n21\n2\nrim\n70\n0\n62\n7\n6\nCONTINUOUS\n",
        "0\nLAYER\n5\n22\n2\naxis\n70\n0\n62\n7\n6\nCONTINUOUS\n",
        "0\nENDTAB\n0\nENDSEC\n",
    ));
}

#[test]
fn trim_circle_and_polyline_without_a_layer_table() {
    trim_and_export_with_layers("");
}

fn trim_and_export_with_layers(tables: &str) {
    let header = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n";
    let entities = concat!(
        "0\nSECTION\n2\nENTITIES\n",
        "0\nCIRCLE\n5\nA1\n8\nrim\n62\n1\n370\n50\n6\nCONTINUOUS\n10\n150\n20\n100\n40\n50\n",
        "0\nLWPOLYLINE\n5\nA2\n8\naxis\n90\n3\n70\n0\n10\n150\n20\n0\n10\n150\n20\n200\n10\n250\n20\n200\n0\nENDSEC\n0\nEOF\n"
    );
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("rim.dxf");
    let plan = [header, tables, entities].concat();
    std::fs::write(&source, &plan).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &source);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut h = shell_of(app);
    let before = h.state().canonical_digest();
    let undo = h.state().undo_step_count();
    let snapshot = h.state().document.current();
    let lines = h
        .state()
        .cached_underlay_lines(snapshot.underlays().next().unwrap())
        .unwrap();
    let objects = lines.objects();
    let circle = objects
        .objects
        .iter()
        .find(|o| o.kind.name() == "CIRCLE")
        .unwrap();
    assert_eq!(objects.layer_name(circle), "rim", "DXF import");
    let rim = Vec3::new(200., 100., 0.);
    let axis = Vec3::new(150., 100., 0.);
    h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
    click(&mut h, rim);
    press(&mut h, egui::Key::Enter);
    click(&mut h, axis);
    assert_eq!(
        h.state().undo_step_count(),
        undo + 1,
        "{}",
        h.state().digest
    );
    assert!(end_at(&mut h, [150., 50.]));
    assert!(end_at(&mut h, [150., 150.]));
    assert!(end_at(&mut h, [250., 200.]));
    press(&mut h, egui::Key::Escape);
    h.state_mut().undo();
    assert_eq!(h.state().canonical_digest(), before);
    h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
    click(&mut h, axis);
    press(&mut h, egui::Key::Enter);
    click(&mut h, rim);
    assert_eq!(
        h.state().undo_step_count(),
        undo + 1,
        "{}",
        h.state().digest
    );
    assert!(
        matches!(&drawn_shapes(&h)[..],[(layer,DrawnShape::Arc{radius_mm,start_deg,end_deg,..})] if layer=="rim" && (radius_mm-50.).abs()<1e-6 && (start_deg-90.).abs()<1e-6 && (end_deg-270.).abs()<1e-6)
    );
    press(&mut h, egui::Key::Escape);
    check_arc_exports(&mut h, &source, [150., 100.]);
    let trimmed = h.state().canonical_digest();
    click(&mut h, Vec3::new(100., 100., 0.));
    assert_eq!(picked(&h), 1);
    let text = platform_copy(&mut h);
    // Another drawing, initially only the axis. Snap the arc start to its first vertex.
    let target = dir.path().join("other.dxf");
    let other = [header, tables, concat!(
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLWPOLYLINE\n5\nB1\n8\naxis\n90\n3\n70\n0\n10\n220\n20\n190\n10\n20\n20\n190\n10\n20\n20\n0\n0\nENDSEC\n0\nEOF\n"
    )].concat();
    std::fs::write(&target, &other).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &target);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut dst = shell_of(app);
    let undo = dst.state().undo_step_count();
    let at = Vec3::new(220., 190., 0.);
    platform_paste(&mut dst, &text, at);
    assert_eq!(dst.state().undo_step_count(), undo);
    click(&mut dst, at);
    assert_eq!(
        dst.state().undo_step_count(),
        undo + 1,
        "{}",
        dst.state().digest
    );
    check_arc_exports(&mut dst, &target, [220., 140.]);
    assert_eq!(h.state().canonical_digest(), trimmed);
    assert_eq!(std::fs::read_to_string(target).unwrap(), other);
    assert_eq!(std::fs::read_to_string(source).unwrap(), plan);
}

fn check_arc_exports(h: &mut Harness<'_, KetchupApp>, source: &std::path::Path, [x, y]: [f64; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let dxf = dir.path().join("trim.dxf");
    let dwg = dir.path().join("trim.dwg");
    let saved = dir.path().join("trim.ketchup");
    assert!(h.state_mut().save_document_to(&saved));
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, source)
        .queue_import(ImportFormat::Dxf, source)
        .queue_export(&dxf)
        .queue_export(&dwg);
    let mut reopened = KetchupApp::new().with_dialogs(Box::new(dialogs));
    assert!(reopened.open_document_from(&saved));
    assert_eq!(reopened.canonical_digest(), h.state().canonical_digest());
    let id = reopened.document.current().underlays().next().unwrap().id;
    reopened.select_underlay(id);
    reopened.dispatch_command(AppCommand::ExportUnderlayDxf);
    assert!(dxf.exists(), "{}", reopened.digest);
    reopened.dispatch_command(AppCommand::ExportUnderlayDwg);
    assert!(dwg.exists(), "{}", reopened.digest);
    let converted = ketchup_dwg::dwg_to_dxf(&std::fs::read(dwg).unwrap(), 1 << 22).unwrap();
    let mut attributes = Vec::new();
    for (format, bytes) in [("DXF", std::fs::read(dxf).unwrap()), ("DWG", converted.dxf)] {
        let result = ketchup_model::import::read_dxf_underlay(
            &bytes,
            ketchup_model::import::DxfImportOptions::new(None),
        )
        .unwrap();
        let lines = &result.lines;
        let objects = lines.objects();
        assert!(
            !objects.objects.iter().any(|o| o.kind.name() == "CIRCLE"),
            "{format}"
        );
        let index = ketchup_model::underlay::object_query::ObjectIndex::new(lines);
        assert_eq!(objects.objects.len(), 2, "{format}: only the axis and arc");
        let axis = objects
            .objects
            .iter()
            .position(|o| o.kind.name() == "LWPOLYLINE" && objects.layer_name(o) == "axis")
            .unwrap_or_else(|| panic!("{format}: missing axis"));
        let i = 1 - axis;
        let arc = &objects.objects[i];
        let style = lines.style(index.own_polyline_styles(i as u32)[0]);
        let run = index.own_polylines(i as u32)[0];
        let layer = objects.layer_name(arc);
        eprintln!(
            "{format} center=({x},{y}) {} layer={layer} color={:?} weight={} endpoints={:?}..{:?}",
            arc.kind.name(),
            style.color,
            style.weight_hmm,
            run[0],
            run.last().unwrap()
        );
        attributes.push((
            format,
            arc.kind.name(),
            layer.to_owned(),
            style.color,
            style.weight_hmm,
        ));
        assert!(style.pattern_mm.is_empty(), "{format}");
        assert!(
            near(run[0], [x, y + 50.]) && near(*run.last().unwrap(), [x, y - 50.]),
            "{format}"
        );
        assert!(
            run.len() > 2
                && run
                    .iter()
                    .all(|p| p[0] < x + 1e-5 && ((p[0] - x).hypot(p[1] - y) - 50.).abs() < 1e-5),
            "{format}"
        );
    }
    assert_eq!(
        attributes,
        ["DXF", "DWG"].map(|format| (format, "ARC", "rim".to_owned(), Some([255, 0, 0]), 50))
    );
}

#[test]
fn tunnel_trim_uses_selected_arc_repeatedly_and_previews_only_removed_side() {
    let mut h = shell_of(imported_alone_with(concat!(
        "0\nARC\n8\nwalls\n10\n150\n20\n160\n40\n50\n50\n0\n51\n180\n",
        "0\nLINE\n8\naxes\n10\n120\n20\n150\n11\n120\n21\n270\n",
        "0\nLINE\n8\naxes\n10\n180\n20\n150\n11\n180\n21\n270\n",
        "0\nLINE\n8\naxes\n10\n80\n20\n240\n11\n230\n21\n240\n"
    )));
    let before = h.state().canonical_digest();
    let undo = h.state().undo_step_count();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::T);
    h.step();
    assert_eq!(h.state().active_tool, ActiveTool::TrimUnderlayLine);
    click(&mut h, Vec3::new(150., 210., 0.));
    press(&mut h, egui::Key::Enter);
    assert_eq!(before, h.state().canonical_digest());
    for (i, x) in [120., 180.].into_iter().enumerate() {
        let at = Vec3::new(x, 220., 0.);
        point(&mut h, at);
        let start = h.state().viewport_position(Vec3::new(x, 200., 0.)).unwrap();
        let end = h.state().viewport_position(Vec3::new(x, 270., 0.)).unwrap();
        assert!(h.output().shapes.iter().any(|s| matches!(&s.shape,egui::Shape::LineSegment{points,stroke} if stroke.color==Color32::RED && points[0].distance(start)<0.1 && points[1].distance(end)<0.1)));
        assert_eq!(h.state().undo_step_count(), undo + i);
        click(&mut h, at);
        assert_eq!(
            h.state().undo_step_count(),
            undo + i + 1,
            "{}",
            h.state().digest
        );
        assert!(end_at(&mut h, [x, 200.]));
        assert!(!end_at(&mut h, [x, 270.]));
    }
    click(&mut h, Vec3::new(155., 240., 0.));
    assert_eq!(h.state().undo_step_count(), undo + 2);
    assert_eq!(
        h.state().digest,
        h.state().catalog.text("digest-trim-no-crossing")
    );
    press(&mut h, egui::Key::Enter);
    assert_eq!(h.state().active_tool, ActiveTool::Select);
    h.state_mut().undo();
    h.state_mut().undo();
    assert_eq!(h.state().canonical_digest(), before);
}

#[test]
fn trim_arc_at_two_selected_lines_keeps_the_two_outer_arcs() {
    let mut h = shell_of(imported_alone_with(concat!(
        "0\nARC\n8\nwalls\n10\n150\n20\n160\n40\n50\n50\n0\n51\n180\n",
        "0\nLINE\n8\naxes\n10\n120\n20\n150\n11\n120\n21\n270\n",
        "0\nLINE\n8\naxes\n10\n180\n20\n150\n11\n180\n21\n270\n"
    )));
    let before = h.state().canonical_digest();
    h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
    for x in [120., 180.] {
        click(&mut h, Vec3::new(x, 250., 0.));
    }
    super::underlay_weights_tests::right_click(&mut h, Vec3::new(150., 250., 0.));
    click(&mut h, Vec3::new(150., 210., 0.));
    assert_eq!(drawn_shapes(&h).len(), 2, "{}", h.state().digest);
    for (layer, shape) in drawn_shapes(&h) {
        assert_eq!(layer, "walls");
        assert!(matches!(shape, DrawnShape::Arc{radius_mm,..} if (radius_mm-50.).abs()<1e-6));
    }
    assert!(end_at(&mut h, [120., 200.]));
    assert!(end_at(&mut h, [180., 200.]));
    h.state_mut().undo();
    assert_eq!(h.state().canonical_digest(), before);
}

#[test]
fn trim_straight_lwpolyline_keeps_corner_and_scaled_dashes_in_dxf() {
    use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
    use ketchup_model::underlay::{UnderlayLines, edits::UnderlayEdits, object_query::ObjectIndex};

    for name in ["CONTINUOUS", "DASHED"] {
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
             0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n\
             0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n15\n49\n10\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n\
             0\nTABLE\n2\nLAYER\n70\n2\n0\nLAYER\n2\nrim\n70\n0\n62\n3\n6\nCONTINUOUS\n\
             0\nLAYER\n2\naxis\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n\
             0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nrim\n6\n{name}\n48\n2\n100\nAcDbPolyline\n90\n3\n70\n0\n10\n0\n20\n60\n10\n0\n20\n0\n10\n200\n20\n0\n\
             0\nLINE\n5\nA2\n8\naxis\n10\n50\n20\n-40\n11\n50\n21\n40\n\
             0\nLINE\n5\nA3\n8\naxis\n10\n150\n20\n-40\n11\n150\n21\n40\n0\nENDSEC\n0\nEOF\n"
        );
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("corner.dxf");
        let output = dir.path().join("cut.dxf");
        std::fs::write(&source, &dxf).unwrap();
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, &source)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        let mut h = shell_of(app);
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        let id = h.state().document.current().underlays().next().unwrap().id;
        let check = |lines: &UnderlayLines, edits: &UnderlayEdits, stage: &str, cut: bool| {
            let index = ObjectIndex::new(lines);
            let objects = lines.objects();
            let mut rim = 0;
            let mut axes = Vec::new();
            for (i, o) in objects
                .objects
                .iter()
                .enumerate()
                .filter(|(_, o)| !o.removed)
            {
                let i = i as u32;
                let runs = index.own_polylines(i);
                if objects.layer_name(o) == "axis" {
                    axes.push((o.handle, runs));
                    continue;
                }
                assert_eq!(objects.layer_name(o), "rim");
                let lt = edits
                    .linetyped_objects
                    .get(&i)
                    .or_else(|| lines.read_linetype(i));
                let styles = index.own_polyline_styles(i);
                eprintln!(
                    "{name} {stage} {} {:?} {runs:?} {lt:?} mm={:?}",
                    o.kind.name(),
                    o.detail,
                    lines.style(styles[0]).pattern_mm
                );
                let expected: &[[[f64; 2]; 2]] = match (cut, o.kind.name()) {
                    (false, "LWPOLYLINE") => &[[[0., 60.], [0., 0.]], [[0., 0.], [200., 0.]]],
                    (true, "LWPOLYLINE") => &[[[0., 60.], [0., 0.]], [[0., 0.], [50., 0.]]],
                    (true, "LINE") => &[[[150., 0.], [200., 0.]]],
                    other => panic!("{stage}: {other:?}"),
                };
                assert!(
                    runs.iter()
                        .flat_map(|run| run.windows(2))
                        .eq(expected.iter().map(|edge| edge.as_slice()))
                );
                let lt = lt.unwrap();
                assert_eq!((lt.name.as_deref(), lt.scale), (Some(name), 2.));
                for style in styles {
                    let pattern: &[f64] = if name == "DASHED" { &[20., -10.] } else { &[] };
                    assert_eq!(lines.style(style).pattern_mm, pattern);
                }
                rim += 1;
            }
            assert_eq!(rim, if cut { 2 } else { 1 });
            assert_eq!(axes.len(), 2);
            for (handle, x) in [(0xA2, 50.), (0xA3, 150.)] {
                assert!(axes.iter().any(
                    |(h, runs)| *h == handle && runs.as_slice() == [&[[x, -40.], [x, 40.]][..]]
                ));
            }
        };
        let current = |app: &KetchupApp, stage, cut| {
            let snapshot = app.document.current();
            let u = snapshot.underlay(id).unwrap();
            check(&app.cached_underlay_lines(u).unwrap(), &u.edits, stage, cut);
        };
        current(h.state(), "import", false);
        h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
        for x in [50., 150.] {
            click(&mut h, Vec3::new(x, 30., 0.));
        }
        assert_eq!(h.state().gesture.trim_boundaries.len(), 2);
        press(&mut h, egui::Key::Enter);
        let middle = Vec3::new(100., 0., 0.);
        point(&mut h, middle);
        let mut red = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::RED => {
                Some(*points)
            }
            _ => None,
        });
        let preview = red
            .next()
            .unwrap_or_else(|| panic!("{name}: missing trim preview"));
        assert!(red.next().is_none());
        for (p, x) in preview.into_iter().zip([50., 150.]) {
            assert!(p.distance(h.state().viewport_position(Vec3::new(x, 0., 0.)).unwrap()) < 0.01);
        }
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        click(&mut h, middle);
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        current(h.state(), "trim", true);
        press(&mut h, egui::Key::Escape);
        h.state_mut().select_underlay(id);
        h.state_mut()
            .dispatch_command(AppCommand::ExportUnderlayDxf);
        let read = read_dxf_underlay(&std::fs::read(output).unwrap(), DxfImportOptions::new(None))
            .unwrap();
        check(&read.lines, &UnderlayEdits::default(), "DXF", true);
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        current(h.state(), "undo", false);
        assert_eq!(std::fs::read_to_string(source).unwrap(), dxf);
        eprintln!("{name}: preview 50..150, corner, both axes, DXF and one undo OK");
    }
}

#[test]
fn trim_closed_lwpolyline_across_first_vertex_keeps_one_open_path_in_dxf() {
    trim_rectangle(false);
}

#[test]
fn trim_opposite_corners_of_same_lwpolyline_with_one_boundary_selection() {
    trim_rectangle(true);
}

fn trim_rectangle(both_corners: bool) {
    use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
    use ketchup_model::underlay::{UnderlayLines, edits::UnderlayEdits, object_query::ObjectIndex};

    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n",
        "0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n15\n49\n10\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n",
        "0\nTABLE\n2\nLAYER\n70\n2\n0\nLAYER\n2\nrim\n70\n0\n62\n3\n6\nCONTINUOUS\n",
        "0\nLAYER\n2\naxis\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nrim\n6\nDASHED\n48\n2\n",
        "100\nAcDbPolyline\n90\n4\n70\n1\n10\n0\n20\n0\n10\n200\n20\n0\n10\n200\n20\n100\n10\n0\n20\n100\n",
    );
    let (top, right) = if both_corners {
        (120., 220.)
    } else {
        (20., 20.)
    };
    let dxf = format!(
        "{dxf}0\nLINE\n5\nA2\n8\naxis\n10\n50\n20\n-20\n11\n50\n21\n{top}\n\
         0\nLINE\n5\nA3\n8\naxis\n10\n-20\n20\n30\n11\n{right}\n21\n30\n0\nENDSEC\n0\nEOF\n"
    );
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("rectangle.dxf");
    let output = dir.path().join("cut.dxf");
    std::fs::write(&source, &dxf).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut h = shell_of(app);
    let id = h.state().document.current().underlays().next().unwrap().id;
    let before = h.state().canonical_digest();
    let undo = h.state().undo_step_count();
    let closed = [[0., 0.], [200., 0.], [200., 100.], [0., 100.], [0., 0.]];
    let open = [[50., 0.], [200., 0.], [200., 100.], [0., 100.], [0., 30.]];
    let lower = [[50., 0.], [200., 0.], [200., 30.]];
    let upper = [[50., 100.], [0., 100.], [0., 30.]];
    let check =
        |lines: &UnderlayLines, edits: &UnderlayEdits, stage: &str, paths: &[&[[f64; 2]]]| {
            let index = ObjectIndex::new(lines);
            let objects = lines.objects();
            let mut remaining = paths.to_vec();
            let mut axes = Vec::new();
            for (i, o) in objects
                .objects
                .iter()
                .enumerate()
                .filter(|(_, o)| !o.removed)
            {
                let i = i as u32;
                let runs = index.own_polylines(i);
                let styles = index.own_polyline_styles(i);
                if objects.layer_name(o) == "axis" {
                    assert_eq!(o.kind.name(), "LINE");
                    assert!(styles.iter().all(|&s| lines.style(s).pattern_mm.is_empty()));
                    axes.push((o.handle, runs));
                    continue;
                }
                assert_eq!(
                    (objects.layer_name(o), o.kind.name()),
                    ("rim", "LWPOLYLINE")
                );
                let at = remaining
                    .iter()
                    .position(|p| near(p[0], runs[0][0]))
                    .unwrap_or_else(|| panic!("{stage}: unexpected path {runs:?}"));
                let path = remaining.swap_remove(at);
                let lt = edits
                    .linetyped_objects
                    .get(&i)
                    .or_else(|| lines.read_linetype(i))
                    .unwrap();
                eprintln!(
                    "{stage}: rim {runs:?}, {lt:?}, mm={:?}",
                    lines.style(styles[0]).pattern_mm
                );
                assert_eq!((lt.name.as_deref(), lt.scale), (Some("DASHED"), 2.));
                for s in styles {
                    assert_eq!(lines.style(s).pattern_mm, [20., -10.]);
                }
                // DXF can restart the dash pattern at each vertex, but never add a closing edge.
                let mut edges = runs.iter().flat_map(|run| run.windows(2));
                for expected in path.windows(2) {
                    let edge = edges.next().unwrap();
                    assert!(
                        near(edge[0], expected[0]) && near(edge[1], expected[1]),
                        "{stage}: {edge:?}"
                    );
                }
                assert!(edges.next().is_none(), "{stage}: extra edge");
            }
            assert!(remaining.is_empty(), "{stage}: missing {remaining:?}");
            axes.sort_by_key(|a| a.0);
            assert_eq!(axes.len(), 2);
            assert_eq!(axes[0], (0xA2, vec![&[[50., -20.], [50., top]][..]]));
            assert_eq!(axes[1], (0xA3, vec![&[[-20., 30.], [right, 30.]][..]]));
        };
    let current = |app: &KetchupApp, stage: &str, paths: &[&[[f64; 2]]]| {
        let snapshot = app.document.current();
        let u = snapshot.underlay(id).unwrap();
        check(
            &app.cached_underlay_lines(u).unwrap(),
            &u.edits,
            stage,
            paths,
        );
    };
    current(h.state(), "import", &[&closed]);
    h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
    click(&mut h, Vec3::new(50., 15., 0.));
    click(&mut h, Vec3::new(15., 30., 0.));
    assert_eq!(h.state().gesture.trim_boundaries.len(), 2);
    press(&mut h, egui::Key::Enter);
    let boundaries = h.state().gesture.trim_boundaries.clone();
    let cut = |h: &mut Harness<'_, KetchupApp>, pick: Vec3, removed: [[f64; 2]; 3]| {
        assert!(h.state().gesture.trim_cutting);
        assert_eq!(h.state().gesture.trim_boundaries, boundaries);
        let previous = h.state().canonical_digest();
        let steps = h.state().undo_step_count();
        point(h, pick);
        let mut red = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::RED => {
                Some(*points)
            }
            _ => None,
        });
        for edge in removed.windows(2) {
            for (p, &[x, y]) in red
                .next()
                .expect("missing preview edge")
                .into_iter()
                .zip(edge)
            {
                assert!(
                    p.distance(h.state().viewport_position(Vec3::new(x, y, 0.)).unwrap()) < 0.01
                );
            }
        }
        assert!(red.next().is_none());
        assert_eq!(h.state().canonical_digest(), previous);
        assert_eq!(h.state().undo_step_count(), steps);
        click(h, pick);
        assert_eq!(
            h.state().undo_step_count(),
            steps + 1,
            "{}",
            h.state().digest
        );
        eprintln!("preview {removed:?}, boundaries {boundaries:?}");
    };
    cut(
        &mut h,
        Vec3::new(10., 0., 0.),
        [[0., 30.], [0., 0.], [50., 0.]],
    );
    assert_eq!(h.state().undo_step_count(), undo + 1);
    assert!(matches!(
        drawn_shapes(&h).as_slice(),
        [(_, DrawnShape::Polyline { closed: false, .. })]
    ));
    current(h.state(), "first cut", &[&open]);
    let first = h.state().canonical_digest();
    let result: &[&[[f64; 2]]] = if both_corners {
        cut(
            &mut h,
            Vec3::new(190., 100., 0.),
            [[200., 30.], [200., 100.], [50., 100.]],
        );
        current(h.state(), "second cut", &[&lower, &upper]);
        &[&lower, &upper]
    } else {
        &[&open]
    };
    press(&mut h, egui::Key::Escape);
    h.state_mut().select_underlay(id);
    h.state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let read =
        read_dxf_underlay(&std::fs::read(output).unwrap(), DxfImportOptions::new(None)).unwrap();
    check(&read.lines, &UnderlayEdits::default(), "DXF", result);
    if both_corners {
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo + 1);
        assert_eq!(h.state().canonical_digest(), first);
        current(h.state(), "undo second cut", &[&open]);
    }
    h.state_mut().undo();
    assert_eq!(h.state().undo_step_count(), undo);
    assert_eq!(h.state().canonical_digest(), before);
    current(h.state(), "undo first cut", &[&closed]);
    assert_eq!(std::fs::read_to_string(source).unwrap(), dxf);
    eprintln!("A2/A3 unchanged, stepwise undo OK");
}

#[test]
fn trim_lwpolyline_bulge_previews_middle_and_keeps_two_exact_arcs_in_dxf() {
    use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
    use ketchup_model::underlay::UnderlayLines;
    use ketchup_model::underlay::by_layer::{COLOR, WEIGHT};
    use ketchup_model::underlay::edits::UnderlayEdits;
    use ketchup_model::underlay::linetypes::ObjectLinetype;
    use ketchup_model::underlay::object_query::ObjectIndex;

    let patterns = |lines: &UnderlayLines, edits: &UnderlayEdits, stage: &str| {
        let objects = lines.objects();
        let index = ObjectIndex::new(lines);
        let mut result = Vec::new();
        for (i, o) in objects.objects.iter().enumerate() {
            if o.removed || objects.layer_name(o) != "rim" {
                continue;
            }
            let id = i as u32;
            let lt = edits
                .linetyped_objects
                .get(&id)
                .or_else(|| lines.read_linetype(id));
            let style = lines.style(index.own_polyline_styles(id)[0]);
            eprintln!("{stage} {} {lt:?} mm={:?}", o.kind.name(), style.pattern_mm);
            result.push((lt.cloned(), style.pattern_mm.clone()));
        }
        result
    };
    let mut mismatches = Vec::new();
    for bulge in [1, -1] {
        let side = -f64::from(bulge);
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
             0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n\
             0\nLTYPE\n2\nDASHED\n70\n0\n72\n65\n73\n2\n40\n15\n49\n10\n74\n0\n49\n-5\n74\n0\n0\nENDTAB\n\
             0\nTABLE\n2\nLAYER\n70\n2\n\
             0\nLAYER\n5\n21\n2\nrim\n70\n0\n62\n3\n370\n50\n6\nCONTINUOUS\n\
             0\nLAYER\n5\n22\n2\naxis\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n\
             0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nrim\n62\n1\n370\n35\n6\nDASHED\n48\n2\n100\nAcDbPolyline\n90\n3\n70\n0\n\
             10\n0\n20\n0\n42\n{bulge}\n10\n100\n20\n0\n10\n250\n20\n0\n\
             0\nLINE\n5\nA2\n100\nAcDbEntity\n8\naxis\n100\nAcDbLine\n10\n20\n20\n-60\n11\n20\n21\n60\n\
             0\nLINE\n5\nA3\n100\nAcDbEntity\n8\naxis\n100\nAcDbLine\n10\n80\n20\n-60\n11\n80\n21\n60\n\
             0\nENDSEC\n0\nEOF\n"
        );
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("bulge.dxf");
        let output = dir.path().join("cut.dxf");
        std::fs::write(&source, &dxf).unwrap();
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, &source)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        let mut h = shell_of(app);
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        let id = h.state().document.current().underlays().next().unwrap().id;
        let current_patterns = |app: &KetchupApp, stage: &str| {
            let snapshot = app.document.current();
            let u = snapshot.underlay(id).unwrap();
            patterns(&app.cached_underlay_lines(u).unwrap(), &u.edits, stage)
        };
        assert!(
            h.state()
                .document
                .current()
                .underlay(id)
                .unwrap()
                .edits
                .linetyped_objects
                .is_empty()
        );
        eprintln!("42={bulge}: source DASHED 10/-5, 48=2");
        let original = current_patterns(h.state(), "import");
        assert_eq!(original.len(), 1);
        assert_eq!(original[0].1, [20., -10.]);
        h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
        for x in [20., 80.] {
            click(&mut h, Vec3::new(x, 0., 0.));
        }
        assert_eq!(h.state().gesture.trim_boundaries.len(), 2);
        press(&mut h, egui::Key::Enter);
        let apex = h
            .state()
            .viewport_position(Vec3::new(50., side * 50., 0.))
            .unwrap();
        h.input_mut().events.push(egui::Event::PointerMoved(apex));
        h.step();
        let red: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::RED => {
                    Some(*points)
                }
                _ => None,
            })
            .collect();
        assert!(red.len() > 1, "bulge {bulge}: {red:?}");
        // Only the middle arc, from x=20 to x=80 via the apex, may be red.
        for (i, segment) in red.iter().enumerate() {
            for (j, point) in segment.iter().enumerate() {
                let a = (2. * (i + j) as f64 / red.len() as f64 - 1.) * 0.6_f64.asin();
                let world = Vec3::new(50. + 50. * a.sin(), side * 50. * a.cos(), 0.);
                let expected = h.state().viewport_position(world).unwrap();
                assert!(
                    point.distance(expected) < 0.1,
                    "42={bulge} segment {i}/{j}: expected {expected:?} at {world:?}, apex={apex:?}, red={red:?}"
                );
            }
        }
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos: apex,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        let y = side * 40.;
        let check_arcs = |arcs: &[&DrawnShape]| {
            assert_eq!(arcs.len(), 2);
            for (mut a, mut b) in [([0., 0.], [20., y]), ([80., y], [100., 0.])] {
                if bulge < 0 {
                    std::mem::swap(&mut a, &mut b);
                }
                assert!(
                    arcs.iter().any(|arc| {
                        let DrawnShape::Arc {
                            center_mm,
                            radius_mm,
                            start_deg,
                            end_deg,
                        } = arc
                        else {
                            return false;
                        };
                        let at = |deg: f64| {
                            let (s, c) = deg.to_radians().sin_cos();
                            [center_mm[0] + radius_mm * c, center_mm[1] + radius_mm * s]
                        };
                        near(*center_mm, [50., 0.])
                            && (radius_mm - 50.).abs() < 1e-8
                            && near(at(*start_deg), a)
                            && near(at(*end_deg), b)
                    }),
                    "bulge {bulge}: expected CCW {a:?} to {b:?}, got {arcs:?}"
                );
            }
        };
        let cut = current_patterns(h.state(), "trim");
        let kept = drawn_shapes(&h);
        assert_eq!(kept.len(), 3);
        assert!(kept.iter().all(|(layer, _)| layer == "rim"));
        check_arcs(
            &kept
                .iter()
                .map(|(_, shape)| shape)
                .filter(|s| matches!(s, DrawnShape::Arc { .. }))
                .collect::<Vec<_>>(),
        );
        assert!(kept.iter().any(|(_, s)| matches!(s, DrawnShape::Polyline { points_mm, closed: false } if points_mm.as_slice() == [[100., 0.], [250., 0.]])));
        press(&mut h, egui::Key::Escape);
        h.state_mut().select_underlay(id);
        h.state_mut()
            .dispatch_command(AppCommand::ExportUnderlayDxf);
        let bytes = std::fs::read(output).unwrap_or_else(|_| panic!("{}", h.state().digest));
        let read = read_dxf_underlay(&bytes, DxfImportOptions::new(None)).unwrap();
        let index = ObjectIndex::new(&read.lines);
        let objects = read.lines.objects();
        assert_eq!(objects.objects.len(), 5);
        let mut arcs = Vec::new();
        let mut axes = Vec::new();
        let mut straight = Vec::new();
        for (i, o) in objects.objects.iter().enumerate() {
            let i = i as u32;
            let inherited = objects.read_by_layer(i) & (COLOR | WEIGHT);
            if objects.layer_name(o) == "rim" {
                let layer = objects.layer_style(o.layer).unwrap();
                assert_eq!((layer.color, layer.weight_hmm), (Some([0, 255, 0]), 50));
                let style = read.lines.style(index.own_polyline_styles(i)[0]);
                eprintln!(
                    "42={bulge}: DXF rim {} color={:?} weight_hmm={} inherited={inherited}",
                    o.kind.name(),
                    style.color,
                    style.weight_hmm
                );
                assert_eq!(inherited, 0);
                assert_eq!((style.color, style.weight_hmm), (Some([255, 0, 0]), 35));
            }
            match (objects.layer_name(o), o.kind.name()) {
                ("rim", "ARC") => arcs.push(read.lines.read_arc(i).unwrap()),
                ("rim", "LINE") => straight.push(index.own_polylines(i)[0]),
                ("axis", "LINE") => {
                    assert_eq!(inherited, COLOR | WEIGHT);
                    axes.push((o.handle, index.own_polylines(i)[0]));
                }
                other => panic!("unexpected DXF object {other:?}"),
            }
        }
        check_arcs(&arcs.iter().collect::<Vec<_>>());
        assert_eq!(straight.len(), 1);
        assert_eq!(straight[0], [[100., 0.], [250., 0.]]);
        for (handle, x) in [(0xA2, 20.), (0xA3, 80.)] {
            assert!(
                axes.iter()
                    .any(|(h, run)| *h == handle && *run == [[x, -60.], [x, 60.]])
            );
        }
        let reopened = patterns(&read.lines, &UnderlayEdits::default(), "DXF");
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(current_patterns(h.state(), "undo"), original);
        let expected = (
            Some(ObjectLinetype {
                name: Some("DASHED".into()),
                scale: 2.,
            }),
            original[0].1.clone(),
        );
        for (stage, actual, count) in [
            ("import", original, 1),
            ("trim", cut, 3),
            ("DXF", reopened, 3),
        ] {
            if actual != vec![expected.clone(); count] {
                mismatches.push((bulge, stage, actual));
            }
        }
        assert_eq!(std::fs::read_to_string(source).unwrap(), dxf);
        eprintln!(
            "42={bulge}: red={} segments, cut y={y}, DXF rim {arcs:?} {straight:?}, axis {axes:?}, undo OK",
            red.len()
        );
    }
    assert!(
        mismatches.is_empty(),
        "expected DASHED scale 2, 20/-10 mm: {mismatches:?}"
    );
}

#[test]
fn trim_line_at_selected_lwpolyline_bulge_keeps_exact_crossings_in_dxf() {
    use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
    use ketchup_model::underlay::object_query::ObjectIndex;

    for bulge in [1, -1] {
        let y = -40. * f64::from(bulge);
        let rim = format!(
            "0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nrim\n100\nAcDbPolyline\n90\n3\n70\n0\n\
             10\n0\n20\n0\n42\n{bulge}\n10\n100\n20\n0\n10\n250\n20\n0\n"
        );
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n{rim}\
             0\nLINE\n5\nA2\n100\nAcDbEntity\n8\naxis\n100\nAcDbLine\n10\n-30\n20\n{y}\n11\n130\n21\n{y}\n\
             0\nENDSEC\n0\nEOF\n"
        );
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("boundary.dxf");
        let output = dir.path().join("cut.dxf");
        std::fs::write(&source, &dxf).unwrap();
        let dialogs = dialogs::ScriptedFileDialogs::new()
            .queue_import(ImportFormat::Dxf, &source)
            .queue_export(&output);
        let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
            .with_dialogs(Box::new(dialogs));
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
        let mut h = shell_of(app);
        let before = h.state().canonical_digest();
        let undo = h.state().undo_step_count();
        let id = h.state().document.current().underlays().next().unwrap().id;
        h.state_mut().dispatch_command(AppCommand::TrimUnderlayLine);
        click(&mut h, Vec3::new(50., -50. * f64::from(bulge), 0.));
        assert_eq!(h.state().gesture.trim_boundaries.len(), 1);
        assert!(h.state().gesture.trim_boundaries.contains(&(id, 0)));
        press(&mut h, egui::Key::Enter);

        let [left, at, right] =
            [20., 50., 80.].map(|x| h.state().viewport_position(Vec3::new(x, y, 0.)).unwrap());
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.step();
        let mut red = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::RED => {
                Some(*points)
            }
            _ => None,
        });
        let [a, b] = red.next().expect("missing trim preview");
        assert!(red.next().is_none());
        assert!(
            a.distance(left) < 0.01 && b.distance(right) < 0.01,
            "42={bulge}: {a:?}..{b:?}, expected {left:?}..{right:?}"
        );
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(h.state().undo_step_count(), undo);
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        assert_eq!(
            h.state().undo_step_count(),
            undo + 1,
            "{}",
            h.state().digest
        );
        press(&mut h, egui::Key::Escape);
        h.state_mut().select_underlay(id);
        h.state_mut()
            .dispatch_command(AppCommand::ExportUnderlayDxf);
        let written =
            std::fs::read_to_string(output).unwrap_or_else(|_| panic!("{}", h.state().digest));
        assert!(written.contains(&rim), "boundary changed: {written}");
        let read = read_dxf_underlay(written.as_bytes(), DxfImportOptions::new(None)).unwrap();
        let index = ObjectIndex::new(&read.lines);
        let objects = read.lines.objects();
        assert_eq!(objects.objects.len(), 3);
        let mut axes = Vec::new();
        for (i, o) in objects.objects.iter().enumerate() {
            match (objects.layer_name(o), o.kind.name()) {
                ("rim", "LWPOLYLINE") => assert_eq!(o.handle, 0xA1),
                ("axis", "LINE") => axes.push(index.own_polylines(i as u32)[0]),
                other => panic!("unexpected DXF object {other:?}"),
            }
        }
        assert_eq!(axes.len(), 2);
        for (start, end) in [(-30., 20.), (80., 130.)] {
            assert!(
                axes.iter()
                    .any(|r| r.len() == 2 && near(r[0], [start, y]) && near(r[1], [end, y])),
                "42={bulge}: {axes:?}"
            );
        }
        h.state_mut().undo();
        assert_eq!(h.state().undo_step_count(), undo);
        assert_eq!(h.state().canonical_digest(), before);
        assert_eq!(std::fs::read_to_string(source).unwrap(), dxf);
        eprintln!(
            "42={bulge}: preview x=20..80 y={y}, DXF axis {axes:?}, rim A1 unchanged, undo OK"
        );
    }
}

/// The wall clicked and deleted is left out of the DXF; the axes and original file stay intact.
#[test]
fn tools_export_drawing_writes_the_edited_drawing_as_dxf() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nLINE\n5\nA2\n8\naxes\n10\n40\n20\n120\n11\n240\n21\n120\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    std::fs::write(&source, PLAN).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output)
        .queue_export(directory.path().join("edited.dwg"));
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);

    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Delete);
    assert!(
        harness
            .state()
            .command_enabled(AppCommand::ExportUnderlayDxf)
    );
    let digest = harness.state().canonical_digest();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);

    let app = harness.state();
    assert!(app.digest.contains("edited.dxf"), "{}", app.digest);
    assert_eq!(app.canonical_digest(), digest, "exporting changes nothing");
    assert_eq!(std::fs::read_to_string(&source).unwrap(), PLAN);
    let written = std::fs::read_to_string(&output).unwrap();
    assert!(!written.contains("5\nA1\n"), "{written}");
    assert!(written.contains("0\nLINE\n5\nA2\n8\naxes\n"), "{written}");
    let again = ketchup_model::import::read_dxf_underlay(
        written.as_bytes(),
        ketchup_model::import::DxfImportOptions::new(None),
    )
    .unwrap();
    assert_eq!(again.lines.segment_count(), 1);
    assert!(
        !app.digest.contains(ketchup_dwg::WRITTEN_VERSION),
        "{}",
        app.digest
    );

    // A DWG is written in the one version Kečup writes, and the window says which
    // (review 2026-10-31 P3).
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDwg);
    let app = harness.state();
    assert!(app.digest.contains("edited.dwg"), "{}", app.digest);
    assert!(
        app.digest.contains(ketchup_dwg::WRITTEN_VERSION),
        "{}",
        app.digest
    );
}

/// Review 2026-11-04 r19 CD-160: a drawing read without a move passed no offset to the
/// export, so far points the file gained since moved its lines by their new median and
/// the export was refused as read differently.
#[test]
fn a_drawing_read_unmoved_is_written_back_though_the_file_gained_far_points() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nLINE\n5\nA2\n8\naxes\n10\n40\n20\n120\n11\n240\n21\n120\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    std::fs::write(&source, format!("{PLAN}0\nENDSEC\n0\nEOF\n")).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Delete);
    // Five kilometres away, added in another program: half the points, so the median.
    let far: String = (1..=4)
        .map(|handle| format!("0\nPOINT\n5\nB{handle}\n8\nsurvey\n10\n5000000\n20\n0\n"))
        .collect();
    std::fs::write(&source, format!("{PLAN}{far}0\nENDSEC\n0\nEOF\n")).unwrap();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let app = harness.state();
    let written =
        std::fs::read_to_string(&output).unwrap_or_else(|error| panic!("{error}: {}", app.digest));
    assert!(!written.contains("5\nA1\n"), "{written}");
    assert!(written.contains("0\nLINE\n5\nA2\n"), "{written}");
    assert!(written.contains("0\nPOINT\n5\nB1\n"), "{written}");
}

/// Review 2026-11-04 r19 CD-163: an export refused as the entity of an edited object
/// changed in the file since said neither which nor what to do but import again, which
/// loses every edit. The window names the object and its handle, and Tools > Discard the
/// refused drawing edit lets that edit alone go; the other edits are written.
#[test]
fn an_edit_refused_by_the_file_is_discarded_alone_and_the_others_written() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nLINE\n5\nA2\n8\naxes\n10\n40\n20\n120\n11\n240\n21\n120\n",
        "0\nLINE\n5\nA3\n8\naxes\n10\n40\n20\n200\n11\n240\n21\n200\n",
        "0\nLINE\n5\nA4\n8\naxes\n10\n40\n20\n300\n11\n240\n21\n300\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    std::fs::write(&source, PLAN).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output)
        .queue_export(&output);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Delete);
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    press(&mut harness, egui::Key::Delete);
    let undo = harness.state().undo_step_count();
    assert!(
        !harness
            .state()
            .command_enabled(AppCommand::DiscardRefusedUnderlayEdit)
    );
    // The wall taken out was moved in another program since.
    let moved = PLAN.replace(
        "10\n40\n20\n20\n11\n240\n21\n20\n",
        "10\n40\n20\n60\n11\n240\n21\n60\n",
    );
    std::fs::write(&source, &moved).unwrap();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let app = harness.state();
    assert!(!output.exists(), "{}", app.digest);
    for named in ["A1", "LINE", "undo", "40, 20", "40, 60"] {
        assert!(app.digest.contains(named), "{named}: {}", app.digest);
    }
    let command = app.catalog.text("tool-discard-refused-underlay-edit");
    assert!(app.digest.contains(&command), "{}", app.digest);
    assert!(app.command_enabled(AppCommand::DiscardRefusedUnderlayEdit));

    harness
        .state_mut()
        .dispatch_command(AppCommand::DiscardRefusedUnderlayEdit);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(!app.command_enabled(AppCommand::DiscardRefusedUnderlayEdit));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let app = harness.state();
    let written =
        std::fs::read_to_string(&output).unwrap_or_else(|error| panic!("{error}: {}", app.digest));
    assert!(
        written.contains("0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n60\n"),
        "the wall as the file has it: {written}"
    );
    assert!(
        !written.contains("5\nA2\n"),
        "the axes still taken out: {written}"
    );
}

/// Review 2026-11-06 P3: an edit refused in one document stayed refused after another
/// was opened, whose underlay ids start at 1 again, so Discard the refused drawing edit
/// stayed on and would undo an edit of that one; its drawing stayed the source too.
#[test]
fn a_refused_edit_and_the_source_go_with_their_document() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nLINE\n5\nA2\n8\naxes\n10\n40\n20\n120\n11\n240\n21\n120\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    let other = directory.path().join("other.ketchup");
    assert!(KetchupApp::new().save_document_to(&other));
    std::fs::write(&source, PLAN).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Delete);
    let moved = PLAN.replace(
        "10\n40\n20\n20\n11\n240\n21\n20\n",
        "10\n40\n20\n60\n11\n240\n21\n60\n",
    );
    std::fs::write(&source, moved).unwrap();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let app = harness.state_mut();
    assert!(
        app.command_enabled(AppCommand::DiscardRefusedUnderlayEdit),
        "{}",
        app.digest
    );

    assert!(app.open_document_from(&other), "{}", app.digest);
    assert!(!app.command_enabled(AppCommand::DiscardRefusedUnderlayEdit));
    assert!(app.file.activity.underlay.sources.is_empty());
}

/// Review 2026-10-29 SEC-60: in the window the drawing is written back on a thread while
/// the file activity indication shows, so the window keeps painting; stopped, it keeps
/// the file the user chose to replace. Given again, the export replaces it.
#[test]
fn the_window_writes_a_drawing_back_on_a_thread_that_cancelling_stops() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nLINE\n5\nA2\n8\naxes\n10\n40\n20\n120\n11\n240\n21\n120\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    std::fs::write(&source, PLAN).unwrap();
    std::fs::write(&output, "kept").unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output)
        .queue_export(&output)
        .queue_export(&output);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Delete);

    // Given in a frame, as the menu gives it.
    let export = |harness: &mut Harness<'_, KetchupApp>| {
        let context = harness.ctx.clone();
        let app = harness.state_mut();
        app.file.activity.context = Some(context);
        app.dispatch_command(AppCommand::ExportUnderlayDxf);
        assert!(app.file.activity.underlay.exporting.is_some());
        assert!(app.file_activity_label().is_some());
    };
    // Closing the window stops it in the frame it is asked, before the drawing comes back.
    export(&mut harness);
    harness
        .input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    harness.step();
    if harness.state().file.activity.underlay.exporting.is_none() {
        // Stopped before the drawing took the place of the file, or it was already
        // written and taken back in the same frame.
        let app = harness.state();
        let kept = std::fs::read_to_string(&output).unwrap() == "kept";
        if kept {
            assert_eq!(app.digest, app.catalog.text("digest-cancelled"));
        } else {
            assert!(app.digest.contains("edited.dxf"), "{}", app.digest);
            std::fs::write(&output, "kept").unwrap();
        }
    } else {
        // Review 2026-11-01 CD-107: the drawing was already taking the place of the file
        // on the thread; the close does not claim to have stopped it, and it is reported
        // as written.
        crate::tests::shell::step_until(
            &mut harness,
            Duration::from_secs(60),
            "the drawing taking the place of the file was not reported",
            |app| app.file.activity.underlay.exporting.is_none(),
        );
        assert!(harness.state().digest.contains("edited.dxf"));
        assert_ne!(std::fs::read_to_string(&output).unwrap(), "kept");
        std::fs::write(&output, "kept").unwrap();
    }
    // A cancel before it takes the place of the file leaves every file as it was.
    let gate = crate::app::underlay_export::PublishGate::default();
    assert!(gate.cancel());
    let other = directory.path().join("other.dxf");
    let app = harness.state_mut();
    let id = app.selected_underlay().expect("the drawing picked");
    assert!(matches!(
        app.export_underlay_unless_cancelled(id, &other, &gate),
        Err(crate::app::underlay_export::UnderlayExportError::Cancelled)
    ));
    assert!(!other.exists());
    // The unsaved work keeps the window open.
    harness.state_mut().close_guard.pending = false;

    export(&mut harness);
    crate::tests::shell::step_until(
        &mut harness,
        Duration::from_secs(60),
        "the drawing was not written back",
        |app| app.file.activity.underlay.exporting.is_none(),
    );
    let app = harness.state();
    assert!(app.digest.contains("edited.dxf"), "{}", app.digest);
    let written = std::fs::read_to_string(&output).unwrap();
    assert!(!written.contains("5\nA1\n"), "{written}");
    assert!(written.contains("0\nLINE\n5\nA2\n8\naxes\n"), "{written}");
    assert_eq!(std::fs::read_to_string(&source).unwrap(), PLAN);

    // Review 2026-11-01 CD-107: the drawing takes the place of the file on the thread
    // (written, synced and renamed), not in a window's frame that takes it back: no frame
    // runs here until the outcome has come.
    let fresh = directory.path().join("fresh.dxf");
    let app = harness.state();
    let id = app.selected_underlay().expect("the drawing picked");
    let started = app
        .start_client_underlay_export(id, None, &fresh, None, &harness.ctx)
        .unwrap_or_else(|error| panic!("{error}"));
    let outcome = started
        .receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("the drawing was not written back");
    if let Err(error) = outcome {
        panic!("{error}");
    }
    assert!(fresh.exists());
}

/// Review 2026-11-01 CD-107: a cancel that comes once the drawing is taking the place of
/// the file stops nothing, and says so by not claiming it; one before it, the drawing
/// replaces nothing.
#[test]
fn a_drawing_export_is_cancelled_only_before_it_takes_the_place_of_the_file() {
    use crate::app::underlay_export::PublishGate;
    let gate = PublishGate::default();
    assert!(gate.cancel());
    assert!(!gate.begin_publish());
    let gate = PublishGate::default();
    assert!(gate.begin_publish());
    assert!(!gate.cancel());
}

/// A wall moved with its floor hatch and its dimension, clicked in a headless window
/// (Shift picks the hatch and the dimension too) and exported: the DXF written draws all
/// three where they were moved to, the dimension's lines from a block of its own.
#[test]
fn a_wall_moved_with_its_hatch_and_dimension_exports_where_they_now_lie() {
    const PLAN: &str = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\n30\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n30\n0\n3\n*D1\n",
        "0\nLINE\n5\n31\n8\n0\n10\n40\n20\n100\n11\n240\n21\n100\n",
        "0\nLINE\n5\n32\n8\n0\n10\n40\n20\n30\n11\n40\n21\n110\n",
        "0\nLINE\n5\n33\n8\n0\n10\n240\n20\n30\n11\n240\n21\n110\n",
        "0\nENDBLK\n5\n34\n8\n0\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nA1\n8\nwalls\n10\n40\n20\n20\n11\n240\n21\n20\n",
        "0\nHATCH\n5\nA8\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n",
        "72\n0\n73\n1\n93\n4\n10\n100\n20\n180\n10\n180\n20\n180\n10\n180\n20\n240\n",
        "10\n100\n20\n240\n97\n0\n75\n0\n76\n1\n98\n0\n",
        "0\nDIMENSION\n5\nA9\n8\ndims\n2\n*D1\n10\n240\n20\n100\n30\n0\n11\n140\n21\n110\n31\n0\n",
        "70\n33\n42\n200\n13\n40\n23\n30\n33\n0\n14\n240\n24\n30\n34\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    let output = directory.path().join("edited.dxf");
    std::fs::write(&source, PLAN).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_import(ImportFormat::Dxf, &source)
        .queue_export(&output);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    let undo = harness.state().undo_step_count();

    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    shift_click(&mut harness, Vec3::new(140.0, 210.0, 0.0));
    shift_click(&mut harness, Vec3::new(140.0, 100.0, 0.0));
    assert_eq!(picked(&harness), 3, "{}", harness.state().digest);
    // From the wall's end onto the box's top corner: in plan by (-140, 40).
    harness.state_mut().dispatch_command(AppCommand::Move);
    click(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click(&mut harness, Vec3::new(100.0, 60.0, 20.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(!end_at(&mut harness, [40.0, 20.0]), "the wall moved");
    assert!(end_at(&mut harness, [100.0, 140.0]), "the dimension moved");

    harness.state_mut().dispatch_command(AppCommand::Select);
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExportUnderlayDxf);
    let app = harness.state();
    assert!(app.digest.contains("edited.dxf"), "{}", app.digest);
    let written = std::fs::read_to_string(&output).unwrap();
    let again = ketchup_model::import::read_dxf_underlay(
        written.as_bytes(),
        ketchup_model::import::DxfImportOptions::new(None),
    )
    .unwrap();
    let layer = |name: &str| {
        let at = again.layers.iter().position(|layer| layer == name).unwrap();
        &again.lines.layers()[at]
    };
    let ends = |name: &str| {
        let mut ends = layer(name)
            .polylines()
            .flat_map(|polyline| [polyline[0], polyline[polyline.len() - 1]])
            .map(|[x, y]| [x.round(), y.round()])
            .collect::<Vec<_>>();
        ends.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ends
    };
    assert_eq!(ends("walls"), [[-100.0, 60.0], [100.0, 60.0]], "{written}");
    assert_eq!(
        ends("dims"),
        [
            [-100.0, 70.0],
            [-100.0, 140.0],
            [-100.0, 150.0],
            [100.0, 70.0],
            [100.0, 140.0],
            [100.0, 150.0]
        ],
        "{written}"
    );
    let floor = layer("floor").fills();
    assert_eq!(floor.len(), 1);
    assert!(floor[0].contains([0.0, 250.0]) && !floor[0].contains([140.0, 210.0]));
}

/// A room with a column in it (two closed polylines) and a solid hatch with no boundary.
const ROOM_AND_FLOOR: &str = concat!(
    "0\nLWPOLYLINE\n8\nrooms\n90\n4\n70\n1\n",
    "10\n200\n20\n160\n10\n290\n20\n160\n10\n290\n20\n280\n10\n200\n20\n280\n",
    "0\nLWPOLYLINE\n8\nrooms\n90\n4\n70\n1\n",
    "10\n230\n20\n200\n10\n250\n20\n200\n10\n250\n20\n220\n10\n230\n20\n220\n",
    "0\nHATCH\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n",
    "72\n0\n73\n1\n93\n4\n10\n100\n20\n180\n10\n180\n20\n180\n10\n180\n20\n240\n",
    "10\n100\n20\n240\n97\n0\n75\n0\n76\n1\n98\n0\n",
);
const IN_ROOM: Vec3 = Vec3::new(215.0, 260.0, 0.0);
const IN_FLOOR: Vec3 = Vec3::new(140.0, 210.0, 0.0);

fn pull_up(harness: &mut Harness<'_, KetchupApp>, height: &str, at: Vec3) {
    harness.state_mut().value_box.input = height.to_owned();
    click(harness, at);
    // A click before the regions are found pulls the area up on a later frame.
    crate::tests::shell::step_until(
        harness,
        std::time::Duration::from_secs(60),
        "the regions of the click were never found",
        |app| app.solid_tools.area_click_awaits_regions.is_none(),
    );
}

/// Steps until a change of a drawing waiting for the regions of the areas that follow it,
/// pushed out of those kept by other tests, is made.
fn awaited(harness: &mut Harness<'_, KetchupApp>) {
    crate::tests::shell::step_until(
        harness,
        std::time::Duration::from_secs(60),
        "the regions of the change were never found",
        |app| app.solid_tools.drawing_edit_awaits_regions.is_none(),
    );
}

fn program_source(harness: &Harness<'_, KetchupApp>) -> String {
    harness
        .state()
        .document
        .current_rule_program()
        .map(|program| program.source.clone())
        .unwrap_or_default()
}

/// 2D-4: Tools > Pull drawing area up next to a part of the window's own: a click inside
/// the room pulls it up the typed height as a part with the column cut through, a click
/// in the hatch pulls the hatch up; one Undo step each, and a click on nothing closed, or
/// with no height, changes nothing.
#[test]
fn a_clicked_closed_area_of_a_drawing_is_pulled_up_into_a_part() {
    let mut harness = shell_of(imported_with(ROOM_AND_FLOOR));
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    assert_eq!(harness.state().active_tool, ActiveTool::ExtrudeUnderlayArea);

    pull_up(&mut harness, "300", IN_ROOM);
    pull_up(&mut harness, "50", IN_FLOOR);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert!(app.digest.contains("AREA_2"), "{}", app.digest);
    let snapshot = app.document.current();
    let features = |name: &str| {
        let definition = snapshot
            .definitions()
            .find(|definition| definition.name() == name)
            .unwrap_or_else(|| panic!("no part {name}"));
        assert_eq!(
            snapshot
                .occurrences()
                .filter(|occurrence| occurrence.definition_id() == definition.id())
                .count(),
            1
        );
        snapshot
            .features()
            .filter(|feature| feature.definition_id() == definition.id())
            .map(|feature| (definition.id(), feature.id(), feature.kind().clone()))
            .collect::<Vec<_>>()
    };
    let room = features("AREA_1");
    let heights = |features: &[(DefinitionId, FeatureId, FeatureKind)]| {
        features
            .iter()
            .filter_map(|(_, _, kind)| match kind {
                FeatureKind::Pad(PadSpec {
                    extent: FeatureExtent::Blind(height),
                    ..
                }) => Some(height.millimetres()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        heights(&room),
        [300.0, 302.0],
        "the room, the column's tool"
    );
    let (definition, cut, _) = room
        .iter()
        .find(|(_, _, kind)| matches!(kind, FeatureKind::Boolean { .. }))
        .cloned()
        .expect("the column is cut out");
    assert!(
        ExactBRepGraph::from_snapshot(&snapshot, definition, cut).is_ok(),
        "the room with the column cut out builds"
    );
    assert_eq!(heights(&features("AREA_2")), [50.0]);
    assert!(program_source(&harness).is_empty(), "no program was made");

    pull_up(&mut harness, "300", Vec3::new(20.0, -100.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo + 2);
    assert!(
        harness.state().digest.contains("closed area"),
        "{}",
        harness.state().digest
    );
    pull_up(&mut harness, "", IN_ROOM);
    assert_eq!(harness.state().undo_step_count(), undo + 2);

    harness.state_mut().undo();
    harness.state_mut().undo();
    assert_eq!(harness.state().canonical_digest(), digest);
}

/// Review 2026-10-29 UO-69: a plan raised off the ground (a floor above the first) was no
/// plan to the window: its lines gave no snap and Pull area found nothing in it. Seen at an
/// angle, the pointer snaps to its corner where it lies and a click inside its room pulls
/// the room up, the click met in the plan's own plane.
#[test]
fn a_plan_raised_off_the_ground_snaps_and_is_pulled_up_where_it_lies() {
    use ketchup_model::underlay::view::{UnderlayView, ViewPlane, plan_underlay_view};
    let height = 150.0;
    let mut harness = shell_of(imported_with(ROOM_AND_FLOOR));
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    let view = UnderlayView {
        plane: ViewPlane::Top,
        at_mm: height,
    };
    let batch = plan_underlay_view(&harness.state().document.current(), id, view).unwrap();
    harness
        .state_mut()
        .apply_batch_with_work_recovery(&batch)
        .unwrap();
    harness.state_mut().dispatch_command(AppCommand::ViewIso);
    harness.step();

    let corner = Vec3::new(290.0, 280.0, height);
    point(&mut harness, corner);
    let snapped = harness
        .state()
        .hover
        .snap
        .as_ref()
        .map(|snap| snap.position_mm);
    assert_eq!(snapped, Some(corner), "the raised room's corner is snapped");

    let undo = harness.state().undo_step_count();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", Vec3::new(IN_ROOM.x, IN_ROOM.y, height));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("AREA_1"), "{}", app.digest);
    // Review 2026-10-31 UO-82: the part of its own stands on the raised plan, not on the
    // ground under it.
    let occurrence = app
        .document
        .current()
        .occurrences()
        .find(|occurrence| occurrence.name() == "AREA_1")
        .expect("the room is pulled up")
        .id();
    let root = InstancePath::root(occurrence);
    let [low, high] = app.rotation_bounds_for(&|path| *path == root).unwrap();
    assert!(
        (low.z - height).abs() < 1e-6 && (high.z - height - 300.0).abs() < 1e-6,
        "{low:?} .. {high:?}"
    );

    // Review 2026-10-31 UI-80: the drawing tools draw into the raised plan where it lies.
    // Before, drawing into it was refused, and raising a plan being drawn into sent the
    // tools back to the model unsaid.
    let app = harness.state_mut();
    app.select_whole_underlay(id);
    app.dispatch_command(AppCommand::DrawIntoUnderlay);
    assert!(app.underlay_draw_target().is_some(), "{}", app.digest);
    let definitions = app.document.current().definitions().count();
    let [from, to] = [IN_ROOM, IN_FLOOR].map(|point| Vec3::new(point.x, point.y, height));
    click(&mut harness, from);
    click(&mut harness, to);
    press(&mut harness, egui::Key::Escape);
    // The clicks land a couple of pixels off the points (`point`); met on the ground under
    // them in iso, they would lie some 100 mm away.
    let close = |a: [f64; 2], b: Vec3| (a[0] - b.x).hypot(a[1] - b.y) < 5.0;
    let shapes = drawn_shapes(&harness);
    match shapes.as_slice() {
        [(_, DrawnShape::Polyline { points_mm, .. })] => assert!(
            close(points_mm[0], from) && close(points_mm[1], to),
            "{points_mm:?}"
        ),
        other => panic!("{other:?}"),
    }

    // Stood up as a view by the AI meanwhile, it is drawn into no more: said at the next
    // shape, which goes nowhere, and drawing into it does not come back unasked once it
    // lies as a plan again.
    let stand = |harness: &mut Harness<'_, KetchupApp>, plane: ViewPlane| {
        let view = UnderlayView { plane, at_mm: 0.0 };
        let batch = plan_underlay_view(&harness.state().document.current(), id, view).unwrap();
        harness
            .state_mut()
            .apply_batch_with_work_recovery(&batch)
            .unwrap();
    };
    stand(&mut harness, ViewPlane::Front);
    let undo = harness.state().undo_step_count();
    harness.state_mut().dispatch_command(AppCommand::Line);
    click(&mut harness, Vec3::new(IN_ROOM.x, 0.0, IN_ROOM.y));
    click(&mut harness, Vec3::new(IN_FLOOR.x, 0.0, IN_FLOOR.y));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert_eq!(app.document.current().definitions().count(), definitions);
    assert!(
        app.gesture.underlay_draw.is_none(),
        "{:?} {}",
        app.active_tool,
        app.digest
    );
    assert!(
        app.digest.contains("drawing into it ended"),
        "{}",
        app.digest
    );
    press(&mut harness, egui::Key::Escape);
    stand(&mut harness, ViewPlane::Top);
    assert_eq!(harness.state().underlay_draw_target(), None);
}

/// A part pulled up by hand goes into the opened group, as what is drawn by hand does; one
/// an MCP client pulls stays beside the groups, where the client can change it.
#[test]
fn an_area_pulled_by_hand_goes_into_the_opened_group_and_a_clients_does_not() {
    let mut harness = shell_of(imported_with(ROOM_AND_FLOOR));
    let group = GroupId(700);
    let app = harness.state_mut();
    let part = app.document.current().occurrences().next().unwrap().id();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateGroup {
                id: group,
                name: "Raised".to_owned(),
                transform: Transform::from_translation(0.0, 0.0, 40.0).unwrap(),
                parent: None,
            },
            CanonicalCommand::SetOccurrenceParent {
                id: part,
                parent: Some(group),
            },
        ]))
        .unwrap();
    app.selection.edit_context = vec![EditContext::Group(group)];
    app.dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", IN_ROOM);
    let app = harness.state_mut();
    assert_eq!(app.selection.edit_context.len(), 1, "{}", app.digest);
    let underlay = app.document.current().underlays().next().unwrap().id;
    let area = app
        .underlay_area(underlay, Some([IN_ROOM.x, IN_ROOM.y]), None)
        .unwrap()
        .unwrap();
    app.pull_underlay_area(&area, 50.0, super::underlay_extrude::AreaPlace::Model)
        .unwrap();
    let snapshot = app.document.current();
    for (name, parent) in [("AREA_1", Some(group)), ("AREA_2", None)] {
        let pulled = snapshot
            .occurrences()
            .find(|occurrence| occurrence.name() == name)
            .unwrap_or_else(|| panic!("no part {name}: {}", app.digest));
        assert_eq!(pulled.parent(), parent, "{name}");
        assert_eq!(
            snapshot.world_transform_for_occurrence(pulled.id()),
            Some(Transform::identity()),
            "{name} stands on the drawing"
        );
    }
}

/// 2D-4 in a document with only the drawing: the pulled areas are written into the program
/// as `program action=from_underlay` writes them, bound to the drawing.
#[test]
fn a_pulled_area_of_a_drawing_alone_is_written_into_the_program() {
    let mut harness = shell_of(imported_alone_with(ROOM_AND_FLOOR));
    let undo = harness.state().undo_step_count();
    let digest = harness.state().canonical_digest();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", IN_ROOM);
    pull_up(&mut harness, "50", IN_FLOOR);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert!(app.digest.contains("follows the drawing"), "{}", app.digest);
    let written = program_source(&harness);
    for expected in [
        "# underlay binding ",
        "AREA_1_SOLID = extrude(\"AREA_1\", profile = AREA_1, distance = 300)",
        "(200, 160)",
        "(230, 200)",
        "AREA_2_SOLID = extrude(\"AREA_2\", profile = AREA_2, distance = 50)",
        "(100, 180)",
    ] {
        assert!(written.contains(expected), "{expected} in {written}");
    }
    assert!(harness.state().document.current().occurrences().count() >= 2);

    harness.state_mut().undo();
    harness.state_mut().undo();
    assert_eq!(harness.state().canonical_digest(), digest);
}

/// UO-67: an area pulled up on a drawing that is then stood up as the front view stands
/// with it, its height along the view's line of sight and the room upright in the XZ
/// plane; laid back into the plan it lies on the ground again. Before, it stayed on the
/// ground whatever the drawing did.
#[test]
fn a_pulled_area_stands_up_with_its_drawing() {
    use ketchup_model::underlay::view::ViewPlane;
    let mut harness = shell_of(imported_alone_with(ROOM_AND_FLOOR));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", IN_ROOM);
    let size = |harness: &Harness<'_, KetchupApp>| {
        let app = harness.state();
        let snapshot = app.document.current();
        let occurrence = snapshot
            .occurrences()
            .find(|occurrence| occurrence.name() == "AREA_1")
            .expect("the room is pulled up")
            .id();
        let root = InstancePath::root(occurrence);
        let [low, high] = app.rotation_bounds_for(&|path| *path == root).unwrap();
        (low, high - low)
    };
    let (_, lying) = size(&harness);
    assert!((lying.z - 300.0).abs() < 1e-6, "{lying:?}");
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;

    assert!(
        harness.state_mut().set_underlay_view(id, ViewPlane::Front),
        "{}",
        harness.state().digest
    );
    awaited(&mut harness);
    let (low, standing) = size(&harness);
    assert!(
        (standing.y - 300.0).abs() < 1e-6 && (standing.z - lying.y).abs() < 1e-6,
        "{standing:?}, {}",
        program_source(&harness)
    );
    // The drawing's +Z faces the viewer in front: the room is pulled towards −Y.
    assert!((low.y + 300.0).abs() < 1e-6, "{low:?}");
    assert!((low.z - 160.0).abs() < 1e-6, "{low:?}");
    let stood = "place(profile_part(\"AREA_1/outline\"";
    assert!(
        program_source(&harness).contains(stood),
        "the sketch stands too"
    );

    assert!(
        harness.state_mut().set_underlay_view(id, ViewPlane::Top),
        "{}",
        harness.state().digest
    );
    awaited(&mut harness);
    let (_, again) = size(&harness);
    assert!((again - lying).length() < 1e-6, "{again:?}");
    let source = program_source(&harness);
    assert!(!source.contains("place("), "{source}");
}

/// A closed outline below the plan whose lower edge is a saw of `teeth` teeth, 10 m wide.
fn saw(teeth: u32) -> String {
    let mut entity = format!("0\nLWPOLYLINE\n8\nwalls\n90\n{}\n70\n1\n", 2 * teeth + 3);
    let step = 10_000.0 / f64::from(teeth);
    for tooth in 0..teeth {
        let x = -5_000.0 + step * f64::from(tooth);
        entity.push_str(&format!(
            "10\n{x}\n20\n-400\n10\n{}\n20\n-390\n",
            x + step / 2.0
        ));
    }
    entity.push_str("10\n5000\n20\n-400\n10\n5000\n20\n-100\n10\n-5000\n20\n-100\n");
    entity
}

/// Review 2026-10-29 UO-63: an area refused for its size said "No closed area is there"
/// or "cannot be written (invalid_params)". The refusal is said: an outline of more
/// corners than one piece of program data holds, and a drawing of more straight pieces
/// than one region search takes.
#[test]
fn a_pulled_area_refused_for_its_size_says_why() {
    let in_saw = Vec3::new(20.0, -250.0, 0.0);
    let mut harness = shell_of(imported_alone_with(&saw(2_000)));
    let undo = harness.state().undo_step_count();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", in_saw);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert!(
        app.digest.starts_with("Nothing was pulled up")
            && app.digest.contains("corners, more than the 4000"),
        "{}",
        app.digest
    );

    // An open line of more pieces than one search takes, snaking above the plan.
    let pieces = ketchup_model::underlay::regions::MAX_REGION_SEGMENTS + 1;
    let mut snake = format!("0\nLWPOLYLINE\n8\nwalls\n90\n{}\n70\n0\n", pieces + 1);
    for vertex in 0..=pieces {
        let (row, column) = (vertex / 1_000, vertex % 1_000);
        let column = if row % 2 == 0 { column } else { 999 - column };
        snake.push_str(&format!("10\n{}\n20\n{}\n", 10 * column, 1_000 + 5 * row));
    }
    let mut harness = shell_of(imported_with(&format!("{}{snake}", saw(10))));
    let undo = harness.state().undo_step_count();
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", in_saw);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert!(
        app.digest
            .contains("straight pieces are more than the 200000"),
        "{}",
        app.digest
    );
}

/// Review 2026-10-26 UO-40: the first click of Pull area found the drawing's regions on
/// the UI thread, a second and more on a large plan. Choosing the tool starts the search
/// off it, and the click takes what it found.
#[test]
fn choosing_pull_area_finds_the_regions_off_the_ui_thread() {
    let mut harness = shell_of(imported_alone_with(&saw(37)));
    let found = |app: &KetchupApp| {
        let snapshot = app.document.current();
        let underlay = snapshot.underlays().next().unwrap();
        let lines = app.cached_underlay_lines(underlay).unwrap();
        crate::live_bridge::underlay_regions::found_ahead(&snapshot, underlay, &lines)
    };
    assert!(!found(harness.state()), "nothing was searched yet");
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the regions were not found ahead of a click",
        found,
    );
    let undo = harness.state().undo_step_count();
    pull_up(&mut harness, "300", Vec3::new(20.0, -250.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
}

/// Review 2026-10-26 UO-40, after the search ahead: a click of Pull area before the search
/// ahead was done found the regions again on the UI thread. It waits for that search and
/// pulls the area up on the frame its regions are found.
#[test]
fn a_pull_area_click_before_the_regions_are_found_waits_for_them_off_the_ui_thread() {
    let hold = crate::live_bridge::underlay_regions::HoldAhead::hold();
    let held = hold.clone();
    let guard =
        crate::tests::shell::hang_guard("the search of the regions ahead", move || held.let_go());
    // A drawing of its own: the regions another test found are kept for this one too.
    let mut harness = shell_of(imported_alone_with(&saw(41)));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    let undo = harness.state().undo_step_count();
    harness.state_mut().value_box.input = "300".to_owned();
    click(&mut harness, Vec3::new(20.0, -250.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert!(
        app.digest.starts_with("Finding the areas"),
        "{}",
        app.digest
    );
    hold.let_go();
    drop(guard);
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the waiting click never pulled the area up",
        |app| app.undo_step_count() > undo,
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(
        app.digest.starts_with("Pulled the area up"),
        "{}",
        app.digest
    );
}

/// Review 2026-10-29 UO-40: a line deleted from a drawing an area follows found the area's
/// region again on the UI thread, in the commit, once for every area, a second and more on
/// a large plan. The deletion waits for the regions found off it and is made on the frame
/// they are.
#[test]
fn a_line_deleted_from_a_drawing_an_area_follows_waits_for_its_regions_off_the_ui_thread() {
    // Lines of the room's layer of its own, one left after the deletion: the regions
    // another test found are not these, before it or after.
    let mut harness = shell_of(imported_alone_with(&format!(
        "{ROOM_AND_FLOOR}0\nLINE\n8\nrooms\n10\n13\n20\n400\n11\n113\n21\n400\n0\nLINE\n8\nrooms\n10\n13\n20\n431\n11\n113\n21\n431\n"
    )));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", IN_ROOM);
    harness.state_mut().dispatch_command(AppCommand::Select);
    let undo = harness.state().undo_step_count();
    click(&mut harness, Vec3::new(60.0, 400.0, 0.0));
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);

    let hold = crate::live_bridge::underlay_regions::HoldAhead::hold();
    let held = hold.clone();
    let guard = crate::tests::shell::hang_guard("the search of the followed regions", move || {
        held.let_go();
    });
    let searched = crate::live_bridge::underlay_regions::searches_on_this_thread();
    press(&mut harness, egui::Key::Delete);
    let app = harness.state();
    assert_eq!(
        crate::live_bridge::underlay_regions::searches_on_this_thread(),
        searched,
        "the UI thread found regions"
    );
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert!(
        app.digest.starts_with("Finding the areas"),
        "{}",
        app.digest
    );
    hold.let_go();
    drop(guard);
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the waiting deletion was never made",
        |app| app.undo_step_count() > undo,
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(
        app.digest.contains("taken out of the drawing"),
        "{}",
        app.digest
    );
    assert_eq!(
        crate::live_bridge::underlay_regions::searches_on_this_thread(),
        searched,
        "the UI thread found regions"
    );
}

/// Review 2026-10-29 UO-40: with the regions of an area that follows a drawing not found
/// yet, as after opening a document, moving the drawing with the Move tool, fitting it and
/// standing it up as a view found them on the UI thread in the commit. Each waits for them
/// found off it and is made on the frame they are.
#[test]
fn moving_fitting_or_standing_up_a_drawing_an_area_follows_waits_for_its_regions_off_the_ui_thread()
{
    use crate::transform_operation::TransformPlan;
    use ketchup_model::underlay::view::ViewPlane;
    let mut harness = shell_of(imported_alone_with(&format!(
        "{ROOM_AND_FLOOR}0\nLINE\n8\nrooms\n10\n13\n20\n470\n11\n113\n21\n470\n"
    )));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    pull_up(&mut harness, "300", IN_ROOM);
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    type Change = Box<dyn Fn(&mut KetchupApp)>;
    let changes: [(&str, Change, &str); 3] = [
        (
            "move",
            Box::new(move |app| {
                let edit = Transform::from_translation(70.0, 30.0, 0.0).unwrap();
                let plan = TransformPlan::underlay(&app.document.current(), id, edit).unwrap();
                let selection = super::underlay_snapping::underlay_reference(id, 0);
                assert!(app.commit_move_transform(plan, &selection, Vec3::new(70.0, 30.0, 0.0)));
            }),
            "Moved",
        ),
        (
            "fit",
            Box::new(move |app| {
                app.fit_underlay_in_window(
                    id,
                    [[0.0, 0.0], [1000.0, 0.0]],
                    [[-40.0, 20.0], [960.0, 20.0]],
                    false,
                );
            }),
            "Underlay placed",
        ),
        (
            "view",
            Box::new(move |app| {
                assert!(app.set_underlay_view(id, ViewPlane::Front));
            }),
            "",
        ),
    ];
    for (change, make, made) in changes {
        harness.state().forget_followed_regions();
        let hold = crate::live_bridge::underlay_regions::HoldAhead::hold();
        let held = hold.clone();
        let guard =
            crate::tests::shell::hang_guard("the search of the followed regions", move || {
                held.let_go();
            });
        let undo = harness.state().undo_step_count();
        let searched = crate::live_bridge::underlay_regions::searches_on_this_thread();
        make(harness.state_mut());
        let app = harness.state();
        assert_eq!(
            crate::live_bridge::underlay_regions::searches_on_this_thread(),
            searched,
            "{change}: the UI thread found regions"
        );
        assert_eq!(app.undo_step_count(), undo, "{change}: {}", app.digest);
        assert!(
            app.digest.starts_with("Finding the areas"),
            "{change}: {}",
            app.digest
        );
        hold.let_go();
        drop(guard);
        crate::tests::shell::step_until(
            &mut harness,
            std::time::Duration::from_secs(60),
            "the waiting change was never made",
            |app| app.undo_step_count() > undo,
        );
        let app = harness.state();
        assert_eq!(app.undo_step_count(), undo + 1, "{change}: {}", app.digest);
        assert!(app.digest.starts_with(made), "{change}: {}", app.digest);
        assert_eq!(
            crate::live_bridge::underlay_regions::searches_on_this_thread(),
            searched,
            "{change}: the UI thread found regions"
        );
    }
}

/// Review 2026-10-26 UO-40, a waiting click in a building of a plan per floor: the click
/// waited until the regions of every flat drawing were found at once, more drawings than
/// the found searches kept, so each search found pushed out another and the click waited
/// for ever.
#[test]
fn a_waiting_pull_area_click_is_pulled_up_among_more_flat_drawings_than_searches_kept() {
    let directory = tempfile::tempdir().unwrap();
    let mut dialogs = dialogs::ScriptedFileDialogs::new();
    // Drawings of their own: the regions another test found are kept for this one too.
    for teeth in 43..49 {
        let path = directory.path().join(format!("floor{teeth}.dxf"));
        std::fs::write(
            &path,
            format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                 0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
                saw(teeth)
            ),
        )
        .unwrap();
        dialogs = dialogs.queue_import(ImportFormat::Dxf, &path);
    }
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    for _ in 43..49 {
        app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    }
    let flat = app
        .document
        .current()
        .underlays()
        .filter(|underlay| underlay.lies_flat())
        .count();
    assert_eq!(flat, 6, "{}", app.action_digest());
    let mut harness = shell_of(app);
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    let undo = harness.state().undo_step_count();
    harness.state_mut().value_box.input = "300".to_owned();
    click(&mut harness, Vec3::new(20.0, -250.0, 0.0));
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the waiting click never pulled the area up",
        |app| app.solid_tools.area_click_awaits_regions.is_none(),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(
        app.digest.starts_with("Pulled the area up"),
        "{}",
        app.digest
    );
}

/// Review 2026-10-31 P3: a Pull area click waiting for the regions was pulled up after an
/// Undo too, into the document the Undo left; it is dropped, and the window says so.
#[test]
fn a_waiting_pull_area_click_is_dropped_when_the_document_changes() {
    let directory = tempfile::tempdir().unwrap();
    let mut dialogs = dialogs::ScriptedFileDialogs::new();
    // Drawings of their own, so no region of them is found yet.
    for teeth in [1901, 1902] {
        let path = directory.path().join(format!("floor{teeth}.dxf"));
        std::fs::write(
            &path,
            format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                 0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
                saw(teeth)
            ),
        )
        .unwrap();
        dialogs = dialogs.queue_import(ImportFormat::Dxf, &path);
    }
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    let mut harness = shell_of(app);
    harness
        .state_mut()
        .dispatch_command(AppCommand::ExtrudeUnderlayArea);
    harness.state_mut().value_box.input = "300".to_owned();
    click(&mut harness, Vec3::new(20.0, -250.0, 0.0));
    assert!(
        harness
            .state()
            .solid_tools
            .area_click_awaits_regions
            .is_some(),
        "the click did not wait: {}",
        harness.state().digest
    );
    // The Undo takes the second drawing out; the first, clicked, stays.
    harness.state_mut().dispatch_command(AppCommand::Undo);
    let undone = harness.state().undo_step_count();
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the waiting click was never let go",
        |app| app.solid_tools.area_click_awaits_regions.is_none(),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undone, "{}", app.digest);
    assert!(app.digest.contains("changed"), "{}", app.digest);
}
