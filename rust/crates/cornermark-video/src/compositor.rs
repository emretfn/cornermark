//! The frame compositor (spec #64 "Compositor"; Swift `ExportFrameRenderer`): one frame of the
//! finished video, drawn by the GPU. The preview and the export draw through the same
//! [`Compositor`], so what the editor shows is what the file gets.
//!
//! A frame is layers, back to front, each in the target's pixels:
//! 1. the backdrop: the fill and the recording's shadow ([`cornermark_render::video::backdrop`],
//!    drawn on the CPU once per size and look, uploaded once);
//! 2. the recording, placed by the frame's crop and clipped to the rounded frame (here, in WGSL);
//! 3. later tickets' overlays inside the same clip: the camera bubble, click rings and the
//!    keystroke badge, then the pointer (V4). They go after the recording draw in
//!    [`Compositor::draw`], in recording points through [`Placement`].
//!
//! Motion blur ([`Compositor::draw_samples`], Swift `SampleAccumulator`) draws one frame whose
//! recording is the mean of the recording at every sample's crop, in one pass on the GPU (the
//! fragment shader filters each placement and averages): the samples of a blurred frame differ
//! only in the crop and the pointer (`cornermark_core::motion_blur::frame_samples`), and the
//! backdrop and clip are the same for all. The pointer (V4) differs per sample, so its layer
//! must be drawn per sample and averaged over the touched box only (Swift `drawPointerMoving`).
//!
//! Output is 8-bit, read back in the order the caller asked for ([`PixelOrder`]): BGRA for the
//! encoders, RGBA for PNGs and Rune's `Pixels`.

use cornermark_core::frame_state::{FrameState, ZoomRect};
use cornermark_core::geometry::Rect;
use cornermark_core::project::RecordingProject;
use cornermark_core::video_export::VideoCanvas;
use cornermark_render::Image;

use crate::gpu::Gpu;

/// The byte order of read-back pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    Bgra,
    Rgba,
}

impl PixelOrder {
    fn format(self) -> wgpu::TextureFormat {
        match self {
            PixelOrder::Bgra => wgpu::TextureFormat::Bgra8Unorm,
            PixelOrder::Rgba => wgpu::TextureFormat::Rgba8Unorm,
        }
    }
}

/// One picture of the recording, as the decoders hand it over: 8-bit BGRA rows `stride` bytes
/// apart, top row first.
#[derive(Clone, Copy, Debug)]
pub struct SourcePicture<'a> {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub bgra: &'a [u8],
}

/// Where the recording lands in a target of a given size (Swift `frameRect`, `pictureRect`): the
/// seam overlays use to put recording points on pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub width: u32,
    pub height: u32,
    /// The recorded area in points, the unit of pointer positions.
    pub point_width: f64,
    pub point_height: f64,
    pub canvas: VideoCanvas,
}

impl Placement {
    pub fn new(project: &RecordingProject, width: u32, height: u32) -> Placement {
        Placement {
            width,
            height,
            point_width: project.source.point_width.max(1.0),
            point_height: project.source.point_height.max(1.0),
            canvas: VideoCanvas::of(project),
        }
    }

    /// The recording's rectangle in target pixels, y down.
    pub fn frame(&self) -> Rect {
        let (sx, sy) = (f64::from(self.width) / self.canvas.width, f64::from(self.height) / self.canvas.height);
        let f = self.canvas.frame;
        Rect::new(f.min_x() * sx, f.min_y() * sy, f.width() * sx, f.height() * sy)
    }

    /// The rounded frame's corner radius in target pixels.
    pub fn corner_radius(&self) -> f64 {
        let f = self.frame();
        self.canvas.corner_radius * (f.width() / self.point_width).min(f.height() / self.point_height)
    }

    /// Where the whole recording lands so that `crop` fills the frame, y down.
    pub fn picture(&self, crop: &ZoomRect) -> Rect {
        let f = self.frame();
        let (w, h) = (f.width() / crop.width, f.height() / crop.height);
        Rect::new(f.min_x() - crop.x * w, f.min_y() - crop.y * h, w, h)
    }

    /// A point of the recorded area (points, top-left origin) in target pixels with `crop`
    /// showing: where an overlay in recording points lands.
    pub fn point(&self, crop: &ZoomRect, x: f64, y: f64) -> (f64, f64) {
        let p = self.picture(crop);
        (p.min_x() + x / self.point_width * p.width(), p.min_y() + y / self.point_height * p.height())
    }

