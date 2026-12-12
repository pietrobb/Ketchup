//! Raster underlays on the GPU (Měchenice MECH-10(a)): each image one texture, uploaded
//! once and kept while an underlay shows it, drawn as the quad of its four corners under
//! the fills and lines of every underlay. Its corners are split points relative to the
//! eye, as the lines' are, so an orthophoto in national grid coordinates lies where its
//! drawing does to a fraction of a pixel.

use super::SplitPoint;
use ketchup_model::sheet_pdf::SheetImage;
use ketchup_model::underlay::raster::{
    MAX_RASTER_DECODED_BYTES, RasterFormat, UnderlayRaster, jpeg_is_whole,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

/// Bytes of one corner of a quad on the GPU: its point, split, and where in the image.
const CORNER_STRIDE: u64 = 24;

/// The JPEG quality an image goes on a sheet with: an orthophoto deflated was
/// 13 MB of a 14 MB drawing set (Vratimov VRAT-10).
const SHEET_JPEG_QUALITY: u8 = 85;

/// The longest side of a texture egui-wgpu asks every device for.
pub(crate) const TEXTURE_SIDE: u32 = 8_192;

/// The pixels of a raster underlay's file, decoded once.
pub struct RasterImage {
    /// SHA-256 of the file: the same image uploads once.
    pub(crate) key: [u8; 32],
    pixels: image::RgbaImage,
}

impl std::fmt::Debug for RasterImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RasterImage")
            .field("width_px", &self.pixels.width())
            .field("height_px", &self.pixels.height())
            .finish_non_exhaustive()
    }
}

impl RasterImage {
    /// [`Self::decode`] for the viewport: scaled down to [`TEXTURE_SIDE`] where a side is
    /// longer, here, on the thread that decodes it, so the frame that shows it only uploads
    /// it (review 2026-12-02 R1202ac-UL-1300: scaling a 16 384 × 4 096 orthophoto in the
    /// frame froze the window 2.4 s).
    ///
    /// # Errors
    ///
    /// As [`Self::decode`].
    pub fn decode_for_viewport(
        bytes: &[u8],
        raster: &UnderlayRaster,
    ) -> Result<Self, image::ImageError> {
        let image = Self::decode(bytes, raster)?;
        Ok(Self {
            pixels: fitted(image.pixels, TEXTURE_SIDE),
            ..image
        })
    }

    /// Decodes the image file `bytes` of `raster`, which must have its pixels.
    ///
    /// # Errors
    ///
    /// When the bytes are no image of that format, a JPEG cut short or holding too few
    /// bytes for its pixels, an image that decodes to more than
    /// [`MAX_RASTER_DECODED_BYTES`], or one of other pixels than `raster` says.
    pub fn decode(bytes: &[u8], raster: &UnderlayRaster) -> Result<Self, image::ImageError> {
        let format = match raster.format {
            RasterFormat::Png => image::ImageFormat::Png,
            RasterFormat::Jpeg => image::ImageFormat::Jpeg,
        };
        let pixels = u64::from(raster.width_px) * u64::from(raster.height_px);
        if raster.format == RasterFormat::Jpeg && !jpeg_is_whole(bytes, pixels) {
            return Err(image::ImageError::Decoding(
                image::error::DecodingError::new(
                    format.into(),
                    "the JPEG is cut short or holds too few bytes for its pixels",
                ),
            ));
        }
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(raster.width_px);
        limits.max_image_height = Some(raster.height_px);
        limits.max_alloc = Some(MAX_RASTER_DECODED_BYTES);
        reader.limits(limits);
        let pixels = reader.decode()?.into_rgba8();
        if pixels.dimensions() != (raster.width_px, raster.height_px) {
            return Err(image::ImageError::Limits(
                image::error::LimitError::from_kind(image::error::LimitErrorKind::DimensionError),
            ));
        }
        Ok(Self {
            key: raster.image_sha256,
            pixels,
        })
    }

    #[must_use]
    pub fn dimensions(&self) -> [u32; 2] {
        [self.pixels.width(), self.pixels.height()]
    }

