//! Golden-rendering regression test (Phase 3 gate).
//!
//! Renders the deterministic cube fixture scene to an offscreen RGBA8
//! texture (headless Vulkan; Lavapipe/llvmpipe on CI hosts) and compares
//! against `tests/reference/golden/cube_320x180.png`.
//!
//! Regenerating the golden is a deliberate act, never automatic:
//!
//!     BREAD_UPDATE_GOLDEN=1 cargo test -p bread-render --test golden_cube
//!
//! When regenerating, inspect the image and commit it with a message
//! describing why the reference changed.
//!
//! Requirements: a Vulkan driver. On Debian/Ubuntu:
//!     sudo apt-get install mesa-vulkan-drivers vulkan-tools
//! If no adapter is available the test FAILS with instructions — it never
//! passes silently, and it is not `#[ignore]`.

use std::path::PathBuf;

use bread_render::{RendererCore, Scene};
use bread_resources::{AtlasOptions, build_atlas};

const GOLDEN_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/golden/cube_320x180.png"
);
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
/// Per-channel absolute tolerance, and the minimum fraction of pixels that
/// must be within it.
const CHANNEL_TOLERANCE: i16 = 8;
const PASSING_PIXEL_FRACTION: f64 = 0.995;

fn load_fixture_atlas() -> bread_resources::AtlasImage {
    let root = PathBuf::from(FIXTURES);
    let desc_src = std::fs::read_to_string(root.join("atlas.json")).expect("fixture atlas.json");
    let desc = bread_resources::TextureAtlas::from_str(&desc_src, "atlas.json")
        .expect("fixture atlas parses");
    build_atlas(
        &desc,
        &root,
        AtlasOptions {
            padding: 2,
            max_size: 64,
            mip_levels: 4,
        },
    )
    .expect("fixture atlas builds")
}

#[test]
fn cube_scene_matches_golden() {
    let core = match RendererCore::headless() {
        Ok(core) => core,
        Err(e) => panic!(
            "headless Vulkan unavailable: {e}\n\
             Golden tests require a Vulkan driver (lavapipe on CI):\n\
             sudo apt-get install mesa-vulkan-drivers vulkan-tools\n\
             If a driver is installed but this fails, the renderer is broken — investigate, don't skip."
        ),
    };

    let atlas_image = load_fixture_atlas();
    let atlas = core
        .upload_atlas("bread-fixture-atlas", &atlas_image)
        .expect("atlas uploads");
    let faces = Scene::fixture_faceset(&atlas_image);
    let scene = Scene::cube_fixture(WIDTH as f32 / HEIGHT as f32, faces);
    let gpu_scene = core.upload_scene(&scene, &atlas);

    let pixels = core
        .render_to_texture(&gpu_scene, WIDTH, HEIGHT)
        .expect("cube scene renders");
    assert_eq!(pixels.len(), (WIDTH * HEIGHT * 4) as usize);

    // Structural sanity: the scene must contain actual textured content.
    let mean_luma: f64 = pixels
        .chunks_exact(4)
        .map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / (WIDTH * HEIGHT) as f64;
    assert!(
        mean_luma > 15.0,
        "scene too dark (mean luma {mean_luma}) — possible black screen"
    );

    let mut hues = std::collections::HashSet::new();
    for p in pixels.chunks_exact(4) {
        // Quantize to 4-bit-per-channel hue buckets.
        hues.insert((p[0] / 16, p[1] / 16, p[2] / 16));
    }
    assert!(
        hues.len() >= 6,
        "too few distinct hues ({}) — textures not sampled?",
        hues.len()
    );

    // Golden comparison.
    let golden_path = PathBuf::from(GOLDEN_PATH);
    if std::env::var("BREAD_UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all(golden_path.parent().unwrap()).unwrap();
        let img = image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels.clone()).unwrap();
        img.save(&golden_path).expect("write golden");
        eprintln!("golden updated at {}", golden_path.display());
        return;
    }

    let golden = image::open(&golden_path)
        .unwrap_or_else(|e| {
            panic!(
                "golden {} unreadable ({e}); generate with BREAD_UPDATE_GOLDEN=1",
                golden_path.display()
            )
        })
        .to_rgba8();
    assert_eq!(
        golden.dimensions(),
        (WIDTH, HEIGHT),
        "golden dimensions changed"
    );
    let golden = golden.into_raw();

    let mut within = 0usize;
    let mut worst_delta = 0i16;
    for (a, b) in pixels.chunks_exact(4).zip(golden.chunks_exact(4)) {
        let d0 = (a[0] as i16 - b[0] as i16).abs();
        let d1 = (a[1] as i16 - b[1] as i16).abs();
        let d2 = (a[2] as i16 - b[2] as i16).abs();
        let max = d0.max(d1).max(d2);
        worst_delta = worst_delta.max(max);
        if max <= CHANNEL_TOLERANCE {
            within += 1;
        }
    }
    let fraction = within as f64 / (WIDTH * HEIGHT) as f64;
    eprintln!(
        "golden comparison: {fraction:.4} of pixels within ±{CHANNEL_TOLERANCE}, worst delta {worst_delta}"
    );
    assert!(
        fraction >= PASSING_PIXEL_FRACTION,
        "golden mismatch: only {fraction:.4} of pixels within tolerance (worst delta {worst_delta})"
    );
}
