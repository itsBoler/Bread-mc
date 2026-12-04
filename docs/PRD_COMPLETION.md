# BREAD PRD Completion Matrix & Roadmap

**Created:** 2026-11-14
**Source of truth:** `docs/PRD.md` (664 lines) and `docs/MASTER_ENGINEERING_DIRECTIVE`
**Latest accepted baseline:** `c5bb8144` (Phase 6 — entity rendering foundation)
**Status legend:** DONE = implemented + validated · PARTIAL = subset implemented ·
MISSING = absent · BLOCKED = external dependency · UNVERIFIED = implemented but lacks
required reference/hardware validation.

This document is updated after every completed slice: commit, evidence, tests,
measurements, limitations, and requirements satisfied.

---

## 1. Current phase status (summary)

| Phase | Status | Evidence / gap |
|---|---|---|
| 0 Audit | DONE | `docs/audit/*` |
| 1 Core engine | DONE | workspace, lifecycle, scheduler, tests |
| 2 Android runtime | DONE (x86_64 AVD) | native APK, Vulkan, harness; actual BREAD APK built, installed, launched, rendered on x86_64 AVD (SwiftShader); ARM64 hardware NOT VERIFIED |
| 3 Rendering foundation | DONE | camera, pipelines, atlas, goldens |
| 4 World rendering | DONE | chunk meshing/culling, fixture + samples, goldens |
| 5 Advanced rendering | PARTIAL | lighting/AO/fog/sky/animated textures + specialized block families (cube/slab/stair/wall/fence/fence-gate/door/trapdoor/pane/composter/cake/cross/water/box) rendered; fence-gate collision made state-aware; mesh-level tests + fence-gate golden added; **dynamic block lighting (BREAD-defined) done**; water/translucent/shadows implemented (geometry + mesh path + alpha-blended pipeline + depth-only shadow pass); remaining: PBR light integration, skylight/day-night cycle implementation, smooth lighting, remaining specialized families (beds/lanterns/chains/etc.), blend/multi-variant rendering |
| 6 World & simulation foundations | DONE | world storage (BREADW01 v3 snapshots), block state management (StateRegistry), chunk lifecycle (load/unload/park/reactivate/stream), tick scheduler, block update system (deterministic neighbor queue), entity infrastructure (EntityStore consolidated into World, save/restore, rendering path); entity behavior/AI and budgeted background generation are future/optimization work, not Phase 6 PRD requirements |
| 7 Gameplay integration | DONE | player controller, collision, physics, block interaction, inventory, gameplay interface; end-to-end gameplay loop test (spawn → move → place → inventory → block updates → entity → save → reload → verify); vanilla models and hand swing animation are future polish, not Phase 7 PRD requirements |
| 8 Redstone engine | PARTIAL | components, locking/burnout, piston chains, order/replay, timer persistence, canonical-state render golden; Bedrock order unproven. Comparator oscillation fixed (one change per step); fixed-point loop bound is scan.comparators.len()+1 (not arbitrary 16), allowing chains >16 comparators to converge within one step; comparator subtract/compare modes with nonzero side input; observer repeated pulses; repeated piston activation; observer+coexistence; comparator-controlled repeater locking; multiple independent circuits; save/load during pending observer pulse & piston extension; revision cache invalidation regression; partial analog signal strength verified to terminal zero (comparator→wire decay 5→4→3→2→1→0, lamp off at signal 0); comparator feedback clock stable under continuous side-input perturbation; 44 corpus cases (was 23). VanillaWireSystem wired into Game and Android app; step_vanilla_redstone() called each sim tick; comparator-driven repeater circuit validated end-to-end in actual BREAD APK (comparator output=4 → repeater delay → output=15 → lamp lit); logcat evidence captured pre-delay and post-delay. ARM64 hardware NOT VERIFIED; x86_64 AVD validated with KVM. |

---

## 2. PRD requirement matrix

### 2.1 Primary objectives (PRD §2)

| # | Requirement | Status | Evidence | Remaining / phase |
|---|---|---|---|---|
| 1 | Bedrock-like 3D rendering | PARTIAL | textured chunks, PBR, lighting/sky/fog, AO, goldens | water/transparency blocked; specialized blocks (S8) rendered, fence-gate collision fixed, mesh-level proof added |
| 2 | Accurate block geometry/materials | PARTIAL | cubes/slabs/stairs/walls/fences/plants + doors/trapdoors/panes/composters/cake rendered; fence-gate collision state-aware; PBR texture sets | remaining S8 families (beds/lanterns/chains/candles/anvils/hoppers/etc.); block-state properties; fence-gate `in_wall` semantics UNKNOWN |
| 3 | Resource pack loading | PARTIAL | JSONC, atlas, blocks.json textures, texture sets, biomes, lighting/fog/atmos parsers | generic block models/geometry, animation metadata, dependency resolution/caching |
| 4 | World/chunk management | PARTIAL | sparse world/chunks, revision, deterministic streaming/cold parking, persistence, deterministic budgeted terrain generation + rendered terrain golden + per-frame budgeted gameplay-loop generation (BREAD-defined) | hardware memory validation |
| 5 | Player movement/physics | PARTIAL | fixed-tick AABB controller, gravity/jump, collision table from state geometry, touch look/move/jump, first-person camera | Bedrock constants/parity, auto-step/sprint/swim/fly, hardware validation |
| 6 | Block interaction/inventory | PARTIAL | raycast break/place, directional orientation, stacks/counts, held-break/drops, tools/durability, item entities/pickup/rendering, crafting model/panel, slot/player persistence, HUD/icons | vanilla item models, panel visual confirmation |
| 7 | Entity simulation | PARTIAL | deterministic store, persistence and fixed-tick kinematic integration; entity rendering foundation (bounded box meshes, per-kind models, interpolation) | Bedrock behaviors/AI/collision/rendering/spawn rules |
| 8 | Lighting/environmental rendering | PARTIAL | PBR, AO, sky, fog, goldens | water/translucency blocked; shadows/advanced lighting unspecified |
| 9 | Accurate Bedrock redstone | PARTIAL | components, locking, burnout, replay/order, timer persistence, sticky push/retraction chains, corpora | Bedrock order parity, entities, live-client validation. Comparator oscillation fixed; subtract/compare side inputs tested; observer repeated pulses; repeated piston; save/load during pending transitions; revision cache invalidation. 44 vanilla-redstone corpus cases + 4 graph cases. |
| 10 | Android performance | UNVERIFIED | SwiftShader AVD + host benchmarks only | ARM64 hardware blocked |

### 2.2 Platform / language constraints (PRD §3)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Android-only app | DONE | NativeActivity APK, AVD harness | none |
| ARM64 primary | PARTIAL | arm64 APK builds/verifies; never executed | hardware validation BLOCKED |
| Installable APK | DONE | `scripts/build-android.sh`, reproducible hashes | none |
| No browser/web frontend | DONE | native Rust/wgpu | none |
| Rust core | DONE | all engine crates Rust; Android glue minimal | none |
| Codespaces build | DONE | scripts, CI docs | none |
| Assets verified/licensing | DONE | fixtures-only APK audit, samples never packaged | none |

### 2.3 Architecture (PRD §4)

