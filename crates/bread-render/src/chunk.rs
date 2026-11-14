//! Section meshing: `bread-world` → renderer meshes.
//!
//! Pure transform, no GPU, no world mutation (the world is read, never
//! written). Output is split per material path (`opaque` / `cutout`) so the
//! frame loop draws with one pipeline each. Face culling is coverage-based:
//! a face on a cell boundary is dropped when the neighbor's geometry box
//! covers the face's full tangent area **and** the neighbor is fully
//! occluding. Interior faces (e.g. a slab's top) never cull.
//!
//! Face index order (matches `emit_box_faces`): 0=up(+Y), 1=down(-Y),
//! 2=north(-Z), 3=south(+Z), 4=east(+X), 5=west(-X).
//!
//! Vertices are in world-absolute coordinates; f32 is exact for |x| < 2^24
//! (documented in `docs/decisions/world-rendering.md`).

use std::time::{Duration, Instant};

use crate::Mesh;
use crate::mesh::{FaceUv, emit_box_faces};
use bread_core::grid::{BlockPos, SECTION_SIZE, SectionPos};
use bread_resources::BlockMaterial;
use bread_resources::{AtlasImage, BlockTable, GeometrySpec, Occlusion};
use bread_world::{StateId, StateRegistry, World};

/// Which material path a visual resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialKind {
    Opaque,
    Cutout,
}

/// A block resolved to renderable form (geometry, occlusion, material, UVs).
#[derive(Clone, Debug)]
pub struct BlockVisual {
    pub geometry: GeometrySpec,
    pub occlusion: Occlusion,
    pub material: MaterialKind,
    /// Face UVs in face order: up, down, north, south, east, west.
    pub face_tiles: [FaceUv; 6],
}

/// Registry × block table × atlas → per-state visuals.
///
/// Missing table entries resolve to `None` (never rendered, counted);
/// missing tile references substitute the atlas `missing` tile with a
/// warning. Nothing here is guessed silently: every fallback appends to
/// `warnings`.
pub struct BlockArt {
    visuals: Vec<Option<BlockVisual>>,
}

impl BlockArt {
    pub fn resolve(
        registry: &StateRegistry,
        table: &BlockTable,
        atlas: &AtlasImage,
        warnings: &mut Vec<String>,
    ) -> Self {
        let mut visuals = Vec::with_capacity(registry.len());
        for name in registry.names() {
            visuals.push(resolve_one(name, table, atlas, warnings));
        }
        Self { visuals }
    }

    pub fn visual(&self, id: StateId) -> Option<&BlockVisual> {
        self.visuals.get(id.0 as usize)?.as_ref()
    }

    /// Number of states that resolved (vs. `registry.len()`).
    pub fn resolved_count(&self) -> usize {
        self.visuals.iter().filter(|v| v.is_some()).count()
    }
}

fn resolve_one(
    name: &str,
    table: &BlockTable,
    atlas: &AtlasImage,
    warnings: &mut Vec<String>,
) -> Option<BlockVisual> {
    let def = table.get(name)?;
    let mut ctx = ResolveCtx {
        atlas,
        name,
        fallback_uv: atlas
            .tile_uv("missing")
            .map(|(u0, v0, u1, v1)| FaceUv { u0, v0, u1, v1 })
            .unwrap_or_else(|| {
                warnings.push(format!(
                    "block `{name}`: atlas has no `missing` tile; rendering as flat black"
                ));
                FaceUv {
                    u0: 0.0,
                    v0: 0.0,
                    u1: 0.0,
                    v1: 0.0,
                }
            }),
        warnings: Vec::new(),
    };

    let face_tiles = match def.textures.as_ref() {
        Some(textures) => resolve_face_map(textures, &mut ctx),
        None => {
            ctx.warnings.push(format!(
                "block `{name}` declares no textures; using `missing` tile"
            ));
            [ctx.fallback_uv; 6]
        }
    };
    warnings.append(&mut ctx.warnings);

    let material = match def.material {
        BlockMaterial::Opaque => MaterialKind::Opaque,
        BlockMaterial::Cutout => MaterialKind::Cutout,
        BlockMaterial::Translucent => {
            warnings.push(format!(
                "block `{name}` is translucent; rendering as cutout until Phase 5"
            ));
            MaterialKind::Cutout
        }
    };

    Some(BlockVisual {
        geometry: def.geometry.clone(),
        occlusion: def.occlusion,
        material,
        face_tiles,
    })
}

