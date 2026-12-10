//! The Leader tool in a headless window (K4, "odkaz s popisom", T4.5): a click on the
//! point it points at, one on each bend, the text typed and Enter draw a leader into the
//! drawing on the layer drawn into, one Undo step, its tip marked as the Dimension style
//! window chooses. Picked with Select, a leader shows its points as grips; its tip dragged
//! points elsewhere, one Undo step.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::leader::{Leader, LeaderMark};
use ketchup_model::underlay::retext::TextFont;

/// A circle of radius 40 about (400, 70), so the drawing has more than its wall.
const ROUND: &str = "0\nCIRCLE\n8\nwalls\n10\n400\n20\n70\n40\n40\n";

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

fn type_text(harness: &mut Harness<'_, KetchupApp>, text: &str) {
    harness
        .input_mut()
        .events
        .push(egui::Event::Text(text.to_owned()));
    harness.step();
    harness.step();
}

/// The leaders drawn into the drawing, with their layers.
fn leaders(harness: &Harness<'_, KetchupApp>) -> Vec<(String, Leader)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Leader { layer, leader } => Some((layer.clone(), leader.clone())),
            _ => None,
        })
        .collect()
}

/// The tool on, the wall picked first so the leader goes on its layer.
fn leader_tool(harness: &mut Harness<'_, KetchupApp>) {
    click_apart(harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::LeaderIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayLeader,
        "{}",
        app.digest
    );
}

/// Draws a leader from (600, -150) up to (700, -50) and on to (800, -50) with two lines
/// of text; returns it as drawn.
fn draw_leader(harness: &mut Harness<'_, KetchupApp>) -> Leader {
    leader_tool(harness);
    let undo = harness.state().undo_step_count();
    click_apart(harness, Vec3::new(600.0, -150.0, 0.0));
    click_apart(harness, Vec3::new(700.0, -50.0, 0.0));
    click_apart(harness, Vec3::new(800.0, -50.0, 0.0));
    assert_eq!(harness.state().gesture.underlay_leader.len(), 3);
    assert_eq!(harness.state().undo_step_count(), undo, "points only");
    type_text(harness, "Omietka | MVC 15 mm");
    press(harness, egui::Key::Enter);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.gesture.underlay_leader.is_empty());
    assert!(app.digest.contains("Omietka"), "{}", app.digest);
    let drawn = leaders(harness);
    assert_eq!(drawn.len(), 1);
    drawn[0].1.clone()
}

#[test]
fn clicks_on_the_tip_and_bends_and_the_text_typed_draw_a_leader() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    harness.state_mut().window.dimension.leader_mark = LeaderMark::Dot;
    leader_tool(&mut harness);
    let layer = harness.state().underlay_draw_target().unwrap().layer;
    let undo = harness.state().undo_step_count();

    // Enter with one point only draws nothing and says why.
    click_apart(&mut harness, Vec3::new(600.0, -150.0, 0.0));
    type_text(&mut harness, "A");
    press(&mut harness, egui::Key::Enter);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo, "{}", app.digest);
    assert!(leaders(&harness).is_empty());

    // Esc leaves the tool and forgets the points.
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::Select);
    assert!(app.gesture.underlay_leader.is_empty());

    let leader = draw_leader(&mut harness);
    let (own_layer, _) = &leaders(&harness)[0];
    assert_eq!(own_layer, &layer);
    assert_eq!(leader.text, "Omietka\nMVC 15 mm");
    assert_eq!(leader.mark, LeaderMark::Dot);
    assert_eq!(leader.points_mm.len(), 3);
    for (point, expected) in
        leader
            .points_mm
            .iter()
            .zip([[600.0, -150.0], [700.0, -50.0], [800.0, -50.0]])
    {
        assert!(
            (point[0] - expected[0]).hypot(point[1] - expected[1]) < 4.0,
            "{point:?}"
        );
    }
    // In the size of a dimension of the style window.
    let app = harness.state();
    let scale = (app.document.current().underlays().next()).unwrap().scale();
    let style = app.window.dimension.style(scale);
    assert!((leader.text_height_mm - style.text_height_mm).abs() < 1e-9);

    harness.state_mut().undo();
    assert!(leaders(&harness).is_empty());
}

