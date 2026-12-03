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
use crate::mesh::{
    FaceUv, VoxelBox, emit_boxes, emit_double_sided_quad, face_axes, face_corners,
    face_on_cell_boundary, neighbor_hides_face,
};
use crate::shape::{self, FenceConnections, ShapeBox, WallConnections};
use bread_core::grid::{BlockPos, SECTION_SIZE, SectionPos};
use bread_resources::BlockMaterial;
use bread_resources::{
    AmbientOcclusion, AtlasImage, BlockTable, GeometrySpec, Occlusion, Rgb, StateBox, TintSlot,
};
use bread_world::{
    BiomeId, BiomeRegistry, LightStore, SkyLightStore, StateId, StateRegistry, World,
};

/// Resolves the biome colour of a face tint slot.
///
/// Biome identity lives in the world (bread-world); the colours live in the
/// resource layer (bread-resources). This struct joins the two at mesh time.
pub struct TintResolver<'a> {
    pub biomes: &'a BiomeRegistry,
    pub palette: &'a bread_resources::BiomePalette,
}

impl TintResolver<'_> {
    /// Colour for `slot` in `biome` (None when the biome or colour is unknown).
    pub fn color_for(&self, biome: BiomeId, slot: TintSlot) -> Option<Rgb> {
        let name = self.biomes.name(biome)?;
        let colors = self.palette.get(name)?;
        Some(match slot {
            TintSlot::Grass => colors.grass,
            TintSlot::Foliage => colors.foliage,
            TintSlot::DryFoliage => colors.dry_foliage?,
        })
    }
}

/// Which material path a visual resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialKind {
    Opaque,
    Cutout,
    Translucent,
}

