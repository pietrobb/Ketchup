//! The triangle index behind hover picking must pick exactly what the full
//! scan of every triangle picks: the same parts, faces, points and distances,
//! in the same order, including rays through shared edges and corners.

use ketchup_interaction::exact_projection::{ExactInteractionProjection, TriangleIndexStore};
use ketchup_interaction::{Ray, Vec3};
use ketchup_model::document::{
    BodyKind, CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
    FeatureKind, OccurrenceId, Snapshot, Transform,
};
use ketchup_model::exact_product::{
    ExactBodyPackage, ExactFaceRole, ExactResultRegistry, ImportedExactPackage,
};
use ketchup_model::import::{
    ImportLengthUnit, StepImportEvidence, StepImportMesh, StepMeshTriangle, plan_step_import,
};
use ketchup_model::testing::box_package;
use std::f64::consts::PI;
use std::sync::Arc;

/// Deterministic xorshift numbers in `[0, 1)`.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        f64::from(u32::try_from(self.0 >> 32).unwrap()) / 4_294_967_296.0
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }
}

fn ray_from(origin: Vec3, target: Vec3) -> Ray {
    Ray::new(origin, target - origin).unwrap()
}

/// Rays from all around `[min, max]` aimed at random points inside it, at the
/// given mesh vertices, and straight along every axis through grid points.
fn rays(min: Vec3, max: Vec3, targets: &[Vec3], seed: u64) -> Vec<Ray> {
    let mut numbers = Numbers(seed);
    let center = (min + max) * 0.5;
    let reach = (max - min).length() * 2.0;
    let mut around = || {
        let (azimuth, height) = (numbers.between(0.0, 2.0 * PI), numbers.between(-1.0, 1.0));
        let ring = (1.0 - height * height).sqrt();
        let origin = center + Vec3::new(ring * azimuth.cos(), ring * azimuth.sin(), height) * reach;
        let inside = Vec3::new(
            numbers.between(min.x, max.x),
            numbers.between(min.y, max.y),
            numbers.between(min.z, max.z),
        );
        (origin, inside)
    };
    let mut rays = (0..400)
        .map(|_| {
            let (origin, inside) = around();
            ray_from(origin, inside)
        })
        .collect::<Vec<_>>();
    rays.extend(targets.iter().map(|target| ray_from(around().0, *target)));
    rays.extend(targets.iter().map(|target| {
        Ray::new(
            *target + Vec3::new(0.0, 0.0, 50.0),
            Vec3::new(0.0, 0.0, -1.0),
        )
        .unwrap()
    }));
    for step in 0..=8 {
        let share = f64::from(step) / 8.0;
        let at = min + (max - min) * share;
        for (origin, direction) in [
            (
                Vec3::new(at.x, at.y, max.z + 5.0),
                Vec3::new(0.0, 0.0, -1.0),
            ),
            (Vec3::new(at.x, at.y, min.z - 5.0), Vec3::new(0.0, 0.0, 1.0)),
            (Vec3::new(min.x - 5.0, at.y, at.z), Vec3::new(1.0, 0.0, 0.0)),
            (
                Vec3::new(at.x, max.y + 5.0, at.z),
                Vec3::new(0.0, -1.0, 0.0),
            ),
        ] {
            rays.push(Ray::new(origin, direction).unwrap());
        }
    }
    rays
}

/// Picks every ray with the full scan and with the index (twice, so the
/// second round uses the already built trees) and returns how many rays hit
/// and how many hit two triangles at the very same distance.
fn assert_same_picks(
    snapshot: &Snapshot,
    results: &ExactResultRegistry,
    rays: &[Ray],
) -> (usize, usize) {
    let scanned = ExactInteractionProjection::from_snapshot(snapshot, results);
    let indexed = ExactInteractionProjection::from_snapshot(snapshot, results)
        .with_triangle_index(&TriangleIndexStore::immediate());
    assert_eq!(
        indexed.indexed_occurrence_count(),
        indexed.occurrence_count()
    );
    let (mut hits, mut ties) = (0, 0);
    for round in 0..2 {
        for ray in rays {
            let expected = scanned.exact_surface_picks(*ray);
            assert_eq!(
                indexed.exact_surface_picks(*ray),
                expected,
                "round {round}, ray {ray:?}"
            );
            if round == 0 {
                hits += usize::from(!expected.is_empty());
                ties += usize::from(
                    expected
                        .windows(2)
                        .any(|pair| pair[0].ray_distance_mm == pair[1].ray_distance_mm),
                );
            }
        }
    }
    (hits, ties)
}

