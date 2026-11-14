//! Deterministic animated-texture validation (headless Vulkan).
//!
//! The fixture animation atlas contains a BREAD-authored 4-frame strip with
//! `ticks_per_frame = 2`. Frame selection is an explicit tick; frame-0 atlas
//! pixels are replaced with the selected frame at every mip level.

use std::path::PathBuf;

use bread_render::{AnimationCatalog, AtlasAnimator, RendererCore, Texture2D};
use bread_resources::{AtlasOptions, FlipbookLibrary, build_atlas};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);

fn headless() -> RendererCore {
    RendererCore::headless().expect("headless Vulkan")
}

fn animation_atlas() -> bread_resources::AtlasImage {
    let root = PathBuf::from(FIXTURES);
    let src = std::fs::read_to_string(root.join("animation/atlas.json")).unwrap();
    let desc = bread_resources::TextureAtlas::from_str(&src, "animation/atlas.json").unwrap();
    build_atlas(
        &desc,
        &root,
        AtlasOptions {
            padding: 2,
            max_size: 128,
            mip_levels: 4,
        },
    )
    .unwrap()
}

fn catalog(atlas: &bread_resources::AtlasImage) -> AnimationCatalog {
    let src =
        std::fs::read_to_string(PathBuf::from(FIXTURES).join("flipbook_textures.json")).unwrap();
    let lib = FlipbookLibrary::from_str(&src, "flipbook_textures.json").unwrap();
    AnimationCatalog::from_flipbooks(atlas, &lib)
}

fn read_level0(core: &RendererCore, texture: &Texture2D) -> Vec<u8> {
    let (w, h) = (texture.width, texture.height);
    let padded = (w * 4 + 255) & !255;
    let buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("anim-readback"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = core
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    enc.copy_texture_to_buffer(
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
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    core.queue.submit(Some(enc.finish()));
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    core.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut tight = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let start = row * padded as usize;
        tight.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    drop(data);
    buffer.unmap();
    tight
}

fn tile_bytes(atlas: &bread_resources::AtlasImage, rect: bread_resources::TileRect) -> Vec<u8> {
    let level = &atlas.levels[0].2;
    let width = atlas.width;
    let mut out = Vec::with_capacity((rect.width * rect.height * 4) as usize);
    for y in 0..rect.height {
        let start = (((rect.y + y) * width + rect.x) * 4) as usize;
        out.extend_from_slice(&level[start..start + (rect.width * 4) as usize]);
    }
    out
}

#[test]
fn animation_catalog_selects_deterministic_frames() {
    let atlas = animation_atlas();
    let cat = catalog(&atlas);
    assert_eq!(cat.len(), 1);
    assert!(cat.base_tiles().any(|t| t == "face_anim"));
    assert_eq!(cat.frame_at("face_anim", 0), Some(0));
    assert_eq!(cat.frame_at("face_anim", 2), Some(1));
    assert_eq!(cat.frame_at("face_anim", 4), Some(2));
    assert_eq!(cat.frame_at("face_anim", 8), Some(0));
}

#[test]
fn gpu_atlas_frame0_is_replaced_and_only_changed_frames_upload() {
    let core = headless();
    let atlas = animation_atlas();
    let cat = catalog(&atlas);
    let frames = atlas.frame_rects("face_anim");
    assert_eq!(frames.len(), 4);
    let base = frames[0].1;
    let frame1 = frames[1].1;
    let expected = tile_bytes(&atlas, frame1);

    let mut texture =
        Texture2D::from_atlas(&core.device, &core.queue, "anim-atlas", &atlas).unwrap();
    let mut animator = AtlasAnimator::new(cat);
    assert_eq!(animator.advance_to_tick(&core, &mut texture, 0).unwrap(), 0);

    let tick2 = animator.advance_to_tick(&core, &mut texture, 2).unwrap();
    assert!(tick2 > 0, "frame change must upload");
    eprintln!("animated tile upload: {tick2} bytes per changed frame (all mips)");
    let gpu = read_level0(&core, &texture);
    let mut got = Vec::with_capacity(expected.len());
    for y in 0..base.height {
        let start = (((base.y + y) * atlas.width + base.x) * 4) as usize;
        got.extend_from_slice(&gpu[start..start + (base.width * 4) as usize]);
    }
    assert_eq!(got, expected, "frame-0 tile must contain frame 1");
    assert_eq!(
        animator.advance_to_tick(&core, &mut texture, 3).unwrap(),
        0,
        "same frame must not re-upload"
    );
    assert!(animator.advance_to_tick(&core, &mut texture, 4).unwrap() > 0);
}
