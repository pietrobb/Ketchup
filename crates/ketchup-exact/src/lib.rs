//! Narrow, exception-safe exact geometry boundary used by the A0 gate.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::map_err_ignore)]

use ketchup_tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_ANGULAR_TOLERANCE_RAD,
    DEFAULT_LINEAR_TOLERANCE_MM, MAX_COORDINATE_MM, NEGLIGIBLE, NETWORK_SURFACE_APPROXIMATION_MM,
    RAIL_LOFT_APPROXIMATION_MM, ROUNDING, SURFACE_BLEND_ANGLE_RAD, SURFACE_BLEND_CURVATURE_SHARE,
};
use std::fmt;

pub mod naming;

mod blend;
mod booleans;
mod control_points;
mod evidence;
mod exchange;
mod mesh;
mod output;
mod profiles;
mod segments;
mod solids;
mod spec;
mod sweep_loft;
mod thread;
mod validation;
pub use blend::SeamContinuity;
pub use control_points::{SurfaceControlNet, SurfaceControlPoint};
pub use evidence::*;
pub use exchange::*;
pub use ketchup_geometry::contact_patch::ContactPatch;
use output::*;
use segments::*;
pub use spec::*;
pub use thread::ThreadGrooveSpec;
pub use validation::*;

const BACKEND_FINGERPRINT: &str = env!("KETCHUP_OCCT_BUILD_FINGERPRINT");
// not a tolerance: the evidence identity naming the kernel checks.
const TOLERANCE_PROFILE: &str = "r0-v1:bbox=1e-6mm:volume_abs=1e-6mm3:volume_rel=1e-10";
const MIN_SWEEP_PATH_SEGMENT_LENGTH_MM: f64 = DEFAULT_LINEAR_TOLERANCE_MM;

#[must_use]
pub const fn backend_fingerprint() -> &'static str {
    BACKEND_FINGERPRINT
}

#[must_use]
pub const fn tolerance_profile() -> &'static str {
    TOLERANCE_PROFILE
}

const fn native_tolerances() -> ffi::NativeTolerances {
    ffi::NativeTolerances {
        linear_mm: DEFAULT_LINEAR_TOLERANCE_MM,
        rounding: ROUNDING,
        accumulated_rounding: ACCUMULATED_ROUNDING,
        approximation: APPROXIMATION,
        negligible: NEGLIGIBLE,
        angular_rad: DEFAULT_ANGULAR_TOLERANCE_RAD,
        rail_loft_approximation_mm: RAIL_LOFT_APPROXIMATION_MM,
        network_surface_approximation_mm: NETWORK_SURFACE_APPROXIMATION_MM,
        surface_blend_angle_rad: SURFACE_BLEND_ANGLE_RAD,
        surface_blend_curvature_share: SURFACE_BLEND_CURVATURE_SHARE,
        planar_profile_segments: ketchup_tolerance::limits::PLANAR_PROFILE_SEGMENTS,
        import_repair_mm: ketchup_tolerance::IMPORT_REPAIR_TOLERANCE_MM,
        smooth_edge_angle_rad: ketchup_tolerance::SMOOTH_EDGE_ANGLE_RAD,
    }
}

#[allow(dead_code, unsafe_code)]
#[cxx::bridge(namespace = "ketchup::exact")]
mod ffi {
    /// The tolerances and numeric guards of `ketchup-tolerance`, the only values native
    /// code compares geometry against.
    struct NativeTolerances {
        linear_mm: f64,
        rounding: f64,
        accumulated_rounding: f64,
        approximation: f64,
        negligible: f64,
        angular_rad: f64,
        rail_loft_approximation_mm: f64,
        network_surface_approximation_mm: f64,
        surface_blend_angle_rad: f64,
        surface_blend_curvature_share: f64,
        planar_profile_segments: usize,
        import_repair_mm: f64,
        smooth_edge_angle_rad: f64,
    }

    /// How two surfaces meet along the edges they share: the largest gap,
    /// angle between normals and difference of the curvatures across the
    /// seam over interior samples, and the second surface's largest cross
    /// curvature (signed by the first surface's normal).
    struct NativeSeam {
        status: u8,
        diagnostic: String,
        length_mm: f64,
        gap_mm: f64,
        normal_angle_rad: f64,
        curvature_difference_per_mm: f64,
        second_curvature_per_mm: f64,
    }