| Module | Status | Evidence | Remaining |
|---|---|---|---|
| Runtime lifecycle/frame/input | PARTIAL | `bread-runtime`, Android loop; touch routed to player controller | key/gamepad bindings, interaction dispatch |
| Rendering engine | PARTIAL | backend, pipelines, camera, materials, meshes, chunk renderer, lighting/fog/sky/AO | water/transparency; animated/specialized |
| World engine | PARTIAL | storage, chunks, registry, ids, geometry/culling, neighbor queries | block properties/collision/interaction, serialization, lifecycle |
| Resource engine | PARTIAL | pack/JSONC/atlas/textures/material mapping/PBR/lighting/fog/atmos | models, animations, dependency resolution/caching |
| Simulation engine | PARTIAL | tick scheduler, scheduled-update queue | block update wiring, events, entities, redstone |
| Platform layer | PARTIAL | Android lifecycle/GPU/assets/diagnostics | touch, storage, audio, memory policy |

### 2.4 Rendering (PRD §5)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Graphics backend evaluation | DONE | TDR-0001, wgpu/Vulkan | none |
| Chunk-based rendering | DONE | sections, per-section meshes | lifecycle streaming |
| Efficient meshing/mesh caching | DONE | dirty-section remesh, caching | bit-packed palette optimization optional |
| Frustum culling | DONE | tests/goldens | none |
| Occlusion culling | MISSING | — | not specified further; needs evidence/priority |
| Texture atlases | DONE | atlas builder, strips, missing substitution | animated frame selection |
| Multiple material types | PARTIAL | opaque/cutout/PBR | translucent blocked |
| Opaque/cutout rendering | DONE | pipelines, goldens, AO | none |
| Translucent rendering | BLOCKED | — | performance strategy/hardware, then transparency sorting |
| Depth management | DONE | Depth24Plus, depth-equal sky | none |
| Shader pipelines | DONE | 5 entries, no unnecessary variants | none |
| Dynamic environmental effects | PARTIAL | sky/fog, static | water/weather blocked; time-of-day not implemented |
| Animated textures | DONE (single-variant hard-switch, variant 0) | parser + validator + mip-aware frame-slot animator + goldens; 83 official entries validated; `replicate` rendered; `blend_frames` parsed (hard-switch); variants > 0 skipped + diagnosed; `replace_animations()` reload safety; `VisualTickClock` (20 Hz, stall clamp, pause/resume); isolated S7 validation scene fixture | blend/multi-variant rendering deferred; fluid animation texture-only, no simulation; ARM64 hardware NOT VERIFIED |
| Block-specific geometry | PARTIAL | slabs/stairs/walls/fences/plants + doors/trapdoors/panes/composters/cake rendered; fence-gate collision state-aware; mesh-level tests + fence-gate golden | beds/lanterns/chains/candles/anvils/hoppers/brew stands/coral/etc. |
| Custom block models | PARTIAL | shape vocabulary + generic .geo.json model loading implemented (BlockModel, Bone, Cube, CubeFace + load_geo_model/load_geo_models_from_dir); rendering integration pending (not yet wired into mesh pipeline) | resource-driven models integrated into renderer |
| Camera projection | DONE | perspective camera tests | player camera control Phase 7 |
| Fog | DONE | uniform fog, goldens | exact Bedrock curves unknown |
| Sky | DONE | analytic sky, goldens | optimization blocked; exact scattering unknown |
| Water rendering | BLOCKED | — | performance strategy/hardware |
| Lighting | PARTIAL | BREAD PBR/lighting, official data parsed | Bedrock parity unknown; sky/fog optimization blocked |
| Ambient occlusion | DONE | mesh-time AO, goldens | partial-geometry AO deferred |
| Transparency sorting | BLOCKED | — | with water/translucency |
| Visual fidelity vs Bedrock | UNVERIFIED | BREAD goldens + samples host only | no licensed Bedrock reference screenshots/device comparison |
| First-person rendering | PARTIAL | player-eye perspective camera with yaw/pitch | hand/held-item view, block interaction feedback |

### 2.5 Resource engine (PRD §6)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Resource discovery | DONE | `ResourcePack`, samples inventory | none |
| Texture loading/validation | DONE | PNG/TGA, missing tile policy | none |
| Atlas generation | DONE | strips, mips, aliases, tests | animation frames |
| Block model loading | PARTIAL | BREAD block table + shape archetypes | generic Bedrock geometry/`blocks.json` model mapping |
| Geometry definitions | PARTIAL | 218 voxel shapes inspected; all GeometrySpec archetypes implemented (incl. fence gate); block-state properties drive specialized geometry | doors/trapdoors/panes etc. refined; generic Bedrock geometry/`blocks.json` model mapping |
| Material mapping | PARTIAL | block table materials + texture sets | material instance semantics (AO/render method) |
| Resource dependency resolution | PARTIAL | texture-set references validated | pack stacking/merge rules not implemented |
| Animation metadata | DONE | `flipbook` parser + validator, 83 official entries; frame order/ticks/replicate/variant parsed & validated; variant 0 animated; variants > 0 + out-of-range frames skipped & diagnosed | blend/multi-variant rendering deferred; ARM64 hardware NOT VERIFIED |
| Resource caching | MISSING | re-decodes per load | cache layer |
| Error reporting | DONE | typed errors, warnings, loud failures | none |

### 2.6 World engine (PRD §7)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Block registry/identifiers | DONE | StateRegistry | none |
| Block states | DONE | canonical `block[k=v]` states, sorted properties, stable ids, error handling | generic Bedrock property schemas still future |
| Block properties | PARTIAL | collision boxes, hardness/replaceable metadata | generic property/interaction schemas |
| Geometry references | DONE | BlockTable/BlockArt | generic models |
| Collision definitions | PARTIAL | auto/none/explicit boxes + slab/stair/wall/fence geometry; player physics consumes per-state table | neighbor-derived fence/wall arms, exact Bedrock boxes |
| Neighbor queries | DONE | culling/AO/connection | none |
| Interaction metadata | PARTIAL | hardness/replaceable parsed; break/place wired with empty-cell + player-overlap rules | hardness timing/drops and replaceable-plant rules |
| Chunk storage | DONE | sparse sections | palette compaction optional |
| Chunk loading/unloading | DONE | lifecycle + `ChunkStreamer` radius/hysteresis, cold parking, player-centered frame-loop updates, GPU mesh eviction, snapshot preservation | budgeted/background generation |
| Chunk visibility | DONE | section AABB/frustum | streaming integration |
| Chunk mesh generation | DONE | SectionMesher | animated textures later |
| Chunk update scheduling | PARTIAL | dirty sections + player-centered stream deltas; renderer chunk eviction | budgeted/background generation |
| Chunk persistence | DONE | BREADSIM1 nests BREADW01 v3 (world/entities/items) + scheduler/tick/block-update/redstone runtime; round-trip/corruption tests | Android world-save UI |
| Memory management | PARTIAL | sparse storage, encoded cold parking, live GPU chunk eviction | budgeted streaming + ARM64 memory measurements |
| World/render separation | DONE | authoritative `World`, renderer snapshots | none |

