#include "native_common.hxx"

#include <BRepCheck.hxx>
#include <BRepCheck_Result.hxx>
#include <IGESSolid_ManifoldSolid.hxx>
#include <Interface_InterfaceModel.hxx>
#include <StepShape_ClosedShell.hxx>
#include <StepShape_SolidModel.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopoDS_Iterator.hxx>
#include <TransferBRep.hxx>
#include <Transfer_ResultFromModel.hxx>
#include <Transfer_ResultFromTransient.hxx>
#include <Transfer_TransientProcess.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_Utils.hxx>
#include <XSControl_WorkSession.hxx>

#include <array>

namespace ketchup::exact {

namespace {

constexpr std::size_t MAX_STEP_XDE_NODES = 1024;
constexpr std::size_t MAX_STEP_XDE_DEPTH = 64;

class IgesBrepModeGuard {
public:
  IgesBrepModeGuard() : lock_(exchange_translation_mutex()) {
    IGESControl_Controller::Init();
    previous_ = Interface_Static::IVal("write.iges.brep.mode");
    active_ = Interface_Static::SetIVal("write.iges.brep.mode", 1);
  }

  ~IgesBrepModeGuard() {
    if (active_) {
      Interface_Static::SetIVal("write.iges.brep.mode", previous_);
    }
  }

