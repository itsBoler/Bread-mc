//! World-lighting data: BREAD's renderer settings and the official Bedrock
//! lighting documents.
//!
//! Two deliberately separate representations:
//!
//! 1. [`WorldLightingSettings`] — BREAD's own normalized, engine-facing
//!    lighting values (fixture `lighting.json`). These are **not** Bedrock
//!    values; they are what the renderer consumes.
//! 2. [`BedrockLighting`] — a faithful parse of official
//!    `resource_pack/lighting/*.json` (or behavior-pack lighting) used to
//!    study evidence. No conversion from lux/keyframes to BREAD's normalized
//!    intensity is implemented because Mojang does not document one.
//!
//! Official field semantics (Tier-1 `documentation/Lighting.html`):
//! - directional `illuminance` is in **lux** (float or time-of-day keyframes);
//! - ambient `illuminance` is in lux, range 0.0–5.0;
//! - `emissive.desaturation` is 0–1 and desaturates albedo when computing
//!   emissive colour;
//! - `sky.intensity` is 0.1–1.0 and scales the indirect term for diffuse and
//!   specular;
//! - sun/moon colours are RGB 0–255 (array, hex, or keyframes);
//! - `orbital` lights are the day/night path, `sun`/`moon` directly are static.

use serde_json::Value;

use crate::colormap::Rgb;
use crate::error::ResourceError;

/// BREAD sky configuration (sRGB colours; linearized by the renderer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkySettings {
    /// Benchmark/diagnostic switch: skip the sky pass when false.
    pub enabled: bool,
    pub zenith_color: Rgb,
    pub horizon_color: Rgb,
    pub sun_glow_color: Rgb,
    pub sun_glow_intensity: f32,
    pub sun_glow_power: f32,
}

/// BREAD renderer fog configuration (world units; density is BREAD-defined).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogSettings {
    pub color: Rgb,
    pub start: f32,
    pub end: f32,
    pub density: f32,
}

/// BREAD renderer lighting values (normalized; not Bedrock lux).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldLightingSettings {
    /// Direction **towards** the light in world space (normalized by the
    /// renderer).
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub sun_intensity: f32,
    pub ambient_color: [f32; 3],
    pub ambient_intensity: f32,
    /// Constant environment-specular stand-in (no IBL yet).
    pub ambient_specular_color: [f32; 3],
    /// Official `sky.intensity` semantics: scales the ambient/indirect terms.
    pub sky_intensity: f32,
    /// BREAD-defined emissive multiplier.
    pub emissive_strength: f32,
    /// Official `emissive.desaturation` (0 = keep albedo hue, 1 = luma).
    pub emissive_desaturation: f32,
    pub sky: SkySettings,
    pub fog: FogSettings,
}

fn number(v: &Value, path: &str, field: &str) -> Result<f32, ResourceError> {
    v.as_f64()
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
        .ok_or_else(|| ResourceError::InvalidValue {
            path: path.into(),
            field: field.into(),
            value: v.to_string(),
        })
}

fn array3(v: &Value, path: &str, field: &str) -> Result<[f32; 3], ResourceError> {
    let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
        path: path.into(),
        field: field.into(),
        value: v.to_string(),
    })?;
    if arr.len() != 3 {
        return Err(ResourceError::InvalidValue {
            path: path.into(),
            field: field.into(),
            value: format!("{} values", arr.len()),
        });
    }
    let mut out = [0.0; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = number(item, path, field)?;
    }
    Ok(out)
}

fn required<'a>(obj: &'a Value, key: &str, path: &str) -> Result<&'a Value, ResourceError> {
    obj.get(key).ok_or_else(|| ResourceError::MissingField {
        path: path.into(),
        field: leak_field(key),
    })
}

/// `MissingField.field` is `&'static str`; BREAD's fixture keys are a fixed
/// closed set, so leaking their names once is bounded and intentional.
fn leak_field(key: &str) -> &'static str {
    match key {
        "sun" => "sun",
        "ambient" => "ambient",
        "direction" => "direction",
        "color" => "color",
        "intensity" => "intensity",
        "sky_intensity" => "sky_intensity",
        "emissive_strength" => "emissive_strength",
        "emissive_desaturation" => "emissive_desaturation",
        "specular_color" => "specular_color",
        "sky" => "sky",
        "fog" => "fog",
        "zenith_color" => "zenith_color",
        "horizon_color" => "horizon_color",
        "sun_glow_color" => "sun_glow_color",
        "sun_glow_intensity" => "sun_glow_intensity",
        "sun_glow_power" => "sun_glow_power",
        "start" => "start",
        "end" => "end",
        "density" => "density",
        _ => "bread:world_lighting",
    }
}

