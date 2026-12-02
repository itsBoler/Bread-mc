//! Material system: pipeline registry keyed by name.
//!
//! Two material paths ship now (both consume the same vertex layout, camera
//! uniform and atlas — only fragment behavior and pipeline state differ):
//!
//! - [`MATERIAL_OPAQUE`] — opaque geometry (blocks). Depth-tested,
//!   depth-writing, backface-culled.
//! - [`MATERIAL_CUTOUT`] — alpha-cutout geometry (foliage, glass-ish
//!   geometry with binary coverage). Same depth behavior; fragments below the
//!   coverage threshold are discarded, never blended.
//!
//! Translucent/blended materials are deliberately absent until the
//! transparency phase, so nothing "mostly works" by accident.
//!
//! Pipeline creation is all-or-nothing at startup: every registered material
//! is built up front, so a broken shader or layout fails fast at init, not
//! mid-frame.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

use crate::error::RenderError;
use crate::shader::TEXTURED_WGSL;
use crate::vertex::vertex_buffer_layout;

pub const MATERIAL_OPAQUE: &str = "opaque-textured";
pub const MATERIAL_CUTOUT: &str = "alpha-cutout";
/// PBR-shaded opaque geometry (samples MER + normal in addition to albedo).
pub const MATERIAL_PBR_OPAQUE: &str = "pbr-opaque";
/// PBR-shaded alpha-cutout geometry.
pub const MATERIAL_PBR_CUTOUT: &str = "pbr-cutout";
/// Gradient sky (fullscreen triangle, no vertex buffer, no depth write).
pub const MATERIAL_SKY: &str = "sky";
/// Straight-alpha translucent geometry (blended, no depth write).
pub const MATERIAL_TRANSLUCENT: &str = "translucent";

/// Camera uniform block. `view_proj` transforms world → clip; `camera_pos`
/// is the world-space eye needed by the PBR shading model's view vector.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    /// Inverse view-projection, used by the sky pass to reconstruct rays.
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
}

/// Registry of material pipelines + the shared bind group layouts.
pub struct MaterialSystem {
    pub camera_layout: wgpu::BindGroupLayout,
    pub atlas_layout: wgpu::BindGroupLayout,
    pipelines: HashMap<&'static str, wgpu::RenderPipeline>,
}

impl MaterialSystem {
    /// Build all pipelines for the given color target format.
    pub fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
    ) -> Result<Self, RenderError> {
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bread-scene-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    // The PBR fragment shader needs the eye position.
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<CameraUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    // World lighting is uniform data: no shader variants.
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<
                            crate::lighting::LightingUniform,
                        >() as u64),
                    },
                    count: None,
                },
                // Shadow map (depth texture) + comparison sampler + light matrix.
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
            ],
        });

        let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bread-atlas-layout"),
            entries: &[
                // 0 albedo, 1 shared sampler, 2 MER data, 3 normal data.
                // Classic pipelines ignore 2/3; the layout is shared so one
                // bind group serves every material.
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2),
                texture_entry(3),
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bread-textured-pipeline-layout"),
            bind_group_layouts: &[Some(&atlas_layout), Some(&camera_layout)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bread-textured-shader"),
            source: wgpu::ShaderSource::Wgsl(TEXTURED_WGSL.into()),
        });

        let make = |label: &'static str,
                    fragment_entry: &str|
         -> Result<wgpu::RenderPipeline, RenderError> {
            Ok(
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(vertex_buffer_layout())],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment_entry),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: color_format,
                            blend: Some(wgpu::BlendState::REPLACE),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth24Plus,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                }),
            )
        };

        let make_sky = || -> Result<wgpu::RenderPipeline, RenderError> {
            Ok(
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("bread-material-sky"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_sky"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_sky"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: color_format,
                            blend: Some(wgpu::BlendState::REPLACE),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: None,
                        ..Default::default()
                    },
                    // Drawn before world geometry; the pass has a depth
                    // attachment, so the pipeline must declare the same
                    // format, but sky never writes or tests depth.
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth24Plus,
                        depth_write_enabled: Some(false),
                        // Drawn last: only pixels still at the cleared depth
                        // (1.0) are sky, so geometry occludes sky shading.
                        depth_compare: Some(wgpu::CompareFunction::Equal),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                }),
            )
        };

        let make_translucent = || -> Result<wgpu::RenderPipeline, RenderError> {
            Ok(
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("bread-material-translucent"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(vertex_buffer_layout())],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_translucent"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: color_format,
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
                        format: wgpu::TextureFormat::Depth24Plus,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                }),
            )
        };

        let mut pipelines = HashMap::new();
        pipelines.insert(MATERIAL_OPAQUE, make("bread-material-opaque", "fs_opaque")?);
        pipelines.insert(MATERIAL_CUTOUT, make("bread-material-cutout", "fs_cutout")?);
        pipelines.insert(
            MATERIAL_PBR_OPAQUE,
            make("bread-material-pbr-opaque", "fs_opaque_pbr")?,
        );
        pipelines.insert(
            MATERIAL_PBR_CUTOUT,
            make("bread-material-pbr-cutout", "fs_cutout_pbr")?,
        );
        pipelines.insert(MATERIAL_SKY, make_sky()?);
        pipelines.insert(MATERIAL_TRANSLUCENT, make_translucent()?);

        Ok(Self {
            camera_layout,
            atlas_layout,
            pipelines,
        })
    }

    /// Bind group for the camera + lighting uniforms (created once per scene;
    /// buffer contents may change without rebuilding it).
    pub fn camera_bind_group(
        &self,
        device: &wgpu::Device,
        camera: &wgpu::Buffer,
        lighting: &wgpu::Buffer,
        shadow_view: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
        shadow_matrix: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bread-scene-bg"),
            layout: &self.camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lighting.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: shadow_matrix.as_entire_binding(),
                },
            ],
        })
    }

    /// Bind group for albedo + MER + normal textures (shared across draws).
    pub fn atlas_bind_group(
        &self,
        device: &wgpu::Device,
        albedo: &crate::texture::Texture2D,
        mer: &crate::texture::Texture2D,
        normal: &crate::texture::Texture2D,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bread-atlas-bg"),
            layout: &self.atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&albedo.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&albedo.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&mer.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&normal.view),
                },
            ],
        })
    }

    /// The pipeline for a material name, if registered.
    pub fn pipeline(&self, name: &str) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(name)
    }
}

#[cfg(test)]
mod tests {
    // Pipeline creation requires a device; see integration test
    // `golden_cube.rs` for the end-to-end check with lavapipe.
    use super::*;

    #[test]
    fn material_names_are_stable() {
        assert_eq!(MATERIAL_OPAQUE, "opaque-textured");
        assert_eq!(MATERIAL_CUTOUT, "alpha-cutout");
        assert_eq!(MATERIAL_PBR_OPAQUE, "pbr-opaque");
        assert_eq!(MATERIAL_PBR_CUTOUT, "pbr-cutout");
        assert_eq!(MATERIAL_SKY, "sky");
    }
}
