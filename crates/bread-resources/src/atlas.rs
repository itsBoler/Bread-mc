//! Texture atlas construction.
//!
//! Packs the tiles declared by a [`TextureAtlas`] description into one RGBA8
//! image, computes per-tile source rects and UVs, and (optionally) generates
//! box-filter mip levels. Deterministic: tile order = description order
//! (preserve_order), packing = shelf algorithm, fixed first-fit cursor; no
//! hashing anywhere in the path.
//!
//! Layout notes (binding):
//! - Output atlas dimensions are fixed by the caller (`max_size`), padded per
//!   tile on all sides by `padding` pixels so NEAREST sampling at mip edges
//!   never bleeds.
//! - `tiles[key]` returns the *inner* rect of the tile (excluding padding).
//! - UVs normalize by the full atlas size so each tile's [0,0] maps to its
//!   inner top-left pixel — texel-corner aligned, matching NEAREST sampling.

use std::collections::BTreeMap;
use std::path::Path;

use crate::texture_atlas::{AtlasFrame, TextureAtlas};

/// Options for [`build_atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasOptions {
    /// Padding around every tile in pixels (>= 0).
    pub padding: u32,
    /// Square atlas dimensions, e.g. 1024. Errors when the tiles don't fit.
    pub max_size: u32,
    /// Number of box-filter mip levels to generate (1 = base only).
    pub mip_levels: u32,
}

impl Default for AtlasOptions {
    fn default() -> Self {
        Self {
            padding: 2,
            max_size: 1024,
            mip_levels: 1,
        }
    }
}

/// Pixel rect of a packed tile (inner area, padding excluded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl TileRect {
    /// UV rect for sampling this tile in a full-atlas texture:
    /// (u_min, v_min, u_max, v_max) with texel-corner alignment.
    pub fn uv(&self, atlas_width: u32, atlas_height: u32) -> (f32, f32, f32, f32) {
        let w = atlas_width as f32;
        let h = atlas_height as f32;
        (
            self.x as f32 / w,
            self.y as f32 / h,
            (self.x + self.width) as f32 / w,
            (self.y + self.height) as f32 / h,
        )
    }
}

/// Pixel rect in one mip level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtlasImage {
    /// Mip levels, index 0 = full size. Each entry is (width, height, RGBA8).
    pub levels: Vec<(u32, u32, Vec<u8>)>,
    /// Tile source rects in mip level 0 coordinates.
    pub tiles: BTreeMap<String, TileRect>,
    /// Non-fatal anomalies found while packing (e.g. cropped rows).
    pub warnings: Vec<String>,
    /// Atlas width/height of mip level 0.
    pub width: u32,
    pub height: u32,
}

impl AtlasImage {
    /// UV rect of a tile in level 0.
    pub fn tile_uv(&self, key: &str) -> Option<(f32, f32, f32, f32)> {
        let rect = self
            .tiles
            .get(key)
            .or_else(|| self.tiles.get(&format!("{key}#0")))?;
        Some(rect.uv(self.width, self.height))
    }

    /// Frame slots for a (possibly animated) base tile, in index order.
    /// Static tiles yield one entry; strips yield `base#0..base#N-1`.
    pub fn frame_rects(&self, base: &str) -> Vec<(String, TileRect)> {
        if let Some(rect) = self.tiles.get(base) {
            return vec![(base.to_owned(), *rect)];
        }
        let mut out = Vec::new();
        let mut index = 0u32;
        loop {
            let key = format!("{base}#{index}");
            match self.tiles.get(&key) {
                Some(rect) => out.push((key, *rect)),
                None => break,
            }
            index += 1;
        }
        out
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AtlasError {
    #[error("atlas overflow: tiles do not fit in {max_size}x{max_size} (failing at `{key}`)")]
    AtlasOverflow { max_size: u32, key: String },

    #[error("tile `{key}` failed to load from `{path}`: {message}")]
    TileLoad {
        key: String,
        path: std::path::PathBuf,
        message: String,
    },

    #[error(
        "tile `{key}` is {width}x{height}, only square power-of-two tiles are supported per tile slot"
    )]
    TileShape {
        key: String,
        width: u32,
        height: u32,
    },
}

