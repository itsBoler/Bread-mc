# ADR-0025 — Vanilla redstone state wiring and component transitions (Phase 8d/8e)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — canonical Bedrock wire/repeater/torch/lamp states now drive deterministic world simulation. Not a live-client parity claim.
**Scope:** `bread-runtime::vanilla_redstone`, headless engine tick integration, world-level corpus.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Block/state names (`minecraft:redstone_wire`, powered/unpowered repeaters, lit/unlit torches, lamps) | Bedrock Samples `mojang-blocks.json` | **VERIFIED_OFFICIAL** |
| `redstone_signal` 0–15 | Microsoft Learn block-state listing + Minecraft Wiki | **COMMUNITY_DOCUMENTED** (range corroborated) |
| `repeater_delay` 0–3 | Microsoft Learn block-state listing | **VERIFIED_OFFICIAL (listing)** |
| Cardinal directions north/south/east/west | Microsoft Learn / Minecraft Wiki | **COMMUNITY_DOCUMENTED** |
| Wire directional values `none`/`side` | Minecraft Wiki data values (upcoming BE 26.60) | **COMMUNITY_DOCUMENTED** |
| Repeater 1–4 redstone-tick delay, full-power output, one-way front, pulse extension | Microsoft Learn "Guide to Redstone" (2024-03-28) | **VERIFIED_OFFICIAL (guide-level)** |
| Torch off when support block powered, ~1 redstone tick | Microsoft Learn + community timing | **GUIDE-OFFICIAL + COMMUNITY_DOCUMENTED** |
| P/C tick phases | Minecraft Wiki Redstone mechanics/Tick | **COMMUNITY_DOCUMENTED** |
| Lamp on when powered | Microsoft Learn guide | **VERIFIED_OFFICIAL (guide-level)** |
| Wire decay, horizontal-only connection states, solid-block conductor treatment, repeater `cardinal_direction` as output direction | BREAD model | **INFERRED** |
| Torch burnout, repeater locking, comparators, observers, pistons, full update ordering, `up` wire step-down | — | **UNKNOWN / not implemented** |

---

## 2. Implementation

### Canonical state catalog

`VanillaWireStates::register` registers deterministic canonical states:

- all 16 signal levels × 16 horizontal connection masks for
  `minecraft:redstone_wire` (directional values `none`/`side`);
- lit/unlit torches for floor and four wall attachments
  (`torch_facing_direction` = `top|north|south|west|east`);
- powered/unpowered repeaters for four cardinal directions × delay 0..3;
- `minecraft:redstone_block`, `minecraft:redstone_lamp`,
  `minecraft:lit_redstone_lamp`.

Reverse maps provide signal/connection/component info by state id.

### World synchronization

`VanillaWireSystem` scans loaded sections deterministically and:

- builds the generic power graph with wires, lamps (consumers), redstone
  blocks/lit torches (producers), powered repeaters (front-facing producers),
  and other non-air blocks as generic conductors;
- computes horizontal wire connections from adjacent wire/component states;
- writes `redstone_signal` and direction properties back into world state;
- toggles lamps between off/on.

`step` advances one game tick:

1. sample torch/repeater inputs from the current solved graph;
2. run the P/C-tick state machines;
3. write component powered/lit states;
4. re-scan and recompute dependent wires/lamps.

Repeater `cardinal_direction` is treated as the **output/front** direction
(INFERRED) and `repeater_delay` 0..3 maps to 1..4 redstone ticks.
Torch support is the block on the attached face; its received graph power
inverts the torch after one redstone tick.

### Headless engine

`Engine::enable_vanilla_wire` registers the states; the headless loop calls
`step_vanilla_redstone` every tick and accumulates `redstone_changes`.
The renderer/Game fixture path is unchanged.

---

## 3. Validation

- **341** workspace tests (+15), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- Unit coverage: wire line decay/connections, source removal, corners,
  isolated wire, unlit torch, weak conduction through solid blocks,
  repeater delay 1/4, one-way behavior, torch support inversion, and
  deterministic stepping across identical worlds.
- World-level corpus (`tests/reference/behavioral/vanilla-redstone/`):
  wire line, repeater delay, torch support — evidence-tagged and run through
  canonical world states.
- Engine integration test runs a repeater/wire/lamp circuit through
  `run_headless`.
- APK rebuild/AVD gate recorded below after packaging.

## 4. Limitations

1. Wire connectivity is horizontal-only; `up` step-down and vertical dust are
   not modelled. All non-air blocks are treated as generic conductors.
2. Repeater `cardinal_direction` orientation and wire decay are INFERRED.
3. No repeater locking, comparator, observer, piston, torch burnout, or
   multi-component update ordering.
4. The renderer/Game still uses BREAD fixture redstone blocks; vanilla states
   are currently headless-simulation-only.
5. No live Bedrock client comparison; ARM64 hardware performance remains
   **NOT VERIFIED**.
