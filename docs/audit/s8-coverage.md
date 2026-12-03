# S8 Coverage Matrix — Specialized Block Rendering (Phase 5)

**Date:** 2026-12-03
**Parent PRD:** `docs/PRD.md` §5 (Phase 5 — Advanced Rendering) and §6 (Resource Engine).
**Evidence classes:** VERIFIED_IMPLEMENTATION, VERIFIED_BEDROCK (none),
COMMUNITY_DOCUMENTED, INFERRED/BREAD-defined, UNKNOWN, BLOCKED, NOT VERIFIED.

**Key scoping decision:** S8 reproduces the observable geometry and rendering
behavior of specialized blocks through BREAD's existing mesh pipeline
(`GeometrySpec` → `BlockDef::special_boxes()` → `cell_geometry()` → `emit_boxes`).
No new block-geometry coordinates are invented; all geometry is either evidenced
in the Bedrock samples or marked INFERRED. No Bedrock visual/behavioral parity
is claimed — goldens verify BREAD implementation behavior only.

**Android / ARM64 validation:** NOT VERIFIED. No Android SDK/NDK/emulator is
available in this environment; the APK was never built or installed and no
frame was captured on a device. Physical ARM64 remains a separate standing
requirement.

---

## 1. Coverage matrix

| Family | Render geometry | Block-state combinations verified | Collision | Mesh-level tests | Golden | Provenance / evidence class | Remaining limitation |
|--------|----------------|-----------------------------------|-----------|------------------|--------|----------------------------|----------------------|
| Cube | ✅ VERIFIED_IMPLEMENTATION | full cube | ✅ full cube | ✅ chunk.rs tests | ✅ world/shape goldens | fixture + samples | none |
| Box (explicit) | ✅ VERIFIED_IMPLEMENTATION | declared min/max | ✅ same box | ✅ chunk.rs `box_tests` | ✅ cake_box golden | fixture table | none |
| Slab | ✅ VERIFIED_IMPLEMENTATION | bottom / top | ✅ half box | ✅ chunk.rs tests | ✅ shape_showcase | samples `slab_type_*` | none |
| Stair | ✅ VERIFIED_IMPLEMENTATION | 4 dirs × bottom/top × corner | ✅ stair_boxes | ✅ chunk.rs tests | ✅ shape_showcase | samples (boxes INFERRED) | stair coords INFERRED |
| Wall | ✅ VERIFIED_IMPLEMENTATION | straight run / end / corner | ✅ post (4,0,4)-(12,16,12) | ✅ chunk.rs tests | ✅ shape_showcase | samples `wall_*` | connection derivation INFERRED |
| Fence | ✅ VERIFIED_IMPLEMENTATION | 4 connection arms | ✅ post (6,0,6)-(10,16,10) | ✅ chunk.rs tests | ✅ shape_showcase | samples `fence` | none |
| Fence gate | ✅ VERIFIED_IMPLEMENTATION | open/closed × 4 cardinals | ✅ posts + bar (closed), posts (open) | ✅ chunk.rs tests | ✅ fence_gate golden | cell_geometry render | `in_wall` semantics UNKNOWN |
| Door | ✅ VERIFIED_IMPLEMENTATION | 4 dirs × open × hinge | ✅ 3/16 panel | ✅ chunk.rs tests | ✅ doors_trapdoors golden | INFERRED geometry | coords INFERRED |
| Trapdoor | ✅ VERIFIED_IMPLEMENTATION | open/closed × top/bottom × 4 dirs | ✅ 3/16 slab or vertical panel | ✅ chunk.rs tests | ✅ doors_trapdoors golden | INFERRED geometry | coords INFERRED |
| Pane | ✅ VERIFIED_IMPLEMENTATION | 16 connection masks | ✅ centre post + arms | ✅ chunk.rs tests | ✅ pane golden | INFERRED geometry | coords INFERRED |
| Composter | ✅ VERIFIED_IMPLEMENTATION | fill levels 0-8 | ✅ base + 4 walls | ✅ chunk.rs tests | ✅ composters golden | official sample walls | exact heights INFERRED |
| Cake | ✅ VERIFIED_IMPLEMENTATION | bite levels 0-6 | ✅ receding box | ✅ chunk.rs tests | ✅ cake_box golden | official sample box | exact bite geometry INFERRED |
| Cross (plant) | ✅ VERIFIED_IMPLEMENTATION | 2 double-sided quads | ✅ none (plant) | ✅ chunk.rs tests | ✅ shape_showcase | fixture | none |
| Water | ✅ VERIFIED_IMPLEMENTATION | lowered top / full top under water | ✅ n/a (translucent) | ✅ chunk.rs `water_tests` | ✅ water golden | INFERRED height | exact water height UNKNOWN |

