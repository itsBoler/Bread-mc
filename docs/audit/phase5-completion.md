# Phase 5 Completion Audit (post-water)

**Date:** 2026-11-15
**Source of truth:** `docs/PRD.md` §5.2 / §5.3.
**Evidence classes:** VERIFIED_IMPLEMENTATION (impl+tests), VERIFIED_BEDROCK (none), COMMUNITY_DOCUMENTED, INFERRED/BREAD-defined, UNKNOWN, BLOCKED.

## 1. Requirement matrix (PRD §5.2 / §5.3)

| Requirement | Status | Evidence / notes |
|---|---|---|
| Chunk-based rendering | VERIFIED_IMPLEMENTATION | `MeshStore` per-section, frustum culling, goldens |
| Efficient mesh generation / caching | VERIFIED_IMPLEMENTATION | `SectionMesher` dirty-section cache; perf baselines |
| Frustum culling | VERIFIED_IMPLEMENTATION | `Frustum`/`visible_sections` |
| Occlusion culling | PARTIAL | not implemented (occlusion only via depth) — open |
| Texture atlases | VERIFIED_IMPLEMENTATION | atlas build/mips/aliases |
| Multiple material types | VERIFIED_IMPLEMENTATION | opaque/cutout/pbr/translucent/sky/water |
| Opaque rendering | VERIFIED_IMPLEMENTATION | `MATERIAL_OPAQUE` |
| Cutout rendering | VERIFIED_IMPLEMENTATION | `MATERIAL_CUTOUT` alpha-discard |
| Translucent rendering | VERIFIED_IMPLEMENTATION | `MATERIAL_TRANSLUCENT` (5e-1) |
| Depth management | VERIFIED_IMPLEMENTATION | Depth24Plus; opaque write, translucent/cutout no-write |
| Shader pipelines | VERIFIED_IMPLEMENTATION | 6 pipelines, no needless variants |
| Dynamic environmental effects | PARTIAL | lighting/fog/sky uniforms; day/night cycle not implemented |
| Animated textures | PARTIAL | flipbook library + animator + `animated_*` goldens; `replicate` + variant-0 rendered; blend/multi-variant/fluid/PBR-layer deferred; water/lava strips validated host-side as texture animation only |
| Block-specific geometry | VERIFIED_IMPLEMENTATION | cube/slab/stair/wall/fence/gate/cross/door/trapdoor/pane/composter/cake/box/water |
| Custom block models | PARTIAL | resource `special_boxes` path; full model JSON not interpreted — open |
| Camera projection | VERIFIED_IMPLEMENTATION | `PerspectiveCamera`; eye extraction fixed (5e-1 follow-up) |
| Fog | VERIFIED_IMPLEMENTATION | linear fog, `fog_*` goldens |
| Sky rendering | VERIFIED_IMPLEMENTATION | gradient+sun, `sky_*` goldens |
| Water rendering | VERIFIED_IMPLEMENTATION (BREAD) | static water geometry+material (5e-2); Bedrock height UNKNOWN |
| Lighting | VERIFIED_IMPLEMENTATION (BREAD) | block light + skylight (5a/5c) |
| Ambient occlusion | VERIFIED_IMPLEMENTATION | per-corner AO (`ao_*` goldens) |
| Transparency sorting | PARTIAL | per-section back-to-front (5e-1); per-quad overlap limited |
| Shadows | NOT IMPLEMENTED | feasibility proposal below; UNKNOWN parity |
| First-person rendering | PARTIAL | camera + held-item viewmodel (7l); full hand model open |
| Visual fidelity vs Bedrock | UNKNOWN | no reference comparison; parity NOT claimed |
| Physical ARM64 performance | NOT VERIFIED / BLOCKED | AVD/software only |

## 2. Specialized geometry coverage (see also `geometry-coverage.md`)
All `GeometrySpec` variants now have ≥1 append-only fixture: Cube, Box, Slab, Stair, Wall, Fence, FenceGate, Cross, Door, Trapdoor, Pane, Composter, Cake, Water. Remaining depth (not gaps in coverage): full FenceGate (E/W/S/open), full Door/Trapdoor matrices. No rewrite needed.

## 3. Dynamic shadows — feasibility proposal (NOT implemented)
- **Feasible** in the current wgpu backend: add a depth-only render pass to a light-space orthographic camera; render opaque+cutout casters; sample with a comparison sampler in the main pass.
- **Requirements:** light-space view-proj (directional `WorldLighting.sun.direction`), `Depth32Float` texture (e.g., 1024², ~4 MB), one extra pass over visible casters, a bind group + comparison sampler, shader `textureSampleCompare`.
- **Filtering/bias:** PCF 2×2/3×3; slope-scaled bias + normal offset to limit acne; translucent/water receive but do not cast.
- **Interaction:** opaque/cutout cast; PBR/translucent/water receive only; per-section culling reused for casters.
- **Cost:** +1 pass, +1 texture, extra vertex transform for casters; fragment cost for receivers. Host/AVD correctness verifiable; **physical ARM64 perf NOT VERIFIED**.
- **Fallback:** disable via config if depth-texture/sampler unsupported; no silent black.

## 4. Remaining Phase 5 blockers
- Day/night **cycle** (only `skylight_intensity` parameter exists — not a cycle).
- Dynamic shadows (proposal above).
- Sky/fog optimization — **BLOCKED** on physical ARM64.
- Water translucency/overdraw performance — **BLOCKED** on physical ARM64.
- Occlusion culling; custom model-JSON interpretation.
- Physical ARM64 validation — **NOT VERIFIED**.

## 5. Recommended next milestone
**5f-1 Dynamic shadows (directional, opaque+cutout casters)** with acceptance: shadow pass + comparison sampler; deterministic shadow map; `shadows_*` goldens (lit/shadowed); bias/acne tests; translucent/water receive-only; config fallback; host/AVD correctness; **no** physical-ARM64 perf claim. Rationale: highest-fidelity remaining PRD §5.3 item that is host/AVD-verifiable; water/sky optimizations stay blocked.