    /// Its pixels as a sheet prints them: `shrink` times fewer across and down, and on
    /// white paper where they are transparent.
    #[must_use]
    pub fn sheet_image(&self, shrink: u32) -> SheetImage {
        let [width, height] = self
            .dimensions()
            .map(|length| length.div_ceil(shrink.max(1)));
        let shrunk;
        let pixels = if [width, height] == self.dimensions() {
            &self.pixels
        } else {
            shrunk = image::imageops::resize(
                &self.pixels,
                width,
                height,
                image::imageops::FilterType::Triangle,
            );
            &shrunk
        };
        let on_paper = |channel: u8, alpha: u8| {
            let [channel, alpha] = [channel, alpha].map(u16::from);
            u8::try_from((channel * alpha + 255 * (255 - alpha) + 127) / 255).unwrap_or(u8::MAX)
        };
        let rgb: Vec<u8> = pixels
            .pixels()
            .flat_map(|pixel| {
                let [red, green, blue, alpha] = pixel.0;
                [red, green, blue].map(|channel| on_paper(channel, alpha))
            })
            .collect();
        sheet_image_of(rgb, width, height)
    }

    /// The colour of the pixel `[column, row]`, sRGB and alpha.
    #[must_use]
    pub fn pixel(&self, [column, row]: [u32; 2]) -> Option<[u8; 4]> {
        self.pixels
            .get_pixel_checked(column, row)
            .map(|pixel| pixel.0)
    }
}

/// `pixels` scaled down until no side is longer than `largest`, whole pixels each.
fn fitted(pixels: image::RgbaImage, largest: u32) -> image::RgbaImage {
    let largest = largest.max(1);
    let [width, height] = [pixels.width(), pixels.height()];
    let longest = width.max(height);
    if longest <= largest {
        return pixels;
    }
    // `length <= longest`, so the side never exceeds `largest`.
    let side = |length: u32| {
        let fitted = u64::from(length) * u64::from(largest) / u64::from(longest);
        u32::try_from(fitted).map_or(largest, |fitted| fitted.clamp(1, largest))
    };
    image::imageops::resize(
        &pixels,
        side(width),
        side(height),
        image::imageops::FilterType::Triangle,
    )
}

/// `width` × `height` pixels of `image` from `[column, row]`, the part of it a sheet
/// shows (review 2026-11-27 R1127-IMG-1); `None` when `image` holds fewer pixels
/// than it says or the part reaches past it.
#[must_use]
pub fn cropped_sheet_image(
    image: &SheetImage,
    [column, row]: [u32; 2],
    [width, height]: [u32; 2],
) -> Option<SheetImage> {
    let whole = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(
        image.width_px,
        image.height_px,
        image.rgb.as_slice(),
    )?;
    let fits = |start: u32, length: u32, size: u32| start.checked_add(length) <= Some(size);
    if !fits(column, width, image.width_px) || !fits(row, height, image.height_px) {
        return None;
    }
    let part =
        image::ImageBuffer::from_fn(width, height, |x, y| *whole.get_pixel(column + x, row + y));
    Some(sheet_image_of(part.into_raw(), width, height))
}

/// `rgb` as a sheet prints it, without the JPEG: only a PDF needs that, of only the
/// part a view shows ([`sheet_jpeg`]). Encoding the whole orthophoto before its crop
/// took 4.85 s and peaked at 563 MB for 8 192² pixels, for the preview too (R1202ac §4).
fn sheet_image_of(rgb: Vec<u8>, width: u32, height: u32) -> SheetImage {
    SheetImage {
        width_px: width,
        height_px: height,
        rgb,
        jpeg: None,
    }
}

/// The JPEG of `image`'s pixels a PDF embeds in their place, or none when they do not
/// encode.
#[must_use]
pub fn sheet_jpeg(image: &SheetImage) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    let encoded = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, SHEET_JPEG_QUALITY)
        .encode(
            &image.rgb,
            image.width_px,
            image.height_px,
            image::ExtendedColorType::Rgb8,
        );
    encoded.is_ok().then_some(jpeg)
}

/// The image of a raster underlay this frame: its pixels and its corners in the
/// underlay's own coordinates, upper left, upper right, lower right, lower left.
#[derive(Clone, Debug)]
pub struct RasterDraw {
    pub image: Arc<RasterImage>,
    pub corners_mm: [[f64; 2]; 4],
}

