//! Bodies a program reads from STEP files (`imported()`, and the library's
//! `purchased()` for bought parts). An evaluation cannot read files: it runs in
//! a worker without them. So the program only names the file, and the host
//! reads it after the evaluation and records here what it read: the file's own
//! name, the part of an assembly it took and the exact kernel's account of the
//! body, its bounds among it. The worker's own report sees the body without
//! extent; its collisions come from the window's exact check, which runs on
//! the placed bodies after the apply and is the report the apply answers with.

use crate::model::{Part, ProgramModel, ProgramOperation, ProgramPartBody};
use ketchup_model::document::Transform;
use ketchup_model::import::StepImportEvidence;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramImport {
    /// The file as the program names it: relative to the folder of the
    /// program's own file and inside it (`check_inside_program_folder`).
    pub file: String,
    /// The part of an assembly file to take, by the name the file gives it;
    /// the whole file, every solid in its place, when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// What the host read of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<ImportedBody>,
}

/// What the host read of a program's STEP file.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ImportedBody {
    /// The file's own name, without its folder.
    pub file_name: String,
    /// Where the part lies among the parts of the file, as the exact kernel
    /// numbers them; none for the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_index: Option<u32>,
    pub evidence: StepImportEvidence,
    /// Where the assembly places the part, from its root down to it; the
    /// body is in the part's own frame and `evidence` measures it there.
    /// None when that is no move, and for the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Transform>,
    /// What reading the part repaired to keep it, one line per shape
    /// (`ketchup_model::import::repair_record`); empty when read as it was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repairs: Vec<String>,
}

impl ProgramImport {
    /// Bounds of the body in its own frame (the file's coordinates, an
    /// assembly part's own); a point at the origin until the file is read.
    #[must_use]
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        self.read.as_ref().map_or(([0.0; 3], [0.0; 3]), |read| {
            (read.evidence.bounds_mm[0], read.evidence.bounds_mm[1])
        })
    }

    /// Records what the host read and sizes `part` by it. The program placed
    /// the file's frame; an assembly part's frame is where the assembly puts
    /// it in that, so the part's frame takes the assembly's placement too.
    pub fn record(part: &mut Part, read: ImportedBody) {
        if let Some(placement) = read.placement {
            let matrix = placement.matrix();
            let linear: [[f64; 3]; 3] =
                std::array::from_fn(|row| std::array::from_fn(|column| matrix[row * 4 + column]));
            let offset = [matrix[3], matrix[7], matrix[11]];
            part.at_mm = std::array::from_fn(|row| {
                part.at_mm[row]
                    + (0..3)
                        .map(|k| part.rotation[row][k] * offset[k])
                        .sum::<f64>()
            });
            part.rotation = crate::frame::multiply(&part.rotation, &linear);
        }
        let [min, max] = read.evidence.bounds_mm;
        if let ProgramPartBody::Imported(import) = &mut part.body {
            import.read = Some(read);
            part.size_mm = std::array::from_fn(|axis| max[axis] - min[axis]);
        }
    }
}

impl Part {
    /// The file this part's body is read from, when it is.
    #[must_use]
    pub fn imported(&self) -> Option<&ProgramImport> {
        match &self.body {
            ProgramPartBody::Imported(import) => Some(import),
            _ => None,
        }
    }

    /// The file this part's body is read from, while the host has not read
    /// it: the part is a point until then, so no check knows its weight, what
    /// it touches or where it collides (review 2026-11-24 R1124og-STEP-902).
    #[must_use]
    pub fn unread_import(&self) -> Option<&str> {
        self.imported()
            .filter(|import| import.read.is_none())
            .map(|import| import.file.as_str())
    }

    /// Why no member's statics is complete while this part's file is not
    /// read: it is weighed or under an area load, and its load and where it
    /// bears are not known yet (R1124og-STEP-902). None when it is read or
    /// carries no load.
    #[must_use]
    pub(crate) fn unread_load(&self, model: &crate::model::ProgramModel) -> Option<String> {
        let file = self.unread_import()?;
        let loaded = !self.tags.is_disjoint(&model.weight_scope)
            || (model.area_loads.iter()).any(|load| !self.tags.is_disjoint(&load.on));
        loaded.then(|| {
            format!(
                "{} is read from {file:?}, which was not read yet; its load and where it \
                 bears are not known",
                self.name
            )
        })
    }

    /// The volume of the body the host read, mm³.
    #[must_use]
    pub fn imported_volume_mm3(&self) -> Option<f64> {
        let read = self.imported()?.read.as_ref()?;
        Some(read.evidence.volume_mm3).filter(|volume| *volume > 0.0)
    }

    /// Where the program placed the frame of the assembly file this part
    /// was read from: its own frame with the assembly's placement of it
    /// undone ([`ProgramImport::record`]). None for a whole file or one not
    /// read yet.
    fn assembly_frame(&self) -> Option<([f64; 3], crate::frame::Mat3)> {
        let import = self.imported()?;
        import.part.as_ref()?;
        let read = import.read.as_ref()?;
        let Some(placement) = read.placement else {
            return Some((self.at_mm, self.rotation));
        };
        let matrix = placement.matrix();
        let linear: crate::frame::Mat3 =
            std::array::from_fn(|row| std::array::from_fn(|column| matrix[row * 4 + column]));
        let rotation = crate::frame::multiply(&self.rotation, &crate::frame::transposed(&linear));
        let offset = crate::frame::apply(&rotation, [matrix[3], matrix[7], matrix[11]]);
        Some((std::array::from_fn(|i| self.at_mm[i] - offset[i]), rotation))
    }
}

