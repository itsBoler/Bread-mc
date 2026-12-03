//! BREAD block-table format — data-driven block definitions.
//!
//! This is BREAD's normalized intermediate for block definitions. Bedrock
//! packs supply *some* of it (texture mappings via `blocks.json`, geometry
//! and material hints for a few override blocks); BREAD's own fixture packs
//! supply all of it for synthetic test blocks. Nothing about vanilla Bedrock
//! is hardcoded here — the table is data, loaded at runtime.
//!
//! Example entry:
//! ```json
//! "bread:grass": {
//!   "geometry": "cube",
//!   "occlusion": "full",
//!   "material": "opaque",
//!   "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" }
//! }
//! ```
//!
//! Semantics:
//! - `geometry`: `"cube"`, `{ "box": { "min": [x,y,z], "max": [x,y,z] } }`,
//!   `"slab_bottom"` / `"slab_top"`,
//!   `"stair_<east|west|south|north>[_inner_left|_inner_right|_outer_left|_outer_right][_top]"`,
//!   `"wall"`, `"fence"`,
//!   `"fence_gate_<south|west|north|east>[_open][_in_wall]"`,
//!   `"cross"` — all in 1/16 voxel units (Bedrock's own unit system).
//! - `occlusion`: `"full"` = opaque for face culling; `"none"` = never culls.
//! - `material`: `"opaque"` | `"cutout"` (alpha-discard) | `"translucent"`
//!   (accepted and validated; rendering it is Phase 5 — using it logs a
//!   warning at scene build).
//! - `textures`: a texture key (`"face_side"`), or a face map object. Face
//!   map keys: `up`, `down`, `side` (all four), or the individual six faces.
//!   Unknown keys are errors, not warnings — typos here are silent disasters.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::ResourceError;
use crate::pack::TextureMapping;

/// Geometry descriptor for a block.
///
/// Non-cube archetypes marked `BedrockShape` encode shapes derived from the
/// official vanilla block property schemas in the samples (see
/// docs/decisions/world-rendering.md §box-coverage). Stair box coordinates
/// are INFERRED (samples ship no stair geometry) and are marked accordingly.
#[derive(Clone, Debug, PartialEq)]
pub enum GeometrySpec {
    /// A full 1×1×1 cube.
    Cube,
    /// An axis-aligned box in 1/16 voxel units (Bedrock's unit system).
    Box { min: [f32; 3], max: [f32; 3] },
    /// Half slab (`vertical_half` state: bottom or top).
    Slab { half: VerticalHalf },
    /// Stair (`weirdo_direction` + `corner` + `upside_down_bit` state).
    Stair {
        dir: StairDir,
        half: VerticalHalf,
        corner: StairCorner,
    },
    /// Wall — arms derive from neighbors at mesh time.
    Wall,
    /// Fence — arms derive from neighbors at mesh time.
    Fence,
    /// Fence gate — orientation is fixed at placement.
    FenceGate {
        cardinal: CardinalDirection,
        open: bool,
        in_wall: bool,
    },
    /// Plant cross (two diagonal alpha-cutout planes).
    Cross,
    /// Door panel; orientation/open/hinge/upper derive from state properties.
    /// Geometry is **INFERRED** (no door geometry ships in the samples).
    Door,
    /// Trapdoor panel; orientation/open/top derive from state properties.
    /// Geometry is **INFERRED**.
    Trapdoor,
    /// Glass-style pane; connection arms derive from state properties.
    /// Geometry is **INFERRED**.
    Pane,
    /// Composter; fill level selects the official sample box stack.
    Composter,
    /// Cake; bite counter selects the official sample box.
    Cake,
    /// Static water body; lowered top + neighbour-aware sides at mesh time.
    /// Geometry is **INFERRED** (exact Bedrock water height UNKNOWN).
    Water,
}

/// Bedrock `vertical_half` state (evidenced in the samples, property type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalHalf {
    Bottom,
    Top,
}

/// Bedrock `weirdo_direction` mapping (0..3). Evidence class: INFERRED — the
/// samples do not document the integer↔direction mapping; values here follow
/// the conventional vanilla mapping (east=0, west=1, south=2, north=3) and
/// must be validated against a live reference before any parity claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StairDir {
    East = 0,
    West = 1,
    South = 2,
    North = 3,
}

/// Bedrock `corner` state: `none`, `inner_left`, `inner_right`,
/// `outer_left`, `outer_right`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StairCorner {
    None,
    InnerLeft,
    InnerRight,
    OuterLeft,
    OuterRight,
}

/// Bedrock `cardinal_direction` ordering as given in the samples
/// (`south`, `west`, `north`, `east`); used by fence gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardinalDirection {
    South,
    West,
    North,
    East,
}

/// Which biome colour tints a face.
///
/// Evidence: the samples' grass/foliage textures are grayscale masks
/// (`grass_top.png` is fully grayscale; `leaves_oak.tga` is near-grayscale),
/// i.e. Bedrock multiplies them by the biome's grass/foliage colour at
/// runtime. Which *faces* of a block take the tint is block-specific and
/// therefore declared per block in the table (e.g. the grass block's top
/// face), never guessed by the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TintSlot {
    /// The biome's grass colour (`minecraft:grass_appearance`).
    Grass,
    /// The biome's foliage colour (`minecraft:foliage_appearance`).
    Foliage,
    /// The biome's dry-foliage colour (`minecraft:dry_foliage_color`).
    DryFoliage,
}

impl TintSlot {
    /// The colour-map family this slot resolves through.
    pub fn family(self) -> TintFamily {
        match self {
            TintSlot::Grass => TintFamily::Grass,
            TintSlot::Foliage | TintSlot::DryFoliage => TintFamily::Foliage,
        }
    }
}

/// Which colour family a tint slot draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TintFamily {
    Grass,
    Foliage,
}

/// An axis-aligned shape box in 1/16 block units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Stair boxes in 1/16 cell units, shared by rendering and collision.
///
/// **INFERRED**: the Bedrock samples ship no stair voxel shapes. The model is
/// the standard voxel stair (base slab + step, mirrored for top-half stairs).
/// See `docs/decisions/block-geometry.md`.
pub fn stair_boxes(dir: StairDir, half: VerticalHalf, corner: StairCorner) -> Vec<StateBox> {
    let (base_y0, base_y1) = match half {
        VerticalHalf::Bottom => (0.0, 8.0),
        VerticalHalf::Top => (8.0, 16.0),
    };
    let (step_y0, step_y1) = match half {
        VerticalHalf::Bottom => (8.0, 16.0),
        VerticalHalf::Top => (0.0, 8.0),
    };

    let mut boxes = vec![StateBox {
        min: [0.0, base_y0, 0.0],
        max: [16.0, base_y1, 16.0],
    }];

    let ascending = match dir {
        StairDir::North => StateBox {
            min: [0.0, 0.0, 0.0],
            max: [16.0, 16.0, 8.0],
        },
        StairDir::South => StateBox {
            min: [0.0, 0.0, 8.0],
            max: [16.0, 16.0, 16.0],
        },
        StairDir::East => StateBox {
            min: [8.0, 0.0, 0.0],
            max: [16.0, 16.0, 16.0],
        },
        StairDir::West => StateBox {
            min: [0.0, 0.0, 0.0],
            max: [8.0, 16.0, 16.0],
        },
    };

    match corner {
        StairCorner::None => boxes.push(StateBox {
            min: [ascending.min[0], step_y0, ascending.min[2]],
            max: [ascending.max[0], step_y1, ascending.max[2]],
        }),
        StairCorner::InnerLeft | StairCorner::InnerRight => {
            boxes.push(StateBox {
                min: [ascending.min[0], step_y0, ascending.min[2]],
                max: [ascending.max[0], step_y1, ascending.max[2]],
            });
            let (qx0, qx1, qz0, qz1) = corner_quarter(dir, corner);
            boxes.push(StateBox {
                min: [qx0, step_y0, qz0],
                max: [qx1, step_y1, qz1],
            });
        }
        StairCorner::OuterLeft | StairCorner::OuterRight => {
            let (qx0, qx1, qz0, qz1) = corner_quarter(dir, corner);
            boxes.push(StateBox {
                min: [qx0, step_y0, qz0],
                max: [qx1, step_y1, qz1],
            });
        }
    }
    boxes
}