/// Per-block tile resolution state: atlas lookup with missing-tile
/// substitution collected into `warnings`.
struct ResolveCtx<'a> {
    atlas: &'a AtlasImage,
    name: &'a str,
    fallback_uv: FaceUv,
    warnings: Vec<String>,
}

impl ResolveCtx<'_> {
    fn resolve(&mut self, key: Option<&str>) -> FaceUv {
        match key.and_then(|k| self.atlas.tile_uv(k)) {
            Some((u0, v0, u1, v1)) => FaceUv { u0, v0, u1, v1 },
            None => {
                let missing = key.unwrap_or("<none>");
                self.warnings.push(format!(
                    "block `{}` references tile `{missing}`; substituting `missing`",
                    self.name
                ));
                self.fallback_uv
            }
        }
    }
}

fn resolve_face_map(
    textures: &bread_resources::TextureMapping,
    ctx: &mut ResolveCtx<'_>,
) -> [FaceUv; 6] {
    match textures {
        bread_resources::TextureMapping::Single(key) => {
            let uv = ctx.resolve(Some(key));
            [uv; 6]
        }
        bread_resources::TextureMapping::Faces(map) => {
            for key in map.keys() {
                if !matches!(
                    key.as_str(),
                    "up" | "down" | "side" | "north" | "south" | "east" | "west"
                ) {
                    ctx.warnings
                        .push(format!("block texture face `{key}` unknown — ignored"));
                }
            }
            let side = map.get("side").cloned();
            let pick = |k: &str| map.get(k).cloned().or_else(|| side.clone());
            let up = pick("up");
            let down = pick("down");
            let north = pick("north");
            let south = pick("south");
            let east = pick("east");
            let west = pick("west");
            [
                ctx.resolve(up.as_deref()),
                ctx.resolve(down.as_deref()),
                ctx.resolve(north.as_deref()),
                ctx.resolve(south.as_deref()),
                ctx.resolve(east.as_deref()),
                ctx.resolve(west.as_deref()),
            ]
        }
    }
}

/// One section's mesh split by material path (both always present; may be empty).
pub struct SectionMeshes {
    pub opaque: Mesh,
    pub cutout: Mesh,
}

/// Section meshing statistics.
#[derive(Clone, Copy, Debug, Default)]
pub struct MeshBuildStats {
    pub faces_emitted: u32,
    pub faces_culled: u32,
    pub vertices: u32,
    pub indices: u32,
    pub elapsed: Duration,
}

const NEIGHBOR: [(i32, i32, i32); 6] = [
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (1, 0, 0),
    (-1, 0, 0),
];

/// True when our face lies on a cell boundary in the normal axis (interior
/// faces never cull).
fn on_cell_boundary(our: &GeometrySpec, face: usize) -> bool {
    match our {
        GeometrySpec::Cube => true,
        GeometrySpec::Box { min, max } => match face {
            0 => max[1] >= 16.0,
            1 => min[1] <= 0.0,
            2 => min[2] <= 0.0,
            3 => max[2] >= 16.0,
            4 => max[0] >= 16.0,
            5 => min[0] <= 0.0,
            _ => unreachable!(),
        },
    }
}

/// True when the neighbor's geometry covers the full tangent area of our face.
fn neighbor_covers(neighbor: &GeometrySpec, face: usize) -> bool {
    match neighbor {
        GeometrySpec::Cube => true,
        GeometrySpec::Box { min, max } => match face {
            0 | 1 => min[0] <= 0.0 && max[0] >= 16.0 && min[2] <= 0.0 && max[2] >= 16.0,
            2 | 3 => min[0] <= 0.0 && max[0] >= 16.0 && min[1] <= 0.0 && max[1] >= 16.0,
            4 | 5 => min[2] <= 0.0 && max[2] >= 16.0 && min[1] <= 0.0 && max[1] >= 16.0,
            _ => unreachable!(),
        },
    }
}

