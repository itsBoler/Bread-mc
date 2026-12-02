# Minecraft Bedrock Fancy Graphics — Fidelity Audit

**Date:** 2026-11-15
**Status:** AUDIT ONLY — no rendering code changed. Goldens/tests preserved.
**Authoritative target:** Minecraft Bedrock Edition **Fancy Graphics** (vanilla resources only). Simple, Vibrant Visuals, RTX, and third-party shaders are **excluded**.

---

## 1. Reference environment definition
**NOT ESTABLISHED.** This environment has **no Minecraft Bedrock Edition** install, no reference hardware, and no Bedrock SDK. Therefore:
- Exact Bedrock version: **UNKNOWN**.
- Platform/hardware for reference captures: **none available**.
- Fancy Graphics + options, resolution, render distance, resource pack (vanilla), world/time/weather/camera: **UNKNOWN**.
- Consequence: **no VERIFIED_BEDROCK claim is possible for any subsystem.** All parity columns below are UNKNOWN. BREAD behavior is VERIFIED_IMPLEMENTATION only.

Reference capture is a **BLOCKED** dependency for all parity work.

---

## 2. Rendering subsystem fidelity matrix
Evidence classes: VERIFIED_IMPLEMENTATION = BREAD tested; UNKNOWN = no Bedrock reference. "Bedrock-observed" is UNKNOWN throughout (no reference).

| Subsystem | BREAD implementation (source) | Bedrock-observed | Class | Notes / discrepancy |
|---|---|---|---|---|
| Cube / non-cube geometry | `bread-render/src/{chunk,shape,mesh}.rs` (cube/slab/stair/wall/fence/gate/cross/door/trapdoor/pane/composter/cake/box/water) | UNKNOWN | VERIFIED_IMPLEMENTATION | geometry BREAD-defined/INFERRED |
| Block-state geometry | `block_table.rs` special_boxes; `chunk.rs` cell_geometry | UNKNOWN | VERIFIED_IMPLEMENTATION | state-driven |
| Face culling / visibility | `chunk.rs` neighbor_hides_face; `frustum.rs` | UNKNOWN | VERIFIED_IMPLEMENTATION | exact partial coverage |
| Chunk/section meshing | `chunk.rs` SectionMesher | UNKNOWN | VERIFIED_IMPLEMENTATION | dirty-section cache |
| Atlas / UV / orientation | `bread-resources` atlas; `chunk.rs` face_tiles | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Filtering / mipmaps | atlas mips; sampler | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Opaque/cutout/blended | `material.rs` (opaque/cutout/pbr/translucent/sky) | UNKNOWN | VERIFIED_IMPLEMENTATION | translucent receive-only |
| Tint / biome color | `chunk.rs` TintResolver | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Material metadata | `block_table.rs` MER/normal/ao | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Animated textures | `animation.rs`; `animated_*` goldens | UNKNOWN | VERIFIED_IMPLEMENTATION | water has no frames |
| Directional face shading | `shader.rs` (sun+ambient) | UNKNOWN | VERIFIED_IMPLEMENTATION | BREAD model |
| Block light | `bread-world/light.rs` LightStore | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Skylight | `light.rs` SkyLightStore | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Smooth lighting / AO | `chunk.rs` face_light/face_ao | UNKNOWN | VERIFIED_IMPLEMENTATION | partial geom flat |
| Light propagation | `light.rs` recompute_* | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Entity lighting | entities not lit separately | UNKNOWN | NOT IMPLEMENTED | |
| Day/night transitions | `skylight_intensity` param only | UNKNOWN | NOT IMPLEMENTED | no cycle |
| Color / gamma | sRGB surface; BREAD tonemap | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Shadows (directional) | `renderer.rs` ShadowMap 1024² Depth32Float, ortho, opaque+cutout casters, 3×3 PCF, slope bias; receivers opaque/cutout/pbr/translucent | UNKNOWN | VERIFIED_IMPLEMENTATION | Bedrock necessity UNKNOWN |
| Sky / sun / moon / stars | `shader.rs` sky gradient+sun | UNKNOWN | PARTIAL | no moon/stars |
| Clouds / weather | none | UNKNOWN | NOT IMPLEMENTED | |
| Fog / render-distance | `lighting.rs` fog; streaming | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Water surface / underwater | static water geometry+translucent | UNKNOWN | PARTIAL | no underwater fog |
| Particles | none | UNKNOWN | NOT IMPLEMENTED | |
| First-person camera | `camera.rs`, `game.rs` | UNKNOWN | VERIFIED_IMPLEMENTATION | |
| Hand / held-item | `game.rs` hand_offset cube | UNKNOWN | PARTIAL | flat cube |
| Entity models / animation | none | UNKNOWN | NOT IMPLEMENTED | |
| Entity ground shadows | none | UNKNOWN | NOT IMPLEMENTED | |
| Dropped items | item cube mesh | UNKNOWN | VERIFIED_IMPLEMENTATION | |

