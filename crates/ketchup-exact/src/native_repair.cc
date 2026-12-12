#include "native_common.hxx"

#include <BRepBuilderAPI_Sewing.hxx>
#include <ShapeAnalysis_ShapeTolerance.hxx>
#include <ShapeBuild_ReShape.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_Solid.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopTools_IndexedMapOfShape.hxx>

// Repair of broken parts read from STEP and IGES files (#2985 SI-4).

namespace ketchup::exact {

namespace {

// The shells sewing made, each closed one as the solid it bounds.
TopoDS_Shape solids_of_closed_shells(const TopoDS_Shape& sewed) {
  std::vector<TopoDS_Shape> pieces;
  for (TopExp_Explorer shells(sewed, TopAbs_SHELL); shells.More(); shells.Next()) {
    const TopoDS_Shell& shell = TopoDS::Shell(shells.Current());
    pieces.push_back(BRep_Tool::IsClosed(shell) ? TopoDS_Shape(ShapeFix_Solid().SolidFromShell(shell))
                                                : TopoDS_Shape(shell));
  }
  for (TopExp_Explorer faces(sewed, TopAbs_FACE, TopAbs_SHELL); faces.More(); faces.Next()) {
    pieces.push_back(faces.Current());
  }
  if (pieces.size() == 1) return pieces.front();
  TopoDS_Compound compound;
  BRep_Builder builder;
  builder.MakeCompound(compound);
  for (const TopoDS_Shape& piece : pieces) {
    builder.Add(compound, piece);
  }
  return compound;
}

// What ShapeFix changed of `before`, read from its history: "ShapeFix rebuilt
// 2 faces, 4 edges, removed 1 edge" (review 2026-12-02 §4 P3: every repair
// read "ShapeFix applied").
std::string healing_done(const TopoDS_Shape& before, const ShapeFix_Shape& fix) {
  struct Kind {
    TopAbs_ShapeEnum type;
    const char* one;
    const char* many;
  };
  static const Kind kinds[] = {
      {TopAbs_SOLID, "solid", "solids"}, {TopAbs_SHELL, "shell", "shells"},
      {TopAbs_FACE, "face", "faces"},    {TopAbs_WIRE, "wire", "wires"},
      {TopAbs_EDGE, "edge", "edges"},    {TopAbs_VERTEX, "vertex", "vertices"}};
  const occ::handle<ShapeBuild_ReShape> history = fix.Context();
  std::string rebuilt;
  std::string removed;
  for (const Kind& kind : kinds) {
    TopTools_IndexedMapOfShape shapes;
    TopExp::MapShapes(before, kind.type, shapes);
    std::uint32_t changed = 0;
    std::uint32_t gone = 0;
    for (int index = 1; index <= shapes.Extent() && !history.IsNull(); ++index) {
      TopoDS_Shape now;
      const int status = history->Status(shapes(index), now, true);
      if (status > 0) ++changed;
      if (status < 0) ++gone;
    }
    const auto add = [&kind](std::string& list, std::uint32_t count) {
      if (count == 0) return;
      list += (list.empty() ? "" : ", ") + std::to_string(count) + " "
          + (count == 1 ? kind.one : kind.many);
    };
    add(rebuilt, changed);
    add(removed, gone);
  }
  if (rebuilt.empty() && removed.empty()) return "ShapeFix adjusted it in place";
  std::string done = "ShapeFix";
  if (!rebuilt.empty()) done += " rebuilt " + rebuilt;
  if (!removed.empty()) done += (rebuilt.empty() ? " removed " : ", removed ") + removed;
  return done;
}

} // namespace

// How near the edges of a repaired shape meet: its largest tolerance, which
// sewing and ShapeFix raise to cover each gap they close, rounded up to a
// ten-thousandth of a millimetre (review 2026-12-02 §4 P3: the report gave
// the repair limit, never the gap closed).
std::string repaired_closeness(const TopoDS_Shape& repaired) {
  const double widest = ShapeAnalysis_ShapeTolerance().Tolerance(repaired, 1);
  const double shown = std::max(1.0, std::ceil(std::round(widest * 1e8) / 1e4)) / 1e4;
  std::ostringstream text;
  text << "its edges now meet within " << std::fixed << std::setprecision(4) << shown
       << " mm (repair limit " << std::defaultfloat << tolerances().import_repair_mm << " mm)";
  return text.str();
}

// Edges of `shape` bounding only one face: where faces that should meet were
// written apart.
std::uint32_t free_edge_count(const TopoDS_Shape& shape) {
  TopTools_IndexedDataMapOfShapeListOfShape faces_of_edge;
  TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, faces_of_edge);
  std::uint32_t count = 0;
  for (int index = 1; index <= faces_of_edge.Extent(); ++index) {
    if (faces_of_edge(index).Extent() == 1
        && !BRep_Tool::Degenerated(TopoDS::Edge(faces_of_edge.FindKey(index)))) {
      ++count;
    }
  }
  return count;
}

