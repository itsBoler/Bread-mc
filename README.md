# BREAD

**Bedrock Redstone Emulator Accelerated Dynamics** — an Android (ARM64) engine
recreating Minecraft Bedrock Edition's rendering, world behavior and (eventually)
redstone simulation, built in Rust. Engineered for high visual and behavioral
fidelity against the Bedrock reference; not a voxel demo.

## Status

- **Phase 0 — Repository & environment audit:** done (`docs/audit/`).
- **Phase 1 — Core engine architecture:** done (`docs/audit/implementation-plan.md`).
- **Phase 2 — Android runtime & graphics backend:** done on the x86_64 AVD —
  `scripts/build-android.sh` produces reproducible APKs (`out/`), the app
  boots, Vulkan (SwiftShader) initializes, frames present, harness tests 4/4.
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 4 — World rendering:** done — authoritative world → chunk mesher →
  GPU mesh store → frustum-culled draws on the AVD; fixture island renders;
  samples-world host render passes.
- **Phase 4 corrective milestone — block geometry:** done — slabs, stairs, walls,
  fences, fence gates and plants render as real geometry with correct partial-geometry
  culling; 128 workspace tests; goldens for the island and a shape showcase.
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 slice 1 — biome tinting & PBR resources:** done — client-biome/climate
  parsing, 3,130 texture-set validation, linear MER/normal uploads, tint golden.
- **Phase 5 slice 2 — tint correctness & actual PBR shading:** done — corrected
  community-documented triangular colormap indexing (validated against 8 real biome
  colours), per-face grass/foliage tint on real samples textures, PBR pipelines
  sampling MER/normal (GGX metalness/roughness, emissive, normal mapping), PBR golden,
  automated APK asset-provenance audit (36 files, all BREAD-authored). 167 workspace
  tests; samples-gated suite green; AVD harness 4/4. **BREAD PBR is not Bedrock parity.**
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 slice 3 — world-lighting foundation:** done — lighting moved out of
  shader constants into a validated `WorldLighting` uniform (directional + ambient +
  official `sky.intensity`/`emissive.desaturation` semantics); official 15-file
  lighting corpus parsed as evidence (no invented lux conversion); matched sun-angle,
  ambient-low/high and tinted-PBR goldens; quantitative lighting tests. 188 workspace
  tests; AVD harness 4/4. **BREAD lighting is not Bedrock parity.**
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 slice 4 — sky & fog rendering:** done — deterministic fullscreen sky
  (configurable zenith/horizon/sun-glow, independent of world state) and uniform-driven
  distance fog applied to classic/PBR opaque+cutout (never the sky); official 17
  atmosphere / 80 fog documents parsed as evidence; sky/fog goldens and quantitative
  comparisons. 205 workspace tests; AVD harness 4/4. **BREAD sky/fog are not Bedrock
  parity.**
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 slice 5 — sky/fog performance hardening:** done — isolated the slice-4
  regression to the fullscreen sky fragment pass (≈65–71 ms/frame on SwiftShader;
  fog ≈3.5–9 ms) using a diagnostic `sky.enabled` toggle; adopted output-identical
  fog near-field and sun-glow-pow early-outs (AVD effect within noise, goldens
  unchanged); documented rejected visual-changing optimizations. 208 workspace tests;
  AVD harness 4/4. **Sky/fog architecture optimization is BLOCKED ON PHYSICAL ARM64
  HARDWARE VALIDATION; ARM64 hardware performance remains NOT VERIFIED.**
- **Phase 5 slice 6 — ambient occlusion:** done — official material AO flag/exponent,
  mesh-time corner AO baked into the existing tint alpha (vertex stays 24 bytes), no new
  pipelines or per-frame GPU work; opt-in fixture blocks keep all 17 prior goldens
  pixel-identical; new AO/classic/cutout/PBR goldens and quantitative corner tests.
  221 workspace tests; AVD harness 4/4. **BREAD AO kernel is INFERRED, not Bedrock
  parity.**
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 corrective — west-face geometry:** done — the duplicated west-face
  corner that made half of every west face degenerate is corrected; six-face
  winding/UV/position/coplanarity and section-boundary tests added. Only the three
  goldens whose cameras expose west faces were regenerated (`shapes`, sun high/low);
  the other 19 remain pixel-identical. 225 workspace tests.
- **Phase 5 slice 7 — animated block textures:** done — official flipbook parsing,
  base-tile frame-0 resolution, mip-aware frame-slot texture updates with no vertex/
  shader/pipeline/mesh changes; deterministic tick goldens. 235 workspace tests; 25
  goldens. Blend/replicate/variants and fluid animation deferred.
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 6 foundation — block states & updates:** partial — canonical block states with
  properties, collision/interaction metadata, deterministic block-update queue wired into
  the headless engine. Chunk lifecycle/persistence/entities and behavior handlers remain.
  241 workspace tests. **ARM64 device validation remains NOT VERIFIED.**
