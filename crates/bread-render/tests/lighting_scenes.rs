//! Deterministic world-lighting validation (headless Vulkan).
//!
//! These tests prove lighting changes produce the expected, measurable image
//! differences while the material response remains intact:
//! - sun angle changes directional shading;
//! - ambient intensity and official sky-intensity semantics change indirect
//!   illumination;
//! - official emissive desaturation changes emissive colour;
//! - metalness/roughness/normal/emissive responses survive a second lighting
//!   condition;
//! - biome tint combines with the PBR path.
//!
//! Lighting values are BREAD-normalized, not Bedrock lux (see ADR-0008).

use std::path::PathBuf;

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{
    BlockArt, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher, TintResolver,
    WorldLighting,
};
use bread_resources::{
    AtlasOptions, BiomePalette, BlockTable, ClientBiome, ColormapIndexing, ColormapLibrary,
    TextureSet, TintSource, build_atlas, build_data_atlas,
};
use bread_world::{
    BiomeRegistry, StateId, StateRegistry, World, build_fixture_world, fixture_registry,
};
use glam::Vec3;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/assets/fixtures"
);
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

fn headless_core() -> RendererCore {
    match RendererCore::headless() {
        Ok(core) => core,
        Err(e) => panic!("headless Vulkan unavailable: {e}"),
    }
}

fn fixture_atlas() -> bread_resources::AtlasImage {
    let root = PathBuf::from(FIXTURES);
    let desc_src = std::fs::read_to_string(root.join("atlas.json")).expect("atlas.json");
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
    .expect("fixture atlas builds")
}

fn fixture_art(registry: &StateRegistry, atlas: &bread_resources::AtlasImage) -> BlockArt {
    let path = format!("{FIXTURES}/block_table.json");
    let src = std::fs::read_to_string(&path).expect("block table");
    let table = BlockTable::from_str(&src, &path).unwrap();
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(registry, &table, atlas, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    art
}

fn pbr_sources() -> (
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
        let src = std::fs::read_to_string(&path).unwrap();
        let set = TextureSet::parse(&src, &path.to_string_lossy()).unwrap();
        let loaded = set.load_images_from_dir(&dir).unwrap();
        let key = loaded.color_name.clone().expect("tile key");
        if let Some(image) = loaded.mer {
            mer.insert(key.clone(), image);
        }
        if let Some(image) = loaded.normal {
            normal.insert(key, image);
        }
    }
    (mer, normal)
}

fn pbr_atlases(
    base: &bread_resources::AtlasImage,
) -> (
    bread_resources::AtlasImage,
    bread_resources::AtlasImage,
    std::collections::BTreeMap<String, bread_resources::CpuImage>,
) {
    let (mer, normal) = pbr_sources();
    (
        build_data_atlas(base, &mer, [0, 0, 255, 0]).unwrap(),
        build_data_atlas(base, &normal, [128, 128, 255, 255]).unwrap(),
        mer,
    )
}

