//! Builds MER/normal data atlases that share the albedo atlas's UV rects.
//!
//! Shader sampling needs MER and normal texels for the *same* tile UVs the
//! albedo already uses. Rather than re-packing (and risking a different
//! layout), a data atlas copies the base atlas's `tiles` map verbatim and
//! blits each layer image into the base rect. Tiles without data get a
//! neutral fallback (metalness 0 / emissive 0 / roughness 255 /
//! subsurface 0 for MER; flat +Z for normals).
//!
//! Data atlases are single-level: PBR layers are data, and generating mips
//! would average channel values across tile borders. Nearest sampling keeps
//! them deterministic.

use std::collections::BTreeMap;

use crate::atlas::AtlasImage;
use crate::error::ResourceError;
use crate::texture_set::CpuImage;

/// Build a data atlas with the same dimensions/tiles as `base`.
///
/// `sources` maps atlas tile keys to decoded layer images. Every provided
/// image must match its tile's pixel size; mismatches are errors (never
/// silently scaled). Tiles without a source keep `fallback`.
pub fn build_data_atlas(
    base: &AtlasImage,
    sources: &BTreeMap<String, CpuImage>,
    fallback: [u8; 4],
) -> Result<AtlasImage, ResourceError> {
    let Some((width, height, _)) = base.levels.first() else {
        return Err(ResourceError::InvalidValue {
            path: "<data-atlas>".into(),
            field: "base atlas levels".into(),
            value: "empty".into(),
        });
    };
    let (width, height) = (*width, *height);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        pixels.extend_from_slice(&fallback);
    }

    let mut warnings = Vec::new();
    for (key, image) in sources {
        let Some(rect) = base.tiles.get(key) else {
            warnings.push(format!(
                "data-atlas source `{key}` has no matching atlas tile (skipped)"
            ));
            continue;
        };
        if !image.is_well_formed() || image.width != rect.width || image.height != rect.height {
            return Err(ResourceError::InvalidValue {
                path: "<data-atlas>".into(),
                field: format!("{key} (source size)"),
                value: format!(
                    "{}x{} vs tile {}x{}",
                    image.width, image.height, rect.width, rect.height
                ),
            });
        }
        for row in 0..rect.height {
            let dst = (((rect.y + row) * width + rect.x) * 4) as usize;
            let src = (row * rect.width * 4) as usize;
            let len = (rect.width * 4) as usize;
            pixels[dst..dst + len].copy_from_slice(&image.pixels[src..src + len]);
        }
    }

    Ok(AtlasImage {
        levels: vec![(width, height, pixels)],
        tiles: base.tiles.clone(),
        warnings,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::TileRect;

    fn base_atlas() -> AtlasImage {
        let width = 8u32;
        let height = 4u32;
        let mut tiles = BTreeMap::new();
        tiles.insert(
            "a".to_owned(),
            TileRect {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
            },
        );
        tiles.insert(
            "b".to_owned(),
            TileRect {
                x: 4,
                y: 0,
                width: 4,
                height: 4,
            },
        );
        AtlasImage {
            levels: vec![(width, height, vec![0; (width * height * 4) as usize])],
            tiles,
            warnings: vec![],
            width,
            height,
        }
    }

    #[test]
    fn data_atlas_preserves_base_uv_rects_and_blits_sources() {
        let base = base_atlas();
        let mut sources = BTreeMap::new();
        sources.insert(
            "a".to_owned(),
            CpuImage {
                width: 4,
                height: 4,
                pixels: [255u8, 0, 0, 255].repeat(16),
            },
        );
        let atlas = build_data_atlas(&base, &sources, [0, 0, 255, 0]).unwrap();
        assert_eq!(atlas.tiles, base.tiles, "UV rects must be identical");
        assert_eq!((atlas.width, atlas.height), (8, 4));
        assert_eq!(atlas.levels.len(), 1, "data atlases are single-level");
        let px = &atlas.levels[0].2;
        let texel = |x: u32, y: u32| {
            let i = ((y * 8 + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!(texel(0, 0), [255, 0, 0, 255], "source blitted into rect a");
        assert_eq!(texel(3, 3), [255, 0, 0, 255]);
        assert_eq!(texel(4, 0), [0, 0, 255, 0], "tile b uses the fallback");
        assert_eq!(texel(7, 3), [0, 0, 255, 0]);
    }

    #[test]
    fn mismatched_source_size_is_an_error() {
        let base = base_atlas();
        let mut sources = BTreeMap::new();
        sources.insert(
            "a".to_owned(),
            CpuImage {
                width: 2,
                height: 2,
                pixels: vec![0; 16],
            },
        );
        let err = build_data_atlas(&base, &sources, [0, 0, 0, 255]).unwrap_err();
        assert!(err.to_string().contains("source size"));
    }

    #[test]
    fn unknown_source_is_reported_not_silent() {
        let base = base_atlas();
        let mut sources = BTreeMap::new();
        sources.insert(
            "missing".to_owned(),
            CpuImage {
                width: 4,
                height: 4,
                pixels: vec![0; 64],
            },
        );
        let atlas = build_data_atlas(&base, &sources, [0, 0, 0, 255]).unwrap();
        assert_eq!(atlas.warnings.len(), 1);
        assert!(atlas.warnings[0].contains("no matching atlas tile"));
    }
}
