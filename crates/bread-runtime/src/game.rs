//! Fixture world game — the engine's first full frame assembly.
//!
//! `Game` owns the authoritative world, the block art resolve, and the
//! incremental mesher. It holds no GPU resources: the platform layer
//! (bread-android) passes loaded pack data in, drives frame updates, and
//! owns the `RenderWorld`.
//!
//! Wiring: APK assets → `AtlasImage` + `BlockTable` (bread-android) →
//! `Game` → `SectionMesher` → meshes → `RenderWorld` (bread-render).

use crate::entity_render::build_instances;
use bread_core::grid::{BlockPos, ChunkPos, SectionPos};
use bread_render::{
    AnimationCatalog, BlockArt, FaceUv, ItemInstance, PerspectiveCamera, SectionMesher,
    SectionMeshes, TintResolver, UiOverlay, WorldLighting, build_item_mesh,
};
use bread_resources::{
    AtlasImage, BiomePalette, BlockTable, ClientBiome, Climate, ColormapLibrary, FlipbookLibrary,
    LoadedTextureSet, WorldLightingSettings, build_data_atlas,
};
use bread_world::{
    BiomeRegistry, ChunkStreamer, LightStore, SkyLightStore, StateId, StateRegistry, StreamConfig,
    StreamDelta, TerrainConfig, TerrainGenerator, World, build_fixture_world, fixture_registry,
    fixture_state,
};
use glam::{Mat4, Vec3};

use crate::crafting::{CraftingGrid, CraftingSystem, Recipe, ShapedRecipe};
use crate::error::RuntimeError;
use crate::interaction::ItemKind;
use crate::interaction::{
    BlockHit, BreakPlan, DEFAULT_REACH, HOTBAR_SLOTS, Inventory, ItemStack, MiningProgress,
    ToolKind, ToolStack, ToolTier, break_plan, is_replaceable, player_intersects_block, raycast,
};
use crate::items::{ItemEvent, ItemsConfig, spawn_block_drop, tick_items};
use crate::placement::{facing_from_yaw, oriented_fixture_name, oriented_state_name};
use crate::player::{PlayerConfig, PlayerController, PlayerInput, build_collision_table};
use crate::redstone::RedstoneSystem;
use bread_simulation::{Face, FaceMask, RedstoneRole};

/// Touch look sensitivity (radians per screen pixel). BREAD-defined.
const TOUCH_LOOK_SENSITIVITY: f32 = 0.0035;

/// Spawn on the fixture island facing the shape showcase.
const PLAYER_SPAWN: [f64; 3] = [18.5, 5.0, 24.5];

/// Player-centered streaming distances (chunks). BREAD-defined.
const STREAM_RADIUS: u32 = 4;
const STREAM_KEEP_RADIUS: u32 = 6;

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

/// Build the crafting panel rectangles (background, close button, 3×3 grid,
/// output box) in normalized screen space. Pure and renderer-independent so
/// the panel can be regression-tested and rendered in goldens.
pub fn crafting_panel_rects() -> UiOverlay {
    let mut ui = UiOverlay::new();
    ui.rect([0.25, 0.15], [0.85, 0.75], [0.02, 0.02, 0.03, 0.92]);
    ui.rect([0.82, 0.17], [0.86, 0.21], [0.80, 0.20, 0.20, 0.95]);
    for j in 0..3 {
        for i in 0..3 {
            let x0 = 0.30 + i as f32 * 0.14;
            let y0 = 0.25 + j as f32 * 0.14;
            ui.rect([x0, y0], [x0 + 0.12, y0 + 0.12], [0.15, 0.15, 0.17, 0.95]);
        }
    }
    ui.rect([0.68, 0.35], [0.80, 0.47], [0.15, 0.15, 0.17, 0.95]);
    ui
}