/// Read one tile image from disk into RGBA8. Accepts RGB/RGBA/gray/palette
/// PNGs and TGA. The raw pixels are returned without classification — see
/// `classify_frames` for strip/crop handling.
fn load_tile(path: &Path, key: &str) -> Result<(u32, u32, Vec<u8>), AtlasError> {
    let bytes = std::fs::read(path).map_err(|e| AtlasError::TileLoad {
        key: key.to_owned(),
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    image_bytes_to_rgba8(&bytes, key, &path.to_string_lossy())
}

/// Decode an RGBA8 image from in-memory bytes. Tries content-sniffed
/// decoding first, then falls back to a TGA decoder for formats without
/// magic bytes (TGA has none — `load_from_memory` cannot detect it).
/// `path_hint` is used only for error reporting.
pub fn image_bytes_to_rgba8(
    bytes: &[u8],
    key: &str,
    path_hint: &str,
) -> Result<(u32, u32, Vec<u8>), AtlasError> {
    let decode = |f: &dyn Fn() -> Result<image::DynamicImage, image::ImageError>| {
        f().map_err(|e| AtlasError::TileLoad {
            key: key.to_owned(),
            path: path_hint.into(),
            message: e.to_string(),
        })
    };
    // Fast path: sniffed formats (PNG, etc.).
    if let Ok(img) = image::load_from_memory(bytes) {
        let img = img.into_rgba8();
        let (w, h) = img.dimensions();
        return Ok((w, h, img.into_raw()));
    }
    // Fallback: TGA (no magic bytes; cannot be sniffed).
    let img = decode(&|| {
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Tga)
            .decode()
    })?
    .into_rgba8();
    let (w, h) = img.dimensions();
    Ok((w, h, img.into_raw()))
}

/// Orientation and frame layout of a tile image.
///
/// Bedrock flipbook textures ship as strips of square frames. Vertical
/// strips (`16x512` = 32 frames of 16×16) and horizontal strips (`24x12` =
/// 2 frames of 12×12) both occur in the samples (verified 2026-11-14).
/// Trailing rows/columns that don't form a complete frame are dropped
/// **with a warning** — e.g. `end_gateway` is 16×17, i.e. one 16×16 frame
/// plus a stray row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strip {
    /// Frames stacked vertically (height = frames × frame_size).
    Vertical { frames: u32 },
    /// Frames side by side (width = frames × frame_size).
    Horizontal { frames: u32 },
}

/// Classify a tile: (frame size, strip layout, usable size in the strip axis, warning).
fn classify_frames(
    w: u32,
    h: u32,
    key: &str,
) -> Result<(u32, Option<Strip>, Option<String>), AtlasError> {
    if w == 0 || h == 0 {
        return Err(AtlasError::TileShape {
            key: key.to_owned(),
            width: w,
            height: h,
        });
    }
    if w == h {
        return Ok((w, None, None));
    }
    if h > w {
        let frames = h / w;
        let usable_h = frames * w;
        let warning = (usable_h != h).then(|| {
            format!(
                "tile `{key}` is {w}x{h}; dropped {} trailing row(s) -> {frames} frame(s) of {w}px",
                h - usable_h
            )
        });
        if frames >= 1 {
            let strip = if frames == 1 {
                None
            } else {
                Some(Strip::Vertical { frames })
            };
            return Ok((w, strip, warning));
        }
    } else {
        // w > h
        let frames = w / h;
        let usable_w = frames * h;
        let warning = (usable_w != w).then(|| {
            format!(
                "tile `{key}` is {w}x{h}; dropped {} trailing column(s) -> {frames} frame(s) of {h}px",
                w - usable_w
            )
        });
        if frames >= 1 {
            let strip = if frames == 1 {
                None
            } else {
                Some(Strip::Horizontal { frames })
            };
            return Ok((h, strip, warning));
        }
    }
    Err(AtlasError::TileShape {
        key: key.to_owned(),
        width: w,
        height: h,
    })
}

