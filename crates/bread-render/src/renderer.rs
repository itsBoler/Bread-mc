//! Renderer core (headless-capable) and surface renderer (on-screen).
//!
//! Two entry points to the same drawing code:
//! - [`RendererCore::headless`] — no surface; used by golden tests and CI
//!   (Vulkan on Lavapipe). Validates the full path instance → adapter →
//!   device → texture readback.
//! - [`RendererCore::with_surface`] — Android (and future Linux/Win/macOS)
//!   on-screen path; the surface must outlive nothing here, the returned
//!   [`SurfaceRenderer`] binds it for its own lifetime.
//!
//! Frame flow: clear depth+color → for each draw in the `GpuScene`: set
//! pipeline → set group 0 (atlas) → group 1 (camera) → vertex/index buffers
//! → draw_indexed → submit → present (FIFO).

use std::time::Instant;

use bread_resources::AtlasImage;

use crate::error::RenderError;
use crate::material::MaterialSystem;
use crate::scene::{GpuScene, Scene};
use crate::texture::Texture2D;

/// Depth attachment format, fixed for the whole renderer.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// Shared device state: adapter/device/queue, materials, upload helpers.
/// Headless and on-screen both build this first; the surface is created
/// against it.
pub struct RendererCore {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: wgpu::AdapterInfo,
    pub materials: MaterialSystem,
    pub color_format: wgpu::TextureFormat,
    pub alpha_mode: wgpu::CompositeAlphaMode,
}

/// Atlas texture + ready-to-draw bind group, uploaded once.
pub struct AtlasUpload {
    pub texture: Texture2D,
    pub bind_group: wgpu::BindGroup,
}

impl RendererCore {
    fn adapter_and_device(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue, wgpu::AdapterInfo), RenderError> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|_| RenderError::NoAdapter)?;

        let info = adapter.get_info();
        tracing::info!(
            adapter = %info.name,
            backend = ?info.backend,
            device_type = ?info.device_type,
            vendor = info.vendor,
            device = info.device,
            driver = %info.driver,
            driver_info = %info.driver_info,
            "wgpu adapter acquired"
        );
        let limits = adapter.limits();
        tracing::info!(
            max_texture_2d = limits.max_texture_dimension_2d,
            max_buffer_size = limits.max_buffer_size,
            "adapter limits (relevant subset)"
        );

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("bread-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| RenderError::Device(e.to_string()))?;

        Ok((adapter, device, queue, info))
    }

    fn build(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        color_format: wgpu::TextureFormat,
        alpha_mode: wgpu::CompositeAlphaMode,
    ) -> Result<Self, RenderError> {
        let (_adapter, device, queue, adapter_info) = Self::adapter_and_device(&instance, surface)?;
        let materials = MaterialSystem::new(&device, color_format)?;
        Ok(Self {
            device,
            queue,
            adapter_info,
            materials,
            color_format,
            alpha_mode,
        })
    }

    /// Headless path: Vulkan, no surface, fixed RGBA8 output format.
    pub fn headless() -> Result<Self, RenderError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(desc);
        Self::build(
            instance,
            None,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::CompositeAlphaMode::Inherit,
        )
    }

    /// On-screen path: surface-compatible adapter, color format from the
    /// surface's capability list (sRGB-preferred, first otherwise).
    pub fn with_surface(
        instance: wgpu::Instance,
        surface: &wgpu::Surface<'_>,
    ) -> Result<Self, RenderError> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|_| RenderError::NoAdapter)?;

        let caps = surface.get_capabilities(&adapter);
        tracing::info!(
            formats = ?caps.formats,
            present_modes = ?caps.present_modes,
            alpha_modes = ?caps.alpha_modes,
            "surface capabilities"
        );

        let color_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                )
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::Texture("no surface format reported by adapter".into()))?;
        // First reported alpha mode (Virtually always Inherit/PreMultiplied;
        // correct for opaque windows on every backend we support).
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Inherit);

        Self::build(instance, Some(surface), color_format, alpha_mode)
    }

    /// Upload an atlas image for use in a scene.
    pub fn upload_atlas(
        &self,
        label: &str,
        atlas: &AtlasImage,
    ) -> Result<AtlasUpload, RenderError> {
        let texture = Texture2D::from_atlas(&self.device, &self.queue, label, atlas)?;
        let bind_group = self.materials.atlas_bind_group(&self.device, &texture);
        Ok(AtlasUpload {
            texture,
            bind_group,
        })
    }

    /// Upload a [`Scene`] into GPU-resident form (meshes, camera uniform,
    /// bind groups). The returned [`GpuScene`] is what render passes consume.
    pub fn upload_scene(&self, scene: &Scene, atlas: &AtlasUpload) -> GpuScene {
        GpuScene::upload(&self.device, &self.materials, &atlas.texture, scene)
    }

    /// Render `scene` into a fresh RGBA8 texture and read back tight bytes.
    /// Used by golden tests and CI — never on the frame path.
    pub fn render_to_texture(
        &self,
        gpu_scene: &GpuScene,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bread-golden-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = create_depth(&self.device, width, height);
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bread-golden-encoder"),
            });
        draw_scene(&mut encoder, &view, &depth_view, gpu_scene);

        // COPY_BYTES_PER_ROW_ALIGNMENT = 256 for buffer copies.
        let padded = (width * 4 + 255) & !255;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bread-golden-readback"),
            size: (padded * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| RenderError::Readback(format!("map range: {e}")))?;
        let mut tight = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height as usize {
            let start = row * padded as usize;
            tight.extend_from_slice(&data[start..start + (width * 4) as usize]);
        }
        drop(data);
        buffer.unmap();
        Ok(tight)
    }
}

