# ADR-0016 — Specialized block families (Phase 5, slice 8)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — five state-driven families implemented; broad specialized-block coverage remains partial.
**Scope:** Doors, trapdoors, panes, composters, cake. No water/translucency, no new pipelines, ordinary cube rendering unchanged.

---

## 1. Evidence

| Family | Geometry evidence | Class |
|---|---|---|
| Composter levels | `behavior_pack/shapes/composter*.json` exact base/wall boxes for levels 0–7 | **VERIFIED_OFFICIAL** |
| Cake bites | `cake_bites_0..6.json` exact boxes | **VERIFIED_OFFICIAL** |
| Doors | State properties (`cardinal_direction`, `open_bit`, `upper_block_bit`, `door_hinge_bit`) are official schemas; **no door geometry ships** | Geometry **INFERRED** |
| Trapdoors | State properties (`cardinal_direction`, `open_bit`, `upside_down_bit`) official; no geometry | **INFERRED** |
| Panes | `connection_north/south/east/west` official; no geometry | **INFERRED** |
| Generic box shapes | `box_16xNx16.json` exact boxes | **VERIFIED_OFFICIAL** (already supported via `GeometrySpec::Box`) |

No Bedrock parity claim is made for the inferred geometry.

---

## 2. Implementation

- `GeometrySpec` gains `Door`, `Trapdoor`, `Pane`, `Composter`, `Cake`.
- `BlockDef::special_boxes(properties)` resolves state-driven 1/16 boxes:
  - doors: 3/16 panel, facing/open/hinge/upper;
  - trapdoors: 3/16 horizontal or vertical panel, facing/open/top;
  - panes: 2/16 centre post + arms for each connection;
  - composers: official level stack;
  - cake: official bite box.
- `BlockTable::get_for_state` falls back from a canonical state name to its
  base block, so one family entry serves all property states.
- `BlockArt` reads canonical registry properties and pre-resolves special boxes;
  malformed properties produce a warning and a full-cube fallback (never panic).
- `BlockVisual.special_boxes` feeds the existing mesher; generic culling/AO/
  bounds/UV code applies. Collision `BlockDef::collision_boxes_for` uses the same
  special boxes (render/collision consistency for these families).
- No new pipeline, vertex change, or draw path. Ordinary cubes untouched.

---

## 3. Validation

- Family/state tests: door 4 facings × open × hinge; trapdoor 4 facings × open ×
  top; pane all 16 connection masks; composter levels 0–8; cake bites 0–6;
  malformed properties rejected/fallback.
- Showcase golden `special_blocks_320x180.png` (door lower/upper, open trapdoor,
  connected pane, composter, cake) plus deterministic meshing and
  section-boundary tests.
- Existing 25 goldens unchanged; golden suite **28/28**.
- Workspace tests **252/252**; samples-gated **10/10**; Clippy/formatting clean.
- Android arm64/x86_64 builds; **40-file** BREAD-only asset audit; clean-room
  reproducible (arm64 `bef09775…`, x86_64 `26df7b26…`); AVD harness **4/4 PASS**.
- ARM64 hardware remains **NOT VERIFIED**.

## 4. Limitations

1. Door/trapdoor/pane geometry and hinge/facing placement are INFERRED; no
   reference visual comparison exists.
2. Pane connections come from state properties; automatic neighbour-derived
   connections are not implemented.
3. No translucent glass rendering; fixture pane uses cutout material.
4. Beds, lanterns, chains, candles, anvils, hoppers, brewing stands, coral, and
   other specialized families remain unimplemented (tracked in the PRD matrix).
5. Collision metadata is state-aware for these families but gameplay physics is
   still future work.
