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
//! Frame flow: clear depth+color → for each visible section (frustum-culled
//! AABB): opaque pipelines first, then cutout → submit → present (FIFO).

use std::collections::BTreeSet;
use std::time::Instant;

use bread_core::grid::{ChunkPos, SectionPos};
use bread_resources::AtlasImage;
use glam::Mat4;

use crate::animation::{AnimationCatalog, AnimationStats, AtlasAnimator};
use crate::chunk::SectionMeshes;
use crate::error::RenderError;
use crate::frustum::{Aabb, Frustum};
use crate::lighting::WorldLighting;
use crate::material::MaterialSystem;
use crate::material_resources::MaterialResources;
use crate::mesh::{Mesh, MeshBuffers};
use crate::shader::{UI_ICON_WGSL, UI_WGSL};
use crate::texture::Texture2D;
use crate::ui::{UiOverlay, icon_vertex_layout, vertex_layout as ui_vertex_layout};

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

/// Albedo + data textures and their ready-to-draw bind group, uploaded once.
pub struct AtlasUpload {
    pub texture: Texture2D,
    pub materials: MaterialResources,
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

    /// Upload an atlas image with neutral PBR data for use in a scene.
    pub fn upload_atlas(
        &self,
        label: &str,
        atlas: &AtlasImage,
    ) -> Result<AtlasUpload, RenderError> {
        let texture = Texture2D::from_atlas(&self.device, &self.queue, label, atlas)?;
        let materials = MaterialResources::new(self, None, None)?;
        let bind_group = self.materials.atlas_bind_group(
            &self.device,
            &texture,
            &materials.mer,
            &materials.normal,
        );
        Ok(AtlasUpload {
            texture,
            materials,
            bind_group,
        })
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

/// Uploaded section mesh: GPU buffers + world-space AABB for culling.
/// `opaque`/`cutout` are `None` when the section emitted nothing for that
/// material.
pub struct StoredSection {
    pub key: SectionPos,
    pub opaque: Option<MeshBuffers>,
    pub cutout: Option<MeshBuffers>,
    pub opaque_pbr: Option<MeshBuffers>,
    pub cutout_pbr: Option<MeshBuffers>,
    pub translucent: Option<MeshBuffers>,
    pub aabb: Aabb,
    pub index_count: u32,
    pub vertex_count: u32,
}

/// Statistics from one [`MeshStore::replace_batch`].
#[derive(Clone, Copy, Debug, Default)]
pub struct MeshStoreUpdate {
    pub sections_rebuilt: u32,
    pub bytes_uploaded: u64,
    pub elapsed: std::time::Duration,
}

/// Persistent GPU mesh store: one entry per section, replaced in place when
/// the section is re-meshed. Culling is per-section AABB vs frustum.
pub struct MeshStore {
    entries: std::collections::HashMap<SectionPos, StoredSection>,
    pub total_sections_uploaded: u64,
    pub total_bytes_uploaded: u64,
}

impl Default for MeshStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshStore {
    pub fn new() -> Self {
        Self {
            entries: std::collections::HashMap::new(),
            total_sections_uploaded: 0,
            total_bytes_uploaded: 0,
        }
    }

    /// Replace the meshes of `updates` (sections re-meshed this tick).
    /// Old buffers are dropped (GPU memory freed by wgpu).
    pub fn replace_batch(
        &mut self,
        device: &wgpu::Device,
        updates: Vec<(SectionPos, SectionMeshes)>,
    ) -> MeshStoreUpdate {
        let start = std::time::Instant::now();
        let mut stats = MeshStoreUpdate::default();
        for (pos, meshes) in updates {
            let vertex_count = meshes.vertex_count() as u32;
            let index_count = meshes.index_count() as u32;
            let bytes = vertex_count as u64 * std::mem::size_of::<crate::vertex::Vertex>() as u64
                + index_count as u64 * 4;
            let upload = |mesh: Mesh| (mesh.index_count() > 0).then(|| mesh.to_gpu(device));
            let opaque = upload(meshes.opaque);
            let cutout = upload(meshes.cutout);
            let opaque_pbr = upload(meshes.opaque_pbr);
            let cutout_pbr = upload(meshes.cutout_pbr);
            let translucent = upload(meshes.translucent);
            let origin = glam::Vec3::new(
                (pos.x * 16) as f32,
                (pos.y * 16) as f32,
                (pos.z * 16) as f32,
            );
            self.entries.insert(
                pos,
                StoredSection {
                    key: pos,
                    opaque,
                    cutout,
                    opaque_pbr,
                    cutout_pbr,
                    translucent,
                    aabb: Aabb::new(origin, origin + glam::Vec3::splat(16.0)),
                    index_count,
                    vertex_count,
                },
            );
            stats.sections_rebuilt += 1;
            stats.bytes_uploaded += bytes;
        }
        stats.elapsed = start.elapsed();
        self.total_sections_uploaded += stats.sections_rebuilt as u64;
        self.total_bytes_uploaded += stats.bytes_uploaded;
        stats
    }

    /// Drop meshes for unloaded sections. Missing keys are ignored.
    pub fn remove_batch(&mut self, positions: impl IntoIterator<Item = SectionPos>) -> usize {
        let mut removed = 0;
        for pos in positions {
            if self.entries.remove(&pos).is_some() {
                removed += 1;
            }
        }
        removed
    }

    /// Drop every section whose column is in `chunks` (streaming unload).
    pub fn remove_chunks(&mut self, chunks: impl IntoIterator<Item = ChunkPos>) -> usize {
        let columns: BTreeSet<(i32, i32)> = chunks.into_iter().map(|c| (c.x, c.z)).collect();
        let before = self.entries.len();
        self.entries
            .retain(|key, _| !columns.contains(&(key.x, key.z)));
        before - self.entries.len()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All sections whose AABB intersects `frustum`, in stable key order.
    pub fn visible_sections(&self, frustum: &Frustum) -> Vec<&StoredSection> {
        let mut v: Vec<&StoredSection> = self
            .entries
            .values()
            .filter(|s| frustum.intersects_aabb(&s.aabb))
            .collect();
        v.sort_by_key(|s| (s.key.x, s.key.y, s.key.z));
        v
    }

    /// Total sections (visible or not) currently held.
    pub fn total_sections(&self) -> usize {
        self.entries.len()
    }
}

/// Directional shadow map infrastructure (Phase 5f-1a). Owns a depth texture,
/// comparison sampler, depth-only pipeline, and the light-space matrix. Does
/// NOT modify receiver shaders or the shared camera layout.
pub struct ShadowMap {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    light_view_proj: Mat4,
    enabled: bool,
}

const SHADOW_SIZE: u32 = 1024;
const SHADOW_COVERAGE: f32 = 48.0; // half-extent in world units

impl ShadowMap {
    pub fn new(core: &RendererCore) -> Result<Self, RenderError> {
        let texture = core.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bread-shadow-depth"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = core.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bread-shadow-sampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bread-shadow-uniform"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_layout =
            core.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("bread-shadow-bind-group-layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(64),
                        },
                        count: None,
                    }],
                });
        let bind_group = core.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bread-shadow-bind-group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let shader = core
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bread-shadow-shader"),
                source: wgpu::ShaderSource::Wgsl(crate::shader::SHADOW_WGSL.into()),
            });
        let layout = core
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bread-shadow-layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let pipeline = core
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bread-shadow-pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_shadow"),
                    compilation_options: Default::default(),
                    buffers: &[Some(crate::vertex::vertex_buffer_layout())],
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        Ok(Self {
            _texture: texture,
            view,
            sampler,
            pipeline,
            uniform_buffer,
            bind_group,
            light_view_proj: Mat4::IDENTITY,
            enabled: false,
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    pub fn light_view_proj(&self) -> Mat4 {
        self.light_view_proj
    }
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }
    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }
    pub fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }
    pub fn uniform_buffer(&self) -> &wgpu::Buffer {
        &self.uniform_buffer
    }

    /// Recompute the texel-snapped orthographic light matrix from the sun
    /// direction (towards the light) and camera position. Degenerate or
    /// non-finite sun directions disable shadows safely.
    pub fn update_matrix(&mut self, sun_dir: glam::Vec3, camera_pos: glam::Vec3) {
        if !sun_dir.is_finite() || sun_dir.length_squared() < 1e-6 {
            self.enabled = false;
            return;
        }
        let dir = sun_dir.normalize();
        let texel = (2.0 * SHADOW_COVERAGE) / SHADOW_SIZE as f32;
        let center = (camera_pos / texel).round() * texel;
        let eye = center + dir * 200.0;
        let view = Mat4::look_at_rh(eye, center, glam::Vec3::Y);
        let proj = Mat4::orthographic_rh(
            -SHADOW_COVERAGE,
            SHADOW_COVERAGE,
            -SHADOW_COVERAGE,
            SHADOW_COVERAGE,
            0.1,
            400.0,
        );
        self.light_view_proj = proj * view;
    }
}