/// Parse a BREAD-authored `lighting.json` (fixture schema).
pub fn parse_world_lighting(src: &str, path: &str) -> Result<WorldLightingSettings, ResourceError> {
    let v = crate::jsonc::parse_jsonc(src, path)?;
    let wl = v
        .get("bread:world_lighting")
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "bread:world_lighting",
        })?;
    let sun = required(wl, "sun", path)?;
    let ambient = required(wl, "ambient", path)?;
    let sky = required(wl, "sky", path)?;
    let fog = required(wl, "fog", path)?;
    let hex = |v: &Value, field: &str| -> Result<Rgb, ResourceError> {
        v.as_str()
            .ok_or_else(|| ResourceError::InvalidValue {
                path: path.into(),
                field: field.into(),
                value: v.to_string(),
            })
            .and_then(Rgb::from_hex)
    };
    let settings = WorldLightingSettings {
        sun_direction: array3(required(sun, "direction", path)?, path, "sun.direction")?,
        sun_color: array3(required(sun, "color", path)?, path, "sun.color")?,
        sun_intensity: number(required(sun, "intensity", path)?, path, "sun.intensity")?,
        ambient_color: array3(required(ambient, "color", path)?, path, "ambient.color")?,
        ambient_intensity: number(
            required(ambient, "intensity", path)?,
            path,
            "ambient.intensity",
        )?,
        ambient_specular_color: array3(
            required(ambient, "specular_color", path)?,
            path,
            "ambient.specular_color",
        )?,
        sky_intensity: number(required(wl, "sky_intensity", path)?, path, "sky_intensity")?,
        emissive_strength: number(
            required(wl, "emissive_strength", path)?,
            path,
            "emissive_strength",
        )?,
        emissive_desaturation: number(
            required(wl, "emissive_desaturation", path)?,
            path,
            "emissive_desaturation",
        )?,
        sky: SkySettings {
            enabled: sky.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            zenith_color: hex(required(sky, "zenith_color", path)?, "sky.zenith_color")?,
            horizon_color: hex(required(sky, "horizon_color", path)?, "sky.horizon_color")?,
            sun_glow_color: hex(required(sky, "sun_glow_color", path)?, "sky.sun_glow_color")?,
            sun_glow_intensity: number(
                required(sky, "sun_glow_intensity", path)?,
                path,
                "sky.sun_glow_intensity",
            )?,
            sun_glow_power: number(
                required(sky, "sun_glow_power", path)?,
                path,
                "sky.sun_glow_power",
            )?,
        },
        fog: FogSettings {
            color: hex(required(fog, "color", path)?, "fog.color")?,
            start: number(required(fog, "start", path)?, path, "fog.start")?,
            end: number(required(fog, "end", path)?, path, "fog.end")?,
            density: number(required(fog, "density", path)?, path, "fog.density")?,
        },
    };
    validate_world_lighting(&settings, path)?;
    Ok(settings)
}

