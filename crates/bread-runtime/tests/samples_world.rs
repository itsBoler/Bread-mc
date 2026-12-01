//! Samples-derived render test — verifies BREAD renders with the actual
//! Mojang Bedrock Samples resources (when present), not just our fixtures.
//!
//! Skips unless `BREAD_SAMPLES_DIR` points at the samples' `resource_pack/`.
//!
//! What it does, and what it honestly does NOT:
//! - Builds a world from the samples' own texture mappings (`blocks.json`),
//!   with a synthetic BREAD block table (fixture-geometry: full cubes with
//!   fixture occlusion/material) around it. The samples ship no
//!   geometry/opacity definitions for vanilla blocks, so this test proves the
//!   *resource pipeline* (atlas + block texture maps), not vanilla
//!   geometry classification (which the samples cannot evidence — see
//!   docs/audit/asset-inventory.md).
//! - Renders with the real samples atlas textures on Lavapipe.
//! - Writes `out/reports/samples_world.png` for human review (path relative to
//!   the repository root).
//!
//! **Known limitation (verified 2026-11-14):** the samples ship grayscale
//! grass/foliage textures; vanilla tints them at runtime from
//! `textures/colormap/grass.png` × biome colors (`minecraft:grass_color` in
//! `.client_biome.json`). BREAD does not apply the tint yet (Phase 5+), so
//! this render's grass is correctly grayscale — it is NOT vanilla-colored and
//! makes no such claim.

use std::path::PathBuf;

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{BlockArt, PerspectiveCamera, RenderWorld, RendererCore, SectionMesher};
use bread_resources::{AtlasOptions, BlockTable, ResourcePack, TextureMapping, build_atlas};
use bread_world::{StateId, World};
use glam::Vec3;

