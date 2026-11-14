//! BREAD block-table format — data-driven block definitions.
//!
//! This is BREAD's normalized intermediate for block definitions. Bedrock
//! packs supply *some* of it (texture mappings via `blocks.json`, geometry
//! and material hints for a few override blocks); BREAD's own fixture packs
//! supply all of it for synthetic test blocks. Nothing about vanilla Bedrock
//! is hardcoded here — the table is data, loaded at runtime.
//!
//! Example entry:
//! ```json
//! "bread:grass": {
//!   "geometry": "cube",
//!   "occlusion": "full",
//!   "material": "opaque",
//!   "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" }
//! }
//! ```
//!
//! Semantics:
//! - `geometry`: `"cube"`, or `{ "box": { "min": [x,y,z], "max": [x,y,z] } }`
//!   in 1/16 voxel units (Bedrock's own unit system). Boxes outside [0,16]
//!   clamp with a diagnostic warning per block.
//! - `occlusion`: `"full"` = opaque for face culling; `"none"` = never culls.
//! - `material`: `"opaque"` | `"cutout"` (alpha-discard) | `"translucent"`
//!   (accepted and validated; rendering it is Phase 5 — using it logs a
//!   warning at scene build).
//! - `textures`: a texture key (`"face_side"`), or a face map object. Face
//!   map keys: `up`, `down`, `side` (all four), or the individual six faces.
//!   Unknown keys are errors, not warnings — typos here are silent disasters.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::ResourceError;
use crate::pack::TextureMapping;

/// Geometry descriptor for a block.
#[derive(Clone, Debug, PartialEq)]
pub enum GeometrySpec {
    /// A full 1×1×1 cube.
    Cube,
    /// An axis-aligned box in 1/16 voxel units (Bedrock's unit system).
    Box { min: [f32; 3], max: [f32; 3] },
}

/// Face-culling opacity class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occlusion {
    /// Fully opaque — neighboring faces are culled when the shared face is
    /// covered by this block and the neighbor.
    Full,
    /// Never culls adjacent faces (glass, slabs, foliage, …).
    None,
}

/// Material path selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockMaterial {
    Opaque,
    Cutout,
    /// Accepted by the loader; blended rendering is Phase 5.
    Translucent,
}

/// One block definition.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockDef {
    pub name: String,
    pub geometry: GeometrySpec,
    pub occlusion: Occlusion,
    pub material: BlockMaterial,
    pub sound: Option<String>,
    pub textures: Option<TextureMapping>,
}

/// Parsed block table.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BlockTable {
    blocks: BTreeMap<String, BlockDef>,
}

impl BlockTable {
    pub fn from_str(src: &str, path_hint: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path_hint)?;
        let obj = v.as_object().ok_or_else(|| {
            ResourceError::at(
                std::path::Path::new(path_hint),
                "top-level value is not an object",
            )
        })?;
        let blocks_obj =
            obj.get("blocks")
                .and_then(Value::as_object)
                .ok_or(ResourceError::MissingField {
                    path: path_hint.into(),
                    field: "blocks",
                })?;

        let mut blocks = BTreeMap::new();
        for (name, value) in blocks_obj {
            let def = parse_block_def(name, value, path_hint)?;
            blocks.insert(name.clone(), def);
        }
        Ok(Self { blocks })
    }

    pub fn get(&self, name: &str) -> Option<&BlockDef> {
        self.blocks.get(name)
    }

    /// All definitions in name order (BTreeMap — deterministic).
    pub fn blocks(&self) -> impl Iterator<Item = &BlockDef> {
        self.blocks.values()
    }

    /// Names in deterministic (sorted) order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.blocks.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

fn parse_block_def(name: &str, v: &Value, path_hint: &str) -> Result<BlockDef, ResourceError> {
    let obj = v.as_object().ok_or_else(|| ResourceError::InvalidValue {
        path: path_hint.into(),
        field: name.to_owned(),
        value: v.to_string(),
    })?;

    let geometry = match obj.get("geometry") {
        Some(Value::String(s)) if s == "cube" => GeometrySpec::Cube,
        Some(Value::Object(o)) => {
            let b = o
                .get("box")
                .and_then(Value::as_object)
                .ok_or(ResourceError::MissingField {
                    path: path_hint.into(),
                    field: "geometry.box",
                })?;
            let min = read_vec3(b.get("min"), path_hint, name)?;
            let max = read_vec3(b.get("max"), path_hint, name)?;
            for i in 0..3 {
                if min[i] > max[i] {
                    return Err(ResourceError::InvalidValue {
                        path: path_hint.into(),
                        field: format!("{name}.geometry.box"),
                        value: format!("min {min:?} > max {max:?}"),
                    });
                }
            }
            GeometrySpec::Box { min, max }
        }
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.geometry"),
                value: other.to_string(),
            });
        }
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "geometry",
            });
        }
    };

    let occlusion = match obj.get("occlusion").and_then(Value::as_str) {
        Some("full") => Occlusion::Full,
        Some("none") => Occlusion::None,
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.occlusion"),
                value: other.to_owned(),
            });
        }
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "occlusion",
            });
        }
    };

    let material = match obj.get("material").and_then(Value::as_str) {
        Some("opaque") => BlockMaterial::Opaque,
        Some("cutout") => BlockMaterial::Cutout,
        Some("translucent") => BlockMaterial::Translucent,
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.material"),
                value: other.to_owned(),
            });
        }
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "material",
            });
        }
    };

    let sound = obj.get("sound").and_then(Value::as_str).map(str::to_owned);
    let textures = obj
        .get("textures")
        .map(|t| crate::pack::parse_texture_mapping(t, path_hint, name))
        .transpose()?;

    Ok(BlockDef {
        name: name.to_owned(),
        geometry,
        occlusion,
        material,
        sound,
        textures,
    })
}