    /// Target pixels per recording point with `crop` showing.
    pub fn scale(&self, crop: &ZoomRect) -> (f64, f64) {
        let p = self.picture(crop);
        (p.width() / self.point_width, p.height() / self.point_height)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Draw {
    target: [f32; 2],
    mode: u32,
    clip_on: u32,
    quad: [f32; 4],
    frame: [f32; 4],
    radius: f32,
    pad: f32,
    texels: [f32; 2],
    picture: [f32; 4],
    /// Mode 3: how many `placements` the recording averages.
    count: u32,
    pad1: [u32; 3],
    placements: [[f32; 4]; MAX_PLACEMENTS],
}

impl Default for Draw {
    fn default() -> Draw {
        bytemuck::Zeroable::zeroed()
    }
}

/// The most drawings a blurred frame averages (`MotionBlur::MAX_SAMPLES`).
const MAX_PLACEMENTS: usize = 64;

struct Layer {
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    size: (u32, u32),
    texture: wgpu::Texture,
}

/// Draws frames of one project at one size. Make one per size; change the look with
/// [`Compositor::set_project`].
pub struct Compositor {
    gpu: Gpu,
    order: PixelOrder,
    placement: Placement,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    backdrop: Option<Layer>,
    source: Option<Layer>,
    /// Read-back buffers: a frame's copy can be under way while the one before is read.
    slots: Vec<Slot>,
    next_slot: usize,
    row: u32,
}

struct Slot {
    buffer: wgpu::Buffer,
    submission: Option<wgpu::SubmissionIndex>,
}

/// A frame on its way back from the GPU ([`Compositor::queue_read`]).
#[derive(Debug)]
#[must_use]
pub struct PendingRead(usize);

/// How many frames may be on their way back at once.
pub const READS_IN_FLIGHT: usize = 3;

impl Compositor {
    /// `picture` is the added background picture of an image fill.
    pub fn new(gpu: &Gpu, project: &RecordingProject, width: u32, height: u32, picture: Option<&Image>, order: PixelOrder) -> Compositor {
        let device = &gpu.device;
        let (width, height) = (width.max(1), height.max(1));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compositor"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("compositor"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compositor"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // Premultiplied source-over: the recording's anti-aliased edge blends with the backdrop.
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("compositor"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: order.format(), blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("compositor"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("compositor target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: order.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let slots = (0..READS_IN_FLIGHT)
            .map(|_| Slot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("compositor readback"),
                    size: u64::from(row) * u64::from(height),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                submission: None,
            })
            .collect();
        let mut c = Compositor {
            gpu: gpu.clone(),
            order,
            placement: Placement::new(project, width, height),
            pipeline,
            layout,
            sampler,
            target,
            target_view,
            backdrop: None,
            source: None,
            slots,
            next_slot: 0,
            row,
        };
        c.set_project(project, picture);
        c
    }

    pub fn width(&self) -> u32 {
        self.placement.width
    }

    pub fn height(&self) -> u32 {
        self.placement.height
    }

    pub fn placement(&self) -> &Placement {
        &self.placement
    }

    /// The texture the last frame was drawn into (`TEXTURE_BINDING | COPY_SRC`): for a caller that
    /// keeps frames on the GPU (a Rune effect slot, a zero-copy encoder).
    pub fn target(&self) -> &wgpu::Texture {
        &self.target
    }

    /// Takes the project's background settings: redraws the backdrop for this size.
    pub fn set_project(&mut self, project: &RecordingProject, picture: Option<&Image>) {
        let (w, h) = (self.placement.width, self.placement.height);
        self.placement = Placement::new(project, w, h);
        self.backdrop = cornermark_render::video::backdrop(&self.placement.canvas, w, h, picture).map(|image| {
            let mut layer = self.layer(w, h, wgpu::TextureFormat::Rgba8Unorm, "backdrop");
            self.upload(&mut layer, image.rgba(), w as usize * 4);
            layer
        });
    }

    fn layer(&self, width: u32, height: u32, format: wgpu::TextureFormat, label: &str) -> Layer {
        let device = &self.gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: std::mem::size_of::<Draw>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        Layer { uniform, bind, size: (width, height), texture }
    }

    fn upload(&self, layer: &mut Layer, bytes: &[u8], stride: usize) {
        let (w, h) = layer.size;
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride as u32), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// Hands the recording's picture for the next frames to the GPU.
    pub fn set_source(&mut self, picture: SourcePicture<'_>) {
        let (w, h) = (picture.width.max(1), picture.height.max(1));
        let mut layer = match self.source.take() {
            Some(layer) if layer.size == (w, h) => layer,
            _ => self.layer(w, h, wgpu::TextureFormat::Bgra8Unorm, "source"),
        };
        let needed = picture.stride * (h as usize - 1) + w as usize * 4;
        if picture.bgra.len() >= needed {
            self.upload(&mut layer, picture.bgra, picture.stride);
        }
        self.source = Some(layer);
    }

    /// Draws `state` with the picture last given to [`Compositor::set_source`] (black without one)
    /// and leaves it in [`Compositor::target`].
    pub fn draw(&mut self, state: &FrameState) {
        self.draw_samples(std::slice::from_ref(state));
    }

    /// Draws the motion-blurred frame `samples` average (`frame_samples`): every sample's crop
    /// placement of the recording, averaged. One sample is the sharp frame. They share the
    /// picture and the overlays of the frame's own moment, as Swift's do; beyond
    /// [`MotionBlur::MAX_SAMPLES`](cornermark_core::project::MotionBlur) the rest are left out.
    pub fn draw_samples(&mut self, samples: &[FrameState]) {
        let Some(state) = samples.first() else { return };
        // Drawings that differ only in the pointer (V4's layer) share one placement: the
        // recording is drawn once, as Swift's `drawPointerMoving` does.
        let samples = if samples.iter().all(|s| s.crop == state.crop) { std::slice::from_ref(state) } else { samples };
        let samples = &samples[..samples.len().min(MAX_PLACEMENTS)];
        let p = self.placement;
        let (w, h) = (p.width as f32, p.height as f32);
        let frame = p.frame();
        let framed = p.canvas.has_backdrop();
        let rect = |r: &Rect| [r.min_x() as f32, r.min_y() as f32, r.width() as f32, r.height() as f32];
        if let Some(backdrop) = &self.backdrop {
            let draw = Draw { target: [w, h], mode: 0, quad: [0.0, 0.0, w, h], texels: [w, h], ..Draw::default() };
            self.gpu.queue.write_buffer(&backdrop.uniform, 0, bytemuck::bytes_of(&draw));
        }
        if let Some(source) = &self.source {
            let picture = p.picture(&state.crop);
            let blurred = samples.len() > 1;
            let mut placements = [[0.0f32; 4]; MAX_PLACEMENTS];
            let mut covered = picture;
            for (slot, sample) in placements.iter_mut().zip(samples) {
                let r = p.picture(&sample.crop);
                covered = covered.union(&r);
                *slot = rect(&r);
            }
            // The frame's clip cuts what the crop pushes outside it; without a fill nothing clips
            // and the picture fills the video (or spills into a ratio's black bars), as Swift's.
            let bounds = if framed { frame.inset_by(-1.0, -1.0).intersection(&covered) } else { covered };
            let bounds = bounds.intersection(&Rect::new(0.0, 0.0, f64::from(p.width), f64::from(p.height)));
            let draw = Draw {
                target: [w, h],
                mode: if blurred { 3 } else { 1 },
                clip_on: u32::from(framed),
                quad: rect(&bounds),
                frame: rect(&frame),
                radius: p.corner_radius() as f32,
                pad: 0.0,
                texels: [source.size.0 as f32, source.size.1 as f32],
                picture: rect(&picture),
                count: samples.len() as u32,
                pad1: [0; 3],
                placements,
            };
            self.gpu.queue.write_buffer(&source.uniform, 0, bytemuck::bytes_of(&draw));
        }
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("compositor") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            for layer in [&self.backdrop, &self.source].into_iter().flatten() {
                pass.set_bind_group(0, &layer.bind, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// Starts copying the last frame back to the CPU. At most [`READS_IN_FLIGHT`] may be under
    /// way; finish each with [`Compositor::finish_read`], oldest first.
    pub fn queue_read(&mut self) -> PendingRead {
        let (w, h) = (self.placement.width, self.placement.height);
        let i = self.next_slot;
        self.next_slot = (i + 1) % self.slots.len();
        let slot = &mut self.slots[i];
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        slot.submission = Some(self.gpu.queue.submit([encoder.finish()]));
        slot.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        PendingRead(i)
    }

    /// Waits for a frame [`Compositor::queue_read`] started and copies it into `out`: packed
    /// rows, `width × 4` bytes each, in the compositor's [`PixelOrder`].
    pub fn finish_read(&mut self, pending: PendingRead, out: &mut [u8]) {
        let (w, h) = (self.placement.width as usize, self.placement.height as usize);
        let slot = &mut self.slots[pending.0];
        let submission = slot.submission.take();
        let _ = self.gpu.device.poll(wgpu::PollType::Wait { submission_index: submission, timeout: None });
        if let Ok(data) = slot.buffer.slice(..).get_mapped_range() {
            let packed = w * 4;
            for (y, row) in out.chunks_exact_mut(packed).take(h).enumerate() {
                let start = y * self.row as usize;
                row.copy_from_slice(&data[start..start + packed]);
            }
        }
        slot.buffer.unmap();
    }

    /// Copies the last frame into `out` as packed rows (`width × 4` bytes each) in the
    /// compositor's [`PixelOrder`]. Waits for the GPU.
    pub fn read_into(&mut self, out: &mut Vec<u8>) {
        let size = self.placement.width as usize * self.placement.height as usize * 4;
        out.resize(size, 0);
        let pending = self.queue_read();
        self.finish_read(pending, out);
    }

    /// [`Compositor::draw`] then [`Compositor::read_into`].
    pub fn render(&mut self, state: &FrameState) -> Vec<u8> {
        self.draw(state);
        let mut out = Vec::new();
        self.read_into(&mut out);
        out
    }

    pub fn order(&self) -> PixelOrder {
        self.order
    }
}
