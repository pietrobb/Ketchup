#include "native_common.hxx"

#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Message_PrinterOStream.hxx>
#include <OSD_Parallel.hxx>
#include <cstring>

namespace ketchup::exact {

// OCCT's default messenger prints warnings (a STEP reader's, for one) on
// std::cout. A worker's stdout carries its binary reply frames, so the kernel
// prints on std::cerr instead (review 2026-10-17 EX-4). True only when every
// printer left on the messenger writes to std::cerr.
bool route_kernel_messages_to_stderr_native() noexcept {
  try {
    const occ::handle<Message_Messenger>& messenger = Message::DefaultMessenger();
    messenger->RemovePrinters(STANDARD_TYPE(Message_PrinterOStream));
    messenger->AddPrinter(new Message_PrinterOStream("cerr", false));
    const auto& printers = messenger->Printers();
    if (printers.IsEmpty()) {
      return false;
    }
    for (const occ::handle<Message_Printer>& printer : printers) {
      const auto stream = occ::down_cast<Message_PrinterOStream>(printer);
      if (stream.IsNull() || &stream->GetStream() != &std::cerr) {
        return false;
      }
    }
    return true;
  } catch (...) {
    return false;
  }
}


// The tolerances and numeric guards of ketchup-tolerance; native code compares
// geometry only against these values.
const NativeTolerances& tolerances() noexcept {
  static const NativeTolerances values = native_tolerances();
  return values;
}

std::uint32_t count_subshapes(const TopoDS_Shape& shape, TopAbs_ShapeEnum kind) {
  std::uint32_t count = 0;
  for (TopExp_Explorer explorer(shape, kind); explorer.More(); explorer.Next()) {
    ++count;
  }
  return count;
}

namespace {

thread_local std::uint64_t shape_maps_built = 0;

std::pair<std::uint32_t, bool> ordinal_in(
    const TopTools_IndexedMapOfShape& map, const TopoDS_Shape& candidate) {
  const Standard_Integer index = map.FindIndex(candidate);
  return index > 0
             ? std::pair<std::uint32_t, bool>{static_cast<std::uint32_t>(index - 1), true}
             : std::pair<std::uint32_t, bool>{0, false};
}

}  // namespace

std::uint64_t shape_maps_built_native() noexcept {
  return shape_maps_built;
}

const TopTools_IndexedMapOfShape& ShapeIndex::map(
    std::optional<TopTools_IndexedMapOfShape>& slot, TopAbs_ShapeEnum kind) const {
  if (!slot) {
    slot.emplace();
    TopExp::MapShapes(shape_, kind, *slot);
    ++shape_maps_built;
  }
  return *slot;
}

TopoDS_Face ShapeIndex::face(std::uint32_t ordinal) const {
  const TopTools_IndexedMapOfShape& faces = map(faces_, TopAbs_FACE);
  const Standard_Integer index = static_cast<Standard_Integer>(ordinal) + 1;
  return index <= faces.Extent() ? TopoDS::Face(faces(index)) : TopoDS_Face();
}

TopoDS_Edge ShapeIndex::edge(std::uint32_t ordinal) const {
  const TopTools_IndexedMapOfShape& edges = map(edges_, TopAbs_EDGE);
  const Standard_Integer index = static_cast<Standard_Integer>(ordinal) + 1;
  return index <= edges.Extent() ? TopoDS::Edge(edges(index)) : TopoDS_Edge();
}

std::pair<std::uint32_t, bool> ShapeIndex::face_ordinal(const TopoDS_Shape& candidate) const {
  return ordinal_in(map(faces_, TopAbs_FACE), candidate);
}

std::pair<std::uint32_t, bool> ShapeIndex::edge_ordinal(const TopoDS_Shape& candidate) const {
  return ordinal_in(map(edges_, TopAbs_EDGE), candidate);
}

HistoryRecord history_record(
    std::string role,
    std::string relation,
    std::string source,
    const ShapeIndex& result,
    const TopoDS_Shape& output) {
  const auto [ordinal, present] = result.face_ordinal(output);
  return HistoryRecord{
      std::move(role), std::move(relation), std::move(source), ordinal, present};
}

EdgeHistoryRecord edge_history_record(
    std::string role,
    std::string relation,
    std::string source,
    const ShapeIndex& result,
    const TopoDS_Shape& output) {
  const auto [ordinal, present] = result.edge_ordinal(output);
  return EdgeHistoryRecord{
      std::move(role), std::move(relation), std::move(source), ordinal, present};
}

std::string standard_failure_message(const Standard_Failure& failure) {
  const char* message = failure.what();
  return message == nullptr ? "OCCT Standard_Failure without a message" : message;
}

std::unique_ptr<NativeOperationResult> error_result(
    std::uint8_t status, std::string diagnostic) noexcept {
  try {
    auto impl = std::make_unique<NativeOperationResult::Impl>();
    impl->status = status;
    impl->diagnostic = std::move(diagnostic);
    return std::make_unique<NativeOperationResult>(std::move(impl));
  } catch (...) {
    return nullptr;
  }
}

bool oriented_planar_face_normal(const TopoDS_Face& face, gp_Dir& normal) {
  double u0, u1, v0, v1;
  BRepTools::UVBounds(face, u0, u1, v0, v1);
  const auto surface = BRep_Tool::Surface(face);
  // The pcurves of a face may reach slightly past the domain of a
  // non-periodic surface (SolidWorks exports do);
  // trimming outside the domain throws, so measure the face within it.
  double surface_u0, surface_u1, surface_v0, surface_v1;
  surface->Bounds(surface_u0, surface_u1, surface_v0, surface_v1);
  if (!surface->IsUPeriodic()) {
    u0 = std::max(u0, surface_u0);
    u1 = std::min(u1, surface_u1);
  }
  if (!surface->IsVPeriodic()) {
    v0 = std::max(v0, surface_v0);
    v1 = std::min(v1, surface_v1);
  }
  if (!std::isfinite(u0) || !std::isfinite(u1) || !std::isfinite(v0)
      || !std::isfinite(v1) || u1 <= u0 || v1 <= v0) {
    return false;
  }
  const occ::handle<Geom_Surface> trimmed =
      new Geom_RectangularTrimmedSurface(surface, u0, u1, v0, v1);
  const GeomLib_IsPlanarSurface planar(trimmed, tolerances().linear_mm);
  if (!planar.IsPlanar()) {
    return false;
  }
  gp_Pnt point;
  gp_Vec du, dv;
  surface->D1((u0 + u1) * 0.5, (v0 + v1) * 0.5, point, du, dv);
  const gp_Vec cross = du.Crossed(dv);
  if (cross.SquareMagnitude() <= tolerances().negligible * tolerances().negligible) {
    return false;
  }
  normal = gp_Dir(cross);
  if (face.Orientation() == TopAbs_REVERSED) {
    normal.Reverse();
  }
  return true;
}

NativeFaceEvidence inspect_face(const TopoDS_Face& face, std::uint32_t ordinal) {
  GProp_GProps properties;
  BRepGProp::SurfaceProperties(face, properties);
  const gp_Pnt centre = properties.CentreOfMass();

  Bnd_Box bounds;
  BRepBndLib::Add(face, bounds);
  double min_x = 0.0;
  double min_y = 0.0;
  double min_z = 0.0;
  double max_x = 0.0;
  double max_y = 0.0;
  double max_z = 0.0;
  bounds.Get(min_x, min_y, min_z, max_x, max_y, max_z);

  std::string surface_kind = "other";
  double normal_x = 0.0;
  double normal_y = 0.0;
  double normal_z = 0.0;
  bool has_axis = false;
  double axis_origin_x = 0.0;
  double axis_origin_y = 0.0;
  double axis_origin_z = 0.0;
  double axis_direction_x = 0.0;
  double axis_direction_y = 0.0;
  double axis_direction_z = 0.0;
  bool has_cone = false;
  double cone_axis_x = 0.0;
  double cone_axis_y = 0.0;
  double cone_axis_z = 0.0;
  double cone_normal_x = 0.0;
  double cone_normal_y = 0.0;
  double cone_normal_z = 0.0;
  gp_Dir normal;
  if (oriented_planar_face_normal(face, normal)) {
    surface_kind = "plane";
    normal_x = normal.X();
    normal_y = normal.Y();
    normal_z = normal.Z();
  } else {
    BRepAdaptor_Surface surface(face);
    if (surface.GetType() == GeomAbs_Cylinder) {
      surface_kind = "cylinder";
      const gp_Ax1 axis = surface.Cylinder().Axis();
      const gp_Pnt origin = axis.Location();
      const gp_Dir direction = axis.Direction();
      has_axis = true;
      axis_origin_x = origin.X();
      axis_origin_y = origin.Y();
      axis_origin_z = origin.Z();
      axis_direction_x = direction.X();
      axis_direction_y = direction.Y();
      axis_direction_z = direction.Z();
    } else if (surface.GetType() == GeomAbs_Cone) {
      // The angle of a cone's normal to its axis is the same everywhere, so the
      // oriented normal at one interior point gives it exactly. Kept out of the
      // face fingerprint so existing face references do not change.
      double u0, u1, v0, v1;
      BRepTools::UVBounds(face, u0, u1, v0, v1);
      gp_Pnt point;
      gp_Vec du, dv;
      surface.D1((u0 + u1) * 0.5, (v0 + v1) * 0.5, point, du, dv);
      const gp_Vec cross = du.Crossed(dv);
      if (std::isfinite(u0) && std::isfinite(u1) && std::isfinite(v0) && std::isfinite(v1)
          && cross.SquareMagnitude() > tolerances().negligible * tolerances().negligible) {
        gp_Dir cone_normal(cross);
        if (face.Orientation() == TopAbs_REVERSED) {
          cone_normal.Reverse();
        }
        const gp_Dir axis = surface.Cone().Axis().Direction();
        has_cone = true;
        cone_axis_x = axis.X();
        cone_axis_y = axis.Y();
        cone_axis_z = axis.Z();
        cone_normal_x = cone_normal.X();
        cone_normal_y = cone_normal.Y();
        cone_normal_z = cone_normal.Z();
      }
    }
  }

  return NativeFaceEvidence{
      ordinal,
      rust::String(surface_kind),
      properties.Mass(),
      centre.X(),
      centre.Y(),
      centre.Z(),
      normal_x,
      normal_y,
      normal_z,
      has_axis,
      axis_origin_x,
      axis_origin_y,
      axis_origin_z,
      axis_direction_x,
      axis_direction_y,
      axis_direction_z,
      min_x,
      min_y,
      min_z,
      max_x,
      max_y,
      max_z,
      [&face] {
        TopTools_IndexedMapOfShape edges;
        TopExp::MapShapes(face, TopAbs_EDGE, edges);
        return static_cast<std::uint32_t>(edges.Extent());
      }(),
      has_cone,
      cone_axis_x,
      cone_axis_y,
      cone_axis_z,
      cone_normal_x,
      cone_normal_y,
      cone_normal_z};
}

NativeEdgeEvidence inspect_edge(const TopoDS_Edge& edge, std::uint32_t ordinal) {
  // A degenerated edge (the apex of a cone, the pole of a sphere) is a point
  // in space; its curve, if any, says nothing, so it is reported as that point.
  if (const TopoDS_Vertex vertex = TopExp::FirstVertex(edge);
      BRep_Tool::Degenerated(edge) && !vertex.IsNull()) {
    const gp_Pnt point = BRep_Tool::Pnt(vertex);
    return NativeEdgeEvidence{
        ordinal, rust::String("degenerate"), 0.0,
        point.X(), point.Y(), point.Z(),
        point.X(), point.Y(), point.Z(),
        point.X(), point.Y(), point.Z(),
        BRep_Tool::IsClosed(edge), false, false, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
  }
  GProp_GProps properties;
  BRepGProp::LinearProperties(edge, properties);
  const gp_Pnt centroid = properties.CentreOfMass();

  Bnd_Box bounds;
  BRepBndLib::Add(edge, bounds);
  double min_x = 0.0;
  double min_y = 0.0;
  double min_z = 0.0;
  double max_x = 0.0;
  double max_y = 0.0;
  double max_z = 0.0;
  bounds.Get(min_x, min_y, min_z, max_x, max_y, max_z);

  BRepAdaptor_Curve curve(edge);
  std::string curve_kind = "other";
  switch (curve.GetType()) {
    case GeomAbs_Line: curve_kind = "line"; break;
    case GeomAbs_Circle: curve_kind = "circle"; break;
    case GeomAbs_Ellipse: curve_kind = "ellipse"; break;
    case GeomAbs_Hyperbola: curve_kind = "hyperbola"; break;
    case GeomAbs_Parabola: curve_kind = "parabola"; break;
    case GeomAbs_BezierCurve: curve_kind = "bezier"; break;
    case GeomAbs_BSplineCurve: curve_kind = "bspline"; break;
    case GeomAbs_OffsetCurve: curve_kind = "offset"; break;
    default: break;
  }

  bool has_circle = false;
  bool has_axis = false;
  double circle_radius_mm = 0.0;
  double axis_origin_x = 0.0;
  double axis_origin_y = 0.0;
  double axis_origin_z = 0.0;
  double axis_direction_x = 0.0;
  double axis_direction_y = 0.0;
  double axis_direction_z = 0.0;
  if (curve.GetType() == GeomAbs_Line) {
    const gp_Pnt start = curve.Value(curve.FirstParameter());
    const gp_Pnt end = curve.Value(curve.LastParameter());
    const gp_Dir direction(gp_Vec(start, end));
    has_axis = true;
    axis_origin_x = start.X();
    axis_origin_y = start.Y();
    axis_origin_z = start.Z();
    axis_direction_x = direction.X();
    axis_direction_y = direction.Y();
    axis_direction_z = direction.Z();
  } else if (curve.GetType() == GeomAbs_Circle) {
    const gp_Circ circle = curve.Circle();
    const gp_Ax1 axis = circle.Axis();
    has_circle = true;
    has_axis = true;
    circle_radius_mm = circle.Radius();
    axis_origin_x = axis.Location().X();
    axis_origin_y = axis.Location().Y();
    axis_origin_z = axis.Location().Z();
    axis_direction_x = axis.Direction().X();
    axis_direction_y = axis.Direction().Y();
    axis_direction_z = axis.Direction().Z();
  }

  return NativeEdgeEvidence{
      ordinal,
      rust::String(curve_kind),
      properties.Mass(),
      centroid.X(),
      centroid.Y(),
      centroid.Z(),
      min_x,
      min_y,
      min_z,
      max_x,
      max_y,
      max_z,
      BRep_Tool::IsClosed(edge),
      has_circle,
      has_axis,
      circle_radius_mm,
      axis_origin_x,
      axis_origin_y,
      axis_origin_z,
      axis_direction_x,
      axis_direction_y,
      axis_direction_z};
}

namespace {
// A test asks for each box to be taken whole too and compared (#2985 SI-3).
thread_local bool cross_check_bounds = false;
thread_local std::uint64_t bounds_cross_checked = 0;
thread_local std::uint64_t bounds_differing = 0;

bool same_box(const Bnd_Box& left, const Bnd_Box& right) {
  if (left.IsVoid() || right.IsVoid()) return left.IsVoid() == right.IsVoid();
  double a[6];
  double b[6];
  left.Get(a[0], a[1], a[2], a[3], a[4], a[5]);
  right.Get(b[0], b[1], b[2], b[3], b[4], b[5]);
  return std::memcmp(a, b, sizeof a) == 0;
}
}  // namespace

void cross_check_bounds_on_this_thread_native(bool on) noexcept { cross_check_bounds = on; }

std::uint64_t bounds_cross_checked_on_this_thread_native() noexcept {
  return bounds_cross_checked;
}

std::uint64_t bounds_differing_on_this_thread_native() noexcept { return bounds_differing; }

Bnd_Box optimal_bounds(const TopoDS_Shape& shape) {
  // BRepBndLib::AddOptimal(shape, box, false, false) takes the box of each
  // face on its own and widens the shape's box to it, then adds the edges
  // outside faces and the vertices outside edges. The faces' boxes are taken
  // here side by side, since one part of a large STEP file spent 19 s of its
  // 23 s check in them; widening a box to the same boxes in any order gives
  // the same box.
  std::vector<TopoDS_Shape> faces;
  for (TopExp_Explorer face(shape, TopAbs_FACE); face.More(); face.Next()) {
    faces.push_back(face.Current());
  }
  std::vector<Bnd_Box> face_bounds(faces.size());
  std::vector<char> raised(faces.size(), 0);
  // A worker running beside others takes one thread (review 2026-10-26 EX-40).
  const bool one_thread = std::getenv("KETCHUP_EXACT_ONE_THREAD") != nullptr;
  OSD_Parallel::For(
      0,
      static_cast<int>(faces.size()),
      [&](int index) {
        try {
          BRepBndLib::AddOptimal(faces[index], face_bounds[index], false, false);
        } catch (...) {
          raised[index] = 1;
        }
      },
      one_thread);
  Bnd_Box bounds;
  for (std::size_t index = 0; index < faces.size(); ++index) {
    if (raised[index] != 0) {
      // Raises here again, on the caller's thread, as the whole-shape call did.
      Bnd_Box again;
      BRepBndLib::AddOptimal(faces[index], again, false, false);
    }
    if (!face_bounds[index].IsVoid()) {
      double min_x, min_y, min_z, max_x, max_y, max_z;
      face_bounds[index].Get(min_x, min_y, min_z, max_x, max_y, max_z);
      bounds.Update(min_x, min_y, min_z, max_x, max_y, max_z);
    }
  }
  for (TopExp_Explorer edge(shape, TopAbs_EDGE, TopAbs_FACE); edge.More(); edge.Next()) {
    BRepBndLib::AddOptimal(edge.Current(), bounds, false, false);
  }
  for (TopExp_Explorer vertex(shape, TopAbs_VERTEX, TopAbs_EDGE); vertex.More(); vertex.Next()) {
    BRepBndLib::AddOptimal(vertex.Current(), bounds, false, false);
  }
  return bounds;
}

std::unique_ptr<NativeOperationResult> success_result(
    TopoDS_Shape shape,
    std::vector<HistoryRecord> history,
    bool allow_multi_solid,
    bool allow_planar_face,
    std::vector<EdgeHistoryRecord> edge_history,
    bool allow_surface) {
  auto impl = std::make_unique<NativeOperationResult::Impl>();
  impl->shape = std::move(shape);
  impl->history = std::move(history);
  impl->edge_history = std::move(edge_history);

  if (impl->shape.IsNull()) {
    impl->status = STATUS_NULL_RESULT;
    impl->diagnostic = "OCCT returned a null shape";
    return std::make_unique<NativeOperationResult>(std::move(impl));
  }

  const BRepCheck_Analyzer analyzer(impl->shape, true);
  // Nobody reads the evidence of an invalid result: an invalid shape costs
  // only its check, e.g. an imported part that fails as a whole before its
  // shapes are checked apart (review 2026-11-01 EX-102).
  if (!analyzer.IsValid()) {
    impl->status = STATUS_INVALID_SHAPE;
    impl->diagnostic = "OCCT result failed the exact-shape validity oracle";
    return std::make_unique<NativeOperationResult>(std::move(impl));
  }
  const std::uint32_t solids = count_subshapes(impl->shape, TopAbs_SOLID);
  GProp_GProps properties;
  BRepGProp::VolumeProperties(impl->shape, properties);
  const double volume = (allow_planar_face || allow_surface) && solids == 0
      ? 0.0
      : properties.Mass();
  // Unit-density mass properties of a closed solid: OCCT's centre of mass and
  // its matrix of inertia about that centre (see topology_summary in lib.rs).
  const bool has_mass = solids > 0 && volume > 0.0;
  const gp_Pnt centre = has_mass ? properties.CentreOfMass() : gp_Pnt();
  const gp_Mat inertia = has_mass ? properties.MatrixOfInertia() : gp_Mat();

  TopTools_IndexedMapOfShape vertices;
  TopTools_IndexedMapOfShape edges;
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(impl->shape, TopAbs_VERTEX, vertices);
  TopExp::MapShapes(impl->shape, TopAbs_EDGE, edges);
  TopExp::MapShapes(impl->shape, TopAbs_FACE, faces);

  const Bnd_Box bounds = optimal_bounds(impl->shape);
  if (cross_check_bounds) {
    Bnd_Box whole;
    BRepBndLib::AddOptimal(impl->shape, whole, false, false);
    ++bounds_cross_checked;
    if (!same_box(bounds, whole)) ++bounds_differing;
  }
  double min_x = 0.0;
  double min_y = 0.0;
  double min_z = 0.0;
  double max_x = 0.0;
  double max_y = 0.0;
  double max_z = 0.0;
  bounds.Get(min_x, min_y, min_z, max_x, max_y, max_z);

  impl->summary = NativeTopologySummary{
      static_cast<std::uint32_t>(vertices.Extent()),
      static_cast<std::uint32_t>(edges.Extent()),
      count_subshapes(impl->shape, TopAbs_WIRE),
      static_cast<std::uint32_t>(faces.Extent()),
      count_subshapes(impl->shape, TopAbs_SHELL),
      solids,
      volume,
      min_x,
      min_y,
      min_z,
      max_x,
      max_y,
      max_z,
      has_mass,
      centre.X(),
      centre.Y(),
      centre.Z(),
      inertia.Value(1, 1),
      inertia.Value(2, 2),
      inertia.Value(3, 3),
      inertia.Value(1, 2),
      inertia.Value(1, 3),
      inertia.Value(2, 3)};

  for (Standard_Integer face_index = 1; face_index <= faces.Extent(); ++face_index) {
    const auto face_ordinal = static_cast<std::uint32_t>(face_index - 1);
    const TopoDS_Face face = TopoDS::Face(faces(face_index));
    impl->faces.push_back(inspect_face(face, face_ordinal));

    TopTools_IndexedMapOfShape boundary_edges;
    TopExp::MapShapes(face, TopAbs_EDGE, boundary_edges);
    for (Standard_Integer boundary_index = 1; boundary_index <= boundary_edges.Extent(); ++boundary_index) {
      const Standard_Integer edge_index = edges.FindIndex(boundary_edges(boundary_index));
      if (edge_index > 0) {
        impl->face_edges.push_back(NativeFaceEdgeEvidence{
            face_ordinal, static_cast<std::uint32_t>(edge_index - 1)});
      }
    }
  }

  TopTools_IndexedDataMapOfShapeListOfShape edge_ancestors;
  TopExp::MapShapesAndAncestors(impl->shape, TopAbs_EDGE, TopAbs_FACE, edge_ancestors);
  for (Standard_Integer edge_index = 1; edge_index <= edges.Extent(); ++edge_index) {
    const TopoDS_Shape& edge = edges(edge_index);
    impl->edges.push_back(inspect_edge(
        TopoDS::Edge(edge), static_cast<std::uint32_t>(edge_index - 1)));
    if (!edge_ancestors.Contains(edge)) {
      continue;
    }
    const TopTools_ListOfShape& adjacent_faces = edge_ancestors.FindFromKey(edge);
    for (NCollection_List<TopoDS_Shape>::Iterator iterator(adjacent_faces); iterator.More(); iterator.Next()) {
      const Standard_Integer face_index = faces.FindIndex(iterator.Value());
      if (face_index > 0) {
        impl->edge_faces.push_back(NativeEdgeFaceEvidence{
            static_cast<std::uint32_t>(edge_index - 1),
            static_cast<std::uint32_t>(face_index - 1)});
      }
    }
  }

  const bool valid_planar_face = allow_planar_face
      && solids == 0
      && faces.Extent() == 1
      && std::isfinite(volume)
      && std::abs(volume) <= tolerances().negligible;
  const bool valid_surface = allow_surface
      && solids == 0
      && faces.Extent() >= 1
      && std::isfinite(volume)
      && std::abs(volume) <= tolerances().negligible;
  const bool valid_solid = !allow_planar_face && !allow_surface
      && ((!allow_multi_solid && solids == 1) || (allow_multi_solid && solids >= 2))
      && std::isfinite(volume)
      && volume > 0.0;
  if (!valid_planar_face && !valid_surface && !valid_solid) {
    impl->status = STATUS_INVALID_SHAPE;
    impl->diagnostic = "OCCT result failed the exact-shape validity oracle";
  } else {
    impl->status = STATUS_OK;
    impl->diagnostic = valid_planar_face
        ? "valid exact planar face"
        : (valid_surface ? "valid exact surface" : "valid exact solid");
  }
  return std::make_unique<NativeOperationResult>(std::move(impl));
}

NativeOperationResult::NativeOperationResult(std::unique_ptr<Impl> impl) noexcept
    : impl_(std::move(impl)) {}
NativeOperationResult::~NativeOperationResult() = default;
NativeOperationResult::NativeOperationResult(NativeOperationResult&&) noexcept = default;
NativeOperationResult& NativeOperationResult::operator=(NativeOperationResult&&) noexcept = default;

std::uint8_t NativeOperationResult::status_code() const noexcept {
  return impl_ == nullptr ? STATUS_NULL_RESULT : impl_->status;
}

rust::String NativeOperationResult::diagnostic() const {
  return rust::String(impl_ == nullptr ? "Missing native result" : impl_->diagnostic);
}

bool NativeOperationResult::valid() const noexcept {
  return impl_ != nullptr && impl_->status == STATUS_OK;
}

NativeTopologySummary NativeOperationResult::topology_summary() const noexcept {
  return impl_ == nullptr ? NativeTopologySummary{} : impl_->summary;
}

rust::Vec<NativeFaceEvidence> NativeOperationResult::face_evidence() const {
  rust::Vec<NativeFaceEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->faces.size());
    for (const NativeFaceEvidence& face : impl_->faces) {
      output.push_back(face);
    }
  }
  return output;
}

