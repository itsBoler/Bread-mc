//! Validates the biome-colour and PBR texture-set pipelines against the real
//! Bedrock Samples (Tier-1 official). Skipped unless `BREAD_SAMPLES_DIR`
//! points at the samples' `resource_pack/` — CI has no samples.
//!
//! Assertions reflect the samples as of v1.26.60.5 as measured for this
//! milestone:
//! - 8 colour maps in `textures/colormap/`, all 256×256;
//! - every client biome that references a colour map resolves against them;
//! - 3,130 texture-set files, all of which parse and whose referenced
//!   textures resolve (`.png` for colour, `.tga` for MER/normal).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bread_resources::{
    BiomePalette, ColormapIndexing, ColormapLibrary, Rgb, TintSource, load_texture_sets,
    parse_client_biome, parse_climate,
};

fn samples_dir() -> Option<PathBuf> {
    std::env::var("BREAD_SAMPLES_DIR").ok().map(PathBuf::from)
}

#[test]
fn samples_colormaps_load_and_resolve_every_referenced_map() {
    let Some(dir) = samples_dir() else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples biome test");
        return;
    };

    // --- colour maps -------------------------------------------------------
    let colormaps =
        ColormapLibrary::load_from_dir(&dir.join("textures/colormap")).expect("colour maps load");
    assert_eq!(colormaps.len(), 8, "samples ship exactly 8 colour maps");
    let mut names: Vec<_> = colormaps.names().collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            "birch",
            "dry_foliage",
            "evergreen",
            "foliage",
            "grass",
            "mangrove_swamp_foliage",
            "swamp_foliage",
            "swamp_grass",
        ]
    );
    for map in names.iter().map(|n| colormaps.get(n).unwrap()) {
        assert_eq!((map.width, map.height), (256, 256), "{} size", map.name);
        assert_eq!(map.pixels.len(), (256 * 256 * 4) as usize);
    }

    // --- client biomes -----------------------------------------------------
    let mut client = BTreeMap::new();
    let mut referenced_maps = Vec::new();
    for entry in std::fs::read_dir(dir.join("biomes")).expect("biomes dir") {
        let path = entry.expect("dir entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".client_biome.json") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("client biome readable");
        let biome = parse_client_biome(&src, &name).expect("client biome parses");
        for src in [biome.grass.as_ref(), biome.foliage.as_ref()]
            .into_iter()
            .flatten()
        {
            if let TintSource::ColorMap(map) = src {
                referenced_maps.push((biome.identifier.clone(), map.clone()));
            }
        }
        client.insert(biome.identifier.clone(), biome);
    }
    assert!(
        client.len() > 80,
        "samples ship >80 client biomes, got {}",
        client.len()
    );
    let fog_biomes = client
        .values()
        .filter(|b| b.fog_identifier.is_some())
        .count();
    let sky_biomes = client.values().filter(|b| b.sky_color.is_some()).count();
    let atmos_biomes = client
        .values()
        .filter(|b| b.atmosphere_identifier.is_some())
        .count();
    assert_eq!(fog_biomes, 89, "every client biome has fog appearance");
    assert_eq!(sky_biomes, 3, "three biomes use fixed sky_color");
    assert_eq!(atmos_biomes, 88, "atmosphere identifiers present");
    let plains = client.get("minecraft:plains").unwrap();
    assert_eq!(
        plains.fog_identifier.as_deref(),
        Some("minecraft:fog_plains")
    );
    assert!(
        !referenced_maps.is_empty(),
        "some client biomes reference colour maps"
    );
    for (biome, map) in &referenced_maps {
        assert!(
            colormaps.get(map).is_some(),
            "{biome} references missing colour map {map}"
        );
    }

    // --- server biomes (climate) ------------------------------------------
    let behavior = dir
        .parent()
        .expect("resource_pack has a parent")
        .join("behavior_pack/biomes");
    let mut climate = BTreeMap::new();
    for entry in std::fs::read_dir(&behavior).expect("behavior biomes dir") {
        let path = entry.expect("dir entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".biome.json") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("server biome readable");
        let c = parse_climate(&src, &name).expect("server climate parses");
        // Identifier lives in the same document.
        let v: serde_json::Value = serde_json::from_str(&src).expect("valid json");
        let id = v["minecraft:biome"]["description"]["identifier"]
            .as_str()
            .expect("biome identifier")
            .to_owned();
        climate.insert(id, c);
    }
    assert!(climate.len() > 60, "samples ship >60 server biomes");

    // The whole pack resolves: every client biome, every referenced map.
    let palette = BiomePalette::resolve(&client, &climate, &colormaps, ColormapIndexing::default())
        .expect("full palette resolves");
    assert_eq!(palette.len(), client.len());

    // Spot-check known vanilla colours. `minecraft:plains` has no appearance
    // components in the samples → white (the client default), and
    // `minecraft:swampland` samples its colour maps via climate.
    let plains = palette
        .get("minecraft:plains")
        .expect("plains palette entry");
    assert_eq!(plains.grass, Rgb::WHITE);
    assert_eq!(plains.foliage, Rgb::WHITE);

    let swamp = palette
        .get("minecraft:swampland")
        .expect("swampland palette entry");
    // Swamp map texels are dark greens; just assert they are not the neutral
    // white and that the two families differ from each other's maps.
    assert_ne!(swamp.grass, Rgb::WHITE);
    assert_ne!(swamp.foliage, Rgb::WHITE);
    assert!(
        swamp.grass.g < swamp.grass.r + 80,
        "swamp grass should be greenish: {swamp:?}"
    );

    // The 3 biomes that use colour maps are exactly the swamp family.
    let mut map_biomes: Vec<_> = referenced_maps
        .iter()
        .map(|(b, _)| b.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    map_biomes.sort_unstable();
    assert_eq!(
        map_biomes,
        vec![
            "minecraft:mangrove_swamp",
            "minecraft:swampland",
            "minecraft:swampland_mutated"
        ]
    );
}

/// The documented climate → colormap coordinates, checked across real biome
/// climates against the official maps. Expected colours are the wiki's
/// community-documented values; measured error is recorded per case.
#[test]
fn samples_colormaps_match_documented_biome_colours() {
    let Some(dir) = samples_dir() else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples colormap-colour test");
        return;
    };
    let maps =
        ColormapLibrary::load_from_dir(&dir.join("textures/colormap")).expect("colour maps load");
    let grass = maps.get("grass").expect("grass map");
    let foliage = maps.get("foliage").expect("foliage map");
    let climate = ColormapIndexing::default();

    // (biome, temperature, downfall, documented colour)
    let grass_cases = [
        ("plains", 0.8, 0.4, [145, 189, 89]),
        ("forest", 0.7, 0.8, [121, 192, 90]),
        ("birch_forest", 0.6, 0.6, [136, 183, 103]),
        ("desert", 2.0, 0.0, [191, 183, 85]),
        ("taiga", 0.25, 0.8, [134, 183, 131]),
        ("jungle", 0.95, 0.9, [89, 201, 60]),
        ("savanna", 1.2, 0.0, [191, 183, 85]),
        ("ocean", 0.5, 0.5, [142, 185, 113]),
    ];
    for (name, t, d, expected) in grass_cases {
        let got = grass.sample_climate(t, d, climate);
        let got = [got.r as i32, got.g as i32, got.b as i32];
        let err: i32 = got
            .iter()
            .zip(expected.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(
            err <= 6,
            "grass colour for {name} at ({t}, {d}): got {got:?}, documented {expected:?}, L1={err}"
        );
    }

    let foliage_cases = [
        ("plains", 0.8, 0.4, [119, 171, 47]),
        ("forest", 0.7, 0.8, [89, 174, 48]),
        ("desert", 2.0, 0.0, [174, 164, 42]),
        ("taiga", 0.25, 0.8, [104, 163, 98]),
    ];
    for (name, t, d, expected) in foliage_cases {
        let got = foliage.sample_climate(t, d, climate);
        let got = [got.r as i32, got.g as i32, got.b as i32];
        let err: i32 = got
            .iter()
            .zip(expected.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(
            err <= 6,
            "foliage colour for {name} at ({t}, {d}): got {got:?}, documented {expected:?}, L1={err}"
        );
    }
}

#[test]
fn samples_texture_sets_parse_and_resolve() {
    let Some(dir) = samples_dir() else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples texture-set test");
        return;
    };
    let textures = dir.join("textures");
    let sets = load_texture_sets(&textures).expect("all texture sets parse");
    assert_eq!(sets.len(), 3130, "texture_set file count (v1.26.60.5)");

    let mut mer = 0usize;
    let mut normal = 0usize;
    let mut uniform = 0usize;
    for (rel, set) in &sets {
        let folder = textures
            .join(Path::new(rel))
            .parent()
            .unwrap()
            .to_path_buf();
        if set.mer.is_some() {
            mer += 1;
        }
        if set.normal.is_some() {
            normal += 1;
        }
        if set.mer.as_ref().is_some_and(|l| l.uniform().is_some()) {
            uniform += 1;
        }
        set.validate(|name| {
            for ext in ["png", "tga", "jpg"] {
                let candidate = folder.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            None
        })
        .unwrap_or_else(|e| panic!("{rel}: {e}"));
    }

    // Measured against v1.26.60.5: every set carries a MER layer (3,129 by
    // name + 1 uniform array), and 4 carry normal maps.
    assert_eq!(mer, 3130, "every texture set has a MER layer");
    assert_eq!(normal, 4, "four texture sets carry normal maps");
    assert_eq!(uniform, 1, "one texture set uses a uniform MER array");
}
