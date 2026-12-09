//! A drawing of its own for a project started without one (capability review 2026-12-09
//! run 1444): Draw into drawing in a document with no drawing to draw into makes an empty
//! one lying as a plan, with layer "0", one Undo step, and draws into it. Window selection,
//! grips, groups, lineweights and linetypes then work in a project with no DWG base too.

use crate::import_source::BoxedCause;
use crate::renderer::underlay::UnderlayGeometry;
use crate::*;
use ketchup_model::underlay::snap::UnderlaySnapIndex;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, UnderlayLinesBuilder, plan_underlay};

/// The layer a drawing of its own starts with, as one made in AutoCAD does.
pub(crate) const BLANK_LAYER: &str = "0";

/// The file a drawing of its own is written back from: an empty AutoCAD 2000 drawing in
/// millimetres (ezdxf 1.4.4 `new("R2000", setup=False, units=4)`), version 2000 so the
/// lineweights given in Kečup are written.
const BLANK_DXF: &[u8] = include_bytes!("../../assets/blank-drawing-r2000.dxf");

/// Where the program worker reads [`BLANK_DXF`] from.
pub(crate) fn blank_dxf_path() -> PathBuf {
    std::env::temp_dir()
        .join("ketchup-blank-drawing")
        .join("blank-drawing-r2000.dxf")
}

/// Writes [`BLANK_DXF`] to [`blank_dxf_path`] unless it is already there: in a folder of
/// the user's only, not through a link in its place, as the temporary folder may be shared.
pub(crate) fn write_blank_dxf() -> std::io::Result<()> {
    let path = blank_dxf_path();
    if std::fs::read(&path).ok().as_deref() == Some(BLANK_DXF) {
        return Ok(());
    }
    if let Some(directory) = path.parent() {
        ketchup_user_files::create_private_folder(directory)?;
    }
    let mut file = ketchup_user_files::side_file(&path, true)?;
    std::io::Write::write_all(&mut file, BLANK_DXF)
}

/// The layers and lines of a drawing of its own as made: layer "0" and nothing on it.
fn blank_lines() -> (Vec<String>, UnderlayLines) {
    let mut builder = UnderlayLinesBuilder::default();
    builder.add_pieces(BLANK_LAYER, &[]);
    builder.finish()
}

impl KetchupApp {
    /// The file a drawing of its own, `id`, is written back from: none for a drawing or
    /// image read from a file.
    pub(crate) fn blank_drawing_source(&self, id: UnderlayId) -> Option<PathBuf> {
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(id)?;
        if underlay.raster.is_some() {
            return None;
        }
        // Its lines are those of a drawing as made: all it shows was drawn in Kečup. A file
        // read with nothing on it is not imported, so no read drawing has these lines.
        let blobs = self.file.container_data.blobs();
        let stored = blobs.get(&underlay.lines_blob())?;
        (stored.as_slice() == blank_lines().1.encode().as_slice()).then(blank_dxf_path)
    }

    /// Whether the document holds a drawing with layers, one the drawing tools can draw
    /// into once it is selected; an image has none.
    pub(crate) fn has_drawing_to_draw_into(&self) -> bool {
        self.document
            .current()
            .underlays()
            .any(|underlay| !underlay.layers.is_empty())
    }

    /// Adds an empty drawing lying as a plan, with layer "0", as one Undo step, and selects
    /// it alone.
    pub(crate) fn add_blank_drawing(&mut self) -> Result<UnderlayId, ImportError> {
        let kind = ImportKind::File(ImportFormat::Dxf);
        let failed = |cause: BoxedCause| ImportError::failed(kind, cause);
        let (layers, lines) = blank_lines();
        let bytes = lines.encode();
        let key = sha256_bytes(&bytes);
        let name = self.catalog.text("blank-drawing-name");
        let (batch, id) = plan_underlay(
            &self.document.current(),
            &name,
            &layers,
            &[],
            key,
            [0.0; 2],
            None,
        )
        .map_err(|error| failed(error.into()))?;
        let snaps = Arc::new(UnderlaySnapIndex::new(&lines));
        let geometry = Arc::new(UnderlayGeometry::new(key, &lines));
        self.keep_underlay_lines((batch, kind), bytes, &lines, (snaps, geometry), None)?;
        self.selection.select_underlay(id);
        Ok(id)
    }
}
