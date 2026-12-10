//! Raster underlays on the GPU: no frame scales or uploads an image again that it has
//! already (review 2026-12-02 R1202ac-UL-1300).

use super::{GpuRasters, RasterDraw, RasterImage};
use ketchup_model::underlay::raster::{RasterFormat, UnderlayRaster};
use std::sync::Arc;

fn raster_of(format: RasterFormat, [width_px, height_px]: [u32; 2]) -> UnderlayRaster {
    UnderlayRaster {
        image_sha256: [7; 32],
        format,
        width_px,
        height_px,
        origin_mm: [0.0, 0.0],
        column_mm: [1.0, 0.0],
        row_mm: [0.0, -1.0],
    }
}

fn encoded(format: ::image::ImageFormat, [width, height]: [u32; 2]) -> Vec<u8> {
    let pixels = ::image::RgbImage::from_fn(width, height, |x, y| {
        ::image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    ::image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut bytes, format)
        .unwrap();
    bytes.into_inner()
}

fn draw_of(image: &Arc<RasterImage>) -> RasterDraw {
    RasterDraw {
        image: Arc::clone(image),
        corners_mm: [[0.0, 0.0], [1.0, 0.0], [1.0, -1.0], [0.0, -1.0]],
    }
}

fn rasters_on(device: &wgpu::Device) -> GpuRasters {
    let placement_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("raster test placement layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    GpuRasters::new(
        device,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        &placement_layout,
    )
}

/// An image longer than a texture may be is scaled to one where it is decoded, on the
/// thread that decodes it, so a frame only uploads it.
#[test]
fn an_image_longer_than_a_texture_is_fitted_where_it_is_decoded() {
    let size = [super::TEXTURE_SIDE + 1, 3];
    let bytes = encoded(::image::ImageFormat::Png, size);

    let image =
        RasterImage::decode_for_viewport(&bytes, &raster_of(RasterFormat::Png, size)).unwrap();

    let [width, height] = image.dimensions();
    assert_eq!(width, super::TEXTURE_SIDE);
    assert!((1..=3).contains(&height), "{height}");
}

/// An underlay removed and brought back by Undo shows the texture it had: its image is not
/// uploaded again while the app keeps its pixels, and is released once it does not.
#[test]
fn a_removed_image_stays_on_the_gpu_while_its_pixels_are_kept() {
    let (device, queue) = ketchup_test_gpu::gpu_device();
    let mut rasters = rasters_on(&device);
    let size = [4, 2];
    let bytes = encoded(::image::ImageFormat::Png, size);
    let image = Arc::new(
        RasterImage::decode_for_viewport(&bytes, &raster_of(RasterFormat::Png, size)).unwrap(),
    );

    rasters.prepare(&device, &queue, &[Some(&draw_of(&image))]);
    assert_eq!(rasters.uploads(), 1);
    // Removed: no draw shows it, the app still keeps its pixels.
    rasters.prepare(&device, &queue, &[]);
    rasters.prepare(&device, &queue, &[Some(&draw_of(&image))]);
    assert_eq!(rasters.uploads(), 1, "Undo does not upload it again");

    drop(image);
    rasters.prepare(&device, &queue, &[]);
    assert!(rasters.textures.is_empty(), "released with its pixels");
}

/// An image is written a budget of rows a frame and shown once all are on the GPU, each
/// row where it belongs.
#[test]
fn an_image_is_written_a_budget_of_rows_a_frame() {
    let (device, queue) = ketchup_test_gpu::gpu_device();
    let mut rasters = rasters_on(&device);
    // 64 pixels a row: 256 bytes, the row alignment of a copy to a buffer.
    let size = [64, 4];
    let bytes = encoded(::image::ImageFormat::Png, size);
    let image = Arc::new(
        RasterImage::decode_for_viewport(&bytes, &raster_of(RasterFormat::Png, size)).unwrap(),
    );
    rasters.set_frame_upload_budget(256, eframe::egui::Context::default());

    for frame in 1..=4 {
        assert_eq!(rasters.uploading(), usize::from(frame > 1), "frame {frame}");
        rasters.prepare(&device, &queue, &[Some(&draw_of(&image))]);
        assert_eq!(rasters.textures[&image.key].rows_written, frame);
    }
    assert_eq!(rasters.uploading(), 0);
    assert_eq!(rasters.uploads(), 1);

    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("raster test read back"),
        size: 256 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        rasters.textures[&image.key].texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: 64,
            height: 4,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    read.slice(..)
        .map_async(wgpu::MapMode::Read, |mapped| mapped.unwrap());
    device.poll(wgpu::PollType::Wait).expect("GPU finishes");
    assert_eq!(
        &*read.slice(..).get_mapped_range(),
        image.pixels.as_raw().as_slice()
    );
}

/// R1202ac-UL-1300: no frame, from the first that shows an orthophoto with as many pixels
/// as an image may have, 8 192², or as long a one, 16 384 × 4 096, until it shows, nor the
/// frame of Undo of its removal, reaches the frame budget.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_a_large_orthophoto_never_stalls_the_frames_that_upload_it() {
    use std::time::{Duration, Instant};
    let (device, queue) = ketchup_test_gpu::gpu_device();
    let budget = ketchup_test_env::perf_budget(Duration::from_millis(100));
    let perf_frame = |rasters: &mut GpuRasters, shown: &[Option<&RasterDraw>]| {
        let mark = Instant::now();
        rasters.prepare(&device, &queue, shown);
        queue.submit([]);
        let frame = mark.elapsed();
        // The app's present paces frames to the GPU; without it a software
        // adapter (the nightly runner's) queues every upload until the
        // queue's drop times out waiting on them (nightly 2026-12-05..09).
        device.poll(wgpu::PollType::Wait).expect("GPU finishes");
        frame
    };
    for size in [[8_192, 8_192], [16_384, 4_096]] {
        let bytes = encoded(::image::ImageFormat::Jpeg, size);
        let image = Arc::new(
            RasterImage::decode_for_viewport(&bytes, &raster_of(RasterFormat::Jpeg, size)).unwrap(),
        );
        let mut rasters = rasters_on(&device);
        // As the app's shell.
        rasters.set_frame_upload_budget(24 << 20, eframe::egui::Context::default());

        let mut slowest = Duration::ZERO;
        let mut frames = 0;
        loop {
            slowest = slowest.max(perf_frame(&mut rasters, &[Some(&draw_of(&image))]));
            frames += 1;
            if rasters.uploading() == 0 {
                break;
            }
        }
        perf_frame(&mut rasters, &[]);
        let undone = perf_frame(&mut rasters, &[Some(&draw_of(&image))]);

        eprintln!("{size:?}: {frames} frames, slowest {slowest:?}, Undo frame {undone:?}");
        assert!(slowest < budget, "{size:?}: a frame took {slowest:?}");
        assert!(undone < budget, "{size:?}: the Undo frame took {undone:?}");
        assert_eq!(rasters.uploads(), 1);
    }
}
