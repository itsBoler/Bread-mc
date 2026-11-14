//! Texture-set (PBR) parsing and validation.
//!
//! Evidence (Bedrock Samples v1.26.60.5, Tier-1 official
//! `documentation/Texture Sets.html`):
//!
//! ```json
//! { "format_version": "1.21.30",
//!   "minecraft:texture_set": {
//!     "color": "stone",
//!     "metalness_emissive_roughness_subsurface": "stone_mers",
//!     "normal": "stone_normal" } }
//! ```
//!
//! - `color` is the only layer the *classic* pipeline uses.
//! - `metalness_emissive_roughness` (the samples use the four-channel
//!   `metalness_emissive_roughness_subsurface` variant) maps
//!   **R = Metalness, G = Emissive, B = Roughness** (4th channel = subsurface).
//!   Verified against the samples' own assets: `stone_mers` is
//!   (0, 0, ~185) — matte; `glass_mers` is (89, 0, 0) — metallic and smooth.
//! - `normal` is a 3- or 4-channel normal map; `heightmap` is 1-channel.
//! - A layer value may be a texture *name* (relative to the set's folder),
//!   a uniform array (`[0, 255, 255, 0]`), or a hex string (`"#FBA34C"`).
//!
//! Parsing produces *descriptions*; loading pixels and GPU upload are the
//! renderer's job (`bread-render`). Nothing here uploads anything.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::ResourceError;

/// A layer of a texture set.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerValue {
    /// Reference to an image file (name without extension, relative to the
    /// texture-set's folder).
    Texture(String),
    /// Uniform values (one per channel).
    Uniform(Vec<u8>),
}

impl LayerValue {
    pub fn texture_name(&self) -> Option<&str> {
        match self {
            LayerValue::Texture(name) => Some(name),
            LayerValue::Uniform(_) => None,
        }
    }

    pub fn uniform(&self) -> Option<&[u8]> {
        match self {
            LayerValue::Uniform(v) => Some(v),
            LayerValue::Texture(_) => None,
        }
    }
}

/// The classic colour layer.
pub const LAYER_COLOR: &str = "color";
/// The PBR metal/emissive/roughness layer (3 channels) or its subsurface
/// variant (4 channels) as used by the samples.
pub const LAYER_MER: &str = "metalness_emissive_roughness";
pub const LAYER_MER_SUBSURFACE: &str = "metalness_emissive_roughness_subsurface";
pub const LAYER_NORMAL: &str = "normal";
pub const LAYER_HEIGHTMAP: &str = "heightmap";

/// Meaning of each channel of the MER layer, in channel order.
///
/// Source: official `documentation/Texture Sets.html` — "metalness (R),
/// emissive (G), roughness (B)" plus the 4th "subsurface" channel of
/// `metalness_emissive_roughness_subsurface`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MerChannel {
    Metalness,
    Emissive,
    Roughness,
    Subsurface,
}

/// Channel order of `metalness_emissive_roughness[_subsurface]`.
pub const MER_CHANNELS: [MerChannel; 4] = [
    MerChannel::Metalness,
    MerChannel::Emissive,
    MerChannel::Roughness,
    MerChannel::Subsurface,
];

/// A decoded RGBA8 image held in CPU memory.
///
/// This is the hand-off type between resource loading (`bread-resources`) and
/// GPU ownership (`bread-render`): decoding never touches the GPU, and
/// uploading never re-reads files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuImage {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl CpuImage {
    /// A 1×1 opaque image from a uniform channel array (missing channels are
    /// zero, alpha defaults to 255).
    pub fn from_uniform(values: &[u8]) -> Self {
        let mut px = [0u8, 0, 0, 255];
        for (dst, src) in px.iter_mut().zip(values.iter().copied()) {
            *dst = src;
        }
        if values.len() >= 4 {
            px[3] = values[3];
        }
        Self {
            width: 1,
            height: 1,
            pixels: px.to_vec(),
        }
    }

    /// Check the buffer is exactly `width × height × 4` bytes.
    pub fn is_well_formed(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.pixels.len() == (self.width as usize) * (self.height as usize) * 4
    }
}