### 2.7 Simulation (PRD §8)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Central scheduling/fixed ticks | DONE | TickScheduler | none |
| Block update processing | PARTIAL | deterministic block queue integrated with engine; cell+6 neighbours scheduled | behavior handlers/redstone |
| Scheduled block updates | PARTIAL | UpdateQueue total order | integrate with world/registry |
| Neighbor update handling | PARTIAL | engine schedules six neighbours deterministically | component-specific reactions |
| Event queues | DONE (infrastructure) | deterministic EventQueue + block/section queues | consumers/gameplay events |
| Entity updates | PARTIAL | deterministic store + fixed-tick integration + BREADW01 v2 persistence; item entities with v3 persistence; entity rendering foundation (bounded box meshes, interpolation, model registry) | behavior/AI/collision/rendering |
| Simulation state management | PARTIAL | world/scheduler/entities/events; BREADSIM1 persists tick, block updates and redstone timers; continuation tests | behavior consumers, streamer/world-save UX |
| Deterministic testing | DONE | scheduler/queue tests | expand behavioral corpus |
| Redstone components | PARTIAL | wire/repeater/torch/comparator/observer/piston/lamp states transition in the headless world; locking + burnout | slime/honey, behavior-handler breadth; comparator oscillation fixed, subtract/compare tested |
| Signal propagation/ordering | PARTIAL | deterministic phase order + wire step-up/down links, replay + snapshot persistence | Bedrock update-order parity/vertical edge rules UNKNOWN |
| Power calculations/interactions | PARTIAL | wire/comparator/torch/repeater, 12-block piston push, sticky/slime/honey retraction chains, destination/adjacent-piston validation | piston timing, entity transport, full immovable list; comparator oscillation fixed |
| Bedrock-specific validation | PARTIAL | 4 graph + 44 world corpus cases; combined replay; canonical redstone render golden; samples-gated schemas | live-client reference captures |
| Exact update ordering/timing | UNKNOWN | BREAD deterministic phase order + research track/hypotheses/fixtures | live Bedrock tick-by-tick observations |
| Redstone component rendering | PARTIAL | canonical states through real mesh path with BREAD fixture textures (`vanilla_redstone_320x180.png`) | vanilla models/materials/animation and in-game asset integration |

### 2.8 Android runtime (PRD §9)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| ARM64 support | PARTIAL | builds, never run | hardware blocked |
| Native lifecycle | DONE | android-activity events | none |
| Touch input | DONE (basic) | motion events → joystick/look/jump + held break/place/hotbar, content-rect zones, multi-touch roles | UI scaling/options, key/gamepad bindings |
| GPU integration | DONE | wgpu Vulkan | none |
| Asset access | DONE | AssetManager fixtures | none |
| Storage management | DONE (player) | app-private `BREADP01` player/hotbar save/restore on pause/destroy | general settings/world save UI |
| Efficient memory | UNVERIFIED | no hardware measurements | ARM64 |
| Background/foreground | PARTIAL | pause/resume logs, renderer lifecycle | suspend/resume policy |
| Crash diagnostics | DONE | panics, FATAL markers, harness | none |
| APK packaging | DONE | reproducible APK/audit | none |

### 2.9 Performance (PRD §10)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Low memory | UNVERIFIED | sparse storage; no hardware PSS | ARM64 + budget |
| GPU resource management | DONE | explicit texture/mesh ownership | streaming/unload |
| Efficient chunk meshing | DONE | dirty remesh, host benchmarks | larger-world benchmarks |
| Reduced CPU-GPU sync | DONE | no per-frame readback on AVD | none |
| Efficient allocation/cache-friendly | PARTIAL | AoS u16 sections; HashMap chunks | palette/bit-pack, SoA evaluation |
| Parallel processing | MISSING | single-threaded mesher | measure then parallelize |
| Efficient simulation scheduling | PARTIAL | fixed scheduler/queue | Phase 6/8 |
| Incremental updates | DONE | dirty sections/mesh cache | none |
| Scalable render distance | PARTIAL | player-centered radius/hysteresis streaming + GPU eviction | runtime distance setting, budgeted/background generation, ARM64 measurements |
| Benchmarks: CPU/GPU/FPS/memory/chunk/mesh/resource/sim | PARTIAL | host release + AVD SwiftShader; mesh/upload | ARM64; chunk gen/resource/sim throughput |
| No premature optimization | DONE | measured slices, rejected speculative changes | maintain |

### 2.10 Reference validation (PRD §11)

| Requirement | Status | Evidence | Remaining |
|---|---|---|---|
| Visual comparison vs Bedrock | UNVERIFIED | BREAD goldens, samples renders | no licensed Bedrock screenshots/device comparison |
| Behavioral comparison | MISSING | — | Phase 8 corpus, emulator/device |
| Regression tests | PARTIAL | 511 tests, 54 golden fns/49 files + 44 vanilla-redstone corpus cases + 4 graph corpus cases | live-client behavioral corpus |

---

## 3. Dependency graph (unfinished work)

```
Animated textures (S7)
  └─ needs atlas frame metadata + animation scheduler; no dependency on hardware blocker

Specialized block rendering (S8) — increment complete, not fully DONE
  ├─ block-state/property model (Phase 6a DONE) drives orientation for doors/trapdoors/panes
  ├─ remaining families (beds/lanterns/chains/etc.) — future work
  ├─ Bedrock parity evidence — unavailable (UNKNOWN)
  └─ fence-gate `in_wall` collision semantics — UNKNOWN

Block-state/property + collision/interaction metadata (6a)
  ├─ collision/physics (Phase 7a)
  ├─ block interaction/inventory (Phase 7b)
  └─ redstone components/state variants (Phase 8)

Chunk lifecycle + serialization (6b) — DONE
  ├─ deterministic streaming + cold parking (6d) — DONE
  ├─ player-centered frame-loop streaming + GPU eviction (6f) — DONE
  ├─ scalable render distance — PARTIAL (runtime distance control/budget open)
  ├─ save/load and deterministic worlds — DONE
  └─ memory/streaming measurements — host only

Block update/neighbor/event system (6c) — PARTIAL
  ├─ redstone scheduled updates
  ├─ observer/piston interactions
  └─ entity behavior (persistence/integration 6e DONE)

Player controller/touch/collision (7a) — DONE increment
  ├─ first-person camera — DONE increment
  ├─ block interaction/inventory/HUD (7b) — DONE increment
  └─ stacks/held-break/drops + player persistence (7c) — DONE increment
      └─ item icons/entities, tools, crafting, hand rendering remain open

Redstone engine (8) — PARTIAL (8a–8l)
  ├─ components/locking/burnout/step-up + runtime persistence — headless
  ├─ Bedrock order parity — UNKNOWN (no published Bedrock intra-tick order; documented as reference-dependent blocker, not invented)
  ├─ slime-honey — PARTIAL (sticky push/retract with 12-block limit implemented; corpus coverage: slime_piston_push, sticky_piston_retract, sticky_slime_retract, slime_multi_chain_push, honey_chain_push)
  ├─ live-client validation — BLOCKED (no Bedrock client/device available)
  ├─ Bedrock behavioral corpus — 4 graph + 44 world cases (wire, repeater, torch, comparator, observer, piston, slime, honey)
  ├─ simulation-performance baseline — measured (64-wire circuit ~119 ms/step debug; idle-circuit cost from full-world scan documented)
  └─ simulation-performance optimization — not started (no architecture change without measurement justification)

Water/translucency (5-remaining)
  └─ BLOCKED: performance strategy on physical ARM64; no SwiftShader substitute
```

---

## 4. Execution roadmap

### Phase 5 (remaining unblocked)