/// BREAD-defined first-person viewmodel offset: in front of the camera and
/// toward the lower-right of the view, for a given forward vector.
pub fn hand_offset(forward: [f32; 3]) -> [f32; 3] {
    let forward = Vec3::from(forward).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    (forward * 0.55 + right * 0.28 - up * 0.22).into()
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
    /// Time of day (0.0 = midnight, 0.5 = noon, 1.0 = midnight). Used for
    /// the day/night cycle that rotates the sun direction.
    pub time_of_day: f32,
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
    /// Hotbar contents/selection (gameplay state, never renderer state).
    inventory: Inventory,
    /// Held-break progress and per-state hardness.
    mining: MiningProgress,
    break_hardness: Vec<f32>,
    break_tool: Vec<Option<(ToolKind, u8)>>,
    items_config: ItemsConfig,
    crafting: CraftingSystem,
    crafting_grid: CraftingGrid,
    crafting_open: bool,
    /// Generic redstone bindings for fixture components.
    redstone: RedstoneSystem,
    /// Vanilla redstone system for dynamic minecraft: components (comparator,
    /// observer, piston, etc.). Steps component state machines each tick.
    vanilla_wire: Option<crate::vanilla_redstone::VanillaWireSystem>,
    /// Player-centered chunk streaming.
    streamer: ChunkStreamer,
    last_stream_center: Option<ChunkPos>,
    /// Optional deterministic terrain generation (disabled by default so the
    /// fixture demo/goldens are unchanged).
    terrain: Option<TerrainGenerator>,
    pending_generation: Vec<ChunkPos>,
    generated: std::collections::HashSet<ChunkPos>,
    /// Derived block-light cache (never authoritative; rebuilt from blocks).
    light: LightStore,
    /// Derived sky-light cache (separate channel; rebuilt from blocks).
    sky: SkyLightStore,
    glow_state: Option<StateId>,
    /// Render-only previous entity positions for interpolation.
    entity_prev: std::collections::HashMap<u64, [f64; 3]>,
    /// Per-kind entity model registry.
    entity_models: crate::entity_render::EntityModelRegistry,
    /// BREAD-defined interaction reach (blocks).
    reach: f64,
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

        let mut registry = fixture_registry();

        let mut world = World::new(StateId(0));
        build_fixture_world(&mut world, &registry);

        // Collision lookup is resolved once from the same canonical state
        // table the renderer uses, so physics cannot drift from block data.
        let colliders = build_collision_table(&registry, &table);
        let break_hardness: Vec<f32> = (0..registry.len())
            .map(|i| {
                registry
                    .state(StateId(i as u16))
                    .and_then(|state| table.get_for_state(&state.name))
                    .map(|def| def.hardness)
                    .unwrap_or(1.0)
            })
            .collect();
        let break_tool: Vec<Option<(ToolKind, u8)>> = (0..registry.len())
            .map(|i| {
                registry
                    .state(StateId(i as u16))
                    .and_then(|state| table.get_for_state(&state.name))
                    .and_then(|def| {
                        def.tool.map(|tool| {
                            let kind = match tool {
                                bread_resources::ToolClass::Pickaxe => ToolKind::Pickaxe,
                                bread_resources::ToolClass::Axe => ToolKind::Axe,
                                bread_resources::ToolClass::Shovel => ToolKind::Shovel,
                            };
                            (kind, def.tool_tier)
                        })
                    })
            })
            .collect();
        let mut redstone = RedstoneSystem::new();
        redstone.bind(&registry, "bread:redstone_wire", RedstoneRole::Wire);
        redstone.bind(
            &registry,
            "bread:redstone_torch",
            RedstoneRole::Producer {
                power: 15,
                faces: FaceMask::from_faces(&[
                    Face::Down,
                    Face::Up,
                    Face::North,
                    Face::South,
                    Face::West,
                    Face::East,
                ]),
                strong_face: Face::Up,
            },
        );
        redstone.bind_consumer(
            &registry,
            "bread:redstone_lamp_off",
            "bread:redstone_lamp_on",
            1,
        );

        // Vanilla redstone system for dynamic minecraft: components
        // (comparator, observer, piston, repeater, torch). Registers
        // minecraft: states into the same registry and steps component
        // state machines each tick.
        let vanilla_states = crate::vanilla_redstone::VanillaWireStates::register(&mut registry)?;
        let vanilla_wire = Some(crate::vanilla_redstone::VanillaWireSystem::new(
            vanilla_states,
        ));

        let stone_id = fixture_state(&registry, "bread:stone");
        let slab_id = fixture_state(&registry, "bread:slab_bottom");
        let crafting = CraftingSystem::with_recipes_and_shaped(
            vec![
                Recipe {
                    name: "3 stone -> 6 slabs".into(),
                    ingredients: vec![ItemKind::Block(stone_id); 3],
                    output: ItemStack::block(slab_id, 6).unwrap(),
                },
                Recipe {
                    name: "2 slabs -> 1 stone".into(),
                    ingredients: vec![ItemKind::Block(slab_id); 2],
                    output: ItemStack::block(stone_id, 1).unwrap(),
                },
            ],
            vec![ShapedRecipe {
                name: "2 stone vertical -> 2 slabs".into(),
                pattern: [
                    Some(ItemKind::Block(stone_id)),
                    None,
                    None,
                    Some(ItemKind::Block(stone_id)),
                    None,
                    None,
                    None,
                    None,
                    None,
                ],
                output: ItemStack::block(slab_id, 2).unwrap(),
            }],
        );

        let inventory = Inventory::with_items([
            ItemStack::block(fixture_state(&registry, "bread:stone"), 64),
            ItemStack::block(fixture_state(&registry, "bread:stairs_north"), 64),
            Some(ItemStack::tool(ToolKind::Pickaxe, ToolTier::Stone)),
            Some(ItemStack::tool(ToolKind::Axe, ToolTier::Stone)),
            Some(ItemStack::tool(ToolKind::Shovel, ToolTier::Stone)),
            ItemStack::block(fixture_state(&registry, "bread:redstone_wire"), 64),
            ItemStack::block(fixture_state(&registry, "bread:redstone_torch"), 64),
            ItemStack::block(fixture_state(&registry, "bread:redstone_lamp_off"), 64),
            ItemStack::block(fixture_state(&registry, "bread:slab_bottom"), 64),
        ]);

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

        let mut game = Self {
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
            inventory,
            mining: MiningProgress::new(),
            break_hardness,
            break_tool,
            items_config: ItemsConfig::default(),
            crafting,
            crafting_grid: CraftingGrid::new(),
            crafting_open: false,
            redstone,
            vanilla_wire,
            streamer: ChunkStreamer::new(
                StreamConfig::new(STREAM_RADIUS, STREAM_KEEP_RADIUS),
                ChunkPos::new(
                    (PLAYER_SPAWN[0].floor() as i32).div_euclid(16),
                    (PLAYER_SPAWN[2].floor() as i32).div_euclid(16),
                ),
            ),
            last_stream_center: None,
            terrain: None,
            pending_generation: Vec::new(),
            generated: std::collections::HashSet::new(),
            light: LightStore::new(),
            sky: SkyLightStore::new(),
            glow_state: None,
            time_of_day: 0.5,
            entity_prev: std::collections::HashMap::new(),
            entity_models: crate::entity_render::EntityModelRegistry::new(),
            reach: DEFAULT_REACH,
            fov_y_radians: 55.0_f32.to_radians(),
            clear_color: [0.055, 0.075, 0.14, 1.0],
        };
        game.update_streaming()?;
        game.enable_block_light();
        Ok(game)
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

    /// Apply player-centered streaming; returns the chunk delta for GPU
    /// eviction. No work when the player has not crossed a chunk boundary.
    pub fn update_streaming(&mut self) -> Result<StreamDelta, RuntimeError> {
        let p = self.player.player().position;
        let center = BlockPos::new(p[0].floor() as i32, 0, p[2].floor() as i32).chunk();
        if self.last_stream_center == Some(center) {
            return Ok(StreamDelta::default());
        }
        self.last_stream_center = Some(center);
        let delta = self.streamer.update(&mut self.world, center)?;
        if self.terrain.is_some() {
            for pos in &delta.loaded {
                if !self.generated.contains(pos) && !self.pending_generation.contains(pos) {
                    self.pending_generation.push(*pos);
                }
            }
        }
        if !delta.loaded.is_empty() {
            let mut sections = Vec::new();
            for chunk_pos in &delta.loaded {
                if let Some(chunk) = self.world.chunk(*chunk_pos) {
                    for sy in chunk.section_ys() {
                        sections.push(SectionPos::new(chunk_pos.x, sy, chunk_pos.z));
                    }
                }
            }
            if !sections.is_empty() {
                self.mesher.mark_all_dirty(sections);
            }
            // A newly loaded/reactivated column can change cross-boundary light
            // for its neighbours; recompute the affected 3×3 regions (each call
            // marks its own sections dirty). Bounded by the loaded batch.
            if self.glow_state.is_some() {
                for chunk_pos in &delta.loaded {
                    self.recompute_light(*chunk_pos);
                    self.recompute_sky(*chunk_pos);
                }
            }
        }
        if !delta.unloaded.is_empty() {
            // Consumers must drop GPU meshes for these columns.
            tracing::debug!(?delta.unloaded, "streamed chunks out");
        }
        Ok(delta)
    }

    pub fn player(&self) -> &crate::player::Player {
        self.player.player()
    }

    /// Enable deterministic terrain generation (opt-in). Registers the
    /// configured blocks/biome and enqueues any already-loaded empty columns.
    pub fn enable_terrain(&mut self, config: TerrainConfig) -> Result<(), RuntimeError> {
        config
            .validate()
            .map_err(|e| RuntimeError::Args(e.to_owned()))?;
        for name in [config.fill_block, config.top_block, config.water_block] {
            self.registry.register(name)?;
        }
        self.biomes.register(config.biome);
        self.terrain = Some(TerrainGenerator::new(config));
        for pos in self.world.loaded_chunks() {
            let empty = self
                .world
                .chunk(pos)
                .map(|c| c.section_count() == 0)
                .unwrap_or(true);
            if empty && !self.generated.contains(&pos) && !self.pending_generation.contains(&pos) {
                self.pending_generation.push(pos);
            }
        }
        Ok(())
    }

    pub fn terrain_enabled(&self) -> bool {
        self.terrain.is_some()
    }

    pub fn pending_generation_count(&self) -> usize {
        self.pending_generation.len()
    }

    /// Generate up to `budget` pending chunks, marking their sections dirty for
    /// the next mesh pass. Bounded work per call (never a whole world at once).
    pub fn generate_pending(&mut self, budget: usize) -> usize {
        let Some(terrain) = self.terrain else {
            return 0;
        };
        let default_state = self.world.default_state_id();
        let mut done = 0;
        while done < budget {
            let Some(pos) = self.pending_generation.first().copied() else {
                break;
            };
            self.pending_generation.remove(0);
            let generated = terrain.generate(pos);
            let biome = self
                .biomes
                .find(generated.biome)
                .unwrap_or_else(|| self.biomes.register(generated.biome));
            let mut sections = Vec::new();
            for (block_pos, name) in generated.blocks {
                let state = self.registry.find(name).unwrap_or(default_state);
                if self.world.set_block(block_pos, state).is_err() {
                    continue;
                }
                self.mesher.notify_changed(block_pos);
                sections.push(SectionPos::new(
                    block_pos.x.div_euclid(16),
                    block_pos.y.div_euclid(16),
                    block_pos.z.div_euclid(16),
                ));
            }
            self.mesher.mark_all_dirty(sections);
            self.world.set_biome_column(pos.x * 16, pos.z * 16, biome);
            self.generated.insert(pos);
            if self.glow_state.is_some() {
                self.recompute_light(pos);
                self.recompute_sky(pos);
            }
            done += 1;
        }
        done
    }

    pub fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// Authoritative dropped-item store.
    pub fn items(&self) -> &bread_world::ItemEntityStore {
        self.world.items()
    }

    /// Build the dropped-item cube mesh for rendering.
    pub fn item_mesh(&self) -> bread_render::Mesh {
        let mut items: Vec<ItemInstance> = self
            .world
            .items()
            .iter()
            .map(|item| {
                let uv = self
                    .art
                    .visual(item.state)
                    .map(|visual| visual.face_tiles[0])
                    .unwrap_or(FaceUv::FULL);
                ItemInstance {
                    position: [
                        item.position[0] as f32,
                        item.position[1] as f32,
                        item.position[2] as f32,
                    ],
                    uv,
                    tint: [255, 255, 255, 255],
                }
            })
            .collect();
        if let Some(hand) = self.hand_instance() {
            items.push(hand);
        }
        build_item_mesh(&items)
    }

    /// Build the entity cube mesh for rendering, interpolating from previous
    /// positions for smooth motion.
    ///
    /// Ordinary entities come from `world.entities()`. Dropped items are
    /// rendered separately via [`Game::item_mesh`] and are deliberately not
    /// included here, otherwise every dropped item would be drawn twice
    /// (once through [`RenderWorld::set_items`] and once through
    /// [`RenderWorld::set_entities`]).
    pub fn entity_mesh(&mut self) -> bread_render::Mesh {
        let entities: Vec<bread_world::Entity> = self.world.entities().iter().cloned().collect();
        let instances = build_instances(
            &entities,
            &self.entity_prev,
            1.0,
            FaceUv::FULL,
            |pos| {
                let bp = BlockPos::new(pos[0] as i32, pos[1] as i32, pos[2] as i32);
                self.light.get(bp)
            },
            &self.entity_models,
        );
        // Update previous positions for next-frame interpolation.
        self.entity_prev = entities.iter().map(|e| (e.id.0, e.position)).collect();
        bread_render::build_entity_mesh(&instances)
    }

    /// World-space position for the first-person held item, in front of the
    /// camera and offset toward the lower-right. BREAD-defined viewmodel.
    fn hand_position(&self) -> Option<[f32; 3]> {
        let player = self.player.player();
        let eye = player.eye_position(self.player.config());
        let eye = Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32);
        let f = player.forward();
        let offset = hand_offset([f[0] as f32, f[1] as f32, f[2] as f32]);
        Some((eye + Vec3::from(offset)).into())
    }

    /// Held item rendered in the first-person view (block cube or tool tint).
    pub fn hand_instance(&self) -> Option<ItemInstance> {
        let selected = self.inventory.selected_kind()?;
        let position = self.hand_position()?;
        match selected {
            ItemKind::Block(state) => {
                let uv = self
                    .art
                    .visual(state)
                    .map(|visual| visual.face_tiles[0])
                    .unwrap_or(FaceUv::FULL);
                Some(ItemInstance {
                    position,
                    uv,
                    tint: [255, 255, 255, 255],
                })
            }
            ItemKind::Tool(tool) => {
                let c = tool_color(tool);
                let tint = [
                    (c[0] * 255.0) as u8,
                    (c[1] * 255.0) as u8,
                    (c[2] * 255.0) as u8,
                    255,
                ];
                Some(ItemInstance {
                    position,
                    uv: FaceUv::FULL,
                    tint,
                })
            }
        }
    }

    /// Advance dropped-item physics, pickup and despawn one fixed tick.
    pub fn tick_items(&mut self, dt: f64) -> Vec<ItemEvent> {
        let feet = self.player.player().position;
        tick_items(
            &mut self.world,
            Some(feet),
            Some(&mut self.inventory),
            |state| self.player.is_solid_state(state),
            self.items_config,
            dt,
        )
    }

    /// Encode the authoritative player pose + hotbar (`BREADP01`).
    pub fn player_state_bytes(&self) -> Result<Vec<u8>, RuntimeError> {
        crate::player_state::encode_player_state(
            &self.registry,
            self.player.player(),
            &self.inventory,
        )
    }

    /// Restore player pose + hotbar from `BREADP01` bytes.
    pub fn restore_player_state(&mut self, bytes: &[u8]) -> Result<(), RuntimeError> {
        let saved = crate::player_state::decode_player_state(bytes, &self.registry)?;
        *self.player.player_mut() = saved.player;
        self.inventory = saved.inventory;
        Ok(())
    }

    /// Selected block state oriented toward the player's facing.
    fn oriented_selected(&self) -> Option<StateId> {
        let selected = self.inventory.selected_item()?;
        let name = self.registry.state(selected)?.name.as_str();
        let facing = facing_from_yaw(self.player.player().yaw);
        let candidate =
            oriented_fixture_name(name, facing).or_else(|| oriented_state_name(name, facing))?;
        self.registry.find(&candidate).or(Some(selected))
    }

    /// Currently targeted block within reach, if any.
    pub fn target(&self) -> Option<BlockHit> {
        let player = self.player.player();
        let eye = player.eye_position(self.player.config());
        raycast(
            &self.world,
            eye,
            player.forward(),
            self.reach,
            self.world.default_state_id(),
        )
    }

    fn hardness_at(&self, state: StateId) -> f32 {
        self.break_hardness
            .get(state.0 as usize)
            .copied()
            .unwrap_or(1.0)
    }

    fn tool_requirement_at(&self, state: StateId) -> Option<(ToolKind, u8)> {
        self.break_tool.get(state.0 as usize).copied().flatten()
    }

    /// Advance held-break progress at the current target using the selected
    /// tool. Completes at most once; drops depend on correct tool class/tier
    /// and a present tool loses one durability.
    pub fn update_mining(&mut self, held: bool, dt: f64) -> Option<BlockPos> {
        let target = self.target().map(|hit| hit.block);
        let state = target.map(|pos| self.world.get_block(pos));
        let hardness = state.map(|s| self.hardness_at(s)).unwrap_or(1.0);
        let required = state.and_then(|s| self.tool_requirement_at(s));
        let plan: BreakPlan = break_plan(hardness, required, self.inventory.selected_tool());
        if !self.mining.update_with_time(target, plan.seconds, held, dt) {
            return None;
        }
        let broken = self.break_block(target?, plan.can_drop);
        if broken.is_some() && plan.durability_cost > 0 {
            self.inventory.damage_selected_tool(plan.durability_cost);
        }
        broken
    }

    /// Break the targeted block immediately (tooling/tests), dropping it into
    /// the hotbar.
    pub fn break_target(&mut self) -> Option<BlockPos> {
        let hit = self.target()?;
        self.break_block(hit.block, true)
    }

    fn break_block(&mut self, pos: BlockPos, drop: bool) -> Option<BlockPos> {
        let air = self.world.default_state_id();
        let state = self.world.get_block(pos);
        if state == air {
            return None;
        }
        if self.world.set_block(pos, air).ok()?.is_some() {
            self.mesher.notify_changed(pos);
            self.sync_redstone();
            if drop {
                match spawn_block_drop(&mut self.world, state, pos) {
                    Some(id) => tracing::info!(?pos, id, "block drop spawned"),
                    None => {
                        // Capacity cap reached (or invalid pose): keep the
                        // block item rather than silently losing it.
                        let leftover = self.inventory.add_item(state, 1);
                        if leftover > 0 {
                            tracing::warn!(?pos, "item-entity cap reached; broken block drop lost");
                        }
                    }
                }
            }
            Some(pos)
        } else {
            None
        }
    }

    /// Place the selected hotbar block against the targeted face. Rejects
    /// occupied cells and cells intersecting the player hitbox.
    pub fn place_target(&mut self) -> Option<BlockPos> {
        let Some(hit) = self.target() else {
            tracing::info!("place skipped: no block target");
            return None;
        };
        let Some(item) = self.oriented_selected() else {
            tracing::info!("place skipped: selected slot is empty");
            return None;
        };
        let air = self.world.default_state_id();
        if !is_replaceable(&self.world, hit.adjacent, air) {
            tracing::info!(?hit, "place skipped: adjacent cell is occupied");
            return None;
        }
        let (pmin, pmax) = self.player.player().aabb(self.player.config());
        if player_intersects_block(pmin, pmax, hit.adjacent) {
            tracing::info!(?hit, "place skipped: cell intersects player");
            return None;
        }
        if self.world.set_block(hit.adjacent, item).ok()?.is_some() {
            self.mesher.notify_changed(hit.adjacent);
            self.sync_redstone();
            if !self.inventory.consume_selected(1) {
                tracing::warn!("placed block but selected stack was already empty");
            }
            tracing::info!(?hit, state = item.0, "block placed");
            Some(hit.adjacent)
        } else {
            tracing::info!(?hit, "place skipped: write had no effect");
            None
        }
    }

    /// Re-solve the generic redstone graph and mesh any consumer changes.
    fn sync_redstone(&mut self) {
        let changed = self.redstone.sync(&mut self.world);
        if !changed.is_empty() {
            tracing::info!(?changed, "redstone consumer states updated");
            for pos in changed {
                self.mesher.notify_changed(pos);
            }
        }
    }

    /// Advance one vanilla redstone tick: step repeater/torch/comparator/
    /// observer/piston state machines, then recompute wires/lamps. Meshes any
    /// changed consumer states.
    pub fn step_vanilla_redstone(&mut self) -> Vec<BlockPos> {
        let Some(ref mut vanilla_wire) = self.vanilla_wire else {
            return Vec::new();
        };
        let changed = vanilla_wire.step(&mut self.world);
        if !changed.is_empty() {
            tracing::info!(?changed, "vanilla redstone step updated");
            for pos in &changed {
                self.mesher.notify_changed(*pos);
            }
        }
        changed
    }

    /// Advance the day/night cycle by `dt` fraction of a full day.
    /// Rotates the sun direction around the Y axis; time_of_day 0.0 = midnight,
    /// 0.25 = sunrise, 0.5 = noon, 0.75 = sunset.
    pub fn advance_day_night_cycle(&mut self, dt: f32) {
        use glam::Quat;
        self.time_of_day = (self.time_of_day + dt) % 1.0;
        // Rotate around Y: 0.5 = noon (sun at +Z direction), so midnight is
        // -Z. A full rotation takes 1.0 time_of_day.
        let angle = self.time_of_day * 2.0 * std::f32::consts::PI;
        let rot = Quat::from_rotation_y(angle);
        let base_dir = Vec3::new(0.0, 0.4, -1.0).normalize();
        let new_dir = rot * base_dir;
        self.lighting.sun.direction = new_dir;
    }

    /// Diagnostic string for the vanilla dynamic redstone circuit placed at
    /// Android init (comparator → wire → repeater → wire → lamp). Returns
    /// None if no vanilla wire system is active or the circuit blocks are not
    /// in the expected states.
    pub fn redstone_circuit_diag(&self) -> Option<String> {
        let vw = self.vanilla_wire.as_ref()?;
        let states = vw.states();

        let comp_pos = BlockPos::new(29, 5, 24);
        let wire1_pos = BlockPos::new(30, 5, 24);
        let rep_pos = BlockPos::new(31, 5, 24);
        let wire2_pos = BlockPos::new(32, 5, 24);
        let lamp_pos = BlockPos::new(33, 5, 24);
        let side_pos = BlockPos::new(29, 5, 25);
        let back_pos = BlockPos::new(28, 5, 24);

        let comp_state = self.world.get_block(comp_pos);
        let wire1_state = self.world.get_block(wire1_pos);
        let rep_state = self.world.get_block(rep_pos);
        let wire2_state = self.world.get_block(wire2_pos);
        let lamp_state = self.world.get_block(lamp_pos);
        let side_state = self.world.get_block(side_pos);
        let back_state = self.world.get_block(back_pos);

        let comp_info = states.comparator_info(comp_state);
        let rep_info = states.repeater_info(rep_state);
        let comp_output = vw.comparator_output_at(comp_pos);

        Some(format!(
            "redstone_circuit_diag: comp_lit={:?} comp_output={:?} wire1_signal={:?} rep_lit={:?} wire2_signal={:?} lamp_lit={} side_signal={:?} back_powered={}",
            comp_info.map(|(_, _, lit)| lit),
            comp_output,
            states.wire_signal(wire1_state),
            rep_info.map(|(_, _, lit)| lit),
            states.wire_signal(wire2_state),
            lamp_state == states.lamp_on(),
            states.wire_signal(side_state),
            back_state == states.redstone_block()
        ))
    }

    pub fn crafting_open(&self) -> bool {
        self.crafting_open
    }

    pub fn toggle_crafting(&mut self) {
        self.crafting_open = !self.crafting_open;
        if !self.crafting_open {
            self.crafting_grid.clear();
        }
        tracing::info!(open = self.crafting_open, "crafting panel toggled");
    }

    pub fn crafting_grid(&self) -> &CraftingGrid {
        &self.crafting_grid
    }

    fn return_stack_to_inventory(&mut self, stack: ItemStack) {
        match stack.kind {
            ItemKind::Block(state) => {
                self.inventory.add_item(state, stack.count);
            }
            ItemKind::Tool(tool) => {
                if stack.count == 1 {
                    self.inventory.add_tool(tool);
                }
            }
        }
    }

    /// Handle a normalized panel tap (0..1, top-left origin).
    pub fn handle_craft_tap(&mut self, x: f32, y: f32) {
        if (0.82..=0.86).contains(&x) && (0.17..=0.21).contains(&y) {
            self.toggle_crafting();
            return;
        }
        if (0.68..=0.80).contains(&x) && (0.35..=0.47).contains(&y) {
            if let Some(output) = self.crafting.craft(&mut self.crafting_grid) {
                let leftover = CraftingSystem::add_output(&mut self.inventory, output);
                if leftover > 0 {
                    tracing::warn!("crafted output did not fit in the hotbar");
                }
            }
            return;
        }
        let grid_x = (x - 0.30) / 0.14;
        let grid_y = (y - 0.25) / 0.14;
        if !(0.0..3.0).contains(&grid_x) || !(0.0..3.0).contains(&grid_y) {
            return;
        }
        let index = grid_y as usize * 3 + grid_x as usize;
        if let Some(selected) = self.inventory.selected_item() {
            if let Some(existing) = self.crafting_grid.slot(index) {
                self.return_stack_to_inventory(existing);
            }
            if self.inventory.consume_selected(1) {
                self.crafting_grid
                    .set_slot(index, ItemStack::block(selected, 1));
            }
        } else if let Some(existing) = self.crafting_grid.slot(index) {
            self.return_stack_to_inventory(existing);
            self.crafting_grid.set_slot(index, None);
        }
    }

    fn draw_item_icon(&self, ui: &mut UiOverlay, kind: ItemKind, min: [f32; 2], max: [f32; 2]) {
        match kind {
            ItemKind::Block(state) => {
                if let Some(visual) = self.art.visual(state) {
                    let uv = visual.face_tiles[0];
                    ui.icon(min, max, [uv.u0, uv.v0, uv.u1, uv.v1], [1.0, 1.0, 1.0, 1.0]);
                }
            }
            ItemKind::Tool(tool) => {
                let c = tool_color(tool);
                ui.rect(min, max, [c[0], c[1], c[2], 0.95]);
            }
        }
    }

    fn crafting_overlay(&self, ui: &mut UiOverlay) {
        for rect in crafting_panel_rects().rects() {
            ui.push(*rect);
        }
        for j in 0..3 {
            for i in 0..3 {
                if let Some(stack) = self.crafting_grid.slot(j * 3 + i) {
                    let x0 = 0.30 + i as f32 * 0.14;
                    let y0 = 0.25 + j as f32 * 0.14;
                    self.draw_item_icon(
                        ui,
                        stack.kind,
                        [x0 + 0.01, y0 + 0.01],
                        [x0 + 0.11, y0 + 0.11],
                    );
                }
            }
        }
        if let Some(output) = self.crafting.preview(&self.crafting_grid) {
            self.draw_item_icon(ui, output.kind, [0.69, 0.36], [0.79, 0.46]);
        }
    }

    pub fn select_slot(&mut self, index: usize) -> bool {
        self.inventory.select(index)
    }

    pub fn select_next_slot(&mut self) -> usize {
        self.inventory.select_next()
    }

    /// Minimal HUD: crosshair, nine-slot hotbar and touch-action markers.
    pub fn hud_overlay(&self) -> UiOverlay {
        let mut ui = UiOverlay::new();
        let white = [0.95, 0.95, 0.95, 0.85];
        ui.rect([0.488, 0.4985], [0.512, 0.5015], white);
        ui.rect([0.4985, 0.488], [0.5015, 0.512], white);

        let slot_w = 0.052;
        let gap = 0.004;
        let y0 = 0.92;
        let y1 = 0.975;
        for index in 0..HOTBAR_SLOTS {
            let x0 = 0.25 + index as f32 * (slot_w + gap);
            let x1 = x0 + slot_w;
            if index == self.inventory.selected_index() {
                ui.rect(
                    [x0 - 0.003, y0 - 0.003],
                    [x1 + 0.003, y1 + 0.003],
                    [0.95, 0.78, 0.2, 0.95],
                );
            }
            ui.rect([x0, y0], [x1, y1], [0.05, 0.05, 0.06, 0.75]);
            if let Some(stack) = self.inventory.slot_stack(index) {
                if let Some(state) = stack.state() {
                    let c = slot_color(state);
                    ui.rect(
                        [x0 + 0.008, y0 + 0.008],
                        [x1 - 0.008, y1 - 0.008],
                        [c[0], c[1], c[2], 0.95],
                    );
                    if let Some(visual) = self.art.visual(state) {
                        let uv = visual.face_tiles[0];
                        ui.icon(
                            [x0 + 0.006, y0 + 0.006],
                            [x1 - 0.006, y1 - 0.006],
                            [uv.u0, uv.v0, uv.u1, uv.v1],
                            [1.0, 1.0, 1.0, 1.0],
                        );
                    }
                } else if let Some(tool) = stack.tool_stack() {
                    let c = tool_color(tool);
                    ui.rect(
                        [x0 + 0.008, y0 + 0.008],
                        [x1 - 0.008, y1 - 0.008],
                        [c[0], c[1], c[2], 0.95],
                    );
                }
                if stack.count > 1 {
                    draw_stack_count(&mut ui, x1 - 0.004, y1 - 0.004, stack.count);
                }
            }
        }

        // Touch-action markers (bottom-right stack): place, break, jump.
        let sx = 0.93;
        for (i, color) in [
            [0.25, 0.85, 0.35, 0.85], // place
            [0.90, 0.30, 0.25, 0.85], // break
            [0.30, 0.70, 0.95, 0.85], // jump
        ]
        .iter()
        .enumerate()
        {
            let y = 0.70 + i as f32 * 0.09;
            ui.rect([sx, y], [sx + 0.05, y + 0.07], *color);
        }
        if self.crafting_open {
            self.crafting_overlay(&mut ui);
        }
        tracing::info!(
            open = self.crafting_open,
            rects = ui.len(),
            "hud overlay built"
        );
        ui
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
        let light = if self.glow_state.is_some() {
            Some(&self.light)
        } else {
            None
        };
        let sky = if self.glow_state.is_some() {
            Some(&self.sky)
        } else {
            None
        };
        self.mesher
            .mesh_dirty(&self.world, &self.art, Some(&resolver), light, sky)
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

    /// Enable dynamic block lighting (opt-in). Recomputes around the player.
    pub fn enable_block_light(&mut self) {
        self.glow_state = self.registry.find("bread:pbr_emissive");
        let p = self.player.player().position;
        let center = BlockPos::new(p[0].floor() as i32, 0, p[2].floor() as i32).chunk();
        self.recompute_light(center);
        self.recompute_sky(center);
    }

    pub fn block_light_enabled(&self) -> bool {
        self.glow_state.is_some()
    }

    /// Deterministic block-light recompute over the 3×3 box around `center`,
    /// then mark the box's sections dirty for the next mesh pass.
    pub fn recompute_light(&mut self, center: ChunkPos) {
        let world = &self.world;
        let light = &mut self.light;
        let art = &self.art;
        let glow = self.glow_state;
        bread_world::recompute_region(
            world,
            light,
            center,
            |s| if glow == Some(s) { 15 } else { 0 },
            |s| {
                art.visual(s)
                    .map(|v| v.occlusion != bread_resources::Occlusion::Full)
                    .unwrap_or(true)
            },
        );
        let mut sections = Vec::new();
        for dx in -1..=1i32 {
            for dz in -1..=1i32 {
                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                if let Some(chunk) = world.chunk(pos) {
                    for sy in chunk.section_ys() {
                        sections.push(SectionPos::new(pos.x, sy, pos.z));
                    }
                }
            }
        }
        self.mesher.mark_all_dirty(sections);
    }

    /// Recompute sky light over the 3×3 region and mark sections dirty.
    pub fn recompute_sky(&mut self, center: ChunkPos) {
        let world = &self.world;
        let sky = &mut self.sky;
        let art = &self.art;
        bread_world::recompute_skylight_region(world, sky, center, |s| {
            art.visual(s)
                .map(|v| v.occlusion == bread_resources::Occlusion::Full)
                .unwrap_or(false)
        });
        let mut sections = Vec::new();
        for dx in -1..=1i32 {
            for dz in -1..=1i32 {
                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                if let Some(chunk) = world.chunk(pos) {
                    for sy in chunk.section_ys() {
                        sections.push(SectionPos::new(pos.x, sy, pos.z));
                    }
                }
            }
        }
        self.mesher.mark_all_dirty(sections);
    }

    /// Change a single block (tooling/tests and future gameplay paths).
    /// Returns whether the write had an effect.
    pub fn set_block(&mut self, pos: BlockPos, state: StateId) -> Result<bool, RuntimeError> {
        let changed = self.world.set_block(pos, state)?.is_some();
        if changed {
            self.mesher.notify_changed(pos);
            if self.glow_state.is_some() {
                self.recompute_light(pos.chunk());
                self.recompute_sky(pos.chunk());
            }
            self.sync_redstone();
        }
        Ok(changed)
    }
}

