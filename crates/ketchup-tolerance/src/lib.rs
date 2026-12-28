//! The one source of geometric tolerances and model limits.
//!
//! A model tolerance decides whether two things are the same (coincident points, a
//! zero-length edge, parallel directions). It belongs to the document as a
//! [`TolerancePolicy`] and is passed to every check that needs it. Modules do not
//! define their own epsilons.
//!
//! The limits below bound the model space. They are not tolerances; they keep every
//! coordinate where `f64` still resolves the linear tolerance with margin.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::let_underscore_must_use, clippy::map_err_ignore)]
use std::fmt;

pub mod limits;

/// Evidence identity of the policy semantics; part of validation digests.
pub const TOLERANCE_POLICY_ID: &str = "ketchup.prismatic-tolerance.v1";

/// Largest absolute model coordinate or distance, in mm (1 km). The `f64` spacing at
/// this magnitude is about 1.2e-10 mm, so the default linear tolerance stays roughly
/// a thousand representable steps wide everywhere in the model.
pub const MAX_COORDINATE_MM: f64 = 1_000_000.0;

/// Default linear tolerance in mm; the same value as OCCT `Precision::Confusion()`, so
/// the exact kernel and the Rust checks agree on coincidence.
pub const DEFAULT_LINEAR_TOLERANCE_MM: f64 = 1.0e-7;

/// Default angular tolerance in radians; the same value as OCCT `Precision::Angular()`.
pub const DEFAULT_ANGULAR_TOLERANCE_RAD: f64 = 1.0e-12;

/// An apparent overlap up to this many linear tolerances is faces shared within the
/// contact tolerance, never common volume; the native pair query uses the same slab.
pub const COINCIDENT_SLAB_TOLERANCES: f64 = 3.0;

/// Numeric guard, not a model tolerance: the relative rounding allowed for a value
/// computed in `f64`. Compare with `ROUNDING * magnitude`, the magnitude being the size of
/// the operands (at least 1). It keeps divisions away from zero and absorbs rounding of
/// computed angles, areas and cross products.
pub const ROUNDING: f64 = 1.0e-9;

/// Numeric guard for values that went through several computed steps: chained transforms,
/// iterative solving, rank decisions on a solved Jacobian. Their error accumulates, so they
/// agree to a looser bound than a single rounding.
pub const ACCUMULATED_ROUNDING: f64 = 1.0e-8;

/// Agreement allowed where a value is approximated rather than computed exactly: areas,
/// volumes and bounding boxes the exact kernel measures, and curves flattened into lines.
/// Absolute (mm, mm², mm³) for magnitudes up to 1; scale it by larger magnitudes.
pub const APPROXIMATION: f64 = 1.0e-6;

/// Share by which the volume a part's display mesh encloses may differ from the volume
/// the exact kernel measures: the facets of a curved wall cut across its chords.
pub const TESSELLATED_VOLUME_SHARE: f64 = 0.02;

/// Draft analysis calls a face vertical when its draft angle is at most this, in degrees;
/// the same bound decides that a cylinder or cone axis runs along the pull. Exact face
/// normals carry rounding near 1e-12 rad, while the smallest modelled draft is 0.1 degree.
pub const DRAFT_VERTICAL_TOLERANCE_DEGREES: f64 = 1.0e-6;

/// Deviation allowed between a modelled thread's swept faces and the exact screw surface,
/// in mm. Several hundred times below the flank clearance of the finest ISO metric fit (6g
/// against 6H), so a modelled bolt and its tapped hole stay clear of each other.
pub const THREAD_APPROXIMATION_MM: f64 = 1.0e-4;

/// Deviation allowed between a Loft stretched to a rail and the rail, in mm. The Loft is
/// fitted through stretched stations across the guide and gets more stations until the
/// rail lies this close to it; a tenth of a micrometre sits far below any machined or printed
/// surface, as for threads. Ten nanometres needed more than 64 stations along a bent guide
/// such as a U (R1120ac-EXA-903).
pub const RAIL_LOFT_APPROXIMATION_MM: f64 = 1.0e-4;

/// Deviation allowed between the cubics drawn for the offset of a drawn curve and the exact
/// offset, in mm: the offset of a cubic is no cubic. One micrometre is below the form tolerance of
/// precision machining and less than a drawn ellipse, four cubics, is off a true one.
pub const CURVE_OFFSET_APPROXIMATION_MM: f64 = 1.0e-3;

