//! Official Bedrock fog definitions (`resource_pack/fogs/*.json`).
//!
//! Evidence:
//! - 80 `*_fog_setting.json` documents in the samples;
//! - categories observed: `air` (14), `water` (79), `weather` (13), `lava` (6),
//!   `lava_resistance` (6), `powder_snow` (1);
//! - each entry has `fog_start`, `fog_end`, `fog_color`, and
//!   `render_distance_type` (`fixed` or `render`);
//! - `transition_fog` appears on water fog and carries an `init_fog` plus
//!   timing percentages.
//!
//! **Semantics:** `render_distance_type: "fixed"` values are world-space
//! distances; `"render"` values are fractions of render distance. This is
//! **COMMUNITY_DOCUMENTED/INFERRED** from the assets (e.g. air fixed 10→96 vs
//! render 0.92→1.0); the official Fogs page does not spell out the units.
//! Transition timing is parsed but not rendered.
//!
//! BREAD's own renderer fog is normalized in `WorldLighting`; no automatic
//! conversion from these definitions is implemented.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::colormap::Rgb;
use crate::error::ResourceError;

/// Meaning of the distance values, from `render_distance_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogRenderDistance {
    /// World-space distance.
    Fixed,
    /// Fraction of the current render distance.
    Render,
}

/// One distance category (air/water/weather/...).
#[derive(Clone, Debug, PartialEq)]
pub struct FogDistance {
    pub start: f32,
    pub end: f32,
    pub color: Rgb,
    pub render_distance_type: FogRenderDistance,
    /// Water-style transition block (parsed, not rendered).
    pub transition: Option<FogTransition>,
}

/// `transition_fog` (timing fields are seconds/percent).
#[derive(Clone, Debug, PartialEq)]
pub struct FogTransition {
    pub init_fog: Option<Box<FogDistance>>,
    pub min_percent: Option<f32>,
    pub mid_seconds: Option<f32>,
    pub mid_percent: Option<f32>,
    pub max_seconds: Option<f32>,
}

/// A parsed fog definition.
#[derive(Clone, Debug, PartialEq)]
pub struct FogDefinition {
    pub identifier: String,
    pub distances: BTreeMap<String, FogDistance>,
}

/// Parse an official fog document.
pub fn parse_fog_definition(src: &str, path: &str) -> Result<FogDefinition, ResourceError> {
    let v = crate::jsonc::parse_jsonc(src, path)?;
    let fog = v
        .get("minecraft:fog_settings")
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "minecraft:fog_settings",
        })?;
    let identifier = fog
        .get("description")
        .and_then(|d| d.get("identifier"))
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "description.identifier",
        })?
        .to_owned();
    let distance =
        fog.get("distance")
            .and_then(Value::as_object)
            .ok_or(ResourceError::MissingField {
                path: path.into(),
                field: "distance",
            })?;
    if distance.is_empty() {
        return Err(ResourceError::InvalidValue {
            path: path.into(),
            field: "distance".into(),
            value: "empty".into(),
        });
    }
    let mut distances = BTreeMap::new();
    for (category, value) in distance {
        let d = parse_distance(value, path, category)?;
        distances.insert(category.clone(), d);
    }
    Ok(FogDefinition {
        identifier,
        distances,
    })
}