fn corner_quarter(dir: StairDir, corner: StairCorner) -> (f32, f32, f32, f32) {
    match (dir, corner) {
        (_, StairCorner::None) => (0.0, 0.0, 0.0, 0.0),
        (StairDir::North, StairCorner::InnerLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::North, StairCorner::InnerRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::South, StairCorner::InnerLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::South, StairCorner::InnerRight) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::East, StairCorner::InnerLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::East, StairCorner::InnerRight) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::West, StairCorner::InnerLeft) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::West, StairCorner::InnerRight) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::North, StairCorner::OuterLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::North, StairCorner::OuterRight) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::South, StairCorner::OuterLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::South, StairCorner::OuterRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::East, StairCorner::OuterLeft) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::East, StairCorner::OuterRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::West, StairCorner::OuterLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::West, StairCorner::OuterRight) => (0.0, 8.0, 0.0, 8.0),
    }
}

/// Tool class required for efficient breaking (BREAD interaction metadata).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolClass {
    Pickaxe,
    Axe,
    Shovel,
}

/// One collision box in 1/16 block units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Collision source for a block.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockCollision {
    /// Derive from geometry: full cube -> full box; cross -> none; other
    /// partial geometries -> full box (conservative; refine per family).
    Auto,
    /// Explicitly no collision (air-like, plants).
    None,
    /// Explicit boxes in 1/16 block units.
    Boxes(Vec<CollisionBox>),
}

/// Per-block ambient-occlusion setting.
///
/// Official bedrock material instances expose `ambient_occlusion` (default
/// true) and an optional exponent. BREAD defaults to `Off` in its authored
/// block table so existing visual references remain stable; fixtures opt in.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum AmbientOcclusion {
    /// No AO (BREAD default for existing fixtures).
    #[default]
    Off,
    /// Baked AO with the configured exponent (applied to the base AO value).
    On { exponent: f32 },
}

/// Per-face tint slots. Face order: up, down, north, south, east, west.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FaceTint {
    pub slots: [Option<TintSlot>; 6],
}

impl FaceTint {
    pub const NONE: FaceTint = FaceTint { slots: [None; 6] };

    pub fn all(slot: TintSlot) -> Self {
        FaceTint {
            slots: [Some(slot); 6],
        }
    }

    pub fn slot(&self, face: usize) -> Option<TintSlot> {
        self.slots.get(face).copied().flatten()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|s| s.is_none())
    }
}

/// Face-culling opacity class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occlusion {
    /// Fully opaque — neighboring faces are culled when the shared face is
    /// covered by this block and the neighbor.
    Full,
    /// Never culls adjacent faces (glass, slabs, foliage, …).
    None,
}

/// Material path selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockMaterial {
    Opaque,
    Cutout,
    /// Accepted by the loader; blended rendering is Phase 5.
    Translucent,
}

/// One block definition.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockDef {
    pub name: String,
    pub geometry: GeometrySpec,
    pub occlusion: Occlusion,
    pub material: BlockMaterial,
    pub sound: Option<String>,
    pub textures: Option<TextureMapping>,
    /// Biome colour applied to faces (biome data is kept separate from the
    /// base texture data).
    pub tint: FaceTint,
    /// Sample PBR materials (MER + normal) in the shader for this block.
    ///
    /// Only meaningful when the block's texture set supplies data; without
    /// it the neutral fallback produces a matte rough dielectric.
    pub pbr: bool,
    /// Mesh-time ambient occlusion (BREAD default off; fixtures opt in).
    pub ambient_occlusion: AmbientOcclusion,
    /// Collision geometry (resource metadata; not rendering state).
    pub collision: BlockCollision,
    /// BREAD interaction metadata: break hardness (engine units, not a
    /// Bedrock-parity claim).
    pub hardness: f32,
    /// Whether a block can be replaced by placement (air-like).
    pub replaceable: bool,
    /// Required tool class for efficient breaking (optional BREAD metadata).
    pub tool: Option<ToolClass>,
    /// Minimum tool tier (0 wood .. 3 diamond) when `tool` is set.
    pub tool_tier: u8,
}

impl BlockDef {
    /// Effective collision boxes in 1/16 block units for a state.
    pub fn collision_boxes(&self) -> Vec<CollisionBox> {
        self.collision_boxes_for(&BTreeMap::new())
    }

    pub fn collision_boxes_for(&self, props: &BTreeMap<String, String>) -> Vec<CollisionBox> {
        match &self.collision {
            BlockCollision::None => Vec::new(),
            BlockCollision::Boxes(boxes) => boxes.clone(),
            BlockCollision::Auto => {
                if let Some(Ok(boxes)) = self.special_boxes(props) {
                    return boxes
                        .into_iter()
                        .map(|b| CollisionBox {
                            min: b.min,
                            max: b.max,
                        })
                        .collect();
                }
                let to_collision = |b: StateBox| CollisionBox {
                    min: b.min,
                    max: b.max,
                };
                match self.geometry {
                    GeometrySpec::Cross => Vec::new(),
                    GeometrySpec::Box { min, max } => vec![CollisionBox { min, max }],
                    GeometrySpec::Slab { half } => vec![match half {
                        VerticalHalf::Bottom => CollisionBox {
                            min: [0.0, 0.0, 0.0],
                            max: [16.0, 8.0, 16.0],
                        },
                        VerticalHalf::Top => CollisionBox {
                            min: [0.0, 8.0, 0.0],
                            max: [16.0, 16.0, 16.0],
                        },
                    }],
                    GeometrySpec::Stair { dir, half, corner } => stair_boxes(dir, half, corner)
                        .into_iter()
                        .map(to_collision)
                        .collect(),
                    GeometrySpec::Wall => vec![CollisionBox {
                        min: [4.0, 0.0, 4.0],
                        max: [12.0, 16.0, 12.0],
                    }],
                    GeometrySpec::Fence => vec![CollisionBox {
                        min: [6.0, 0.0, 6.0],
                        max: [10.0, 16.0, 10.0],
                    }],
                    // Open gates are passable; closed gates use a full
                    // footprint. Exact Bedrock gate collision is UNKNOWN.
                    GeometrySpec::FenceGate { open: true, .. } => Vec::new(),
                    _ => vec![CollisionBox {
                        min: [0.0, 0.0, 0.0],
                        max: [16.0, 16.0, 16.0],
                    }],
                }
            }
        }
    }

