//! Texture creation and upload.
//!
//! BREAD is pixel-art faithful: sampling uses NEAREST filtering, address
//! mode is supplied by the caller (ClampToEdge for atlases — no wrapping at
//! tile borders). Mip levels are consumed from the atlas builder; nothing is
//! generated on GPU here.

use bread_resources::AtlasImage;

use crate::error::RenderError;

/// A GPU texture with its view and sampler. Owned exclusively by its
/// creator (`RendererCore`); there is no other owner by design.
pub struct Texture2D {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    /// The texture's GPU format. Colour data is sRGB; PBR data channels are
    /// linear (`Rgba8Unorm`) and must never be gamma-decoded.
    pub format: wgpu::TextureFormat,
}

impl Texture2D {
    /// Upload pre-mipped RGBA8 levels. Validates non-empty levels and
    /// non-increasing dimensions. Albedo colour data is sampled as sRGB.
    pub fn from_rgba8_levels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        levels: &[(u32, u32, Vec<u8>)],
        filter: wgpu::FilterMode,
        address: wgpu::AddressMode,
    ) -> Result<Self, RenderError> {
        Self::from_rgba8_levels_with_format(
            device,
            queue,
            label,
            levels,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            filter,
            address,
        )
    }

    /// Upload pre-mipped RGBA8 levels with an explicit GPU format.
    ///
    /// Use [`wgpu::TextureFormat::Rgba8UnormSrgb`] for colour and
    /// [`wgpu::TextureFormat::Rgba8Unorm`] for data channels (MER/normal),
    /// which carry meaning, not colour.
    #[allow(clippy::too_many_arguments)]
    pub fn from_rgba8_levels_with_format(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        levels: &[(u32, u32, Vec<u8>)],
        format: wgpu::TextureFormat,
        filter: wgpu::FilterMode,
        address: wgpu::AddressMode,
    ) -> Result<Self, RenderError> {
        let (width, height, _) = levels
            .first()
            .ok_or_else(|| RenderError::Texture("at least one mip level is required".into()))?;
        for level in levels.windows(2) {
            let (w0, h0) = (level[0].0, level[0].1);
            let (w1, h1) = (level[1].0, level[1].1);
            if w1 > w0 || h1 > h0 {
                return Err(RenderError::Texture(format!(
                    "mip levels must not grow: {w0}x{h0} -> {w1}x{h1}"
                )));
            }
            if level[0].2.len() != (w0 * h0 * 4) as usize
                || level[1].2.len() != (w1 * h1 * 4) as usize
            {
                return Err(RenderError::Texture(
                    "mip level byte size does not match dimensions".into(),
                ));
            }
        }

        let mip_levels = levels.len() as u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: *width,
                height: *height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            // COPY_SRC keeps GPU contents inspectable (diagnostics/readback
            // tests); it costs no extra memory.
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        for (i, (w, h, px)) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: i as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                px,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(*h),
                },
                wgpu::Extent3d {
                    width: *w,
                    height: *h,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(&format!("{label}-sampler")),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        Ok(Self {
            texture,
            view,
            sampler,
            width: *width,
            height: *height,
            mip_levels,
            format,
        })
    }

    /// Upload a single-level CPU image as a **linear** data texture.
    ///
    /// Data channels (metalness/emissive/roughness/subsurface, normals) must
    /// not be sRGB-decoded, so this always uses `Rgba8Unorm`.
    pub fn from_cpu_image(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        image: &bread_resources::CpuImage,
    ) -> Result<Self, RenderError> {
        if !image.is_well_formed() {
            return Err(RenderError::Texture(format!(
                "{label}: malformed CPU image ({}x{}, {} bytes)",
                image.width,
                image.height,
                image.pixels.len()
            )));
        }
        Self::from_rgba8_levels_with_format(
            device,
            queue,
            label,
            &[(image.width, image.height, image.pixels.clone())],
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::FilterMode::Nearest,
            wgpu::AddressMode::ClampToEdge,
        )
    }

    /// Upload a data [`AtlasImage`] (single or multi-level) as **linear**
    /// channels (`Rgba8Unorm`): MER/normal values are data, not colour.
    pub fn from_atlas_linear(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        atlas: &AtlasImage,
    ) -> Result<Self, RenderError> {
        let levels: Vec<(u32, u32, Vec<u8>)> = atlas
            .levels
            .iter()
            .map(|(w, h, px)| (*w, *h, px.clone()))
            .collect();
        Self::from_rgba8_levels_with_format(
            device,
            queue,
            label,
            &levels,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::FilterMode::Nearest,
            wgpu::AddressMode::ClampToEdge,
        )
    }

    /// Upload a colour [`AtlasImage`] (all levels) with NEAREST filtering and
    /// CLAMP_TO_EDGE addressing.
    pub fn from_atlas(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        atlas: &AtlasImage,
    ) -> Result<Self, RenderError> {
        let levels: Vec<(u32, u32, Vec<u8>)> = atlas
            .levels
            .iter()
            .map(|(w, h, px)| (*w, *h, px.clone()))
            .collect();
        Self::from_rgba8_levels(
            device,
            queue,
            label,
            &levels,
            wgpu::FilterMode::Nearest,
            wgpu::AddressMode::ClampToEdge,
        )
    }
}