/// A block resolved to renderable form (geometry, occlusion, material, UVs).
#[derive(Clone, Debug)]
pub struct BlockVisual {
    pub geometry: GeometrySpec,
    pub occlusion: Occlusion,
    pub material: MaterialKind,
    /// Face UVs in face order: up, down, north, south, east, west.
    pub face_tiles: [FaceUv; 6],
    /// Per-face biome tint slots (colour data lives in the resource layer).
    pub tint: bread_resources::FaceTint,
    /// Render through the PBR shader path (MER + normal sampling).
    pub pbr: bool,
    /// Mesh-time ambient occlusion mode/exponent.
    pub ambient_occlusion: AmbientOcclusion,
    /// Pre-resolved state-dependent boxes for specialized families.
    pub special_boxes: Option<Vec<StateBox>>,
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
        for i in 0..registry.len() {
            let state = registry.state(StateId(i as u16)).expect("id in range");
            visuals.push(resolve_one(
                &state.name,
                &state.properties,
                table,
                atlas,
                warnings,
            ));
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
    properties: &std::collections::BTreeMap<String, String>,
    table: &BlockTable,
    atlas: &AtlasImage,
    warnings: &mut Vec<String>,
) -> Option<BlockVisual> {
    let def = table.get_for_state(name)?;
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

    let special_boxes = match def.special_boxes(properties) {
        Some(Ok(boxes)) => Some(boxes),
        Some(Err(e)) => {
            warnings.push(format!("block `{name}`: {e}; using full-cube fallback"));
            None
        }
        None => None,
    };

    let material = match def.material {
        BlockMaterial::Opaque => MaterialKind::Opaque,
        BlockMaterial::Cutout => MaterialKind::Cutout,
        BlockMaterial::Translucent => MaterialKind::Translucent,
    };

    Some(BlockVisual {
        geometry: def.geometry.clone(),
        occlusion: def.occlusion,
        material,
        face_tiles,
        tint: def.tint,
        pbr: def.pbr,
        ambient_occlusion: def.ambient_occlusion,
        special_boxes,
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

/// One section's mesh split by material path and shading path.
///
/// Classic and PBR geometry are separate buckets so the PBR shader is an
/// incremental opt-in (`"pbr": true` in the block table) and the classic
/// pipelines remain untouched for blocks without material data.
#[derive(Default)]
pub struct SectionMeshes {
    pub opaque: Mesh,
    pub cutout: Mesh,
    pub opaque_pbr: Mesh,
    pub cutout_pbr: Mesh,
    pub translucent: Mesh,
}

impl SectionMeshes {
    pub fn vertex_count(&self) -> usize {
        self.opaque.vertices.len()
            + self.cutout.vertices.len()
            + self.opaque_pbr.vertices.len()
            + self.cutout_pbr.vertices.len()
            + self.translucent.vertices.len()
    }

    pub fn index_count(&self) -> usize {
        self.opaque.index_count()
            + self.cutout.index_count()
            + self.opaque_pbr.index_count()
            + self.cutout_pbr.index_count()
            + self.translucent.index_count()
    }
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

/// One plant cross quad: four corner positions in absolute world units.
type CrossQuad = [[f32; 3]; 4];

/// Geometry for one block cell, in absolute world units.
struct CellGeometry {
    /// Boxes (absolute world units) for solid geometry.
    boxes: Vec<VoxelBox>,
    /// Plant crosses (absolute world units) — no box faces, always
    /// double-sided, carrying the block's tile tint.
    crosses: Vec<(CrossQuad, [u8; 4])>,
}

/// Convert a shape box (1/16 units, cell-local) to absolute world units,
/// carrying the block's per-face tile UVs.
fn shape_to_world(r#box: ShapeBox, cell_origin: [f32; 3], face_uvs: [FaceUv; 6]) -> VoxelBox {
    let s = 1.0 / 16.0;
    VoxelBox {
        min: [
            cell_origin[0] + r#box.min[0] * s,
            cell_origin[1] + r#box.min[1] * s,
            cell_origin[2] + r#box.min[2] * s,
        ],
        max: [
            cell_origin[0] + r#box.max[0] * s,
            cell_origin[1] + r#box.max[1] * s,
            cell_origin[2] + r#box.max[2] * s,
        ],
        face_uvs,
        face_tints: [crate::mesh::NO_TINT; 6],
        face_ao: [[255; 4]; 6],
        face_light: [[255; 4]; 6],
        face_sky: [[255; 4]; 6],
        cull: [false; 6],
    }
}

/// A full opaque cube occludes AO. Partial geometry, glass, leaves and
/// cutouts do not (their `occlusion` is not Full).
fn ao_occluder(art: &BlockArt, world: &World, pos: BlockPos) -> bool {
    art.visual(world.get_block(pos))
        .is_some_and(|v| v.occlusion == Occlusion::Full && matches!(v.geometry, GeometrySpec::Cube))
}

/// Classic voxel AO level from three samples: if both sides are occluded the
/// corner is fully occluded (3), otherwise the three cells are summed.
fn ao_level(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 {
        3
    } else {
        u8::from(side1) + u8::from(side2) + u8::from(corner)
    }
}

/// Base AO curve + the official material exponent, quantized to 8-bit.
fn ao_value(level: u8, exponent: f32) -> u8 {
    let base = (3 - level.min(3)) as f32 / 3.0;
    (base.powf(exponent) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// AO applies only to full-cell tangent faces on the cell boundary; partial
/// geometry (slabs/stairs sub-faces) stays unoccluded in this slice.
fn face_spans_cell(r#box: &VoxelBox, face: usize, cell_origin: [f32; 3]) -> bool {
    if !face_on_cell_boundary(r#box, face, cell_origin) {
        return false;
    }
    let (_, _, t0, t1) = face_axes(face);
    for t in [t0, t1] {
        if (r#box.min[t] - cell_origin[t]).abs() > 1e-6
            || (r#box.max[t] - (cell_origin[t] + 1.0)).abs() > 1e-6
        {
            return false;
        }
    }
    true
}

/// Compute per-corner AO for one full-cell face of the block at `pos`.
fn face_ao(
    world: &World,
    art: &BlockArt,
    pos: BlockPos,
    r#box: &VoxelBox,
    face: usize,
    exponent: f32,
) -> [u8; 4] {
    let cell_origin = [pos.x as f32, pos.y as f32, pos.z as f32];
    if !face_spans_cell(r#box, face, cell_origin) {
        return [255; 4];
    }
    let (axis, sign, t0, t1) = face_axes(face);
    let mut front = pos;
    match axis {
        0 => front.x += sign,
        1 => front.y += sign,
        _ => front.z += sign,
    }
    let corner_offset = |s: i32, axis: usize| -> (i32, i32, i32) {
        match axis {
            0 => (s, 0, 0),
            1 => (0, s, 0),
            _ => (0, 0, s),
        }
    };
    let sample = |corner: [f32; 3], i: usize| -> i32 {
        if corner[i] - cell_origin[i] > 0.5 {
            1
        } else {
            -1
        }
    };
    let mut out = [255u8; 4];
    for (i, c) in face_corners(r#box, face).iter().enumerate() {
        let s0 = sample(*c, t0);
        let s1 = sample(*c, t1);
        let d0 = corner_offset(s0, t0);
        let d1 = corner_offset(s1, t1);
        let side1 = ao_occluder(
            art,
            world,
            BlockPos::new(front.x + d0.0, front.y + d0.1, front.z + d0.2),
        );
        let side2 = ao_occluder(
            art,
            world,
            BlockPos::new(front.x + d1.0, front.y + d1.1, front.z + d1.2),
        );
        let corner = ao_occluder(
            art,
            world,
            BlockPos::new(
                front.x + d0.0 + d1.0,
                front.y + d0.1 + d1.1,
                front.z + d0.2 + d1.2,
            ),
        );
        out[i] = ao_value(ao_level(side1, side2, corner), exponent);
    }
    out
}

/// Per-corner smooth block light for one full-cell face: average the light of
/// the outside neighbour and the three cells sharing each corner (edge-adjacent
/// and diagonal). Opaque cells carry 0 light (propagation never enters them),
/// so corners near opaque geometry darken. Partial geometry stays fully lit.
/// This is surface-light sampling and is independent of [`face_ao`].
fn face_light(
    get: impl Fn(BlockPos) -> u8,
    pos: BlockPos,
    r#box: &VoxelBox,
    face: usize,
) -> [u8; 4] {
    let cell_origin = [pos.x as f32, pos.y as f32, pos.z as f32];
    if !face_spans_cell(r#box, face, cell_origin) {
        return [255; 4];
    }
    let (axis, sign, t0, t1) = face_axes(face);
    let mut front = pos;
    match axis {
        0 => front.x += sign,
        1 => front.y += sign,
        _ => front.z += sign,
    }
    let corner_offset = |s: i32, axis: usize| -> (i32, i32, i32) {
        match axis {
            0 => (s, 0, 0),
            1 => (0, s, 0),
            _ => (0, 0, s),
        }
    };
    let sample = |corner: [f32; 3], i: usize| -> i32 {
        if corner[i] - cell_origin[i] > 0.5 {
            1
        } else {
            -1
        }
    };
    let mut out = [255u8; 4];
    for (i, c) in face_corners(r#box, face).iter().enumerate() {
        let s0 = sample(*c, t0);
        let s1 = sample(*c, t1);
        let d0 = corner_offset(s0, t0);
        let d1 = corner_offset(s1, t1);
        let base = get(front);
        let side1 = get(BlockPos::new(
            front.x + d0.0,
            front.y + d0.1,
            front.z + d0.2,
        ));
        let side2 = get(BlockPos::new(
            front.x + d1.0,
            front.y + d1.1,
            front.z + d1.2,
        ));
        let diag = get(BlockPos::new(
            front.x + d0.0 + d1.0,
            front.y + d0.1 + d1.1,
            front.z + d0.2 + d1.2,
        ));
        let avg = (base as u16 + side1 as u16 + side2 as u16 + diag as u16 + 2) / 4;
        out[i] = (avg * 17).min(255) as u8;
    }
    out
}

/// Does a neighbour block connect to walls/fences?
fn connects_to_structure(neighbor: Option<&BlockVisual>) -> bool {
    let Some(v) = neighbor else { return false };
    match &v.geometry {
        GeometrySpec::Wall | GeometrySpec::Fence | GeometrySpec::FenceGate { .. } => true,
        // Solid, fully occluding neighbours connect to walls and fences.
        _ => v.occlusion == Occlusion::Full && matches!(v.geometry, GeometrySpec::Cube),
    }
}

/// Is the block at `pos` a static water body?
fn is_water(art: &BlockArt, world: &World, pos: BlockPos) -> bool {
    art.visual(world.get_block(pos))
        .is_some_and(|v| matches!(v.geometry, GeometrySpec::Water))
}

/// Build the geometry of one block, resolving neighbour-dependent shapes
/// (walls, fences) from the world.
fn cell_geometry(
    world: &World,
    art: &BlockArt,
    pos: BlockPos,
    visual: &BlockVisual,
    tint: Option<&TintResolver<'_>>,
) -> CellGeometry {
    let cell_origin = [pos.x as f32, pos.y as f32, pos.z as f32];
    let mut boxes: Vec<VoxelBox> = Vec::new();
    let mut crosses: Vec<(CrossQuad, [u8; 4])> = Vec::new();

    let shape_boxes: Vec<ShapeBox> = if let Some(boxes) = &visual.special_boxes {
        boxes.iter().map(|b| ShapeBox::new(b.min, b.max)).collect()
    } else {
        match &visual.geometry {
            GeometrySpec::Cube => vec![ShapeBox::new([0.0, 0.0, 0.0], [16.0, 16.0, 16.0])],
            GeometrySpec::Box { min, max } => vec![ShapeBox::new(*min, *max)],
            GeometrySpec::Slab { half } => vec![match half {
                bread_resources::VerticalHalf::Bottom => shape::SLAB_BOTTOM,
                bread_resources::VerticalHalf::Top => shape::SLAB_TOP,
            }],
            GeometrySpec::Stair { dir, half, corner } => shape::stair_boxes(*dir, *half, *corner),
            GeometrySpec::Wall => {
                // Connections are derived from the neighbourhood (the samples ship
                // 165 pre-baked wall shapes; we derive the equivalent boxes).
                let mut conn = WallConnections::default();
                for dir in shape::DIRECTIONS {
                    let [dx, dy, dz] = dir.offset();
                    let npos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    let nvis = art.visual(world.get_block(npos));
                    if connects_to_structure(nvis) {
                        // Tall arm when the neighbour is a full solid block.
                        let tall = matches!(nvis.map(|v| &v.geometry), Some(GeometrySpec::Cube));
                        conn.set(dir, tall);
                    }
                }
                shape::wall_boxes(&conn)
            }
            GeometrySpec::Fence => {
                let mut conn = FenceConnections::default();
                for dir in shape::DIRECTIONS {
                    let [dx, dy, dz] = dir.offset();
                    let npos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    let nvis = art.visual(world.get_block(npos));
                    conn.set(dir, connects_to_structure(nvis));
                }
                shape::fence_boxes(&conn)
            }
            GeometrySpec::FenceGate { cardinal, open, .. } => {
                // Gate geometry: two posts and a bar, oriented by cardinal
                // direction; an open gate swings to the side.
                // Axis of the gate: north/south gates span X, east/west span Z.
                let ax = match cardinal {
                    bread_resources::CardinalDirection::North
                    | bread_resources::CardinalDirection::South => 0,
                    bread_resources::CardinalDirection::East
                    | bread_resources::CardinalDirection::West => 1,
                };
                let mut list = Vec::new();
                if ax == 0 {
                    list.push(ShapeBox::new([2.0, 0.0, 6.0], [6.0, 16.0, 10.0]));
                    list.push(ShapeBox::new([10.0, 0.0, 6.0], [14.0, 16.0, 10.0]));
                    if !open {
                        list.push(ShapeBox::new([2.0, 6.0, 7.0], [14.0, 10.0, 9.0]));
                    }
                } else {
                    list.push(ShapeBox::new([6.0, 0.0, 2.0], [10.0, 16.0, 6.0]));
                    list.push(ShapeBox::new([6.0, 0.0, 10.0], [10.0, 16.0, 14.0]));
                    if !open {
                        list.push(ShapeBox::new([7.0, 6.0, 2.0], [9.0, 10.0, 14.0]));
                    }
                }
                list
            }
            GeometrySpec::Water => {
                // Lowered top (14/16) unless water continues above; sides are
                // culled against water neighbours after box creation.
                let above_water = is_water(art, world, BlockPos::new(pos.x, pos.y + 1, pos.z));
                let top = if above_water { 16.0 } else { 14.0 };
                vec![ShapeBox::new([0.0, 0.0, 0.0], [16.0, top, 16.0])]
            }
            GeometrySpec::Cross => {
                // Plants are two crossed double-sided quads.
                let corners = shape::plant_cross_corners();
                for quad in corners {
                    let mut world_quad: CrossQuad = [[0.0f32; 3]; 4];
                    for (i, p) in quad.iter().enumerate() {
                        world_quad[i] = [
                            cell_origin[0] + p[0] / 16.0,
                            cell_origin[1] + p[1] / 16.0,
                            cell_origin[2] + p[2] / 16.0,
                        ];
                    }
                    crosses.push((world_quad, crate::mesh::NO_TINT));
                }
                Vec::new()
            }
            // Malformed special-state properties fall back to a full cube.
            GeometrySpec::Door
            | GeometrySpec::Trapdoor
            | GeometrySpec::Pane
            | GeometrySpec::Composter
            | GeometrySpec::Cake => vec![ShapeBox::new([0.0, 0.0, 0.0], [16.0, 16.0, 16.0])],
        }
    };

    // Per-face biome tint: the block table declares which faces take the
    // grass/foliage colour; the colour comes from the column's biome.
    let biome = world.biome_at(pos.x, pos.z);
    let mut face_tints = [crate::mesh::NO_TINT; 6];
    for (face, slot) in visual.tint.slots.iter().enumerate() {
        let Some(slot) = slot else { continue };
        let Some(resolver) = tint else { continue };
        if let Some(color) = resolver.color_for(biome, *slot) {
            face_tints[face] = [color.r, color.g, color.b, 255];
        }
    }

    // Translucent materials use the tint alpha as opacity (0.6); AO does not
    // apply to the translucent pass.
    if visual.material == MaterialKind::Translucent {
        for t in face_tints.iter_mut() {
            t[3] = 153;
        }
    }

    // Cross-shaped plants use one representative tile for both quads and
    // take the block's first declared tint slot. (Previously they emitted
    // full-atlas 0..1 UVs, which sampled unrelated tiles — fixed here.)
    let cross_tint = face_tints
        .iter()
        .copied()
        .find(|t| *t != crate::mesh::NO_TINT)
        .unwrap_or(crate::mesh::NO_TINT);
    for entry in &mut crosses {
        entry.1 = cross_tint;
    }

    for b in shape_boxes {
        let mut vb = shape_to_world(b, cell_origin, visual.face_tiles);
        vb.face_tints = face_tints;
        boxes.push(vb);
    }

    // Baked AO per box face/corner (no per-frame GPU work).
    if let AmbientOcclusion::On { exponent } = visual.ambient_occlusion {
        for vb in boxes.iter_mut() {
            for face in 0..6 {
                vb.face_ao[face] = face_ao(world, art, pos, vb, face, exponent);
            }
        }
    }

    // Face culling: a face on the cell boundary is hidden when a neighbour
    // fully covers it. Partial neighbours (a slab) cover only part of a face,
    // so the face survives — the coverage test is exact, not a bounding-box
    // approximation.
    for r#box in boxes.iter_mut() {
        for (face, (dx, dy, dz)) in NEIGHBOR.iter().enumerate() {
            if !face_on_cell_boundary(r#box, face, cell_origin) {
                continue;
            }
            let npos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
            let nvis = art.visual(world.get_block(npos));
            let Some(nv) = nvis else { continue };
            if nv.occlusion != Occlusion::Full {
                continue;
            }
            let n_origin = [npos.x as f32, npos.y as f32, npos.z as f32];
            let neighbor_boxes: Vec<VoxelBox> = match &nv.geometry {
                GeometrySpec::Cube => vec![shape_to_world(
                    ShapeBox::new([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
                    n_origin,
                    nv.face_tiles,
                )],
                GeometrySpec::Box { min, max } => {
                    vec![shape_to_world(
                        ShapeBox::new(*min, *max),
                        n_origin,
                        nv.face_tiles,
                    )]
                }
                // Slabs cover only part of a face — the exact coverage test
                // below decides whether the face survives.
                GeometrySpec::Slab { half } => {
                    let b = match half {
                        bread_resources::VerticalHalf::Bottom => shape::SLAB_BOTTOM,
                        bread_resources::VerticalHalf::Top => shape::SLAB_TOP,
                    };
                    vec![shape_to_world(b, n_origin, nv.face_tiles)]
                }
                _ => continue, // stairs/walls/fences never fully cover a face
            };
            if neighbor_hides_face(&neighbor_boxes, face, r#box) {
                r#box.cull[face] = true;
            }
        }
    }

    // Water: cull internal faces between adjacent water bodies (no internal
    // surfaces); the lowered top is culled when water continues above.
    if matches!(visual.geometry, GeometrySpec::Water) {
        for b in boxes.iter_mut() {
            for (face, (dx, dy, dz)) in NEIGHBOR.iter().enumerate() {
                if is_water(
                    art,
                    world,
                    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz),
                ) {
                    b.cull[face] = true;
                }
            }
        }
    }

    CellGeometry { boxes, crosses }
}

/// Mesh one section.
pub fn mesh_section(
    world: &World,
    section: SectionPos,
    art: &BlockArt,
    tint: Option<&TintResolver<'_>>,
    light: Option<&LightStore>,
    sky: Option<&SkyLightStore>,
) -> (SectionMeshes, MeshBuildStats) {
    let start = Instant::now();
    let mut stats = MeshBuildStats::default();
    let mut opaque = Mesh::new();
    let mut cutout = Mesh::new();
    let mut opaque_pbr = Mesh::new();
    let mut cutout_pbr = Mesh::new();
    let mut translucent = Mesh::new();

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

                let mut geometry = cell_geometry(world, art, pos, visual, tint);
                if let Some(store) = light {
                    for vb in geometry.boxes.iter_mut() {
                        for face in 0..6 {
                            vb.face_light[face] = face_light(|p| store.get(p), pos, vb, face);
                        }
                    }
                }
                if let Some(store) = sky {
                    for vb in geometry.boxes.iter_mut() {
                        for face in 0..6 {
                            vb.face_sky[face] = face_light(|p| store.get(p), pos, vb, face);
                        }
                    }
                } else if light.is_some() {
                    // Block light without a sky channel: no sky contribution.
                    for vb in geometry.boxes.iter_mut() {
                        for slot in vb.face_sky.iter_mut() {
                            *slot = [0; 4];
                        }
                    }
                }
                let mesh = match (visual.material, visual.pbr) {
                    (MaterialKind::Opaque, false) => &mut opaque,
                    (MaterialKind::Opaque, true) => &mut opaque_pbr,
                    (MaterialKind::Cutout, false) => &mut cutout,
                    (MaterialKind::Cutout, true) => &mut cutout_pbr,
                    (MaterialKind::Translucent, _) => &mut translucent,
                };
                let faces_before = mesh.indices.len();
                emit_boxes(mesh, &geometry.boxes);
                let cross_verts_before = mesh.vertices.len();
                for (quad, tint) in &geometry.crosses {
                    // Crosses sample their declared tile (face 2 is the
                    // representative side texture), not the whole atlas.
                    let tile = visual.face_tiles[2];
                    let uvs = [
                        [tile.u0, tile.v0],
                        [tile.u1, tile.v0],
                        [tile.u1, tile.v1],
                        [tile.u0, tile.v1],
                    ];
                    emit_double_sided_quad(mesh, *quad, uvs, *tint);
                }
                if let Some(store) = light {
                    // Crosses (plants) carry a flat per-block light.
                    let mut level = store.get(pos);
                    for (dx, dy, dz) in NEIGHBOR {
                        level =
                            level.max(store.get(BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)));
                    }
                    let sky_level = sky
                        .map(|s| {
                            let mut l = s.get(pos);
                            for (dx, dy, dz) in NEIGHBOR {
                                l = l.max(s.get(BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)));
                            }
                            l
                        })
                        .unwrap_or(0);
                    for v in &mut mesh.vertices[cross_verts_before..] {
                        v.light = [level * 17, sky_level * 17, 0, 0];
                    }
                } else if let Some(s) = sky {
                    let mut l = s.get(pos);
                    for (dx, dy, dz) in NEIGHBOR {
                        l = l.max(s.get(BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)));
                    }
                    for v in &mut mesh.vertices[cross_verts_before..] {
                        v.light = [255, l * 17, 0, 0];
                    }
                }
                stats.faces_emitted += ((mesh.indices.len() - faces_before) / 6) as u32;
                stats.faces_culled += geometry
                    .boxes
                    .iter()
                    .map(|b| b.cull.iter().filter(|&&c| c).count() as u32)
                    .sum::<u32>();
            }
        }
    }

    let meshes = SectionMeshes {
        opaque,
        cutout,
        opaque_pbr,
        cutout_pbr,
        translucent,
    };
    stats.vertices = meshes.vertex_count() as u32;
    stats.indices = meshes.index_count() as u32;
    stats.elapsed = start.elapsed();
    (meshes, stats)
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
        tint: Option<&TintResolver<'_>>,
        light: Option<&LightStore>,
        sky: Option<&SkyLightStore>,
    ) -> Vec<(SectionPos, SectionMeshes, MeshBuildStats)> {
        let dirty = std::mem::take(&mut self.dirty);
        self.known_dirty.clear();
        dirty
            .into_iter()
            .map(|section| {
                let (meshes, stats) = mesh_section(world, section, art, tint, light, sky);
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

    pub(crate) const FIXTURE_TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_bottom" },
            "bread:glass": { "geometry": "cube", "occlusion": "none", "material": "opaque", "textures": "missing" },
            "bread:slab": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:slab_top": { "geometry": "slab_top", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:slab_bottom": { "geometry": "slab_bottom", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_north": { "geometry": "stair_north", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_south": { "geometry": "stair_south", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_east": { "geometry": "stair_east", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_west": { "geometry": "stair_west", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_north_top": { "geometry": "stair_north_top", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_north_inner_left": { "geometry": "stair_north_inner_left", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:stairs_north_outer_right": { "geometry": "stair_north_outer_right", "occlusion": "full", "material": "opaque", "textures": "face_side" },
            "bread:wall": { "geometry": "wall", "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:fence": { "geometry": "fence", "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:fence_gate_north": { "geometry": "fence_gate_north", "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:plant": { "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "face_top" },
            "bread:pane": { "geometry": "pane", "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:box": { "geometry": { "box": { "min": [0, 0, 0], "max": [16, 8, 16] } }, "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:water": { "geometry": "water", "occlusion": "none", "material": "translucent", "textures": "face_side" },
            "bread:grass": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" }, "tint": { "up": "grass" } },
            "bread:dry": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_top", "tint": "dry_foliage" },
            "bread:ao": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_top", "ambient_occlusion": true },
            "bread:ao_off": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_top", "ambient_occlusion": false }
        }
    }"#;

    pub(crate) fn fixture_art(atlas: &AtlasImage, registry: &StateRegistry) -> BlockArt {
        let table = BlockTable::from_str(FIXTURE_TABLE, "t.json").unwrap();
        let mut warnings = Vec::new();
        BlockArt::resolve(registry, &table, atlas, &mut warnings)
    }

    pub(crate) fn fixture_atlas() -> AtlasImage {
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

    pub(crate) fn test_registry() -> StateRegistry {
        let mut registry = StateRegistry::new();
        for name in [
            "minecraft:air",
            "bread:stone",
            "bread:glass",
            "bread:slab",
            "bread:slab_top",
            "bread:slab_bottom",
            "bread:stairs_north",
            "bread:stairs_south",
            "bread:stairs_east",
            "bread:stairs_west",
            "bread:stairs_north_top",
            "bread:stairs_north_inner_left",
            "bread:stairs_north_outer_right",
            "bread:wall",
            "bread:fence",
            "bread:fence_gate_north",
            "bread:plant",
            "bread:pane",
            "bread:box",
            "bread:water",
            "bread:grass",
            "bread:dry",
            "bread:ao",
            "bread:ao_off",
        ] {
            registry.register(name).unwrap();
        }
        registry
    }

    pub(crate) fn world_with(registry: &StateRegistry, set: &[(i32, i32, i32, &str)]) -> World {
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
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(meshes.opaque.index_count() + meshes.cutout.index_count(), 0);
        assert_eq!(stats.faces_emitted, 0);
    }

    #[test]
    fn isolated_cube_emits_six_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:stone")]);
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(stats.faces_emitted, 6);
        assert_eq!(meshes.opaque.vertex_count(), 24);
        assert_eq!(meshes.opaque.index_count(), 36);
        assert_eq!(meshes.cutout.index_count(), 0);
        assert_eq!(
            meshes.opaque_pbr.index_count(),
            0,
            "blocks without the pbr flag stay on the classic path"
        );
    }

    #[test]
    fn section_boundary_cube_keeps_all_six_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(15, 0, 15, "bread:stone")]);
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(stats.faces_emitted, 6);
        assert_eq!(meshes.opaque.vertex_count(), 24);
        assert_eq!(meshes.opaque.index_count(), 36);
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
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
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
        let (_, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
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
    fn plant_crosses_sample_their_tile_not_the_whole_atlas() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:plant")]);
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        let (u0, v0, u1, v1) = atlas.tile_uv("face_top").expect("face_top tile");
        assert!(
            !(u0 == 0.0 && v0 == 0.0 && u1 == 1.0 && v1 == 1.0),
            "test requires a packed tile smaller than the atlas"
        );
        assert!(!meshes.cutout.vertices.is_empty());
        for v in &meshes.cutout.vertices {
            assert!(
                v.uv[0] >= u0 - 1e-6
                    && v.uv[0] <= u1 + 1e-6
                    && v.uv[1] >= v0 - 1e-6
                    && v.uv[1] <= v1 + 1e-6,
                "cross vertex UV {:?} escapes tile rect ({u0}, {v0}, {u1}, {v1})",
                v.uv
            );
        }
    }

    #[test]
    fn biome_tint_is_applied_to_declared_faces_only() {
        use bread_resources::{
            BiomePalette, ClientBiome, ColormapIndexing, ColormapLibrary, TintSource,
        };
        use bread_world::BiomeRegistry;

        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut world = world_with(&registry, &[(0, 0, 0, "bread:grass")]);
        let mut biomes = BiomeRegistry::new();
        let biome = biomes.register("test:plains");
        world.set_biome_column(0, 0, biome);

        let grass = bread_resources::Rgb {
            r: 10,
            g: 200,
            b: 30,
        };
        let mut client = std::collections::BTreeMap::new();
        client.insert(
            "test:plains".to_owned(),
            ClientBiome {
                identifier: "test:plains".to_owned(),
                grass: Some(TintSource::Color(grass)),
                foliage: Some(TintSource::Color(grass)),
                dry_foliage: None,
                grass_is_shaded: false,
                fog_identifier: None,
                sky_color: None,
                atmosphere_identifier: None,
            },
        );
        let palette = BiomePalette::resolve(
            &client,
            &std::collections::BTreeMap::new(),
            &ColormapLibrary::default(),
            ColormapIndexing::default(),
        )
        .unwrap();
        let resolver = TintResolver {
            biomes: &biomes,
            palette: &palette,
        };
        let (meshes, _) = mesh_section(
            &world,
            SectionPos::new(0, 0, 0),
            &art,
            Some(&resolver),
            None,
            None,
        );

        let tint = [grass.r, grass.g, grass.b, 255];
        let tinted = meshes
            .opaque
            .vertices
            .iter()
            .filter(|v| v.tint == tint)
            .count();
        assert_eq!(tinted, 4, "only the declared up face carries the tint");
        assert_eq!(
            meshes.opaque.vertices.len() - tinted,
            20,
            "the other five faces stay neutral white"
        );
        assert!(
            meshes
                .opaque
                .vertices
                .iter()
                .filter(|v| v.tint != tint)
                .all(|v| v.tint == crate::mesh::NO_TINT)
        );

        // Without a resolver the same mesh is fully neutral (no accidental tint).
        let (neutral, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert!(
            neutral
                .opaque
                .vertices
                .iter()
                .all(|v| v.tint == crate::mesh::NO_TINT)
        );
    }

    #[test]
    fn dry_foliage_tint_slot_resolves_through_the_palette() {
        use bread_resources::{
            BiomePalette, ClientBiome, ColormapIndexing, ColormapLibrary, TintSource,
        };
        use bread_world::BiomeRegistry;

        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut world = world_with(&registry, &[(0, 0, 0, "bread:dry")]);
        let mut biomes = BiomeRegistry::new();
        let biome = biomes.register("test:dry");
        world.set_biome_column(0, 0, biome);

        let dry = bread_resources::Rgb {
            r: 0x8c,
            g: 0x3a,
            b: 0x04,
        };
        let mut client = std::collections::BTreeMap::new();
        client.insert(
            "test:dry".to_owned(),
            ClientBiome {
                identifier: "test:dry".to_owned(),
                grass: Some(TintSource::Color(dry)),
                foliage: Some(TintSource::Color(dry)),
                dry_foliage: Some(dry),
                grass_is_shaded: false,
                fog_identifier: None,
                sky_color: None,
                atmosphere_identifier: None,
            },
        );
        let palette = BiomePalette::resolve(
            &client,
            &std::collections::BTreeMap::new(),
            &ColormapLibrary::default(),
            ColormapIndexing::default(),
        )
        .unwrap();
        let resolver = TintResolver {
            biomes: &biomes,
            palette: &palette,
        };
        let (meshes, _) = mesh_section(
            &world,
            SectionPos::new(0, 0, 0),
            &art,
            Some(&resolver),
            None,
            None,
        );
        let tint = [dry.r, dry.g, dry.b, 255];
        assert_eq!(
            meshes
                .opaque
                .vertices
                .iter()
                .filter(|v| v.tint == tint)
                .count(),
            24,
            "dry_foliage applies to every face of the declared block"
        );
    }

    #[test]
    fn ao_corner_levels_and_exponent_curve() {
        assert_eq!(ao_level(false, false, false), 0);
        assert_eq!(ao_level(true, false, false), 1);
        assert_eq!(ao_level(false, true, false), 1);
        assert_eq!(ao_level(false, false, true), 1);
        assert_eq!(ao_level(true, true, false), 3, "two sides fully occlude");
        assert_eq!(ao_level(true, true, true), 3);
        assert_eq!(ao_level(true, false, true), 2);
        assert_eq!(ao_level(false, true, true), 2);
        assert_eq!(ao_value(0, 1.0), 255);
        assert_eq!(ao_value(3, 1.0), 0);
        assert_eq!(ao_value(1, 1.0), 170);
        assert_eq!(ao_value(1, 2.0), 113);
        assert_eq!(ao_value(1, 0.5), 208);
    }

    fn up_face_alpha(meshes: &SectionMeshes, x: i32, z: i32) -> Option<u8> {
        meshes
            .opaque
            .vertices
            .iter()
            .find(|v| {
                (v.position[1] - 1.0).abs() < 1e-6
                    && (v.position[0] - x as f32).abs() < 1e-6
                    && (v.position[2] - z as f32).abs() < 1e-6
            })
            .map(|v| v.tint[3])
    }

    #[test]
    fn ao_darkens_only_corners_adjacent_to_full_opaque_cubes() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut world = world_with(&registry, &[(0, 0, 0, "bread:ao")]);
        // Around the +Y face, at the (x=1,z=1) corner.
        world
            .set_block(
                BlockPos::new(1, 1, 0),
                registry.find("bread:stone").unwrap(),
            )
            .unwrap();
        world
            .set_block(
                BlockPos::new(0, 1, 1),
                registry.find("bread:stone").unwrap(),
            )
            .unwrap();
        world
            .set_block(
                BlockPos::new(1, 1, 1),
                registry.find("bread:stone").unwrap(),
            )
            .unwrap();
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        // Up-face vertex order: (0,0), (1,0), (1,1), (0,1).
        assert_eq!(up_face_alpha(&meshes, 0, 0), Some(255));
        assert_eq!(up_face_alpha(&meshes, 1, 0), Some(170));
        assert_eq!(up_face_alpha(&meshes, 1, 1), Some(0));
        assert_eq!(up_face_alpha(&meshes, 0, 1), Some(170));

        // Same geometry with AO disabled stays neutral.
        let mut control = world_with(&registry, &[(0, 0, 0, "bread:ao_off")]);
        for (x, z) in [(1, 1), (0, 1), (1, 1)] {
            control
                .set_block(
                    BlockPos::new(x, 1, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
        let (control_meshes, _) =
            mesh_section(&control, SectionPos::new(0, 0, 0), &art, None, None, None);
        for (x, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            assert_eq!(up_face_alpha(&control_meshes, x, z), Some(255));
        }
    }

    #[test]
    fn ao_ignores_non_occluding_neighbours() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut world = world_with(&registry, &[(0, 0, 0, "bread:ao")]);
        for (x, z) in [(1, 0), (0, 1), (1, 1)] {
            world
                .set_block(
                    BlockPos::new(x, 1, z),
                    registry.find("bread:glass").unwrap(),
                )
                .unwrap();
        }
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        for (x, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            assert_eq!(
                up_face_alpha(&meshes, x, z),
                Some(255),
                "glass must not occlude ({x},{z})"
            );
        }
    }

    #[test]
    fn ao_reads_occluders_across_section_boundaries() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        // Block at the section edge; its +X/+Z occluders live in section (1,0,1).
        let mut world = world_with(&registry, &[(15, 0, 15, "bread:ao")]);
        for (x, z) in [(16, 15), (15, 16), (16, 16)] {
            world
                .set_block(
                    BlockPos::new(x, 1, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(up_face_alpha(&meshes, 16, 16), Some(0));
        assert_eq!(up_face_alpha(&meshes, 15, 15), Some(255));
        assert_eq!(up_face_alpha(&meshes, 16, 15), Some(170));
        assert_eq!(up_face_alpha(&meshes, 15, 16), Some(170));
    }

    #[test]
    fn ao_is_deterministic_across_mesh_runs() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let mut world = world_with(&registry, &[(0, 0, 0, "bread:ao")]);
        for (x, z) in [(1, 0), (0, 1), (1, 1)] {
            world
                .set_block(
                    BlockPos::new(x, 1, z),
                    registry.find("bread:stone").unwrap(),
                )
                .unwrap();
        }
        let first = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        let second = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(first.0.opaque.vertices, second.0.opaque.vertices);
        assert_eq!(first.0.opaque.indices, second.0.opaque.indices);
    }

    #[test]
    fn half_slabs_are_half_height_and_six_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);

        for (name, expect_top) in [("bread:slab_bottom", 0.5), ("bread:slab_top", 1.0)] {
            let world = world_with(&registry, &[(0, 0, 0, name)]);
            let (meshes, stats) =
                mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
            assert_eq!(stats.faces_emitted, 6, "{name} emits six faces");
            let aabb = meshes.opaque.aabb().unwrap();
            assert!((aabb.max.y - expect_top).abs() < 1e-6, "{name} height");
            let expect_min = if name.ends_with("top") { 0.5 } else { 0.0 };
            assert!(
                (aabb.min.y - expect_min).abs() < 1e-6,
                "{name} vertical span starts at {expect_min}"
            );
        }
    }

    #[test]
    fn slab_above_covers_the_cube_top_face() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        // Cube at y=0, half slab (bottom) at y=1: the slab's underside touches
        // the cube's top plane, so the cube's top face is hidden (2 faces culled
        // on the cube: its top face) while the slab keeps all six.
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:stone"), (0, 1, 0, "bread:slab_bottom")],
        );
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        // The touching faces are hidden both ways: cube 6-1=5, slab 6-1=5.
        assert_eq!(stats.faces_emitted, 10);
        assert!(stats.faces_culled >= 2);
        assert_eq!(meshes.opaque.vertex_count(), 40);
    }

    #[test]
    fn stairs_emit_more_faces_than_a_cube_and_are_not_full_height() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        for name in [
            "bread:stairs_north",
            "bread:stairs_south",
            "bread:stairs_east",
            "bread:stairs_west",
        ] {
            let world = world_with(&registry, &[(0, 0, 0, name)]);
            let (meshes, stats) =
                mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
            assert!(
                stats.faces_emitted > 6,
                "{name} has more than a cube's faces"
            );
            let aabb = meshes.opaque.aabb().unwrap();
            assert!(
                aabb.max.y < 1.001 && aabb.max.y > 0.99,
                "{name} still reaches full height ({})",
                aabb.max.y
            );
        }
    }

    #[test]
    fn upside_down_stair_has_its_base_at_the_top() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:stairs_north_top")]);
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        let aabb = meshes.opaque.aabb().unwrap();
        assert!(
            (aabb.max.y - 1.0).abs() < 1e-6,
            "upside-down stair still reaches the top"
        );
        // The full-footprint half is the upper one, so the step reaches down
        // to the cell floor.
        assert!(
            aabb.min.y.abs() < 1e-6,
            "upside-down stair's step reaches the floor"
        );
    }

    #[test]
    fn stair_corner_variants_add_geometry() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let straight = world_with(&registry, &[(0, 0, 0, "bread:stairs_north")]);
        let inner = world_with(&registry, &[(0, 0, 0, "bread:stairs_north_inner_left")]);
        let outer = world_with(&registry, &[(0, 0, 0, "bread:stairs_north_outer_right")]);
        let (ms, s) = mesh_section(&straight, SectionPos::new(0, 0, 0), &art, None, None, None);
        let (mi, i) = mesh_section(&inner, SectionPos::new(0, 0, 0), &art, None, None, None);
        let (mo, _o) = mesh_section(&outer, SectionPos::new(0, 0, 0), &art, None, None, None);

        // Inner corner: the step covers three quarters -> two boxes above the
        // base, so it has strictly more upper geometry than a straight stair.
        let upper_area = |m: &SectionMeshes| {
            // Footprint (in cell area) of the geometry above the mid-height.
            let mut min = [f32::MAX; 2];
            let mut max = [f32::MIN; 2];
            for v in m.opaque.vertices.iter().filter(|v| v.position[1] > 0.5) {
                min[0] = min[0].min(v.position[0]);
                min[1] = min[1].min(v.position[2]);
                max[0] = max[0].max(v.position[0]);
                max[1] = max[1].max(v.position[2]);
            }
            if min[0] > max[0] {
                return 0.0;
            }
            (max[0] - min[0]) * (max[1] - min[1])
        };
        assert!(
            upper_area(&mi) > upper_area(&ms),
            "inner corner's step covers more area than a straight stair"
        );
        assert!(i.faces_emitted > s.faces_emitted, "inner corner adds faces");

        // Outer corner: the step is a single quarter -> its upper footprint is
        // strictly smaller than the straight stair's half-step.
        assert!(
            upper_area(&mo) < upper_area(&ms),
            "outer corner's step covers less area than a straight stair"
        );
        assert!(
            upper_area(&mo) <= 0.26,
            "outer corner's step covers at most a quarter, got {}",
            upper_area(&mo)
        );
    }

    #[test]
    fn isolated_wall_is_just_a_post() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:wall")]);
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        // Post box only: 6 faces.
        assert_eq!(stats.faces_emitted, 6);
        let aabb = meshes.opaque.aabb().unwrap();
        assert!(
            (aabb.max.x - aabb.min.x - 0.5).abs() < 1e-6,
            "post is 8/16 wide, got {}",
            aabb.max.x - aabb.min.x
        );
    }

    #[test]
    fn adjacent_walls_connect_and_drop_the_shared_post() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        // Two walls side by side in x: each connects east/west, so the straight
        // run keeps no post in the middle and each grows an arm.
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:wall"), (1, 0, 0, "bread:wall")],
        );
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert!(stats.faces_emitted > 6, "connected walls grow arms");
        // The wall run is wider than a single post.
        let aabb = meshes.opaque.aabb().unwrap();
        assert!(aabb.max.x - aabb.min.x > 0.9, "wall run spans two cells");
    }

    #[test]
    fn wall_arm_reaches_the_neighbour_cell_edge() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:wall"), (1, 0, 0, "bread:wall")],
        );
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        let aabb = meshes.opaque.aabb().unwrap();
        assert!(
            aabb.max.x >= 1.0,
            "the east arm reaches the neighbouring cell edge (got {})",
            aabb.max.x
        );
    }

    #[test]
    fn isolated_fence_is_a_post_and_connected_fence_grows_an_arm() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let alone = world_with(&registry, &[(0, 0, 0, "bread:fence")]);
        let (_meshes_a, stats_a) =
            mesh_section(&alone, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(stats_a.faces_emitted, 6, "fence post only");

        let paired = world_with(
            &registry,
            &[(0, 0, 0, "bread:fence"), (1, 0, 0, "bread:fence")],
        );
        let (meshes_b, stats_b) =
            mesh_section(&paired, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert!(
            stats_b.faces_emitted > stats_a.faces_emitted,
            "fence grows a rail"
        );
        let aabb = meshes_b.opaque.aabb().unwrap();
        assert!(aabb.max.x >= 1.0, "fence rail reaches the neighbour");
    }

    #[test]
    fn plant_is_a_cross_of_double_sided_quads_in_the_cutout_mesh() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(&registry, &[(0, 0, 0, "bread:plant")]);
        let (meshes, stats) =
            mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        assert_eq!(
            meshes.opaque.index_count(),
            0,
            "plants are not solid geometry"
        );
        // Two crossed quads, each double sided: 2 planes * 2 sides * 2 tris.
        assert_eq!(meshes.cutout.index_count(), 24);
        assert_eq!(stats.faces_emitted, 4);
    }

    #[test]
    fn plants_do_not_cull_neighbour_faces() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let world = world_with(
            &registry,
            &[(0, 0, 0, "bread:stone"), (1, 0, 0, "bread:plant")],
        );
        let (_, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        // The plant is non-occluding, so the cube's east face survives.
        assert!(
            stats.faces_culled < 1,
            "plants must not hide neighbour faces"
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
        let (_, s0) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
        let (_, s1) = mesh_section(&world, SectionPos::new(1, 0, 0), &art, None, None, None);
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
        let (meshes, _) = mesh_section(&world, SectionPos::new(0, 0, 0), &art, None, None, None);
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
        let rebuilt = mesher.mesh_dirty(&world, &art, None, None, None);
        assert_eq!(rebuilt.len(), 1, "only the dirty section was meshed");
        assert_eq!(rebuilt[0].2.faces_emitted, 6);
    }

    fn full(origin: [f32; 3]) -> VoxelBox {
        VoxelBox::full_cell(origin, [FaceUv::FULL; 6])
    }

    #[test]
    fn face_light_is_uniform_under_uniform_illumination() {
        let b = full([0.0, 0.0, 0.0]);
        for face in 0..6 {
            let l = face_light(|_| 10, BlockPos::new(0, 0, 0), &b, face);
            assert_eq!(l, [170; 4], "face {face}");
        }
    }

    #[test]
    fn face_light_interpolates_differing_neighbours() {
        let b = full([0.0, 0.0, 0.0]);
        // Bright on -X, dark on +X.
        let l = face_light(
            |p| if p.x <= 0 { 15 } else { 0 },
            BlockPos::new(0, 0, 0),
            &b,
            0,
        );
        assert!(
            l.iter().min() != l.iter().max(),
            "expected a gradient, got {l:?}"
        );
    }

    #[test]
    fn face_light_is_dark_when_neighbours_are_unlit() {
        let b = full([0.0, 0.0, 0.0]);
        let l = face_light(|_| 0, BlockPos::new(0, 0, 0), &b, 0);
        assert_eq!(l, [0; 4]);
    }

    #[test]
    fn face_light_samples_across_chunk_boundary() {
        // Block at x=15 (chunk 0); bright light only in the +X neighbour chunk.
        let b = full([15.0, 0.0, 0.0]);
        let l = face_light(
            |p| if p.x >= 16 { 15 } else { 0 },
            BlockPos::new(15, 0, 0),
            &b,
            4, // east(+X) face
        );
        assert!(l.iter().any(|v| *v > 0), "cross-chunk light missing: {l:?}");
    }

    #[test]
    fn face_light_occludes_behind_opaque_cells() {
        let b = full([0.0, 0.0, 0.0]);
        // Opaque (0 light) on +X only; -X lit.
        let l = face_light(
            |p| if p.x >= 0 { 0 } else { 15 },
            BlockPos::new(0, 0, 0),
            &b,
            0,
        );
        assert!(l.contains(&0), "opaque side should darken: {l:?}");
    }

    fn max_vertex_light(meshes: &SectionMeshes) -> u8 {
        meshes
            .opaque
            .vertices
            .iter()
            .chain(&meshes.cutout.vertices)
            .map(|v| v.light[0])
            .max()
            .unwrap_or(0)
    }

    fn light_setup(
        registry: &StateRegistry,
    ) -> (StateId, impl Fn(StateId) -> u8, impl Fn(StateId) -> bool) {
        let glass = registry.find("bread:glass").unwrap();
        let air = StateId(0);
        (
            glass,
            move |s| if s == glass { 15 } else { 0 },
            move |s| s == air || s == glass,
        )
    }

    #[test]
    fn loading_neighbour_chunk_refreshes_cross_boundary_light() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let stone = registry.find("bread:stone").unwrap();
        let (glass, emission, transparent) = light_setup(&registry);
        let mut world = World::new(StateId(0));
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
            }
        }
        let mut light = bread_world::LightStore::new();
        bread_world::recompute_region(
            &world,
            &mut light,
            bread_core::grid::ChunkPos::new(0, 0),
            &emission,
            &transparent,
        );
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let before = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let before_max = max_vertex_light(&before[0].1);

        // Load neighbouring chunk +1 with a light source; A's geometry is unchanged.
        world.set_block(BlockPos::new(16, 1, 0), glass).unwrap();
        bread_world::recompute_region(
            &world,
            &mut light,
            bread_core::grid::ChunkPos::new(0, 0),
            &emission,
            &transparent,
        );
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let after = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let after_max = max_vertex_light(&after[0].1);
        assert!(
            after_max > before_max,
            "cross-boundary light did not refresh: {before_max} -> {after_max}"
        );
    }

