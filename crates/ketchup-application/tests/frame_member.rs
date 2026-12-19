//! A straight member's section read from its surface (mechanism checks, roadmap C2): the
//! member's axis, its ends on the line through the section centroids, and the area and
//! second moment of area it bends with in the mechanism plane — hand-calculated here.

use ketchup_application::contents::SectionFault;
use ketchup_application::frame_member::{MemberSection, MemberSectionError, member_section};
use ketchup_application::mechanism_workflow::MechanismPlane;

/// The plane x–z: the members bend about y.
const PLANE: MechanismPlane = MechanismPlane {
    origin_mm: [0.0, 0.0, 0.0],
    along: [1.0, 0.0, 0.0],
    up: [0.0, 0.0, 1.0],
};

struct Mesh {
    points: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
}

impl Mesh {
    fn new() -> Self {
        Self {
            points: Vec::new(),
            triangles: Vec::new(),
        }
    }

    /// Adds a hexahedron of eight corners indexed `x + 2y + 4z`, wound outward, or
    /// inward for a hole.
    fn hexahedron(&mut self, corners: [[f64; 3]; 8], inward: bool) {
        let base = self.points.len();
        self.points.extend(corners);
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        for [a, b, c, d] in quads {
            for [first, second, third] in [[a, b, c], [a, c, d]] {
                let triangle = if inward {
                    [first, third, second]
                } else {
                    [first, second, third]
                };
                self.triangles.push(triangle.map(|corner| base + corner));
            }
        }
    }

    fn cuboid(&mut self, low: [f64; 3], high: [f64; 3], inward: bool) {
        let corner = |index: usize| {
            std::array::from_fn(|axis| {
                if index >> axis & 1 == 1 {
                    high[axis]
                } else {
                    low[axis]
                }
            })
        };
        self.hexahedron(std::array::from_fn(corner), inward);
    }

    /// Adds a prism `length` long along x over a polygon in y–z wound counter-clockwise
    /// seen from +x, its caps split into the given triangles of polygon corners.
    fn prism(&mut self, polygon: &[[f64; 2]], cap: &[[usize; 3]], length: f64) {
        let base = self.points.len();
        let count = polygon.len();
        for x in [0.0, length] {
            self.points.extend(polygon.iter().map(|&[y, z]| [x, y, z]));
        }
        for &[a, b, c] in cap {
            self.triangles.push([base + a, base + c, base + b]);
            self.triangles
                .push([base + count + a, base + count + b, base + count + c]);
        }
        for corner in 0..count {
            let next = (corner + 1) % count;
            let [a, b] = [base + corner, base + next];
            self.triangles.push([a, b, b + count]);
            self.triangles.push([a, b + count, a + count]);
        }
    }

    fn section(&self) -> Result<MemberSection, MemberSectionError> {
        member_section(&self.points, &self.triangles, PLANE)
    }
}

/// A 40×40×3 square hollow section 1000 mm long along x.
fn tube() -> Mesh {
    let mut mesh = Mesh::new();
    mesh.cuboid([0.0, -20.0, -20.0], [1000.0, 20.0, 20.0], false);
    mesh.cuboid([0.0, -17.0, -17.0], [1000.0, 17.0, 17.0], true);
    mesh
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= 1.0e-6 * expected.abs().max(1.0)
}

fn assert_point(actual: [f64; 3], expected: [f64; 3]) {
    assert!(
        (0..3).all(|axis| (actual[axis] - expected[axis]).abs() <= 1.0e-6),
        "{actual:?} is not {expected:?}"
    );
}

fn section(mesh: &Mesh) -> MemberSection {
    match mesh.section() {
        Ok(section) => section,
        Err(error) => panic!("the mesh is a straight member: {error}"),
    }
}

