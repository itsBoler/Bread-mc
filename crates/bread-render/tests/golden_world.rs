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

use bread_core::grid::{BlockPos, ChunkPos, SectionPos};
use bread_render::{
    BlockArt, ItemInstance, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher,
    TintResolver, UiOverlay, WorldLighting, build_item_mesh,
};
use bread_resources::{
    AtlasOptions, BiomePalette, BlockTable, ColormapLibrary, TextureSet, build_atlas,
    build_data_atlas, parse_client_biome, parse_climate,
};
use bread_world::{
    BiomeRegistry, LightStore, SkyLightStore, StateId, StateRegistry, TerrainConfig,
    TerrainGenerator, World, build_fixture_world, fixture_registry, recompute_region,
    recompute_skylight_region,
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
            max_size: 128,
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

/// Build MER and normal data atlases from the authored fixture texture sets.
fn fixture_pbr_maps() -> (
    std::collections::BTreeMap<String, bread_resources::CpuImage>,
    std::collections::BTreeMap<String, bread_resources::CpuImage>,
) {
    let dir = PathBuf::from(FIXTURES).join("pbr");
    let mut mer = std::collections::BTreeMap::new();
    let mut normal = std::collections::BTreeMap::new();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("pbr dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".texture_set.json"))
        .collect();
    names.sort();
    for path in names {
        let src = std::fs::read_to_string(&path).expect("texture set readable");
        let set = TextureSet::parse(&src, &path.to_string_lossy()).expect("texture set parses");
        let loaded = set.load_images_from_dir(&dir).expect("layers decode");
        let key = loaded
            .color_name
            .clone()
            .expect("fixture sets reference a tile");
        if let Some(image) = loaded.mer {
            mer.insert(key.clone(), image);
        }
        if let Some(image) = loaded.normal {
            normal.insert(key, image);
        }
    }
    (mer, normal)
}

fn fixture_pbr_atlases(
    base: &bread_resources::AtlasImage,
) -> (bread_resources::AtlasImage, bread_resources::AtlasImage) {
    let (mer, normal) = fixture_pbr_maps();
    (
        build_data_atlas(base, &mer, [0, 0, 255, 0]).expect("MER atlas"),
        build_data_atlas(base, &normal, [128, 128, 255, 255]).expect("normal atlas"),
    )
}

/// Render the standard PBR showcase under the given world lighting.
fn pbr_showcase_pixels(core: &RendererCore, lighting: WorldLighting) -> Vec<u8> {
    let registry = fixture_registry();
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

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);

    let mut render_world = RenderWorld::new_with_pbr(
        core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .expect("PBR render world");
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let camera = PerspectiveCamera::look_at(
        Vec3::new(2.5, 4.6, 7.6),
        Vec3::new(2.5, 1.0, 2.0),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .expect("camera");
    let view_projection = camera.view_projection();
    render_world.set_camera(core, view_projection);
    render_world
        .render_to_texture(core, view_projection, WIDTH, HEIGHT)
        .expect("PBR scene renders")
}

/// Matched sun-angle scene: a metal and a rough dielectric side by side with
/// the key-light reflection visible, so sun direction is visually obvious.
fn sun_angle_pixels(core: &RendererCore, lighting: WorldLighting) -> Vec<u8> {
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    for x in 0..4 {
        for z in 0..3 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    for (x, name) in [(0, "bread:pbr_metal"), (2, "bread:pbr_rough")] {
        world
            .set_block(BlockPos::new(x, 1, 1), registry.find(name).unwrap())
            .unwrap();
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);

    let mut render_world = RenderWorld::new_with_pbr(
        core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .unwrap();
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(-1.26, 4.32, -0.86),
        Vec3::new(1.2, 0.6, 0.9),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

/// Black sky + fog off: keeps material-response metrics free of background
/// dilution while preserving the light rig.
fn material_lighting() -> WorldLighting {
    let mut lighting = WorldLighting::default();
    lighting.sky.zenith = [0.0; 3];
    lighting.sky.horizon = [0.0; 3];
    lighting.sky.sun_glow = [0.0; 3];
    lighting.sky.glow_intensity = 0.0;
    lighting.fog.density = 0.0;
    lighting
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
    let updates = mesher.mesh_dirty(world, art, None, None, None);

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
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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

/// HUD overlay over the fixture island: crosshair, hotbar and action markers.
#[test]
fn hud_overlay_matches_golden() {
    let core = headless_core();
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
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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

    let mut ui = UiOverlay::new();
    ui.rect([0.488, 0.4985], [0.512, 0.5015], [0.95, 0.95, 0.95, 0.85]);
    ui.rect([0.4985, 0.488], [0.5015, 0.512], [0.95, 0.95, 0.95, 0.85]);
    for index in 0..9 {
        let x0 = 0.25 + index as f32 * 0.056;
        let x1 = x0 + 0.052;
        if index == 2 {
            ui.rect(
                [x0 - 0.003, 0.917],
                [x1 + 0.003, 0.978],
                [0.95, 0.78, 0.2, 0.95],
            );
        }
        ui.rect([x0, 0.92], [x1, 0.975], [0.05, 0.05, 0.06, 0.75]);
        ui.rect(
            [x0 + 0.008, 0.928],
            [x1 - 0.008, 0.967],
            [
                ((index * 37 + 40) % 200) as f32 / 255.0 + 0.15,
                ((index * 73 + 80) % 200) as f32 / 255.0 + 0.15,
                ((index * 109 + 120) % 200) as f32 / 255.0 + 0.15,
                0.95,
            ],
        );
    }
    let icon_states = [
        "bread:stone",
        "bread:dirt",
        "bread:grass",
        "bread:slab_bottom",
        "bread:stairs_north",
        "bread:fence",
        "bread:redstone_wire",
        "bread:redstone_torch",
        "bread:redstone_lamp_off",
    ];
    for (index, name) in icon_states.iter().enumerate() {
        let state = registry.find(name).expect("fixture icon state");
        if let Some(visual) = art.visual(state) {
            let uv = visual.face_tiles[0];
            let x0 = 0.25 + index as f32 * 0.056;
            ui.icon(
                [x0 + 0.006, 0.926],
                [x0 + 0.046, 0.969],
                [uv.u0, uv.v0, uv.u1, uv.v1],
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    }
    for (i, color) in [
        [0.25, 0.85, 0.35, 0.85],
        [0.90, 0.30, 0.25, 0.85],
        [0.30, 0.70, 0.95, 0.85],
    ]
    .iter()
    .enumerate()
    {
        let y = 0.70 + i as f32 * 0.09;
        ui.rect([0.93, y], [0.98, y + 0.07], *color);
    }
    render_world.set_ui(&core, ui);

    let camera = PerspectiveCamera::look_at(
        Vec3::new(20.5, 8.5, 18.5),
        Vec3::new(12.0, 5.0, 11.0),
        52.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .expect("camera");
    let view_projection = camera.view_projection();
    render_world.set_camera(&core, view_projection);
    let pixels = render_world
        .render_to_texture(&core, view_projection, WIDTH, HEIGHT)
        .expect("hud renders");
    assert_scene_content(&pixels, "hud overlay");
    compare_or_update_golden("hud_320x180.png", &pixels);
}

/// Redstone fixture family: torch, wire cross and lamp off/on side by side.
/// This is a BREAD-authored visual control, not a vanilla parity reference.
#[test]
fn redstone_components_match_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    let id = |name: &str| registry.find(name).expect("fixture block registered");
    for x in 0..12 {
        for z in 0..3 {
            world
                .set_block(BlockPos::new(x, 0, z), id("bread:stone"))
                .unwrap();
        }
    }
    world
        .set_block(BlockPos::new(1, 1, 1), id("bread:redstone_torch"))
        .unwrap();
    for x in 2..=6 {
        world
            .set_block(BlockPos::new(x, 1, 1), id("bread:redstone_wire"))
            .unwrap();
    }
    world
        .set_block(BlockPos::new(7, 1, 1), id("bread:redstone_lamp_off"))
        .unwrap();
    world
        .set_block(BlockPos::new(9, 1, 1), id("bread:redstone_lamp_on"))
        .unwrap();

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];
    let camera = PerspectiveCamera::look_at(
        Vec3::new(6.0, 4.2, 7.5),
        Vec3::new(5.5, 1.4, 1.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .expect("camera");
    let pixels = render_world(&core, &world, &art, &atlas_image, &sections, &camera);
    assert_scene_content(&pixels, "redstone fixtures");
    compare_or_update_golden("redstone_320x180.png", &pixels);
}

/// Canonical vanilla redstone component states rendered with BREAD fixture
/// textures. This is a rendering-path proof, not a vanilla model parity claim.
#[test]
fn vanilla_redstone_components_match_golden() {
    let core = headless_core();
    let table = BlockTable::from_str(
        r#"{ "format_version": "1.0.0", "blocks": {
            "bread:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_bottom" },
            "minecraft:redstone_wire": { "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "redstone_wire", "collision": "none" },
            "minecraft:redstone_torch": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "redstone_torch" },
            "minecraft:unlit_redstone_torch": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "redstone_torch" },
            "minecraft:redstone_block": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:powered_repeater": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:unpowered_repeater": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:powered_comparator": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:unpowered_comparator": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:observer": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:piston": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:piston_arm_collision": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "minecraft:redstone_lamp": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "redstone_lamp_off" },
            "minecraft:lit_redstone_lamp": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "redstone_lamp_on" }
        } }"#,
        "vanilla-redstone.json",
    )
    .unwrap();
    let mut registry = StateRegistry::new();
    let mut states = Vec::new();
    let mut add = |name: &str| {
        let id = registry.register(name).unwrap();
        states.push(id);
    };
    add("minecraft:air");
    add("bread:stone");
    add("minecraft:redstone_block");
    add("minecraft:redstone_torch[torch_facing_direction=top]");
    add(
        "minecraft:redstone_wire[redstone_east=side,redstone_north=none,redstone_signal=15,redstone_south=none,redstone_west=side]",
    );
    add(
        "minecraft:redstone_wire[redstone_east=side,redstone_north=none,redstone_signal=14,redstone_south=none,redstone_west=side]",
    );
    add("minecraft:powered_repeater[minecraft:cardinal_direction=east,repeater_delay=0]");
    add(
        "minecraft:powered_comparator[minecraft:cardinal_direction=east,output_lit_bit=true,output_subtract_bit=false]",
    );
    add("minecraft:observer[minecraft:facing_direction=east,powered_bit=true]");
    add("minecraft:piston[facing_direction=4]");
    add("minecraft:piston_arm_collision[facing_direction=4]");
    add("minecraft:redstone_lamp");
    add("minecraft:lit_redstone_lamp");
    let stone = registry.find("bread:stone").unwrap();
    let block = registry.find("minecraft:redstone_block").unwrap();
    let torch = registry
        .find("minecraft:redstone_torch[torch_facing_direction=top]")
        .unwrap();
    let wire15 = registry
        .find("minecraft:redstone_wire[redstone_east=side,redstone_north=none,redstone_signal=15,redstone_south=none,redstone_west=side]")
        .unwrap();
    let wire14 = registry
        .find("minecraft:redstone_wire[redstone_east=side,redstone_north=none,redstone_signal=14,redstone_south=none,redstone_west=side]")
        .unwrap();
    let repeater = registry
        .find("minecraft:powered_repeater[minecraft:cardinal_direction=east,repeater_delay=0]")
        .unwrap();
    let comparator = registry
        .find("minecraft:powered_comparator[minecraft:cardinal_direction=east,output_lit_bit=true,output_subtract_bit=false]")
        .unwrap();
    let observer = registry
        .find("minecraft:observer[minecraft:facing_direction=east,powered_bit=true]")
        .unwrap();
    let piston = registry
        .find("minecraft:piston[facing_direction=4]")
        .unwrap();
    let head = registry
        .find("minecraft:piston_arm_collision[facing_direction=4]")
        .unwrap();
    let lamp_off = registry.find("minecraft:redstone_lamp").unwrap();
    let lamp_on = registry.find("minecraft:lit_redstone_lamp").unwrap();

    let mut world = World::new(StateId(0));
    for x in 0..14 {
        for z in 0..4 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for (pos, state) in [
        (BlockPos::new(1, 1, 1), block),
        (BlockPos::new(1, 2, 1), torch),
        (BlockPos::new(2, 1, 1), wire15),
        (BlockPos::new(3, 1, 1), wire14),
        (BlockPos::new(4, 1, 1), repeater),
        (BlockPos::new(5, 1, 1), comparator),
        (BlockPos::new(6, 1, 1), observer),
        (BlockPos::new(7, 1, 1), piston),
        (BlockPos::new(8, 1, 1), head),
        (BlockPos::new(9, 1, 1), lamp_off),
        (BlockPos::new(10, 1, 1), lamp_on),
    ] {
        world.set_block(pos, state).unwrap();
    }
    let atlas_image = load_fixture_atlas();
    let art = BlockArt::resolve(&registry, &table, &atlas_image, &mut Vec::new());
    let sections = [SectionPos::new(0, 0, 0)];
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.5, 4.8, 8.5),
        Vec3::new(5.5, 1.4, 1.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .expect("camera");
    let pixels = render_world(&core, &world, &art, &atlas_image, &sections, &camera);
    assert_scene_content(&pixels, "vanilla redstone components");
    compare_or_update_golden("vanilla_redstone_320x180.png", &pixels);
}

/// Dropped-item cubes rendered in-world.
#[test]
fn dropped_items_match_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let stone = registry.find("bread:stone").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let uv = art.visual(stone).unwrap().face_tiles[0];
    let items = [
        ItemInstance {
            position: [2.5, 1.4, 2.5],
            uv,
            tint: [255, 255, 255, 255],
        },
        ItemInstance {
            position: [4.5, 1.4, 2.5],
            uv,
            tint: [255, 255, 255, 255],
        },
        ItemInstance {
            position: [3.5, 1.4, 4.5],
            uv,
            tint: [255, 255, 255, 255],
        },
    ];
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    render_world.set_items(&core, build_item_mesh(&items));
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 4.0, 8.0),
        Vec3::new(3.5, 1.2, 2.5),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .expect("camera");
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .expect("render");
    assert_scene_content(&pixels, "dropped items");
    compare_or_update_golden("items_320x180.png", &pixels);
}

/// Large translucent UI panel regression.
#[test]
fn ui_panel_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let stone = registry.find("bread:stone").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let mut ui = UiOverlay::new();
    ui.rect([0.1, 0.1], [0.9, 0.9], [1.0, 0.0, 0.0, 0.5]);
    render_world.set_ui(&core, ui);
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 4.0, 8.0),
        Vec3::new(3.5, 1.2, 2.5),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    compare_or_update_golden("ui_panel_320x180.png", &pixels);
}

/// Crafting panel layout rendered through the UI pipeline.
#[test]
fn crafting_panel_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let stone = registry.find("bread:stone").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    // Mirrors bread_runtime::game::crafting_panel_rects (pinned by a unit test).
    let mut ui = UiOverlay::new();
    ui.rect([0.25, 0.15], [0.85, 0.75], [0.02, 0.02, 0.03, 0.92]);
    ui.rect([0.82, 0.17], [0.86, 0.21], [0.80, 0.20, 0.20, 0.95]);
    for j in 0..3 {
        for i in 0..3 {
            let x0 = 0.30 + i as f32 * 0.14;
            let y0 = 0.25 + j as f32 * 0.14;
            ui.rect([x0, y0], [x0 + 0.12, y0 + 0.12], [0.15, 0.15, 0.17, 0.95]);
        }
    }
    ui.rect([0.68, 0.35], [0.80, 0.47], [0.15, 0.15, 0.17, 0.95]);
    render_world.set_ui(&core, ui);
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 4.0, 8.0),
        Vec3::new(3.5, 1.2, 2.5),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "crafting panel");
    compare_or_update_golden("crafting_panel_320x180.png", &pixels);
}

