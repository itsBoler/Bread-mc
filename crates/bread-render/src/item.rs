//! Dropped-item cube meshes.
//!
//! Items are rendered as small textured cubes using the shared world vertex
//! format and atlas UVs. This is BREAD-defined presentation, not a Bedrock
//! item-model parity claim.

use crate::mesh::FaceUv;
use crate::vertex::Vertex;

/// One item instance to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemInstance {
    /// Item centre in world units.
    pub position: [f32; 3],
    /// Atlas tile used on every face.
    pub uv: FaceUv,
    /// Per-instance RGBA tint (white = untinted).
    pub tint: [u8; 4],
}

/// Build one mesh containing all item cubes.
pub fn build_item_mesh(items: &[ItemInstance]) -> crate::mesh::Mesh {
    let mut mesh = crate::mesh::Mesh::with_capacity(items.len() * 24, items.len() * 36);
    let half = 0.15f32;
    for item in items {
        let [cx, cy, cz] = item.position;
        let min = [cx - half, cy - half, cz - half];
        let max = [cx + half, cy + half, cz + half];
        // Faces in CCW order viewed from outside; same UV on each face.
        let faces: [[[f32; 3]; 4]; 6] = [
            // +X
            [
                [max[0], min[1], max[2]],
                [max[0], min[1], min[2]],
                [max[0], max[1], min[2]],
                [max[0], max[1], max[2]],
            ],
            // -X
            [
                [min[0], min[1], min[2]],
                [min[0], min[1], max[2]],
                [min[0], max[1], max[2]],
                [min[0], max[1], min[2]],
            ],
            // +Y
            [
                [min[0], max[1], max[2]],
                [max[0], max[1], max[2]],
                [max[0], max[1], min[2]],
                [min[0], max[1], min[2]],
            ],
            // -Y
            [
                [min[0], min[1], min[2]],
                [max[0], min[1], min[2]],
                [max[0], min[1], max[2]],
                [min[0], min[1], max[2]],
            ],
            // +Z
            [
                [min[0], min[1], max[2]],
                [max[0], min[1], max[2]],
                [max[0], max[1], max[2]],
                [min[0], max[1], max[2]],
            ],
            // -Z
            [
                [max[0], min[1], min[2]],
                [min[0], min[1], min[2]],
                [min[0], max[1], min[2]],
                [max[0], max[1], min[2]],
            ],
        ];
        let uvs = [
            [item.uv.u0, item.uv.v1],
            [item.uv.u1, item.uv.v1],
            [item.uv.u1, item.uv.v0],
            [item.uv.u0, item.uv.v0],
        ];
        for face in faces {
            let base = mesh.vertices.len() as u32;
            for (i, corner) in face.iter().enumerate() {
                mesh.vertices.push(Vertex {
                    position: *corner,
                    uv: uvs[i],
                    tint: item.tint,
                    light: [255, 0, 0, 0],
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
    fn item_mesh_has_six_faces_per_item() {
        let items = [
            ItemInstance {
                position: [0.5, 1.5, 0.5],
                uv: FaceUv::FULL,
                tint: [255, 255, 255, 255],
            },
            ItemInstance {
                position: [2.5, 1.5, 0.5],
                uv: FaceUv::FULL,
                tint: [255, 255, 255, 255],
            },
        ];
        let mesh = build_item_mesh(&items);
        assert_eq!(mesh.vertices.len(), 48);
        assert_eq!(mesh.indices.len(), 72);
        assert!(mesh.aabb().is_some());
    }

    #[test]
    fn empty_item_mesh_is_empty() {
        assert!(build_item_mesh(&[]).vertices.is_empty());
    }
}
