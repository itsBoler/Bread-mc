//! GPU-side material resources for PBR texture sets.
//!
//! Layer split (deliberate, to keep CPU work and GPU ownership apart):
//!
//! - `bread-resources` parses texture-set JSON, validates references and
//!   decodes pixels into [`LoadedTextureSet`] (CPU memory).
//! - this module uploads the *data* layers (MER, normal, heightmap) to GPU
//!   textures and indexes them by content hash, so the same image referenced
//!   by several sets is uploaded once.
//! - the classic colour layer keeps travelling through the existing atlas;
//!   no second albedo texture is created.
//!
//! **Shader status: parsed + uploaded, not sampled.** The opaque/cutout
//! pipelines still sample only the atlas and bind only the camera and atlas
//! bind groups. [`MaterialResources::shader_samples_pbr`] reports `false`, and
//! nothing in this module recompiles a shader or creates a new pipeline.
//! Full PBR shading (metalness/roughness/emissive/normals) is a later slice
//! and must not be claimed until the shader behavior is implemented and
//! visually validated.
//!
//! Data textures use [`wgpu::TextureFormat::Rgba8Unorm`] — PBR channels are
//! data, not colour, and must not be sRGB-decoded.

use std::collections::BTreeMap;

use bread_resources::{CpuImage, LoadedTextureSet};

use crate::error::RenderError;
use crate::renderer::RendererCore;
use crate::texture::Texture2D;

/// Key of one uploaded data texture (content-addressed).
pub type TextureKey = String;

/// GPU textures belonging to one texture set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialTextureSet {
    /// Path of the source `*.texture_set.json`.
    pub source: String,
    /// Content key of the uploaded MER texture.
    pub mer: Option<TextureKey>,
    /// Content key of the uploaded normal map.
    pub normal: Option<TextureKey>,
    /// Content key of the uploaded heightmap.
    pub heightmap: Option<TextureKey>,
}

/// Result of uploading one texture set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaterialUploadStats {
    /// New GPU textures created by this call.
    pub uploaded: usize,
    /// Data textures already resident (content-identical) and reused.
    pub reused: usize,
}

/// GPU material resources. Owned by the platform layer alongside the
/// `RendererCore`; nothing here is reachable from the authoritative world.
#[derive(Default)]
pub struct MaterialResources {
    images: BTreeMap<TextureKey, Texture2D>,
    sets: BTreeMap<String, MaterialTextureSet>,
}

impl MaterialResources {
    pub fn new() -> Self {
        Self::default()
    }

    /// Upload one loaded texture set, reusing content-identical textures.
    ///
    /// `name` identifies the set (the platform's key, e.g. a texture path).
    /// Re-uploading the same `name` replaces its index entry but never
    /// duplicates an image whose content is already resident.
    pub fn upload_set(
        &mut self,
        core: &RendererCore,
        name: &str,
        set: &LoadedTextureSet,
    ) -> Result<MaterialUploadStats, RenderError> {
        let mut stats = MaterialUploadStats::default();
        let mut upload = |kind: &str, image: &CpuImage| -> Result<TextureKey, RenderError> {
            let key = content_key(kind, image);
            if self.images.contains_key(&key) {
                stats.reused += 1;
            } else {
                let label = format!("bread-{name}-{kind}");
                let texture = Texture2D::from_cpu_image(&core.device, &core.queue, &label, image)?;
                self.images.insert(key.clone(), texture);
                stats.uploaded += 1;
            }
            Ok(key)
        };

        let mer = set
            .mer
            .as_ref()
            .map(|image| upload("mer", image))
            .transpose()?;
        let normal = set
            .normal
            .as_ref()
            .map(|image| upload("normal", image))
            .transpose()?;
        let heightmap = set
            .heightmap
            .as_ref()
            .map(|image| upload("heightmap", image))
            .transpose()?;

        self.sets.insert(
            name.to_owned(),
            MaterialTextureSet {
                source: set.source.clone(),
                mer,
                normal,
                heightmap,
            },
        );
        Ok(stats)
    }

    pub fn set(&self, name: &str) -> Option<&MaterialTextureSet> {
        self.sets.get(name)
    }

    pub fn texture(&self, key: &str) -> Option<&Texture2D> {
        self.images.get(key)
    }

    /// Number of unique data textures resident on the GPU.
    pub fn image_count(&self) -> usize {
        self.images.len()
    }

    /// Number of indexed texture sets.
    pub fn set_count(&self) -> usize {
        self.sets.len()
    }

    /// Whether any shader samples the PBR data. Always `false` in this slice:
    /// the textures are resident but unused by the pipelines.
    pub fn shader_samples_pbr(&self) -> bool {
        false
    }
}

/// Deterministic content key (FNV-1a over dimensions and pixels) so that
/// identical images are uploaded once regardless of which set references
/// them. Crates like `blake3` are unnecessary for a resident-set lookup.
fn content_key(kind: &str, image: &CpuImage) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for byte in image.width.to_le_bytes() {
        feed(byte);
    }
    for byte in image.height.to_le_bytes() {
        feed(byte);
    }
    for &byte in &image.pixels {
        feed(byte);
    }
    format!("{kind}:{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(seed: u8) -> CpuImage {
        CpuImage {
            width: 2,
            height: 2,
            pixels: [seed, seed.wrapping_add(1), 0, 255].repeat(4),
        }
    }

    #[test]
    fn content_keys_are_stable_and_content_addressed() {
        let a = content_key("mer", &image(1));
        let b = content_key("mer", &image(1));
        let c = content_key("mer", &image(2));
        let normal = content_key("normal", &image(1));
        assert_eq!(a, b, "same content -> same key");
        assert_ne!(a, c, "different content -> different key");
        assert_ne!(a, normal, "kinds never alias");
        assert!(a.starts_with("mer:"));
    }

    #[test]
    fn dimensions_are_part_of_the_key() {
        let mut tall = image(7);
        tall.height = 4;
        tall.pixels = vec![7; 2 * 4 * 4];
        let mut wide = image(7);
        wide.width = 4;
        wide.pixels = vec![7; 4 * 2 * 4];
        assert_ne!(content_key("mer", &tall), content_key("mer", &wide));
    }
}
