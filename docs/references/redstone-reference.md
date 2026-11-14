# Redstone Reference Record

**Status:** Phase 8 evidence record. Updated 2026-11-14.
**Scope:** Bedrock Edition redstone evidence used by BREAD. This is not a claim
that BREAD matches a live Bedrock client; no licensed device/reference run was
available in this environment.

## 1. Accepted evidence

### R1 — Microsoft Learn, "Guide to Redstone" (official)

- URL: https://learn.microsoft.com/en-us/minecraft/creator/documents/redstoneguide
- Published/updated: 2024-03-28 (page shown as last updated 2023-09-19)
- Class: **VERIFIED_OFFICIAL (guide-level)**
- Statements used:
  - Redstone signals pass at 10 ticks/second; a redstone tick is two game
    ticks.
  - A repeater outputs full strength 15 when its back input is at least 1,
    has a built-in delay of 1 redstone tick adjustable to 4, powers only the
    dust/component directly in front, and extends pulses shorter than its
    delay.
  - A redstone torch can be deactivated by powering the block it is attached
    to; power is continuous.
  - A redstone lamp produces light when powered.
  - Pistons take one tick to extend and zero to retract; TNT fuse is 40
    redstone ticks (not implemented).
- Limitations: a guide, not a formal executable specification. Exact
  edge-case scheduling, burnout, quasi-connectivity, piston move ordering and
  comparator semantics are not fully specified.

### R2 — Minecraft Wiki, Bedrock repeater block states (community)

- URL: https://minecraft.wiki/w/Redstone_Repeater (accessed 2026-11-14)
- Class: **COMMUNITY_DOCUMENTED**
- Statements used:
  - Bedrock `repeater_delay` values 0..3 represent the delay in redstone ticks
    minus one.
  - `minecraft:cardinal_direction` is the repeater's facing
    (north/south/east/west).
- Corroborates R1's 1–4 redstone-tick delay range.

### R3 — Bedrock P/C tick phases (community)

- URLs: https://minecraft.wiki/w/Redstone_mechanics and
  https://minecraft.wiki/w/Tick (accessed 2026-11-14)
- Class: **COMMUNITY_DOCUMENTED**
- Statements used:
  - Bedrock redstone uses produce ticks (P, odd game ticks) and consume ticks
    (C, even game ticks).
  - Repeaters/torches read input on P-ticks and write output on C-ticks after
    their delay; lamps/mechanisms react on C-ticks.
- Limitations: the wiki is community-maintained; exact component edge cases
  differ by version and are not covered by the official guide.

## 2. Implemented from this evidence

| Component/behavior | Source | Implementation | Tests |
|---|---|---|---|
| Repeater 1–4 redstone-tick delay, 1+ input → output 15, one output side | R1/R2 | `bread_simulation::Repeater` | unit + corpus |
| Repeater pulse extension / short-off suppression | R1 | `Repeater` transition queue | unit + corpus |
| P/C tick phase sampling/writes | R1/R3 | odd/even tick logic | unit + corpus |
| Torch off when support block powered, ~1 redstone tick | R1/R3 | `bread_simulation::RedstoneTorch` | unit + corpus |
| Lamp on when powered | R1 | generic consumer + fixture lamp sync (ADR-0021) | unit/render |

## 3. Explicitly UNKNOWN / not implemented

- Exact Bedrock update ordering across multiple components and chunks.
- Torch burnout and re-ignition rules.
- Comparator modes, side inputs, signal strength propagation.
- Observer pulse timing and front/back update ordering.
- Piston push/pull limits, block movement order, sticky behavior, quasiconnectivity.
- Wire step-down/shape rules beyond BREAD's generic graph.
- Repeater locking and 0-tick/edge-case differences.
- Vanilla block state transitions/lighting for redstone lamps.
- Any behavior verified against a live Bedrock client.

## 4. Behavioral cases

- Graph cases: `tests/reference/behavioral/redstone/*.json`.
- Component cases: `tests/reference/behavioral/redstone-components/*.json`.
- Both runners validate `evidence_class` and `source`; no case may claim
  VERIFIED_OFFICIAL unless the statement is in R1/R2.