- **Phase 6b/6c — persistence, lifecycle, entities/events:** done increment — deterministic
  BREADW01 world snapshots (registry/biomes/RLE), explicit chunk load/unload/eviction,
  EntityStore and simulation EventQueue infrastructure. 247 tests. Automatic streaming,
  entity behavior and redstone consumers remain.
- **Phase 6d — automatic chunk streaming:** done increment — deterministic Chebyshev
  radius + hysteresis, encoded cold parking that preserves block data across
  save/restore, engine `StreamDelta`, renderer mesh eviction. 266 tests; 28 goldens.
  Budgeted/background generation and the player-centered frame-loop controller remain.
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 7a — player controller, physics, touch:** done increment — deterministic fixed-tick
  AABB player controller (gravity, jump, look, substepped collision), state-derived collision
  boxes (slabs/stairs/walls/fences), first-person camera, and Android joystick/look/jump touch.
  282 tests; 28 goldens; AVD movement/look verified; reproducible APKs. Block interaction,
  inventory/HUD and Bedrock physics parity remain open. **ARM64 device validation remains NOT VERIFIED.**
- **Phase 7b — block interaction, inventory and HUD:** done increment — deterministic voxel
  raycast, instant break, selected-slot placement (rejects player overlap), nine-slot hotbar,
  crosshair/hotbar/action HUD pipeline, and touch break/place/slot selection. 295 tests;
  29 goldens; on-device break+place verified. Break timing/drops, item icons, crafting and
  slot persistence remain open.
- **Phase 8a — redstone foundation:** done increment — official component state-schema catalog,
  deterministic generic producer/conductor/insulator/wire/consumer power graph, and an
  evidence-tagged behavioral corpus runner. No vanilla component behavior/timings are claimed
  or implemented yet. 306 tests; 29 goldens unchanged.
- **Phase 6h — terrain generation:** done increments — deterministic seed-based value-noise
  terrain (order-independent, border-consistent), budgeted Engine generation, a rendered terrain golden,
  and opt-in per-frame budgeted generation in the gameplay loop. 432 tests; 35 goldens; AVD 4/4.
  BREAD-defined; Bedrock worldgen parity UNKNOWN.
- **Phase 6g — entity physics:** done increment — deterministic entity gravity + block-floor collision
  ticked in the headless engine. 422 tests; 34 goldens; AVD 4/4. Behavior/AI/pathfinding remain open.
- **Phase 7n — shaped crafting:** done increment — exact 3×3 shaped recipes alongside shapeless,
  with a fixture recipe. 420 tests; 34 goldens; AVD 4/4. BREAD-defined; Bedrock parity UNKNOWN.
- **Phase 7m — dropped-item merging:** done increment — nearby same-state drops merge up to the stack
  limit, deterministically. 419 tests; 34 goldens; AVD 4/4. BREAD-defined, not Bedrock-verified.
- **Phase 7l — first-person viewmodel:** done increment — held block/tool rendered as a tinted cube in
  front of the camera. 417 tests; 34 goldens; AVD 4/4. Vanilla hand/tool models and swing animation open.
- **Phase 7k — crafting panel verified:** done increment — pure panel rects, rendered golden, and
  AVD pixel-diff evidence confirm the panel/grid/close/output render. 416 tests; 34 goldens; AVD 4/4.
  Bedrock recipe/UI parity remains UNKNOWN.
- **Phase 7j — HUD upload fix:** done increment — overlay uploads on every change, large-panel
  golden/regression, harness foreground capture. 414 tests; 33 goldens. Crafting panel visual
  confirmation remains open.
- **Phase 7i — crafting:** done increment — deterministic shapeless crafting model, BREAD stone/slab
  recipes, 3×3 panel with output preview and touch craft mode. 412 tests; 32 goldens unchanged;
  reproducible APKs; AVD 4/4. Panel visuals unconfirmed; vanilla recipe/UI parity UNKNOWN.
- **Phase 5c — sky light:** done increment — separate sky-light channel (column sky
  access + horizontal attenuation), per-corner sky sampling, shader combine with a
  day/night intensity hook, and a skylight golden. 463 tests; 40 goldens; AVD 4/4.
  BREAD-defined; Bedrock lighting parity UNKNOWN; day/night cycle not implemented.
- **Phase 7h — directional placement:** done increment — yaw→facing mapping, canonical property and
  fixture stair-name rewrite, append-only east stair state, oriented placement. 407 tests; 32 goldens
  unchanged; reproducible APKs; AVD 4/4. Exact Bedrock orientation rules remain UNKNOWN.