    /// State-driven boxes for specialized families. `None` for ordinary
    /// geometries; `Err` for malformed state properties (the renderer falls
    /// back to a full cube with a warning).
    pub fn special_boxes(
        &self,
        props: &BTreeMap<String, String>,
    ) -> Option<Result<Vec<StateBox>, String>> {
        let prop = |names: &[&str]| -> Option<&str> {
            names.iter().find_map(|n| props.get(*n).map(String::as_str))
        };
        let bool_prop = |names: &[&str], default: bool| -> Result<bool, String> {
            match prop(names) {
                None => Ok(default),
                Some("true") | Some("1") => Ok(true),
                Some("false") | Some("0") => Ok(false),
                Some(v) => Err(format!("invalid boolean `{v}` for {names:?}")),
            }
        };
        let int_prop = |names: &[&str], default: i32| -> Result<i32, String> {
            match prop(names) {
                None => Ok(default),
                Some(v) => v
                    .parse::<i32>()
                    .map_err(|_| format!("invalid integer `{v}` for {names:?}")),
            }
        };
        let facing = || -> Result<CardinalDirection, String> {
            match prop(&["minecraft:cardinal_direction", "facing"]) {
                None => Ok(CardinalDirection::North),
                Some("north") => Ok(CardinalDirection::North),
                Some("south") => Ok(CardinalDirection::South),
                Some("east") => Ok(CardinalDirection::East),
                Some("west") => Ok(CardinalDirection::West),
                Some(v) => Err(format!("invalid cardinal direction `{v}`")),
            }
        };
        match self.geometry {
            GeometrySpec::Door => Some((|| {
                let facing = facing()?;
                let open = bool_prop(&["open_bit", "open"], false)?;
                let hinge_right = bool_prop(&["door_hinge_bit", "hinge_right"], false)?;
                let _upper = bool_prop(&["upper_block_bit", "upper"], false)?;
                // 3/16 panel. Closed lies at the facing edge; open rotates to
                // the perpendicular edge at the hinge side. INFERRED.
                let box_ = if !open {
                    match facing {
                        CardinalDirection::North => StateBox {
                            min: [0.0, 0.0, 0.0],
                            max: [16.0, 16.0, 3.0],
                        },
                        CardinalDirection::South => StateBox {
                            min: [0.0, 0.0, 13.0],
                            max: [16.0, 16.0, 16.0],
                        },
                        CardinalDirection::West => StateBox {
                            min: [0.0, 0.0, 0.0],
                            max: [3.0, 16.0, 16.0],
                        },
                        CardinalDirection::East => StateBox {
                            min: [13.0, 0.0, 0.0],
                            max: [16.0, 16.0, 16.0],
                        },
                    }
                } else {
                    match facing {
                        CardinalDirection::North => StateBox {
                            min: [if hinge_right { 13.0 } else { 0.0 }, 0.0, 0.0],
                            max: [if hinge_right { 16.0 } else { 3.0 }, 16.0, 16.0],
                        },
                        CardinalDirection::South => StateBox {
                            min: [if hinge_right { 13.0 } else { 0.0 }, 0.0, 0.0],
                            max: [if hinge_right { 16.0 } else { 3.0 }, 16.0, 16.0],
                        },
                        CardinalDirection::West => StateBox {
                            min: [0.0, 0.0, if hinge_right { 13.0 } else { 0.0 }],
                            max: [16.0, 16.0, if hinge_right { 16.0 } else { 3.0 }],
                        },
                        CardinalDirection::East => StateBox {
                            min: [0.0, 0.0, if hinge_right { 13.0 } else { 0.0 }],
                            max: [16.0, 16.0, if hinge_right { 16.0 } else { 3.0 }],
                        },
                    }
                };
                Ok(vec![box_])
            })()),
            GeometrySpec::Trapdoor => Some((|| {
                let open = bool_prop(&["open_bit", "open"], false)?;
                let top = bool_prop(&["upside_down_bit", "top"], false)?;
                if !open {
                    Ok(vec![if top {
                        StateBox {
                            min: [0.0, 13.0, 0.0],
                            max: [16.0, 16.0, 16.0],
                        }
                    } else {
                        StateBox {
                            min: [0.0, 0.0, 0.0],
                            max: [16.0, 3.0, 16.0],
                        }
                    }])
                } else {
                    let facing = facing()?;
                    Ok(vec![match facing {
                        CardinalDirection::North => StateBox {
                            min: [0.0, 0.0, 0.0],
                            max: [16.0, 16.0, 3.0],
                        },
                        CardinalDirection::South => StateBox {
                            min: [0.0, 0.0, 13.0],
                            max: [16.0, 16.0, 16.0],
                        },
                        CardinalDirection::West => StateBox {
                            min: [0.0, 0.0, 0.0],
                            max: [3.0, 16.0, 16.0],
                        },
                        CardinalDirection::East => StateBox {
                            min: [13.0, 0.0, 0.0],
                            max: [16.0, 16.0, 16.0],
                        },
                    }])
                }
            })()),
            GeometrySpec::Pane => Some((|| {
                let mut boxes = vec![StateBox {
                    min: [7.0, 0.0, 7.0],
                    max: [9.0, 16.0, 9.0],
                }];
                if bool_prop(&["minecraft:connection_north", "connection_north"], false)? {
                    boxes.push(StateBox {
                        min: [7.0, 0.0, 0.0],
                        max: [9.0, 16.0, 7.0],
                    });
                }
                if bool_prop(&["minecraft:connection_south", "connection_south"], false)? {
                    boxes.push(StateBox {
                        min: [7.0, 0.0, 9.0],
                        max: [9.0, 16.0, 16.0],
                    });
                }
                if bool_prop(&["minecraft:connection_west", "connection_west"], false)? {
                    boxes.push(StateBox {
                        min: [0.0, 0.0, 7.0],
                        max: [7.0, 16.0, 9.0],
                    });
                }
                if bool_prop(&["minecraft:connection_east", "connection_east"], false)? {
                    boxes.push(StateBox {
                        min: [9.0, 0.0, 7.0],
                        max: [16.0, 16.0, 9.0],
                    });
                }
                Ok(boxes)
            })()),
            GeometrySpec::Composter => Some((|| {
                let level = int_prop(&["composter_fill_level", "fill_level"], 0)?.clamp(0, 8);
                let h = if level == 0 {
                    2.0
                } else {
                    (1 + 2 * level) as f32
                };
                let mut boxes = vec![StateBox {
                    min: [0.0, 0.0, 0.0],
                    max: [16.0, h, 16.0],
                }];
                // Official sample walls: four 2-wide posts/sides above the fill.
                boxes.push(StateBox {
                    min: [0.0, h, 0.0],
                    max: [2.0, 16.0, 16.0],
                });
                boxes.push(StateBox {
                    min: [2.0, h, 0.0],
                    max: [16.0, 16.0, 2.0],
                });
                boxes.push(StateBox {
                    min: [2.0, h, 14.0],
                    max: [16.0, 16.0, 16.0],
                });
                boxes.push(StateBox {
                    min: [14.0, h, 2.0],
                    max: [16.0, 16.0, 14.0],
                });
                Ok(boxes)
            })()),
            GeometrySpec::Cake => Some((|| {
                let bites = int_prop(&["bite_counter", "bites"], 0)?.clamp(0, 6);
                Ok(vec![StateBox {
                    min: [(1 + 2 * bites) as f32, 0.0, 1.0],
                    max: [15.0, 8.0, 15.0],
                }])
            })()),
            GeometrySpec::FenceGate { cardinal, open, .. } => Some({
                // Collision for a fence gate mirrors its rendered posts, but an
                // open gate leaves the passage clear (no bar) so players and
                // entities can walk through. `in_wall` is parsed and stored on
                // the GeometrySpec but does not change collision: the renderer
                // does not differentiate it either, and Bedrock's exact
                // in_wall collision semantics are UNKNOWN.
                let (post1, post2) = match cardinal {
                    CardinalDirection::North | CardinalDirection::South => (
                        StateBox {
                            min: [2.0, 0.0, 6.0],
                            max: [6.0, 16.0, 10.0],
                        },
                        StateBox {
                            min: [10.0, 0.0, 6.0],
                            max: [14.0, 16.0, 10.0],
                        },
                    ),
                    CardinalDirection::East | CardinalDirection::West => (
                        StateBox {
                            min: [6.0, 0.0, 2.0],
                            max: [10.0, 16.0, 6.0],
                        },
                        StateBox {
                            min: [6.0, 0.0, 10.0],
                            max: [10.0, 16.0, 14.0],
                        },
                    ),
                };
                if open {
                    // Open gate: posts only, the bar swings aside. The 3/16-wide
                    // gap between the posts is passable.
                    Ok(vec![post1, post2])
                } else {
                    // Closed gate: posts plus the bar filling the gap.
                    let bar = match cardinal {
                        CardinalDirection::North | CardinalDirection::South => StateBox {
                            min: [2.0, 6.0, 7.0],
                            max: [14.0, 10.0, 9.0],
                        },
                        CardinalDirection::East | CardinalDirection::West => StateBox {
                            min: [7.0, 6.0, 2.0],
                            max: [9.0, 10.0, 14.0],
                        },
                    };
                    Ok(vec![post1, post2, bar])
                }
            }),
            _ => None,
        }
    }
}

