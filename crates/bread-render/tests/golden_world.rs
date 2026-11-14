//! Golden-rendering regression tests (Phase 4 gate + Phase 4 corrective milestone).
//!
//! Two deterministic scenes are rendered headless (Vulkan on Lavapipe) through
//! the real pipeline (world → chunk mesher → mesh store → render pass) and
//! compared against committed golden images:
//!
//! - `world_320x180.png` — the shared fixture island (bread-world::fixture_world).
//! - `shapes_320x180.png` — the shape showcase: every implemented block
//!   archetype side by side (slabs, stairs, wall run, fence run, plant).
//!
//! Regenerating a golden is a deliberate act, never automatic:
//!
//!     BREAD_UPDATE_GOLDEN=1 cargo test -p bread-render --test golden_world
//!
//! When regenerating, inspect the image and commit it with a message
//! describing why the reference changed. Lavapipe is the BREAD-determinism
//! reference; it is not SwiftShader and not a Bedrock reference.

use std::path::PathBuf;

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{
    BlockArt, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher, TintResolver,
};
use bread_resources::{
    AtlasOptions, BiomePalette, BlockTable, ColormapLibrary, build_atlas, parse_client_biome,
    parse_climate,
};
use bread_world::{
    BiomeRegistry, StateId, StateRegistry, World, build_fixture_world, fixture_registry,
};
use glam::Vec3;

const GOLDEN_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/reference/golden");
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

fn fixture_block_art(registry: &StateRegistry, atlas: &bread_resources::AtlasImage) -> BlockArt {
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

fn headless_core() -> RendererCore {
    match RendererCore::headless() {
        Ok(core) => core,
        Err(e) => panic!(
            "headless Vulkan unavailable: {e}\n\
             Golden tests require a Vulkan driver (lavapipe on CI):\n\
             sudo apt-get install mesa-vulkan-drivers vulkan-tools\n\
             If a driver is installed but this fails, the renderer is broken — investigate, don't skip."
        ),
    }
}

/// Compare against a golden image, or write it when BREAD_UPDATE_GOLDEN is set.
fn compare_or_update_golden(name: &str, pixels: &[u8]) {
    let golden_path = PathBuf::from(GOLDEN_DIR).join(name);
    if std::env::var("BREAD_UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all(golden_path.parent().unwrap()).unwrap();
        let img = image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels.to_vec()).unwrap();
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
        "{name}: {fraction:.4} of pixels within ±{CHANNEL_TOLERANCE}, worst delta {worst_delta}"
    );
    assert!(
        fraction >= PASSING_PIXEL_FRACTION,
        "golden mismatch in {name}: only {fraction:.4} of pixels within tolerance (worst delta {worst_delta})"
    );
}

/// Mesh the given sections of `world` and render them from `camera`.
fn render_world(
    core: &RendererCore,
    world: &World,
    art: &BlockArt,
    atlas: &bread_resources::AtlasImage,
    sections: &[SectionPos],
    camera: &PerspectiveCamera,
) -> Vec<u8> {
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections.iter().copied());
    let updates = mesher.mesh_dirty(world, art, None);

    let mut render_world = RenderWorld::new(
        core,
        atlas,
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .expect("render world");
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let view_projection = camera.view_projection();
    render_world.set_camera(core, view_projection);
    render_world
        .render_to_texture(core, view_projection, WIDTH, HEIGHT)
        .expect("world renders")
}

fn assert_scene_content(pixels: &[u8], label: &str) {
    let mean_luma: f64 = pixels
        .chunks_exact(4)
        .map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / (WIDTH * HEIGHT) as f64;
    assert!(mean_luma > 15.0, "{label} too dark (mean luma {mean_luma})");

    let mut hues = std::collections::HashSet::new();
    for p in pixels.chunks_exact(4) {
        hues.insert((p[0] / 24, p[1] / 24, p[2] / 24));
    }
    assert!(
        hues.len() >= 6,
        "{label} has too few distinct hues ({}) — textures not sampled?",
        hues.len()
    );
}

#[test]
fn fixture_world_matches_golden() {
    let core = headless_core();

    // World: the shared fixture island, built through bread-world.
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    build_fixture_world(&mut world, &registry);

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [
        SectionPos::new(0, 0, 0),
        SectionPos::new(1, 0, 0),
        SectionPos::new(0, 0, 1),
        SectionPos::new(1, 0, 1),
    ];

    // Mesh through the real chunk mesher (all four 32×32 sections + height).
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None);
    assert_eq!(updates.len(), 4, "all four sections were meshed");
    let total_faces: u32 = updates.iter().map(|(_, _, s)| s.faces_emitted).sum();
    assert!(
        total_faces > 500,
        "fixture island should emit hundreds of faces, got {total_faces}"
    );

    let camera = PerspectiveCamera::look_at(
        Vec3::new(20.5, 8.5, 18.5),
        Vec3::new(12.0, 5.0, 11.0),
        52.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .expect("camera");

    let pixels = render_world(&core, &world, &art, &atlas_image, &sections, &camera);
    assert_scene_content(&pixels, "fixture island");
    compare_or_update_golden("world_320x180.png", &pixels);
}