// Free edges of the solids of `shape`. The validity check passes a solid
// whose faces were written apart, though it bounds no closed volume and
// booleans on it fail (#2985 SI-4); sheets may have free edges.
std::uint32_t open_solid_edges(const TopoDS_Shape& shape) {
  std::uint32_t count = 0;
  for (TopExp_Explorer solids(shape, TopAbs_SOLID); solids.More(); solids.Next()) {
    count += free_edge_count(solids.Current());
  }
  return count;
}

// `shape` with the faces written apart sewn within the import repair
// tolerance, each shell sewing closes made the solid it bounds; null when
// sewing joins no edge. `joined` counts the free edges it joined.
TopoDS_Shape sewn(const TopoDS_Shape& shape, std::uint32_t& joined) {
  const std::uint32_t free = free_edge_count(shape);
  if (free == 0) return {};
  BRepBuilderAPI_Sewing sewing(tolerances().import_repair_mm, true, true, true, false);
  sewing.Add(shape);
  sewing.Perform();
  const TopoDS_Shape sewed = sewing.SewedShape();
  if (sewed.IsNull()) return {};
  const std::uint32_t left = free_edge_count(sewed);
  if (left >= free) return {};
  joined = free - left;
  return solids_of_closed_shells(sewed);
}

// A shape read from a file that cannot be kept (`defect`), repaired by OCCT's
// shape healing and checked again (#2985 SI-4: "takýchto rozbitých modelov
// môže byť veľa"). Faces written apart are sewn within the import repair
// tolerance, closed shells become solids, then ShapeFix_Shape fixes wires,
// faces, shells and solids (gaps, self-crossing or missing edges, reversed
// orientation), letting no tolerance grow past the repair tolerance. The
// repaired shape is exact geometry or nothing: null when it still cannot be
// kept, with why in `still`; `repair` says what was done.
TopoDS_Shape repaired_shape(const TopoDS_Shape& shape, const std::string& defect,
                            std::string (*defect_of)(const TopoDS_Shape&), std::string& repair,
                            std::string& still) {
  if (count_subshapes(shape, TopAbs_FACE) == 0) {
    still = defect;
    return {};
  }
  try {
    const double gap = tolerances().import_repair_mm;
    TopoDS_Shape working = shape;
    std::ostringstream done;
    std::uint32_t joined = 0;
    if (const TopoDS_Shape sewed = sewn(shape, joined); !sewed.IsNull()) {
      working = sewed;
      done << "sewed " << joined << " free edges";
    }
    const occ::handle<ShapeFix_Shape> fix = new ShapeFix_Shape(working);
    fix->SetPrecision(tolerances().linear_mm);
    fix->SetMaxTolerance(gap);
    fix->Perform();
    if (fix->Status(ShapeExtend_DONE) && !fix->Shape().IsNull()) {
      done << (done.tellp() > 0 ? ", " : "") << healing_done(working, *fix);
      working = fix->Shape();
    }
    const std::string hint = "; export it again from its CAD program";
    if (done.tellp() == 0) {
      still = defect + "; shape healing found nothing to repair" + hint;
      return {};
    }
    const std::string after = defect_of(working);
    if (!after.empty()) {
      still = defect + "; shape healing could not repair it (" + done.str() + ", it still " + after
          + ")" + hint;
      return {};
    }
    // A solid sewing could not close stays a shell, which the check above
    // passes as a surface: the part would read as repaired with no volume and
    // no mass (review 2026-12-02 R1202ac-STEP-1300).
    const std::uint32_t solids = count_subshapes(shape, TopAbs_SOLID);
    if (const std::uint32_t kept = count_subshapes(working, TopAbs_SOLID); kept < solids) {
      const std::string open = solids == 1
          ? std::string("the solid would be left an open surface")
          : std::to_string(solids - kept) + " of its " + std::to_string(solids)
              + " solids would be left open surfaces";
      still = defect + "; shape healing could not close it (" + done.str() + ", " + open
          + " with no volume)" + hint;
      return {};
    }
    repair = "repaired: it " + defect + "; " + done.str() + "; " + repaired_closeness(working);
    return working;
  } catch (const Standard_Failure& failure) {
    still = defect + "; repair raises " + standard_failure_message(failure);
  } catch (const std::exception& failure) {
    still = defect + "; repair raises " + failure.what();
  }
  return {};
}

} // namespace ketchup::exact