**S7 — Animated block textures (flipbook) — DONE (follow-up 2026-12-03)**
- Requirement: PRD §5.2/§6/§12 Phase 5 animated textures.
- Implementation (preserved from `55f470b3`, not rewritten): flipbook parser,
  `AnimationCatalog`/`AtlasAnimator`, frame-0 slot updates at all mips via
  `queue.write_texture`; no vertex/shader/pipeline/mesh changes.
- Follow-up implemented: `replicate` (validated, pixelated, regenerated mips);
  variant-0 resolution; `atlas_index`/`atlas_tile_variant` equality check;
  explicit-frame-order preservation; frame-index validation against actual strip
  slots; `AnimationCatalog::skipped()` diagnostics (static/missing/unpacked
  variant/out-of-range/replicate-too-large/invalid-geometry/duplicate);
  `AtlasAnimator::replacing()` reload safety (full re-upload, no stale pixels);
  atlas size / mip-count mismatch rejected before upload; dedicated visual
  20 Hz `VisualTickClock` with 250 ms stall clamp and pause/resume discard;
  Android lifecycle wired (pause/resume discard pending time) + per-tick upload
  stats logging (`BREAD-animation`).
- Isolated S7 validation scene: `assets/fixtures/s7/` (BREAD-authored
  `s7_anim` 8-frame 16×16 strip), selected by `<data_dir>/bread.scene` = `s7`
  so normal gameplay and prior goldens are untouched; face_top animates
  (`ticks_per_frame=8`, `blend_frames=true`).
- Samples-gated host validation: real vanilla `water_still_grey`,
  `water_flow_grey`, `lava_still`, `lava_flow` strips; frame counts match actual
  geometry (32/32/32/16); only changed frames upload (~1 s of animation never
  approaches a full-atlas rewrite); texture animation only — no fluid
  movement/refraction/simulation.
- Validation: parser/catalog/GPU unit tests (incl. determinism, unchanged-frame
  no-upload, replacement, determinism, out-of-range rejection); golden pairs at
  fixed ticks unchanged; `animated_tick0`/`animated_tick4` pixel-identical;
  workspace tests + samples-gated tests + Clippy/fmt clean; BREAD-only APK asset
  audit clean; Android arm64/x86_64 compile.
- Deferred: `blend_frames` rendering, multi-variant rendering (>0), fluid
  simulation, PBR-layer animation. ARM64 hardware NOT VERIFIED.

**S8 — Specialized block rendering (increment complete, not fully DONE)**
- Requirement: PRD §5.2/§5.3/§12 Phase 5.
- Implementation (preserved, not rewritten): `GeometrySpec` archetypes
  (cube/box/slab/stair/wall/fence/fence-gate/door/trapdoor/pane/composter/cake/cross/water)
  rendered through `cell_geometry()` → `emit_boxes()` with no pipeline change.
- Increment completed 2026-12-03: fence-gate collision made state-aware
  (`BlockDef::special_boxes()`: closed = posts + bar, open = posts only, all 4
  cardinals; `in_wall` semantics UNKNOWN); 21 mesh-level unit tests covering
  slabs, stairs, walls, fences, fence gates, doors, trapdoors, panes,
  composters, cakes, crosses, water, boxes, plus face-culling, UV-correctness
  and determinism tests; dedicated `fence_gate_320x180.png` golden; all 54
  pre-existing goldens unchanged.
- DoD (met for this increment): geometry + culling + goldens for implemented
  archetypes; no full-cube fallback for fence gate (collision now state-aware);
  mesh-level proof; collision/render separation verified.
- NOT DONE / NOT VERIFIED: Bedrock parity (no reference); stair/door/trapdoor/
  pane/composter/cake geometry coords INFERRED; remaining families
  (beds/lanterns/chains/candles/anvils/hoppers/etc.); fence-gate `in_wall`
  UNKNOWN; APK/AVD/physical ARM64 validation NOT VERIFIED.
- Dependency: 6a state properties for orientation (already wired).

### Phase 5a — Dynamic block lighting (BREAD-defined, inferred)

Lighting is **derived** state computed from authoritative blocks and stored in a
separate `bread_world::LightStore` owned by the engine/game layer; the renderer
only reads baked values (GPU never authoritative). Model: one block-light channel
0–15, source emission, opaque attenuation, 6-neighbour spread; bounded 3×3-chunk
flood recompute (range 15 < chunk 16 ⇒ order-independent). Light is **not
persisted**; recomputed deterministically from blocks on load (save-compatible,
no stale light). Exact Bedrock lighting is **UNKNOWN**; no parity claimed.

- **5a-1** DONE increment `45543ef8`: `LightStore` + `recompute_region`
  (deterministic, order-independent, boundary-crossing, source-removal).
- **5a-2** DONE increment (this change): `Vertex` gains a baked light channel
  (stride 28); `mesh_section`/`mesh_dirty` sample the light store (block + face
  neighbours); shader applies `mix(0.2,1,light)` (BREAD-defined ambient floor).
  `block_light_320x180.png` golden; existing goldens unchanged (light 255 = full).
- **5a-3** DONE increment (this change): Game owns a derived `LightStore`
  (enabled by default); `set_block` and `generate_pending` recompute the 3×3 box
  deterministically and mark sections dirty; `frame_update` bakes light. Light is
  never persisted (recomputed from blocks). 440 tests; 36 goldens; APKs
  0bcb3fd9/49bec20a; AVD 4/4.
- **5a-4** DONE increment: `light_recompute_baseline` (ignored, release).
- **5a-5** DONE increment (this change): **correctness audit + fix**. The old
  algorithm seeded sources only from the 3×3 write box, so a source in chunk +2
  (x=32) had its contribution to x=31 erased by an unrelated chunk-0 recompute.
  Fix: seed a **5×5** region (write ±2) while clearing/writing only the **3×3**
  write region and bounding BFS to it; scan only existing sections. Regression
  tests cover external sources in ±X/±Z and vertical, plus insertion-order
  convergence. New baseline (section-aware): host EPYC 7763 **mean 1.79 ms**
  (min 1.67 / median 1.71 / max 2.80), 2960 lit blocks — host x86_64 only,
  **physical ARM64 NOT VERIFIED**; per-edit cost is within a 60 fps budget for
  occasional edits. 446 tests; 36 goldens; APKs bb5ebbcd/af8b3652; AVD 4/4.

### Phase 5b–5e — Advanced rendering increments (BREAD-defined, inferred)

- **5b-1** `fa4106f7`: block light applied to PBR material path (`pbr_block_light` golden).
- **5b-2** `9497ab88`/`e35b9516` chain: smooth per-corner lighting (`face_light`/`face_sky`, `smooth_light` golden).
- **5b-3** `31809920` chain: pane family fixture (`pane` golden).
- **5c-1** `fa4106f7` chain: separate skylight channel (`SkyLightStore`, `recompute_skylight_region`, `skylight` golden).
- **5c-2** `4462ff04`: skylight hardening (per-column sky-top cache) + environment intensity (`WorldLighting.skylight_intensity`, `env_sky_*` goldens).
- **5d-1** `599beec3`: door/trapdoor fixtures (`doors_trapdoors` golden).
- **5d-2** `345ad0ff`: coverage audit + composter fixtures (`composters` golden); golden reconciliation (none removed).
- **5d-3** `800f3b7c`: cake/box fixtures (`cake_box` golden) + translucency design (`docs/audit/translucency-baseline.md`).
- **5e-1** `a451cd6f`: generic translucent pass (`MATERIAL_TRANSLUCENT`, per-section back-to-front sort, `translucent` golden).
- **5e-2** `a6e106da` chain: static water geometry + material. `GeometrySpec::Water`
  (BREAD-defined): lowered top (14/16) unless water above, sides only vs non-water,
  no internal faces, routed through the translucent pass (0.6 BREAD alpha; audited
  water alpha/MER noted, not auto-PBR). `bread:water` fixture + `water_320x180`
  golden. Water mesh 1280 verts/640 tris, ~0.37 ms/section (host x86_64). 495 tests;
  46 goldens; APKs a6e106da/dce722f2; AVD 4/4.