rust::Vec<NativeEdgeEvidence> NativeOperationResult::edge_evidence() const {
  rust::Vec<NativeEdgeEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->edges.size());
    for (const NativeEdgeEvidence& edge : impl_->edges) {
      output.push_back(edge);
    }
  }
  return output;
}

rust::Vec<NativeFaceEdgeEvidence> NativeOperationResult::face_edge_evidence() const {
  rust::Vec<NativeFaceEdgeEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->face_edges.size());
    for (const NativeFaceEdgeEvidence& entry : impl_->face_edges) {
      output.push_back(entry);
    }
  }
  return output;
}

rust::Vec<NativeEdgeFaceEvidence> NativeOperationResult::edge_face_evidence() const {
  rust::Vec<NativeEdgeFaceEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->edge_faces.size());
    for (const NativeEdgeFaceEvidence& entry : impl_->edge_faces) {
      output.push_back(entry);
    }
  }
  return output;
}

rust::Vec<NativeHistoryEvidence> NativeOperationResult::history_evidence() const {
  rust::Vec<NativeHistoryEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->history.size());
    for (const HistoryRecord& record : impl_->history) {
      output.push_back(NativeHistoryEvidence{
          rust::String(record.semantic_role),
          rust::String(record.relation),
          rust::String(record.source_element_id),
          record.output_ordinal,
          record.output_present});
    }
  }
  return output;
}