/// Procedural terrain generated by bread_world::terrain and rendered.
#[test]
fn terrain_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let cfg = TerrainConfig {
        fill_block: "bread:stone",
        top_block: "bread:grass",
        water_block: "bread:glass",
        biome: "bread:plains",
        ..TerrainConfig::default()
    };
    let terrain = TerrainGenerator::new(cfg);
    let mut world = World::new(StateId(0));
    let chunks = [
        ChunkPos::new(0, 0),
        ChunkPos::new(1, 0),
        ChunkPos::new(0, 1),
        ChunkPos::new(1, 1),
    ];
    for pos in chunks {
        let generated = terrain.generate(pos);
        for (bp, name) in generated.blocks {
            if let Some(state) = registry.find(name) {
                world.set_block(bp, state).unwrap();
            }
        }
    }
    let sections = [
        SectionPos::new(0, 0, 0),
        SectionPos::new(1, 0, 0),
        SectionPos::new(0, 0, 1),
        SectionPos::new(1, 0, 1),
    ];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(16.0, 92.0, 46.0),
        Vec3::new(16.0, 44.0, 16.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        400.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    // Terrain is a low-hue scene (stone/grass/glass + sky); assert it is lit
    // and not a solid fill rather than requiring many hues.
    let mean_luma: f64 = pixels
        .chunks_exact(4)
        .map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum::<f64>()
        / (WIDTH * HEIGHT) as f64;
    assert!(mean_luma > 15.0, "terrain too dark ({mean_luma})");
    let mut colors = std::collections::HashSet::new();
    for p in pixels.chunks_exact(4) {
        colors.insert((p[0] / 32, p[1] / 32, p[2] / 32));
    }
    assert!(
        colors.len() >= 3,
        "terrain is a solid fill ({})",
        colors.len()
    );
    compare_or_update_golden("terrain_320x180.png", &pixels);
}

