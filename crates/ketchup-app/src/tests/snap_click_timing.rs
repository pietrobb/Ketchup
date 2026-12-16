//! How long the first snapping click after an edit waits, and how long after
//! the edit's result is published the scene's snaps are ready, in a scene of
//! about 650,000 triangles: its largest part of 145,200 (as the Industruino
//! import's 145,285) and 50 parts of about 10,000. Run by hand:
//! `cargo test -p ketchup-app --lib snap_click_timing -- --ignored --nocapture`.

use super::*;
use ketchup_model::exact_product::{ExactBodyPackage, ExactTriangle, ExactVertex};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Each triangle of the largest part's box cut into 110² triangles.
const LARGEST_CUTS: u32 = 110;
/// Each triangle of the other parts' boxes cut into 29² triangles.
const PART_CUTS: u32 = 29;
const PARTS: u64 = 50;
const RUNS: usize = 5;
/// Milliseconds from the result's publishing to the click.
const DELAYS_MS: [u64; 6] = [0, 33, 100, 200, 400, 800];

#[derive(Clone, Copy)]
struct Part {
    definition: DefinitionId,
    body: FeatureId,
    cuts: u32,
}

/// Part 0 is the largest.
fn part(index: u64) -> Part {
    Part {
        definition: DefinitionId(1_000 + index),
        body: FeatureId(10_001 + 2 * index),
        cuts: if index == 0 { LARGEST_CUTS } else { PART_CUTS },
    }
}

/// `package` with each triangle cut into `cuts`² triangles on shared
/// vertices: the same faces and edges, tessellated as finely as an import's
/// curved faces.
fn fine(package: ExactBodyPackage, cuts: u32) -> ExactBodyPackage {
    let ExactBodyPackage::Graph(mut graph) = package else {
        panic!("a box package is a graph package");
    };
    let mut indices = HashMap::<[i64; 3], u32>::new();
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut ordinals = Vec::new();
    let n = f64::from(cuts);
    for (triangle, ordinal) in graph
        .triangles
        .iter()
        .zip(graph.triangle_face_ordinals.iter())
    {
        let [a, b, c] = triangle
            .vertex_indices
            .map(|index| graph.vertices[index as usize].position_mm);
        let mut at = |i: u32, j: u32| {
            let point: [f64; 3] = std::array::from_fn(|axis| {
                a[axis]
                    + (b[axis] - a[axis]) * f64::from(i) / n
                    + (c[axis] - a[axis]) * f64::from(j) / n
            });
            *indices
                .entry(point.map(|value| (value * 1e6).round() as i64))
                .or_insert_with(|| {
                    vertices.push(ExactVertex { position_mm: point });
                    (vertices.len() - 1) as u32
                })
        };
        let mut cut = |vertex_indices| {
            triangles.push(ExactTriangle {
                vertex_indices,
                face_role: triangle.face_role,
            });
            ordinals.push(*ordinal);
        };
        for i in 0..cuts {
            for j in 0..cuts - i {
                let (p, q, r) = (at(i, j), at(i + 1, j), at(i, j + 1));
                cut([p, q, r]);
                if i + j + 1 < cuts {
                    cut([q, at(i + 1, j + 1), r]);
                }
            }
        }
    }
    graph.vertices = vertices.into();
    graph.triangles = triangles.into();
    graph.triangle_face_ordinals = ordinals.into();
    ExactBodyPackage::Graph(graph)
}

/// The scene: the parts in a row of boxes 100 mm apart, their exact
/// results published.
fn scene() -> KetchupApp {
    let mut app = KetchupApp::new();
    let mut commands = Vec::new();
    for index in 0..=PARTS {
        let part = part(index);
        let profile = FeatureId(part.body.0 - 1);
        let size = if index == 0 { 400.0 } else { 60.0 };
        commands.extend([
            CanonicalCommand::CreateDefinition {
                id: part.definition,
                name: format!("Part {index}"),
            },
            CanonicalCommand::CreateFeature {
                id: profile,
                definition_id: part.definition,
                name: "Profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [size, 0.0], [size, 50.0], [0.0, 50.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: part.body,
                definition_id: part.definition,
                name: "Extrusion".to_owned(),
                kind: FeatureKind::extrusion(profile, Dimension::from_decimal("40").unwrap()),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1_000 + index),
                definition_id: part.definition,
                name: format!("Part {index}"),
                transform: Transform::from_translation(
                    (index % 10) as f64 * 100.0,
                    (index / 10) as f64 * 100.0 + 200.0,
                    0.0,
                )
                .unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]);
    }
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
    let snapshot = app.document.current();
    for index in 0..=PARTS {
        publish(&mut app, &snapshot, part(index));
    }
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
    app
}

fn publish(app: &mut KetchupApp, snapshot: &Snapshot, part: Part) {
    let package = ketchup_model::testing::box_package(
        snapshot,
        part.definition,
        part.body,
        "result",
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .expect("a box compiles to an exact graph");
    app.exact
        .results
        .insert_current(snapshot, Arc::new(fine(package, part.cuts)))
        .unwrap();
}

/// Gives `part` `height`, publishes its new result as an evaluation does
/// (the other parts' results carried to the new revision), runs the frame
/// after it and, `delay` after the publishing, a press of the Line tool.
/// Returns how long the press waited for snaps.
fn edit_and_click(app: &mut KetchupApp, part: Part, height: u32, delay: Duration) -> Duration {
    assert!(
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: part.body,
                dimension: Dimension::from_decimal(&height.to_string()).unwrap(),
            },
        ]))
        .is_ok()
    );
    let snapshot = app.document.current();
    app.rebind_exact_results(&snapshot);
    publish(app, &snapshot, part);
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
    let published = Instant::now();
    app.start_scene_part_snaps(); // SI-8: publishing starts the edited part's build
    // The frame after the publishing refreshes the interaction cache.
    app.refresh_interaction_projection_cache(&snapshot);
    std::thread::sleep(delay.saturating_sub(published.elapsed()));
    let press = Instant::now();
    app.wait_for_scene_snaps();
    press.elapsed()
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[test]
#[ignore = "timing: run by hand with --ignored --nocapture"]
fn snap_click_timing() {
    let mut app = scene();
    app.active_tool = ActiveTool::Line;
    let first = Instant::now();
    app.wait_for_scene_snaps();
    println!("SI8_TIMING first_click_ms={:.1}", ms(first.elapsed()));
    let mut height = 40;
    for (scenario, edited) in [("edit_part_10k", part(7)), ("edit_largest_145k", part(0))] {
        for delay in DELAYS_MS {
            let mut waits: Vec<f64> = (0..RUNS)
                .map(|_| {
                    height += 1;
                    ms(edit_and_click(
                        &mut app,
                        edited,
                        height,
                        Duration::from_millis(delay),
                    ))
                })
                .collect();
            waits.sort_by(f64::total_cmp);
            println!(
                "SI8_TIMING scenario={scenario} delay_ms={delay} click_wait_ms median={:.1} max={:.1} \
                 ready_after_publish_ms median={:.1}",
                waits[RUNS / 2],
                waits[RUNS - 1],
                delay as f64 + waits[RUNS / 2],
            );
        }
    }
}
