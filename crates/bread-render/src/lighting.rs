//! World-lighting representation and GPU uniform.
//!
//! Lighting is data: [`WorldLighting`] lives outside material definitions and
//! shader code. The shader receives it through one uniform block; changing
//! lighting never creates a shader variant or recompiles a pipeline.
//!
//! BREAD's normalized values are **not** Bedrock lux. The official lighting
//! documents are parsed separately in `bread-resources::lighting`; no
//! documented lux → renderer conversion exists, so none is invented. The
//! BREAD fields that *do* follow official semantics are:
//! - `sky_intensity`: scales the indirect diffuse/specular terms (official
//!   range 0.1–1.0);
//! - `emissive_desaturation`: desaturates albedo for emissive colour
//!   (official range 0–1).
//!
//! Directional direction, normalized intensities, ambient-specular stand-in
//! and the emissive multiplier are BREAD-defined. Day/night cycles can map
//! time-of-day keyframes onto [`WorldLighting`] later without touching
//! materials or shaders.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use bread_resources::{FogSettings, SkySettings, WorldLightingSettings};

use crate::error::RenderError;

/// One directional light. `direction` points **towards** the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
}

/// Ambient/indirect illumination.
///
/// `color × intensity` drives diffuse ambient; `specular_color` is the
/// constant environment-specular stand-in (no IBL in this slice).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientLight {
    pub color: [f32; 3],
    pub intensity: f32,
    pub specular_color: [f32; 3],
}

/// Sky gradient + sun-glow configuration (linear RGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyLighting {
    /// Skip the sky pass entirely when false (benchmark/diagnostic).
    pub enabled: bool,
    pub zenith: [f32; 3],
    pub horizon: [f32; 3],
    pub sun_glow: [f32; 3],
    pub glow_intensity: f32,
    pub glow_power: f32,
}

/// Distance fog (linear RGB, world-unit distances).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogLighting {
    pub color: [f32; 3],
    pub start: f32,
    pub end: f32,
    /// BREAD-defined strength multiplier (0 = off, 1 = full range).
    pub density: f32,
}

/// Complete world lighting/environment for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldLighting {
    pub sun: DirectionalLight,
    pub ambient: AmbientLight,
    /// Official `sky.intensity` semantics (0.1–1.0): scales indirect terms.
    pub sky_intensity: f32,
    /// BREAD-defined emissive multiplier.
    pub emissive_strength: f32,
    /// Official `emissive.desaturation` semantics (0–1).
    pub emissive_desaturation: f32,
    /// BREAD-defined sky-light intensity (1.0 = full). Modulates the sky-light
    /// vertex channel; a future day/night cycle can vary this without touching
    /// propagation or world ownership.
    pub skylight_intensity: f32,
    pub sky: SkyLighting,
    pub fog: FogLighting,
}

impl Default for WorldLighting {
    fn default() -> Self {
        // BREAD reference lighting (matches the validated Phase 5 slice-2
        // look; not a Bedrock lighting reproduction).
        Self {
            sun: DirectionalLight {
                direction: Vec3::new(0.4397, 0.8305, 0.3420).normalize(),
                color: [1.05, 1.02, 0.98],
                intensity: 1.0,
            },
            ambient: AmbientLight {
                color: [1.0, 1.0, 1.0],
                intensity: 0.28,
                specular_color: [0.16, 0.18, 0.22],
            },
            sky_intensity: 1.0,
            emissive_strength: 2.5,
            emissive_desaturation: 0.0,
            skylight_intensity: 1.0,
            sky: SkyLighting {
                enabled: true,
                zenith: srgb_to_linear([0x5B, 0x87, 0xC8]),
                horizon: srgb_to_linear([0xBF, 0xD7, 0xF0]),
                sun_glow: srgb_to_linear([0xFF, 0xF2, 0xD0]),
                glow_intensity: 0.35,
                glow_power: 48.0,
            },
            fog: FogLighting {
                color: srgb_to_linear([0xBF, 0xD7, 0xF0]),
                start: 28.0,
                end: 96.0,
                density: 0.55,
            },
        }
    }
}

