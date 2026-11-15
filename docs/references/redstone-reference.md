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

### R3a — Microsoft Learn default block-state listing (official)

- URL: https://learn.microsoft.com/en-us/minecraft/creator/reference/blockreference/examples/blockstateandtraitlistings
- Class: **VERIFIED_OFFICIAL (listing)**
- Statements used:
  - `redstone_signal` is an integer 0–15.
  - `repeater_delay` is an integer 0–3.
  - `minecraft:cardinal_direction` values are north/south/east/west;
    `minecraft:facing_direction` values include down/up/north/south/east/west.

### R3b — Minecraft Wiki Bedrock data values / block states (community)

- URLs: https://minecraft.wiki/w/Bedrock_Edition_data_values and
  https://minecraft.wiki/w/Redstone_Wire, https://minecraft.wiki/w/Redstone_Torch,
  https://minecraft.wiki/w/Redstone_Repeater (accessed 2026-11-15)
- Class: **COMMUNITY_DOCUMENTED**
- Statements used:
  - Wire directional states `redstone_north/east/south/west` take
    `none|side|up` (upcoming BE 26.60 in the wiki listing).
  - Torch `torch_facing_direction` takes `west|east|north|south|top`.
  - Repeater `repeater_delay` 0..3 = delay in redstone ticks minus 1;
    `minecraft:cardinal_direction` is the cardinal facing.

### R3c — Comparator/observer/locking/burnout (community + guide)

- URLs: https://minecraft.wiki/w/Redstone_Repeater,
  https://minecraft.wiki/w/Redstone_Comparator,
  https://minecraft.wiki/w/Observer,
  https://minecraft.wiki/w/Redstone_Torch (accessed 2026-11-15);
  Microsoft Learn "Guide to Redstone" (2024-03-28)
- Class: **COMMUNITY_DOCUMENTED** for locking/observer/burnout details;
  **VERIFIED_OFFICIAL (guide-level)** for comparator compare/subtract and
  torch/observer concepts.
- Statements used:
  - A comparator outputs the back strength, compares side input, and supports
    subtract mode; powered state exposes an output-lit bit.
  - A repeater is locked when a powered repeater/comparator points into its
    side and holds its output until unlocked.
  - An observer emits a short pulse from its back when its front block changes.
  - A torch burns out after more than eight off transitions in 60 game ticks
    and wakes on a block update; Bedrock self-power-loop nuances are noted but
    not fully specified.

### R3d — Pistons (community)

- URLs: https://minecraft.wiki/w/Piston,
  https://minecraft.wiki/w/Bedrock_Edition_data_values (accessed 2026-11-15)
- Class: **COMMUNITY_DOCUMENTED**
- Statements used:
  - Pistons push at most 12 blocks; immovable/piston/head obstacles prevent a
    push; sticky pistons pull one block back.
  - `facing_direction` 0..5 maps to down/up/south/north/east/west.
  - Start delay/extension/retraction timing is documented differently from
    the Microsoft Learn guide; BREAD uses an inferred four-game-tick action.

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
| Canonical wire signal 0–15 + directional `none`/`side` states | R3a/R3b | `VanillaWireStates` | unit + world corpus |
| Vanilla repeater/torch world states and P/C transitions | R1/R2/R3 | `VanillaWireSystem::step` | unit + world corpus + engine |
| Wire weak power through solid blocks | R1/wiki concepts | generic conductor role | unit |
| Comparator analog compare/subtract + side input | R1/R3c | `comparator_output`, world fixed point | unit + world corpus |
| Repeater locking | R3c | `Repeater::tick_with_lock`, world side detection | unit + world corpus |
| Observer front-change pulse | R3c | `Observer`, world state wiring | unit + world corpus |
| Torch burnout/wake | R3c | `RedstoneTorch` rate limiter | unit |
| Piston extension/12-block push/sticky pull | R3d | `Piston` + world movement | unit + world corpus |

## 3. Explicitly UNKNOWN / not implemented

- Exact Bedrock update ordering across multiple components and chunks.
- Torch burnout and re-ignition rules.
- Comparator modes, side inputs, signal strength propagation.
- Observer pulse timing and front/back update ordering.
- Piston push/pull limits, block movement order, sticky behavior, quasiconnectivity.
- Exact Bedrock step-up/down edge cases beyond BREAD's inferred solid/air rule
  (vertical wire shape generation remains unverified).
- Exact comparator/observer update phases and Bedrock 0-tick/edge differences;
  see `docs/validation/redstone-update-order-research.md` for the active
  hypothesis/fixture track.
- Torch burnout self-power-loop and world block-update wake wiring.
- Exact piston timing/order, slime/honey propagation, entity pushing and
  block-breaking movement rules.
- Dynamic lamp lighting.
- Comparator output-strength persistence (runtime state only).
- Any behavior verified against a live Bedrock client.

## 4. Behavioral cases

- Graph cases: `tests/reference/behavioral/redstone/*.json`.
- Component cases: `tests/reference/behavioral/redstone-components/*.json`.
- World-level canonical-state cases:
  `tests/reference/behavioral/vanilla-redstone/*.json`.
- Both runners validate `evidence_class` and `source`; no case may claim
  VERIFIED_OFFICIAL unless the statement is in R1/R2.
