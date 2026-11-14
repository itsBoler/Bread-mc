//! CPU-side meshes and GPU mesh buffers.
//!
//! `Mesh` owns no GPU resources; `MeshBuffers` is the explicit ownership unit
//! created from it with `Mesh::to_gpu`. The two are deliberately distinct so
//! mutation/generation stays host-side and upload cost is predictable.

use crate::frustum::Aabb;

use crate::vertex::Vertex;

/// A mesh under construction on the CPU.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// Bounds of the mesh in local space (None when empty).
    pub fn aabb(&self) -> Option<Aabb> {
        let first = *self.vertices.first()?;
        let mut min = first.position;
        let mut max = first.position;
        for v in &self.vertices[1..] {
            for i in 0..3 {
                min[i] = min[i].min(v.position[i]);
                max[i] = max[i].max(v.position[i]);
            }
        }
        Some(Aabb::new(glam::Vec3::from(min), glam::Vec3::from(max)))
    }

    /// Upload to GPU buffers.
    pub fn to_gpu(&self, device: &wgpu::Device) -> MeshBuffers {
        use wgpu::util::{BufferInitDescriptor, DeviceExt};
        let vertex_buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-mesh-vertices"),
            contents: bytemuck::cast_slice(&self.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("bread-mesh-indices"),
            contents: bytemuck::cast_slice(&self.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        MeshBuffers {
            vertex_buffer,
            index_buffer,
            index_count: self.indices.len() as u32,
        }
    }
}

/// GPU-side mesh buffers. Dropped when the owning scene/renderer is dropped —
/// no other owner exists (explicit lifecycle, by design).
pub struct MeshBuffers {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
}

/// UV rect of one atlas tile (u0, v0, u1, v1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceUv {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl FaceUv {
    /// Full-tile UV (0,0,1,1) — used until atlas sampling lands per-face.
    pub const FULL: FaceUv = FaceUv {
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
    };
}

/// Per-face tile assignment for a cube: Bedrock-style face groups
/// (top / sides / bottom) rather than one texture for everything.
#[derive(Clone, Copy, Debug)]
pub struct FaceSet {
    pub top: FaceUv,
    pub side: FaceUv,
    pub bottom: FaceUv,
}

impl FaceSet {
    /// Same tile on every face.
    pub const UNIFORM: FaceSet = FaceSet {
        top: FaceUv::FULL,
        side: FaceUv::FULL,
        bottom: FaceUv::FULL,
    };
}

fn quad(mesh: &mut Mesh, corners: [Vertex; 4], normal_hint: [f32; 3]) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend_from_slice(&corners);

    let (v0, v1, v2) = (
        corners[0].position,
        corners[1].position,
        corners[2].position,
    );
    let e1 = glam::Vec3::from(v1) - glam::Vec3::from(v0);
    let e2 = glam::Vec3::from(v2) - glam::Vec3::from(v0);
    let computed = e1.cross(e2);
    let want = glam::Vec3::from(normal_hint);
    if computed.dot(want) >= 0.0 {
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    } else {
        mesh.indices
            .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }
}

/// Axis-aligned cube centered on the origin.
///
/// Face orientation convention (viewed from OUTSIDE each face):
/// - texture v=0 (top row) maps to world +Y on side faces; on the top face it
///   maps to world -Z; on the bottom face it maps to world +Z.
/// - texture u=0 maps to the viewer's left for that face.
///
/// Triangle winding is chosen so the geometric face normal points outward
/// (matches culling); it is derived numerically, not by hand-waving.
pub fn cube(size: f32, faces: &FaceSet) -> Mesh {
    let h = size * 0.5;

    let face_uvs: [FaceUv; 6] = [
        faces.top,    // up
        faces.bottom, // down
        faces.side,   // north
        faces.side,   // south
        faces.side,   // east
        faces.side,   // west
    ];

    let mut mesh = Mesh::with_capacity(24, 36);
    emit_box_faces(
        &mut mesh,
        [-h, -h, -h],
        [h, h, h],
        [0.0, 0.0, 0.0],
        &face_uvs,
        &[false; 6],
    );
    mesh
}