impl RasterDraw {
    /// The corners as a strip of two triangles: upper left, upper right, lower left,
    /// lower right; each its point split relative to nothing yet, and where in the image.
    fn corner_bytes(&self) -> Vec<u8> {
        let [upper_left, upper_right, lower_right, lower_left] = self.corners_mm;
        [
            (upper_left, [0.0_f32, 0.0]),
            (upper_right, [1.0, 0.0]),
            (lower_left, [0.0, 1.0]),
            (lower_right, [1.0, 1.0]),
        ]
        .into_iter()
        .flat_map(|(point, uv)| {
            let split = SplitPoint::new(point);
            split
                .high
                .into_iter()
                .chain(split.low)
                .chain(uv)
                .flat_map(f32::to_ne_bytes)
                .collect::<Vec<_>>()
        })
        .collect()
    }
}

/// An image on the GPU, kept while the app keeps its pixels, drawn or not: Undo of an
/// underlay's removal does not upload it again. Its rows are written a budget a frame.
struct GpuImage {
    image: Weak<RasterImage>,
    /// Its pixels scaled down for a device that allows less than [`TEXTURE_SIDE`].
    scaled: Option<image::RgbaImage>,
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
    rows_written: u32,
}

impl GpuImage {
    fn is_written(&self) -> bool {
        self.rows_written >= self.texture.height()
    }
}

/// The images of the raster underlays on the GPU and the pipeline that draws them.
pub(super) struct GpuRasters {
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Per image, its texture.
    textures: BTreeMap<[u8; 32], GpuImage>,
    /// Per draw of the frame, the corners of its quad.
    corners: Vec<wgpu::Buffer>,
    uploads: u64,
    /// The most bytes of pixels a frame writes, and what asks for the frames that write
    /// the rest; without it an image is written whole at once.
    frame_upload_bytes: u64,
    repaint: Option<eframe::egui::Context>,
}

impl GpuRasters {
    /// The pipeline, drawing into `target_format` with the placement of a draw in
    /// `placement_layout`'s group 1.
    pub(super) fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        placement_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Ketchup raster underlay shader"),
            source: wgpu::ShaderSource::Wgsl(RASTER_SHADER.into()),
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Ketchup raster underlay texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Ketchup raster underlay pipeline layout"),
            bind_group_layouts: &[&texture_layout, placement_layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Ketchup raster underlay pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_raster"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: CORNER_STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_raster"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Ketchup raster underlay sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            pipeline,
            texture_layout,
            sampler,
            textures: BTreeMap::new(),
            corners: Vec::new(),
            uploads: 0,
            frame_upload_bytes: u64::MAX,
            repaint: None,
        }
    }

    /// Write at most `bytes` of pixels a frame, asking `repaint` for the frames that write
    /// the rest (review 2026-12-02 R1202ac-UL-1300: an 8 192² orthophoto, 256 MB, written
    /// at once took a 112 ms frame).
    pub(super) fn set_frame_upload_budget(&mut self, bytes: u64, repaint: eframe::egui::Context) {
        self.frame_upload_bytes = bytes;
        self.repaint = Some(repaint);
    }

    /// Writes the corners of each draw's image, starts uploading images not on the GPU
    /// yet, writes the next rows of those uploading and releases those whose pixels
    /// nothing keeps.
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rasters: &[Option<&RasterDraw>],
    ) {
        self.textures
            .retain(|_, texture| texture.image.strong_count() > 0);
        while self.corners.len() < rasters.len() {
            self.corners
                .push(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Ketchup raster underlay corners"),
                    size: CORNER_STRIDE * 4,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        for (raster, buffer) in rasters.iter().zip(&self.corners) {
            let Some(raster) = raster else {
                continue;
            };
            queue.write_buffer(buffer, 0, &raster.corner_bytes());
            if !self.textures.contains_key(&raster.image.key) {
                let texture = self.texture_of(device, &raster.image);
                self.textures.insert(raster.image.key, texture);
                self.uploads += 1;
            }
        }
        let mut budget = self.frame_upload_bytes;
        for texture in self.textures.values_mut() {
            if budget == 0 {
                break;
            }
            budget = budget.saturating_sub(write_rows(queue, texture, budget));
        }
        if self.uploading() > 0
            && let Some(repaint) = &self.repaint
        {
            repaint.request_repaint();
        }
    }

    /// A texture for `image`, its rows not written yet, no larger than the device allows:
    /// decoding fitted it to [`TEXTURE_SIDE`], which egui-wgpu asks every device for, so
    /// only a device that allows less scales it here.
    fn texture_of(&self, device: &wgpu::Device, image: &Arc<RasterImage>) -> GpuImage {
        let largest = device.limits().max_texture_dimension_2d;
        let scaled = image
            .dimensions()
            .into_iter()
            .any(|side| side > largest)
            .then(|| fitted(image.pixels.clone(), largest));
        let (width, height) = scaled
            .as_ref()
            .map_or(image.pixels.dimensions(), image::RgbaImage::dimensions);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ketchup raster underlay image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            // COPY_SRC: its test reads back what the rows wrote.
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Ketchup raster underlay texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        GpuImage {
            image: Arc::downgrade(image),
            scaled,
            texture,
            group,
            rows_written: 0,
        }
    }

    /// Draws the image of each draw `rasters` shows, with its placement, once all its rows
    /// are on the GPU.
    pub(super) fn draw<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        rasters: impl Iterator<Item = (usize, &'a RasterDraw, &'a wgpu::BindGroup)>,
    ) {
        pass.set_pipeline(&self.pipeline);
        for (index, raster, placement) in rasters {
            let (Some(texture), Some(corners)) = (
                self.textures
                    .get(&raster.image.key)
                    .filter(|texture| texture.is_written()),
                self.corners.get(index),
            ) else {
                continue;
            };
            pass.set_bind_group(0, &texture.group, &[]);
            pass.set_bind_group(1, placement, &[]);
            pass.set_vertex_buffer(0, corners.slice(..));
            pass.draw(0..4, 0..1);
        }
    }

    /// How many images still have rows to write.
    pub(super) fn uploading(&self) -> usize {
        self.textures
            .values()
            .filter(|texture| !texture.is_written())
            .count()
    }

    pub(super) fn uploads(&self) -> u64 {
        self.uploads
    }
}

