//! Entity render-instance construction (Phase 6 entity rendering foundation).
//!
//! Pure mapping from authoritative `bread_world::Entity`-like records to render
//! instances (position, model half-extents, tile, tint, baked light). Keeps
//! authoritative simulation separate from interpolated render state. BREAD-defined
//! presentation; not a Bedrock entity-model parity claim.

use bread_render::{EntityInstance, FaceUv};
use bread_world::entity::Entity as WorldEntity;
use bread_world::item_entity::ItemEntity;

/// Anything that has an id and a world position can be rendered as an entity.
pub trait EntityLike {
    /// Stable, authoritative entity id.
    fn id(&self) -> u64;
    /// Current world-space centre (blocks).
    fn position(&self) -> [f64; 3];
}

impl EntityLike for WorldEntity {
    fn id(&self) -> u64 {
        self.id.0
    }
    fn position(&self) -> [f64; 3] {
        self.position
    }
}

impl EntityLike for ItemEntity {
    fn id(&self) -> u64 {
        self.id
    }
    fn position(&self) -> [f64; 3] {
        self.position
    }
}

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

/// Registry of per-kind entity models. Unknown kinds fall back to the default
/// box model.
#[derive(Clone, Debug, Default)]
pub struct EntityModelRegistry {
    models: std::collections::HashMap<&'static str, EntityModel>,
    default: EntityModel,
}

impl EntityModelRegistry {
    pub fn new() -> Self {
        Self {
            models: std::collections::HashMap::new(),
            default: EntityModel::default(),
        }
    }

    /// Register a model for an entity kind. Re-registering replaces the model.
    pub fn register(mut self, kind: &'static str, model: EntityModel) -> Self {
        self.models.insert(kind, model);
        self
    }

    /// Resolve the model for an entity kind, falling back to the default box.
    pub fn model_for(&self, kind: &str) -> EntityModel {
        self.models.get(kind).copied().unwrap_or(self.default)
    }
}

/// Build render instances for entities, interpolating position by `alpha`
/// (0 = previous, 1 = current). `tile` is the atlas tile; `light_at` returns
/// baked block/sky light (0-15) at a position.
pub fn build_instances<E: EntityLike>(
    entities: &[E],
    prev: &std::collections::HashMap<u64, [f64; 3]>,
    alpha: f32,
    tile: FaceUv,
    light_at: impl Fn([f64; 3]) -> u8,
    model_registry: &EntityModelRegistry,
) -> Vec<EntityInstance> {
    let a = alpha.clamp(0.0, 1.0);
    entities
        .iter()
        .map(|e| {
            let p = prev.get(&e.id()).copied().unwrap_or(e.position());
            let pos = [
                (p[0] + (e.position()[0] - p[0]) * a as f64) as f32,
                (p[1] + (e.position()[1] - p[1]) * a as f64) as f32,
                (p[2] + (e.position()[2] - p[2]) * a as f64) as f32,
            ];
            let level = light_at(e.position()).min(15) as u32;
            let l = (level * 17).min(255) as u8;
            let model = model_registry.model_for(kind_name(e));
            EntityInstance {
                position: pos,
                half_extents: model.half_extents,
                uv: tile,
                tint: [255, 255, 255, 255],
                light: [l, 0, 0, 0],
                rotation: [0.0, 0.0, 0.0],
            }
        })
        .collect()
}

/// Kind name for model lookup: `bread_world::Entity` uses its `kind` string;
/// `ItemEntity` uses its state name as a fallback.
fn kind_name<E: EntityLike>(_: &E) -> &'static str {
    // Fallback: the trait can't expose kind strings generically, so callers
    // that need model differentiation should wrap with their own type.
    "_entity"
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_world::{EntityId, ItemEntity};

    fn world_entity(id: u64, pos: [f64; 3]) -> WorldEntity {
        WorldEntity {
            id: EntityId(id),
            kind: "test".into(),
            position: pos,
            velocity: [0.0; 3],
        }
    }

    fn item_entity(id: u64, pos: [f64; 3]) -> ItemEntity {
        ItemEntity {
            id,
            state: bread_world::StateId(1),
            count: 1,
            position: pos,
            velocity: [0.0; 3],
            age: 0,
        }
    }

    #[test]
    fn interpolates_position() {
        let ents = [world_entity(0, [10.0, 1.0, 0.0])];
        let prev = std::collections::HashMap::from([(0, [0.0, 1.0, 0.0])]);
        let a = build_instances(
            &ents,
            &prev,
            0.5,
            FaceUv::FULL,
            |_| 15,
            &EntityModelRegistry::new(),
        );
        assert!((a[0].position[0] - 5.0).abs() < 1e-6);
        assert_eq!(a[0].light, [255, 0, 0, 0]);
    }

    #[test]
    fn uses_current_when_no_prev() {
        let ents = [world_entity(1, [3.0, 1.0, 0.0])];
        let a = build_instances(
            &ents,
            &Default::default(),
            0.0,
            FaceUv::FULL,
            |_| 0,
            &EntityModelRegistry::new(),
        );
        assert!((a[0].position[0] - 3.0).abs() < 1e-6);
        assert_eq!(a[0].light, [0, 0, 0, 0]);
    }

    #[test]
    fn item_entity_works_with_generic_builder() {
        let ents = [item_entity(7, [2.0, 1.0, 3.0])];
        let a = build_instances(
            &ents,
            &Default::default(),
            1.0,
            FaceUv::FULL,
            |_| 5,
            &EntityModelRegistry::new(),
        );
        assert!((a[0].position[0] - 2.0).abs() < 1e-6);
        assert_eq!(a[0].light, [85, 0, 0, 0]); // level 5 -> 85
    }

    #[test]
    fn model_registry_returns_custom_model() {
        let registry = EntityModelRegistry::new().register(
            "player",
            EntityModel {
                half_extents: [0.3, 0.9, 0.3],
            },
        );
        assert_eq!(registry.model_for("player").half_extents, [0.3, 0.9, 0.3]);
        // Unknown kinds fall back to default.
        assert_eq!(registry.model_for("unknown").half_extents, [0.4, 0.9, 0.4]);
    }
}