/// 3×5 bitmap digits for stack counts (no font dependency).
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

fn draw_stack_count(ui: &mut UiOverlay, right: f32, bottom: f32, count: u8) {
    let digits: Vec<u8> = count
        .to_string()
        .bytes()
        .map(|b| b.saturating_sub(b'0'))
        .collect();
    let pw = 0.0026;
    let ph = 0.0032;
    let gap = 0.0012;
    let total_w = digits.len() as f32 * (pw * 3.0 + gap) - gap;
    let x0 = right - total_w;
    let y0 = bottom - ph * 5.0;
    ui.rect(
        [x0 - 0.002, y0 - 0.002],
        [right + 0.001, bottom + 0.001],
        [0.02, 0.02, 0.02, 0.8],
    );
    for (i, digit) in digits.iter().enumerate() {
        let dx = x0 + i as f32 * (pw * 3.0 + gap);
        for (row, bits) in DIGITS[*digit as usize].iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) != 0 {
                    ui.rect(
                        [dx + col as f32 * pw, y0 + row as f32 * ph],
                        [dx + (col + 1) as f32 * pw, y0 + (row + 1) as f32 * ph],
                        [0.95, 0.95, 0.95, 0.95],
                    );
                }
            }
        }
    }
}

fn tool_color(tool: ToolStack) -> [f32; 3] {
    let base: [f32; 3] = match tool.kind {
        ToolKind::Pickaxe => [0.55, 0.60, 0.70],
        ToolKind::Axe => [0.70, 0.50, 0.30],
        ToolKind::Shovel => [0.60, 0.55, 0.40],
    };
    let tint: f32 = match tool.tier {
        ToolTier::Wood => 0.75,
        ToolTier::Stone => 0.90,
        ToolTier::Iron => 1.0,
        ToolTier::Diamond => 1.0,
    };
    [
        (base[0] * tint).min(1.0),
        (base[1] * tint).min(1.0),
        (base[2] * tint).min(1.0),
    ]
}