/// An imported part from `mesh`, placed once by the import and again at every
/// one of `placements`.
fn imported(
    mesh: &StepImportMesh,
    bounds_mm: [[f64; 3]; 2],
    topology_counts: [u32; 5],
    placements: &[Transform],
) -> (Snapshot, ExactResultRegistry) {
    let (document, results) = imported_document(mesh, bounds_mm, topology_counts, placements);
    (document.current(), results)
}

/// [`imported`], with the document to edit further.
fn imported_document(
    mesh: &StepImportMesh,
    bounds_mm: [[f64; 3]; 2],
    topology_counts: [u32; 5],
    placements: &[Transform],
) -> (DocumentStore, ExactResultRegistry) {
    let source = format!(
        "triangle index fixture with {} triangles",
        mesh.triangles.len()
    );
    let source = source.as_bytes();
    let evidence = StepImportEvidence {
        source_sha256: ketchup_model::graph::sha256_bytes(source),
        source_byte_len: u64::try_from(source.len()).unwrap(),
        source_unit: ImportLengthUnit::Millimetre,
        result_fingerprint: "triangle-index-fixture".into(),
        body_kind: BodyKind::Solid,
        solid_count: 1,
        topology_counts,
        area_mm2: 1.0,
        volume_mm3: 1.0,
        bounds_mm,
        backend: "occt-triangle-index-fixture.v1".into(),
        tolerance: "1e-7-mm".into(),
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(
            &plan_step_import(&document.current(), source, "fixture.step", &evidence).unwrap(),
        )
        .unwrap();
    let definition_id = document.current().scene_query()[0].definition_id;
    document
        .apply_batch(&CommandBatch::new(
            placements
                .iter()
                .zip(100..)
                .map(|(transform, id)| CanonicalCommand::CreateOccurrence {
                    id: OccurrenceId(id),
                    definition_id,
                    name: format!("Placement {id}"),
                    transform: *transform,
                    parent: None,
                    tags: Default::default(),
                    visible: true,
                })
                .collect(),
        ))
        .unwrap();
    let snapshot = document.current();
    let package = ImportedExactPackage::from_snapshot(
        &snapshot,
        definition_id,
        source.to_vec(),
        mesh.clone(),
    )
    .unwrap();
    let results =
        ExactResultRegistry::accept(&snapshot, [Arc::new(ExactBodyPackage::Imported(package))])
            .unwrap();
    (document, results)
}

/// Turned `degrees` about z, scaled by `scale` and moved by `offset`.
fn placement(degrees: f64, scale: f64, offset: [f64; 3]) -> Transform {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Transform::from_matrix([
        cos * scale,
        -sin * scale,
        0.0,
        offset[0],
        sin * scale,
        cos * scale,
        0.0,
        offset[1],
        0.0,
        0.0,
        scale,
        offset[2],
        0.0,
        0.0,
        0.0,
        1.0,
    ])
    .unwrap()
}

/// A sphere of radius 10 around (10, 10, 10) in 48 bands of 96 slices: 9,024
/// triangles, one face per band.
fn sphere() -> StepImportMesh {
    const BANDS: u32 = 48;
    const SLICES: u32 = 96;
    let mut vertices_mm = Vec::new();
    for band in 0..=BANDS {
        let polar = PI * f64::from(band) / f64::from(BANDS);
        for slice in 0..SLICES {
            let azimuth = 2.0 * PI * f64::from(slice) / f64::from(SLICES);
            vertices_mm.push([
                10.0 + 10.0 * polar.sin() * azimuth.cos(),
                10.0 + 10.0 * polar.sin() * azimuth.sin(),
                10.0 + 10.0 * polar.cos(),
            ]);
        }
    }
    let vertex = |band: u32, slice: u32| band * SLICES + slice % SLICES;
    let mut triangles = Vec::new();
    for band in 0..BANDS {
        for slice in 0..SLICES {
            let [a, b] = [vertex(band, slice), vertex(band, slice + 1)];
            let [c, d] = [vertex(band + 1, slice), vertex(band + 1, slice + 1)];
            if band > 0 {
                triangles.push(StepMeshTriangle {
                    vertex_indices: [a, c, b],
                    face_ordinal: band,
                });
            }
            if band + 1 < BANDS {
                triangles.push(StepMeshTriangle {
                    vertex_indices: [b, c, d],
                    face_ordinal: band,
                });
            }
        }
    }
    StepImportMesh {
        vertices_mm,
        triangles,
        shading: Default::default(),
    }
}

/// A 70 x 70 mm plate on a 1 mm grid, 9,800 triangles: flat for x < 20 and
/// rippled beyond, so rays straight down through grid corners land on several
/// triangles at exactly the same distance.
fn plate() -> StepImportMesh {
    const CELLS: u32 = 70;
    let height = |x: f64, y: f64| {
        if x < 20.0 {
            2.0
        } else {
            2.0 + (x / 7.0).sin() * (y / 9.0).cos()
        }
    };
    let mut vertices_mm = Vec::new();
    for row in 0..=CELLS {
        for column in 0..=CELLS {
            let (x, y) = (f64::from(column), f64::from(row));
            vertices_mm.push([x, y, height(x, y)]);
        }
    }
    let vertex = |row: u32, column: u32| row * (CELLS + 1) + column;
    let mut triangles = Vec::new();
    for row in 0..CELLS {
        for column in 0..CELLS {
            let face_ordinal = u32::from(column >= 20);
            let [a, b] = [vertex(row, column), vertex(row, column + 1)];
            let [c, d] = [vertex(row + 1, column), vertex(row + 1, column + 1)];
            for vertex_indices in [[a, b, d], [a, d, c]] {
                triangles.push(StepMeshTriangle {
                    vertex_indices,
                    face_ordinal,
                });
            }
        }
    }
    StepImportMesh {
        vertices_mm,
        triangles,
        shading: Default::default(),
    }
}

fn mesh_vertices(mesh: &StepImportMesh, every: usize) -> Vec<Vec3> {
    mesh.vertices_mm
        .iter()
        .step_by(every)
        .map(|[x, y, z]| Vec3::new(*x, *y, *z))
        .collect()
}

#[test]
fn indexed_picks_on_a_placed_and_turned_sphere_match_the_full_scan() {
    let mesh = sphere();
    let (snapshot, results) = imported(
        &mesh,
        [[0.0, 0.0, 0.0], [20.0, 20.0, 20.0]],
        [2, 48, 48, 1, 1],
        &[
            placement(30.0, 1.0, [15.0, 0.0, 0.0]),
            placement(-75.0, 1.5, [-5.0, 25.0, 3.0]),
        ],
    );
    let rays = rays(
        Vec3::new(-2.0, -1.0, 0.0),
        Vec3::new(29.0, 30.0, 33.0),
        &mesh_vertices(&mesh, 37),
        0x5eed_0001,
    );
    let (hits, _) = assert_same_picks(&snapshot, &results, &rays);
    assert!(hits * 3 > rays.len(), "{hits} of {} rays hit", rays.len());
}

/// A background store hands out indices before they are built: the picks
/// scan meanwhile and are the same before, while and after the build, and a
/// second projection of the same parts gets the built indices at once.
#[test]
fn background_indices_pick_like_the_full_scan_and_are_shared() {
    let mesh = sphere();
    let (snapshot, results) = imported(
        &mesh,
        [[0.0, 0.0, 0.0], [20.0, 20.0, 20.0]],
        [2, 48, 48, 1, 1],
        &[placement(30.0, 1.0, [15.0, 0.0, 0.0])],
    );
    let rays = rays(
        Vec3::new(-2.0, -1.0, 0.0),
        Vec3::new(29.0, 30.0, 33.0),
        &mesh_vertices(&mesh, 37),
        0x5eed_0004,
    );
    let scanned = ExactInteractionProjection::from_snapshot(&snapshot, &results);
    let store = TriangleIndexStore::background();
    let indexed =
        ExactInteractionProjection::from_snapshot(&snapshot, &results).with_triangle_index(&store);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let built = indexed.indexed_occurrence_count() == indexed.occurrence_count();
        for ray in &rays {
            assert_eq!(
                indexed.exact_surface_picks(*ray),
                scanned.exact_surface_picks(*ray),
                "built {built}, ray {ray:?}"
            );
        }
        if built {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the indices were never built"
        );
    }
    let again =
        ExactInteractionProjection::from_snapshot(&snapshot, &results).with_triangle_index(&store);
    assert_eq!(again.indexed_occurrence_count(), again.occurrence_count());
}