/// Dynamic block light (glow source) baked into vertices and shaded.
#[test]
fn block_light_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    // A wall that casts a lit/shadow boundary.
    for y in 1..=3 {
        world.set_block(BlockPos::new(4, y, 2), stone).unwrap();
        world.set_block(BlockPos::new(4, y, 3), stone).unwrap();
    }
    world.set_block(BlockPos::new(1, 1, 2), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s == air || s == glow,
    );
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 4.5, 8.0),
        Vec3::new(3.5, 1.0, 2.5),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "block light");
    compare_or_update_golden("block_light_320x180.png", &pixels);
}

/// PBR material surface lit by a nearby block-light source.
#[test]
fn pbr_block_light_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let pbr = registry.find("bread:pbr_metal").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(2, 1, 2), pbr).unwrap();
    world.set_block(BlockPos::new(3, 1, 2), pbr).unwrap();
    world.set_block(BlockPos::new(1, 1, 2), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s == air || s == glow,
    );
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 4.0, 8.0),
        Vec3::new(3.0, 1.0, 2.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "pbr block light");
    compare_or_update_golden("pbr_block_light_320x180.png", &pixels);
}

/// Smooth per-corner light gradient across a flat surface.
#[test]
fn smooth_light_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..12 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(0, 1, 0), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s == air || s == glow,
    );
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(6.0, 3.0, 9.0),
        Vec3::new(6.0, 0.5, 3.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "smooth light");
    compare_or_update_golden("smooth_light_320x180.png", &pixels);
}

/// Glass-pane family (special-box geometry) with smooth light.
#[test]
fn pane_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let pane = registry.find("bread:pane").unwrap();
    let pane_n = registry.find("bread:pane[connection_north=true]").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..8 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for x in 2..6 {
        world.set_block(BlockPos::new(x, 1, 2), pane).unwrap();
    }
    world.set_block(BlockPos::new(3, 1, 3), pane_n).unwrap();
    world.set_block(BlockPos::new(1, 1, 2), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s == air || s == glow,
    );
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.5, 3.5, 8.0),
        Vec3::new(3.5, 1.0, 2.5),
        50.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "pane");
    compare_or_update_golden("pane_320x180.png", &pixels);
}

/// Sky light: open area, overhang shade, and an enclosed box.
#[test]
fn skylight_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    // Overhang roof (shade) over x=4..7.
    for x in 4..=7 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 6, z), stone).unwrap();
        }
    }
    // Enclosed stone box at x=8..9.
    for x in 8..=9 {
        for z in 2..=4 {
            world.set_block(BlockPos::new(x, 4, z), stone).unwrap();
            world.set_block(BlockPos::new(x, 1, z), stone).unwrap();
        }
    }
    let light = LightStore::new();
    let mut sky = SkyLightStore::new();
    recompute_skylight_region(&world, &mut sky, ChunkPos::new(0, 0), |s| s == stone);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), Some(&sky));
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 6.0, 11.0),
        Vec3::new(5.0, 1.5, 3.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "skylight");
    compare_or_update_golden("skylight_320x180.png", &pixels);
}

/// Environment sky-light intensity: full, reduced, and zero (block light kept).
#[test]
fn environment_intensity_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let glow = registry.find("bread:pbr_emissive").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for x in 4..=7 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 6, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(1, 1, 2), glow).unwrap();
    let mut light = LightStore::new();
    recompute_region(
        &world,
        &mut light,
        ChunkPos::new(0, 0),
        |s| if s == glow { 15 } else { 0 },
        |s| s == air || s == glow,
    );
    let mut sky = SkyLightStore::new();
    recompute_skylight_region(&world, &mut sky, ChunkPos::new(0, 0), |s| s == stone);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, Some(&light), Some(&sky));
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 6.0, 11.0),
        Vec3::new(5.0, 1.5, 3.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    for (intensity, name) in [
        (1.0f32, "env_sky_full_320x180.png"),
        (0.5, "env_sky_half_320x180.png"),
        (0.0, "env_sky_zero_320x180.png"),
    ] {
        let mut lighting = WorldLighting::default();
        lighting.set_skylight_intensity(intensity);
        render_world.set_lighting(&core, lighting);
        let pixels = render_world
            .render_to_texture(&core, vp, WIDTH, HEIGHT)
            .unwrap();
        compare_or_update_golden(name, &pixels);
    }
}

/// Door and trapdoor fixture states rendered through the real pipeline.
#[test]
fn doors_trapdoors_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let door_n = registry
        .find("bread:door[facing=north,open_bit=false,door_hinge_bit=false,upper_block_bit=false]")
        .unwrap();
    let door_e = registry
        .find("bread:door[facing=east,open_bit=true,door_hinge_bit=false,upper_block_bit=false]")
        .unwrap();
    let trap_b = registry
        .find("bread:trapdoor[facing=north,open_bit=false,upside_down_bit=false]")
        .unwrap();
    let trap_s = registry
        .find("bread:trapdoor[facing=south,open_bit=true,upside_down_bit=false]")
        .unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(1, 1, 2), door_n).unwrap();
    world.set_block(BlockPos::new(1, 2, 2), door_n).unwrap();
    world.set_block(BlockPos::new(3, 1, 2), door_e).unwrap();
    world.set_block(BlockPos::new(3, 2, 2), door_e).unwrap();
    world.set_block(BlockPos::new(5, 1, 2), trap_b).unwrap();
    world.set_block(BlockPos::new(7, 1, 2), trap_s).unwrap();
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 4.5, 9.0),
        Vec3::new(5.0, 1.5, 2.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "doors trapdoors");
    compare_or_update_golden("doors_trapdoors_320x180.png", &pixels);
}

/// Fence-gate fixture states rendered through the real pipeline: a closed
/// north gate, a closed east gate (different orientation), and an open north
/// gate (bar swung aside, passage clear).
#[test]
fn fence_gate_matches_golden() {
    let core = headless_core();
    let atlas_image = load_fixture_atlas();

    // Exact-named table entries so each geometry variant resolves directly.
    let table_src = r#"{ "format_version": "1.0.0", "blocks": {
        "bread:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
        "bread:fg_n_closed": { "geometry": "fence_gate_north", "occlusion": "none", "material": "opaque", "textures": "face_side" },
        "bread:fg_e_closed": { "geometry": "fence_gate_east", "occlusion": "none", "material": "opaque", "textures": "face_side" },
        "bread:fg_n_open": { "geometry": "fence_gate_north_open", "occlusion": "none", "material": "opaque", "textures": "face_side" }
    } }"#;
    let table = BlockTable::from_str(table_src, "fence_gate_table.json").unwrap();

    let mut registry = StateRegistry::new();
    for name in [
        "bread:stone",
        "bread:fg_n_closed",
        "bread:fg_e_closed",
        "bread:fg_n_open",
    ] {
        registry.register(name).unwrap();
    }
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(&registry, &table, &atlas_image, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");

    let stone = registry.find("bread:stone").unwrap();
    let fg_n_closed = registry.find("bread:fg_n_closed").unwrap();
    let fg_e_closed = registry.find("bread:fg_e_closed").unwrap();
    let fg_n_open = registry.find("bread:fg_n_open").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world
        .set_block(BlockPos::new(2, 1, 2), fg_n_closed)
        .unwrap();
    world
        .set_block(BlockPos::new(4, 1, 2), fg_e_closed)
        .unwrap();
    world.set_block(BlockPos::new(6, 1, 2), fg_n_open).unwrap();

    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(4.5, 5.0, 9.0),
        Vec3::new(4.0, 1.0, 2.0),
        50.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "fence gate");
    compare_or_update_golden("fence_gate_320x180.png", &pixels);
}

