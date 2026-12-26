//! Size limits on input, one name per quantity.
//!
//! A limit keeps a request bounded: it caps how much work or memory one input can
//! demand. Every crate checks against these names; a crate never restates a value.
//! A limit that only one crate knows about stays in that crate. The largest length is
//! [`crate::MAX_COORDINATE_MM`]: a distance never exceeds the model space it lives in.

/// Shortest edge, distance, radius, thickness or extent a feature may have, in mm:
/// 1e5 linear tolerances, so a feature this small is still unambiguous geometry.
pub const MIN_LENGTH_MM: f64 = 0.01;

/// Most segments in a sweep or slot path, a program path, or the quarter turns of a helix.
pub const PATH_SEGMENTS: usize = 64;

/// The sharpest corner a sweep path is mitred at, as the turn it makes in degrees: past it
/// the tip runs out to more than four times the width of the section.
pub const MITRE_TURN_DEGREES: f64 = 150.0;

/// Most segments in one planar profile loop, including its small corner arcs.
pub const PLANAR_PROFILE_SEGMENTS: usize = 256;

/// Most holes in one planar region.
pub const REGION_HOLES: usize = 64;

/// Most segments across all loops of one planar region.
pub const REGION_SEGMENTS: usize = PATH_SEGMENTS * REGION_HOLES;

/// Most vertices in one mesh: a mesh body, one imported STL, glTF primitive or scene
/// definition.
pub const MESH_VERTICES: usize = 5_000_000;

/// Most triangles in one mesh, including a tessellated display mesh.
pub const MESH_TRIANGLES: usize = 2 * MESH_VERTICES;

/// Most bytes the window's overlays of one occurrence hold together: those kept for
/// earlier cameras and those being worked out for new ones. The overlay of a mesh at
/// [`MESH_TRIANGLES`] holds some 0.6 GB; counted by number, a wheel zoom over it kept
/// four and worked four more out (review 2026-12-02 R1202ac-STL-1301). The newest
/// overlay is kept, and one worked out, however large.
pub const OCCURRENCE_OVERLAY_BYTES: usize = 1024 * 1024 * 1024;

/// Most group-code pairs one drawing import (DXF, or the DXF of a DWG) reads, some
/// 120 MB of DXF text: the project of a building, tens of megabytes, passes; a runaway
/// file stops.
pub const DRAWING_PAIRS: usize = 10_000_000;

/// Most entities one drawing import reads, those placed by block inserts included.
pub const DRAWING_ENTITIES: usize = 1_000_000;

/// Most profiles one drawing import makes, all in one Undo step.
pub const DRAWING_PROFILES: usize = 50_000;

/// Most bytes the lines of one underlay hold inflated, some 16 million points: a drawing
/// read within [`DRAWING_ENTITIES`] holds a tenth of it; a blob declaring more is refused
/// before it is inflated, and a drawing reading to more is not added.
pub const UNDERLAY_LINES_BYTES: usize = 256 * 1024 * 1024;

/// Clipboard preview bounds, checked before placing imported geometry.
pub const CLIPBOARD_EDGES: usize = 250_000;
pub const CLIPBOARD_PARTS: usize = 4096;
pub const CLIPBOARD_NAME_BYTES: usize = 1024;
/// Most groups one part on the clipboard lies in, one in another.
pub const CLIPBOARD_GROUP_DEPTH: usize = 64;
pub const CLIPBOARD_OUTLINE_POINTS: usize = 4096;

/// Most steps in one instance path (nesting depth of definitions).
pub const INSTANCE_PATH_STEPS: usize = 256;

/// Most placed instances one export or drawing writes.
pub const EXPORT_INSTANCES: usize = 8_000;

/// Most vertices one mesh export writes.
pub const EXPORT_VERTICES: usize = 2 * MESH_VERTICES;

/// Most triangles one mesh export writes.
pub const EXPORT_TRIANGLES: usize = 2 * EXPORT_VERTICES;

/// Largest serialized report one query returns (a scene, index, workset or
/// validation report), in bytes.
pub const REPORT_TEXT_BYTES: usize = 4 * 1024 * 1024;

/// Most revisions one document keeps to step back to with Undo, for manual and program
/// edits alike, in memory only: a saved file holds the current revision alone. Committing
/// beyond it drops the oldest revision.
pub const UNDO_REVISIONS: usize = 30;

/// Most batch jobs one host keeps open at a time.
pub const BATCH_JOBS: usize = 16;

/// Longest name, in bytes: a part, feature, parameter path, case or fingerprint label.
pub const NAME_BYTES: usize = 128;

/// Longest free-text field, in bytes: a backend, tolerance description, imported label
/// or plan name.
pub const TEXT_BYTES: usize = 1_024;

/// Longest catalogue item reference, in bytes: the item a spring or another
/// bought part is ordered by.
pub const CATALOGUE_REFERENCE_BYTES: usize = 256;

/// Most topology references (edges or faces) one feature or analysis case names: a
/// fillet, chamfer, shell opening or constrained faces.
pub const FEATURE_REFERENCES: usize = 64;

/// Most radius stations along one variable fillet.
pub const FILLET_RADIUS_STATIONS: usize = 32;

/// Most sections one loft passes through.
pub const LOFT_SECTIONS: usize = 16;

/// Most surfaces one knit joins.
pub const KNIT_SURFACES: usize = 256;

/// The widest a control point's weight may stray from 1, either way: a weight
/// lies in `1 / NURBS_WEIGHT_SPAN ..= NURBS_WEIGHT_SPAN`. Past it the rational
/// surface is evaluated as a pole or a cusp, not a shape (`f64::MAX` and 1e-300
/// were taken, review 2026-11-20 ac P3).
pub const NURBS_WEIGHT_SPAN: f64 = 1.0e6;