/// Deviation allowed between a surface filled through a network of curves and each curve
/// of the network, in mm. The kernel fits a smooth plate to points on every curve and
/// measures every curve against the result; one micrometre is below the form tolerance of
/// precision machining and far below printing.
pub const NETWORK_SURFACE_APPROXIMATION_MM: f64 = 1.0e-3;

/// Depth to which two parts of a swept solid may lie in each other and still only touch, as
/// a share of the larger side of the section. A section square to a helix is slanted to the
/// next turn, so the turns of a spring wound as close as its wire is thick lie 0.3 % of the
/// wire in each other when the coil is four wires wide; half a per cent is no overlap anyone
/// draws.
pub const SWEPT_CONTACT_SHARE: f64 = 0.005;

/// Growth of the box the collision check puts around a revolved or swept solid, in mm,
/// before it lets two boxes apart skip the exact check. The kernel may fit such faces with
/// surfaces a little off the exact ones; a tenth of a millimetre is far more than any
/// approximation above is allowed to miss, and far less than parts set apart in a model.
pub const SWEPT_ENVELOPE_MARGIN_MM: f64 = 0.1;

/// Growth of the box the collision check puts around a bought part's recorded bounds, in
/// mm. Those bounds are the kernel's tightest box of the part's geometry, without the
/// tolerances of its faces and edges, which a supplier's file sets; a tenth of a millimetre
/// is the same growth swept solids get and far less than parts set apart in a model.
pub const IMPORTED_BOUNDS_MARGIN_MM: f64 = 0.1;

/// The largest gap the repair of a broken imported part may close, in mm: faces whose
/// edges lie this close are sewn together, and shape healing may let an edge or vertex
/// tolerance grow up to it. A hundredth of a millimetre is far coarser than the gaps a CAD
/// export leaves between faces (about 1e-3 mm) and far below a dimension that matters on
/// a made part, so a repaired part keeps its shape (#2985 SI-4).
pub const IMPORT_REPAIR_TOLERANCE_MM: f64 = 1.0e-2;

/// Angle allowed between the normals of a blend surface and the surface it meets with
/// tangent (G1) or curvature (G2) continuity, in radians, at every sampled point of the
/// seam. A thousandth of a radian (0.06 degree) shows no crease in reflections and is
/// several times finer than the 0.5 degree tangency check of class-A surfacing reviews.
pub const SURFACE_BLEND_ANGLE_RAD: f64 = 1.0e-3;

/// Angle between the normals of two faces along the edge they share, in radians, up to
/// which the edge is smooth: the picture draws no line there and shades across it. About
/// 0.6 degree, over the 0.5 degree to which other CAD systems export tangent faces, and
/// below any crease made on purpose.
pub const SMOOTH_EDGE_ANGLE_RAD: f64 = 0.01;

/// Difference allowed between the curvatures of a blend surface and the surface it meets
/// with curvature (G2) continuity, across the seam, as a share of the larger of the
/// meeting surface's curvature and one over the seam length. Five per cent keeps
/// reflection lines visibly unbroken across the seam.
pub const SURFACE_BLEND_CURVATURE_SHARE: f64 = 0.05;

/// Contact and fit tolerance of rule programs, in mm: two parts at most this far apart
/// touch, and a part may stick out of the face or the part it fits by this much. Not the
/// document's [`TolerancePolicy`], which decides coincidence for the exact kernel: program
/// parts sit where rotated members and summed lengths put them, and at the policy's
/// 1e-7 mm members seated on inclined members report their seats as overlaps (review
/// PRG-8).
pub const CONTACT_FIT_MM: f64 = 0.01;

/// Two parts nearer than this, in mm, but not touching ([`CONTACT_FIT_MM`]) are more
/// likely a slip of a sum than a clearance: those of moving fronts and slides start
/// at a millimetre. The program checks name such a gap unless the program states it.
pub const NEAR_GAP_MM: f64 = 1.0;

