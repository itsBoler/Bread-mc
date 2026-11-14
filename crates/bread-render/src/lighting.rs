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

use bread_resources::WorldLightingSettings;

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

/// Complete world lighting for one frame.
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
        }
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
            emissive: [self.emissive_strength, self.emissive_desaturation, 0.0, 0.0],
        }
    }
}

/// GPU layout. Five `vec4` rows (80 bytes), matching WGSL `Lighting`.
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
        assert_eq!(size_of::<LightingUniform>(), 80, "five vec4 rows");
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
