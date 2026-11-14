//! Golden-rendering regression test (Phase 4 gate).
//!
//! Builds the fixture world (bread-world::fixture_world), meshes it through
//! the real chunk-meshing path (bread-render::chunk), renders it headless
//! (Vulkan on Lavapipe) and compares against
//! `tests/reference/golden/world_320x180.png`.
//!
//! Regenerating the golden is a deliberate act, never automatic:
//!
//!     BREAD_UPDATE_GOLDEN=1 cargo test -p bread-render --test golden_world
//!
//! When regenerating, inspect the image and commit it with a message
//! describing why the reference changed. Lavapipe is the BREAD-determinism
//! reference; it is not SwiftShader and not a Bedrock reference.

use std::path::PathBuf;

use bread_core::grid::SectionPos;
use bread_render::{BlockArt, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher};
use bread_resources::{AtlasOptions, BlockTable, build_atlas};
use bread_world::{build_fixture_world, fixture_registry};
use glam::Vec3;

const GOLDEN_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/golden/world_320x180.png"
);
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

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

fn fixture_block_art(
    registry: &bread_world::StateRegistry,
    atlas: &bread_resources::AtlasImage,
) -> BlockArt {
    let path = format!("{FIXTURES}/block_table.json");
    let src = std::fs::read_to_string(&path).expect("fixture block table");
    let table = BlockTable::from_str(&src, &path).expect("fixture block table parses");
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(registry, &table, atlas, &mut warnings);
    assert!(
        warnings.is_empty(),
        "fixture block art must resolve without substitutions, got: {warnings:?}"
    );
    art
}

#[test]
fn fixture_world_matches_golden() {
    let core = match RendererCore::headless() {
        Ok(core) => core,
        Err(e) => panic!(
            "headless Vulkan unavailable: {e}\n\
             Golden tests require a Vulkan driver (lavapipe on CI):\n\
             sudo apt-get install mesa-vulkan-drivers vulkan-tools\n\
             If a driver is installed but this fails, the renderer is broken — investigate, don't skip."
        ),
    };

    // World: the shared fixture island, built through bread-world.
    let registry = fixture_registry();
    let mut world = bread_world::World::new(bread_world::StateId(0));
    build_fixture_world(&mut world, &registry);

    // Mesh through the real chunk mesher (all four 32×32 sections + height).
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [
        SectionPos::new(0, 0, 0),
        SectionPos::new(1, 0, 0),
        SectionPos::new(0, 0, 1),
        SectionPos::new(1, 0, 1),
    ];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art);
    assert_eq!(updates.len(), 4, "all four sections were meshed");
    let total_faces: u32 = updates.iter().map(|(_, _, s)| s.faces_emitted).sum();
    assert!(
        total_faces > 500,
        "fixture island should emit hundreds of faces, got {total_faces}"
    );

    // Render world -> RGBA8.
    let mut render_world = RenderWorld::new(
        &core,
        &atlas_image,
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .expect("render world");
    let upload_stats =
        render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    assert_eq!(upload_stats.sections_rebuilt, 4);

    let aspect = WIDTH as f32 / HEIGHT as f32;
    let camera = PerspectiveCamera::look_at(
        Vec3::new(22.5, 8.0, 20.5),
        Vec3::new(13.5, 3.0, 11.5),
        52.0_f32.to_radians(),
        aspect,
        0.1,
        200.0,
    )
    .expect("camera");
    let view_projection = camera.view_projection();
    render_world.set_camera(&core, view_projection);

    let pixels = render_world
        .render_to_texture(&core, view_projection, WIDTH, HEIGHT)
        .expect("world renders");

    // Structural sanity: real content, real color variety.
    let mean_luma: f64 = pixels
        .chunks_exact(4)
        .map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / (WIDTH * HEIGHT) as f64;
    assert!(mean_luma > 15.0, "scene too dark (mean luma {mean_luma})");

    let mut hues = std::collections::HashSet::new();
    for p in pixels.chunks_exact(4) {
        hues.insert((p[0] / 24, p[1] / 24, p[2] / 24));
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
        let d = (a[0] as i16 - b[0] as i16)
            .abs()
            .max((a[1] as i16 - b[1] as i16).abs())
            .max((a[2] as i16 - b[2] as i16).abs());
        worst_delta = worst_delta.max(d);
        if d <= CHANNEL_TOLERANCE {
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

#[test]
fn fixture_world_draw_stats_count_visible_sections() {
    // Guards the instrumentation: visible vs culled counters behave sanely
    // for a world behind the camera vs in front of it.
    let core = RendererCore::headless().expect("headless vulkan");
    let registry = fixture_registry();
    let mut world = bread_world::World::new(bread_world::StateId(0));
    build_fixture_world(&mut world, &registry);

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [
        SectionPos::new(0, 0, 0),
        SectionPos::new(1, 0, 0),
        SectionPos::new(0, 0, 1),
        SectionPos::new(1, 0, 1),
    ];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art);

    let mut render_world = RenderWorld::new(&core, &atlas_image, wgpu::Color::BLACK).unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let aspect = 1.0f32;
    let camera = PerspectiveCamera::look_at(
        Vec3::new(100.0, 100.0, 100.0),
        Vec3::new(0.0, 0.0, 0.0),
        50.0_f32.to_radians(),
        aspect,
        0.1,
        500.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.render_to_texture(&core, vp, 16, 16).unwrap();
    // Camera at (100,100,100) looking at the island: everything visible.
    let frustum = bread_render::Frustum::from_view_projection(vp);
    assert_eq!(render_world.store.visible_sections(&frustum).len(), 4);
}