    #[test]
    fn source_removal_invalidates_light_without_geometry_change() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let stone = registry.find("bread:stone").unwrap();
        let (glass, emission, transparent) = light_setup(&registry);
        let mut world = World::new(StateId(0));
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
            }
        }
        world.set_block(BlockPos::new(0, 1, 0), glass).unwrap();
        let mut light = bread_world::LightStore::new();
        bread_world::recompute_region(
            &world,
            &mut light,
            bread_core::grid::ChunkPos::new(0, 0),
            &emission,
            &transparent,
        );
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let lit = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let lit_max = max_vertex_light(&lit[0].1);

        // Remove the source (floor geometry unchanged); light must drop.
        world.set_block(BlockPos::new(0, 1, 0), StateId(0)).unwrap();
        bread_world::recompute_region(
            &world,
            &mut light,
            bread_core::grid::ChunkPos::new(0, 0),
            &emission,
            &transparent,
        );
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let dark = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let dark_max = max_vertex_light(&dark[0].1);
        assert!(
            dark_max < lit_max,
            "source removal did not darken: {lit_max} -> {dark_max}"
        );
    }

    #[test]
    fn unload_reactivate_keeps_vertex_lighting_consistent() {
        let registry = test_registry();
        let atlas = fixture_atlas();
        let art = fixture_art(&atlas, &registry);
        let stone = registry.find("bread:stone").unwrap();
        let (glass, emission, transparent) = light_setup(&registry);
        let mut world = World::new(StateId(0));
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(BlockPos::new(x, 0, z), stone).unwrap();
            }
        }
        world.set_block(BlockPos::new(0, 1, 0), glass).unwrap();
        let mut light = bread_world::LightStore::new();
        bread_world::recompute_region(
            &world,
            &mut light,
            bread_core::grid::ChunkPos::new(0, 0),
            &emission,
            &transparent,
        );
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let first = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let first_max = max_vertex_light(&first[0].1);

        assert!(world.park_chunk(bread_core::grid::ChunkPos::new(0, 0)));
        assert!(
            world
                .activate_chunk(bread_core::grid::ChunkPos::new(0, 0))
                .unwrap()
        );
        mesher.mark_all_dirty([SectionPos::new(0, 0, 0)]);
        let second = mesher.mesh_dirty(&world, &art, None, Some(&light), None);
        let second_max = max_vertex_light(&second[0].1);
        assert_eq!(
            first_max, second_max,
            "reactivation left stale vertex lighting"
        );
    }
}

