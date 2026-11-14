//! GPU bootstrap and the triangle smoke renderer.
//!
//! Phase 2 scope: prove the full path — ANativeWindow → wgpu instance →
//! Vulkan adapter → device → surface → pipeline → draw → present — end to end,
//! with diagnostics. This is NOT the BREAD renderer (no chunks, no atlas, no
//! materials). Everything here is intentionally minimal and replaceable.
//!
//! Decisions (see docs/decisions/android-runtime-decisions.md, ADR-0002):
//! - Vulkan only (TDR-0001); no GLES fallback in this phase.
//! - FIFO present mode (guaranteed by spec; implicit vsync pacing — frames
//!   block in `get_current_texture` at refresh cadence).
//! - Surface created on `InitWindow`, dropped on `TerminateWindow`; on
//!   `WindowResized` the swapchain is reconfigured (wgpu Android contract).
//! - `desired_maximum_frame_latency = 2` (latency/throughput balance).
//! - Full-bright debug triangle; oscillating clear color so a static image
//!   is distinguishable from a live frame loop.

use std::time::Instant;

use raw_window_handle::{
    AndroidDisplayHandle, DisplayHandle, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    WindowHandle,
};
use wgpu::util::DeviceExt;

use android_activity::ndk::native_window::NativeWindow;

/// Owned carrier for the raw handles wgpu needs; owns the `ANativeWindow`
/// reference clone so the surface may be held arbitrarily long.
pub struct AndroidGraphicsTarget(NativeWindow);

impl AndroidGraphicsTarget {
    pub fn new(window: NativeWindow) -> Self {
        Self(window)
    }
}

impl HasWindowHandle for AndroidGraphicsTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for AndroidGraphicsTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: the Android display handle carries no data and is always valid.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new()))
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no Vulkan adapter found that supports the Android surface")]
    NoAdapter,

    #[error("failed to request a Vulkan device: {0}")]
    Device(String),

    #[error("surface setup failed: {0}")]
    Surface(String),

    #[error("pipeline creation failed: {0}")]
    Pipeline(String),
}

/// Adapter + device + queue, independent of any surface. Kept alive across
/// surface recreations (only the surface is tied to the window).
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// Adapter + device for the given surface (wgpu requires adapter/surface
    /// compatibility, so the surface must exist first).
    fn create_for_surface(
        instance: wgpu::Instance,
        surface: &wgpu::Surface<'_>,
    ) -> Result<Self, GpuError> {
        tracing::info!(backends = ?wgpu::Backends::VULKAN, "wgpu instance created");

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|_| GpuError::NoAdapter)?;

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
        .map_err(|e| GpuError::Device(e.to_string()))?;

        tracing::info!("wgpu device + queue ready");
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

/// State tied to a configured surface (created per window, dropped on terminate).
pub struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    start: Instant,
    frame_count: u64,
    report_window_start: Instant,
    frames_in_window: u32,
    frame_ms_ema: f64,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 3],
}

const VERTICES: [Vertex; 3] = [
    Vertex {
        position: [-0.6, -0.5],
        color: [1.0, 0.35, 0.25],
    },
    Vertex {
        position: [0.6, -0.5],
        color: [0.25, 1.0, 0.45],
    },
    Vertex {
        position: [0.0, 0.7],
        color: [0.35, 0.55, 1.0],
    },
];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    time_seconds: f32,
    aspect: f32,
    _pad: [f32; 2],
}

const SHADER_WGSL: &str = r#"
struct FrameUniforms {
    time_seconds: f32,
    aspect: f32,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> uniforms: FrameUniforms;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec3<f32>,
};
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    // Slow rotation proves the frame loop advances; aspect correction keeps
    // the triangle from squashing on non-square surfaces.
    let angle = uniforms.time_seconds * 0.6;
    let c = cos(angle);
    let s = sin(angle);
    let rotated = vec2<f32>(
        input.position.x * c - input.position.y * s,
        input.position.x * s + input.position.y * c,
    );
    var out: VertexOutput;
    out.clip_position = vec4<f32>(rotated.x / uniforms.aspect, rotated.y, 0.0, 1.0);
    out.color = input.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

