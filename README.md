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
- **Phase 5 slice 1 — biome tinting & PBR resources:** done — colormap-driven
  grass/foliage tinting (grayscale mask × biome colour), client-biome/climate parsing,
  3,130 texture-set validation against the samples, MER/normal decoded and uploaded as
  linear GPU textures (parsed + resident, **not yet shader-sampled**). 152 workspace
  tests; tint golden + byte-exact GPU readback; AVD harness 4/4.
  **ARM64 device validation remains NOT VERIFIED.**
- **Phase 5 — later slices (lighting, fog, sky, water, translucent, shader PBR):** not started.

## Documentation map

| Doc | Contents |
|---|---|
| `docs/PRD.md` | Product requirements |
| `docs/MASTER_ENGINEERING_DIRECTIVE` | Engineering mandate |
| `docs/audit/` | Phase 0 audit: repo, environment, assets, references, risks, plan |
| `docs/decisions/` | Technical decision records (graphics backend TDR-0001, packaging ADR-0001) |
| `docs/architecture/engine-architecture.md` | Crate boundaries and data-flow rules |
| `docs/validation/validation-strategy.md` | Visual + behavioral validation, evidence classes |
| `docs/references/reference-source-inventory.md` | Bedrock reference source hierarchy |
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
