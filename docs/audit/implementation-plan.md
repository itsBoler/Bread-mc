# BREAD — Implementation Plan (Phases 0 → 2, and roadmap beyond)

**Date:** 2026-11-14
**Status:** PROPOSED — requires sign-off alongside `engine-architecture.md` and TDR-0001 before Phase 1 begins.
**Basis:** PRD §12/§15, MASTER_ENGINEERING_DIRECTIVE §19/§22, audit findings, TDR-0001.

## 1. Phase 0 wrap-up (this branch of work)

Completed: repository audit, environment report, reference-source inventory, risk assessment, validation strategy, backend TDR, asset inventory, architecture blueprint.
Deliverables index: `docs/audit/README.md`. Commit: single audit commit (suggested message: `docs: Phase 0 audit — repository, environment, assets, references, risks, backend TDR`). No existing files modified.

## 2. Environment bootstrap (Phase 1, step 0 — no engine code before this)

Script `scripts/bootstrap-dev.sh` (idempotent, echoes what changed):
1. rustup (stable, pinned in `rust-toolchain.toml`) + targets `aarch64-linux-android`, `x86_64-linux-android`, `aarch64-linux-android-linker` config via `.cargo/config.toml`.
2. `sdkmanager "ndk;<latest LTS-ish side-by-side, e.g. 27/28>"` — record exact version in `docs/audit/environment-report.md` after install.
3. `rustup component add rustfmt clippy`; `cargo install cargo-deny` (license gate) — optional; or `cargo deny` via `cargo-deny` binary.
4. Verify: `cargo --version`, `rustc --print cfg --target aarch64-linux-android` (via prebuilt core), NDK clang present, `cargo check` on empty workspace.
5. Disk watch: NDK ~2.5 GB; prune AVD/system images if disk < 2 GB free at any point.

Gate: bootstrap script runs clean from a fresh shell; recorded in environment-report.

## 3. Phase 1 — Core engine architecture (deliverable: compilable engine skeleton + tests)

**STATUS: DONE 2026-11-14.** Results (all run on this host):
- `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test --workspace`: **66 tests, 0 failures** (with `BREAD_SAMPLES_DIR=<samples>/resource_pack`: +2 live samples tests, all green).
- `cargo check --workspace --target aarch64-linux-android` OK; `--target x86_64-linux-android` OK (both without NDK — precompiled std).
- Headless binary: `bread-headless --headless-smoke --ticks 20` → exit 0, `ticks=20 world_revision=0 states_registered=2`; with `--samples`: opens the real Vanilla Resource Pack, validates (1,367 terrain tiles; 1,352 block entries; 301 face-mapped; 21 textureless blocks observed), exit 0.
- Vanilla format discovery recorded in `asset-inventory.md` (three `texture_data` spec shapes; JSONC everywhere).
- CI added at `.github/workflows/ci.yml` (fmt, clippy -D warnings, test, arm64 check, headless smoke).

Workspace per `architecture/engine-architecture.md`. Order:

