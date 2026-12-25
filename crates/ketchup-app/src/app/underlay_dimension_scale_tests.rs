//! The numbers of new dimensions in a headless window: the true size of the model in a
//! drawing fitted with a scale (R1223og-AN-6), in the unit the drawing's own dimensions are
//! written in (R1223og-AN-13).
use super::underlay_snapping_tests::{imported_alone_with, imported_dxf_into};
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::dimension_value::ValueFormat;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::{Underlay, UnderlayId};

/// A circle of radius 40 about (400, 70), object 4 after the wall, its arc and two axes.
const ROUND: &str = "0\nCIRCLE\n8\nwalls\n10\n400\n20\n70\n40\n40\n";

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

fn underlay(app: &KetchupApp) -> Underlay {
    app.document.current().underlays().next().unwrap().clone()
}

/// The texts every dimension added in Kečup shows, in order.
fn shown(app: &KetchupApp) -> Vec<String> {
    (underlay(app).edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Dimension { dimension, .. } => Some(dimension.text()),
            AddedObject::Radial { dimension, .. } => Some(dimension.text()),
            AddedObject::Angular { dimension, .. } => Some(dimension.text()),
            AddedObject::Elevation { mark, .. } => Some(mark.text()),
            _ => None,
        })
        .collect()
}

/// The dimension of `first` to `second` with its line through `line`, drawn by the tool on;
/// the text it shows.
fn dimension(app: &mut KetchupApp, first: Vec3, second: Vec3, line: Vec3) -> String {
    app.dispatch_command(AppCommand::DimensionIntoUnderlay);
    app.click_underlay_dimension(first);
    app.click_underlay_dimension(second);
    assert!(app.click_underlay_dimension(line), "{}", app.digest);
    shown(app).pop().unwrap()
}

/// The plan at half its size: its wall, 200 long, over 100 of the model.
fn at_half_size() -> KetchupApp {
    let mut app = imported_alone_with(ROUND);
    let id = underlay(&app).id;
    let wall = [[40., 20.], [240., 20.]];
    app.fit_underlay(id, wall, [[40., 20.], [140., 20.]], true)
        .unwrap();
    app
}

#[test]
fn every_tool_shows_the_size_of_the_model_in_a_drawing_fitted_with_a_scale() {
    let mut h = shell_of(at_half_size());
    // The wall picked: the dimensions go on its layer.
    click_apart(&mut h, Vec3::new(90., 20., 0.));
    h.state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    for at in [[40., 20.], [140., 20.], [90., -30.]] {
        click_apart(&mut h, Vec3::new(at[0], at[1], 0.));
    }
    assert_eq!(shown(h.state()), ["100"], "{}", h.state().digest);

    h.state_mut()
        .dispatch_command(AppCommand::ContinuedDimensionIntoUnderlay);
    // The end of the arc, 25 on.
    click_apart(&mut h, Vec3::new(165., 45., 0.));
    assert_eq!(shown(h.state())[1..], ["25"], "{}", h.state().digest);

    h.state_mut()
        .dispatch_command(AppCommand::RadiusDimensionIntoUnderlay);
    click_apart(&mut h, Vec3::new(240., 45., 0.));
    click_apart(&mut h, Vec3::new(270., 45., 0.));
    assert_eq!(shown(h.state())[2..], ["R20"], "{}", h.state().digest);

    h.state_mut()
        .dispatch_command(AppCommand::ElevationMarkIntoUnderlay);
    click_apart(&mut h, Vec3::new(40., 20., 0.));
    // The end of the axis at half of 120.
    click_apart(&mut h, Vec3::new(40., 70., 0.));
    assert_eq!(shown(h.state())[3..], ["+0,050"], "{}", h.state().digest);

    h.state_mut().dispatch_command(AppCommand::Select);
    let id = underlay(h.state()).id;
    h.state_mut().select_underlay(id);
    h.state_mut()
        .selection
        .pick_underlay_objects(&[0, 1, 4], false);
    h.state_mut()
        .dispatch_command(AppCommand::QuickDimensionIntoUnderlay);
    click_apart(&mut h, Vec3::new(100., -60., 0.));
    assert_eq!(shown(h.state())[4..], ["100", "25", "55"]);
}

/// A drawing only turned stays plain, so the document stays one older versions open; one
/// fitted larger later changes the numbers drawn in Kečup with it, in the same Undo step.
#[test]
fn a_turned_drawing_keeps_plain_numbers_and_a_later_scale_changes_them() {
    let mut app = imported_alone_with("");
    let id = underlay(&app).id;
    let wall = [[40., 20.], [240., 20.]];
    let (sin, cos) = 37_f64.to_radians().sin_cos();
    let turned = [[40., 20.], [40. + 200. * cos, 20. + 200. * sin]];
    app.fit_underlay(id, wall, turned, true).unwrap();
    let at = |[x, y]: [f64; 2]| Vec3::new(x, y, 0.);
    app.dispatch_command(AppCommand::AlignedDimensionIntoUnderlay);
    for point in [turned[0], turned[1], [40., 120.]] {
        app.click_underlay_dimension(at(point));
    }
    let placed = underlay(&app);
    let [AddedObject::Dimension { dimension, .. }] = &placed.edits.added[..] else {
        panic!("{}", app.digest);
    };
    assert_eq!(dimension.style.value, ValueFormat::default());
    assert_eq!(shown(&app), ["200"]);

    let larger = [turned[0], [40. + 1000. * cos, 20. + 1000. * sin]];
    let undo = app.undo_step_count();
    app.fit_underlay(id, turned, larger, true).unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_eq!(shown(&app), ["1000"]);
    // The chain goes on in the scale of now, and after Undo in that of before.
    let onward = |app: &mut KetchupApp, by: f64| {
        app.dispatch_command(AppCommand::ContinuedDimensionIntoUnderlay);
        app.click_underlay_dimension(at([40. + by * cos, 20. + by * sin]));
        shown(app).pop().unwrap()
    };
    assert_eq!(onward(&mut app, 1300.), "300");
    app.dispatch_command(AppCommand::Select);
    app.undo();
    app.undo();
    assert_eq!(shown(&app), ["200"]);
    // From where the one undone ended, 260 along the wall.
    assert_eq!(onward(&mut app, 550.), "290");
}

