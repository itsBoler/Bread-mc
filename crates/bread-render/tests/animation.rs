//! Deterministic animated-texture validation (headless Vulkan).
//!
//! Fixtures:
//! - `animation/atlas.json`: the original 4-frame showcase used by the
//!   existing animation goldens (must remain pixel-stable).
//! - `animation/multi/`: several independent clips with different frame
//!   counts/timings, explicit order, replicate, blending, static and invalid
//!   entries.
//!
//! Frame selection is an explicit tick; frame-0 atlas pixels are replaced with
//! the selected frame at every mip level. Uploads are incremental.

use std::path::PathBuf;

use bread_render::{AnimationCatalog, AnimationSkipReason, AtlasAnimator, RendererCore, Texture2D};
use bread_resources::{AtlasOptions, FlipbookLibrary, build_atlas};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);

fn headless() -> RendererCore {
    RendererCore::headless().expect("headless Vulkan")
}

fn build_fixture_atlas(rel: &str, max_size: u32) -> bread_resources::AtlasImage {
    let root = PathBuf::from(FIXTURES);
    let src = std::fs::read_to_string(root.join(rel)).unwrap();
    let desc = bread_resources::TextureAtlas::from_str(&src, rel).unwrap();
    build_atlas(
        &desc,
        &root,
        AtlasOptions {
            padding: 2,
            max_size,
            mip_levels: 4,
        },
    )
    .unwrap()
}

fn animation_atlas() -> bread_resources::AtlasImage {
    build_fixture_atlas("animation/atlas.json", 128)
}

fn multi_atlas() -> bread_resources::AtlasImage {
    build_fixture_atlas("animation/multi/atlas.json", 128)
}

fn catalog_for(atlas: &bread_resources::AtlasImage, flipbook_rel: &str) -> AnimationCatalog {
    let src = std::fs::read_to_string(PathBuf::from(FIXTURES).join(flipbook_rel)).unwrap();
    let lib = FlipbookLibrary::from_str(&src, flipbook_rel).unwrap();
    AnimationCatalog::from_flipbooks(atlas, &lib)
}

fn catalog(atlas: &bread_resources::AtlasImage) -> AnimationCatalog {
    catalog_for(atlas, "flipbook_textures.json")
}

fn multi_catalog(atlas: &bread_resources::AtlasImage) -> AnimationCatalog {
    catalog_for(atlas, "animation/multi/flipbook_textures.json")
}

