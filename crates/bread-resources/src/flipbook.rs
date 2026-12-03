//! Block texture animation metadata (`textures/flipbook_textures.json`).
//!
//! Evidence: 83 block flipbook entries in the samples. Fields observed:
//! `flipbook_texture`, `atlas_tile`, optional `frames` (explicit frame order),
//! `ticks_per_frame` (omitted on 11 entries), `blend_frames` (18),
//! `replicate` (2), `atlas_index`/`atlas_tile_variant` (multi-variant tiles).
//!
//! Every declared entry is retained (including variants) so the renderer can
//! resolve `atlas_index`/`atlas_tile_variant`. BREAD's atlas builder currently
//! packs the first texture variant of each terrain entry; the animation catalog
//! therefore animates variant 0 and reports higher variants as skipped rather
//! than silently animating the wrong pixels.
//!
//! `replicate` is validated as a power-of-two pixel-size factor. `blend_frames`
//! and `ticks_per_frame` omissions are treated as hard-switch / 1 tick
//! respectively; both defaults are documented in the field audit.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::ResourceError;

/// One flipbook definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlipbookEntry {
    pub flipbook_texture: String,
    pub atlas_tile: String,
    /// Explicit frame order (indices into the strip). `None` = sequential.
    pub frames: Option<Vec<usize>>,
    /// Ticks each frame is displayed. Official field optional; BREAD defaults
    /// to 1 (INFERRED, the common Bedrock behavior).
    pub ticks_per_frame: u32,
    pub blend_frames: bool,
    pub replicate: Option<u32>,
    pub atlas_index: Option<u32>,
    pub atlas_tile_variant: Option<u32>,
}

/// Flipbook definitions in declaration order, plus a tile → drawable variant
/// index. Every entry is retained; `variant_count` counts the extra variants
/// that share an atlas tile with an earlier entry.
#[derive(Clone, Debug, Default)]
pub struct FlipbookLibrary {
    entries: Vec<FlipbookEntry>,
    preferred: BTreeMap<String, usize>,
    variant_count: usize,
}

impl FlipbookEntry {
    /// Variant selected by the entry. `atlas_tile_variant` (block variation)
    /// and `atlas_index` (flat texture array) are equal in the vanilla samples;
    /// the parser rejects metadata that supplies conflicting values.
    pub fn variant_index(&self) -> u32 {
        self.atlas_tile_variant.or(self.atlas_index).unwrap_or(0)
    }

    /// Pixel-size factor; omitted `replicate` means 1.
    pub fn replicate_factor(&self) -> u32 {
        self.replicate.unwrap_or(1)
    }
}

impl FlipbookLibrary {
    pub fn from_str(src: &str, path: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path)?;
        let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
            path: path.into(),
            field: "flipbook_textures".into(),
            value: "expected an array".into(),
        })?;
        let mut entries: Vec<FlipbookEntry> = Vec::with_capacity(arr.len());
        let mut preferred: BTreeMap<String, usize> = BTreeMap::new();
        let mut seen: BTreeMap<(String, u32), ()> = BTreeMap::new();
        let mut variant_count = 0;
        for item in arr {
            let entry = parse_entry(item, path)?;
            // Duplicate (tile, variant) declarations would animate the same
            // destination twice; first declaration wins.
            if seen
                .insert((entry.atlas_tile.clone(), entry.variant_index()), ())
                .is_some()
            {
                continue;
            }
            let index = entries.len();
            let first_for_tile = !preferred.contains_key(&entry.atlas_tile);
            if first_for_tile {
                preferred.insert(entry.atlas_tile.clone(), index);
            } else {
                variant_count += 1;
                if entry.variant_index() == 0 {
                    preferred.insert(entry.atlas_tile.clone(), index);
                }
            }
            entries.push(entry);
        }
        Ok(Self {
            entries,
            preferred,
            variant_count,
        })
    }

    /// Drawable entry for a tile: variant 0 when declared, otherwise the first
    /// declared variant (which the renderer will report as unpacked).
    pub fn get(&self, atlas_tile: &str) -> Option<&FlipbookEntry> {
        self.preferred
            .get(atlas_tile)
            .map(|index| &self.entries[*index])
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn variant_count(&self) -> usize {
        self.variant_count
    }

    /// All declared entries in file order (including variants).
    pub fn entries(&self) -> impl Iterator<Item = &FlipbookEntry> {
        self.entries.iter()
    }
}