fn showcase_world(registry: &StateRegistry) -> World {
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

fn single_block_world(registry: &StateRegistry, name: &str) -> World {
    let mut world = World::new(StateId(0));
    world
        .set_block(BlockPos::new(0, 0, 0), registry.find(name).unwrap())
        .unwrap();
    world
}

fn showcase_camera() -> PerspectiveCamera {
    PerspectiveCamera::look_at(
        Vec3::new(2.5, 4.6, 7.6),
        Vec3::new(2.5, 1.0, 2.0),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap()
}

fn highlight_camera() -> PerspectiveCamera {
    PerspectiveCamera::look_at(
        Vec3::new(-1.26, 4.32, -0.86),
        Vec3::new(0.5, 0.5, 0.5),
        45.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn render(
    core: &RendererCore,
    atlas: &bread_resources::AtlasImage,
    mer: Option<&bread_resources::AtlasImage>,
    normal: Option<&bread_resources::AtlasImage>,
    lighting: WorldLighting,
    world: &World,
    art: &BlockArt,
    camera: &PerspectiveCamera,
) -> Vec<u8> {
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(world, art, None, None, None);
    let mut render_world =
        RenderWorld::new_with_pbr(core, atlas, mer, normal, wgpu::Color::BLACK).unwrap();
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn render_with_tint(
    core: &RendererCore,
    atlas: &bread_resources::AtlasImage,
    mer: Option<&bread_resources::AtlasImage>,
    normal: Option<&bread_resources::AtlasImage>,
    lighting: WorldLighting,
    world: &World,
    art: &BlockArt,
    camera: &PerspectiveCamera,
    tint: &TintResolver<'_>,
) -> Vec<u8> {
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(world, art, Some(tint), None, None);
    let mut render_world =
        RenderWorld::new_with_pbr(core, atlas, mer, normal, wgpu::Color::BLACK).unwrap();
    render_world.set_lighting(core, lighting);
    render_world.replace_meshes(core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let vp = camera.view_projection();
    render_world.set_camera(core, vp);
    render_world
        .render_to_texture(core, vp, WIDTH, HEIGHT)
        .unwrap()
}

fn luma(p: &[u8]) -> f64 {
    0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
}

fn content_luma(px: &[u8]) -> f64 {
    let vals: Vec<f64> = px.chunks_exact(4).map(luma).filter(|l| *l > 10.0).collect();
    vals.iter().sum::<f64>() / vals.len().max(1) as f64
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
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
    sum as f64 / count.max(1) as f64
}

fn max_abs_diff(a: &[u8], b: &[u8]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(pa, pb)| {
            (0..3).map(move |c| (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u8)
        })
        .max()
        .unwrap_or(0)
}

fn mean_chroma(px: &[u8]) -> f64 {
    let sum: u64 = px
        .chunks_exact(4)
        .filter(|p| luma(p) > 10.0)
        .map(|p| {
            let max = p[0].max(p[1]).max(p[2]);
            let min = p[0].min(p[1]).min(p[2]);
            (max - min) as u64
        })
        .sum();
    let count = px.chunks_exact(4).filter(|p| luma(p) > 10.0).count();
    sum as f64 / count.max(1) as f64
}

/// Black sky + fog off: material tests compare geometry, not background.
fn lighting() -> WorldLighting {
    let mut lighting = WorldLighting::default();
    lighting.sky.zenith = [0.0; 3];
    lighting.sky.horizon = [0.0; 3];
    lighting.sky.sun_glow = [0.0; 3];
    lighting.sky.glow_intensity = 0.0;
    lighting.fog.density = 0.0;
    lighting
}

#[test]
fn sun_angle_changes_directional_shading() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let world = single_block_world(&registry, "bread:pbr_metal");
    let camera = highlight_camera();

    let high = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        lighting(),
        &world,
        &art,
        &camera,
    );
    let mut low_lighting = lighting();
    low_lighting.sun.direction = Vec3::new(-0.62, 0.36, 0.70).normalize();
    let low = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low_lighting,
        &world,
        &art,
        &camera,
    );
    let diff = mean_abs_diff(&high, &low);
    let max = max_abs_diff(&high, &low);
    eprintln!("sun angle: mean diff {diff:.2}, max {max}");
    assert!(diff > 5.0, "sun angle must change shading (mean {diff:.2})");
    assert!(
        max > 40,
        "sun angle must produce strong local changes (max {max})"
    );
}

#[test]
fn ambient_and_sky_intensity_change_indirect_illumination() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let world = showcase_world(&registry);
    let camera = showcase_camera();

    let mut dim = lighting();
    dim.ambient.intensity = 0.05;
    let mut bright = lighting();
    bright.ambient.intensity = 0.85;

    let dim_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        dim,
        &world,
        &art,
        &camera,
    );
    let bright_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        bright,
        &world,
        &art,
        &camera,
    );
    let dl = content_luma(&bright_px) - content_luma(&dim_px);
    eprintln!(
        "ambient: content luma {:.2} -> {:.2} (+{dl:.2}), mean diff {:.2}",
        content_luma(&dim_px),
        content_luma(&bright_px),
        mean_abs_diff(&dim_px, &bright_px)
    );
    assert!(
        dl > 10.0,
        "higher ambient must brighten the scene (+{dl:.2})"
    );
    assert!(mean_abs_diff(&dim_px, &bright_px) > 5.0);

    // Same ambient/directional values; change only sky intensity.
    let baseline = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        lighting(),
        &world,
        &art,
        &camera,
    );
    let mut low_sky = lighting();
    low_sky.sky_intensity = 0.2;
    let low_sky_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low_sky,
        &world,
        &art,
        &camera,
    );
    let sky_dl = content_luma(&baseline) - content_luma(&low_sky_px);
    eprintln!(
        "sky intensity: luma {:.2} (sky=1.0) vs {:.2} (sky=0.2) (delta {sky_dl:.2})",
        content_luma(&baseline),
        content_luma(&low_sky_px)
    );
    assert!(
        sky_dl > 3.0,
        "official sky intensity must scale indirect light (delta {sky_dl:.2})"
    );
}