/// The widest gap, in mm, across which a declared joint still joins its parts: a
/// support pin's reach (12 mm) with room for a shim. A joint's `max_gap` had no bound,
/// so a screw with `max_gap=1000` held a part a metre away (R1202ac §4); parts
/// farther apart need the connector modelled as a part of its own.
pub const MAX_JOINT_GAP_MM: f64 = 25.0;

/// Agreement between a vertex of a picked face's display mesh and the program shape it
/// was built from (a hole's wall or bottom), in mm. The mesh puts its vertices on the
/// exact surface, so only rounding separates them.
pub const PICK_MATCH_MM: f64 = 0.001;

/// How far a corner of a picked face may lie outside the outline of a program's face that is
/// told first, in mm. The slack of a long part's outline grows with the part and reaches the
/// floors of the holes beside; a tenth of a millimetre is less than any wall left between two.
pub const PICK_NEAR_OUTLINE_MM: f64 = 0.1;

/// Growth of the box a pointer pick's triangle tree puts around each display triangle, as a
/// share of the triangle's largest extent, on top of [`PICK_TRIANGLE_BOX_MARGIN_MM`]. Far
/// more than the rounding by which the triangle test lets a hit lie outside its triangle,
/// so the tree never drops a hit a scan of every triangle reports.
pub const PICK_TRIANGLE_BOX_MARGIN_SHARE: f64 = 1.0e-4;
/// The part of [`PICK_TRIANGLE_BOX_MARGIN_SHARE`]'s growth that does not scale with the
/// triangle, in mm, so a sliver triangle's box is not flat.
pub const PICK_TRIANGLE_BOX_MARGIN_MM: f64 = 1.0e-6;

/// Distance within which a control point lies at the `from_mm` a move expects, in mm: a
/// position copied with fewer digits than it has still names its point (R1120ac-EXA-900).
/// Never more than [`CONTROL_POINT_MATCH_SHARE`] of the shortest distance between
/// neighbouring poles, so the match stays with one point of a dense net.
pub const CONTROL_POINT_MATCH_MM: f64 = 0.001;

/// The share of the shortest distance between neighbouring poles of a control net within
/// which a `from_mm` still names its point.
pub const CONTROL_POINT_MATCH_SHARE: f64 = 0.25;

/// Distance within which a point load stands on a support of a continuous span, in mm:
/// it then goes straight into that support instead of loading the span.
pub const LOAD_AT_SUPPORT_MM: f64 = 0.5;

/// Refine a member's deflection interval when the quadratic curvature fit misses a probe
/// by more than this share of the peak absolute curvature at the Gauss points.
pub const CURVATURE_FIT_SHARE: f64 = 1.0e-8;

/// Share by which values a supplier's catalogue prints rounded may disagree with each
/// other: a spring's maximum force against its rate times its deflection, each of the
/// three printed to two or three digits.
pub const CATALOGUE_ROUNDING_SHARE: f64 = 0.01;

/// Share of a sideways force running along a part on a path to the ground (the cosine
/// between them) at or below which the part carries none of it along its axis and
/// nothing buckles it (R1113r95-PG-702..704).
pub const ALONG_AXIS_NEGLIGIBLE: f64 = 1.0e-3;

