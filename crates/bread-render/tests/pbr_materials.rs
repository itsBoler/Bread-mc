//! GPU-side PBR material-resource tests (headless Vulkan / lavapipe).
//!
//! These verify the property that matters for correctness at this stage:
//! MER/normal data is uploaded **verbatim** as linear `Rgba8Unorm` (never
//! sRGB-decoded), deduplicated by content, while albedo stays sRGB. No shader
//! consumes the data yet.

use bread_render::{MaterialResources, MaterialUploadStats, RendererCore, Texture2D};
use bread_resources::{CpuImage, LoadedTextureSet};

fn headless_core() -> RendererCore {
    match RendererCore::headless() {
        Ok(core) => core,
        Err(e) => panic!(
            "headless Vulkan unavailable: {e}\n\
             PBR resource tests require a Vulkan driver (lavapipe on CI):\n\
             sudo apt-get install mesa-vulkan-drivers vulkan-tools\n\
             If a driver is installed but this fails, the renderer is broken — investigate, don't skip."
        ),
    }
}

fn loaded_set(seed: u8) -> LoadedTextureSet {
    let mer_pixels: Vec<u8> = (0..4 * 4 * 4)
        .map(|i| match i % 4 {
            0 => seed,                     // metalness
            1 => 0,                        // emissive
            2 => 200u8.wrapping_add(seed), // roughness
            _ => 0,                        // subsurface
        })
        .collect();
    let normal_pixels = [128, 128, 255, 255].repeat(4 * 4);
    LoadedTextureSet {
        source: "fixtures/pbr/fixture.texture_set.json".into(),
        color: CpuImage {
            width: 1,
            height: 1,
            pixels: vec![255, 255, 255, 255],
        },
        mer: Some(CpuImage {
            width: 4,
            height: 4,
            pixels: mer_pixels,
        }),
        normal: Some(CpuImage {
            width: 4,
            height: 4,
            pixels: normal_pixels,
        }),
        heightmap: None,
    }
}

/// Copy a texture's level 0 back to CPU bytes (tightly packed RGBA8).
fn read_texture(core: &RendererCore, texture: &Texture2D) -> Vec<u8> {
    let (width, height) = (texture.width, texture.height);
    let padded = (width * 4 + 255) & !255;
    let buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pbr-readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = core
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pbr-readback-encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture.texture,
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
        .expect("poll");
    rx.recv().expect("map callback").expect("map ok");

    let data = slice.get_mapped_range().expect("mapped range");
    let mut tight = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        tight.extend_from_slice(&data[start..start + (width * 4) as usize]);
    }
    drop(data);
    buffer.unmap();
    tight
}

#[test]
fn pbr_data_uploads_verbatim_as_linear_and_dedupes() {
    let core = headless_core();
    let mut materials = MaterialResources::new();
    assert!(
        !materials.shader_samples_pbr(),
        "this slice must not claim PBR shading"
    );

    let set = loaded_set(10);
    let stats = materials
        .upload_set(&core, "fixtures/pbr/fixture", &set)
        .expect("upload");
    assert_eq!(
        stats,
        MaterialUploadStats {
            uploaded: 2,
            reused: 0
        }
    );
    assert_eq!(materials.image_count(), 2);
    assert_eq!(materials.set_count(), 1);

    let mer_key = materials
        .set("fixtures/pbr/fixture")
        .unwrap()
        .mer
        .clone()
        .unwrap();
    let mer = materials.texture(&mer_key).unwrap();
    assert_eq!(
        mer.format,
        wgpu::TextureFormat::Rgba8Unorm,
        "MER channels are data, not sRGB colour"
    );
    assert_eq!((mer.width, mer.height), (4, 4));
    assert_eq!(
        read_texture(&core, mer),
        set.mer.as_ref().unwrap().pixels,
        "GPU bytes must equal CPU bytes (no gamma conversion)"
    );

    let normal_key = materials
        .set("fixtures/pbr/fixture")
        .unwrap()
        .normal
        .clone()
        .unwrap();
    let normal = materials.texture(&normal_key).unwrap();
    assert_eq!(normal.format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(
        read_texture(&core, normal),
        set.normal.as_ref().unwrap().pixels
    );

    // A second set referencing content-identical images uploads nothing.
    let stats = materials
        .upload_set(&core, "fixtures/pbr/duplicate", &set)
        .expect("upload duplicate");
    assert_eq!(
        stats,
        MaterialUploadStats {
            uploaded: 0,
            reused: 2
        }
    );
    assert_eq!(materials.image_count(), 2, "no duplicate GPU textures");
    assert_eq!(materials.set_count(), 2);
}

#[test]
fn albedo_textures_stay_srgb() {
    let core = headless_core();
    let levels = [(1u32, 1u32, vec![10, 200, 30, 255])];
    let texture = Texture2D::from_rgba8_levels(
        &core.device,
        &core.queue,
        "albedo-test",
        &levels,
        wgpu::FilterMode::Nearest,
        wgpu::AddressMode::ClampToEdge,
    )
    .expect("albedo upload");
    assert_eq!(
        texture.format,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        "existing albedo path is unchanged"
    );
}