#[test]
fn emissive_desaturation_changes_emissive_colour() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let world = single_block_world(&registry, "bread:pbr_emissive");
    let camera = highlight_camera();

    let saturated = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        lighting(),
        &world,
        &art,
        &camera,
    );
    let mut desaturated_lighting = lighting();
    desaturated_lighting.emissive_desaturation = 1.0;
    let desaturated = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        desaturated_lighting,
        &world,
        &art,
        &camera,
    );
    let c0 = mean_chroma(&saturated);
    let c1 = mean_chroma(&desaturated);
    let diff = mean_abs_diff(&saturated, &desaturated);
    eprintln!("emissive desaturation: chroma {c0:.2} -> {c1:.2}, mean diff {diff:.2}");
    assert!(
        c1 + 2.0 < c0,
        "desaturation must reduce emissive chroma ({c0:.2} -> {c1:.2})"
    );
    assert!(
        diff > 5.0,
        "desaturation must change the image (mean {diff:.2})"
    );
}

#[test]
fn material_responses_hold_under_a_second_lighting() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, mer_sources) = pbr_atlases(&atlas);
    let camera = highlight_camera();

    let mut low = lighting();
    low.sun.direction = Vec3::new(-0.62, 0.36, 0.70).normalize();

    let metal = single_block_world(&registry, "bread:pbr_metal");
    let rough = single_block_world(&registry, "bread:pbr_rough");
    let metal_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low,
        &metal,
        &art,
        &camera,
    );
    let rough_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low,
        &rough,
        &art,
        &camera,
    );
    assert!(
        mean_abs_diff(&metal_px, &rough_px) > 5.0,
        "metal vs dielectric must differ under a second light"
    );

    let mut no_emission_sources = mer_sources.clone();
    for px in no_emission_sources
        .get_mut("pbr_emissive")
        .unwrap()
        .pixels
        .chunks_exact_mut(4)
    {
        px[1] = 0;
    }
    let no_emission_mer = build_data_atlas(&atlas, &no_emission_sources, [0, 0, 255, 0]).unwrap();
    let emissive = single_block_world(&registry, "bread:pbr_emissive");
    let emissive_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low,
        &emissive,
        &art,
        &camera,
    );
    let no_emission_px = render(
        &core,
        &atlas,
        Some(&no_emission_mer),
        Some(&normal),
        low,
        &emissive,
        &art,
        &camera,
    );
    assert!(
        mean_abs_diff(&emissive_px, &no_emission_px) > 5.0,
        "emissive must still contribute under a second light"
    );

    let normal_world = single_block_world(&registry, "bread:pbr_normal");
    let with_normal = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low,
        &normal_world,
        &art,
        &camera,
    );
    let flat = render(
        &core,
        &atlas,
        Some(&mer),
        None,
        low,
        &normal_world,
        &art,
        &camera,
    );
    assert!(
        mean_abs_diff(&with_normal, &flat) > 1.0,
        "normal mapping must still contribute under a second light"
    );
}