/// Writes the next rows of `texture`, at most `budget` bytes of them but a row at least;
/// the bytes it wrote.
fn write_rows(queue: &wgpu::Queue, texture: &mut GpuImage, budget: u64) -> u64 {
    let Some(image) = texture.image.upgrade() else {
        return 0;
    };
    let pixels = texture.scaled.as_ref().unwrap_or(&image.pixels);
    let (width, height) = pixels.dimensions();
    let left = height.saturating_sub(texture.rows_written);
    let row_bytes = u64::from(width) * 4;
    if left == 0 || row_bytes == 0 {
        return 0;
    }
    let rows = u32::try_from(budget / row_bytes)
        .unwrap_or(u32::MAX)
        .clamp(1, left);
    let byte = |row: u32| usize::try_from(u64::from(row) * row_bytes).ok();
    let (Some(first), Some(end)) = (
        byte(texture.rows_written),
        byte(texture.rows_written + rows),
    ) else {
        return 0;
    };
    let Some(bytes) = pixels.as_raw().get(first..end) else {
        return 0;
    };
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture.texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: texture.rows_written,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width,
            height: rows,
            depth_or_array_layers: 1,
        },
    );
    texture.rows_written += rows;
    u64::from(rows) * row_bytes
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;

const RASTER_SHADER: &str = r"
@group(0) @binding(0)
var image: texture_2d<f32>;

@group(0) @binding(1)
var image_sampler: sampler;

// From the point of the underlay's lines the camera looks at to clip space, and that
// point split in a high and a low part, as for its lines.
struct Lines {
    eye_to_clip: mat4x4<f32>,
    eye_high: vec2<f32>,
    eye_low: vec2<f32>,
};

@group(1) @binding(0)
var<uniform> lines: Lines;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_raster(
    @location(0) high: vec2<f32>,
    @location(1) low: vec2<f32>,
    @location(2) uv: vec2<f32>,
) -> Corner {
    var corner: Corner;
    let point = (high - lines.eye_high) + (low - lines.eye_low);
    corner.position = lines.eye_to_clip * vec4<f32>(point, 0.0, 1.0);
    corner.uv = uv;
    return corner;
}

@fragment
fn fs_raster(corner: Corner) -> @location(0) vec4<f32> {
    return textureSample(image, image_sampler, corner.uv);
}
";
