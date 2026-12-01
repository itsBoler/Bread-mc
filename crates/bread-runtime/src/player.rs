//! Deterministic player controller: AABB collision, gravity, jump, look.
//!
//! Bedrock's exact movement constants and tick ordering are not published.
//! The defaults here are BREAD-defined approximations (community-observed
//! magnitudes only) and are configurable; they are **INFERRED**, not a
//! parity claim. The controller never touches rendering or platform input:
//! callers supply [`PlayerInput`] per fixed tick.

use bread_core::grid::BlockPos;
use bread_resources::CollisionBox;
use bread_world::{StateId, World};

/// Distance between player collisions and block faces.
const CONTACT_EPSILON: f64 = 1e-7;

/// One fixed simulation tick at the default 20 Hz rate.
pub const PLAYER_TICK_SECONDS: f64 = 0.05;

/// Tunable movement constants. All values are BREAD-defined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerConfig {
    /// Hitbox width/depth (blocks).
    pub width: f64,
    /// Hitbox height (blocks).
    pub height: f64,
    /// Eye offset above the feet (blocks).
    pub eye_height: f64,
    /// Horizontal speed (blocks/second).
    pub walk_speed: f64,
    /// Downward acceleration (blocks/second²).
    pub gravity: f64,
    /// Upward speed applied on a grounded jump (blocks/second).
    pub jump_speed: f64,
    /// Downward speed clamp (blocks/second).
    pub terminal_velocity: f64,
    /// Maximum displacement per collision sub-step (blocks).
    pub max_substep: f64,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            width: 0.6,
            height: 1.8,
            eye_height: 1.62,
            walk_speed: 4.317,
            gravity: 28.0,
            jump_speed: 8.4,
            terminal_velocity: 60.0,
            max_substep: 0.25,
        }
    }
}

/// Authoritative player state. Position is the feet centre in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    /// Radians; 0 looks north (−Z), positive turns left.
    pub yaw: f32,
    /// Radians; positive looks up.
    pub pitch: f32,
    pub on_ground: bool,
}

impl Player {
    pub fn new(position: [f64; 3]) -> Self {
        Self {
            position,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
        }
    }

    pub fn eye_position(&self, config: &PlayerConfig) -> [f64; 3] {
        [
            self.position[0],
            self.position[1] + config.eye_height,
            self.position[2],
        ]
    }

    /// Normalised look direction.
    pub fn forward(&self) -> [f64; 3] {
        let cp = self.pitch.cos() as f64;
        [
            -(self.yaw.sin() as f64) * cp,
            self.pitch.sin() as f64,
            -(self.yaw.cos() as f64) * cp,
        ]
    }

    /// Axis-aligned hitbox `(min, max)` at the current position.
    pub fn aabb(&self, config: &PlayerConfig) -> ([f64; 3], [f64; 3]) {
        let half = config.width / 2.0;
        (
            [
                self.position[0] - half,
                self.position[1],
                self.position[2] - half,
            ],
            [
                self.position[0] + half,
                self.position[1] + config.height,
                self.position[2] + half,
            ],
        )
    }
}

/// Per-tick intent. Movement axes are in [-1, 1]; look deltas are radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerInput {
    /// Forward/backward intent (+1 = forward).
    pub forward: f32,
    /// Right/left intent (+1 = right).
    pub strafe: f32,
    pub jump: bool,
    pub yaw_delta: f32,
    pub pitch_delta: f32,
}

/// Outcome of one controller tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerTickResult {
    pub moved: bool,
    pub on_ground: bool,
    pub position: [f64; 3],
}

/// Owns the player and the per-state collision table.
pub struct PlayerController {
    config: PlayerConfig,
    player: Player,
    colliders: Vec<Vec<CollisionBox>>,
}

impl PlayerController {
    pub fn new(config: PlayerConfig, spawn: [f64; 3]) -> Self {
        Self {
            config,
            player: Player::new(spawn),
            colliders: Vec::new(),
        }
    }

    pub fn with_colliders(
        config: PlayerConfig,
        spawn: [f64; 3],
        colliders: Vec<Vec<CollisionBox>>,
    ) -> Self {
        Self {
            config,
            player: Player::new(spawn),
            colliders,
        }
    }