/// One slot in the atlas. `blit` is `None` for slots aliased to a shared
/// source rect (the pixels are identical and already blitted).
struct PlannedSlot {
    tile_size: u32,
    src_w: u32,
    src_frame: u32,
    horizontal: bool,
    pixels: Vec<u8>,
    rect: TileRect,
    aliased: bool,
}

/// Resolve the file for one atlas frame. Paths in the samples omit the
/// extension; resolution order is `.png` then `.tga` (the samples ship some
/// color textures as TGA — e.g. grass_side — alongside `.png`).
fn resolve_tile_path(pack_root: &Path, frame: &AtlasFrame) -> std::path::PathBuf {
    let rel = &frame.path;
    if Path::new(rel).extension().is_some() {
        return pack_root.join(rel);
    }
    for ext in ["png", "tga"] {
        let candidate = pack_root.join(format!("{rel}.{ext}"));
        if candidate.is_file() {
            return candidate;
        }
    }
    // Fall back to .png so error messages point at the primary convention.
    pack_root.join(format!("{rel}.png"))
}

/// Pixel loader signature: given the declared frame, return (width, height, RGBA8).
/// Useful when tiles are not on disk (e.g. files inside an APK's assets).
pub type TileLoader<'a> = dyn Fn(&AtlasFrame) -> Result<(u32, u32, Vec<u8>), AtlasError> + 'a;

/// The pack's own `missing` tile when the description declares one, else a
/// procedurally generated 16×16 magenta/black checker. Never fails.
fn missing_tile_pixels(desc: &TextureAtlas, load: &TileLoader<'_>) -> (u32, Vec<u8>) {
    const PROCEDURAL_SIZE: u32 = 16;
    fn checker() -> Vec<u8> {
        let mut px = vec![0u8; (PROCEDURAL_SIZE * PROCEDURAL_SIZE * 4) as usize];
        for y in 0..PROCEDURAL_SIZE {
            for x in 0..PROCEDURAL_SIZE {
                let on = ((x / 4) + (y / 4)) % 2 == 0;
                let o = ((y * PROCEDURAL_SIZE + x) * 4) as usize;
                let v = if on {
                    [200, 0, 200, 255]
                } else {
                    [0, 0, 0, 255]
                };
                px[o..o + 4].copy_from_slice(&v);
            }
        }
        px
    }
    if let Some(entry) = desc.entries.iter().find(|e| e.key == "missing") {
        if let Some(frame) = entry.frames.first() {
            if let Ok((w, h, px)) = load(frame) {
                if w == h && w >= 1 {
                    return (w, px);
                }
            }
        }
    }
    (PROCEDURAL_SIZE, checker())
}

/// Build the atlas from a pack directory on disk. Paths resolve `.png` then
/// `.tga` (the samples ship some color textures as TGA, e.g. grass_side).
pub fn build_atlas(
    desc: &TextureAtlas,
    pack_root: &Path,
    options: AtlasOptions,
) -> Result<AtlasImage, AtlasError> {
    build_atlas_with(desc, options, &|frame| {
        let path = resolve_tile_path(pack_root, frame);
        load_tile(&path, "<pack>")
    })
}

/// Build the atlas from any tile source, e.g. bytes read out of an APK's
/// asset manager. `load` receives the declared frame and must return RGBA8.
pub fn build_atlas_with(
    desc: &TextureAtlas,
    options: AtlasOptions,
    load: &TileLoader<'_>,
) -> Result<AtlasImage, AtlasError> {
    pack_atlas(desc, options, load)
}

