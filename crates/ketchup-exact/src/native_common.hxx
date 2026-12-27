#pragma once

// Declarations shared by the native translation units: result construction,
// evidence, history records, status codes and the exception guard.

#include "ketchup_exact.hxx"
#include "ketchup-exact/src/lib.rs.h"

#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BOPAlgo_Splitter.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <Precision.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_FindPlane.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRep_Builder.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepTools.hxx>
#include <Poly_Triangulation.hxx>
#include <TopLoc_Location.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GeomAbs_Shape.hxx>
#include <GeomAbs_CurveType.hxx>
#include <GeomAbs_JoinType.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_Plane.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <Standard_Failure.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <Quantity_Color.hxx>
#include <TDataStd_Name.hxx>
#include <TDF_Tool.hxx>
#include <TDocStd_Document.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <IGESCAFControl_Reader.hxx>
#include <IGESCAFControl_Writer.hxx>
#include <IGESControl_Controller.hxx>
#include <IGESControl_Reader.hxx>
#include <IGESControl_Writer.hxx>
#include <Interface_Static.hxx>
#include <IGESData_GlobalSection.hxx>
#include <IGESData_IGESModel.hxx>
#include <TopAbs_Orientation.hxx>
#include <TopAbs_ShapeEnum.hxx>
#include <TopAbs_State.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_List.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TColgp_Array1OfPnt.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Circ.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Dir.hxx>
#include <gp_GTrsf.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>
#include <gp_Pnt.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <exception>
#include <functional>
#include <iomanip>
#include <limits>
#include <memory>
#include <map>
#include <mutex>
#include <optional>
#include <set>
#include <sstream>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>


namespace ketchup::exact {

inline constexpr std::uint8_t STATUS_OK = 0;
inline constexpr std::uint8_t STATUS_INVALID_PARAMETER = 1;
inline constexpr std::uint8_t STATUS_NON_FINITE_PARAMETER = 2;
inline constexpr std::uint8_t STATUS_NO_GEOMETRIC_CHANGE = 3;
inline constexpr std::uint8_t STATUS_DEGENERATE_OPERATION = 4;
inline constexpr std::uint8_t STATUS_INVALID_SHAPE = 5;
inline constexpr std::uint8_t STATUS_BACKEND_EXCEPTION = 6;
inline constexpr std::uint8_t STATUS_NULL_RESULT = 7;

// OCCT's STEP and IGES translators share process-wide state (the registered
// translation controllers and the Interface_Static parameters a writer
// switches), so every STEP and IGES read and write in this process holds this
// one lock.
inline std::mutex& exchange_translation_mutex() {
  static std::mutex value;
  return value;
}

struct HistoryRecord {
  std::string semantic_role;
  std::string relation;
  std::string source_element_id;
  std::uint32_t output_ordinal = 0;
  bool output_present = false;
};

struct EdgeHistoryRecord {
  std::string semantic_role;
  std::string relation;
  std::string source_element_id;
  std::uint32_t output_ordinal = 0;
  bool output_present = false;
};

// One shape an import left out of a part: its ordinal among the part's shapes,
// its kind ("solid", "shell", ...), the source file entity it was read from (0
// when unknown) and why it was refused.
struct RejectedShapeRecord {
  std::uint32_t ordinal = 0;
  std::string kind;
  std::uint32_t source_entity = 0;
  std::string reason;
};

const NativeTolerances& tolerances() noexcept;

struct NativeOperationResult::Impl {
  std::uint8_t status = STATUS_NULL_RESULT;
  std::string diagnostic = "Native operation did not produce a result";
  TopoDS_Shape shape;
  NativeTopologySummary summary{};
  std::vector<NativeFaceEvidence> faces;
  std::vector<NativeEdgeEvidence> edges;
  std::vector<NativeFaceEdgeEvidence> face_edges;
  std::vector<NativeEdgeFaceEvidence> edge_faces;
  std::vector<HistoryRecord> history;
  std::vector<EdgeHistoryRecord> edge_history;
  std::vector<RejectedShapeRecord> rejected;
  // Shapes of an imported part kept only after a repair, the reason of each
  // saying what was wrong and what was done.
  std::vector<RejectedShapeRecord> repaired;
};

std::uint32_t count_subshapes(const TopoDS_Shape& shape, TopAbs_ShapeEnum kind);

// Repair of broken imported parts (native_repair.cc, #2985 SI-4).
std::uint32_t free_edge_count(const TopoDS_Shape& shape);
std::uint32_t open_solid_edges(const TopoDS_Shape& shape);
TopoDS_Shape sewn(const TopoDS_Shape& shape, std::uint32_t& joined);
std::string repaired_closeness(const TopoDS_Shape& repaired);
TopoDS_Shape repaired_shape(const TopoDS_Shape& shape, const std::string& defect,
                            std::string (*defect_of)(const TopoDS_Shape&), std::string& repair,
                            std::string& still);

// The faces and edges of one finished shape by ordinal (TopExp::MapShapes
// order), each mapped once, when first asked. An operation makes one index of
// its result and of each input and asks it for every history record, so a
// shell or fillet of a body with thousands of faces maps them once instead of
// once per record (review 2026-10-18 EX-11). Make it only after the shape is
// complete: a map, once made, does not see faces added later.
class ShapeIndex {
 public:
  explicit ShapeIndex(const TopoDS_Shape& shape) : shape_(shape) {}
  ShapeIndex(const ShapeIndex&) = delete;
  ShapeIndex& operator=(const ShapeIndex&) = delete;