/// A texture set with every referenced layer decoded to CPU memory.
///
/// `mer`/`normal` are **parsed and uploaded but not yet sampled by any
/// shader**; only `color` participates in the classic pipeline (through the
/// atlas). Keeping the loaded data in one value keeps CPU processing separate
/// from GPU ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedTextureSet {
    pub source: String,
    /// Texture name of the colour layer (the atlas tile key); `None` when the
    /// colour layer was a uniform value.
    pub color_name: Option<String>,
    pub color: CpuImage,
    pub mer: Option<CpuImage>,
    pub normal: Option<CpuImage>,
    pub heightmap: Option<CpuImage>,
}

impl LoadedTextureSet {
    pub fn has_pbr(&self) -> bool {
        self.mer.is_some() || self.normal.is_some()
    }
}

/// A parsed texture set.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureSet {
    /// Path of the `*.texture_set.json` this came from (relative, for errors).
    pub source: String,
    /// `color` layer (required by the format).
    pub color: Option<LayerValue>,
    /// MER layer (either the 3- or 4-channel spelling).
    pub mer: Option<LayerValue>,
    /// Normal map layer.
    pub normal: Option<LayerValue>,
    /// Heightmap layer.
    pub heightmap: Option<LayerValue>,
}

impl TextureSet {
    /// Parse a `*.texture_set.json` document.
    pub fn parse(src: &str, source: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, source)?;
        let set = v
            .get("minecraft:texture_set")
            .ok_or(ResourceError::MissingField {
                path: source.into(),
                field: "minecraft:texture_set",
            })?;

        let color = set.get(LAYER_COLOR).map(parse_layer).transpose()?;
        let mer = set
            .get(LAYER_MER_SUBSURFACE)
            .or_else(|| set.get(LAYER_MER))
            .map(parse_layer)
            .transpose()?;
        let normal = set.get(LAYER_NORMAL).map(parse_layer).transpose()?;
        let heightmap = set.get(LAYER_HEIGHTMAP).map(parse_layer).transpose()?;

        if color.is_none() {
            return Err(ResourceError::MissingField {
                path: source.into(),
                field: "minecraft:texture_set.color",
            });
        }