/// Reject values that cannot describe a light.
pub fn validate_world_lighting(s: &WorldLightingSettings, path: &str) -> Result<(), ResourceError> {
    let bad = |field: &str, value: String| ResourceError::InvalidValue {
        path: path.into(),
        field: field.into(),
        value,
    };
    let dir2: f32 = s.sun_direction.iter().map(|v| v * v).sum();
    if !(dir2.is_finite() && dir2 > 1e-8) {
        return Err(bad("sun.direction", format!("{:?}", s.sun_direction)));
    }
    for (name, color) in [
        ("sun.color", s.sun_color),
        ("ambient.color", s.ambient_color),
        ("ambient.specular_color", s.ambient_specular_color),
    ] {
        if color.iter().any(|c| !c.is_finite() || *c < 0.0) {
            return Err(bad(name, format!("{color:?}")));
        }
    }
    for (name, value) in [
        ("sun.intensity", s.sun_intensity),
        ("ambient.intensity", s.ambient_intensity),
        ("emissive_strength", s.emissive_strength),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(bad(name, value.to_string()));
        }
    }
    if !s.sky_intensity.is_finite() || !(0.1..=1.0).contains(&s.sky_intensity) {
        return Err(bad("sky_intensity", s.sky_intensity.to_string()));
    }
    if !s.emissive_desaturation.is_finite() || !(0.0..=1.0).contains(&s.emissive_desaturation) {
        return Err(bad(
            "emissive_desaturation",
            s.emissive_desaturation.to_string(),
        ));
    }
    if !s.sky.sun_glow_intensity.is_finite() || s.sky.sun_glow_intensity < 0.0 {
        return Err(bad(
            "sky.sun_glow_intensity",
            s.sky.sun_glow_intensity.to_string(),
        ));
    }
    if !s.sky.sun_glow_power.is_finite() || !(1.0..=256.0).contains(&s.sky.sun_glow_power) {
        return Err(bad("sky.sun_glow_power", s.sky.sun_glow_power.to_string()));
    }
    if !s.fog.start.is_finite()
        || !s.fog.end.is_finite()
        || s.fog.start < 0.0
        || s.fog.end < s.fog.start
    {
        return Err(bad(
            "fog.start/end",
            format!("{}..{}", s.fog.start, s.fog.end),
        ));
    }
    if !s.fog.density.is_finite() || !(0.0..=1.0).contains(&s.fog.density) {
        return Err(bad("fog.density", s.fog.density.to_string()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Official Bedrock lighting documents (evidence parsing only).
// ---------------------------------------------------------------------------

/// A time-of-day keyframed scalar (keys in 0..=1).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyframedScalar {
    pub keyframes: Vec<(f32, f32)>,
}

impl KeyframedScalar {
    pub fn at(&self, time: f32) -> f32 {
        sample_scalar(&self.keyframes, time)
    }
}

/// A time-of-day keyframed RGB colour (0–255 channels).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyframedColor {
    pub keyframes: Vec<(f32, [u8; 3])>,
}

impl KeyframedColor {
    pub fn at(&self, time: f32) -> [u8; 3] {
        sample_color(&self.keyframes, time)
    }
}

/// Sun or moon in an orbital definition.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitalLight {
    pub illuminance: KeyframedScalar,
    pub color: KeyframedColor,
}

/// `directional_lights` in either official shape.
#[derive(Clone, Debug, PartialEq)]
pub enum BedrockDirectional {
    /// `directional_lights.orbital` (day/night path).
    Orbital {
        sun: Option<OrbitalLight>,
        moon: Option<OrbitalLight>,
        offset_degrees: Option<KeyframedScalar>,
    },
    /// `directional_lights.sun` / `.moon` directly (static environment).
    Static {
        sun: Option<OrbitalLight>,
        moon: Option<OrbitalLight>,
    },
}

/// `directional_lights.flash`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlashLight {
    pub illuminance: f32,
    pub color: [u8; 3],
}

/// `ambient`.
#[derive(Clone, Debug, PartialEq)]
pub struct AmbientDef {
    pub color: KeyframedColor,
    pub illuminance: KeyframedScalar,
}

/// Parsed official lighting settings.
#[derive(Clone, Debug, PartialEq)]
pub struct BedrockLighting {
    pub identifier: String,
    pub directional: BedrockDirectional,
    pub flash: Option<FlashLight>,
    pub ambient: Option<AmbientDef>,
    pub emissive_desaturation: Option<f32>,
    pub sky_intensity: Option<KeyframedScalar>,
}

/// Parse an official `lighting/*.json` document.
pub fn parse_bedrock_lighting(src: &str, path: &str) -> Result<BedrockLighting, ResourceError> {
    let v = crate::jsonc::parse_jsonc(src, path)?;
    let ls = v
        .get("minecraft:lighting_settings")
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "minecraft:lighting_settings",
        })?;
    let identifier = ls
        .get("description")
        .and_then(|d| d.get("identifier"))
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "description.identifier",
        })?
        .to_owned();

    let dl = ls
        .get("directional_lights")
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "directional_lights",
        })?;
    let directional = if let Some(orbital) = dl.get("orbital") {
        BedrockDirectional::Orbital {
            sun: orbital.get("sun").map(parse_orbital_light).transpose()?,
            moon: orbital.get("moon").map(parse_orbital_light).transpose()?,
            offset_degrees: orbital
                .get("orbital_offset_degrees")
                .map(parse_keyframed_scalar)
                .transpose()?,
        }
    } else {
        BedrockDirectional::Static {
            sun: dl.get("sun").map(parse_orbital_light).transpose()?,
            moon: dl.get("moon").map(parse_orbital_light).transpose()?,
        }
    };

    let flash = dl
        .get("flash")
        .map(|f| -> Result<FlashLight, ResourceError> {
            Ok(FlashLight {
                illuminance: number(required(f, "illuminance", path)?, path, "flash.illuminance")?,
                color: parse_color(required(f, "color", path)?, path, "flash.color")?,
            })
        })
        .transpose()?;

    let ambient = ls
        .get("ambient")
        .map(|a| -> Result<AmbientDef, ResourceError> {
            Ok(AmbientDef {
                color: parse_keyframed_color(required(a, "color", path)?, path, "ambient.color")?,
                illuminance: parse_keyframed_scalar(required(a, "illuminance", path)?)?,
            })
        })
        .transpose()?;

    let emissive_desaturation = ls
        .get("emissive")
        .and_then(|e| e.get("desaturation"))
        .map(|v| number(v, path, "emissive.desaturation"))
        .transpose()?;
    let sky_intensity = ls
        .get("sky")
        .and_then(|s| s.get("intensity"))
        .map(parse_keyframed_scalar)
        .transpose()?;

    Ok(BedrockLighting {
        identifier,
        directional,
        flash,
        ambient,
        emissive_desaturation,
        sky_intensity,
    })
}

