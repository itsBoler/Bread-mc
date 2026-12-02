# Entity Ground Shadow Readiness (Bedrock Fancy)

**Date:** 2026-11-15
**Status:** AUDIT ONLY — no code/golden/test changes. Target: Bedrock **Fancy** static circular entity ground shadow (not VV directional shadows).

## 1. Existing implementation audit
- **Entity record** (`bread-world/src/entity.rs`): `{ id, kind, position, velocity }`. **No dimensions/bounding box, no orientation, no age.**
- **Entity store**: `EntityStore` (id-ordered), fixed-tick integration (`bread-runtime/src/entities.rs` gravity+floor collision, half-height 0.4). No per-entity collision shape.
- **Entity rendering**: **NOT IMPLEMENTED.** `bread-render` has no entity mesh; `Game` renders only dropped-item cubes (`item.rs`) and a first-person hand cube. No entity interpolation (fixed 20 Hz).
- **World surface**: `World.get_block`/collision table (player + entity floor checks). Ground contact = highest solid block under an entity.
- **Render order** (`renderer.rs` draw_store): opaque → pbr → cutout → sky → items → HUD. Depth: opaque write/Less; cutout/translucent no-write.
- **Insertion point**: a new **entity mesh pass** (world-space) after sky/items, and a **ground-shadow quad pass** (alpha-blended, depth-tested, `depth_write=false`, `Less`) immediately **before** the entity mesh so shadows sit on the surface under entities.

## 2. Reference evidence (S1–S11)
- **Documented (S1/S2/S8, secondary):** Fancy = static **round** shadows beneath entities; Simple = none; VV = pixelated directional; RTX = soft.
- **Official (S9/S10, Microsoft Learn):** blocky/soft shadow styles are **Vibrant Visuals** pack functionality — **not Fancy**.
- **Community (S11):** entity shadows removable via `banner_pole` model.
- **UNKNOWN (no reference):** exact shape (circle vs ellipse), size, opacity, vertical offset, jump/fall behavior, non-flat surfaces, per-category differences, whether all entities cast.
- The "constant-size circular blob" is a **hypothesis**, not verified.

## 3. Candidate architectures (analysis only)
- **A. Flat world-space quad** on the surface under the entity: simple, depth-tested, no z-fight if offset + `Less`; works on slopes if oriented to the surface; low cost; Android-friendly. Chosen as first slice.
- **B. Surface-aligned circular decal** (textured quad): better shape control; needs a shadow texture/alpha; slightly more cost; sorting with translucent.
- **C. Camera-facing blob**: billboard; wrong for a ground shadow (would not lie on the surface); reject.
- **D. Projected silhouette**: complex, needs extra pass; not justified without reference.
Tradeoffs: A/B depth-sort with water; z-fighting mitigated by small +Y offset and `Less`; cost O(entities).

## 4. Geometry/surface considerations
Full blocks (flat quad at surface), slabs/stairs (surface height varies — use top solid y under entity; may float on partials — UNKNOWN vs Bedrock), uneven (per-entity sample), transparent/water (shadow on floor under water — UNKNOWN), overlap (per-entity quads, alpha-blend order), multiple entities (deterministic id order). No Bedrock behavior invented.

## 5. Phase 6 dependency analysis
Missing upstream: **entity rendering**, **entity dimensions/bbox**, **ground-contact query**, **interpolation**. Current entity system exposes only position/velocity — insufficient for stable shadow placement/size. **Do not modify Phase 6/5 here.**

## 6. Phase 5f isolation
Directional shadow mapping remains **default off**, isolated, and **not required** for entity shadows; no renderer behavior depends on it. Do not delete/expand.

## 7. Recommended next step
1. **Phase 6: entity rendering** (world-space entity mesh, dimensions, ground contact, interpolation) — prerequisite.
2. Then **entity ground shadow** = approach **A** (flat quad, alpha-blended, depth-tested, before entity mesh), off by default.

**Acceptance (future):** entity-following flat shadow, no directional offset, deterministic id order, off by default, `entity_shadow_*` goldens (flat/slab/stair/water), no z-fight, Bedrock parity **UNKNOWN** until reference. **Physical ARM64 NOT VERIFIED.**

**Status:** entity ground shadows **BLOCKED** on entity rendering (Phase 6). Bedrock Fancy parity **UNKNOWN** (docs only). No rendering/golden/test changes; working tree clean.