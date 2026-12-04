//! The imported STEP or IGES source a worker read last (review 2026-10-18 EX-8).
//!
//! Evaluating imported parts asks the worker to inspect a part, then to
//! tessellate it, part after part, and each request parsed the whole source
//! again: 300 full parses for a 100-part STEP on every reopen. Every request
//! about an XDE source now reads it here, and the worker keeps the document of
//! the last source it read, by format and SHA-256, so the requests that follow
//! about the same source are answered from that one parse. Only one is kept: a
//! request about another source releases it before reading that one.

use super::output_cache::{MAX_CACHED_GRAPH_OUTPUT_BYTES, OutputCache};
use super::{
    ExactBackend, SourceFile, WorkerFailure, backend_failure, geometry_failure, temp_path,
    verified_copy,
};
use ketchup_exact::{ExactOpOutput, GeometryError, StepXdeDocument};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum XdeFormat {
    Step,
    Iges,
}

impl XdeFormat {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Step => "STEP",
            Self::Iges => "IGES",
        }
    }
}

struct ReadSource {
    format: XdeFormat,
    sha256: String,
    byte_len: u64,
    document: StepXdeDocument,
    /// The parts built of it, by index. The review builds every part, then
    /// evaluation inspects and tessellates each, and building a part again
    /// repeated its whole check, bounds and volume (#2985: a 19-part STEP spent
    /// 63 of its 80 s evaluation in them).
    parts: OutputCache<ExactOpOutput>,
}

/// Most parts kept of one source, and the bytes their evidence may hold
/// together: half of what a worker keeps of graph outputs, so both leave it
/// room to work.
const MAX_KEPT_PARTS: usize = 4096;
const MAX_KEPT_PART_BYTES: usize = MAX_CACHED_GRAPH_OUTPUT_BYTES / 2;

/// One built manifest part, or the geometry error that refused it.
pub(super) type BuiltPart = Result<Rc<ExactOpOutput>, GeometryError>;

#[derive(Default)]
pub(super) struct SourceDocument(Option<ReadSource>);

#[cfg(test)]
thread_local! {
    static PARTS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many parts this thread built from a kept source document.
#[cfg(test)]
pub(super) fn parts_built_on_this_thread() -> usize {
    PARTS_BUILT.with(std::cell::Cell::get)
}

impl SourceDocument {
    /// The XDE document of `source` and its length in bytes; the source is read
    /// and verified against its SHA-256 unless it is the one read last.
    pub(super) fn get(
        &mut self,
        backend: &ExactBackend,
        source: &SourceFile,
        format: XdeFormat,
        operation: &'static str,
    ) -> Result<(&StepXdeDocument, u64), WorkerFailure> {
        let read = self.read(backend, source, format, operation)?;
        Ok((&read.document, read.byte_len))
    }

    /// The kept read of `source`, read now unless it is the one read last; the
    /// one read before is released first.
    fn read(
        &mut self,
        backend: &ExactBackend,
        source: &SourceFile,
        format: XdeFormat,
        operation: &'static str,
    ) -> Result<&mut ReadSource, WorkerFailure> {
        let kept = self
            .0
            .take()
            .filter(|read| read.format == format && read.sha256 == source.sha256);
        let read = if let Some(read) = kept {
            read
        } else {
            let copy = verified_copy(source, format.label(), operation)?;
            let byte_len = copy
                .as_file()
                .metadata()
                .map_err(|error| backend_failure(operation, &error.to_string()))?
                .len();
            let path = temp_path(&copy);
            let document = match format {
                XdeFormat::Step => backend.open_step_xde(&path),
                XdeFormat::Iges => backend.open_iges_xde(&path),
            }
            .map_err(|error| backend_failure(operation, &error.to_string()))?
            // The copy is deleted when this returns; the document outlives it.
            .named(format!("sha256:{}", source.sha256));
            ReadSource {
                format,
                sha256: source.sha256.clone(),
                byte_len,
                document,
                parts: OutputCache::new(MAX_KEPT_PARTS, MAX_KEPT_PART_BYTES),
            }
        };
        Ok(self.0.insert(read))
    }

    /// Manifest part `part_index` of `source`, built once for the requests that
    /// follow about it within the parts' budget. A part that fails is not kept;
    /// its geometry error is the inner one.
    pub(super) fn part(
        &mut self,
        backend: &ExactBackend,
        source: &SourceFile,
        format: XdeFormat,
        part_index: u32,
        operation: &'static str,
    ) -> Result<BuiltPart, WorkerFailure> {
        let read = self.read(backend, source, format, operation)?;
        let key = part_index.to_string();
        if let Some(output) = read.parts.get(&key) {
            return Ok(Ok(output));
        }
        #[cfg(test)]
        PARTS_BUILT.with(|built| built.set(built.get() + 1));
        Ok(read.document.part(part_index).map(|output| {
            // Its native shape is the document's own, kept with it anyway,
            // unless a repair made it a new one.
            let bytes = output.part_retained_bytes();
            let output = Rc::new(output);
            read.parts.insert(key, Rc::clone(&output), bytes);
            output
        }))
    }

    /// [`Self::part`] with its geometry error answered as the worker's failure.
    pub(super) fn built_part(
        &mut self,
        backend: &ExactBackend,
        source: &SourceFile,
        format: XdeFormat,
        part_index: u32,
        operation: &'static str,
    ) -> Result<Rc<ExactOpOutput>, WorkerFailure> {
        self.part(backend, source, format, part_index, operation)?
            .map_err(|error| geometry_failure(&error))
    }
}