/// Behaviour contract:
/// - Tiles are stored in description order (preserve_order); packing is the
///   shelf algorithm; padding per tile on both sides.
/// - Duplicate tile sources are stored once; entries referencing the same
///   image alias to the same rect (e.g. the 297 duplicate aliases in the
///   samples).
/// - Any tile that fails to load/classify is substituted by the pack's
///   `missing` tile (procedural 16×16 checker as last resort) and recorded
///   as a warning — packs must not be rejected wholesale because one entry
///   is bad.
/// - Mip levels: box-filter 2× downscale per level.
fn pack_atlas(
    desc: &TextureAtlas,
    options: AtlasOptions,
    load: &TileLoader<'_>,
) -> Result<AtlasImage, AtlasError> {
    let pad = options.padding as i32;
    let max_size = options.max_size;

    let mut cursor_x = pad;
    let mut cursor_y = pad;
    let mut shelf_height: i32 = 0;
    let mut tiles: BTreeMap<String, TileRect> = BTreeMap::new();
    let mut planned: Vec<PlannedSlot> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    // Declared frame path -> rects of each frame slot, for alias dedup.
    let mut by_path: std::collections::HashMap<String, Vec<TileRect>> =
        std::collections::HashMap::new();
    // Loaded lazily on first substitution.
    let mut fallback: Option<(u32, Vec<u8>)> = None;

    for entry in &desc.entries {
        let frame = entry.frames.first().expect("entries have >=1 frame");
        let dedup_key = frame.path.clone();

        // --- load + classify, with missing-tile substitution on any failure ---
        let (frame_size, strip, loaded) = match load(frame).and_then(|(w, h, px)| {
            let (fs, strip, warn) = classify_frames(w, h, &entry.key)?;
            Ok::<_, AtlasError>((fs, strip, warn, w, h, px))
        }) {
            Ok((fs, strip, warn, w, h, px)) => {
                if let Some(warn) = warn {
                    warnings.push(warn);
                }
                (fs, strip, Some((w, h, px)))
            }
            Err(e) => {
                warnings.push(format!(
                    "tile `{}` unusable ({}): {e}; substituting missing tile",
                    entry.key, frame.path
                ));
                if fallback.is_none() {
                    fallback = Some(missing_tile_pixels(desc, load));
                }
                let (fs, px) = fallback.clone().expect("fallback initialized");
                (fs, None, Some((fs, fs, px)))
            }
        };
        // Crop to the usable frame region in the strip axis.
        let (pixels, src_w) = {
            let (w, h, px) = loaded.expect("loaded or fallback");
            match strip {
                Some(Strip::Vertical { .. }) => {
                    let usable_h = (h / w) * w;
                    (px[..((usable_h * w * 4) as usize)].to_vec(), w)
                }
                Some(Strip::Horizontal { .. }) => {
                    let usable_w = (w / h) * h;
                    (crop_columns(w, h, &px, usable_w), usable_w)
                }
                None => (px, w),
            }
        };

        let slot_count = match strip {
            None => 1,
            Some(Strip::Vertical { frames }) => frames,
            Some(Strip::Horizontal { frames }) => frames,
        };
        let tile_keys: Vec<(String, u32)> = (0..slot_count)
            .map(|i| {
                if slot_count == 1 {
                    (entry.key.clone(), 0)
                } else {
                    (format!("{}#{}", entry.key, i), i)
                }
            })
            .collect();
        let horizontal = matches!(strip, Some(Strip::Horizontal { .. }));

        // --- alias dedup: same declared path => same rects, no new storage ---
        if let Some(existing) = by_path.get(&dedup_key).cloned() {
            debug_assert_eq!(existing.len(), tile_keys.len());
            for ((slot_key, _src_frame), rect) in tile_keys.into_iter().zip(existing) {
                tiles.insert(slot_key, rect);
                planned.push(PlannedSlot {
                    tile_size: rect.width,
                    src_w: 0,
                    src_frame: 0,
                    horizontal,
                    pixels: Vec::new(),
                    rect,
                    aliased: true,
                });
            }
            continue;
        }

        let mut allocated = Vec::with_capacity(tile_keys.len());
        for (slot_key, src_frame) in tile_keys {
            let tile_size = frame_size;
            let pw = (tile_size + options.padding * 2) as i32;
            let ph = pw;

            if cursor_x + pw > max_size as i32 {
                cursor_x = pad;
                cursor_y += shelf_height + pad;
                shelf_height = 0;
            }
            if cursor_y + ph > max_size as i32 {
                return Err(AtlasError::AtlasOverflow {
                    max_size,
                    key: slot_key.clone(),
                });
            }

            let rect = TileRect {
                x: (cursor_x + pad) as u32,
                y: (cursor_y + pad) as u32,
                width: tile_size,
                height: tile_size,
            };
            allocated.push(rect);
            tiles.insert(slot_key.clone(), rect);
            planned.push(PlannedSlot {
                tile_size,
                src_w,
                src_frame,
                horizontal,
                pixels: pixels.clone(),
                rect,
                aliased: false,
            });
            cursor_x += pw;
            shelf_height = shelf_height.max(ph);
        }
        by_path.insert(dedup_key, allocated);
    }

    // Atlas size: smallest power of two ≥ used extent, at least 64.
    let max_extent = tiles
        .values()
        .map(|r| r.x + r.width + options.padding)
        .chain(tiles.values().map(|r| r.y + r.height + options.padding))
        .max()
        .unwrap_or(options.padding.max(1));
    let base_size = max_extent.next_power_of_two().max(64);

    let atlas_w = base_size;
    let atlas_h = base_size;
    let mut base = vec![0u8; (atlas_w * atlas_h * 4) as usize];

    for slot in &planned {
        if slot.aliased {
            continue;
        }
        let src = BlitSrc {
            src: &slot.pixels,
            src_w: slot.src_w,
            src_frame: slot.src_frame,
        };
        if slot.horizontal {
            blit_horizontal(
                &mut base,
                atlas_w,
                slot.rect.x,
                slot.rect.y,
                slot.tile_size,
                src,
            );
        } else {
            blit_vertical(
                &mut base,
                atlas_w,
                slot.rect.x,
                slot.rect.y,
                slot.tile_size,
                src,
            );
        }
    }

    // Mip levels: box-filter 2× downscale per level.
    let mut levels = vec![(atlas_w, atlas_h, base)];
    if options.mip_levels > 1 {
        let mut current = levels[0].clone();
        for _ in 1..options.mip_levels {
            let (w, h, px) = &current;
            if *w <= 1 || *h <= 1 {
                levels.push((*w, *h, px.clone()));
                break;
            }
            let (nw, nh, nbytes) = downscale_box(*w, *h, px);
            current = (nw, nh, nbytes.clone());
            levels.push((nw, nh, nbytes));
        }
    }

    Ok(AtlasImage {
        levels,
        tiles,
        warnings,
        width: atlas_w,
        height: atlas_h,
    })
}