/// Chord error for material face boundaries used by planar contact queries, in mm.
pub const BOUNDARY_CHORD_MM: f64 = 0.001;
/// The largest distance between a curve in a part's CNC drawing and the lines drawn for it, in mm.
pub const CNC_CURVE_CHORD_MM: f64 = 0.01;
/// How far an arc written on a CAM dialect's grid may stray from the planned arc, in grid steps
/// of that dialect (review 2026-11-20 R1120ac-CAM-900).
pub const CAM_ARC_GRID_STEPS: f64 = 4.0;
/// The largest distance between an underlay's arc and the chords drawn for it, in mm.
pub const UNDERLAY_ARC_CHORD_MM: f64 = 0.1;
/// Relative slack over the step an import cut an underlay's arc into: a chord up to this
/// much longer, from rounding of its drawn corners, still belongs to the arc.
pub const UNDERLAY_ARC_STEP_SLACK: f64 = 1.0e-3;
/// How far off its circle a corner of an underlay's drawn arc may lie, as a fraction of
/// the radius, up to [`UNDERLAY_ARC_OFF_CIRCLE_MAX_MM`], on top of
/// [`UNDERLAY_ARC_OFF_CIRCLE_MM`].
pub const UNDERLAY_ARC_OFF_CIRCLE: f64 = 1.0e-4;
/// The most the part of [`UNDERLAY_ARC_OFF_CIRCLE`] grows to, in mm of the drawing the import
/// cut: a tenth of [`UNDERLAY_ARC_CHORD_MM`]. Without it a nearly straight wall is a huge
/// circle that a room's corners lie on (review 2026-10-29 UO-60).
pub const UNDERLAY_ARC_OFF_CIRCLE_MAX_MM: f64 = 0.01;
/// The part of an underlay arc corner's allowed distance off its circle that does not
/// grow with the radius, in document mm.
pub const UNDERLAY_ARC_OFF_CIRCLE_MM: f64 = 0.001;
/// How near, in document mm, a line end of an underlay lies to another line to join it,
/// unless a question names its own: a drafter's snap gap, well under any drawn thickness.
pub const UNDERLAY_JOIN_MM: f64 = 1.0;
/// The most an underlay's placement scales it, up or down: room for a drawing read in the
/// wrong unit (a foot or a metre taken for a millimetre), not for a unit mix-up of points
/// picked a billion times apart.
pub const UNDERLAY_MAX_SCALE: f64 = 10_000.0;
/// The shortest drawing dimension, in mm: two points closer than this give it no direction.
pub const MIN_DIMENSION_MM: f64 = 0.001;
/// How close a drawn edge may come to the boundary of a nearer face in a projected view
/// and still lie on it, in model mm: such an edge stays visible in a drawing's DXF, as
/// its stroke does in the painted PDF. Mesh coordinates agree far closer than this.
pub const HIDDEN_LINE_TOUCH_MM: f64 = 0.001;
/// Smallest angular sampling step for a material boundary, in radians.
pub const BOUNDARY_MIN_ANGLE_RAD: f64 = 0.001;
/// Angle between the normals of two display triangles sharing a non-edge side, in
/// radians, above which their face is curved: a point measured on it is only as exact as
/// the triangles. Far above the `f32` rounding of a display mesh and below the facet
/// angle of any curved face's tessellation.
pub const MESH_FACET_ANGLE_RAD: f64 = 0.001;
/// How far, in radians, the camera's pitch and yaw may lie from a quarter turn while the
/// view still counts as a plan, elevation or side view. Far above the `f32` rounding of a
/// view snapped to an axis and far below any angle a user turns the view by.
pub const STRAIGHT_VIEW_ANGLE_RAD: f64 = 0.001;
/// Fraction of an edge interval used to sample either side of a Boolean boundary.
pub const BOUNDARY_PROBE_FRACTION: f64 = 1.0e-4;

/// Relative rounding of a coordinate a drawing file holds as text: one written back with 15
/// significant digits, or read in another unit, is off by about 1e-15 of its size, and a
/// geodetic drawing (S-JTSK, UTM: some 5e9 mm from its origin) has a step of 1e-6 mm.
pub const COORDINATE_ROUNDING: f64 = 1.0e-12;

/// Whether two coordinates in mm read from a drawing are the same: within the linear
/// tolerance, or within [`COORDINATE_ROUNDING`] of their size, which is larger far from the
/// origin (review 2026-11-06 r23 CD-202: at 1e-7 mm a geodetic drawing written back was
/// read as other lines).
#[must_use]
pub fn same_coordinate_mm(a: f64, b: f64) -> bool {
    (a - b).abs() <= DEFAULT_LINEAR_TOLERANCE_MM.max(COORDINATE_ROUNDING * a.abs().max(b.abs()))
}

/// Numeric guard: a scaled quantity at most this large counts as zero. It marks a singular
/// determinant or pivot, a degenerate area, and a residual that has converged relative to
/// where it started. Such quantities are products of several values, so the bound is
/// tighter than [`ROUNDING`].
pub const NEGLIGIBLE: f64 = 1.0e-12;

/// Relative step of a finite-difference derivative in the iterative solvers. Central
/// differences at this step leave truncation (step²) and cancellation (rounding / step)
/// errors far below [`APPROXIMATION`].
pub const FINITE_DIFFERENCE_STEP: f64 = 1.0e-6;

