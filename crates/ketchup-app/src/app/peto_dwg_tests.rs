//! Peťo's own procedure of CENTAURY #16428 k44487 on a real drawing of his, in a headless
//! window: open the DWG, draw a rectangle in an empty place enclosed by the drawing, hatch
//! inside it with Šrafa, hatch a room of the drawing, draw on layer 0. Every hatch is checked
//! by its shape. His drawings are not in the repository: the test reads the DWG named by
//! `KETCHUP_PETO_DWG` and is ignored without it.
use super::underlay_transform_tests::click;
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use std::time::{Duration, Instant};

type Ring = Vec<[f64; 2]>;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn opened(path: &std::path::Path) -> Harness<'static, KetchupApp> {
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, path);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    assert_eq!(
        app.document.current().underlays().count(),
        1,
        "{}",
        app.action_digest()
    );
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    harness.state_mut().dispatch_command(AppCommand::ViewTop);
    settle(&mut harness);
    harness
}

/// The hatches and the closed polylines drawn into the drawing, in its own millimetres.
fn drawn(harness: &Harness<'_, KetchupApp>) -> (Vec<(String, Vec<Ring>)>, Vec<(String, Ring)>) {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let (mut hatches, mut outlines) = (Vec::new(), Vec::new());
    for added in &underlay.edits.added {
        match added {
            AddedObject::Drawn {
                layer,
                shape: DrawnShape::Hatch { rings_mm },
            } => hatches.push((layer.clone(), rings_mm.clone())),
            AddedObject::Drawn {
                layer,
                shape:
                    DrawnShape::Polyline {
                        points_mm,
                        closed: true,
                    },
            } => outlines.push((layer.clone(), points_mm.clone())),
            _ => {}
        }
    }
    (hatches, outlines)
}

