# Environment Report — BREAD Development Host (GitHub Codespaces)

**Date:** 2026-11-14
**Method:** direct command-line verification this session; cross-checked against `android-testing/README.md` (measurements dated 2026-11-14) and `docs/minecraft-apk-feasibility-analysis.md`.

## 1. Host

| Resource | Value |
|---|---|
| OS | Ubuntu 24.04.x LTS, kernel 6.8.0-1070-azure |
| CPU | 2× AMD EPYC 7763 vCPUs (x86_64) |
| RAM | 7.8 GB total, **no swap**; ≈2.2 GB available with emulator running |
| Disk | 32 GB overlay, 13 GB available (58% used) |
| KVM | `/dev/kvm` present, `crw-rw----+ root 109` (ACL granted; `open(2)` succeeds) |
| Java | Microsoft OpenJDK 25.0.5 (21.0.13 used by harness builds per its README) |
| Python | 3.14.2 (harness venv `~/android-testing-venv` with Appium client + pytest) |
| Node | v24.22.2, npm 11.19.1 |
| cmake | 3.28.3 |
| ninja | **absent** |
| gcc/g++/make | present (`/usr/bin`) |
| Vulkan (host) | ✅ Lavapipe/llvmpipe via `mesa-vulkan-drivers` (installed 2026-11-14), `vulkaninfo --summary` reports `llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan 1.4.318 — headless golden rendering works on the host |

## 2. Android toolchain

| Component | State | Detail |
|---|---|---|
| SDK root | ✅ `~/android-sdk` (was `$ANDROID_HOME` in harness `env.sh`; not in default PATH) | contains `build-tools`, `cmdline-tools`, `emulator`, `platform-tools`, `platforms`, `system-images`, `licenses` |
| cmdline-tools | ✅ `latest/` | `sdkmanager` usable |
| platform-tools | ✅ | `adb` works; `emulator-5554` attached (see §4) |
| build-tools | ✅ `34.0.0` | `aapt2`, `d8`, `apksigner` |
| platforms | ✅ `android-34` only | Android 14 target |
| system-images | ✅ `android-34;default;x86_64` | AOSP default, no Google Play |
| AVD `bread_test` | ✅ exists, x86_64, KVM-accelerated, pixel_5 profile, 2048 MB guest RAM, SwiftShader GPU | running now |
| **NDK** | ✅ installed 2026-11-14 | `ndk;28.2.13676358` (r28c) at `~/android-sdk/ndk/28.2.13676358`; clang r28c. Used via `CARGO_TARGET_*_LINKER` env in `scripts/build-android.sh` (no committed absolute paths) |
| ARM system images | ❌ not usable | QEMU2 on x86_64 refuses arm64 guests (verified fatal once; removed) |

## 3. Rust toolchain

| Component | State |
|---|---|
| `rustc` / `cargo` / `rustup` | ✅ installed 2026-11-14: **rustc 1.100.0** (stable), `aarch64-linux-android` + `x86_64-linux-android` targets |
| Components | rustfmt + clippy (clippy -D warnings clean on `--workspace --all-targets`) |
| Workspace MSRV | 1.85 (edition 2024) |

Installation plan (not executed yet — Phase 1 prerequisite): `rustup` + stable toolchain, targets `aarch64-linux-android` and `x86_64-linux-android` (for emulator smoke tests), plus `cargo-ndk` or Gradle-driven externalNativeBuild. See `implementation-plan.md` §Environment bootstrap.

## 4. Emulator status (verified this session)

```
adb devices -l
emulator-5554  device  product:sdk_phone64_x86_64 model:Android_SDK_built_for_x86_64 transport_id:1
emulator -list-avds → bread_test
```

- The harness validation suite passed earlier today (5/5, ~17 s) on this AVD.
- GPU rendering is **SwiftShader (CPU)** — usable for UI/startup validation, not representative of mobile GPU performance, and slow for real-time 3D.

## 5. ABI / build-target mismatch (critical)

- Final target: **arm64-v8a only** (per PRD/directive; Minecraft APK also arm64-only).
- This host and its emulator are **x86_64**; KVM cannot accelerate arm64 guests; no ARM translation layer is present.
- Consequences:
  1. BREAD's ARM64 APK cannot be installed/run on the Codespace emulator.
  2. A parallel **x86_64** BREAD build *can* be built, installed and smoke-tested on the AVD — but it exercises a different lib pipeline (and SwiftShader), so it validates "the app starts/renders", not "runs well on a phone".
  3. Any claim of on-device performance or GPU behavior requires the user's own ARM64 device (wireless ADB) or a cloud ARM64 runner (e.g. Oracle Ampere A1) — outside this environment today.

## 6. Network / external access

- GitHub reachable (repo remotes, GitHub org pages fetched).
- learn.microsoft.com reachable (creator docs live, updated 2026-11).
- wiki.bedrock.dev reachable.
- Mojang samples: already have local copy @ v1.26.60.5.

## 7. Licensing boundary (engineering constraint)

- Bedrock Samples: © Mojang AB, all rights reserved, governed by the Minecraft EULA — usable for study/local development; **not** to be redistributed inside a shipped BREAD APK.
- `minecraft-26-60.apk`: debug-signed; provenance unverified; **never executed, never repackaged, never shipped**.
- BREAD's distribution must eventually rely on user-supplied assets or its own/original assets.

## 8. Build reproducibility (resolved 2026-11-14)

- `Cargo.lock` is committed; NDK pinned to `ndk;28.2.13676358` (r28c) in `scripts/build-android.sh`; CI at `.github/workflows/ci.yml` (fmt, clippy -D warnings host + arm64 check-only, tests, headless smoke).
- APK packaging is script-only (ADR-0001); no Gradle wrapper or Android Studio dependency.

## 9. Phase 4 verification results (2026-11-14)

- Chunk-mesh build (4 fixture sections, 284,544 bytes): **~5.6–8.1 ms**
- Samples atlas build (2128 tiles, 2048², 4 mips): **~0.9 s**
- APK frame (SwiftShader, CPU): **~17 fps**, ~34–49 ms/frame; 4 visible sections, 6 draw calls, 10,944 verts, 5,472 tris
- Lavapipe golden comparison: **1.0000 within tolerance**
- APK reproducible: `rm -rf` rebuilds byte-identical (arm64 `22dc812c…`, x86_64 `644576be…`)
- Samples-world host render passes all assertions (0/57600 foreign atlas pixels)
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED**

## 10. Phase 4 corrective milestone — block geometry (2026-11-14)

- Full 4-section island rebuild: **2.4 ms release** / 35.5 ms debug; 2,814 faces emitted, 28,060 culled per rebuild
- APK on AVD (SwiftShader): 14–17 fps, 5 draw calls, 11,256 verts, 5,628 tris; slabs/stairs/wall/fence/plant visible on screen
- Workspace tests: **128/128** (was 108); clippy `-D warnings` clean (host + arm64); goldens: `world_320x180.png` + `shapes_320x180.png`
- APK reproducible after the change (arm64 `509beac0…` → rebuilt identical; x86_64 `98ad4ac4…`)
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED**

## 10a. Phase 5 slice 1 — biome tinting & PBR resources (2026-11-14)

- Workspace tests: **156/156** host; samples-gated tests execute against the real pack
  (8 colour maps, 89 client biomes, 3,130 texture sets, 6,263 referenced images).
- GPU readback proves MER/normal upload byte-exact as linear `Rgba8Unorm`; atlas albedo
  remains `Rgba8UnormSrgb`; duplicate uploads are content-deduplicated (0 uploaded / 2 reused).
- APK reproducible after `rm -rf target/{aarch64,x86_64}-linux-android/release`:
  arm64 `645dcce5…`, x86_64 `a662ed09…` (final source).
- AVD (x86_64, SwiftShader): **4/4 harness PASS (21 s)**; 14.9–17.0 fps, 6 draw calls,
  11,388 verts, 5,694 tris; biome palette + PBR-resident log lines present
  (`shader_samples_pbr=false`); screenshot `docs/validation/phase5-slice1-avd.png`.
  SwiftShader numbers are not hardware performance.
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED.**

## 10b. Phase 5 slice 2 — tint correctness & PBR shading (2026-11-14)

- Workspace tests: **167/167** host; with `BREAD_SAMPLES_DIR` all **6** samples-gated
  tests execute (atlas, 3 biome/map tests, real-texture grass tint, samples world).
- Colormap index validation: 8 documented grass colours within **L1 ≤ 3**; 4 foliage
  cases within L1 ≤ 3 on the official 256×256 maps.
- PBR response (lavapipe, content pixels): isolated channels — metalness **46.93**
  mean / **105** max, roughness **132.05** / **197**, emissive **60.64** / **124**,
  normal **4.98** / **23**; full metal/rough **103.87**, emissive/rough **35.20**;
  emissive luma **132.71** vs the same material without emission **58.94**.
  GPU readback is byte-exact (`Rgba8Unorm` data, `Rgba8UnormSrgb` albedo).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)** (after keeping the AVD
  display awake); **11.8–14.0 fps** steady, 7 draw calls, 11,428 verts, 5,714 tris,
  4 visible sections; log `shader_samples_pbr=true`, 5 texture sets → 5 MER + 2 normal
  tiles. Screenshot `docs/validation/phase5-slice2-avd.png`. SwiftShader is CPU
  rendering — not hardware performance. An earlier harness screenshot was black while
  frames advanced: emulator display sleep, not an engine fault.
- APK asset audit: **32 files, all BREAD-authored, byte-identical**, enforced by
  `scripts/verify-apk-assets.sh` on every build.
- APK reproducibility: from-scratch build after deleting `target/{aarch64,x86_64}-linux-android/release`
  is byte-identical: arm64 `f31880dd…`, x86_64 `d665de83…` (warm and clean builds agree).
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED.**

## 10c. Phase 5 slice 3 — world lighting foundation (2026-11-14)

- Workspace tests: **188/188** host; samples-gated tests include the new
  official-lit 15-document parser (2 orbital, 13 static).
- Lighting validation (lavapipe): sun angle mean diff **134.10** / max **205**;
  ambient luma **72.41 → 88.22** (+15.81); sky intensity 1.0 vs 0.2 luma
  **78.50 vs 70.92** (+7.58); emissive desaturation chroma **57.20 → 7.76**;
  combined tint+PBR diff **27.05**. Prior material-response tests pass unchanged.
- Work split: 4-section CPU mesh **35.97 ms debug host / 4.17 ms release host**;
  mesh-store upload **343,080 bytes**; PBR data atlases
  **131,072 bytes**; lighting uniform **80 bytes**, uploaded only on change.
- Goldens added: `lighting_sun_high`, `lighting_sun_low`, `lighting_ambient_low`,
  `lighting_ambient_high`, `pbr_tinted` (plus the unchanged slice-2 goldens).
- APK: both ABIs build; asset audit passes (**36 files**, all BREAD-authored,
  byte-identical); clean-room rebuild is byte-identical: arm64 `c40c4df1…`,
  x86_64 `f2bbd5b3…` (warm and clean builds agree).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)**; steady **12.6–13.9 fps**,
  7 draw calls, 11,436 verts, 5,718 tris. Logs: `world lighting resolved/applied`,
  6 texture sets, `shader_samples_pbr=true`. Screenshot
  `docs/validation/phase5-slice3-avd.png`. SwiftShader is CPU rendering — not
  hardware performance. An earlier screenshot was black from emulator display
  sleep while frames advanced; after wake, harness passed.
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED.**

## 10d. Phase 5 slice 4 — sky & fog rendering (2026-11-14)

- Workspace tests: **205/205** host; **9** samples-gated tests execute (17
  atmosphere docs + 80 fog docs).
- Sky/fog quantitative checks: day/dusk sky **88.67** mean diff (repeat render
  identical); fog density **0 → 7.01 → 12.73 → 17.75** mean diff (monotonic);
  fog colour **23.56**; fog on opaque+cutout **66.08** with silhouette
  **3345 → 3345**; sky-only fogged render **pixel-identical**; PBR fog **9.00**;
  fog + changed sun **115.36**.
- Goldens: `sky_day`, `sky_dusk`, `fog_near`, `fog_far`, `pbr_fog`,
  `fog_cutout`; all prior goldens regenerated because sky replaces the clear
  colour.
- Work split: sky adds **1 draw call** (8 total); uniform 160 bytes; CPU mesh
  and upload bytes unchanged (35.97 ms debug / 4.17 ms release; 343,080 B).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)**; steady **5.8–7.4 fps**,
  8 draw calls, 11,436 verts, 5,718 tris. The drop vs slice 3 is SwiftShader
  fill cost for sky/fog; **not hardware GPU performance**. Screenshot
  `docs/validation/phase5-slice4-avd.png`.
- APK: both ABIs build; **36-file** BREAD-only asset audit; clean-room rebuild is
  byte-identical: arm64 `b591c2bf…`, x86_64 `81fbab98…` (warm and clean agree).
- **arm64 APK: NEVER EXECUTED; device validation NOT VERIFIED.**

## 10e. Phase 5 slice 5 — sky/fog performance hardening (2026-11-14)

- AVD isolation (x86_64 SwiftShader, last 8 reports): sky off/fog off **12.59 fps
  (71.13 ms)**; sky off/fog on **12.10 fps (74.61 ms)**; sky on/fog off **6.66 fps
  (136.63 ms)**; sky on/fog on **6.39 fps (145.85 ms)**. Sky ≈65–71 ms/frame; fog
  ≈3.5–9 ms. The fullscreen sky fragment pass dominates.
- Pre-optimization vs post (same fixture, both on): **7.03 fps / 132.78 ms** vs
  **6.92 fps / 137.53 ms** — within noise; no visual-changing optimization adopted.
- Host release (lavapipe 320×180): classic fog off/on **1.46/1.64 ms**, PBR
  **1.10/1.23 ms**, full **1.61/1.71 ms**, sky-only **1.11 ms** vs **0.25 ms** disabled.
- All 17 goldens unchanged; 208 workspace tests; samples-gated tests unchanged.
- Final optimized APK on AVD: **6.6–7.6 fps** (≈7.0 avg), 8 draw calls, 11,436
  verts, 5,718 tris; harness **4/4 PASS (20 s)**; screenshot
  `docs/validation/phase5-slice5-avd.png`.
- Reproducibility: clean-room rebuild byte-identical to warm builds —
  arm64 `681deb21…`, x86_64 `f5a40957…`; 36-file BREAD-only asset audit.
- `sky.enabled` diagnostic toggle added (default true); fog squared-distance and
  sun-glow threshold early-outs are output-identical.
- Reproducibility and AVD harness verified in the final gate run below.
- **ARM64 hardware performance: NOT VERIFIED.**

## 10f. Phase 5 slice 6 — ambient occlusion (2026-11-14)

- AO golden comparison: mean diff **3.79**, content luma **125.55 vs 129.34**,
  **2,689** darker pixels. Cutout/PBR AO: mean diff **3.55**, silhouette
  **28,351 → 28,351**, proving alpha-discard preservation.
- All 17 prior goldens pixel-identical; golden suite **22/22**.
- Release host mesh cost (64-block floor + walls): **0.41 ms/mesh AO on vs
  0.15 ms/mesh off**; vertex/index counts identical; vertex size **24 bytes**;
  no additional draw calls or per-frame GPU work.
- Workspace tests **221/221**; samples-gated **9/9**; Clippy `-D warnings` clean.
- APK: both ABIs build; **36-file** BREAD-only asset audit; reproducibility
  hashes recorded below after the clean build.
- AVD (x86_64 SwiftShader): **4/4 harness PASS (15 s)**; **5.8–6.8 fps**
  (software; not hardware performance), 8 draw calls, 11,436 verts, 5,718 tris —
  unchanged from slice 5 because AO is not placed in the AVD fixture world and
  adds no per-frame GPU work. Screenshot `docs/validation/phase5-slice6-avd.png`.
- Reproducibility: clean-room rebuild byte-identical — arm64 `a89c93a8…`,
  x86_64 `6a1a7959…`; **36-file** BREAD-only asset audit.
- A pre-existing west-face quad corner duplicate was discovered; it changes
  goldens if fixed and is deferred to a separate corrective slice.

## 10g. Phase 5 corrective — west-face geometry (2026-11-14)

- Fixed the duplicated west-face corner; both triangles now non-degenerate.
- Six-face tests added: distinct/coplanar corners, UV order, outward winding for
  both triangles, section-boundary translation invariance, and a boundary-cube
  six-face test.
- Golden changes limited to cameras exposing west faces: `shapes` (457 px),
  `lighting_sun_high` and `lighting_sun_low` (2,073 px each); the other 19 goldens
  are pixel-identical.
- Workspace tests **225/225**; samples-gated **9/9**; golden suite **22/22**;
  Clippy/formatting clean.
- arm64/x86_64 builds succeed; **36-file** BREAD-only asset audit; clean-room
  reproducibility arm64 `494ad475…`, x86_64 `177d1489…`.
- AVD harness **4/4 PASS (19 s)**, 8 draw calls, 11,436 verts, 5,718 tris;
  screenshot `docs/validation/phase5-westface-avd.png`. SwiftShader is software
  rendering, not hardware performance. **ARM64 hardware: NOT VERIFIED.**
- No vertex-format/pipeline/draw changes; sky/fog optimization remains hardware-blocked.

## 10h. Phase 5 slice 7 — animated textures (2026-11-14)

- Official flipbook parser: **83** entries (unique + variants), frames/ticks validated.
- Animation catalog: deterministic frame ticks (0→0, 2→1, 4→2, 8→0); GPU frame-0
  tile readback matches the selected source frame.
- Uploads only on frame change: **1,360 bytes** per changed 16×16 tile across 4 mips;
  no upload on same frame. No mesh rebuild, vertex/pipeline/draw change.
- Goldens: `animated_tick0_320x180.png` vs `animated_tick4_320x180.png`
  (mean diff **6.96**, deterministic repeat); all prior 22 goldens unchanged.
- Workspace tests **235/235**; samples-gated **10/10**; golden suite **25/25**.
- Clippy/formatting clean; arm64+x86_64 builds; **40-file** BREAD-only asset
  audit; clean-room reproducibility (arm64 `d922eee4…`, x86_64 `47a7c8af…`).
- AVD harness **4/4 PASS (18 s)**; 8 draw calls, 11,436 verts, 5,718 tris;
  animation not in the AVD fixture scene. SwiftShader is software; **ARM64
  hardware NOT VERIFIED.**
- Deferred: blend_frames, replicate, multi-variant tiles, fluid/PBR-layer animation.

## 10i. Phase 6 foundation — block states/updates (2026-11-14)

- Canonical state/property tests; collision metadata tests; deterministic
  block-update ordering and engine neighbour-scheduling tests.
- Workspace tests **241/241**; samples-gated **10/10**; golden suite **25/25**;
  Clippy/formatting clean.
- Android builds succeed; **40-file** BREAD-only asset audit; clean-room
  reproducible (arm64 `502999c1…`, x86_64 `4df86f28…`).
- AVD harness **4/4 PASS (19 s)**; SwiftShader software only.
  **ARM64 hardware: NOT VERIFIED.**

## 10j. Phase 6b/6c — persistence, lifecycle, entities/events (2026-11-14)

- Snapshot round-trip (including negative coords, multiple sections, properties,
  biomes) is byte-identical; corruption/truncation/RLE bounds fail loudly.
- Chunk load/unload/eviction and entity/event ordering deterministic.
- Workspace tests **247/247**; samples-gated **10/10**; 25/25 goldens; Clippy/fmt clean.
- arm64/x86_64 builds; **40-file** BREAD-only asset audit; clean-room reproducible
  (arm64 `7d3a9230…`, x86_64 `b7c0c944…`).
- AVD harness **4/4 PASS (18 s)**; SwiftShader software only.
  **ARM64 hardware: NOT VERIFIED.**
- Remaining: automatic streaming, entity behavior/persistence, redstone consumers,
  specialized blocks/gameplay.

## 10k. Phase 5 slice 8 — specialized blocks (2026-11-14)

- Five state-driven families; all state combinations tested (doors 16, trapdoors 16,
  pane masks 16, composter 9, cake 7); malformed-property fallbacks.
- Specialized showcase golden plus deterministic/section-boundary tests; prior 25
  goldens unchanged; **28/28** goldens.
- Workspace tests **252/252**; samples-gated **10/10**; Clippy/fmt clean.
- arm64/x86_64 builds; 40-file asset audit; clean-room reproducible
  (`arm64 bef09775…`, `x86_64 26df7b26…`); AVD harness 4/4.
  **ARM64 hardware: NOT VERIFIED.**
- Door/trapdoor/pane geometry is INFERRED; composter/cake official.

## 10l. Phase 6d — automatic chunk streaming (2026-11-14)

- Deterministic radius/hysteresis policy; 9 policy tests, 4 world parking tests,
  snapshot round-trip, engine determinism, mesh eviction.
- **266/266** workspace tests; **10/10** samples-gated; **28/28** goldens unchanged;
  Clippy/fmt clean.
- `BREADW01` layout unchanged; parked columns round-trip byte-identically.
- Budgeted/background generation, player-centered streaming, and ARM64 memory
  measurements remain open. **ARM64 hardware: NOT VERIFIED.**

## 10m. Phase 7a — player controller/physics/touch (2026-11-14)

- **282/282** workspace tests; **10/10** samples-gated; **28/28** goldens
  unchanged; Clippy/fmt clean.
- Controller/collision/touch unit coverage: gravity landing, wall stop, jump,
  ceiling, slab landing, deterministic inputs, look clamp, joystick/look/jump
  multi-touch, collision-table construction.
- AVD x86_64: harness 4/4; direct input moved `z 24.50 → 20.98` and look
  `yaw 0° → 27.8°`, `pitch 0° → 18.5°`; no crash/fatal logs.
- Clean-room APKs: arm64 `d3a1da8b…`, x86_64 `40f0c1d2…`; 40-file asset audit.
- Harness fallback to `adb screencap` when Appium returns a black native-surface
  frame; luma assertion still fails if both are black.
- Bedrock movement constants are INFERRED. **ARM64 hardware: NOT VERIFIED.**

## 10n. Phase 7b — interaction/inventory/HUD (2026-11-14)

- **295/295** workspace tests; **10/10** samples-gated; **29/29** goldens
  (prior 28 unchanged + HUD); Clippy/fmt clean.
- Raycast/placement/inventory/HUD/touch unit coverage; UI WGSL validates.
- AVD x86_64: harness 4/4; on-device look-down targeting, `block broken` at
  `(18,4,22)` and `block placed` at the same cell; HUD visible in screenshot;
  no crash/fatal logs.
- Clean-room APKs: arm64 `4b55c585…`, x86_64 `3f98dc69…`; 40-file asset audit.
- Instant break, no drops/icons/slot persistence/crafting. Reach and touch
  layout are INFERRED. **ARM64 hardware: NOT VERIFIED.**

## 10o. Phase 8a — redstone foundation (2026-11-14)

- **306/306** workspace tests; **10/10** samples-gated; **29/29** goldens
  unchanged; Clippy/fmt clean.
- Official schema catalog test covers 14+ vanilla redstone component names from
  `mojang-blocks.json`; unit fixtures cover filtering/malformed input.
- Generic graph tests: wire decay/consumer threshold, insulator break,
  strong/weak conductors, face gating, loop convergence, determinism.
- Corpus runner validates 4 evidence-tagged spec-shape cases.
- No vanilla redstone component behavior/ordering is claimed; Phase 8 remains
  PARTIAL. **ARM64 hardware: NOT VERIFIED.**

## 10p. Phase 8b — fixture redstone integration (2026-11-14)

- **311/311** workspace tests; **10/10** samples-gated; **30/30** goldens;
  Clippy/fmt clean.
- Torch→wire→lamp turns on, removing the torch turns it off, second sync is a
  no-op, insulators/unbound blocks are ignored, identical worlds match.
- APK: 44-file BREAD-only asset audit; clean-room reproducible arm64
  `b39251d9…`, x86_64 `51b80350…`; AVD harness 4/4; startup resolves 29/30
  fixture states (air intentionally unresolved).
- BREAD fixture circuit only; vanilla redstone behavior/order is UNKNOWN.
  **ARM64 hardware: NOT VERIFIED.**

## 10q. Phase 6e — entity persistence/integration (2026-11-14)

- **317/317** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Deterministic integration, id/next-id restore, duplicate/non-finite/empty-kind
  rejection, world+entity byte-identical round-trip, truncation failures, and
  engine save/restore + fixed-tick tests.
- No renderer/APK changes; hashes remain arm64 `b39251d9…`, x86_64 `51b80350…`.
- Entity infrastructure only; Bedrock behavior/AI remains UNKNOWN. **ARM64
  hardware: NOT VERIFIED.**

## 10r. Phase 6f — player-centered streaming (2026-11-14)

- **318/318** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Chunk-column mesh eviction test added; streamer radius/hysteresis/cold-parking
  tests still pass.
- AVD x86_64 harness 4/4 with player-centered streaming active; frame reports
  retain the four fixture sections.
- Clean-room APKs: arm64 `ab4b68cc…`, x86_64 `c09137bc…`; 44-file asset audit.
- Synchronous/unbudgeted streaming; no generation. **ARM64 hardware: NOT
  VERIFIED.**

## 10s. Phase 8c — repeater/torch state machines (2026-11-14)

- **326/326** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Repeater delay/boost/pulse-extension/short-off/P-C-phase tests; torch
  inversion test; 5-case component corpus with evidence metadata.
- APK rebuilt: 44-file BREAD-only audit; clean-room reproducible arm64
  `b07d9116…`, x86_64 `10eea66c…`; AVD harness 4/4.
- Guide-derived behavior only; no live Bedrock client comparison.
  **ARM64 hardware: NOT VERIFIED.**

## 10t. Phase 8d/8e — vanilla redstone state wiring (2026-11-15)

- **341/341** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Canonical wire/repeater/torch/lamp state transitions, wire decay/connections,
  weak conduction, one-way repeaters, torch support inversion, deterministic
  stepping, headless engine loop and 3 world-corpus cases.
- Clean-room APKs: arm64 `b31790c3…`, x86_64 `595b697f…`; 44-file audit;
  AVD 4/4.
- Horizontal-only wire model and inferred orientation/decay; no locking/
  comparator/observer/piston/burnout. **ARM64 hardware: NOT VERIFIED.**

## 10u. Phase 8f–8h — comparator/observer/locking/burnout (2026-11-15)

- **350/350** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Comparator compare/subtract/side cases, repeater locking hold/resume,
  observer pulse on/off, torch burnout/wake; 18 redstone corpus cases total.
- Clean-room APKs: arm64 `f831460e…`, x86_64 `6fb4d5dc…`; 44-file audit;
  AVD 4/4.
- Exact comparator/observer phase, Bedrock burnout self-loop/wake wiring,
  pistons and live-client parity remain open. **ARM64 hardware: NOT VERIFIED.**

## 10v. Phase 8i — pistons (2026-11-15)

- **354/354** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Piston timing/push/sticky/13-block refusal tests; world corpus for push and
  sticky retraction.
- Clean-room APKs: arm64 `db72f742…`, x86_64 `2028c929…`; 44-file audit;
  AVD 4/4.
- Exact Bedrock timing/order, slime/honey, entities and block-breaking
  movement remain open. **ARM64 hardware: NOT VERIFIED.**

## 10w. Phase 8j — deterministic order/replay/persistence (2026-11-15)

- **356/356** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Combined repeater→comparator replay (12 ticks, source removal), engine
  snapshot/restore of redstone states, 21 redstone corpus cases.
- APK hashes remain arm64 `db72f742…`, x86_64 `2028c929…` (no production
  renderer changes in this slice).
- Bedrock update-order parity and timer persistence remain open. **ARM64
  hardware: NOT VERIFIED.**

## 10x. Phase 8k — wire step-up/down (2026-11-15)

- **359/359** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Step-up/down propagation, `up`/`side` masks and lamp activation tests; world
  corpus case.
- Clean-room APKs: arm64 `80863ea2…`, x86_64 `d80596b6…`; 44-file audit;
  AVD 4/4.
- Exact Bedrock vertical edge rules remain inferred. **ARM64 hardware: NOT
  VERIFIED.**

## 10y. Phase 7c — stacks/breaking/persistence (2026-11-15)

- **366/366** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Stack/mining/BREADP01 round-trip tests.
- AVD harness 4/4; on-device hotbar tap selected slot 5, pause saved byte 5,
  force-stop/relaunch restored it; HUD counts visible.
- Clean-room APKs: arm64 `6c124858…`, x86_64 `4a703a4b…`; 44-file audit.
- Placeholder icons, no entity drops/tools/crafting/hand rendering. **ARM64
  hardware: NOT VERIFIED.**

## 10z. Phase 7d — atlas item icons (2026-11-15)

- **368/368** workspace tests; **10/10** samples-gated; **30/30** goldens
  (prior 29 unchanged; HUD intentionally regenerated with icons); Clippy/fmt
  clean.
- Icon vertex/UV and WGSL tests; AVD 4/4 with visible atlas icons/count digits.
- Clean-room APKs: arm64 `c81a08a0…`, x86_64 `4821929b…`; 44-file audit.
- Flat up-face icons only; vanilla item models/hand rendering remain open.
  **ARM64 hardware: NOT VERIFIED.**

## 10aa. Phase 8l — runtime/scheduler persistence (2026-11-15)

- **382/382** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Container/runtime codec round-trip/corruption tests; queue/scheduler restore;
  continuation equivalence for repeater, torch, observer, comparator, piston
  and pending block-update queue.
- Clean-room APKs: arm64 `29e5a49b…`, x86_64 `51849b10…`; 44-file audit;
  AVD 4/4.
- Android world-save UX and Bedrock save-format compatibility remain open.
  **ARM64 hardware: NOT VERIFIED.**

## 10bb. Phase 8m — slime/honey pistons (2026-11-15)

- **384/384** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Sticky drag and over-limit unit tests; `slime_piston_push` corpus case.
- Clean-room APKs: arm64 `d68460ba…`, x86_64 `6bb8ce2f…`; 44-file audit;
  AVD 4/4.
- One-pass recursive push only; retraction chains/entities/ordering remain
  open. **ARM64 hardware: NOT VERIFIED.**

## 10cc. Phase 8n — sticky retraction chains (2026-11-15)

- **387/387** workspace tests; **10/10** samples-gated; **30/30** goldens
  unchanged; Clippy/fmt clean.
- Sticky slime push/retract, conflicting destinations, adjacent piston and
  over-limit tests; `sticky_slime_retract` corpus case.
- Clean-room APKs: arm64 `2d1010ac…`, x86_64 `bb5525c4…`; 44-file audit;
  AVD 4/4.
- Entity transport and exact Bedrock ordering remain open. **ARM64 hardware:
  NOT VERIFIED.**

## 10dd. Phase 8o — canonical redstone rendering (2026-11-15)

- **388/388** workspace tests; **10/10** samples-gated; **31/31** goldens
  (prior 30 unchanged); Clippy/fmt clean.
- New canonical redstone render golden through the real mesh path; AVD 4/4.
- APK hashes unchanged: arm64 `2d1010ac…`, x86_64 `bb5525c4…`; 44-file audit.
- BREAD fixture textures/cube stand-ins only; vanilla models/in-game assets
  remain open. **ARM64 hardware: NOT VERIFIED.**

## 10ee. Redstone update-order research track (2026-11-15)

- Added `docs/validation/redstone-update-order-research.md`: canonical fixtures,
  hypotheses H1–H6, observation record template and promotion rules.
- Exact Bedrock update ordering remains **UNKNOWN**; no live reference run was
  available. BREAD determinism is documented separately (ADR-0028).

## 10ff. Phase 7e — tools/durability (2026-11-15)

- **392/392** workspace tests; **10/10** samples-gated; **31/31** goldens
  unchanged; Clippy/fmt clean.
- Tool metadata/break-plan/durability/persistence tests; AVD 4/4 with on-device
  tool slot 2 selected and restored from BREADP01 v2.
- Clean-room APKs: arm64 `7a0e8f85…`, x86_64 `f2f8df70…`; 44-file audit.
- BREAD-defined tool speed/durability/drop rules; crafting/entities/models/hand
  remain open. **ARM64 hardware: NOT VERIFIED.**

## 10gg. Phase 7f — item lifecycle (2026-11-15)

- **401/401** workspace tests; **10/10** samples-gated; **31/31** goldens
  unchanged; Clippy/fmt clean.
- Item store/snapshot/pickup/despawn/determinism and engine continuation tests.
- Clean-room APKs: arm64 `839c0355…`, x86_64 `092a541c…`; 44-file audit;
  AVD 4/4.
- BREAD-defined item physics; item rendering and Bedrock parity remain open.
  **ARM64 hardware: NOT VERIFIED.**

## 10hh. Phase 7g — dropped-item rendering (2026-11-15)

- **404/404** workspace tests; **10/10** samples-gated; **32/32** goldens
  (prior 31 unchanged + items); Clippy/fmt clean.
- Item mesh unit tests and items golden; AVD 4/4.
- Clean-room APKs: arm64 `4d2afd47…`, x86_64 `dc69545f…`; 44-file audit.
- Flat cube item visuals; vanilla models/merging/hand rendering remain open.
  **ARM64 hardware: NOT VERIFIED.**

## 10ii. Phase 7h — directional placement (2026-11-15)

- **407/407** workspace tests; **10/10** samples-gated; **32/32** goldens
  unchanged; Clippy/fmt clean.
- Orientation unit tests; AVD 4/4.
- Clean-room APKs: arm64 `edaca495…`, x86_64 `4f48cf48…`; 44-file audit.
- Exact Bedrock orientation rules remain UNKNOWN. **ARM64 hardware: NOT VERIFIED.**

## 10jj. Phase 7i — crafting (2026-11-15)

- **412/412** workspace tests; **10/10** samples-gated; **32/32** goldens
  unchanged; Clippy/fmt clean.
- Crafting model/panel unit tests; AVD 4/4.
- Clean-room APKs: arm64 `b168c6ca…`, x86_64 `3990aaa5…`; 44-file audit.
- Panel visual unconfirmed; Bedrock parity remains UNKNOWN. **ARM64 hardware:
  NOT VERIFIED.**

## 10kk. Phase 7j — HUD upload fix (2026-11-15)

- **414/414** workspace tests; **10/10** samples-gated; **33/33** goldens
  (prior 32 unchanged + ui_panel); Clippy/fmt clean.
- Large-panel golden and repeated-overlay unit test.
- AVD harness intermittently exits the app/captures launcher; crafting panel
  visual confirmation remains open. **ARM64 hardware: NOT VERIFIED.**

## 10ll. Phase 7k — crafting panel verified (2026-11-15)

- **416/416** workspace tests; **10/10** samples-gated; **34/34** goldens
  (prior 33 unchanged + crafting_panel); Clippy/fmt clean.
- AVD pixel-diff: 9/9 cells, close, output change on open; harness 4/4.
- Clean-room APKs: arm64 `55204a7a…`, x86_64 `1e6ed55c…`; 44-file audit.
- Bedrock recipe/UI parity remains UNKNOWN. **ARM64 hardware: NOT VERIFIED.**

## 10mm. Phase 7l — first-person viewmodel (2026-11-15)

- **417/417** workspace tests; **10/10** samples-gated; **34/34** goldens; Clippy/fmt clean.
- Hand offset/item tint unit tests; AVD 4/4 (no crash).
- Clean-room APKs: arm64 `99c49177…`, x86_64 `256ce16d…`; 44-file audit.
- Hand visual not pixel-verified; vanilla models/swing remain open. **ARM64 hardware: NOT VERIFIED.**

## 10nn. Phase 7m — dropped-item merging (2026-11-15)

- **419/419** workspace tests; **10/10** samples-gated; **34/34** goldens; Clippy/fmt clean.
- Merge unit tests; AVD 4/4.
- Clean-room APKs: arm64 `4181d16a…`, x86_64 `47bf803d…`; 44-file audit.
- BREAD-defined merge behavior; Bedrock parity UNKNOWN. **ARM64 hardware: NOT VERIFIED.**

## 10oo. Phase 7n — shaped crafting (2026-11-15)

- **420/420** workspace tests; **10/10** samples-gated; **34/34** goldens; Clippy/fmt clean.
- Shaped match/consume unit tests; AVD 4/4.
- Clean-room APKs: arm64 `d89a9c17…`, x86_64 `52277133…`; 44-file audit.
- BREAD-defined patterns; Bedrock parity UNKNOWN. **ARM64 hardware: NOT VERIFIED.**

## 10pp. Phase 6g — entity physics (2026-11-15)

- **422/422** workspace tests; **10/10** samples-gated; **34/34** goldens; Clippy/fmt clean.
- Entity fall/rest + determinism unit tests; AVD 4/4.
- Clean-room APKs: arm64 `1afa5b35…`, x86_64 `6834cf2e…`; 44-file audit.
- BREAD-defined physics; behavior/AI and Bedrock parity remain open. **ARM64 hardware: NOT VERIFIED.**

## 10qq. Phase 6h — terrain generation (2026-11-15)

- **432/432** workspace tests; **10/10** samples-gated; **35/35** goldens
  (prior 34 unchanged + terrain); Clippy/fmt clean.
- Determinism/order/border/persistence/budget unit tests; terrain golden; AVD 4/4.
- Clean-room APKs: arm64 `c3595cb7…`, x86_64 `7b3747b5…`; 44-file audit.
- BREAD-defined terrain; Bedrock worldgen parity UNKNOWN; Android-loop wiring open.
  **ARM64 hardware: NOT VERIFIED.**

## 11. Phase 2 verification results (2026-11-14)

- NDK r28c installed via `sdkmanager "ndk;28.2.13676358"`.
- Rust 1.100.0 stable. `bread-android` compiles for `aarch64-linux-android` and `x86_64-linux-android`; clippy `-D warnings` clean on both (check-only for arm64, no NDK link needed).
- **Reproducible builds verified:** after `rm -rf target/<triple>/release`, the pipeline rebuilt both APKs byte-identically (x86_64 `94f44c9b…`, arm64 `abbb00ac…`).
- x86_64 APK: installed on AVD (`bread_test`, API 34, SwiftShader), launched, **4/4 harness tests pass** (`android-testing/tests/test_bread_engine.py`): process alive, `BREAD-frame frame report` lines present and advancing (~31–39 fps under SwiftShader), screenshot mean-luma ≈ 122 (not black, not magenta), no crash signatures, no `BREAD-gpu` FATAL markers.
- SwiftShader is CPU rendering — the ~30–39 fps figure is **not** a device performance measurement and must not be reported as one.
- **arm64 APK: builds, packages and signature-verifies; it has never been executed.** It cannot install on the x86_64 AVD (`INSTALL_FAILED_NO_MATCHING_ABIS`). Physical ARM64 device validation remains **NOT VERIFIED**.
- Emulator is RAM-fragile on this host: it died once under build load. Stop builds before launching the emulator, or expect to reboot it.

## 12. Measured emulator facts worth reusing

From `android-testing/README.md` (measured 2026-11-14): cold boot ≈ 60–70 s; guest RAM ≈ 2475 MB; emulator RSS ≈ 2.6 GB; `run-all.sh` ≈ 2 min end-to-end; 5-test suite ≈ 15–17 s. AVD is recreated on each `setup.sh` (in-guest data wiped).

## 10rr. Phase 6h-6 — entity rendering foundation (2026-11-15)

**STATUS: DONE increment** (`60ded5ea`).

- `bread_render::entity` module: `EntityInstance` (position, half-extents, uv, tint, light, rotation) + `build_entity_mesh()`.
- `bread_render::RenderWorld::set_entities()` + entity draw pass (opaque, depth-tested, after items).
- `bread_runtime::entity_render`: `EntityLike` trait, `EntityModelRegistry`, `build_instances()` (interpolation between previous/current positions).
- `Game::entity_mesh()`: builds item entities from `World::items()`.
- Android frame loop: `RenderWorld::set_entities()` each frame.
- Tests: entity mesh six faces, empty mesh, rotation changes vertices, zero rotation is identity; interpolation, order-independence, model registry.
- `entity_320x180.png` golden.
- 515 tests/54 goldens; APKs faef36c4/f657c285; AVD 4/4.
- Entity ground shadows NOT implemented (separate pass, Phase 6+). Bedrock entity model parity UNKNOWN. **ARM64 hardware: NOT VERIFIED.** Do not raise AVD RAM above 2560 MB.