- **5f-1d shadow validation** DONE increment (this change): dedicated acne/peter-pan/PCF-edge/sloped goldens (`docs/audit/shadow-validation.md`); bias audit (clip.z correct; normal-offset not justified); per-receiver perf decomposition (host software). 502 tests; 53 goldens; APKs unchanged 73058d93/e37c7bf3 (5f-1c, no app change); AVD 4/4. Shadows default off; Bedrock parity UNKNOWN; ARM64 NOT VERIFIED.
- **5f-1c shadow hardening** DONE increment (this change): slope-scaled bias (`fwidth` base 0.0015 + slope 2.0) replacing constant; translucent materials now receive shadows (receive-only, not casters); `translucent_shadows_320x180` golden; receiver cost baseline (host software: off 2.08 / on 5.09 / +3.01 ms). 502 tests; 49 goldens; APKs 73058d93/e37c7bf3; AVD 4/4. Acne/peter-panning goldens + PCF edge still partial; Bedrock parity UNKNOWN; ARM64 NOT VERIFIED.
- **5f-1b shadow receivers** DONE increment (this change): camera layout extended (shadow depth tex binding 2, comparison sampler 3, light-VP uniform 4) via `camera_bind_group`; `fs_opaque/cutout/pbr` multiply by `shadow_factor` (PCF 3×3, bias 0.002) exactly once; shadows default OFF (w=0 flag) so existing goldens unchanged; `shadows_320x180` golden (enabled). 501 tests; 48 goldens; APKs b78bc3fd/8080b504; AVD 4/4. Translucent/water receive-only (not wired). Bedrock parity UNKNOWN; ARM64 NOT VERIFIED.
- **5f-1a shadows infra** DONE increment (this change): `ShadowMap` (Depth32Float 1024², comparison sampler, depth-only pipeline, own bind group), texel-snapped orthographic light matrix from sun dir + camera, depth-only caster pass (opaque+cutout) in the real renderer, degenerate-sun fallback. NO receiver/shader/camera-layout change; goldens unchanged. 500 tests; APKs fb1dcca0/ca95fe33; AVD 4/4. 5f-1b (receivers) still open.
- **5f-1 shadows** BLOCKED (scoping): `docs/audit/shadows-blocker.md`. Requires shared camera-layout/uniform + depth-only pass (core contract change); split into 5f-1a (resources+matrix+depth pass) then 5f-1b (receivers). No shadow code shipped; goldens preserved. Bedrock shadow parity UNKNOWN; ARM64 NOT VERIFIED.
- **5 post-water audit** (this change): Phase 5 matrix (`docs/audit/phase5-completion.md`),
  geometry coverage guard (all 14 GeometrySpec families incl. fence gate), shadows
  feasibility proposal (not implemented). 496 tests; 47 goldens; APKs b206537e/26361293;
  AVD 4/4. Recommended next: 5f-1 dynamic shadows.
- **5e-1 follow-up** `4d38503c`: camera-eye correctness (`camera_eye_from_vp` = VP⁻¹·(0,0,−1,0), verified vs real transforms) + water resource/geometry audit (`docs/audit/water-resources.md`, not implemented). 491 tests; 45 goldens; APKs dd3575f1/45e8835c; AVD 4/4.
- **Limitations (all above):** per-section translucent sort only (within/cross-chunk per-quad overlap not guaranteed); partial-geometry flat-lit; single light channel (no skylight/day-night cycle); water not implemented. Bedrock parity **UNKNOWN**; physical ARM64 **NOT VERIFIED**.

### Phase 5 — Bedrock Fancy fidelity (audit)

Full audit in `docs/audit/minecraft-bedrock-fancy-fidelity.md`. BREAD has a broad, tested renderer (materials, lighting, AO, water, shadows), but **Bedrock Fancy parity is UNKNOWN for every subsystem** — no Bedrock reference is available in this environment (BLOCKED). Shadows (5f) are BREAD-defined, isolated, default off; their necessity in Bedrock Fancy is UNKNOWN. No VERIFIED_BEDROCK claim is made. Physical ARM64 NOT VERIFIED. Interim internet documentation evidence (7 sources, no images) in `docs/audit/internet-reference-quality.md`: Fancy = circular entity ground shadows; directional block shadows not documented. Parity still UNKNOWN. Entity rendering foundation DONE increment (this change): `bread_render::entity` box mesh + `RenderWorld::set_entities`; `bread_runtime::entity_render` model/instances (interpolation). Entity ground shadows still open (separate pass).

### Phase 6 — World & simulation foundations — DONE

Per the original PRD (§12, Phase 6), the six required components are all
implemented and tested:

- **World storage** — BREADW01 v3 snapshots (world + registry + biomes + sections + entities + item entities), round-trip deterministic, corrupt/truncated snapshots fail loudly, parked chunks survive snapshots.
- **Block state management** — StateRegistry with canonical namespaced states and properties (6a), deterministic ids.
- **Chunk lifecycle** — load/unload/park/reactivate (6b), streaming with radius/hysteresis (ChunkStreamer), GPU mesh eviction.
- **Tick scheduler** — TickScheduler driving the deterministic headless tick loop.
- **Block update system** — BlockUpdateQueue (deterministic BTreeSet total order), `set_block` schedules cell + 6 neighbors, drain per tick, survives save/restore (6c).
- **Entity infrastructure** — EntityStore consolidated into `World` as the single source of truth (6e), spawn/lookup/mutation/removal, stable ids, save/restore, ordinary entities rendered through the entity mesh path (separate from dropped items on the item mesh path), fixed-tick gravity + block-floor collision (6g).

**Deliverable "Functional world and simulation foundations": met.**

Scope notes (kept explicit, not silently moved into Phase 6):
- Entity behavior/AI/pathfinding is **not** a Phase 6 PRD requirement (Phase 6 specifies *entity infrastructure*, not behavior); it remains future work. No speculative mob-AI system was added.
- Budgeted/background chunk generation is a performance optimization, not a hard Phase 6 requirement (PRD §10: do not introduce premature micro-optimizations; establish benchmarks first). Deterministic chunk generation with a budget exists (`generate_chunks(budget)`); background/streaming generation tuning is future work.
- Terrain generation (6h) is BREAD-defined/inferred, not an explicit PRD requirement; Bedrock worldgen parity is UNKNOWN.

Existing increments retained unchanged: 6a, 6b, 6c, 6e, 6g, 6h-1 through 6h-6.
  reconstructs generated/pending. BREAD-defined.
- **6h-3** DONE increment `e9381e64`: `terrain_320x180.png` golden renders four
  generated chunks through the real pipeline. BREAD-defined.
- **6h-4** DONE increment `a96c3f76`: opt-in `Game::enable_terrain` +
  `generate_pending(budget)`; Android frame loop generates 1 column/frame.
  BREAD-defined; Bedrock worldgen UNKNOWN.