/// Emit the six faces of an axis-aligned box into `mesh`, skipping faces
/// marked in `cull`. `origin` is added to every vertex (world/section origin).
///
/// Face order: 0=up(+Y), 1=down(-Y), 2=north(-Z), 3=south(+Z), 4=east(+X), 5=west(-X).
/// Face UVs `[up, down, north, south, east, west]`.
/// Winding is resolved numerically per face (outward = normal).
pub(crate) fn emit_box_faces(
    mesh: &mut Mesh,
    min: [f32; 3],
    max: [f32; 3],
    origin: [f32; 3],
    face_uvs: &[FaceUv; 6],
    cull: &[bool; 6],
) {
    let (mn0, mn1, mn2) = (min[0] + origin[0], min[1] + origin[1], min[2] + origin[2]);
    let (mx0, mx1, mx2) = (max[0] + origin[0], max[1] + origin[1], max[2] + origin[2]);

    // Corner order per face follows the existing cube() convention exactly:
    // viewed from OUTSIDE, u runs left→right and v runs top→bottom with v=0 up.
    let faces_def: [(usize, [f32; 3], [[f32; 3]; 4]); 6] = [
        // up (+Y): v=0 edge toward -Z, u toward +X
        (
            0,
            [0.0, 1.0, 0.0],
            [
                [mn0, mx1, mn2],
                [mx0, mx1, mn2],
                [mx0, mx1, mx2],
                [mn0, mx1, mx2],
            ],
        ),
        // down (-Y): v=0 edge toward +Z, u toward +X
        (
            1,
            [0.0, -1.0, 0.0],
            [
                [mn0, mn1, mx2],
                [mx0, mn1, mx2],
                [mx0, mn1, mn2],
                [mn0, mn1, mn2],
            ],
        ),
        // north (-Z): v=0 up, u=0 at +X edge (viewer faces +Z)
        (
            2,
            [0.0, 0.0, -1.0],
            [
                [mx0, mx1, mn2],
                [mn0, mx1, mn2],
                [mn0, mn1, mn2],
                [mx0, mn1, mn2],
            ],
        ),
        // south (+Z): v=0 up, u=0 at -X edge (viewer faces -Z)
        (
            3,
            [0.0, 0.0, 1.0],
            [
                [mn0, mx1, mx2],
                [mx0, mx1, mx2],
                [mx0, mn1, mx2],
                [mn0, mn1, mx2],
            ],
        ),
        // east (+X): v=0 up, u=0 at +Z edge (viewer faces -X)
        (
            4,
            [1.0, 0.0, 0.0],
            [
                [mx0, mx1, mx2],
                [mx0, mx1, mn2],
                [mx0, mn1, mn2],
                [mx0, mn1, mx2],
            ],
        ),
        // west (-X): v=0 up, u=0 at -Z edge (viewer faces +X)
        (
            5,
            [-1.0, 0.0, 0.0],
            [
                [mn0, mx1, mn2],
                [mn0, mx1, mx2],
                [mn0, mn1, mx2],
                [mn0, mn1, mn2],
            ],
        ),
    ];

    for (idx, normal, corners) in faces_def {
        if cull[idx] {
            continue;
        }
        let face_uv = face_uvs[idx];
        let uvs = [
            [face_uv.u0, face_uv.v0],
            [face_uv.u1, face_uv.v0],
            [face_uv.u1, face_uv.v1],
            [face_uv.u0, face_uv.v1],
        ];
        let verts = [
            Vertex {
                position: corners[0],
                uv: uvs[0],
            },
            Vertex {
                position: corners[1],
                uv: uvs[1],
            },
            Vertex {
                position: corners[2],
                uv: uvs[2],
            },
            Vertex {
                position: corners[3],
                uv: uvs[3],
            },
        ];
        quad(mesh, verts, normal);
    }
}

impl Mesh {
    /// Reserve capacity for a known-size mesh (cube: 24 verts, 36 indices).
    pub fn with_capacity(vertices: usize, indices: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(vertices),
            indices: Vec::with_capacity(indices),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frustum::Aabb;
    use glam::Vec3;

    const fn rect(r: (f32, f32, f32, f32)) -> FaceUv {
        FaceUv {
            u0: r.0,
            v0: r.1,
            u1: r.2,
            v1: r.3,
        }
    }

    fn test_faces() -> FaceSet {
        FaceSet {
            top: rect((0.0, 0.0, 0.25, 0.25)),
            side: rect((0.25, 0.0, 0.5, 0.25)),
            bottom: rect((0.5, 0.0, 0.75, 0.25)),
        }
    }

    #[test]
    fn cube_has_24_vertices_and_36_indices() {
        let cube = cube(1.0, &test_faces());
        assert_eq!(cube.vertex_count(), 24);
        assert_eq!(cube.index_count(), 36);
        assert!(cube.indices.iter().all(|&i| (i as usize) < 24));
    }

    #[test]
    fn winding_produces_outward_normals() {
        let cube = cube(1.0, &test_faces());
        // 6 faces, 2 triangles each; first tri per face at indices 6*f, 6*f+1.
        // New face order: up, down, north(-Z), south(+Z), east(+X), west(-X).
        let expected = [
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
        ];
        for (f, want) in expected.iter().enumerate() {
            let a = cube.indices[f * 6] as usize;
            let b = cube.indices[f * 6 + 1] as usize;
            let c = cube.indices[f * 6 + 2] as usize;
            let v0 = Vec3::from(cube.vertices[a].position);
            let v1 = Vec3::from(cube.vertices[b].position);
            let v2 = Vec3::from(cube.vertices[c].position);
            let n = (v1 - v0).cross(v2 - v0);
            assert!(
                n.dot(Vec3::from(*want)) > 0.0,
                "face {f}: normal {n:?} not outward"
            );
        }
    }

    #[test]
    fn uvs_stay_inside_the_tile_rect() {
        let faces = test_faces();
        let cube = cube(1.0, &faces);
        for v in &cube.vertices {
            let in_bounds = [faces.top, faces.side, faces.bottom]
                .iter()
                .any(|r| v.uv[0] >= r.u0 && v.uv[0] <= r.u1 && v.uv[1] >= r.v0 && v.uv[1] <= r.v1);
            assert!(in_bounds, "uv {:?} escapes all tile rects", v.uv);
        }
    }

    #[test]
    fn top_face_uses_top_tile() {
        let faces = test_faces();
        let cube = cube(1.0, &faces);
        // Top face is the first 4 vertices (construction order).
        for v in &cube.vertices[..4] {
            assert!((v.uv[0] - faces.top.u0).abs() < 1e-6 || (v.uv[0] - faces.top.u1).abs() < 1e-6);
        }
    }

    #[test]
    fn cube_aabb_is_symmetric() {
        let cube = cube(2.0, &FaceSet::UNIFORM);
        let aabb: Aabb = cube.aabb().unwrap();
        assert_eq!(aabb.min, Vec3::new(-1.0, -1.0, -1.0));
        assert_eq!(aabb.max, Vec3::new(1.0, 1.0, 1.0));
    }
}
