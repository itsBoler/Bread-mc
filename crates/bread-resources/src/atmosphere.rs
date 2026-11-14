//! Official Bedrock atmosphere definitions (`resource_pack/atmospherics/*.json`).
//!
//! Evidence: 17 `minecraft:atmosphere_settings` documents in the samples.
//! All carry keyframed `sky_zenith_color` and `sky_horizon_color`; horizon
//! blend stops, rayleigh strength, sun/moon mie strength and sun-glare shape
//! are also present. These feed Bedrock's atmospheric scattering model, whose
//! exact equations are UNKNOWN.
//!
//! This module parses the documented **resource data** only. BREAD's sky
//! renderer consumes its own normalized zenith/horizon/sun-glow values and
//! does not claim to reproduce Bedrock scattering.

use serde_json::Value;

use crate::error::ResourceError;
use crate::lighting::{
    KeyframedColor, KeyframedScalar, parse_keyframed_color, parse_keyframed_scalar,
};

/// Parsed official atmosphere settings.
#[derive(Clone, Debug, PartialEq)]
pub struct AtmosphereSettings {
    pub identifier: String,
    pub zenith_color: KeyframedColor,
    pub horizon_color: KeyframedColor,
    pub horizon_min: Option<KeyframedScalar>,
    pub horizon_start: Option<KeyframedScalar>,
    pub horizon_mie_start: Option<KeyframedScalar>,
    pub horizon_max: Option<KeyframedScalar>,
    pub rayleigh_strength: Option<KeyframedScalar>,
    pub sun_mie_strength: Option<KeyframedScalar>,
    pub moon_mie_strength: Option<KeyframedScalar>,
    pub sun_glare_shape: Option<KeyframedScalar>,
}

/// Parse an official atmospherics document.
pub fn parse_atmosphere_settings(
    src: &str,
    path: &str,
) -> Result<AtmosphereSettings, ResourceError> {
    let v = crate::jsonc::parse_jsonc(src, path)?;
    let a = v
        .get("minecraft:atmosphere_settings")
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "minecraft:atmosphere_settings",
        })?;
    let identifier = a
        .get("description")
        .and_then(|d| d.get("identifier"))
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "description.identifier",
        })?
        .to_owned();
    let required_color = |field: &str| -> Result<KeyframedColor, ResourceError> {
        a.get(field)
            .map(|v| parse_keyframed_color(v, path, field))
            .transpose()?
            .ok_or(ResourceError::MissingField {
                path: path.into(),
                field: leak_field(field),
            })
    };
    let optional_scalar = |field: &str| -> Result<Option<KeyframedScalar>, ResourceError> {
        a.get(field).map(parse_keyframed_scalar).transpose()
    };
    let blend = a.get("horizon_blend_stops");
    let blend_scalar = |field: &str| -> Result<Option<KeyframedScalar>, ResourceError> {
        blend
            .and_then(|b| b.get(field))
            .map(parse_keyframed_scalar)
            .transpose()
    };

    Ok(AtmosphereSettings {
        identifier,
        zenith_color: required_color("sky_zenith_color")?,
        horizon_color: required_color("sky_horizon_color")?,
        horizon_min: blend_scalar("min")?,
        horizon_start: blend_scalar("start")?,
        horizon_mie_start: blend_scalar("mie_start")?,
        horizon_max: blend_scalar("max")?,
        rayleigh_strength: optional_scalar("rayleigh_strength")?,
        sun_mie_strength: optional_scalar("sun_mie_strength")?,
        moon_mie_strength: optional_scalar("moon_mie_strength")?,
        sun_glare_shape: optional_scalar("sun_glare_shape")?,
    })
}

fn leak_field(field: &str) -> &'static str {
    match field {
        "sky_zenith_color" => "sky_zenith_color",
        "sky_horizon_color" => "sky_horizon_color",
        _ => "atmosphere",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ATMOSPHERE: &str = r#"{
        "format_version": "1.21.40",
        "minecraft:atmosphere_settings": {
            "description": { "identifier": "minecraft:default_atmospherics" },
            "sky_zenith_color": { "0.0": [103, 130, 170], "0.5": [40, 40, 40] },
            "sky_horizon_color": { "0.0": [183, 189, 198], "1.0": [83, 117, 157] },
            "horizon_blend_stops": {
                "min": { "0.0": 0.0 },
                "start": { "0.0": 0.8 },
                "mie_start": { "0.0": 0.5 },
                "max": { "0.0": 0.25 }
            },
            "rayleigh_strength": { "0.0": 10.0 },
            "sun_mie_strength": { "0.0": 0.0 },
            "sun_glare_shape": { "0.0": 0.0 }
        }
    }"#;

    #[test]
    fn parses_documented_atmosphere_fields() {
        let a = parse_atmosphere_settings(ATMOSPHERE, "atmos.json").unwrap();
        assert_eq!(a.identifier, "minecraft:default_atmospherics");
        assert_eq!(a.zenith_color.at(0.0), [103, 130, 170]);
        assert_eq!(a.horizon_color.at(1.0), [83, 117, 157]);
        assert_eq!(a.horizon_start.as_ref().unwrap().at(0.0), 0.8);
        assert_eq!(a.rayleigh_strength.as_ref().unwrap().at(0.0), 10.0);
    }

    #[test]
    fn missing_colours_are_errors() {
        let src = ATMOSPHERE.replace(
            "\"sky_zenith_color\": { \"0.0\": [103, 130, 170], \"0.5\": [40, 40, 40] },",
            "",
        );
        assert!(parse_atmosphere_settings(&src, "atmos.json").is_err());
    }
}