/// sRGB byte → linear float (sky/fog resource colours are authored as sRGB).
fn srgb_to_linear(c: [u8; 3]) -> [f32; 3] {
    let f = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2])]
}

fn sky_from(settings: &SkySettings) -> SkyLighting {
    SkyLighting {
        enabled: settings.enabled,
        zenith: srgb_to_linear([
            settings.zenith_color.r,
            settings.zenith_color.g,
            settings.zenith_color.b,
        ]),
        horizon: srgb_to_linear([
            settings.horizon_color.r,
            settings.horizon_color.g,
            settings.horizon_color.b,
        ]),
        sun_glow: srgb_to_linear([
            settings.sun_glow_color.r,
            settings.sun_glow_color.g,
            settings.sun_glow_color.b,
        ]),
        glow_intensity: settings.sun_glow_intensity,
        glow_power: settings.sun_glow_power,
    }
}

fn fog_from(settings: &FogSettings) -> FogLighting {
    FogLighting {
        color: srgb_to_linear([settings.color.r, settings.color.g, settings.color.b]),
        start: settings.start,
        end: settings.end,
        density: settings.density,
    }
}

impl WorldLighting {
    /// Validate and normalize engine-facing settings.
    pub fn from_settings(settings: &WorldLightingSettings) -> Result<Self, RenderError> {
        let direction = Vec3::from_array(settings.sun_direction);
        if !direction.is_finite() || direction.length_squared() < 1e-8 {
            return Err(RenderError::Lighting(format!(
                "sun direction is degenerate: {:?}",
                settings.sun_direction
            )));
        }
        for (name, color) in [
            ("sun.color", settings.sun_color),
            ("ambient.color", settings.ambient_color),
            ("ambient.specular_color", settings.ambient_specular_color),
        ] {
            if color.iter().any(|c| !c.is_finite() || *c < 0.0) {
                return Err(RenderError::Lighting(format!(
                    "{name} must be finite and non-negative: {color:?}"
                )));
            }
        }
        for (name, value) in [
            ("sun.intensity", settings.sun_intensity),
            ("ambient.intensity", settings.ambient_intensity),
            ("emissive_strength", settings.emissive_strength),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(RenderError::Lighting(format!(
                    "{name} must be finite and non-negative: {value}"
                )));
            }
        }
        if !(0.1..=1.0).contains(&settings.sky_intensity) {
            return Err(RenderError::Lighting(format!(
                "sky_intensity must be in 0.1..=1.0, got {}",
                settings.sky_intensity
            )));
        }
        if !(0.0..=1.0).contains(&settings.emissive_desaturation) {
            return Err(RenderError::Lighting(format!(
                "emissive_desaturation must be in 0.0..=1.0, got {}",
                settings.emissive_desaturation
            )));
        }
        if settings.sky.sun_glow_intensity < 0.0
            || !(1.0..=256.0).contains(&settings.sky.sun_glow_power)
        {
            return Err(RenderError::Lighting(
                "sky glow intensity/power out of range".into(),
            ));
        }
        if settings.fog.start < 0.0
            || settings.fog.end < settings.fog.start
            || !(0.0..=1.0).contains(&settings.fog.density)
        {
            return Err(RenderError::Lighting(format!(
                "fog range/density invalid: {}..{}, density {}",
                settings.fog.start, settings.fog.end, settings.fog.density
            )));
        }
        Ok(Self {
            sun: DirectionalLight {
                direction: direction.normalize(),
                color: settings.sun_color,
                intensity: settings.sun_intensity,
            },
            ambient: AmbientLight {
                color: settings.ambient_color,
                intensity: settings.ambient_intensity,
                specular_color: settings.ambient_specular_color,
            },
            sky_intensity: settings.sky_intensity,
            emissive_strength: settings.emissive_strength,
            emissive_desaturation: settings.emissive_desaturation,
            skylight_intensity: 1.0,
            sky: sky_from(&settings.sky),
            fog: fog_from(&settings.fog),
        })
    }

    /// Pack for the shader's `Lighting` uniform block.
    pub fn to_uniform(self) -> LightingUniform {
        LightingUniform {
            sun_direction: [
                self.sun.direction.x,
                self.sun.direction.y,
                self.sun.direction.z,
                self.sun.intensity,
            ],
            sun_color: [self.sun.color[0], self.sun.color[1], self.sun.color[2], 0.0],
            ambient: [
                self.ambient.color[0],
                self.ambient.color[1],
                self.ambient.color[2],
                self.ambient.intensity,
            ],
            ambient_specular: [
                self.ambient.specular_color[0],
                self.ambient.specular_color[1],
                self.ambient.specular_color[2],
                self.sky_intensity,
            ],
            emissive: [
                self.emissive_strength,
                self.emissive_desaturation,
                self.skylight_intensity,
                0.0,
            ],
            sky_zenith: [
                self.sky.zenith[0],
                self.sky.zenith[1],
                self.sky.zenith[2],
                self.sky.glow_intensity,
            ],
            sky_horizon: [
                self.sky.horizon[0],
                self.sky.horizon[1],
                self.sky.horizon[2],
                // Precomputed cut-off below which glow is < 1e-4 (0 after
                // 8-bit output). Lets the shader skip the expensive pow for
                // most sky pixels without changing the image.
                if self.sky.glow_intensity > 0.0 {
                    ((1e-4 / self.sky.glow_intensity).ln() / self.sky.glow_power).exp()
                } else {
                    1.0
                },
            ],
            sky_sun_glow: [
                self.sky.sun_glow[0],
                self.sky.sun_glow[1],
                self.sky.sun_glow[2],
                self.sky.glow_power,
            ],
            fog_color: [
                self.fog.color[0],
                self.fog.color[1],
                self.fog.color[2],
                self.fog.density,
            ],
            fog_params: [self.fog.start, self.fog.end, 0.0, 0.0],
        }
    }
}