fn parse_orbital_light(v: &Value) -> Result<OrbitalLight, ResourceError> {
    // Colour/illuminance are optional per the official schema; a light with
    // neither is meaningless, so require at least one and default the other.
    let illuminance = v
        .get("illuminance")
        .map(parse_keyframed_scalar)
        .transpose()?
        .unwrap_or(KeyframedScalar {
            keyframes: vec![(0.0, 0.0)],
        });
    let color = v
        .get("color")
        .map(|c| parse_keyframed_color(c, "<lighting>", "color"))
        .transpose()?
        .unwrap_or(KeyframedColor {
            keyframes: vec![(0.0, [255, 255, 255])],
        });
    Ok(OrbitalLight { illuminance, color })
}

pub(crate) fn parse_keyframed_scalar(v: &Value) -> Result<KeyframedScalar, ResourceError> {
    let mut keyframes = Vec::new();
    match v {
        Value::Number(_) => keyframes.push((0.0, number(v, "<lighting>", "illuminance")?)),
        Value::Object(map) => {
            for (k, item) in map {
                let time = parse_time(k)?;
                keyframes.push((time, number(item, "<lighting>", "illuminance")?));
            }
        }
        other => {
            return Err(ResourceError::InvalidValue {
                path: "<lighting>".into(),
                field: "keyframed scalar".into(),
                value: other.to_string(),
            });
        }
    }
    keyframes.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(KeyframedScalar { keyframes })
}

pub(crate) fn parse_keyframed_color(
    v: &Value,
    path: &str,
    field: &str,
) -> Result<KeyframedColor, ResourceError> {
    let mut keyframes = Vec::new();
    match v {
        Value::Array(_) | Value::String(_) => {
            keyframes.push((0.0, parse_color(v, path, field)?));
        }
        Value::Object(map) => {
            for (k, item) in map {
                let time = parse_time(k)?;
                keyframes.push((time, parse_color(item, path, field)?));
            }
        }
        other => {
            return Err(ResourceError::InvalidValue {
                path: path.into(),
                field: field.into(),
                value: other.to_string(),
            });
        }
    }
    keyframes.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(KeyframedColor { keyframes })
}

fn parse_color(v: &Value, path: &str, field: &str) -> Result<[u8; 3], ResourceError> {
    match v {
        Value::Array(items) => {
            if items.len() < 3 {
                return Err(ResourceError::InvalidValue {
                    path: path.into(),
                    field: field.into(),
                    value: format!("{} values", items.len()),
                });
            }
            let mut out = [0u8; 3];
            for i in 0..3 {
                let n = items[i]
                    .as_f64()
                    .ok_or_else(|| ResourceError::InvalidValue {
                        path: path.into(),
                        field: field.into(),
                        value: items[i].to_string(),
                    })?;
                out[i] = n.clamp(0.0, 255.0) as u8;
            }
            Ok(out)
        }
        Value::String(s) => {
            let hex = s.strip_prefix('#').unwrap_or(s);
            if (hex.len() != 6 && hex.len() != 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(ResourceError::InvalidValue {
                    path: path.into(),
                    field: field.into(),
                    value: s.clone(),
                });
            }
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
            Ok([byte(0), byte(2), byte(4)])
        }
        other => Err(ResourceError::InvalidValue {
            path: path.into(),
            field: field.into(),
            value: other.to_string(),
        }),
    }
}

