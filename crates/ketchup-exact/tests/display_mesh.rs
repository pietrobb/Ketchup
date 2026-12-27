//! The display mesh of an exact body: long clean strips on a straight extrusion, the
//! surface's own normals, and which edges its faces cross smoothly.

use crate::backend::quarter_cubic_ellipse;
use ketchup_exact::{
    CircleExtrudeSpec, ExactBackend, ExactBody, ExactBodyBooleanOperation, ExactTessellation,
    PlanarProfileLoop, PlanarProfileSegment,
};
use ketchup_geometry::linalg::{cross, dot, normalize, sub};

const RADII: [f64; 2] = [40.0, 20.0];
const HEIGHT: f64 = 30.0;
const DEFLECTION: f64 = 0.1;

fn mesh(backend: &ExactBackend, body: &ExactBody) -> ExactTessellation {
    backend
        .tessellate_body(body, DEFLECTION, 0.35, 1_000_000)
        .unwrap()
}

fn extruded(backend: &ExactBackend, profile: &PlanarProfileLoop) -> ExactBody {
    match profile {
        PlanarProfileLoop::Segments(segments) => backend.extrude_mixed_profile(segments, HEIGHT),
        PlanarProfileLoop::Circle {
            center_mm,
            radius_mm,
        } => backend.extrude_circle(CircleExtrudeSpec {
            center_mm: *center_mm,
            radius_mm: *radius_mm,
            height_mm: HEIGHT,
        }),
    }
    .unwrap()
    .body
}

fn ellipse(backend: &ExactBackend) -> ExactBody {
    extruded(backend, &quarter_cubic_ellipse(RADII[0], RADII[1]))
}

fn polygon(corners: &[[f64; 2]]) -> PlanarProfileLoop {
    PlanarProfileLoop::Segments(
        (0..corners.len())
            .map(|index| PlanarProfileSegment::Line {
                start_mm: corners[index],
                end_mm: corners[(index + 1) % corners.len()],
            })
            .collect(),
    )
}

/// The corners of each triangle on the wall of the ellipse, and their normals.
fn wall(mesh: &ExactTessellation) -> Vec<[([f64; 3], [f64; 3]); 3]> {
    mesh.triangles
        .iter()
        .map(|triangle| {
            triangle.vertex_indices.map(|index| {
                let index = index as usize;
                (mesh.vertices_mm[index], mesh.normals[index].map(f64::from))
            })
        })
        .filter(|corners| {
            corners.iter().all(|([x, y, _], normal)| {
                normal[2].abs() < 1.0e-6
                    && ((x / RADII[0]).hypot(y / RADII[1]) - 1.0).abs() < 1.0e-3
            })
        })
        .collect()
}

#[test]
fn the_wall_of_an_extruded_ellipse_is_strips_lit_by_the_curve() {
    let backend = ExactBackend::new();
    let mesh = mesh(&backend, &ellipse(&backend));
    assert_eq!(mesh.normals.len(), mesh.vertices_mm.len());
    let wall = wall(&mesh);
    assert!(wall.len() > 40, "{} wall triangles", wall.len());
    for corners in &wall {
        for ([x, y, z], normal) in corners {
            assert!(*z == 0.0 || *z == HEIGHT, "a node inside the wall at z={z}");
            let outward = normalize([x / RADII[0].powi(2), y / RADII[1].powi(2), 0.0]).unwrap();
            assert!(dot(*normal, outward) > 0.9999, "{normal:?} at {x}, {y}");
        }
        let [a, b, c] = corners.map(|(point, _)| point);
        let facet = normalize(cross(sub(b, a), sub(c, a))).unwrap();
        assert!(facet[2].abs() < 1.0e-9, "a wall triangle leans: {facet:?}");
        assert!(dot(facet, corners[0].1) > 0.0, "a normal points inwards");
    }
}

#[test]
fn a_hole_through_the_wall_of_an_ellipse_keeps_its_mesh_on_the_surface() {
    let backend = ExactBackend::new();
    let drill = backend
        .extrude_circle(CircleExtrudeSpec {
            center_mm: [0.0, 0.0],
            radius_mm: 5.0,
            height_mm: 100.0,
        })
        .unwrap();
    let across = [
        1.0, 0.0, 0.0, 10.0, 0.0, 0.0, -1.0, 50.0, 0.0, 1.0, 0.0, 15.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let drill = backend.transform_body(&drill.body, &across).unwrap();
    let drilled = backend
        .boolean_bodies(
            &ellipse(&backend),
            &drill.body,
            ExactBodyBooleanOperation::Cut,
        )
        .unwrap();
    let wall = wall(&mesh(&backend, &drilled.body));
    assert!(wall.len() > 40, "{} wall triangles", wall.len());
    for corners in wall {
        let middle = |axis: usize| corners.iter().map(|(point, _)| point[axis]).sum::<f64>() / 3.0;
        let share = (middle(0) / RADII[0]).hypot(middle(1) / RADII[1]);
        assert!(
            (1.0 - share) * RADII[1] < 2.0 * DEFLECTION,
            "a triangle cuts {} mm through the wall",
            (1.0 - share) * RADII[1]
        );
    }
}

#[test]
fn only_edges_the_faces_cross_smoothly_are_smooth() {
    let backend = ExactBackend::new();
    let line = |start_mm, end_mm| PlanarProfileSegment::Line { start_mm, end_mm };
    let arc = |start_mm, end_mm, center_mm| PlanarProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        clockwise: false,
    };
    let slot = PlanarProfileLoop::Segments(vec![
        line([0.0, 0.0], [20.0, 0.0]),
        arc([20.0, 0.0], [20.0, 10.0], [20.0, 5.0]),
        line([20.0, 10.0], [0.0, 10.0]),
        arc([0.0, 10.0], [0.0, 0.0], [0.0, 5.0]),
    ]);
    // Its lower side bends by some 2.9 degrees.
    let bent = polygon(&[
        [0.0, 0.0],
        [20.0, -0.5],
        [40.0, 0.0],
        [40.0, 20.0],
        [0.0, 20.0],
    ]);
    let circle = PlanarProfileLoop::Circle {
        center_mm: [0.0, 0.0],
        radius_mm: 10.0,
    };
    for (name, profile, smooth_edges) in [
        ("ellipse", quarter_cubic_ellipse(RADII[0], RADII[1]), 4),
        ("slot", slot, 4),
        ("cylinder", circle, 1),
        ("bent block", bent, 0),
    ] {
        let mesh = mesh(&backend, &extruded(&backend, &profile));
        // Each upright edge is one side of a triangle on both of its faces.
        assert_eq!(mesh.smooth_sides.len(), 2 * smooth_edges, "{name}");
        for [first, second] in &mesh.smooth_sides {
            let [a, b] = [first, second].map(|index| mesh.vertices_mm[*index as usize]);
            assert_eq!(
                [a[0], a[1]],
                [b[0], b[1]],
                "{name}: an edge that is not upright"
            );
            assert_eq!((a[2] - b[2]).abs(), HEIGHT, "{name}");
        }
    }
}