/// A leader drawn with the tool and picked alone with Select shows its points as grips.
/// Its tip dragged points elsewhere, the bends staying: one Undo step, and Undo gives back
/// the leader as drawn.
#[test]
fn a_picked_leader_shows_its_points_and_its_dragged_tip_points_elsewhere() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    let placed = draw_leader(&mut harness);
    press(&mut harness, egui::Key::Escape);

    // Picked on its first piece.
    let [tip, bend] = [placed.points_mm[0], placed.points_mm[1]];
    let middle = [(tip[0] + bend[0]) / 2.0, (tip[1] + bend[1]) / 2.0];
    click_apart(&mut harness, Vec3::new(middle[0], middle[1], 0.0));
    let grips = harness
        .state()
        .underlay_grips()
        .map(|(_, _, grips)| grips)
        .unwrap_or_default();
    let points = grips
        .iter()
        .filter_map(|grip| match grip {
            UnderlayGrip::Leader { at, index } => Some((*index, *at)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(points.len(), 3, "{grips:?} {}", harness.state().digest);
    for (index, at) in &points {
        assert_eq!(*at, placed.points_mm[*index]);
    }
    let undo = harness.state().undo_step_count();

    // The tip dragged 100 left.
    drag(
        &mut harness,
        Vec3::new(tip[0], tip[1], 0.0),
        Vec3::new(tip[0] - 100.0, tip[1], 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let moved = leaders(&harness)[0].1.clone();
    // As near as the pointer lands.
    let to = [tip[0] - 100.0, tip[1]];
    let off = (moved.points_mm[0][0] - to[0]).hypot(moved.points_mm[0][1] - to[1]);
    assert!(off < 4.0, "{moved:?}");
    assert_eq!(moved.points_mm[1..], placed.points_mm[1..]);
    assert_eq!(moved.text, placed.text);

    harness.state_mut().undo();
    assert_eq!(leaders(&harness)[0].1, placed);
}

/// Capability review 1481: a leader's text double-clicked fills the Text card, without an
/// angle as it stays level; new letters and a font applied change the leader in one Undo
/// step, its points and mark kept.
#[test]
fn a_double_clicked_leader_text_is_changed_on_the_text_card_in_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    let placed = draw_leader(&mut harness);
    press(&mut harness, egui::Key::Escape);
    for _ in 0..40 {
        harness.step();
    }
    // On its first line: the two lines' middle, on the anchor, falls between them.
    let (anchor, height) = (placed.text_anchor(), placed.text_height_mm);
    let on_text = Vec3::new(anchor[0] + 1.5 * height, anchor[1] + 0.8 * height, 0.0);
    click(&mut harness, on_text);
    click(&mut harness, on_text);
    for _ in 0..40 {
        harness.step();
    }
    let (_, object, now) = (harness.state().picked_underlay_text())
        .unwrap_or_else(|| panic!("the leader picked, {}", harness.state().digest));
    assert_eq!(now.text, "Omietka\nMVC 15 mm");
    let angle = harness.state().catalog.text("text-card-angle");
    let title = (harness.state().catalog.text("text-card-title")).to_uppercase();
    harness.get_by_label(&title);
    assert!(harness.query_by_label(&angle).is_none());
    let undo = harness.state().undo_step_count();

    {
        let draft = harness.state_mut().dock.text_draft.as_mut().unwrap();
        draft.edit.text = "Omietka\nMVC 20 mm".into();
        draft.edit.font = TextFont::Sans;
    }
    let apply = harness.state().catalog.text("text-card-apply");
    harness.get_by_role_and_label(Role::Button, &apply).click();
    for _ in 0..40 {
        harness.step();
    }
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let changed = leaders(&harness)[0].1.clone();
    assert_eq!(changed.text, "Omietka\nMVC 20 mm");
    assert_eq!(changed.font, TextFont::Sans);
    assert_eq!(changed.points_mm, placed.points_mm);
    assert_eq!(changed.mark, placed.mark);
    let (_, still, now) = harness.state().picked_underlay_text().unwrap();
    assert_eq!(still, object);
    assert_eq!(now.text, "Omietka\nMVC 20 mm");

    harness.state_mut().undo();
    assert_eq!(leaders(&harness)[0].1, placed);
}