fn parse_distance(v: &Value, path: &str, category: &str) -> Result<FogDistance, ResourceError> {
    let start = number(v, path, category, "fog_start")?;
    let end = number(v, path, category, "fog_end")?;
    if !(start.is_finite() && end.is_finite()) || start < 0.0 || end < start {
        return Err(ResourceError::InvalidValue {
            path: path.into(),
            field: format!("distance.{category}"),
            value: format!("fog_start={start}, fog_end={end}"),
        });
    }
    let color = v
        .get("fog_color")
        .and_then(Value::as_str)
        .ok_or(ResourceError::MissingField {
            path: path.into(),
            field: "fog_color",
        })
        .and_then(|s| {
            Rgb::from_hex(s).map_err(|_| ResourceError::InvalidValue {
                path: path.into(),
                field: "fog_color".into(),
                value: s.to_owned(),
            })
        })?;
    let render_distance_type = match v
        .get("render_distance_type")
        .and_then(Value::as_str)
        .unwrap_or("fixed")
    {
        "fixed" => FogRenderDistance::Fixed,
        "render" => FogRenderDistance::Render,
        other => {
            return Err(ResourceError::InvalidValue {
                path: path.into(),
                field: "render_distance_type".into(),
                value: other.to_owned(),
            });
        }
    };
    let transition = v
        .get("transition_fog")
        .map(|t| -> Result<FogTransition, ResourceError> {
            Ok(FogTransition {
                init_fog: t
                    .get("init_fog")
                    .map(|i| parse_distance(i, path, category).map(Box::new))
                    .transpose()?,
                min_percent: t
                    .get("min_percent")
                    .and_then(Value::as_f64)
                    .map(|n| n as f32),
                mid_seconds: t
                    .get("mid_seconds")
                    .and_then(Value::as_f64)
                    .map(|n| n as f32),
                mid_percent: t
                    .get("mid_percent")
                    .and_then(Value::as_f64)
                    .map(|n| n as f32),
                max_seconds: t
                    .get("max_seconds")
                    .and_then(Value::as_f64)
                    .map(|n| n as f32),
            })
        })
        .transpose()?;
    if transition
        .as_ref()
        .and_then(|t| t.init_fog.as_ref())
        .is_some_and(|i| i.render_distance_type != render_distance_type)
    {
        return Err(ResourceError::InvalidValue {
            path: path.into(),
            field: "transition_fog.init_fog.render_distance_type".into(),
            value: "does not match parent distance type".into(),
        });
    }
    Ok(FogDistance {
        start,
        end,
        color,
        render_distance_type,
        transition,
    })
}

fn number(v: &Value, path: &str, category: &str, field: &str) -> Result<f32, ResourceError> {
    v.get(field)
        .and_then(Value::as_f64)
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
        .ok_or_else(|| ResourceError::MissingField {
            path: path.into(),
            field: leak_field(category, field),
        })
}

fn leak_field(category: &str, field: &str) -> &'static str {
    // Closed set of official fog categories/fields; leak once for the
    // `&'static str` error API.
    match (category, field) {
        ("air", "fog_start") => "distance.air.fog_start",
        ("air", "fog_end") => "distance.air.fog_end",
        ("water", "fog_start") => "distance.water.fog_start",
        ("water", "fog_end") => "distance.water.fog_end",
        ("weather", "fog_start") => "distance.weather.fog_start",
        ("weather", "fog_end") => "distance.weather.fog_end",
        _ => "distance.*.fog",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOG: &str = r##"{
        "format_version": "1.16.100",
        "minecraft:fog_settings": {
            "description": { "identifier": "minecraft:fog_plains" },
            "distance": {
                "air": {
                    "fog_start": 0.92,
                    "fog_end": 1.0,
                    "fog_color": "#ABD2FF",
                    "render_distance_type": "render"
                },
                "water": {
                    "fog_start": 0,
                    "fog_end": 60.0,
                    "fog_color": "#44AFF5",
                    "render_distance_type": "fixed",
                    "transition_fog": {
                        "init_fog": {
                            "fog_start": 0.0,
                            "fog_end": 0.01,
                            "fog_color": "#44AFF5",
                            "render_distance_type": "fixed"
                        },
                        "min_percent": 0.25,
                        "mid_seconds": 5,
                        "mid_percent": 0.6,
                        "max_seconds": 30
                    }
                }
            }
        }
    }"##;

    #[test]
    fn parses_air_and_water_distances() {
        let fog = parse_fog_definition(FOG, "fog.json").unwrap();
        assert_eq!(fog.identifier, "minecraft:fog_plains");
        let air = fog.distances.get("air").unwrap();
        assert_eq!(air.start, 0.92);
        assert_eq!(air.end, 1.0);
        assert_eq!(
            air.color,
            Rgb {
                r: 0xAB,
                g: 0xD2,
                b: 0xFF
            }
        );
        assert_eq!(air.render_distance_type, FogRenderDistance::Render);
        assert!(air.transition.is_none());
        let water = fog.distances.get("water").unwrap();
        let transition = water.transition.as_ref().unwrap();
        assert_eq!(transition.mid_seconds, Some(5.0));
        assert!(transition.init_fog.is_some());
    }

    #[test]
    fn rejects_inverted_distances_and_unknown_types() {
        let inverted = FOG.replace("\"fog_start\": 0.92", "\"fog_start\": 2.0");
        assert!(parse_fog_definition(&inverted, "fog.json").is_err());
        let unknown = FOG.replace("\"fixed\"", "\"mystery\"");
        assert!(parse_fog_definition(&unknown, "fog.json").is_err());
    }
}
