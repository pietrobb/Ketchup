#pragma once

#include "rust/cxx.h"

#include <cstdint>
#include <memory>

namespace ketchup::exact {

struct NativeEdgeEvidence;
struct NativeEdgeFaceEvidence;
struct NativeEdgeHistoryEvidence;
struct NativeFaceEdgeEvidence;
struct NativeFaceEvidence;
struct NativeHistoryEvidence;
struct NativeMeshNormal;
struct NativeMeshSide;
struct NativeMeshTriangle;
struct NativeMeshVertex;
struct NativeRejectedShape;
struct NativeVolumeMeshTetrahedron;
struct NativeTopologySummary;
struct NativePairQuery;
struct NativeSeam;
struct NativeControlNet;
struct NativePoint;
struct NativeSegment;
struct NativeLoftSection;
NativePairQuery query_body_pair_native(
    const class NativeOperationResult& left,
    const class NativeOperationResult& right, double contact_tolerance_mm) noexcept;

NativePairQuery query_face_pair_native(
    const class NativeOperationResult& left, std::uint32_t left_face,
    rust::Slice<const double> left_matrix,
    const class NativeOperationResult& right, std::uint32_t right_face,
    rust::Slice<const double> right_matrix) noexcept;

class NativeOperationResult final {
public:
  struct Impl;

  explicit NativeOperationResult(std::unique_ptr<Impl> impl) noexcept;
  ~NativeOperationResult();
  NativeOperationResult(NativeOperationResult&&) noexcept;
  NativeOperationResult& operator=(NativeOperationResult&&) noexcept;
  NativeOperationResult(const NativeOperationResult&) = delete;
  NativeOperationResult& operator=(const NativeOperationResult&) = delete;

  std::uint8_t status_code() const noexcept;
  rust::String diagnostic() const;
  bool valid() const noexcept;
  NativeTopologySummary topology_summary() const noexcept;
  rust::Vec<NativeFaceEvidence> face_evidence() const;
  rust::Vec<NativeEdgeEvidence> edge_evidence() const;
  rust::Vec<NativeFaceEdgeEvidence> face_edge_evidence() const;
  rust::Vec<NativeEdgeFaceEvidence> edge_face_evidence() const;
  rust::Vec<NativeHistoryEvidence> history_evidence() const;
  rust::Vec<NativeEdgeHistoryEvidence> edge_history_evidence() const;
  rust::Vec<NativeRejectedShape> rejected_shapes() const;
  rust::Vec<NativeRejectedShape> repaired_shapes() const;

  const Impl& impl() const noexcept;
  Impl& impl() noexcept;

private:
  std::unique_ptr<Impl> impl_;
};

// One STEP or IGES file read into an XDE document once; its manifest, length
// unit and parts all come from that single parse.
class NativeXdeDocument final {
public:
  struct Impl;

  explicit NativeXdeDocument(std::unique_ptr<Impl> impl) noexcept;
  ~NativeXdeDocument();
  NativeXdeDocument(const NativeXdeDocument&) = delete;
  NativeXdeDocument& operator=(const NativeXdeDocument&) = delete;