#[test]
fn biome_tint_combines_with_pbr_shading() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let camera = highlight_camera();

    let make_palette = |foliage: bread_resources::Rgb, id: &str| {
        let biome = ClientBiome {
            identifier: id.to_owned(),
            grass: Some(TintSource::Color(foliage)),
            foliage: Some(TintSource::Color(foliage)),
            dry_foliage: None,
            grass_is_shaded: false,
            fog_identifier: None,
            sky_color: None,
            atmosphere_identifier: None,
        };
        let mut client = std::collections::BTreeMap::new();
        client.insert(id.to_owned(), biome);
        BiomePalette::resolve(
            &client,
            &std::collections::BTreeMap::new(),
            &ColormapLibrary::default(),
            ColormapIndexing::default(),
        )
        .unwrap()
    };
    let red = make_palette(
        bread_resources::Rgb {
            r: 220,
            g: 40,
            b: 40,
        },
        "test:red",
    );
    let green = make_palette(
        bread_resources::Rgb {
            r: 40,
            g: 220,
            b: 40,
        },
        "test:green",
    );

    let mut world = single_block_world(&registry, "bread:pbr_foliage");
    let mut biomes = BiomeRegistry::new();
    let red_id = biomes.register("test:red");
    world.set_biome_column(0, 0, red_id);

    // The block must be in the PBR bucket, not the classic one.
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let probe = mesher.mesh_dirty(&world, &art, None, None, None);
    assert!(
        probe[0].1.opaque_pbr.index_count() > 0,
        "tinted PBR block must render through the PBR path"
    );

    let red_resolver = TintResolver {
        biomes: &biomes,
        palette: &red,
    };
    let red_px = render_with_tint(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        lighting(),
        &world,
        &art,
        &camera,
        &red_resolver,
    );

    let mut green_biomes = BiomeRegistry::new();
    let green_id = green_biomes.register("test:green");
    let mut green_world = single_block_world(&registry, "bread:pbr_foliage");
    green_world.set_biome_column(0, 0, green_id);
    let green_resolver = TintResolver {
        biomes: &green_biomes,
        palette: &green,
    };
    let green_px = render_with_tint(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        lighting(),
        &green_world,
        &art,
        &camera,
        &green_resolver,
    );

    let diff = mean_abs_diff(&red_px, &green_px);
    eprintln!("combined tint+PBR: red vs green foliage mean diff {diff:.2}");
    assert!(
        diff > 5.0,
        "biome tint must change a PBR material's colour (mean {diff:.2})"
    );
}

/// Reports CPU meshing and GPU-upload work separately. The mesh timing is a
/// host debug-build figure; upload bytes are exact. AVD frame timings are
/// reported separately in the milestone report (SwiftShader, not hardware).
#[test]
fn cpu_mesh_and_upload_work_are_measured_separately() {
    let core = headless_core();
    let registry = fixture_registry();
    let mut world = World::new(StateId(0));
    build_fixture_world(&mut world, &registry);
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal) = {
        let (m, n, _) = pbr_atlases(&atlas);
        (m, n)
    };
    let sections = [
        SectionPos::new(0, 0, 0),
        SectionPos::new(1, 0, 0),
        SectionPos::new(0, 0, 1),
        SectionPos::new(1, 0, 1),
    ];
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty(sections);
    let start = std::time::Instant::now();
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    let mesh_ms = start.elapsed().as_secs_f64() * 1000.0;

    let mut render_world =
        RenderWorld::new_with_pbr(&core, &atlas, Some(&mer), Some(&normal), wgpu::Color::BLACK)
            .unwrap();
    render_world.set_lighting(&core, WorldLighting::default());
    let update =
        render_world.replace_meshes(&core, updates.into_iter().map(|(s, m, _)| (s, m)).collect());
    let data_bytes = 2 * (mer.width * mer.height * 4) as u64;
    eprintln!(
        "cpu mesh: {mesh_ms:.2} ms (host build); mesh store upload: {} bytes in {} sections; PBR data atlases: {} bytes (2 x {}x{} Rgba8)",
        update.bytes_uploaded, update.sections_rebuilt, data_bytes, mer.width, mer.height
    );
    assert!(update.bytes_uploaded > 0);
    assert_eq!(update.sections_rebuilt, 4);
    assert_eq!(data_bytes, 2 * 128 * 128 * 4);
}

// --- Sky and fog quantitative checks --------------------------------------

fn day_sky() -> WorldLighting {
    let mut l = lighting();
    l.sky.zenith = [0.10, 0.20, 0.55];
    l.sky.horizon = [0.55, 0.72, 0.95];
    l.sky.sun_glow = [1.0, 0.95, 0.80];
    l.sky.glow_intensity = 0.35;
    l.sky.glow_power = 48.0;
    l
}