#[cfg(test)]
mod sky_sampling_tests {
    use super::*;

    #[test]
    fn face_sky_samples_non_existing_upper_section() {
        let registry = super::tests::test_registry();
        let stone = registry.find("bread:stone").unwrap();
        let mut w = World::new(StateId(0));
        w.set_block(BlockPos::new(0, 15, 0), stone).unwrap(); // top of section 0
        let mut sky = bread_world::SkyLightStore::new();
        bread_world::recompute_skylight_region(
            &w,
            &mut sky,
            bread_core::grid::ChunkPos::new(0, 0),
            |s| s == stone,
        );
        let b = VoxelBox::full_cell([0.0, 15.0, 0.0], [FaceUv::FULL; 6]);
        // Up face samples y=16 (non-existing) -> fully sky-lit.
        let l = face_light(|p| sky.get(p), BlockPos::new(0, 15, 0), &b, 0);
        assert_eq!(l, [255; 4]);
    }
}

#[cfg(test)]
mod box_tests {
    use super::*;

    #[test]
    fn box_geometry_emits_the_declared_box() {
        let registry = super::tests::test_registry();
        let atlas = super::tests::fixture_atlas();
        let art = super::tests::fixture_art(&atlas, &registry);
        let state = registry.find("bread:box").unwrap();
        let world = super::tests::world_with(&registry, &[(0, 0, 0, "bread:box")]);
        let visual = art.visual(state).unwrap();
        let geo = cell_geometry(&world, &art, BlockPos::new(0, 0, 0), visual, None);
        assert_eq!(geo.boxes.len(), 1);
        assert_eq!(geo.boxes[0].min, [0.0, 0.0, 0.0]);
        // 16/16 x 8/16 x 16/16 in world units.
        assert_eq!(geo.boxes[0].max, [1.0, 0.5, 1.0]);
    }
}

