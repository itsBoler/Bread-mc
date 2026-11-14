# TDR-0001 — Graphics Backend Selection (Android ARM64)

**Date:** 2026-11-14
**Status:** ACCEPTED (pending human sign-off at the Phase 0 gate — this is a recommendation, not a fait accompli)
**Decision:** wgpu v30 as BREAD's rendering backend on Android, behind a BREAD-owned backend boundary, with raw Vulkan (ash) held as a designed-in escape hatch rather than a parallel v1 implementation.

## 1. Context

BREAD needs a long-lived Android ARM64 renderer: chunked voxel meshes, texture atlasing, multiple material paths (opaque/cutout/translucent), lighting/AO/fog/water later, first-class texture compression (ASTC), and on-device debugging. The host environment additionally cannot verify real GPU behavior (SwiftShader CPU rendering), so the backend must be conservative.

Constraints honored: Android-only, ARM64 primary, Rust core, no web frontend, architecture before convenience (PRD §13.5).

## 2. Evidence base

The full research log (versions, dates, URLs, 2026-11-14) is summarized here and archived in the audit notes. Highlights:

- **wgpu** v30.0.2 (2026-11-12); v30.0.0 2026-07-01; ~50.3M downloads; commits landed 2026-11-14; Mozilla (Firefox WebGPU) backing; Servo/Deno; Bevy 0.20.1 pins `wgpu = "30"`. Its Android path *is* Vulkan 1.0–1.4 (wgpu-hal caps at Vulkan 1.3, degrading gracefully), via ash + gpu-allocator + gpu-descriptor; GLES backend via glow as legacy fallback.
- Android Vulkan coverage: ~85% of active devices; Android 14+ requires Vulkan 1.1 on capable devices; Android 16 → Vulkan 1.4. BREAD targets ≥ Vulkan 1.1 (2022 baseline) which every Vulkan-capable target satisfies.
- wgpu on Android is community-grade, not device-farm-grade: CI cross-compiles but runs no devices. Known driver hazards (tracked via `platform: android` + `driver-bug` labels): Mali workgroup-atomic miscompiles (#8643, open), private-array indexing breakage (#2252, open since 2021), FD leak on surface timeouts (#9808, fixed v30.0.1), `VK_ERROR_FRAGMENTED_POOL` crash (#10263, fixed v30.0.1), Mali WGSL function-parameter segfault (#10186, open Aug 2026), Huawei Maleoon SIGSEGV on device recreation (#9715, closed). Practical countermeasure seen in shipping Bevy Android titles: empty debug-utils naming flags on Android.
- **ash** 0.38.0 (API stable since 2024-04-01; headers tracked to 1.4.352 on trunk, Oct 2026 commits). Raw Vulkan; what wgpu-hal uses internally. Everything — sync, barriers, descriptors, pipeline caches, surface lifecycle, validation — is ours to build and own. Tiny Glade (Bevy ECS + custom ash renderer, Slang) is the proof it ships commercially. Estimated 4–6× the engineering of the wgpu path for equivalent voxel functionality, with all barrier bugs ours to find on exactly the Mali/Adreno diversity Android has.
- **Vulkano** 0.35.2 (2025-08-16); 0.35.0/0.35.1 yanked; ~2–3 maintainers; docs outdated; Google vendors it in AOSP (not an app guarantee). Korangar migrated off it to wgpu. Not recommended for new long-term work.
- **glow** 0.18.0 (2026-07-09, maintained) / **gl** 0.14.0 (2019, dead): GLES is a legacy floor; ~85% device Vulkan availability makes GLES a non-plan for a CPU-draw-call-heavy voxel renderer. Only as emergency wgpu `gles` feature fallback.
- Shade-authoring: WGSL→naga first-class (what browsers accept; validates with `naga-cli` in CI); Slang→SPIR-V proven by Korangar ("Let slang emit SPIR-V v1.3"); raw SPIR-V still transpiles through naga (no gain, unsafe passthrough not recommended). Recommendation: author WGSL (Bevy's practice) unless Slang's reflection/permutation management proves necessary.

## 3. Comparison against PRD §5.1 criteria

| Criterion | wgpu v30 | ash (+ gpu-allocator) | Vulkano 0.35 | glow (GLES) | gl |
|---|---|---|---|---|---|
| Android ARM64 compatibility | ✅ documented surface rules; Vulkan 1.0+; device-only verification required | ✅ best possible, all driver quirks ours | ✅ works; desktop-centric examples; no device QA | ✅ everywhere but legacy | ✅ same |
| GPU performance vs raw Vulkan | ≈ parity; no subpass control (TBDR bandwidth penalty possible); no mesh shaders | 100% reference | ≈ parity, opaque barriers | Worse | Worse |
| CPU overhead | 5–10% typical; worst ~2× in hot loops (Discussions #2080, issue #6357); Arc bookkeeping | ~0 | medium (per-command tracking + validation) | low CPU / high driver overhead | low |
| Memory consumption | highest of the plot (init tracking, Arc per cmd/resource, ~0.6 MB naga floor); still texture-dominated | lowest (we choose) | medium-high | low | low |
| Shader capabilities/toolchain | WGSL→naga (first-class), SPIR-V/GLSL via naga; excellent errors; Slang→SPIR-V viable | any (glslc/dxc/Slang); manual reflection; max permutation control | GLSL/SPIR-V via shaderc; Slang new (2026-11) | GLSL ES string compile; worst errors | same |
| Texture management | upload API only; ASTC/ETC2/BCn features; anti-aliasing TBDR via TLD-less paths n/a; no atlas/mipgen/streaming — we build them | manual incl. mipgen (compute), suballocation, AHB import | manual + helpers | limited | limited |
| Resource synchronization | automatic WebGPU model (usage tracked, barriers derived) | fully manual barriers/fences/timeline semaphores | automatic-ish + overridable | implicit/manual | manual |
| Debugging capabilities | VVL auto-on in debug; `VK_INSTANCE_LAYERS`; RenderDoc remote capture (debuggable APK); `wgpu-info`; `WGPU_*` env knobs; excellent naga diagnostics | RenderDoc + NDK VVL + Perfetto + ARM Performance Studio — everything verbatim | VVL + strong error messages; docs outdated | RenderDoc works; weak validation | same |
| Development complexity | **2–4 engineer-months** to "voxel world renders" (estimate, researched analogues) | **4–6× that**; sync is the #1 bug source | medium; runtime validation helps | high (everything ourselves, legacy API) | high |
| Long-term maintainability | ~2 releases/yr cadence, merge-queue CI, institutional backing, V1-ish community inertia; minor breakages expected | excellent stability (API frozen), but **we are the bus factor** for all plumbing | poor: annual breaks, tiny team, trust damaged by yanked releases | GLES legacy itself | dead |

## 4. Decision and rationale

1. **wgpu v30 now**, behind a BREAD-owned backend boundary (`bread-render` speaks BREAD types; backend adapter crate implements it). Everything wgpu-specific stays in that adapter; game/world/resource crates never see a wgpu type.
2. **Not chosen *because it is easier***: wgpu wins on audited criteria — current Android shipping evidence (Bevy 0.20.1 declares `wgpu = "30"`; multiple shipped titles), ecosystem and institutional backing (Firefox), debug tooling parity via VVL/RenderDoc, debugging quality (naga diagnostics, sync-validation), maintainability cadence, and correctness-by-default (automatic barriers). The CPU/memory costs are real and accepted; the performance ceiling loss (no subpasses) is accepted for v1 and revisited with on-device measurements.
3. **ash is the designed-in escape hatch**, not a second v1 backend: if Mali/Adreno measurements show >15–20% GPU frame-time gap vs. an ash prototype, or a wgpu Android release regress-blocks us >2 releases with no workaround, the adapter boundary lets BREAD flip device families (or the whole renderer) to ash without re-architecting.
4. **Vulkan is the actual GPU API underneath in both cases.** The directive's Vulkan-vs-WGPU question is therefore settled at the level that matters for BREAD's risk profile: we keep Vulkan semantics via wgpu-hal, and we retain raw Vulkan as a reachable path.
5. **Shaders:** author WGSL; validate with `naga-cli` in CI; revisit Slang only if material-permutation pressure demands it. ASTC (4×4–6×6) + ETC2 fallback via KTX2/astcenc offline; no runtime transcoding.
6. **Device QA is mandatory** for any performance or correctness claim: Mali (Samsung A-series class) + Adreno matrix via adb before release gates. CI (SwiftShader) proves determinism, never device performance.
7. **Deliberately rejected:** Vulkano (maintained by too few, yanked releases, migrated off by its main client), `gl` (dead), GLES as primary (legacy; draw-call economics wrong for voxel), direct engine-on-ash v1 (sync-bug drowning risk on driver diversity), Bevy-the-engine (BREAD keeps its own runtime for control; Bevy serves as dependency-source of ideas and ecosystem signal only).

## 5. Feature requests that reopen this TDR

- `TIMESTAMP_QUERY_INSIDE_PASSES` becomes generally available on TBDR (currently not — limits profiling design).
- Uniform-buffer binding arrays ship (currently "Supported platforms: None", issue #7149) — would unlock true bindless UBO material data.
- Subpass/input-attachment access lands in WebGPU/wgpu (no roadmap commitment known) — would close the TBDR bandwidth gap.
- A two-release Android regression pattern in wgpu with no workaround (the #9808/#9715 pattern).

## 6. Consequences (accepted)

- ASTC pipeline work (offline tooling) is mandatory before shipping builds — no runtime BC/ASTC encode.
- wgpu upgrades (~2/yr) are deliberate, tested migrations, not `cargo update` drift.
- SwiftShader CI results are labeled "BREAD-determinism reference", never "Bedrock reference".
- Devices are first-class test infrastructure; the user's ARM64 device (or an ARM64 cloud runner) is a release gate, not a nice-to-have.

## 7. Follow-ups

- `architecture/engine-architecture.md` reflects this TDR (single backend adapter; no double abstraction until the escape hatch is exercised).
- Phase 2 smoke tests assert adapter initialization + frame present on AVD (x86_64 leg) and log `AdapterInfo` (backend/device/driver) for device matrices.