fn read_level(core: &RendererCore, texture: &Texture2D, level: u32) -> Vec<u8> {
    let w = (texture.width >> level).max(1);
    let h = (texture.height >> level).max(1);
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
            mip_level: level,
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

fn read_level0(core: &RendererCore, texture: &Texture2D) -> Vec<u8> {
    read_level(core, texture, 0)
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

fn read_tile(
    core: &RendererCore,
    texture: &Texture2D,
    atlas: &bread_resources::AtlasImage,
    key: &str,
) -> Vec<u8> {
    let rect = *atlas.tiles.get(key).expect("tile key");
    let gpu = read_level0(core, texture);
    let mut out = Vec::with_capacity((rect.width * rect.height * 4) as usize);
    for y in 0..rect.height {
        let start = (((rect.y + y) * atlas.width + rect.x) * 4) as usize;
        out.extend_from_slice(&gpu[start..start + (rect.width * 4) as usize]);
    }
    out
}

/// Mirror of `animation::pixelate` so replicate expectations are computed in
/// the test rather than trusting the implementation under test.
fn pixelate_rect(bytes: &[u8], w: u32, h: u32, factor: u32) -> Vec<u8> {
    let mut out = vec![0u8; bytes.len()];
    for y in 0..h {
        for x in 0..w {
            let sx = ((x / factor) * factor).min(w - 1);
            let sy = ((y / factor) * factor).min(h - 1);
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * w + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&bytes[si..si + 4]);
        }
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
fn multi_catalog_tracks_independent_timing_and_explicit_order() {
    let atlas = multi_atlas();
    let cat = multi_catalog(&atlas);
    assert_eq!(cat.len(), 4, "four usable clips");
    assert_eq!(
        cat.base_tiles().collect::<Vec<_>>(),
        ["anim_a", "anim_b", "anim_rep", "anim_blend"],
        "catalog order follows declaration order"
    );
    // anim_a has explicit order [3,2,1,0]; frame_at returns display slots.
    assert_eq!(cat.frame_at("anim_a", 0), Some(0));
    assert_eq!(cat.frame_at("anim_a", 2), Some(1));
    assert_eq!(cat.frame_at("anim_a", 4), Some(2));
    assert_eq!(cat.frame_at("anim_a", 6), Some(3));
    assert_eq!(cat.frame_at("anim_a", 8), Some(0));
    assert_eq!(cat.ticks_per_frame("anim_a"), Some(2));
    // anim_b runs at a different rate and is unaffected by anim_a.
    assert_eq!(cat.frame_at("anim_b", 0), Some(0));
    assert_eq!(cat.frame_at("anim_b", 2), Some(0));
    assert_eq!(cat.frame_at("anim_b", 3), Some(1));
    assert_eq!(cat.frame_at("anim_b", 6), Some(2));
    assert_eq!(cat.ticks_per_frame("anim_b"), Some(3));
    // replicate and blending are per-entry.
    assert_eq!(cat.replicate_of("anim_rep"), Some(2));
    assert_eq!(cat.replicate_of("anim_a"), Some(1));
    assert_eq!(cat.blend_state_at("anim_blend", 0), Some((0, 0)));
    assert_eq!(cat.blend_state_at("anim_blend", 3), Some((0, 3)));
    assert_eq!(cat.blend_state_at("anim_blend", 4), Some((1, 0)));
    assert_eq!(cat.blend_state_at("anim_a", 3), Some((1, 0)));

    let skipped: Vec<_> = cat
        .skipped()
        .map(|s| (s.atlas_tile.as_str(), s.variant, s.reason))
        .collect();
    assert!(skipped.contains(&("static", 0, AnimationSkipReason::Static)));
    assert!(skipped.contains(&("anim_oor", 0, AnimationSkipReason::FrameOutOfRange)));
    assert!(skipped.contains(&("not_packed", 0, AnimationSkipReason::MissingTile)));
    assert!(skipped.contains(&("anim_a", 1, AnimationSkipReason::UnpackedVariant)));
    assert!(skipped.contains(&("anim_alias", 0, AnimationSkipReason::DuplicateDestination)));
    assert_eq!(skipped.len(), 5);
}

#[test]
fn repeated_catalog_builds_select_identical_frames() {
    let atlas = multi_atlas();
    let first = multi_catalog(&atlas);
    let second = multi_catalog(&atlas);
    for tile in ["anim_a", "anim_b", "anim_rep", "anim_blend"] {
        for tick in [0, 1, 2, 3, 7, 16, 33] {
            assert_eq!(
                first.blend_state_at(tile, tick),
                second.blend_state_at(tile, tick),
                "{tile} at tick {tick}"
            );
        }
    }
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
    assert_eq!(tick2, 1360, "16x16 RGBA at 4 mips = (256+64+16+4)*4 bytes");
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
    assert_eq!(
        animator.advance_to_tick(&core, &mut texture, 4).unwrap(),
        1360
    );
}

#[test]
fn gpu_independent_clips_upload_only_their_own_tiles() {
    let core = headless();
    let atlas = multi_atlas();
    let cat = multi_catalog(&atlas);
    let frames_a = atlas.frame_rects("anim_a");
    let frames_b = atlas.frame_rects("anim_b");
    let frames_rep = atlas.frame_rects("anim_rep");

    let mut texture =
        Texture2D::from_atlas(&core.device, &core.queue, "multi-atlas", &atlas).unwrap();
    let mut animator = AtlasAnimator::new(cat);
    let static_before = read_tile(&core, &texture, &atlas, "static");

    // anim_a's explicit order starts at source frame 3, so the first update
    // must upload it; replicate clips also replace raw strip pixels with the
    // pixelated frame.
    let initial = animator
        .advance_to_tick_with_stats(&core, &mut texture, 0)
        .unwrap();
    assert_eq!(initial.changed_tiles, 2);
    assert_eq!(initial.uploaded_bytes, 1360 + 5440);
    assert_eq!(initial.active_tiles, 4);
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_a#0"),
        tile_bytes(&atlas, frames_a[3].1),
        "explicit order [3,2,1,0] starts on source frame 3"
    );

    // tick 1: anim_rep (2 frames, 1 tick) and anim_blend (phase) change;
    // anim_a (2 ticks) and anim_b (3 ticks) do not.
    let tick1 = animator
        .advance_to_tick_with_stats(&core, &mut texture, 1)
        .unwrap();
    assert_eq!(tick1.changed_tiles, 2);
    assert_eq!(tick1.uploaded_bytes, 5440 + 1360);
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_a#0"),
        tile_bytes(&atlas, frames_a[3].1),
        "anim_a still shows source frame 3 at tick 1"
    );
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_b#0"),
        tile_bytes(&atlas, frames_b[0].1)
    );
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_rep#0"),
        pixelate_rect(&tile_bytes(&atlas, frames_rep[1].1), 32, 32, 2),
        "replicate advances to pixelated frame 1 at tick 1"
    );

    // tick 2: anim_a advances one display slot, anim_rep wraps, anim_blend
    // phase changes.
    let tick2 = animator
        .advance_to_tick_with_stats(&core, &mut texture, 2)
        .unwrap();
    assert_eq!(tick2.changed_tiles, 3);
    assert_eq!(tick2.uploaded_bytes, 5440 + 1360 + 1360);
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_a#0"),
        tile_bytes(&atlas, frames_a[2].1),
        "explicit order [3,2,1,0] selects source frame 2 at display slot 1"
    );
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_b#0"),
        tile_bytes(&atlas, frames_b[0].1),
        "anim_b is still on its first frame"
    );
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_rep#0"),
        pixelate_rect(&tile_bytes(&atlas, frames_rep[0].1), 32, 32, 2),
        "replicate wraps back to pixelated frame 0"
    );

    // tick 3: anim_b advances; anim_a does not.
    let tick3 = animator
        .advance_to_tick_with_stats(&core, &mut texture, 3)
        .unwrap();
    assert_eq!(tick3.changed_tiles, 3);
    assert_eq!(tick3.uploaded_bytes, 5440 + 1360 + 1360);
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_a#0"),
        tile_bytes(&atlas, frames_a[2].1)
    );
    assert_eq!(
        read_tile(&core, &texture, &atlas, "anim_b#0"),
        tile_bytes(&atlas, frames_b[1].1)
    );

    assert_eq!(
        read_tile(&core, &texture, &atlas, "static"),
        static_before,
        "static atlas tiles are never rewritten"
    );

    // Incremental uploads never rewrite the full atlas.
    assert!(
        tick2.uploaded_bytes < u64::from(atlas.width * atlas.height * 4),
        "one tick must not upload the whole atlas"
    );
}

