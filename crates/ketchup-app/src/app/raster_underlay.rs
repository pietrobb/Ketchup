//! An image — an orthophoto, a scanned map — read as a raster underlay (Měchenice
//! MECH-10(a)): its file kept as a blob of the document, laid out by the world file beside
//! it in the coordinates of its grid, and moved near the origin by the offset of a drawing
//! of the document in the same grid, so it lies on that drawing.

use super::underlay::ReadUnderlay;
use crate::import_source::BoxedCause;
use crate::renderer::underlay::UnderlayGeometry;
use crate::renderer::underlay::raster::RasterImage;
use crate::*;
use ketchup_application::program_isolation::UnderlayRead;
use ketchup_model::import::{ImportUnitAuthority, ImportUnitDecision};
use ketchup_model::underlay::UnderlayLines;
use ketchup_model::underlay::raster::{
    MAX_RASTER_FILE_BYTES, RasterFormat, UnderlayRaster, WorldFile, lay_out_raster,
};
use ketchup_model::underlay::snap::UnderlaySnapIndex;
use std::io::Read as _;

/// What was read of an image besides what every underlay has: where its pixels lie, its
/// file and its pixels.
pub(crate) struct ReadRaster {
    pub(crate) raster: UnderlayRaster,
    pub(crate) bytes: Vec<u8>,
    pub(crate) image: Arc<RasterImage>,
    /// The world file it was laid out by, or none: a pixel a unit from the origin.
    pub(crate) world_file: Option<PathBuf>,
    /// Whether the unit of the world file's numbers was given; else they are metres.
    unit_given: bool,
}

/// The format of an image `path` names by its extension.
pub(crate) fn raster_format(path: &Path) -> Option<RasterFormat> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .and_then(RasterFormat::from_extension)
}

/// The world file beside `path`, an image of `format`, if there is one: its extension in
/// any case, as `ORTO.JGW` beside `ORTO.JPG` on a file system that tells case apart
/// (R1202ac §4).
fn world_file_of(path: &Path, format: RasterFormat) -> Option<PathBuf> {
    let stem = path.file_stem()?;
    let siblings = std::cell::OnceCell::new();
    let siblings = || {
        siblings.get_or_init(|| {
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty());
            std::fs::read_dir(directory.unwrap_or(Path::new(".")))
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|sibling| sibling.file_stem() == Some(stem))
                .collect::<Vec<_>>()
        })
    };
    format.world_file_extensions().iter().find_map(|extension| {
        let exact = path.with_extension(extension);
        if exact.is_file() {
            return Some(exact);
        }
        siblings()
            .iter()
            .find(|sibling| {
                sibling
                    .extension()
                    .and_then(|found| found.to_str())
                    .is_some_and(|found| found.eq_ignore_ascii_case(extension))
                    && sibling.is_file()
            })
            .cloned()
    })
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, BoxedCause> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if !u64::try_from(bytes.len()).is_ok_and(|length| length <= limit) {
        return Err(format!(
            "{} is larger than the {} MiB an image underlay takes",
            path.display(),
            limit / 1024 / 1024
        )
        .into());
    }
    Ok(bytes)
}