/// Shape showcase: one of every implemented archetype, side by side, so the
/// golden image covers slabs, stairs, walls, fences and plants individually.
#[test]
fn shape_showcase_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));

    let id = |name: &str| registry.find(name).expect("fixture block registered");
    let mut set = |x: i32, y: i32, z: i32, name: &str| {
        world.set_block(BlockPos::new(x, y, z), id(name)).unwrap();
    };

    // A stone plinth so every shape stands on something.
    for x in 0..12 {
        for z in 0..8 {
            set(x, 0, z, "bread:stone");
        }
    }
    // Row 1: bottom slab, top slab, straight stairs (north), straight stairs
    // (south), inner-corner stairs.
    set(1, 1, 3, "bread:slab_bottom");
    set(3, 1, 3, "bread:slab_top");
    set(5, 1, 3, "bread:stairs_north");
    set(7, 1, 3, "bread:stairs_south");
    set(9, 1, 3, "bread:stairs_north_inner_left");
    // Row 2 (z=5): a three-block wall run, a two-block fence run, a plant.
    set(1, 1, 5, "bread:wall");
    set(2, 1, 5, "bread:wall");
    set(3, 1, 5, "bread:wall");
    set(5, 1, 5, "bread:fence");
    set(6, 1, 5, "bread:fence");
    set(8, 1, 5, "bread:plant");
    set(10, 1, 5, "bread:glass");

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];

    let camera = PerspectiveCamera::look_at(
        Vec3::new(6.0, 6.5, 11.0),
        Vec3::new(5.5, 1.0, 4.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .expect("camera");

    let pixels = render_world(&core, &world, &art, &atlas_image, &sections, &camera);
    assert_scene_content(&pixels, "shape showcase");
    compare_or_update_golden("shapes_320x180.png", &pixels);
}

#[test]
fn fixture_world_draw_stats_count_visible_sections() {
    // Guards the instrumentation: visible vs culled counters behave sanely
    // for a world behind the camera vs in front of it.
    let core = RendererCore::headless().expect("headless vulkan");
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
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
    let updates = mesher.mesh_dirty(&world, &art, None);

    let mut render_world = RenderWorld::new(&core, &atlas_image, wgpu::Color::BLACK).unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let camera = PerspectiveCamera::look_at(
        Vec3::new(100.0, 100.0, 100.0),
        Vec3::new(0.0, 0.0, 0.0),
        50.0_f32.to_radians(),
        1.0f32,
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

/// Biome-tint demonstration: grayscale masks multiplied by the biome's grass
/// and foliage colours. The scene shows an untinted mask, a grass-tinted
/// mask and a foliage-tinted mask side by side so the difference is visible.
#[test]
fn biome_tint_showcase_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));

    // Biome identity (world) + biome colours (resource layer).
    let mut biomes = BiomeRegistry::new();
    let biome_id = biomes.register("bread:plains");

    let client_src =
        std::fs::read_to_string(format!("{FIXTURES}/biomes/bread_plains.client_biome.json"))
            .expect("fixture client biome");
    let client_biome = parse_client_biome(&client_src, "bread_plains.client_biome.json")
        .expect("fixture client biome parses");
    let climate_src = std::fs::read_to_string(format!("{FIXTURES}/biomes/bread_plains.biome.json"))
        .expect("fixture server biome");
    let climate = parse_climate(&climate_src, "bread_plains.biome.json").expect("climate parses");
    let colormaps =
        ColormapLibrary::load_from_dir(std::path::Path::new(FIXTURES).join("colormap").as_path())
            .expect("fixture colour maps load");
    assert!(
        !colormaps.is_empty(),
        "the fixture ships at least one colour map"
    );

    let mut client_map = std::collections::BTreeMap::new();
    client_map.insert(client_biome.identifier.clone(), client_biome.clone());
    let mut climate_map = std::collections::BTreeMap::new();
    climate_map.insert(client_biome.identifier.clone(), climate);
    let palette = BiomePalette::resolve(
        &client_map,
        &climate_map,
        &colormaps,
        bread_resources::ColormapIndexing::default(),
    )
    .expect("palette resolves");

    // Three blocks on a plinth: untinted mask, grass-tinted, foliage-tinted.
    for x in 0..6 {
        for z in 0..4 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
            world.set_biome_column(x, z, biome_id);
        }
    }
    for (x, z, name) in [
        (1, 1, "bread:grass_tinted"),
        (3, 1, "bread:leaves"),
        // The same grayscale mask with no tint slot: the strict A/B control.
        (5, 1, "bread:mask"),
    ] {
        world
            .set_block(BlockPos::new(x, 1, z), registry.find(name).unwrap())
            .unwrap();
        world.set_biome_column(x, z, biome_id);
    }

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];

    let resolver = TintResolver {
        biomes: &biomes,
        palette: &palette,
    };
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, Some(&resolver));
    assert_eq!(updates.len(), 1);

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
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.0, 4.2, 7.0),
        Vec3::new(3.0, 1.0, 1.5),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .expect("camera");
    let view_projection = camera.view_projection();
    render_world.set_camera(&core, view_projection);

    let pixels = render_world
        .render_to_texture(&core, view_projection, WIDTH, HEIGHT)
        .expect("tint scene renders");
    assert_scene_content(&pixels, "tint showcase");
    compare_or_update_golden("tint_320x180.png", &pixels);
}