        Ok(TextureSet {
            source: source.to_owned(),
            color,
            mer,
            normal,
            heightmap,
        })
    }

    /// Every texture name this set references (in layer order).
    pub fn referenced_textures(&self) -> Vec<&str> {
        [
            self.color.as_ref(),
            self.mer.as_ref(),
            self.normal.as_ref(),
            self.heightmap.as_ref(),
        ]
        .into_iter()
        .flatten()
        .filter_map(|l| l.texture_name())
        .collect()
    }

    /// Validate that every referenced image exists next to the set file.
    ///
    /// `resolve` maps a texture name to its file (extension may be added by
    /// the caller; the samples use `.png` for colour and `.tga` for MER).
    pub fn validate<F>(&self, mut resolve: F) -> Result<(), ResourceError>
    where
        F: FnMut(&str) -> Option<PathBuf>,
    {
        for name in self.referenced_textures() {
            if resolve(name).is_none() {
                return Err(ResourceError::InvalidValue {
                    path: self.source.clone().into(),
                    field: format!("{} (referenced texture)", name),
                    value: "not found".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Decode every layer into CPU images using the supplied byte reader.
    ///
    /// The reader receives a layer's texture name (extensionless) and returns
    /// its bytes. Uniform layers become 1×1 images, so downstream code sees a
    /// single representation regardless of how the layer was authored.
    pub fn load_images_with<F>(&self, mut read: F) -> Result<LoadedTextureSet, ResourceError>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let mut load = |layer: &LayerValue, what: &str| -> Result<CpuImage, ResourceError> {
            match layer {
                LayerValue::Uniform(values) => {
                    if values.is_empty() || values.len() > 4 {
                        return Err(ResourceError::InvalidValue {
                            path: self.source.clone().into(),
                            field: format!("{what} (uniform channel count)"),
                            value: format!("{} channels", values.len()),
                        });
                    }
                    if what == LAYER_MER && values.len() < 3 {
                        return Err(ResourceError::InvalidValue {
                            path: self.source.clone().into(),
                            field: format!("{what} (needs R,G,B)"),
                            value: format!("{} channels", values.len()),
                        });
                    }
                    Ok(CpuImage::from_uniform(values))
                }
                LayerValue::Texture(name) => {
                    let bytes = read(name).ok_or_else(|| ResourceError::InvalidValue {
                        path: self.source.clone().into(),
                        field: format!("{name} (referenced texture)"),
                        value: "not found".to_owned(),
                    })?;
                    let (width, height, pixels) =
                        crate::atlas::image_bytes_to_rgba8(&bytes, name, &self.source).map_err(
                            |e| ResourceError::Image {
                                path: self.source.clone().into(),
                                message: e.to_string(),
                            },
                        )?;
                    let image = CpuImage {
                        width,
                        height,
                        pixels,
                    };
                    debug_assert!(image.is_well_formed());
                    Ok(image)
                }
            }
        };

        let color = self
            .color
            .as_ref()
            .ok_or(ResourceError::MissingField {
                path: self.source.clone().into(),
                field: "minecraft:texture_set.color",
            })
            .and_then(|l| load(l, LAYER_COLOR))?;
        let mer = self.mer.as_ref().map(|l| load(l, LAYER_MER)).transpose()?;
        let normal = self
            .normal
            .as_ref()
            .map(|l| load(l, LAYER_NORMAL))
            .transpose()?;
        let heightmap = self
            .heightmap
            .as_ref()
            .map(|l| load(l, LAYER_HEIGHTMAP))
            .transpose()?;

        Ok(LoadedTextureSet {
            source: self.source.clone(),
            color_name: self
                .color
                .as_ref()
                .and_then(|l| l.texture_name())
                .map(str::to_owned),
            color,
            mer,
            normal,
            heightmap,
        })
    }

    /// Load and decode every layer from `folder`, resolving names with the
    /// extensions the samples use (`.png`, `.tga`, `.jpg` in that order).
    pub fn load_images_from_dir(&self, folder: &Path) -> Result<LoadedTextureSet, ResourceError> {
        self.load_images_with(|name| {
            for ext in ["png", "tga", "jpg"] {
                let candidate = folder.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return std::fs::read(&candidate).ok();
                }
            }
            None
        })
    }
}

fn parse_layer(v: &Value) -> Result<LayerValue, ResourceError> {
    match v {
        Value::String(s) => {
            if s.starts_with('#') {
                // Hex uniform value.
                let hex = s.trim_start_matches('#');
                if hex.len() % 2 != 0 {
                    return Err(ResourceError::InvalidValue {
                        path: "<texture_set>".into(),
                        field: "layer".into(),
                        value: s.clone(),
                    });
                }
                let mut out = Vec::with_capacity(hex.len() / 2);
                for i in 0..hex.len() / 2 {
                    out.push(u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| {
                        ResourceError::InvalidValue {
                            path: "<texture_set>".into(),
                            field: "layer".into(),
                            value: s.clone(),
                        }
                    })?);
                }
                Ok(LayerValue::Uniform(out))
            } else {
                Ok(LayerValue::Texture(s.clone()))
            }
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let n = item.as_u64().ok_or_else(|| ResourceError::InvalidValue {
                    path: "<texture_set>".into(),
                    field: "layer".into(),
                    value: item.to_string(),
                })?;
                out.push(n.min(255) as u8);
            }
            Ok(LayerValue::Uniform(out))
        }
        other => Err(ResourceError::InvalidValue {
            path: "<texture_set>".into(),
            field: "layer".into(),
            value: other.to_string(),
        }),
    }
}

