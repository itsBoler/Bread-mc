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
    let updates = mesher.mesh_dirty(world, art, None, None, None);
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

/// AO is baked at mesh time: measure the CPU cost and prove the vertex/index
/// workload (and therefore draw calls and vertex size) is unchanged.
#[test]
fn ao_mesh_cost_and_vertex_bytes_unchanged() {
    let registry = fixture_registry();
    let atlas = fixture_atlas();

    let build_world = |floor_block: &str| {
        let mut world = World::new(StateId(0));
        for x in 0..8 {
            for z in 0..8 {
                world
                    .set_block(
                        BlockPos::new(x, 0, z),
                        registry.find("bread:stone").unwrap(),
                    )
                    .unwrap();
                world
                    .set_block(BlockPos::new(x, 1, z), registry.find(floor_block).unwrap())
                    .unwrap();
            }
        }
        // Wall line creating occluded corners on the top faces.
        for x in 0..8 {
            world
                .set_block(
                    BlockPos::new(x, 2, 0),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
        world
    };
    let on_world = build_world("bread:ao_stone");
    let off_world = build_world("bread:ao_control");
    let art_on = fixture_art(&registry, &atlas);
    let art_off = fixture_art(&registry, &atlas);

    let mesh = |world: &World, art: &BlockArt| {
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        mesher.mesh_dirty(world, art, None, None, None)
    };
    // Warm caches, then time 10 meshes.
    let _ = mesh(&on_world, &art_on);
    let _ = mesh(&off_world, &art_off);
    let time = |world: &World, art: &BlockArt| {
        let start = Instant::now();
        for _ in 0..10 {
            let _ = mesh(world, art);
        }
        start.elapsed().as_secs_f64() * 100.0
    };
    let on_ms = time(&on_world, &art_on);
    let off_ms = time(&off_world, &art_off);
    let on_result = mesh(&on_world, &art_on);
    let off_result = mesh(&off_world, &art_off);
    let on_meshes = &on_result[0].1;
    let off_meshes = &off_result[0].1;
    assert_eq!(
        (
            on_meshes.opaque.vertices.len(),
            on_meshes.opaque.index_count()
        ),
        (
            off_meshes.opaque.vertices.len(),
            off_meshes.opaque.index_count()
        ),
        "AO must not change vertex/index counts"
    );
    assert_eq!(
        on_meshes.opaque.vertices.len(),
        off_meshes.opaque.vertices.len()
    );
    eprintln!(
        "AO mesh CPU: on {on_ms:.2} ms, off {off_ms:.2} ms (10 meshes each);          vertices {} -> {}, indices {} -> {}, vertex size {} bytes",
        off_meshes.opaque.vertices.len(),
        on_meshes.opaque.vertices.len(),
        off_meshes.opaque.index_count(),
        on_meshes.opaque.index_count(),
        std::mem::size_of::<bread_render::Vertex>(),
    );
    assert_eq!(std::mem::size_of::<bread_render::Vertex>(), 28);
}

/// Reproducible mesh-with-light cost (run ignored in release):
/// `cargo test --release -p bread-render --test performance mesh_light_cost_baseline -- --ignored --nocapture`
#[test]
#[ignore]
fn mesh_light_cost_baseline() {
    use bread_world::{LightStore, recompute_region};
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let stone = registry.find("bread:stone").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(0, 1, 0), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        bread_core::grid::ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s != stone,
    );
    let n = 20;
    let time = |with_light: bool| {
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let start = Instant::now();
        for _ in 0..n {
            mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
            let l = if with_light { Some(&light) } else { None };
            let _ = mesher.mesh_dirty(&world, &art, None, l, None);
        }
        start.elapsed().as_secs_f64() * 1000.0 / n as f64
    };
    let off = time(false);
    let on = time(true);
    let verts = {
        let mut m = SectionMesher::new();
        m.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        m.mesh_dirty(&world, &art, None, Some(&light), None)
            .into_iter()
            .map(|(_, ms, _)| ms.vertex_count())
            .sum::<usize>()
    };
    println!(
        "MESH_LIGHT_COST_BASELINE mesh_ms_off={off:.3} mesh_ms_on={on:.3} overhead_ms={:.3} verts={verts} vertex_bytes={}",
        on - off,
        std::mem::size_of::<bread_render::Vertex>()
    );
}

/// Door/trapdoor mesh cost (run ignored in release):
/// `cargo test --release -p bread-render --test performance door_mesh_cost_baseline -- --ignored --nocapture`
#[test]
#[ignore]
fn door_mesh_cost_baseline() {
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let stone = registry.find("bread:stone").unwrap();
    let door = registry
        .find("bread:door[facing=north,open_bit=false,door_hinge_bit=false,upper_block_bit=false]")
        .unwrap();
    let trap = registry
        .find("bread:trapdoor[facing=north,open_bit=false,upside_down_bit=false]")
        .unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for y in 1..=3 {
        world.set_block(BlockPos::new(2, y, 2), door).unwrap();
        world.set_block(BlockPos::new(6, y, 2), door).unwrap();
    }
    world.set_block(BlockPos::new(10, 1, 2), trap).unwrap();
    world.set_block(BlockPos::new(12, 1, 2), trap).unwrap();
    let n = 20;
    let mut total_verts = 0usize;
    let mut total_tris = 0usize;
    let start = Instant::now();
    for _ in 0..n {
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let updates = mesher.mesh_dirty(&world, &art, None, None, None);
        for (_, m, _) in &updates {
            total_verts += m.vertex_count();
            total_tris += m.index_count() / 3;
        }
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
    println!(
        "DOOR_MESH_COST_BASELINE iters={n} per_ms={ms:.3} verts={} tris={}",
        total_verts / n,
        total_tris / n
    );
}

/// Water mesh cost (run ignored in release):
/// `cargo test --release -p bread-render --test performance water_mesh_cost_baseline -- --ignored --nocapture`
#[test]
#[ignore]
fn water_mesh_cost_baseline() {
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let stone = registry.find("bread:stone").unwrap();
    let water = registry.find("bread:water").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(BlockPos::new(x, 1, z), water).unwrap();
        }
    }
    let n = 20;
    let mut verts = 0usize;
    let mut tris = 0usize;
    let start = Instant::now();
    for _ in 0..n {
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let updates = mesher.mesh_dirty(&world, &art, None, None, None);
        for (_, m, _) in &updates {
            verts += m.translucent.vertex_count();
            tris += m.translucent.index_count() / 3;
        }
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
    println!(
        "WATER_MESH_COST_BASELINE iters={n} per_ms={ms:.3} verts={} tris={}",
        verts / n,
        tris / n
    );
}

/// Receiver shadow cost (run ignored in release):
/// `cargo test --release -p bread-render --test performance receiver_shadow_cost_baseline -- --ignored --nocapture`
#[test]
#[ignore]
fn receiver_shadow_cost_baseline() {
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let stone = registry.find("bread:stone").unwrap();
    let plant = registry.find("bread:plant").unwrap();
    let pbr = registry.find("bread:pbr_metal").unwrap();
    let water = registry.find("bread:translucent").unwrap();
    let cam = camera();
    let measure = |label: &str, block: StateId, w: u32, h: u32, shadows: bool| -> f64 {
        let core = RendererCore::headless().expect("headless vulkan");
        let mut world = World::new(StateId(0));
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
            }
        }
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(BlockPos::new(x, 1, z), block).unwrap();
            }
        }
        let sections = [SectionPos::new(0, 0, 0)];
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty(sections);
        let updates = mesher.mesh_dirty(&world, &art, None, None, None);
        let mut rw = RenderWorld::new(&core, &atlas, wgpu::Color::BLACK).unwrap();
        rw.set_shadows_enabled(shadows);
        rw.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
        let vp = cam.view_projection();
        rw.set_camera(&core, vp);
        for _ in 0..WARMUP {
            let _ = rw.render_to_texture(&core, vp, w, h).unwrap();
        }
        let start = Instant::now();
        for _ in 0..FRAMES {
            let _ = rw.render_to_texture(&core, vp, w, h).unwrap();
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
        println!("RECV_COST label={label} res={w}x{h} shadows={shadows} ms={ms:.3}");
        ms
    };
    for (label, block) in [
        ("opaque", stone),
        ("cutout", plant),
        ("pbr", pbr),
        ("translucent", water),
    ] {
        for (w, h) in [(320u32, 180u32), (640, 360)] {
            let off = measure(label, block, w, h, false);
            let on = measure(label, block, w, h, true);
            println!(
                "RECV_COST_OVERHEAD label={label} res={w}x{h} overhead_ms={:.3}",
                on - off
            );
        }
    }
}
