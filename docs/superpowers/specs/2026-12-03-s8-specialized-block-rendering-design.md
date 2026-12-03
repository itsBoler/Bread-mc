# S8 Design — Specialized Block Rendering (Phase 5)

**Date:** 2026-12-03
**Status:** PROPOSED (awaiting approval — nothing built yet)
**Parent PRD:** `docs/PRD.md` §5 (Phase 5 — Advanced Rendering) and §6 (Resource Engine)
**Evidence class:** INFERRED/BREAD-defined for geometry coordinates; no Bedrock parity claimed.

---

## 1. Intent and why

Phase 5 S8 ("Specialized block rendering") must reproduce the observable
geometry and rendering behavior of Bedrock's specialized blocks (slabs,
stairs, walls, fences, fence gates, doors, trapdoors, panes, composters,
cakes, plants, water, explicit boxes) through BREAD's real mesh pipeline.

BREAD's mesh architecture already supports this: `GeometrySpec` describes
each block's shape, `BlockDef::special_boxes()` computes state-driven
1/16-unit boxes for doors/trapdoors/panes/composters/cakes, and
`cell_geometry()` in `bread-render/src/chunk.rs` converts those boxes (plus
wall/fence/fence-gate/water/cross neighbor logic) into `VoxelBox` meshes
emitted by `emit_boxes`. Geometry, UVs, tint, AO, light, material, and
face culling flow through the existing opaque/cutout/translucent pipelines
with no shader or pipeline changes.

The gap is **coverage and proof**, not geometry invention:
- render geometry exists for every specialized family but is only lightly
  exercised (a handful of states per golden);
- `FenceGate` is absent from `special_boxes()`, so closed-gate collision is
  a full cube while render uses posts+bar — a collision/render separation
  violation;
- there are no mesh-level unit tests (direct `mesh_section` output) for
  state combinations, face culling, UV correctness, or determinism;
- there is no fence-gate golden and no coverage matrix.

S8 therefore closes the verification gap around the geometry that already
exists, without adding any new unverified block geometry and without
claiming Bedrock parity.

---

## 2. Goals, non-goals, anti-goals

### Goals
- Mesh-level unit tests for each geometry family covering state combinations
  (rotation/mirroring where applicable), dimensions/offsets, face counts, and
  deterministic output.
- Face-culling / neighbor-culling tests verifying specialized faces are
  culled only when a neighbor fully covers them (slabs cover half, etc.).
- UV-correctness tests verifying atlas tile UVs map to the intended faces.
- Collision vs. render geometry separation tests (e.g. open fence gate is
  passable/cull-correct; cake bite recedes from both render and collision).
- Add FenceGate to `special_boxes()` so collision matches its render boxes.
- Add a fence-gate golden and extend state coverage where it adds signal.
- Publish a coverage matrix (`docs/audit/s8-coverage.md`) mapping each family
  → states → status → evidence class.
- Keep all existing goldens pixel-identical; no shader/pipeline/mesh-format
  changes; no shadow activation.

### Non-goals
- No new block-geometry coordinates not already in `special_boxes()` /
  `cell_geometry()` (all existing geometry is marked INFERRED where the
  samples lack it).
- No Bedrock visual/behavioral parity claim (goldens = BREAD behavior).
- No water fluid simulation, translucency sorting changes, or PBR changes.
- No shadow work (Phase 5f stays untouched, default off).

### Anti-goals (what would make S8 a failure even if it technically works)
- Silently marking S8 "complete" because a few blocks render.
- Hardcoding per-block special cases that bypass `GeometrySpec` /
  `special_boxes()`.
- Changing cube/slab/stair/wall/fence behavior or existing goldens.
- Claiming APK/AVD/ARM64 validation that was not performed.

---

## 3. Constraints

- Preserve existing cube and geometry paths; state-driven geometry selection
  only.
- Geometry deterministic (BTreeMap table order, no hashing in the meshing
  path).
- Face culling correct at neighboring block boundaries (exact coverage test,
  not bounding-box).