/// Parsed block table.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BlockTable {
    blocks: BTreeMap<String, BlockDef>,
}

impl BlockTable {
    pub fn from_str(src: &str, path_hint: &str) -> Result<Self, ResourceError> {
        let v = crate::jsonc::parse_jsonc(src, path_hint)?;
        let obj = v.as_object().ok_or_else(|| {
            ResourceError::at(
                std::path::Path::new(path_hint),
                "top-level value is not an object",
            )
        })?;
        let blocks_obj =
            obj.get("blocks")
                .and_then(Value::as_object)
                .ok_or(ResourceError::MissingField {
                    path: path_hint.into(),
                    field: "blocks",
                })?;

        let mut blocks = BTreeMap::new();
        for (name, value) in blocks_obj {
            let def = parse_block_def(name, value, path_hint)?;
            blocks.insert(name.clone(), def);
        }
        Ok(Self { blocks })
    }

    pub fn get(&self, name: &str) -> Option<&BlockDef> {
        self.blocks.get(name)
    }

    /// Lookup for a canonical state name: exact first, then the base block
    /// name before `[`. This lets one family definition serve all states.
    pub fn get_for_state(&self, name: &str) -> Option<&BlockDef> {
        self.get(name).or_else(|| {
            let base = name.split('[').next().unwrap_or(name);
            self.get(base)
        })
    }

    /// All definitions in name order (BTreeMap — deterministic).
    pub fn blocks(&self) -> impl Iterator<Item = &BlockDef> {
        self.blocks.values()
    }

    /// Names in deterministic (sorted) order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.blocks.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

fn parse_block_def(name: &str, v: &Value, path_hint: &str) -> Result<BlockDef, ResourceError> {
    let obj = v.as_object().ok_or_else(|| ResourceError::InvalidValue {
        path: path_hint.into(),
        field: name.to_owned(),
        value: v.to_string(),
    })?;

    let geometry = parse_geometry(obj.get("geometry"), name, path_hint)?;

    let occlusion = match obj.get("occlusion").and_then(Value::as_str) {
        Some("full") => Occlusion::Full,
        Some("none") => Occlusion::None,
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.occlusion"),
                value: other.to_owned(),
            });
        }
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "occlusion",
            });
        }
    };

    let material = match obj.get("material").and_then(Value::as_str) {
        Some("opaque") => BlockMaterial::Opaque,
        Some("cutout") => BlockMaterial::Cutout,
        Some("translucent") => BlockMaterial::Translucent,
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.material"),
                value: other.to_owned(),
            });
        }
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "material",
            });
        }
    };

    let sound = obj.get("sound").and_then(Value::as_str).map(str::to_owned);
    let textures = obj
        .get("textures")
        .map(|t| crate::pack::parse_texture_mapping(t, path_hint, name))
        .transpose()?;

    let tint = parse_tint(obj.get("tint"), name, path_hint)?;
    let pbr = obj.get("pbr").and_then(Value::as_bool).unwrap_or(false);
    let ambient_occlusion = parse_ambient_occlusion(obj.get("ambient_occlusion"), name, path_hint)?;
    let collision = parse_collision(obj.get("collision"), name, path_hint)?;
    let hardness = match obj.get("hardness") {
        None => 1.0,
        Some(v) => {
            let n = v.as_f64().unwrap_or(f64::NAN) as f32;
            if !n.is_finite() || !(0.0..=1000.0).contains(&n) {
                return Err(ResourceError::InvalidValue {
                    path: path_hint.into(),
                    field: format!("{name}.hardness"),
                    value: v.to_string(),
                });
            }
            n
        }
    };
    let replaceable = obj
        .get("replaceable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let tool = match obj.get("tool").and_then(Value::as_str) {
        None => None,
        Some("pickaxe") => Some(ToolClass::Pickaxe),
        Some("axe") => Some(ToolClass::Axe),
        Some("shovel") => Some(ToolClass::Shovel),
        Some(other) => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.tool"),
                value: other.to_owned(),
            });
        }
    };
    let tool_tier = obj.get("tool_tier").and_then(Value::as_u64).unwrap_or(0);
    if tool_tier > 3 {
        return Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{name}.tool_tier"),
            value: tool_tier.to_string(),
        });
    }
    let tool_tier = tool_tier as u8;

    Ok(BlockDef {
        name: name.to_owned(),
        geometry,
        occlusion,
        material,
        sound,
        textures,
        tint,
        pbr,
        ambient_occlusion,
        collision,
        hardness,
        replaceable,
        tool,
        tool_tier,
    })
}

fn parse_collision(
    v: Option<&Value>,
    name: &str,
    path_hint: &str,
) -> Result<BlockCollision, ResourceError> {
    let Some(v) = v else {
        return Ok(BlockCollision::Auto);
    };
    if let Some(s) = v.as_str() {
        return match s {
            "auto" => Ok(BlockCollision::Auto),
            "none" => Ok(BlockCollision::None),
            "full" => Ok(BlockCollision::Boxes(vec![CollisionBox {
                min: [0.0, 0.0, 0.0],
                max: [16.0, 16.0, 16.0],
            }])),
            other => Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.collision"),
                value: other.to_owned(),
            }),
        };
    }
    let arr = v.as_array().ok_or_else(|| ResourceError::InvalidValue {
        path: path_hint.into(),
        field: format!("{name}.collision"),
        value: v.to_string(),
    })?;
    let mut boxes = Vec::with_capacity(arr.len());
    for item in arr {
        let min = item
            .get("min")
            .and_then(Value::as_array)
            .filter(|a| a.len() == 3)
            .ok_or_else(|| ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.collision[].min"),
                value: item.to_string(),
            })?;
        let max = item
            .get("max")
            .and_then(Value::as_array)
            .filter(|a| a.len() == 3)
            .ok_or_else(|| ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.collision[].max"),
                value: item.to_string(),
            })?;
        let mut bmin = [0.0; 3];
        let mut bmax = [0.0; 3];
        for i in 0..3 {
            bmin[i] = min[i].as_f64().unwrap_or(f64::NAN) as f32;
            bmax[i] = max[i].as_f64().unwrap_or(f64::NAN) as f32;
            if !bmin[i].is_finite() || !bmax[i].is_finite() || bmax[i] <= bmin[i] {
                return Err(ResourceError::InvalidValue {
                    path: path_hint.into(),
                    field: format!("{name}.collision[]"),
                    value: item.to_string(),
                });
            }
        }
        boxes.push(CollisionBox {
            min: bmin,
            max: bmax,
        });
    }
    Ok(BlockCollision::Boxes(boxes))
}

