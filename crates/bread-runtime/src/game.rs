//! Fixture world game — the engine's first full frame assembly.
//!
//! `Game` owns the authoritative world, the block art resolve, and the
//! incremental mesher. It holds no GPU resources: the platform layer
//! (bread-android) passes loaded pack data in, drives frame updates, and
//! owns the `RenderWorld`.
//!
//! Wiring: APK assets → `AtlasImage` + `BlockTable` (bread-android) →
//! `Game` → `SectionMesher` → meshes → `RenderWorld` (bread-render).

use bread_core::grid::{BlockPos, SectionPos};
use bread_render::{BlockArt, PerspectiveCamera, SectionMesher, SectionMeshes};
use bread_resources::{AtlasImage, BlockTable};
use bread_world::{StateId, StateRegistry, World, build_fixture_world, fixture_registry};
use glam::{Mat4, Vec3};

use crate::error::RuntimeError;

/// The shared fixture world, wired to everything the engine needs for a
/// complete frame without any platform concepts.
pub struct Game {
    /// Authoritative world (fixture island). Renderer never owns it.
    pub world: World,
    /// Fixture registry (air = 0, then bread:* blocks in registration order).
    pub registry: StateRegistry,
    art: BlockArt,
    mesher: SectionMesher,
    camera_eye: Vec3,
    camera_target: Vec3,
    fov_y_radians: f32,
    clear_color: [f64; 4],
}

impl Game {
    /// Build the fixture world: registry, island, block art, mesher.
    pub fn new(table: &BlockTable, atlas: &AtlasImage) -> Result<Self, RuntimeError> {
        let registry = fixture_registry();

        let mut world = World::new(StateId(0));
        build_fixture_world(&mut world, &registry);

        let mut warnings = Vec::new();
        let art = BlockArt::resolve(&registry, table, atlas, &mut warnings);
        for warning in &warnings {
            tracing::warn!("block art: {warning}");
        }
        tracing::info!(
            registered = registry.len(),
            resolved = art.resolved_count(),
            world_revision = world.revision(),
            "fixture world built"
        );

        let sections = [
            SectionPos::new(0, 0, 0),
            SectionPos::new(1, 0, 0),
            SectionPos::new(0, 0, 1),
            SectionPos::new(1, 0, 1),
        ];
        let mut mesher = SectionMesher::new();
        mesher.mark_all_dirty(sections);

        Ok(Self {
            world,
            registry,
            art,
            mesher,
            camera_eye: Vec3::new(26.0, 17.0, 26.5),
            camera_target: Vec3::new(12.0, 2.6, 12.0),
            fov_y_radians: 55.0_f32.to_radians(),
            clear_color: [0.055, 0.075, 0.14, 1.0],
        })
    }

    /// Camera pose for the fixture view (single source — all callers frame identically).
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        PerspectiveCamera::look_at(
            self.camera_eye,
            self.camera_target,
            self.fov_y_radians,
            aspect,
            0.1,
            200.0,
        )
        .expect("fixture camera is valid")
        .view_projection()
    }

    /// Clear color for the fixture view.
    pub fn clear_color(&self) -> [f64; 4] {
        self.clear_color
    }

    /// Re-mesh dirty sections; returns only what changed this tick.
    pub fn frame_update(&mut self) -> Vec<(SectionPos, SectionMeshes)> {
        self.mesher
            .mesh_dirty(&self.world, &self.art)
            .into_iter()
            .map(|(section, meshes, stats)| {
                if stats.faces_emitted > 0 {
                    tracing::debug!(
                        section = ?section,
                        faces = stats.faces_emitted,
                        culled = stats.faces_culled,
                        verts = stats.vertices,
                        "section meshed"
                    );
                }
                (section, meshes)
            })
            .collect()
    }

    /// Change a single block (no gameplay yet; used by tooling/tests and
    /// future input handling). Returns whether the write had an effect.
    pub fn set_block(&mut self, pos: BlockPos, state: StateId) -> Result<bool, RuntimeError> {
        let changed = self.world.set_block(pos, state)?.is_some();
        if changed {
            self.mesher.notify_changed(pos);
        }
        Ok(changed)
    }
}
