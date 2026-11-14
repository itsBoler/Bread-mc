//! GPU-side PBR material resources.
//!
//! Layer split:
//!
//! - `bread-resources` parses texture-set JSON, validates references, decodes
//!   layers into `LoadedTextureSet`s and builds MER/normal **data atlases**
//!   that share the albedo atlas's UV rects (`build_data_atlas`).
//! - this module owns the two GPU data textures the PBR shaders sample.
//!   Albedo continues to travel through the existing sRGB atlas; no second
//!   albedo texture is created.
//!
//! Textures are data, not colour: both use `Rgba8Unorm` (no sRGB decode).
//! Only one texture per layer is uploaded regardless of how many texture
//! sets contributed to the atlas, so there are no duplicate per-set uploads.
//!
//! Shader status: the `pbr-opaque`/`pbr-cutout` pipelines sample MER
//! (metalness/emissive/roughness) and normal channels. Classic pipelines
//! ignore them. This is a BREAD-defined BRDF, **not** Bedrock PBR parity:
//! no IBL, shadows, subsurface or heightmap.

use bread_resources::AtlasImage;

use crate::error::RenderError;
use crate::renderer::RendererCore;
use crate::texture::Texture2D;

/// Neutral MER: metalness 0, emissive 0, roughness 255, subsurface 0.
pub const NEUTRAL_MER: [u8; 4] = [0, 0, 255, 0];
/// Neutral tangent-space normal: flat +Z.
pub const NEUTRAL_NORMAL: [u8; 4] = [128, 128, 255, 255];

/// GPU data textures consumed by the PBR shading path.
pub struct MaterialResources {
    pub mer: Texture2D,
    pub normal: Texture2D,
}

impl MaterialResources {
    /// Upload the MER/normal data atlases, or neutral 1×1 textures when a
    /// layer is absent (all PBR blocks then shade as matte dielectrics with
    /// flat normals).
    pub fn new(
        core: &RendererCore,
        mer_atlas: Option<&AtlasImage>,
        normal_atlas: Option<&AtlasImage>,
    ) -> Result<Self, RenderError> {
        let mer = match mer_atlas {
            Some(atlas) => {
                Texture2D::from_atlas_linear(&core.device, &core.queue, "bread-mer-atlas", atlas)?
            }
            None => Texture2D::from_cpu_image(
                &core.device,
                &core.queue,
                "bread-neutral-mer",
                &bread_resources::CpuImage {
                    width: 1,
                    height: 1,
                    pixels: NEUTRAL_MER.to_vec(),
                },
            )?,
        };
        let normal = match normal_atlas {
            Some(atlas) => Texture2D::from_atlas_linear(
                &core.device,
                &core.queue,
                "bread-normal-atlas",
                atlas,
            )?,
            None => Texture2D::from_cpu_image(
                &core.device,
                &core.queue,
                "bread-neutral-normal",
                &bread_resources::CpuImage {
                    width: 1,
                    height: 1,
                    pixels: NEUTRAL_NORMAL.to_vec(),
                },
            )?,
        };
        Ok(Self { mer, normal })
    }

    /// Whether the shading pipelines sample these textures. The PBR pipelines
    /// do; classic materials do not.
    pub fn shader_samples_pbr(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_values_match_the_documented_channel_semantics() {
        assert_eq!(
            NEUTRAL_MER,
            [0, 0, 255, 0],
            "no metal, no emission, fully rough"
        );
        assert_eq!(NEUTRAL_NORMAL, [128, 128, 255, 255], "flat tangent normal");
    }
}
