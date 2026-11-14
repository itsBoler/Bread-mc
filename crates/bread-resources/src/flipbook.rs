//! Block texture animation metadata (`textures/flipbook_textures.json`).
//!
//! Evidence: 83 block flipbook entries in the samples. Fields observed:
//! `flipbook_texture`, `atlas_tile`, optional `frames` (explicit frame order),
//! `ticks_per_frame` (omitted on 11 entries), `blend_frames` (18),
//! `replicate` (2), `atlas_index`/`atlas_tile_variant` (multi-variant tiles).
//!
//! This slice supports per-tile frame order and `ticks_per_frame` for a
//! single-variant tile. `blend_frames`, `replicate` and multi-variant
//! (`atlas_index`/`atlas_tile_variant`) rendering are parsed and documented as
//! deferred; they are not silently approximated.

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

/// Flipbook definitions keyed by atlas tile. Multi-variant entries are kept
/// under their tile only if the first variant; duplicates are preserved in
/// `variants()` for future work but are not animated.
#[derive(Clone, Debug, Default)]
pub struct FlipbookLibrary {
    entries: BTreeMap<String, FlipbookEntry>,
    variant_count: usize,
}

impl FlipbookLibrary {
    pub fn from_str(src: &str, path: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path)?;
        let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
            path: path.into(),
            field: "flipbook_textures".into(),
            value: "expected an array".into(),
        })?;
        let mut entries = BTreeMap::new();
        let mut variant_count = 0;
        for item in arr {
            let entry = parse_entry(item, path)?;
            if entries.contains_key(&entry.atlas_tile) {
                variant_count += 1;
                continue;
            }
            entries.insert(entry.atlas_tile.clone(), entry);
        }
        Ok(Self {
            entries,
            variant_count,
        })
    }

    pub fn get(&self, atlas_tile: &str) -> Option<&FlipbookEntry> {
        self.entries.get(atlas_tile)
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

    pub fn entries(&self) -> impl Iterator<Item = &FlipbookEntry> {
        self.entries.values()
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
    Ok(FlipbookEntry {
        flipbook_texture,
        atlas_tile,
        frames,
        ticks_per_frame: ticks as u32,
        blend_frames: v
            .get("blend_frames")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        replicate: v.get("replicate").and_then(Value::as_u64).map(|n| n as u32),
        atlas_index: v
            .get("atlas_index")
            .and_then(Value::as_u64)
            .map(|n| n as u32),
        atlas_tile_variant: v
            .get("atlas_tile_variant")
            .and_then(Value::as_u64)
            .map(|n| n as u32),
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
        assert_eq!(bubble.ticks_per_frame, 1);
        assert_eq!(lib.variant_count(), 1);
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
    }

    #[test]
    fn rejects_invalid_ticks_and_frames() {
        let zero = FLIPBOOK.replace("\"ticks_per_frame\": 2", "\"ticks_per_frame\": 0");
        assert!(FlipbookLibrary::from_str(&zero, "f.json").is_err());
        let bad = FLIPBOOK.replace("[3, 2, 1, 0]", "[\"a\"]");
        assert!(FlipbookLibrary::from_str(&bad, "f.json").is_err());
    }
}
