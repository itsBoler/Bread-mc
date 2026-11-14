//! GPU-side PBR material-resource tests (headless Vulkan / lavapipe).
//!
//! Verifies the properties that matter for correctness:
//! - data atlases upload verbatim as linear `Rgba8Unorm` (never sRGB-decoded),
//! - neutral fallbacks are exactly the documented values,
//! - albedo remains sRGB,
//! - the PBR pipelines are the consumers (`shader_samples_pbr() == true`).

use bread_render::{MaterialResources, NEUTRAL_MER, NEUTRAL_NORMAL, RendererCore, Texture2D};
use bread_resources::{AtlasImage, CpuImage};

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

/// A 4×4 data atlas with distinct texels for byte-exact readback.
fn data_atlas(seed: u8) -> AtlasImage {
    let mut pixels = Vec::with_capacity(4 * 4 * 4);
    for i in 0..4 * 4 {
        pixels.extend_from_slice(&[
            seed.wrapping_add(i as u8),
            (i * 3) as u8,
            (i * 7) as u8,
            (i % 2) as u8,
        ]);
    }
    AtlasImage {
        levels: vec![(4, 4, pixels)],
        tiles: Default::default(),
        warnings: vec![],
        width: 4,
        height: 4,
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
fn data_atlases_upload_verbatim_as_linear_textures() {
    let core = headless_core();
    let mer = data_atlas(10);
    let normal = data_atlas(100);
    let resources =
        MaterialResources::new(&core, Some(&mer), Some(&normal)).expect("upload data atlases");

    assert!(
        resources.shader_samples_pbr(),
        "the PBR pipelines consume MER/normal"
    );
    assert_eq!(resources.mer.format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(resources.normal.format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!((resources.mer.width, resources.mer.height), (4, 4));
    assert_eq!(
        read_texture(&core, &resources.mer),
        mer.levels[0].2,
        "MER bytes must survive upload without gamma conversion"
    );
    assert_eq!(read_texture(&core, &resources.normal), normal.levels[0].2);
}

#[test]
fn absent_layers_use_neutral_one_by_one_data() {
    let core = headless_core();
    let resources = MaterialResources::new(&core, None, None).expect("neutral data");
    assert_eq!(resources.mer.format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!((resources.mer.width, resources.mer.height), (1, 1));
    assert_eq!(read_texture(&core, &resources.mer), NEUTRAL_MER);
    assert_eq!(read_texture(&core, &resources.normal), NEUTRAL_NORMAL);
    assert!(resources.shader_samples_pbr());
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

#[test]
fn cpu_image_upload_is_linear() {
    let core = headless_core();
    let image = CpuImage {
        width: 2,
        height: 2,
        pixels: [0, 128, 255, 0].repeat(4),
    };
    let texture =
        Texture2D::from_cpu_image(&core.device, &core.queue, "linear-test", &image).unwrap();
    assert_eq!(texture.format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(read_texture(&core, &texture), image.pixels);
}
