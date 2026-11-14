//! Scene definitions and GPU scene uploads.
//!
//! A `Scene` is plain data (camera + draws + clear color) with **no GPU
//! handles** — testable in isolation. A `GpuScene` is the GPU counterpart,
//! uploaded once and reused every frame. The deterministic cube fixture lives
//! here so both tests and the Android shell render the identical scene.

use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::camera::PerspectiveCamera;
use crate::material::{MATERIAL_OPAQUE, MaterialSystem};
use crate::mesh::{FaceSet, FaceUv, Mesh, MeshBuffers, cube};

/// One draw submission: a mesh drawn with one material.
#[derive(Clone, Debug)]
pub struct SceneDraw {
    pub mesh: Mesh,
    pub material: &'static str,
}

/// A complete, deterministic scene — camera, content, clear color. No GPU
/// resources; same inputs always produce the same frames.
#[derive(Clone, Debug)]
pub struct Scene {
    pub clear_color: [f64; 4],
    pub camera: PerspectiveCamera,
    pub draws: Vec<SceneDraw>,
}

impl Scene {
    /// Build the fixture face set from an actual built atlas (UV lookup by
    /// key — never hardcode rects; packing order is an implementation detail).
    pub fn fixture_faceset(atlas: &bread_resources::AtlasImage) -> FaceSet {
        fn face_uv(atlas: &bread_resources::AtlasImage, key: &str) -> FaceUv {
            let (u0, v0, u1, v1) = atlas
                .tile_uv(key)
                .unwrap_or_else(|| panic!("fixture atlas missing tile `{key}`"));
            FaceUv { u0, v0, u1, v1 }
        }
        FaceSet {
            top: face_uv(atlas, "face_top"),
            side: face_uv(atlas, "face_side"),
            bottom: face_uv(atlas, "face_bottom"),
        }
    }

    /// Cube test scene: one 1.6³ axis-aligned cube at the origin, camera at a
    /// fixed three-quarter view. Clear color = fixed dark navy.
    ///
    /// `aspect` parameterizes the projection so both the golden 16:9 offscreen
    /// target and the on-device portrait surface render the same world.
    pub fn cube_fixture(aspect: f32, faces: FaceSet) -> Self {
        let mesh = cube(1.6, &faces);

        let camera = PerspectiveCamera::look_at(
            Vec3::new(2.6, 2.0, 2.6),
            Vec3::new(0.0, 0.0, 0.0),
            55.0_f32.to_radians(),
            aspect,
            0.1,
            100.0,
        )
        .expect("fixture camera is valid");

        Self {
            clear_color: [0.055, 0.075, 0.14, 1.0],
            camera,
            draws: vec![SceneDraw {
                mesh,
                material: MATERIAL_OPAQUE,
            }],
        }
    }
}

/// GPU-resident scene: buffers, camera uniform + bind groups, resolved
/// pipelines. Upload once, render many — no registry lookups per frame.
pub struct GpuScene {
    pub draws: Vec<GpuDraw>,
    pub camera_buffer: wgpu::Buffer,
    pub camera_bind_group: wgpu::BindGroup,
    pub view_projection: Mat4,
    pub clear_color: wgpu::Color,
    pub atlas_bind_group: wgpu::BindGroup,
}

/// One GPU draw. The pipeline is cloned (Arc-based, cheap) at upload time,
/// so rendering never consults the material registry mid-frame.
pub struct GpuDraw {
    pub buffers: MeshBuffers,
    pub pipeline: wgpu::RenderPipeline,
}

impl GpuScene {
    /// Upload everything the render pass needs.
    pub fn upload(
        device: &wgpu::Device,
        materials: &MaterialSystem,
        atlas: &crate::texture::Texture2D,
        scene: &Scene,
    ) -> Self {
        let atlas_bind_group = materials.atlas_bind_group(device, atlas);

        let view_projection = scene.camera.view_projection();
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bread-camera-uniform"),
            contents: bytemuck::bytes_of(&crate::material::CameraUniform {
                view_proj: view_projection.to_cols_array_2d(),
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let camera_bind_group = materials.camera_bind_group(device, &camera_buffer);

        let draws = scene
            .draws
            .iter()
            .map(|d| {
                let pipeline = materials
                    .pipeline(d.material)
                    .expect("every scene material is registered at startup")
                    .clone();
                GpuDraw {
                    buffers: d.mesh.to_gpu(device),
                    pipeline,
                }
            })
            .collect();

        Self {
            draws,
            camera_buffer,
            camera_bind_group,
            view_projection,
            clear_color: wgpu::Color {
                r: scene.clear_color[0],
                g: scene.clear_color[1],
                b: scene.clear_color[2],
                a: scene.clear_color[3],
            },
            atlas_bind_group,
        }
    }
}
