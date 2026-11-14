# ADR-0023 — Player-centered streaming in the frame loop (Phase 6f)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — frame-loop streaming + GPU eviction; budgeted/background generation remains open.
**Scope:** `bread-runtime::Game` streaming controller, `bread-render` chunk mesh eviction, Android loop.

---

## 1. Evidence

Bedrock's streaming order/radius policy is unpublished. This slice is
**BREAD-defined policy** (ADR-0017) now driven from the player position:

| Item | Class |
|---|---|
| Radius 4 / hysteresis 6 chunks, nearest-first load, farthest-first unload | BREAD-defined |
| Loaded-section meshing for streamed-in data | BREAD implementation |
| Chunk-column GPU mesh eviction | BREAD implementation |
| Budgeted/background generation, exact Bedrock streaming timing | **UNKNOWN / not implemented** |

---

## 2. Implementation

- `Game` owns a `ChunkStreamer` initialized at the player spawn chunk.
- `Game::update_streaming` runs only when the player's chunk changes:
  - applies the streamer policy to the authoritative `World`;
  - marks every loaded section that actually exists dirty for meshing;
  - returns the `StreamDelta` for renderer eviction.
- `Game::new` performs the initial streaming pass.
- `MeshStore::remove_chunks` drops every section whose column matches an
  unloaded chunk; `RenderWorld::remove_chunks` exposes it. `MeshStore::remove_batch`
  remains for individual sections.
- Android calls `update_streaming` each frame (cheap when the center is
  unchanged) and removes GPU meshes for `delta.unloaded` before re-meshing.
- Parked chunk data remains in cold storage and is included in snapshots
  (ADR-0017), so streaming does not lose block edits.

---

## 3. Validation

- **318** workspace tests (+1), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- New mesh-store test: removing a chunk column drops all its sections across
  Y, ignores absent columns, and leaves other columns intact.
- Streaming policy/parking tests from ADR-0017 continue to pass.
- AVD x86_64 harness 4/4 with the player-centered streamer active; frame
  reports still show the four fixture sections.
- APK: 44-file asset audit; hashes `ab4b68cc…` (arm64), `c09137bc…` (x86_64);
  clean-room re-verification pending in the final gate.

## 4. Limitations

1. Streaming is synchronous and unbudgeted: crossing a boundary activates up
   to 81 empty columns in one frame; no background generation/throttle.
2. No terrain generation/ticking for streamed chunks (fixture worlds only).
3. Loaded sections are re-meshed only when they already contain data; there is
   no generation pipeline.
4. Cold storage is in RAM, not disk.
5. Player-centered streaming is Android/Game only; the headless `Engine` keeps
   the explicit `stream_chunks` API.
6. Bedrock streaming behavior/order remains **UNKNOWN**; ARM64 hardware
   performance is **NOT VERIFIED**.