    pub fn config(&self) -> &PlayerConfig {
        &self.config
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    pub fn player_mut(&mut self) -> &mut Player {
        &mut self.player
    }

    pub fn set_colliders(&mut self, colliders: Vec<Vec<CollisionBox>>) {
        self.colliders = colliders;
    }

    /// Whether a block state has any solid collision box.
    pub fn is_solid_state(&self, state: StateId) -> bool {
        self.colliders
            .get(state.0 as usize)
            .is_some_and(|boxes| !boxes.is_empty())
    }

    /// Accumulate look intent outside the fixed tick (touch is event-driven).
    pub fn apply_look(&mut self, yaw_delta: f32, pitch_delta: f32) {
        let tau = std::f32::consts::TAU;
        self.player.yaw = (self.player.yaw + yaw_delta).rem_euclid(tau);
        let limit = std::f32::consts::FRAC_PI_2 - 1e-4;
        self.player.pitch = (self.player.pitch + pitch_delta).clamp(-limit, limit);
    }

    pub fn tick(&mut self, world: &World, input: PlayerInput) -> PlayerTickResult {
        self.tick_with_dt(world, input, PLAYER_TICK_SECONDS)
    }

    pub fn tick_with_dt(&mut self, world: &World, input: PlayerInput, dt: f64) -> PlayerTickResult {
        let start = self.player.position;
        self.apply_look(input.yaw_delta, input.pitch_delta);

        // Horizontal intent is applied directly (no acceleration model yet;
        // Bedrock's exact acceleration is UNKNOWN for BREAD).
        let yaw = self.player.yaw as f64;
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        let forward = [-sin_yaw, -cos_yaw];
        let right = [cos_yaw, -sin_yaw];
        let mut vx = forward[0] * input.forward as f64 + right[0] * input.strafe as f64;
        let mut vz = forward[1] * input.forward as f64 + right[1] * input.strafe as f64;
        let len = (vx * vx + vz * vz).sqrt();
        if len > 1.0 {
            vx /= len;
            vz /= len;
        }
        self.player.velocity[0] = vx * self.config.walk_speed;
        self.player.velocity[2] = vz * self.config.walk_speed;

        if input.jump && self.player.on_ground {
            self.player.velocity[1] = self.config.jump_speed;
            self.player.on_ground = false;
        }
        self.player.velocity[1] = (self.player.velocity[1] - self.config.gravity * dt)
            .max(-self.config.terminal_velocity);

        let delta = [
            self.player.velocity[0] * dt,
            self.player.velocity[1] * dt,
            self.player.velocity[2] * dt,
        ];
        let max_delta = delta.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        let steps = ((max_delta / self.config.max_substep).ceil() as u32).max(1);
        let step = 1.0 / steps as f64;

        let mut pos = self.player.position;
        let mut grounded = false;
        let mut hit = [false; 3];
        for _ in 0..steps {
            // Y first so a landing is resolved before horizontal movement.
            let dy = delta[1] * step;
            if move_axis(&mut pos, &self.config, &self.colliders, world, 1, dy) {
                hit[1] = true;
                if dy <= 0.0 {
                    grounded = true;
                }
            }
            if move_axis(
                &mut pos,
                &self.config,
                &self.colliders,
                world,
                0,
                delta[0] * step,
            ) {
                hit[0] = true;
            }
            if move_axis(
                &mut pos,
                &self.config,
                &self.colliders,
                world,
                2,
                delta[2] * step,
            ) {
                hit[2] = true;
            }
        }

        if hit[0] {
            self.player.velocity[0] = 0.0;
        }
        if hit[2] {
            self.player.velocity[2] = 0.0;
        }
        if hit[1] {
            self.player.velocity[1] = 0.0;
        }
        self.player.on_ground = grounded;
        self.player.position = pos;

        PlayerTickResult {
            moved: pos != start,
            on_ground: grounded,
            position: pos,
        }
    }
}

/// Build the per-state collision table from the canonical registry and the
/// resource block table. Missing entries collide as empty space.
pub fn build_collision_table(
    registry: &bread_world::StateRegistry,
    table: &bread_resources::BlockTable,
) -> Vec<Vec<CollisionBox>> {
    (0..registry.len())
        .map(|i| {
            let id = StateId(i as u16);
            let Some(state) = registry.state(id) else {
                return Vec::new();
            };
            table
                .get_for_state(&state.name)
                .map(|def| def.collision_boxes_for(&state.properties))
                .unwrap_or_default()
        })
        .collect()
}

fn aabb_at(position: [f64; 3], config: &PlayerConfig) -> ([f64; 3], [f64; 3]) {
    let half = config.width / 2.0;
    (
        [position[0] - half, position[1], position[2] - half],
        [
            position[0] + half,
            position[1] + config.height,
            position[2] + half,
        ],
    )
}

fn overlaps(pmin: [f64; 3], pmax: [f64; 3], bmin: [f64; 3], bmax: [f64; 3]) -> bool {
    (0..3).all(|i| pmin[i] < bmax[i] - CONTACT_EPSILON && pmax[i] > bmin[i] + CONTACT_EPSILON)
}

/// Move one axis and clamp against every overlapping block collision box.
/// Returns whether a collision limited the movement.
pub fn move_axis(
    position: &mut [f64; 3],
    config: &PlayerConfig,
    colliders: &[Vec<CollisionBox>],
    world: &World,
    axis: usize,
    delta: f64,
) -> bool {
    if delta == 0.0 {
        return false;
    }
    let mut pos = *position;
    pos[axis] += delta;
    let (min, max) = aabb_at(pos, config);
    let x0 = min[0].floor() as i32;
    let x1 = (max[0] - CONTACT_EPSILON).floor() as i32;
    let y0 = min[1].floor() as i32;
    let y1 = (max[1] - CONTACT_EPSILON).floor() as i32;
    let z0 = min[2].floor() as i32;
    let z1 = (max[2] - CONTACT_EPSILON).floor() as i32;

    let offset = if axis == 1 {
        if delta > 0.0 { config.height } else { 0.0 }
    } else {
        config.width / 2.0
    };

    let mut collided = false;
    for bx in x0..=x1 {
        for by in y0..=y1 {
            for bz in z0..=z1 {
                let state = world.get_block(BlockPos::new(bx, by, bz));
                let Some(boxes) = colliders.get(state.0 as usize) else {
                    continue;
                };
                for b in boxes {
                    let bmin = [
                        bx as f64 + b.min[0] as f64 / 16.0,
                        by as f64 + b.min[1] as f64 / 16.0,
                        bz as f64 + b.min[2] as f64 / 16.0,
                    ];
                    let bmax = [
                        bx as f64 + b.max[0] as f64 / 16.0,
                        by as f64 + b.max[1] as f64 / 16.0,
                        bz as f64 + b.max[2] as f64 / 16.0,
                    ];
                    let (pmin, pmax) = aabb_at(pos, config);
                    if !overlaps(pmin, pmax, bmin, bmax) {
                        continue;
                    }
                    if delta > 0.0 {
                        let limit = bmin[axis] - offset - CONTACT_EPSILON;
                        if limit < pos[axis] {
                            pos[axis] = limit;
                            collided = true;
                        }
                    } else {
                        let limit = bmax[axis] + offset + CONTACT_EPSILON;
                        if limit > pos[axis] {
                            pos[axis] = limit;
                            collided = true;
                        }
                    }
                }
            }
        }
    }
    *position = pos;
    collided
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_core::grid::BlockPos;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    fn full_cube() -> CollisionBox {
        CollisionBox {
            min: [0.0, 0.0, 0.0],
            max: [16.0, 16.0, 16.0],
        }
    }

    fn slab() -> CollisionBox {
        CollisionBox {
            min: [0.0, 0.0, 0.0],
            max: [16.0, 8.0, 16.0],
        }
    }

    fn controller(colliders: Vec<CollisionBox>, spawn: [f64; 3]) -> PlayerController {
        PlayerController::with_colliders(
            PlayerConfig::default(),
            spawn,
            vec![Vec::new(), colliders],
        )
    }

    fn floor_world() -> World {
        let mut world = World::new(AIR);
        for x in -4..=8 {
            for z in -4..=4 {
                world.set_block(BlockPos::new(x, 0, z), STONE).unwrap();
            }
        }
        world
    }

    fn ticks(c: &mut PlayerController, world: &World, n: usize, input: PlayerInput) {
        for _ in 0..n {
            c.tick(world, input);
        }
    }

    #[test]
    fn gravity_lands_on_floor_and_reports_grounded() {
        let world = floor_world();
        let mut c = controller(vec![full_cube()], [0.5, 3.0, 0.5]);
        ticks(&mut c, &world, 60, PlayerInput::default());
        assert!(c.player().on_ground);
        assert!((c.player().position[1] - 1.0).abs() < 1e-6);
        assert_eq!(c.player().velocity[1], 0.0);
        assert!((c.player().position[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wall_stops_horizontal_motion_at_half_width() {
        let mut world = floor_world();
        for z in -1..=1 {
            world.set_block(BlockPos::new(3, 1, z), STONE).unwrap();
        }
        let mut c = controller(vec![full_cube()], [1.0, 1.0, 0.5]);
        c.player_mut().yaw = -std::f32::consts::FRAC_PI_2; // look +X
        ticks(
            &mut c,
            &world,
            60,
            PlayerInput {
                forward: 1.0,
                ..PlayerInput::default()
            },
        );
        assert!(
            (c.player().position[0] - 2.7).abs() < 1e-6,
            "stopped at wall face minus half width: {}",
            c.player().position[0]
        );
        assert_eq!(c.player().velocity[0], 0.0);
    }

    #[test]
    fn jump_lifts_player_and_returns_to_ground() {
        let world = floor_world();
        let mut c = controller(vec![full_cube()], [0.5, 1.0, 0.5]);
        c.tick(&world, PlayerInput::default());
        assert!(c.player().on_ground);
        let base = c.player().position[1];
        c.tick(
            &world,
            PlayerInput {
                jump: true,
                ..PlayerInput::default()
            },
        );
        assert!(c.player().position[1] > base);
        assert!(!c.player().on_ground);
        ticks(&mut c, &world, 60, PlayerInput::default());
        assert!(c.player().on_ground);
        assert!((c.player().position[1] - base).abs() < 1e-6);
    }

    #[test]
    fn ceiling_stops_upward_motion() {
        let mut world = floor_world();
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(BlockPos::new(x, 3, z), STONE).unwrap();
            }
        }
        let mut c = controller(vec![full_cube()], [0.5, 1.0, 0.5]);
        ticks(&mut c, &world, 40, PlayerInput::default());
        c.tick(
            &world,
            PlayerInput {
                jump: true,
                ..PlayerInput::default()
            },
        );
        for _ in 0..12 {
            c.tick(&world, PlayerInput::default());
        }
        assert!(
            c.player().position[1] <= 1.2 + 1e-6,
            "head must stop at ceiling bottom: {}",
            c.player().position[1]
        );
    }

    #[test]
    fn partial_slab_lands_at_half_height() {
        let mut world = World::new(AIR);
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(BlockPos::new(x, 0, z), STONE).unwrap();
            }
        }
        let mut c = controller(vec![slab()], [0.5, 3.0, 0.5]);
        ticks(&mut c, &world, 60, PlayerInput::default());
        assert!(c.player().on_ground);
        assert!((c.player().position[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn movement_is_deterministic_for_identical_inputs() {
        let world = floor_world();
        let mut a = controller(vec![full_cube()], [0.5, 1.0, 0.5]);
        let mut b = controller(vec![full_cube()], [0.5, 1.0, 0.5]);
        for i in 0..40 {
            let input = PlayerInput {
                forward: if i % 2 == 0 { 1.0 } else { -0.5 },
                strafe: if i % 3 == 0 { 0.25 } else { 0.0 },
                jump: i % 7 == 0,
                yaw_delta: 0.01,
                pitch_delta: -0.002,
            };
            a.tick(&world, input);
            b.tick(&world, input);
        }
        assert_eq!(a.player(), b.player());
    }

    #[test]
    fn look_clamps_pitch_and_wraps_yaw() {
        let world = floor_world();
        let mut c = controller(vec![full_cube()], [0.5, 1.0, 0.5]);
        c.apply_look(0.0, 100.0);
        assert!(c.player().pitch <= std::f32::consts::FRAC_PI_2);
        assert!(c.player().pitch >= -std::f32::consts::FRAC_PI_2);
        c.apply_look(100.0, -100.0);
        assert!(c.player().yaw >= 0.0);
        assert!(c.player().yaw < std::f32::consts::TAU);
        let _ = world;
    }

    #[test]
    fn collision_table_is_built_from_registry_and_block_definitions() {
        use bread_resources::BlockTable;
        use bread_world::StateRegistry;

        let table = BlockTable::from_str(
            r#"{ "format_version": "1.0.0", "blocks": {
                "minecraft:air": { "geometry": "cross", "occlusion": "none", "material": "cutout", "textures": "t" },
                "minecraft:stone": { "geometry": "cube", "occlusion": "full", "material": "opaque", "textures": "t" },
                "minecraft:slab": { "geometry": "slab_bottom", "occlusion": "full", "material": "opaque", "textures": "t" }
            } }"#,
            "collision.json",
        )
        .unwrap();
        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("minecraft:stone").unwrap();
        registry.register("minecraft:slab").unwrap();
        let colliders = build_collision_table(&registry, &table);
        assert_eq!(colliders.len(), 3);
        assert!(colliders[0].is_empty(), "air");
        assert_eq!(colliders[1].len(), 1, "full cube");
        assert_eq!(colliders[1][0].max, [16.0, 16.0, 16.0]);
        assert_eq!(colliders[2].len(), 1, "bottom slab");
        assert_eq!(colliders[2][0].max, [16.0, 8.0, 16.0]);
    }

    #[test]
    fn forward_vector_matches_yaw() {
        let p = Player::new([0.0; 3]);
        assert!((p.forward()[2] + 1.0).abs() < 1e-9, "yaw 0 looks −Z");
        let mut q = p;
        q.yaw = -std::f32::consts::FRAC_PI_2;
        assert!((q.forward()[0] - 1.0).abs() < 1e-6, "yaw −90° looks +X");
    }
}