/// Stable pseudo-item colour for the text-free hotbar.
fn slot_color(state: StateId) -> [f32; 3] {
    let id = state.0 as u32;
    [
        ((id * 73 + 40) % 200) as f32 / 255.0 + 0.15,
        ((id * 137 + 80) % 200) as f32 / 255.0 + 0.15,
        ((id * 199 + 120) % 200) as f32 / 255.0 + 0.15,
    ]
}

#[cfg(test)]
mod tests {
    use super::{Game, GameAssets, crafting_panel_rects, hand_offset};
    use crate::interaction::ItemKind;
    use crate::player::PlayerInput;
    use bread_core::grid::BlockPos;

    #[test]
    fn hand_offset_is_front_lower_right() {
        let o = hand_offset([0.0, 0.0, -1.0]);
        assert!((o[0] - 0.28).abs() < 1e-4, "right offset {o:?}");
        assert!((o[1] + 0.22).abs() < 1e-4, "down offset {o:?}");
        assert!((o[2] + 0.55).abs() < 1e-4, "forward offset {o:?}");
    }

    #[test]
    fn crafting_panel_has_background_close_grid_and_output() {
        let ui = crafting_panel_rects();
        // background + close + 9 cells + output = 12 rects.
        assert_eq!(ui.rects().len(), 12);
        let bg = ui.rects()[0];
        assert_eq!(bg.min, [0.25, 0.15]);
        assert_eq!(bg.max, [0.85, 0.75]);
        let close = ui.rects()[1];
        assert_eq!(close.min, [0.82, 0.17]);
        // 3×3 grid cells all present with the cell colour.
        for j in 0..3 {
            for i in 0..3 {
                let r = ui.rects()[2 + j * 3 + i];
                let x0 = 0.30 + i as f32 * 0.14;
                let y0 = 0.25 + j as f32 * 0.14;
                assert_eq!(r.min, [x0, y0]);
                assert_eq!(r.color, [0.15, 0.15, 0.17, 0.95]);
            }
        }
        let output = ui.rects()[11];
        assert_eq!(output.min, [0.68, 0.35]);
    }