fn dusk_sky() -> WorldLighting {
    let mut l = lighting();
    l.sky.zenith = [0.03, 0.04, 0.10];
    l.sky.horizon = [0.70, 0.25, 0.10];
    l.sky.sun_glow = [1.0, 0.45, 0.15];
    l.sky.glow_intensity = 0.8;
    l.sky.glow_power = 16.0;
    l
}

#[test]
fn sky_configuration_changes_only_the_sky_path() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let world = World::new(StateId(0)); // no geometry: sky only
    let camera = showcase_camera();

    let day = render(&core, &atlas, None, None, day_sky(), &world, &art, &camera);
    let day_again = render(&core, &atlas, None, None, day_sky(), &world, &art, &camera);
    let dusk = render(&core, &atlas, None, None, dusk_sky(), &world, &art, &camera);
    assert_eq!(day, day_again, "sky rendering must be deterministic");

    let diff = mean_abs_diff(&day, &dusk);
    eprintln!("sky day vs dusk mean diff {diff:.2}");
    assert!(
        diff > 5.0,
        "sky configuration must change the image ({diff:.2})"
    );
}

#[test]
fn fog_density_is_monotonic_and_color_is_configurable() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let world = showcase_world(&registry);
    let camera = showcase_camera();

    let clear = lighting();
    let clear_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        clear,
        &world,
        &art,
        &camera,
    );
    let mut previous = 0.0;
    for density in [0.0, 0.3, 0.6, 0.9] {
        let mut fogged = lighting();
        fogged.fog.color = [0.55, 0.20, 0.08];
        fogged.fog.start = 2.0;
        fogged.fog.end = 20.0;
        fogged.fog.density = density;
        let px = render(
            &core,
            &atlas,
            Some(&mer),
            Some(&normal),
            fogged,
            &world,
            &art,
            &camera,
        );
        let diff = mean_abs_diff(&clear_px, &px);
        eprintln!("fog density {density}: mean diff vs clear {diff:.2}");
        assert!(
            diff >= previous - 0.01,
            "fog effect must grow with density ({density}: {diff:.2} < {previous:.2})"
        );
        previous = diff;
    }
    assert!(previous > 5.0, "maximum density must visibly fog the scene");

    let mut cool = lighting();
    cool.fog.color = [0.10, 0.25, 0.60];
    cool.fog.start = 2.0;
    cool.fog.end = 20.0;
    cool.fog.density = 0.8;
    let cool_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        cool,
        &world,
        &art,
        &camera,
    );
    let mut warm = cool;
    warm.fog.color = [0.60, 0.18, 0.06];
    let warm_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        warm,
        &world,
        &art,
        &camera,
    );
    let color_diff = mean_abs_diff(&cool_px, &warm_px);
    eprintln!("fog colour change mean diff {color_diff:.2}");
    assert!(color_diff > 5.0, "fog colour must change the image");
}

#[test]
fn fog_affects_opaque_and_cutout_geometry_but_not_sky() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    let mut world = World::new(StateId(0));
    world
        .set_block(
            BlockPos::new(0, 0, 0),
            registry.find("bread:stone").unwrap(),
        )
        .unwrap();
    world
        .set_block(
            BlockPos::new(1, 0, 0),
            registry.find("bread:plant").unwrap(),
        )
        .unwrap();
    world
        .set_block(
            BlockPos::new(0, 1, 0),
            registry.find("bread:leaves").unwrap(),
        )
        .unwrap();
    let camera = PerspectiveCamera::look_at(
        Vec3::new(0.8, 3.6, 6.5),
        Vec3::new(0.8, 0.6, 0.0),
        48.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    )
    .unwrap();

    // Black sky so the metric isolates geometry from the background.
    let mut clear = lighting();
    clear.sky.zenith = [0.0; 3];
    clear.sky.horizon = [0.0; 3];
    clear.sky.sun_glow = [0.0; 3];
    clear.sky.glow_intensity = 0.0;
    let clear_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        clear,
        &world,
        &art,
        &camera,
    );
    let mut fogged = clear;
    fogged.fog.color = [0.65, 0.30, 0.10];
    fogged.fog.start = 0.5;
    fogged.fog.end = 4.0;
    fogged.fog.density = 0.9;
    let fogged_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        fogged,
        &world,
        &art,
        &camera,
    );

    let content_diff = mean_abs_diff(&clear_px, &fogged_px);
    let non_background = |px: &[u8]| {
        px.chunks_exact(4)
            .filter(|p| p[0] > 8 || p[1] > 8 || p[2] > 8)
            .count()
    };
    eprintln!(
        "fog content diff {content_diff:.2}; non-background clear/fogged: {} / {}",
        non_background(&clear_px),
        non_background(&fogged_px)
    );
    assert!(
        content_diff > 5.0,
        "fog must affect opaque + cutout geometry"
    );
    assert!(
        non_background(&clear_px) > 100,
        "cutout/opaque geometry is visible"
    );
    assert!(
        non_background(&fogged_px) >= 100,
        "fogged cutout keeps its silhouette"
    );
}

