//! Resource pack discovery and `blocks.json` texture mapping.
//!
//! A pack is a directory containing `manifest.json`. Only JSON behavior is
//! implemented here; everything GPU-shaped is described, not built.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::ResourceError;
use crate::texture_atlas::TextureAtlas;

/// How a block maps onto texture keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureMapping {
    /// One texture key for every face (e.g. `"textures": "flattened_stone"`).
    Single(String),
    /// Per-face mapping (`"textures": {"down": …, "side": …, "up": …}` or all six).
    Faces(BTreeMap<String, String>),
}

/// Per-block entry from `blocks.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockTextureEntry {
    /// Footstep/place sound id (`"sound": "stone"`), when present.
    pub sound: Option<String>,
    /// Texture mapping, or `None` for the 22 textureless entries observed in
    /// samples v1.26.60.5 (air, light_block, …).
    pub textures: Option<TextureMapping>,
}

/// Parsed `blocks.json` — block name → texture/sound mapping.
#[derive(Clone, Debug)]
pub struct BlockTextureMap {
    /// Verbatim `format_version` string when present (it is a *string* here,
    /// unlike the numeric form elsewhere — observed, not normalized).
    pub format_version: Option<String>,
    /// Entries keyed by block name. Other keys (e.g. `format_version`) are excluded.
    pub entries: BTreeMap<String, BlockTextureEntry>,
}

impl BlockTextureMap {
    pub fn from_str(src: &str, path_hint: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path_hint)?;
        let obj = v.as_object().ok_or_else(|| {
            ResourceError::at(
                std::path::Path::new(path_hint),
                "top-level value is not an object",
            )
        })?;

        let format_version = obj.get("format_version").map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });

        let mut entries = BTreeMap::new();
        for (name, val) in obj {
            if name == "format_version" {
                continue;
            }
            let block = val.as_object().ok_or_else(|| ResourceError::InvalidValue {
                path: path_hint.into(),
                field: name.clone(),
                value: val.to_string(),
            })?;
            let sound = block
                .get("sound")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let textures = block
                .get("textures")
                .map(|t| parse_texture_mapping(t, path_hint, name))
                .transpose()?;
            entries.insert(name.clone(), BlockTextureEntry { sound, textures });
        }

        Ok(Self {
            format_version,
            entries,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub(crate) fn parse_texture_mapping(
    v: &Value,
    path_hint: &str,
    block: &str,
) -> Result<TextureMapping, ResourceError> {
    match v {
        Value::String(s) => Ok(TextureMapping::Single(s.clone())),
        Value::Object(map) => {
            let mut faces = BTreeMap::new();
            for (face, tex) in map {
                let tex = tex.as_str().ok_or_else(|| ResourceError::InvalidValue {
                    path: path_hint.into(),
                    field: format!("{block}.textures.{face}"),
                    value: tex.to_string(),
                })?;
                faces.insert(face.clone(), tex.to_owned());
            }
            Ok(TextureMapping::Faces(faces))
        }
        other => Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{block}.textures"),
            value: other.to_string(),
        }),
    }
}

/// A pack manifest (header + first module only — everything BREAD needs now).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackManifest {
    pub format_version: Option<u32>,
    pub name: String,
    pub uuid: String,
    pub version: [u32; 3],
    pub min_engine_version: Option<[u32; 3]>,
}

/// Opened resource pack rooted at a directory.
#[derive(Clone, Debug)]
pub struct ResourcePack {
    root: PathBuf,
    manifest: PackManifest,
}

impl ResourcePack {
    /// Open and validate the manifest of the pack at `root`.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ResourceError> {
        let root = root.as_ref().to_path_buf();
        let manifest_path = root.join("manifest.json");
        let src = std::fs::read_to_string(&manifest_path).map_err(|e| ResourceError::Io {
            path: manifest_path.clone(),
            source: e,
        })?;
        let v = crate::jsonc::parse_jsonc(&src, &manifest_path.to_string_lossy())?;
        let obj = v.as_object().ok_or(ResourceError::MissingField {
            path: manifest_path.clone(),
            field: "root object",
        })?;

