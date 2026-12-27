#include "native_common.hxx"

// A section swept along a flat path that turns sharply where two of its lines
// meet. A pipe follows a path of one direction at each point only, so every
// straight run is a prism carried on past its corners and cut on the planes
// that halve their turns; the curves between are pipes; all are fused.

namespace ketchup::exact {
namespace {

gp_Vec direction_of(const NativeSegment& line) {
  return gp_Vec(spatial_point(line.start), spatial_point(line.end)).Normalized();
}

// How far a profile reaches from the path it is swept along.
double reach_of(rust::Slice<const NativeSegment> profile) {
  double reach = 0.0;
  const auto include = [&](const NativePoint& point, double around) {
    reach = std::max(reach, std::hypot(point.x, point.y) + around);
  };
  for (const NativeSegment& segment : profile) {
    include(segment.start, 0.0);
    include(segment.end, 0.0);
    if (segment.kind == NativeSegmentKind::CircularArc) {
      include(segment.center, std::hypot(
          segment.start.x - segment.center.x, segment.start.y - segment.center.y));
    } else if (segment.kind == NativeSegmentKind::CubicBezier) {
      include(segment.control_1, 0.0);
      include(segment.control_2, 0.0);
    }
  }
  return reach;
}

double volume_of(const TopoDS_Shape& shape) {
  GProp_GProps properties;
  BRepGProp::VolumeProperties(shape, properties);
  return properties.Mass();
}

// What an operation made of a face of its input.
template <typename Operation>
TopoDS_Shape carried(Operation& operation, const TopoDS_Shape& face) {
  if (face.IsNull() || operation.IsDeleted(face)) return {};
  const NCollection_List<TopoDS_Shape>& modified = operation.Modified(face);
  return modified.IsEmpty() ? face : modified.First();
}

// A part of the sweep and the faces it begins and ends in.
struct SweptRun {
  TopoDS_Shape solid;
  TopoDS_Shape first;
  TopoDS_Shape last;
};

// Leaves of `run` what lies behind the plane through `corner` square to `ahead`,
// or before it.
bool cut_at_corner(SweptRun& run, const gp_Pnt& corner, const gp_Vec& ahead, bool behind) {
  BRepBuilderAPI_MakeFace plane(gp_Pln(corner, gp_Dir(ahead)));
  if (!plane.IsDone()) return false;
  BRepPrimAPI_MakeHalfSpace kept(plane.Face(), corner.Translated(behind ? -ahead : ahead));
  if (!kept.IsDone()) return false;
  BRepAlgoAPI_Common operation;
  configure_boolean(operation, run.solid, kept.Solid());
  operation.Build();
  if (!operation.IsDone() || operation.HasErrors()
      || count_subshapes(operation.Shape(), TopAbs_SOLID) != 1) {
    return false;
  }
  run = {operation.Shape(), carried(operation, run.first), carried(operation, run.last)};
  return true;
}

// Curves of a path swept as one pipe; no solid when it fails.
SweptRun curved_run(
    rust::Slice<const NativeSegment> profile, const std::vector<NativeSegment>& curves,
    const gp_Vec& up) {
  BRepBuilderAPI_MakeWire spine;
  for (const NativeSegment& curve : curves) {
    const TopoDS_Edge edge = spatial_segment_edge(curve);
    if (edge.IsNull()) return {};
    spine.Add(edge);
  }
  const BRepAdaptor_Curve head(spatial_segment_edge(curves.front()));
  gp_Pnt start;
  gp_Vec ahead;
  head.D1(head.FirstParameter(), start, ahead);
  const TopoDS_Wire section = section_wire(
      profile, spatial_point(curves.front().start), ahead.Crossed(up).Normalized(), up);
  if (!spine.IsDone() || section.IsNull()) return {};
  BRepOffsetAPI_MakePipeShell pipe(spine.Wire());
  if (!build_pipe(pipe, section, &up)) return {};
  return {pipe.Shape(), pipe.FirstShape(), pipe.LastShape()};
}

// A straight run from `from` to `to`, mitred towards the directions the path
// arrives from and goes on to; no solid when it fails.
SweptRun straight_run(
    rust::Slice<const NativeSegment> profile, const gp_Pnt& from, const gp_Pnt& to,
    const gp_Vec& up, const std::optional<gp_Vec>& arrives, const std::optional<gp_Vec>& goes_on) {
  const gp_Vec ahead = gp_Vec(from, to).Normalized();
  const double reach = reach_of(profile);
  // Past a corner the run goes on until all of the section is beyond the cut.
  const auto past = [&](const std::optional<gp_Vec>& other) {
    return other ? reach * (std::tan(ahead.Angle(*other) / 2.0) + 0.1) + 1.0 : 0.0;
  };
  const gp_Pnt start = from.Translated(-ahead * past(arrives));
  const TopoDS_Wire section = section_wire(profile, start, ahead.Crossed(up).Normalized(), up);
  if (section.IsNull()) return {};
  BRepBuilderAPI_MakeFace face(section, true);
  if (!face.IsDone()) return {};
  BRepPrimAPI_MakePrism prism(
      face.Face(), gp_Vec(start, to.Translated(ahead * past(goes_on))), false, true);
  if (!prism.IsDone()) return {};
  SweptRun run{prism.Shape(), prism.FirstShape(), prism.LastShape()};
  if ((arrives && !cut_at_corner(run, from, (*arrives + ahead).Normalized(), false))
      || (goes_on && !cut_at_corner(run, to, (ahead + *goes_on).Normalized(), true))) {
    return {};
  }
  return run;
}

} // namespace

std::unique_ptr<NativeOperationResult> mitred_sweep(
    rust::Slice<const NativeSegment> profile, rust::Slice<const NativeSegment> path,
    const gp_Vec& up, const std::set<std::size_t>& corners, bool closed) {
  const std::size_t count = path.size();
  // A closed path is gone round from a corner, wherever it begins, so that no
  // run is cut in two.
  const std::size_t start = closed ? *corners.begin() + 1 : 0;
  const auto at = [&](std::size_t step) -> const NativeSegment& {
    return path[(start + step) % count];
  };
  // Whether the path turns sharply before the piece at `step`.
  const auto turns_before = [&](std::size_t step) {
    return (closed || (step > 0 && step < count))
        && corners.count((start + step + count - 1) % count) != 0;
  };
  const auto is_line = [&](std::size_t step) {
    return at(step).kind == NativeSegmentKind::Line;
  };
  std::vector<SweptRun> runs;
  for (std::size_t step = 0; step < count;) {
    const std::size_t begin = step;
    std::vector<NativeSegment> pieces;
    do {
      pieces.push_back(at(step++));
    } while (step < count && is_line(step) == is_line(begin) && !turns_before(step));
    if (is_line(begin)) {
      std::optional<gp_Vec> arrives, goes_on;
      if (turns_before(begin)) arrives = direction_of(at(begin + count - 1));
      if (turns_before(step)) goes_on = direction_of(at(step));
      runs.push_back(straight_run(
          profile, spatial_point(pieces.front().start), spatial_point(pieces.back().end), up,
          arrives, goes_on));
    } else {
      runs.push_back(curved_run(profile, pieces, up));
    }
    if (runs.back().solid.IsNull()) {
      return error_result(STATUS_INVALID_SHAPE, "OCCT run of a mitred Sweep did not complete");
    }
  }

  NCollection_List<TopoDS_Shape> arguments;
  NCollection_List<TopoDS_Shape> tools;
  double expected = 0.0;
  for (const SweptRun& run : runs) {
    expected += volume_of(run.solid);
    (arguments.IsEmpty() ? arguments : tools).Append(run.solid);
  }
  BRepAlgoAPI_Fuse fuse;
  fuse.SetArguments(arguments);
  fuse.SetTools(tools);
  fuse.SetNonDestructive(true);
  fuse.Build();
  if (!fuse.IsDone() || fuse.HasErrors()) {
    return error_result(STATUS_INVALID_SHAPE, "OCCT fuse of a mitred Sweep did not complete");
  }
  fuse.SimplifyResult(true, true);
  const TopoDS_Shape result = fuse.Shape();
  if (result.IsNull() || count_subshapes(result, TopAbs_SOLID) != 1) {
    return error_result(STATUS_INVALID_SHAPE, "OCCT spatial Sweep result is not one valid solid");
  }
  // Runs that lie in each other fuse to less than their sum.
  if (std::abs(volume_of(result) - expected) > tolerances().approximation * std::max(expected, 1.0)) {
    return error_result(STATUS_INVALID_SHAPE, "OCCT spatial Sweep result runs into itself");
  }
  const ShapeIndex result_index(result);
  std::vector<HistoryRecord> history;
  if (!closed) {
    history.push_back(history_record("sweep.start", "first_shape", "profile.wire", result_index,
                                     carried(fuse, runs.front().first)));
    history.push_back(history_record("sweep.end", "last_shape", "profile.wire", result_index,
                                     carried(fuse, runs.back().last)));
  }
  return success_result(result, std::move(history));
}

} // namespace ketchup::exact
