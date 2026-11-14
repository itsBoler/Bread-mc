# ADR-0020 — Redstone evidence boundary, component schemas and generic power graph (Phase 8a)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — evidence catalog + deterministic generic solver + corpus runner. **No vanilla redstone component behavior is claimed.**
**Scope:** `bread-resources::redstone`, `bread-simulation::redstone`, behavioral corpus scaffolding.

---

## 1. Evidence

| Item | Source / class |
|---|---|
| Redstone block names and state-property **names** (`redstone_signal`, `repeater_delay`, `output_subtract_bit`, …) | Bedrock Samples `metadata/vanilladata_modules/mojang-blocks.json` → **VERIFIED_OFFICIAL** |
| Allowed property values, defaults, update order, tick delays, torch burnout, quasi-connectivity, piston rules | Not published in the supplied data → **UNKNOWN** |
| Producers emit 0–15 power, `connected_faces`, `strongly_powered_face` | [wiki.bedrock.dev/blocks/redstone-components](https://wiki.bedrock.dev/blocks/redstone-components), accessed 2026-11-14 → **COMMUNITY_DOCUMENTED** |
| Conductors relay power; insulators do not; consumers activate at `min_power`; strong vs weak power | Same wiki page → **COMMUNITY_DOCUMENTED** |
| Wire decay = 1 per block, six-face wire adjacency, weak-power level propagation | BREAD model → **INFERRED** |
| Repeater/comparator/observer/piston/torch *behavior* | **NOT IMPLEMENTED** |

No Java Edition behavior was assumed. The generic solver is a BREAD model built
from the documented producer/conductor/consumer concepts; it is not a
vanilla-component emulator.

---

## 2. Implementation

### Official component catalog (`bread-resources::redstone`)

- `RedstoneCatalog::from_mojang_blocks` parses the official `data_items` array,
  filters redstone families (`RedstoneKind`), sorts property names and entries,
  and rejects malformed structures.
- Unit fixture + samples-gated test over all expected vanilla families
  (`redstone_wire`, torches, repeaters, comparators, observer, pistons,
  redstone block, lever, daylight detector, target, …).
- The catalog records **schemas only**; it contains no semantics.

### Generic power graph (`bread-simulation::redstone`)

- `RedstoneRole`: `Producer { power, faces, strong_face }`, `Conductor`,
  `Insulator`, `Wire`, `Consumer { min_power }`.
- `PowerGraph::solve` is a monotone fixed point:
  1. producers seed connected dust/consumers and strongly power the conductor
     on `strong_face`;
  2. strong conductors feed adjacent dust and components at the producer power;
  3. dust relaxes at `level - 1` per edge;
  4. weakly powered conductors feed adjacent components but not adjacent dust;
  5. consumers take the maximum direct/wire/conductor level and activate at or
     above `min_power` (and above zero).
- Iteration is bounded (`nodes × 16`) and ordered by block position, so the
  result is deterministic and cannot oscillate. Power is clamped to 0..15.

### Behavioral corpus

- `tests/reference/behavioral/redstone/*.json` follow the validation strategy's
  `id/version/evidence_class/source/note/nodes/expected` shape.
- `crates/bread-simulation/tests/redstone_corpus.rs` validates evidence fields,
  builds the graph and asserts levels/lit state.
- Cases: wire decay, strong conductor, insulator, weak conductor. They are
  **spec-shape** assertions for the generic model, explicitly not Bedrock
  parity tests.

---

## 3. Validation

- **306** workspace tests (+11), **10/10** samples-gated, **29/29** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- Official schema test covers 14+ component names from the samples file.
- Graph tests: decay, consumer threshold, insulator break, strong/weak conductor,
  disconnected faces, loop convergence/determinism, empty graph.
- Corpus runner: 4 cases.
- No renderer/world/APK behavior changed; APK hashes remain `4b55c585…` /
  `3f98dc69…` (rebuilt only when the next usable component lands).

## 4. Limitations

1. No vanilla component state transitions or world wiring: redstone blocks are
   not yet placeable or simulated in `World`.
2. Repeater/comparator delays, observer pulses, torch burnout, piston movement,
   wire shape/step-down geometry and neighbor update order are **UNKNOWN** and
   unimplemented.
3. The solver's wire decay/adjacency/weak-power levels are BREAD-inferred.
4. No performance benchmarks for signal networks.
5. Bedrock behavioral parity remains **NOT VERIFIED**.
