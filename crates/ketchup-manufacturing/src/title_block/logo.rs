//! The office logo of a title block template (permit roadmap WP-1.8): a PNG or
//! JPEG the template carries as a data URI, so the template stays one file an
//! office keeps and passes on. A transparent PNG is laid on white paper.

use base64::Engine;
use ketchup_model::sheet_pdf::SheetImage;

/// The largest logo file read, decoded from its base64.
pub const MAX_LOGO_BYTES: usize = 4 << 20;
/// The longest side of a logo in pixels: 4 096 px is 35 cm at 300 dpi.
pub const MAX_LOGO_SIDE: u32 = 4_096;

/// The pixels of the logo `data_uri`, `data:image/png;base64,…` or
/// `data:image/jpeg;base64,…`.
///
/// # Errors
/// Why it cannot be read, as a phrase about "it".
pub(super) fn decode_logo(data_uri: &str) -> Result<SheetImage, String> {
    let (media_type, data) = data_uri
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(";base64,"))
        .ok_or_else(|| {
            "it is not a data URI, data:image/png;base64,… or data:image/jpeg;base64,…".to_owned()
        })?;
    if data.len() > MAX_LOGO_BYTES.div_ceil(3) * 4 {
        return Err(format!("it is more than {} MB", MAX_LOGO_BYTES >> 20));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|error| format!("its base64 cannot be read: {error}"))?;
    match media_type {
        "image/png" => png_on_paper(&bytes),
        "image/jpeg" => jpeg(&bytes),
        other => Err(format!("{other} is not image/png or image/jpeg")),
    }
}

fn checked_sides(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("it has no pixels".to_owned());
    }
    if width > MAX_LOGO_SIDE || height > MAX_LOGO_SIDE {
        return Err(format!(
            "it is {width} × {height} px, more than {MAX_LOGO_SIDE} px a side"
        ));
    }
    Ok(())
}

fn png_on_paper(bytes: &[u8]) -> Result<SheetImage, String> {
    let unreadable = |error: png::DecodingError| format!("the PNG cannot be read: {error}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(unreadable)?;
    let (width, height) = reader.info().size();
    checked_sides(width, height)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| "it is too large to read".to_owned())?;
    let mut buffer = vec![0; size];
    let frame = reader.next_frame(&mut buffer).map_err(unreadable)?;
    let channels = reader.output_color_type().0.samples();
    let on_paper = |channel: u8, alpha: u8| {
        let [channel, alpha] = [channel, alpha].map(u16::from);
        u8::try_from((channel * alpha + 255 * (255 - alpha) + 127) / 255).unwrap_or(u8::MAX)
    };
    // At most MAX_LOGO_SIDE, checked above.
    let columns = usize::try_from(width).unwrap_or(usize::MAX);
    let rgb = buffer
        .chunks_exact(frame.line_size)
        .flat_map(|row| row.chunks_exact(channels).take(columns))
        .flat_map(|pixel| match *pixel {
            [grey] => [grey; 3],
            [grey, alpha] => [on_paper(grey, alpha); 3],
            [red, green, blue] => [red, green, blue],
            [red, green, blue, alpha] => [red, green, blue].map(|channel| on_paper(channel, alpha)),
            _ => [u8::MAX; 3],
        })
        .collect();
    Ok(SheetImage {
        width_px: width,
        height_px: height,
        rgb,
        jpeg: None,
    })
}

/// A PNG of `width` × `height` RGBA pixels, all `pixel`, as a data URI.
#[cfg(test)]
pub(super) fn png_logo(width: u32, height: u32, pixel: [u8; 4]) -> String {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let data = pixel.repeat(usize::try_from(width * height).unwrap());
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn jpeg(bytes: &[u8]) -> Result<SheetImage, String> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let unreadable =
        |error: zune_jpeg::errors::DecodeErrors| format!("the JPEG cannot be read: {error}");
    let side = usize::try_from(MAX_LOGO_SIDE).unwrap_or(usize::MAX);
    let options = DecoderOptions::default()
        .set_use_unsafe(false)
        .set_max_width(side)
        .set_max_height(side)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(unreadable)?;
    let (width, height) = decoder
        .dimensions()
        .ok_or_else(|| "it has no pixels".to_owned())?;
    let [width, height] = [width, height].map(|side| u32::try_from(side).unwrap_or(u32::MAX));
    checked_sides(width, height)?;
    let rgb = decoder.decode().map_err(unreadable)?;
    if rgb.len() != usize::try_from(u64::from(width) * u64::from(height) * 3).unwrap_or(0) {
        return Err("it holds fewer pixels than its size says".to_owned());
    }
    Ok(SheetImage {
        width_px: width,
        height_px: height,
        rgb,
        jpeg: None,
    })
}
