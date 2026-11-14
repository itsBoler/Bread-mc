# Reference Source Inventory — BREAD

**Date:** 2026-11-14
**Purpose:** Phase 0 deliverable — what evidence exists for Bedrock behavior, in the directive's Tier-1→4 hierarchy. Every entry states what it can and cannot support. Direct Minecraft Bedrock execution is **not available** (see `environment-report.md`); this inventory is the substitute foundation and it has hard limits.

## Tier 1 — Official Mojang/Microsoft sources

### T1.1 Bedrock Samples (local copy, v1.26.60.5, 372 MB)

- Path: `bedrock-samples-main/` @ commit fec8dbcc of the sample repo (version.json dates to 2026-10-27).
- What it is: Mojang's official add-on sample content — resource pack, behavior pack, documentation HTML, metadata.
- **Can support:** formats of block definitions, texture mapping conventions (`terrain_texture.json`, `flipbook_textures.json`, `texture_data`), render controllers, geometry (`.geo.json`), animations, fog/biome/water/lighting JSON schemas, vanilla-shaped example blocks/entities, UVs and face orientations for sample blocks.
- **Cannot support:** the complete set of vanilla blocks/textures; exact loader semantics (the samples ship example JSON, not Mojang's C++); numeric rendering internals (lighting curve, fog density formula, AO kernel); execution behavior (rates, ordering).
- Evidence class for consumers: VERIFIED_OFFICIAL for *formats and sample content*; nothing from here is proof of runtime internals.

### T1.2 Microsoft Learn — Minecraft Creator Documentation

- URL: https://learn.microsoft.com/en-us/minecraft/creator/ (verified reachable 2026-11-14; page updated 2026-11-06).
- Covers: resource/behavior pack structure, JSON reference (blocks, entities, items, features, particles), vanilla content listing, schemas, fogs, rendering-adjacent topics (custom block render/lighting options, textures, animations, geometry), Molang.
- **Can support:** official format documentation, documented component properties and their defaults/ranges — VERIFIED_OFFICIAL for what is documented.
- **Cannot support:** undocumented internals; exact C++ behavior; unpublished lighting/AO math.
- Key sections to mine per phase: Scripting/reference JSON (Phase 1–2), Texture Sets / Atmospherics / Fogs / Lighting / Water (Phase 3–5), Redstone-relevant block/component docs (Phase 9).
- Phase 5 slice 1 used: `documentation/Texture Sets.html` (layer/channel semantics),
  `metadata/json_schemas/client/biome/*` (grass/foliage appearance + colour-map enumerations),
  `resource_pack/textures/colormap/*` (8 maps, 256×256), `resource_pack/biomes/*.client_biome.json`,
  `behavior_pack/biomes/*.biome.json` (`minecraft:climate`), and the 3,130
  `textures/**/*.texture_set.json` files. The **colour-map sampling coordinates are UNKNOWN**
  in all official material; ADR-0006 records the INFERRED rule and its swappable alternative.
- Phase 5 slice 2 used the Minecraft Wiki “Biome colors” page (community-documented) for
  the triangular indexing rule and the Wiki grass/foliage colour tables for empirical
  validation. The rule is COMMUNITY_DOCUMENTED + VERIFIED_IMPLEMENTATION, not
  VERIFIED_OFFICIAL; see ADR-0007. Packaging/licensing boundaries are recorded in
  `docs/references/asset-provenance.md`.
- Phase 5 slice 3 used `documentation/Lighting.html` (lux units, ambient range,
  keyframes, emissive desaturation, sky intensity) and the 15
  `resource_pack/lighting/*.json` documents. Official data is parsed as evidence;
  BREAD's normalized lighting is separate and BREAD-authored (ADR-0008).
- Phase 5 slice 4 used `documentation/Fogs.html` (stack/biome semantics) and
  `documentation/Atmospherics.html` (sky zenith/horizon parameters) plus the 80 fog
  and 17 atmosphere assets. Fog distance units (`fixed` vs `render`) are inferred
  from the asset values; BREAD's sky gradient/glow and fog blend are BREAD-defined
  approximations (ADR-0009).

### T1.3 Mojang GitHub — bedrock-samples repository

- https://github.com/Mojang/bedrock-samples — upstream of local copy; diff against local for drift; changelog/version.json track releases (local is current as of 2026-10-27).

## Tier 2 — Established Bedrock technical documentation

### T2.1 Bedrock Wiki (Bedrock OSS)

- URL: https://wiki.bedrock.dev/ (verified reachable 2026-11-14; content organizes blocks/commands/NBT/redstone/Molang/materials/packs).
- Notable for this project: **Redstone Components** (redstone mechanics reference), Block Ticking, Block States/Traits/Permutations, Vanilla Block Models, Vanilla Materials, Material Configuration, Fog IDs, Texture Atlases / texture_list.json, Block Culling.
- Evidence class: COMMUNITY_DOCUMENTED (community-maintained, generally corroborated; version-specific and not Mojang-endorsed) — treat as strong leads requiring corroboration for behavioral claims.

### T2.2 Other Bedrock OSS projects (as documentation)

- bedrock.dev organization (Bedrock OSS) hosts related docs/tools; useful indexes only.

## Tier 3 — Independent implementations (supporting, not ground truth)

### T3.1 CloudburstMC (Java) — verified reachable 2026-11-14

- https://github.com/CloudburstMC — actively maintained (repos updated Oct–Nov 2026).
- Key repos: **Data** ("Data gathered from Minecraft: Bedrock Edition", Apache-2.0 — canonical block-state/item lists), **Protocol** (Apache-2.0), **Nukkit** (GPL-3.0), **Cloudburst** (GPL), **BlockStateUpdater** (LGPL-3.0), **NBT** (Apache-2.0).
- **Can support:** canonical names/IDs and state enumerations (VERIFIED_IMPLEMENTATION), protocol-level facts, sanity checks for world/block data.
- **Cannot support:** client rendering behavior; exact simulation internals; redstone update ordering (server implementations re-derive or approximate it, often incorrectly or differently).
- **License caution:** Nukkit/Cloudburst are GPL/LGPL — do not copy code into BREAD; reference behavior and data only. Apache-2.0 repos' data files may be inspected; copying data tables still requires provenance care (Mojang-origin data).

### T3.2 LiteLDev / LeviLamina (C++, Bedrock modding framework)

- https://github.com/LiteLDev (per directive; structure: LeviLamina + LeviLamina mods + symbols). Use case: locating where vanilla behaviors live for behavioral research — not a source of semantics. Verify availability before relying on it (not fetched this session).
- Evidence class: implementation archaeology — supports INFERRED findings only when combined with tests/experiments; never upgrade to VERIFIED on its own.

### T3.3 Other

- ProxyPass (MITM), Data endpoints: useful for packet-level facts only.
- Open-source Bedrock-adjacent renderers/engines (e.g. voxel engines in Rust): architecture reference only; not Bedrock evidence.

## Tier 4 — Community research & reverse engineering

- Use selectively: reproducible experiments, versioned observations, multiple-source confirmation. Record every claim with edition/version and a link.
- No community claim may be promoted to verified without (a) independent corroboration or (b) coverage by Tier 1.

## Evidence classes (binding)

`VERIFIED_OFFICIAL` · `VERIFIED_IMPLEMENTATION` · `COMMUNITY_DOCUMENTED` · `INFERRED` · `UNKNOWN`
Never silently upgrade INFERRED/UNKNOWN. Each behavioral claim in specs/tests must carry one of these plus source URL/path and date.

## Hard limits of this inventory

1. **No executable, no screenshots, no captured behavior exist for this project.** All visual/behavioral validation until a licensed device is available is specification- and asset-based.
2. Samples ≠ vanilla game in completeness or in semantics.
3. Every "VERIFIED_OFFICIAL" claim is only as good as the doc page it cites, for the version it names.
4. Cloudburst Data covers states/IDs, not timing or ordering.

## Maintenance

- This inventory is re-checked at each phase gate: versions, links, and licenses can drift. Add dated re-verification notes rather than editing history silently.