/// Parse `ambient_occlusion`: false / true / exponent number / `{exponent}`.
fn parse_ambient_occlusion(
    v: Option<&Value>,
    name: &str,
    path_hint: &str,
) -> Result<AmbientOcclusion, ResourceError> {
    let Some(v) = v else {
        return Ok(AmbientOcclusion::Off);
    };
    let exponent = match v {
        Value::Bool(false) => return Ok(AmbientOcclusion::Off),
        Value::Bool(true) => 1.0,
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN) as f32,
        Value::Object(o) => o.get("exponent").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        other => {
            return Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.ambient_occlusion"),
                value: other.to_string(),
            });
        }
    };
    if !exponent.is_finite() || !(0.01..=32.0).contains(&exponent) {
        return Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{name}.ambient_occlusion.exponent"),
            value: exponent.to_string(),
        });
    }
    Ok(AmbientOcclusion::On { exponent })
}

/// Parse the optional `tint` field: `"grass"` (all faces) or a face map
/// (`{"up": "grass", "side": "foliage"}`).
fn parse_tint(v: Option<&Value>, name: &str, path_hint: &str) -> Result<FaceTint, ResourceError> {
    let Some(v) = v else {
        return Ok(FaceTint::NONE);
    };
    let slot_of = |s: &str| -> Result<TintSlot, ResourceError> {
        match s {
            "grass" => Ok(TintSlot::Grass),
            "foliage" => Ok(TintSlot::Foliage),
            "dry_foliage" => Ok(TintSlot::DryFoliage),
            other => Err(ResourceError::InvalidValue {
                path: path_hint.into(),
                field: format!("{name}.tint"),
                value: other.to_owned(),
            }),
        }
    };
    match v {
        Value::String(s) => Ok(FaceTint::all(slot_of(s)?)),
        Value::Object(map) => {
            // Face order: up, down, north, south, east, west.
            let mut slots = [None; 6];
            for (key, value) in map {
                let slot = slot_of(value.as_str().ok_or_else(|| ResourceError::InvalidValue {
                    path: path_hint.into(),
                    field: format!("{name}.tint.{key}"),
                    value: value.to_string(),
                })?)?;
                match key.as_str() {
                    "up" => slots[0] = Some(slot),
                    "down" => slots[1] = Some(slot),
                    "north" => slots[2] = Some(slot),
                    "south" => slots[3] = Some(slot),
                    "east" => slots[4] = Some(slot),
                    "west" => slots[5] = Some(slot),
                    "side" => {
                        slots[2] = Some(slot);
                        slots[3] = Some(slot);
                        slots[4] = Some(slot);
                        slots[5] = Some(slot);
                    }
                    other => {
                        return Err(ResourceError::InvalidValue {
                            path: path_hint.into(),
                            field: format!("{name}.tint.{other}"),
                            value: "unknown face".to_owned(),
                        });
                    }
                }
            }
            Ok(FaceTint { slots })
        }
        other => Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{name}.tint"),
            value: other.to_string(),
        }),
    }
}

fn parse_geometry(
    v: Option<&Value>,
    name: &str,
    path_hint: &str,
) -> Result<GeometrySpec, ResourceError> {
    let v = match v {
        Some(v) => v,
        None => {
            return Err(ResourceError::MissingField {
                path: path_hint.into(),
                field: "geometry",
            });
        }
    };
    match v {
        Value::Object(o) => {
            let b = o
                .get("box")
                .and_then(Value::as_object)
                .ok_or(ResourceError::MissingField {
                    path: path_hint.into(),
                    field: "geometry.box",
                })?;
            let min = read_vec3(b.get("min"), path_hint, name)?;
            let max = read_vec3(b.get("max"), path_hint, name)?;
            for i in 0..3 {
                if min[i] > max[i] {
                    return Err(ResourceError::InvalidValue {
                        path: path_hint.into(),
                        field: format!("{name}.geometry.box"),
                        value: format!("min {min:?} > max {max:?}"),
                    });
                }
            }
            Ok(GeometrySpec::Box { min, max })
        }
        Value::String(s) => parse_geometry_str(s, name, path_hint),
        other => Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{name}.geometry"),
            value: other.to_string(),
        }),
    }
}

fn parse_geometry_str(s: &str, name: &str, path_hint: &str) -> Result<GeometrySpec, ResourceError> {
    let invalid = |value: &str| ResourceError::InvalidValue {
        path: path_hint.into(),
        field: format!("{name}.geometry"),
        value: value.to_owned(),
    };
    match s {
        "cube" => return Ok(GeometrySpec::Cube),
        "slab_bottom" => {
            return Ok(GeometrySpec::Slab {
                half: VerticalHalf::Bottom,
            });
        }
        "slab_top" => {
            return Ok(GeometrySpec::Slab {
                half: VerticalHalf::Top,
            });
        }
        "wall" => return Ok(GeometrySpec::Wall),
        "fence" => return Ok(GeometrySpec::Fence),
        "cross" => return Ok(GeometrySpec::Cross),
        "door" => return Ok(GeometrySpec::Door),
        "trapdoor" => return Ok(GeometrySpec::Trapdoor),
        "pane" => return Ok(GeometrySpec::Pane),
        "composter" => return Ok(GeometrySpec::Composter),
        "cake" => return Ok(GeometrySpec::Cake),
        "water" => return Ok(GeometrySpec::Water),
        _ => {}
    }
    if let Some(rest) = s.strip_prefix("stair_") {
        return parse_stair(rest, name, path_hint).map_err(|_| invalid(s));
    }
    if let Some(rest) = s.strip_prefix("fence_gate_") {
        return parse_fence_gate(rest, name, path_hint).map_err(|_| invalid(s));
    }
    Err(invalid(s))
}

fn parse_stair(mut rest: &str, name: &str, path_hint: &str) -> Result<GeometrySpec, ResourceError> {
    let _ = path_hint;
    let _ = name;
    let mut half = VerticalHalf::Bottom;
    if let Some(r) = rest.strip_suffix("_top") {
        half = VerticalHalf::Top;
        rest = r;
    }
    let mut corner = StairCorner::None;
    for (suffix, c) in [
        ("_inner_left", StairCorner::InnerLeft),
        ("_inner_right", StairCorner::InnerRight),
        ("_outer_left", StairCorner::OuterLeft),
        ("_outer_right", StairCorner::OuterRight),
    ] {
        if let Some(r) = rest.strip_suffix(suffix) {
            corner = c;
            rest = r;
            break;
        }
    }
    let dir = match rest {
        "east" => StairDir::East,
        "west" => StairDir::West,
        "south" => StairDir::South,
        "north" => StairDir::North,
        _ => {
            return Err(ResourceError::InvalidValue {
                path: "stair".into(),
                field: "stair direction".into(),
                value: rest.to_owned(),
            });
        }
    };
    Ok(GeometrySpec::Stair { dir, half, corner })
}

