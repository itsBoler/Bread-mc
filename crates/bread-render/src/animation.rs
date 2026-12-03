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

use std::time::{Duration, Instant};

use bread_resources::{AtlasImage, FlipbookLibrary, TileRect};

use crate::error::RenderError;
use crate::renderer::RendererCore;
use crate::texture::Texture2D;

/// Dedicated visual animation clock.
///
/// This is *not* authoritative simulation time: it only chooses which texture
/// frame is visible. It advances at a fixed rate independent of render frame
/// rate. A single long stall (app suspended, debugger break, slow frame) is
/// clamped instead of being replayed as a catch-up burst; elapsed time is
/// discarded on pause/resume via [`VisualTickClock::discard_pending`].
#[derive(Clone, Debug)]
pub struct VisualTickClock {
    tick_duration: Duration,
    max_catch_up: Duration,
    tick: u64,
    accum: Duration,
}

impl VisualTickClock {
    /// Default stall clamp: at most 250 ms of animation time is replayed.
    pub const DEFAULT_MAX_CATCH_UP: Duration = Duration::from_millis(250);

    /// Create a clock at `hz` ticks per second (20 Hz = Bedrock's tick rate).
    pub fn new(hz: u32) -> Self {
        Self::with_max_catch_up(hz, Self::DEFAULT_MAX_CATCH_UP)
    }

    /// Create a clock with an explicit stall clamp (for deterministic tests).
    pub fn with_max_catch_up(hz: u32, max_catch_up: Duration) -> Self {
        assert!(hz > 0, "animation tick rate must be non-zero");
        assert!(
            !max_catch_up.is_zero(),
            "animation stall clamp must be non-zero"
        );
        Self {
            tick_duration: Duration::from_secs_f64(1.0 / f64::from(hz)),
            max_catch_up,
            tick: 0,
            accum: Duration::ZERO,
        }
    }

    /// Add elapsed real time and return how many whole ticks elapsed.
    ///
    /// Time beyond `max_catch_up` is dropped: a 10 s suspension advances the
    /// animation by at most the clamp, never by 200 ticks at once.
    pub fn advance(&mut self, delta: Duration) -> u64 {
        self.accum += delta.min(self.max_catch_up);
        let ticks = (self.accum.as_nanos() / self.tick_duration.as_nanos()) as u64;
        if ticks > 0 {
            self.accum -= self.tick_duration * ticks as u32;
            self.tick += ticks;
        }
        ticks
    }

    /// Current visual tick (monotonic; unaffected by render FPS).
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Drop sub-tick pending time, e.g. while the activity is paused.
    pub fn discard_pending(&mut self) {
        self.accum = Duration::ZERO;
    }

    /// Restart at tick 0 (tests / scene reload).
    pub fn reset(&mut self) {
        self.tick = 0;
        self.accum = Duration::ZERO;
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DisplayState {
    frame: usize,
    step: u32,
}

#[derive(Clone, Debug)]
struct AnimationClip {
    base_tile: String,
    ticks_per_frame: u32,
    frames: Vec<Vec<MipPixels>>,
    base_rects: Vec<MipRect>,
    blend: bool,
    replicate: u32,
    current: DisplayState,
    needs_initial_upload: bool,
}

/// Why an entry in `flipbook_textures.json` was not turned into a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationSkipReason {
    /// A one-frame texture / one-frame explicit order has nothing to animate.
    Static,
    /// `atlas_tile` does not exist in the packed atlas.
    MissingTile,
    /// BREAD's atlas currently packs only the first declared texture variant.
    UnpackedVariant,
    /// An explicit `frames` index is outside the actual strip frame count.
    FrameOutOfRange,
    /// `replicate` is larger than the frame itself.
    ReplicateTooLarge,
    /// Another flipbook entry already animates this shared destination.
    DuplicateDestination,
    /// Captured frame size does not match the destination mip rect.
    InvalidFrameGeometry,
}

impl std::fmt::Display for AnimationSkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Static => "static/one-frame texture",
            Self::MissingTile => "atlas tile missing",
            Self::UnpackedVariant => "texture variant > 0 is not packed by BREAD",
            Self::FrameOutOfRange => "frame index outside the texture strip",
            Self::ReplicateTooLarge => "replicate factor larger than the frame",
            Self::DuplicateDestination => "shared destination already animated",
            Self::InvalidFrameGeometry => "frame geometry/mip mismatch",
        };
        f.write_str(text)
    }
}