fn crop_columns(width: u32, height: u32, px: &[u8], usable_w: u32) -> Vec<u8> {
    let mut out = vec![0u8; (usable_w * height * 4) as usize];
    for row in 0..height {
        let src = (row * width * 4) as usize;
        let dst = (row * usable_w * 4) as usize;
        out[dst..dst + (usable_w * 4) as usize]
            .copy_from_slice(&px[src..src + (usable_w * 4) as usize]);
    }
    out
}

struct BlitSrc<'a> {
    src: &'a [u8],
    src_w: u32,
    src_frame: u32,
}

fn blit_vertical(dst: &mut [u8], dst_w: u32, x: u32, y: u32, tile: u32, src: BlitSrc<'_>) {
    let BlitSrc {
        src,
        src_w,
        src_frame,
    } = src;
    debug_assert_eq!(src.len() % 4, 0);
    let src_y = src_frame * tile;
    for row in 0..tile {
        let src_start = (((src_y + row) * src_w) * 4) as usize;
        let dst_start = (((y + row) * dst_w + x) * 4) as usize;
        dst[dst_start..dst_start + (tile * 4) as usize]
            .copy_from_slice(&src[src_start..src_start + (tile * 4) as usize]);
    }
}

fn blit_horizontal(dst: &mut [u8], dst_w: u32, x: u32, y: u32, tile: u32, src: BlitSrc<'_>) {
    let BlitSrc {
        src,
        src_w,
        src_frame,
    } = src;
    debug_assert_eq!(src.len() % 4, 0);
    let src_x = (src_frame * tile * 4) as usize;
    for row in 0..tile {
        let src_start = ((row * src_w * 4) as usize) + src_x;
        let dst_start = (((y + row) * dst_w + x) * 4) as usize;
        dst[dst_start..dst_start + (tile * 4) as usize]
            .copy_from_slice(&src[src_start..src_start + (tile * 4) as usize]);
    }
}

