# ADR-0028 — Deterministic redstone ordering, replay and persisted component states (Phase 8j)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — deterministic BREAD redstone phase order and replay/persistence coverage. Bedrock's exact update order remains UNKNOWN.
**Scope:** `bread-runtime::vanilla_redstone` tick phases, combined corpus, engine snapshot test.

---

## 1. Evidence

Bedrock's exact intra-tick redstone update order and component phase precedence are
not published. The order below is a **BREAD-defined deterministic model** built on
the community-documented P/C-tick concepts (see ADR-0025/0026/0027). It is not a
Bedrock parity claim.

| Item | Class |
|---|---|
| P/C tick sampling and C-tick writes | COMMUNITY_DOCUMENTED |
| Repeater→comparator→observer→piston→wire phase order | BREAD-defined / INFERRED |
| Canonical block states (signal, powered/lit, head states) persisted in `BREADW01` | VERIFIED_IMPLEMENTATION |
| Pending timer/pulse state persistence | NOT IMPLEMENTED |
| Exact Bedrock update ordering | UNKNOWN |

---

## 2. Deterministic tick order

Each `VanillaWireSystem::step` game tick:

1. Scan loaded sections in `(chunk x, chunk z, section y, local y, z, x)` order.
2. Advance repeaters and torches: P-tick sampling, C-tick writes; stateful
   transition queues and lock flags.
3. Settle comparators in bounded passes (16 max), scanning in the same order,
   because analog comparator chains can change each other's inputs.
4. Recompute wires/lamps from the current graph.
5. Advance observers against the post-update front states; their pulses feed a
   second wire/lamp pass.
6. Advance pistons, move blocks, then recompute wires/lamps.

Every collection is a `BTreeMap`/`BTreeSet` or a deterministically scanned
vector. No hash iteration or wall-clock value participates in an ordering
decision. `changed` lists are built in scan/phase order.

The exact placement of a component change relative to another is therefore
stable across runs and machines, even where it may differ from Bedrock.

---

## 3. Persistence and replay

- `BREADW01` v2 persists canonical states: wire signal/connections, repeater
  powered/delay, comparator lit/mode, observer powered, piston heads, lamps.
- Engine snapshot/restore test resumes a powered repeater→wire→lamp circuit in a
  fresh engine and remains stable.
- Combined repeater→comparator circuit replay test steps two identical worlds
  12 ticks, removes the source mid-run, and asserts identical change lists and
  final states every tick.
- Pending repeater transitions, comparator runtime output strength, observer
  pulse deadlines and piston action deadlines are **not** serialized; they are
  reconstructed from block states on the next step. This can shorten an
  in-flight pulse/delay across save/load.

---

## 4. Validation

- **356** workspace tests (+2), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- 21 redstone corpus cases: 4 graph + 5 component + 12 world (including the
  combined repeater→comparator case).
- No renderer/asset changes; APK hashes remain `db72f742…` / `2028c929…` from
  Phase 8i.

## 5. Limitations

1. Bedrock update-order parity is unproven; this is a deterministic BREAD order.
2. Runtime timer/pulse state is not persisted across save/load.
3. Cross-chunk update interleaving follows the scan order above; Bedrock's
   cross-chunk ordering is unknown.
4. No cross-component corpus beyond the repeater→comparator chain; observers,
   pistons and locking have isolated world cases.
5. ARM64 hardware performance and live Bedrock behavioral comparison remain
   **NOT VERIFIED**.
