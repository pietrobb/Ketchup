//! The one wgpu instance of a Ketchup test process; every test still gets its own device
//! and render state. The Kečup app and Viewer tests both take it from here.
//!
//! A debug-build instance enables the D3D12 debug layer and then releases its controller,
//! which unloads `D3D12SDKLayers.dll` while devices of other tests may still use it. Tests
//! running in parallel, each with its own instance, so corrupted the heap (#103:
//! 0xc0000374 freeing a debug-layer root signature as a render state was dropped). An
//! `egui_kittest` harness without an explicit renderer makes its own instance when it
//! renders, so harnesses that render take `renderer()`.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::let_underscore_must_use, clippy::map_err_ignore)]

use eframe::egui::mutex::RwLock;
use eframe::egui_wgpu::{RenderState, Renderer, WgpuSetup, WgpuSetupCreateNew};
use std::sync::{Arc, OnceLock};

pub fn instance() -> &'static wgpu::Instance {
    static INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
    INSTANCE
        .get_or_init(|| pollster::block_on(egui_kittest::wgpu::default_wgpu_setup().new_instance()))
}

/// The adapters of this machine, listed once: every listing hands out the one OpenGL context
/// of the instance again behind a lock of its own, and two tests that draw with it at the same
/// time then fail with `BadAccess`.
pub fn adapters() -> &'static [wgpu::Adapter] {
    static ADAPTERS: OnceLock<Vec<wgpu::Adapter>> = OnceLock::new();
    ADAPTERS.get_or_init(|| {
        let preferred =
            pollster::block_on(instance().request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("GPU adapter required, never skip rendering proof")
                .get_info();
        let mut adapters = instance().enumerate_adapters(wgpu::Backends::all());
        adapters.sort_by_key(|adapter| adapter.get_info() != preferred);
        adapters
    })
}

fn device_of(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
) -> (wgpu::Device, wgpu::Queue) {
    pollster::block_on(adapter.request_device(descriptor)).expect("GPU device")
}

/// A device on the adapter wgpu prefers (the real GPU), for a renderer's own pixels.
pub fn gpu_device() -> (wgpu::Device, wgpu::Queue) {
    let adapter = &adapters()[0];
    eprintln!("GPU probe: {:?}", adapter.get_info());
    device_of(adapter, &wgpu::DeviceDescriptor::default())
}

/// A fresh egui render state (own device and renderer) on the adapter `egui_kittest`
/// prefers, for whole-window pictures.
pub fn render_state() -> RenderState {
    // `RenderState::create` lists the adapters anew.
    let setup = match egui_kittest::wgpu::default_wgpu_setup() {
        WgpuSetup::CreateNew(setup) => setup,
        WgpuSetup::Existing(_) => WgpuSetupCreateNew::default(),
    };
    let adapter = (setup.native_adapter_selector)
        .ok_or_else(|| "egui_kittest chooses no adapter".to_owned())
        .and_then(|choose| choose(adapters(), None))
        .expect("render state");
    let (device, queue) = device_of(&adapter, &(setup.device_descriptor)(&adapter));
    let target_format = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = Renderer::new(&device, target_format, None, 1, false);
    RenderState {
        adapter,
        available_adapters: adapters().to_vec(),
        device,
        queue,
        target_format,
        renderer: Arc::new(RwLock::new(renderer)),
    }
}

/// The harness renderer: a fresh render state on the shared instance, made only when the
/// harness first renders.
pub fn renderer() -> egui_kittest::LazyRenderer {
    egui_kittest::LazyRenderer::new(|| {
        egui_kittest::wgpu::WgpuTestRenderer::from_render_state(render_state())
    })
}
