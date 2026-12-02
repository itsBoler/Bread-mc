//! Entity box meshes (Phase 6 entity rendering foundation).
//!
//! A minimal, model-driven box representation: each entity instance carries a
//! world position, half-extents (model size), atlas tile, and tint. This is
//! BREAD-defined presentation, not a Bedrock entity-model parity claim. The
//! interface supports different geometry per kind in future work.

use crate::mesh::FaceUv;
use crate::vertex::Vertex;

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
}

/// Build one mesh containing all entity boxes.
pub fn build_entity_mesh(entities: &[EntityInstance]) -> crate::mesh::Mesh {
    let mut mesh = crate::mesh::Mesh::with_capacity(entities.len() * 24, entities.len() * 36);
    for e in entities {
        let [cx, cy, cz] = e.position;
        let [hx, hy, hz] = e.half_extents;
        let min = [cx - hx, cy - hy, cz - hz];
        let max = [cx + hx, cy + hy, cz + hz];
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
                mesh.vertices.push(Vertex {
                    position: *corner,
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
}