/// Per-frame render-pass statistics (diagnostics counters).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameRenderStats {
    pub visible_sections: u32,
    pub culled_sections: u32,
    pub draw_calls: u32,
    pub vertices: u32,
    pub indices: u32,
}

/// The GPU world: mesh store + atlas + shared camera buffer. Owned by the
/// caller (Android app owns one; tests own one).
pub struct RenderWorld {
    pub store: MeshStore,
    pub atlas_texture: Texture2D,
    /// MER/normal data textures sampled by the PBR pipelines.
    pub materials: MaterialResources,
    pub atlas_bind_group: wgpu::BindGroup,
    camera_buffer: wgpu::Buffer,
    lighting_buffer: wgpu::Buffer,
    lighting: WorldLighting,
    camera_bind_group: wgpu::BindGroup,
    clear_color: wgpu::Color,
    opaque_pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    opaque_pbr_pipeline: wgpu::RenderPipeline,
    cutout_pbr_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    ui_icon_pipeline: wgpu::RenderPipeline,
    ui_overlay: UiOverlay,
    ui_buffers: Option<UiBuffers>,
    ui_icon_buffers: Option<UiIconBuffers>,
    item_buffers: Option<MeshBuffers>,
    entity_buffers: Option<MeshBuffers>,
    animator: Option<AtlasAnimator>,
    shadow: ShadowMap,
    shadow_matrix_buffer: wgpu::Buffer,
}

struct UiBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

struct UiIconBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

impl RenderWorld {
    /// Upload the atlas with neutral PBR data and create the shared camera
    /// buffer. Blocks marked `pbr` render with a matte rough dielectric.
    pub fn new(
        core: &RendererCore,
        atlas: &AtlasImage,
        clear_color: wgpu::Color,
    ) -> Result<Self, RenderError> {
        Self::new_with_pbr(core, atlas, None, None, clear_color)
    }