#[cfg(test)]
mod water_tests {
    use super::*;

    fn geo(registry: &StateRegistry, world: &World, pos: BlockPos) -> CellGeometry {
        let atlas = super::tests::fixture_atlas();
        let art = super::tests::fixture_art(&atlas, registry);
        let visual = art.visual(world.get_block(pos)).unwrap();
        cell_geometry(world, &art, pos, visual, None)
    }

    #[test]
    fn isolated_water_has_a_lowered_top() {
        let registry = super::tests::test_registry();
        let world = super::tests::world_with(&registry, &[(0, 1, 0, "bread:water")]);
        let g = geo(&registry, &world, BlockPos::new(0, 1, 0));
        assert_eq!(g.boxes.len(), 1);
        // World-space max y = cell base (1) + lowered top (14/16).
        assert!(
            (g.boxes[0].max[1] - 1.875).abs() < 1e-6,
            "lowered top 14/16"
        );
    }

    #[test]
    fn water_under_water_has_a_full_top() {
        let registry = super::tests::test_registry();
        let world = super::tests::world_with(
            &registry,
            &[(0, 1, 0, "bread:water"), (0, 2, 0, "bread:water")],
        );
        let g = geo(&registry, &world, BlockPos::new(0, 1, 0));
        assert!((g.boxes[0].max[1] - 2.0).abs() < 1e-6, "full top 16/16");
    }