    /// Builds a `Game` from the committed BREAD-authored fixtures so that
    /// rendering-extraction tests exercise the real pipeline without a GPU.
    fn test_game() -> Game {
        let fixtures = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/reference/assets/fixtures");

        let atlas_desc_src =
            std::fs::read_to_string(fixtures.join("atlas.json")).expect("atlas.json");
        let atlas_desc = bread_resources::TextureAtlas::from_str(&atlas_desc_src, "atlas.json")
            .expect("atlas parses");
        let atlas = bread_resources::build_atlas(
            &atlas_desc,
            &fixtures,
            bread_resources::AtlasOptions {
                padding: 2,
                max_size: 128,
                mip_levels: 4,
            },
        )
        .expect("atlas builds");

        let table_src =
            std::fs::read_to_string(fixtures.join("block_table.json")).expect("block_table.json");
        let table = bread_resources::BlockTable::from_str(&table_src, "block_table.json")
            .expect("block_table parses");

        let client_biome_src =
            std::fs::read_to_string(fixtures.join("biomes/bread_plains.client_biome.json"))
                .expect("client biome");
        let client_biome = bread_resources::parse_client_biome(
            &client_biome_src,
            "bread_plains.client_biome.json",
        )
        .expect("client biome parses");

        let climate_src = std::fs::read_to_string(fixtures.join("biomes/bread_plains.biome.json"))
            .expect("climate");
        let climate = bread_resources::parse_climate(&climate_src, "bread_plains.biome.json")
            .expect("climate parses");

        let lighting_src =
            std::fs::read_to_string(fixtures.join("lighting.json")).expect("lighting.json");
        let lighting = bread_resources::parse_world_lighting(&lighting_src, "lighting.json")
            .expect("lighting parses");

        // The plains client biome references the "grass" colour map.
        let mut colormaps = std::collections::BTreeMap::new();
        let grass_bytes = std::fs::read(fixtures.join("colormap/grass.png")).expect("grass.png");
        let (gw, gh, gpixels) =
            bread_resources::image_bytes_to_rgba8(&grass_bytes, "grass", "grass.png")
                .expect("grass colormap decodes");
        colormaps.insert(
            "grass".to_owned(),
            bread_resources::Colormap {
                name: "grass".to_owned(),
                width: gw,
                height: gh,
                pixels: gpixels,
            },
        );
        let colormaps = bread_resources::ColormapLibrary::from_maps(colormaps);

        let assets = GameAssets {
            table,
            atlas,
            client_biome,
            climate,
            colormaps,
            pbr_sets: std::collections::BTreeMap::new(),
            lighting,
            flipbooks: bread_resources::FlipbookLibrary::default(),
        };
        Game::new(assets).expect("game builds")
    }