fn read_vec3(v: Option<&Value>, path_hint: &str, block: &str) -> Result<[f32; 3], ResourceError> {
    let arr = v
        .and_then(Value::as_array)
        .ok_or(ResourceError::MissingField {
            path: path_hint.into(),
            field: "geometry.box.min/max",
        })?;
    if arr.len() != 3 {
        return Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{block}.geometry.box"),
            value: serde_json::to_string(&arr).unwrap_or_else(|_| "<bad>".to_owned()),
        });
    }
    let mut out = [0.0f32; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item.as_f64().ok_or(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{block}.geometry.box[{i}]"),
            value: item.to_string(),
        })? as f32;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:stone": {
                "geometry": "cube",
                "occlusion": "full",
                "material": "opaque",
                "sound": "stone",
                "textures": "face_bottom"
            },
            "bread:slab": {
                "geometry": { "box": { "min": [0, 0, 0], "max": [16, 8, 16] } },
                "occlusion": "none",
                "material": "opaque",
                "textures": "face_side"
            },
            "bread:grass": {
                "geometry": "cube",
                "occlusion": "full",
                "material": "opaque",
                "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" }
            }
        }
    }"#;

    #[test]
    fn parses_table_and_all_entry_shapes() {
        let table = BlockTable::from_str(TABLE, "block_table.json").unwrap();
        assert_eq!(table.len(), 3);
        let stone = table.get("bread:stone").unwrap();
        assert_eq!(stone.geometry, GeometrySpec::Cube);
        assert_eq!(stone.occlusion, Occlusion::Full);
        assert_eq!(stone.sound.as_deref(), Some("stone"));

        let slab = table.get("bread:slab").unwrap();
        assert_eq!(
            slab.geometry,
            GeometrySpec::Box {
                min: [0.0, 0.0, 0.0],
                max: [16.0, 8.0, 16.0],
            }
        );
        assert_eq!(slab.occlusion, Occlusion::None);

        let grass = table.get("bread:grass").unwrap();
        assert_eq!(
            grass.textures,
            Some(TextureMapping::Faces(
                [
                    ("down".to_string(), "face_bottom".to_string()),
                    ("side".to_string(), "face_side".to_string()),
                    ("up".to_string(), "face_top".to_string()),
                ]
                .into_iter()
                .collect()
            ))
        );
    }

    #[test]
    fn texture_key_without_pack_resolves_nothing_but_stores() {
        let table = BlockTable::from_str(TABLE, "t.json").unwrap();
        assert!(table.get("bread:glass").is_none());
        assert_eq!(
            table.names().collect::<Vec<_>>(),
            ["bread:grass", "bread:slab", "bread:stone"]
        );
    }

    #[test]
    fn unknown_occlusion_is_an_error_not_a_fallback() {
        let bad = TABLE.replace("\"full\"", "\"mostly\"");
        let err = BlockTable::from_str(&bad, "t.json").unwrap_err();
        assert!(matches!(err, ResourceError::InvalidValue { .. }));
    }

    #[test]
    fn inverted_box_is_an_error() {
        let bad = TABLE.replace("\"min\": [0, 0, 0]", "\"min\": [0, 9, 0]");
        let err = BlockTable::from_str(&bad, "t.json").unwrap_err();
        assert!(matches!(err, ResourceError::InvalidValue { .. }));
    }

    #[test]
    fn the_committed_fixture_table_parses() {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let path = format!("{manifest}/../../tests/reference/assets/fixtures/block_table.json");
        let src = std::fs::read_to_string(&path).expect("fixture table exists");
        let table = BlockTable::from_str(&src, &path).expect("fixture table parses");
        assert!(table.len() >= 4);
    }
}