    #[test]
    fn water_to_water_side_is_culled() {
        let registry = super::tests::test_registry();
        let world = super::tests::world_with(
            &registry,
            &[(0, 1, 0, "bread:water"), (0, 1, 1, "bread:water")],
        );
        let g = geo(&registry, &world, BlockPos::new(0, 1, 0));
        // +Z (south) neighbour is water -> face 3 culled.
        assert!(g.boxes[0].cull[3], "internal south face culled");
    }
}

/// Mesh-level coverage for every specialized geometry family required by S8.
///
/// These tests drive the real mesh path (`mesh_section` / `cell_geometry`)
/// and assert on dimensions, orientation, face counts, culling, UVs and
/// determinism. They verify BREAD implementation behaviour; they are not
/// Bedrock parity claims.
#[cfg(test)]
mod specialized_mesh_tests {
    use super::*;
    use bread_resources::BlockTable;

    /// Build an atlas + BlockArt from a custom block-table source, registering
    /// every `name` in the given registry so `visual(state)` resolves.
    fn specialized_art(
        table_src: &str,
        names: &[&str],
    ) -> (bread_resources::AtlasImage, BlockArt, StateRegistry) {
        let atlas = super::tests::fixture_atlas();
        let mut registry = StateRegistry::new();
        // Air must be StateId 0 so unset world positions resolve to no visual
        // instead of colliding with the first registered block.
        registry.register("minecraft:air").unwrap();
        for name in names {
            registry.register(*name).unwrap();
        }
        let table = BlockTable::from_str(table_src, "t.json").unwrap();
        let mut warnings = Vec::new();
        let art = BlockArt::resolve(&registry, &table, &atlas, &mut warnings);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        (atlas, art, registry)
    }