    #[test]
    fn entity_mesh_reads_world_entities_not_items() {
        let mut game = test_game();
        let stone = game.registry.find("bread:stone").expect("stone registered");

        // Only an ordinary entity: entity mesh renders it, item mesh is empty.
        game.world.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        let entity_only = game.entity_mesh();
        assert!(
            !entity_only.vertices.is_empty(),
            "entity mesh renders entities"
        );

        // Reset: drop the entity, add only a dropped item.
        let mut game2 = test_game();
        game2
            .world
            .spawn_item(stone, 1, [4.0, 5.0, 6.0], [0.0; 3])
            .unwrap();
        let entity_mesh_for_item_only = game2.entity_mesh();
        assert!(
            entity_mesh_for_item_only.vertices.is_empty(),
            "entity mesh must not render dropped items"
        );
        let item_mesh = game2.item_mesh();
        assert!(!item_mesh.vertices.is_empty(), "item mesh renders items");

        // Both present: each rendered exactly once, no cross-contamination.
        let mut game3 = test_game();
        game3.world.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        game3
            .world
            .spawn_item(stone, 1, [4.0, 5.0, 6.0], [0.0; 3])
            .unwrap();
        let both_entity = game3.entity_mesh();
        assert!(!both_entity.vertices.is_empty());
        let both_item = game3.item_mesh();
        assert!(!both_item.vertices.is_empty());
    }