/// Reads the image at `path`, of `format`, as an underlay, the numbers of its world file in
/// `unit` (metres when none is given, as the grids of national surveys are), moved by
/// `geo_origin_mm` when that keeps it within reach.
pub(crate) fn read_raster_file(
    path: &Path,
    format: RasterFormat,
    unit: Option<ImportLengthUnit>,
    geo_origin_mm: Option<[f64; 2]>,
) -> Result<ReadUnderlay, ImportError> {
    let failed = |cause: BoxedCause| ImportError::failed(ImportKind::Image(format), cause);
    let bytes = read_bounded(path, MAX_RASTER_FILE_BYTES).map_err(failed)?;
    let world_file = world_file_of(path, format);
    let decision = ImportUnitDecision::new(
        unit.unwrap_or(ImportLengthUnit::Metre),
        ImportUnitAuthority::UserDeclared,
    );
    let world = world_file
        .as_deref()
        .map(|world_path| {
            let text = read_bounded(world_path, 4096)?;
            let text = String::from_utf8(text)?;
            Ok::<_, BoxedCause>(WorldFile::parse(&text, decision.millimetres_per_unit())?)
        })
        .transpose()
        .map_err(failed)?;
    let image_format = match format {
        RasterFormat::Png => image::ImageFormat::Png,
        RasterFormat::Jpeg => image::ImageFormat::Jpeg,
    };
    let (width_px, height_px) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image_format)
            .into_dimensions()
            .map_err(|error| failed(error.into()))?;
    let (raster, offset_mm) = lay_out_raster(
        (sha256_bytes(&bytes), format),
        [width_px, height_px],
        world,
        geo_origin_mm,
    )
    .map_err(|error| failed(error.into()))?;
    let image = Arc::new(
        RasterImage::decode_for_viewport(&bytes, &raster).map_err(|error| failed(error.into()))?,
    );
    let lines = UnderlayLines::default();
    let lines_bytes = lines.encode();
    Ok(ReadUnderlay {
        read: UnderlayRead {
            layers: Vec::new(),
            hidden_layers: Vec::new(),
            units: decision,
            segments: 0,
            texts: 0,
            offset_mm,
            diagnostics: Vec::new(),
            dwg: None,
        },
        code_page: None,
        snaps: Arc::new(UnderlaySnapIndex::new(&lines)),
        geometry: Arc::new(UnderlayGeometry::new(sha256_bytes(&lines_bytes), &lines)),
        bytes: lines_bytes,
        lines,
        raster: Some(ReadRaster {
            raster,
            bytes,
            image,
            world_file,
            unit_given: unit.is_some(),
        }),
        revision: None,
    })
}

impl KetchupApp {
    /// What the window says of an image imported from `path` as an underlay.
    pub(crate) fn raster_digest(&self, path: &Path, read: &ReadRaster) -> String {
        let placed = match &read.world_file {
            Some(world) => self.catalog.format(
                "digest-raster-world-file",
                &BTreeMap::from([("world", world.display().to_string())]),
            ),
            None => self.catalog.text("digest-raster-no-world-file"),
        };
        let [across, down] = read.raster.pixel_mm();
        let pixel = if (across - down).abs() <= f64::EPSILON * across.abs() {
            format!("{across}")
        } else {
            format!("{across} × {down}")
        };
        self.catalog.format(
            "digest-imported-raster-underlay",
            &BTreeMap::from([
                ("path", path.display().to_string()),
                ("width", read.raster.width_px.to_string()),
                ("height", read.raster.height_px.to_string()),
                ("pixel", pixel),
                ("placed", placed),
            ]),
        )
    }

    /// The drawing or image the user picks to import as an underlay.
    pub(crate) fn choose_underlay_import_path(&mut self) -> Option<PathBuf> {
        let filter_label = self.catalog.text("file-filter-underlay");
        self.dialogs
            .pick_import_path(crate::dialogs::ImportDialogRequest {
                format: ImportFormat::Dxf,
                filter_label: &filter_label,
                extensions: &["dxf", "dwg", "png", "jpg", "jpeg"],
            })
    }
}