#[test]
fn replacing_catalog_reuploads_and_rejects_stale_atlas_mappings() {
    let core = headless();
    let atlas = multi_atlas();
    let mut texture =
        Texture2D::from_atlas(&core.device, &core.queue, "replace-atlas", &atlas).unwrap();

    let mut animator = AtlasAnimator::new(multi_catalog(&atlas));
    animator
        .advance_to_tick_with_stats(&core, &mut texture, 2)
        .unwrap();

    // A replacement catalog is a fresh resource load. Even though tick 0
    // matches frame 0, every clip is re-uploaded because the previous pixels
    // and mappings are no longer trusted.
    let mut replacement = AtlasAnimator::replacing(multi_catalog(&atlas));
    let stats = replacement
        .advance_to_tick_with_stats(&core, &mut texture, 0)
        .unwrap();
    assert_eq!(stats.changed_tiles, 4, "all clips re-uploaded on reload");
    assert_eq!(stats.uploaded_bytes, 1360 * 3 + 5440);

    // A catalog captured from a differently-sized atlas must fail loudly
    // instead of writing stale rects into this texture.
    let large = build_fixture_atlas("animation/multi/atlas.json", 256);
    assert_eq!((large.width, large.height), (256, 256));
    let mut wrong = AtlasAnimator::new(multi_catalog(&large));
    let err = wrong
        .advance_to_tick(&core, &mut texture, 2)
        .expect_err("catalog/texture atlas mismatch must be rejected");
    assert!(
        err.to_string().contains("animation catalog was built"),
        "{err}"
    );

    // A texture with a different mip count is rejected before any upload.
    let mut one_mip = atlas.clone();
    one_mip.levels.truncate(1);
    let mut short = Texture2D::from_atlas(&core.device, &core.queue, "one-mip", &one_mip).unwrap();
    let mut wrong = AtlasAnimator::new(multi_catalog(&atlas));
    let err = wrong
        .advance_to_tick(&core, &mut short, 2)
        .expect_err("mip-count mismatch must be rejected");
    assert!(err.to_string().contains("mip levels"), "{err}");
}

#[test]
fn s7_validation_scene_packs_and_animates_face_top() {
    let atlas = build_fixture_atlas("s7/atlas.json", 128);
    let src =
        std::fs::read_to_string(PathBuf::from(FIXTURES).join("s7/flipbook_textures.json")).unwrap();
    let lib = FlipbookLibrary::from_str(&src, "s7/flipbook_textures.json").unwrap();
    let cat = AnimationCatalog::from_flipbooks(&atlas, &lib);
    assert_eq!(cat.len(), 1, "only face_top is animated in the S7 scene");
    assert_eq!(cat.base_tiles().collect::<Vec<_>>(), ["face_top"]);
    assert_eq!(cat.ticks_per_frame("face_top"), Some(8));
    assert_eq!(cat.replicate_of("face_top"), Some(1));
    // 8 frames of 16x16 from the 16x128 strip.
    assert_eq!(atlas.frame_rects("face_top").len(), 8);
    assert_eq!(cat.frame_at("face_top", 0), Some(0));
    assert_eq!(cat.frame_at("face_top", 8), Some(1));
    assert_eq!(cat.frame_at("face_top", 16), Some(2));
    assert_eq!(cat.frame_at("face_top", 64), Some(0));
    assert_eq!(cat.blend_state_at("face_top", 0), Some((0, 0)));
    assert_eq!(cat.blend_state_at("face_top", 7), Some((0, 7)));
    assert_eq!(cat.blend_state_at("face_top", 8), Some((1, 0)));
    let skipped: Vec<_> = cat.skipped().collect();
    assert!(skipped.is_empty(), "no S7 entries are skipped: {skipped:?}");
}
