//! Android graphics glue: APK assets → Game → RenderWorld → frame loop.
//!
//! Phase 4 scope: render the engine's fixture world — the real chunk-meshing
//! path (world → mesher → MeshStore → frustum-culled draws), not a bespoke
//! scene. APK ships only BREAD's synthetic fixtures (assets/fixtures/).
//!
//! Decisions (ADR-0002/0003/0004): Vulkan only; FIFO present; surface created
//! on InitWindow, dropped on TerminateWindow; fatal failures logged at FATAL
//! and returned to the glue (no silent black screens).

use std::ffi::CString;
use std::io::Read as _;
use std::time::Instant;

use android_activity::ndk::asset::AssetManager;
use android_activity::ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, DisplayHandle, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    WindowHandle,
};

use bread_render::{FrameDiagnostics, RenderWorld, RendererCore, SurfaceRenderer};
use bread_resources::{
    AtlasOptions, BlockTable, TextureAtlas, build_atlas_with, image_bytes_to_rgba8,
};
use bread_runtime::game::Game;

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

    /// Resource layer failure (block table / atlas parse/pack).
    #[error(transparent)]
    Resource(#[from] bread_resources::ResourceError),

    /// Atlas packing failure.
    #[error(transparent)]
    Atlas(#[from] bread_resources::AtlasError),

    /// Runtime layer failure (fixture world/art build).
    #[error(transparent)]
    Runtime(#[from] bread_runtime::RuntimeError),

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

/// Load the embedded fixture assets from APK assets: block table, atlas
/// description, tile images. The APK ships only BREAD's synthetic fixtures;
/// the loading path is exactly what a real resource pack would use.
fn load_fixture_assets(
    assets: &AssetManager,
) -> Result<(BlockTable, bread_resources::AtlasImage), AndroidError> {
    let table_src = read_asset(assets, "fixtures/block_table.json")?;
    let table_src = String::from_utf8(table_src)
        .map_err(|e| AndroidError::Asset(format!("fixtures/block_table.json is not UTF-8: {e}")))?;
    let table = BlockTable::from_str(&table_src, "fixtures/block_table.json")?;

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
    Ok((table, atlas))
}

/// Everything the activity needs to draw the fixture world.
pub struct AndroidRenderer {
    core: RendererCore,
    surface: SurfaceRenderer,
    game: Game,
    render_world: RenderWorld,
    diagnostics: FrameDiagnostics,
}

impl AndroidRenderer {
    /// Full bootstrap: assets → table/atlas → instance/surface/device →
    /// world mesh → scene upload. Any failure is an error; the caller logs FATAL.
    pub fn new(window: NativeWindow, assets: &AssetManager) -> Result<Self, AndroidError> {
        let width = window.width().max(0) as u32;
        let height = window.height().max(0) as u32;

        // Load fixture assets and build the authoritative world.
        let (table, atlas_image) = load_fixture_assets(assets)?;
        let mut game = Game::new(&table, &atlas_image)?;

        // Surface first (wgpu requires adapter/surface compatibility).
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);
        let target = AndroidGraphicsTarget::new(window);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::from(target))
            .map_err(|e| bread_render::RenderError::Texture(format!("create_surface: {e}")))?;

        let core = RendererCore::with_surface(instance, &surface)?;

        let clear = game.clear_color();
        let clear = wgpu::Color {
            r: clear[0],
            g: clear[1],
            b: clear[2],
            a: clear[3],
        };
        let mut render_world = RenderWorld::new(&core, &atlas_image, clear)?;

        let updates = game.frame_update();
        let stats = render_world.replace_meshes(&core, updates);
        tracing::info!(
            sections_rebuilt = stats.sections_rebuilt,
            bytes_uploaded = stats.bytes_uploaded,
            mesh_ms = format_args!("{:.2}", stats.elapsed.as_secs_f64() * 1000.0),
            "initial world meshes uploaded"
        );

        let surface = SurfaceRenderer::new(surface, &core, width.max(1), height.max(1));

        Ok(Self {
            core,
            surface,
            game,
            render_world,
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

        // Re-mesh dirty sections; usually zero work after the first frame.
        let updates = self.game.frame_update();
        if !updates.is_empty() {
            let stats = self.render_world.replace_meshes(&self.core, updates);
            tracing::debug!(
                sections_rebuilt = stats.sections_rebuilt,
                bytes_uploaded = stats.bytes_uploaded,
                "world re-meshed"
            );
        }

        let (w, h) = self.surface.size();
        let aspect = w as f32 / h.max(1) as f32;
        let view_projection = self.game.view_projection(aspect);
        self.render_world.set_camera(&self.core, view_projection);

        let ok = self.surface.render_frame(
            &self.core,
            &self.render_world,
            view_projection,
            &mut self.diagnostics,
            start,
        );
        if let Some((frame, fps, avg_ms, stats)) = self.diagnostics.one_second_report() {
            tracing::info!(
                target: "BREAD-frame",
                frame,
                fps = format_args!("{fps:.1}"),
                avg_frame_ms = format_args!("{avg_ms:.2}"),
                visible = stats.visible_sections,
                culled = stats.culled_sections,
                draw_calls = stats.draw_calls,
                verts = stats.vertices,
                tris = stats.indices / 3,
                "frame report"
            );
        }
        ok
    }
}