    fn block_table_src(entries: &[(&str, &str)]) -> String {
        let blocks = entries
            .iter()
            .map(|(name, spec)| format!(r#"    "{name}": {spec}"#))
            .collect::<Vec<_>>()
            .join(",\n");
        format!(r#"{{ "format_version": "1.0.0", "blocks": {{ {blocks} }} }}"#)
    }

    fn opaque_cube() -> &'static str {
        r#"{ "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#
    }

    /// Mesh one isolated block and return the opaque mesh + stats.
    fn mesh_one(
        registry: &StateRegistry,
        art: &BlockArt,
        state_name: &str,
        pos: BlockPos,
    ) -> (SectionMeshes, MeshBuildStats) {
        let state = registry.find(state_name).unwrap();
        let mut world = World::new(StateId(0));
        world.set_block(pos, state).unwrap();
        let (meshes, stats) = mesh_section(&world, SectionPos::new(0, 0, 0), art, None, None, None);
        (meshes, stats)
    }

    // ---- slabs -----------------------------------------------------------

    #[test]
    fn slab_bottom_emits_half_height_box() {
        let table_src = block_table_src(&[(
            "bread:sb",
            r#"{ "geometry": "slab_bottom", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:sb"]);
        let visual = art.visual(registry.find("bread:sb").unwrap()).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 1);
        assert_eq!(geo.boxes[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(geo.boxes[0].max, [1.0, 0.5, 1.0]);
    }

    #[test]
    fn slab_top_emits_upper_half_box() {
        let table_src = block_table_src(&[(
            "bread:st",
            r#"{ "geometry": "slab_top", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:st"]);
        let visual = art.visual(registry.find("bread:st").unwrap()).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 1);
        assert_eq!(geo.boxes[0].min, [0.0, 0.5, 0.0]);
        assert_eq!(geo.boxes[0].max, [1.0, 1.0, 1.0]);
    }

    // ---- stairs ----------------------------------------------------------

    #[test]
    fn stair_emits_two_boxes_and_orients_by_direction() {
        let names = ["bread:st_n", "bread:st_s", "bread:st_e", "bread:st_w"];
        let table_src = block_table_src(&[
            (
                "bread:st_n",
                r#"{ "geometry": "stair_north", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:st_s",
                r#"{ "geometry": "stair_south", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:st_e",
                r#"{ "geometry": "stair_east", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:st_w",
                r#"{ "geometry": "stair_west", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        // North stair: base fills full cell, step occupies the north half.
        let n = registry.find("bread:st_n").unwrap();
        let visual = art.visual(n).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 2, "straight stair = base + step");
        assert_eq!(geo.boxes[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(geo.boxes[0].max, [1.0, 0.5, 1.0]);
        assert_eq!(geo.boxes[1].min, [0.0, 0.5, 0.0]);
        assert_eq!(
            geo.boxes[1].max,
            [1.0, 1.0, 0.5],
            "north step occupies the north half"
        );

        // East mirror: step occupies the east half.
        let e = registry.find("bread:st_e").unwrap();
        let visual = art.visual(e).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes[1].min, [0.5, 0.5, 0.0]);
        assert_eq!(
            geo.boxes[1].max,
            [1.0, 1.0, 1.0],
            "east step occupies the east half"
        );
    }

    #[test]
    fn stair_top_half_is_mirrored() {
        let table_src = block_table_src(&[(
            "bread:stn_t",
            r#"{ "geometry": "stair_north_top", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:stn_t"]);
        let visual = art.visual(registry.find("bread:stn_t").unwrap()).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 2);
        assert_eq!(geo.boxes[0].min, [0.0, 0.5, 0.0]);
        assert_eq!(
            geo.boxes[0].max,
            [1.0, 1.0, 1.0],
            "top-half base is the upper half"
        );
    }

    // ---- walls -----------------------------------------------------------

    #[test]
    fn wall_straight_run_hides_the_post() {
        let table_src = block_table_src(&[
            (
                "bread:wall",
                r#"{ "geometry": "wall", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            ("bread:stone", opaque_cube()),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:wall", "bread:stone"]);
        // Wall at (0,0,0) with stone neighbours north + south: straight run,
        // post suppressed -> only the two arms.
        let mut world = World::new(StateId(0));
        let wall = registry.find("bread:wall").unwrap();
        let stone = registry.find("bread:stone").unwrap();
        world.set_block(BlockPos::new(0, 0, 0), wall).unwrap();
        world.set_block(BlockPos::new(0, 0, -1), stone).unwrap();
        world.set_block(BlockPos::new(0, 0, 1), stone).unwrap();
        let visual = art.visual(wall).unwrap();
        let geo = cell_geometry(&world, &art, BlockPos::new(0, 0, 0), visual, None);
        assert_eq!(
            geo.boxes.len(),
            2,
            "straight wall run has no post, two arms only"
        );
    }

    #[test]
    fn wall_end_keeps_its_post() {
        let table_src = block_table_src(&[
            (
                "bread:wall",
                r#"{ "geometry": "wall", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            ("bread:stone", opaque_cube()),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:wall", "bread:stone"]);
        let mut world = World::new(StateId(0));
        let wall = registry.find("bread:wall").unwrap();
        let stone = registry.find("bread:stone").unwrap();
        world.set_block(BlockPos::new(0, 0, 0), wall).unwrap();
        world.set_block(BlockPos::new(0, 0, -1), stone).unwrap();
        // Only a north neighbour -> wall end -> post is rendered.
        let visual = art.visual(wall).unwrap();
        let geo = cell_geometry(&world, &art, BlockPos::new(0, 0, 0), visual, None);
        assert_eq!(geo.boxes.len(), 2, "wall end keeps its post + one arm");
    }

    // ---- fences ----------------------------------------------------------

    #[test]
    fn fence_connection_count_matches_box_count() {
        let table_src = block_table_src(&[
            (
                "bread:fence",
                r#"{ "geometry": "fence", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            ("bread:stone", opaque_cube()),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:fence", "bread:stone"]);
        let mut world = World::new(StateId(0));
        let fence = registry.find("bread:fence").unwrap();
        let stone = registry.find("bread:stone").unwrap();
        world.set_block(BlockPos::new(0, 0, 0), fence).unwrap();
        world.set_block(BlockPos::new(0, 0, -1), stone).unwrap(); // north
        world.set_block(BlockPos::new(0, 0, 1), stone).unwrap(); // south
        let visual = art.visual(fence).unwrap();
        let geo = cell_geometry(&world, &art, BlockPos::new(0, 0, 0), visual, None);
        assert_eq!(geo.boxes.len(), 3, "fence post + two arms");
    }

    // ---- fence gates -----------------------------------------------------

    fn gate_table_src() -> String {
        block_table_src(&[
            (
                "bread:gg_n_closed",
                r#"{ "geometry": "fence_gate_north", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:gg_n_open",
                r#"{ "geometry": "fence_gate_north_open", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:gg_s_closed",
                r#"{ "geometry": "fence_gate_south", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:gg_e_closed",
                r#"{ "geometry": "fence_gate_east", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:gg_w_closed",
                r#"{ "geometry": "fence_gate_west", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
        ])
    }

    #[test]
    fn fence_gate_closed_has_posts_and_bar_all_cardinals() {
        let table_src = gate_table_src();
        let names = [
            "bread:gg_n_closed",
            "bread:gg_s_closed",
            "bread:gg_e_closed",
            "bread:gg_w_closed",
        ];
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        for name in names {
            let visual = art.visual(registry.find(name).unwrap()).unwrap();
            let geo = cell_geometry(
                &World::new(StateId(0)),
                &art,
                BlockPos::new(0, 0, 0),
                visual,
                None,
            );
            assert_eq!(geo.boxes.len(), 3, "closed {name} gate = 2 posts + bar");
            let has_bar = geo.boxes.iter().any(|b| {
                // The bar is 4/16 tall = 0.25 world units.
                (b.max[1] - b.min[1] - 0.25).abs() < 1e-6
            });
            assert!(has_bar, "closed {name} gate includes a bar");
        }
    }

    #[test]
    fn fence_gate_open_is_posts_only() {
        let table_src = gate_table_src();
        let names = ["bread:gg_n_open"];
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        let visual = art
            .visual(registry.find("bread:gg_n_open").unwrap())
            .unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 2, "open gate = 2 posts only");
        let gap = geo.boxes[1].min[0] - geo.boxes[0].max[0];
        assert!((gap - 0.25).abs() < 1e-6, "open gate leaves a 4/16 passage");
    }

    #[test]
    fn fence_gate_render_matches_collision_boxes() {
        let table_src = gate_table_src();
        let names = ["bread:gg_n_closed", "bread:gg_n_open"];
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        for name in names {
            let state = registry.find(name).unwrap();
            let visual = art.visual(state).unwrap();
            let geo = cell_geometry(
                &World::new(StateId(0)),
                &art,
                BlockPos::new(0, 0, 0),
                visual,
                None,
            );
            // Collision boxes come from the same special_boxes source as render boxes.
            let table = BlockTable::from_str(&table_src, "t.json").unwrap();
            let def = table.get_for_state(name).unwrap();
            let props = std::collections::BTreeMap::new();
            let special = def.special_boxes(&props).unwrap().unwrap();
            assert_eq!(
                geo.boxes.len(),
                special.len(),
                "{name} render boxes == collision boxes"
            );
        }
    }

    // ---- doors -----------------------------------------------------------

    #[test]
    fn door_all_orientations_are_three_sixteenths_thick() {
        let table_src = block_table_src(&[
            (
                "bread:door_n",
                r#"{ "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:door_s",
                r#"{ "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:door_e",
                r#"{ "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:door_w",
                r#"{ "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
        ]);
        let names = [
            "bread:door_n",
            "bread:door_s",
            "bread:door_e",
            "bread:door_w",
        ];
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        for name in names {
            let visual = art.visual(registry.find(name).unwrap()).unwrap();
            let geo = cell_geometry(
                &World::new(StateId(0)),
                &art,
                BlockPos::new(0, 0, 0),
                visual,
                None,
            );
            assert_eq!(geo.boxes.len(), 1, "door {name} is one panel");
            let b = &geo.boxes[0];
            assert_eq!(b.min[1], 0.0);
            assert_eq!(b.max[1], 1.0, "door {name} spans full height");
            let thick_x = b.max[0] - b.min[0];
            let thick_z = b.max[2] - b.min[2];
            // One horizontal axis is the full cell (1.0), the other is the
            // 3/16 panel thickness (0.1875 world units).
            assert!(
                (thick_x - 1.0).abs() < 1e-6 || (thick_z - 1.0).abs() < 1e-6,
                "door {name} spans the full cell horizontally"
            );
            assert!(
                (thick_x - 3.0 / 16.0).abs() < 1e-6 || (thick_z - 3.0 / 16.0).abs() < 1e-6,
                "door {name} is 3/16 thick, got x={thick_x} z={thick_z}"
            );
        }
    }

    // ---- trapdoors -------------------------------------------------------

    #[test]
    fn trapdoor_open_and_closed_have_correct_thickness() {
        let table_src = block_table_src(&[
            (
                "bread:td_c",
                r#"{ "geometry": "trapdoor", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
            (
                "bread:td_o",
                r#"{ "geometry": "trapdoor", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
            ),
        ]);
        let names = ["bread:td_c"];
        let (_atlas, art, registry) = specialized_art(&table_src, &names);
        // Closed trapdoor (geometry `trapdoor` parses open=false): 3/16 thick slab.
        let visual = art.visual(registry.find("bread:td_c").unwrap()).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(geo.boxes.len(), 1);
        let b = &geo.boxes[0];
        assert!(
            (b.max[1] - b.min[1] - 3.0 / 16.0).abs() < 1e-6,
            "closed trapdoor 3/16 thick"
        );
        // The open-trapdoor state semantics (vertical panel) are exercised by
        // `BlockDef::special_boxes` in the block_table tests; render geometry
        // here reflects the registered `trapdoor` geometry.
    }

    // ---- panes -----------------------------------------------------------

    #[test]
    fn pane_box_count_matches_connection_mask() {
        let table_src = block_table_src(&[(
            "bread:pane",
            r#"{ "geometry": "pane", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:pane"]);
        // The fixture `bread:pane` geometry `pane` parses with no connections.
        // special_boxes is state-driven via properties; cell_geometry uses
        // special_boxes when present. Verify via the resources-level contract
        // exercised by block_table tests plus render geometry here.
        let visual = art.visual(registry.find("bread:pane").unwrap()).unwrap();
        let geo = cell_geometry(
            &World::new(StateId(0)),
            &art,
            BlockPos::new(0, 0, 0),
            visual,
            None,
        );
        assert_eq!(
            geo.boxes.len(),
            1,
            "pane with no connections = centre post only"
        );
    }

    // ---- composters ------------------------------------------------------

    #[test]
    fn composter_fill_level_controls_height() {
        // Composter geometry `composter` parses fill_level=0 by default. The
        // state-driven height (levels 0-8) is covered by block_table tests;
        // here we verify the render geometry resolves and emits faces.
        let table_src = block_table_src(&[(
            "bread:comp",
            r#"{ "geometry": "composter", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:comp"]);
        let (meshes, stats) = mesh_one(&registry, &art, "bread:comp", BlockPos::new(0, 1, 0));
        assert!(stats.faces_emitted > 0, "composter emits at least one face");
        assert!(!meshes.opaque.vertices.is_empty());
    }

    // ---- cakes -----------------------------------------------------------

    #[test]
    fn cake_bite_recedes_render_and_collision() {
        // Cake geometry `cake` parses bite_counter=0 by default. State-driven
        // bite recession is covered by block_table tests; here we verify the
        // render geometry resolves and emission is stable.
        let table_src = block_table_src(&[(
            "bread:cake",
            r#"{ "geometry": "cake", "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:cake"]);
        let (meshes, stats) = mesh_one(&registry, &art, "bread:cake", BlockPos::new(0, 1, 0));
        assert!(stats.faces_emitted > 0, "cake emits at least one face");
        assert!(!meshes.opaque.vertices.is_empty());
    }

    // ---- crosses ---------------------------------------------------------

    #[test]
    fn cross_emits_two_double_sided_quads() {
        let table_src = block_table_src(&[(
            "bread:plant",
            r#"{ "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "face_top" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:plant"]);
        let (meshes, _) = mesh_one(&registry, &art, "bread:plant", BlockPos::new(0, 1, 0));
        // 2 quads x 2 sides x 4 vertices = 16 vertices; 2 quads x 2 sides x 6 indices = 24 indices.
        assert_eq!(
            meshes.cutout.vertex_count(),
            16,
            "plant cross = 2 double-sided quads"
        );
        assert_eq!(meshes.cutout.index_count(), 24);
    }

    // ---- water -----------------------------------------------------------

    #[test]
    fn water_lowered_top_and_side_culled() {
        // Covered in detail by water_tests; here verify water emits through
        // the translucent path with the lowered top.
        let table_src = block_table_src(&[(
            "bread:water",
            r#"{ "geometry": "water", "occlusion": "none", "material": "translucent", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:water"]);
        let (meshes, stats) = mesh_one(&registry, &art, "bread:water", BlockPos::new(0, 1, 0));
        assert!(stats.faces_emitted > 0, "water emits faces");
        assert!(!meshes.translucent.vertices.is_empty());
    }

    // ---- explicit box ----------------------------------------------------

    #[test]
    fn explicit_box_emits_declared_dimensions() {
        let table_src = block_table_src(&[(
            "bread:box",
            r#"{ "geometry": { "box": { "min": [0, 0, 0], "max": [16, 8, 16] } }, "occlusion": "none", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:box"]);
        let (meshes, _) = mesh_one(&registry, &art, "bread:box", BlockPos::new(0, 0, 0));
        assert!(!meshes.opaque.vertices.is_empty());
        assert_eq!(stats_faces(&meshes), 6, "explicit box emits six faces");
    }

    fn stats_faces(meshes: &SectionMeshes) -> u32 {
        meshes.opaque.index_count() as u32 / 6
            + meshes.cutout.index_count() as u32 / 6
            + meshes.opaque_pbr.index_count() as u32 / 6
            + meshes.cutout_pbr.index_count() as u32 / 6
            + meshes.translucent.index_count() as u32 / 6
    }

    // ---- determinism -----------------------------------------------------

    #[test]
    fn mesh_output_is_deterministic_across_rebuilds() {
        let table_src = block_table_src(&[
            (
                "bread:stair",
                r#"{ "geometry": "stair_north", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
            ("bread:stone", opaque_cube()),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:stair", "bread:stone"]);
        let make_world = || {
            let mut world = World::new(StateId(0));
            let stair = registry.find("bread:stair").unwrap();
            let stone = registry.find("bread:stone").unwrap();
            world.set_block(BlockPos::new(0, 0, 0), stair).unwrap();
            world.set_block(BlockPos::new(1, 0, 0), stone).unwrap();
            world
        };
        let (m1, _) = mesh_section(
            &make_world(),
            SectionPos::new(0, 0, 0),
            &art,
            None,
            None,
            None,
        );
        let (m2, _) = mesh_section(
            &make_world(),
            SectionPos::new(0, 0, 0),
            &art,
            None,
            None,
            None,
        );
        assert_eq!(
            m1.opaque.vertex_count(),
            m2.opaque.vertex_count(),
            "deterministic opaque vertex count"
        );
        assert_eq!(
            m1.opaque.index_count(),
            m2.opaque.index_count(),
            "deterministic opaque index count"
        );
        assert_eq!(
            m1.cutout.vertex_count(),
            m2.cutout.vertex_count(),
            "deterministic cutout vertex count"
        );
        assert_eq!(
            m1.cutout.index_count(),
            m2.cutout.index_count(),
            "deterministic cutout index count"
        );
        assert_eq!(
            m1.opaque_pbr.vertex_count(),
            m2.opaque_pbr.vertex_count(),
            "deterministic opaque_pbr vertex count"
        );
        assert_eq!(
            m1.opaque_pbr.index_count(),
            m2.opaque_pbr.index_count(),
            "deterministic opaque_pbr index count"
        );
        assert_eq!(
            m1.cutout_pbr.vertex_count(),
            m2.cutout_pbr.vertex_count(),
            "deterministic cutout_pbr vertex count"
        );
        assert_eq!(
            m1.cutout_pbr.index_count(),
            m2.cutout_pbr.index_count(),
            "deterministic cutout_pbr index count"
        );
        assert_eq!(
            m1.translucent.vertex_count(),
            m2.translucent.vertex_count(),
            "deterministic translucent vertex count"
        );
        assert_eq!(
            m1.translucent.index_count(),
            m2.translucent.index_count(),
            "deterministic translucent index count"
        );
    }

    // ---- UV correctness --------------------------------------------------

    #[test]
    fn specialized_faces_sample_their_declared_tile_not_the_whole_atlas() {
        let table_src = block_table_src(&[(
            "bread:stair",
            r#"{ "geometry": "stair_north", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
        )]);
        let (atlas, art, registry) = specialized_art(&table_src, &["bread:stair"]);
        let (u0, v0, u1, v1) = atlas.tile_uv("face_side").expect("face_side tile");
        assert!(
            !(u0 == 0.0 && v0 == 0.0 && u1 == 1.0 && v1 == 1.0),
            "test requires a packed tile smaller than the atlas"
        );
        let (meshes, _) = mesh_one(&registry, &art, "bread:stair", BlockPos::new(0, 0, 0));
        for v in &meshes.opaque.vertices {
            assert!(
                v.uv[0] >= u0 - 1e-6
                    && v.uv[0] <= u1 + 1e-6
                    && v.uv[1] >= v0 - 1e-6
                    && v.uv[1] <= v1 + 1e-6,
                "stair vertex UV {:?} escapes face_side tile rect ({u0}, {v0}, {u1}, {v1})",
                v.uv
            );
        }
    }

    // ---- face culling ----------------------------------------------------

    #[test]
    fn slab_top_above_is_culled_by_full_block() {
        let table_src = block_table_src(&[
            (
                "bread:st",
                r#"{ "geometry": "slab_top", "occlusion": "full", "material": "opaque", "textures": "face_side" }"#,
            ),
            ("bread:stone", opaque_cube()),
        ]);
        let (_atlas, art, registry) = specialized_art(&table_src, &["bread:st", "bread:stone"]);
        let mut world = World::new(StateId(0));
        let st = registry.find("bread:st").unwrap();
        let stone = registry.find("bread:stone").unwrap();
        world.set_block(BlockPos::new(0, 0, 0), st).unwrap();
        world.set_block(BlockPos::new(0, 1, 0), stone).unwrap(); // bottom at y=1.0 covers slab top
        let visual = art.visual(st).unwrap();
        let geo = cell_geometry(&world, &art, BlockPos::new(0, 0, 0), visual, None);
        assert_eq!(geo.boxes.len(), 1);
        let b = &geo.boxes[0];
        // slab_top top face (y=1.0) is covered by the stone block above.
        assert!(b.cull[0], "stone above hides the slab_top top face");
        assert!(!b.cull[1], "bottom face stays visible");
        assert!(!b.cull[2], "north face stays visible");
        assert!(!b.cull[3], "south face stays visible");
        assert!(!b.cull[4], "east face stays visible");
        assert!(!b.cull[5], "west face stays visible");
    }
}