- **Phase 7g — dropped-item rendering:** done increment — textured item cubes drawn through the
  shared world pipeline from authoritative item entities; new items golden. 404 tests; 32 goldens;
  reproducible APKs; AVD 4/4. Vanilla item models, merging and hand rendering remain open.
- **Phase 7f — item lifecycle:** done increment — bounded authoritative item entities, real
  block drops, deterministic gravity/floor/pickup/despawn, hotbar integration and `BREADW01`
  v3 persistence. 401 tests; 31 goldens unchanged; reproducible APKs; AVD 4/4. Item rendering,
  drop merging, crafting and exact Bedrock item behavior remain open.
- **Phase 7e — tools/durability:** done increment — block/tool hotbar model, resource-driven tool
  classes/tiers, matched-tool speed and drop rules, durability loss, tool-aware held breaking and
  BREADP01 v2 tool persistence. 392 tests; 31 goldens unchanged; reproducible APKs; AVD 4/4 with
  on-device tool-slot restore. Crafting, item entities, vanilla tool models and hand rendering
  remain open.
- **Phase 8o — vanilla redstone rendering:** done increment — canonical wire/torch/repeater/
  comparator/observer/piston/lamp states render through the real block-table/mesher path with
  BREAD fixture textures and a new golden. 388 tests; 31 goldens; APK hashes unchanged; AVD 4/4.
  Vanilla component models/materials and in-game asset integration remain open.
- **Phase 8n — sticky retraction chains:** done increment — reverse slime/honey structure pulls,
  destination/head validation, 12-block limit, conflicting-destination and adjacent-piston
  refusal; sticky slime-chain corpus. 387 tests; 30 goldens unchanged; reproducible APKs;
  AVD 4/4. Entity transport and exact Bedrock ordering remain open.
- **Phase 8m — slime/honey piston propagation:** done increment — recursive sticky-block drag
  within the 12-block push limit, destination validation and deterministic movement; world corpus.
  384 tests; 30 goldens unchanged; reproducible APKs; AVD 4/4. Sticky retraction chains, entities
  and exact Bedrock ordering remain open.
- **Phase 8l — redstone/scheduler persistence:** done increment — `BREADSIM1` saves scheduler
  tick, pending block updates, counters and in-flight redstone timers/pulses; save/restore
  continuation matches uninterrupted runs for repeaters, torches, observers, comparators,
  pistons and queued updates. 382 tests; 30 goldens unchanged; reproducible APKs; AVD 4/4.
  Android world-save UX and Bedrock save compatibility remain open.
- **Phase 7d — atlas item icons:** done increment — a textured UI pipeline samples block up-face
  tiles from the atlas for hotbar icons, under bitmap stack counts; HUD golden regenerated.
  368 tests; 30 goldens; reproducible APKs; icons verified on AVD. Vanilla item models, hand
  rendering, crafting and tools remain open.
- **Phase 7c — stacks, held breaking, player persistence:** done increment — 64-item hotbar
  stacks with bitmap count digits, held-break progress from block hardness, direct hotbar drops,
  and `BREADP01` player/selected-slot persistence in app-private storage. 366 tests; 30 goldens
  unchanged; reproducible APKs; on-device slot 5 persisted across relaunch. Real item icons,
  entities, tools, crafting and hand rendering remain open.
- **Phase 8k — wire step-up/down:** done increment — explicit graph links for dust climbing
  solids/stepping down over air, canonical `none`/`side`/`up` connection states, and step-up
  world corpus. 359 tests; 22 corpus cases; 30 goldens unchanged; reproducible APKs. Exact
  Bedrock vertical edge rules remain inferred.
- **Phase 8j — deterministic order/replay:** done increment — explicit redstone tick phase order,
  combined repeater→comparator replay, and snapshot resume of canonical redstone states. 356 tests;
  21 corpus cases; 30 goldens unchanged. Bedrock update-order parity and in-flight timer persistence
  remain open.
- **Phase 8i — pistons:** done increment — canonical piston/sticky-piston and head states,
  inferred four-game-tick action, 12-block contiguous push with immovable refusal, and
  normal/sticky retraction. 354 tests; 20 redstone corpus cases; 30 goldens unchanged;
  reproducible APKs. No slime/honey chaining, entity/block-breaking movement or exact
  Bedrock timing claims.
- **Phase 8f/8g/8h — comparator, observer, locking, burnout:** done increment — analog
  compare/subtract comparator with side inputs and fixed-point chains, powered-side repeater/
  comparator locking, observer front-change pulses, and an inferred torch burnout/wake rate
  limiter. 350 tests; 18 redstone corpus cases; 30 goldens unchanged; reproducible APKs.
  Pistons, full update ordering/persistence and live-client validation remain open.