  const Impl& impl() const noexcept;

private:
  std::unique_ptr<Impl> impl_;
};

std::unique_ptr<NativeXdeDocument> open_step_xde_document_native(rust::Str path) noexcept;
std::unique_ptr<NativeXdeDocument> open_iges_xde_document_native(rust::Str path) noexcept;
rust::String xde_document_manifest_native(const NativeXdeDocument& document) noexcept;
rust::String xde_document_length_unit_native(const NativeXdeDocument& document) noexcept;
std::unique_ptr<NativeOperationResult> xde_document_part_native(
    const NativeXdeDocument& document, std::uint32_t part_index) noexcept;

std::uint64_t step_source_parses_on_this_thread_native() noexcept;
std::uint64_t iges_source_parses_on_this_thread_native() noexcept;
std::uint64_t source_entity_scans_on_this_thread_native() noexcept;
std::uint64_t xde_shapes_checked_apart_on_this_thread_native() noexcept;
void cross_check_bounds_on_this_thread_native(bool on) noexcept;
std::uint64_t bounds_cross_checked_on_this_thread_native() noexcept;
std::uint64_t bounds_differing_on_this_thread_native() noexcept;
std::uint64_t shape_maps_built_native() noexcept;
bool route_kernel_messages_to_stderr_native() noexcept;
std::unique_ptr<NativeOperationResult> make_box_native(
    double origin_x, double origin_y, double origin_z,
    double size_x, double size_y, double size_z) noexcept;
std::unique_ptr<NativeOperationResult> offset_rectangle_native(
    double min_x, double min_y, double max_x, double max_y,
    double distance) noexcept;
std::unique_ptr<NativeOperationResult> offset_planar_profile_native(
    rust::Slice<const NativeSegment> segments, double distance) noexcept;
std::unique_ptr<NativeOperationResult> planar_surface_profile_native(
    rust::Slice<const NativeSegment> segments) noexcept;
std::unique_ptr<NativeOperationResult> fill_network_surface_native(
    rust::Slice<const NativeSegment> boundary,
    rust::Slice<const NativeSegment> inner) noexcept;
std::unique_ptr<NativeOperationResult> trim_surface_native(
    const NativeOperationResult& target,
    const NativeOperationResult& cutter) noexcept;
std::unique_ptr<NativeOperationResult> blend_surfaces_native(
    const NativeOperationResult& first, std::uint8_t first_order,
    const NativeOperationResult& second, std::uint8_t second_order) noexcept;
NativeSeam measure_seam_native(
    const NativeOperationResult& first,
    const NativeOperationResult& second) noexcept;
NativeControlNet surface_control_net_native(const NativeOperationResult& body) noexcept;
std::unique_ptr<NativeOperationResult> move_surface_control_point_native(
    const NativeOperationResult& body, std::uint32_t u_index, std::uint32_t v_index,
    NativePoint offset, double weight) noexcept;
std::unique_ptr<NativeOperationResult> extend_planar_surface_native(
    const NativeOperationResult& target, double distance) noexcept;
std::unique_ptr<NativeOperationResult> combine_surfaces_native(
    const NativeOperationResult& base,
    const NativeOperationResult& added) noexcept;
std::unique_ptr<NativeOperationResult> knit_surface_compound_native(
    const NativeOperationResult& surfaces,
    double tolerance, bool make_solid) noexcept;
std::unique_ptr<NativeOperationResult> thicken_surface_native(
    const NativeOperationResult& surface,
    double thickness, std::uint8_t direction) noexcept;
std::unique_ptr<NativeOperationResult> offset_planar_region_native(
    rust::Slice<const NativeSegment> segments,
    rust::Slice<const std::uint32_t> loop_segment_counts,
    double distance) noexcept;
std::unique_ptr<NativeOperationResult> offset_planar_circle_native(
    double center_x, double center_y, double radius, double distance) noexcept;
std::unique_ptr<NativeOperationResult> sweep_planar_profile_native(
    rust::Slice<const NativeSegment> profile_segments,
    rust::Slice<const NativeSegment> path_segments) noexcept;
std::unique_ptr<NativeOperationResult> sweep_spatial_profile_native(
    rust::Slice<const NativeSegment> profile_segments,
    rust::Slice<const NativeSegment> path_segments,
    rust::Slice<const double> up) noexcept;
std::unique_ptr<NativeOperationResult> thread_groove_native(
    rust::Slice<const double> helix,
    bool left_handed,
    rust::Slice<const NativePoint> profile,
    double approximation) noexcept;
std::unique_ptr<NativeOperationResult> thread_cut_native(
    const NativeOperationResult& target,
    rust::Slice<const double> helix,
    bool left_handed,
    rust::Slice<const NativePoint> profile,
    rust::Slice<const double> trim,
    double approximation) noexcept;
std::unique_ptr<NativeOperationResult> loft_framed_profiles_native(
    rust::Slice<const NativeLoftSection> sections,
    rust::Slice<const NativeSegment> segments,
    rust::Slice<const NativePoint> spline_points,
    rust::Slice<const NativeSegment> guide_segments,
    rust::Slice<const NativeSegment> rail_segments,
    std::uint8_t continuity,
    bool make_solid) noexcept;
std::unique_ptr<NativeOperationResult> loft_spline_native(
    rust::Slice<const double> values) noexcept;
std::unique_ptr<NativeOperationResult> loft_planar_profiles_native(
    rust::Slice<const NativeSegment> segments,
    rust::Slice<const std::uint32_t> section_segment_counts,
    rust::Slice<const double> elevations) noexcept;
std::unique_ptr<NativeOperationResult> extrude_circle_native(
    double center_x, double center_y, double radius, double height) noexcept;
std::unique_ptr<NativeOperationResult> sweep_axial_tool_native(
    const NativeSegment& motion, double radius, double axial_length) noexcept;
std::unique_ptr<NativeOperationResult> sweep_tipped_axial_tool_native(
    const NativeSegment& motion, double radius, double axial_length, std::uint8_t tip_kind,
    double tip_length) noexcept;
std::unique_ptr<NativeOperationResult> extrude_mixed_profile_native(
    rust::Slice<const NativeSegment> segments, double height) noexcept;
std::unique_ptr<NativeOperationResult> extrude_planar_region_native(
    rust::Slice<const NativeSegment> segments,
    rust::Slice<const std::uint32_t> loop_segment_counts,
    double height) noexcept;
std::unique_ptr<NativeOperationResult> revolve_general_profile_native(
    rust::Slice<const NativeSegment> segments,
    double axis_start_x, double axis_start_y,
    double axis_end_x, double axis_end_y,
    double angle_degrees) noexcept;
std::unique_ptr<NativeOperationResult> revolve_planar_region_native(
    rust::Slice<const NativeSegment> segments,
    rust::Slice<const std::uint32_t> loop_segment_counts,
    double axis_start_x, double axis_start_y,
    double axis_end_x, double axis_end_y,
    double angle_degrees) noexcept;
std::unique_ptr<NativeOperationResult> shell_body_native(
    const NativeOperationResult& body, rust::Slice<const std::uint32_t> face_ordinals,
    double thickness, std::uint8_t direction) noexcept;
std::unique_ptr<NativeOperationResult> offset_body_face_native(
    const NativeOperationResult& body, std::uint32_t face_ordinal,
    double distance) noexcept;
std::unique_ptr<NativeOperationResult> draft_body_native(
    const NativeOperationResult& body, rust::Slice<const std::uint32_t> face_ordinals,
    std::uint32_t neutral_ordinal, double angle_degrees) noexcept;
std::unique_ptr<NativeOperationResult> finish_body_native(
    const NativeOperationResult& body, rust::Slice<const std::uint32_t> edge_ordinals,
    rust::Slice<const std::uint32_t> face_ordinals, double amount, bool fillet,
    rust::Slice<const double> fillet_radius_stations, std::uint8_t chamfer_mode,
    double chamfer_secondary) noexcept;
std::unique_ptr<NativeOperationResult> exception_probe_native() noexcept;
std::unique_ptr<NativeOperationResult> import_step_native(rust::Str path) noexcept;
std::unique_ptr<NativeOperationResult> import_step_solid_native(
    rust::Str path, std::uint32_t solid_ordinal) noexcept;
rust::String export_step_xde_assembly_native(
    rust::Str manifest, rust::Str path) noexcept;
rust::String step_length_unit_native(rust::Str path) noexcept;
std::unique_ptr<NativeOperationResult> import_iges_native(rust::Str path) noexcept;
rust::String export_iges_xde_assembly_native(
    rust::Str manifest, rust::Str path) noexcept;
rust::String iges_length_unit_native(rust::Str path) noexcept;
std::unique_ptr<NativeOperationResult> transform_body_native(
    const NativeOperationResult& body, rust::Slice<const double> matrix) noexcept;
std::unique_ptr<NativeOperationResult> combine_bodies_native(
    const NativeOperationResult& base, const NativeOperationResult& added) noexcept;
std::unique_ptr<NativeOperationResult> trim_body_by_plane_native(
    const NativeOperationResult& body,
    double origin_x, double origin_y, double origin_z,
    double normal_x, double normal_y, double normal_z,
    double keep_x, double keep_y, double keep_z) noexcept;
std::unique_ptr<NativeOperationResult> boolean_bodies_native(
    const NativeOperationResult& target, const NativeOperationResult& tool,
    std::uint8_t operation) noexcept;
std::unique_ptr<NativeOperationResult> cut_axial_sweeps_native(
    const NativeOperationResult& target, rust::Slice<const NativeSegment> motions,
    double radius, double axial_length, std::uint8_t tip_kind, double tip_length,
    rust::Slice<const double> matrix) noexcept;
std::unique_ptr<NativeOperationResult> named_prism_native(
    rust::Slice<const NativeSegment> segments, double base_z, double height) noexcept;
std::unique_ptr<NativeOperationResult> named_revol_native(
    rust::Slice<const NativeSegment> segments,
    double axis_start_x, double axis_start_y,
    double axis_end_x, double axis_end_y,
    double angle_degrees) noexcept;
std::unique_ptr<NativeOperationResult> named_finish_native(
    const NativeOperationResult& body, rust::Slice<const rust::String> labels,
    rust::Slice<const std::uint32_t> edge_ordinals, double amount, bool fillet) noexcept;
std::unique_ptr<NativeOperationResult> named_boolean_native(
    const NativeOperationResult& target, rust::Slice<const rust::String> target_labels,
    const NativeOperationResult& tool, rust::Slice<const rust::String> tool_labels,
    std::uint8_t operation) noexcept;
std::unique_ptr<NativeOperationResult> named_offset_face_native(
    const NativeOperationResult& body, rust::Slice<const rust::String> labels,
    std::uint32_t face_ordinal, double distance) noexcept;
std::unique_ptr<NativeOperationResult> named_shell_native(
    const NativeOperationResult& body, rust::Slice<const rust::String> labels,
    rust::Slice<const std::uint32_t> open_ordinals, double thickness, rust::Str prefix) noexcept;
rust::String export_step_native(
    const NativeOperationResult& body, rust::Str path) noexcept;
rust::String export_iges_native(
    const NativeOperationResult& body, rust::Str path) noexcept;

class NativeMeshResult final {
public:
  struct Impl;