fn area(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

fn distance_to_segment(p: [f64; 2], [a, b]: [[f64; 2]; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0] * d[0] + d[1] * d[1];
    let t = if length > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
}

/// Whether the two rings have the same corners, within 1 mm, ignoring repeated points.
fn same_ring(ring: &[[f64; 2]], other: &[[f64; 2]]) -> bool {
    let near = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0;
    ring.iter().all(|p| other.iter().any(|q| near(p, q)))
        && other.iter().all(|q| ring.iter().any(|p| near(p, q)))
}

/// Whether the segment crosses or touches the square centred at `c` with half side `h`.
fn crosses_square([a, b]: [[f64; 2]; 2], c: [f64; 2], h: f64) -> bool {
    let (lo, hi) = ([c[0] - h, c[1] - h], [c[0] + h, c[1] + h]);
    // Liang–Barsky clipping.
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-d[0], a[0] - lo[0]),
        (d[0], hi[0] - a[0]),
        (-d[1], a[1] - lo[1]),
        (d[1], hi[1] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    t0 <= t1
}

/// How far a ray from `c` along the unit `dir` goes to the nearest segment.
fn ray_reach(segments: &[[[f64; 2]; 2]], c: [f64; 2], dir: [f64; 2]) -> f64 {
    segments
        .iter()
        .filter_map(|[a, b]| {
            let e = [b[0] - a[0], b[1] - a[1]];
            let den = dir[0] * e[1] - dir[1] * e[0];
            if den.abs() < 1e-12 {
                return None;
            }
            let w = [a[0] - c[0], a[1] - c[1]];
            let t = (w[0] * e[1] - w[1] * e[0]) / den;
            let u = (w[0] * dir[1] - w[1] * dir[0]) / den;
            (t > 0.0 && (0.0..=1.0).contains(&u)).then_some(t)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Centres of empty squares of side `cell`, no line of the drawing crossing them, the
/// drawing on all four sides of them within `reach`: places Peťo draws a rectangle into or
/// clicks a room at. Nearest the middle of the drawing's lines first, none within three
/// cells of `apart_from`.
fn empty_enclosed_places(
    segments: &[[[f64; 2]; 2]],
    cell: f64,
    want: usize,
    reach: f64,
    apart_from: &[[f64; 2]],
) -> Vec<[f64; 2]> {
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    let mut middle = [0.0; 2];
    for [a, b] in segments {
        for p in [a, b] {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        middle[0] += (a[0] + b[0]) / 2.0 / segments.len() as f64;
        middle[1] += (a[1] + b[1]) / 2.0 / segments.len() as f64;
    }
    let columns = (((high[0] - low[0]) / cell).ceil() as usize).clamp(1, 4000);
    let rows = (((high[1] - low[1]) / cell).ceil() as usize).clamp(1, 4000);
    let mut used = vec![false; columns * rows];
    let cell_of = |p: [f64; 2]| {
        let i = (((p[0] - low[0]) / cell) as usize).min(columns - 1);
        let j = (((p[1] - low[1]) / cell) as usize).min(rows - 1);
        j * columns + i
    };
    for [a, b] in segments {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = ((length / (cell / 8.0)).ceil() as usize).max(1);
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            used[cell_of([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])] = true;
        }
    }
    let mut free = (0..columns * rows)
        .filter(|&index| !used[index])
        .map(|index| {
            let (i, j) = (index % columns, index / columns);
            [
                low[0] + (i as f64 + 0.5) * cell,
                low[1] + (j as f64 + 0.5) * cell,
            ]
        })
        .collect::<Vec<_>>();
    free.sort_by(|p, q| {
        let d = |r: &[f64; 2]| (r[0] - middle[0]).hypot(r[1] - middle[1]);
        d(p).total_cmp(&d(q))
    });
    let mut places: Vec<[f64; 2]> = Vec::new();
    for c in free {
        if places.len() == want {
            break;
        }
        if (places.iter().chain(apart_from)).any(|p| (p[0] - c[0]).hypot(p[1] - c[1]) < 3.0 * cell)
        {
            continue;
        }
        if segments.iter().any(|s| crosses_square(*s, c, cell / 2.0)) {
            continue;
        }
        if [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]]
            .into_iter()
            .all(|dir| ray_reach(segments, c, dir) < reach)
        {
            places.push(c);
        }
    }
    places
}

/// The camera on `local`, `span` mm of the drawing around it in view.
fn look_at(harness: &mut Harness<'_, KetchupApp>, local: [f64; 2], span: f64) {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let corner = underlay.to_document([local[0] - span / 2.0, local[1] - span / 2.0]);
    let far = underlay.to_document([local[0] + span / 2.0, local[1] + span / 2.0]);
    let origin = Vec3::new(corner[0].min(far[0]), corner[1].min(far[1]), 0.0);
    let size = Vec3::new((far[0] - corner[0]).abs(), (far[1] - corner[1]).abs(), 0.0);
    assert!(harness.state_mut().frame_bounds(&[(origin, size)]));
    settle(harness);
}

fn world(harness: &Harness<'_, KetchupApp>, local: [f64; 2]) -> Vec3 {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let p = underlay.to_document(local);
    Vec3::new(p[0], p[1], 0.0)
}

fn take_up_hatch(harness: &mut Harness<'_, KetchupApp>) {
    harness.state_mut().selection.clear();
    let label = harness.state().catalog.text("tool-hatch-into-underlay");
    harness.get_by_role_and_label(Role::Button, &label).click();
    settle(harness);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayHatch, "{}", app.digest);
    // What the status line says next is the click's.
    harness.state_mut().digest.clear();
}

/// Steps until a hatch more than `before` is drawn, at most two minutes; the new one.
fn next_hatch(
    harness: &mut Harness<'_, KetchupApp>,
    before: usize,
) -> Result<(String, Vec<Ring>), String> {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let (hatches, _) = drawn(harness);
        if hatches.len() > before {
            settle(harness);
            return Ok(drawn(harness).0[before].clone());
        }
        let digest = &harness.state().digest;
        // Refused in the status line: no hatch is coming.
        let refusal = ["not changed", "not moved", "Too many", "cannot"];
        if refusal.iter().any(|word| digest.contains(word)) {
            settle(harness);
            if drawn(harness).0.len() == before {
                return Err(format!("refused: {}", harness.state().digest));
            }
            continue;
        }
        if Instant::now() > deadline {
            return Err(format!(
                "no hatch within 2 min; status line: {}",
                harness.state().digest
            ));
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn draw_rectangle(
    harness: &mut Harness<'_, KetchupApp>,
    c: [f64; 2],
    half: f64,
) -> Result<(String, Ring), String> {
    let before = drawn(harness).1.len();
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    settle(harness);
    let (from, to) = (
        world(harness, [c[0] - half, c[1] - half * 0.8]),
        world(harness, [c[0] + half, c[1] + half * 0.8]),
    );
    click(harness, from);
    click(harness, to);
    settle(harness);
    harness.key_press(egui::Key::Escape);
    settle(harness);
    let outlines = drawn(harness).1;
    if outlines.len() != before + 1 {
        return Err(format!(
            "the rectangle was not drawn; status line: {}",
            harness.state().digest
        ));
    }
    Ok(outlines[before].clone())
}

#[test]
#[ignore = "needs a DWG of Peťo's named by KETCHUP_PETO_DWG"]
fn peto_k44487_procedure_on_his_drawing() {
    let path = std::path::PathBuf::from(
        std::env::var_os("KETCHUP_PETO_DWG").expect("KETCHUP_PETO_DWG names Peťo's DWG"),
    );
    let mut harness = opened(&path);
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap().clone();
    let lines = harness.state().cached_underlay_lines(&underlay).unwrap();
    let segments = (lines.layers().iter())
        .flat_map(|layer| layer.segments())
        .collect::<Vec<_>>();
    let has_zero = |harness: &Harness<'_, KetchupApp>| {
        let snapshot = harness.state().document.current();
        (snapshot.underlays().next().unwrap().layers.iter()).any(|layer| layer.name == "0")
    };
    eprintln!(
        "{}: {} straight pieces, {} layers, layer 0 among them: {}",
        path.display(),
        segments.len(),
        underlay.layers.len(),
        has_zero(&harness)
    );
    let mut failures = Vec::new();

    // Rectangles drawn in empty places enclosed by the drawing (Peťo's yard), each hatched
    // by a click inside it: the hatch is the rectangle, nothing more.
    let cell = 2_000.0;
    let rectangles = empty_enclosed_places(&segments, cell, 3, f64::INFINITY, &[]);
    eprintln!("rectangles at: {rectangles:?}");
    assert!(
        !rectangles.is_empty(),
        "no empty place enclosed by the drawing"
    );
    let rooms = empty_enclosed_places(&segments, 1_000.0, 3, 6_000.0, &rectangles);
    eprintln!("rooms at: {rooms:?}");
    assert!(!rooms.is_empty(), "no room-sized place in the drawing");
    for (n, &c) in rectangles.iter().enumerate() {
        look_at(&mut harness, c, 4.0 * cell);
        let rectangle = match draw_rectangle(&mut harness, c, cell * 0.35) {
            Ok((layer, ring)) => {
                eprintln!(
                    "rectangle {n} on layer {layer:?}: {:.2} m²",
                    area(&ring) / 1e6
                );
                ring
            }
            Err(error) => {
                failures.push(format!("rectangle {n} at {c:?}: {error}"));
                continue;
            }
        };
        let before = drawn(&harness).0.len();
        take_up_hatch(&mut harness);
        let at = world(&harness, c);
        click(&mut harness, at);
        match next_hatch(&mut harness, before) {
            Ok((_, rings)) => {
                let total = rings.iter().map(|r| area(r)).sum::<f64>();
                eprintln!(
                    "hatch {n}: {} rings, {:.2} m² (rectangle {:.2} m²)",
                    rings.len(),
                    total / 1e6,
                    area(&rectangle) / 1e6
                );
                if !(rings.len() == 1 && same_ring(&rings[0], &rectangle)) {
                    failures.push(format!(
                        "hatch {n} inside the rectangle at {c:?} is {:.2} m², not the rectangle's {:.2} m²",
                        total / 1e6,
                        area(&rectangle) / 1e6
                    ));
                }
            }
            Err(error) => {
                failures.push(format!("hatch {n} inside the rectangle at {c:?}: {error}"))
            }
        }
        harness.key_press(egui::Key::Escape);
        settle(&mut harness);
    }

    // A click into an area of the drawing itself (Peťo's room 1.09): hatched, the click
    // inside it, every corner of it on a line of the drawing.
    let mut refused = Vec::new();
    let mut hatched = None;
    for &c in &rooms {
        look_at(&mut harness, c, 4.0 * cell);
        let before = drawn(&harness).0.len();
        take_up_hatch(&mut harness);
        let at = world(&harness, c);
        click(&mut harness, at);
        let result = next_hatch(&mut harness, before);
        harness.key_press(egui::Key::Escape);
        settle(&mut harness);
        match result {
            Ok(hatch) => {
                hatched = Some((c, hatch));
                break;
            }
            Err(error) => refused.push(format!("at {c:?}: {error}")),
        }
    }
    eprintln!("area clicks refused before one hatched: {refused:#?}");
    match hatched {
        Some((c, (_, rings))) => {
            let outer = (rings.iter())
                .max_by(|a, b| area(a).total_cmp(&area(b)))
                .unwrap();
            let holes = rings.iter().filter(|r| !std::ptr::eq(*r, outer));
            let contained = inside(outer, c) && holes.clone().all(|hole| !inside(hole, c));
            let off = (rings.iter().flatten())
                .filter(|p| segments.iter().all(|s| distance_to_segment(**p, *s) > 1.0))
                .count();
            eprintln!(
                "area hatch: {} rings, outer {:.2} m², click inside: {contained}, corners off the drawing's lines: {off}",
                rings.len(),
                area(outer) / 1e6
            );
            if !contained || off > 0 {
                failures.push(format!(
                    "the area hatch at {c:?}: click inside {contained}, {off} corners off the lines"
                ));
            }
        }
        None => failures.push(format!("no area of the drawing hatched: {refused:#?}")),
    }

    // Drawn on layer 0 (Peťo's Kontrolný model.dwg and Srafy vzorkovník projekty.dwg have no
    // lines on it): the rectangle is drawn, on layer 0.
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    settle(&mut harness);
    let id = harness.state().underlay_draw_target().unwrap().underlay;
    harness.state_mut().gesture.underlay_draw = Some(super::underlay_draw::UnderlayDrawTarget {
        underlay: id,
        layer: "0".to_owned(),
    });
    let c = rectangles[0];
    let before = drawn(&harness).1.len();
    let (from, to) = (
        world(&harness, [c[0] - 200.0, c[1] - 200.0]),
        world(&harness, [c[0] + 200.0, c[1] + 200.0]),
    );
    look_at(&mut harness, c, 4.0 * cell);
    click(&mut harness, from);
    click(&mut harness, to);
    settle(&mut harness);
    let outlines = drawn(&harness).1;
    let on_zero = outlines.len() == before + 1 && outlines[before].0 == "0";
    eprintln!(
        "drawn on layer 0: {on_zero}; status line: {}",
        harness.state().digest
    );
    if !on_zero {
        failures.push(format!(
            "nothing drawn on layer 0; status line: {}",
            harness.state().digest
        ));
    }

    assert!(failures.is_empty(), "{failures:#?}");
}