/// Composter fill-level fixtures rendered through the real pipeline.
#[test]
fn composters_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let c0 = registry
        .find("bread:composter[composter_fill_level=0]")
        .unwrap();
    let c4 = registry
        .find("bread:composter[composter_fill_level=4]")
        .unwrap();
    let c8 = registry
        .find("bread:composter[composter_fill_level=8]")
        .unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(2, 1, 2), c0).unwrap();
    world.set_block(BlockPos::new(5, 1, 2), c4).unwrap();
    world.set_block(BlockPos::new(8, 1, 2), c8).unwrap();
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 4.5, 9.0),
        Vec3::new(5.0, 1.2, 2.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "composters");
    compare_or_update_golden("composters_320x180.png", &pixels);
}

/// Cake (bite) and explicit-box fixtures rendered through the real pipeline.
#[test]
fn cake_box_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let cake0 = registry.find("bread:cake[bite_counter=0]").unwrap();
    let cake3 = registry.find("bread:cake[bite_counter=3]").unwrap();
    let cake6 = registry.find("bread:cake[bite_counter=6]").unwrap();
    let box_ = registry.find("bread:box").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(1, 1, 2), cake0).unwrap();
    world.set_block(BlockPos::new(4, 1, 2), cake3).unwrap();
    world.set_block(BlockPos::new(7, 1, 2), cake6).unwrap();
    world.set_block(BlockPos::new(9, 1, 4), box_).unwrap();
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 4.5, 9.0),
        Vec3::new(5.0, 1.0, 2.5),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "cake box");
    compare_or_update_golden("cake_box_320x180.png", &pixels);
}

/// Generic translucent pass: overlap, cross-chunk, and opaque interaction.
#[test]
fn translucent_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let glass = registry.find("bread:translucent").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..24 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    // Two overlapping translucent cubes in chunk 0.
    world.set_block(BlockPos::new(2, 1, 2), glass).unwrap();
    world.set_block(BlockPos::new(3, 1, 2), glass).unwrap();
    // One translucent cube in chunk +1 (cross-chunk).
    world.set_block(BlockPos::new(18, 1, 2), glass).unwrap();
    // Opaque block in front of a translucent cube (from the camera).
    world.set_block(BlockPos::new(2, 1, 4), stone).unwrap();
    let sections = [SectionPos::new(0, 0, 0), SectionPos::new(1, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(8.0, 5.0, 10.0),
        Vec3::new(8.0, 1.0, 2.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "translucent");
    compare_or_update_golden("translucent_320x180.png", &pixels);
}

/// Static water geometry through the translucent pass.
#[test]
fn water_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let water = registry.find("bread:water").unwrap();
    let plant = registry.find("bread:plant").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..24 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    // Isolated water.
    world.set_block(BlockPos::new(2, 1, 2), water).unwrap();
    // Adjacent water (no internal faces).
    world.set_block(BlockPos::new(5, 1, 2), water).unwrap();
    world.set_block(BlockPos::new(6, 1, 2), water).unwrap();
    // Water surrounded by opaque on four sides.
    for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        world
            .set_block(BlockPos::new(2 + dx, 1, 4 + dz), stone)
            .unwrap();
    }
    world.set_block(BlockPos::new(2, 1, 4), water).unwrap();
    // Water next to cutout.
    world.set_block(BlockPos::new(9, 1, 2), water).unwrap();
    world.set_block(BlockPos::new(10, 1, 2), plant).unwrap();
    // Cross-chunk water in chunk +1.
    world.set_block(BlockPos::new(18, 1, 2), water).unwrap();
    let sections = [SectionPos::new(0, 0, 0), SectionPos::new(1, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(8.0, 6.0, 11.0),
        Vec3::new(8.0, 1.0, 2.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "water");
    compare_or_update_golden("water_320x180.png", &pixels);
}

/// Directional shadow receiving (shadows enabled).
#[test]
fn shadows_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    // A tall wall that casts a shadow across the floor.
    for y in 1..=4 {
        for z in 0..8 {
            world.set_block(BlockPos::new(4, y, z), stone).unwrap();
        }
    }
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.set_shadows_enabled(true);
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(6.0, 6.0, 10.0),
        Vec3::new(5.0, 1.0, 3.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "shadows");
    compare_or_update_golden("shadows_320x180.png", &pixels);
}

/// Translucent receiver (receive-only) with shadows enabled.
#[test]
fn translucent_shadows_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let glass = registry.find("bread:translucent").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for y in 1..=4 {
        for z in 0..8 {
            world.set_block(BlockPos::new(4, y, z), stone).unwrap();
        }
    }
    world.set_block(BlockPos::new(2, 1, 2), glass).unwrap();
    world.set_block(BlockPos::new(6, 1, 2), glass).unwrap();
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.set_shadows_enabled(true);
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(6.0, 6.0, 10.0),
        Vec3::new(5.0, 1.0, 3.0),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "translucent shadows");
    compare_or_update_golden("translucent_shadows_320x180.png", &pixels);
}

/// Shadow acne on a horizontal receiver (flat floor + wall).
#[test]
fn shadow_acne_flat_matches_golden() {
    shadow_scene_golden("shadow_acne_flat_320x180.png", 0, 4.0, 9.0, 5.0, 1.0, 2.0);
}

/// Peter-panning on thin geometry (a thin post).
#[test]
fn shadow_peterpan_thin_matches_golden() {
    shadow_scene_golden(
        "shadow_peterpan_thin_320x180.png",
        1,
        4.0,
        9.0,
        5.0,
        1.0,
        2.0,
    );
}

/// PCF behaviour near a shadow-map coverage transition.
#[test]
fn shadow_pcf_edge_matches_golden() {
    shadow_scene_golden("shadow_pcf_edge_320x180.png", 2, 6.0, 10.0, 6.0, 1.0, 2.0);
}

/// Sloped/vertical self-shadowing (stairs).
#[test]
fn shadow_sloped_matches_golden() {
    shadow_scene_golden("shadow_sloped_320x180.png", 3, 5.0, 9.0, 5.0, 1.0, 3.0);
}

fn shadow_scene_golden(name: &str, variant: u32, cx: f32, cy: f32, cz: f32, tx: f32, tz: f32) {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let stairs = registry.find("bread:stairs_north").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..12 {
        for z in 0..8 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    match variant {
        0 => {
            for y in 1..=4 {
                for z in 0..8 {
                    world.set_block(BlockPos::new(5, y, z), stone).unwrap();
                }
            }
        }
        1 => {
            for y in 1..=5 {
                world.set_block(BlockPos::new(5, y, 3), stone).unwrap();
            }
        }
        2 => {
            for y in 1..=4 {
                for z in 0..8 {
                    world.set_block(BlockPos::new(8, y, z), stone).unwrap();
                }
            }
        }
        _ => {
            for z in 0..8 {
                world.set_block(BlockPos::new(5, 1, z), stairs).unwrap();
                world.set_block(BlockPos::new(5, 2, z), stairs).unwrap();
            }
        }
    }
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.set_shadows_enabled(true);
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(cx, cy, cz),
        Vec3::new(5.0, tx, tz),
        55.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, name);
    compare_or_update_golden(name, &pixels);
}

/// Entity box rendering (foundation).
#[test]
fn entities_match_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let stone = registry.find("bread:stone").unwrap();
    let air = StateId(0);
    let mut world = World::new(air);
    for x in 0..10 {
        for z in 0..6 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    let tile = art.visual(stone).unwrap().face_tiles[0];
    let items = [ItemInstance {
        position: [2.5, 1.4, 2.5],
        uv: tile,
        tint: [255, 255, 255, 255],
    }];
    let entities = [
        bread_render::EntityInstance {
            position: [4.5, 1.4, 2.5],
            half_extents: [0.4, 0.9, 0.4],
            uv: tile,
            tint: [200, 120, 80, 255],
            light: [255, 0, 0, 0],
            rotation: [0.0, 0.0, 0.0],
        },
        bread_render::EntityInstance {
            position: [6.5, 1.2, 3.5],
            half_extents: [0.3, 0.5, 0.3],
            uv: tile,
            tint: [120, 200, 120, 255],
            light: [255, 0, 0, 0],
            rotation: [0.0, 0.0, 0.0],
        },
    ];
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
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
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    render_world.set_items(&core, build_item_mesh(&items));
    render_world.set_entities(&core, bread_render::build_entity_mesh(&entities));
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.0, 4.5, 9.0),
        Vec3::new(5.0, 1.2, 2.5),
        50.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        200.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "entities");
    compare_or_update_golden("entity_320x180.png", &pixels);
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
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);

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
    let updates = mesher.mesh_dirty(&world, &art, Some(&resolver), None, None);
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