    /// The control net of a surface's B-spline form: x, y, z and weight of
    /// every control point, v fastest.
    struct NativeControlNet {
        status: u8,
        diagnostic: String,
        u_count: u32,
        v_count: u32,
        values: Vec<f64>,
    }

    extern "Rust" {
        fn native_tolerances() -> NativeTolerances;
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct NativePoint {
        x: f64,
        y: f64,
        z: f64,
    }

    #[derive(Debug)]
    enum NativeSegmentKind {
        Line,
        CircularArc,
        CubicBezier,
        /// A full circle; the only segment of its loop.
        Circle,
    }

    /// One profile or path segment. Planar segments lie in z = 0 of their profile
    /// frame. Fields a kind does not use are zero.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct NativeSegment {
        kind: NativeSegmentKind,
        start: NativePoint,
        end: NativePoint,
        /// Arc or circle center.
        center: NativePoint,
        /// Arc or circle plane normal.
        normal: NativePoint,
        control_1: NativePoint,
        control_2: NativePoint,
        /// Circle radius.
        radius: f64,
        /// Arc or circle direction about `normal`.
        clockwise: bool,
    }

    /// One framed Loft section: a profile frame at `elevation` along `normal`,
    /// followed by either `segment_count` segments or `spline_point_count`
    /// interpolated points.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct NativeLoftSection {
        origin: NativePoint,
        x_axis: NativePoint,
        y_axis: NativePoint,
        normal: NativePoint,
        elevation: f64,
        segment_count: u32,
        spline_point_count: u32,
    }

    /// Shared face area in one direction: `normal` is the left body's outward
    /// unit normal, zero for curved faces.
    struct NativeContactPatch {
        normal: NativePoint,
        area_mm2: f64,
    }

    struct NativePairQuery {
        status: u8,
        diagnostic: String,
        common_volume_mm3: f64,
        common_thickness_mm: f64,
        common_contact_area_mm2: f64,
        contact_patches: Vec<NativeContactPatch>,
        distance_mm: f64,
    }

    struct NativeTopologySummary {
        vertex_count: u32,
        edge_count: u32,
        wire_count: u32,
        face_count: u32,
        shell_count: u32,
        solid_count: u32,
        volume_mm3: f64,
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
        /// Unit-density centre of mass and central matrix of inertia
        /// (`GProp_GProps::MatrixOfInertia`), present for solids only.
        has_mass: bool,
        centroid_x: f64,
        centroid_y: f64,
        centroid_z: f64,
        inertia_xx: f64,
        inertia_yy: f64,
        inertia_zz: f64,
        inertia_xy: f64,
        inertia_xz: f64,
        inertia_yz: f64,
    }

    struct NativeFaceEvidence {
        ordinal: u32,
        surface_kind: String,
        area_mm2: f64,
        centroid_x: f64,
        centroid_y: f64,
        centroid_z: f64,
        normal_x: f64,
        normal_y: f64,
        normal_z: f64,
        has_axis: bool,
        axis_origin_x: f64,
        axis_origin_y: f64,
        axis_origin_z: f64,
        axis_direction_x: f64,
        axis_direction_y: f64,
        axis_direction_z: f64,
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
        edge_count: u32,
        has_cone: bool,
        cone_axis_x: f64,
        cone_axis_y: f64,
        cone_axis_z: f64,
        cone_normal_x: f64,
        cone_normal_y: f64,
        cone_normal_z: f64,
    }

    struct NativeFaceEdgeEvidence {
        face_ordinal: u32,
        edge_ordinal: u32,
    }

    struct NativeEdgeEvidence {
        ordinal: u32,
        curve_kind: String,
        length_mm: f64,
        centroid_x: f64,
        centroid_y: f64,
        centroid_z: f64,
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
        closed: bool,
        has_circle: bool,
        has_axis: bool,
        circle_radius_mm: f64,
        axis_origin_x: f64,
        axis_origin_y: f64,
        axis_origin_z: f64,
        axis_direction_x: f64,
        axis_direction_y: f64,
        axis_direction_z: f64,
    }

    struct NativeEdgeFaceEvidence {
        edge_ordinal: u32,
        face_ordinal: u32,
    }

    struct NativeHistoryEvidence {
        semantic_role: String,
        relation: String,
        source_element_id: String,
        output_ordinal: u32,
        output_present: bool,
    }

    struct NativeEdgeHistoryEvidence {
        semantic_role: String,
        relation: String,
        source_element_id: String,
        output_ordinal: u32,
        output_present: bool,
    }

    struct NativeRejectedShape {
        ordinal: u32,
        kind: String,
        source_entity: u32,
        reason: String,
    }

    struct NativeMeshVertex {
        x_mm: f64,
        y_mm: f64,
        z_mm: f64,
    }

    /// The surface's outward unit normal at a mesh vertex; zero where it has none.
    struct NativeMeshNormal {
        x: f32,
        y: f32,
        z: f32,
    }

    /// A side of a mesh triangle, by its vertices.
    struct NativeMeshSide {
        first: u32,
        second: u32,
    }

    struct NativeMeshTriangle {
        first: u32,
        second: u32,
        third: u32,
        face_ordinal: u32,
    }

    struct NativeVolumeMeshTetrahedron {
        first: u32,
        second: u32,
        third: u32,
        fourth: u32,
    }

    unsafe extern "C++" {
        include!("ketchup_exact.hxx");

        type NativeOperationResult;
        type NativeMeshResult;
        type NativeVolumeMeshResult;
        type NativeXdeDocument;

        fn route_kernel_messages_to_stderr_native() -> bool;
        fn step_source_parses_on_this_thread_native() -> u64;
        fn iges_source_parses_on_this_thread_native() -> u64;
        fn source_entity_scans_on_this_thread_native() -> u64;
        fn xde_shapes_checked_apart_on_this_thread_native() -> u64;
        fn cross_check_bounds_on_this_thread_native(on: bool);
        fn bounds_cross_checked_on_this_thread_native() -> u64;
        fn bounds_differing_on_this_thread_native() -> u64;
        fn shape_maps_built_native() -> u64;
        fn open_step_xde_document_native(path: &str) -> UniquePtr<NativeXdeDocument>;
        fn open_iges_xde_document_native(path: &str) -> UniquePtr<NativeXdeDocument>;
        fn xde_document_manifest_native(document: &NativeXdeDocument) -> String;
        fn xde_document_length_unit_native(document: &NativeXdeDocument) -> String;
        fn xde_document_part_native(
            document: &NativeXdeDocument,
            part_index: u32,
        ) -> UniquePtr<NativeOperationResult>;
        fn make_box_native(
            origin_x: f64,
            origin_y: f64,
            origin_z: f64,
            size_x: f64,
            size_y: f64,
            size_z: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn offset_rectangle_native(
            min_x: f64,
            min_y: f64,
            max_x: f64,
            max_y: f64,
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn offset_planar_profile_native(
            segments: &[NativeSegment],
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn planar_surface_profile_native(
            segments: &[NativeSegment],
        ) -> UniquePtr<NativeOperationResult>;
        fn fill_network_surface_native(
            boundary: &[NativeSegment],
            inner: &[NativeSegment],
        ) -> UniquePtr<NativeOperationResult>;
        fn trim_surface_native(
            target: &NativeOperationResult,
            cutter: &NativeOperationResult,
        ) -> UniquePtr<NativeOperationResult>;
        fn blend_surfaces_native(
            first: &NativeOperationResult,
            first_order: u8,
            second: &NativeOperationResult,
            second_order: u8,
        ) -> UniquePtr<NativeOperationResult>;
        fn measure_seam_native(
            first: &NativeOperationResult,
            second: &NativeOperationResult,
        ) -> NativeSeam;
        fn surface_control_net_native(body: &NativeOperationResult) -> NativeControlNet;
        fn move_surface_control_point_native(
            body: &NativeOperationResult,
            u_index: u32,
            v_index: u32,
            offset: NativePoint,
            weight: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn extend_planar_surface_native(
            target: &NativeOperationResult,
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn combine_surfaces_native(
            base: &NativeOperationResult,
            added: &NativeOperationResult,
        ) -> UniquePtr<NativeOperationResult>;
        fn knit_surface_compound_native(
            surfaces: &NativeOperationResult,
            tolerance: f64,
            make_solid: bool,
        ) -> UniquePtr<NativeOperationResult>;
        fn thicken_surface_native(
            surface: &NativeOperationResult,
            thickness: f64,
            direction: u8,
        ) -> UniquePtr<NativeOperationResult>;
        fn offset_planar_region_native(
            segments: &[NativeSegment],
            loop_segment_counts: &[u32],
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn offset_planar_circle_native(
            center_x: f64,
            center_y: f64,
            radius: f64,
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn sweep_planar_profile_native(
            profile_segments: &[NativeSegment],
            path_segments: &[NativeSegment],
        ) -> UniquePtr<NativeOperationResult>;
        fn sweep_spatial_profile_native(
            profile_segments: &[NativeSegment],
            path_segments: &[NativeSegment],
            up: &[f64],
        ) -> UniquePtr<NativeOperationResult>;
        /// `helix`: origin, axis and reference (3 each), pitch, start, end.
        fn thread_groove_native(
            helix: &[f64],
            left_handed: bool,
            profile: &[NativePoint],
            approximation: f64,
        ) -> UniquePtr<NativeOperationResult>;
        /// `trim`: empty, or where the thread starts and ends along the axis,
        /// or those plus the crest and outer radius of the turned-down shank.
        fn thread_cut_native(
            target: &NativeOperationResult,
            helix: &[f64],
            left_handed: bool,
            profile: &[NativePoint],
            trim: &[f64],
            approximation: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn loft_framed_profiles_native(
            sections: &[NativeLoftSection],
            segments: &[NativeSegment],
            spline_points: &[NativePoint],
            guide_segments: &[NativeSegment],
            rail_segments: &[NativeSegment],
            continuity: u8,
            make_solid: bool,
        ) -> UniquePtr<NativeOperationResult>;
        fn loft_spline_native(values: &[f64]) -> UniquePtr<NativeOperationResult>;
        fn loft_planar_profiles_native(
            segments: &[NativeSegment],
            section_segment_counts: &[u32],
            elevations: &[f64],
        ) -> UniquePtr<NativeOperationResult>;
        fn extrude_circle_native(
            center_x: f64,
            center_y: f64,
            radius: f64,
            height: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn sweep_axial_tool_native(
            motion: &NativeSegment,
            radius: f64,
            axial_length: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn sweep_tipped_axial_tool_native(
            motion: &NativeSegment,
            radius: f64,
            axial_length: f64,
            tip_kind: u8,
            tip_length: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn extrude_mixed_profile_native(
            segments: &[NativeSegment],
            height: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn extrude_planar_region_native(
            segments: &[NativeSegment],
            loop_segment_counts: &[u32],
            height: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn revolve_general_profile_native(
            segments: &[NativeSegment],
            axis_start_x: f64,
            axis_start_y: f64,
            axis_end_x: f64,
            axis_end_y: f64,
            angle_degrees: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn revolve_planar_region_native(
            segments: &[NativeSegment],
            loop_segment_counts: &[u32],
            axis_start_x: f64,
            axis_start_y: f64,
            axis_end_x: f64,
            axis_end_y: f64,
            angle_degrees: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn shell_body_native(
            body: &NativeOperationResult,
            face_ordinals: &[u32],
            thickness: f64,
            direction: u8,
        ) -> UniquePtr<NativeOperationResult>;
        fn offset_body_face_native(
            body: &NativeOperationResult,
            face_ordinal: u32,
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn draft_body_native(
            body: &NativeOperationResult,
            face_ordinals: &[u32],
            neutral_ordinal: u32,
            angle_degrees: f64,
        ) -> UniquePtr<NativeOperationResult>;
        #[allow(clippy::too_many_arguments)]
        fn finish_body_native(
            body: &NativeOperationResult,
            edge_ordinals: &[u32],
            face_ordinals: &[u32],
            amount: f64,
            fillet: bool,
            fillet_radius_stations: &[f64],
            chamfer_mode: u8,
            chamfer_secondary: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn exception_probe_native() -> UniquePtr<NativeOperationResult>;
        fn import_step_native(path: &str) -> UniquePtr<NativeOperationResult>;
        fn import_step_solid_native(
            path: &str,
            solid_ordinal: u32,
        ) -> UniquePtr<NativeOperationResult>;
        fn export_step_xde_assembly_native(manifest: &str, path: &str) -> String;
        fn step_length_unit_native(path: &str) -> String;
        fn import_iges_native(path: &str) -> UniquePtr<NativeOperationResult>;
        fn export_iges_xde_assembly_native(manifest: &str, path: &str) -> String;
        fn iges_length_unit_native(path: &str) -> String;
        fn transform_body_native(
            body: &NativeOperationResult,
            matrix: &[f64],
        ) -> UniquePtr<NativeOperationResult>;
        fn combine_bodies_native(
            base: &NativeOperationResult,
            added: &NativeOperationResult,
        ) -> UniquePtr<NativeOperationResult>;
        #[allow(clippy::too_many_arguments)]
        fn trim_body_by_plane_native(
            body: &NativeOperationResult,
            origin_x: f64,
            origin_y: f64,
            origin_z: f64,
            normal_x: f64,
            normal_y: f64,
            normal_z: f64,
            keep_x: f64,
            keep_y: f64,
            keep_z: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn query_face_pair_native(
            left: &NativeOperationResult,
            left_face: u32,
            left_matrix: &[f64],
            right: &NativeOperationResult,
            right_face: u32,
            right_matrix: &[f64],
        ) -> NativePairQuery;
        fn query_body_pair_native(
            left: &NativeOperationResult,
            right: &NativeOperationResult,
            contact_tolerance_mm: f64,
        ) -> NativePairQuery;
        fn boolean_bodies_native(
            target: &NativeOperationResult,
            tool: &NativeOperationResult,
            operation: u8,
        ) -> UniquePtr<NativeOperationResult>;
        fn cut_axial_sweeps_native(
            target: &NativeOperationResult,
            motions: &[NativeSegment],
            radius: f64,
            axial_length: f64,
            tip_kind: u8,
            tip_length: f64,
            matrix: &[f64],
        ) -> UniquePtr<NativeOperationResult>;
        fn named_prism_native(
            segments: &[NativeSegment],
            base_z: f64,
            height: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn named_revol_native(
            segments: &[NativeSegment],
            axis_start_x: f64,
            axis_start_y: f64,
            axis_end_x: f64,
            axis_end_y: f64,
            angle_degrees: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn named_finish_native(
            body: &NativeOperationResult,
            labels: &[String],
            edge_ordinals: &[u32],
            amount: f64,
            fillet: bool,
        ) -> UniquePtr<NativeOperationResult>;
        fn named_boolean_native(
            target: &NativeOperationResult,
            target_labels: &[String],
            tool: &NativeOperationResult,
            tool_labels: &[String],
            operation: u8,
        ) -> UniquePtr<NativeOperationResult>;
        fn named_offset_face_native(
            body: &NativeOperationResult,
            labels: &[String],
            face_ordinal: u32,
            distance: f64,
        ) -> UniquePtr<NativeOperationResult>;
        fn named_shell_native(
            body: &NativeOperationResult,
            labels: &[String],
            open_ordinals: &[u32],
            thickness: f64,
            prefix: &str,
        ) -> UniquePtr<NativeOperationResult>;
        fn export_step_native(body: &NativeOperationResult, path: &str) -> String;
        fn export_iges_native(body: &NativeOperationResult, path: &str) -> String;
        fn tessellate_body_native(
            body: &NativeOperationResult,
            deflection: f64,
            angular_deflection: f64,
            max_triangles: u32,
        ) -> UniquePtr<NativeMeshResult>;

        fn mesh_status_code(self: &NativeMeshResult) -> u8;
        fn mesh_diagnostic(self: &NativeMeshResult) -> String;
        fn mesh_vertices(self: &NativeMeshResult) -> Vec<NativeMeshVertex>;
        fn mesh_triangles(self: &NativeMeshResult) -> Vec<NativeMeshTriangle>;
        fn mesh_normals(self: &NativeMeshResult) -> Vec<NativeMeshNormal>;
        fn mesh_smooth_sides(self: &NativeMeshResult) -> Vec<NativeMeshSide>;

        fn volume_mesh_body_native(
            body: &NativeOperationResult,
            deflection: f64,
            angular_deflection: f64,
            max_tetrahedra: u32,
        ) -> UniquePtr<NativeVolumeMeshResult>;
        fn volume_mesh_status_code(self: &NativeVolumeMeshResult) -> u8;
        fn volume_mesh_diagnostic(self: &NativeVolumeMeshResult) -> String;
        fn volume_mesh_vertices(self: &NativeVolumeMeshResult) -> Vec<NativeMeshVertex>;
        fn volume_mesh_tetrahedra(
            self: &NativeVolumeMeshResult,
        ) -> Vec<NativeVolumeMeshTetrahedron>;
        fn volume_mesh_boundary_triangles(self: &NativeVolumeMeshResult)
        -> Vec<NativeMeshTriangle>;

        fn status_code(self: &NativeOperationResult) -> u8;
        fn diagnostic(self: &NativeOperationResult) -> String;
        fn valid(self: &NativeOperationResult) -> bool;
        fn topology_summary(self: &NativeOperationResult) -> NativeTopologySummary;
        fn face_evidence(self: &NativeOperationResult) -> Vec<NativeFaceEvidence>;
        fn edge_evidence(self: &NativeOperationResult) -> Vec<NativeEdgeEvidence>;
        fn face_edge_evidence(self: &NativeOperationResult) -> Vec<NativeFaceEdgeEvidence>;
        fn edge_face_evidence(self: &NativeOperationResult) -> Vec<NativeEdgeFaceEvidence>;
        fn history_evidence(self: &NativeOperationResult) -> Vec<NativeHistoryEvidence>;
        fn edge_history_evidence(self: &NativeOperationResult) -> Vec<NativeEdgeHistoryEvidence>;
        fn rejected_shapes(self: &NativeOperationResult) -> Vec<NativeRejectedShape>;
        /// The shapes of an imported part repaired before they were kept; the
        /// reason of each says what was wrong and what was done.
        fn repaired_shapes(self: &NativeOperationResult) -> Vec<NativeRejectedShape>;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExactBackend;

/// Public exact-kernel name used by canonical geometry integrations.
pub type ExactKernel = ExactBackend;

impl ExactBackend {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Sends the kernel's own messages to stderr, keeping stdout free for a
    /// process that writes binary frames there. False when the kernel could
    /// still print on stdout.
    #[must_use]
    pub fn route_kernel_messages_to_stderr() -> bool {
        ffi::route_kernel_messages_to_stderr_native()
    }

    /// How many times this thread has parsed a STEP source for an XDE
    /// document or a length unit. A request that reads its source once raises
    /// it by one, however many parts the file has.
    #[must_use]
    pub fn step_source_parses_on_this_thread() -> u64 {
        ffi::step_source_parses_on_this_thread_native()
    }

    /// The same count for IGES sources.
    #[must_use]
    pub fn iges_source_parses_on_this_thread() -> u64 {
        ffi::iges_source_parses_on_this_thread_native()
    }

    /// How many times this thread has passed over a reader's records to trace
    /// the shapes of an XDE document back to their source entities. Only a
    /// refused shape is traced, and all of one document's from one pass.
    #[must_use]
    pub fn source_entity_scans_on_this_thread() -> u64 {
        ffi::source_entity_scans_on_this_thread_native()
    }

    /// How many shapes of XDE parts this thread has checked one by one, which
    /// it does only for a part that fails the check as a whole.
    #[must_use]
    pub fn xde_shapes_checked_apart_on_this_thread() -> u64 {
        ffi::xde_shapes_checked_apart_on_this_thread_native()
    }

    /// Has this thread take the bounding box of every result it checks whole
    /// too, as `BRepBndLib::AddOptimal` gives it, and compare the two: the box
    /// is taken face by face side by side, and a saved document reads its
    /// imported bodies by their boxes' bits (#2985).
    pub fn cross_check_bounds_on_this_thread(on: bool) {
        ffi::cross_check_bounds_on_this_thread_native(on);
    }

    /// How many boxes this thread compared, and how many of them differed.
    #[must_use]
    pub fn bounds_cross_checks_on_this_thread() -> (u64, u64) {
        (
            ffi::bounds_cross_checked_on_this_thread_native(),
            ffi::bounds_differing_on_this_thread_native(),
        )
    }

    /// How many times this thread has mapped every face or every edge of a
    /// shape to give history records their ordinals. An operation maps each
    /// shape it reads or makes at most once per kind, however many faces it
    /// records.
    #[must_use]
    pub fn shape_maps_on_this_thread() -> u64 {
        ffi::shape_maps_built_native()
    }
}

#[cfg(test)]
mod tests;
