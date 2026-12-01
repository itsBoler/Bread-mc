# BREAD — Proposed Engine Architecture (Phase Blueprint)

**Date:** 2026-11-14
**Status:** ACCEPTED 2026-11-14 by project owner. Phase 1 implemented per this
document (as amended — see "Phase 1 amendments" below). Later phases implement
against these boundaries.

## 1. Design principles (from the directive, enforceable here)

1. World state is authoritative and lives outside the renderer.
2. One responsibility per crate; no crate imports another's internals; cross-crate traffic via documented types.
3. Determinism in simulation; parallelism only where it cannot reorder observable behavior.
4. Resources are data-driven via the resource engine; no hardcoded texture paths in engine code.
5. Android is a platform *layer* under the engine, never the other way around.
6. Every claim-bearing subsystem carries evidence class + tests.

## 2. Workspace layout (target)

```
bread-mc/
├── Cargo.toml                  # workspace root (resolver = "2", workspace deps)
├── crates/
│   ├── bread-core/             # ids, math types, errors, logging/diagnostics, config
│   ├── bread-world/            # authoritative world: chunks, palette, block registry, neighbor queries
│   ├── bread-resources/        # discovery, JSONC parse, atlas build, models, validation, caching
│   ├── bread-simulation/       # tick scheduler, block update pipeline, event queues (Phase 7)
│   ├── bread-render/           # camera, frame graph/passes, materials, meshes; backend-agnostic traits
│   ├── bread-gpu-<backend>/    # concrete backend (pending TDR: wgpu vs ash); impl of bread-render traits
│   ├── bread-runtime/          # engine lifecycle, frame scheduling, input dispatch, diagnostics bus
│   └── bread-android/          # native-activity / JNI shim, AssetManager access, lifecycle bridge
├── app/android/                # Gradle project (or documented raw-native pipeline): APK packaging
├── tests/
│   ├── reference/              # golden fixtures: assets, scenes, behavioral corpus
│   └── integration/            # cross-crate tests (render/world/resources interplay)
├── docs/                       # (existing) PRD, directive, audit/, decisions/, validation/
└── android-testing/            # (existing) emulator harness — reused for smoke tests
```

Phase 1 activates: `bread-core`, `bread-resources` (skeleton + loader core), `bread-world` (palette/registry skeleton), `bread-render` (traits + camera math), `bread-runtime` (headless shell that compiles and tests), `bread-android` + `app/android` minimal "app starts" target. Later crates land in their phases; the workspace shape is fixed now to avoid relayouts.

**Phase 3 implemented state (2026-11-14, ADR-0003):** `bread-render` is now a real renderer: camera (look-at constructor), vertex/index buffers, cube primitive with numeric winding, material pipeline registry (`opaque-textured`, `alpha-cutout`), `Texture2D` (nearest sampling, ClampToEdge, Rgba8UnormSrgb), `RendererCore` (headless Lavapipe golden path + Android on-screen path), `SurfaceRenderer` (FIFO, depth prepass `Depth24Plus`), `FrameDiagnostics` (1 Hz `BREAD-frame` reports). `bread-resources::atlas` packs fixture/sample tiles (strips, dedup, missing-tile substitution). Rendering foundation replaces the triangle with a deterministic textured cube scene. Architecture is unchanged — `bread-runtime` still does not depend on the renderer (Android wiring remains direct until the game loop exists).

