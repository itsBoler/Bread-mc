//! Host rendering-cost breakdown (deterministic scenes, wall-clock timing).
//!
//! Run with `--release` for the report numbers:
//! `cargo test --release -p bread-render --test performance -- --nocapture`
//!
//! `render_to_texture` includes command encoding, the lavapipe draw and GPU
//! readback on the host. These are **host/lavapipe** measurements, not Android
//! GPU or ARM64 hardware measurements. Times are averaged over frames after a
//! warm-up.

use std::path::PathBuf;
use std::time::Instant;

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{
    BlockArt, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher, WorldLighting,
};
use bread_resources::{AtlasOptions, BlockTable, TextureSet, build_atlas, build_data_atlas};
use bread_world::{StateId, StateRegistry, World, fixture_registry};
use glam::Vec3;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
const FRAMES: usize = 12;
const WARMUP: usize = 3;

fn headless_core() -> RendererCore {
    RendererCore::headless().expect("headless Vulkan")
}

fn fixture_atlas() -> bread_resources::AtlasImage {
    let root = PathBuf::from(FIXTURES);
    let desc_src = std::fs::read_to_string(root.join("atlas.json")).unwrap();
    let desc = bread_resources::TextureAtlas::from_str(&desc_src, "atlas.json").unwrap();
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

fn fixture_art(registry: &StateRegistry, atlas: &bread_resources::AtlasImage) -> BlockArt {
    let path = format!("{FIXTURES}/block_table.json");
    let src = std::fs::read_to_string(&path).unwrap();
    let table = BlockTable::from_str(&src, &path).unwrap();
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(registry, &table, atlas, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    art
}

fn pbr_atlases(
    base: &bread_resources::AtlasImage,
) -> (bread_resources::AtlasImage, bread_resources::AtlasImage) {
    let dir = PathBuf::from(FIXTURES).join("pbr");
    let mut mer = std::collections::BTreeMap::new();
    let mut normal = std::collections::BTreeMap::new();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".texture_set.json"))
        .collect();
    names.sort();
    for path in names {
        let src = std::fs::read_to_string(&path).unwrap();
        let set = TextureSet::parse(&src, &path.to_string_lossy()).unwrap();
        let loaded = set.load_images_from_dir(&dir).unwrap();
        let key = loaded.color_name.clone().unwrap();
        if let Some(image) = loaded.mer {
            mer.insert(key.clone(), image);
        }
        if let Some(image) = loaded.normal {
            normal.insert(key, image);
        }
    }
    (
        build_data_atlas(base, &mer, [0, 0, 255, 0]).unwrap(),
        build_data_atlas(base, &normal, [128, 128, 255, 255]).unwrap(),
    )
}

fn classic_world(registry: &StateRegistry) -> World {
    let mut world = World::new(StateId(0));
    for x in 0..12 {
        for z in 0..12 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    for x in 2..10 {
        world
            .set_block(
                BlockPos::new(x, 1, 3),
                registry.find("bread:leaves").unwrap(),
            )
            .unwrap();
        world
            .set_block(
                BlockPos::new(x, 1, 6),
                registry.find("bread:plant").unwrap(),
            )
            .unwrap();
    }
    world
}

fn pbr_world(registry: &StateRegistry) -> World {
    let mut world = World::new(StateId(0));
    for x in 0..5 {
        for z in 0..5 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    for (x, z, name) in [
        (1, 1, "bread:pbr_metal"),
        (3, 1, "bread:pbr_rough"),
        (1, 3, "bread:pbr_emissive"),
        (3, 3, "bread:pbr_normal"),
    ] {
        world
            .set_block(BlockPos::new(x, 1, z), registry.find(name).unwrap())
            .unwrap();
    }
    world
}

fn full_world(registry: &StateRegistry) -> World {
    let mut world = classic_world(registry);
    for (x, z, name) in [
        (1, 8, "bread:pbr_metal"),
        (3, 8, "bread:pbr_rough"),
        (5, 8, "bread:pbr_emissive"),
        (7, 8, "bread:pbr_normal"),
        (9, 8, "bread:pbr_foliage"),
    ] {
        world
            .set_block(BlockPos::new(x, 1, z), registry.find(name).unwrap())
            .unwrap();
    }
    world
}

fn fog(on: bool) -> WorldLighting {
    let mut l = WorldLighting::default();
    if on {
        l.fog.color = [0.3, 0.4, 0.6];
        l.fog.start = 2.0;
        l.fog.end = 20.0;
        l.fog.density = 0.8;
    } else {
        l.fog.density = 0.0;
    }
    l
}

fn camera() -> PerspectiveCamera {
    PerspectiveCamera::look_at(
        Vec3::new(6.0, 7.0, 14.0),
        Vec3::new(5.0, 0.5, 4.0),
        50.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap()
}

fn measure(
    label: &str,
    core: &RendererCore,
    world: &World,
    art: &BlockArt,
    lighting: WorldLighting,
) -> f64 {
    let atlas = fixture_atlas();
    let (mer, normal) = pbr_atlases(&atlas);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(world, art, None);
    let mut rw =
        RenderWorld::new_with_pbr(core, &atlas, Some(&mer), Some(&normal), wgpu::Color::BLACK)
            .unwrap();
    rw.set_lighting(core, lighting);
    rw.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let cam = camera();
    let vp = cam.view_projection();
    rw.set_camera(core, vp);

    for _ in 0..WARMUP {
        rw.render_to_texture(core, vp, WIDTH, HEIGHT).unwrap();
    }
    let start = Instant::now();
    for _ in 0..FRAMES {
        rw.render_to_texture(core, vp, WIDTH, HEIGHT).unwrap();
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    eprintln!("{label:38} {ms:7.2} ms/frame");
    ms
}

#[test]
fn host_render_cost_breakdown() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);

    let sky_only = World::new(StateId(0));
    let classic = classic_world(&registry);
    let pbr = pbr_world(&registry);
    let full = full_world(&registry);

    measure("classic, fog off", &core, &classic, &art, fog(false));
    measure("classic, fog on", &core, &classic, &art, fog(true));
    measure("PBR, fog off", &core, &pbr, &art, fog(false));
    measure("PBR, fog on", &core, &pbr, &art, fog(true));
    measure("full scene, fog off", &core, &full, &art, fog(false));
    measure("full scene, fog on", &core, &full, &art, fog(true));
    measure("sky-only (empty world)", &core, &sky_only, &art, fog(false));

    // Sky-disabled empty scene uses the same renderer with the sky pass off.
    let atlas_image = fixture_atlas();
    let (mer, normal) = pbr_atlases(&atlas_image);
    let mut rw = RenderWorld::new_with_pbr(
        &core,
        &atlas_image,
        Some(&mer),
        Some(&normal),
        wgpu::Color::BLACK,
    )
    .unwrap();
    let mut no_sky = WorldLighting::default();
    no_sky.sky.enabled = false;
    no_sky.fog.density = 0.0;
    rw.set_lighting(&core, no_sky);
    let cam = camera();
    let vp = cam.view_projection();
    rw.set_camera(&core, vp);
    for _ in 0..WARMUP {
        rw.render_to_texture(&core, vp, WIDTH, HEIGHT).unwrap();
    }
    let start = Instant::now();
    for _ in 0..FRAMES {
        rw.render_to_texture(&core, vp, WIDTH, HEIGHT).unwrap();
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    eprintln!("{:38} {:7.2} ms/frame", "sky-only (sky disabled)", ms);
}