rust::Vec<NativeEdgeHistoryEvidence> NativeOperationResult::edge_history_evidence() const {
  rust::Vec<NativeEdgeHistoryEvidence> output;
  if (impl_ != nullptr) {
    output.reserve(impl_->edge_history.size());
    for (const EdgeHistoryRecord& record : impl_->edge_history) {
      output.push_back(NativeEdgeHistoryEvidence{
          rust::String(record.semantic_role),
          rust::String(record.relation),
          rust::String(record.source_element_id),
          record.output_ordinal,
          record.output_present});
    }
  }
  return output;
}

namespace {

rust::Vec<NativeRejectedShape> shape_records(const std::vector<RejectedShapeRecord>& records) {
  rust::Vec<NativeRejectedShape> output;
  output.reserve(records.size());
  for (const RejectedShapeRecord& record : records) {
    output.push_back(NativeRejectedShape{
        record.ordinal,
        rust::String(record.kind),
        record.source_entity,
        rust::String(record.reason)});
  }
  return output;
}

} // namespace

rust::Vec<NativeRejectedShape> NativeOperationResult::rejected_shapes() const {
  return impl_ == nullptr ? rust::Vec<NativeRejectedShape>() : shape_records(impl_->rejected);
}

rust::Vec<NativeRejectedShape> NativeOperationResult::repaired_shapes() const {
  return impl_ == nullptr ? rust::Vec<NativeRejectedShape>() : shape_records(impl_->repaired);
}