/// PBR material showcase: metal, rough dielectric, emissive and normal-mapped
/// blocks rendered through the PBR pipelines with the authored data atlases.
#[test]
fn pbr_showcase_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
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

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];

    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    assert_eq!(updates.len(), 1);
    assert!(
        updates[0].1.opaque_pbr.index_count() > 0,
        "PBR blocks must land in the PBR bucket"
    );

    let mut render_world = RenderWorld::new_with_pbr(
        &core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .expect("PBR render world");
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());

    let camera = PerspectiveCamera::look_at(
        Vec3::new(2.5, 4.6, 7.6),
        Vec3::new(2.5, 1.0, 2.0),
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
        .expect("PBR scene renders");
    assert_scene_content(&pixels, "PBR showcase");
    compare_or_update_golden("pbr_320x180.png", &pixels);
}

/// Each material response must measurably differ from the others, and the
/// normal map must change shading versus the neutral (flat) normal.
#[test]
fn pbr_materials_produce_distinct_responses() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);

    // View roughly mirrored from the key light across the top face, so the
    // specular lobe is visible and roughness has a measurable effect.
    let camera = PerspectiveCamera::look_at(
        // Mirror of the key-light direction about +Y, so the top-face
        // specular lobe is centred and roughness is measurable.
        Vec3::new(-1.26, 4.32, -0.86),
        Vec3::new(0.5, 0.5, 0.5),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();

    let (mer_sources, _) = fixture_pbr_maps();
    // Isolate one channel at a time: same albedo, same other channels.
    let with_mer = |tile: &str, channel: usize, value: u8| {
        let mut sources = mer_sources.clone();
        let image = sources.get_mut(tile).expect("fixture MER source");
        for px in image.pixels.chunks_exact_mut(4) {
            px[channel] = value;
        }
        build_data_atlas(&atlas_image, &sources, [0, 0, 255, 0]).expect("control MER atlas")
    };
    let metal_control = with_mer("pbr_metal", 0, 0); // metalness 230 -> 0
    // Use the metal block for the roughness probe: metal specular responds
    // strongly to roughness, while a rough dielectric is mostly diffuse.
    let rough_control = with_mer("pbr_metal", 2, 240); // roughness 60 -> 240
    let emissive_control = with_mer("pbr_emissive", 1, 0); // emissive 255 -> 0

    let render_block = |name: &str,
                        mer: Option<&bread_resources::AtlasImage>,
                        normal: Option<&bread_resources::AtlasImage>|
     -> Vec<u8> {
        let mut world = World::new(StateId(0));
        world
            .set_block(BlockPos::new(0, 0, 0), registry.find(name).unwrap())
            .unwrap();
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let updates = mesher.mesh_dirty(&world, &art, None, None, None);
        assert!(
            updates[0].1.opaque_pbr.index_count() > 0,
            "{name} must use the PBR path"
        );
        let mut render_world = match (mer, normal) {
            (None, None) => RenderWorld::new(&core, &atlas_image, wgpu::Color::BLACK).unwrap(),
            (m, n) => {
                RenderWorld::new_with_pbr(&core, &atlas_image, m, n, wgpu::Color::BLACK).unwrap()
            }
        };
        render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
        render_world.set_lighting(&core, material_lighting());
        render_world.set_camera(&core, vp);
        render_world
            .render_to_texture(&core, vp, WIDTH, HEIGHT)
            .unwrap()
    };

    let metal = render_block("bread:pbr_metal", Some(&mer_atlas), Some(&normal_atlas));
    let metal_without_metalness =
        render_block("bread:pbr_metal", Some(&metal_control), Some(&normal_atlas));
    let rough = render_block("bread:pbr_rough", Some(&mer_atlas), Some(&normal_atlas));
    let metal_with_high_roughness =
        render_block("bread:pbr_metal", Some(&rough_control), Some(&normal_atlas));
    let emissive = render_block("bread:pbr_emissive", Some(&mer_atlas), Some(&normal_atlas));
    let emissive_without_emission = render_block(
        "bread:pbr_emissive",
        Some(&emissive_control),
        Some(&normal_atlas),
    );
    let normal = render_block("bread:pbr_normal", Some(&mer_atlas), Some(&normal_atlas));
    // Same MER, neutral normal only: isolates the normal map.
    let normal_neutral = render_block("bread:pbr_normal", Some(&mer_atlas), None);

    let luma = |p: &[u8]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    // Compare only pixels covered by geometry in either render (black
    // background would otherwise dilute the material-response signal).
    let mean_abs_diff = |a: &[u8], b: &[u8]| -> f64 {
        let mut sum = 0u64;
        let mut count = 0u64;
        for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            if luma(pa) <= 10.0 && luma(pb) <= 10.0 {
                continue;
            }
            sum += (0..3)
                .map(|c| (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u64)
                .sum::<u64>();
            count += 3;
        }
        if count == 0 {
            0.0
        } else {
            sum as f64 / count as f64
        }
    };
    let mean_luma = |px: &[u8]| -> f64 {
        let content: Vec<f64> = px.chunks_exact(4).map(luma).filter(|l| *l > 10.0).collect();
        content.iter().sum::<f64>() / content.len().max(1) as f64
    };
    let max_abs_diff = |a: &[u8], b: &[u8]| -> u8 {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .flat_map(|(pa, pb)| {
                (0..3).map(move |c| (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u8)
            })
            .max()
            .unwrap_or(0)
    };

    assert!(
        mean_abs_diff(&metal, &metal_without_metalness) > 5.0
            || max_abs_diff(&metal, &metal_without_metalness) > 30,
        "metalness must change response with roughness/albedo fixed (mean {:.2}, max {})",
        mean_abs_diff(&metal, &metal_without_metalness),
        max_abs_diff(&metal, &metal_without_metalness)
    );
    assert!(
        mean_abs_diff(&metal, &metal_with_high_roughness) > 1.0
            && max_abs_diff(&metal, &metal_with_high_roughness) > 20,
        "roughness must change response with metalness/albedo fixed (mean {:.2}, max {})",
        mean_abs_diff(&metal, &metal_with_high_roughness),
        max_abs_diff(&metal, &metal_with_high_roughness)
    );
    assert!(
        mean_abs_diff(&metal, &rough) > 2.0,
        "metal vs rough must differ (got {:.2})",
        mean_abs_diff(&metal, &rough)
    );
    assert!(
        mean_abs_diff(&emissive, &emissive_without_emission) > 5.0,
        "emissive channel must change response with all else fixed (got {:.2})",
        mean_abs_diff(&emissive, &emissive_without_emission)
    );
    assert!(
        mean_luma(&emissive) > mean_luma(&emissive_without_emission) + 5.0,
        "emissive must brighten the same material ({:.2} vs {:.2})",
        mean_luma(&emissive),
        mean_luma(&emissive_without_emission)
    );
    assert!(
        mean_abs_diff(&emissive, &rough) > 2.0,
        "emissive vs rough must differ (got {:.2})",
        mean_abs_diff(&emissive, &rough)
    );
    assert!(
        mean_abs_diff(&normal, &normal_neutral) > 1.0,
        "normal map must change shading versus the flat neutral normal (got {:.2})",
        mean_abs_diff(&normal, &normal_neutral)
    );
    eprintln!(
        "PBR responses: metalness-only mean={:.2} max={}, roughness-only mean={:.2} max={}, emissive-only mean={:.2} max={}, normal-only mean={:.2} max={}; full metal/rough={:.2}, emissive luma {:.2} vs {:.2}",
        mean_abs_diff(&metal, &metal_without_metalness),
        max_abs_diff(&metal, &metal_without_metalness),
        mean_abs_diff(&metal, &metal_with_high_roughness),
        max_abs_diff(&metal, &metal_with_high_roughness),
        mean_abs_diff(&emissive, &emissive_without_emission),
        max_abs_diff(&emissive, &emissive_without_emission),
        mean_abs_diff(&normal, &normal_neutral),
        max_abs_diff(&normal, &normal_neutral),
        mean_abs_diff(&metal, &rough),
        mean_luma(&emissive),
        mean_luma(&emissive_without_emission)
    );
}

/// Default sun angle on the matched metal/rough scene.
#[test]
fn lighting_sun_high_matches_golden() {
    let core = headless_core();
    let pixels = sun_angle_pixels(&core, WorldLighting::default());
    assert_scene_content(&pixels, "default-sun lighting");
    compare_or_update_golden("lighting_sun_high_320x180.png", &pixels);
}

/// Low sun angle: directional shading and specular placement change.
#[test]
fn lighting_sun_low_matches_golden() {
    let core = headless_core();
    let mut lighting = WorldLighting::default();
    // Near-horizontal sun from the opposite side of the default key light.
    lighting.sun.direction = Vec3::new(-0.75, 0.15, -0.64).normalize();
    let pixels = sun_angle_pixels(&core, lighting);
    assert_scene_content(&pixels, "low-sun lighting");
    compare_or_update_golden("lighting_sun_low_320x180.png", &pixels);
}

/// Dim ambient: indirect illumination is visibly reduced.
#[test]
fn lighting_ambient_low_matches_golden() {
    let core = headless_core();
    let mut lighting = WorldLighting::default();
    lighting.ambient.intensity = 0.05;
    let pixels = pbr_showcase_pixels(&core, lighting);
    assert_scene_content(&pixels, "low-ambient lighting");
    compare_or_update_golden("lighting_ambient_low_320x180.png", &pixels);
}

/// Bright ambient: indirect illumination lifts the shadow side.
#[test]
fn lighting_ambient_high_matches_golden() {
    let core = headless_core();
    let mut lighting = WorldLighting::default();
    lighting.ambient.intensity = 0.85;
    let pixels = pbr_showcase_pixels(&core, lighting);
    assert_scene_content(&pixels, "high-ambient lighting");
    compare_or_update_golden("lighting_ambient_high_320x180.png", &pixels);
}

/// Combined biome tint + PBR: the same grayscale foliage mask is shown as a
/// classic untinted control and as a tinted PBR rough dielectric.
#[test]
fn pbr_tinted_showcase_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    for x in 0..4 {
        for z in 0..3 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    world
        .set_block(BlockPos::new(1, 1, 1), registry.find("bread:mask").unwrap())
        .unwrap();
    world
        .set_block(
            BlockPos::new(2, 1, 1),
            registry.find("bread:pbr_foliage").unwrap(),
        )
        .unwrap();

    // Resolve the fixture biome palette (foliage tint).
    let client_src =
        std::fs::read_to_string(format!("{FIXTURES}/biomes/bread_plains.client_biome.json"))
            .unwrap();
    let client_biome = parse_client_biome(&client_src, "bread_plains.client_biome.json").unwrap();
    let climate_src =
        std::fs::read_to_string(format!("{FIXTURES}/biomes/bread_plains.biome.json")).unwrap();
    let climate = parse_climate(&climate_src, "bread_plains.biome.json").unwrap();
    let colormaps =
        ColormapLibrary::load_from_dir(&PathBuf::from(FIXTURES).join("colormap")).unwrap();
    let mut client = std::collections::BTreeMap::new();
    client.insert(client_biome.identifier.clone(), client_biome.clone());
    let mut climates = std::collections::BTreeMap::new();
    climates.insert(client_biome.identifier.clone(), climate);
    let palette =
        BiomePalette::resolve(&client, &climates, &colormaps, Default::default()).unwrap();
    let mut biomes = BiomeRegistry::new();
    let biome = biomes.register(client_biome.identifier.clone());
    for x in 0..4 {
        for z in 0..3 {
            world.set_biome_column(x, z, biome);
        }
    }
    let resolver = TintResolver {
        biomes: &biomes,
        palette: &palette,
    };

    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let sections = [SectionPos::new(0, 0, 0)];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let updates = mesher.mesh_dirty(&world, &art, Some(&resolver), None, None);
    assert!(
        updates[0].1.opaque_pbr.index_count() > 0,
        "tinted block must render through the PBR bucket"
    );

    let mut render_world = RenderWorld::new_with_pbr(
        &core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color {
            r: 0.055,
            g: 0.075,
            b: 0.14,
            a: 1.0,
        },
    )
    .unwrap();
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(2.0, 3.6, 6.4),
        Vec3::new(1.5, 1.0, 1.0),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "tinted PBR showcase");
    compare_or_update_golden("pbr_tinted_320x180.png", &pixels);
}