/// A = 40² − 34² = 444 mm², I = (40⁴ − 34⁴)/12 = 101 972 mm⁴.
#[test]
fn a_square_tube_has_the_area_and_second_moment_of_its_hand_calculation() {
    let tube = section(&tube());
    assert!(close(tube.area_mm2, 444.0), "{}", tube.area_mm2);
    assert!(
        close(tube.second_moment_mm4, 1_223_664.0 / 12.0),
        "{}",
        tube.second_moment_mm4
    );
    assert!(close(tube.length_mm, 1000.0), "{}", tube.length_mm);
    assert_point(tube.ends_mm[0], [0.0, 0.0, 0.0]);
    assert_point(tube.ends_mm[1], [1000.0, 0.0, 0.0]);
}

/// A 60×10 flat bar bends with b·h³/12: upright (60 in the plane) 10·60³/12 = 180 000 mm⁴,
/// laid flat (10 in the plane) 60·10³/12 = 5 000 mm⁴; the area is 600 mm² either way.
#[test]
fn a_flat_bar_is_stiff_upright_and_soft_laid_flat() {
    let mut upright = Mesh::new();
    upright.cuboid([0.0, -5.0, -30.0], [1000.0, 5.0, 30.0], false);
    let upright = section(&upright);
    assert!(close(upright.area_mm2, 600.0), "{}", upright.area_mm2);
    assert!(
        close(upright.second_moment_mm4, 180_000.0),
        "{}",
        upright.second_moment_mm4
    );

    let mut flat = Mesh::new();
    flat.cuboid([0.0, -30.0, -5.0], [1000.0, 30.0, 5.0], false);
    let flat = section(&flat);
    assert!(close(flat.area_mm2, 600.0), "{}", flat.area_mm2);
    assert!(
        close(flat.second_moment_mm4, 5_000.0),
        "{}",
        flat.second_moment_mm4
    );
}

/// A T of an 80×10 flange on a 8×90 web, 100 high: A = 800 + 720 = 1520 mm², the centroid
/// at z = (800·95 + 720·45)/1520 = 1355/19 mm, and by the parallel axis theorem
/// I = 80·10³/12 + 800·(95 − 1355/19)² + 8·90³/12 + 720·(45 − 1355/19)² = 82 082 000/57 mm⁴.
/// The ends sit on the centroid line, not on the middle of the height.
#[test]
fn a_tee_bends_about_its_centroid_and_ends_on_it() {
    let mut tee = Mesh::new();
    let polygon = [
        [-4.0, 0.0],
        [4.0, 0.0],
        [4.0, 90.0],
        [40.0, 90.0],
        [40.0, 100.0],
        [-40.0, 100.0],
        [-40.0, 90.0],
        [-4.0, 90.0],
    ];
    let cap = [
        [0, 1, 2],
        [0, 2, 7],
        [6, 7, 5],
        [7, 2, 4],
        [7, 4, 5],
        [2, 3, 4],
    ];
    tee.prism(&polygon, &cap, 1000.0);
    let tee = section(&tee);
    assert!(close(tee.area_mm2, 1520.0), "{}", tee.area_mm2);
    assert!(
        close(tee.second_moment_mm4, 82_082_000.0 / 57.0),
        "{}",
        tee.second_moment_mm4
    );
    assert!(close(tee.length_mm, 1000.0), "{}", tee.length_mm);
    let centroid = 1355.0 / 19.0;
    assert_point(tee.ends_mm[0], [0.0, 0.0, centroid]);
    assert_point(tee.ends_mm[1], [1000.0, 0.0, centroid]);
}