  explicit NativeMeshResult(std::unique_ptr<Impl> impl) noexcept;
  ~NativeMeshResult();
  NativeMeshResult(NativeMeshResult&&) noexcept;
  NativeMeshResult& operator=(NativeMeshResult&&) noexcept;
  NativeMeshResult(const NativeMeshResult&) = delete;
  NativeMeshResult& operator=(const NativeMeshResult&) = delete;

  std::uint8_t mesh_status_code() const noexcept;
  rust::String mesh_diagnostic() const;
  rust::Vec<NativeMeshVertex> mesh_vertices() const;
  rust::Vec<NativeMeshTriangle> mesh_triangles() const;
  rust::Vec<NativeMeshNormal> mesh_normals() const;
  rust::Vec<NativeMeshSide> mesh_smooth_sides() const;

private:
  std::unique_ptr<Impl> impl_;
};

std::unique_ptr<NativeMeshResult> tessellate_body_native(
    const NativeOperationResult& body, double deflection,
    double angular_deflection, std::uint32_t max_triangles) noexcept;

class NativeVolumeMeshResult final {
public:
  struct Impl;

  explicit NativeVolumeMeshResult(std::unique_ptr<Impl> impl) noexcept;
  ~NativeVolumeMeshResult();
  NativeVolumeMeshResult(NativeVolumeMeshResult&&) noexcept;
  NativeVolumeMeshResult& operator=(NativeVolumeMeshResult&&) noexcept;
  NativeVolumeMeshResult(const NativeVolumeMeshResult&) = delete;
  NativeVolumeMeshResult& operator=(const NativeVolumeMeshResult&) = delete;

  std::uint8_t volume_mesh_status_code() const noexcept;
  rust::String volume_mesh_diagnostic() const;
  rust::Vec<NativeMeshVertex> volume_mesh_vertices() const;
  rust::Vec<NativeVolumeMeshTetrahedron> volume_mesh_tetrahedra() const;
  rust::Vec<NativeMeshTriangle> volume_mesh_boundary_triangles() const;

private:
  std::unique_ptr<Impl> impl_;
};

std::unique_ptr<NativeVolumeMeshResult> volume_mesh_body_native(
    const NativeOperationResult& body, double deflection,
    double angular_deflection, std::uint32_t max_tetrahedra) noexcept;

} // namespace ketchup::exact
