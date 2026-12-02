//! Entity render-instance construction (Phase 6 entity rendering foundation).
//!
//! Pure mapping from authoritative `bread_world::Entity` records to render
//! instances (position, model half-extents, tile, tint, baked light). Keeps
//! authoritative simulation separate from interpolated render state. BREAD-defined
//! presentation; not a Bedrock entity-model parity claim.

use bread_render::{EntityInstance, FaceUv};
use bread_world::Entity;

/// Minimal model interface: per-kind box half-extents (world units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityModel {
    pub half_extents: [f32; 3],
}

impl Default for EntityModel {
    fn default() -> Self {
        Self {
            half_extents: [0.4, 0.9, 0.4],
        }
    }
}

/// Resolve the model for an entity kind (default box; future: kind→model map).
pub fn model_for(_kind: &str) -> EntityModel {
    EntityModel::default()
}

/// Build render instances for entities, interpolating position by `alpha`
/// (0 = previous, 1 = current). `tile` is the atlas tile; `light_at` returns
/// baked block/sky light (0-15) at a position.
pub fn build_instances(
    entities: &[Entity],
    prev: &std::collections::HashMap<bread_world::EntityId, [f64; 3]>,
    alpha: f32,
    tile: FaceUv,
    light_at: impl Fn([f64; 3]) -> u8,
) -> Vec<EntityInstance> {
    let a = alpha.clamp(0.0, 1.0);
    entities
        .iter()
        .map(|e| {
            let p = prev.get(&e.id).copied().unwrap_or(e.position);
            let pos = [
                (p[0] + (e.position[0] - p[0]) * a as f64) as f32,
                (p[1] + (e.position[1] - p[1]) * a as f64) as f32,
                (p[2] + (e.position[2] - p[2]) * a as f64) as f32,
            ];
            let level = light_at(e.position).min(15) as u32;
            let l = (level * 17).min(255) as u8;
            EntityInstance {
                position: pos,
                half_extents: model_for(&e.kind).half_extents,
                uv: tile,
                tint: [255, 255, 255, 255],
                light: [l, 0, 0, 0],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_world::EntityId;

    fn e(id: u64, pos: [f64; 3]) -> Entity {
        Entity {
            id: EntityId(id),
            kind: "test".into(),
            position: pos,
            velocity: [0.0; 3],
        }
    }

    #[test]
    fn interpolates_position() {
        let ents = [e(0, [10.0, 1.0, 0.0])];
        let prev = std::collections::HashMap::from([(EntityId(0), [0.0, 1.0, 0.0])]);
        let a = build_instances(&ents, &prev, 0.5, FaceUv::FULL, |_| 15);
        assert!((a[0].position[0] - 5.0).abs() < 1e-6);
        assert_eq!(a[0].light, [255, 0, 0, 0]);
    }

    #[test]
    fn uses_current_when_no_prev() {
        let ents = [e(1, [3.0, 1.0, 0.0])];
        let a = build_instances(&ents, &Default::default(), 0.0, FaceUv::FULL, |_| 0);
        assert!((a[0].position[0] - 3.0).abs() < 1e-6);
        assert_eq!(a[0].light, [0, 0, 0, 0]);
    }
}