    /// Upload an atlas plus MER/normal data atlases (same UV rects as the
    /// albedo atlas). `None` binds neutral 1×1 data textures.
    pub fn new_with_pbr(
        core: &RendererCore,
        atlas: &AtlasImage,
        mer_atlas: Option<&AtlasImage>,
        normal_atlas: Option<&AtlasImage>,
        clear_color: wgpu::Color,
    ) -> Result<Self, RenderError> {
        let atlas_texture = Texture2D::from_atlas(&core.device, &core.queue, "bread-atlas", atlas)?;
        let materials = MaterialResources::new(core, mer_atlas, normal_atlas)?;
        let atlas_bind_group = core.materials.atlas_bind_group(
            &core.device,
            &atlas_texture,
            &materials.mer,
            &materials.normal,
        );
        let camera_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bread-camera-uniform"),
            size: std::mem::size_of::<crate::material::CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let lighting = WorldLighting::default();
        let lighting_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bread-lighting-uniform"),
            size: std::mem::size_of::<crate::lighting::LightingUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        core.queue.write_buffer(
            &lighting_buffer,
            0,
            bytemuck::bytes_of(&lighting.to_uniform()),
        );
        let shadow = ShadowMap::new(core)?;
        let shadow_matrix_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bread-shadow-matrix"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind_group = core.materials.camera_bind_group(
            &core.device,
            &camera_buffer,
            &lighting_buffer,
            shadow.view(),
            shadow.sampler(),
            &shadow_matrix_buffer,
        );
        let opaque_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_OPAQUE)
            .expect("opaque material is always registered")
            .clone();
        let cutout_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_CUTOUT)
            .expect("cutout material is always registered")
            .clone();
        let opaque_pbr_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_PBR_OPAQUE)
            .expect("PBR opaque material is always registered")
            .clone();
        let cutout_pbr_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_PBR_CUTOUT)
            .expect("PBR cutout material is always registered")
            .clone();
        let translucent_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_TRANSLUCENT)
            .expect("translucent material is always registered")
            .clone();
        let sky_pipeline = core
            .materials
            .pipeline(crate::material::MATERIAL_SKY)
            .expect("sky material is always registered")
            .clone();
        let ui_shader = core
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bread-ui-shader"),
                source: wgpu::ShaderSource::Wgsl(UI_WGSL.into()),
            });
        let ui_layout = core
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bread-ui-pipeline-layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
        let ui_pipeline = core
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bread-ui-pipeline"),
                layout: Some(&ui_layout),
                vertex: wgpu::VertexState {
                    module: &ui_shader,
                    entry_point: Some("vs_ui"),
                    compilation_options: Default::default(),
                    buffers: &[Some(ui_vertex_layout())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &ui_shader,
                    entry_point: Some("fs_ui"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: core.color_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        let ui_icon_shader = core
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bread-ui-icon-shader"),
                source: wgpu::ShaderSource::Wgsl(UI_ICON_WGSL.into()),
            });
        let ui_icon_layout = core
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bread-ui-icon-pipeline-layout"),
                bind_group_layouts: &[Some(&core.materials.atlas_layout)],
                immediate_size: 0,
            });
        let ui_icon_pipeline =
            core.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("bread-ui-icon-pipeline"),
                    layout: Some(&ui_icon_layout),
                    vertex: wgpu::VertexState {
                        module: &ui_icon_shader,
                        entry_point: Some("vs_ui_icon"),
                        compilation_options: Default::default(),
                        buffers: &[Some(icon_vertex_layout())],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &ui_icon_shader,
                        entry_point: Some("fs_ui_icon"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: core.color_format,
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                });
        Ok(Self {
            store: MeshStore::new(),
            atlas_texture,
            materials,
            atlas_bind_group,
            camera_buffer,
            lighting_buffer,
            lighting,
            camera_bind_group,
            clear_color,
            opaque_pipeline,
            cutout_pipeline,
            opaque_pbr_pipeline,
            cutout_pbr_pipeline,
            translucent_pipeline,
            sky_pipeline,
            ui_pipeline,
            ui_icon_pipeline,
            ui_overlay: UiOverlay::new(),
            ui_buffers: None,
            ui_icon_buffers: None,
            item_buffers: None,
            entity_buffers: None,
            animator: None,
            shadow,
            shadow_matrix_buffer,
        })
    }

    /// Enable/disable shadow receiving (default off preserves prior output).
    pub fn set_shadows_enabled(&mut self, enabled: bool) {
        self.shadow.set_enabled(enabled);
    }

    pub fn shadows_enabled(&self) -> bool {
        self.shadow.is_enabled()
    }

    /// Write the camera uniform for this frame.
    pub fn set_camera(&self, core: &RendererCore, view_projection: Mat4) {
        // Camera world position = inverse(view_proj) applied to the origin.
        let inverse = view_projection.inverse();
        let eye = inverse * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
        let eye = eye.truncate() / eye.w;
        core.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::bytes_of(&crate::material::CameraUniform {
                view_proj: view_projection.to_cols_array_2d(),
                inv_view_proj: inverse.to_cols_array_2d(),
                camera_pos: [eye.x, eye.y, eye.z, 1.0],
            }),
        );
    }

    /// Update world lighting. Writes the uniform only when the value
    /// actually changed (no redundant uploads, no pipeline rebuilds).
    pub fn set_lighting(&mut self, core: &RendererCore, lighting: WorldLighting) {
        if self.lighting == lighting {
            return;
        }
        core.queue.write_buffer(
            &self.lighting_buffer,
            0,
            bytemuck::bytes_of(&lighting.to_uniform()),
        );
        self.lighting = lighting;
    }

    /// Current world lighting.
    pub fn lighting(&self) -> WorldLighting {
        self.lighting
    }

    /// Enable block-texture animation. Pixels are captured from the atlas at
    /// call time; no atlas or mesh is retained beyond the frame sources.
    pub fn set_animations(&mut self, catalog: AnimationCatalog) {
        self.animator = Some(AtlasAnimator::new(catalog));
    }

    /// Replace the animation catalog on a live atlas (resource reload).
    ///
    /// Unlike [`Self::set_animations`], the first update after replacement
    /// re-uploads every clip, so pixels/tile mappings from the previous
    /// catalog cannot survive the reload even when the visual state matches.
    pub fn replace_animations(&mut self, catalog: AnimationCatalog) {
        self.animator = Some(AtlasAnimator::replacing(catalog));
    }

    /// Advance texture animation to `tick`, uploading only changed frames.
    pub fn advance_animation(
        &mut self,
        core: &RendererCore,
        tick: u64,
    ) -> Result<u64, RenderError> {
        Ok(self
            .advance_animation_with_stats(core, tick)?
            .uploaded_bytes)
    }

    /// Advance texture animation and report upload/cost diagnostics.
    pub fn advance_animation_with_stats(
        &mut self,
        core: &RendererCore,
        tick: u64,
    ) -> Result<AnimationStats, RenderError> {
        match self.animator.as_mut() {
            Some(animator) => {
                animator.advance_to_tick_with_stats(core, &mut self.atlas_texture, tick)
            }
            None => Ok(AnimationStats::default()),
        }
    }

    /// Upload re-meshed sections into the store.
    pub fn replace_meshes(
        &mut self,
        core: &RendererCore,
        updates: Vec<(SectionPos, SectionMeshes)>,
    ) -> MeshStoreUpdate {
        self.store.replace_batch(&core.device, updates)
    }

    /// Drop GPU meshes for sections whose chunks were unloaded.
    pub fn remove_meshes(&mut self, positions: impl IntoIterator<Item = SectionPos>) -> usize {
        self.store.remove_batch(positions)
    }

    /// Drop every GPU section in the unloaded chunk columns.
    pub fn remove_chunks(&mut self, chunks: impl IntoIterator<Item = ChunkPos>) -> usize {
        self.store.remove_chunks(chunks)
    }

    /// Replace the 2D HUD overlay. Unchanged overlays are not re-uploaded.
    pub fn set_ui(&mut self, core: &RendererCore, overlay: UiOverlay) {
        self.ui_overlay = overlay;
        use wgpu::util::{BufferInitDescriptor, DeviceExt};
        let (vertices, indices) = self.ui_overlay.vertices();
        if vertices.is_empty() {
            self.ui_buffers = None;
        } else {
            let vertex = core.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("bread-ui-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let index = core.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("bread-ui-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            self.ui_buffers = Some(UiBuffers {
                vertex,
                index,
                index_count: indices.len() as u32,
            });
        }
        let (vertices, indices) = self.ui_overlay.icon_vertices();
        if vertices.is_empty() {
            self.ui_icon_buffers = None;
        } else {
            let vertex = core.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("bread-ui-icon-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let index = core.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("bread-ui-icon-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            self.ui_icon_buffers = Some(UiIconBuffers {
                vertex,
                index,
                index_count: indices.len() as u32,
            });
        }
    }

    pub fn ui_overlay(&self) -> &UiOverlay {
        &self.ui_overlay
    }

    /// Upload entity boxes for this frame.
    pub fn set_entities(&mut self, core: &RendererCore, mesh: crate::mesh::Mesh) {
        use wgpu::util::{BufferInitDescriptor, DeviceExt};
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            self.entity_buffers = None;
            return;
        }
        let vertex = core.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-entity-vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index = core.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-entity-indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.entity_buffers = Some(MeshBuffers {
            vertex_buffer: vertex,
            index_buffer: index,
            index_count: mesh.indices.len() as u32,
        });
    }

    /// Upload dropped-item cubes for this frame.
    pub fn set_items(&mut self, core: &RendererCore, mesh: crate::mesh::Mesh) {
        use wgpu::util::{BufferInitDescriptor, DeviceExt};
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            self.item_buffers = None;
            return;
        }
        let vertex = core.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-item-vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index = core.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-item-indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.item_buffers = Some(MeshBuffers {
            vertex_buffer: vertex,
            index_buffer: index,
            index_count: mesh.indices.len() as u32,
        });
    }

    /// Render the world into a fresh RGBA8 texture (golden tests).
    pub fn render_to_texture(
        &self,
        core: &RendererCore,
        view_projection: Mat4,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let texture = core.device.create_texture(&wgpu::TextureDescriptor {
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
        let depth = create_depth(&core.device, width, height);
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let mut stats = FrameRenderStats::default();
        let mut encoder = core
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bread-golden-encoder"),
            });
        let frustum = Frustum::from_view_projection(view_projection);
        let visible = self.store.visible_sections(&frustum);
        let lvp = compute_light_matrix(
            self.lighting.sun.direction,
            camera_eye_from_vp(view_projection),
        );
        let m = lvp.unwrap_or(Mat4::ZERO);
        let mut arr = m.to_cols_array();
        arr[15] = if self.shadows_enabled() && lvp.is_some() {
            1.0
        } else {
            0.0
        };
        core.queue
            .write_buffer(&self.shadow_matrix_buffer, 0, bytemuck::cast_slice(&arr));
        if self.shadows_enabled() {
            if let Some(l) = lvp {
                draw_shadow_pass(core, &mut encoder, &self.shadow, l, &visible, &mut stats);
            }
        }
        draw_store(
            &mut encoder,
            &view,
            &depth_view,
            self,
            &frustum,
            camera_eye_from_vp(view_projection),
            &mut stats,
        );

        // COPY_BYTES_PER_ROW_ALIGNMENT = 256 for buffer copies.
        let padded = (width * 4 + 255) & !255;
        let buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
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
        core.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        core.device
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

/// Recover the camera world position from a view-projection matrix.
///
/// For BREAD's standard right-handed perspective (glam `perspective_rh`), the
/// projection maps the view origin to `(0,0,−1,0)`, so the camera centre is
/// `VP⁻¹ · (0,0,−1,0)` dehomogenised. This is exact for perspective; callers
/// must use the same VP that is bound for rendering.
fn camera_eye_from_vp(vp: Mat4) -> glam::Vec3 {
    let e = vp.inverse() * glam::Vec4::new(0.0, 0.0, -1.0, 0.0);
    if e.w.abs() > 1e-9 {
        e.truncate() / e.w
    } else {
        glam::Vec3::ZERO
    }
}

/// Deterministic back-to-front order for translucent sections: farthest
/// section-center first, ties broken by ascending section key.
fn sort_translucent<'a>(
    sections: &[&'a StoredSection],
    camera_pos: glam::Vec3,
) -> Vec<&'a StoredSection> {
    let mut v: Vec<&StoredSection> = sections
        .iter()
        .filter(|s| s.translucent.is_some())
        .copied()
        .collect();
    v.sort_by(|a, b| {
        let da = ((a.aabb.min + a.aabb.max) * 0.5 - camera_pos).length_squared();
        let db = ((b.aabb.min + b.aabb.max) * 0.5 - camera_pos).length_squared();
        db.partial_cmp(&da)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.key.cmp(&b.key))
    });
    v
}

