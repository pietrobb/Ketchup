//! The Outliner of a large model lays out the rows it shows, not every part of the model.
use crate::*;

/// `parts` parts, each the only one of its component, every fifth with a name of two lines.
fn many_parts(parts: u64) -> KetchupApp {
    let mut app = KetchupApp::new();
    let commands = (100..100 + parts).flat_map(|id| {
        let definition = DefinitionId(id);
        let name = if id % 5 == 0 {
            format!("Part {id} with a name much too long for one row of the narrow list of parts")
        } else {
            format!("Part {id}")
        };
        [
            CanonicalCommand::CreateDefinition {
                id: definition,
                name: name.clone(),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(id),
                definition_id: definition,
                name,
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]
    });
    app.document
        .apply_batch(&CommandBatch::new(commands.collect()))
        .unwrap();
    app.set_dock_tab(DockTab::Layers);
    app
}

/// One frame of the window; the texts painted and where.
fn frame(
    app: &mut KetchupApp,
    context: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<(String, Pos2)> {
    fn texts(shape: &egui::Shape, into: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, into)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
        events,
        ..Default::default()
    };
    let painted = context.run(input, |context| app.ui(context));
    let mut found = Vec::new();
    for clipped in &painted.shapes {
        let mut shape = Vec::new();
        texts(&clipped.shape, &mut shape);
        found.extend(
            shape
                .into_iter()
                .filter(|(_, at)| clipped.clip_rect.contains(*at)),
        );
    }
    found
}

fn widgets(context: &egui::Context) -> usize {
    context.viewport(|viewport| {
        viewport
            .prev_pass
            .widgets
            .layers()
            .map(|(_, all)| all.len())
            .sum()
    })
}

/// Scrolled anywhere, the list looks as if every row were laid out, and the number of
/// widgets does not follow the number of parts (review 2026-12-23).
#[test]
fn a_long_list_lays_out_only_the_rows_it_shows() {
    let mut apps = [many_parts(400), many_parts(400)];
    // A screen reader reads every row, so with one all of them are laid out.
    let contexts = [egui::Context::default(), egui::Context::default()];
    contexts[1].enable_accesskit();
    let mut both = |events: Vec<egui::Event>| {
        let mut painted = [0, 1].map(|at| frame(&mut apps[at], &contexts[at], events.clone()));
        for _ in 0..12 {
            painted = [0, 1].map(|at| frame(&mut apps[at], &contexts[at], Vec::new()));
        }
        let [only_shown, all] = painted;
        assert_eq!(only_shown, all);
        only_shown
    };
    let row = |painted: &[(String, Pos2)], part: &str| {
        let row = painted.iter().find(|(text, _)| text.starts_with(part));
        row.map(|(_, at)| *at)
    };
    let first = both(Vec::new());
    let at = row(&first, "Part 101").expect("the first parts are shown");
    let scroll = |points: f32| {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, points),
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    for points in [-300.0, -2_500.0, 1_200.0] {
        both(scroll(points));
    }
    let last = both(scroll(-1.0e6));
    assert!(row(&last, "Part 499").is_some(), "{last:?}");
    let [shown, all] = [0, 1].map(|at| widgets(&contexts[at]));
    assert!(shown + 300 < all, "{shown} of {all}");
}