/// `a` and `b` are two parts of one assembly file that both sit where that
/// file puts them, the program having placed the file once for both: where
/// they meet, the file's maker assembled them so (a fitting on its mounting
/// plate), and the overlap is no collision of the program's. The two
/// placements may differ by the rounding of the matrices that carried them.
#[must_use]
pub fn same_assembly_placement(a: &Part, b: &Part) -> bool {
    let (Some(ia), Some(ib)) = (a.imported(), b.imported()) else {
        return false;
    };
    ia.part != ib.part && !same_part_read(a, b) && same_assembly_frame(a, b)
}

/// `a` and `b` are one part of one assembly file placed twice where the file
/// puts it, the program having placed the file once for both, under the same
/// `part=` name or two that name the same part (its product and its placement,
/// review 2026-11-26 R1126ac P3: they were taken for two parts in contact, and
/// the hardware list counted the one part twice).
#[must_use]
pub fn same_part_twice(a: &Part, b: &Part) -> bool {
    same_part_read(a, b) && same_assembly_frame(a, b)
}

/// Both read the same part of the same assembly file.
fn same_part_read(a: &Part, b: &Part) -> bool {
    let (Some(ia), Some(ib)) = (a.imported(), b.imported()) else {
        return false;
    };
    let index = |import: &ProgramImport| import.read.as_ref().and_then(|read| read.part_index);
    ia.file == ib.file && index(ia).is_some() && index(ia) == index(ib)
}

/// Where the program placed the assembly file of `a` and of `b` is the same,
/// up to the rounding of the matrices that carried them.
fn same_assembly_frame(a: &Part, b: &Part) -> bool {
    let (Some(ia), Some(ib)) = (a.imported(), b.imported()) else {
        return false;
    };
    if ia.file != ib.file {
        return false;
    }
    let (Some((at_a, rot_a)), Some((at_b, rot_b))) = (a.assembly_frame(), b.assembly_frame())
    else {
        return false;
    };
    let rounding = ketchup_model::tolerance::ACCUMULATED_ROUNDING;
    (0..3).all(|i| {
        (at_a[i] - at_b[i]).abs() <= rounding
            && (0..3).all(|j| (rot_a[i][j] - rot_b[i][j]).abs() <= rounding)
    })
}

impl ProgramModel {
    /// Every part whose body a file holds, in the model and in its components.
    pub fn imported_parts_mut(&mut self) -> impl Iterator<Item = &mut Part> {
        self.parts
            .iter_mut()
            .chain(
                self.components
                    .iter_mut()
                    .flat_map(|component| component.parts.iter_mut()),
            )
            .filter(|part| part.imported().is_some())
    }
}

#[cfg(test)]
#[path = "imported_tests.rs"]
mod tests;

/// Why the program of part `name` may not read `file`: only files in the
/// folder of the program's own file or below it, so a program someone sends
/// reads nothing else of the computer it runs on. The host checks the real
/// path again when it reads, links included.
///
/// # Errors
/// `file` is absolute, or a `..` takes it out of the program's folder.
pub fn check_inside_program_folder(name: &str, file: &str) -> anyhow::Result<()> {
    use std::path::Component;
    // The same answer on every system: a backslash separates and a colon
    // (drive "C:", alternate stream "a.step:x") is refused, as Windows reads
    // them, even where the program is checked on Linux or macOS.
    let outside = || {
        anyhow::anyhow!(
            "{name:?}: {file:?} is outside the folder of the program's file; copy the STEP file into that folder (or below it) and give its path from there, e.g. \"supplier/article.step\""
        )
    };
    if file.contains(':') {
        return Err(outside());
    }
    let normalized = file.replace('\\', "/");
    let path = std::path::Path::new(&normalized);
    let mut depth = 0_usize;
    for component in path.components() {
        match component {
            Component::Normal(segment) if windows_device(&segment.to_string_lossy()) => {
                anyhow::bail!(
                    "{name:?}: {file:?} names a device of Windows ({:?}), not a file; rename the STEP file",
                    segment.to_string_lossy()
                );
            }
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(outside());
            }
        }
    }
    Ok(())
}

/// A name Windows reads as a device whatever its extension (`CON.step`,
/// `com1.step`, `NUL .txt`), so it opens no file of the program's folder
/// (review 2026-11-26 R1126ac P3: it passed the check).
fn windows_device(segment: &str) -> bool {
    let stem = segment.split_once('.').map_or(segment, |(stem, _)| stem);
    let stem = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        return true;
    }
    let Some(number) = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
    else {
        return false;
    };
    matches!(
        number,
        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
    )
}

/// The name of `operation` on `part`, or why a part read from a file cannot
/// take it: its body is the file's, so it is neither shaped, drilled nor
/// used as another part's tool.
///
/// # Errors
/// `part` is read from a file, or the operation's tool is.
pub(crate) fn operation_name<'a>(
    part: &Part,
    operation: &'a ProgramOperation,
) -> anyhow::Result<&'a str> {
    let name = operation.name();
    if let Some(import) = part.imported() {
        anyhow::bail!(
            "{name:?} on {:?}: the part is read from {:?} and takes no operations; shape the parts it fits instead",
            part.name,
            import.file
        );
    }
    if let ProgramOperation::Boolean(boolean) = operation
        && let Some(import) = boolean.tool.imported()
    {
        anyhow::bail!(
            "{name:?} on {:?}: {:?} is read from {:?} and cannot be a tool; cut with a tool body of the room it needs",
            part.name,
            boolean.tool.name,
            import.file
        );
    }
    Ok(name)
}
