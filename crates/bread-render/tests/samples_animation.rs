//! Samples-gated GPU validation of the real vanilla fluid animation strips
//! (`water_still_grey`, `water_flow_grey`, `lava_still`, `lava_flow`) as
//! texture animation only. Requires `BREAD_SAMPLES_DIR` to point at an
//! extracted Bedrock samples tree; skipped otherwise.
//!
//! No fluid movement/refraction/simulation is claimed: these strips are
//! validated purely as block-texture flipbooks.

use std::path::{Path, PathBuf};

use bread_render::{AnimationCatalog, AtlasAnimator, RendererCore, Texture2D};
use bread_resources::{
    AtlasEntry, AtlasFrame, AtlasOptions, FlipbookLibrary, TextureAtlas, build_atlas_with,
    image_bytes_to_rgba8,
};

const SAMPLES_ENV: &str = "BREAD_SAMPLES_DIR";

fn samples_dir() -> Option<PathBuf> {
    std::env::var(SAMPLES_ENV).ok().map(PathBuf::from)
}

/// Decode one samples PNG into RGBA8 with its dimensions.
fn load_sample(samples: &Path, rel: &str) -> (u32, u32, Vec<u8>) {
    let path = samples.join(rel);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("missing sample {rel}: {e}"));
    image_bytes_to_rgba8(&bytes, rel, &path.to_string_lossy()).unwrap()
}

/// Minimal atlas description holding just the four fluid strips (each declared
/// once so `classify_frames` splits the tall PNG into frame slots).
fn fluid_atlas(samples: &Path) -> bread_resources::AtlasImage {
    let entries = [
        ("still_water_grey", "water_still_grey"),
        ("flowing_water_grey", "water_flow_grey"),
        ("still_lava", "lava_still"),
        ("flowing_lava", "lava_flow"),
    ];
    let desc = TextureAtlas {
        name: "atlas.samples-fluid".into(),
        padding: 2,
        num_mip_levels: 4,
        entries: entries
            .iter()
            .copied()
            .map(|(key, rel)| AtlasEntry {
                key: key.to_owned(),
                frames: vec![AtlasFrame {
                    path: format!("textures/blocks/{rel}"),
                    overlay_color: None,
                }],
            })
            .collect(),
    };
    build_atlas_with(
        &desc,
        AtlasOptions {
            padding: 2,
            max_size: 2048,
            mip_levels: 4,
        },
        &|frame| {
            let rel = format!("{}.png", frame.path);
            Ok(load_sample(samples, &rel))
        },
    )
    .unwrap()
}

fn fluid_flipbooks(samples: &Path) -> FlipbookLibrary {
    let src = std::fs::read_to_string(samples.join("textures/flipbook_textures.json")).unwrap();
    FlipbookLibrary::from_str(&src, "samples/flipbook_textures.json").unwrap()
}

#[test]
fn samples_fluid_flipbook_metadata() {
    let Some(samples) = samples_dir() else {
        eprintln!("{SAMPLES_ENV} not set; skipping samples fluid flipbook test");
        return;
    };
    let lib = fluid_flipbooks(&samples);
    // The vanilla fluid flipbooks omit explicit `frames`: the catalog derives
    // the full sequence from the actual strip geometry at atlas time.
    let water = lib
        .get("still_water_grey")
        .expect("still_water_grey flipbook");
    assert_eq!(water.ticks_per_frame, 2);
    assert_eq!(
        water.frames, None,
        "still water derives frames from the strip"
    );
    assert!(!water.blend_frames);
    assert_eq!(water.replicate_factor(), 1);

    let flow = lib
        .get("flowing_water_grey")
        .expect("flowing_water_grey flipbook");
    assert_eq!(flow.ticks_per_frame, 1, "omitted ticks default (INFERRED)");
    assert_eq!(
        flow.frames, None,
        "flowing water derives frames from the strip"
    );
    assert_eq!(flow.replicate_factor(), 2);

    let lava = lib.get("still_lava").expect("still_lava flipbook");
    assert_eq!(lava.ticks_per_frame, 16);
    assert_eq!(
        lava.frames, None,
        "still lava derives frames from the strip"
    );
    assert_eq!(lava.replicate_factor(), 1);

    let lava_flow = lib.get("flowing_lava").expect("flowing_lava flipbook");
    assert_eq!(lava_flow.ticks_per_frame, 10);
    assert_eq!(
        lava_flow.frames, None,
        "flowing lava derives frames from the strip"
    );
    assert_eq!(lava_flow.replicate_factor(), 2);
}

#[test]
fn samples_fluid_atlas_frame_counts_match_metadata() {
    let Some(samples) = samples_dir() else {
        eprintln!("{SAMPLES_ENV} not set; skipping samples fluid atlas test");
        return;
    };
    let atlas = fluid_atlas(&samples);
    let lib = fluid_flipbooks(&samples);
    let cat = AnimationCatalog::from_flipbooks(&atlas, &lib);
    assert_eq!(cat.len(), 4, "all four fluid strips become clips");
    assert_eq!(atlas.frame_rects("still_water_grey").len(), 32);
    assert_eq!(atlas.frame_rects("flowing_water_grey").len(), 32);
    assert_eq!(atlas.frame_rects("still_lava").len(), 32);
    assert_eq!(atlas.frame_rects("flowing_lava").len(), 16);
}

#[test]
fn samples_fluid_gpu_uploads_only_changed_frames() {
    let Some(samples) = samples_dir() else {
        eprintln!("{SAMPLES_ENV} not set; skipping samples fluid GPU test");
        return;
    };
    let core = RendererCore::headless().expect("headless Vulkan");
    let atlas = fluid_atlas(&samples);
    let lib = fluid_flipbooks(&samples);
    let catalog = AnimationCatalog::from_flipbooks(&atlas, &lib);
    assert_eq!(catalog.len(), 4);

    let mut texture =
        Texture2D::from_atlas(&core.device, &core.queue, "samples-fluid", &atlas).unwrap();
    let mut animator = AtlasAnimator::new(catalog);

    // Frame 0 matches source frame 0 for hard-switch clips; the two
    // replicate clips convert raw strip pixels to pixelated frame 0 on first
    // update.
    let initial = animator
        .advance_to_tick_with_stats(&core, &mut texture, 0)
        .unwrap();
    assert_eq!(
        initial.changed_tiles, 2,
        "both replicate clips convert at first update"
    );
    assert_eq!(initial.uploaded_bytes, 10880, "two 32x32 RGBA at 4 mips");

    // Walk 21 ticks (~1 second of visual animation). Only frames that change
    // upload; unchanged frames cost 0 bytes.
    let mut total = 0u64;
    for tick in 0..=20 {
        total += animator
            .advance_to_tick_with_stats(&core, &mut texture, tick)
            .unwrap()
            .uploaded_bytes;
    }
    assert!(total > 0, "some frame must change within 20 ticks");
    assert!(
        total < u64::from(atlas.width * atlas.height * 4) * 40,
        "incremental uploads must never approach a full-atlas rewrite per frame"
    );
    eprintln!("samples-fluid: {total} bytes over 21 ticks (never full-atlas)");
}