fn face_culled(neighbor: Option<&BlockVisual>, face: usize) -> bool {
    let Some(v) = neighbor else { return false };
    v.occlusion == Occlusion::Full && neighbor_covers(&v.geometry, face)
}

fn cell_origin(section: SectionPos, x: usize, y: usize, z: usize) -> [f32; 3] {
    [
        (section.x * SECTION_SIZE + x as i32) as f32,
        (section.y * SECTION_SIZE + y as i32) as f32,
        (section.z * SECTION_SIZE + z as i32) as f32,
    ]
}

/// Mesh one section.
pub fn mesh_section(
    world: &World,
    section: SectionPos,
    art: &BlockArt,
) -> (SectionMeshes, MeshBuildStats) {
    let start = Instant::now();
    let mut stats = MeshBuildStats::default();
    let mut opaque = Mesh::new();
    let mut cutout = Mesh::new();

    for y in 0..SECTION_SIZE as usize {
        for x in 0..SECTION_SIZE as usize {
            for z in 0..SECTION_SIZE as usize {
                let pos = BlockPos::new(
                    section.x * SECTION_SIZE + x as i32,
                    section.y * SECTION_SIZE + y as i32,
                    section.z * SECTION_SIZE + z as i32,
                );
                let state = world.get_block(pos);
                let Some(visual) = art.visual(state) else {
                    continue; // air or unregistered state
                };

                let (min, max) = match &visual.geometry {
                    GeometrySpec::Cube => ([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
                    GeometrySpec::Box { min, max } => {
                        ([min[0], min[1], min[2]], [max[0], max[1], max[2]])
                    }
                };
                let min = [min[0] / 16.0, min[1] / 16.0, min[2] / 16.0];
                let max = [max[0] / 16.0, max[1] / 16.0, max[2] / 16.0];
                let origin = cell_origin(section, x, y, z);

                let mut cull = [false; 6];
                for (face, (dx, dy, dz)) in NEIGHBOR.iter().enumerate() {
                    if !on_cell_boundary(&visual.geometry, face) {
                        continue;
                    }
                    let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    let neighbor_state = world.get_block(neighbor_pos);
                    let neighbor_visual = art.visual(neighbor_state);
                    if face_culled(neighbor_visual, face) {
                        cull[face] = true;
                    }
                }

                let mesh = if visual.material == MaterialKind::Opaque {
                    &mut opaque
                } else {
                    &mut cutout
                };
                let faces_before = mesh.indices.len();
                emit_box_faces(mesh, min, max, origin, &visual.face_tiles, &cull);
                stats.faces_emitted += ((mesh.indices.len() - faces_before) / 6) as u32;
                stats.faces_culled += cull.iter().filter(|&&c| c).count() as u32;
            }
        }
    }

    stats.vertices = (opaque.vertices.len() + cutout.vertices.len()) as u32;
    stats.indices = (opaque.indices.len() + cutout.indices.len()) as u32;
    stats.elapsed = start.elapsed();
    (SectionMeshes { opaque, cutout }, stats)
}

/// Cached section meshes with incremental rebuild support.
///
/// `notify_changed(block_pos)` marks the containing section dirty, plus the
/// neighbor sections when the block sits on a section boundary (its face may
/// have been culled there). `mesh_dirty` rebuilds only dirty sections.
/// First build meshes everything.
#[derive(Default)]
pub struct SectionMesher {
    dirty: Vec<SectionPos>,
    known_dirty: std::collections::HashSet<SectionPos>,
}

impl SectionMesher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark a block change's affected sections dirty.
    pub fn notify_changed(&mut self, pos: BlockPos) {
        let (sx, sy, sz) = (
            pos.x.div_euclid(SECTION_SIZE),
            pos.y.div_euclid(SECTION_SIZE),
            pos.z.div_euclid(SECTION_SIZE),
        );
        let mut add = |x: i32, y: i32, z: i32| {
            let s = SectionPos::new(x, y, z);
            if self.known_dirty.insert(s) {
                self.dirty.push(s);
            }
        };
        add(sx, sy, sz);
        // Edge-adjacent sections may have been culling against this cell.
        let lx = pos.x.rem_euclid(SECTION_SIZE);
        let ly = pos.y.rem_euclid(SECTION_SIZE);
        let lz = pos.z.rem_euclid(SECTION_SIZE);
        if lx == 0 {
            add(sx - 1, sy, sz);
        }
        if lx == SECTION_SIZE - 1 {
            add(sx + 1, sy, sz);
        }
        if ly == 0 {
            add(sx, sy - 1, sz);
        }
        if ly == SECTION_SIZE - 1 {
            add(sx, sy + 1, sz);
        }
        if lz == 0 {
            add(sx, sy, sz - 1);
        }
        if lz == SECTION_SIZE - 1 {
            add(sx, sy, sz + 1);
        }
    }

    /// Rebuild all dirty sections; returns (section, meshes, stats).
    pub fn mesh_dirty(
        &mut self,
        world: &World,
        art: &BlockArt,
    ) -> Vec<(SectionPos, SectionMeshes, MeshBuildStats)> {
        let dirty = std::mem::take(&mut self.dirty);
        self.known_dirty.clear();
        dirty
            .into_iter()
            .map(|section| {
                let (meshes, stats) = mesh_section(world, section, art);
                (section, meshes, stats)
            })
            .collect()
    }

    /// Mark every known section dirty (e.g. after a bulk world load).
    pub fn mark_all_dirty(&mut self, sections: impl IntoIterator<Item = SectionPos>) {
        for s in sections {
            if self.known_dirty.insert(s) {
                self.dirty.push(s);
            }
        }
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_resources::BlockTable;

    const FIXTURE_TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_bottom" },
            "bread:glass": { "geometry": "cube", "occlusion": "none", "material": "opaque", "textures": "missing_texture" },
            "bread:slab": { "geometry": { "box": { "min": [0, 0, 0], "max": [16, 8, 16] } }, "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:grass": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" } }
        }
    }"#;

    fn fixture_art(atlas: &AtlasImage, registry: &StateRegistry) -> BlockArt {
        let table = BlockTable::from_str(FIXTURE_TABLE, "t.json").unwrap();
        let mut warnings = Vec::new();
        BlockArt::resolve(registry, &table, atlas, &mut warnings)
    }

    fn fixture_atlas() -> AtlasImage {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "bread-chunk-test-{}-{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, color) in [
            ("face_top", [34, 160, 74, 255]),
            ("face_side", [96, 66, 38, 255]),
            ("face_bottom", [58, 58, 60, 255]),
            ("missing_texture", [200, 0, 200, 255]),
        ] {
            let img = image::RgbaImage::from_pixel(16, 16, image::Rgba(color));
            img.save(dir.join(format!("{name}.png"))).unwrap();
        }
        let desc_json = r#"{ "texture_name": "atlas.fixtures", "texture_data": {
                "face_top": { "textures": "face_top" },
                "face_side": { "textures": "face_side" },
                "face_bottom": { "textures": "face_bottom" },
                "missing": { "textures": "missing_texture" }
            } }"#;
        let desc = bread_resources::TextureAtlas::from_str(desc_json, "t.json").unwrap();
        let atlas = bread_resources::build_atlas(
            &desc,
            &dir,
            bread_resources::AtlasOptions {
                padding: 1,
                max_size: 64,
                mip_levels: 1,
            },
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        atlas
    }

    fn test_registry() -> StateRegistry {
        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("bread:stone").unwrap();
        registry.register("bread:glass").unwrap();
        registry.register("bread:slab").unwrap();
        registry.register("bread:grass").unwrap();
        registry
    }

    fn world_with(registry: &StateRegistry, set: &[(i32, i32, i32, &str)]) -> World {
        let mut world = World::new(StateId(0));
        for &(x, y, z, name) in set {
            let id = registry.find(name).unwrap();
            world.set_block(BlockPos::new(x, y, z), id).unwrap();
        }
        world
    }

    #[test]
    fn empty_section_produces_empty_meshes() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = World::new(StateId(0));
        let (meshes, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        assert_eq!(meshes.opaque.index_count() + meshes.cutout.index_count(), 0);
        assert_eq!(stats.faces_emitted, 0);
    }

    #[test]
    fn isolated_cube_emits_six_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:stone")]);
        let (meshes, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        assert_eq!(stats.faces_emitted, 6);
        assert_eq!(meshes.opaque.vertex_count(), 24);
        assert_eq!(meshes.opaque.index_count(), 36);
        assert_eq!(meshes.cutout.index_count(), 0);
    }

    #[test]
    fn adjacent_full_cubes_cull_shared_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:stone"), (1, 0, 0, "bread:stone")],
        );
        let (meshes, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        assert_eq!(
            stats.faces_emitted, 10,
            "two adjacent cubes share one hidden face pair"
        );
        assert_eq!(stats.faces_culled, 2);
        assert_eq!(meshes.opaque.index_count(), 60);
    }

    #[test]
    fn glass_never_culls() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:stone"), (1, 0, 0, "bread:glass")],
        );
        let (_, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        assert_eq!(
            stats.faces_emitted, 11,
            "stone's face toward glass renders; glass face into stone is hidden"
        );
        assert_eq!(
            stats.faces_culled, 1,
            "only the glass-side face into the full stone cube culls"
        );
    }

    #[test]
    fn slab_is_half_height_and_occludes_nothing() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:slab"), (0, 1, 0, "bread:stone")],
        );
        let (_meshes, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        assert_eq!(
            stats.faces_emitted, 12,
            "slab (6 faces) + stone above (6 faces; slab occludes nothing)"
        );

        // Slab-only AABB: half a unit tall.
        let slab_world = world_with(&registry, &[(0, 0, 0, "bread:slab")]);
        let (slab_meshes, _) = mesh_section(&slab_world, SectionPos::new(0, 0, 0), &art);
        let aabb = slab_meshes.opaque.aabb().unwrap();
        assert!(
            aabb.max.y <= 0.5 + 1e-6,
            "slab occupies half a unit, got max.y={}",
            aabb.max.y
        );
    }

    #[test]
    fn section_boundary_culls_across_sections() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        // Block at the far +X edge of section (0,0,0), and one at the start of section (1,0,0).
        let world = world_with(
            &registry,
            &[(15, 0, 0, "bread:stone"), (16, 0, 0, "bread:stone")],
        );
        let (_, s0) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        let (_, s1) = mesh_section(&world, SectionPos::new(1, 0, 0), &art);
        // Section 0's east face is culled by section 1's block; section 1's west face likewise.
        assert_eq!(s0.faces_culled, 1);
        assert_eq!(s1.faces_culled, 1);
    }

    #[test]
    fn grass_face_textures_map_to_their_tiles() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:grass")]);
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art);
        let top_uv = atlas.tile_uv("face_top").unwrap();
        // Top face verts are the first four (up face emitted first).
        for v in &meshes.opaque.vertices[..4] {
            assert!(v.uv[0] >= top_uv.0 && v.uv[0] <= top_uv.2, "u in tile rect");
            assert!(v.uv[1] >= top_uv.1 && v.uv[1] <= top_uv.3, "v in tile rect");
        }
    }

    #[test]
    fn notify_changed_marks_neighbors_at_edges() {
        let mut mesher = SectionMesher::new();
        mesher.notify_changed(BlockPos::new(3, 3, 3)); // interior of section 0
        assert_eq!(
            mesher.dirty_count(),
            1,
            "interior block dirties only its own section"
        );
        mesher.notify_changed(BlockPos::new(15, 5, 3)); // east edge of section 0
        assert_eq!(
            mesher.dirty_count(),
            2,
            "edge block dirties the neighbor section too"
        );
    }

    #[test]
    fn mesh_dirty_rebuilds_only_marked_sections() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut mesher = SectionMesher::new();
        let world = world_with(
            &registry,
            &[(3, 3, 3, "bread:stone"), (20, 0, 0, "bread:stone")],
        );
        mesher.notify_changed(BlockPos::new(3, 3, 3));
        let rebuilt = mesher.mesh_dirty(&world, &art);
        assert_eq!(rebuilt.len(), 1, "only the dirty section was meshed");
        assert_eq!(rebuilt[0].2.faces_emitted, 6);
    }
}
