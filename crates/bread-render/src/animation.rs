//! Deterministic block-texture animation.
//!
//! The atlas builder slices animated strips into frame slots (`base#0..N-1`).
//! Mesh UVs point at `base#0` (base-tile fallback), so animation is performed
//! by updating the **frame-0 slot pixels** on the GPU from the current frame's
//! atlas slot. No vertex attribute, shader or pipeline changes are needed, and
//! no mesh rebuild is performed.
//!
//! Only changed frames upload. Each update writes the tile's pixels at every
//! mip level, so distant sampling stays consistent. All frame source pixels are
//! captured from the CPU atlas at catalog build time; the full atlas is not
//! retained.
//!
//! Timing is an explicit tick value supplied by the caller. Headless tests use
//! fixed ticks; the Android render loop advances a visual 20 Hz clock. This is
//! visual animation, not authoritative simulation state.

use bread_resources::{AtlasImage, FlipbookLibrary, TileRect};

use crate::error::RenderError;
use crate::renderer::RendererCore;
use crate::texture::Texture2D;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MipRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[derive(Clone, Debug)]
struct MipPixels {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
struct AnimationClip {
    base_tile: String,
    ticks_per_frame: u32,
    frames: Vec<Vec<MipPixels>>,
    base_rects: Vec<MipRect>,
    current: usize,
}

/// CPU-side animation data captured from the atlas. Built once at startup.
#[derive(Clone, Debug, Default)]
pub struct AnimationCatalog {
    clips: Vec<AnimationClip>,
}

impl AnimationCatalog {
    /// Build clips for every flipbook entry whose atlas tile has >1 frame.
    /// Invalid/deferred entries (bad frame index, multi-variant) are skipped;
    /// the caller can inspect `len`/`base_tiles` for diagnostics.
    pub fn from_flipbooks(atlas: &AtlasImage, flipbooks: &FlipbookLibrary) -> Self {
        let mut clips = Vec::new();
        for entry in flipbooks.entries() {
            let frame_slots = atlas.frame_rects(&entry.atlas_tile);
            if frame_slots.len() <= 1 {
                continue;
            }
            // Multi-variant tiles share one atlas tile name; animating the
            // shared slot is ambiguous, so defer them.
            if entry.atlas_index.is_some() || entry.atlas_tile_variant.is_some() {
                continue;
            }
            let order: Vec<usize> = entry
                .frames
                .clone()
                .unwrap_or_else(|| (0..frame_slots.len()).collect());
            if order.is_empty() || order.iter().any(|i| *i >= frame_slots.len()) {
                continue;
            }
            let base_rect = frame_slots[0].1;
            let base_rects: Vec<MipRect> = (0..atlas.levels.len())
                .map(|level| mip_rect(base_rect, level as u32))
                .collect();
            let mut frames = Vec::with_capacity(order.len());
            let mut valid = true;
            for &frame_index in &order {
                let src = frame_slots[frame_index].1;
                let mut mips = Vec::with_capacity(atlas.levels.len());
                for (level, (aw, ah, pixels)) in atlas.levels.iter().enumerate() {
                    let src_rect = mip_rect(src, level as u32);
                    let dst_rect = base_rects[level];
                    if src_rect.width != dst_rect.width
                        || src_rect.height != dst_rect.height
                        || src_rect.x + src_rect.width > *aw
                        || src_rect.y + src_rect.height > *ah
                    {
                        valid = false;
                        break;
                    }
                    let mut out =
                        Vec::with_capacity((src_rect.width * src_rect.height * 4) as usize);
                    for row in 0..src_rect.height {
                        let start = (((src_rect.y + row) * *aw + src_rect.x) * 4) as usize;
                        out.extend_from_slice(
                            &pixels[start..start + (src_rect.width * 4) as usize],
                        );
                    }
                    mips.push(MipPixels {
                        width: src_rect.width,
                        height: src_rect.height,
                        pixels: out,
                    });
                }
                if !valid {
                    break;
                }
                frames.push(mips);
            }
            if !valid || frames.len() < 2 {
                continue;
            }
            clips.push(AnimationClip {
                base_tile: entry.atlas_tile.clone(),
                ticks_per_frame: entry.ticks_per_frame.max(1),
                frames,
                base_rects,
                current: 0,
            });
        }
        Self { clips }
    }

    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    pub fn base_tiles(&self) -> impl Iterator<Item = &str> {
        self.clips.iter().map(|c| c.base_tile.as_str())
    }

    /// Frame index selected at `tick` for a clip (tests/diagnostics).
    pub fn frame_at(&self, base_tile: &str, tick: u64) -> Option<usize> {
        let clip = self.clips.iter().find(|c| c.base_tile == base_tile)?;
        Some(((tick / clip.ticks_per_frame as u64) as usize) % clip.frames.len())
    }
}

/// GPU-side animator owning per-clip current frames.
#[derive(Default)]
pub struct AtlasAnimator {
    catalog: AnimationCatalog,
}

impl AtlasAnimator {
    pub fn new(catalog: AnimationCatalog) -> Self {
        Self { catalog }
    }

    pub fn len(&self) -> usize {
        self.catalog.len()
    }

    pub fn is_empty(&self) -> bool {
        self.catalog.is_empty()
    }

    /// Advance to `tick`, uploading only clips whose frame changed.
    /// Returns bytes written to the GPU atlas.
    pub fn advance_to_tick(
        &mut self,
        core: &RendererCore,
        texture: &mut Texture2D,
        tick: u64,
    ) -> Result<u64, RenderError> {
        let mut bytes = 0u64;
        for clip in self.catalog.clips.iter_mut() {
            let frame = ((tick / clip.ticks_per_frame as u64) as usize) % clip.frames.len();
            if frame == clip.current {
                continue;
            }
            if clip.base_rects.len() as u32 != texture.mip_levels {
                return Err(RenderError::Texture(format!(
                    "animation `{}` has {} mip levels but texture has {}",
                    clip.base_tile,
                    clip.base_rects.len(),
                    texture.mip_levels
                )));
            }
            for (level, dst) in clip.base_rects.iter().enumerate() {
                let src = &clip.frames[frame][level];
                core.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture.texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d {
                            x: dst.x,
                            y: dst.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &src.pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(src.width * 4),
                        rows_per_image: Some(src.height),
                    },
                    wgpu::Extent3d {
                        width: src.width,
                        height: src.height,
                        depth_or_array_layers: 1,
                    },
                );
                bytes += u64::from(src.width * src.height * 4);
            }
            clip.current = frame;
        }
        Ok(bytes)
    }
}

fn mip_rect(rect: TileRect, level: u32) -> MipRect {
    let shift = level.min(31);
    MipRect {
        x: rect.x >> shift,
        y: rect.y >> shift,
        width: (rect.width >> shift).max(1),
        height: (rect.height >> shift).max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(x: u32, y: u32, w: u32, h: u32) -> TileRect {
        TileRect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    #[test]
    fn mip_rects_halve_and_clamp() {
        let r = tile(4, 8, 16, 16);
        assert_eq!(
            mip_rect(r, 0),
            MipRect {
                x: 4,
                y: 8,
                width: 16,
                height: 16
            }
        );
        assert_eq!(
            mip_rect(r, 2),
            MipRect {
                x: 1,
                y: 2,
                width: 4,
                height: 4
            }
        );
        assert_eq!(
            mip_rect(r, 8),
            MipRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );
    }
}