#[test]
fn fog_does_not_touch_the_sky() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let world = World::new(StateId(0));
    let camera = showcase_camera();

    let mut clear = lighting();
    clear.sky.zenith = [0.10, 0.20, 0.55];
    clear.sky.horizon = [0.55, 0.72, 0.95];
    let clear_px = render(&core, &atlas, None, None, clear, &world, &art, &camera);
    let mut fogged = clear;
    fogged.fog.color = [0.9, 0.1, 0.1];
    fogged.fog.start = 0.0;
    fogged.fog.end = 1.0;
    fogged.fog.density = 1.0;
    let fogged_px = render(&core, &atlas, None, None, fogged, &world, &art, &camera);
    assert_eq!(
        clear_px, fogged_px,
        "fog must not affect the sky pass (no geometry to fog)"
    );
}

#[test]
fn pbr_materials_and_lighting_compose_with_fog() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let (mer, normal, _) = pbr_atlases(&atlas);
    // A close specular metal keeps the directional-light response strong
    // while fog is applied.
    let world = single_block_world(&registry, "bread:pbr_metal");
    let camera = highlight_camera();

    let clear = lighting();
    let clear_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        clear,
        &world,
        &art,
        &camera,
    );
    let mut fogged = lighting();
    fogged.fog.color = [0.15, 0.30, 0.60];
    fogged.fog.start = 2.0;
    fogged.fog.end = 8.0;
    fogged.fog.density = 0.5;
    let fogged_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        fogged,
        &world,
        &art,
        &camera,
    );
    let fog_diff = mean_abs_diff(&clear_px, &fogged_px);
    eprintln!("PBR fog mean diff {fog_diff:.2}");
    assert!(fog_diff > 5.0, "PBR materials must be fogged");

    // Same fog under a second sun: fog + lighting compose independently.
    let mut low = fogged;
    low.sun.direction = Vec3::new(-0.62, 0.36, 0.70).normalize();
    let low_px = render(
        &core,
        &atlas,
        Some(&mer),
        Some(&normal),
        low,
        &world,
        &art,
        &camera,
    );
    let lighting_diff = mean_abs_diff(&fogged_px, &low_px);
    eprintln!("fog + changed lighting mean diff {lighting_diff:.2}");
    assert!(
        lighting_diff > 5.0,
        "fog must compose with a changed directional light ({lighting_diff:.2})"
    );
}

/// `sky.enabled = false` must skip the sky pass and leave the clear colour.
#[test]
fn disabling_sky_skips_the_sky_pass() {
    let core = headless_core();
    let registry = fixture_registry();
    let atlas = fixture_atlas();
    let art = fixture_art(&registry, &atlas);
    let world = World::new(StateId(0));
    let camera = showcase_camera();

    let mut clear = lighting();
    clear.sky.enabled = false;
    let empty = render(&core, &atlas, None, None, clear, &world, &art, &camera);
    // `render` clears to black; with no geometry and no sky every pixel is black.
    assert!(
        empty
            .chunks_exact(4)
            .all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0),
        "sky-disabled empty scene must be exactly the clear colour"
    );

    let mut sky = lighting();
    sky.sky.zenith = [0.10, 0.20, 0.55];
    sky.sky.horizon = [0.55, 0.72, 0.95];
    let with_sky = render(&core, &atlas, None, None, sky, &world, &art, &camera);
    assert_ne!(empty, with_sky, "enabling sky must change the background");
}