    #[test]
    fn entity_mesh_does_not_mutate_authoritative_position() {
        let mut game = test_game();
        game.world.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        let id = game.world.entities().iter().next().unwrap().id;
        let before = game.world.entities().get(id).unwrap().position;

        // Interpolation at alpha 1.0 reads but must not write the position.
        let _mesh = game.entity_mesh();
        let _mesh_again = game.entity_mesh();

        let after = game.world.entities().get(id).unwrap().position;
        assert_eq!(
            before, after,
            "entity mesh extraction must not mutate state"
        );
    }

    #[test]
    fn gameplay_loop_is_reproducible() {
        let mut game = test_game();
        let stone = game.registry.find("bread:stone").unwrap();
        let stairs = game.registry.find("bread:stairs_north").unwrap();

        // 1. World load: player spawns at PLAYER_SPAWN.
        let spawn = game.player().position;
        assert!((spawn[0] - 18.5).abs() < 1e-6);
        assert!((spawn[1] - 5.0).abs() < 1e-6);
        assert!((spawn[2] - 24.5).abs() < 1e-6);

        // 2. Movement + camera: look, then walk forward.
        game.apply_touch_look([0.2, 0.0]);
        game.tick_player(PlayerInput {
            forward: 1.0,
            ..PlayerInput::default()
        });
        let after_move = game.player().position;
        assert_ne!(after_move, spawn, "player must move when walking forward");

        // 3. Block interaction: place a stone block at the player's feet cell.
        let feet = BlockPos::new(
            after_move[0] as i32,
            after_move[1].floor() as i32,
            after_move[2] as i32,
        );
        game.world.set_block(feet, stone).unwrap();
        assert_eq!(
            game.world.get_block(feet),
            stone,
            "placed block persists in world"
        );

        // 4. Inventory/item change: select the stairs slot.
        game.select_slot(1);
        assert_eq!(
            game.inventory.selected_kind(),
            Some(ItemKind::Block(stairs)),
            "slot 1 selects stairs_north"
        );

        // 5. Entity lifecycle: spawn an ordinary entity.
        game.world.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        assert_eq!(game.world.entity_count(), 1, "one ordinary entity spawned");

        // 6. Block updates: frame update runs without error (mesh/build path).
        let _updates = game.frame_update();

        // 7. Save: capture player pose + hotbar (BREADP01).
        let saved = game.player_state_bytes().unwrap();

        // 8. Mutate state after saving: move player and change hotbar slot.
        game.tick_player(PlayerInput {
            forward: 1.0,
            ..PlayerInput::default()
        });
        let moved = game.player().position;
        assert_ne!(moved, after_move, "player moves again");
        game.select_slot(2);
        assert_ne!(
            game.inventory.selected_kind(),
            Some(ItemKind::Block(stairs)),
            "hotbar changed after save"
        );

        // 9. Reload: restore the saved player state.
        game.restore_player_state(&saved).unwrap();

        // 10. Verify: player pose and hotbar restored; world (placed block) and
        //     entity lifecycle state are NOT rolled back by player-state restore.
        let restored = game.player().position;
        assert!((restored[0] - after_move[0]).abs() < 1e-6, "x restored");
        assert!((restored[1] - after_move[1]).abs() < 1e-6, "y restored");
        assert!((restored[2] - after_move[2]).abs() < 1e-6, "z restored");
        assert_eq!(
            game.inventory.selected_kind(),
            Some(ItemKind::Block(stairs)),
            "hotbar restored to stairs"
        );
        assert_eq!(
            game.world.get_block(feet),
            stone,
            "placed block survives reload"
        );
        assert_eq!(
            game.world.entity_count(),
            1,
            "spawned entity survives reload"
        );
    }
}