impl SurfaceState {
    fn new(
        surface: wgpu::Surface<'static>,
        gpu: &GpuContext,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        let caps = surface.get_capabilities(&gpu.adapter);
        tracing::info!(
            formats = ?caps.formats,
            present_modes = ?caps.present_modes,
            alpha_modes = ?caps.alpha_modes,
            "surface capabilities"
        );

        let format = caps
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
            .ok_or_else(|| GpuError::Surface("no surface format reported by adapter".into()))?;
        // Fifo is guaranteed by the spec; prefer it for vsync-paced FIFO.
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::AutoVsync)
        };
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let width = width.max(1);
        let height = height.max(1);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&gpu.device, &config);

        // --- minimal pipeline: full-bright triangle, uniform time ---
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bread-triangle-shader"),
                source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
            });

        let uniform_bind_group_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("bread-frame-uniforms-layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                size_of::<FrameUniforms>() as u64
                            ),
                        },
                        count: None,
                    }],
                });

        let uniform_buffer = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bread-frame-uniforms"),
                contents: bytemuck::bytes_of(&FrameUniforms {
                    time_seconds: 0.0,
                    aspect: width as f32 / height as f32,
                    _pad: [0.0; 2],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });

        let uniform_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bread-frame-uniforms-bg"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bread-triangle-pipeline-layout"),
                bind_group_layouts: &[Some(&uniform_bind_group_layout)],
                immediate_size: 0,
            });

        let vertex_buffer = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bread-triangle-vertices"),
                contents: bytemuck::cast_slice(&VERTICES),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bread-triangle-pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x3],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        let now = Instant::now();
        tracing::info!(
            width,
            height,
            format = ?format,
            present_mode = ?present_mode,
            alpha_mode = ?alpha_mode,
            "surface configured; pipeline ready"
        );

        Ok(Self {
            surface,
            config,
            pipeline,
            vertex_buffer,
            uniform_buffer,
            uniform_bind_group,
            start: now,
            frame_count: 0,
            report_window_start: now,
            frames_in_window: 0,
            frame_ms_ema: 16.7,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Reconfigure for a new window size. Zero-sized windows are ignored.
    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
        tracing::info!(width, height, "surface reconfigured after resize");
    }

    /// Render one frame. Returns `false` when the frame was skipped
    /// (timeout/occlusion/loss) so the caller can yield the thread.
    pub fn render(&mut self, gpu: &GpuContext) -> bool {
        let frame_start = Instant::now();
        let time = self.start.elapsed().as_secs_f32();
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;

        gpu.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&FrameUniforms {
                time_seconds: time,
                aspect,
                _pad: [0.0; 2],
            }),
        );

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
                // Best-effort recovery: reconfigure; the next acquire tells us.
                tracing::warn!("surface outdated/lost; reconfiguring");
                self.surface.configure(&gpu.device, &self.config);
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

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bread-frame-encoder"),
            });

        // Dark navy oscillating clear color: never black, never static.
        let clear = wgpu::Color {
            r: (0.10 + 0.07 * (time * 0.7).sin()) as f64,
            g: (0.12 + 0.07 * (time * 0.9 + 2.0).sin()) as f64,
            b: (0.22 + 0.08 * (time * 1.1 + 4.0).sin()) as f64,
            a: 1.0,
        };

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bread-frame-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        gpu.queue.submit(Some(encoder.finish()));
        gpu.queue.present(frame);

        // --- diagnostics: frame counter + ~1 Hz rolling report ---
        self.frame_count += 1;
        let frame_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.frame_ms_ema = self.frame_ms_ema * 0.95 + frame_ms * 0.05;
        self.frames_in_window += 1;
        let window = self.report_window_start.elapsed();
        if window.as_secs_f64() >= 1.0 {
            let fps = self.frames_in_window as f64 / window.as_secs_f64();
            tracing::info!(
                target: "BREAD-frame",
                frame = self.frame_count,
                fps = format_args!("{fps:.1}"),
                avg_frame_ms = format_args!("{:.2}", self.frame_ms_ema),
                "frame report"
            );
            self.report_window_start = Instant::now();
            self.frames_in_window = 0;
        }
        true
    }
}

/// Everything the Android activity needs to render; created on `InitWindow`,
/// torn down on `TerminateWindow`.
pub struct AndroidRenderer {
    pub gpu: GpuContext,
    pub surface: SurfaceState,
}

impl AndroidRenderer {
    /// Full bootstrap for a fresh window. On any unrecoverable failure this
    /// returns an error; the caller decides fallback policy.
    pub fn new(window: NativeWindow) -> Result<Self, GpuError> {
        let width = window.width().max(0) as u32;
        let height = window.height().max(0) as u32;

        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);

        // Surface from the window *before* adapter selection (wgpu requires
        // the adapter to be surface-compatible).
        let target = AndroidGraphicsTarget::new(window);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::from(target))
            .map_err(|e| GpuError::Surface(format!("create_surface: {e}")))?;

        let gpu = GpuContext::create_for_surface(instance, &surface)?;
        let surface = SurfaceState::new(surface, &gpu, width.max(1), height.max(1))?;

        Ok(Self { gpu, surface })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.gpu, width, height);
    }

    pub fn size(&self) -> (u32, u32) {
        self.surface.size()
    }

    /// Render one frame; false when skipped.
    pub fn render(&mut self) -> bool {
        self.surface.render(&self.gpu)
    }
}