#[test]
fn samples_world_renders_with_samples_resources() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples render test");
        return;
    };
    let pack = ResourcePack::open(&dir).expect("samples pack opens");
    let blocks = pack.block_textures().expect("samples blocks.json parses");

    // --- Build a synthetic BREAD block table from the samples' own mappings ---
    // Geometry/material/occlusion are fixture values, clearly labeled synthetic;
    // only textures+sounds come from the samples.
    let chosen = [
        "grass",
        "dirt",
        "stone",
        "oak_planks",
        "cobblestone",
        "sand",
    ];
    let mut table_json = serde_json::Map::new();
    for name in chosen {
        let entry = blocks
            .entries
            .get(name)
            .unwrap_or_else(|| panic!("samples blocks.json has no `{name}`"));
        let textures = match &entry.textures {
            Some(TextureMapping::Single(t)) => serde_json::json!(t),
            Some(TextureMapping::Faces(map)) => serde_json::Value::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                    .collect(),
            ),
            None => panic!("samples block `{name}` has no textures"),
        };
        let mut def = serde_json::Map::new();
        def.insert("geometry".into(), serde_json::json!("cube"));
        def.insert("occlusion".into(), serde_json::json!("full"));
        def.insert("material".into(), serde_json::json!("opaque"));
        if let Some(sound) = &entry.sound {
            def.insert("sound".into(), serde_json::json!(sound));
        }
        def.insert("textures".into(), textures);
        table_json.insert(format!("minecraft:{name}"), serde_json::Value::Object(def));
    }
    let table_src =
        serde_json::json!({ "format_version": "1.0.0", "blocks": table_json }).to_string();
    let table = BlockTable::from_str(&table_src, "samples-derived-table.json")
        .expect("derived table parses");

    // --- Real samples atlas, built with the real loader ---
    let atlas_desc = pack.terrain_atlas().expect("samples terrain atlas parses");
    let atlas_image = build_atlas(
        &atlas_desc,
        pack.root(),
        AtlasOptions {
            padding: 2,
            max_size: 2048,
            mip_levels: 4,
        },
    )
    .expect("samples atlas builds");
    eprintln!(
        "samples atlas: {} tiles packed (mip levels: {})",
        atlas_image.tiles.len(),
        atlas_image.levels.len()
    );

    // --- Registry ---
    let mut registry = bread_world::StateRegistry::new();
    registry.register("minecraft:air").unwrap();
    for name in chosen {
        registry.register(format!("minecraft:{name}")).unwrap();
    }

    // --- World: 16×16 island with samples blocks ---
    let mut world = World::new(StateId(0));
    let stone = registry.find("minecraft:stone").unwrap();
    let dirt = registry.find("minecraft:dirt").unwrap();
    let grass = registry.find("minecraft:grass").unwrap();
    let planks = registry.find("minecraft:oak_planks").unwrap();
    let cobble = registry.find("minecraft:cobblestone").unwrap();
    let sand = registry.find("minecraft:sand").unwrap();

    for x in 0..16 {
        for z in 0..16 {
            for y in 0..=2 {
                world.set_block(BlockPos::new(x, y, z), stone).unwrap();
            }
            world.set_block(BlockPos::new(x, 3, z), dirt).unwrap();
            world.set_block(BlockPos::new(x, 4, z), grass).unwrap();
        }
    }
    // Oak planks pillar on the grass, cobblestone accents, sand patch.
    for y in 5..=7 {
        world.set_block(BlockPos::new(8, y, 8), planks).unwrap();
    }
    for (x, z) in [(8, 6), (8, 10), (6, 8), (10, 8)] {
        world.set_block(BlockPos::new(x, 5, z), cobble).unwrap();
    }
    for x in 2..5 {
        for z in 2..5 {
            world.set_block(BlockPos::new(x, 4, z), sand).unwrap();
        }
    }

    // --- Mesh via the real path ---
    let mut warnings = Vec::new();
    let art = BlockArt::resolve(&registry, &table, &atlas_image, &mut warnings);
    for warning in &warnings {
        eprintln!("block art warning: {warning}");
    }
    assert!(
        warnings.is_empty(),
        "samples block art must resolve, got: {warnings:?}"
    );
    let mut mesher = SectionMesher::new();
    mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
    let updates = mesher.mesh_dirty(&world, &art, None, None, None);
    assert_eq!(updates.len(), 1);
    let stats = updates[0].2;
    eprintln!(
        "section meshed in {:?}: faces_emitted={} faces_culled={} verts={}",
        stats.elapsed, stats.faces_emitted, stats.faces_culled, stats.vertices
    );
    assert!(stats.faces_emitted > 500);

    // --- Render headless ---
    let core = RendererCore::headless().expect("headless vulkan");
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

    let aspect = 16.0f32 / 9.0;
    let camera = PerspectiveCamera::look_at(
        Vec3::new(22.0, 16.0, 22.0),
        Vec3::new(8.0, 3.0, 8.0),
        52.0_f32.to_radians(),
        aspect,
        0.1,
        200.0,
    )
    .expect("camera");
    let vp = camera.view_projection();
    render_world.set_camera(&core, vp);

    let pixels = render_world
        .render_to_texture(&core, vp, 320, 180)
        .expect("samples world renders");
    assert_eq!(pixels.len(), 320 * 180 * 4);

    // --- Write artifact for inspection (runs before assertions) ---
    let out = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../out/reports/samples_world.png"
    ));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    image::RgbaImage::from_raw(320, 180, pixels.clone())
        .expect("rgba image")
        .save(&out)
        .expect("write samples_world.png");
    eprintln!("samples world render written to {}", out.display());

    // --- Content assertions ---
    // NOTE: the samples ship *grayscale* grass/foliage (tinted at runtime by
    // vanilla via `textures/colormap/grass.png` × biome colors). This render
    // reproduces the untinted inputs — it proves the atlas/tile pipeline on
    // real resources, not vanilla biome-tinted colors. Grass here is
    // correctly grayscale.
    let mut hues = std::collections::HashSet::new();
    for p in pixels.chunks_exact(4) {
        hues.insert((p[0] / 24, p[1] / 24, p[2] / 24));
    }
    assert!(
        hues.len() >= 8,
        "samples render too few hues ({}) — sampling broken?",
        hues.len()
    );

    // Every non-background pixel must come from the atlas (or a bit of
    // sRGB convert shading). Flag pixels whose 4-bit bucket is foreign to
    // the atlas entirely — that catches sampling/UV disasters robustly.
    let atlas_buckets: std::collections::HashSet<(u8, u8, u8)> = atlas_image.levels[0]
        .2
        .chunks_exact(4)
        .map(|p| (p[0] / 24, p[1] / 24, p[2] / 24))
        .collect();
    let mut foreign = 0usize;
    let mut sampled = 0usize;
    for p in pixels.chunks_exact(4) {
        let bucket = (p[0] / 24, p[1] / 24, p[2] / 24);
        let is_background = p[2] > p[0] && p[2] > p[1] && p[0] < 40;
        if is_background {
            continue;
        }
        sampled += 1;
        if !atlas_buckets.contains(&bucket) {
            foreign += 1;
        }
    }
    let foreign_fraction = foreign as f64 / sampled as f64;
    eprintln!("atlas-foreign pixel fraction: {foreign_fraction:.4} ({foreign}/{sampled})");
    assert!(
        foreign_fraction < 0.25,
        "too many pixels foreign to the atlas ({foreign_fraction:.2})"
    );
}
