//! Android graphics glue: window → wgpu surface → `RendererCore` → cube scene.
//!
//! Phase 3 scope: replace the Phase 2 triangle with the deterministic
//! textured cube scene (camera, atlas-sampled material, depth testing). The
//! scene content is loaded from the APK's own assets (`fixtures/`, BREAD's
//! synthetic fixtures — the APK ships no Mojang content; see
//! docs/decisions/android-runtime-decisions.md).
//!
//! Decisions (ADR-0002/0003): Vulkan only; Fifo present; surface created on
//! InitWindow, dropped on TerminateWindow; fatal failures logged at FATAL and
//! returned to the glue (no silent black screens).

use std::ffi::CString;
use std::io::Read as _;
use std::time::Instant;

use android_activity::ndk::asset::AssetManager;
use android_activity::ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, DisplayHandle, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    WindowHandle,
};

use bread_render::{FrameDiagnostics, GpuScene, RendererCore, Scene, SurfaceRenderer};
use bread_resources::{AtlasOptions, TextureAtlas, build_atlas_with, image_bytes_to_rgba8};

/// Owned carrier for the raw handles wgpu needs; owns the `ANativeWindow`
/// reference clone so the surface may be held arbitrarily long.
pub struct AndroidGraphicsTarget(NativeWindow);

impl AndroidGraphicsTarget {
    pub fn new(window: NativeWindow) -> Self {
        Self(window)
    }
}

impl HasWindowHandle for AndroidGraphicsTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for AndroidGraphicsTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: the Android display handle carries no data and is always valid.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new()))
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AndroidError {
    /// APK asset is unreadable or absent.
    #[error("failed to read APK asset `{0}`")]
    Asset(String),

    /// Asset I/O failure mid-read.
    #[error("I/O error reading APK asset `{path}`: {source}")]
    AssetIo {
        path: String,
        source: std::io::Error,
    },

    /// Resource layer failure (atlas parse/pack).
    #[error(transparent)]
    Resource(#[from] bread_resources::ResourceError),

    /// Atlas packing failure.
    #[error(transparent)]
    Atlas(#[from] bread_resources::AtlasError),

    /// Renderer failure.
    #[error(transparent)]
    Render(#[from] bread_render::RenderError),
}

/// Read an APK asset fully into memory.
fn read_asset(assets: &AssetManager, path: &str) -> Result<Vec<u8>, AndroidError> {
    let cstr = CString::new(path).map_err(|_| AndroidError::Asset(path.to_owned()))?;
    let mut asset = assets
        .open(&cstr)
        .ok_or_else(|| AndroidError::Asset(path.to_owned()))?;
    let mut bytes = Vec::new();
    asset
        .read_to_end(&mut bytes)
        .map_err(|e| AndroidError::AssetIo {
            path: path.to_owned(),
            source: e,
        })?;
    Ok(bytes)
}

/// Load the embedded fixture atlas from APK assets. The APK ships only
/// BREAD's own synthetic fixtures; the loading path is exactly what a real
/// resource pack would use, minus the files.
fn load_fixture_atlas(assets: &AssetManager) -> Result<bread_resources::AtlasImage, AndroidError> {
    let desc_src = read_asset(assets, "fixtures/atlas.json")?;
    let desc_src = String::from_utf8(desc_src)
        .map_err(|e| AndroidError::Asset(format!("fixtures/atlas.json is not UTF-8: {e}")))?;
    let desc = TextureAtlas::from_str(&desc_src, "fixtures/atlas.json")?;

    let atlas = build_atlas_with(
        &desc,
        AtlasOptions {
            padding: 2,
            max_size: 64,
            mip_levels: 4,
        },
        &|frame| {
            let path = |p: &str| format!("fixtures/{p}");
            // Paths in the pack omit the extension; fixtures are PNGs.
            let rel = if std::path::Path::new(&frame.path).extension().is_some() {
                path(&frame.path)
            } else {
                path(&format!("{}.png", frame.path))
            };
            let bytes =
                read_asset(assets, &rel).map_err(|e| bread_resources::AtlasError::TileLoad {
                    key: frame.path.clone(),
                    path: rel.clone().into(),
                    message: e.to_string(),
                })?;
            image_bytes_to_rgba8(&bytes, &frame.path, &rel)
        },
    )?;

    for warning in &atlas.warnings {
        tracing::warn!("fixture atlas: {warning}");
    }
    tracing::info!(
        tiles = atlas.tiles.len(),
        levels = atlas.levels.len(),
        size = atlas.width,
        "fixture atlas packed"
    );
    Ok(atlas)
}

/// Everything the activity needs to draw the cube scene.
pub struct AndroidRenderer {
    core: RendererCore,
    surface: SurfaceRenderer,
    gpu_scene: GpuScene,
    diagnostics: FrameDiagnostics,
}

impl AndroidRenderer {
    /// Full bootstrap: assets → atlas → instance/surface/adapter/device →
    /// scene upload. Any failure is an error; the caller logs FATAL.
    pub fn new(window: NativeWindow, assets: &AssetManager) -> Result<Self, AndroidError> {
        let width = window.width().max(0) as u32;
        let height = window.height().max(0) as u32;

        // Load and pack the fixture atlas before touching the GPU.
        let atlas_image = load_fixture_atlas(assets)?;

        // Surface first (wgpu requires adapter/surface compatibility).
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);
        let target = AndroidGraphicsTarget::new(window);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::from(target))
            .map_err(|e| bread_render::RenderError::Texture(format!("create_surface: {e}")))?;

        let core = RendererCore::with_surface(instance, &surface)?;
        let atlas = core.upload_atlas("bread-fixture-atlas", &atlas_image)?;
        let faces = Scene::fixture_faceset(&atlas_image);
        let scene = Scene::cube_fixture(width as f32 / height.max(1) as f32, faces);
        let gpu_scene = core.upload_scene(&scene, &atlas);
        let surface = SurfaceRenderer::new(surface, &core, width.max(1), height.max(1));

        Ok(Self {
            core,
            surface,
            gpu_scene,
            diagnostics: FrameDiagnostics::new(),
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.core, width, height);
    }

    pub fn size(&self) -> (u32, u32) {
        self.surface.size()
    }

    /// Render one frame; false when skipped. Logs the 1 Hz stats line itself
    /// (target `BREAD-frame`).
    pub fn render(&mut self) -> bool {
        let start = Instant::now();
        let ok =
            self.surface
                .render_frame(&self.core, &self.gpu_scene, &mut self.diagnostics, start);
        if let Some((frame, fps, avg_ms)) = self.diagnostics.one_second_report() {
            tracing::info!(
                target: "BREAD-frame",
                frame,
                fps = format_args!("{fps:.1}"),
                avg_frame_ms = format_args!("{avg_ms:.2}"),
                "frame report"
            );
        }
        ok
    }
}