  const TopoDS_Shape& shape() const { return shape_; }
  TopoDS_Face face(std::uint32_t ordinal) const;
  TopoDS_Edge edge(std::uint32_t ordinal) const;
  std::pair<std::uint32_t, bool> face_ordinal(const TopoDS_Shape& candidate) const;
  std::pair<std::uint32_t, bool> edge_ordinal(const TopoDS_Shape& candidate) const;

 private:
  const TopTools_IndexedMapOfShape& map(
      std::optional<TopTools_IndexedMapOfShape>& slot, TopAbs_ShapeEnum kind) const;

  TopoDS_Shape shape_;
  mutable std::optional<TopTools_IndexedMapOfShape> faces_;
  mutable std::optional<TopTools_IndexedMapOfShape> edges_;
};

// The only face of a non-solid single-face surface body, or null.
TopoDS_Face single_surface_face(const NativeOperationResult& body);

HistoryRecord history_record(
    std::string role,
    std::string relation,
    std::string source,
    const ShapeIndex& result,
    const TopoDS_Shape& output);

EdgeHistoryRecord edge_history_record(
    std::string role,
    std::string relation,
    std::string source,
    const ShapeIndex& result,
    const TopoDS_Shape& output);

std::string standard_failure_message(const Standard_Failure& failure);

std::unique_ptr<NativeOperationResult> error_result(
    std::uint8_t status, std::string diagnostic) noexcept;

bool oriented_planar_face_normal(const TopoDS_Face& face, gp_Dir& normal);

// The largest constant radius (fillet) or distance (chamfer) below `amount`
// that finishes every one of `edges` of `shape` into a valid shape, on a grid
// of three significant digits of `amount`; every figure returned was built.
// Zero when not even the smallest step fits.
double largest_fitting_finish(
    const TopoDS_Shape& shape, const std::vector<TopoDS_Edge>& edges, double amount, bool fillet);

// "; the largest radius found to fit is 19.9 mm" for a refused finish.
std::string largest_fit_hint(double largest, bool fillet);

NativeFaceEvidence inspect_face(const TopoDS_Face& face, std::uint32_t ordinal);

// The box BRepBndLib::AddOptimal(shape, box, false, false) gives, its faces
// boxed side by side.
Bnd_Box optimal_bounds(const TopoDS_Shape& shape);

NativeEdgeEvidence inspect_edge(const TopoDS_Edge& edge, std::uint32_t ordinal);

std::unique_ptr<NativeOperationResult> success_result(
    TopoDS_Shape shape,
    std::vector<HistoryRecord> history,
    bool allow_multi_solid = false,
    bool allow_planar_face = false,
    std::vector<EdgeHistoryRecord> edge_history = {},
    bool allow_surface = false);

// A Loft through `wires` along `guide` with every section across the guide
// stretched so its border meets `rail` (native_loft_rail.cc).
std::unique_ptr<NativeOperationResult> loft_stretched_to_rail(
    const TopoDS_Wire& guide, const TopoDS_Wire& rail, const std::vector<TopoDS_Wire>& wires,
    std::uint8_t continuity, bool make_solid);

// The outline of a section at `origin` with its first coordinate along `u` and
// its second along `v`; null when it makes no wire (native_sweep.cc).
TopoDS_Wire section_wire(
    rust::Slice<const NativeSegment> profile, const gp_Pnt& origin, const gp_Vec& u,
    const gp_Vec& v);

// Sweeps `section` along the spine of `pipe` to a solid, its height on `up` or,
// without, with the least twist; false when it fails (native_sweep.cc).
bool build_pipe(BRepOffsetAPI_MakePipeShell& pipe, const TopoDS_Wire& section, const gp_Vec* up);

// A profile swept along a flat path square to `up` that turns sharply after the
// lines at `corners`, mitred there (native_mitred_sweep.cc).
std::unique_ptr<NativeOperationResult> mitred_sweep(
    rust::Slice<const NativeSegment> profile, rust::Slice<const NativeSegment> path,
    const gp_Vec& up, const std::set<std::size_t>& corners, bool closed);

// Every edge of a convex polyhedron rounded by `radius` when the rounds use up
// whole faces; a null shape for any other body (native_full_round.cc).
TopoDS_Shape full_round_of_convex_polyhedron(const TopoDS_Shape& body, double radius);

inline gp_Pnt planar_point(const NativePoint& point, double z) {
  return gp_Pnt(point.x, point.y, z);
}

inline gp_Pnt spatial_point(const NativePoint& point) {
  return gp_Pnt(point.x, point.y, point.z);
}

inline bool same_point(const NativePoint& left, const NativePoint& right) {
  return left.x == right.x && left.y == right.y && left.z == right.z;
}

// Every coordinate and the radius of the segment is finite and within limit.
bool segment_bounded(const NativeSegment& segment, double limit);

// The cubic Bezier of a planar segment, lifted to height z.
TopoDS_Edge cubic_bezier_edge(const NativeSegment& segment, double z);

// The edge of one spatial line, circular arc (about its normal) or cubic
// Bezier segment; null when the segment does not make an edge.
TopoDS_Edge spatial_segment_edge(const NativeSegment& segment);

template <typename Operation>
std::unique_ptr<NativeOperationResult> guarded(Operation&& operation) noexcept {
  try {
    return std::invoke(std::forward<Operation>(operation));
  } catch (const Standard_Failure& failure) {
    return error_result(STATUS_BACKEND_EXCEPTION, standard_failure_message(failure));
  } catch (const std::exception& failure) {
    return error_result(STATUS_BACKEND_EXCEPTION, failure.what());
  } catch (...) {
    return error_result(STATUS_BACKEND_EXCEPTION, "Unknown native backend exception");
  }
}

// The two-shape BRepAlgoAPI constructors already run a full Build() in the
// default destructive mode, which may grow tolerances of the (cached, shared)
// inputs; a later Build() then repeats the work on altered inputs. Start from
// an empty operation instead, configure it here and Build() it exactly once.
template <typename Operation>
void configure_boolean(Operation& operation, const TopoDS_Shape& argument, const TopoDS_Shape& tool) {
  NCollection_List<TopoDS_Shape> arguments, tools;
  arguments.Append(argument);
  tools.Append(tool);
  operation.SetArguments(arguments);
  operation.SetTools(tools);
  operation.SetNonDestructive(true);
}

template <typename Operation>
void append_propagated_history(
    std::vector<HistoryRecord>& history,
    Operation& operation,
    const ShapeIndex& result,
    const NativeOperationResult::Impl& source) {
  const ShapeIndex source_index(source.shape);
  for (const HistoryRecord& source_history : source.history) {
    if (!source_history.output_present) {
      continue;
    }
    const TopoDS_Face source_face = source_index.face(source_history.output_ordinal);
    if (source_face.IsNull()) {
      continue;
    }
    if (operation.IsDeleted(source_face)) {
      history.push_back(HistoryRecord{
          source_history.semantic_role,
          "deleted",
          source_history.source_element_id,
          0,
          false});
    }
    const NCollection_List<TopoDS_Shape>& modified = operation.Modified(source_face);
    for (NCollection_List<TopoDS_Shape>::Iterator iterator(modified);
         iterator.More(); iterator.Next()) {
      history.push_back(history_record(
          source_history.semantic_role,
          "modified",
          source_history.source_element_id,
          result,
          iterator.Value()));
    }
    const NCollection_List<TopoDS_Shape>& generated = operation.Generated(source_face);
    for (NCollection_List<TopoDS_Shape>::Iterator iterator(generated);
         iterator.More(); iterator.Next()) {
      history.push_back(history_record(
          source_history.semantic_role,
          "generated",
          source_history.source_element_id,
          result,
          iterator.Value()));
    }
    if (!operation.IsDeleted(source_face) && modified.IsEmpty() && generated.IsEmpty()) {
      history.push_back(history_record(
          source_history.semantic_role,
          "unchanged",
          source_history.source_element_id,
          result,
          source_face));
    }
  }
}

template <typename Operation>
void append_propagated_edge_history(
    std::vector<EdgeHistoryRecord>& history,
    Operation& operation,
    const ShapeIndex& result,
    const NativeOperationResult::Impl& source) {
  const ShapeIndex source_index(source.shape);
  for (const EdgeHistoryRecord& source_history : source.edge_history) {
    if (!source_history.output_present) {
      continue;
    }
    const TopoDS_Edge source_edge = source_index.edge(source_history.output_ordinal);
    if (source_edge.IsNull()) {
      continue;
    }
    if (operation.IsDeleted(source_edge)) {
      history.push_back(EdgeHistoryRecord{
          source_history.semantic_role,
          "deleted",
          source_history.source_element_id,
          0,
          false});
    }
    const NCollection_List<TopoDS_Shape>& modified = operation.Modified(source_edge);
    for (NCollection_List<TopoDS_Shape>::Iterator iterator(modified);
         iterator.More(); iterator.Next()) {
      history.push_back(edge_history_record(
          source_history.semantic_role,
          "modified",
          source_history.source_element_id,
          result,
          iterator.Value()));
    }
    const NCollection_List<TopoDS_Shape>& generated = operation.Generated(source_edge);
    for (NCollection_List<TopoDS_Shape>::Iterator iterator(generated);
         iterator.More(); iterator.Next()) {
      history.push_back(edge_history_record(
          source_history.semantic_role,
          "generated",
          source_history.source_element_id,
          result,
          iterator.Value()));
    }
    if (!operation.IsDeleted(source_edge) && modified.IsEmpty() && generated.IsEmpty()) {
      history.push_back(edge_history_record(
          source_history.semantic_role,
          "unchanged",
          source_history.source_element_id,
          result,
          source_edge));
    }
  }
}
} // namespace ketchup::exact