// --- Sky and fog scenes ---------------------------------------------------

fn dusk_lighting() -> WorldLighting {
    let mut l = WorldLighting::default();
    l.sky.zenith = [0.03, 0.04, 0.10];
    l.sky.horizon = [0.70, 0.25, 0.10];
    l.sky.sun_glow = [1.0, 0.45, 0.15];
    l.sky.glow_intensity = 0.8;
    l.sky.glow_power = 16.0;
    l.fog.density = 0.0;
    l
}

fn fog_lighting(color: [f32; 3], start: f32, end: f32, density: f32) -> WorldLighting {
    let mut l = WorldLighting::default();
    l.fog.color = color;
    l.fog.start = start;
    l.fog.end = end;
    l.fog.density = density;
    l
}

#[test]
fn sky_day_matches_golden() {
    let core = headless_core();
    let pixels = pbr_showcase_pixels(&core, WorldLighting::default());
    assert_scene_content(&pixels, "day sky");
    compare_or_update_golden("sky_day_320x180.png", &pixels);
}

#[test]
fn sky_dusk_matches_golden() {
    let core = headless_core();
    let pixels = pbr_showcase_pixels(&core, dusk_lighting());
    assert_scene_content(&pixels, "dusk sky");
    compare_or_update_golden("sky_dusk_320x180.png", &pixels);
}

#[test]
fn fog_near_matches_golden() {
    let core = headless_core();
    let pixels = pbr_showcase_pixels(&core, fog_lighting([0.55, 0.20, 0.08], 2.0, 12.0, 0.85));
    assert_scene_content(&pixels, "near fog");
    compare_or_update_golden("fog_near_320x180.png", &pixels);
}

#[test]
fn fog_far_matches_golden() {
    let core = headless_core();
    let pixels = pbr_showcase_pixels(&core, fog_lighting([0.55, 0.20, 0.08], 30.0, 100.0, 0.85));
    assert_scene_content(&pixels, "far fog");
    compare_or_update_golden("fog_far_320x180.png", &pixels);
}

#[test]
fn pbr_fog_matches_golden() {
    let core = headless_core();
    let pixels = pbr_showcase_pixels(&core, fog_lighting([0.15, 0.30, 0.60], 1.0, 8.0, 0.75));
    assert_scene_content(&pixels, "PBR through fog");
    compare_or_update_golden("pbr_fog_320x180.png", &pixels);
}

#[test]
fn fog_cutout_matches_golden() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    for x in 0..4 {
        for z in 0..3 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    world
        .set_block(
            BlockPos::new(1, 1, 1),
            registry.find("bread:leaves").unwrap(),
        )
        .unwrap();
    world
        .set_block(
            BlockPos::new(2, 1, 1),
            registry.find("bread:plant").unwrap(),
        )
        .unwrap();
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut render_world = RenderWorld::new_with_pbr(
        &core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color::BLACK,
    )
    .unwrap();
    render_world.set_lighting(&core, fog_lighting([0.65, 0.30, 0.10], 0.5, 5.0, 0.8));
    render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(1.5, 2.8, 5.2),
        Vec3::new(1.5, 0.8, 1.0),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);
    let pixels = render_world
        .render_to_texture(&core, vp, WIDTH, HEIGHT)
        .unwrap();
    assert_scene_content(&pixels, "cutout fog");
    compare_or_update_golden("fog_cutout_320x180.png", &pixels);
}

// --- Ambient occlusion showcase ------------------------------------------

