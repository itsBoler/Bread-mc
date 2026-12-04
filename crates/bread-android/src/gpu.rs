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

/// Terrain columns generated per frame when terrain is enabled (bounded work).
const TERRAIN_CHUNKS_PER_FRAME: usize = 1;

use android_activity::input::{MotionAction, MotionEvent};
use android_activity::ndk::asset::AssetManager;
use android_activity::ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, DisplayHandle, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    WindowHandle,
};

use bread_core::grid::BlockPos;
use bread_render::{
    AnimationStats, FrameDiagnostics, RenderWorld, RendererCore, SurfaceRenderer, VisualTickClock,
};
use bread_resources::{
    AtlasOptions, BlockTable, ClientBiome, Climate, ColormapLibrary, FlipbookLibrary,
    LoadedTextureSet, TextureAtlas, TextureSet, build_atlas_with, image_bytes_to_rgba8,
    parse_client_biome, parse_climate, parse_world_lighting,
};
use bread_runtime::game::{Game, GameAssets};
use bread_runtime::{ItemEvent, PlayerInput, TouchInput};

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

/// Asset path for `rel` under `assets/`, preferring a scene-specific
/// subdirectory (`fixtures/<scene>/<rel>`) and falling back to the shared
/// base fixtures (`fixtures/<rel>`). This is how an isolated validation scene
/// (e.g. `s7`) ships its own animated tiles while reusing the base fixture
/// textures.
fn scene_rel(scene: &str, rel: &str) -> String {
    if scene.is_empty() {
        format!("fixtures/{rel}")
    } else {
        format!("fixtures/{scene}/{rel}")
    }
}

/// Read one asset, trying the scene-prefixed path first then the base
/// fixtures. Used for atlas tiles that a scene overrides (e.g. `s7_anim`)
/// while every other tile still resolves from the shared fixtures.
fn read_scene_asset(
    assets: &AssetManager,
    scene: &str,
    rel: &str,
) -> Result<Vec<u8>, AndroidError> {
    let primary = scene_rel(scene, rel);
    if let Ok(bytes) = read_asset(assets, &primary) {
        return Ok(bytes);
    }
    if !scene.is_empty() {
        let fallback = scene_rel("", rel);
        if let Ok(bytes) = read_asset(assets, &fallback) {
            return Ok(bytes);
        }
        return Err(AndroidError::Asset(fallback));
    }
    Err(AndroidError::Asset(primary))
}