  bool active() const noexcept { return active_; }

private:
  std::unique_lock<std::mutex> lock_;
  int previous_ = 0;
  bool active_ = false;
};

struct StepXdeNode {
  std::uint32_t id;
  std::int32_t parent_id;
  std::int32_t part_index;
  std::string name;
  bool name_from_source;
  std::string color;
  gp_Trsf transform;
};

struct StepXdeData {
  occ::handle<TDocStd_Document> document;
  occ::handle<XCAFDoc_ShapeTool> shapes;
  occ::handle<XCAFDoc_ColorTool> colors;
  std::vector<TDF_Label> parts;
  std::vector<StepXdeNode> nodes;
  // The STEP file's single length unit, lower case; empty when missing or ambiguous.
  std::string length_unit;
  // "STEP" or "IGES": the format read, which every failure names.
  const char* format = "STEP";
  // Per part, the number of the source entity each of its shapes (in
  // collect_part_shapes order) was read from, 0 when unknown: what a refused
  // shape is traced back by once the reader's records are gone.
  std::vector<std::vector<std::uint32_t>> part_shape_entities;
  // Per part, whether the file declares any of its faces part of a closed
  // volume (a solid, or a STEP closed shell); empty when unknown.
  std::vector<bool> part_declared_closed;
};

// The shapes a part is made of: its compounds opened down to what they hold.
void collect_part_shapes(const TopoDS_Shape& shape, std::vector<TopoDS_Shape>& shapes) {
  if (shape.ShapeType() != TopAbs_COMPOUND) {
    shapes.push_back(shape);
    return;
  }
  for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
    collect_part_shapes(it.Value(), shapes);
  }
}

// Passes over a reader's records to trace shapes back to source entities, so
// a test can prove one pass per source, however many shapes its parts hold
// (review 2026-11-01 EX-101).
thread_local std::uint64_t source_entity_scans = 0;
// Shapes of an XDE part checked one by one, apart from the whole, so a test
// can prove a part sound as a whole is checked once (review 2026-11-01 EX-103).
thread_local std::uint64_t xde_shapes_checked_apart = 0;

// The number in an entity's label, "#177564" in STEP, "D123" in IGES; 0 when
// it has none.
std::uint32_t entity_label_number(
    const occ::handle<Interface_InterfaceModel>& model,
    const occ::handle<Standard_Transient>& entity) {
  const occ::handle<TCollection_HAsciiString> label = model->StringLabel(entity);
  if (label.IsNull()) return 0;
  std::uint64_t number = 0;
  bool digits = false;
  for (const char c : std::string(label->ToCString())) {
    if (!std::isdigit(static_cast<unsigned char>(c))) {
      if (digits) return 0;
      continue;
    }
    digits = true;
    number = number * 10 + static_cast<std::uint64_t>(c - '0');
    if (number > 0xffffffffull) return 0;
  }
  return static_cast<std::uint32_t>(number);
}

// The number of the source entity each of `shapes` was read from, 0 when
// unknown, as XSControl_TransferReader::EntityFromShapeResult finds it in
// mode 1 and then mode 3. That looks through every record of the reader for
// one shape; here one pass over the records serves all the shapes, so the
// cost grows with the records, not with records times shapes (review
// 2026-11-01 EX-101). The records are gone once the source is read, before a
// part is checked, so every shape a part holds is traced, not only those a
// check later refuses.
std::vector<std::uint32_t> source_entity_numbers(
    const occ::handle<XSControl_TransferReader>& transfer,
    const occ::handle<Interface_InterfaceModel>& model,
    const std::vector<TopoDS_Shape>& shapes) {
  std::vector<std::uint32_t> numbers(shapes.size(), 0);
  if (transfer.IsNull() || model.IsNull() || shapes.empty()) return numbers;
  try {
    // Keyed by TShape and location; the orientation picks among equals.
    TopTools_IndexedMapOfShape wanted;
    for (const TopoDS_Shape& shape : shapes) wanted.Add(shape);
    // Mode 1: the first record whose shape equals one wanted, else the last
    // record whose shape is the same up to orientation.
    std::vector<std::array<occ::handle<Standard_Transient>, 4>> equal(wanted.Extent() + 1);
    std::vector<occ::handle<Standard_Transient>> same(wanted.Extent() + 1);
    const occ::handle<Transfer_TransientProcess> process = transfer->TransientProcess();
    if (!process.IsNull()) {
      ++source_entity_scans;
      for (int index = 1; index <= process->NbMapped(); ++index) {
        const occ::handle<Standard_Transient> entity = process->Mapped(index);
        const TopoDS_Shape result = TransferBRep::ShapeResult(process, entity);
        if (result.IsNull()) continue;
        const int key = wanted.FindIndex(result);
        if (key == 0) continue;
        same[key] = entity;
        occ::handle<Standard_Transient>& first = equal[key][result.Orientation()];
        if (first.IsNull()) first = entity;
      }
    }
    std::vector<occ::handle<Standard_Transient>> found(shapes.size());
    bool missing = false;
    for (std::size_t index = 0; index < shapes.size(); ++index) {
      const int key = wanted.FindIndex(shapes[index]);
      found[index] = equal[key][shapes[index].Orientation()];
      if (found[index].IsNull()) found[index] = same[key];
      missing = missing || found[index].IsNull();
    }
    // Mode 3: a shape no record maps is looked for, equal, among the results
    // of each root and its first level of sub-results, again in one pass.
    if (missing) {
      ++source_entity_scans;
      XSControl_Utils utils;
      for (int number = 1; number <= model->NbEntities(); ++number) {
        const occ::handle<Transfer_ResultFromModel> record = transfer->ResultFromNumber(number);
        if (record.IsNull()) continue;
        const auto results = record->Results(1);
        for (int item = 1; item <= results->Length(); ++item) {
          const occ::handle<Transfer_ResultFromTransient> result =
              occ::down_cast<Transfer_ResultFromTransient>(results->Value(item));
          if (result.IsNull()) continue;
          const TopoDS_Shape shape = utils.BinderShape(result->Binder());
          if (shape.IsNull()) continue;
          for (std::size_t index = 0; index < shapes.size(); ++index) {
            if (found[index].IsNull() && shape == shapes[index]) found[index] = result->Start();
          }
        }
      }
    }
    for (std::size_t index = 0; index < shapes.size(); ++index) {
      if (!found[index].IsNull()) numbers[index] = entity_label_number(model, found[index]);
    }
  } catch (...) {
  }
  return numbers;
}

// Faces the reader made of entities the file declares closed: solids (STEP
// solid models, IGES manifold solids) and STEP closed shells. The reader
// makes a solid whose shell is not closed an open shell, which would be kept
// as a surface with no volume (review 2026-12-02 R1202ac-STEP-1300).
TopTools_IndexedMapOfShape faces_declared_closed(
    const occ::handle<XSControl_TransferReader>& transfer) {
  TopTools_IndexedMapOfShape faces;
  if (transfer.IsNull()) return faces;
  try {
    const occ::handle<Transfer_TransientProcess> process = transfer->TransientProcess();
    if (process.IsNull()) return faces;
    for (int index = 1; index <= process->NbMapped(); ++index) {
      const occ::handle<Standard_Transient> entity = process->Mapped(index);
      if (entity.IsNull()
          || !(entity->IsKind(STANDARD_TYPE(StepShape_SolidModel))
               || entity->IsKind(STANDARD_TYPE(StepShape_ClosedShell))
               || entity->IsKind(STANDARD_TYPE(IGESSolid_ManifoldSolid)))) {
        continue;
      }
      const TopoDS_Shape result = TransferBRep::ShapeResult(process, entity);
      if (result.IsNull()) continue;
      // Keyed by the face alone: a part may place what the reader made.
      for (TopExp_Explorer face(result, TopAbs_FACE); face.More(); face.Next()) {
        faces.Add(face.Current().Located(TopLoc_Location()));
      }
    }
  } catch (...) {
    faces.Clear();
  }
  return faces;
}

std::string xde_error(const StepXdeData& data, const char* what) {
  return std::string(data.format) + " XDE " + what;
}

// STEP sources this thread has parsed for an XDE document or a length unit,
// so a test can prove one parse per request (review 2026-10-17 EX-2).
thread_local std::uint64_t step_source_parses = 0;
// The same count for IGES sources.
thread_local std::uint64_t iges_source_parses = 0;

std::string file_length_unit(STEPControl_Reader& reader) {
  NCollection_Sequence<TCollection_AsciiString> length_units;
  NCollection_Sequence<TCollection_AsciiString> angle_units;
  NCollection_Sequence<TCollection_AsciiString> solid_angle_units;
  reader.FileUnits(length_units, angle_units, solid_angle_units);
  if (length_units.Length() != 1) {
    return std::string();
  }
  std::string unit(length_units.Value(1).ToCString());
  std::transform(unit.begin(), unit.end(), unit.begin(), [](unsigned char character) {
    return static_cast<char>(std::tolower(character));
  });
  return unit;
}

// The IGES global section's unit name, lower case; empty when missing.
std::string iges_file_length_unit(IGESControl_Reader& reader) {
  if (reader.IGESModel().IsNull()) {
    return std::string();
  }
  const auto unit_name = reader.IGESModel()->GlobalSection().UnitName();
  if (unit_name.IsNull()) {
    return std::string();
  }
  std::string unit(unit_name->ToCString());
  std::transform(unit.begin(), unit.end(), unit.begin(), [](unsigned char character) {
    return static_cast<char>(std::tolower(character));
  });
  return unit;
}

std::string hex_encode(const std::string& value) {
  static constexpr char digits[] = "0123456789abcdef";
  std::string encoded;
  encoded.reserve(value.size() * 2);
  for (const unsigned char byte : value) {
    encoded.push_back(digits[byte >> 4]);
    encoded.push_back(digits[byte & 0x0f]);
  }
  return encoded;
}

std::string label_entry(const TDF_Label& label) {
  TCollection_AsciiString entry;
  TDF_Tool::Entry(label, entry);
  return entry.ToCString();
}

std::string label_name(const TDF_Label& label) {
  occ::handle<TDataStd_Name> attribute;
  if (!label.FindAttribute(TDataStd_Name::GetID(), attribute) || attribute.IsNull()) {
    return {};
  }
  const TCollection_ExtendedString& value = attribute->Get();
  std::vector<char> utf8(static_cast<std::size_t>(value.LengthOfCString()) + 1, '\0');
  Standard_PCharacter output = utf8.data();
  const int length = value.ToUTF8CString(output);
  return length > 0 ? std::string(utf8.data(), static_cast<std::size_t>(length)) : std::string();
}

std::string label_color(
    const occ::handle<XCAFDoc_ColorTool>& colors,
    const TDF_Label& primary,
    const TDF_Label& fallback) {
  Quantity_Color color;
  const auto read = [&](const TDF_Label& label) {
    return XCAFDoc_ColorTool::GetColor(label, XCAFDoc_ColorGen, color)
        || XCAFDoc_ColorTool::GetColor(label, XCAFDoc_ColorSurf, color);
  };
  if (!read(primary) && (fallback.IsNull() || !read(fallback))) {
    return "-";
  }
  double red = 0.0;
  double green = 0.0;
  double blue = 0.0;
  color.Values(red, green, blue, Quantity_TOC_sRGB);
  const auto byte = [](double value) {
    return static_cast<unsigned int>(std::lround(std::clamp(value, 0.0, 1.0) * 255.0));
  };
  std::ostringstream encoded;
  encoded << std::hex << std::setfill('0')
          << std::setw(2) << byte(red)
          << std::setw(2) << byte(green)
          << std::setw(2) << byte(blue);
  return encoded.str();
}

template <typename Reader>
bool load_xde(const std::string& path, StepXdeData& data, std::string& error) {
  data.document = new TDocStd_Document(TCollection_ExtendedString("BinXCAF"));
  Reader reader;
  reader.SetColorMode(true);
  reader.SetNameMode(true);
  if constexpr (std::is_same_v<Reader, STEPCAFControl_Reader>) {
    ++step_source_parses;
  } else {
    ++iges_source_parses;
  }
  if (reader.ReadFile(path.c_str()) != IFSelect_RetDone) {
    error = xde_error(data, "reader could not read the source");
    return false;
  }
  if constexpr (std::is_same_v<Reader, STEPCAFControl_Reader>) {
    data.length_unit = file_length_unit(reader.ChangeReader());
  } else {
    data.length_unit = iges_file_length_unit(reader);
  }
  if (!reader.Transfer(data.document)) {
    error = xde_error(data, "source contains no transferable roots");
    return false;
  }

  data.shapes = XCAFDoc_DocumentTool::ShapeTool(data.document->Main());
  data.colors = XCAFDoc_DocumentTool::ColorTool(data.document->Main());
  if (data.shapes.IsNull() || data.colors.IsNull()) {
    error = xde_error(data, "document tools are unavailable");
    return false;
  }

  std::map<std::string, std::uint32_t> part_indices;
  std::set<std::string> active_assemblies;
  std::function<bool(const TDF_Label&, const TDF_Label&, std::int32_t, const gp_Trsf&, std::size_t)>
      visit;
  visit = [&](const TDF_Label& instance,
              const TDF_Label& referred,
              std::int32_t parent_id,
              const gp_Trsf& transform,
              std::size_t depth) {
    if (depth > MAX_STEP_XDE_DEPTH || data.nodes.size() >= MAX_STEP_XDE_NODES) {
      error = xde_error(data, "hierarchy exceeds the bounded envelope");
      return false;
    }
    const bool assembly = XCAFDoc_ShapeTool::IsAssembly(referred);
    std::int32_t part_index = -1;
    if (!assembly) {
      const std::string entry = label_entry(referred);
      const auto [iterator, inserted] = part_indices.emplace(entry, part_indices.size());
      if (inserted) {
        if (data.parts.size() >= MAX_STEP_XDE_NODES) {
          error = xde_error(data, "part count exceeds the bounded envelope");
          return false;
        }
        data.parts.push_back(referred);
      }
      part_index = static_cast<std::int32_t>(iterator->second);
    }
    std::string name = label_name(instance);
    if (name.empty()) {
      name = label_name(referred);
    }
    const bool name_from_source = !name.empty();
    if (!name_from_source) {
      name = assembly ? "Imported STEP assembly" : "Imported STEP part";
    }
    const std::uint32_t node_id = static_cast<std::uint32_t>(data.nodes.size());
    data.nodes.push_back(StepXdeNode{
        node_id,
        parent_id,
        part_index,
        std::move(name),
        name_from_source,
        label_color(data.colors, instance, referred),
        transform,
    });
    if (!assembly) {
      return true;
    }

    const std::string assembly_entry = label_entry(referred);
    if (!active_assemblies.insert(assembly_entry).second) {
      error = xde_error(data, "hierarchy contains an assembly cycle");
      return false;
    }
    NCollection_Sequence<TDF_Label> components;
    if (!XCAFDoc_ShapeTool::GetComponents(referred, components, false)) {
      active_assemblies.erase(assembly_entry);
      error = xde_error(data, "assembly has no readable components");
      return false;
    }
    for (int index = 1; index <= components.Length(); ++index) {
      const TDF_Label component = components.Value(index);
      TDF_Label target;
      if (!XCAFDoc_ShapeTool::GetReferredShape(component, target) || target.IsNull()) {
        active_assemblies.erase(assembly_entry);
        error = xde_error(data, "component has no referred definition");
        return false;
      }
      const gp_Trsf local = XCAFDoc_ShapeTool::GetLocation(component).Transformation();
      if (!visit(component, target, static_cast<std::int32_t>(node_id), local, depth + 1)) {
        active_assemblies.erase(assembly_entry);
        return false;
      }
    }
    active_assemblies.erase(assembly_entry);
    return true;
  };

  NCollection_Sequence<TDF_Label> roots;
  data.shapes->GetFreeShapes(roots);
  if (roots.IsEmpty()) {
    error = xde_error(data, "source contains no free shapes");
    return false;
  }
  for (int index = 1; index <= roots.Length(); ++index) {
    const TDF_Label root = roots.Value(index);
    TDF_Label referred = root;
    if (XCAFDoc_ShapeTool::IsReference(root)
        && !XCAFDoc_ShapeTool::GetReferredShape(root, referred)) {
      error = xde_error(data, "root reference is unresolved");
      return false;
    }
    const gp_Trsf transform = XCAFDoc_ShapeTool::GetLocation(root).Transformation();
    if (!visit(root, referred, -1, transform, 0)) {
      return false;
    }
  }
  if (data.parts.empty() || data.nodes.empty()) {
    error = xde_error(data, "source contains no supported exact parts");
    return false;
  }
  occ::handle<XSControl_WorkSession> session;
  if constexpr (std::is_same_v<Reader, STEPCAFControl_Reader>) {
    session = reader.ChangeReader().WS();
  } else {
    session = reader.WS();
  }
  const auto transfer = session.IsNull() ? occ::handle<XSControl_TransferReader>() : session->TransferReader();
  const auto model = session.IsNull() ? occ::handle<Interface_InterfaceModel>() : session->Model();
  std::vector<TopoDS_Shape> shapes;
  std::vector<std::size_t> part_ends;
  for (const TDF_Label& part : data.parts) {
    const TopoDS_Shape shape = XCAFDoc_ShapeTool::GetShape(part);
    if (!shape.IsNull()) collect_part_shapes(shape, shapes);
    part_ends.push_back(shapes.size());
  }
  const std::vector<std::uint32_t> numbers = source_entity_numbers(transfer, model, shapes);
  std::size_t start = 0;
  for (const std::size_t end : part_ends) {
    data.part_shape_entities.emplace_back(numbers.begin() + start, numbers.begin() + end);
    start = end;
  }
  const TopTools_IndexedMapOfShape closed_faces = faces_declared_closed(transfer);
  for (const TDF_Label& part : data.parts) {
    bool declared = false;
    const TopoDS_Shape shape = XCAFDoc_ShapeTool::GetShape(part);
    if (!shape.IsNull() && !closed_faces.IsEmpty()) {
      for (TopExp_Explorer faces(shape, TopAbs_FACE); faces.More() && !declared; faces.Next()) {
        declared = closed_faces.Contains(faces.Current().Located(TopLoc_Location()));
      }
    }
    data.part_declared_closed.push_back(declared);
  }
  return true;
}

bool load_step_xde(const std::string& path, StepXdeData& data, std::string& error) {
  const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
  return load_xde<STEPCAFControl_Reader>(path, data, error);
}

bool load_iges_xde(const std::string& path, StepXdeData& data, std::string& error) {
  const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
  if (!load_xde<IGESCAFControl_Reader>(path, data, error)) {
    return false;
  }
  if (data.parts.size() != 1 || data.nodes.size() != 1) {
    return true;
  }
  const TDF_Label root = data.parts.front();
  const TopoDS_Shape root_shape = XCAFDoc_ShapeTool::GetShape(root);
  if (root_shape.IsNull() || count_subshapes(root_shape, TopAbs_SOLID) < 2) {
    return true;
  }

  std::vector<TDF_Label> parts;
  std::vector<StepXdeNode> nodes;
  std::string root_name = label_name(root);
  const bool root_name_from_source = !root_name.empty();
  if (!root_name_from_source) {
    root_name = "Imported IGES model";
  }
  nodes.push_back(StepXdeNode{
      0, -1, -1, root_name, root_name_from_source,
      label_color(data.colors, root, TDF_Label()), gp_Trsf()});
  for (TopExp_Explorer solids(root_shape, TopAbs_SOLID); solids.More(); solids.Next()) {
    if (parts.size() >= MAX_STEP_XDE_NODES || nodes.size() >= MAX_STEP_XDE_NODES) {
      error = "IGES XDE solid count exceeds the bounded envelope";
      return false;
    }
    TDF_Label part;
    if (!data.shapes->FindSubShape(root, solids.Current(), part) || part.IsNull()) {
      part = data.shapes->AddSubShape(root, solids.Current());
    }
    if (part.IsNull()) {
      error = "IGES XDE reader could not identify a transferred solid";
      return false;
    }
    std::string name = label_name(part);
    const bool name_from_source = !name.empty();
    if (!name_from_source) {
      name = "Imported IGES part " + std::to_string(parts.size() + 1);
    }
    const std::uint32_t part_index = static_cast<std::uint32_t>(parts.size());
    parts.push_back(part);
    nodes.push_back(StepXdeNode{
        static_cast<std::uint32_t>(nodes.size()), 0,
        static_cast<std::int32_t>(part_index), name, name_from_source,
        label_color(data.colors, part, root), gp_Trsf()});
  }
  data.parts = std::move(parts);
  data.nodes = std::move(nodes);
  // The source entities were recorded for the root, not for these parts.
  data.part_shape_entities.clear();
  data.part_declared_closed.clear();
  return true;
}

std::string matrix_fields(const gp_Trsf& transform) {
  std::ostringstream output;
  output << std::hex << std::setfill('0');
  for (int row = 1; row <= 4; ++row) {
    for (int column = 1; column <= 4; ++column) {
      const double value = row == 4 ? (column == 4 ? 1.0 : 0.0) : transform.Value(row, column);
      std::uint64_t bits = 0;
      static_assert(sizeof(bits) == sizeof(value));
      std::memcpy(&bits, &value, sizeof(bits));
      output << '\t' << std::setw(16) << bits;
    }
  }
  return output.str();
}

struct StepXdeExportPart {
  std::string path;
  std::string name;
  TopoDS_Shape shape;
  TDF_Label label;
};

struct StepXdeExportNode {
  std::int32_t parent_id;
  std::int32_t part_index;
  std::string name;
  bool has_color;
  std::array<unsigned char, 3> color;
  gp_Trsf transform;
};

bool hex_decode(const std::string& encoded, std::string& decoded) {
  if (encoded.size() % 2 != 0) {
    return false;
  }
  const auto nibble = [](char value) -> int {
    if (value >= '0' && value <= '9') return value - '0';
    if (value >= 'a' && value <= 'f') return value - 'a' + 10;
    if (value >= 'A' && value <= 'F') return value - 'A' + 10;
    return -1;
  };
  decoded.clear();
  decoded.reserve(encoded.size() / 2);
  for (std::size_t index = 0; index < encoded.size(); index += 2) {
    const int high = nibble(encoded[index]);
    const int low = nibble(encoded[index + 1]);
    if (high < 0 || low < 0) {
      return false;
    }
    decoded.push_back(static_cast<char>((high << 4) | low));
  }
  return true;
}

std::vector<std::string> split_tabs(const std::string& line) {
  std::vector<std::string> fields;
  std::size_t start = 0;
  while (true) {
    const std::size_t end = line.find('\t', start);
    fields.push_back(line.substr(start, end - start));
    if (end == std::string::npos) break;
    start = end + 1;
  }
  return fields;
}

bool parse_i32(const std::string& value, std::int32_t& parsed) {
  try {
    std::size_t consumed = 0;
    const long long number = std::stoll(value, &consumed, 10);
    if (consumed != value.size()
        || number < std::numeric_limits<std::int32_t>::min()
        || number > std::numeric_limits<std::int32_t>::max()) {
      return false;
    }
    parsed = static_cast<std::int32_t>(number);
    return true;
  } catch (...) {
    return false;
  }
}

bool parse_export_color(
    const std::string& value, bool& has_color, std::array<unsigned char, 3>& color) {
  if (value == "-") {
    has_color = false;
    color = {0, 0, 0};
    return true;
  }
  std::string bytes;
  if (value.size() != 6 || !hex_decode(value, bytes) || bytes.size() != 3) {
    return false;
  }
  has_color = true;
  color = {
      static_cast<unsigned char>(bytes[0]),
      static_cast<unsigned char>(bytes[1]),
      static_cast<unsigned char>(bytes[2])};
  return true;
}

bool parse_export_transform(
    const std::vector<std::string>& fields, std::size_t start, gp_Trsf& transform) {
  if (fields.size() != start + 16) {
    return false;
  }
  std::array<double, 16> matrix{};
  for (std::size_t index = 0; index < matrix.size(); ++index) {
    try {
      std::size_t consumed = 0;
      const std::uint64_t bits = std::stoull(fields[start + index], &consumed, 16);
      if (consumed != fields[start + index].size()) return false;
      std::memcpy(&matrix[index], &bits, sizeof(bits));
      if (!std::isfinite(matrix[index])) return false;
    } catch (...) {
      return false;
    }
  }
  const double epsilon = tolerances().rounding;
  if (std::abs(matrix[12]) > epsilon || std::abs(matrix[13]) > epsilon
      || std::abs(matrix[14]) > epsilon || std::abs(matrix[15] - 1.0) > epsilon) {
    return false;
  }
  try {
    transform.SetValues(
        matrix[0], matrix[1], matrix[2], matrix[3],
        matrix[4], matrix[5], matrix[6], matrix[7],
        matrix[8], matrix[9], matrix[10], matrix[11]);
    return transform.Form() != gp_Other;
  } catch (...) {
    return false;
  }
}

bool parse_step_xde_export(
    const std::string& manifest,
    std::vector<StepXdeExportPart>& parts,
    std::vector<StepXdeExportNode>& nodes,
    std::string& error) {
  std::istringstream input(manifest);
  std::string line;
  if (!std::getline(input, line) || line != "KETCHUP_STEP_XDE_EXPORT_V1") {
    error = "STEP XDE export manifest has an unsupported schema";
    return false;
  }
  while (std::getline(input, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    if (line.empty()) continue;
    const auto fields = split_tabs(line);
    if (fields[0] == "P" && fields.size() == 3) {
      if (parts.size() >= MAX_STEP_XDE_NODES) {
        error = "STEP XDE export part count exceeds the bounded envelope";
        return false;
      }
      StepXdeExportPart part;
      if (!hex_decode(fields[1], part.path) || !hex_decode(fields[2], part.name)
          || part.path.empty() || part.name.empty()) {
        error = "STEP XDE export part is malformed";
        return false;
      }
      parts.push_back(std::move(part));
      continue;
    }
    if (fields[0] == "N" && fields.size() == 21) {
      if (nodes.size() >= MAX_STEP_XDE_NODES) {
        error = "STEP XDE export node count exceeds the bounded envelope";
        return false;
      }
      StepXdeExportNode node;
      if (!parse_i32(fields[1], node.parent_id)
          || !parse_i32(fields[2], node.part_index)
          || !hex_decode(fields[3], node.name)
          || node.name.empty()
          || !parse_export_color(fields[4], node.has_color, node.color)
          || !parse_export_transform(fields, 5, node.transform)) {
        error = "STEP XDE export node is malformed";
        return false;
      }
      const std::int32_t node_id = static_cast<std::int32_t>(nodes.size());
      if (node.parent_id >= node_id || node.parent_id < -1
          || node.part_index < -1
          || node.part_index >= static_cast<std::int32_t>(parts.size())) {
        error = "STEP XDE export hierarchy or part reference is invalid";
        return false;
      }
      if (node.parent_id >= 0
          && nodes[static_cast<std::size_t>(node.parent_id)].part_index >= 0) {
        error = "STEP XDE export part node cannot contain children";
        return false;
      }
      std::size_t depth = 0;
      for (std::int32_t parent = node.parent_id; parent >= 0;
           parent = nodes[static_cast<std::size_t>(parent)].parent_id) {
        if (++depth > MAX_STEP_XDE_DEPTH) {
          error = "STEP XDE export hierarchy exceeds the bounded depth";
          return false;
        }
      }
      nodes.push_back(std::move(node));
      continue;
    }
    error = "STEP XDE export manifest row is malformed";
    return false;
  }
  if (parts.empty() || nodes.empty()) {
    error = "STEP XDE export manifest has no parts or nodes";
    return false;
  }
  for (std::size_t index = 0; index < parts.size(); ++index) {
    if (std::none_of(nodes.begin(), nodes.end(), [index](const StepXdeExportNode& node) {
          return node.part_index == static_cast<std::int32_t>(index);
        })) {
      error = "STEP XDE export contains an unreferenced part";
      return false;
    }
  }
  return true;
}

void set_xde_name(const TDF_Label& label, const std::string& name) {
  TDataStd_Name::Set(label, TCollection_ExtendedString(name.c_str(), true));
}

std::string encode_xde_manifest(const StepXdeData& data) {
  std::ostringstream output;
  output << "KETCHUP_STEP_XDE_V1\n";
  for (std::size_t index = 0; index < data.parts.size(); ++index) {
    const TDF_Label& part = data.parts[index];
    std::string name = label_name(part);
    const bool name_from_source = !name.empty();
    if (!name_from_source) {
      name = "Imported STEP part";
    }
    output << "P\t" << index << '\t' << hex_encode(name) << '\t'
           << (name_from_source ? '1' : '0') << '\t'
           << label_color(data.colors, part, TDF_Label()) << '\n';
  }
  for (const StepXdeNode& node : data.nodes) {
    output << "N\t" << node.id << '\t' << node.parent_id << '\t' << node.part_index
           << '\t' << hex_encode(node.name) << '\t' << (node.name_from_source ? '1' : '0')
           << '\t' << node.color << matrix_fields(node.transform) << '\n';
  }
  return output.str();
}

const char* shape_kind_name(TopAbs_ShapeEnum kind) {
  switch (kind) {
    case TopAbs_COMPSOLID: return "compound solid";
    case TopAbs_SOLID: return "solid";
    case TopAbs_SHELL: return "shell";
    case TopAbs_FACE: return "face";
    case TopAbs_WIRE: return "wire";
    case TopAbs_EDGE: return "edge";
    case TopAbs_VERTEX: return "vertex";
    default: return "shape";
  }
}

// The first defect the validity check names in `shape`, as OCCT spells it.
std::string first_validity_defect(const BRepCheck_Analyzer& analyzer, const TopoDS_Shape& shape) {
  const auto named = [](const NCollection_List<BRepCheck_Status>& statuses) -> std::string {
    for (const BRepCheck_Status status : statuses) {
      if (status != BRepCheck_NoError) {
        std::ostringstream name;
        BRepCheck::Print(status, name);
        std::string text = name.str();
        while (!text.empty() && std::isspace(static_cast<unsigned char>(text.back()))) {
          text.pop_back();
        }
        return text;
      }
    }
    return {};
  };
  for (const TopAbs_ShapeEnum kind :
       {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_WIRE, TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID}) {
    TopTools_IndexedMapOfShape parts;
    TopExp::MapShapes(shape, kind, parts);
    for (int index = 1; index <= parts.Extent(); ++index) {
      const occ::handle<BRepCheck_Result> result = analyzer.Result(parts(index));
      if (result.IsNull() || analyzer.IsValid(parts(index))) continue;
      std::string defect = named(result->Status());
      for (result->InitContextIterator(); defect.empty() && result->MoreShapeInContext();
           result->NextShapeInContext()) {
        defect = named(result->StatusOnShape());
      }
      if (!defect.empty()) return defect;
    }
  }
  return {};
}

// Why a shape read from a file cannot be kept, or empty when it can: it
// has no face, fails the validity check, is a solid that is open or encloses
// no volume.
std::string shape_defect(const TopoDS_Shape& shape) {
  try {
    // Wires, edges and points are kept by no body: say so rather than let the
    // part fail as a whole without a reason (review 2026-11-01 EX-104).
    if (count_subshapes(shape, TopAbs_FACE) == 0) {
      return "has no face, so it is neither a solid nor a surface";
    }
    const BRepCheck_Analyzer analyzer(shape, true);
    if (!analyzer.IsValid()) {
      const std::string defect = first_validity_defect(analyzer, shape);
      return defect.empty() ? "fails the exact-shape validity check"
                            : "fails the exact-shape validity check (" + defect + ")";
    }
    if (const std::uint32_t open = open_solid_edges(shape); open > 0) {
      return "is not closed: " + std::to_string(open) + " of its edges bound only one face";
    }
    if (shape.ShapeType() == TopAbs_SOLID) {
      GProp_GProps volume;
      BRepGProp::VolumeProperties(shape, volume);
      GProp_GProps area;
      BRepGProp::SurfaceProperties(shape, area);
      // Thinner on average than the linear tolerance: no enclosed volume.
      if (!std::isfinite(volume.Mass()) || volume.Mass() <= tolerances().linear_mm * area.Mass()) {
        return "encloses no volume";
      }
    }
    return {};
  } catch (const Standard_Failure& failure) {
    return "raises " + standard_failure_message(failure);
  } catch (const std::exception& failure) {
    return std::string("raises ") + failure.what();
  }
}

std::string describe_rejected(
    const StepXdeData& data, const std::vector<RejectedShapeRecord>& rejected) {
  // An entity as its format writes it: "#720" in STEP, "D720" in IGES
  // (review 2026-11-01 EX-104).
  const char entity_prefix = std::string(data.format) == "IGES" ? 'D' : '#';
  std::ostringstream text;
  for (std::size_t index = 0; index < rejected.size(); ++index) {
    const RejectedShapeRecord& record = rejected[index];
    text << (index == 0 ? "" : "; ") << record.kind << ' ' << record.ordinal + 1;
    if (record.source_entity != 0) {
      text << " (entity " << entity_prefix << record.source_entity << ')';
    }
    text << ' ' << record.reason;
  }
  return text.str();
}

// The body of one part. A shape that cannot be kept is repaired if shape
// healing can (recorded with what was done); a part some of whose shapes
// still cannot be kept is the compound of the others, each refused shape
// recorded with its source entity and reason; a part none of whose shapes can
// be kept fails naming them all.
std::unique_ptr<NativeOperationResult> xde_part_result(
    const StepXdeData& data, std::uint32_t part_index) {
  if (part_index >= data.parts.size()) {
    return error_result(
        STATUS_INVALID_PARAMETER, xde_error(data, "part index is outside the manifest"));
  }
  const TopoDS_Shape shape = XCAFDoc_ShapeTool::GetShape(data.parts[part_index]);
  if (shape.IsNull()) {
    return error_result(STATUS_INVALID_SHAPE, xde_error(data, "part has no exact shape"));
  }
  // A part the file gives only a placement, as a CAD program writes an empty
  // component, was refused as "raises Bnd_Box is void", which reads as a
  // broken part (#2985: Industruino STEP, part 2).
  if (count_subshapes(shape, TopAbs_VERTEX) == 0) {
    return error_result(
        STATUS_INVALID_SHAPE,
        xde_error(data,
                  "part is empty: the file gives it no geometry, so nothing of it is lost "
                  "(export it again from its CAD program if it should have a body)"));
  }
  std::vector<TopoDS_Shape> shapes;
  collect_part_shapes(shape, shapes);
  const std::vector<std::uint32_t>* entities = part_index < data.part_shape_entities.size()
      && data.part_shape_entities[part_index].size() == shapes.size()
      ? &data.part_shape_entities[part_index]
      : nullptr;
  const auto refused = [&](std::size_t index, std::string defect) {
    return RejectedShapeRecord{
        static_cast<std::uint32_t>(index),
        shape_kind_name(shapes[index].ShapeType()),
        entities == nullptr ? 0 : (*entities)[index],
        std::move(defect)};
  };
  const auto refuse_part = [&](const std::vector<RejectedShapeRecord>& rejected) {
    return error_result(
        STATUS_INVALID_SHAPE,
        xde_error(data, "part has no shape that can be kept: ") + describe_rejected(data, rejected));
  };
  // The body checked, or null with why it raised in `failure`.
  const auto checked = [](const TopoDS_Shape& body, std::string& failure) {
    const std::uint32_t solids = count_subshapes(body, TopAbs_SOLID);
    std::unique_ptr<NativeOperationResult> result;
    try {
      result = success_result(body, {}, solids >= 2, false, {}, solids == 0);
    } catch (const Standard_Failure& error) {
      failure = "raises " + standard_failure_message(error);
    } catch (const std::exception& error) {
      failure = std::string("raises ") + error.what();
    }
    if (result != nullptr && result->status_code() != STATUS_OK) result.reset();
    return result;
  };
  // The whole part first: a part sound as a whole is kept as it is, so a
  // document that holds it reads the same body again, and its shapes cost no
  // check apart (review 2026-11-01 EX-102, EX-103).
  // A part of faces only that sewing closes into solids: its CAD program
  // wrote solids with their faces apart and the reader could make only faces
  // of them (#2985 SI-4). It is kept as those solids, the repair named; one
  // sewing does not close stays the faces it is.
  if (count_subshapes(shape, TopAbs_SOLID) == 0) {
    const bool declared_closed =
        part_index < data.part_declared_closed.size() && data.part_declared_closed[part_index];
    std::uint32_t joined = 0;
    TopoDS_Shape closed;
    try {
      closed = sewn(shape, joined);
      if (!closed.IsNull()
          && (count_subshapes(closed, TopAbs_SOLID) == 0 || !shape_defect(closed).empty()
              || (declared_closed && free_edge_count(closed) > 0))) {
        closed.Nullify();
      }
    } catch (const Standard_Failure&) {
      // Sewing that raises repairs nothing: the part is checked as read.
      closed.Nullify();
    }
    std::string unused;
    if (!closed.IsNull()) {
      if (auto result = checked(closed, unused)) {
        std::ostringstream repair;
        repair << "repaired: its faces were written apart; sewed " << joined << " free edges into "
               << count_subshapes(closed, TopAbs_SOLID) << " closed solid"
               << (count_subshapes(closed, TopAbs_SOLID) == 1 ? "" : "s") << " within "
               << tolerances().import_repair_mm << " mm";
        result->impl().repaired.push_back(RejectedShapeRecord{
            0, shape_kind_name(shape.ShapeType()), shapes.size() == 1 && entities != nullptr
                ? (*entities)[0] : 0, repair.str()});
        return result;
      }
    }
    // A solid of the file the reader could make only an open shell of, and
    // sewing does not close: kept, it would be a surface with no volume and
    // no mass (review 2026-12-02 R1202ac-STEP-1300).
    if (declared_closed) {
      if (const std::uint32_t open = free_edge_count(shape); open > 0) {
        std::ostringstream still;
        still << "is a solid in the file that is not closed: " << open
              << " of its edges bound only one face; shape healing could not close it (";
        if (joined > 0) still << "sewed " << joined << " free edges, ";
        still << "the solid would be left an open surface with no volume); export it again "
                 "from its CAD program";
        return refuse_part({RejectedShapeRecord{
            0, shape_kind_name(shape.ShapeType()),
            shapes.size() == 1 && entities != nullptr ? (*entities)[0] : 0, still.str()}});
      }
    }
  }
  std::string failure;
  if (open_solid_edges(shape) == 0) {
    if (auto whole = checked(shape, failure)) return whole;
  }
  if (shapes.size() == 1) {
    std::string defect = failure.empty() ? shape_defect(shape) : failure;
    if (defect.empty()) defect = "fails the exact-shape validity check";
    std::string repair;
    std::string still;
    const TopoDS_Shape fixed = repaired_shape(shape, defect, shape_defect, repair, still);
    if (!fixed.IsNull()) {
      failure.clear();
      if (auto result = checked(fixed, failure)) {
        result->impl().repaired.push_back(refused(0, std::move(repair)));
        return result;
      }
      still = defect + "; the repaired shape " + (failure.empty() ? "fails the check" : failure);
    }
    return refuse_part({refused(0, std::move(still))});
  }
  // A part of several shapes that fails as a whole keeps those that pass
  // apart and those a repair makes pass.
  std::vector<TopoDS_Shape> kept;
  std::vector<RejectedShapeRecord> rejected;
  std::vector<RejectedShapeRecord> repaired;
  for (std::size_t index = 0; index < shapes.size(); ++index) {
    ++xde_shapes_checked_apart;
    std::string defect = shape_defect(shapes[index]);
    if (defect.empty()) {
      kept.push_back(shapes[index]);
      continue;
    }
    std::string repair;
    std::string still;
    const TopoDS_Shape fixed = repaired_shape(shapes[index], defect, shape_defect, repair, still);
    if (fixed.IsNull()) {
      rejected.push_back(refused(index, std::move(still)));
    } else {
      kept.push_back(fixed);
      repaired.push_back(refused(index, std::move(repair)));
    }
  }
  if (kept.empty() && !rejected.empty()) return refuse_part(rejected);
  if (!rejected.empty() || !repaired.empty()) {
    TopoDS_Compound salvaged;
    BRep_Builder builder;
    builder.MakeCompound(salvaged);
    for (const TopoDS_Shape& part : kept) {
      builder.Add(salvaged, part);
    }
    failure.clear();
    const TopoDS_Shape body = kept.size() == 1 ? kept.front() : TopoDS_Shape(salvaged);
    if (auto result = checked(body, failure)) {
      result->impl().rejected = std::move(rejected);
      result->impl().repaired = std::move(repaired);
      return result;
    }
  }
  // The shapes passed apart but not together.
  return error_result(
      STATUS_INVALID_SHAPE,
      xde_error(data, "part fails the exact-shape validity check as a whole")
          + (failure.empty() ? std::string() : ": " + failure));
}

} // namespace

struct NativeXdeDocument::Impl {
  StepXdeData data;
  // Empty once the document loaded; the reason it did not otherwise.
  std::string error;
};

NativeXdeDocument::NativeXdeDocument(std::unique_ptr<Impl> impl) noexcept
    : impl_(std::move(impl)) {}
NativeXdeDocument::~NativeXdeDocument() = default;

const NativeXdeDocument::Impl& NativeXdeDocument::impl() const noexcept { return *impl_; }

std::unique_ptr<NativeXdeDocument> open_xde_document_native(rust::Str path, bool iges) noexcept {
  try {
    auto impl = std::make_unique<NativeXdeDocument::Impl>();
    impl->data.format = iges ? "IGES" : "STEP";
    const std::string native_path(path.data(), path.size());
    if (native_path.empty()) {
      impl->error = xde_error(impl->data, "path is invalid");
    } else {
      const bool loaded = iges
          ? load_iges_xde(native_path, impl->data, impl->error)
          : load_step_xde(native_path, impl->data, impl->error);
      if (!loaded && impl->error.empty()) {
        impl->error = xde_error(impl->data, "document could not be loaded");
      }
    }
    return std::make_unique<NativeXdeDocument>(std::move(impl));
  } catch (...) {
    return nullptr;
  }
}

std::unique_ptr<NativeXdeDocument> open_step_xde_document_native(rust::Str path) noexcept {
  return open_xde_document_native(path, false);
}

std::unique_ptr<NativeXdeDocument> open_iges_xde_document_native(rust::Str path) noexcept {
  return open_xde_document_native(path, true);
}

rust::String xde_document_manifest_native(const NativeXdeDocument& document) noexcept {
  try {
    const auto& impl = document.impl();
    if (!impl.error.empty()) {
      return rust::String("ERR\t" + hex_encode(impl.error));
    }
    return rust::String(encode_xde_manifest(impl.data));
  } catch (const Standard_Failure& failure) {
    return rust::String("ERR\t" + hex_encode(failure.GetMessageString()));
  } catch (const std::exception& failure) {
    return rust::String("ERR\t" + hex_encode(failure.what()));
  } catch (...) {
    return rust::String("ERR\t" + hex_encode(xde_error(document.impl().data, "exception is unknown")));
  }
}

rust::String xde_document_length_unit_native(const NativeXdeDocument& document) noexcept {
  try {
    return rust::String(document.impl().data.length_unit);
  } catch (...) {
    return rust::String();
  }
}

std::unique_ptr<NativeOperationResult> xde_document_part_native(
    const NativeXdeDocument& document, std::uint32_t part_index) noexcept {
  return guarded([&] {
    const auto& impl = document.impl();
    if (!impl.error.empty()) {
      return error_result(STATUS_INVALID_PARAMETER, impl.error);
    }
    return xde_part_result(impl.data, part_index);
  });
}

template <typename Writer>
rust::String export_xde_assembly_native(
    rust::Str manifest, rust::Str path) noexcept {
  try {
    const std::string encoded(manifest.data(), manifest.size());
    const std::string output_path(path.data(), path.size());
    std::vector<StepXdeExportPart> parts;
    std::vector<StepXdeExportNode> nodes;
    std::string error;
    if (output_path.empty() || !parse_step_xde_export(encoded, parts, nodes, error)) {
      return rust::String(error.empty() ? "invalid STEP XDE export path" : error);
    }

    const occ::handle<TDocStd_Document> document =
        new TDocStd_Document(TCollection_ExtendedString("BinXCAF"));
    const occ::handle<XCAFDoc_ShapeTool> shapes =
        XCAFDoc_DocumentTool::ShapeTool(document->Main());
    const occ::handle<XCAFDoc_ColorTool> colors =
        XCAFDoc_DocumentTool::ColorTool(document->Main());
    if (shapes.IsNull() || colors.IsNull()) {
      return rust::String("STEP XDE document tools are unavailable");
    }

    for (StepXdeExportPart& part : parts) {
      const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
      STEPControl_Reader reader;
      if (reader.ReadFile(part.path.c_str()) != IFSelect_RetDone
          || reader.TransferRoots() == 0) {
        return rust::String("STEP XDE writer could not reread an exact part source");
      }
      part.shape = reader.OneShape();
      if (part.shape.IsNull()) {
        return rust::String("STEP XDE writer received a null exact part shape");
      }
      if constexpr (std::is_same_v<Writer, STEPCAFControl_Writer>) {
        part.label = shapes->AddShape(part.shape, false);
        if (part.label.IsNull()) {
          return rust::String("STEP XDE writer could not register an exact part definition");
        }
        set_xde_name(part.label, part.name);
      }
    }

    if constexpr (std::is_same_v<Writer, STEPCAFControl_Writer>) {
      std::vector<TDF_Label> node_definitions(nodes.size());
    for (std::size_t index = 0; index < nodes.size(); ++index) {
      const StepXdeExportNode& node = nodes[index];
      if (node.part_index >= 0) {
        node_definitions[index] = parts[static_cast<std::size_t>(node.part_index)].label;
      } else {
        node_definitions[index] = shapes->NewShape();
        if (node_definitions[index].IsNull()) {
          return rust::String("STEP XDE writer could not create an assembly definition");
        }
        set_xde_name(node_definitions[index], node.name);
      }
    }

    const TDF_Label root = shapes->NewShape();
    if (root.IsNull()) {
      return rust::String("STEP XDE writer could not create the model root");
    }
    set_xde_name(root, "Ketchup model");
    for (std::size_t index = 0; index < nodes.size(); ++index) {
      const StepXdeExportNode& node = nodes[index];
      const TDF_Label parent = node.parent_id < 0
          ? root
          : node_definitions[static_cast<std::size_t>(node.parent_id)];
      const TDF_Label component = shapes->AddComponent(
          parent, node_definitions[index], TopLoc_Location(node.transform));
      if (component.IsNull()) {
        return rust::String("STEP XDE writer could not attach an assembly component");
      }
      set_xde_name(component, node.name);
      if (node.has_color) {
        const Quantity_Color color(
            static_cast<double>(node.color[0]) / 255.0,
            static_cast<double>(node.color[1]) / 255.0,
            static_cast<double>(node.color[2]) / 255.0,
            Quantity_TOC_sRGB);
        colors->SetColor(component, color, XCAFDoc_ColorGen);
        colors->SetColor(component, color, XCAFDoc_ColorSurf);
      }
    }
      shapes->UpdateAssemblies();
    } else {
      for (std::size_t index = 0; index < nodes.size(); ++index) {
        const StepXdeExportNode& node = nodes[index];
        if (node.part_index < 0) {
          continue;
        }
        gp_Trsf world = node.transform;
        for (std::int32_t parent = node.parent_id; parent >= 0;
             parent = nodes[static_cast<std::size_t>(parent)].parent_id) {
          gp_Trsf composed = nodes[static_cast<std::size_t>(parent)].transform;
          composed.Multiply(world);
          world = composed;
        }
        BRepBuilderAPI_Transform placed(
            parts[static_cast<std::size_t>(node.part_index)].shape, world, true);
        if (!placed.IsDone()) {
          return rust::String("IGES XDE writer could not bake an occurrence transform");
        }
        const TDF_Label occurrence = shapes->AddShape(placed.Shape(), false);
        if (occurrence.IsNull()) {
          return rust::String("IGES XDE writer could not register an occurrence solid");
        }
        set_xde_name(occurrence, node.name);
        if (node.has_color) {
          const Quantity_Color color(
              static_cast<double>(node.color[0]) / 255.0,
              static_cast<double>(node.color[1]) / 255.0,
              static_cast<double>(node.color[2]) / 255.0,
              Quantity_TOC_sRGB);
          colors->SetColor(occurrence, color, XCAFDoc_ColorGen);
          colors->SetColor(occurrence, color, XCAFDoc_ColorSurf);
        }
      }
    }

    std::unique_ptr<IgesBrepModeGuard> iges_mode;
    std::unique_lock<std::mutex> step_lock;
    if constexpr (std::is_same_v<Writer, IGESCAFControl_Writer>) {
      iges_mode = std::make_unique<IgesBrepModeGuard>();
      if (!iges_mode->active()) {
        return rust::String("IGES XDE writer could not enable BRep mode");
      }
    } else {
      step_lock = std::unique_lock<std::mutex>(exchange_translation_mutex());
    }
    Writer writer;
    writer.SetColorMode(true);
    writer.SetNameMode(true);
    bool transferred = false;
    if constexpr (std::is_same_v<Writer, STEPCAFControl_Writer>) {
      transferred = writer.Transfer(document, STEPControl_AsIs);
    } else {
      transferred = writer.Transfer(document);
    }
    if (!transferred) {
      return rust::String("XDE writer could not transfer the assembly document");
    }
    bool written = false;
    if constexpr (std::is_same_v<Writer, STEPCAFControl_Writer>) {
      written = writer.Write(output_path.c_str()) == IFSelect_RetDone;
    } else {
      written = writer.Write(output_path.c_str());
    }
    if (!written) {
      return rust::String("XDE writer could not write the assembly document");
    }
    return rust::String();
  } catch (const Standard_Failure& failure) {
    return rust::String(failure.GetMessageString());
  } catch (const std::exception& failure) {
    return rust::String(failure.what());
  } catch (...) {
    return rust::String("unknown STEP XDE export exception");
  }
}

rust::String export_step_xde_assembly_native(
    rust::Str manifest, rust::Str path) noexcept {
  return export_xde_assembly_native<STEPCAFControl_Writer>(manifest, path);
}

rust::String export_iges_xde_assembly_native(
    rust::Str manifest, rust::Str path) noexcept {
  return export_xde_assembly_native<IGESCAFControl_Writer>(manifest, path);
}

std::unique_ptr<NativeOperationResult> import_step_native(rust::Str path) noexcept {
  return guarded([&] {
    const std::string native_path(path.data(), path.size());
    const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
    STEPControl_Reader reader;
    if (reader.ReadFile(native_path.c_str()) != IFSelect_RetDone) {
      return error_result(STATUS_INVALID_PARAMETER, "STEP reader could not read the fixture");
    }
    if (reader.TransferRoots() == 0) {
      return error_result(STATUS_INVALID_SHAPE, "STEP fixture contains no transferable roots");
    }
    const TopoDS_Shape shape = reader.OneShape();
    const std::uint32_t solids = count_subshapes(shape, TopAbs_SOLID);
    return success_result(shape, {}, solids >= 2, false, {}, solids == 0);
  });
}

std::unique_ptr<NativeOperationResult> import_step_solid_native(
    rust::Str path, std::uint32_t solid_ordinal) noexcept {
  return guarded([&] {
    const std::string native_path(path.data(), path.size());
    const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
    STEPControl_Reader reader;
    if (reader.ReadFile(native_path.c_str()) != IFSelect_RetDone) {
      return error_result(STATUS_INVALID_PARAMETER, "STEP reader could not read the fixture");
    }
    if (reader.TransferRoots() == 0) {
      return error_result(STATUS_INVALID_SHAPE, "STEP fixture contains no transferable roots");
    }
    TopExp_Explorer explorer(reader.OneShape(), TopAbs_SOLID);
    for (std::uint32_t ordinal = 0; ordinal < solid_ordinal && explorer.More(); ++ordinal) {
      explorer.Next();
    }
    if (!explorer.More()) {
      return error_result(STATUS_INVALID_PARAMETER, "STEP solid ordinal is outside the transferred assembly");
    }
    return success_result(explorer.Current(), {});
  });
}

rust::String step_length_unit_native(rust::Str path) noexcept {
  try {
    const std::string native_path(path.data(), path.size());
    const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
    STEPControl_Reader reader;
    ++step_source_parses;
    if (reader.ReadFile(native_path.c_str()) != IFSelect_RetDone) {
      return rust::String();
    }
    return rust::String(file_length_unit(reader));
  } catch (...) {
    return rust::String();
  }
}

std::uint64_t step_source_parses_on_this_thread_native() noexcept { return step_source_parses; }

std::uint64_t iges_source_parses_on_this_thread_native() noexcept { return iges_source_parses; }

std::uint64_t source_entity_scans_on_this_thread_native() noexcept { return source_entity_scans; }

std::uint64_t xde_shapes_checked_apart_on_this_thread_native() noexcept {
  return xde_shapes_checked_apart;
}

std::unique_ptr<NativeOperationResult> import_iges_native(rust::Str path) noexcept {
  return guarded([&] {
    const std::string native_path(path.data(), path.size());
    const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
    IGESControl_Reader reader;
    ++iges_source_parses;
    if (reader.ReadFile(native_path.c_str()) != IFSelect_RetDone) {
      return error_result(STATUS_INVALID_PARAMETER, "IGES reader could not read the source");
    }
    if (reader.TransferRoots() == 0) {
      return error_result(STATUS_INVALID_SHAPE, "IGES source contains no transferable roots");
    }
    const TopoDS_Shape shape = reader.OneShape();
    const std::uint32_t solids = count_subshapes(shape, TopAbs_SOLID);
    return success_result(shape, {}, solids >= 2, false, {}, solids == 0);
  });
}

rust::String iges_length_unit_native(rust::Str path) noexcept {
  try {
    const std::string native_path(path.data(), path.size());
    const std::lock_guard<std::mutex> lock(exchange_translation_mutex());
    IGESControl_Reader reader;
    ++iges_source_parses;
    if (reader.ReadFile(native_path.c_str()) != IFSelect_RetDone) {
      return rust::String();
    }
    return rust::String(iges_file_length_unit(reader));
  } catch (...) {
    return rust::String();
  }
}

} // namespace ketchup::exact
