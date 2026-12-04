//! Generic block model loading from Bedrock `.geo.json` geometry files.
//!
//! Bedrock resource packs define geometry in `models/blocks/*.geo.json` files
//! using the Bedrock geometry format (format_version 1.0–1.21.0). This module
//! parses those files into a `BlockModel` representation that can be used to
//! derive rendering geometry for blocks.
//!
//! The samples ship only 4 `.geo.json` files (mushroom bed variants), so most
//! blocks use the `GeometrySpec` archetypes from `block_table` instead. This
//! module enables resource-driven geometry when `.geo.json` files are
//! available, without depending on Java Edition conventions.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::ResourceError;

/// One parsed `.geo.json` geometry file.
#[derive(Clone, Debug, Default)]
pub struct BlockModel {
    /// Geometry format version string (e.g. "1.21.0").
    pub format_version: Option<String>,
    /// Texture dimensions declared in the geometry file.
    pub texture_width: Option<u32>,
    pub texture_height: Option<u32>,
    /// Bones (named groups of cubes) defining the geometry.
    pub bones: Vec<Bone>,
}

/// One bone (group) within a block model.
#[derive(Clone, Debug, Default)]
pub struct Bone {
    /// Bone name (identifier).
    pub name: String,
    /// Pivot point for rotation/transform (in 1/16 voxel units).
    pub pivot: Option<[f32; 3]>,
    /// Cubes making up this bone.
    pub cubes: Vec<Cube>,
}

/// One cube (box) within a bone.
#[derive(Clone, Debug, Default)]
pub struct Cube {
    /// Origin of the cube (in 1/16 voxel units).
    pub origin: [f32; 3],
    /// Size of the cube (in 1/16 voxel units).
    pub size: [f32; 3],
    /// Per-face UV and material instance overrides.
    pub uv: BTreeMap<String, CubeFace>,
}

/// UV mapping for one face of a cube.
#[derive(Clone, Debug, Default)]
pub struct CubeFace {
    /// Upper-left UV corner.
    pub uv: Option<[f32; 2]>,
    /// UV size (width, height).
    pub uv_size: Option<[f32; 2]>,
    /// Material instance name (when cubes use material instances).
    pub material_instance: Option<String>,
}

/// Load a `.geo.json` geometry file from a path.
pub fn load_geo_model(src: &str, path_hint: &str) -> Result<BlockModel, ResourceError> {
    let v: Value = serde_json::from_str(src).map_err(|e| ResourceError::InvalidJson {
        path: PathBuf::from(path_hint),
        message: e.to_string(),
    })?;

    let models = v
        .get("minecraft:geometry")
        .and_then(Value::as_array)
        .ok_or_else(|| ResourceError::MissingField {
            path: PathBuf::from(path_hint),
            field: "minecraft:geometry",
        })?;

    // Take the first geometry entry (most .geo.json files have one).
    let entry = models.first().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::from(path_hint),
        field: "minecraft:geometry (empty array)".to_string(),
        value: "[]".into(),
    })?;

    let desc = entry
        .get("description")
        .and_then(Value::as_object)
        .ok_or_else(|| ResourceError::MissingField {
            path: PathBuf::from(path_hint),
            field: "minecraft:geometry[].description",
        })?;

    let format_version = v
        .get("format_version")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let texture_width = desc
        .get("texture_width")
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    let texture_height = desc
        .get("texture_height")
        .and_then(Value::as_u64)
        .map(|n| n as u32);

    let mut bones = Vec::new();
    if let Some(bones_arr) = entry.get("bones").and_then(Value::as_array) {
        for bone_val in bones_arr {
            let bone = parse_bone(bone_val, path_hint)?;
            bones.push(bone);
        }
    }

    Ok(BlockModel {
        format_version,
        texture_width,
        texture_height,
        bones,
    })
}

fn parse_bone(v: &Value, path_hint: &str) -> Result<Bone, ResourceError> {
    let obj = v.as_object().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::from(path_hint),
        field: "minecraft:geometry[].bones[] (not an object)".to_string(),
        value: v.to_string(),
    })?;

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("unnamed_bone")
        .to_string();

    let pivot = obj
        .get("pivot")
        .and_then(Value::as_array)
        .map(|arr| parse_vec3_from_value(&Value::Array(arr.clone())))
        .transpose()?;

    let mut cubes = Vec::new();
    if let Some(cubes_arr) = obj.get("cubes").and_then(Value::as_array) {
        for cube_val in cubes_arr {
            let cube = parse_cube(cube_val, path_hint)?;
            cubes.push(cube);
        }
    }

    Ok(Bone { name, pivot, cubes })
}

fn parse_cube(v: &Value, path_hint: &str) -> Result<Cube, ResourceError> {
    let obj = v.as_object().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::from(path_hint),
        field: "minecraft:geometry[].bones[].cubes[] (not an object)".to_string(),
        value: v.to_string(),
    })?;

    let origin = obj
        .get("origin")
        .and_then(Value::as_array)
        .and_then(|arr| parse_vec3_from_value(&Value::Array(arr.clone())).ok())
        .unwrap_or([0.0, 0.0, 0.0]);
    let size = obj
        .get("size")
        .and_then(Value::as_array)
        .and_then(|arr| parse_vec3_from_value(&Value::Array(arr.clone())).ok())
        .unwrap_or([1.0, 1.0, 1.0]);

    let mut uv = BTreeMap::new();
    if let Some(uv_obj) = obj.get("uv").and_then(Value::as_object) {
        for (face, face_val) in uv_obj {
            let uv_face = parse_cube_face(face_val, path_hint)?;
            uv.insert(face.clone(), uv_face);
        }
    }

    Ok(Cube { origin, size, uv })
}