fn parse_fence_gate(
    mut rest: &str,
    name: &str,
    path_hint: &str,
) -> Result<GeometrySpec, ResourceError> {
    let _ = name;
    let _ = path_hint;
    let mut open = false;
    let mut in_wall = false;
    loop {
        if let Some(r) = rest.strip_suffix("_in_wall") {
            in_wall = true;
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_suffix("_open") {
            open = true;
            rest = r;
            continue;
        }
        break;
    }
    let cardinal = match rest {
        "south" => CardinalDirection::South,
        "west" => CardinalDirection::West,
        "north" => CardinalDirection::North,
        "east" => CardinalDirection::East,
        _ => {
            return Err(ResourceError::InvalidValue {
                path: "fence_gate".into(),
                field: "fence gate cardinal direction".into(),
                value: rest.to_owned(),
            });
        }
    };
    Ok(GeometrySpec::FenceGate {
        cardinal,
        open,
        in_wall,
    })
}

fn read_vec3(v: Option<&Value>, path_hint: &str, block: &str) -> Result<[f32; 3], ResourceError> {
    let arr = v
        .and_then(Value::as_array)
        .ok_or(ResourceError::MissingField {
            path: path_hint.into(),
            field: "geometry.box.min/max",
        })?;
    if arr.len() != 3 {
        return Err(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{block}.geometry.box"),
            value: serde_json::to_string(&arr).unwrap_or_else(|_| "<bad>".to_owned()),
        });
    }
    let mut out = [0.0f32; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item.as_f64().ok_or(ResourceError::InvalidValue {
            path: path_hint.into(),
            field: format!("{block}.geometry.box[{i}]"),
            value: item.to_string(),
        })? as f32;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:stone": {
                "geometry": "cube",
                "occlusion": "full",
                "material": "opaque",
                "sound": "stone",
                "textures": "face_bottom"
            },
            "bread:slab": {
                "geometry": { "box": { "min": [0, 0, 0], "max": [16, 8, 16] } },
                "occlusion": "none",
                "material": "opaque",
                "textures": "face_side"
            },
            "bread:grass": {
                "geometry": "cube",
                "occlusion": "full",
                "material": "opaque",
                "textures": { "up": "face_top", "side": "face_side", "down": "face_bottom" }
            }
        }
    }"#;

    #[test]
    fn parses_table_and_all_entry_shapes() {
        let table = BlockTable::from_str(TABLE, "block_table.json").unwrap();
        assert_eq!(table.len(), 3);
        let stone = table.get("bread:stone").unwrap();
        assert_eq!(stone.geometry, GeometrySpec::Cube);
        assert_eq!(stone.occlusion, Occlusion::Full);
        assert_eq!(stone.sound.as_deref(), Some("stone"));

        let slab = table.get("bread:slab").unwrap();
        assert_eq!(
            slab.geometry,
            GeometrySpec::Box {
                min: [0.0, 0.0, 0.0],
                max: [16.0, 8.0, 16.0],
            }
        );
        assert_eq!(slab.occlusion, Occlusion::None);

        let grass = table.get("bread:grass").unwrap();
        assert_eq!(
            grass.textures,
            Some(TextureMapping::Faces(
                [
                    ("down".to_string(), "face_bottom".to_string()),
                    ("side".to_string(), "face_side".to_string()),
                    ("up".to_string(), "face_top".to_string()),
                ]
                .into_iter()
                .collect()
            ))
        );
    }

    #[test]
    fn texture_key_without_pack_resolves_nothing_but_stores() {
        let table = BlockTable::from_str(TABLE, "t.json").unwrap();
        assert!(table.get("bread:glass").is_none());
        assert_eq!(
            table.names().collect::<Vec<_>>(),
            ["bread:grass", "bread:slab", "bread:stone"]
        );
    }

    #[test]
    fn unknown_occlusion_is_an_error_not_a_fallback() {
        let bad = TABLE.replace("\"full\"", "\"mostly\"");
        let err = BlockTable::from_str(&bad, "t.json").unwrap_err();
        assert!(matches!(err, ResourceError::InvalidValue { .. }));
    }

    #[test]
    fn inverted_box_is_an_error() {
        let bad = TABLE.replace("\"min\": [0, 0, 0]", "\"min\": [0, 9, 0]");
        let err = BlockTable::from_str(&bad, "t.json").unwrap_err();
        assert!(matches!(err, ResourceError::InvalidValue { .. }));
    }

    #[test]
    fn ambient_occlusion_forms_parse_and_validate() {
        let json = r##"{
            "format_version": "1.0.0",
            "blocks": {
                "a:off":      { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "ambient_occlusion": false },
                "a:on":       { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "ambient_occlusion": true },
                "a:number":   { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "ambient_occlusion": 0.8 },
                "a:object":   { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "ambient_occlusion": { "exponent": 2.0 } },
                "a:default":  { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t" }
            }
        }"##;
        let t = BlockTable::from_str(json, "ao.json").unwrap();
        assert_eq!(
            t.get("a:off").unwrap().ambient_occlusion,
            AmbientOcclusion::Off
        );
        assert_eq!(
            t.get("a:on").unwrap().ambient_occlusion,
            AmbientOcclusion::On { exponent: 1.0 }
        );
        assert_eq!(
            t.get("a:number").unwrap().ambient_occlusion,
            AmbientOcclusion::On { exponent: 0.8 }
        );
        assert_eq!(
            t.get("a:object").unwrap().ambient_occlusion,
            AmbientOcclusion::On { exponent: 2.0 }
        );
        assert_eq!(
            t.get("a:default").unwrap().ambient_occlusion,
            AmbientOcclusion::Off
        );

        let bad = json.replace("0.8", "0.0");
        assert!(BlockTable::from_str(&bad, "ao.json").is_err());
        let bad = json.replace("0.8", "\"high\"");
        assert!(BlockTable::from_str(&bad, "ao.json").is_err());
    }

    fn props(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn door_state_boxes_cover_all_orientations() {
        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": { "a:door": { "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "t" } } }"#,
            "d.json",
        )
        .unwrap();
        let door = table.get("a:door").unwrap();
        for facing in ["north", "south", "east", "west"] {
            for open in ["false", "true"] {
                for hinge in ["false", "true"] {
                    let boxes = door
                        .special_boxes(&props(&[
                            ("minecraft:cardinal_direction", facing),
                            ("open_bit", open),
                            ("door_hinge_bit", hinge),
                        ]))
                        .unwrap()
                        .unwrap();
                    assert_eq!(boxes.len(), 1);
                    let b = boxes[0];
                    let thickness = |i: usize| b.max[i] - b.min[i];
                    assert!(
                        (thickness(0) - 3.0).abs() < 1e-6 || (thickness(2) - 3.0).abs() < 1e-6,
                        "door {facing} open={open} must be 3/16 thick"
                    );
                    assert_eq!(b.max[1], 16.0);
                }
            }
        }
        assert!(
            table
                .get("a:door")
                .unwrap()
                .special_boxes(&props(&[("open_bit", "maybe")]))
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn trapdoor_pane_composter_cake_state_boxes() {
        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": {
                "a:trap": { "geometry": "trapdoor", "occlusion": "none", "material": "opaque", "textures": "t" },
                "a:pane": { "geometry": "pane", "occlusion": "none", "material": "cutout", "textures": "t" },
                "a:comp": { "geometry": "composter", "occlusion": "none", "material": "opaque", "textures": "t" },
                "a:cake": { "geometry": "cake", "occlusion": "none", "material": "opaque", "textures": "t" }
            } }"#,
            "s.json",
        )
        .unwrap();
        let trap = table.get("a:trap").unwrap();
        for facing in ["north", "south", "east", "west"] {
            for open in ["false", "true"] {
                for top in ["false", "true"] {
                    let boxes = trap
                        .special_boxes(&props(&[
                            ("minecraft:cardinal_direction", facing),
                            ("open_bit", open),
                            ("upside_down_bit", top),
                        ]))
                        .unwrap()
                        .unwrap();
                    assert_eq!(boxes.len(), 1);
                    let b = boxes[0];
                    let tx = b.max[0] - b.min[0];
                    let ty = b.max[1] - b.min[1];
                    let tz = b.max[2] - b.min[2];
                    assert!(tx * ty * tz > 0.0);
                    if open == "false" {
                        assert!((ty - 3.0).abs() < 1e-6, "closed trapdoor thickness");
                    } else {
                        assert!(
                            (tx - 3.0).abs() < 1e-6 || (tz - 3.0).abs() < 1e-6,
                            "open trapdoor thickness"
                        );
                    }
                }
            }
        }

        let pane = table.get("a:pane").unwrap();
        for mask in 0..16u8 {
            let mut pairs = Vec::new();
            for (i, dir) in ["north", "south", "east", "west"].iter().enumerate() {
                pairs.push((
                    format!("minecraft:connection_{dir}"),
                    if mask & (1 << i) != 0 {
                        "true"
                    } else {
                        "false"
                    }
                    .to_owned(),
                ));
            }
            let refs: Vec<(&str, &str)> = pairs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let boxes = pane.special_boxes(&props(&refs)).unwrap().unwrap();
            assert_eq!(boxes.len(), 1 + mask.count_ones() as usize);
        }

        let comp = table.get("a:comp").unwrap();
        for level in 0..=8 {
            let boxes = comp
                .special_boxes(&props(&[("composter_fill_level", &level.to_string())]))
                .unwrap()
                .unwrap();
            assert_eq!(boxes.len(), 5, "base + four walls");
            let h = if level == 0 {
                2.0
            } else {
                (1 + 2 * level) as f32
            };
            assert_eq!(boxes[0].max[1], h);
        }

        let cake = table.get("a:cake").unwrap();
        for bites in 0..=6 {
            let boxes = cake
                .special_boxes(&props(&[("bite_counter", &bites.to_string())]))
                .unwrap()
                .unwrap();
            assert_eq!(boxes[0].min[0], (1 + 2 * bites) as f32);
            assert_eq!(boxes[0].max, [15.0, 8.0, 15.0]);
            let collision =
                cake.collision_boxes_for(&props(&[("bite_counter", &bites.to_string())]));
            assert_eq!(collision[0].min, boxes[0].min);
            assert_eq!(collision[0].max, boxes[0].max);
        }
    }

    #[test]
    fn fence_gate_collision_is_state_aware() {
        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": {
                "a:gate_closed": { "geometry": "fence_gate_north", "occlusion": "none", "material": "opaque", "textures": "t" },
                "a:gate_open":   { "geometry": "fence_gate_north_open", "occlusion": "none", "material": "opaque", "textures": "t" }
            } }"#,
            "gate.json",
        )
        .unwrap();
        let closed_gate = table.get("a:gate_closed").unwrap();
        let open_gate = table.get("a:gate_open").unwrap();

        // Closed gate: posts plus bar (3 boxes).
        let closed = closed_gate
            .special_boxes(&props(&[
                ("minecraft:cardinal_direction", "north"),
                ("open_bit", "false"),
            ]))
            .unwrap()
            .unwrap();
        assert_eq!(closed.len(), 3, "closed gate has posts + bar");
        let closed_height = closed
            .iter()
            .map(|b| b.max[1] - b.min[1])
            .max_by(|a, b| a.partial_cmp(b).unwrap())
            .unwrap();
        assert!(
            (closed_height - 16.0).abs() < 1e-6,
            "posts span full height"
        );

        // Open gate: posts only (2 boxes), bar removed -> passage clear.
        let open = open_gate
            .special_boxes(&props(&[
                ("minecraft:cardinal_direction", "north"),
                ("open_bit", "true"),
            ]))
            .unwrap()
            .unwrap();
        assert_eq!(open.len(), 2, "open gate has posts only");
        let gap = open[1].min[0] - open[0].max[0];
        assert!((gap - 4.0).abs() < 1e-6, "open gate leaves a 4/16 passage");

        // All four cardinal orientations produce a non-empty closed gate.
        for facing in ["north", "south", "east", "west"] {
            let boxes = closed_gate
                .special_boxes(&props(&[
                    ("minecraft:cardinal_direction", facing),
                    ("open_bit", "false"),
                ]))
                .unwrap()
                .unwrap();
            assert_eq!(boxes.len(), 3, "closed {facing} gate has posts + bar");
            let has_bar = boxes.iter().any(|b| {
                // The bar is the box whose height is 4/16 (6..10).
                (b.max[1] - b.min[1] - 4.0).abs() < 1e-6
            });
            assert!(has_bar, "closed {facing} gate includes a bar");
        }

        // Open gates are passable: collision_boxes_for matches special_boxes.
        for facing in ["north", "south", "east", "west"] {
            let collision = open_gate.collision_boxes_for(&props(&[
                ("minecraft:cardinal_direction", facing),
                ("open_bit", "true"),
            ]));
            assert_eq!(
                collision.len(),
                2,
                "open {facing} gate collision is posts only"
            );
        }
    }

    #[test]
    fn auto_collision_follows_shape_geometry() {
        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": {
                "a:slab_bottom": { "geometry": "slab_bottom", "occlusion": "full", "material": "opaque", "textures": "t" },
                "a:slab_top": { "geometry": "slab_top", "occlusion": "full", "material": "opaque", "textures": "t" },
                "a:stair": { "geometry": "stair_north", "occlusion": "full", "material": "opaque", "textures": "t" },
                "a:wall": { "geometry": "wall", "occlusion": "none", "material": "opaque", "textures": "t" },
                "a:fence": { "geometry": "fence", "occlusion": "none", "material": "opaque", "textures": "t" },
                "a:plant": { "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "t" }
            } }"#,
            "shapes.json",
        )
        .unwrap();
        let boxes = |name: &str| {
            table
                .get(name)
                .unwrap()
                .collision_boxes_for(&BTreeMap::new())
        };

        let bottom = boxes("a:slab_bottom");
        assert_eq!(bottom.len(), 1);
        assert_eq!(bottom[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(bottom[0].max, [16.0, 8.0, 16.0]);

        let top = boxes("a:slab_top");
        assert_eq!(top[0].min, [0.0, 8.0, 0.0]);
        assert_eq!(top[0].max, [16.0, 16.0, 16.0]);

        let stair = boxes("a:stair");
        assert_eq!(stair.len(), 2, "base slab + step");
        assert_eq!(stair[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(stair[0].max, [16.0, 8.0, 16.0]);
        assert_eq!(stair[1].min, [0.0, 8.0, 0.0]);
        assert_eq!(stair[1].max, [16.0, 16.0, 8.0]);

        let wall = boxes("a:wall");
        assert_eq!(wall.len(), 1);
        assert_eq!(wall[0].min, [4.0, 0.0, 4.0]);
        assert_eq!(wall[0].max, [12.0, 16.0, 12.0]);

        let fence = boxes("a:fence");
        assert_eq!(fence.len(), 1);
        assert_eq!(fence[0].min, [6.0, 0.0, 6.0]);
        assert_eq!(fence[0].max, [10.0, 16.0, 10.0]);

        assert!(boxes("a:plant").is_empty(), "plants do not collide");
    }

    #[test]
    fn tool_requirement_metadata_parses() {
        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": {
                "a:ore": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "hardness": 3.0, "tool": "pickaxe", "tool_tier": 2 },
                "a:dirt": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "tool": "shovel" },
                "a:plain": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t" }
            } }"#,
            "tools.json",
        )
        .unwrap();
        let ore = table.get("a:ore").unwrap();
        assert_eq!(ore.tool, Some(ToolClass::Pickaxe));
        assert_eq!(ore.tool_tier, 2);
        let dirt = table.get("a:dirt").unwrap();
        assert_eq!(dirt.tool, Some(ToolClass::Shovel));
        assert_eq!(dirt.tool_tier, 0);
        assert!(table.get("a:plain").unwrap().tool.is_none());
        assert!(BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": { "a:bad": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t", "tool": "wrench" } } }"#,
            "bad.json"
        )
        .is_err());
    }

    #[test]
    fn collision_and_interaction_metadata_parse() {
        let json = r##"{
            "format_version": "1.0.0",
            "blocks": {
                "a:auto":   { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t" },
                "a:plant":  { "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "t", "collision": "none" },
                "a:slab":   { "geometry": "slab_bottom", "occlusion": "none", "material": "opaque", "textures": "t",
                              "collision": [ { "min": [0,0,0], "max": [16,8,16] } ], "hardness": 2.5, "replaceable": true }
            }
        }"##;
        let t = BlockTable::from_str(json, "c.json").unwrap();
        let auto = t.get("a:auto").unwrap();
        assert_eq!(auto.collision_boxes().len(), 1);
        assert_eq!(auto.collision_boxes()[0].max, [16.0, 16.0, 16.0]);
        assert_eq!(auto.hardness, 1.0);
        assert!(!auto.replaceable);
        assert!(t.get("a:plant").unwrap().collision_boxes().is_empty());
        let slab = t.get("a:slab").unwrap();
        assert_eq!(slab.collision_boxes()[0].max[1], 8.0);
        assert_eq!(slab.hardness, 2.5);
        assert!(slab.replaceable);

        let bad = json.replace("[16,8,16]", "[16,8,8]");
        // max==min on y is not rejected (16..8 is); swap to an inverted box.
        let bad = bad.replace("[0,0,0]", "[0,9,0]");
        assert!(BlockTable::from_str(&bad, "c.json").is_err());
    }

    #[test]
    fn the_committed_fixture_table_parses() {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let path = format!("{manifest}/../../tests/reference/assets/fixtures/block_table.json");
        let src = std::fs::read_to_string(&path).expect("fixture table exists");
        let table = BlockTable::from_str(&src, &path).expect("fixture table parses");
        assert!(table.len() >= 4);
    }
}