/// A drawing of `dimensions`, each the length it measures and the text it shows, one above
/// the other from x = 0.
fn dimensioned(dimensions: &[(f64, &str)]) -> KetchupApp {
    let (mut blocks, mut entities) = (String::new(), String::new());
    for (at, (length, text)) in dimensions.iter().enumerate() {
        let y = at * 100;
        blocks += &format!(
            "0\nBLOCK\n8\n0\n2\n*D{at}\n70\n1\n10\n0\n20\n0\n\
             0\nLINE\n8\n0\n10\n0\n20\n{y}\n11\n{length}\n21\n{y}\n\
             0\nTEXT\n8\n0\n10\n10\n20\n{y}\n40\n5\n1\n{text}\n0\nENDBLK\n8\n0\n"
        );
        entities += &format!(
            "0\nDIMENSION\n8\ndims\n2\n*D{at}\n10\n{length}\n20\n{y}\n70\n32\n\
             13\n0\n23\n{y}\n14\n{length}\n24\n{y}\n42\n{length}\n"
        );
    }
    let dxf = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}\
         0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nwalls\n10\n0\n20\n-900\n11\n2400\n21\n-900\n\
         {entities}0\nENDSEC\n0\nEOF\n"
    );
    imported_dxf_into(
        KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false),
        &dxf,
    )
}

fn fit(app: &mut KetchupApp, id: UnderlayId, scale: f64) {
    let to = [[0., 0.], [1000. * scale, 0.]];
    app.fit_underlay(id, [[0., 0.], [1000., 0.]], to, true)
        .unwrap();
}

#[test]
fn a_new_dimension_is_written_in_the_unit_of_the_drawing() {
    let metres = [(3500., "3.50"), (1200., "1.20")];
    let detail = [
        (3500., "3500"),
        (1200., "1200"),
        // Drawn five times larger than it is.
        (1250., "250"),
    ];
    for (read, new, twice) in [
        (&metres[..], "2.40", "4.80"),
        (&[(3500., "3,500"), (1200., "1,200")][..], "2,400", "4,800"),
        (&[(3500., "350"), (1210., "121")][..], "240", "480"),
        (&detail[..], "2400", "4800"),
        (&[][..], "2400", "4800"),
    ] {
        let mut app = dimensioned(read);
        let wall = [
            Vec3::new(0., -900., 0.),
            Vec3::new(2400., -900., 0.),
            Vec3::new(1200., -1200., 0.),
        ];
        assert_eq!(dimension(&mut app, wall[0], wall[1], wall[2]), new);
        app.undo();
        let read_texts = |app: &KetchupApp| {
            let lines = app.cached_underlay_lines(&underlay(app)).unwrap();
            (0..)
                .zip(&lines.objects().objects)
                .filter(|(_, object)| object.added_by.is_none())
                .filter_map(|(id, _)| lines.linear_dimension(&underlay(app).edits, id))
                .map(|read| read.text())
                .collect::<Vec<_>>()
        };
        let id = underlay(&app).id;
        fit(&mut app, id, 2.);
        assert_eq!(
            dimension(&mut app, wall[0] * 2., wall[1] * 2., wall[2] * 2.),
            twice
        );
        // The numbers of the file stay the file's.
        let of_file = read.iter().map(|(_, text)| *text).collect::<Vec<_>>();
        assert_eq!(read_texts(&app), of_file);
    }

    // A level is in metres whatever unit the drawing is dimensioned in.
    let mut h = shell_of(dimensioned(&metres));
    h.state_mut()
        .dispatch_command(AppCommand::ElevationMarkIntoUnderlay);
    click_apart(&mut h, Vec3::new(0., 0., 0.));
    click_apart(&mut h, Vec3::new(0., 100., 0.));
    assert_eq!(shown(h.state()), ["+0,100"], "{}", h.state().digest);
}

/// A dimension that goes on from one of the drawing keeps the form of that one, a detail's
/// scale too, and counts the lengths of the model.
#[test]
fn a_dimension_continued_from_one_read_counts_as_that_one_does() {
    for (scale, reads) in [(1., "100"), (2., "200")] {
        let mut app = dimensioned(&[(1250., "250"), (1200., "1200"), (900., "900")]);
        let id = underlay(&app).id;
        fit(&mut app, id, scale);
        app.pick_underlay_object_id(id, 1, false);
        app.dispatch_command(AppCommand::ContinuedDimensionIntoUnderlay);
        assert!(
            app.click_underlay_dimension(Vec3::new(1750. * scale, 0., 0.)),
            "{}",
            app.digest
        );
        assert_eq!(shown(&app), [reads]);
    }
}