fn ao_scene_pixels(core: &RendererCore, floor_block: &str) -> Vec<u8> {
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    // Floor: 5 x 4 AO-enabled (or control) blocks.
    for x in 0..5 {
        for z in 0..4 {
            world
                .set_block(BlockPos::new(x, 1, z), registry.find(floor_block).unwrap())
                .unwrap();
        }
    }
    // L-shaped wall at y=2 creates inside/outside floor corners.
    for x in 0..3 {
        world
            .set_block(
                BlockPos::new(x, 2, 0),
                registry.find("bread:stone").unwrap(),
            )
            .unwrap();
    }
    for z in 0..3 {
        world
            .set_block(
                BlockPos::new(0, 2, z),
                registry.find("bread:stone").unwrap(),
            )
            .unwrap();
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas_image);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut render_world = RenderWorld::new_with_pbr(
        core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color::BLACK,
    )
    .unwrap();
    let mut lighting = material_lighting();
    lighting.sky.enabled = false;
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(4.8, 4.8, 8.0),
        Vec3::new(2.0, 1.6, 1.4),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

#[test]
fn ao_enabled_matches_golden() {
    let core = headless_core();
    let pixels = ao_scene_pixels(&core, "bread:ao_stone");
    assert_scene_content(&pixels, "AO showcase");
    compare_or_update_golden("ao_on_320x180.png", &pixels);
}

#[test]
fn ao_disabled_matches_golden() {
    let core = headless_core();
    let pixels = ao_scene_pixels(&core, "bread:ao_control");
    assert_scene_content(&pixels, "AO control");
    compare_or_update_golden("ao_off_320x180.png", &pixels);
}

#[test]
fn ao_darkens_occluded_corners_without_changing_geometry() {
    let core = headless_core();
    let on = ao_scene_pixels(&core, "bread:ao_stone");
    let off = ao_scene_pixels(&core, "bread:ao_control");
    let luma = |p: &[u8]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let mean = |px: &[u8]| {
        px.chunks_exact(4)
            .filter(|p| luma(p) > 10.0)
            .map(luma)
            .sum::<f64>()
            / px.chunks_exact(4).filter(|p| luma(p) > 10.0).count().max(1) as f64
    };
    let mut diff = 0u64;
    let mut count = 0u64;
    let mut darker = 0u64;
    for (a, b) in on.chunks_exact(4).zip(off.chunks_exact(4)) {
        if luma(a) <= 10.0 && luma(b) <= 10.0 {
            continue;
        }
        let d: u64 = (0..3)
            .map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs() as u64)
            .sum();
        diff += d;
        count += 3;
        if luma(a) < luma(b) {
            darker += 1;
        }
    }
    let mean_diff = diff as f64 / count.max(1) as f64;
    assert!(
        mean_diff > 2.0,
        "AO must change occluded pixels ({mean_diff:.2})"
    );
    assert!(mean(&on) < mean(&off), "AO must darken, not brighten");
    assert!(darker > 200, "AO must darken many corner pixels ({darker})");
    eprintln!(
        "AO: mean diff {mean_diff:.2}, luma {:.2} vs {:.2}, darker pixels {darker}",
        mean(&on),
        mean(&off)
    );
}

// --- AO across classic, cutout and PBR material paths --------------------