/// Eight parts built side by side on several threads pick like the full scan.
#[test]
fn indices_built_side_by_side_pick_like_the_full_scan() {
    let mesh = sphere();
    let placements: Vec<_> = (0..7)
        .map(|i| {
            let i = f64::from(i);
            placement(17.0 * i, 0.5 + 0.25 * i, [25.0 * i, -10.0 * i, 5.0 * i])
        })
        .collect();
    let (snapshot, results) = imported(
        &mesh,
        [[0.0, 0.0, 0.0], [20.0, 20.0, 20.0]],
        [2, 48, 48, 1, 1],
        &placements,
    );
    let scanned = ExactInteractionProjection::from_snapshot(&snapshot, &results);
    let indexed = ExactInteractionProjection::from_snapshot(&snapshot, &results)
        .with_triangle_index(&TriangleIndexStore::immediate());
    assert!(indexed.occurrence_count() >= 8);
    assert_eq!(
        indexed.indexed_occurrence_count(),
        indexed.occurrence_count()
    );
    let rays = rays(
        Vec3::new(-15.0, -105.0, -5.0),
        Vec3::new(190.0, 40.0, 70.0),
        &mesh_vertices(&mesh, 37),
        0x5eed_0006,
    );
    let mut hits = 0;
    for ray in &rays {
        let expected = scanned.exact_surface_picks(*ray);
        hits += usize::from(!expected.is_empty());
        assert_eq!(indexed.exact_surface_picks(*ray), expected, "ray {ray:?}");
    }
    assert!(hits > 20, "the rays must reach the parts: {hits}");
}

