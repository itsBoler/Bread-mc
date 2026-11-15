# ADR-0036 — Tools, durability and tool-dependent breaking (Phase 7e)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — BREAD-defined tool model integrated with hotbar, breaking and persistence.
**Scope:** item model, tool metadata, break planning, `BREADP01` v2, initial hotbar tools.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Tool families (pickaxe/axe/shovel) and material tiers | Community/vanilla-observed conventions | **COMMUNITY_DOCUMENTED / INFERRED** |
| Durability 60/132/251/1562 and speed multipliers 2/4/6/8 | BREAD-defined approximations | **INFERRED** |
| Wrong tool → slower breaking and suppressed drop | BREAD-defined rule | **INFERRED** |
| Block tool class/minimum tier fields in BREAD block table | BREAD interaction metadata | **VERIFIED_IMPLEMENTATION** |
| Exact Bedrock break-speed formula, tool damage policy and drop rules | — | **UNKNOWN** |

---

## 2. Implementation

### Item model

- `ItemKind::{Block(StateId), Tool(ToolStack)}`; tools are non-stackable and
  carry kind/tier/durability.
- Hotbar stacks keep counts for blocks and single tools; placement only accepts
  block items.
- HUD renders atlas icons for blocks and BREAD tier/kind colours for tools.
- Initial fixture hotbar exposes stone/dirt, stone pickaxe/axe/shovel, redstone
  components and slabs.

### Tool metadata and breaking

- `BlockDef` gains optional `tool` (`pickaxe|axe|shovel`) and `tool_tier` 0..3;
  fixture stone/dirt/grass/shapes declare requirements.
- `break_plan`:
  - matching tool/tier: speed multiplier 2/4/6/8;
  - required but missing/too weak: 0.25× speed and no drop;
  - block with no requirement: hand or tool speed;
  - a present tool loses one durability when a block completes.
- `MiningProgress::update_with_time` consumes the tool-adjusted duration;
  target changes/release still cancel progress.

### Persistence

`BREADP01` v2 encodes block or tool slots by canonical state name or
kind/tier/durability. v1 block-only files remain decode-compatible.

---

## 3. Validation

- **392** workspace tests (+4), **10/10** samples-gated, **31/31** goldens
  unchanged; Clippy/fmt clean.
- Tests: tool requirement parsing, break-plan tier/speed/drop, durability
  removal, block/tool persistence round-trip.
- AVD x86_64: harness 4/4; tool slot 2 selected on-device, saved selected byte
  2 in a v2 `BREADP01` file, restored after force-stop/relaunch; tool icons
  visible.
- Clean-room reproducible APKs: arm64 `7a0e8f85…`, x86_64 `f2f8df70…`;
  44-file asset audit.

## 4. Limitations

1. No crafting or non-fixture tool acquisition; no tool item models (coloured
   placeholders).
2. Exact Bedrock tool speeds/durability/drop rules are unknown; BREAD values
   are inferred.
3. No block hardness/tool-specific drop tables, enchantments, durability bars,
   repair, or tool use animations.
4. No item entities: drops still go directly to the hotbar; a full hotbar loses
   the drop.
5. First-person hand rendering remains unimplemented.
6. ARM64 hardware performance and Bedrock parity remain **NOT VERIFIED**.