const NativeOperationResult::Impl& NativeOperationResult::impl() const noexcept {
  return *impl_;
}

NativeOperationResult::Impl& NativeOperationResult::impl() noexcept {
  return *impl_;
}

bool segment_bounded(const NativeSegment& segment, double limit) {
  const auto bounded = [limit](double value) {
    return std::isfinite(value) && std::abs(value) <= limit;
  };
  for (const NativePoint* point : {&segment.start, &segment.end, &segment.center,
                                   &segment.normal, &segment.control_1, &segment.control_2}) {
    if (!bounded(point->x) || !bounded(point->y) || !bounded(point->z)) return false;
  }
  return bounded(segment.radius);
}

TopoDS_Edge cubic_bezier_edge(const NativeSegment& segment, double z) {
  TColgp_Array1OfPnt poles(1, 4);
  poles.SetValue(1, planar_point(segment.start, z));
  poles.SetValue(2, planar_point(segment.control_1, z));
  poles.SetValue(3, planar_point(segment.control_2, z));
  poles.SetValue(4, planar_point(segment.end, z));
  occ::handle<Geom_BezierCurve> curve = new Geom_BezierCurve(poles);
  BRepBuilderAPI_MakeEdge edge_builder(curve);
  return edge_builder.IsDone() ? edge_builder.Edge() : TopoDS_Edge{};
}

