//! Real-asset biome tint test (skipped unless `BREAD_SAMPLES_DIR` is set).
//!
//! Builds a tiny atlas from the samples' actual `grass_top`/`grass_side`/
//! `dirt` textures, applies the real `textures/colormap/grass.png` through a
//! client-biome colour-map reference, and checks per-face tint on a
//! `minecraft:grass_block`-shaped block.
//!
//! This is deliberately *not* fixture content: it validates the tint path
//! against official textures and the official colormap. It still does not
//! constitute a Bedrock visual comparison (no reference render exists here).

use std::path::PathBuf;

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{BlockArt, SectionMesher};
use bread_resources::{
    AtlasOptions, BiomePalette, ClientBiome, ColormapIndexing, ColormapLibrary, TintSource,
    build_atlas, parse_climate,
};
use bread_world::{BiomeRegistry, StateId, StateRegistry, World};

fn samples_dir() -> Option<PathBuf> {
    std::env::var("BREAD_SAMPLES_DIR").ok().map(PathBuf::from)
}

#[test]
fn real_grass_block_is_tinted_from_the_official_colormap() {
    let Some(pack) = samples_dir() else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples grass-tint test");
        return;
    };

    // --- tiny atlas from the real block textures -------------------------
    let desc = r#"{
        "texture_name": "atlas.samples-grass",
        "texture_data": {
            "grass_top": { "textures": "textures/blocks/grass_top" },
            "grass_side": { "textures": "textures/blocks/grass_side" },
            "dirt": { "textures": "textures/blocks/dirt" },
            "missing": { "textures": "textures/blocks/dirt" }
        }
    }"#;
    let desc = bread_resources::TextureAtlas::from_str(desc, "grass.json").unwrap();
    let atlas = build_atlas(
        &desc,
        &pack,
        AtlasOptions {
            padding: 2,
            max_size: 64,
            mip_levels: 1,
        },
    )
    .expect("real grass textures pack");

    // --- real colormap + real climate ------------------------------------
    let colormaps = ColormapLibrary::load_from_dir(&pack.join("textures/colormap")).unwrap();
    let climate_src = std::fs::read_to_string(
        pack.parent()
            .unwrap()
            .join("behavior_pack/biomes/plains.biome.json"),
    )
    .unwrap();
    let climate = parse_climate(&climate_src, "plains.biome.json").unwrap();
    assert_eq!((climate.temperature, climate.downfall), (0.8, 0.4));

    // The samples' `minecraft:plains` has no appearance component (defaults
    // to white), so declare the colour-map form explicitly to exercise the
    // map path with the real climate.
    let biome = ClientBiome {
        identifier: "minecraft:plains".to_owned(),
        grass: Some(TintSource::ColorMap("grass".to_owned())),
        foliage: Some(TintSource::ColorMap("foliage".to_owned())),
        dry_foliage: None,
        grass_is_shaded: false,
        fog_identifier: None,
        sky_color: None,
        atmosphere_identifier: None,
    };
    let mut client = std::collections::BTreeMap::new();
    client.insert(biome.identifier.clone(), biome);
    let mut climates = std::collections::BTreeMap::new();
    climates.insert("minecraft:plains".to_owned(), climate);
    let palette =
        BiomePalette::resolve(&client, &climates, &colormaps, ColormapIndexing::default()).unwrap();
    let colors = *palette.get("minecraft:plains").unwrap();
    // The documented plains colour is #91BD59 (145,189,89).
    let got = [
        colors.grass.r as i32,
        colors.grass.g as i32,
        colors.grass.b as i32,
    ];
    let expected = [145, 189, 89];
    let err: i32 = got
        .iter()
        .zip(expected.iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(err <= 6, "plains grass {got:?} vs documented {expected:?}");

    // --- block table with per-face tint declarations ---------------------
    let table = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "minecraft:grass_block": {
                "geometry": "cube",
                "occlusion": "full",
                "material": "opaque",
                "textures": { "up": "grass_top", "side": "grass_side", "down": "dirt" },
                "tint": { "up": "grass", "side": "grass" }
            }
        }
    }"#;
    let table = bread_resources::BlockTable::from_str(table, "grass_block.json").unwrap();
    let mut registry = StateRegistry::new();
    registry.register("minecraft:air").unwrap();
    registry.register("minecraft:grass_block").unwrap();
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(&registry, &table, &atlas, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");

    let mut world = World::new(StateId(0));
    world
        .set_block(
            BlockPos::new(0, 0, 0),
            registry.find("minecraft:grass_block").unwrap(),
        )
        .unwrap();
    let mut biomes = BiomeRegistry::new();
    let id = biomes.register("minecraft:plains");
    world.set_biome_column(0, 0, id);
    let resolver = bread_render::TintResolver {
        biomes: &biomes,
        palette: &palette,
    };

    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, Some(&resolver), None, None);
    let meshes = &updates[0].1;
    let tint = [colors.grass.r, colors.grass.g, colors.grass.b, 255];
    let tinted = meshes
        .opaque
        .vertices
        .iter()
        .filter(|v| v.tint == tint)
        .count();
    assert_eq!(
        tinted, 20,
        "top + four side faces carry the grass tint, dirt-only bottom does not"
    );
    assert_eq!(
        meshes
            .opaque
            .vertices
            .iter()
            .filter(|v| v.tint == bread_render::mesh::NO_TINT)
            .count(),
        4,
        "only the bottom face stays neutral"
    );

    // The real grass textures are grayscale masks (tint is a multiply).
    let top = &atlas.levels[0].2;
    let rect = atlas.tiles.get("grass_top").unwrap();
    for y in rect.y..rect.y + rect.height {
        for x in rect.x..rect.x + rect.width {
            let i = ((y * atlas.width + x) * 4) as usize;
            let (r, g, b) = (top[i], top[i + 1], top[i + 2]);
            assert!(
                r == g && g == b,
                "grass_top must be grayscale at ({x},{y}): {r},{g},{b}"
            );
        }
    }
}
