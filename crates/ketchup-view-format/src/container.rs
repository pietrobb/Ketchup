//! The binary `.ketchup-view` envelope: header, size limits and checksum.

use crate::{
    Comments, IdentifiedPackage, MAX_COMMENTS_BYTES, Manifest, PackageExport, glb, reject,
};
use ketchup_rejection::Rejection;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

/// File signature; the first 11 bytes of every package.
const MAGIC: &[u8; 11] = b"KETCHUPVIEW";
/// The only package version this build reads and writes.
const VERSION: u16 = 1;
/// Where the version after the magic ends.
const VERSION_END: usize = 11 + 2;
/// Magic, version, two payload lengths and the SHA-256 of both payloads.
const HEADER_BYTES: usize = 11 + 2 + 4 + 4 + 32;
/// Signature of the optional comments section after the payload.
const COMMENTS_MAGIC: &[u8; 11] = b"KETCHUPNOTE";
/// Comments magic, JSON length and the SHA-256 of the JSON.
const COMMENTS_HEADER_BYTES: usize = 11 + 4 + 32;
/// Largest accepted manifest JSON.
pub const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
/// Largest accepted embedded GLB.
pub const MAX_GLB_BYTES: usize = 256 * 1024 * 1024;
/// Largest package file a reader can accept: the header, both payloads at
/// their limits and a full comments section. A download or copy past it can
/// stop without reading on.
pub const MAX_PACKAGE_FILE_BYTES: usize =
    HEADER_BYTES + MAX_MANIFEST_BYTES + MAX_GLB_BYTES + COMMENTS_HEADER_BYTES + MAX_COMMENTS_BYTES;
/// Most entries in one list of a package: GLB nodes, meshes, primitives, accessors and
/// buffer views; manifest definitions, occurrences and dimensions.
pub(crate) const MAX_ENTRIES: usize = 100_000;
/// Most scenes in one package.
pub(crate) const MAX_SCENES: usize = 1_000;
/// Most source attributes on one occurrence.
pub(crate) const MAX_ATTRIBUTES: usize = 1_024;
/// Most steps in one occurrence path.
pub(crate) const MAX_PATH_STEPS: usize = 128;
/// Longest definition or instance-path key a GLB node carries.
pub(crate) const MAX_KEY_BYTES: usize = 4096;

/// One `.ketchup-view` package: the manifest and its embedded display GLB.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub manifest: Manifest,
    pub glb: Vec<u8>,
}

impl Package {
    /// Whether `bytes` start like a package, to tell a package from a comments
    /// file when the file arrives without a name; it says nothing about validity.
    pub fn has_signature(bytes: &[u8]) -> bool {
        bytes.starts_with(MAGIC)
    }