#[cfg(test)]
mod door_trapdoor_tests {
    use super::*;

    const TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:door": { "geometry": "door", "occlusion": "none", "material": "opaque", "textures": "face_side" },
            "bread:trapdoor": { "geometry": "trapdoor", "occlusion": "none", "material": "opaque", "textures": "face_side" }
        }
    }"#;

    fn table() -> BlockTable {
        BlockTable::from_str(TABLE, "t.json").unwrap()
    }

    fn props(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn only(v: Option<Result<Vec<StateBox>, String>>) -> StateBox {
        v.unwrap().unwrap().into_iter().next().unwrap()
    }

    #[test]
    fn door_closed_north_is_a_north_edge_panel() {
        let b = only(
            table()
                .get("bread:door")
                .unwrap()
                .special_boxes(&props(&[("facing", "north"), ("open_bit", "false")])),
        );
        assert_eq!(b.min, [0.0, 0.0, 0.0]);
        assert_eq!(b.max, [16.0, 16.0, 3.0]);
    }

    #[test]
    fn door_open_east_right_hinge_rotates_to_the_hinge_edge() {
        let b = only(table().get("bread:door").unwrap().special_boxes(&props(&[
            ("facing", "east"),
            ("open_bit", "true"),
            ("door_hinge_bit", "true"),
        ])));
        assert_eq!(b.min, [0.0, 0.0, 13.0]);
        assert_eq!(b.max, [16.0, 16.0, 16.0]);
    }

    #[test]
    fn trapdoor_closed_top_is_a_top_panel() {
        let b = only(
            table()
                .get("bread:trapdoor")
                .unwrap()
                .special_boxes(&props(&[
                    ("open_bit", "false"),
                    ("upside_down_bit", "true"),
                ])),
        );
        assert_eq!(b.min, [0.0, 13.0, 0.0]);
        assert_eq!(b.max, [16.0, 16.0, 16.0]);
    }

    #[test]
    fn trapdoor_open_south_rotates_to_the_south_edge() {
        let b = only(
            table()
                .get("bread:trapdoor")
                .unwrap()
                .special_boxes(&props(&[("facing", "south"), ("open_bit", "true")])),
        );
        assert_eq!(b.min, [0.0, 0.0, 13.0]);
        assert_eq!(b.max, [16.0, 16.0, 16.0]);
    }

    #[test]
    fn malformed_door_facing_is_an_error() {
        assert!(
            table()
                .get("bread:door")
                .unwrap()
                .special_boxes(&props(&[("facing", "up")]))
                .unwrap()
                .is_err()
        );
    }
}