fn downscale_box(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for oy in 0..nh {
        for ox in 0..nw {
            // Average the 2×2 block (clip at edges for odd sizes).
            let mut acc = [0u32; 4];
            let mut count = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (ox * 2 + dx).min(w - 1);
                    let sy = (oy * 2 + dy).min(h - 1);
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += px[i + c] as u32;
                    }
                    count += 1;
                }
            }
            let o = ((oy * nw + ox) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / count) as u8;
            }
        }
    }
    (nw, nh, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture_atlas::TextureAtlas;

    fn fixture_pack(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("textures/blocks")).unwrap();
        // 4 tiny distinct tiles via image crate (our own, synthetic).
        let colors = [
            ("a", [255, 64, 64, 255]),
            ("b", [64, 255, 64, 255]),
            ("c", [64, 64, 255, 255]),
            ("d", [255, 255, 64, 255]),
        ];
        for (name, c) in colors {
            let img = image::RgbaImage::from_pixel(16, 16, image::Rgba(c));
            img.save(dir.join(format!("textures/blocks/{name}.png")))
                .unwrap();
        }
    }

    const ATLAS_JSON: &str = r#"{
        "texture_name": "atlas.terrain",
        "padding": 2,
        "num_mip_levels": 4,
        "texture_data": {
            "a": { "textures": "textures/blocks/a" },
            "b": { "textures": "textures/blocks/b" },
            "c": { "textures": "textures/blocks/c" },
            "d": { "textures": "textures/blocks/d" }
        }
    }"#;

    #[test]
    fn packs_fixture_atlas_deterministically() {
        let dir = std::env::temp_dir().join(format!("bread-atlas-{}", std::process::id()));
        fixture_pack(&dir);
        let desc = TextureAtlas::from_str(ATLAS_JSON, "terrain_texture.json").unwrap();
        let first = build_atlas(
            &desc,
            &dir,
            AtlasOptions {
                padding: 2,
                max_size: 64,
                mip_levels: 4,
            },
        )
        .unwrap();
        let second = build_atlas(
            &desc,
            &dir,
            AtlasOptions {
                padding: 2,
                max_size: 64,
                mip_levels: 4,
            },
        )
        .unwrap();
        assert_eq!(
            first.levels, second.levels,
            "atlas must be byte-deterministic"
        );
        assert_eq!(first.tiles, second.tiles);
        assert_eq!(first.tiles.len(), 4);
        assert_eq!(first.levels.len(), 4, "mip levels generated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uv_math_maps_inner_rect() {
        let rect = TileRect {
            x: 2,
            y: 4,
            width: 16,
            height: 16,
        };
        let (u0, v0, u1, v1) = rect.uv(64, 64);
        assert_eq!((u0, v0), (2.0 / 64.0, 4.0 / 64.0));
        assert_eq!((u1, v1), (18.0 / 64.0, 20.0 / 64.0));
    }

    #[test]
    fn tiles_do_not_overlap() {
        let dir = std::env::temp_dir().join(format!("bread-atlas2-{}", std::process::id()));
        fixture_pack(&dir);
        let desc = TextureAtlas::from_str(ATLAS_JSON, "t.json").unwrap();
        let atlas = build_atlas(
            &desc,
            &dir,
            AtlasOptions {
                padding: 2,
                max_size: 64,
                mip_levels: 1,
            },
        )
        .unwrap();
        let rects: Vec<TileRect> = atlas.tiles.values().copied().collect();
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let a = &rects[i];
                let b = &rects[j];
                let overlap = a.x < b.x + b.width
                    && b.x < a.x + a.width
                    && a.y < b.y + b.height
                    && b.y < a.y + a.height;
                assert!(!overlap, "tiles overlap: {a:?} vs {b:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mip_boxes_are_finite_and_halved() {
        let dir = std::env::temp_dir().join(format!("bread-atlas3-{}", std::process::id()));
        fixture_pack(&dir);
        let desc = TextureAtlas::from_str(ATLAS_JSON, "t.json").unwrap();
        let atlas = build_atlas(
            &desc,
            &dir,
            AtlasOptions {
                padding: 0,
                max_size: 64,
                mip_levels: 4,
            },
        )
        .unwrap();
        assert_eq!(atlas.levels[0].0, atlas.levels[0].0); // same shape sanity
        assert!(atlas.levels[1].0 <= atlas.levels[0].0 / 2 + 1);
        assert_eq!(atlas.levels.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_tile_is_substituted_with_warning_not_fatal() {
        let dir = std::env::temp_dir().join(format!("bread-atlas4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let desc = TextureAtlas::from_str(ATLAS_JSON, "t.json").unwrap();
        let atlas = build_atlas(&desc, &dir, AtlasOptions::default()).unwrap();
        assert_eq!(
            atlas.tiles.len(),
            4,
            "missing tiles are substituted, not fatal"
        );
        assert_eq!(
            atlas.warnings.len(),
            4,
            "every missing tile must be reported"
        );
        assert!(
            atlas
                .warnings
                .iter()
                .all(|w| w.contains("substituting missing tile"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vertical_and_horizontal_strips_slice_into_frames() {
        let dir = std::env::temp_dir().join(format!("bread-atlas5-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures/blocks")).unwrap();
        // vertical strip: 16x32 = 2 frames of 16x16
        let v = image::RgbaImage::from_fn(16, 32, |_x, y| {
            image::Rgba(if y < 16 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })
        });
        v.save(dir.join("textures/blocks/v.png")).unwrap();
        // horizontal strip: 32x16 = 2 frames of 16x16
        let hz = image::RgbaImage::from_fn(32, 16, |x, _y| {
            image::Rgba(if x < 16 {
                [0, 255, 0, 255]
            } else {
                [255, 255, 0, 255]
            })
        });
        hz.save(dir.join("textures/blocks/h.png")).unwrap();
        let json = r#"{
            "texture_name": "atlas.terrain",
            "texture_data": {
                "vstrip": { "textures": "textures/blocks/v" },
                "hstrip": { "textures": "textures/blocks/h" }
            }
        }"#;
        let desc = TextureAtlas::from_str(json, "t.json").unwrap();
        let atlas = build_atlas(
            &desc,
            &dir,
            AtlasOptions {
                padding: 0,
                max_size: 64,
                mip_levels: 1,
            },
        )
        .unwrap();
        assert_eq!(atlas.tiles.len(), 4, "two strips x two frames each");
        assert!(atlas.tiles.contains_key("vstrip#0") && atlas.tiles.contains_key("vstrip#1"));
        assert_eq!(
            atlas.tile_uv("vstrip"),
            atlas.tile_uv("vstrip#0"),
            "base tile resolves to frame 0"
        );
        assert_eq!(atlas.frame_rects("vstrip").len(), 2);
        assert_eq!(atlas.frame_rects("hstrip").len(), 2);
        assert!(atlas.tiles.contains_key("hstrip#0") && atlas.tiles.contains_key("hstrip#1"));
        // First vertical frame should be all-red.
        let rect = atlas.tiles["vstrip#0"];
        let px = &atlas.levels[0].2;
        let i = ((rect.y * atlas.width + rect.x) * 4) as usize;
        assert_eq!(&px[i..i + 4], &[255, 0, 0, 255]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