TopoDS_Edge spatial_segment_edge(const NativeSegment& segment) {
  const gp_Pnt start = spatial_point(segment.start);
  const gp_Pnt end = spatial_point(segment.end);
  if (segment.kind == NativeSegmentKind::Line) {
    BRepBuilderAPI_MakeEdge builder(start, end);
    return builder.IsDone() ? builder.Edge() : TopoDS_Edge{};
  }
  if (segment.kind == NativeSegmentKind::CubicBezier) {
    TColgp_Array1OfPnt poles(1, 4);
    poles.SetValue(1, start);
    poles.SetValue(2, spatial_point(segment.control_1));
    poles.SetValue(3, spatial_point(segment.control_2));
    poles.SetValue(4, end);
    occ::handle<Geom_BezierCurve> curve = new Geom_BezierCurve(poles);
    BRepBuilderAPI_MakeEdge builder(curve);
    return builder.IsDone() ? builder.Edge() : TopoDS_Edge{};
  }
  if (segment.kind != NativeSegmentKind::CircularArc) return {};
  const gp_Pnt center = spatial_point(segment.center);
  const gp_Vec normal(segment.normal.x, segment.normal.y, segment.normal.z);
  const gp_Vec start_radius(center, start);
  const gp_Vec end_radius(center, end);
  const double rounding = tolerances().rounding;
  if (normal.SquareMagnitude() <= rounding * rounding
      || start_radius.SquareMagnitude() <= rounding * rounding) {
    return {};
  }
  const double signed_angle = std::atan2(
      normal.Dot(start_radius.Crossed(end_radius)), start_radius.Dot(end_radius));
  const double full_turn = 2.0 * std::acos(-1.0);
  double angle = std::fmod(segment.clockwise ? -signed_angle : signed_angle, full_turn);
  if (angle <= 0.0) angle += full_turn;
  const gp_Vec middle_radius = start_radius.Rotated(
      gp_Ax1(center, gp_Dir(normal)), (segment.clockwise ? -angle : angle) / 2.0);
  GC_MakeArcOfCircle arc_builder(start, center.Translated(middle_radius), end);
  if (!arc_builder.IsDone()) return {};
  BRepBuilderAPI_MakeEdge builder(arc_builder.Value());
  return builder.IsDone() ? builder.Edge() : TopoDS_Edge{};
}
} // namespace ketchup::exact