/// Compute the deterministic, texel-snapped orthographic light matrix. Returns
/// `None` for degenerate/non-finite sun directions (shadows disabled).
fn compute_light_matrix(sun_dir: glam::Vec3, camera_pos: glam::Vec3) -> Option<Mat4> {
    if !sun_dir.is_finite() || sun_dir.length_squared() < 1e-6 {
        return None;
    }
    let dir = sun_dir.normalize();
    let texel = (2.0 * SHADOW_COVERAGE) / SHADOW_SIZE as f32;
    let center = (camera_pos / texel).round() * texel;
    let eye = center + dir * 200.0;
    let view = Mat4::look_at_rh(eye, center, glam::Vec3::Y);
    let proj = Mat4::orthographic_rh(
        -SHADOW_COVERAGE,
        SHADOW_COVERAGE,
        -SHADOW_COVERAGE,
        SHADOW_COVERAGE,
        0.1,
        400.0,
    );
    Some(proj * view)
}

/// Depth-only shadow pass: render opaque+cutout casters into the shadow map.
fn draw_shadow_pass(
    core: &RendererCore,
    encoder: &mut wgpu::CommandEncoder,
    shadow: &ShadowMap,
    light_vp: Mat4,
    visible: &[&StoredSection],
    stats: &mut FrameRenderStats,
) {
    if !shadow.is_enabled() {
        return;
    }
    core.queue.write_buffer(
        shadow.uniform_buffer(),
        0,
        bytemuck::cast_slice(&light_vp.to_cols_array()),
    );
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bread-shadow-pass"),
        color_attachments: &[],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: shadow.view(),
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
    pass.set_pipeline(shadow.pipeline());
    pass.set_bind_group(0, shadow.bind_group(), &[]);
    for section in visible {
        if let Some(b) = section.opaque.as_ref() {
            pass.set_vertex_buffer(0, b.vertex_buffer.slice(..));
            pass.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..b.index_count, 0, 0..1);
            stats.draw_calls += 1;
        }
        if let Some(b) = section.cutout.as_ref() {
            pass.set_vertex_buffer(0, b.vertex_buffer.slice(..));
            pass.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..b.index_count, 0, 0..1);
            stats.draw_calls += 1;
        }
    }
}