impl WorldLighting {
    /// Set the sky-light intensity, clamped to the supported range `0.0..=1.0`.
    /// Non-finite input (NaN/±inf) falls back to `1.0`. This is a rendering/
    /// environment parameter only — it never alters block light, propagation, or
    /// world blocks. A future day/night cycle varies this field.
    pub fn set_skylight_intensity(&mut self, value: f32) {
        self.skylight_intensity = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }
}

/// GPU layout. Ten `vec4` rows (160 bytes), matching WGSL `Lighting`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LightingUniform {
    /// xyz = direction towards light, w = intensity.
    pub sun_direction: [f32; 4],
    /// rgb = sun colour.
    pub sun_color: [f32; 4],
    /// rgb = ambient colour, w = ambient intensity.
    pub ambient: [f32; 4],
    /// rgb = ambient-specular colour, w = sky intensity.
    pub ambient_specular: [f32; 4],
    /// x = emissive strength, y = emissive desaturation.
    pub emissive: [f32; 4],
    /// rgb = sky zenith (linear), w = sun-glow intensity.
    pub sky_zenith: [f32; 4],
    /// rgb = sky horizon (linear).
    pub sky_horizon: [f32; 4],
    /// rgb = sun-glow colour, w = glow power.
    pub sky_sun_glow: [f32; 4],
    /// rgb = fog colour (linear), w = density.
    pub fog_color: [f32; 4],
    /// x = fog start, y = fog end (world units).
    pub fog_params: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> WorldLightingSettings {
        WorldLightingSettings {
            sun_direction: [0.0, 2.0, 0.0],
            sun_color: [1.0, 0.95, 0.9],
            sun_intensity: 1.2,
            ambient_color: [0.9, 0.95, 1.0],
            ambient_intensity: 0.3,
            ambient_specular_color: [0.1, 0.12, 0.16],
            sky_intensity: 0.8,
            emissive_strength: 2.0,
            emissive_desaturation: 0.25,
            sky: SkySettings {
                enabled: true,
                zenith_color: bread_resources::Rgb {
                    r: 0x5B,
                    g: 0x87,
                    b: 0xC8,
                },
                horizon_color: bread_resources::Rgb {
                    r: 0xBF,
                    g: 0xD7,
                    b: 0xF0,
                },
                sun_glow_color: bread_resources::Rgb {
                    r: 0xFF,
                    g: 0xF2,
                    b: 0xD0,
                },
                sun_glow_intensity: 0.35,
                sun_glow_power: 48.0,
            },
            fog: FogSettings {
                color: bread_resources::Rgb {
                    r: 0xBF,
                    g: 0xD7,
                    b: 0xF0,
                },
                start: 4.0,
                end: 24.0,
                density: 0.5,
            },
        }
    }

    #[test]
    fn settings_are_validated_and_direction_normalized() {
        let l = WorldLighting::from_settings(&settings()).unwrap();
        assert!((l.sun.direction.length() - 1.0).abs() < 1e-6);
        assert!((l.sun.direction.y - 1.0).abs() < 1e-6);
        assert_eq!(l.sky_intensity, 0.8);
        assert_eq!(l.emissive_desaturation, 0.25);

        let mut bad = settings();
        bad.sun_direction = [0.0, 0.0, 0.0];
        assert!(WorldLighting::from_settings(&bad).is_err());
        bad = settings();
        bad.sun_intensity = -1.0;
        assert!(WorldLighting::from_settings(&bad).is_err());
        bad = settings();
        bad.sky_intensity = 0.0;
        assert!(WorldLighting::from_settings(&bad).is_err());
        bad.emissive_desaturation = 1.5;
        assert!(WorldLighting::from_settings(&bad).is_err());
    }

    #[test]
    fn uniform_packs_all_fields() {
        let l = WorldLighting::from_settings(&settings()).unwrap();
        let u = l.to_uniform();
        assert_eq!(u.sun_direction[1], 1.0);
        assert_eq!(u.sun_direction[3], 1.2);
        assert_eq!(u.sun_color, [1.0, 0.95, 0.9, 0.0]);
        assert_eq!(u.ambient[3], 0.3);
        assert_eq!(u.ambient_specular[3], 0.8);
        assert_eq!(u.emissive[0], 2.0);
        assert_eq!(u.emissive[1], 0.25);
        assert_eq!(u.sky_zenith[3], 0.35);
        assert_eq!(u.sky_sun_glow[3], 48.0);
        assert_eq!(u.fog_color[3], 0.5);
        assert_eq!(u.fog_params[0], 4.0);
        assert_eq!(u.fog_params[1], 24.0);
        assert_eq!(size_of::<LightingUniform>(), 160, "ten vec4 rows");
    }

    #[test]
    fn default_lighting_matches_the_validated_reference_look() {
        let l = WorldLighting::default();
        assert_eq!(l.sun.color, [1.05, 1.02, 0.98]);
        assert_eq!(l.sun.intensity, 1.0);
        assert_eq!(l.ambient.intensity, 0.28);
        assert_eq!(l.ambient.specular_color, [0.16, 0.18, 0.22]);
        assert_eq!(l.sky_intensity, 1.0);
        assert_eq!(l.emissive_strength, 2.5);
        assert_eq!(l.emissive_desaturation, 0.0);
    }
}

#[cfg(test)]
mod skylight_intensity_tests {
    use super::*;

    #[test]
    fn set_skylight_intensity_clamps_and_handles_non_finite() {
        let mut l = WorldLighting::default();
        l.set_skylight_intensity(0.5);
        assert_eq!(l.skylight_intensity, 0.5);
        l.set_skylight_intensity(2.0);
        assert_eq!(l.skylight_intensity, 1.0);
        l.set_skylight_intensity(-1.0);
        assert_eq!(l.skylight_intensity, 0.0);
        l.set_skylight_intensity(f32::NAN);
        assert_eq!(l.skylight_intensity, 1.0);
        l.set_skylight_intensity(f32::INFINITY);
        assert_eq!(l.skylight_intensity, 1.0);
    }
}