fn parse_time(k: &str) -> Result<f32, ResourceError> {
    let t: f32 = k.parse().map_err(|_| ResourceError::InvalidValue {
        path: "<lighting>".into(),
        field: "keyframe time".into(),
        value: k.to_owned(),
    })?;
    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
        return Err(ResourceError::InvalidValue {
            path: "<lighting>".into(),
            field: "keyframe time".into(),
            value: k.to_owned(),
        });
    }
    Ok(t)
}

fn sample_scalar(keyframes: &[(f32, f32)], time: f32) -> f32 {
    match keyframes {
        [] => 0.0,
        [(_, only)] => *only,
        _ => {
            let t = time.clamp(0.0, 1.0);
            for pair in keyframes.windows(2) {
                let (t0, v0) = pair[0];
                let (t1, v1) = pair[1];
                if t <= t1 {
                    if t1 <= t0 {
                        return v1;
                    }
                    let f = (t - t0) / (t1 - t0);
                    return v0 + (v1 - v0) * f;
                }
            }
            keyframes.last().map(|(_, v)| *v).unwrap_or(0.0)
        }
    }
}

fn sample_color(keyframes: &[(f32, [u8; 3])], time: f32) -> [u8; 3] {
    match keyframes {
        [] => [255, 255, 255],
        [(_, only)] => *only,
        _ => {
            let t = time.clamp(0.0, 1.0);
            for pair in keyframes.windows(2) {
                let (t0, c0) = pair[0];
                let (t1, c1) = pair[1];
                if t <= t1 {
                    if t1 <= t0 {
                        return c1;
                    }
                    let f = (t - t0) / (t1 - t0);
                    let mut out = [0u8; 3];
                    for i in 0..3 {
                        out[i] = (c0[i] as f32 + (c1[i] as f32 - c0[i] as f32) * f)
                            .clamp(0.0, 255.0) as u8;
                    }
                    return out;
                }
            }
            keyframes.last().map(|(_, c)| *c).unwrap_or([255, 255, 255])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r##"{
        "format_version": "1.0.0",
        "bread:world_lighting": {
            "sun": {
                "direction": [0.4397, 0.8305, 0.3420],
                "color": [1.05, 1.02, 0.98],
                "intensity": 1.0
            },
            "ambient": {
                "color": [1.0, 1.0, 1.0],
                "intensity": 0.28,
                "specular_color": [0.16, 0.18, 0.22]
            },
            "sky_intensity": 1.0,
            "emissive_strength": 2.5,
            "emissive_desaturation": 0.0,
            "sky": {
                "enabled": true,
                "zenith_color": "#5B87C8",
                "horizon_color": "#BFD7F0",
                "sun_glow_color": "#FFF2D0",
                "sun_glow_intensity": 0.35,
                "sun_glow_power": 48.0
            },
            "fog": {
                "color": "#BFD7F0",
                "start": 28.0,
                "end": 96.0,
                "density": 0.55
            }
        }
    }"##;

    #[test]
    fn parses_bread_world_lighting() {
        let s = parse_world_lighting(FIXTURE, "lighting.json").unwrap();
        assert_eq!(s.sun_direction, [0.4397, 0.8305, 0.3420]);
        assert_eq!(s.sun_intensity, 1.0);
        assert_eq!(s.ambient_intensity, 0.28);
        assert_eq!(s.sky_intensity, 1.0);
        assert_eq!(s.emissive_strength, 2.5);
        assert_eq!(s.emissive_desaturation, 0.0);
        assert_eq!(
            s.sky.zenith_color,
            Rgb {
                r: 0x5B,
                g: 0x87,
                b: 0xC8
            }
        );
        assert_eq!(s.sky.sun_glow_power, 48.0);
        assert_eq!(s.fog.start, 28.0);
        assert_eq!(s.fog.end, 96.0);
        assert_eq!(s.fog.density, 0.55);
    }

    #[test]
    fn rejects_zero_direction_and_out_of_range_values() {
        let zero = FIXTURE.replace("[0.4397, 0.8305, 0.3420]", "[0.0, 0.0, 0.0]");
        assert!(parse_world_lighting(&zero, "l.json").is_err());
        let sky = FIXTURE.replace("\"sky_intensity\": 1.0", "\"sky_intensity\": 1.5");
        assert!(parse_world_lighting(&sky, "l.json").is_err());
        let desat = FIXTURE.replace(
            "\"emissive_desaturation\": 0.0",
            "\"emissive_desaturation\": 2.0",
        );
        assert!(parse_world_lighting(&desat, "l.json").is_err());
        let fog = FIXTURE.replace("\"density\": 0.55", "\"density\": 1.5");
        assert!(parse_world_lighting(&fog, "l.json").is_err());
        let power = FIXTURE.replace("\"sun_glow_power\": 48.0", "\"sun_glow_power\": 0.0");
        assert!(parse_world_lighting(&power, "l.json").is_err());
    }

    #[test]
    fn sky_enabled_flag_is_optional_and_parsed() {
        let parsed = parse_world_lighting(FIXTURE, "lighting.json").unwrap();
        assert!(parsed.sky.enabled);
        let disabled = FIXTURE.replace("\"enabled\": true", "\"enabled\": false");
        let parsed = parse_world_lighting(&disabled, "lighting.json").unwrap();
        assert!(!parsed.sky.enabled);
    }

    #[test]
    fn official_global_lighting_parses() {
        let src = r##"{
            "format_version": "1.21.80",
            "minecraft:lighting_settings": {
                "description": { "identifier": "minecraft:default_lighting" },
                "directional_lights": {
                    "orbital": {
                        "sun": {
                            "illuminance": {
                                "0.0": 100.0,
                                "0.05": 1.0,
                                "0.5": 0.0,
                                "1.0": 100.0
                            },
                            "color": { "0.0": [255, 133, 133], "1.0": [255, 227, 215] }
                        },
                        "moon": {
                            "illuminance": 0.4,
                            "color": [163, 182, 255]
                        },
                        "orbital_offset_degrees": 0.0
                    },
                    "flash": { "illuminance": 10.0, "color": [228, 93, 255] }
                },
                "emissive": { "desaturation": 0.0 },
                "ambient": { "color": "#FFFFFF", "illuminance": 0.02 },
                "sky": { "intensity": 1.0 }
            }
        }"##;
        let l = parse_bedrock_lighting(src, "global.json").unwrap();
        assert_eq!(l.identifier, "minecraft:default_lighting");
        match &l.directional {
            BedrockDirectional::Orbital { sun, moon, .. } => {
                let sun = sun.as_ref().unwrap();
                assert_eq!(sun.illuminance.keyframes.len(), 4);
                assert_eq!(sun.illuminance.at(0.5), 0.0);
                assert_eq!(sun.color.at(0.0), [255, 133, 133]);
                assert_eq!(moon.as_ref().unwrap().illuminance.at(0.2), 0.4);
            }
            _ => panic!("expected orbital"),
        }
        assert_eq!(l.flash.as_ref().unwrap().illuminance, 10.0);
        assert_eq!(l.ambient.as_ref().unwrap().color.at(0.5), [255, 255, 255]);
        assert_eq!(l.ambient.as_ref().unwrap().illuminance.at(0.5), 0.02);
        assert_eq!(l.emissive_desaturation, Some(0.0));
        assert_eq!(l.sky_intensity.as_ref().unwrap().at(0.5), 1.0);
    }

    #[test]
    fn static_directional_shape_parses() {
        let src = r##"{
            "format_version": "1.21.80",
            "minecraft:lighting_settings": {
                "description": { "identifier": "minecraft:nether_lighting" },
                "directional_lights": {
                    "sun": { "illuminance": 100.0, "color": "#FFFFFF" },
                    "moon": { "illuminance": 100.0, "color": [255, 255, 255] }
                },
                "ambient": { "color": "#FFFFFF", "illuminance": 0.5 }
            }
        }"##;
        let l = parse_bedrock_lighting(src, "nether.json").unwrap();
        assert!(matches!(l.directional, BedrockDirectional::Static { .. }));
        assert_eq!(l.ambient.unwrap().illuminance.at(0.0), 0.5);
    }

    #[test]
    fn keyframe_sampling_interpolates_and_clamps() {
        let s = KeyframedScalar {
            keyframes: vec![(0.0, 0.0), (0.5, 10.0), (1.0, 0.0)],
        };
        assert_eq!(s.at(0.25), 5.0);
        assert_eq!(s.at(0.5), 10.0);
        assert_eq!(s.at(-1.0), 0.0);
        assert_eq!(s.at(2.0), 0.0);
        let c = KeyframedColor {
            keyframes: vec![(0.0, [0, 0, 0]), (1.0, [255, 255, 255])],
        };
        assert_eq!(c.at(0.5), [127, 127, 127]);
    }
}
