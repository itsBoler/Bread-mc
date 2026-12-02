//! Entity box meshes (Phase 6 entity rendering foundation).
//!
//! A minimal, model-driven box representation: each entity instance carries a
//! world position, half-extents (model size), atlas tile, and tint. This is
//! BREAD-defined presentation, not a Bedrock entity-model parity claim. The
//! interface supports different geometry per kind in future work.

use crate::mesh::FaceUv;
use crate::vertex::Vertex;
use glam::{Quat, Vec3};

/// One entity instance to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityInstance {
    /// Entity centre (world units).
    pub position: [f32; 3],
    /// Half-extents of the entity box (world units).
    pub half_extents: [f32; 3],
    /// Atlas tile used on every face.
    pub uv: FaceUv,
    /// RGBA tint.
    pub tint: [u8; 4],
    /// Baked light in `.x` (0-255); 255 = fully lit.
    pub light: [u8; 4],
    /// Yaw/pitch/roll rotation in radians, applied around the entity centre.
    /// BREAD-defined presentation; exact semantics are engine-specific.
    pub rotation: [f32; 3],
}

/// Build one mesh containing all entity boxes.
pub fn build_entity_mesh(entities: &[EntityInstance]) -> crate::mesh::Mesh {
    let mut mesh = crate::mesh::Mesh::with_capacity(entities.len() * 24, entities.len() * 36);
    for e in entities {
        let [cx, cy, cz] = e.position;
        let [hx, hy, hz] = e.half_extents;
        let min = [cx - hx, cy - hy, cz - hz];
        let max = [cx + hx, cy + hy, cz + hz];
        // Rotate each corner around the entity centre by the instance rotation.
        let rot = Quat::from_euler(
            glam::EulerRot::XYZ,
            e.rotation[0],
            e.rotation[1],
            e.rotation[2],
        );
        let center = Vec3::from(e.position);
        let faces: [[[f32; 3]; 4]; 6] = [
            [
                [max[0], min[1], max[2]],
                [max[0], min[1], min[2]],
                [max[0], max[1], min[2]],
                [max[0], max[1], max[2]],
            ],
            [
                [min[0], min[1], min[2]],
                [min[0], min[1], max[2]],
                [min[0], max[1], max[2]],
                [min[0], max[1], min[2]],
            ],
            [
                [min[0], max[1], max[2]],
                [max[0], max[1], max[2]],
                [max[0], max[1], min[2]],
                [min[0], max[1], min[2]],
            ],
            [
                [min[0], min[1], min[2]],
                [max[0], min[1], min[2]],
                [max[0], min[1], max[2]],
                [min[0], min[1], max[2]],
            ],
            [
                [min[0], min[1], max[2]],
                [max[0], min[1], max[2]],
                [max[0], max[1], max[2]],
                [min[0], max[1], max[2]],
            ],
            [
                [max[0], min[1], min[2]],
                [min[0], min[1], min[2]],
                [min[0], max[1], min[2]],
                [max[0], max[1], min[2]],
            ],
        ];
        let uvs = [
            [e.uv.u0, e.uv.v1],
            [e.uv.u1, e.uv.v1],
            [e.uv.u1, e.uv.v0],
            [e.uv.u0, e.uv.v0],
        ];
        for face in faces {
            let base = mesh.vertices.len() as u32;
            for (i, corner) in face.iter().enumerate() {
                // Rotate the corner around the entity centre.
                let world_corner = Vec3::from(*corner) - center;
                let rotated = rot * world_corner;
                let world_pos = center + rotated;
                mesh.vertices.push(Vertex {
                    position: world_pos.into(),
                    uv: uvs[i],
                    tint: e.tint,
                    light: e.light,
                });
            }
            mesh.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_mesh_has_six_faces() {
        let e = EntityInstance {
            position: [0.5, 1.0, 0.5],
            half_extents: [0.4, 0.9, 0.4],
            uv: FaceUv::FULL,
            tint: [255, 255, 255, 255],
            light: [255, 0, 0, 0],
            rotation: [0.0, 0.0, 0.0],
        };
        let m = build_entity_mesh(&[e]);
        assert_eq!(m.vertices.len(), 24);
        assert_eq!(m.indices.len(), 36);
        assert!(m.aabb().is_some());
    }

    #[test]
    fn empty_entity_mesh_is_empty() {
        assert!(build_entity_mesh(&[]).vertices.is_empty());
    }

    #[test]
    fn rotation_changes_vertex_positions() {
        let base = EntityInstance {
            position: [0.0, 0.0, 0.0],
            half_extents: [1.0, 1.0, 1.0],
            uv: FaceUv::FULL,
            tint: [255, 255, 255, 255],
            light: [255, 0, 0, 0],
            rotation: [0.0, 0.0, 0.0],
        };
        let unrotated = build_entity_mesh(&[base]);

        let mut rotated = base;
        rotated.rotation = [0.0, std::f32::consts::PI / 2.0, 0.0];
        let rotated_mesh = build_entity_mesh(&[rotated]);

        // Same vertex count, but positions differ.
        assert_eq!(unrotated.vertices.len(), rotated_mesh.vertices.len());
        let unrotated_v0 = unrotated.vertices[0].position;
        let rotated_v0 = rotated_mesh.vertices[0].position;
        assert!(
            (unrotated_v0[0] - rotated_v0[0]).abs() > 1e-6
                || (unrotated_v0[2] - rotated_v0[2]).abs() > 1e-6,
            "rotation should change vertex positions: {:?} vs {:?}",
            unrotated_v0,
            rotated_v0
        );
    }

    #[test]
    fn zero_rotation_is_identity() {
        let e = EntityInstance {
            position: [0.5, 1.0, 0.5],
            half_extents: [0.4, 0.9, 0.4],
            uv: FaceUv::FULL,
            tint: [255, 255, 255, 255],
            light: [255, 0, 0, 0],
            rotation: [0.0, 0.0, 0.0],
        };
        let m = build_entity_mesh(&[e]);
        // Center of the mesh should equal the entity position.
        let aabb = m.aabb().unwrap();
        let center = (aabb.min + aabb.max) * 0.5;
        assert!((center[0] - 0.5).abs() < 1e-6);
        assert!((center[1] - 1.0).abs() < 1e-6);
        assert!((center[2] - 0.5).abs() < 1e-6);
    }
}
