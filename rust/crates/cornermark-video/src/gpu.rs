//! The GPU the compositor draws on. [`Gpu::new`] makes a device of its own (export, tests, the
//! editor's preview today); [`Gpu::from_parts`] takes one someone else made, such as Rune's
//! (`rune::compose::GpuHandle::with`), so a preview drawn inside a Rune frame shares its device.

use std::sync::Arc;

/// Why no GPU could be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuError(pub String);

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no GPU: {}", self.0)
    }
}

impl std::error::Error for GpuError {}

/// A device and its queue. Cheap to clone; any thread.
#[derive(Clone, Debug)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// The adapter's name and backend, for the logs ("Apple M2 Pro (Metal)").
    pub name: Arc<str>,
}

impl Gpu {
    /// The system's default GPU (Metal on macOS, Direct3D 12 on Windows), or its software one
    /// (D3D12 WARP on a GPU-less Windows runner).
    pub fn new() -> Result<Gpu, GpuError> {
        Self::pick(&[false, true])
    }

    /// The system's software adapter only: D3D12 WARP on Windows, what a machine without a
    /// usable GPU draws with. Fails where the system has none (Metal has no software adapter).
    pub fn software() -> Result<Gpu, GpuError> {
        Self::pick(&[true])
    }

    /// The first adapter found, trying hardware then software as `fallbacks` says.
    fn pick(fallbacks: &[bool]) -> Result<Gpu, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let pick = |fallback: bool| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: fallback,
                ..Default::default()
            }))
        };
        let mut found = Err(GpuError("no adapter was tried".into()));
        for &fallback in fallbacks {
            found = pick(fallback).map_err(|e| GpuError(e.to_string()));
            if found.is_ok() {
                break;
            }
        }
        let adapter = found?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("cornermark video"),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| GpuError(e.to_string()))?;
        Ok(Gpu { device, queue, name: format!("{} ({:?})", info.name, info.backend).into() })
    }

    /// A device and queue made elsewhere (Rune's).
    pub fn from_parts(device: wgpu::Device, queue: wgpu::Queue, name: &str) -> Gpu {
        Gpu { device, queue, name: name.into() }
    }

    /// The largest side a texture may have.
    pub fn max_side(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }
}