- **6h-5** DONE increment (this change): persistence-contract test
  (`terrain_never_overwrites_modified_chunks`) + chunk-generation performance
  baseline + budgeted-vs-background clarification.

**Chunk-generation performance baseline (PRD §10, host only).** Reproducible via
`cargo test --release -p bread-runtime --lib chunk_generation_baseline -- --ignored --nocapture`.
Measured on the Codespace host (AMD EPYC 7763, 2 vCPU, x86_64 Linux), release
build: **225 chunks in ~459 ms (~2.04 ms/chunk), process RSS ~11 MB**. This is a
host x86_64 measurement only; **physical ARM64 performance is NOT VERIFIED** and
must be measured on a real device before any ARM64 claim. Generation is
**incremental/budgeted** (N columns per call/frame), **not** background
worker-thread concurrency; no background threads are introduced without a
demonstrated need and a correctness-preserving design.

**Persistence contract.** Generated columns are ordinary chunk data in
`BREADW01`; generation only ever fills **empty** columns and marks them
generated, and restore marks any column with data as generated (never pending),
so **generated terrain never overwrites player-modified data**. The seed /
generator config / version are **not** persisted: after restore terrain is
disabled until the caller re-enables it, and a config change applies only to
still-empty columns (already-generated data is preserved). No generator-version
field exists yet (documented limitation).

**6d — Automatic chunk streaming and memory handoff**
- Deterministic load radius + hysteresis, park/unpark encoded columns, snapshot
  preservation, engine `StreamDelta`, renderer mesh eviction.
- DoD: radius/hysteresis/ordering tests, parked-data persistence, deterministic
  deltas, prior goldens unchanged.
- Status: DONE (`315bce12`); budgeted/background generation and frame-loop
  render-distance control remain open.

**6f — Player-centered frame-loop streaming**
- Game-driven streamer updates on chunk crossing, loaded-section marking and
  GPU chunk eviction in the Android loop.
- Status: DONE increment (`1faaa33c`); synchronous/unbudgeted, no generation.

### Phase 7 — Gameplay

**7a — Player controller, collision, physics, touch/camera**
- First-person camera, touch look/move, gravity/collision/AABB sweeps.
- Status: DONE increment (`7dd96bfe`); Bedrock constants/parity and advanced
  movement states remain open.
- **7b — Block interaction, inventory, HUD**
- Raycast break/place, hotbar/inventory model, minimal native HUD, persistence of
  selected slot.
- DoD: playable fixture walkthrough, interaction tests, AVD screenshots.
- Status: DONE increment (`2dc62ddf`) for raycast break/place, nine-slot hotbar,
  HUD overlay and touch actions; first playable loop available.
- **7c — Stacks, held breaking/drops, persistence:** DONE increment
  (`3d88c851`). Stack counts, held-break hardness timing, direct hotbar drops,
  `BREADP01` player/hotbar persistence, content-rect touch mapping and count
  digits.
- **7d — Atlas-sampled item icons:** DONE increment (`dc4bd8eb`). Textured UI
  icon pipeline, block up-face icons under count digits, regenerated HUD
  golden.
- **7e — Tools, durability and tool-dependent breaking:** DONE increment
  (`5126065e`). Block/tool item model, resource tool metadata, matched-tier
  speed/drop rules, durability loss, BREADP01 v2 and tool hotbar slots.
- **7f — Item entities, drops, pickup and persistence:** DONE increment
  (`f3867d53`). Bounded world item store, real block drops, gravity/floor
  physics, delayed pickup, despawn lifetime, `BREADW01` v3 persistence.
- **7g — Dropped-item rendering:** DONE increment (`31809920`). Textured item
  cubes through the shared world pipeline, item mesh from authoritative item
  entities, new items golden.
- **7h — Directional placement orientation:** DONE increment (`be13f7c3`).
  Yaw→facing mapping, canonical property/fixture stair-name rewrite, append-only
  east stair state, oriented placement. Exact Bedrock rules remain UNKNOWN.
- **7i — Crafting model and panel:** DONE increment (`16df294d`). Shapeless
  multiset recipes, fixture stone/slab recipes, 3×3 panel + output preview,
  touch craft mode. Panel visual not confirmed on AVD; Bedrock recipe/UI parity
  remains UNKNOWN.
- **7j — HUD upload fix:** DONE increment (`e35b9516`). Removed overlay upload
  skip, added large-panel golden/regression and harness foreground capture.
- **7k — Crafting panel verified:** DONE increment (`c0d74494`). Pure
  `crafting_panel_rects`, panel golden, and AVD pixel-diff evidence confirm the
  panel, 3×3 grid, close button and output box render. Bedrock recipe/UI parity
  remains UNKNOWN.
- **7l — First-person viewmodel:** DONE increment (`9497ab88`). Held block/tool
  rendered as a tinted cube in front of the camera. Flat cube only; vanilla
  hand/tool models and swing animation remain open.
- **7m — Dropped-item merging:** DONE increment (`a67e8637`). Nearby same-state
  drops merge up to the stack limit, deterministically. Merge radius/stacking are
  BREAD-defined, not Bedrock-verified.
- **7n — Shaped crafting:** DONE increment (`2ae921f7`). Exact 3×3 shaped
  recipes (shapeless then shaped), fixture 2-stone-vertical recipe. Exact
  patterns are BREAD-defined; Bedrock recipe parity remains UNKNOWN.

### Phase 8 — Redstone engine

- Evidence corpus first: Bedrock component docs/community observations; no Java
  assumptions. Implement dust, torch, repeater, comparator, observer, pistons,
  redstone block; update ordering/power propagation; deterministic scenarios.
- **8a — Evidence/catalog/power-graph foundation:** DONE increment
  (`2154df43`). Official component state schemas, generic deterministic
  producer/conductor/consumer graph and corpus runner. Vanilla component
  behavior, state transitions, delays, update ordering and world wiring remain
  open; exact vanilla semantics are UNKNOWN.
- **8b — BREAD fixture circuit integration:** DONE increment (`74d40a6c`).
  BREAD-authored torch/wire/lamp states/assets, deterministic world scan/sync,
  lamp off/on transitions and remesh, redstone render golden. Still not a
  vanilla redstone implementation; timings/order remain UNKNOWN.
- **8c — Guide-derived repeater/torch state machines:** DONE increment
  (`e414a7b4`). 1–4 redstone-tick repeater with pulse extension/short-off
  suppression and P/C-tick phasing; torch support inversion; evidence record
  and 5-case component corpus. Standalone state machines, not wired to vanilla
  block states; comparator/observer/piston/locking/burnout remain open.
- **8d/8e — Vanilla state wiring and component transitions:** DONE increment
  (`f52d3c49`). Canonical wire signal/connection states, torches, repeaters,
  lamps and redstone blocks; deterministic world scan/solve writing state back;
  P/C-tick repeater/torch transitions; weak power through solids; headless
  engine stepping; world-level corpus. Horizontal-only wire connections,
  INFERRED orientation/decay.
- **8f/8g/8h — Comparator, observer, locking, burnout:** DONE increment
  (`146cb753`, `f1ff05fe`). Analog compare/subtract with side inputs and
  fixed-point chains; powered-side repeater/comparator locking; observer
  front-change pulses; inferred torch burnout/wake rate limiter. Pistons, full
  ordering/persistence and live-client validation remain open.