#[cfg(test)]
mod composter_tests {
    use super::*;

    const TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": {
            "bread:composter": { "geometry": "composter", "occlusion": "none", "material": "opaque", "textures": "face_side" }
        }
    }"#;

    fn boxes(level: &str) -> Vec<StateBox> {
        let table = BlockTable::from_str(TABLE, "t.json").unwrap();
        let props = BTreeMap::from([("composter_fill_level".to_string(), level.to_string())]);
        table
            .get("bread:composter")
            .unwrap()
            .special_boxes(&props)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn composter_empty_is_a_shallow_base_with_walls() {
        let b = boxes("0");
        assert_eq!(b.len(), 5);
        assert_eq!(b[0].max, [16.0, 2.0, 16.0]);
    }

    #[test]
    fn composter_half_full_raises_the_fill() {
        let b = boxes("4");
        assert_eq!(b[0].max, [16.0, 9.0, 16.0]);
    }

    #[test]
    fn composter_full_is_the_tallest_fill() {
        let b = boxes("8");
        assert_eq!(b[0].max, [16.0, 17.0, 16.0]);
    }

    #[test]
    fn composter_fill_level_is_clamped() {
        // Out-of-range clamps to 0..=8; 99 -> 8.
        let b = boxes("99");
        assert_eq!(b[0].max, [16.0, 17.0, 16.0]);
    }
}

#[cfg(test)]
mod cake_tests {
    use super::*;

    const TABLE: &str = r#"{
        "format_version": "1.0.0",
        "blocks": { "bread:cake": { "geometry": "cake", "occlusion": "none", "material": "opaque", "textures": "face_side" } }
    }"#;

    fn cake(bites: &str) -> StateBox {
        let table = BlockTable::from_str(TABLE, "t.json").unwrap();
        let props = BTreeMap::from([("bite_counter".to_string(), bites.to_string())]);
        table
            .get("bread:cake")
            .unwrap()
            .special_boxes(&props)
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .unwrap()
    }

    #[test]
    fn cake_whole_spans_the_cell() {
        let b = cake("0");
        assert_eq!(b.min, [1.0, 0.0, 1.0]);
        assert_eq!(b.max, [15.0, 8.0, 15.0]);
    }

    #[test]
    fn cake_bites_shrink_from_the_left() {
        assert_eq!(cake("3").min, [7.0, 0.0, 1.0]);
        assert_eq!(cake("6").min, [13.0, 0.0, 1.0]);
    }

    #[test]
    fn cake_bites_are_clamped() {
        assert_eq!(cake("99").min, [13.0, 0.0, 1.0]);
    }
}

#[cfg(test)]
mod translucent_loader_tests {
    use super::*;

    #[test]
    fn translucent_material_is_accepted_by_the_loader() {
        let table = BlockTable::from_str(
            r#"{"format_version":"1.0.0","blocks":{"bread:translucent":{"geometry":"cube","occlusion":"none","material":"translucent","textures":"face_side"}}}"#,
            "t.json",
        )
        .unwrap();
        let def = table.get("bread:translucent").unwrap();
        assert_eq!(def.material, BlockMaterial::Translucent);
    }
}