/// The tube turned 30° in the plane and moved to (100, 0, 200): the same section, and its
/// ends at (100, 0, 200) and (100 + 1000·cos 30°, 0, 200 + 1000·sin 30°).
#[test]
fn a_brace_at_30_degrees_keeps_its_section_and_ends_on_its_axis() {
    let mut brace = tube();
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    for point in &mut brace.points {
        let [x, y, z] = *point;
        *point = [100.0 + x * cos - z * sin, y, 200.0 + x * sin + z * cos];
    }
    let brace = section(&brace);
    assert!(close(brace.area_mm2, 444.0), "{}", brace.area_mm2);
    assert!(
        close(brace.second_moment_mm4, 1_223_664.0 / 12.0),
        "{}",
        brace.second_moment_mm4
    );
    assert!(close(brace.length_mm, 1000.0), "{}", brace.length_mm);
    assert_point(brace.ends_mm[0], [100.0, 0.0, 200.0]);
    assert_point(brace.ends_mm[1], [100.0 + 1000.0 * cos, 0.0, 200.0 + 500.0]);
}

/// Wound inward, the surface still encloses the same tube.
#[test]
fn a_surface_wound_inward_is_the_same_member() {
    let mut inward = tube();
    for triangle in &mut inward.triangles {
        triangle.swap(1, 2);
    }
    assert_eq!(section(&inward), section(&tube()));
}

/// A bar running across the plane bends out of it: the planar check cannot use it.
#[test]
fn a_member_across_the_plane_is_refused() {
    let mut across = Mesh::new();
    across.cuboid([-20.0, 0.0, -20.0], [20.0, 1000.0, 20.0], false);
    assert_eq!(across.section(), Err(MemberSectionError::AcrossPlane));
}

/// A bar tapering from 60 to 30 mm deep has 10·(60 − 30·f) mm² at a fraction f of its
/// length: 525 mm² at a quarter against 450 mm² in the middle.
#[test]
fn a_tapered_bar_is_not_a_member_of_one_section() {
    let mut tapered = Mesh::new();
    tapered.hexahedron(
        std::array::from_fn(|index| {
            let far = index & 1 == 1;
            let y = if index >> 1 & 1 == 1 { 5.0 } else { -5.0 };
            let half = if far { 15.0 } else { 30.0 };
            let z = if index >> 2 & 1 == 1 { half } else { -half };
            [if far { 1000.0 } else { 0.0 }, y, z]
        }),
        false,
    );
    match tapered.section() {
        Err(MemberSectionError::NotPrismatic {
            fraction,
            area_mm2,
            middle_area_mm2,
        }) => {
            assert!(close(fraction, 0.25), "{fraction}");
            assert!(close(area_mm2, 525.0), "{area_mm2}");
            assert!(close(middle_area_mm2, 450.0), "{middle_area_mm2}");
        }
        other => panic!("a tapered bar is refused, not {other:?}"),
    }
}

/// Without its top face the tube's outer wall is open along the face's four edges, so it
/// encloses no definite volume to read a section from.
#[test]
fn an_open_surface_is_refused_with_its_open_edges() {
    let mut open = tube();
    // The outer cuboid's top face (z = 20) is its second quad: triangles 2 and 3.
    open.triangles.drain(2..4);
    assert_eq!(
        open.section(),
        Err(MemberSectionError::NotClosed { open_edges: 4 })
    );
}

/// A closed surface whose two walls touch along one line has no clean outline there.
#[test]
fn walls_meeting_in_a_section_are_refused_with_that_section() {
    let mut touching = Mesh::new();
    touching.cuboid([0.0, -5.0, -30.0], [1000.0, 5.0, 0.0], false);
    touching.cuboid([0.0, -5.0, 0.0], [1000.0, 5.0, 30.0], false);
    match touching.section() {
        Err(MemberSectionError::Section(error)) => {
            assert_eq!(error.fault, SectionFault::WallsMeet);
        }
        other => panic!("touching walls are refused, not {other:?}"),
    }
}

/// A closed surface that encloses nothing, one triangle with its back, has no section.
#[test]
fn a_surface_enclosing_nothing_is_refused() {
    let flat = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 0.0, 40.0]];
    assert_eq!(
        member_section(&flat, &[[0, 1, 2], [0, 2, 1]], PLANE),
        Err(MemberSectionError::NoVolume)
    );
}