    /// Revalidates public package fields before exposing borrowed renderer data.
    pub fn geometry(&self) -> Result<crate::Geometry<'_>, Rejection> {
        let (geometry, info) = glb::geometry::decode(&self.glb)?;
        self.manifest.validate(&info)?;
        Ok(geometry)
    }

    /// Read and fully validate a package; size limits are checked before allocating.
    /// Comments saved into a copy of the package are validated and dropped.
    pub fn read(reader: impl Read) -> Result<Self, Rejection> {
        Ok(Self::read_with_comments(reader)?.0)
    }

    /// Read a package and the customer's comments saved into this copy, if any.
    /// The comments section follows the payload and is not part of the export
    /// identity, so the comments stay bound to the package they were written on.
    pub fn read_with_comments(reader: impl Read) -> Result<(Self, Option<Comments>), Rejection> {
        Self::read_identified(reader).map(|(package, comments)| (package.into_package(), comments))
    }

    pub(crate) fn read_identified(
        mut reader: impl Read,
    ) -> Result<(IdentifiedPackage, Option<Comments>), Rejection> {
        let package = Self::read_payload(&mut reader)?;
        let mut rest = Vec::new();
        reader
            .take(u64::try_from(COMMENTS_HEADER_BYTES + MAX_COMMENTS_BYTES + 1).expect("bounded"))
            .read_to_end(&mut rest)
            .map_err(|error| {
                reject("payload", "The package end could not be read.").caused_by(error)
            })?;
        if rest.is_empty() {
            return Ok((package, None));
        }
        let trailing = || reject("trailing", "Trailing data is not part of a Viewer package.");
        if rest.len() < COMMENTS_HEADER_BYTES || &rest[..11] != COMMENTS_MAGIC {
            return Err(trailing());
        }
        let len = length(&rest[11..15], MAX_COMMENTS_BYTES, "comments")?;
        let json = &rest[COMMENTS_HEADER_BYTES..];
        if json.len() != len {
            return Err(trailing());
        }
        if Sha256::digest(json)[..] != rest[15..COMMENTS_HEADER_BYTES] {
            return Err(reject(
                "checksum",
                "The comments in the package are damaged.",
            ));
        }
        let comments = Comments::read(json, &package)?;
        Ok((package, Some(comments)))
    }

    /// Write this package followed by `comments` on it, as a commented copy.
    pub fn write_with_comments(
        &self,
        writer: impl Write,
        comments: &Comments,
    ) -> Result<(), Rejection> {
        self.write_commented(writer, comments, self)
    }

    /// The package streamed, then the comments section; the comments are
    /// encoded and validated first, so nothing is written when they fail.
    pub(crate) fn write_commented(
        &self,
        mut writer: impl Write,
        comments: &Comments,
        export: &(impl PackageExport + ?Sized),
    ) -> Result<(), Rejection> {
        let mut json = Vec::new();
        comments.write(&mut json, export)?;
        self.write_with_digest(&mut writer, Some(export.payload_digest()?))?;
        let mut section = Vec::with_capacity(COMMENTS_HEADER_BYTES + json.len());
        section.extend_from_slice(COMMENTS_MAGIC);
        section.extend_from_slice(
            &u32::try_from(json.len())
                .expect("4 MiB fits u32")
                .to_le_bytes(),
        );
        section.extend_from_slice(&Sha256::digest(&json));
        section.extend_from_slice(&json);
        writer.write_all(&section).map_err(|error| {
            reject("output", "The Viewer package could not be written.").caused_by(error)
        })
    }

    /// The payload with its identity: the verified checksum when the manifest
    /// is stored as [`Self::write`] encodes it, else hashed again.
    fn read_payload(mut reader: impl Read) -> Result<IdentifiedPackage, Rejection> {
        let mut header = Vec::with_capacity(HEADER_BYTES);
        reader
            .by_ref()
            .take(u64::try_from(HEADER_BYTES).unwrap_or(u64::MAX))
            .read_to_end(&mut header)
            .map_err(|error| {
                reject("header", "The package header could not be read.").caused_by(error)
            })?;
        // A file shorter than the header is a cut package only when it starts
        // like one; any other short file is of another format.
        let signed = header.len().min(MAGIC.len());
        let version = header
            .get(MAGIC.len()..VERSION_END)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]));
        if header[..signed] != MAGIC[..signed] || version.is_some_and(|version| version != VERSION)
        {
            return Err(reject(
                "version",
                "Unknown Viewer package magic or version.",
            ));
        }
        if header.len() < HEADER_BYTES {
            return Err(reject("header", "The package header is incomplete."));
        }
        let manifest_len = length(&header[13..17], MAX_MANIFEST_BYTES, "manifest")?;
        let glb_len = length(&header[17..21], MAX_GLB_BYTES, "glb")?;
        // Read incrementally; a forged size does not eagerly allocate hundreds of MiB.
        let mut payload = Vec::new();
        let total = manifest_len + glb_len;
        reader
            .by_ref()
            .take(u64::try_from(total).expect("bounded size fits u64"))
            .read_to_end(&mut payload)
            .map_err(|error| {
                reject("payload", "The package payload could not be read.").caused_by(error)
            })?;
        if payload.len() != total {
            return Err(reject("payload", "The package payload is truncated."));
        }
        if Sha256::digest(&payload)[..] != header[21..] {
            return Err(reject("checksum", "The package contents are damaged."));
        }
        let manifest: Manifest =
            serde_json::from_slice(&payload[..manifest_len]).map_err(|error| {
                reject("manifest", "The package manifest is malformed.").caused_by(error)
            })?;
        let info = glb::validate(&payload[manifest_len..])?;
        manifest.validate(&info)?;
        let canonical =
            serde_json::to_vec(&manifest).is_ok_and(|encoded| encoded == payload[..manifest_len]);
        let package = Self {
            manifest,
            glb: payload.split_off(manifest_len),
        };
        if canonical {
            let digest = header[21..].try_into().expect("32-byte checksum");
            Ok(IdentifiedPackage::known(package, digest))
        } else {
            IdentifiedPackage::new(package)
        }
    }

    /// Validate, then write the package; nothing is written when validation fails.
    pub fn write(&self, writer: impl Write) -> Result<(), Rejection> {
        self.write_with_digest(writer, None)
    }

    /// [`Self::write`] with `digest`, when known, as the checksum: it is the
    /// identity, which hashes the same bytes.
    pub(crate) fn write_with_digest(
        &self,
        mut writer: impl Write,
        digest: Option<[u8; 32]>,
    ) -> Result<(), Rejection> {
        if self.glb.len() > MAX_GLB_BYTES {
            return Err(reject("glb", "Geometry exceeds the package size limit."));
        }
        let info = glb::validate(&self.glb)?;
        self.manifest.validate(&info)?;
        // A bounded writer also stops oversized author-side metadata serialization.
        let mut json = LimitedJson(Vec::new());
        serde_json::to_writer(&mut json, &self.manifest).map_err(|error| {
            reject(
                "manifest",
                "The manifest could not be encoded within its size limit.",
            )
            .caused_by(error)
        })?;
        let json = json.0;
        let checksum = digest.unwrap_or_else(|| {
            let mut checksum = Sha256::new();
            checksum.update(&json);
            checksum.update(&self.glb);
            checksum.finalize().into()
        });
        let mut header = Vec::with_capacity(HEADER_BYTES);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&VERSION.to_le_bytes());
        header.extend_from_slice(
            &u32::try_from(json.len())
                .expect("8 MiB fits u32")
                .to_le_bytes(),
        );
        header.extend_from_slice(
            &u32::try_from(self.glb.len())
                .expect("256 MiB fits u32")
                .to_le_bytes(),
        );
        header.extend_from_slice(&checksum);
        writer
            .write_all(&header)
            .and_then(|()| writer.write_all(&json))
            .and_then(|()| writer.write_all(&self.glb))
            .map_err(|error| {
                reject("output", "The Viewer package could not be written.").caused_by(error)
            })
    }
}

/// A little-endian u32 payload length, refused above `limit`.
fn length(bytes: &[u8], limit: usize, target: &str) -> Result<usize, Rejection> {
    let value = u32::from_le_bytes(bytes.try_into().expect("header length field"));
    usize::try_from(value)
        .ok()
        .filter(|&len| len > 0 && len <= limit)
        .ok_or_else(|| {
            reject(
                target,
                "The declared length is empty or exceeds the package limit.",
            )
        })
}

/// A JSON sink that refuses output beyond the manifest limit.
struct LimitedJson(Vec<u8>);

impl Write for LimitedJson {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_MANIFEST_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("manifest exceeds 8 MiB"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