**Summary:** BREAD has a broad, tested renderer; **Bedrock Fancy parity is UNKNOWN for every row** (no reference). No row is VERIFIED_BEDROCK.

---

## 3. Current BREAD implementation (source map)
- Render core: `crates/bread-render/src/renderer.rs` (pipelines, `ShadowMap`, `draw_store`, `draw_shadow_pass`, `compute_light_matrix`), `material.rs`, `shader.rs`, `chunk.rs` (mesher/AO/light sampling), `mesh.rs`, `vertex.rs`, `lighting.rs`, `item.rs`, `ui.rs`.
- World: `crates/bread-world/src/{world,chunk,light,biome,block,snapshot,streaming,terrain,entity,item_entity}.rs`.
- Runtime: `crates/bread-runtime/src/{engine,game,items,entities,interaction,player_state,placement,crafting,vanilla_redstone}.rs`.
- Android: `crates/bread-android/src/gpu.rs`.

---

## 4. Bedrock evidence & confidence
- Controlled Bedrock Fancy captures: **none** (BLOCKED).
- Official docs consulted: none for rendering specifics.
- Vanilla resource assets: `bedrock-samples-main/resource_pack` (dev-only; textures/blocks.json) — **do not prove runtime behavior**.
- BREAD goldens: VERIFIED_IMPLEMENTATION only.
- Confidence in Bedrock parity: **none/UNKNOWN** across the board.

---

## 5. Observable discrepancies
Cannot be enumerated without a reference. Candidate risk areas (UNKNOWN): directional shading constants, AO strength, shadow presence/softness, water appearance, sky gradient, fog, hand rendering.

---

## 6. Shadow implementation reassessment
- Current: 1024² Depth32Float, orthographic from `sun.direction`, texel-snapped, opaque+cutout casters, 3×3 PCF, slope-scaled bias, receivers opaque/cutout/pbr/translucent, default **off**.
- **Whether vanilla Bedrock Fancy requires this is UNKNOWN** (no reference). Do not infer the algorithm from the image. Retain (it is isolated, off by default) but do **not** expand (no CSM/contact/advanced soft shadows) without reference evidence.

---

## 7. Performance measurement audit
Categories (never cross-applied):
- Host CPU: AMD EPYC 7763 x86_64 (Codespaces) — chunk-gen ~2.04 ms/chunk; light recompute ~1.8 ms; combined ~2.6 ms.
- **Lavapipe software** (not Android GPU): receiver shadow off→on overhead opaque +3.6, cutout +6.1, pbr +1.6, translucent +9.4 ms (320×180); scales with resolution.
- AVD/SwiftShader: functional 4/4 only — **not** performance evidence.
- Physical Android ARM64 CPU/GPU: **NOT VERIFIED** (no device).
- Missing evidence: visible-section scaling, water overdraw, sky/fog, lighting-update cost, shadow caster/receiver counts, memory/bandwidth, frame-time stability. Estimates labeled; none invented.

---

## 8. Cross-phase dependencies
- Block states/geometry (Phase 6/7) feed mesher; upstream fixture limits (few states) constrain visual variety — not a Phase 5 defect.
- World lighting/updates (6/8) drive light stores; redstone visual states (8) render via fixture blocks.
- Entities/dropped items (6/7) render as cubes; no AI/behavior → visual gaps are upstream.
- Resource loading (3) gates models/textures; first-person hand (7) is a flat cube.
- Do not assign all discrepancies to Phase 5.

---

## 9. Missing reference captures & experiments
- Bedrock Fancy captures for every scene in §10 (BLOCKED on hardware).
- Matched camera/world/time/weather/resolution comparisons.
- Shadow presence/softness test; water/underwater; sky/clouds/weather; hand/held-item; entity shadows.

---

## 10. Controlled reference-scene suite (design; captures BLOCKED)
1. Flat terrain daylight. 2. Varied face orientations. 3. Stairs/slabs/fences/walls/panes/doors. 4. Enclosed spaces (light levels). 5. Transparent/translucent. 6. Water depths/boundaries. 7. Block-light vs skylight. 8. Entity on surfaces. 9. First-person hand/held-item. 10. Sky/clouds/fog/long terrain. 11. Times of day/weather. 12. Animated blocks/particles.
Each scene specifies camera, geometry, states, lighting/time, weather, resolution, graphics settings, and the visual property under test.

---

## 11. Prioritized backlog (each tied to observable Bedrock behavior)
1. **Obtain Bedrock Fancy reference** (BLOCKED) — capture the §10 suite; prerequisite for all parity.
2. **Directional shading + AO fidelity** — match face-shading/AO constants to reference.
3. **Shadow necessity/behavior** — verify if Bedrock Fancy shows directional shadows; keep/adjust.
4. **Water/underwater + sky/fog** — match appearance (blocked on ARM64 for perf).
5. **First-person hand + entity models/shadows** — match held-item/hand and entity rendering.
Acceptance for each: matched-scene capture comparison with documented camera/world/time; no parity claim without reference.