/// Depth texture + view for `width`×`height`.
fn create_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bread-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// Record one render pass drawing `gpu_scene`.
fn draw_scene(
    encoder: &mut wgpu::CommandEncoder,
    color_view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
    gpu_scene: &GpuScene,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bread-scene-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(gpu_scene.clear_color),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        occlusion_query_set: None,
        timestamp_writes: None,
        multiview_mask: None,
    });

    for draw in &gpu_scene.draws {
        pass.set_pipeline(&draw.pipeline);
        pass.set_bind_group(0, &gpu_scene.atlas_bind_group, &[]);
        pass.set_bind_group(1, &gpu_scene.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, draw.buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(
            draw.buffers.index_buffer.slice(..),
            wgpu::IndexFormat::Uint32,
        );
        pass.draw_indexed(0..draw.buffers.index_count, 0, 0..1);
    }
}

/// On-screen renderer bound to a surface. Owns the swapchain + depth
/// attachment; the [`RendererCore`] (device) outlives it.
pub struct SurfaceRenderer {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
}

impl SurfaceRenderer {
    /// Configure the swapchain (FIFO) and create the depth attachment.
    pub fn new(
        surface: wgpu::Surface<'static>,
        core: &RendererCore,
        width: u32,
        height: u32,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        // FIFO is spec-guaranteed; ADR-0002 §3. Alpha mode from the core's cap probe.
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: core.color_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: core.alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&core.device, &config);

        let depth_texture = create_depth(&core.device, width, height);
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
        tracing::info!(width, height, format = ?core.color_format, "surface configured");
        Self {
            surface,
            config,
            depth_texture,
            depth_view,
        }
    }

    /// Reconfigure after a window resize. Zero-sized windows are ignored;
    /// same-sized resize events are treated as no-ops (they arrive once on
    /// boot on some devices).
    pub fn resize(&mut self, core: &RendererCore, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&core.device, &self.config);
        self.depth_texture = create_depth(&core.device, width, height);
        self.depth_view = self
            .depth_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        tracing::info!(width, height, "surface reconfigured after resize");
    }

    /// Render one frame. Returns false when the frame was skipped
    /// (timeout/occlusion/loss) so callers can yield the thread.
    pub fn render_frame(
        &mut self,
        core: &RendererCore,
        gpu_scene: &GpuScene,
        diagnostics: &mut FrameDiagnostics,
        frame_start: Instant,
    ) -> bool {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Timeout => {
                tracing::warn!("surface frame acquire timed out; skipping frame");
                return false;
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                tracing::debug!("surface occluded; skipping frame");
                return false;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                tracing::warn!("surface outdated/lost; reconfiguring");
                self.surface.configure(&core.device, &self.config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                tracing::error!("surface acquire raised a validation error; skipping frame");
                return false;
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = core
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bread-frame-encoder"),
            });
        draw_scene(&mut encoder, &view, &self.depth_view, gpu_scene);
        core.queue.submit(Some(encoder.finish()));
        core.queue.present(frame);

        diagnostics.tick(frame_start);
        true
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
}

/// 1 Hz diagnostics counter for on-screen rendering.
#[derive(Default)]
pub struct FrameDiagnostics {
    pub frame: u64,
    report_window_start: Option<Instant>,
    frames_in_window: u32,
    frame_ms_ema: f64,
}

impl FrameDiagnostics {
    pub fn new() -> Self {
        Self {
            frame: 0,
            report_window_start: None,
            frames_in_window: 0,
            frame_ms_ema: 16.7,
        }
    }

    /// Account one completed frame; call after queue present.
    pub fn tick(&mut self, frame_start: Instant) {
        self.frame += 1;
        let frame_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.frame_ms_ema = self.frame_ms_ema * 0.95 + frame_ms * 0.05;
        self.frames_in_window += 1;
        if self.report_window_start.is_none() {
            self.report_window_start = Some(Instant::now());
        }
    }

    /// Returns `Some((frame, fps, avg_frame_ms))` roughly once per second.
    pub fn one_second_report(&mut self) -> Option<(u64, f64, f64)> {
        let start = self.report_window_start?;
        let window = start.elapsed();
        if window.as_secs_f64() < 1.0 {
            return None;
        }
        let fps = self.frames_in_window as f64 / window.as_secs_f64();
        let report = (self.frame, fps, self.frame_ms_ema);
        self.report_window_start = Some(Instant::now());
        self.frames_in_window = 0;
        Some(report)
    }
}