/// Diagnostic record for a skipped flipbook entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedAnimation {
    pub atlas_tile: String,
    pub variant: u32,
    pub reason: AnimationSkipReason,
}

/// CPU-side animation data captured from the atlas. Built once at startup.
#[derive(Clone, Debug, Default)]
pub struct AnimationCatalog {
    clips: Vec<AnimationClip>,
    skipped: Vec<SkippedAnimation>,
    atlas_width: u32,
    atlas_height: u32,
}

impl AnimationCatalog {
    /// Build clips for every usable flipbook entry.
    ///
    /// Validation is explicit rather than approximate: static tiles, missing
    /// atlas tiles, unpacked variants, out-of-range frame indices and invalid
    /// replicate/geometry are recorded in [`AnimationCatalog::skipped`] and do
    /// not produce a clip.
    pub fn from_flipbooks(atlas: &AtlasImage, flipbooks: &FlipbookLibrary) -> Self {
        let mut clips = Vec::new();
        let mut skipped = Vec::new();
        // The atlas deduplicates identical texture paths, so two flipbook
        // entries naming the same source would write the same destination
        // pixels. Only the first declared animation may own it.
        let mut claimed_sources: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for entry in flipbooks.entries() {
            let variant = entry.variant_index();
            let mut skip = |reason| {
                skipped.push(SkippedAnimation {
                    atlas_tile: entry.atlas_tile.clone(),
                    variant,
                    reason,
                });
            };
            // The atlas builder packs only the first texture variant of a
            // terrain entry. Animating a higher variant would write the wrong
            // destination pixels.
            if variant != 0 {
                skip(AnimationSkipReason::UnpackedVariant);
                continue;
            }
            let frame_slots = atlas.frame_rects(&entry.atlas_tile);
            if frame_slots.is_empty() {
                skip(AnimationSkipReason::MissingTile);
                continue;
            }
            let order: Vec<usize> = entry
                .frames
                .clone()
                .unwrap_or_else(|| (0..frame_slots.len()).collect());
            // Validate explicit indices against the frame slots the atlas
            // actually produced from the texture dimensions before treating
            // a one-frame tile as static, so metadata errors stay visible.
            if order.iter().any(|index| *index >= frame_slots.len()) {
                skip(AnimationSkipReason::FrameOutOfRange);
                continue;
            }
            if frame_slots.len() <= 1 || order.len() < 2 {
                skip(AnimationSkipReason::Static);
                continue;
            }
            if !claimed_sources.insert(entry.flipbook_texture.clone()) {
                skip(AnimationSkipReason::DuplicateDestination);
                continue;
            }

            let base_rect = frame_slots[0].1;
            let replicate = entry.replicate_factor();
            if replicate > base_rect.width || replicate > base_rect.height {
                skip(AnimationSkipReason::ReplicateTooLarge);
                continue;
            }
            let base_rects: Vec<MipRect> = (0..atlas.levels.len())
                .map(|level| mip_rect(base_rect, level as u32))
                .collect();
            let mut frames = Vec::with_capacity(order.len());
            let mut valid = true;
            for &frame_index in &order {
                let src = frame_slots[frame_index].1;
                let mips = if replicate > 1 {
                    capture_level(atlas, src, 0)
                        .map(|level0| mip_chain(&pixelate(&level0, replicate), atlas.levels.len()))
                } else {
                    capture_mips(atlas, src)
                };
                match mips {
                    Some(mips)
                        if mips.len() == base_rects.len()
                            && mips.iter().zip(&base_rects).all(|(mip, rect)| {
                                mip.width == rect.width && mip.height == rect.height
                            }) =>
                    {
                        frames.push(mips);
                    }
                    _ => {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid {
                skip(AnimationSkipReason::InvalidFrameGeometry);
                continue;
            }
            // The atlas texture starts with source frame 0 in the drawable
            // slot. If the declared order starts elsewhere (or replicate
            // rewrites the pixels), the first update must upload display
            // frame 0 instead of assuming the texture already matches.
            let starts_at_source_zero = order.first().copied() == Some(0);
            clips.push(AnimationClip {
                base_tile: entry.atlas_tile.clone(),
                ticks_per_frame: entry.ticks_per_frame.max(1),
                frames,
                base_rects,
                blend: entry.blend_frames,
                replicate,
                current: DisplayState { frame: 0, step: 0 },
                needs_initial_upload: replicate > 1 || !starts_at_source_zero,
            });
        }
        Self {
            clips,
            skipped,
            atlas_width: atlas.width,
            atlas_height: atlas.height,
        }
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

    /// Entries that were parsed but not animated, with the reason.
    pub fn skipped(&self) -> impl Iterator<Item = &SkippedAnimation> {
        self.skipped.iter()
    }

    /// Source atlas dimensions this catalog's pixel copies/rects came from.
    pub fn atlas_size(&self) -> (u32, u32) {
        (self.atlas_width, self.atlas_height)
    }

    fn clip(&self, base_tile: &str) -> Option<&AnimationClip> {
        self.clips.iter().find(|c| c.base_tile == base_tile)
    }

    pub fn ticks_per_frame(&self, base_tile: &str) -> Option<u32> {
        self.clip(base_tile).map(|c| c.ticks_per_frame)
    }

    /// Pixel-size factor applied to this clip (1 when omitted).
    pub fn replicate_of(&self, base_tile: &str) -> Option<u32> {
        self.clip(base_tile).map(|c| c.replicate)
    }

    /// Frame index selected at `tick` for a clip (tests/diagnostics).
    pub fn frame_at(&self, base_tile: &str, tick: u64) -> Option<usize> {
        let clip = self.clip(base_tile)?;
        Some(((tick / u64::from(clip.ticks_per_frame)) as usize) % clip.frames.len())
    }

    /// `(frame index, blend step)` at `tick`. Step is 0 for hard-switch clips
    /// even when the tick is inside a frame's hold interval.
    pub fn blend_state_at(&self, base_tile: &str, tick: u64) -> Option<(usize, u32)> {
        let clip = self.clip(base_tile)?;
        let frame = ((tick / u64::from(clip.ticks_per_frame)) as usize) % clip.frames.len();
        let step = if clip.blend {
            (tick % u64::from(clip.ticks_per_frame)) as u32
        } else {
            0
        };
        Some((frame, step))
    }
}

/// Result of one animation update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimationStats {
    pub active_tiles: usize,
    pub changed_tiles: usize,
    pub uploaded_bytes: u64,
    pub cpu: Duration,
}

/// GPU-side animator owning per-clip current frames.
#[derive(Default)]
pub struct AtlasAnimator {
    catalog: AnimationCatalog,
    force_initial_upload: bool,
}

impl AtlasAnimator {
    /// Fresh animator for a texture that already contains this catalog's
    /// frame 0 pixels (the normal startup path).
    pub fn new(catalog: AnimationCatalog) -> Self {
        Self {
            catalog,
            force_initial_upload: false,
        }
    }

    /// Animator replacing an existing catalog on a live texture. The next
    /// update re-uploads every clip so stale pixels from the old catalog can
    /// never survive a resource reload.
    pub fn replacing(catalog: AnimationCatalog) -> Self {
        Self {
            catalog,
            force_initial_upload: true,
        }
    }

    pub fn len(&self) -> usize {
        self.catalog.len()
    }

    pub fn is_empty(&self) -> bool {
        self.catalog.is_empty()
    }

    /// Advance to `tick`, uploading only clips whose visible state changed.
    /// Returns bytes written to the GPU atlas.
    pub fn advance_to_tick(
        &mut self,
        core: &RendererCore,
        texture: &mut Texture2D,
        tick: u64,
    ) -> Result<u64, RenderError> {
        Ok(self
            .advance_to_tick_with_stats(core, texture, tick)?
            .uploaded_bytes)
    }

    /// Advance and report active/changed tiles, bytes and CPU time.
    pub fn advance_to_tick_with_stats(
        &mut self,
        core: &RendererCore,
        texture: &mut Texture2D,
        tick: u64,
    ) -> Result<AnimationStats, RenderError> {
        let started = Instant::now();
        let (atlas_width, atlas_height) = self.catalog.atlas_size();
        if texture.width != atlas_width || texture.height != atlas_height {
            return Err(RenderError::Texture(format!(
                "animation catalog was built for a {atlas_width}x{atlas_height} atlas but texture is {}x{}",
                texture.width, texture.height
            )));
        }
        for clip in &self.catalog.clips {
            if clip.base_rects.len() as u32 != texture.mip_levels {
                return Err(RenderError::Texture(format!(
                    "animation `{}` has {} mip levels but texture has {}",
                    clip.base_tile,
                    clip.base_rects.len(),
                    texture.mip_levels
                )));
            }
        }

        let mut stats = AnimationStats {
            active_tiles: self.catalog.len(),
            ..AnimationStats::default()
        };
        for clip in self.catalog.clips.iter_mut() {
            let frame = ((tick / u64::from(clip.ticks_per_frame)) as usize) % clip.frames.len();
            let step = if clip.blend {
                (tick % u64::from(clip.ticks_per_frame)) as u32
            } else {
                0
            };
            let state = DisplayState { frame, step };
            let force = self.force_initial_upload || clip.needs_initial_upload;
            if state == clip.current && !force {
                continue;
            }

            let blended;
            let source: &[MipPixels] = if step > 0 {
                blended = blend_mips(
                    &clip.frames[frame],
                    &clip.frames[(frame + 1) % clip.frames.len()],
                    step,
                    clip.ticks_per_frame,
                );
                &blended
            } else {
                &clip.frames[frame]
            };

            for (level, dst) in clip.base_rects.iter().enumerate() {
                let src = &source[level];
                let shift = (level as u32).min(31);
                let mip_width = (texture.width >> shift).max(1);
                let mip_height = (texture.height >> shift).max(1);
                if dst.x + src.width > mip_width || dst.y + src.height > mip_height {
                    return Err(RenderError::Texture(format!(
                        "animation `{}` mip {level} rect {}x{} at ({},{}) exceeds {}x{}",
                        clip.base_tile, src.width, src.height, dst.x, dst.y, mip_width, mip_height
                    )));
                }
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
                stats.uploaded_bytes += u64::from(src.width * src.height * 4);
            }
            stats.changed_tiles += 1;
            clip.current = state;
            clip.needs_initial_upload = false;
        }
        self.force_initial_upload = false;
        stats.cpu = started.elapsed();
        Ok(stats)
    }
}

fn capture_mips(atlas: &AtlasImage, src: TileRect) -> Option<Vec<MipPixels>> {
    (0..atlas.levels.len())
        .map(|level| capture_level(atlas, src, level))
        .collect()
}

fn capture_level(atlas: &AtlasImage, src: TileRect, level: usize) -> Option<MipPixels> {
    let (atlas_width, atlas_height, pixels) = atlas.levels.get(level)?;
    let rect = mip_rect(src, level as u32);
    if rect.x + rect.width > *atlas_width || rect.y + rect.height > *atlas_height {
        return None;
    }
    let mut out = Vec::with_capacity((rect.width * rect.height * 4) as usize);
    for row in 0..rect.height {
        let start = (((rect.y + row) * *atlas_width + rect.x) * 4) as usize;
        out.extend_from_slice(&pixels[start..start + (rect.width * 4) as usize]);
    }
    Some(MipPixels {
        width: rect.width,
        height: rect.height,
        pixels: out,
    })
}

/// Apply Bedrock's documented pixel-size factor: each retained source pixel is
/// expanded to a `factor × factor` block (equivalent to using 1/factor² of the
/// source pixels, as the field audit notes).
fn pixelate(src: &MipPixels, factor: u32) -> MipPixels {
    if factor <= 1 {
        return src.clone();
    }
    let mut pixels = vec![0u8; src.pixels.len()];
    for y in 0..src.height {
        let sy = ((y / factor) * factor).min(src.height - 1);
        for x in 0..src.width {
            let sx = ((x / factor) * factor).min(src.width - 1);
            let si = ((sy * src.width + sx) * 4) as usize;
            let di = ((y * src.width + x) * 4) as usize;
            pixels[di..di + 4].copy_from_slice(&src.pixels[si..si + 4]);
        }
    }
    MipPixels {
        width: src.width,
        height: src.height,
        pixels,
    }
}

/// Generate a complete box-filtered mip chain from one level-0 frame.
fn mip_chain(level0: &MipPixels, levels: usize) -> Vec<MipPixels> {
    if levels == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(levels);
    out.push(level0.clone());
    while out.len() < levels {
        let previous = out.last().expect("mip chain has at least one level");
        out.push(downscale_box(previous));
    }
    out
}

fn downscale_box(src: &MipPixels) -> MipPixels {
    let nw = (src.width / 2).max(1);
    let nh = (src.height / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for oy in 0..nh {
        for ox in 0..nw {
            let mut acc = [0u32; 4];
            let mut count = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (ox * 2 + dx).min(src.width - 1);
                    let sy = (oy * 2 + dy).min(src.height - 1);
                    let index = ((sy * src.width + sx) * 4) as usize;
                    for channel in 0..4 {
                        acc[channel] += u32::from(src.pixels[index + channel]);
                    }
                    count += 1;
                }
            }
            let index = ((oy * nw + ox) * 4) as usize;
            for channel in 0..4 {
                out[index + channel] = ((acc[channel] + count / 2) / count) as u8;
            }
        }
    }
    MipPixels {
        width: nw,
        height: nh,
        pixels: out,
    }
}

fn blend_pixels(a: &MipPixels, b: &MipPixels, step: u32, ticks_per_frame: u32) -> MipPixels {
    debug_assert_eq!((a.width, a.height), (b.width, b.height));
    if step == 0 {
        return a.clone();
    }
    if step >= ticks_per_frame {
        return b.clone();
    }
    let inverse = ticks_per_frame - step;
    let mut pixels = Vec::with_capacity(a.pixels.len());
    for (left, right) in a.pixels.chunks_exact(4).zip(b.pixels.chunks_exact(4)) {
        for channel in 0..4 {
            let value = (u32::from(left[channel]) * inverse
                + u32::from(right[channel]) * step
                + ticks_per_frame / 2)
                / ticks_per_frame;
            pixels.push(value.min(255) as u8);
        }
    }
    MipPixels {
        width: a.width,
        height: a.height,
        pixels,
    }
}

fn blend_mips(a: &[MipPixels], b: &[MipPixels], step: u32, ticks_per_frame: u32) -> Vec<MipPixels> {
    a.iter()
        .zip(b)
        .map(|(left, right)| blend_pixels(left, right, step, ticks_per_frame))
        .collect()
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
    use std::time::Duration;

    fn tile(x: u32, y: u32, w: u32, h: u32) -> TileRect {
        TileRect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    fn test_atlas() -> AtlasImage {
        let mut level0 = vec![0u8; (64 * 64 * 4) as usize];
        let mut tiles = std::collections::BTreeMap::new();
        let mut put = |key: &str, x: u32, y: u32, size: u32, seed: u8| {
            let mut pixels = Vec::with_capacity((size * size * 4) as usize);
            for i in 0..size * size {
                pixels.extend_from_slice(&[seed, (i % 251) as u8, seed / 2, 255]);
            }
            for row in 0..size {
                let dst = (((y + row) * 64 + x) * 4) as usize;
                let src = (row * size * 4) as usize;
                level0[dst..dst + (size * 4) as usize]
                    .copy_from_slice(&pixels[src..src + (size * 4) as usize]);
            }
            tiles.insert(
                key.to_owned(),
                TileRect {
                    x,
                    y,
                    width: size,
                    height: size,
                },
            );
        };
        for (i, key) in ["a#0", "a#1", "a#2", "a#3"].iter().enumerate() {
            put(key, i as u32 * 16, 0, 16, 10 + i as u8);
        }
        put("b#0", 0, 16, 16, 40);
        put("b#1", 16, 16, 16, 41);
        put("static", 32, 16, 16, 60);
        put("oor#0", 48, 16, 16, 70);
        put("oor#1", 0, 32, 16, 71);
        put("blend#0", 16, 32, 16, 80);
        put("blend#1", 32, 32, 16, 81);
        AtlasImage {
            levels: vec![(64, 64, level0)],
            tiles,
            warnings: Vec::new(),
            width: 64,
            height: 64,
        }
    }

    const TEST_FLIPBOOKS: &str = r#"[
        {"flipbook_texture":"textures/blocks/a","atlas_tile":"a","frames":[3,2,1,0],"ticks_per_frame":2},
        {"flipbook_texture":"textures/blocks/a_variant","atlas_tile":"a","atlas_index":1},
        {"flipbook_texture":"textures/blocks/b","atlas_tile":"b","ticks_per_frame":3},
        {"flipbook_texture":"textures/blocks/static","atlas_tile":"static"},
        {"flipbook_texture":"textures/blocks/oor","atlas_tile":"oor","frames":[0,9]},
        {"flipbook_texture":"textures/blocks/blend","atlas_tile":"blend","ticks_per_frame":4,"blend_frames":true}
    ]"#;

    fn test_catalog() -> AnimationCatalog {
        let lib = FlipbookLibrary::from_str(TEST_FLIPBOOKS, "flipbook.json").unwrap();
        AnimationCatalog::from_flipbooks(&test_atlas(), &lib)
    }

    #[test]
    fn catalog_selects_multiple_clips_independently() {
        let cat = test_catalog();
        assert_eq!(cat.len(), 3, "a, b and blend (static/oor/variant skipped)");
        assert_eq!(
            cat.base_tiles().collect::<Vec<_>>(),
            ["a", "b", "blend"],
            "declaration order is deterministic"
        );
        assert_eq!(cat.ticks_per_frame("a"), Some(2));
        assert_eq!(cat.ticks_per_frame("b"), Some(3));
        assert_eq!(cat.frame_at("a", 0), Some(0));
        assert_eq!(cat.frame_at("a", 2), Some(1));
        assert_eq!(cat.frame_at("a", 4), Some(2));
        assert_eq!(cat.frame_at("a", 8), Some(0));
        assert_eq!(cat.frame_at("b", 0), Some(0));
        assert_eq!(cat.frame_at("b", 3), Some(1));
        assert_eq!(cat.frame_at("b", 6), Some(0));
        assert_eq!(cat.frame_at("static", 0), None);
    }

    #[test]
    fn catalog_reports_static_and_invalid_entries_without_guessing() {
        let cat = test_catalog();
        let skipped: Vec<_> = cat
            .skipped()
            .map(|s| (s.atlas_tile.as_str(), s.variant, s.reason))
            .collect();
        assert!(skipped.contains(&("static", 0, AnimationSkipReason::Static)));
        assert!(skipped.contains(&("a", 1, AnimationSkipReason::UnpackedVariant)));
        assert!(skipped.contains(&("oor", 0, AnimationSkipReason::FrameOutOfRange)));
        assert_eq!(skipped.len(), 3);
    }

    #[test]
    fn catalog_tracks_blend_phase_without_changing_frame_order() {
        let cat = test_catalog();
        assert_eq!(cat.blend_state_at("blend", 0), Some((0, 0)));
        assert_eq!(cat.blend_state_at("blend", 1), Some((0, 1)));
        assert_eq!(cat.blend_state_at("blend", 3), Some((0, 3)));
        assert_eq!(cat.blend_state_at("blend", 4), Some((1, 0)));
        assert_eq!(cat.blend_state_at("blend", 5), Some((1, 1)));
        assert_eq!(cat.blend_state_at("blend", 8), Some((0, 0)));
        assert_eq!(cat.blend_state_at("a", 3), Some((1, 0)));
    }

    #[test]
    fn pixelate_expands_pixels_by_the_replicate_factor() {
        let src = MipPixels {
            width: 4,
            height: 4,
            pixels: (0..16).flat_map(|i| [i as u8, 0, 0, 255]).collect(),
        };
        let out = pixelate(&src, 2);
        let px = |x: usize, y: usize| {
            let i = (y * out.width as usize + x) * 4;
            out.pixels[i]
        };
        assert_eq!((out.width, out.height), (4, 4));
        assert_eq!([px(0, 0), px(1, 0), px(2, 0), px(3, 0)], [0, 0, 2, 2]);
        assert_eq!([px(0, 1), px(1, 1), px(2, 1), px(3, 1)], [0, 0, 2, 2]);
        assert_eq!([px(0, 2), px(1, 2), px(2, 2), px(3, 2)], [8, 8, 10, 10]);
    }

    #[test]
    fn mip_chain_downscales_box_filtered() {
        let src = MipPixels {
            width: 4,
            height: 4,
            pixels: (0..16).flat_map(|i| [i as u8 * 4, 0, 0, 255]).collect(),
        };
        let mips = mip_chain(&src, 3);
        assert_eq!(
            mips.iter().map(|m| (m.width, m.height)).collect::<Vec<_>>(),
            [(4, 4), (2, 2), (1, 1)]
        );
        // Level 1 top-left averages source 0,4,16,20 -> 10.
        assert_eq!(mips[1].pixels[0], 10);
    }

    #[test]
    fn blend_pixels_interpolates_and_clamps_to_endpoints() {
        let a = MipPixels {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        };
        let b = MipPixels {
            width: 1,
            height: 1,
            pixels: vec![100, 200, 40, 55],
        };
        assert_eq!(blend_pixels(&a, &b, 0, 4).pixels, [0, 0, 0, 255]);
        assert_eq!(blend_pixels(&a, &b, 1, 4).pixels, [25, 50, 10, 205]);
        assert_eq!(blend_pixels(&a, &b, 3, 4).pixels, [75, 150, 30, 105]);
    }

    #[test]
    fn visual_clock_advances_at_fixed_20hz() {
        let mut clock = VisualTickClock::new(20);
        assert_eq!(clock.advance(Duration::from_millis(49)), 0);
        assert_eq!(clock.tick(), 0);
        assert_eq!(clock.advance(Duration::from_millis(1)), 1);
        assert_eq!(clock.tick(), 1);
        assert_eq!(clock.advance(Duration::from_millis(100)), 2);
        assert_eq!(clock.advance(Duration::ZERO), 0);
        assert_eq!(clock.tick(), 3);
    }

    #[test]
    fn visual_clock_is_frame_rate_independent() {
        let mut fast = VisualTickClock::new(20);
        for _ in 0..50 {
            fast.advance(Duration::from_millis(20));
        }
        let mut slow = VisualTickClock::new(20);
        for _ in 0..10 {
            slow.advance(Duration::from_millis(100));
        }
        assert_eq!(fast.tick(), 20);
        assert_eq!(slow.tick(), 20);
    }

    #[test]
    fn visual_clock_drops_long_stall_excess_instead_of_bursting() {
        let mut clock = VisualTickClock::new(20);
        assert_eq!(clock.advance(Duration::from_secs(10)), 5);
        assert_eq!(clock.tick(), 5);
        assert_eq!(clock.advance(Duration::from_millis(50)), 1);
        assert_eq!(clock.tick(), 6);
    }

    #[test]
    fn visual_clock_discards_pending_time_on_pause() {
        let mut clock = VisualTickClock::new(20);
        clock.advance(Duration::from_millis(49));
        clock.discard_pending();
        assert_eq!(clock.advance(Duration::from_millis(49)), 0);
        assert_eq!(clock.advance(Duration::from_millis(1)), 1);
        assert_eq!(clock.tick(), 1);
    }

    #[test]
    fn visual_clock_reset_starts_over() {
        let mut clock = VisualTickClock::new(20);
        clock.advance(Duration::from_millis(120));
        clock.reset();
        assert_eq!(clock.tick(), 0);
        assert_eq!(clock.advance(Duration::from_millis(49)), 0);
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