fn parse_entry(v: &Value, path: &str) -> Result<FlipbookEntry, ResourceError> {
    let flipbook_texture = v
        .get("flipbook_texture")
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "flipbook_texture",
        })?
        .to_owned();
    let atlas_tile = v
        .get("atlas_tile")
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "atlas_tile",
        })?
        .to_owned();
    let frames = v
        .get("frames")
        .map(|f| {
            let arr = f.as_array().ok_or_else(|| ResourceError::InvalidValue {
                path: path.into(),
                field: "frames".into(),
                value: f.to_string(),
            })?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let n = item.as_u64().ok_or_else(|| ResourceError::InvalidValue {
                    path: path.into(),
                    field: "frames[]".into(),
                    value: item.to_string(),
                })?;
                out.push(n as usize);
            }
            if out.is_empty() {
                return Err(ResourceError::InvalidValue {
                    path: path.into(),
                    field: "frames".into(),
                    value: "empty".into(),
                });
            }
            Ok(out)
        })
        .transpose()?;
    let ticks = v
        .get("ticks_per_frame")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if ticks == 0 || ticks > 10_000 {
        return Err(ResourceError::InvalidValue {
            path: path.into(),
            field: "ticks_per_frame".into(),
            value: ticks.to_string(),
        });
    }
    let replicate = v.get("replicate").and_then(Value::as_u64).map(|n| n as u32);
    if let Some(replicate) = replicate {
        if replicate == 0 || !replicate.is_power_of_two() || replicate > 16 {
            return Err(ResourceError::InvalidValue {
                path: path.into(),
                field: "replicate".into(),
                value: replicate.to_string(),
            });
        }
    }
    let atlas_index = v
        .get("atlas_index")
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    let atlas_tile_variant = v
        .get("atlas_tile_variant")
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    if let (Some(index), Some(variant)) = (atlas_index, atlas_tile_variant) {
        if index != variant {
            return Err(ResourceError::InvalidValue {
                path: path.into(),
                field: "atlas_index/atlas_tile_variant".into(),
                value: format!("{index} != {variant}"),
            });
        }
    }
    Ok(FlipbookEntry {
        flipbook_texture,
        atlas_tile,
        frames,
        ticks_per_frame: ticks as u32,
        blend_frames: v
            .get("blend_frames")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        replicate,
        atlas_index,
        atlas_tile_variant,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLIPBOOK: &str = r#"[
        {
            "flipbook_texture": "textures/blocks/fire_0",
            "atlas_tile": "fire_0",
            "frames": [3, 2, 1, 0],
            "ticks_per_frame": 2
        },
        {
            "flipbook_texture": "textures/blocks/bubble_column_outer_a",
            "atlas_tile": "bubble_column_outer",
            "atlas_index": 0,
            "atlas_tile_variant": 0,
            "ticks_per_frame": 1,
            "blend_frames": false
        },
        {
            "flipbook_texture": "textures/blocks/bubble_column_outer_b",
            "atlas_tile": "bubble_column_outer",
            "atlas_index": 1,
            "atlas_tile_variant": 1
        }
    ]"#;

    #[test]
    fn parses_frames_ticks_and_variants() {
        let lib = FlipbookLibrary::from_str(FLIPBOOK, "flipbook.json").unwrap();
        let fire = lib.get("fire_0").unwrap();
        assert_eq!(fire.frames, Some(vec![3, 2, 1, 0]));
        assert_eq!(fire.ticks_per_frame, 2);
        assert!(!fire.blend_frames);
        let bubble = lib.get("bubble_column_outer").unwrap();
        assert_eq!(bubble.atlas_index, Some(0));
        assert_eq!(bubble.atlas_tile_variant, Some(0));
        assert_eq!(bubble.variant_index(), 0);
        assert_eq!(bubble.ticks_per_frame, 1);
        assert_eq!(lib.len(), 3, "every declared entry is retained");
        assert_eq!(lib.variant_count(), 1);
    }

    #[test]
    fn retains_all_variants_and_prefers_variant_zero_for_tile_lookup() {
        let src = r#"[
            {
                "flipbook_texture": "textures/blocks/bubble_b",
                "atlas_tile": "bubble",
                "atlas_index": 1
            },
            {
                "flipbook_texture": "textures/blocks/bubble_a",
                "atlas_tile": "bubble",
                "atlas_index": 0
            }
        ]"#;
        let lib = FlipbookLibrary::from_str(src, "f.json").unwrap();
        assert_eq!(lib.len(), 2);
        assert_eq!(lib.variant_count(), 1);
        assert_eq!(
            lib.get("bubble").unwrap().flipbook_texture,
            "textures/blocks/bubble_a",
            "tile lookup resolves the drawable (index 0) entry, not declaration order"
        );
        let variants: Vec<u32> = lib
            .entries()
            .filter(|e| e.atlas_tile == "bubble")
            .map(FlipbookEntry::variant_index)
            .collect();
        assert_eq!(variants, [1, 0]);
    }

    #[test]
    fn variant_index_falls_back_to_atlas_index_or_zero() {
        let src = r#"[
            {"flipbook_texture": "textures/blocks/a", "atlas_tile": "a", "atlas_tile_variant": 2},
            {"flipbook_texture": "textures/blocks/b", "atlas_tile": "b", "atlas_index": 3},
            {"flipbook_texture": "textures/blocks/c", "atlas_tile": "c"}
        ]"#;
        let lib = FlipbookLibrary::from_str(src, "f.json").unwrap();
        assert_eq!(lib.get("a").unwrap().variant_index(), 2);
        assert_eq!(lib.get("b").unwrap().variant_index(), 3);
        assert_eq!(lib.get("c").unwrap().variant_index(), 0);
    }

    #[test]
    fn parses_blend_and_replicate_fields() {
        let src = r#"[{
            "flipbook_texture": "textures/blocks/water",
            "atlas_tile": "water",
            "ticks_per_frame": 2,
            "blend_frames": true,
            "replicate": 2
        }]"#;
        let lib = FlipbookLibrary::from_str(src, "f.json").unwrap();
        let e = lib.get("water").unwrap();
        assert!(e.blend_frames);
        assert_eq!(e.replicate, Some(2));
        assert_eq!(e.replicate_factor(), 2);
        assert_eq!(lib.get("water").unwrap().replicate_factor(), 2);
        let default = FlipbookLibrary::from_str(
            r#"[{"flipbook_texture":"textures/blocks/x","atlas_tile":"x"}]"#,
            "f.json",
        )
        .unwrap();
        assert_eq!(default.get("x").unwrap().replicate, None);
        assert_eq!(default.get("x").unwrap().replicate_factor(), 1);
    }

    #[test]
    fn rejects_invalid_ticks_frames_replicate_and_ambiguous_variants() {
        let zero = FLIPBOOK.replace("\"ticks_per_frame\": 2", "\"ticks_per_frame\": 0");
        assert!(FlipbookLibrary::from_str(&zero, "f.json").is_err());
        let bad = FLIPBOOK.replace("[3, 2, 1, 0]", "[\"a\"]");
        assert!(FlipbookLibrary::from_str(&bad, "f.json").is_err());
        for replicate in [0, 3, 5, 32] {
            let src = format!(
                r#"[{{"flipbook_texture":"textures/blocks/x","atlas_tile":"x","replicate":{replicate}}}]"#
            );
            assert!(
                FlipbookLibrary::from_str(&src, "f.json").is_err(),
                "replicate {replicate} must be rejected"
            );
        }
        let ambiguous = r#"[{
            "flipbook_texture":"textures/blocks/x",
            "atlas_tile":"x",
            "atlas_index":0,
            "atlas_tile_variant":1
        }]"#;
        assert!(FlipbookLibrary::from_str(ambiguous, "f.json").is_err());
    }
}