        let format_version = obj
            .get("format_version")
            .and_then(Value::as_u64)
            .map(|n| n as u32);
        let header =
            obj.get("header")
                .and_then(Value::as_object)
                .ok_or(ResourceError::MissingField {
                    path: manifest_path.clone(),
                    field: "header",
                })?;
        let name = header
            .get("name")
            .and_then(Value::as_str)
            .ok_or(ResourceError::MissingField {
                path: manifest_path.clone(),
                field: "header.name",
            })?
            .to_owned();
        let uuid = header
            .get("uuid")
            .and_then(Value::as_str)
            .ok_or(ResourceError::MissingField {
                path: manifest_path.clone(),
                field: "header.uuid",
            })?
            .to_owned();
        let version = read_u32_array3(header.get("version"), &manifest_path, "header.version")?;
        let min_engine_version = match header.get("min_engine_version") {
            Some(v) => Some(read_u32_array3(
                Some(v),
                &manifest_path,
                "header.min_engine_version",
            )?),
            None => None,
        };

        Ok(Self {
            root,
            manifest: PackManifest {
                format_version,
                name,
                uuid,
                version,
                min_engine_version,
            },
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &PackManifest {
        &self.manifest
    }

    /// Parse `<root>/textures/terrain_texture.json` into an atlas description.
    pub fn terrain_atlas(&self) -> Result<TextureAtlas, ResourceError> {
        let path = self.root.join("textures").join("terrain_texture.json");
        let src = self.read(&path)?;
        TextureAtlas::from_str(&src, &path.to_string_lossy())
    }

    /// Parse `<root>/blocks.json` into a name → texture/sound map.
    pub fn block_textures(&self) -> Result<BlockTextureMap, ResourceError> {
        let path = self.root.join("blocks.json");
        let src = self.read(&path)?;
        BlockTextureMap::from_str(&src, &path.to_string_lossy())
    }

    fn read(&self, path: &Path) -> Result<String, ResourceError> {
        std::fs::read_to_string(path).map_err(|e| ResourceError::Io {
            path: path.to_path_buf(),
            source: e,
        })
    }
}

fn read_u32_array3(
    v: Option<&Value>,
    path: &Path,
    field: &'static str,
) -> Result<[u32; 3], ResourceError> {
    let arr = v
        .and_then(Value::as_array)
        .ok_or(ResourceError::MissingField {
            path: path.to_path_buf(),
            field,
        })?;
    if arr.len() != 3 {
        return Err(ResourceError::InvalidValue {
            path: path.to_path_buf(),
            field: field.to_owned(),
            value: serde_json::to_string(&arr).unwrap_or_else(|_| "<unserializable>".to_owned()),
        });
    }
    let mut out = [0u32; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(
            ResourceError::InvalidValue {
                path: path.to_path_buf(),
                field: format!("{field}[{i}]"),
                value: item.to_string(),
            },
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn mini_pack() -> tempfile_dir::MiniDir {
        tempfile_dir::MiniDir::new()
    }

    // Small local helper: a unique temp directory cleaned up on drop.
    mod tempfile_dir {
        use super::*;

        pub struct MiniDir(pub PathBuf);

        impl MiniDir {
            pub fn new() -> Self {
                let mut dir = std::env::temp_dir();
                let unique = format!(
                    "bread-test-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                );
                dir.push(unique);
                fs::create_dir_all(&dir).unwrap();
                Self(dir)
            }
        }

        impl Drop for MiniDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        impl std::ops::Deref for MiniDir {
            type Target = PathBuf;
            fn deref(&self) -> &PathBuf {
                &self.0
            }
        }
    }

    const MINI_MANIFEST: &str = r#"{
      "format_version": 2,
      "header": {
        "name": "Mini Test Pack",
        "uuid": "00000000-0000-0000-0000-000000000001",
        "version": [0, 0, 1],
        "min_engine_version": [1, 26, 60]
      },
      "modules": []
    }"#;

    const MINI_BLOCKS: &str = r#"// leading comment
{
  "format_version": "1.21.40",
  "stone": { "sound": "stone", "textures": "flattened_stone" },
  "acacia_door": { "sound": "wood", "textures": { "down": "door_lower", "side": "door_upper", "up": "door_lower" } },
  "air": { "sound": "stone" }
}"#;

    const MINI_TERRAIN: &str = r#"{
      "resource_pack_name": "vanilla",
      "texture_name": "atlas.terrain",
      "padding": 8,
      "num_mip_levels": 4,
      "texture_data": {
        "flattened_stone": { "textures": "textures/blocks/stone" }
      }
    }"#;

    #[test]
    fn pack_open_validates_manifest() {
        let dir = mini_pack();
        fs::write(dir.join("manifest.json"), MINI_MANIFEST).unwrap();
        let pack = ResourcePack::open(&*dir).unwrap();
        assert_eq!(pack.manifest().name, "Mini Test Pack");
        assert_eq!(pack.manifest().version, [0, 0, 1]);
        assert_eq!(pack.manifest().min_engine_version, Some([1, 26, 60]));
    }

    #[test]
    fn open_fails_without_manifest() {
        let dir = mini_pack();
        let err = ResourcePack::open(&*dir).unwrap_err();
        assert!(matches!(err, ResourceError::Io { .. }));
    }

    #[test]
    fn blocks_json_parses_mapping_variants() {
        let dir = mini_pack();
        fs::write(dir.join("manifest.json"), MINI_MANIFEST).unwrap();
        fs::write(dir.join("blocks.json"), MINI_BLOCKS).unwrap();
        fs::create_dir_all(dir.join("textures")).unwrap();
        fs::write(
            dir.join("textures").join("terrain_texture.json"),
            MINI_TERRAIN,
        )
        .unwrap();

        let pack = ResourcePack::open(&*dir).unwrap();
        let blocks = pack.block_textures().unwrap();
        assert_eq!(blocks.format_version.as_deref(), Some("1.21.40"));
        assert_eq!(blocks.len(), 3);
        assert_eq!(
            blocks.entries["stone"].textures,
            Some(TextureMapping::Single("flattened_stone".to_owned()))
        );
        match &blocks.entries["acacia_door"].textures {
            Some(TextureMapping::Faces(faces)) => assert_eq!(faces["side"], "door_upper"),
            other => panic!("expected face map, got {other:?}"),
        }
        assert_eq!(blocks.entries["air"].textures, None);
        assert_eq!(blocks.entries["air"].sound.as_deref(), Some("stone"));

        let atlas = pack.terrain_atlas().unwrap();
        assert_eq!(atlas.name, "atlas.terrain");
        assert_eq!(atlas.len(), 1);
    }

    // Loads the real Bedrock Samples iff BREAD_SAMPLES_DIR is set; otherwise
    // skips (CI has no samples; dev machines do). Printed so skips are visible.
    #[test]
    fn samples_pack_loads_when_present() {
        let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
            eprintln!("BREAD_SAMPLES_DIR not set; skipping samples test");
            return;
        };
        let pack = ResourcePack::open(&dir).expect("open samples pack");
        let atlas = pack.terrain_atlas().expect("terrain atlas");
        assert_eq!(atlas.padding, 8);
        assert!(
            atlas.len() >= 1000,
            "expected ≥1000 terrain entries, got {}",
            atlas.len()
        );
        let blocks = pack.block_textures().expect("blocks.json");
        assert!(
            blocks.len() >= 1300,
            "expected ≥1300 block entries, got {}",
            blocks.len()
        );
    }
}