- **8i — Pistons:** DONE increment (`b150c2ec`). Canonical piston/head states,
  inferred four-game-tick action, 12-block contiguous push, immovable refusal,
  normal/sticky retraction. No slime/honey chaining, entity movement, block
  breaking or exact Bedrock timing/order.
- **8j — Deterministic order/replay/persistence:** DONE increment
  (`a2f96980`). Explicit per-tick phase order, combined repeater→comparator
  replay, engine snapshot resume. Bedrock update order remains unproven;
  in-flight timer/pulse state is not persisted.
- **8k — Wire step-up/down:** DONE increment (`461a3b25`). Explicit wire links
  for step-up over solids and step-down over air; canonical `up` connection
  states; signal/mask/lamp tests and world corpus. Exact Bedrock vertical edge
  rules remain inferred.
- **8l — Runtime and scheduler persistence:** DONE increment (`22df0b9e`).
  `BREADSIM1` persists scheduler tick, pending block updates, counters and all
  in-flight redstone timers/pulses; save/restore continuation tests match
  uninterrupted runs. Android world-save UX and Bedrock save compatibility
  remain open.
- **8m — Slime/honey piston propagation:** DONE increment (`4ddae2b6`).
  Recursive sticky-block push expansion with the 12-block limit, destination
  validation and deterministic clear-then-write movement.
- **8n — Sticky retraction chains and piston edge validation:** DONE increment
  (`0bde61a1`). Reverse sticky structures, head-vacated/destination validation,
  conflicting-destination and adjacent-piston refusal, corpus. Entity transport,
  full immovable lists and exact ordering remain open.
- **8o — Canonical redstone rendering:** DONE increment (`39dfc727`). Vanilla
  component states render through the real mesh path with BREAD fixture
  textures and a new golden. Vanilla models/materials and in-game asset
  integration remain open.
- **8p — Comparator oscillation fix + dynamic behavior tests:** DONE increment
  (`f5d38a85` / `2b67d64e` / `b3665e78` / `65f8aa75` / `7a408085`). Limited each
  comparator to one state change per step within the fixed-point loop,
  preventing uncontrolled oscillation in feedback circuits (comparator clocks)
  while allowing chain propagation via re-scanning. Added comparator subtract
  mode tests with nonzero side input (side==back → output=0 subtract, output=back
  compare), comparator clock regression, observer repeated pulses, repeated piston
  activation, observer-and-piston co-existence, comparator-controlled repeater
  locking, multiple independent circuits, save/load during pending observer pulse
  and piston extension, and revision cache invalidation regression tests
  (block change, component state write, cache reuse on idle).
- DoD: behavioral tests against documented Bedrock semantics; performance budget;
  unresolved discrepancies documented as UNKNOWN/INFERRED.

### Blocked items

- **Water + general translucency:** BLOCKED on physical ARM64 performance strategy
  (owner constraint) and hardware validation. Do not implement via SwiftShader
  assumptions.
- **Sky/fog cubemap/LUT optimization:** BLOCKED on physical ARM64 benchmarking.
- **Bedrock visual/behavioral parity:** external reference device unavailable;
  remains UNVERIFIED. No false claims.

---

## 5. Definition of Done (per requirement)

Every matrix row moves to DONE only when:
1. implementation exists and is wired into the real runtime path;
2. tests cover the behavioral contract (unit + integration/golden as appropriate);
3. validation evidence is recorded (host, samples and/or Android AVD);
4. limitations/evidence class are documented;
5. reproducibility/asset-audit gates pass for Android-affecting changes.

The project is complete only when all PRD requirements are DONE or explicitly
BLOCKED with external evidence; no blocked item may be represented as complete.

---

## 6. Slice log

