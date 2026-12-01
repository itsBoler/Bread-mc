# Geometry Coverage & Water Readiness Audit (Phase 5d-2)

**Date:** 2026-11-15
**Scope:** specialized geometry coverage, golden reconciliation, water/translucency readiness.
**Evidence:** all geometry is BREAD-defined / INFERRED (no authorized Bedrock reference assets inspected). A golden is not a Bedrock parity claim.

---

## 1. Golden inventory reconciliation (4462ff04 → 599beec3)

- 4462ff04: **37** golden files, **41** golden test functions.
- 599beec3: **38** golden files, **42** golden test functions.
- **Removed/renamed/consolidated:** none. `comm` shows zero files in old-not-new.
- **Added:** `doors_trapdoors_320x180.png` only.
- The earlier "44/44 → 43/43" report was a **miscount** (test-function vs file tallies), not a removal. All original visual coverage is preserved; 5d-1 added coverage.
- 5d-2 adds `composters_320x180.png` (39 files / 43 test functions), again append-only.

## 2. Geometry coverage matrix

| Family (GeometrySpec) | special_boxes | Fixture states | Missing representative states | Limitation | Evidence |
|---|---|---|---|---|---|
| Cube | n/a | stone, dirt, glass, grass, leaves, pbr_*, ao_*, redstone_* | — | full-cube light sampling | BREAD |
| Box{min,max} | n/a | none | a dedicated box fixture | partial-geometry flat-lit | BREAD |
| Slab{half} | n/a | slab_bottom, slab_top | — | flat-lit | BREAD |
| Stair{dir,half,corner} | n/a | N/S/E/W + inner/outer/top | full corner×half matrix | flat-lit | BREAD/INFERRED |
| Wall | derived | wall | open/closed variants | flat-lit | BREAD |
| Fence | derived | fence | — | flat-lit | BREAD |
| FenceGate{cardinal,open} | derived | fence_gate_north | E/W/S + open | flat-lit | BREAD |
| Cross | n/a | plant | — | flat-lit | BREAD |
| Door | yes | 4 (facing/open/hinge/upper) | full 16-combo matrix | flat-lit | BREAD/INFERRED |
| Trapdoor | yes | 4 (facing/open/top) | full combo matrix | flat-lit | BREAD/INFERRED |
| Pane | yes | pane + connected | — | flat-lit | BREAD |
| Composter | yes | **added 5d-2** (fill 0/4/8) | fill 1..7 | flat-lit | BREAD |
| Cake | yes | none | bite 0..6 fixture | flat-lit | BREAD |

No family was rewritten; 5d-1/5d-2 only added append-only fixtures where `special_boxes` already existed. Remaining genuine gaps: **Cake** fixture, **Box** fixture, full FenceGate/Door/Trapdoor matrices.

## 3. Water / translucency readiness (audit only, not implemented)

- **Pass separation:** opaque, cutout, pbr-opaque, pbr-cutout, sky. **Translucent/blended materials deliberately absent** (`material.rs`).
- **Depth:** opaque `depth_write=true`, `Less`; cutout `depth_write=false`, `Equal`; sky `Always`, no write.
- **Blending:** opaque/cutout use `REPLACE`; only UI/HUD use alpha blending.
- **Sorting:** none for world geometry (opaque order is fine; translucency needs back-to-front).
- **Water:** `minecraft:water` is a block state but has **no translucent material, no water geometry, no translucent pass**.
- **Fog/transparency:** fog applied per-fragment; no transparency interaction yet.

**Implementation blockers (host/AVD-verifiable):** a translucent material (alpha blend, `depth_write=false`, `Less`), a translucent pass after opaque, back-to-front sorting, and water geometry (full/lowered cube). **Physical-device blocker:** overdraw/blend performance — **NOT VERIFIED** until real ARM64 testing.

Water renderer is intentionally **not** combined with this geometry milestone.