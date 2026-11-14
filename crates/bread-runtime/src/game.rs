//! Fixture world game — the engine's first full frame assembly.
//!
//! `Game` owns the authoritative world, the block art resolve, and the
//! incremental mesher. It holds no GPU resources: the platform layer
//! (bread-android) passes loaded pack data in, drives frame updates, and
//! owns the `RenderWorld`.
//!
//! Wiring: APK assets → `AtlasImage` + `BlockTable` (bread-android) →
//! `Game` → `SectionMesher` → meshes → `RenderWorld` (bread-render).

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{
    AnimationCatalog, BlockArt, PerspectiveCamera, SectionMesher, SectionMeshes, TintResolver,
    WorldLighting,
};
use bread_resources::{
    AtlasImage, BiomePalette, BlockTable, ClientBiome, Climate, ColormapLibrary, FlipbookLibrary,
    LoadedTextureSet, WorldLightingSettings, build_data_atlas,
};
use bread_world::{
    BiomeRegistry, StateId, StateRegistry, World, build_fixture_world, fixture_registry,
};
use glam::{Mat4, Vec3};

use crate::error::RuntimeError;
use crate::player::{PlayerConfig, PlayerController, PlayerInput, build_collision_table};

/// Touch look sensitivity (radians per screen pixel). BREAD-defined.
const TOUCH_LOOK_SENSITIVITY: f32 = 0.0035;

/// Spawn on the fixture island facing the shape showcase.
const PLAYER_SPAWN: [f64; 3] = [18.5, 5.0, 24.5];

/// Everything the engine needs to build a frame: the block table, the packed
/// atlas, the biome definition and its colour maps.
///
/// Loaded by the platform layer (APK assets or a directory on disk) and
/// handed to [`Game`] — the runtime itself never touches the filesystem.
pub struct GameAssets {
    pub table: BlockTable,
    pub atlas: AtlasImage,
    pub client_biome: ClientBiome,
    pub climate: Climate,
    pub colormaps: ColormapLibrary,
    /// Decoded PBR texture sets (CPU memory).
    pub pbr_sets: std::collections::BTreeMap<String, LoadedTextureSet>,
    /// BREAD-authored lighting settings (fixture `lighting.json`).
    pub lighting: WorldLightingSettings,
    /// BREAD-authored flipbook metadata (fixture).
    pub flipbooks: FlipbookLibrary,
}

/// The shared fixture world, wired to everything the engine needs for a
/// complete frame without any platform concepts.
pub struct Game {
    /// Authoritative world (fixture island). Renderer never owns it.
    pub world: World,
    /// Fixture registry (air = 0, then bread:* blocks in registration order).
    pub registry: StateRegistry,
    /// Biome identity (world state) — names resolve against `palette`.
    pub biomes: BiomeRegistry,
    /// Biome colours (resource data), resolved once at startup.
    pub palette: BiomePalette,
    /// Decoded PBR texture sets (CPU memory).
    pub pbr_sets: std::collections::BTreeMap<String, LoadedTextureSet>,
    /// World lighting used by the shading pipelines.
    pub lighting: WorldLighting,
    /// Block-texture animation catalog built from the atlas + flipbooks.
    pub animations: AnimationCatalog,
    /// MER data atlas sharing the albedo atlas's UV rects (CPU).
    pub mer_atlas: AtlasImage,
    /// Normal data atlas sharing the albedo atlas's UV rects (CPU).
    pub normal_atlas: AtlasImage,
    art: BlockArt,
    mesher: SectionMesher,
    /// Authoritative player state + per-state collision table.
    player: PlayerController,
    fov_y_radians: f32,
    clear_color: [f64; 4],
}