- UV mapping, tint, lighting, transparency, and material behavior preserved.
- Avoid unnecessary chunk remeshing (reuse `SectionMesher` dirty tracking).
- Separate visual geometry from collision behavior.
- Avoid hardcoding where source data / block-state definitions can drive it.
- Android memory/CPU in mind: mesh-level tests run headless; no per-frame
  readback added to Android.
- Do not modify Phase 5f shadow infrastructure or activate directional
  shadows.

---

## 4. Approaches considered

### A. Minimal: tests only, no code changes
Write mesh-level unit tests and goldens around existing `special_boxes()` /
`cell_geometry()`, leave FenceGate collision as full cube.

- Trade-off: fastest, zero risk to render path, but leaves the documented
  collision/render separation violation for fence gates and gives the
  user's "collision/render geometry separation" coverage requirement a
  weaker story.
- Rejected: the user explicitly requires collision/render separation
  coverage, and FenceGate is the one family where render ≠ collision.

### B. Full geometry rewrite (new door/stair/etc. coordinates)
Replace INFERRED coordinates with fresh measurements.

- Trade-off: violates "do not invent unverified block geometry" and
  "do not guess geometry based only on block names"; risks breaking existing
  goldens.
- Rejected: explicitly forbidden.

### C. Recommended: extend special_boxes for FenceGate + comprehensive mesh-level tests + coverage matrix
- Add `FenceGate` to `BlockDef::special_boxes()`: closed gate = two posts
  + bar (matching `cell_geometry`); open gate = posts only / passable.
  Collision then matches render exactly.
- Add mesh-level unit tests in `crates/bread-render/src/chunk.rs` (direct
  `mesh_section` output) for each family: slabs, stairs (all 4 dirs ×
  bottom/top × corner variants), walls (straight run / end / corner),
  fences, fence gates (open/closed × 4 cardinals), doors (4 dirs × open ×
  hinge), trapdoors (4 dirs × open × top), panes (all 16 connection masks),
  composters (levels 0-8), cakes (bites 0-6), crosses, water, boxes.
  Each test asserts box count, dimensions, and face counts; a subset asserts
  determinism (two builds identical).
- Add face-culling tests: a slab above hides only the top face; a wall arm
  hides only the face it reaches; fence-gate open side does not cull the
  bar's back face, etc.
- Add UV-correctness tests: specialized block faces sample the intended
  atlas tile (not the whole atlas / missing tile).
- Add collision/render separation tests: compare `collision_boxes_for()`
  against render boxes for cake (bite recedes both) and fence gate (open
  passable).
- Add fence-gate golden; keep existing goldens unchanged.
- Add `docs/audit/s8-coverage.md` coverage matrix.

This is the approach I recommend. It stays entirely within existing
geometry evidence, adds proof rather than new shapes, and satisfies every
coverage bullet in the request.

---

## 5. How it gets built (as decided, pending approval)

1. `crates/bread-resources/src/block_table.rs`: add `GeometrySpec::FenceGate`
   to `special_boxes()` (closed → posts+bar boxes; open → posts only).
2. `crates/bread-render/src/chunk.rs`: new `#[cfg(test)]` mesh-level unit
   tests calling `mesh_section` directly (not through goldens) for each
   family, plus culling, UV, determinism, and collision/render tests.
3. `crates/bread-render/tests/golden_world.rs`: add `fence_gate_matches_golden`
   (state: closed north + open south); existing goldens untouched.
4. `docs/audit/s8-coverage.md`: coverage matrix per family → states → status
   → evidence class.
5. `docs/PRD_COMPLETION.md`: update S8 slice status + evidence; record
   APK/AVD/ARM64 as NOT VERIFIED.

Tests run headless on x86_64; no Android build is possible in this
environment, so APK/AVD/ARM64 remain NOT VERIFIED (separate standing
requirement).

---

## 6. What's left to the builder

After approval: implement items 1–5 above, run `cargo fmt --check`,
`cargo clippy --all-targets -D warnings`, `cargo test --workspace`, verify
all goldens unchanged, then report per the requested 9-point S8 report
(commit hashes, PRD requirements, families/states, provenance, tests,
performance, Android/ARM64 status, remaining work, updated matrix).

---

**Approval requested:** Approach C (recommended). If approved, I will write
the plan with `writing-plans` and implement. If you prefer A or B, say so
and I'll adjust before building.