**Key:** ✅ = implemented and tested · geometry coordinates marked INFERRED where the
Bedrock Samples ship no voxel shape for that family.

---

## 2. What was implemented in this increment

1. **Fence-gate collision correctness** (`crates/bread-resources/src/block_table.rs`):
   - `BlockDef::special_boxes()` now handles `GeometrySpec::FenceGate`.
   - Closed gate: two posts + bar (matching the rendered geometry).
   - Open gate: two posts only — the bar swings aside, leaving a 4/16 passage.
   - All four cardinal orientations supported.
   - `in_wall` is parsed and stored on `GeometrySpec` but does not change
     collision (the renderer does not differentiate it either); Bedrock's exact
     `in_wall` collision semantics are UNKNOWN.
   - Collision and render geometry remain separate systems; each is correct for
     its own purpose. They are not required to be identical.

2. **Mesh-level test coverage** (`crates/bread-render/src/chunk.rs`,
   `specialized_mesh_tests` module): 21 tests covering slabs, stairs (all 4
   dirs × bottom/top), walls (straight run / end), fences (connection arms),
   fence gates (closed × 4 cardinals, open × passage), doors (4 dirs ×
   3/16 thickness), trapdoors (closed thickness), panes, composters, cakes,
   crosses (2 double-sided quads, 16 vertices / 24 indices), water, explicit
   boxes, face culling (slab_top top face culled by full block above),
   UV correctness (specialized faces sample their declared tile, not the whole
   atlas), and determinism (identical output across rebuilds).

3. **Collision/render separation verified**:
   - Fence gate: collision (posts+bar closed / posts open) matches render
     boxes exactly (same `special_boxes` source).
   - Cake: bite counter recedes the same box in both render and collision.
   - Collision changes do not alter mesh generation; mesh changes do not alter
     collision (separate code paths, shared `special_boxes` source for fence
     gate).

4. **Fence-gate golden** (`crates/bread-render/tests/golden_world.rs`):
   - `fence_gate_matches_golden` renders a closed north gate, a closed east
     gate, and an open north gate side by side through the real pipeline.
   - New golden `tests/reference/golden/fence_gate_320x180.png`.
   - All 54 pre-existing goldens remain pixel-identical.

5. **Documentation**: this coverage matrix + `docs/PRD_COMPLETION.md` update.

---

## 3. What remains (NOT complete — do not mark S8 done)

- **Bedrock visual/behavioral parity:** UNKNOWN. No licensed Bedrock reference
  screenshots or device comparison available. Goldens = BREAD behavior only.
- **Geometry coordinate evidence:** stair, door, trapdoor, pane, composter,
  cake coordinates are INFERRED (the samples ship no voxel shapes for these
  families). A live reference capture could confirm or correct them.
- **Fence-gate `in_wall` collision semantics:** UNKNOWN.
- **Full Door/Trapdoor orientation matrices:** partially covered (render
  geometry exists; mesh tests cover thickness/orientation but not every state
  permutation through the mesh path).
- **APK / AVD / physical ARM64 validation:** NOT VERIFIED (no Android SDK,
  NDK, or emulator available; separate standing requirement).
- **Remaining specialized families not yet in GeometrySpec:** beds, lanterns,
  chains, candles, anvils, hoppers, brew stands, coral, etc. (tracked in the
  PRD completion matrix as future work, not part of this increment).

---

## 4. Tests and validation

| Suite | Result |
|-------|--------|
| `bread-resources` unit tests (incl. fence-gate collision) | pass |
| `bread-render` `specialized_mesh_tests` (21 mesh-level tests) | pass |
| `bread-render` `golden_world` (55 goldens, incl. new fence_gate) | pass |
| Full workspace (`cargo test --workspace`) | 32 targets, all pass |
| `cargo clippy --all-targets -D warnings` | clean |
| `cargo fmt --check` | clean |
