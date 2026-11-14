//! Builds the full atlas from the real Bedrock Samples (when present) to pin
//! the loader's behavior against real-world content. Skipped unless
//! `BREAD_SAMPLES_DIR` points at the samples' `resource_pack/` — CI has no
//! samples; dev machines do.
//!
//! Assertions reflect the samples as of v1.26.60.5:
//! - 1,367 declared entries; strips (vertical/horizontal) slice into frames.
//! - 15 entries are genuinely absent (the `cake` variants and
//!   `hanging_pale_moss`) and are substituted with the `missing` tile — the
//!   pack is built, not rejected; each substitution is a warning.
//! - 2 tiles ship non-frame-aligned rows (`end_gateway`, `end_portal`,
//!   16×17) and are cropped with a warning.

use bread_resources::{AtlasOptions, ResourcePack, build_atlas};

#[test]
fn samples_atlas_builds_with_known_anomalies() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples atlas test");
        return;
    };

    let pack = ResourcePack::open(&dir).expect("open samples pack");
    let desc = pack.terrain_atlas().expect("terrain description");
    assert_eq!(
        desc.len(),
        1367,
        "terrain_texture.json entry count (v1.26.60.5)"
    );

    let atlas = build_atlas(
        &desc,
        pack.root(),
        AtlasOptions {
            padding: 2,
            max_size: 2048,
            mip_levels: 4,
        },
    )
    .expect("samples atlas must build");

    // Strips slice into frames; aliases share rects — the samples resolve to
    // ~2,128 slots (measured 2026-11-14), comfortably above the entry count.
    assert!(
        atlas.tiles.len() > desc.len(),
        "strip slicing should yield more slots than declared entries"
    );
    assert_eq!(atlas.levels.len(), 4);
    assert_eq!(atlas.width, atlas.height);

    for w in &atlas.warnings {
        eprintln!("warning: {w}");
    }
    let cake_subs = atlas
        .warnings
        .iter()
        .filter(|w| w.contains("substituting missing tile"))
        .count();
    assert_eq!(
        cake_subs, 15,
        "the 15 genuinely-absent tiles are substituted"
    );

    let crops = atlas
        .warnings
        .iter()
        .filter(|w| w.contains("dropped"))
        .count();
    assert_eq!(crops, 2, "end_gateway and end_portal ship 16x17");

    // Spot-check known strip slicing and mip ordering.
    assert!(atlas.tiles.contains_key("fire_0#0"));
    assert!(atlas.tiles.contains_key("fire_0#31"));
    assert_eq!(atlas.levels[1].0, atlas.levels[0].0 / 2);
}