/// An edit elsewhere rebinds every imported part to the new revision: the
/// rebound parts share their meshes and the first projection of the new
/// revision has every index already built, so no hover scans meanwhile.
#[test]
fn an_unrelated_edit_keeps_the_built_indices_of_imported_parts() {
    let mesh = sphere();
    let (mut document, results) = imported_document(
        &mesh,
        [[0.0, 0.0, 0.0], [20.0, 20.0, 20.0]],
        [2, 48, 48, 1, 1],
        &[
            placement(30.0, 1.0, [15.0, 0.0, 0.0]),
            placement(-75.0, 1.5, [-5.0, 25.0, 3.0]),
        ],
    );
    let before = document.current();
    let store = TriangleIndexStore::background();
    let first =
        ExactInteractionProjection::from_snapshot(&before, &results).with_triangle_index(&store);
    let scanned = ExactInteractionProjection::from_snapshot(&before, &results);
    let rays = rays(
        Vec3::new(-15.0, -5.0, 0.0),
        Vec3::new(35.0, 50.0, 35.0),
        &mesh_vertices(&mesh, 97),
        0x5eed_0007,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    // Picks while the background builds run, until they are done.
    while first.indexed_occurrence_count() < first.occurrence_count() {
        for ray in &rays {
            assert_eq!(
                first.exact_surface_picks(*ray),
                scanned.exact_surface_picks(*ray)
            );
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the indices were never built"
        );
    }

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(9_001),
                name: "Unrelated".to_owned(),
            },
        ]))
        .unwrap();
    let after = document.current();
    assert_ne!(after.revision_id(), before.revision_id());
    let rebound = ExactResultRegistry::carried_forward(&after, &results);
    let [old] = results.render_values(&before).collect::<Vec<_>>()[..] else {
        panic!("one imported package before the edit")
    };
    let [new] = rebound.render_values(&after).collect::<Vec<_>>()[..] else {
        panic!("the imported package is not carried forward")
    };
    assert!(!Arc::ptr_eq(old, new), "the edit rebinds the package");
    assert!(
        std::ptr::eq(old.triangles(), new.triangles())
            && std::ptr::eq(old.vertices(), new.vertices()),
        "rebinding copied the mesh"
    );

    let second =
        ExactInteractionProjection::from_snapshot(&after, &rebound).with_triangle_index(&store);
    assert_eq!(second.occurrence_count(), first.occurrence_count());
    assert_eq!(
        second.indexed_occurrence_count(),
        second.occurrence_count(),
        "the first projection after the edit waits for new indices"
    );
}

