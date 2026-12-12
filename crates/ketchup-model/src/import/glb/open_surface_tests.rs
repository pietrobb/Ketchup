//! Faces that close no solid import as sheets (U4c, 304dd342), tested here so the check
//! runs in every job, not only in the one that builds OCCT (R1110-TST-403).

use super::json_tests::packed;
use super::*;
use crate::document::DocumentStore;

/// A GLB of one mesh of `triangles` over the corners of a tetrahedron, in metres.
fn mesh_of(triangles: &[[u16; 3]]) -> Vec<u8> {
    mesh_over(
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        triangles,
    )
}

/// A GLB of one mesh of `triangles` over `corners`, glTF points in metres.
fn mesh_over(corners: &[[f32; 3]], triangles: &[[u16; 3]]) -> Vec<u8> {
    let mut binary = Vec::new();
    for corner in corners {
        for value in corner {
            binary.extend(value.to_le_bytes());
        }
    }
    for index in triangles.iter().flatten() {
        binary.extend(index.to_le_bytes());
    }
    while binary.len() % 4 != 0 {
        binary.push(0);
    }
    let positions = corners.len() * 12;
    let indices = triangles.len() * 3;
    let mut chunk = u32::try_from(binary.len()).unwrap().to_le_bytes().to_vec();
    chunk.extend(b"BIN\0");
    let length = binary.len();
    chunk.extend(binary);
    let json = serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": length}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": positions},
            {"buffer": 0, "byteOffset": positions, "byteLength": indices * 2},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": FLOAT, "count": corners.len(), "type": "VEC3"},
            {"bufferView": 1, "componentType": UNSIGNED_SHORT, "count": indices, "type": "SCALAR"},
        ],
        "meshes": [{"name": "Face", "primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "nodes": [{"name": "Face", "mesh": 0}],
        "scenes": [{"nodes": [0]}],
    });
    packed(&json, &chunk)
}

fn codes(scene: &ParsedGlbScene) -> Vec<&str> {
    scene
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect()
}

/// Two faces on one edge and a box without its top come in as sheets, counted in the
/// review; before 304dd342 they were left out, and a file of only them was refused as
/// having nothing to import.
#[test]
fn faces_that_close_no_solid_import_as_sheets() {
    for triangles in [
        &[[0, 1, 2], [0, 2, 3]][..],
        &[[0, 2, 1], [0, 1, 3], [0, 3, 2]][..],
    ] {
        let source = mesh_of(triangles);
        let scene = inspect_glb(&source).unwrap();
        assert_eq!(scene.mesh_primitive_count(), 1, "{triangles:?}");
        assert!(scene.primitives[0].sheet, "{triangles:?}");
        let codes = codes(&scene);
        assert!(codes.contains(&"glb_open_surfaces_imported"), "{codes:?}");
        assert!(
            !codes.contains(&"glb_non_solid_pieces_skipped"),
            "{codes:?}"
        );

        let mut document = DocumentStore::new();
        let batch = plan_glb_import(&document.current(), &source, "face.glb").unwrap();
        document.apply_batch(&batch).unwrap();
        assert_eq!(document.current().occurrences().count(), 1);
    }
}

/// A closed tetrahedron stays a solid.
#[test]
fn a_closed_mesh_stays_a_solid() {
    let scene = inspect_glb(&mesh_of(&[[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]])).unwrap();
    assert_eq!(scene.mesh_primitive_count(), 1);
    assert!(!scene.primitives[0].sheet);
    assert!(!codes(&scene).contains(&"glb_open_surfaces_imported"));
}

/// A closed tetrahedron wound any way, a face or all of them inside out, imports as a solid
/// facing out, turned by its geometry (review 2026-11-13 R1113-SKP-600: a SketchUp box
/// with a face wound against the others came as no solid).
#[test]
fn a_shell_wound_any_way_imports_as_a_solid_facing_out() {
    for triangles in [
        [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 3, 2]],
        [[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]],
        [[0, 1, 2], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
    ] {
        let scene = inspect_glb(&mesh_of(&triangles)).unwrap();
        assert_eq!(scene.mesh_primitive_count(), 1, "{triangles:?}");
        assert!(!scene.primitives[0].sheet, "{triangles:?}");
        assert!(is_solid(&scene.primitives[0]), "{triangles:?}");
        let codes = codes(&scene);
        assert!(!codes.contains(&"glb_open_surfaces_imported"), "{codes:?}");
    }
}

/// The area in mm² and the unit normal of a sheet's triangle, in Kečup's axes.
fn area_and_normal(vertices: &[[f64; 3]], [a, b, c]: [u32; 3]) -> (f64, [f64; 3]) {
    let corner = |index: u32| Vec3::from(vertices[index as usize]);
    let doubled = (corner(b) - corner(a)).cross(corner(c) - corner(a));
    let normal = doubled.normalized().unwrap();
    (doubled.length() / 2.0, normal.to_array())
}

/// A lone triangle, as SketchUp writes a single triangular face (three points), or one
/// triangle over more points, imports as a sheet of its area facing its winding. It was
/// refused as invalid geometry, the whole file with it, since a solid needs four points.
#[test]
fn a_lone_triangle_imports_as_a_sheet_of_its_area_and_normal() {
    // 1 m along glTF x and 2 m along glTF -z: Kečup's x and y, a face on the ground
    // wound to face up.
    let triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -2.0]];
    let spare = [5.0, 5.0, 5.0];
    for corners in [
        &triangle[..],
        &[triangle[0], triangle[1], triangle[2], spare][..],
    ] {
        let source = mesh_over(corners, &[[0, 1, 2]]);
        let scene = inspect_glb(&source).unwrap();
        assert_eq!(scene.mesh_primitive_count(), 1, "{corners:?}");
        assert!(scene.primitives[0].sheet, "{corners:?}");
        assert!(codes(&scene).contains(&"glb_open_surfaces_imported"));

        let mut document = DocumentStore::new();
        let batch = plan_glb_import(&document.current(), &source, "face.glb").unwrap();
        document.apply_batch(&batch).unwrap();
        let current = document.current();
        let sheets: Vec<_> = current
            .features()
            .filter_map(|feature| match feature.kind() {
                FeatureKind::MeshBody(spec) => Some(spec),
                _ => None,
            })
            .collect();
        assert_eq!(sheets.len(), 1, "{corners:?}");
        let sheet = sheets[0];
        assert!(sheet.is_sheet(), "{corners:?}");
        assert_eq!(sheet.vertices_mm.len(), 3, "{corners:?}");
        assert_eq!(sheet.triangles.len(), 1, "{corners:?}");
        let (area, normal) = area_and_normal(&sheet.vertices_mm, sheet.triangles[0]);
        assert!((area - 1.0e6).abs() < 1.0e-6, "{area} mm²");
        assert!(
            (normal[0].abs() + normal[1].abs() + (normal[2] - 1.0).abs()) < 1.0e-12,
            "{normal:?}"
        );
    }
}

/// A lone triangle of no area, its corners on one line or two of them on one point, is
/// still refused as invalid geometry: it would be a sheet nobody can see or pick.
#[test]
fn a_lone_triangle_of_no_area_is_refused_as_invalid_geometry() {
    for corners in [
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
    ] {
        assert_eq!(
            inspect_glb(&mesh_over(&corners, &[[0, 1, 2]])),
            Err(GlbImportError::InvalidGeometry),
            "{corners:?}"
        );
    }
}