| Commit | Slice | Summary / tests | Requirements |
|---|---|---|---|
| `c7b5d111` | Phase 5 S6 | mesh-time AO; 225 tests; goldens 22 | PRD §5 lighting/AO |
| `309a2888` | corrective | west-face geometry; 225 tests | PRD §5 block geometry |
| `55f470b3` | Phase 5 S7 | animated textures; 235 tests; 25 goldens | PRD §5.2/§6/Phase 5 |
| `46ebcfff` | Phase 6 foundation | canonical states, collision metadata, block update queue; 241 tests | PRD §7.1, §8 |
| `9c2407a1` | Phase 6b/6c | snapshots, lifecycle, entities, events; 247 tests | PRD §7.2/§8 |
| `ba851d0b` | Phase 5 S8 | doors, trapdoors, panes, composters, cake; 252 tests/28 goldens | PRD §5.2/§12 Phase 5 |
| `315bce12` | Phase 6d | deterministic streaming radius/hysteresis, cold parking, snapshot preservation, mesh eviction; 266 tests/28 goldens | PRD §7.2/§10 |
| `7dd96bfe` | Phase 7a | player AABB physics/collision, first-person camera, touch joystick/look/jump, shape-derived collision; 282 tests/28 goldens | PRD §7/§9 |
| `2dc62ddf` | Phase 7b | raycast break/place, nine-slot inventory, HUD overlay, touch actions; 295 tests/29 goldens | PRD §7/§9 |
| `2154df43` | Phase 8a | official redstone schemas, generic power graph, corpus runner; 306 tests | PRD §8.1 |
| `74d40a6c` | Phase 8b | fixture torch/wire/lamp circuit, world sync/remesh, redstone golden; 311 tests/30 goldens | PRD §8.1/§8 |
| `253a3c4a` | Phase 6e | entity persistence in BREADW01 v2, validated restore, fixed-tick integration; 317 tests | PRD §8 |
| `1faaa33c` | Phase 6f | player-centered streaming, loaded-section marking, GPU chunk eviction; 318 tests | PRD §7.2/§10 |
| `e414a7b4` | Phase 8c | guide-derived repeater/torch state machines + 5 component corpus cases; 326 tests; reproducible APKs b07d9116/10eea66c; AVD 4/4 | PRD §8.1 |
| `f52d3c49` | Phase 8d/8e | canonical vanilla wire/repeater/torch/lamp state wiring, headless stepping, world corpus; 341 tests; APKs b31790c3/595b697f; AVD 4/4 | PRD §8.1 |
| `146cb753` | Phase 8f/8g | comparator compare/subtract + side locking, observer pulses, corpus; 349 tests | PRD §8.1 |
| `f1ff05fe` | Phase 8h | inferred torch burnout/wake rate limiter; 350 tests; APKs f831460e/6fb4d5dc; AVD 4/4 | PRD §8.1 |
| `b150c2ec` | Phase 8i | piston/head states, 4-tick inferred action, 12-block push, sticky pull; 354 tests; APKs db72f742/2028c929; AVD 4/4 | PRD §8.1 |
| `a2f96980` | Phase 8j | deterministic phase order, combined replay + redstone snapshot persistence; 356 tests/21 corpus cases | PRD §8.1/§8 |
| `461a3b25` | Phase 8k | wire step-up/down links + canonical up states; 359 tests/22 corpus cases; APKs 80863ea2/d80596b6; AVD 4/4 | PRD §8.1 |
| `3d88c851` | Phase 7c | stacks/counts, held-break+drops, BREADP01 persistence, content-rect touch; 366 tests; APKs 6c124858/4a703a4b; AVD 4/4 | PRD §7 |
| `dc4bd8eb` | Phase 7d | atlas-sampled HUD item icons, textured UI pipeline, regenerated HUD golden; 368 tests; APKs c81a08a0/4821929b; AVD 4/4 | PRD §7 |
| `22df0b9e` | Phase 8l | BREADSIM1 scheduler/block-update/redstone runtime persistence, deterministic continuation tests; 382 tests; APKs 29e5a49b/51849b10; AVD 4/4 | PRD §7.2/§8 |
| `4ddae2b6` | Phase 8m | slime/honey recursive piston drag, 12-limit/destination validation, corpus; 384 tests; APKs d68460ba/6bb8ce2f; AVD 4/4 | PRD §8.1 |
| `0bde61a1` | Phase 8n | sticky slime/honey retraction chains, conflicting-destination/adjacent-piston validation; 387 tests; APKs 2d1010ac/bb5525c4; AVD 4/4 | PRD §8.1 |
| `39dfc727` | Phase 8o | canonical vanilla redstone render golden (31st golden); 388 tests; APK hashes unchanged; AVD 4/4 | PRD §5.2/§8.1 |
| `5126065e` | Phase 7e | block/tool item model, tool metadata, break planning/durability, BREADP01 v2; 392 tests; APKs 7a0e8f85/f2f8df70; AVD 4/4 | PRD §7 |
| `f3867d53` | Phase 7f | item entities, real drops, pickup/despawn, BREADW01 v3 item persistence; 401 tests; APKs 839c0355/092a541c; AVD 4/4 | PRD §7 |
| `31809920` | Phase 7g | dropped-item cube rendering, item golden; 404 tests; APKs 4d2afd47/dc69545f; AVD 4/4 | PRD §7 |
| `be13f7c3` | Phase 7h | yaw→facing orientation, append-only east stair, oriented placement; 407 tests; APKs edaca495/4f48cf48; AVD 4/4 | PRD §7 |
| `16df294d` | Phase 7i | shapeless crafting model/panel, fixture recipes; 412 tests; APKs b168c6ca/3990aaa5; AVD 4/4 | PRD §7 |
| `e35b9516` | Phase 7j | HUD upload skip fix, panel golden/regression, harness foreground capture; 414 tests/33 goldens | PRD §7 |
| `c0d74494` | Phase 7k | crafting panel pure rects + golden + AVD pixel-diff evidence; 416 tests/34 goldens; APKs 55204a7a/1e6ed55c; AVD 4/4 | PRD §7 |
| `9497ab88` | Phase 7l | first-person held-item viewmodel (block/tool cube), item tint; 417 tests/34 goldens; APKs 99c49177/256ce16d; AVD 4/4 | PRD §5/§7 |
| `a67e8637` | Phase 7m | dropped-item merging (same-state, stack-limited, deterministic); 419 tests/34 goldens; APKs 4181d16a/47bf803d; AVD 4/4 | PRD §7 |
| `2ae921f7` | Phase 7n | shaped 3×3 crafting recipes (exact pattern), fixture recipe; 420 tests/34 goldens; APKs d89a9c17/52277133; AVD 4/4 | PRD §7 |
| `fa4106f7` | Phase 5b-1 | block light on PBR path; pbr_block_light golden | PRD §5 |
| `4462ff04` | Phase 5c-2 | skylight hardening + env intensity; env_sky goldens | PRD §5 |
| `599beec3` | Phase 5d-1 | door/trapdoor fixtures; doors_trapdoors golden | PRD §5 |
| `345ad0ff` | Phase 5d-2 | coverage audit + composter fixtures; composters golden | PRD §5 |
| `800f3b7c` | Phase 5d-3 | cake/box fixtures; cake_box golden; translucency design | PRD §5 |
| `a451cd6f` | Phase 5e-1 | generic translucent pass; translucent golden | PRD §5 |
| `4d38503c` | Phase 5e-1 follow-up | camera-eye fix + water audit; 491 tests/45 goldens; APKs dd3575f1/45e8835c; AVD 4/4 | PRD §5 |
| `8dd783a9` | Phase 6g | entity gravity + floor collision, engine tick; 422 tests/34 goldens; APKs 1afa5b35/6834cf2e; AVD 4/4 | PRD §6 |
| `4a48ef5c` | Phase 6h-1 | deterministic terrain generator core (value-noise, order-independent); 428 tests | PRD §6 |
| `f36e1b49` | Phase 6h-2 | budgeted Engine terrain generation + persistence; 431 tests; APKs c3595cb7/7b3747b5; AVD 4/4 | PRD §6 |
| `e9381e64` | Phase 6h-3 | rendered terrain golden (4 generated chunks); 432 tests/35 goldens; APKs c3595cb7/7b3747b5; AVD 4/4 | PRD §6 |
| `a96c3f76` | Phase 6h-4 | budgeted per-frame terrain generation in Game/Android loop; 432 tests/35 goldens; APKs 92bade61/a198f43a; AVD 4/4 | PRD §6 |
| `efae58ab` | Phase 6g-2 | entity horizontal wall collision; 433 tests/35 goldens; APKs 729c0ea8/457b0b04; AVD 4/4 | PRD §6 |
| `(6h-5)` | Phase 6h-5 | terrain persistence-contract test + chunk-gen baseline (host ~2.04 ms/chunk); 434 tests/35 goldens; APKs 729c0ea8/457b0b04 | PRD §6/§10 |
| `60ded5ea` | Phase 6h-6 | entity rendering foundation: `bread_render::entity` box mesh + `RenderWorld::set_entities`; `bread_runtime::entity_render` model registry + `build_instances` interpolation; `Game::entity_mesh()` + Android `set_entities`; 515 tests/54 goldens; APKs faef36c4/f657c285; AVD 4/4 | PRD §7.3 |
| (S7 follow-up) | Phase 5 S7 follow-up | animated-texture conformance/validation: `replicate`, variant-0 resolution, `blend_frames` parsed (hard-switch), frame validation + skip diagnostics, catalog replacement safety, fixed-tick visual clock with pause/resume, isolated S7 validation scene fixture, samples-gated GPU tests on real vanilla water/lava strips; docs (ADR-0013, flipbook field audit, phase5-completion, PRD matrix) | PRD §5.2/§6/Phase 5 |
| (S8 increment) | Phase 5 S8 | specialized block rendering: fence-gate collision made state-aware (`special_boxes`: closed = posts + bar, open = posts only, 4 cardinals; `in_wall` UNKNOWN); 21 mesh-level unit tests (slabs, stairs, walls, fences, fence gates, doors, trapdoors, panes, composters, cakes, crosses, water, boxes) + face-culling, UV-correctness, determinism, collision/render separation; dedicated `fence_gate_320x180.png` golden; all 54 pre-existing goldens unchanged; docs (s8-coverage matrix, PRD matrix); APK/AVD/physical ARM64 NOT VERIFIED | PRD §5.2/§5.3/§6/Phase 5 |
| (Phase 6e fix) | Phase 6e — entity rendering integration | Fixed entity rendering: consolidated `EntityStore` into `World` (single source of truth); `Game::entity_mesh()` now renders ordinary `bread_world::Entity` (was double-rendering dropped items via `world.items()`); Engine delegates `spawn_entity`/`entities()`/`entities_mut()`/`save_world`/`restore_world` to `World`; snapshot persists/restores ordinary entities via `set_entities`. Dropped items remain on `set_items` only — no double render. | PRD §6.1/§6.7 |