#[test]
fn indexed_picks_through_shared_edges_and_corners_of_a_plate_match_the_full_scan() {
    let mesh = plate();
    let (snapshot, results) = imported(
        &mesh,
        [[0.0, 0.0, 1.0], [70.0, 70.0, 3.0]],
        [4, 4, 2, 1, 1],
        &[placement(90.0, 1.0, [140.0, 0.0, 10.0])],
    );
    let rays = rays(
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(140.0, 70.0, 13.0),
        &mesh_vertices(&mesh, 53),
        0x5eed_0002,
    );
    let (hits, ties) = assert_same_picks(&snapshot, &results, &rays);
    assert!(hits * 2 > rays.len(), "{hits} of {} rays hit", rays.len());
    assert!(
        ties > 10,
        "only {ties} rays met two triangles at one distance"
    );
}

#[test]
fn indexed_picks_on_repeated_modelled_boxes_match_the_full_scan() {
    const DEFINITION: DefinitionId = DefinitionId(1);
    const BODY: FeatureId = FeatureId(2);
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DEFINITION,
            name: "Box".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(1),
            definition_id: DEFINITION,
            name: "Profile".to_owned(),
            kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
        },
        CanonicalCommand::CreateFeature {
            id: BODY,
            definition_id: DEFINITION,
            name: "Extrusion".to_owned(),
            kind: FeatureKind::extrusion(FeatureId(1), Dimension::from_decimal("10").unwrap()),
        },
    ];
    commands.extend((0..3).map(|index| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(index + 1),
        definition_id: DEFINITION,
        name: format!("Box {index}"),
        transform: placement(
            f64::from(u32::try_from(index).unwrap()) * 20.0,
            1.0,
            [0.0, 0.0, 0.0],
        ),
        parent: None,
        tags: Default::default(),
        visible: true,
    }));
    let mut document = DocumentStore::new();
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    let snapshot = document.current();
    let package = box_package(
        &snapshot,
        DEFINITION,
        BODY,
        "result",
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .unwrap();
    let results = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let corners = [0.0, 10.0]
        .into_iter()
        .flat_map(|x| [0.0, 10.0].map(|y| Vec3::new(x, y, 10.0)))
        .collect::<Vec<_>>();
    let rays = rays(
        Vec3::new(-10.0, -1.0, 0.0),
        Vec3::new(11.0, 14.0, 10.0),
        &corners,
        0x5eed_0003,
    );
    let (hits, _) = assert_same_picks(&snapshot, &results, &rays);
    assert!(hits * 3 > rays.len(), "{hits} of {} rays hit", rays.len());
}