impl ReadRaster {
    /// What was read of the image, for a bridge client.
    pub(crate) fn summary(&self) -> serde_json::Value {
        let raster = &self.raster;
        serde_json::json!({
            "format": raster.format.name(),
            "width_px": raster.width_px,
            "height_px": raster.height_px,
            "pixel_mm": raster.pixel_mm(),
            "world_file": self.world_file.is_some(),
            "world_file_path": self.world_file.as_ref().map(|path| path.display().to_string()),
            // A world file states no unit: metres unless the request named one.
            "unit_given": self.unit_given,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid_out(format: RasterFormat, pixels: [u32; 2]) -> UnderlayRaster {
        lay_out_raster(([1; 32], format), pixels, None, None)
            .unwrap()
            .0
    }

    fn noise_jpeg(side: u32) -> Vec<u8> {
        let pixels: Vec<u8> = (0..side * side * 3)
            .map(|index| u8::try_from(index.wrapping_mul(2_654_435_761) >> 24).unwrap())
            .collect();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&pixels, side, side, image::ExtendedColorType::Rgb8)
            .unwrap();
        jpeg
    }

    /// R1202ac §4: the first part of a JPEG decoded "Ok" as a grey image.
    #[test]
    fn a_jpeg_cut_short_is_refused() {
        let jpeg = noise_jpeg(64);
        let whole = laid_out(RasterFormat::Jpeg, [64, 64]);
        assert!(RasterImage::decode(&jpeg, &whole).is_ok());
        let error = RasterImage::decode(&jpeg[..jpeg.len() / 2], &whole)
            .expect_err("half a JPEG is no image");
        assert!(matches!(error, image::ImageError::Decoding(_)), "{error}");
    }

    /// R1202ac §4: a 694-byte JPEG whose header says 8 192 × 8 192 pixels decoded "Ok".
    #[test]
    fn a_jpeg_of_far_fewer_bytes_than_its_header_claims_pixels_is_refused() {
        let mut jpeg = noise_jpeg(8);
        let frame = jpeg
            .windows(2)
            .position(|pair| pair == [0xFF, 0xC0])
            .expect("a baseline frame header");
        // Its length (2 bytes) and precision (1), then height and width.
        jpeg[frame + 5..frame + 9].copy_from_slice(&[0x20, 0x00, 0x20, 0x00]);
        let error = RasterImage::decode(&jpeg, &laid_out(RasterFormat::Jpeg, [8_192, 8_192]))
            .expect_err("a few hundred bytes hold no 8 192² image");
        assert!(matches!(error, image::ImageError::Decoding(_)), "{error}");
    }

    /// R1202ac §4: a PNG of 16 bits a channel and 8 192² pixels took 790 MB to decode.
    #[test]
    fn a_png_that_decodes_to_more_than_an_underlay_keeps_is_refused_before_it_allocates() {
        let mut png = Vec::new();
        let mut encoder = ::png::Encoder::new(&mut png, 8_192, 8_192);
        encoder.set_color(::png::ColorType::Rgba);
        encoder.set_depth(::png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().unwrap();
        // An empty zlib stream: the size is refused before any pixel is read.
        writer
            .write_chunk(
                ::png::chunk::IDAT,
                &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
            )
            .unwrap();
        drop(writer);
        let error = RasterImage::decode(&png, &laid_out(RasterFormat::Png, [8_192, 8_192]))
            .expect_err("512 MiB of 16-bit pixels");
        assert!(matches!(error, image::ImageError::Limits(_)), "{error}");
    }

    #[test]
    fn a_world_file_is_found_whatever_the_case_of_its_extension() {
        let directory = tempfile::tempdir().unwrap();
        let image = directory.path().join("ORTO.JPG");
        std::fs::write(&image, b"").unwrap();
        std::fs::write(directory.path().join("ORTO.JGW"), b"").unwrap();
        let found = world_file_of(&image, RasterFormat::Jpeg).expect("ORTO.JGW beside ORTO.JPG");
        assert!(
            found
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("jgw")),
            "{}",
            found.display()
        );
        std::fs::write(directory.path().join("ORTO.wld"), b"").unwrap();
        std::fs::remove_file(directory.path().join("ORTO.JGW")).unwrap();
        assert_eq!(
            world_file_of(&image, RasterFormat::Jpeg),
            Some(directory.path().join("ORTO.wld"))
        );
    }
}