---

## Executive report
- **Closeness to Bedrock Fancy:** UNKNOWN — no reference; BREAD is a broad, tested renderer but parity is unestablished.
- **Most significant known discrepancies:** UNKNOWN (no reference); risk areas: shading/AO constants, shadows, water, sky, hand.
- **Unnecessarily complex systems:** none identified — shadows are isolated and off by default; no speculative effects added.
- **Insufficiently implemented:** day/night cycle, clouds/weather, particles, entity models/AI, underwater fog, vanilla item/hand models.
- **Five highest-priority next tasks:** (1) obtain Bedrock reference; (2) shading/AO fidelity; (3) shadow necessity; (4) water/sky/fog; (5) hand/entity rendering.
- **Missing evidence:** all Bedrock Fancy captures; physical ARM64 CPU/GPU; matched-scene comparisons.
- **Principle:** reproduce Bedrock Fancy, not a modernized voxel interpretation. No rendering code changed; goldens preserved.
---

## 12. Update — internet documentation evidence (2026-11-15)
Acquired **7 documentation sources** (no image files; image search unavailable, agent cannot view images — no URLs fabricated). See `docs/audit/internet-reference-quality.md` and `docs/reference/minecraft-bedrock-fancy/`.

- **Shadow distinction (documented, secondary+official):** Simple = no entity ground shadows; **Fancy = static circular entity ground shadows** on blocks below entities (+ dynamic entity lighting); Vibrant Visuals = directional pixelated; Ray Traced = soft. **General directional block/environmental shadow mapping is NOT documented as a Fancy requirement (UNKNOWN).**
- **Reassessment:** BREAD 5f directional shadows are BREAD-defined, isolated, default off; evidence does **not** establish them as a Fancy requirement. Retain; do not expand. A future verified task may add circular entity ground shadows.
- **Parity status unchanged:** Bedrock Fancy parity remains **UNKNOWN** (no reference images/matched scenes). Internet docs are secondary/official context, never VERIFIED_BEDROCK. Physical ARM64 NOT VERIFIED. Image capture remains BLOCKED.

---

## 13. Update — external research supplement (post-5ed44d09)
Added sources S8–S11 (`reference-index.md`): minecraft.wiki Graphics settings (secondary), **Microsoft Learn Shadow Customization + VV Editor (official, VV)**, Bedrock Wiki remove-shadows (community).

**Shadow evidence (unchanged direction, now stronger):**
- Simple = no entity ground shadows; **Fancy = static round shadows beneath entities**; Vibrant Visuals = pixelated directional object shadows; Ray Traced = soft directional shadows.
- Microsoft Learn **explicitly** documents **blocky and soft shadow styles as Vibrant Visuals resource-pack functionality** (S9) — i.e., **not** Fancy.
- Therefore BREAD's **directional shadow mapping is not an established Fancy requirement** (external docs, not runtime captures). Keep isolated + default off; do not expand.

**Distinct concepts (do not conflate):**
- **Entity ground shadow:** flat/round blob under an entity (Fancy). BREAD: NOT IMPLEMENTED.
- **Directional environmental shadow:** cast by blocks/objects across terrain (VV/RTX; BREAD 5f is this, BREAD-defined, off).
- **Block-face shading:** per-face directional brightness (BREAD `shader.rs` sun+ambient). VERIFIED_IMPLEMENTATION.
- **Ambient occlusion:** per-vertex corner darkening from nearby geometry (BREAD `chunk.rs` face_ao). VERIFIED_IMPLEMENTATION; independent of shadows/light.

**Likely observable Fancy entity shadow (inferred, not exact):** a small, flat, round/elliptical dark blob directly beneath each entity, constant size/opacity, no directional offset, following the entity; not a projected silhouette. UNKNOWN exact shape/opacity/size.

**Future task (proposed):** *Entity ground shadows* — render a flat circular/quad blob under entities via a decal/quad in the world pass; acceptance: entity-following blob, no directional offset, deterministic, off by default, golden `entity_shadow_*`; Bedrock parity UNKNOWN until reference. Depends on entity rendering (Phase 6).

**Status:** Bedrock Fancy parity still **UNKNOWN** (docs only, no runtime captures). Physical ARM64 NOT VERIFIED. Image capture BLOCKED.

## 14. Entity ground shadow readiness (audit)
See `docs/audit/entity-ground-shadow-readiness.md`. Entities are **not rendered** (no mesh/dimensions/interpolation); entity ground shadows are **BLOCKED** on Phase 6 entity rendering. Candidate: flat world-space quad (approach A), alpha-blended, depth-tested, before entity mesh, off by default. Phase 5f directional shadows remain off/isolated and not required. Bedrock Fancy entity-shadow parity UNKNOWN (docs only). Physical ARM64 NOT VERIFIED.