/// A vector of the natural-frequency search keeping no more than this share of its mass
/// norm once the vectors before it are taken out of it lies in their span: what is left is
/// mostly rounding, and a scattered vector replaces it (og:R1119og-FEA-802).
pub const MODE_VECTOR_DEPENDENT: f64 = 1.0e-6;

/// How far above the highest natural frequency found the Sturm check of the modes puts
/// its shift, as shares of that eigenvalue, tried in turn. The pivot of that mode is about
/// this share of its stiffness, and one too small to tell its sign from rounding moves the
/// shift further; all lie far above the [`ROUNDING`] an eigenvalue settles to.
pub const STURM_SHIFT_GAPS: [f64; 3] = [1.0e-3, 1.0e-2, 1.0e-1];

/// Starting Levenberg–Marquardt damping of the sketch solver, relative to unit-scaled
/// equations; the solver adapts it every iteration.
pub const INITIAL_DAMPING: f64 = 1.0e-6;

/// Numeric guard for screen-space `f32` values in pixels: a projected length or a signed
/// area at most this large is degenerate on screen.
pub const SCREEN_ROUNDING_PX: f32 = 1.0e-4;

/// Deserializing re-checks the values, so a stored policy is valid like a constructed one.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "StoredTolerancePolicy")]
pub struct TolerancePolicy {
    linear_mm: f64,
    angular_rad: f64,
}

// Values are validated finite numbers, never NaN, so equality is total.
impl Eq for TolerancePolicy {}

#[derive(serde::Deserialize)]
struct StoredTolerancePolicy {
    linear_mm: f64,
    angular_rad: f64,
}

impl TryFrom<StoredTolerancePolicy> for TolerancePolicy {
    type Error = InvalidTolerance;

    fn try_from(stored: StoredTolerancePolicy) -> Result<Self, Self::Error> {
        Self::with_angular(stored.linear_mm, stored.angular_rad)
    }
}

impl TolerancePolicy {
    pub fn new(linear_mm: f64) -> Result<Self, InvalidTolerance> {
        Self::with_angular(linear_mm, DEFAULT_ANGULAR_TOLERANCE_RAD)
    }

    pub fn with_angular(linear_mm: f64, angular_rad: f64) -> Result<Self, InvalidTolerance> {
        let valid = |value: f64| value.is_finite() && value > 0.0;
        if !valid(linear_mm) || !valid(angular_rad) {
            return Err(InvalidTolerance);
        }
        Ok(Self {
            linear_mm,
            angular_rad,
        })
    }

    #[must_use]
    pub const fn id(&self) -> &'static str {
        TOLERANCE_POLICY_ID
    }

    #[must_use]
    pub const fn linear_mm(&self) -> f64 {
        self.linear_mm
    }

    #[must_use]
    pub const fn angular_rad(&self) -> f64 {
        self.angular_rad
    }

    /// Whether this is the default policy; a document stores only a non-default one, so
    /// documents on the default keep their saved bytes and digest.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for TolerancePolicy {
    fn default() -> Self {
        Self {
            linear_mm: DEFAULT_LINEAR_TOLERANCE_MM,
            angular_rad: DEFAULT_ANGULAR_TOLERANCE_RAD,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidTolerance;

impl fmt::Display for InvalidTolerance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("tolerance must be finite and positive")
    }
}

impl std::error::Error for InvalidTolerance {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_matches_the_exact_kernel_and_resolves_at_the_coordinate_limit() {
        let policy = TolerancePolicy::default();
        assert_eq!(policy.linear_mm(), DEFAULT_LINEAR_TOLERANCE_MM);
        assert_eq!(policy.angular_rad(), DEFAULT_ANGULAR_TOLERANCE_RAD);
        let spacing_at_limit = MAX_COORDINATE_MM * f64::EPSILON;
        assert!(policy.linear_mm() > 100.0 * spacing_at_limit);
    }

    #[test]
    fn non_positive_or_non_finite_tolerances_are_refused() {
        for bad in [0.0, -1.0e-7, f64::NAN, f64::INFINITY] {
            assert_eq!(TolerancePolicy::new(bad), Err(InvalidTolerance));
            assert_eq!(
                TolerancePolicy::with_angular(1.0e-7, bad),
                Err(InvalidTolerance)
            );
        }
    }
}