/// Load the embedded fixture assets from APK assets: block table, atlas
/// description, tile images, biome definition and colour maps. The APK ships
/// only BREAD's synthetic fixtures; the loading path is exactly what a real
/// resource pack would use.
///
/// `scene` selects an isolated validation scene (e.g. `"s7"`). Empty means
/// the default fixture scene; both ship only BREAD-authored fixtures.
fn load_fixture_assets(assets: &AssetManager, scene: &str) -> Result<GameAssets, AndroidError> {
    let table_src = read_scene_asset(assets, scene, "block_table.json")?;
    let table_src = String::from_utf8(table_src).map_err(|e| {
        AndroidError::Asset(format!(
            "{}: not UTF-8",
            scene_rel(scene, "block_table.json")
        ))
    })?;
    let table = BlockTable::from_str(&table_src, &scene_rel(scene, "block_table.json"))?;

    let desc_src = read_scene_asset(assets, scene, "atlas.json")?;
    let desc_src = String::from_utf8(desc_src).map_err(|e| {
        AndroidError::Asset(format!("{}: not UTF-8", scene_rel(scene, "atlas.json")))
    })?;
    let desc = TextureAtlas::from_str(&desc_src, &scene_rel(scene, "atlas.json"))?;

    let atlas = build_atlas_with(
        &desc,
        AtlasOptions {
            padding: 2,
            max_size: 128,
            mip_levels: 4,
        },
        &|frame| {
            let rel = if std::path::Path::new(&frame.path).extension().is_some() {
                frame.path.clone()
            } else {
                format!("{}.png", frame.path)
            };
            let bytes = read_scene_asset(assets, scene, &rel).map_err(|e| {
                bread_resources::AtlasError::TileLoad {
                    key: frame.path.clone(),
                    path: rel.clone().into(),
                    message: e.to_string(),
                }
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

    // Biome definition + climate + colour maps (biome colours are resource
    // data, kept apart from the base textures).
    let client_src = read_asset(assets, "fixtures/biomes/bread_plains.client_biome.json")?;
    let client_src = String::from_utf8(client_src).map_err(|e| {
        AndroidError::Asset(format!(
            "fixtures/biomes/bread_plains.client_biome.json: {e}"
        ))
    })?;
    let client_biome: ClientBiome =
        parse_client_biome(&client_src, "bread_plains.client_biome.json")?;

    let climate_src = read_asset(assets, "fixtures/biomes/bread_plains.biome.json")?;
    let climate_src = String::from_utf8(climate_src).map_err(|e| {
        AndroidError::Asset(format!("fixtures/biomes/bread_plains.biome.json: {e}"))
    })?;
    let climate: Climate = parse_climate(&climate_src, "bread_plains.biome.json")?;

    let colormaps = load_colormaps(assets)?;
    let pbr_sets = load_pbr_sets(assets)?;

    let lighting_src = read_asset(assets, "fixtures/lighting.json")?;
    let lighting_src = String::from_utf8(lighting_src)
        .map_err(|e| AndroidError::Asset(format!("fixtures/lighting.json is not UTF-8: {e}")))?;
    let lighting = parse_world_lighting(&lighting_src, "fixtures/lighting.json")?;

    let flipbooks = load_flipbooks(assets, scene)?;

    Ok(GameAssets {
        table,
        atlas,
        client_biome,
        climate,
        colormaps,
        pbr_sets,
        lighting,
        flipbooks,
    })
}

fn load_flipbooks(assets: &AssetManager, scene: &str) -> Result<FlipbookLibrary, AndroidError> {
    let path = scene_rel(scene, "flipbook_textures.json");
    let Ok(src) = read_asset(assets, &path) else {
        // A scene with no flipbook file runs without animation.
        return Ok(FlipbookLibrary::default());
    };
    let src = String::from_utf8(src)
        .map_err(|e| AndroidError::Asset(format!("{path} is not UTF-8: {e}")))?;
    FlipbookLibrary::from_str(&src, &path).map_err(AndroidError::from)
}

/// Load `fixtures/pbr/*.texture_set.json` and every layer it references
/// (album colour, MER, normal) into CPU images.
///
/// Missing texture-set assets mean "this APK ships no PBR data" and yield an
/// empty map; once a set file exists, all of its references must resolve.
fn load_pbr_sets(
    assets: &AssetManager,
) -> Result<std::collections::BTreeMap<String, LoadedTextureSet>, AndroidError> {
    // APK fixtures are BREAD-authored and fixed; list them explicitly (the
    // asset API offers no recursive directory walk on every API level).
    const SETS: [&str; 6] = [
        "face_top",
        "pbr_metal",
        "pbr_rough",
        "pbr_emissive",
        "pbr_normal",
        "pbr_foliage",
    ];
    let mut sets = std::collections::BTreeMap::new();
    for name in SETS {
        let path = format!("fixtures/pbr/{name}.texture_set.json");
        let Ok(src) = read_asset(assets, &path) else {
            continue; // optional fixture set
        };
        let src = String::from_utf8(src)
            .map_err(|e| AndroidError::Asset(format!("{path} is not UTF-8: {e}")))?;
        let set = TextureSet::parse(&src, &path)?;
        let loaded = set.load_images_with(|texture| {
            read_asset(assets, &format!("fixtures/pbr/{texture}.png")).ok()
        })?;
        tracing::info!(
            set = %path,
            color = loaded.color.width,
            mer = ?loaded.mer.as_ref().map(|m| (m.width, m.height)),
            normal = ?loaded.normal.as_ref().map(|n| (n.width, n.height)),
            "texture set decoded (CPU)"
        );
        sets.insert(format!("fixtures/pbr/{name}"), loaded);
    }
    Ok(sets)
}

/// Load the colour maps shipped in `assets/fixtures/colormap/` (names are
/// colour-map names; the files are PNGs).
fn load_colormaps(assets: &AssetManager) -> Result<ColormapLibrary, AndroidError> {
    let mut maps = std::collections::BTreeMap::new();
    for name in ["grass", "swamp_grass", "foliage"] {
        let path = format!("fixtures/colormap/{name}.png");
        let Ok(bytes) = read_asset(assets, &path) else {
            continue; // optional map
        };
        let (width, height, pixels) = image_bytes_to_rgba8(&bytes, name, &path)
            .map_err(|e| AndroidError::Asset(format!("{path}: {e}")))?;
        maps.insert(
            name.to_owned(),
            bread_resources::Colormap {
                name: name.to_owned(),
                width,
                height,
                pixels,
            },
        );
    }
    Ok(ColormapLibrary::from_maps(maps))
}

/// Everything the activity needs to draw the fixture world.
pub struct AndroidRenderer {
    core: RendererCore,
    surface: SurfaceRenderer,
    game: Game,
    render_world: RenderWorld,
    diagnostics: FrameDiagnostics,
    /// Visual animation clock: fixed 20 Hz, independent of frame rate, with a
    /// bounded stall clamp and pause/reset semantics.
    animation_clock: VisualTickClock,
    animation_tick: u64,
    last_animation_frame: Instant,
    touch: TouchInput,
    sim_accum: std::time::Duration,
    last_sim_frame: Instant,
    sim_tick: u64,
    player_data_path: Option<std::path::PathBuf>,
}

impl AndroidRenderer {
    /// Full bootstrap: assets → table/atlas → instance/surface/device →
    /// world mesh → scene upload. Any failure is an error; the caller logs FATAL.
    pub fn new(
        window: NativeWindow,
        assets: &AssetManager,
        player_data_dir: Option<std::path::PathBuf>,
        touch_size: (u32, u32),
    ) -> Result<Self, AndroidError> {
        let width = window.width().max(0) as u32;
        let height = window.height().max(0) as u32;

        // An optional marker file (`<data_dir>/bread.scene`) selects a scene
        // outside normal gameplay (e.g. the isolated S7 validation scene).
        // Absent or unreadable → the default fixture scene.
        let scene = player_data_dir
            .as_ref()
            .and_then(|dir| std::fs::read_to_string(dir.join("bread.scene")).ok())
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if !scene.is_empty() {
            tracing::info!(scene, "scene marker selected");
        }

        // Load fixture assets and build the authoritative world.
        let game_assets = load_fixture_assets(assets, &scene)?;
        let atlas_image = game_assets.atlas.clone();
        let mut game = Game::new(game_assets)?;

        // Place a test redstone circuit for in-app validation of block
        // placement, redstone simulation, and mesh updates. The circuit is:
        // torch (power) → wire (conductor) → lamp (consumer). When the torch
        // powers the wire, the lamp should light up.
        let torch_state = game
            .registry
            .find("bread:redstone_torch")
            .expect("redstone_torch not in registry");
        let wire_state = game
            .registry
            .find("bread:redstone_wire")
            .expect("redstone_wire not in registry");
        let lamp_off_state = game
            .registry
            .find("bread:redstone_lamp_off")
            .expect("redstone_lamp_off not in registry");

        // Place torch (power source) at (20, 5, 24)
        game.set_block(BlockPos::new(20, 5, 24), torch_state)
            .expect("place redstone torch");
        // Place wire at (21, 5, 24) - conductor
        game.set_block(BlockPos::new(21, 5, 24), wire_state)
            .expect("place redstone wire");
        // Place lamp at (22, 5, 24) - consumer, should light up when powered
        game.set_block(BlockPos::new(22, 5, 24), lamp_off_state)
            .expect("place redstone lamp");

        tracing::info!(
            "placed redstone test circuit: torch at (20,5,24), wire at (21,5,24), lamp at (22,5,24)"
        );

        // Place a vanilla dynamic redstone circuit for in-app validation:
        // comparator (subtract, back=15 side=10 → output 5) → wire → repeater
        // → wire → lamp. Comparator output of 5 activates the repeater after
        // its delay; repeater emits strength 15 downstream.
        let comparator_state = game
            .registry
            .find("minecraft:unpowered_comparator[minecraft:cardinal_direction=east,output_lit_bit=false,output_subtract_bit=true]")
            .expect("comparator not in registry");
        let repeater_state = game
            .registry
            .find(
                "minecraft:unpowered_repeater[minecraft:cardinal_direction=east,repeater_delay=0]",
            )
            .expect("repeater not in registry");
        let lamp_off_state = game
            .registry
            .find("minecraft:redstone_lamp")
            .expect("redstone_lamp not in registry");

        // Back source: redstone_block at (28,5,24) → comparator back at (29,5,24) = 15
        game.set_block(
            BlockPos::new(28, 5, 24),
            game.registry
                .find("minecraft:redstone_block")
                .expect("redstone_block not in registry"),
        )
        .expect("place comparator back source");
        // Side source: wire chain going north from redstone_block at (29,5,30)
        // → wires at (29,5,29)..(29,5,25) = side input 10 at comparator south face
        game.set_block(
            BlockPos::new(29, 5, 30),
            game.registry
                .find("minecraft:redstone_block")
                .expect("redstone_block not in registry"),
        )
        .expect("place comparator side source");
        for zz in 25..=29 {
            game.set_block(
                BlockPos::new(29, 5, zz),
                game.registry
                    .find("minecraft:redstone_wire[redstone_east=none,redstone_north=none,redstone_signal=0,redstone_south=none,redstone_west=none]")
                    .expect("wire not in registry"),
            )
            .expect("place side wire");
        }
        // Comparator at (29,5,24) facing east, subtract mode
        game.set_block(BlockPos::new(29, 5, 24), comparator_state)
            .expect("place comparator");
        // Wire from comparator output at (30,5,24)
        game.set_block(BlockPos::new(30, 5, 24), game.registry.find("minecraft:redstone_wire[redstone_east=none,redstone_north=none,redstone_signal=0,redstone_south=none,redstone_west=none]").expect("wire not in registry"))
            .expect("place comparator output wire");
        // Repeater at (31,5,24) facing east
        game.set_block(BlockPos::new(31, 5, 24), repeater_state)
            .expect("place repeater");
        // Wire from repeater output at (32,5,24)
        game.set_block(BlockPos::new(32, 5, 24), game.registry.find("minecraft:redstone_wire[redstone_east=none,redstone_north=none,redstone_signal=0,redstone_south=none,redstone_west=none]").expect("wire not in registry"))
            .expect("place repeater output wire");
        // Lamp at (33,5,24)
        game.set_block(BlockPos::new(33, 5, 24), lamp_off_state)
            .expect("place lamp");

        tracing::info!(
            "placed vanilla dynamic circuit: redstone_block at (28,5,24) → comparator at (29,5,24) → wire at (30,5,24) → repeater at (31,5,24) → wire at (32,5,24) → lamp at (33,5,24); side wire chain at (29,5,30)..(29,5,25), side input=10, comparator output=5"
        );

        let player_data_path = player_data_dir.map(|dir| dir.join("bread_player.dat"));
        if let Some(path) = &player_data_path {
            match std::fs::read(path) {
                Ok(bytes) => match game.restore_player_state(&bytes) {
                    Ok(()) => tracing::info!(path = %path.display(), "player state restored"),
                    Err(e) => tracing::warn!("player state restore failed: {e}"),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    tracing::info!("no saved player state; using defaults");
                }
                Err(e) => tracing::warn!("player state read failed: {e}"),
            }
        }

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
        let mut render_world = RenderWorld::new_with_pbr(
            &core,
            &atlas_image,
            Some(&game.mer_atlas),
            Some(&game.normal_atlas),
            clear,
        )?;
        render_world.set_animations(game.animations.clone());
        render_world.set_lighting(&core, game.lighting);
        tracing::info!(
            lighting = ?game.lighting,
            "world lighting applied"
        );
        tracing::info!(
            sets = game.pbr_sets.len(),
            mer = ?(game.mer_atlas.width, game.mer_atlas.height),
            normal = ?(game.normal_atlas.width, game.normal_atlas.height),
            shader_samples_pbr = render_world.materials.shader_samples_pbr(),
            "PBR data atlases bound to the shading pipelines"
        );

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
            animation_clock: VisualTickClock::new(20),
            animation_tick: 0,
            last_animation_frame: Instant::now(),
            touch: TouchInput::new(touch_size.0.max(1), touch_size.1.max(1)),
            sim_accum: std::time::Duration::ZERO,
            last_sim_frame: Instant::now(),
            sim_tick: 0,
            player_data_path,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.core, width, height);
    }

    /// MotionEvent coordinates are content-relative; keep touch zones aligned
    /// with the activity content rect rather than the full display.
    pub fn set_touch_size(&mut self, width: u32, height: u32) {
        self.touch.resize(width.max(1), height.max(1));
    }

    /// Persist the player pose + hotbar to app-private storage.
    pub fn save_player_state(&self) {
        let Some(path) = &self.player_data_path else {
            return;
        };
        match self.game.player_state_bytes() {
            Ok(bytes) => {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = std::fs::write(path, bytes) {
                    tracing::warn!("player state write failed: {e}");
                }
            }
            Err(e) => tracing::warn!("player state encode failed: {e}"),
        }
    }

    /// Drop any pending visual-animation time when the activity is paused so
    /// the pause gap is not replayed as a catch-up burst on resume.
    pub fn on_animation_pause(&mut self) {
        self.animation_clock.discard_pending();
        tracing::debug!("animation clock pending time discarded on pause");
    }

    /// Drop any pending visual-animation time when the activity resumes and
    /// re-anchor the wall-clock sample so the resume gap does not advance the
    /// animation.
    pub fn on_animation_resume(&mut self) {
        self.animation_clock.discard_pending();
        self.last_animation_frame = Instant::now();
        tracing::debug!("animation clock pending time discarded on resume");
    }

    /// Feed one Android motion event into the platform-neutral touch layout.
    pub fn on_motion(&mut self, event: &MotionEvent<'_>) {
        match event.action() {
            MotionAction::Down | MotionAction::PointerDown => {
                let pointer = event.pointer_at_index(event.pointer_index());
                let (x, y) = (pointer.x(), pointer.y());
                tracing::info!(x, y, "touch down");
                self.touch.down(pointer.pointer_id(), x, y);
            }
            MotionAction::Move => {
                for pointer in event.pointers() {
                    self.touch
                        .move_pointer(pointer.pointer_id(), pointer.x(), pointer.y());
                }
            }
            MotionAction::Up | MotionAction::PointerUp => {
                let pointer = event.pointer_at_index(event.pointer_index());
                self.touch.up(pointer.pointer_id());
            }
            MotionAction::Cancel => self.touch.cancel(),
            _ => {}
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.surface.size()
    }

    /// Render one frame; false when skipped. Logs the 1 Hz stats line itself
    /// (target `BREAD-frame`).
    pub fn render(&mut self) -> bool {
        let start = Instant::now();

        // Visual texture animation clock: fixed 20 Hz, independent of the
        // simulation and of frame rate. A long stall (app suspended, debugger
        // break) is clamped instead of replayed as a catch-up burst; the
        // elapsed wall-clock gap is discarded on pause/resume.
        let now = Instant::now();
        let ticks = self
            .animation_clock
            .advance(now.duration_since(self.last_animation_frame));
        self.last_animation_frame = now;
        if ticks > 0 {
            self.animation_tick += ticks;
            match self
                .render_world
                .advance_animation_with_stats(&self.core, self.animation_tick)
            {
                Ok(stats) => {
                    if stats.changed_tiles > 0 {
                        tracing::info!(
                            target: "BREAD-animation",
                            animation_tick = self.animation_tick,
                            active_tiles = stats.active_tiles,
                            changed_tiles = stats.changed_tiles,
                            uploaded_bytes = stats.uploaded_bytes,
                            cpu_ms = format_args!("{:.2}", stats.cpu.as_secs_f64() * 1000.0),
                            "texture animation frame advanced"
                        );
                    }
                }
                Err(e) => tracing::warn!("texture animation update failed: {e}"),
            }
        }

        // Simulation clock: fixed 20 Hz player ticks, independent of FPS.
        let sim_now = Instant::now();
        self.sim_accum += sim_now.duration_since(self.last_sim_frame);
        self.last_sim_frame = sim_now;
        let look = self.touch.take_look_delta();
        if look != [0.0, 0.0] {
            self.game.apply_touch_look(look);
        }
        if self.touch.take_place() {
            if let Some(pos) = self.game.place_target() {
                tracing::info!(?pos, "block placed");
            }
        }
        if let Some(slot) = self.touch.take_slot() {
            let selected = self.game.select_slot(slot);
            tracing::info!(slot, selected, "hotbar slot selected");
        }
        if self.touch.take_craft_toggle() {
            self.game.toggle_crafting();
            self.touch.set_craft_mode(self.game.crafting_open());
        }
        if let Some((x, y)) = self.touch.take_craft_tap() {
            self.game.handle_craft_tap(x, y);
        }
        let tick = std::time::Duration::from_millis(50);
        while self.sim_accum >= tick {
            self.sim_accum -= tick;
            let m = self.touch.movement();
            self.game.tick_player(PlayerInput {
                forward: m[1],
                strafe: m[0],
                jump: self.touch.jump(),
                ..PlayerInput::default()
            });
            if let Some(pos) = self.game.update_mining(self.touch.break_held(), 0.05) {
                tracing::info!(?pos, "block broken");
            }
            for event in self.game.tick_items(0.05) {
                match event {
                    ItemEvent::PickedUp { state, count, .. } => {
                        tracing::info!(state = state.0, count, "item picked up");
                    }
                    ItemEvent::Despawned { id } => {
                        tracing::info!(id, "item despawned");
                    }
                    ItemEvent::Merged { into, from, count } => {
                        tracing::info!(into, from, count, "items merged");
                    }
                }
            }
            // Step vanilla redstone component state machines (comparator,
            // observer, piston, repeater, torch) each simulation tick.
            self.game.step_vanilla_redstone();

            // Advance the day/night cycle. Rotate the sun direction around the
            // Y axis based on time_of_day (0.0 = midnight, 0.5 = noon).
            self.game.advance_day_night_cycle(0.05);

            self.sim_tick += 1;

            // Log circuit diagnostics before and after repeater activation to
            // capture the full analog signal path: comparator output → wire →
            // repeater (after delay) → wire → lamp.
            if self.sim_tick <= 3 || self.sim_tick == 5 {
                if let Some(diag) = self.game.redstone_circuit_diag() {
                    tracing::info!("{}", diag);
                }
            }
        }

        // Player-centered streaming: load around the player and evict GPU
        // meshes for columns outside the hysteresis band.
        match self.game.update_streaming() {
            Ok(delta) => {
                if !delta.unloaded.is_empty() {
                    let removed = self
                        .render_world
                        .remove_chunks(delta.unloaded.iter().copied());
                    tracing::debug!(
                        chunks = delta.unloaded.len(),
                        meshes = removed,
                        "streamed chunk meshes evicted"
                    );
                }
            }
            Err(e) => tracing::warn!("chunk streaming failed: {e}"),
        }

        // Budgeted terrain generation: fill a bounded number of pending columns
        // per frame (never a whole world synchronously on the gameplay thread).
        if self.game.terrain_enabled() {
            let made = self.game.generate_pending(TERRAIN_CHUNKS_PER_FRAME);
            if made > 0 {
                tracing::debug!(chunks = made, "terrain chunks generated");
            }
        }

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
        let item_mesh = self.game.item_mesh();
        self.render_world.set_items(&self.core, item_mesh);
        let entity_mesh = self.game.entity_mesh();
        self.render_world.set_entities(&self.core, entity_mesh);
        self.render_world
            .set_ui(&self.core, self.game.hud_overlay());

        let ok = self.surface.render_frame(
            &self.core,
            &self.render_world,
            view_projection,
            &mut self.diagnostics,
            start,
        );
        if let Some((frame, fps, avg_ms, stats)) = self.diagnostics.one_second_report() {
            let p = self.game.player();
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
                sim_tick = self.sim_tick,
                player_x = format_args!("{:.2}", p.position[0]),
                player_y = format_args!("{:.2}", p.position[1]),
                player_z = format_args!("{:.2}", p.position[2]),
                yaw_deg = format_args!("{:.1}", p.yaw.to_degrees()),
                pitch_deg = format_args!("{:.1}", p.pitch.to_degrees()),
                on_ground = p.on_ground,
                "frame report"
            );
        }
        ok
    }
}