- **Phase 8d/8e — vanilla redstone state wiring:** done increment — canonical Bedrock
  `redstone_wire` signal/directional states, lit/unlit torches, powered/unpowered repeaters,
  lamps and redstone blocks are written by a deterministic world synchronizer; repeaters and
  torches step on P/C ticks and drive dependent wires/lamps; headless engine integration and
  a canonical-state world corpus. 341 tests; 30 goldens unchanged; reproducible APKs.
  Wire step-down, locking, comparator/observer/piston, burnout and full ordering remain open.
- **Phase 8c — repeater/torch state machines:** done increment — official-guide-derived 1–4
  redstone-tick repeater (full output, pulse extension, short-off suppression, P/C-tick phasing)
  and torch support inversion, with a 5-case component corpus and reference record. 326 tests;
  30 goldens unchanged. Not yet wired to vanilla block states; comparator/observer/piston/
  locking/burnout remain open.
- **Phase 6f — player-centered streaming:** done increment — the Android frame loop drives the
  deterministic streamer on chunk crossings, marks loaded sections dirty and evicts GPU meshes
  for unloaded columns. 318 tests; 30 goldens unchanged; reproducible APKs. Synchronous and
  unbudgeted; no background generation.
- **Phase 6e — entity persistence/integration:** done increment — deterministic entity store,
  BREADW01 v2 world+entity snapshots with validated restore, and fixed-tick velocity integration
  in the headless engine. 317 tests; 30 goldens unchanged. Bedrock entity behavior/AI,
  collision and rendering remain open.
- **Phase 8b — fixture redstone circuit:** done increment — BREAD-authored torch/wire/lamp
  states and textures, deterministic loaded-section scan/sync, lamp off/on transitions with
  incremental remesh, and a redstone component golden. 311 tests; 30 goldens; 44-file asset
  audit. Vanilla redstone timing/order remains UNKNOWN; ARM64 hardware NOT VERIFIED.
- **Phase 5 slice 8 — specialized blocks:** done increment — state-driven doors, trapdoors,
  panes (INFERRED geometry), composters/cake (official sample boxes), collision consistency,
  family/state tests and showcase golden. 252 tests; 28 goldens. Remaining specialized
  families are tracked; water/translucency remain blocked.
- **Phase 5 — remaining specialized families; water/translucency blocked:** open.

## Documentation map

| Doc | Contents |
|---|---|
| `docs/PRD.md` | Product requirements |
| `docs/MASTER_ENGINEERING_DIRECTIVE` | Engineering mandate |
| `docs/audit/` | Phase 0 audit: repo, environment, assets, references, risks, plan |
| `docs/decisions/` | Technical decision records (graphics backend TDR-0001, packaging ADR-0001) |
| `docs/architecture/engine-architecture.md` | Crate boundaries and data-flow rules |
| `docs/validation/validation-strategy.md` | Visual + behavioral validation, evidence classes |
| `docs/validation/arm64-benchmark-readiness.md` | Physical ARM64 benchmark protocol, variants, metrics and gates |
| `docs/references/reference-source-inventory.md` | Bedrock reference source hierarchy |
| `docs/references/asset-provenance.md` | Asset provenance/licensing boundary (APK contains BREAD fixtures only) |
| `android-testing/` | Headless x86_64 AVD + Appium harness (BREAD app testing entry point) |

## Build & test

```bash
scripts/bootstrap-dev.sh          # installs Rust + Android targets (idempotent)
cargo test --workspace            # all tests
cargo check --workspace --target aarch64-linux-android
cargo run -p bread-runtime --bin bread-headless -- --headless-smoke --ticks 20
BREAD_SAMPLES_DIR=$PWD/bedrock-samples-main/resource_pack cargo test --workspace

# Android (needs NDK 28.2.13676358; script installs nothing):
scripts/build-android.sh          # builds out/bread-{arm64,x86_64}-debug.apk

# Smoke-test the x86_64 APK on the AVD (see android-testing/README.md):
cd android-testing && \
BREAD_APP_PACKAGE=com.bread.engine BREAD_APP_ACTIVITY=android.app.NativeActivity \
  BREAD_APP_APK=$PWD/../out/bread-x86_64-debug.apk \
  scripts/run-tests.sh tests/test_bread_engine.py
```

## Legal / assets

BREAD ships no Mojang assets. The Bedrock Samples tree
(`bedrock-samples-main/`, © Mojang AB, Minecraft EULA) is a local study
reference only. Do not redistribute it or the (debug-signed, unexecuted)
Minecraft APK under `android-testing/tests/testdata/`.