/// Parse every `*.texture_set.json` under `dir` (recursively), keyed by the
/// set's file path relative to `dir`.
pub fn load_texture_sets(dir: &Path) -> Result<BTreeMap<String, TextureSet>, ResourceError> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match std::fs::read_dir(&current) {
            Ok(e) => e,
            Err(e) => {
                return Err(ResourceError::Io {
                    path: current.clone(),
                    source: e,
                });
            }
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let is_set = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.ends_with(".texture_set.json"))
                .unwrap_or(false);
            if !is_set {
                continue;
            }
            let src = std::fs::read_to_string(&path).map_err(|e| ResourceError::Io {
                path: path.clone(),
                source: e,
            })?;
            let rel = path
                .strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let set = TextureSet::parse(&src, &rel)?;
            out.insert(rel, set);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: &str = r#"{
        "format_version": "1.21.30",
        "minecraft:texture_set": {
            "color": "grass_side",
            "metalness_emissive_roughness_subsurface": "grass_side_mers"
        }
    }"#;

    const SET_UNIFORM: &str = r#"{
        "format_version": "1.21.30",
        "minecraft:texture_set": {
            "color": [180, 140, 190, 255],
            "metalness_emissive_roughness_subsurface": [0, 255, 255, 0]
        }
    }"#;

    const SET_HEX: &str = r##"{
        "format_version": "1.16.100",
        "minecraft:texture_set": {
            "color": "#FBA34C",
            "normal": "grass_carried_normal"
        }
    }"##;

    #[test]
    fn parses_texture_references() {
        let set = TextureSet::parse(SET, "t.json").unwrap();
        assert_eq!(set.color, Some(LayerValue::Texture("grass_side".into())));
        assert_eq!(set.mer, Some(LayerValue::Texture("grass_side_mers".into())));
        assert_eq!(
            set.referenced_textures(),
            vec!["grass_side", "grass_side_mers"]
        );
    }

    #[test]
    fn parses_uniform_arrays_and_hex() {
        let set = TextureSet::parse(SET_UNIFORM, "u.json").unwrap();
        assert_eq!(
            set.color,
            Some(LayerValue::Uniform(vec![180, 140, 190, 255]))
        );
        assert_eq!(set.mer, Some(LayerValue::Uniform(vec![0, 255, 255, 0])));

        let hex = TextureSet::parse(SET_HEX, "h.json").unwrap();
        assert_eq!(hex.color, Some(LayerValue::Uniform(vec![0xFB, 0xA3, 0x4C])));
        assert_eq!(
            hex.normal,
            Some(LayerValue::Texture("grass_carried_normal".into()))
        );
    }

    #[test]
    fn missing_color_layer_is_an_error() {
        let bad = r#"{"format_version":"1.21.30","minecraft:texture_set":{"normal":"x"}}"#;
        assert!(TextureSet::parse(bad, "bad.json").is_err());
    }

    #[test]
    fn validation_reports_missing_textures() {
        let set = TextureSet::parse(SET, "t.json").unwrap();
        // Resolver that knows only the colour texture.
        let resolver = |name: &str| {
            if name == "grass_side" {
                Some(PathBuf::from("grass_side.png"))
            } else {
                None
            }
        };
        let err = set.validate(resolver).unwrap_err();
        assert!(err.to_string().contains("grass_side_mers"));
        // Resolver that knows both -> ok.
        let resolver = |name: &str| Some(PathBuf::from(format!("{name}.png")));
        assert!(set.validate(resolver).is_ok());
    }

    fn png_bytes(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let img = image::RgbaImage::from_raw(width, height, pixels.to_vec()).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn loads_layers_into_cpu_images() {
        let set = TextureSet::parse(SET, "t.json").unwrap();
        let color = png_bytes(2, 2, &[255, 0, 0, 255].repeat(4));
        let mers = png_bytes(2, 2, &[0, 0, 200, 0].repeat(4));
        let loaded = set
            .load_images_with(|name| match name {
                "grass_side" => Some(color.clone()),
                "grass_side_mers" => Some(mers.clone()),
                other => panic!("unexpected texture {other}"),
            })
            .unwrap();
        assert_eq!(loaded.color.width, 2);
        assert_eq!(loaded.color.height, 2);
        assert_eq!(loaded.color.pixels, [255, 0, 0, 255].repeat(4));
        let mer = loaded.mer.as_ref().expect("MER layer decoded");
        assert_eq!((mer.width, mer.height), (2, 2));
        assert_eq!(mer.pixels, [0, 0, 200, 0].repeat(4));
        assert!(loaded.has_pbr());
        assert!(loaded.normal.is_none());
    }

    #[test]
    fn uniform_layers_become_one_by_one_images() {
        let set = TextureSet::parse(SET_UNIFORM, "u.json").unwrap();
        let loaded = set
            .load_images_with(|name| panic!("uniform set must not read {name}"))
            .unwrap();
        assert_eq!(
            loaded.color,
            CpuImage {
                width: 1,
                height: 1,
                pixels: vec![180, 140, 190, 255]
            }
        );
        let mer = loaded.mer.unwrap();
        assert_eq!(mer.pixels, vec![0, 255, 255, 0], "R,G,B,A in channel order");
    }

    #[test]
    fn missing_layer_texture_is_a_load_error() {
        let set = TextureSet::parse(SET, "t.json").unwrap();
        let color = png_bytes(1, 1, &[1, 2, 3, 255]);
        let err = set
            .load_images_with(|name| (name == "grass_side").then(|| color.clone()))
            .unwrap_err();
        assert!(err.to_string().contains("grass_side_mers"));
    }

    #[test]
    fn uniform_mer_requires_at_least_three_channels() {
        let bad = r#"{
            "format_version": "1.21.30",
            "minecraft:texture_set": {
                "color": [10, 20, 30, 255],
                "metalness_emissive_roughness_subsurface": [0, 255]
            }
        }"#;
        let set = TextureSet::parse(bad, "bad.json").unwrap();
        let err = set.load_images_with(|_| None).unwrap_err();
        assert!(err.to_string().contains("needs R,G,B"));
    }

    #[test]
    fn shipped_apk_fixture_texture_set_loads() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/reference/assets/fixtures/pbr");
        let src = std::fs::read_to_string(dir.join("face_top.texture_set.json"))
            .expect("shipped fixture texture set");
        let set = TextureSet::parse(&src, "fixtures/pbr/face_top.texture_set.json").unwrap();
        let loaded = set.load_images_from_dir(&dir).expect("all layers decode");
        assert_eq!((loaded.color.width, loaded.color.height), (16, 16));
        let mer = loaded.mer.expect("MER layer");
        assert_eq!((mer.width, mer.height), (16, 16));
        // Authored channel probes (R=metalness, G=emissive, B=roughness).
        let texel = |x: u32, y: u32| {
            let i = ((y * mer.width + x) * 4) as usize;
            [
                mer.pixels[i],
                mer.pixels[i + 1],
                mer.pixels[i + 2],
                mer.pixels[i + 3],
            ]
        };
        assert_eq!(texel(0, 0), [255, 0, 40, 0], "metal patch");
        assert_eq!(texel(8, 8), [0, 255, 200, 0], "emissive texel");
        assert_eq!(texel(15, 15), [0, 0, 200, 0], "matte dielectric");
        let normal = loaded.normal.expect("normal layer");
        assert_eq!(normal.pixels, [128, 128, 255, 255].repeat(16 * 16));
    }

    #[test]
    fn mer_channel_order_is_documented() {
        assert_eq!(
            MER_CHANNELS,
            [
                MerChannel::Metalness,
                MerChannel::Emissive,
                MerChannel::Roughness,
                MerChannel::Subsurface
            ]
        );
    }
}
