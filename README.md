# BREAD

**Bedrock Redstone Emulator Accelerated Dynamics** — an Android (ARM64) engine
recreating Minecraft Bedrock Edition's rendering, world behavior and (eventually)
redstone simulation, built in Rust. Engineered for high visual and behavioral
fidelity against the Bedrock reference; not a voxel demo.

## Status

- **Phase 0 — Repository & environment audit:** done (`docs/audit/`).
- **Phase 1 — Core engine architecture:** done — workspace, crate boundaries,
  headless-testable runtime, logged diagnostics, CI. Results in
  `docs/audit/implementation-plan.md`.
- **Phase 2 — Android runtime & graphics backend:** not started (requires Phase 1 sign-off).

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
```

## Legal / assets

BREAD ships no Mojang assets. The Bedrock Samples tree
(`bedrock-samples-main/`, © Mojang AB, Minecraft EULA) is a local study
reference only. Do not redistribute it or the (debug-signed, unexecuted)
Minecraft APK under `android-testing/tests/testdata/`.