/// Record one render pass drawing every visible section (opaque first, then
/// cutout).
fn draw_store(
    encoder: &mut wgpu::CommandEncoder,
    color_view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
    world: &RenderWorld,
    frustum: &Frustum,
    camera_pos: glam::Vec3,
    stats: &mut FrameRenderStats,
) {
    let visible = world.store.visible_sections(frustum);
    stats.visible_sections = visible.len() as u32;
    stats.culled_sections = (world.store.total_sections() - visible.len()) as u32;

    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bread-world-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(world.clear_color),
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

    // Opaque pass first, then cutout (inside one render pass; cutout needs
    // depth-tested coverage, blended translucent will be a separate pass in Phase 5).
    // Draw order: all opaque (classic then PBR), then all cutout, then sky.
    for section in &visible {
        let Some(buffers) = section.opaque.as_ref() else {
            continue;
        };
        pass.set_pipeline(&world.opaque_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..buffers.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += buffers.index_count;
    }
    for section in &visible {
        let Some(buffers) = section.opaque_pbr.as_ref() else {
            continue;
        };
        pass.set_pipeline(&world.opaque_pbr_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..buffers.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += buffers.index_count;
    }
    for section in &visible {
        let Some(buffers) = section.cutout.as_ref() else {
            continue;
        };
        pass.set_pipeline(&world.cutout_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..buffers.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += buffers.index_count;
    }
    for section in &visible {
        let Some(buffers) = section.cutout_pbr.as_ref() else {
            continue;
        };
        pass.set_pipeline(&world.cutout_pbr_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..buffers.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += buffers.index_count;
    }
    // Sky last: depth-equal against the cleared far plane means only
    // background pixels are shaded. It uses no world state and is never fogged.
    if world.lighting.sky.enabled {
        pass.set_pipeline(&world.sky_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.draw(0..3, 0..1);
        stats.draw_calls += 1;
    }

    // Translucent pass: back-to-front by section-center distance (deterministic
    // tie-break by section key). Depth-tested against opaque, no depth write.
    for section in sort_translucent(&visible, camera_pos) {
        let Some(buffers) = section.translucent.as_ref() else {
            continue;
        };
        pass.set_pipeline(&world.translucent_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, buffers.vertex_buffer.slice(..));
        pass.set_index_buffer(buffers.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..buffers.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += buffers.index_count;
    }

    // Dropped item cubes (opaque, depth-tested).
    if let Some(items) = world.item_buffers.as_ref() {
        pass.set_pipeline(&world.opaque_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, items.vertex_buffer.slice(..));
        pass.set_index_buffer(items.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..items.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += items.index_count;
    }

    // Entity boxes (opaque, depth-tested).
    if let Some(entities) = world.entity_buffers.as_ref() {
        pass.set_pipeline(&world.opaque_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_bind_group(1, &world.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, entities.vertex_buffer.slice(..));
        pass.set_index_buffer(entities.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..entities.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += entities.index_count;
    }

    // HUD last: depth-independent, alpha-blended over the scene.
    if let Some(ui) = world.ui_buffers.as_ref() {
        pass.set_pipeline(&world.ui_pipeline);
        pass.set_vertex_buffer(0, ui.vertex.slice(..));
        pass.set_index_buffer(ui.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..ui.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += ui.index_count;
    }
    if let Some(icons) = world.ui_icon_buffers.as_ref() {
        pass.set_pipeline(&world.ui_icon_pipeline);
        pass.set_bind_group(0, &world.atlas_bind_group, &[]);
        pass.set_vertex_buffer(0, icons.vertex.slice(..));
        pass.set_index_buffer(icons.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..icons.index_count, 0, 0..1);
        stats.draw_calls += 1;
        stats.indices += icons.index_count;
    }

    // Vertices: count once per section with any visible geometry.
    stats.vertices = visible
        .iter()
        .filter(|s| {
            s.opaque.is_some()
                || s.cutout.is_some()
                || s.opaque_pbr.is_some()
                || s.cutout_pbr.is_some()
        })
        .map(|s| s.vertex_count)
        .sum();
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

    /// Render one frame of the given world. Returns false when the frame was
    /// skipped (timeout/occlusion/loss) so callers can yield the thread.
    pub fn render_frame(
        &mut self,
        core: &RendererCore,
        world: &RenderWorld,
        view_projection: Mat4,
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
        let frustum = Frustum::from_view_projection(view_projection);
        let mut stats = FrameRenderStats::default();
        let visible = world.store.visible_sections(&frustum);
        let lvp = compute_light_matrix(
            world.lighting.sun.direction,
            camera_eye_from_vp(view_projection),
        );
        let m = lvp.unwrap_or(Mat4::ZERO);
        let mut arr = m.to_cols_array();
        arr[15] = if world.shadows_enabled() && lvp.is_some() {
            1.0
        } else {
            0.0
        };
        core.queue
            .write_buffer(&world.shadow_matrix_buffer, 0, bytemuck::cast_slice(&arr));
        if world.shadows_enabled() {
            if let Some(l) = lvp {
                draw_shadow_pass(core, &mut encoder, &world.shadow, l, &visible, &mut stats);
            }
        }
        draw_store(
            &mut encoder,
            &view,
            &self.depth_view,
            world,
            &frustum,
            camera_eye_from_vp(view_projection),
            &mut stats,
        );
        diagnostics.tick_with_world_stats(frame_start, stats);
        core.queue.submit(Some(encoder.finish()));
        core.queue.present(frame);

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
    last_world_stats: FrameRenderStats,
}

impl FrameDiagnostics {
    pub fn new() -> Self {
        Self {
            frame: 0,
            report_window_start: None,
            frames_in_window: 0,
            frame_ms_ema: 16.7,
            last_world_stats: FrameRenderStats::default(),
        }
    }

    /// Account one completed frame with world stats from the draw pass.
    pub fn tick_with_world_stats(&mut self, frame_start: Instant, world: FrameRenderStats) {
        self.frame += 1;
        let frame_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.frame_ms_ema = self.frame_ms_ema * 0.95 + frame_ms * 0.05;
        self.frames_in_window += 1;
        self.last_world_stats = world;
        if self.report_window_start.is_none() {
            self.report_window_start = Some(Instant::now());
        }
    }

    /// Account one completed frame.
    pub fn tick(&mut self, frame_start: Instant) {
        self.tick_with_world_stats(frame_start, self.last_world_stats);
    }

    /// Returns `Some((frame, fps, avg_frame_ms, world_stats))` roughly once per second.
    pub fn one_second_report(&mut self) -> Option<(u64, f64, f64, FrameRenderStats)> {
        let start = self.report_window_start?;
        let window = start.elapsed();
        if window.as_secs_f64() < 1.0 {
            return None;
        }
        let fps = self.frames_in_window as f64 / window.as_secs_f64();
        let report = (self.frame, fps, self.frame_ms_ema, self.last_world_stats);
        self.report_window_start = Some(Instant::now());
        self.frames_in_window = 0;
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn dummy_section(key: SectionPos) -> StoredSection {
        let origin = Vec3::new(
            (key.x * 16) as f32,
            (key.y * 16) as f32,
            (key.z * 16) as f32,
        );
        StoredSection {
            key,
            opaque: None,
            cutout: None,
            opaque_pbr: None,
            cutout_pbr: None,
            translucent: None,
            aabb: Aabb::new(origin, origin + Vec3::splat(16.0)),
            index_count: 0,
            vertex_count: 0,
        }
    }

    #[test]
    fn remove_chunks_drops_all_sections_in_those_columns() {
        let mut store = MeshStore::new();
        for key in [
            SectionPos::new(0, 0, 0),
            SectionPos::new(0, 1, 0),
            SectionPos::new(1, 0, 0),
            SectionPos::new(1, 5, 2),
        ] {
            store.entries.insert(key, dummy_section(key));
        }
        assert_eq!(
            store.remove_chunks([bread_core::grid::ChunkPos::new(0, 0)]),
            2
        );
        assert_eq!(store.len(), 2);
        assert_eq!(
            store.remove_chunks([bread_core::grid::ChunkPos::new(9, 9)]),
            0
        );
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn remove_batch_drops_only_named_sections() {
        let mut store = MeshStore::new();
        for x in 0..2 {
            let key = SectionPos::new(x, 0, 0);
            store.entries.insert(key, dummy_section(key));
        }
        assert_eq!(store.len(), 2);
        assert_eq!(store.remove_batch([SectionPos::new(0, 0, 0)]), 1);
        assert_eq!(store.len(), 1);
        assert_eq!(store.remove_batch([SectionPos::new(9, 0, 0)]), 0);
        assert_eq!(store.len(), 1);
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use bread_resources::AtlasImage;
    use std::collections::BTreeMap;

    fn tiny_atlas() -> AtlasImage {
        AtlasImage {
            levels: vec![(1, 1, vec![0, 0, 0, 255])],
            tiles: BTreeMap::new(),
            warnings: Vec::new(),
            width: 1,
            height: 1,
        }
    }

    #[test]
    fn set_ui_uploads_each_changed_overlay() {
        let core = RendererCore::headless().expect("headless vulkan");
        let atlas = tiny_atlas();
        let mut world = RenderWorld::new(&core, &atlas, wgpu::Color::BLACK).unwrap();
        let mut first = UiOverlay::new();
        first.rect([0.0, 0.0], [0.1, 0.1], [1.0, 0.0, 0.0, 1.0]);
        world.set_ui(&core, first);
        assert_eq!(world.ui_overlay().rects().len(), 1);
        let mut second = UiOverlay::new();
        second.rect([0.0, 0.0], [0.1, 0.1], [1.0, 0.0, 0.0, 1.0]);
        second.rect([0.2, 0.2], [0.3, 0.3], [0.0, 1.0, 0.0, 1.0]);
        world.set_ui(&core, second);
        assert_eq!(world.ui_overlay().rects().len(), 2);
    }
}

#[cfg(test)]
mod translucent_sort_tests {
    use super::*;
    use glam::Vec3;
    use wgpu::util::DeviceExt;

    fn section(core: &RendererCore, key: SectionPos) -> StoredSection {
        let dev = &core.device;
        let v = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::VERTEX,
        });
        let i = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::INDEX,
        });
        let origin = Vec3::new(
            (key.x * 16) as f32,
            (key.y * 16) as f32,
            (key.z * 16) as f32,
        );
        StoredSection {
            key,
            opaque: None,
            cutout: None,
            opaque_pbr: None,
            cutout_pbr: None,
            translucent: Some(MeshBuffers {
                vertex_buffer: v,
                index_buffer: i,
                index_count: 0,
            }),
            aabb: Aabb::new(origin, origin + Vec3::splat(16.0)),
            index_count: 0,
            vertex_count: 0,
        }
    }

    #[test]
    fn translucent_sections_sort_far_to_near_deterministically() {
        let core = RendererCore::headless().expect("headless vulkan");
        let a = section(&core, SectionPos::new(0, 0, 0));
        let b = section(&core, SectionPos::new(5, 0, 0));
        let vis: Vec<&StoredSection> = vec![&a, &b];
        let cam = Vec3::ZERO;
        let order: Vec<SectionPos> = sort_translucent(&vis, cam).iter().map(|s| s.key).collect();
        assert_eq!(
            order,
            vec![SectionPos::new(5, 0, 0), SectionPos::new(0, 0, 0)]
        );
        // Deterministic across repeated calls.
        let order2: Vec<SectionPos> = sort_translucent(&vis, cam).iter().map(|s| s.key).collect();
        assert_eq!(order, order2);
    }
}

#[cfg(test)]
mod camera_eye_tests {
    use super::*;
    use crate::PerspectiveCamera;
    use glam::Vec3;

    fn vp(eye: Vec3, dir: Vec3) -> Mat4 {
        PerspectiveCamera::look_at(eye, eye + dir, 45.0_f32.to_radians(), 1.0, 0.1, 200.0)
            .unwrap()
            .view_projection()
    }

    #[test]
    fn recovers_eye_for_translation_and_rotation() {
        let eye = Vec3::new(3.0, 4.0, 5.0);
        for dir in [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.3, -0.2, 0.9).normalize(),
        ] {
            let got = camera_eye_from_vp(vp(eye, dir));
            assert!(
                (got - eye).length() < 1e-3,
                "rot {dir:?}: {got:?} != {eye:?}"
            );
        }
        let eye2 = Vec3::new(-10.0, 2.0, 7.0);
        let got2 = camera_eye_from_vp(vp(eye2, Vec3::new(0.0, 0.0, -1.0)));
        assert!((got2 - eye2).length() < 1e-3, "{got2:?} != {eye2:?}");
    }

    #[test]
    fn sorting_uses_camera_eye_and_is_deterministic() {
        let core = RendererCore::headless().expect("headless vulkan");
        let mk = |key: SectionPos| -> StoredSection {
            let dev = &core.device;
            use wgpu::util::DeviceExt;
            let v = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: &[0u8; 4],
                usage: wgpu::BufferUsages::VERTEX,
            });
            let i = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: &[0u8; 4],
                usage: wgpu::BufferUsages::INDEX,
            });
            let o = Vec3::new((key.x * 16) as f32, 0.0, (key.z * 16) as f32);
            StoredSection {
                key,
                opaque: None,
                cutout: None,
                opaque_pbr: None,
                cutout_pbr: None,
                translucent: Some(MeshBuffers {
                    vertex_buffer: v,
                    index_buffer: i,
                    index_count: 0,
                }),
                aabb: Aabb::new(o, o + Vec3::splat(16.0)),
                index_count: 0,
                vertex_count: 0,
            }
        };
        let near = mk(SectionPos::new(0, 0, 0));
        let far = mk(SectionPos::new(6, 0, 0));
        let vis: Vec<&StoredSection> = vec![&near, &far];
        // Camera near the origin looking +X: far (x=6) is farther -> drawn first.
        let cam_eye = camera_eye_from_vp(vp(Vec3::new(-4.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)));
        let order: Vec<SectionPos> = sort_translucent(&vis, cam_eye)
            .iter()
            .map(|s| s.key)
            .collect();
        assert_eq!(
            order,
            vec![SectionPos::new(6, 0, 0), SectionPos::new(0, 0, 0)]
        );
        let order2: Vec<SectionPos> = sort_translucent(&vis, cam_eye)
            .iter()
            .map(|s| s.key)
            .collect();
        assert_eq!(order, order2);
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn light_matrix_is_deterministic() {
        let a = compute_light_matrix(Vec3::new(0.3, 0.8, 0.2), Vec3::new(1.0, 2.0, 3.0)).unwrap();
        let b = compute_light_matrix(Vec3::new(0.3, 0.8, 0.2), Vec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(a.to_cols_array(), b.to_cols_array());
    }

    #[test]
    fn degenerate_sun_disables() {
        assert!(compute_light_matrix(Vec3::ZERO, Vec3::ZERO).is_none());
        assert!(compute_light_matrix(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ZERO).is_none());
        assert!(compute_light_matrix(Vec3::new(0.0, 1e-9, 0.0), Vec3::ZERO).is_none());
    }

    #[test]
    fn texel_snapping_stabilizes_small_moves() {
        // Two camera positions within one shadow texel -> identical matrix.
        let texel = (2.0 * SHADOW_COVERAGE) / SHADOW_SIZE as f32;
        let sun = Vec3::new(0.3, 0.8, 0.2);
        // Start near the centre of a texel so a small move stays in it.
        let p0 = Vec3::new(texel * 53.5, 3.0, texel * 53.5);
        let p1 = p0 + Vec3::new(texel * 0.4, 0.0, 0.0);
        let m0 = compute_light_matrix(sun, p0).unwrap();
        let m1 = compute_light_matrix(sun, p1).unwrap();
        assert_eq!(m0.to_cols_array(), m1.to_cols_array());
        // Crossing a texel boundary changes the matrix.
        let p2 = p0 + Vec3::new(texel * 2.0, 0.0, 0.0);
        let m2 = compute_light_matrix(sun, p2).unwrap();
        assert_ne!(m0.to_cols_array(), m2.to_cols_array());
    }

    #[test]
    fn coverage_clips_outside_points() {
        let center = Vec3::new(2.0, 3.0, 4.0);
        let m = compute_light_matrix(Vec3::new(0.3, 0.8, 0.2), center).unwrap();
        // A point well outside coverage maps beyond the [-1,1] light-space XY.
        let outside = m.transform_point3(center + Vec3::new(200.0, 0.0, 0.0));
        assert!(
            outside.x.abs() > 1.0 || outside.y.abs() > 1.0,
            "{outside:?}"
        );
    }
}