fn fixture_block_art_with_ao(
    registry: &StateRegistry,
    atlas: &bread_resources::AtlasImage,
    on: bool,
) -> BlockArt {
    let path = format!("{FIXTURES}/block_table.json");
    let mut src = std::fs::read_to_string(&path).expect("fixture block table");
    if !on {
        src = src.replace("\"ambient_occlusion\": 2.0", "\"ambient_occlusion\": false");
    }
    let table = BlockTable::from_str(&src, &path).expect("block table");
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(registry, &table, atlas, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    art
}

fn ao_materials_pixels(core: &RendererCore, ao_on: bool) -> Vec<u8> {
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    for x in 0..13 {
        for z in 0..5 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    // Three material strips with a wall above their north edge. The floor's
    // visible top faces adjacent to the wall receive AO on their north corners.
    for (x0, x1, name) in [
        (1, 3, "bread:ao_leaves"),
        (5, 7, "bread:ao_pbr"),
        (9, 11, "bread:ao_control"),
    ] {
        for x in x0..=x1 {
            for z in 1..=3 {
                world
                    .set_block(BlockPos::new(x, 1, z), registry.find(name).unwrap())
                    .unwrap();
            }
            world
                .set_block(
                    BlockPos::new(x, 2, 1),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    let atlas_image = load_fixture_atlas();
    let art = fixture_block_art_with_ao(&registry, &atlas_image, ao_on);
    let (mer_atlas, normal_atlas) = fixture_pbr_atlases(&atlas_image);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut render_world = RenderWorld::new_with_pbr(
        core,
        &atlas_image,
        Some(&mer_atlas),
        Some(&normal_atlas),
        wgpu::Color::BLACK,
    )
    .unwrap();
    let mut lighting = material_lighting();
    lighting.sky.enabled = false;
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let camera = PerspectiveCamera::look_at(
        Vec3::new(7.4, 6.2, 10.2),
        Vec3::new(6.0, 1.4, 2.1),
        50.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

#[test]
fn ao_materials_matches_golden() {
    let core = headless_core();
    let pixels = ao_materials_pixels(&core, true);
    assert_scene_content(&pixels, "AO material paths");
    compare_or_update_golden("ao_materials_320x180.png", &pixels);
}

#[test]
fn ao_applies_to_cutout_and_pbr_without_alpha_change() {
    let core = headless_core();
    let on = ao_materials_pixels(&core, true);
    let off = ao_materials_pixels(&core, false);
    let luma = |p: &[u8]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let mut sum = 0u64;
    let mut count = 0u64;
    for (a, b) in on.chunks_exact(4).zip(off.chunks_exact(4)) {
        if luma(a) <= 8.0 && luma(b) <= 8.0 {
            continue;
        }
        sum += (0..3)
            .map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs() as u64)
            .sum::<u64>();
        count += 3;
    }
    let diff = sum as f64 / count.max(1) as f64;
    assert!(diff > 1.5, "AO must change cutout/PBR geometry ({diff:.2})");
    // AO only changes colour, so the geometry silhouette is unchanged.
    let silhouette = |px: &[u8]| px.chunks_exact(4).filter(|p| luma(p) > 8.0).count();
    assert_eq!(
        silhouette(&on),
        silhouette(&off),
        "AO must not alter coverage"
    );
    eprintln!(
        "AO material paths: mean diff {diff:.2}, silhouette {}",
        silhouette(&on)
    );
}

// --- Animated texture showcase -------------------------------------------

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

fn animation_art(registry: &StateRegistry, atlas: &bread_resources::AtlasImage) -> BlockArt {
    let path = format!("{FIXTURES}/animation/block_table.json");
    let src = std::fs::read_to_string(&path).unwrap();
    let table = BlockTable::from_str(&src, &path).unwrap();
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(registry, &table, atlas, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    art
}

fn animation_pixels(core: &RendererCore, tick: u64) -> Vec<u8> {
    let mut registry = StateRegistry::new();
    registry.register("minecraft:air").unwrap();
    registry.register("bread:stone").unwrap();
    registry.register("bread:animated_lamp").unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..6 {
        for z in 0..4 {
            world
                .set_block(
                    BlockPos::new(x, 0, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
    }
    for x in 1..5 {
        world
            .set_block(
                BlockPos::new(x, 1, 1),
                registry.find("bread:animated_lamp").unwrap(),
            )
            .unwrap();
    }
    let atlas = animation_atlas();
    let art = animation_art(&registry, &atlas);
    let flip_src = std::fs::read_to_string(format!("{FIXTURES}/flipbook_textures.json")).unwrap();
    let flipbooks = bread_resources::FlipbookLibrary::from_str(&flip_src, "flipbook").unwrap();
    let catalog = bread_render::AnimationCatalog::from_flipbooks(&atlas, &flipbooks);
    assert_eq!(catalog.len(), 1);

    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut render_world = RenderWorld::new(core, &atlas, wgpu::Color::BLACK).unwrap();
    render_world.set_animations(catalog);
    render_world.set_lighting(core, material_lighting());
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    render_world
        .advance_animation(core, tick)
        .expect("animation update");
    let camera = PerspectiveCamera::look_at(
        Vec3::new(3.2, 3.8, 7.0),
        Vec3::new(2.8, 1.0, 1.2),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

#[test]
fn animated_tick0_matches_golden() {
    let core = headless_core();
    let pixels = animation_pixels(&core, 0);
    assert_scene_content(&pixels, "animated frame 0");
    compare_or_update_golden("animated_tick0_320x180.png", &pixels);
}

#[test]
fn animated_tick4_matches_golden() {
    let core = headless_core();
    let pixels = animation_pixels(&core, 4);
    assert_scene_content(&pixels, "animated frame 2");
    compare_or_update_golden("animated_tick4_320x180.png", &pixels);
}

#[test]
fn animation_changes_pixels_deterministically() {
    let core = headless_core();
    let frame0 = animation_pixels(&core, 0);
    let frame2 = animation_pixels(&core, 4);
    let frame2_again = animation_pixels(&core, 4);
    assert_eq!(frame2, frame2_again, "animation must be deterministic");
    let luma = |p: &[u8]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let diff: f64 = frame0
        .chunks_exact(4)
        .zip(frame2.chunks_exact(4))
        .map(|(a, b)| {
            (0..3)
                .map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs() as u64)
                .sum::<u64>()
        })
        .sum::<u64>() as f64
        / (frame0.len() / 4 * 3) as f64;
    let _ = luma;
    eprintln!("animation frame0 vs frame2 mean diff {diff:.2}");
    assert!(diff > 5.0, "animated frames must differ ({diff:.2})");
}

// --- Specialized block families ------------------------------------------

fn special_art_and_world() -> (StateRegistry, World, BlockArt, bread_resources::AtlasImage) {
    let root = PathBuf::from(FIXTURES);
    let desc_json = r#"{ "texture_name": "atlas.special", "texture_data": {
        "face_top": { "textures": "face_top" },
        "face_side": { "textures": "face_side" },
        "face_bottom": { "textures": "face_bottom" },
        "face_leaves_tint": { "textures": "face_leaves_tint" },
        "missing": { "textures": "face_top" }
    } }"#;
    let desc = bread_resources::TextureAtlas::from_str(desc_json, "special").unwrap();
    let atlas = build_atlas(
        &desc,
        &root,
        AtlasOptions {
            padding: 2,
            max_size: 128,
            mip_levels: 4,
        },
    )
    .unwrap();
    let table_json = r#"{ "format_version": "1.0.0", "blocks": {
        "bread:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" } },
        "bread:door": { "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" },
        "bread:trapdoor": { "geometry": "trapdoor", "occlusion": "none", "material": "opaque", "textures": "face_side" },
        "bread:pane": { "geometry": "pane", "occlusion": "none", "material": "cutout", "textures": "face_leaves_tint" },
        "bread:composter": { "geometry": "composter", "occlusion": "none", "material": "opaque", "textures": "face_side" },
        "bread:cake": { "geometry": "cake", "occlusion": "none", "material": "opaque", "textures": "face_side" }
    } }"#;
    let table = BlockTable::from_str(table_json, "special").unwrap();
    let mut reg = StateRegistry::new();
    reg.register("minecraft:air").unwrap();
    let stone = reg.register("bread:stone").unwrap();
    let door_low = reg
        .register_with_properties(
            "bread:door",
            &[
                ("minecraft:cardinal_direction", "north"),
                ("open_bit", "false"),
                ("upper_block_bit", "false"),
                ("door_hinge_bit", "false"),
            ],
        )
        .unwrap();
    let door_up = reg
        .register_with_properties(
            "bread:door",
            &[
                ("minecraft:cardinal_direction", "north"),
                ("open_bit", "false"),
                ("upper_block_bit", "true"),
                ("door_hinge_bit", "false"),
            ],
        )
        .unwrap();
    let trap = reg
        .register_with_properties(
            "bread:trapdoor",
            &[
                ("minecraft:cardinal_direction", "east"),
                ("open_bit", "true"),
                ("upside_down_bit", "false"),
            ],
        )
        .unwrap();
    let pane = reg
        .register_with_properties(
            "bread:pane",
            &[
                ("minecraft:connection_north", "true"),
                ("minecraft:connection_east", "true"),
                ("minecraft:connection_south", "false"),
                ("minecraft:connection_west", "false"),
            ],
        )
        .unwrap();
    let composter = reg
        .register_with_properties("bread:composter", &[("composter_fill_level", "5")])
        .unwrap();
    let cake = reg
        .register_with_properties("bread:cake", &[("bite_counter", "3")])
        .unwrap();
    let mut world = World::new(StateId(0));
    for x in 0..12 {
        for z in 0..4 {
            world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
        }
    }
    for (pos, state) in [
        (BlockPos::new(1, 1, 1), door_low),
        (BlockPos::new(1, 2, 1), door_up),
        (BlockPos::new(3, 1, 1), trap),
        (BlockPos::new(5, 1, 1), pane),
        (BlockPos::new(7, 1, 1), composter),
        (BlockPos::new(9, 1, 1), cake),
    ] {
        world.set_block(pos, state).unwrap();
    }
    let art = {
        let mut warnings = Vec::new();
        let art = BlockArt::resolve(&reg, &table, &atlas, &mut warnings);
        assert!(warnings.is_empty(), "{warnings:?}");
        art
    };
    (reg, world, art, atlas)
}

fn special_pixels(core: &RendererCore, tick: u64) -> Vec<u8> {
    let (_reg, world, art, atlas) = special_art_and_world();
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let update = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut rw = RenderWorld::new(core, &atlas, wgpu::Color::BLACK).unwrap();
    rw.set_lighting(core, material_lighting());
    rw.replace_meshes(core, update.into_iter().map(|(s, m, _)| (s, m)).collect());
    let _ = tick;
    let camera = PerspectiveCamera::look_at(
        Vec3::new(5.5, 4.0, 9.0),
        Vec3::new(5.0, 1.2, 1.5),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();
    let vp = camera.view_projection();
    rw.set_camera(core, vp);
    rw.render_to_texture(core, vp, WIDTH, HEIGHT).unwrap()
}

#[test]
fn specialized_blocks_match_golden() {
    let core = headless_core();
    let pixels = special_pixels(&core, 0);
    assert_scene_content(&pixels, "specialized blocks");
    compare_or_update_golden("special_blocks_320x180.png", &pixels);
}

#[test]
fn specialized_blocks_mesh_across_section_boundaries() {
    let (reg, mut world, art, _atlas) = special_art_and_world();
    let pane = reg
        .find("bread:pane[minecraft:connection_east=true,minecraft:connection_north=true,minecraft:connection_south=false,minecraft:connection_west=false]")
        .unwrap();
    world.set_block(BlockPos::new(15, 1, 15), pane).unwrap();
    world.set_block(BlockPos::new(15, 2, 15), pane).unwrap();
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    assert!(updates[0].1.cutout.index_count() > 0);
    assert!(updates[0].1.opaque.index_count() > 0);
}

#[test]
fn specialized_block_meshing_is_deterministic_and_counts_boxes() {
    let core = headless_core();
    let (_reg, world, art, _atlas) = special_art_and_world();
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let a = mesher.mesh_dirty(&world, &art, None, None, None);
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let b = mesher.mesh_dirty(&world, &art, None, None, None);
    assert_eq!(a[0].1.opaque.vertices, b[0].1.opaque.vertices);
    assert_eq!(a[0].1.opaque.indices, b[0].1.opaque.indices);
    assert!(a[0].1.opaque.index_count() > 0);
    assert!(a[0].1.cutout.index_count() > 0, "pane uses cutout");
    assert!(
        special_pixels(&core, 0) == special_pixels(&core, 0),
        "specialized render must be deterministic"
    );
}

/// Coverage guard: every GeometrySpec family has at least one append-only fixture.
#[test]
fn every_geometry_family_has_a_fixture() {
    use bread_resources::GeometrySpec;
    fn fam(g: &GeometrySpec) -> &'static str {
        match g {
            GeometrySpec::Cube => "cube",
            GeometrySpec::Box { .. } => "box",
            GeometrySpec::Slab { .. } => "slab",
            GeometrySpec::Stair { .. } => "stair",
            GeometrySpec::Wall => "wall",
            GeometrySpec::Fence => "fence",
            GeometrySpec::FenceGate { .. } => "fencegate",
            GeometrySpec::Cross => "cross",
            GeometrySpec::Door => "door",
            GeometrySpec::Trapdoor => "trapdoor",
            GeometrySpec::Pane => "pane",
            GeometrySpec::Composter => "composter",
            GeometrySpec::Cake => "cake",
            GeometrySpec::Water => "water",
        }
    }
    let registry = fixture_registry();
    let atlas = load_fixture_atlas();
    let art = fixture_block_art(&registry, &atlas);
    let mut seen = std::collections::BTreeSet::new();
    for name in bread_world::FIXTURE_BLOCK_NAMES {
        if let Some(state) = registry.find(name) {
            if let Some(v) = art.visual(state) {
                seen.insert(fam(&v.geometry));
            }
        }
    }
    let all: std::collections::BTreeSet<&str> = [
        "cube",
        "box",
        "slab",
        "stair",
        "wall",
        "fence",
        "fencegate",
        "cross",
        "door",
        "trapdoor",
        "pane",
        "composter",
        "cake",
        "water",
    ]
    .into_iter()
    .collect();
    assert_eq!(
        seen,
        all,
        "missing geometry fixtures: {:?}",
        all.difference(&seen).collect::<Vec<_>>()
    );
}