1. **Workspace skeleton** — root `Cargo.toml` (resolver 2), crates: `bread-core`, `bread-world`, `bread-resources`, `bread-simulation` (stub w/ documented API surface), `bread-render` (traits + camera math + frame types), `bread-runtime` (headless shell), `bread-android` + `app/android` placeholders. All crates compile empty with docs stating responsibility (no dead code — each exposes only documented, tested API).
2. **bread-core** — `BlockId`/`StateId` newtypes, `ChunkPos`, error taxonomy (`thiserror`), `tracing` init, `Diagnostic` types, version info from build.rs. Unit tests for ids, position math, error display.
3. **bread-resources** — JSONC-tolerant parser (comment stripping + golden tests against samples snippets), pack discovery + manifest parse, terrain texture atlas *description* build (from `terrain_texture.json` — entries, multi-frame counts, padding/mip levels), block model loader *types* (parsing only; no GPU). Validation diagnostics (`MissingTexture`, `UnknownFlipbookTarget`, …). Golden fixture tests: a 3-block mini pack fixture authored for tests (ours, not Mojang's assets), plus samples-derived assertions gated behind `BREAD_SAMPLES_DIR` env (skipped when unset — CI sets nothing; dev machines set the path).
4. **bread-world** — `Section` palette (bit-width adaptive), `WorldRevision`, unit tests: palette round-trips at 1/2/4/…/16 bits, max-capacity behavior, revision bump rules.
5. **bread-render** — camera: perspective projection + view matrix (right-handed, matches glTF/Vulkan conventions; Bedrock eye-height constant placeholder behind config, marked INFERRED with source note), matrix unit tests (project→unproject round-trip), frustum planes extract + culling property tests on synthetic points/AABBs.
6. **bread-runtime** — `Engine::init/run/stop` skeleton in headless mode only (no GPU yet): config → logging → resources (fixture pack) → world (empty) → runs N ticks → exits 0. `--headless-smoke` CLI. Integration test in `tests/integration/` invokes it and asserts exit code + diagnostics log lines.
7. **CI** (`.github/workflows/ci.yml`) — fmt, clippy (warnings denied), test, cargo-deny, build x86_64+arm64 cdylib; cache cargo + sdk ndk path. Emulator job: NOT in CI initially (too heavy); keep `android-testing/` as manual gate.
8. **Docs** — per-crate README (responsibility, interfaces, known limits), `docs/architecture/engine-architecture.md` finalized (PROPOSED → ACCEPTED with your approval), ADR for JSONC handling + asset redistribution policy.

Phase 1 DoD: `cargo test` green in this environment; `cargo check --target aarch64-linux-android` green; headless smoke passes; docs committed; **no Android packaging yet** (that is Phase 2).

## 4. Phase 2 — Android Runtime and Graphics Backend (deliverable: native APK with functioning pipeline)

**STATUS: DONE 2026-11-14.** Results (all on this host + the x86_64 AVD):
- NDK r28c installed; `bread-android` compiles for aarch64 + x86_64; clippy `-D warnings` clean (host + arm64 check-only).
- `scripts/build-android.sh` produces `out/bread-{arm64,x86_64}-debug.apk` — reproducible: `rm -rf target/<triple>/release` → byte-identical sha256 (arm64 `abbb00ac…`, x86_64 `94f44c9b…`).
- APK verified with `apksigner` (v2/v3) and inspected (`.so` present under `lib/<abi>/`, ELF64 for arm64).
- x86_64 APK on AVD: app installs, launches; Vulkan (SwiftShader) adapter acquired; frames present at ~30–39 fps (SwiftShader, CPU rendering — not a performance figure); `BREAD-frame` log lines advance; screenshot verified non-black/non-magenta with scene content; no crash signatures. Harness: `android-testing/tests/test_bread_engine.py` **4/4 PASS**.
- arm64 APK: **never executed; device validation NOT VERIFIED**.
- Known limits documented in `docs/decisions/android-runtime-decisions.md` (system bars visible; no device matrix; CI can't link/package/run Android).

1. **app/android** — minimal Gradle-less build via `cargo-ndk` + `aapt2`/`zipalign`/`apksigner` scripts (justified: host cannot run full Gradle+SDK Build-Tools+NDK comfortably; Gradle only if needed for AGP conveniences — decide in implementation review), OR minimal Gradle with `externalNativeBuild` omitted (prebuilt .so packaging). Decision recorded as ADR-0002.
2. **bread-android** — `android-activity` crate; ANativeWindow surface → wgpu `Surface`; lifecycle (resume/suspend) handling with the wgpu Android surface rules (create on resume, drop on suspend); logcat layer for `tracing`; touch input events → runtime.
3. **bread-runtime** — real main loop on Android surface: clear color + frame counter; camera positioned at a fixed vantage (Phase 3 scenes come next); frame scheduling with Android's vsync when available (AChoreographer via JNI) else unthrottled-with-FPS-cap fallback — recorded as INFERRED; diagnostics printed per second (frame ms, tick ms, FPS).
4. **Packaging** — arm64-v8a APK (primary) + x86_64 debug APK for AVD; signed with debug keystore (never release keys in repo); resources: **no Mojang assets shipped** — APK contains engine only; a tiny synthetic PNG fixture (our own) to prove asset loading path end-to-end in-app.
5. **Verification** — `android-testing/scripts/run-all.sh bread-debug-x86_64.apk` (extended: logcat scan for `BREAD` frame counters) — tests: app starts, native lib loads, ≥ 60 frames presented in N seconds, zero crash signatures, screenshot differs from plain black (proves swapchain presented). ARM64 device verification = user's hardware or ARM64 cloud — recorded as pending, not faked.
6. **Benchmark spike** — frame-time distribution on AVD recorded in `docs/audit/environment-report.md` (labeled SwiftShader; not a performance claim).

1. **app/android** — minimal Gradle-less build via `cargo-ndk` + `aapt2`/`zipalign`/`apksigner` scripts (justified: host cannot run full Gradle+SDK Build-Tools+NDK comfortably; Gradle only if needed for AGP conveniences — decide in implementation review), OR minimal Gradle with `externalNativeBuild` omitted (prebuilt .so packaging). Decision recorded as ADR-0002.
2. **bread-android** — `android-activity` crate; ANativeWindow surface → wgpu `Surface`; lifecycle (resume/suspend) handling with the wgpu Android surface rules (create on resume, drop on suspend); logcat layer for `tracing`; touch input events → runtime.
3. **bread-runtime** — real main loop on Android surface: clear color + frame counter; camera positioned at a fixed vantage (Phase 3 scenes come next); frame scheduling with Android's vsync when available (AChoreographer via JNI) else unthrottled-with-FPS-cap fallback — recorded as INFERRED; diagnostics printed per second (frame ms, tick ms, FPS).
4. **Packaging** — arm64-v8a APK (primary) + x86_64 debug APK for AVD; signed with debug keystore (never release keys in repo); resources: **no Mojang assets shipped** — APK contains engine only; a tiny synthetic PNG fixture (our own) to prove asset loading path end-to-end in-app.
5. **Verification** — `android-testing/scripts/run-all.sh bread-debug-x86_64.apk` (extended: logcat scan for `BREAD` frame counters) — tests: app starts, native lib loads, ≥ 60 frames presented in N seconds, zero crash signatures, screenshot differs from plain black (proves swapchain presented). ARM64 device verification = user's hardware or ARM64 cloud — recorded as pending, not faked.
6. **Benchmark spike** — frame-time distribution on AVD recorded in `docs/audit/environment-report.md` (labeled SwiftShader; not a performance claim).

Phase 2 DoD: installable arm64 APK built reproducibly (script), x86_64 leg tested green on AVD via existing harness, diagnostics observable, docs + ADR committed. ARM64 on-device: attempted by user/device; otherwise explicitly reported as NOT VERIFIED.

## 5. Phase 3 — Rendering Foundation (deliverable: functioning renderer with deterministic visual tests)

**STATUS: DONE 2026-11-14.** Results:
- Camera (perspective + `look_at` constructor, derived yaw/pitch, pitch-clamped poles), wgpu/Vulkan clip space, validated by tests (project/unproject round-trip; look-at forward≈direction).
- Vertex/index buffers + `Mesh`/`MeshBuffers` split (CPU-build vs GPU-owned); cube primitive with numeric outward-winding resolution (all 6 faces asserted by test); UV rect preservation tested.
- Material system: pipeline registry keyed by name; `opaque-textured` (depth-write, Less, backface cull) and `alpha-cutout` (discard @0.5). No blended/translucent material exists yet **by design** (ADR-0003 §4).
- Texture loading + atlas: `.png`/`.tga` resolution, vertical **and horizontal** flipbook strips sliced to frames, partial-frame trailing rows/cols dropped with warnings, alias dedup (297 sample aliases shared), missing tiles substituted with the pack's `missing` tile (+ warning), box-filter mips, shelf packing in declaration order (deterministic). Samples: **1,367 entries → 2,128 slots** (see `samples_atlas.rs`, gated on `BREAD_SAMPLES_DIR`).
- Depth testing live; fixture scene renders (cube at origin; screenshots in `docs/audit` reports; on AVD ≈ 15–17 fps under SwiftShader — **not a device measurement**; arm64 remains NOT VERIFIED).
- Golden regression: `tests/reference/golden/cube_320x180.png` (Lavapipe/llvmpipe), pixel tolerance ±8 ≥ 99.5 %; `BREAD_UPDATE_GOLDEN=1` regenerates. Headless render path shares the on-screen draw code.
- `cargo test --workspace`: **90/90 pass** (includes golden on Lavapipe). clippy `-D warnings` clean host + arm64. Reproducible APKs re-verified after Phase 3 (`rm -rf` rebuilds → byte-identical).
- ADR: `decisions/rendering-foundation.md` (0003).

## 6. Milestone M1 — the gate you approved for Phase 1 (kept for the record)

> **Milestone M1:** `git checkout <branch> && scripts/bootstrap-dev.sh && cargo test && scripts/build-android.sh --debug && android-testing/scripts/run-all.sh out/bread-x86_64-debug.apk` — and the resulting report shows the BREAD app launched, presented frames, and produced no crash signatures; all Rust tests pass; ARM64 `cargo check` (and cross-`build` if linker works here) green.

Exact tests required to verify M1:
1. `cargo test --workspace` — palette round-trip, JSONC parser vs fixtures, camera matrix round-trip, frustum culling property tests, headless smoke (`bread-runtime::headless_smoke_runs_and_exits_clean`).
2. `cargo check --target aarch64-linux-android -p bread-android`.
3. Harness: `android-testing/scripts/run-all.sh out/bread-x86_64-debug.apk` → exit 0; `reports/test-report.txt` PASS; logcat free of `FATAL EXCEPTION|Fatal signal` for package `com.bread.engine`.
4. Manual review artifact: screenshot of the presented frame + adapter info log line (`BREAD-render: adapter backend=Gl?/Vulkan device=… driver=…`) attached to the milestone report.

## 7. Phase 4 — World rendering (DONE 2026-11-14)

**STATUS: DONE 2026-11-14.** Results:
- Chunk/section meshing from authoritative `bread-world` into `SectionMeshes{opaque, cutout}`; world-never-render-owned; renderer consumes read-only world snapshots.
- `MeshStore` (GPU, explicit lifetime) replaces old buffers in place; incremental rebuilds; frustum culling (visible vs culled sections counted).
- Fixture world (32×32 island) is the shared reference scene for lavapipe golden, APK demo and samples-world host render.
- Samples-world test: real samples atlas (1940→2128 tiles), real blocks.json texture mappings; 0/57600 foreign atlas pixels. **Grass renders grayscale — the samples ship grayscale grass tinted at runtime by vanilla; tint is Phase 5+ work.**
- TGA decode bug fixed (`image::load_from_memory` cannot sniff TGA magic; fallback to explicit TGA decoder). ~200 color textures incl. grass_side had been silently substituted with `missing`.
- ADR-0004 committed (`docs/decisions/world-rendering.md`). Golden comparison: 1.0000. APK reproducible from scratch. arm64: NOT VERIFIED.

## 8. Phase 4 corrective milestone — block geometry (DONE 2026-11-14)

**STATUS: DONE 2026-11-14.** Scope: the 218 Bedrock voxel shapes are no longer
ignored; non-full-cube blocks now render as real geometry.
- **Inspected the format**: `minecraft:voxel_shape` = axis-aligned boxes in 1/16
  voxel units (218 files: 165 wall variants, 11 generic boxes, plus per-block
  shapes). Canonical vanilla *state schemas* live in
  `metadata/vanilladata_modules/mojang-blocks.json`.
- **Implemented archetypes**: slabs (top/bottom), stairs (4 directions, upright and
  upside-down, inner/outer corners), walls (post + 4 arms, connections derived
  from the neighbourhood), fences (post + rails), fence gates (closed/open),
  plants (cross, alpha-cutout). Wall post/arm/slab/fence-post coordinates are
  taken from the sample shape files (VERIFIED_OFFICIAL); stairs, fence rails,
  gates and plants are INFERRED (no sample geometry exists) — labelled in code
  and in ADR-0005.
- **Culling correctness**: face hiding now requires *exact* coverage, so half
  slabs, walls, fences and plants never remove visible neighbour faces.
- **Geometry vocabulary** in the block table (`"slab_top"`, `"stair_north"`,
  `"wall"`, `"fence"`, `"cross"`, …); unknown strings are errors, never
  silent fallbacks.
- **Fixture world** now contains a slab staircase, a stair run, a 3-block wall
  run, a 2-block fence run and a plant; new golden
  `tests/reference/golden/shapes_320x180.png` shows one of every archetype.
- **Tests**: 128 workspace tests green (was 108): +9 shape/geometry unit tests,
  +6 archetype meshing tests, +5 culling/coverage tests, +2 fixture-world and
  golden tests.
- **Measured**: full 4-section island rebuild 2.4 ms (release) / 35.5 ms (debug);
  2,814 faces emitted, 28,060 culled per rebuild; APK on AVD 14–17 fps
  (SwiftShader), 5 draw calls, 11,256 verts.
- **Known gaps** (ADR-0005 §6): doors, trapdoors, panes, lanterns, beds,
  bookshelves, candles, chains, coral/kelp and all other vanilla families still
  render as full cubes; PBR/MER materials, animated frames and biome tinting are
  Phase 5+.

## 8a. Phase 5 slice 1 — biome tinting & PBR resources (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0006). Scope limited to biome colour data and the
PBR/MER resource path; lighting/fog/sky/water remain not started.
- **Evidence**: colour-map semantics + enumerations from official client-biome schemas;
  MER channels (R/G/B) from `documentation/Texture Sets.html`; **sampling coordinates are
  UNKNOWN** → Java-style temperature/downfall indexing is INFERRED and swappable.
- **Biome data model**: `bread-world::BiomeRegistry` + per-column biome ids (world state);
  `bread-resources::colormap` (client biomes, climate, maps, `BiomePalette`) — never hardcoded.
- **Tinting**: grayscale albedo masks × per-face biome colour via a vertex `Unorm8x4` tint
  attribute in the existing opaque/cutout shaders (no pipeline changes). Fixture world gained
  `bread:grass_tinted` and `bread:leaves`; golden `tint_320x180.png`.
- **PBR path**: 3,130 real texture sets validated; CPU decode → `LoadedTextureSet`;
  `MaterialResources` uploads MER/normal as linear `Rgba8Unorm`, content-deduplicated.
  **Not shader-sampled** (`shader_samples_pbr() == false`).
- **Bug fixed en route**: plant crosses used full-atlas UVs instead of their tile rect;
  now sample the declared tile and accept tint (regression test added).
- **Measured**: 156 workspace tests green; samples-gated tests validate all 8 maps, all
  client biomes, all 3,130 texture sets; AVD harness 4/4; APK rebuilt byte-identically.
  **ARM64 device validation remains NOT VERIFIED.**

## 8b. Phase 5 slice 2 — tint correctness & actual PBR shading (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0007).
- **Colormap indexing corrected**: triangular rule `x=(1−t)`, `y=(1−d·t)`;
  evidence COMMUNITY_DOCUMENTED + VERIFIED_IMPLEMENTATION (8 grass colours L1 ≤ 3;
  4 foliage cases). Not promoted to VERIFIED_OFFICIAL.
- **Real-asset tint test**: samples grass block textured with the real `grass_top`
  and `grass_side`, tinted from the real map; top + 4 sides tinted, bottom neutral.
- **PBR shading**: `pbr-opaque`/`pbr-cutout` pipelines sample MER + normal data
  atlases sharing albedo UVs; GGX metalness/roughness, emissive and normal mapping.
  Measured isolated responses: metalness 46.93 mean/105 max, roughness 132.05/197,
  emissive 60.64/124, normal 4.98/23; full metal/rough 103.87. BREAD model, not
  Bedrock parity.
- **APK audit**: 32 asset files, all BREAD-authored, byte-identical; enforced on
  every build (`scripts/verify-apk-assets.sh`). Samples never packaged.
- **Measured**: 167 workspace tests; 6 samples-gated tests; 7 draw calls,
  11,428 verts on AVD (14.7–16.1 fps SwiftShader); harness 4/4.
  **ARM64 device validation remains NOT VERIFIED.**

## 8c. Phase 5 slice 3 — world-lighting foundation (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0008).
- Lighting is data: `WorldLighting` (directional + ambient + sky intensity +
  emissive desaturation) in one 80-byte uniform; no shader variants and no
  lighting constants left in WGSL.
- BRDF preserved (GGX/Smith-Schlick/Fresnel/Lambert); prior material tests and
  goldens pass unchanged under default lighting.
- Official evidence ingested: 15 lighting documents parsed (2 orbital, 13
  static); lux/keyframe fields, ambient 0–5, emissive desaturation, sky
  intensity documented as VERIFIED_OFFICIAL. **No lux→renderer conversion is
  invented.**
- Official `sky.intensity` scales indirect light; official
  `emissive.desaturation` blends emissive albedo toward luma.
- Deterministic scenes/goldens: sun high/low, ambient low/high, combined
  biome tint + PBR. Quantitative: sun angle mean 134.10/max 205; ambient luma
  +15.81; sky +7.58; desaturation chroma 57.20→7.76; tinted PBR diff 27.05.
- Measured separately: 4-section CPU mesh 35.97 ms debug / 4.17 ms release host; mesh upload
  343,080 bytes; data atlases 131,072 bytes; lighting uniform 80 bytes.
- 188 workspace tests; AVD harness 4/4 (12.6–13.9 fps SwiftShader); 36-file APK
  asset audit; reproducible APKs (arm64 `c40c4df1…`, x86_64 `f2bbd5b3…`).
  **ARM64 hardware validation remains NOT VERIFIED.**

## 8d. Phase 5 slice 4 — sky & fog rendering (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0009).
- Sky: configurable zenith/horizon/sun-glow, one fullscreen triangle, no vertex
  buffer or depth write; uses camera+lighting only, independent of world state.
- Fog: BREAD linear distance blend (colour/start/end/density) from the same
  `WorldLighting` uniform; applied to classic and PBR opaque/cutout, never the sky.
- Evidence: 17 atmospherics and 80 fog documents parsed (air 14, water 79,
  weather 13); 89 biome fog identifiers. Official units/stack semantics are
  documented but not converted/implemented; no invented parity claims.
- Validation: sky day/dusk, fog near/far, PBR-through-fog and cutout-fog goldens;
  day/dusk diff 88.67; density diff 0→17.75 monotonic; fog colour 23.56; geometry
  content 66.08 with silhouette preserved; PBR fog 9.00; fog+lighting 115.36.
- 205 workspace tests; 9 samples-gated tests; AVD harness 4/4 (5.8–7.4 fps
  SwiftShader, 8 draw calls); 36-file asset audit; reproducible APKs
  (arm64 `b591c2bf…`, x86_64 `81fbab98…`).
  **ARM64 hardware validation remains NOT VERIFIED.**

## 8e. Phase 5 slice 5 — sky/fog performance hardening (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0010).
- Isolated the AVD regression with four fixture variants (sky/fog on/off): sky
  **~65–71 ms/frame**, fog **~3.5–9 ms**, base scene ~71 ms. The fullscreen sky
  fragment pass is the bottleneck, not fog or upload/sync.
- Adopted output-identical optimizations: fog squared-distance early-out and a
  precomputed sun-glow pow threshold; both goldens unchanged. AVD effect was
  within noise (7.03 → 6.92 fps), documented honestly.
- Rejected visual-changing or non-general options (exp2/log2 no gain; polynomial/
  LUT/half-res change output; static-sky cache only helps a fixed camera).
- Host release breakdown (lavapipe 320×180): classic 1.46/1.64 ms fog off/on,
  PBR 1.10/1.23, full 1.61/1.71, sky-only 1.11 vs 0.25 disabled.
- 208 workspace tests; goldens 17/17; harness 4/4; reproducible APKs
  (arm64 `681deb21…`, x86_64 `f5a40957…`); **ARM64 hardware performance NOT VERIFIED**.

## 8f. Phase 5 slice 6 — ambient occlusion (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0011).
- Official material `ambient_occlusion` flag/exponent evidence; 36 block entries
  with exponents measured.
- Mesh-time 3-neighbour corner AO baked into tint alpha; vertex stays 24 bytes;
  no pipelines/attributes/per-frame GPU work. Only full-cell boundary faces.
- Opt-in fixture blocks; all **17 prior goldens pixel-identical**.
- New AO goldens (on/off + classic/cutout/PBR), all corner levels and exponent
  tested; cross-section and non-occluder tests.
- AO vs control: mean diff 3.79, luma 125.55 vs 129.34, 2,689 darker pixels;
  cutout/PBR diff 3.55 with identical silhouette (28,351 px).
- Release mesh cost 0.41 ms/mesh AO vs 0.15 off (64-block scene); identical
  vertex/index counts.
- 221 workspace tests; 9 samples-gated; golden suite 22/22.
  **ARM64 hardware validation remains NOT VERIFIED.**
- Pre-existing west-face quad defect found and documented; not fixed to preserve
  goldens.

## 8g. Phase 5 corrective — west-face geometry (DONE 2026-11-14)

**STATUS: DONE 2026-11-14** (ADR-0012).
- Corrected the duplicated final corner in the west (−X) face; both triangles
  are now non-degenerate.
- Added six-face tests for distinct/coplanar corners, UV order, outward winding
  of both triangles, translation invariance at section boundaries, and a
  boundary-cube six-face test.
- Only three goldens changed (`shapes`, `lighting_sun_high`, `lighting_sun_low`)
  — the only cameras exposing west faces; all other 19 goldens remain identical.
- No vertex-format, pipeline, draw-call, or per-frame change.
- 225 workspace tests; sky/fog optimization remains hardware-blocked.

## 8h. Phase 5 slice 7 — animated block textures (DONE 2026-11-14; follow-up 2026-12-03)

**STATUS: DONE** (ADR-0013).
- Parsed official flipbook metadata (83 entries; frames/ticks orders; `variant_count()` = 19 extra variants).
- Base atlas tile resolves to `#0`; animator updates the frame-0 slot at all mip
  levels only on frame changes (1,360 bytes per 16×16 tile change; 5,440 per 32×32).
- `replicate` validated (power-of-two) and pixelated with regenerated mips; variant 0
  resolved; `atlas_index`/`atlas_tile_variant` must match; out-of-range frames and
  invalid geometry diagnosed via `AnimationCatalog::skipped()`.
- `blend_frames` parsed but hard-switch used (community default conflict unresolved).
- `AtlasAnimator::replacing()` forces full re-upload on resource reload (no stale
  pixels/mappings); mismatched atlas size/mip count rejected before upload.
- No vertex/shader/pipeline/mesh/draw changes; explicit tick clock. Dedicated visual
  20 Hz clock (`VisualTickClock`) with 250 ms stall clamp and pause/resume discard;
  Android lifecycle wired (pause/resume discard pending time).
- Goldens at tick 0/4; prior 22 goldens unchanged; 515 workspace tests; samples-gated
  GPU tests on real vanilla water/lava strips; isolated S7 validation scene fixture
  (`assets/fixtures/s7/`, `bread.scene` marker) animates a BREAD-authored 8-frame
  `face_top` strip (`ticks_per_frame=8`, `blend_frames=true`).
- Clippy/formatting clean; Android arm64/x86_64 compile; BREAD-only asset audit clean.
- Blend/multi-variant/fluid/PBR-layer animation deferred; ARM64 hardware NOT VERIFIED.

## 8i. Phase 6 foundation — states, collision, block updates (PARTIAL, 2026-11-14)

**STATUS: PARTIAL** (ADR-0014).
- Canonical block states with sorted properties and deterministic ids.
- Collision boxes and hardness/replaceable metadata parsed/validated.
- Deterministic block-update queue; Engine schedules cell+6 neighbours and
  processes due updates; 241 tests.
- Remaining: chunk lifecycle/persistence, entities, behavior handlers/redstone,
  and specialized block states.

## 8j. Phase 6b/6c — persistence, lifecycle, entities/events (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0015).
- Deterministic BREADW01 snapshots including registry/biomes/RLE sections;
  engine save/restore; corruption/boundary tests.
- Explicit chunk load/unload/eviction lifecycle; deterministic cleanup.
- EntityStore and EventQueue infrastructure; 247 tests.
- Remaining: automatic streaming, entity behavior/persistence, redstone consumers,
  specialized blocks/gameplay.

## 8k. Phase 5 slice 8 — specialized block families (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0016).
- State-driven doors, trapdoors, panes (INFERRED geometry) and
  composters/cake (official sample boxes); base-name table fallback.
- Collision boxes reuse the same state geometry; malformed properties fall back
  with a warning.
- 252 tests; 28 goldens; Android/reproducibility/harness gates green.
- Remaining specialized families tracked in the completion matrix.

## 8l. Phase 6d — automatic chunk streaming (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0017).
- Deterministic `ChunkStreamer`: Chebyshev radius, hysteresis, nearest-first
  loads, farthest-first unloads, idempotent updates.
- `World` parks unloaded columns as encoded cold payloads; reactivation and
  `BREADW01` save/restore preserve their cells; writes activate first.
- Engine `StreamDelta`/`chunk_counts`; renderer `remove_meshes` frees GPU
  buffers for unloaded sections.
- 266 workspace tests; 10/10 samples-gated; 28/28 goldens unchanged.
- Budgeted/background generation and the player-centered frame-loop controller
  remain open.

## 8m. Phase 7a — player controller, collision, physics, touch (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0018).
- Deterministic fixed-tick player: walk, gravity, jump, look, terminal
  velocity, Y→X→Z substepped AABB collision.
- Collision table per canonical state; slab/stair/wall/fence collision derives
  from geometry; stair definitions shared with rendering.
- First-person camera; Android joystick/look/jump touch routing; 20 Hz player
  ticks independent of frame rate.
- 282 workspace tests; 10/10 samples; 28/28 goldens; AVD 4/4 plus on-device
  movement/look verification; reproducible APKs.
- Block interaction, inventory/HUD, advanced movement states and Bedrock
  parity remain open.

## 8n. Phase 7b — block interaction, inventory, HUD (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0019).
- Deterministic voxel DDA targeting; instant break; selected-slot placement
  with occupied-cell and player-overlap rejection.
- Nine-slot hotbar/selection; new alpha-blended 2D UI pipeline; crosshair,
  hotbar and touch-action markers; HUD golden.
- Touch break/place buttons and slot selection; Android break+place verified
  on-device.
- 295 workspace tests; 10/10 samples; 29/29 goldens; AVD 4/4; reproducible
  APKs.
- Break timing/drops, item icons/counts, crafting, selected-slot persistence,
  hand rendering and Bedrock parity remain open.

## 8o. Phase 8a — redstone evidence/power-graph foundation (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0020).
- Official component state-schema catalog (names/properties only) parsed from
  Mojang data; samples-gated coverage tests.
- Deterministic generic power graph: producer connected/strong faces,
  conductors, insulators, wire decay, consumer thresholds; bounded monotone
  fixed point.
- Evidence-tagged behavioral corpus runner + four spec-shape cases.
- 306 workspace tests; 10/10 samples; 29/29 goldens unchanged.
- Vanilla component state transitions, delays, update order, piston/observer/
  torch behavior and world wiring remain open and UNKNOWN.

## 8p. Phase 8b — fixture redstone circuit integration (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0021).
- BREAD fixture states/assets: redstone torch, wire (cross), lamp off/on;
  inventory exposes circuit components.
- `RedstoneSystem` scans loaded sections deterministically, solves the generic
  graph and toggles consumer states; `Game` syncs after edits and remeshes.
- Redstone component golden; prior 29 goldens unchanged.
- 311 workspace tests; 10/10 samples; 30/30 goldens; 44-file audit;
  reproducible APKs; AVD 4/4.
- Still no vanilla redstone component behavior/timing/order; performance and
  ARM64 hardware validation remain open.

## 8q. Phase 6e — entity persistence/integration (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0022).
- `EntityStore::integrate` + validated `restore` (unique ids, finite state,
  next-id allocation).
- `BREADW01` v2 entity section; v1 decodes; world+entity round-trip is
  byte-identical.
- Engine spawn/remove/count accessors, save/restore inclusion and fixed-tick
  integration.
- 317 tests; 10/10 samples; 30/30 goldens unchanged.
- No Bedrock entity behavior/AI/collision/rendering; infrastructure only.

## 8r. Phase 6f — player-centered streaming (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0023).
- Game-driven streamer on chunk crossing; loaded-section dirty marking and
  GPU chunk-column eviction in the Android loop.
- MeshStore `remove_chunks` test; streaming policy/parking tests still pass.
- 318 tests; 10/10 samples; 30/30 goldens unchanged; AVD 4/4; reproducible
  APKs.
- Synchronous/unbudgeted; no terrain generation/background work.

## 8s. Phase 8c — repeater/torch state machines (DONE increment, 2026-11-14)

**STATUS: DONE increment** (ADR-0024).
- Official-guide-derived repeater: 1–4 redstone-tick delay, input≥1 → 15,
  P/C-tick phasing, pulse extension and short-off suppression.
- Torch support inversion after ~1 redstone tick.
- `docs/references/redstone-reference.md` evidence record; 5 component corpus
  cases plus 4 graph cases.
- 326 tests; 10/10 samples; 30/30 goldens unchanged.
- Standalone state machines only; no vanilla state wiring/locking/comparator/
  observer/piston/burnout.

## 8t. Phase 8d/8e — vanilla redstone state wiring (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0025).
- Canonical wire signal/directional states, torches, repeaters, lamps and
  redstone blocks registered and synchronized in authoritative world state.
- P/C-tick repeater/torch transitions, pulse extension/short-off suppression,
  support inversion and weak conduction through solids.
- Headless `Engine` stepping and `redstone_changes` accounting.
- World-level canonical-state corpus: wire line, repeater delay, torch support.
- 341 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Horizontal-only wire connectivity; locking/comparator/observer/piston/
  burnout/full ordering remain open.

## 8u. Phase 8f–8h — comparator/observer/locking/burnout (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0026).
- Analog comparator compare/subtract, side inputs, fixed-point chains and
  powered side locking.
- Observer front-change 2-game-tick back pulse.
- Repeater locking freeze/resume.
- Inferred torch burnout/wake rate limiter.
- 350 tests; 18 redstone corpus cases; 10/10 samples; 30/30 goldens;
  reproducible APKs; AVD 4/4.
- Pistons, full ordering/persistence and live-client comparison remain open.

## 8v. Phase 8i — pistons (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0027).
- Canonical piston/sticky/head states and facing_direction mapping.
- Inferred four-game-tick action; 12-block contiguous push, immovable refusal,
  normal/sticky retraction; world corpus.
- 354 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- No slime/honey, entities, block breaking, block entities or exact Bedrock
  timing/order.

## 8w. Phase 8j — deterministic order/replay/persistence (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0028).
- Explicit redstone phase order with block-ordered scans/change lists.
- Combined repeater→comparator corpus and 12-tick replay with source removal.
- Engine snapshot/restore of canonical redstone states.
- 356 tests; 21 corpus cases; 10/10 samples; 30/30 goldens.
- Bedrock order parity and runtime timer/pulse persistence remain open.

## 8x. Phase 8k — wire step-up/down (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0029).
- 81 wire connection masks/signal with `none`/`side`/`up`.
- PowerGraph explicit wire links; step-up over solids, step-down over air.
- Unit tests for signal/masks/lamp plus world corpus.
- 359 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Exact Bedrock vertical edge rules remain inferred.

## 8y. Phase 7c — stacks, held breaking, persistence (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0030).
- 64-item stacks, fill/consume/leftover, placement consumption.
- Held-break progress from per-state hardness, direct hotbar drops.
- `BREADP01` player/hotbar persistence; Android save/restore; content-rect
  touch mapping; bitmap stack counts.
- 366 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4 and
  on-device selected-slot persistence.
- Placeholder item icons, no entity drops/tools/crafting/hand rendering.

## 8z. Phase 7d — atlas item icons (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0031).
- Textured UI icon quads from the shared atlas; icon WGSL pipeline; hotbar
  up-face icons under count digits; HUD golden regenerated.
- 368 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Flat block-face icons only; no vanilla item models/hand rendering.

## 9a. Phase 8l — runtime/scheduler persistence (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0032).
- `BREADSIM1` container: world/entities + tick + pending block updates +
  counters + redstone runtime.
- Redstone codec for repeater queues, torch timers/burnout, comparator outputs,
  observer pulses, piston timers.
- Deterministic continuation tests for five pending-state scenarios and queued
  updates.
- 382 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Android world-save UX and Bedrock save compatibility remain open.

## 9b. Phase 8m — slime/honey piston propagation (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0033).
- Recursive sticky-block push expansion, 12-block limit/destination checks,
  clear-then-write movement, head placement.
- Unit tests and world corpus for drag and over-limit refusal.
- 384 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Retraction chains, entities and exact ordering remain open.

## 9c. Phase 8n — sticky retraction chains (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0034).
- Reverse sticky structure planner, head-vacated/destination validation,
  12-block limit.
- Conflicting-destination and adjacent-piston push refusal tests.
- 387 tests; 10/10 samples; 30/30 goldens; reproducible APKs; AVD 4/4.
- Entity transport and exact Bedrock ordering remain open.

## 9d. Phase 8o — canonical redstone rendering (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0035).
- Canonical vanilla redstone states rendered through the real mesh path with
  BREAD fixture textures; new `vanilla_redstone_320x180.png` golden.
- 388 tests; 10/10 samples; 31/31 goldens; APK hashes unchanged; AVD 4/4.
- Vanilla component models/materials and in-game asset integration remain open.

## 9e. Redstone update-order research track (ACTIVE, 2026-11-15)

- `docs/validation/redstone-update-order-research.md` defines the reproducible
  fixture set, competing hypotheses H1–H6, observation template and promotion
  rules.
- No hypothesis is treated as Bedrock truth; exact ordering remains UNKNOWN
  until live observations exist.

## 9f. Phase 7e — tools/durability (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0036).
- Block/tool item model, tool metadata, break planning, durability damage,
  BREADP01 v2 and initial tool hotbar.
- 392 tests; 10/10 samples; 31/31 goldens; reproducible APKs; AVD 4/4 with
  tool-slot persistence.
- Crafting, item entities, vanilla tool models and hand rendering remain open.

## 9g. Phase 7f — item lifecycle (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0037).
- Bounded `ItemEntityStore` in World; BREADW01 v3 item persistence.
- Real drops, gravity/floor collision, delayed pickup, despawn lifetime.
- Game fixed-tick updates; Engine headless infrastructure tick; Android logs.
- 401 tests; 10/10 samples; 31/31 goldens; reproducible APKs; AVD 4/4.
- Item rendering, merge/stacking, horizontal physics and Bedrock parity open.

## 9h. Phase 7g — dropped-item rendering (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0038).
- Item cube mesh builder, RenderWorld item draw, Game item mesh, Android upload.
- `items_320x180.png` golden; item mesh unit tests.
- 404 tests; 10/10 samples; 32/32 goldens; reproducible APKs; AVD 4/4.
- Flat cube visuals only; vanilla item models/merging/hand rendering open.

## 9i. Phase 7h — directional placement (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0039).
- Yaw→facing, property/fixture-name rewrite, east stair state, oriented placement.
- 407 tests; 10/10 samples; 32/32 goldens; reproducible APKs; AVD 4/4.
- Exact Bedrock orientation rules remain UNKNOWN.

## 9j. Phase 7i — crafting (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0040).
- Shapeless crafting model/grid, fixture recipes, panel + output preview, touch mode.
- 412 tests; 10/10 samples; 32/32 goldens; reproducible APKs; AVD 4/4.
- Panel visual unconfirmed; Bedrock recipe/UI parity UNKNOWN.

## 9k. Phase 7j — HUD upload fix (DONE increment, 2026-11-15)

**STATUS: DONE increment** (ADR-0041).
- Removed overlay upload skip; panel golden/regression; harness foreground capture.
- 414 tests; 10/10 samples; 33/33 goldens.
- Crafting panel visual still unconfirmed; AVD process-exit flake.

## 9l. Phase 7k — crafting panel verified (DONE increment, 2026-11-15)

**STATUS: DONE increment.**
- Pure panel rects + unit test; crafting panel golden; AVD pixel-diff evidence.
- 416 tests; 10/10 samples; 34/34 goldens; AVD 4/4; APKs 55204a7a/1e6ed55c.
- Crafting visual gap closed; Bedrock parity UNKNOWN.

## 9m. Phase 7l — first-person viewmodel (DONE increment, 2026-11-15)

**STATUS: DONE increment.**
- Item tint; hand offset/instance; held block/tool cube appended to item mesh.
- 417 tests; 10/10 samples; 34/34 goldens; AVD 4/4; APKs 99c49177/256ce16d.
- Flat cube only; vanilla models/swing open.

## 9n. Phase 7m — dropped-item merging (DONE increment, 2026-11-15)

**STATUS: DONE increment.**
- merge_items (same-state, stack-limited, deterministic); ItemEvent::Merged; Android log.
- 419 tests; 10/10 samples; 34/34 goldens; AVD 4/4; APKs 4181d16a/47bf803d.
- BREAD-defined merge radius/stacking; Bedrock parity UNKNOWN.

## 9o. Phase 7n — shaped crafting (DONE increment, 2026-11-15)

**STATUS: DONE increment.**
- ShapedRecipe exact 3×3; shapeless+shaped preview/craft; fixture shaped recipe.
- 420 tests; 10/10 samples; 34/34 goldens; AVD 4/4; APKs d89a9c17/52277133.
- BREAD-defined patterns; Bedrock parity UNKNOWN.

## 9p. Phase 6g — entity physics (DONE increment, 2026-11-15)

**STATUS: DONE increment.**
- tick_entities gravity + floor collision; engine headless tick.
- 422 tests; 10/10 samples; 34/34 goldens; AVD 4/4; APKs 1afa5b35/6834cf2e.
- BREAD-defined; behavior/AI/pathfinding and Bedrock parity open.

## 9q. Phase 6h — terrain generation (DONE increments, 2026-11-15)

**STATUS: DONE increments** 6h-1 `4a48ef5c`, 6h-2 `f36e1b49`, 6h-3 `e9381e64`.
- Deterministic value-noise generator; budgeted Engine generation; terrain golden.
- 432 tests; 10/10 samples; 35/35 goldens; AVD 4/4; APKs c3595cb7/7b3747b5.
- BREAD-defined; Bedrock worldgen UNKNOWN; Android-loop wiring open.

## 9. Beyond Phase 4 (roadmap pointers, not commitments)

- Phase 3 (rendering foundation): DONE — atlas pipeline built + uploaded; textured cube scene; deterministic golden on Lavapipe (environment-labeled); camera BEDROCK-like FOV investigation is a Phase 4+ evidence-tracked task.
- Phase 4 (world rendering): chunk meshing w/ neighbor culling; frustum culling property tests; samples-derived block set rendering under BREAD_SAMPLES_DIR.
- Phase 5 (advanced rendering): fog/sky/water/AO — each with evidence record; lighting model INFERRED until sources found.
- Phase 6–7: world + simulation; behavioral corpus seeded from Tier-1 block docs; redstone spec pulled from wiki.bedrock.dev + Cloudburst Data cross-check.
- Phase 8–9: gameplay, then redstone (evidence-bound).

## 10. Explicitly out of scope now
- Menus/UI/title screens, inventory, gameplay mechanics.
- Any shipping of Mojang assets in APKs.
- ARM64 device CI (no device available; documented limitation).
- Redstone implementation before Phase 9.