**Phase 4 corrective milestone — block geometry (ADR-0005, DONE 2026-11-14):** `bread-render::shape` owns block geometry (slabs, stairs, walls, fences, fence gates, plants) in 1/16-voxel units; `bread-render::mesh` emits multi-box blocks with same-block containment culling and exact neighbour-coverage culling; `bread-resources::block_table` parses the geometry vocabulary. Wall/fence connections are derived from the neighbourhood (the samples' 165-variant state table is not reproduced). Renderer still owns no world state — it consumes read-only snapshots.

**Phase 4 implemented state (2026-11-14, ADR-0004):** `bread-world::fixture_world` builds the shared 32×32 island used by golden/AVD/samples tests. `bread-render::chunk` resolves registry×table×atlas into `BlockArt` (missing-tile substitution, never guessing), `SectionMesher` rebuilds only dirty sections (edge-neighbor aware), meshes upload to `MeshStore` (explicit GPU lifetime), draws are frustum-culled per section AABB. `bread-runtime::game::Game` owns the world; renderer consumes read-only snapshots. Samples grass renders grayscale — tint is Phase 5+ work. TGA decode fix landed in `bread-resources::atlas`. `bread-android` still renders the fixture scene through the full pipeline (no separate Android renderer). Architecture unchanged: `bread-runtime` depends on `bread-render` (scene assembly), never the reverse.

**Phase 5 slice 1 implemented state (2026-11-14, ADR-0006):** `bread-world::biome` owns biome identity (`BiomeRegistry`, per-column `BiomeId`) while `bread-resources::colormap` owns biome colours (client biomes, climate, colour maps, resolved `BiomePalette`). `TintResolver` joins them at mesh time; the vertex format gained an `Unorm8x4` tint attribute applied per face by the existing opaque/cutout fragment shaders (no new pipelines). `bread-resources::texture_set` parses/validates/decodes PBR texture sets into CPU `LoadedTextureSet`s; `bread-render::material_resources` uploads MER/normal data as linear `Rgba8Unorm` textures, content-addressed and deduplicated. **These textures are not bound to any shader yet** (`shader_samples_pbr() == false`); albedo stays in the sRGB atlas. `bread-android` loads the authored fixture texture set from APK assets and owns the GPU material resources beside `RendererCore`.

**Phase 5 slice 2 implemented state (2026-11-14, ADR-0007):** colormap indexing now follows the community-documented triangular algorithm (`x=(1−t)·(w−1)`, `y=(1−d·t)·(h−1)`), validated against 8 documented biome colours on the official map but kept labelled community/INFERRED rather than official. `bread-resources::pbr_atlas` builds MER/normal data atlases that reuse the albedo atlas's UV rects; `bread-render::material_resources` owns exactly those two linear `Rgba8Unorm` textures. `SectionMeshes` is split into classic and PBR buckets (`opaque`, `cutout`, `opaque_pbr`, `cutout_pbr`); `pbr-opaque`/`pbr-cutout` fragment entries sample MER (R metalness, G emissive, B roughness) and normals and shade with a BREAD-defined GGX/Smith/Schlick model (fixed key light, constant ambient, derivative cotangent frame; no IBL/shadows/heightmap). `scripts/verify-apk-assets.sh` is a mandatory build gate proving every packaged asset is a byte-identical BREAD fixture.

**Phase 5 slice 3 implemented state (2026-11-14, ADR-0008):** `bread-render::lighting` owns `WorldLighting` (directional, ambient, sky-intensity, emissive-desaturation) and packs it into one 80-byte uniform at group 1 binding 1; `RenderWorld::set_lighting` writes it only on change. All lighting constants were removed from WGSL. `bread-resources::lighting` parses BREAD's fixture lighting and, separately, the official 15-document Bedrock lighting corpus for evidence (no lux-to-renderer conversion is invented). Official `sky.intensity` and `emissive.desaturation` semantics are implemented; the BRDF is unchanged. Android loads `fixtures/lighting.json` through the same `GameAssets` path as host tests.

**Phase 5 slice 4 implemented state (2026-11-14, ADR-0009):** `WorldLighting` gained `SkyLighting` (zenith/horizon/sun-glow) and `FogLighting` (linear colour, world-unit start/end, density), packed into the same 160-byte uniform. A single fullscreen-triangle sky pipeline is drawn first with no vertex buffer and no depth writes, using only camera + lighting data (never world state). Fog is applied in all four world fragment entries before presentation; cutout discards before fog, and the sky pass is never fogged. `bread-resources` also parses the official 17 atmospherics and 80 fog documents for evidence, and client-biome `fog_appearance`/`sky_color`/`atmosphere_identifier` fields. No water/translucent path was added.

**Phase 5 slice 5 implemented state (2026-11-14, ADR-0010):** performance work only. `SkyLighting.enabled` is a diagnostic config gate for the sky pass (default true). Fog now early-outs on squared distance before `sqrt`/`mix` inside the fog start; the shader skips the expensive sun-glow `pow` below a CPU-precomputed 8-bit threshold. All goldens are unchanged. Measurements isolate the SwiftShader regression to the fullscreen sky fragment pass (~65–71 ms/frame) versus fog (~3.5–9 ms); no visual-changing optimization was adopted.

**Phase 5 slice 6 implemented state (2026-11-14, ADR-0011):** ambient occlusion is mesh-time only. `bread-resources::block_table` gains `AmbientOcclusion::Off | On { exponent }` (fixtures opt in; existing blocks default off). `bread-render::chunk` samples the three adjacent cells around each full-cell face corner, classifies only full opaque cubes as occluders, applies the official exponent, and bakes the result into the existing vertex tint alpha (24-byte vertex unchanged). The four shader entries use tint alpha as AO before fog; cutout coverage still derives from texture alpha. No new pipelines, attributes, or per-frame GPU work.

**Phase 5 corrective (2026-11-14, ADR-0012):** the west-face quad's duplicated final corner was corrected, restoring both triangles of every west face. Six-face mesh tests now pin four distinct coplanar corners, UV order, outward winding for both triangles, translation invariance at section boundaries, and a six-face boundary cube. Only the three goldens showing west faces were regenerated; all other goldens remain pixel-identical. Vertex format stays 24 bytes; no pipeline or draw change.

**Phase 5 slice 7 (2026-11-14, ADR-0013):** `bread-resources::flipbook` parses official animation metadata; `AtlasImage` resolves a base tile to frame 0 and exposes frame rects. `bread-render::animation` captures per-frame/mip pixels and `AtlasAnimator` rewrites the frame-0 atlas slot only when the explicit animation tick selects a different frame. No mesh, vertex, shader, pipeline, draw-call or fog/lighting path changes. The Android loop drives a visual 20 Hz clock; tests use explicit ticks.

**Phase 6 foundation (2026-11-14, ADR-0014):** `bread-world::StateRegistry` now canonicalizes `block[property=value,...]` states with sorted properties and deterministic ids; `bread-resources::block_table` carries collision boxes plus hardness/replaceable metadata. `bread-simulation::BlockUpdateQueue` adds deterministic `(tick, sequence)` block-position updates; `Engine::set_block` schedules the cell and six neighbours and `run_headless` drains/processes due updates. No renderer or golden changes. Chunk lifecycle/persistence/entities remain open.

**Phase 6b/6c (2026-11-14, ADR-0015):** `bread-world::snapshot` provides deterministic `BREADW01` persistence (canonical state/biome tables, RLE sections, sorted chunks, validation); `World` exposes explicit load/unload/eviction; `Engine::save_world/restore_world` round-trips. `bread-world::EntityStore` and `bread-simulation::EventQueue` add deterministic entity/event infrastructure. Automatic streaming, entity behavior, and redstone consumers remain.

**Phase 6h (2026-11-15):** `bread_world::terrain` provides a deterministic, seed-based value-noise `TerrainGenerator` producing per-column blocks + biome (pure function of `(seed,x,z)`; order-independent, border-consistent). `Engine::enable_terrain` installs it and registers blocks/biome; `stream_chunks` enqueues newly activated empty columns and `generate_chunks(budget)` fills them under an explicit per-call budget (no synchronous whole-world generation). `restore_world` reconstructs generated/pending from column data (terrain config is re-enabled by the caller). `terrain_320x180.png` is the rendered reference. BREAD-defined terrain; Bedrock worldgen parity UNKNOWN; Android-loop wiring open.

**Phase 6g (2026-11-15):** `bread_runtime::entities::tick_entities` applies BREAD-defined vertical gravity and block-floor collision (half-height 0.4, all-axis velocity integration, id order) to generic entities; the Engine headless loop ticks it with a non-air-as-floor approximation. Entity behavior/AI/pathfinding and Bedrock parity remain open.

**Phase 7n (2026-11-15):** `bread_runtime::crafting::ShapedRecipe` adds exact 3×3 pattern recipes (row-major; `None` cells must be empty, no offset shifting). `CraftingSystem` holds shapeless + shaped recipes; `preview`/`craft` try shapeless then shaped. Fixture adds a 2-stone-vertical → 2-slabs shaped recipe. Patterns are BREAD-defined; Bedrock recipe parity remains UNKNOWN.

**Phase 7m (2026-11-15):** `bread_runtime::items::merge_items` merges nearby same-state dropped items (lower id kept, up to `MAX_STACK`) in deterministic id order before pickup each tick, governed by `ItemsConfig::merge_radius` (0.5 blocks, BREAD-defined). Emits `ItemEvent::Merged`; Android logs merges. Merge radius/stacking are not Bedrock-verified.

**Phase 7l (2026-11-15):** `bread_render::ItemInstance` gains a per-instance RGBA tint. `bread_runtime::game::hand_offset` computes a BREAD-defined viewmodel offset (front, lower-right) from the camera forward vector; `Game::hand_instance` renders the selected block cube or a tool-tinted cube, appended to the item mesh. Flat cube only; vanilla hand/tool models and swing animation remain open.

**Phase 7k (2026-11-15):** Extracted pure `bread_runtime::game::crafting_panel_rects` (background, close, 3×3 grid, output) with a unit test pinning every rect, plus a `crafting_panel_320x180.png` golden. AVD pixel-diff evidence (`docs/validation/evidence/`) confirms 9/9 cells, close button and output box render on open. Bedrock recipe/UI parity remains UNKNOWN.

**Phase 7j (2026-11-15, ADR-0041):** Removed the `set_ui` equality early-return so changed overlays always upload; added a large translucent panel golden and repeated-overlay unit test. The harness screenshot fixture now resumes the activity before capture. Crafting panel visual confirmation remains open.

**Phase 7i (2026-11-15, ADR-0040):** `bread_runtime::crafting` adds a 3×3 shapeless grid, ingredient-multiset recipes (BREAD fixture: 3 stone → 6 slabs, 2 slabs → 1 stone), output preview/craft, and inventory output. `Game` owns a crafting panel (top-right toggle, grid/output/close, atlas item icons) with touch craft mode; Android routes toggle/taps. Panel visuals were not confirmed on the AVD screenshot; Bedrock recipe/UI parity remains UNKNOWN.

**Phase 7h (2026-11-15, ADR-0039):** `bread_runtime::placement` maps yaw quadrants to north/west/south/east, rewrites supported directional properties (`weirdo_direction`, `minecraft:cardinal_direction`, `facing`, `direction`) and fixture stair-name families. An append-only `bread:stairs_east` state/geometry was added, and `Game::place_target` places the oriented selected state. Exact Bedrock orientation rules remain UNKNOWN.

**Phase 7g (2026-11-15, ADR-0038):** `bread_render::item::build_item_mesh` creates textured item cubes in world space; `RenderWorld::set_items` uploads and draws them with the opaque pipeline before the HUD. `Game::item_mesh` maps authoritative item entities to atlas face UVs, and Android uploads per frame. `items_320x180.png` is the regression reference. Vanilla item models, merging and hand rendering remain open.

**Phase 7f (2026-11-15, ADR-0037):** `bread_world::ItemEntityStore` adds a bounded (256) id-ordered dropped-item store to authoritative world state; `BREADW01` v3 persists item id/state/count/pose/age (v1/v2 remain decodable). Breaking with drop permission spawns a real item entity; `bread_runtime::items` applies deterministic gravity/floor collision, delayed radius pickup into the hotbar and lifetime despawn. Game runs this at 20 Hz; Engine runs a headless infrastructure tick. Item rendering and Bedrock item physics remain open.

**Phase 7e (2026-11-15, ADR-0036):** Hotbar `ItemStack` now carries `ItemKind` block or tool data; tools are non-stackable with kind/tier/durability. BREAD block-table metadata declares required tool class/tier, and `break_plan` applies matched-tier speed, wrong-tool slowdown/no-drop and durability loss. `BREADP01` v2 persists blocks or tools (v1 remains readable). Initial fixture hotbar exposes stone tools; HUD uses tool placeholder colours. Crafting, item entities, vanilla tool models and hand rendering remain open.

**Phase 8o (2026-11-15, ADR-0035):** A canonical vanilla redstone scene (wire/torch/repeater/comparator/observer/piston/head/lamps) is rendered through the normal BlockTable → BlockArt → SectionMesher → RenderWorld path using BREAD fixture textures; `vanilla_redstone_320x180.png` is the regression reference. Vanilla models/materials and in-game asset integration remain open.

**Phase 8n (2026-11-15, ADR-0034):** `plan_retract` performs reverse BFS from the block behind the head, recursively pulling slime/honey structures within the 12-block limit. Destinations may be the vacated head cell or other moving sources; other occupied cells reject the pull. Retraction clears head/sources and writes destinations in block order. Push plans now reject dragged blocks with occupied destinations and adjacent pistons. Entity transport and exact Bedrock ordering remain open.

**Phase 8m (2026-11-15, ADR-0033):** Canonical slime/honey states join the piston planner. `plan_push` recursively expands from sticky blocks to movable neighbours within the 12-block limit and validates destinations; extension clears sources, writes destinations and places the head. Sticky retraction chains, entities and exact Bedrock movement ordering remain open.

**Phase 8l (2026-11-15, ADR-0032):** `BREADSIM1` wraps world/entity bytes with scheduler tick, pending block-update queue, counters and opaque redstone runtime bytes; raw `BREADW01` remains readable. Runtime codecs persist repeater queues, torch pending/burnout windows, comparator analog outputs, observer pulse deadlines and piston timers, with strict validation. Save/restore continuation tests compare uninterrupted and restored engines block-for-block. Android world-save UX remains open.

**Phase 7d (2026-11-15, ADR-0031):** `UiOverlay` carries atlas-sampled icon quads in addition to solid rectangles. A dedicated `UI_ICON_WGSL` pipeline shares the albedo atlas bind group and draws after HUD rectangles; hotbar slots show each block's up-face tile beneath bitmap stack counts. The HUD golden was intentionally regenerated with fixture icons. Icons are flat block-face samples, not vanilla item models; hand rendering remains open.

**Phase 7c (2026-11-15, ADR-0030):** Hotbar slots now hold `ItemStack` values (max 64) with deterministic fill/consume/leftover behavior; placement consumes one item and completed held breaks drop the block back into the hotbar. `MiningProgress` uses per-state hardness and a BREAD-defined timing. `BREADP01` persists player pose, selected slot and canonical-state stacks; Android restores/saves through `internal_data_path` on lifecycle events. Touch zones now use the activity content rect. HUD stack counts render via 3×5 bitmap digits; item icons remain placeholder colours.

**Phase 8k (2026-11-15, ADR-0029):** Wire state masks now encode `none`/`side`/`up` per side (81 masks per signal). `PowerGraph::link_wires` carries explicit non-adjacent wire links, and the vanilla scan adds step-up links over solid neighbours plus step-down links over air. Connection-mask generation emits `up` where dust climbs a solid; signal decay applies through links. Exact Bedrock vertical edge rules remain inferred.

**Phase 8j (2026-11-15, ADR-0028):** Redstone ticks now have an explicit deterministic phase order: repeater/torch sampling/writes, comparator fixed-point settle, wire/lamp recomputation, observer front-change detection/pulse propagation, then piston action and a final wire/lamp pass. All scans and change lists use block order, not hash order. Combined repeater→comparator replay and engine snapshot/restore tests prove deterministic resumption of canonical states. Bedrock order parity and in-flight timer/pulse persistence remain open.

**Phase 8i (2026-11-15, ADR-0027):** Canonical `piston`/`sticky_piston` and `*_arm_collision` head states (facing_direction 0..5) join the vanilla catalog. `Piston` schedules an inferred four-game-tick extension/retraction; the world adapter pushes up to 12 contiguous movable blocks, refuses pistons/heads/obsidian/bedrock or a 13th block, places the matching head, and either leaves (normal) or pulls back one block (sticky). Slime/honey propagation, entities, block-breaking movement and exact Bedrock timing/order remain open.

**Phase 8f–8h (2026-11-15, ADR-0026):** Canonical comparator and observer states join the vanilla state catalog. Comparators use a compare/subtract analog transfer function with side inputs and a bounded fixed-point pass for chains; powered comparators/repeaters lock adjacent repeater sides. Observers store the front-block state and emit a 2-game-tick back pulse on change. `Repeater::tick_with_lock` freezes output and pending transitions while locked. `RedstoneTorch` adds an inferred 8-off-events/60-tick burnout limiter with a wake API. Exact phases, piston behavior, block-entity persistence and live-client parity remain open.

**Phase 8d/8e (2026-11-15, ADR-0025):** `VanillaWireStates` pre-registers canonical Bedrock wire signal/connection states (0–15 signal, `none`/`side` directions), torches, repeaters, lamps and redstone blocks. `VanillaWireSystem` scans loaded sections deterministically, builds the power graph with generic conductors, writes wire/lamp states back, and steps P/C-tick repeater/torch state machines with delay, pulse extension and support inversion. `Engine::enable_vanilla_wire` runs it in the headless tick loop. A canonical-state world corpus covers wire lines, repeater delay and torch support. Horizontal-only wire connectivity, inferred orientation/decay, locking, comparators, observers, pistons and burnout remain open.

**Phase 8c (2026-11-14, ADR-0024):** `bread-simulation::redstone` gains standalone `Repeater` and `RedstoneTorch` state machines with P-tick sampling/C-tick writes, 1–4 redstone-tick delays, full-power output, transition-queue pulse extension/short-off suppression, and support inversion. A component corpus runner plus `docs/references/redstone-reference.md` record the official Microsoft Learn guide and community Bedrock block-state/tick evidence. Not wired to vanilla block states; comparator/observer/piston/locking/burnout remain UNKNOWN.

**Phase 6f (2026-11-14, ADR-0023):** `Game` owns a `ChunkStreamer` and runs it only when the player crosses a chunk boundary; loaded sections with data are marked dirty, and the returned unload delta drives `MeshStore::remove_chunks`/`RenderWorld::remove_chunks` before the remesh pass. The Android loop applies this every frame (cheap when centered). Streaming remains synchronous/unbudgeted with no terrain generation; parked columns stay snapshot-safe.

**Phase 6e (2026-11-14, ADR-0022):** `EntityStore` gains deterministic velocity integration and validated restore. `BREADW01` v2 appends a sorted entity section after chunks (id/kind/position/velocity; v1 remains decodable); `WorldSnapshot` carries the restored store. `Engine` owns entities, exposes spawn/remove/count accessors, includes them in save/restore, integrates them each fixed headless tick and reports `entity_count`. No Bedrock entity behavior/AI/collision/rendering yet.

**Phase 8b (2026-11-14, ADR-0021):** Added append-only BREAD fixture states/assets for a redstone torch, cross-geometry wire and lamp off/on. `bread-runtime::RedstoneSystem` binds state ids to generic roles, scans loaded sections in deterministic order, solves the power graph and toggles consumers; `Game` syncs after block edits and remeshes changed lamps. A redstone render golden covers the assets. This is BREAD fixture behavior only; vanilla component timing/order remains UNKNOWN.

**Phase 8a (2026-11-14, ADR-0020):** `bread-resources::redstone` parses the official redstone component state schemas (property names only; VERIFIED_OFFICIAL) and classifies families. `bread-simulation::redstone` adds a sparse `PowerGraph` with producer faces/strong face, conductors, insulators, wire decay and consumer thresholds, solved as a bounded monotone fixed point in block-position order. `tests/reference/behavioral/redstone/` plus a corpus runner assert four evidence-tagged spec-shape cases. Vanilla component behavior, delays, update ordering and world wiring are explicitly not implemented.

**Phase 7b (2026-11-14, ADR-0019):** `bread-runtime::interaction` adds deterministic voxel DDA targeting (block/face/adjacent/distance), a nine-slot hotbar with selection, and `Game` break/place paths that reject occupied or player-overlapping cells and notify the incremental mesher. `bread-render::ui` adds a normalized solid-color overlay (`UiOverlay`, dedicated alpha-blended depth-always pipeline) used by `Game::hud_overlay` for the crosshair, hotbar and touch-action markers; `hud_320x180.png` covers it. Touch adds break/place buttons and hotbar selection. Instant break, drops, item icons and slot persistence remain open.

**Phase 7a (2026-11-14, ADR-0018):** `bread-runtime::player` adds a deterministic fixed-tick AABB controller (look clamp/wrap, walk, gravity, jump, terminal velocity, bounded per-axis collision sub-steps) fed by a per-state collision table built from the canonical registry and block definitions. `bread-resources` now derives auto-collision from box/slab/stair/wall/fence geometry, with stair boxes shared by rendering. `Game` owns the player and a first-person camera; Android motion events map to a left joystick, right look drag and jump button, driving 20 Hz player ticks independently of frame rate. Block interaction/inventory/HUD remain Phase 7b.

**Phase 6d (2026-11-14, ADR-0017):** `bread-world::ChunkStreamer` applies a deterministic Chebyshev radius with hysteresis; loads sort by `(distance², x, z)` and unloads run farthest-first. `World::park_chunk` drops the hot section map into an encoded cold payload, `activate_chunk` restores it, and writes into parked columns activate first; `BREADW01` serializes active + parked columns in one sorted list. `Engine::stream_chunks` returns a `StreamDelta`, and `RenderWorld::remove_meshes` drops GPU meshes for unloaded sections. Budgeted/background generation and the player-centered frame-loop controller remain open.

**Phase 5 slice 8 (2026-11-14, ADR-0016):** `GeometrySpec` gained state-driven `Door`, `Trapdoor`, `Pane`, `Composter` and `Cake` families. `BlockTable::get_for_state` falls back to the base block name; `BlockArt` pre-resolves boxes from canonical state properties; collision uses the same boxes. Composter/cake geometry is official sample data; door/trapdoor/pane placement is explicitly INFERRED. No new pipeline/vertex path; remaining specialized families stay tracked.

**Phase 2 implemented state (2026-11-14, ADR-0002):** `bread-android` exists and is the only Android-aware crate: NativeActivity entry (`android_main`), ANativeWindow→wgpu surface lifecycle, Vulkan-only bootstrap, FIFO frame loop, rotating-triangle smoke scene, oscillating clear, logcat diagnostics, FATAL-marker failure policy. `app/android` was not created — packaging is script-only (`scripts/build-android.sh`, ADR-0001): aapt2 + zipalign + apksigner, no Gradle. `bread-runtime` is still not linked from the Android app (nothing to drive yet — the wiring lands in Phase 4+). APK artifacts live in `out/` (gitignored).

**Phase 1 amendments (accepted with Phase 1 approval):**
1. `bread-android` and `app/android` are deferred to Phase 2 — creating them empty would violate the no-temporary-code rule.
2. `bread-runtime` does **not** depend on `bread-render` yet (nothing renders headlessly); the dependency lands when the frame loop is real.
3. `bread-render` has **no GPU dependency yet**; the wgpu adapter (TDR-0001) enters in Phase 2 behind this boundary.
4. Section storage is `Vec<u16>` per cell (4,096 cells) — correct before clever; bit-packing is an optimization behind the same API, not an architecture change.
5. Chunk no-op writes do not allocate sections/chunks (validated by tests).

## 3. Crate responsibilities and boundaries

### bread-core
- `BlockId`, `ChunkPos`/`SectionPos`, `BlockStateId`, `Vec3i`-ish grid math (or glam re-export policy — decided in implementation, documented there), `BreadError` taxonomy, `tracing` setup, `Diagnostic` records, version info.
- Depends on: nothing internal. External: `thiserror`, `tracing`, `glam` (if adopted — license-checked, MIT).
- Owns: **no** world state, **no** GPU handles.

### bread-world
- Sections (16×16×16), palette container (bit-depth-adaptive indices, `u16` global state ids), chunk lifecycle states (`Empty → Populated → MeshPending → Renderable`), neighbor-section queries for meshing, world revision counters for dirty propagation.
- Renderer reads via an immutable `WorldSnapshot`/`SectionView` API; simulation mutates through `WorldEditor` (applies `BlockUpdate`s with ordering).
- Owns: authoritative block data. **Never** touches GPU, Android, or asset files.

### bread-resources
- Pack discovery (`manifest.json` walk), JSONC-tolerant parsing (samples prove `//` comments are vanilla-style), texture decode (PNG via `image`), terrain atlas packing (`padding`, `num_mip_levels` honored from `terrain_texture.json`), flipbook/animation metadata, block model + `.geo.json` parsing, material/render-controller parse, validation with structured diagnostics (`MissingTexture(key)`, `BadUv`, …), content cache keyed by file hash.
- Depends on: `bread-core` only. No GPU types — it produces GPU-ready *descriptions* (atlas RGBA8 bytes, rects, mesh templates), keeping it testable headlessly.
- Output consumed by: `bread-render` (materials, meshes, atlas upload) from `bread-runtime`.

### bread-render
- `Camera` (perspective; Bedrock-like FOV configurable; view/proj matrices; validated against references later), render pass definitions, material programs (opaque/cutout/translucent), mesh store (slab-allocated vertex/index buffers), frame synchronization abstractions.
- Backend behind a trait (`GpuBackend`) or via the ecosystem crate chosen in the TDR (e.g. wgpu already *is* the portability layer — then `bread-render` targets wgpu types directly and no extra trait fan-out is introduced; final shape follows the TDR to avoid double abstraction).
- Depends on: `bread-core`, `bread-resources` (for data, not files), backend crate.
- Never: owns world mutation, parses files, touches Android lifecycle.

### bread-gpu-<backend>
- Concrete GPU resource mgmt: device init, swapchain/surface, pipelines, descriptors, uploads, frame timing queries. (Only if a self-hosted backend is chosen — e.g. direct Vulkan — this crate exists; if wgpu is chosen, `bread-render` speaks wgpu directly and this crate does not, per TDR outcome.)

### bread-runtime
- `Engine` struct: init order (config → logging → resources → world → backend → window), main loop (fixed-timestep 20 Hz sim tick accumulator + render each frame), input event dispatch (touch/key → camera/player), lifecycle events (pause/resume), diagnostics bus (frame time, tick time, memory) surfaced to logcat.
- Owns: orchestration. Borrows everything else; owns nothing it doesn't create.
- Headless mode (`--headless-smoke`) for CI without GPU: initializes resources+world, runs N ticks, exits 0/1 — proves engine integrity without Android.

### bread-android
- `android_main` entry (native-activity via `android-activity` crate) or JNI shim if Java Activity needed; ANativeWindow surface lifecycle → backend surface; AssetManager/open via JNI for APK assets; logcat logging layer; `android_logger`-equivalent but tracing-based.
- Kept as thin as possible: every logic decision lives behind it in runtime crates.

### app/android
- Minimal Gradle wrapper-less-or-minimal project: `:app` with `externalNativeBuild` (CMake) or prebuilt-`.so` packaging from cargo; minSdk 26+ (BREAD's own choice, ≥ Minecraft's 32 is also compatible but unnecessary), targetSdk 34, ABI arm64-v8a (+ optional x86_64 debug leg), `debuggable` builds only in CI.
- Signing: debug keystore for local/CI; release signing is a later, explicitly gated decision.

## 4. Data flow (frame path)

```
ANativeWindow Surface ──► bread-android ──► bread-runtime::Engine
                                                  │
   sim tick (20 Hz, deterministic)                ▼
 bread-simulation ──BlockUpdates──► bread-world (WorldEditor)
                                                  │ WorldRevision bump
                                                  ▼
                              bread-world::WorldSnapshot (read-only)
                                                  │
                                                  ▼
                              bread-render: camera update → pass schedule → backend
                                                  │
                                                  ▼
                                     swapchain present → logcat diagnostics
```

## 5. Memory ownership rules

- `bread-world` sections are heap-allocated, reference-counted only at the snapshot boundary; no shared mutable state across crates.
- GPU resources are owned by backend/render layer; host meshes are rebuilt on `WorldRevision` mismatch, not diffed in place (simple, correct; optimize later with evidence).
- Resource cache: content-addressed; bounded LRU (configurable cap, default documented).
- Diagnostics counters are atomic, allocated once.

## 6. Error handling & diagnostics

- Libraries: `thiserror`-derived `Error` enums per crate; no `unwrap` outside tests and `main` shim; `anyhow` only at application edges.
- `tracing` everywhere; Android layer bridges to `logcat` with per-tag filtering (`BREAD-core`, `BREAD-render`, …).
- Crash path: panic hook → logcat flush + tombstone-ish file in app cache dir (best effort) — no silent aborts.
- Diagnostics overlay (Phase 2+): frame ms, FPS, tick ms, chunk counts, memory — drawn only in debug builds.

## 7. Testing strategy (see `validation-strategy.md`)

- Unit: per crate (palette round-trip, atlas packing non-overlap, camera matrix sanity, JSONC parser edge cases).
- Golden fixtures: samples-derived snippets stored as small files under `tests/reference/assets/` (not redistributing whole assets).
- Deterministic scene goldens: SwiftShader in CI with environment labeling.
- Cross-crate integration tests in `tests/integration/`.
- Emulator smoke: reuse `android-testing/` for x86_64 leg.
- Behavioral corpus starts in Phase 6/7; format lands in Phase 1.

## 8. What this replaces / what it forbids

- No "game engine in one crate". No rendering inside `bread-world`. No file I/O in `bread-render`. No Android types in `bread-core`.
- No wgpu-or-ash details above this document until TDR closes.

## 9. Open items for approval

1. Backend choice (TDR outcome) — gates `bread-gpu-*` existence.
2. Gradle vs raw-native packaging for the APK (recommendation inside `implementation-plan.md`).
3. glam vs hand-rolled math (recommend glam; MIT; mature).
4. Distribution signing policy (debug-only for now).
5. Whether x86_64 leg remains permanently, or device-only verification gates release.