fn parse_cube_face(v: &Value, _path_hint: &str) -> Result<CubeFace, ResourceError> {
    let uv = v
        .get("uv")
        .and_then(Value::as_array)
        .map(|arr| parse_vec2_from_value(&Value::Array(arr.clone())))
        .transpose()
        .ok()
        .flatten();
    let uv_size = v
        .get("uv_size")
        .and_then(Value::as_array)
        .map(|arr| parse_vec2_from_value(&Value::Array(arr.clone())))
        .transpose()
        .ok()
        .flatten();
    let material_instance = v
        .get("material_instance")
        .and_then(Value::as_str)
        .map(|s| s.to_string());

    Ok(CubeFace {
        uv,
        uv_size,
        material_instance,
    })
}

fn parse_vec3_from_value(v: &Value) -> Result<[f32; 3], ResourceError> {
    let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected 3-element array".to_string(),
        value: v.to_string(),
    })?;
    if arr.len() != 3 {
        return Err(ResourceError::InvalidValue {
            path: PathBuf::new(),
            field: "expected 3-element array".to_string(),
            value: v.to_string(),
        });
    }
    let x = arr[0].as_f64().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected number".to_string(),
        value: arr[0].to_string(),
    })? as f32;
    let y = arr[1].as_f64().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected number".to_string(),
        value: arr[1].to_string(),
    })? as f32;
    let z = arr[2].as_f64().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected number".to_string(),
        value: arr[2].to_string(),
    })? as f32;
    Ok([x, y, z])
}

/// Parse a 3-element array [x, y, z] into [f32; 3] from a &Value.
#[allow(dead_code)]
fn parse_vec3(v: &Value) -> Result<[f32; 3], ResourceError> {
    parse_vec3_from_value(v)
}

fn parse_vec2_from_value(v: &Value) -> Result<[f32; 2], ResourceError> {
    let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected 2-element array".to_string(),
        value: v.to_string(),
    })?;
    if arr.len() != 2 {
        return Err(ResourceError::InvalidValue {
            path: PathBuf::new(),
            field: "expected 2-element array".to_string(),
            value: v.to_string(),
        });
    }
    let u = arr[0].as_f64().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected number".to_string(),
        value: arr[0].to_string(),
    })? as f32;
    let v2 = arr[1].as_f64().ok_or_else(|| ResourceError::InvalidValue {
        path: PathBuf::new(),
        field: "expected number".to_string(),
        value: arr[1].to_string(),
    })? as f32;
    Ok([u, v2])
}

/// Parse a 2-element array [u, v] into [f32; 2] from a &Value.
#[allow(dead_code)]
fn parse_vec2(v: &Value) -> Result<[f32; 2], ResourceError> {
    parse_vec2_from_value(v)
}

/// Discover and load all `.geo.json` geometry files from a models/blocks
/// directory within a resource pack.
pub fn load_geo_models_from_dir(
    models_dir: &Path,
) -> Result<BTreeMap<String, BlockModel>, ResourceError> {
    let mut models = BTreeMap::new();
    if !models_dir.is_dir() {
        return Ok(models);
    }
    for entry in std::fs::read_dir(models_dir).map_err(|e| ResourceError::Io {
        path: models_dir.to_path_buf(),
        source: e,
    })? {
        let entry = entry.map_err(|e| ResourceError::Io {
            path: models_dir.to_path_buf(),
            source: e,
        })?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let src = std::fs::read_to_string(&path).map_err(|e| ResourceError::Io {
                path: path.clone(),
                source: e,
            })?;
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let model = load_geo_model(&src, &path.to_string_lossy())?;
            models.insert(stem, model);
        }
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_mushroom_model() {
        let src = r#"{
            "format_version": "1.21.0",
            "minecraft:geometry": [
                {
                    "description": {
                        "identifier": "minecraft:geometry.shelf_mushroom_large",
                        "texture_width": 16,
                        "texture_height": 16
                    },
                    "bones": [
                        {
                            "name": "mushroom_top",
                            "cubes": [
                                {
                                    "origin": [-7.0, 8.0, -2.0],
                                    "size": [14.0, 3.0, 10.0],
                                    "uv": {
                                        "north": { "uv": [7.0, 3.0], "uv_size": [7.0, 1.5] }
                                    }
                                }
                            ]
                        }
                    ]
                }
            ]
        }"#;
        let model = load_geo_model(src, "test.geo.json").unwrap();
        assert_eq!(model.format_version, Some("1.21.0".to_string()));
        assert_eq!(model.texture_width, Some(16));
        assert_eq!(model.texture_height, Some(16));
        assert_eq!(model.bones.len(), 1);
        assert_eq!(model.bones[0].name, "mushroom_top");
        assert_eq!(model.bones[0].cubes.len(), 1);
        assert_eq!(model.bones[0].cubes[0].origin, [-7.0, 8.0, -2.0]);
        assert_eq!(model.bones[0].cubes[0].size, [14.0, 3.0, 10.0]);
        let north_uv = model.bones[0].cubes[0].uv.get("north").unwrap();
        assert_eq!(north_uv.uv, Some([7.0, 3.0]));
        assert_eq!(north_uv.uv_size, Some([7.0, 1.5]));
    }

    #[test]
    fn load_geo_models_from_dir_handles_empty() {
        let dir = std::path::Path::new("/nonexistent/models/blocks");
        let models = load_geo_models_from_dir(dir).unwrap();
        assert!(models.is_empty());
    }
}
