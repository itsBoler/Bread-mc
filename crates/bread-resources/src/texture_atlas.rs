//! Texture atlas descriptions parsed from `textures/*_texture.json`.
//!
//! Bedrock shape (verified against 1.26.60.5 samples):
//! `{ "resource_pack_name": "vanilla", "texture_name": "atlas.terrain",
//!    "padding": 8, "num_mip_levels": 4,
//!    "texture_data": { "<key>": { "textures": "path" | ["path" | {"path", "overlay_color"?}] } } }`
//!
//! Multi-frame entries repeat paths to encode weighted variation (grass-style)
//! — repetition is *semantic* and preserved here; mipmap/atlas packing policy
//! belongs to the atlas builder (Phase 3).

use serde_json::Value;

use crate::error::ResourceError;

/// One frame/variant of an atlas tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtlasFrame {
    /// Pack-relative texture path without extension (e.g. `textures/blocks/grass_top`).
    pub path: String,
    /// Optional tint overlay color from the vanilla samples (e.g. `#df6827`).
    pub overlay_color: Option<String>,
}

/// One logical tile in the atlas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtlasEntry {
    pub key: String,
    pub frames: Vec<AtlasFrame>,
}

/// Parsed `*_texture.json` — a description, not a GPU atlas.
#[derive(Clone, Debug)]
pub struct TextureAtlas {
    pub name: String,
    pub padding: u32,
    pub num_mip_levels: u32,
    /// Entries in file declaration order (parse uses `preserve_order`).
    pub entries: Vec<AtlasEntry>,
}

impl TextureAtlas {
    pub fn from_str(src: &str, path_hint: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path_hint)?;
        let obj = v.as_object().ok_or_else(|| {
            ResourceError::at(
                std::path::Path::new(path_hint),
                "top-level value is not an object",
            )
        })?;

        let name = obj
            .get("texture_name")
            .and_then(Value::as_str)
            .ok_or(ResourceError::MissingField {
                path: path_hint.into(),
                field: "texture_name",
            })?
            .to_owned();

        let padding = obj
            .get("padding")
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or(0);
        let num_mip_levels = obj
            .get("num_mip_levels")
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or(1);

        let data = obj.get("texture_data").and_then(Value::as_object).ok_or(
            ResourceError::MissingField {
                path: path_hint.into(),
                field: "texture_data",
            },
        )?;

        let mut entries = Vec::with_capacity(data.len());
        for (key, val) in data {
            let spec = val.get("textures").ok_or(ResourceError::MissingField {
                path: path_hint.into(),
                field: "textures",
            })?;
            let frames = parse_texture_spec(spec, path_hint, key)?;
            if frames.is_empty() {
                return Err(ResourceError::InvalidValue {
                    path: path_hint.into(),
                    field: format!("texture_data.{key}.textures"),
                    value: "[]".to_owned(),
                });
            }
            entries.push(AtlasEntry {
                key: key.clone(),
                frames,
            });
        }

        Ok(Self {
            name,
            padding,
            num_mip_levels,
            entries,
        })
    }

    /// Number of tiles declared (including multi-frame variants counted once).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up one tile by key.
    pub fn get(&self, key: &str) -> Option<&AtlasEntry> {
        self.entries.iter().find(|e| e.key == key)
    }
}

fn parse_texture_spec(
    v: &Value,
    path_hint: &str,
    key: &str,
) -> Result<Vec<AtlasFrame>, ResourceError> {
    match v {
        Value::String(s) => Ok(vec![AtlasFrame {
            path: s.clone(),
            overlay_color: None,
        }]),
        // Vanilla also uses a bare single-object spec (observed: grass_carried).
        Value::Object(_) => Ok(vec![parse_one_frame(v, path_hint, key)?]),
        Value::Array(items) => items
            .iter()
            .map(|item| parse_one_frame(item, path_hint, key))
            .collect(),
        other => Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("texture_data.{key}.textures"),
            value: other.to_string(),
        }),
    }
}

fn parse_one_frame(v: &Value, path_hint: &str, key: &str) -> Result<AtlasFrame, ResourceError> {
    match v {
        Value::String(s) => Ok(AtlasFrame {
            path: s.clone(),
            overlay_color: None,
        }),
        Value::Object(o) => {
            let path = o
                .get("path")
                .and_then(Value::as_str)
                .ok_or(ResourceError::MissingField {
                    path: path_hint.into(),
                    field: "textures[].path",
                })?
                .to_owned();
            let overlay_color = o
                .get("overlay_color")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Ok(AtlasFrame {
                path,
                overlay_color,
            })
        }
        other => Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("texture_data.{key}.textures[]"),
            value: other.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI_ATLAS: &str = r##"// Do not copy this file directly.
{
  "resource_pack_name": "vanilla",
  "texture_name": "atlas.terrain",
  "padding": 8,
  "num_mip_levels": 4,
  "texture_data": {
    "missing": { "textures": "textures/misc/missing_texture" },
    "grass_side": {
      "textures": [
        { "path": "textures/blocks/grass_top", "overlay_color": "#df6827" },
        "textures/blocks/grass_top"
      ]
    }
  }
}
"##;

    #[test]
    fn parses_vanilla_shaped_atlas() {
        let atlas = TextureAtlas::from_str(MINI_ATLAS, "terrain_texture.json").unwrap();
        assert_eq!(atlas.name, "atlas.terrain");
        assert_eq!(atlas.padding, 8);
        assert_eq!(atlas.num_mip_levels, 4);
        assert_eq!(atlas.len(), 2);

        let grass = atlas.get("grass_side").unwrap();
        assert_eq!(grass.frames.len(), 2);
        assert_eq!(grass.frames[0].overlay_color.as_deref(), Some("#df6827"));
        assert_eq!(grass.frames[1].path, "textures/blocks/grass_top");
        assert_eq!(grass.frames[1].overlay_color, None);
    }

    #[test]
    fn declaration_order_is_preserved() {
        let atlas = TextureAtlas::from_str(MINI_ATLAS, "t.json").unwrap();
        let keys: Vec<_> = atlas.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["missing", "grass_side"]);
    }

    #[test]
    fn missing_texture_data_is_an_error() {
        let err =
            TextureAtlas::from_str(r#"{"texture_name": "atlas.items"}"#, "t.json").unwrap_err();
        assert!(matches!(
            err,
            ResourceError::MissingField {
                field: "texture_data",
                ..
            }
        ));
    }

    #[test]
    fn empty_frames_are_rejected() {
        let src = r#"{"texture_name": "a", "texture_data": {"k": {"textures": []}}}"#;
        let err = TextureAtlas::from_str(src, "t.json").unwrap_err();
        assert!(matches!(err, ResourceError::InvalidValue { .. }));
    }
}