impl Game {
    /// Build the fixture world: registry, island, biomes, block art, mesher.
    pub fn new(assets: GameAssets) -> Result<Self, RuntimeError> {
        let GameAssets {
            table,
            atlas,
            client_biome,
            climate,
            colormaps,
            pbr_sets,
            lighting,
            flipbooks,
        } = assets;
        let world_lighting = WorldLighting::from_settings(&lighting)?;
        tracing::info!(
            sun_direction = ?world_lighting.sun.direction,
            sun_intensity = world_lighting.sun.intensity,
            ambient_intensity = world_lighting.ambient.intensity,
            sky_intensity = world_lighting.sky_intensity,
            emissive_desaturation = world_lighting.emissive_desaturation,
            "world lighting resolved"
        );

        let registry = fixture_registry();

        let mut world = World::new(StateId(0));
        build_fixture_world(&mut world, &registry);

        // Collision lookup is resolved once from the same canonical state
        // table the renderer uses, so physics cannot drift from block data.
        let colliders = build_collision_table(&registry, &table);

        // Biome identity lives in the world; colours come from the resource
        // layer and are resolved once (not per vertex).
        let mut biomes = BiomeRegistry::new();
        let biome_id = biomes.register(client_biome.identifier.clone());
        for x in 0..32 {
            for z in 0..32 {
                world.set_biome_column(x, z, biome_id);
            }
        }
        let mut client_map = std::collections::BTreeMap::new();
        client_map.insert(client_biome.identifier.clone(), client_biome.clone());
        let mut climate_map = std::collections::BTreeMap::new();
        climate_map.insert(client_biome.identifier.clone(), climate);
        let palette = BiomePalette::resolve(
            &client_map,
            &climate_map,
            &colormaps,
            bread_resources::ColormapIndexing::default(),
        )?;
        tracing::info!(
            biome = %client_biome.identifier,
            grass = ?palette.get(&client_biome.identifier).map(|c| c.grass),
            foliage = ?palette.get(&client_biome.identifier).map(|c| c.foliage),
            colormaps = colormaps.len(),
            "biome palette resolved"
        );

        // PBR data atlases: one layer image per albedo tile key. Tiles with
        // no texture set keep the neutral fallback.
        let mut mer_sources = std::collections::BTreeMap::new();
        let mut normal_sources = std::collections::BTreeMap::new();
        for set in pbr_sets.values() {
            let Some(key) = set.color_name.as_ref() else {
                continue;
            };
            if let Some(mer) = &set.mer {
                mer_sources.insert(key.clone(), mer.clone());
            }
            if let Some(normal) = &set.normal {
                normal_sources.insert(key.clone(), normal.clone());
            }
        }
        let mer_atlas = build_data_atlas(&atlas, &mer_sources, [0, 0, 255, 0])?;
        let normal_atlas = build_data_atlas(&atlas, &normal_sources, [128, 128, 255, 255])?;
        tracing::info!(
            sets = pbr_sets.len(),
            mer_tiles = mer_sources.len(),
            normal_tiles = normal_sources.len(),
            mer_warnings = mer_atlas.warnings.len(),
            normal_warnings = normal_atlas.warnings.len(),
            "PBR data atlases built (CPU)"
        );

        let animations = AnimationCatalog::from_flipbooks(&atlas, &flipbooks);
        tracing::info!(
            flipbooks = flipbooks.len(),
            animated_tiles = animations.len(),
            animated = ?animations.base_tiles().collect::<Vec<_>>(),
            "texture animation catalog built"
        );

        let mut warnings = Vec::new();
        let art = BlockArt::resolve(&registry, &table, &atlas, &mut warnings);
        for warning in &warnings {
            tracing::warn!("block art: {warning}");
        }
        tracing::info!(
            registered = registry.len(),
            resolved = art.resolved_count(),
            world_revision = world.revision(),
            "fixture world built"
        );

        let sections = [
            SectionPos::new(0, 0, 0),
            SectionPos::new(1, 0, 0),
            SectionPos::new(0, 0, 1),
            SectionPos::new(1, 0, 1),
        ];
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty(sections);

        Ok(Self {
            world,
            registry,
            biomes,
            palette,
            pbr_sets,
            lighting: world_lighting,
            animations,
            mer_atlas,
            normal_atlas,
            art,
            mesher,
            player: PlayerController::with_colliders(
                PlayerConfig::default(),
                PLAYER_SPAWN,
                colliders,
            ),
            fov_y_radians: 55.0_f32.to_radians(),
            clear_color: [0.055, 0.075, 0.14, 1.0],
        })
    }

    /// First-person camera at the player's eyes, following yaw/pitch.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let player = self.player.player();
        let eye = player.eye_position(self.player.config());
        let eye = Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32);
        let forward = player.forward();
        let target = eye + Vec3::new(forward[0] as f32, forward[1] as f32, forward[2] as f32);
        PerspectiveCamera::look_at(eye, target, self.fov_y_radians, aspect, 0.1, 400.0)
            .expect("player camera is valid")
            .view_projection()
    }

    /// Apply a touch drag delta (pixels, screen-down positive) to the look.
    pub fn apply_touch_look(&mut self, delta: [f32; 2]) {
        self.player.apply_look(
            delta[0] * TOUCH_LOOK_SENSITIVITY,
            -delta[1] * TOUCH_LOOK_SENSITIVITY,
        );
    }

    /// Advance the player one fixed simulation tick.
    pub fn tick_player(&mut self, input: PlayerInput) {
        self.player.tick(&self.world, input);
    }

    pub fn player(&self) -> &crate::player::Player {
        self.player.player()
    }

    /// Clear color for the fixture view.
    pub fn clear_color(&self) -> [f64; 4] {
        self.clear_color
    }

    /// Re-mesh dirty sections; returns only what changed this tick.
    pub fn frame_update(&mut self) -> Vec<(SectionPos, SectionMeshes)> {
        let resolver = TintResolver {
            biomes: &self.biomes,
            palette: &self.palette,
        };
        self.mesher
            .mesh_dirty(&self.world, &self.art, Some(&resolver))
            .into_iter()
            .map(|(section, meshes, stats)| {
                if stats.faces_emitted > 0 {
                    tracing::debug!(
                        section = ?section,
                        faces = stats.faces_emitted,
                        culled = stats.faces_culled,
                        verts = stats.vertices,
                        "section meshed"
                    );
                }
                (section, meshes)
            })
            .collect()
    }

    /// Change a single block (no gameplay yet; used by tooling/tests and
    /// future input handling). Returns whether the write had an effect.
    pub fn set_block(&mut self, pos: BlockPos, state: StateId) -> Result<bool, RuntimeError> {
        let changed = self.world.set_block(pos, state)?.is_some();
        if changed {
            self.mesher.notify_changed(pos);
        }
        Ok(changed)
    }
}
