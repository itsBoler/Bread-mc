//! CPU-side meshes and GPU mesh buffers.
//!
//! `Mesh` owns no GPU resources; `MeshBuffers` is the explicit ownership unit
//! created from it with `Mesh::to_gpu`. The two are deliberately distinct so
//! mutation/generation stays host-side and upload cost is predictable.
//!
//! Geometry model: a block is a set of axis-aligned boxes
//! ([`VoxelBox`]) in **absolute world units** (1 unit = 1 block). Face culling
//! therefore compares boxes that live in different cells without any
//! frame-of-reference confusion — a neighbour slab covers only half of a face,
//! so the face correctly survives.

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

    /// Reserve capacity for a known-size mesh.
    pub fn with_capacity(vertices: usize, indices: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(vertices),
            indices: Vec::with_capacity(indices),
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
    /// Full-tile UV (0,0,1,1).
    pub const FULL: FaceUv = FaceUv {
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
    };
}

/// One axis-aligned box of a block's geometry, in absolute world units.
/// `face_uvs` follows the face order used everywhere here: 0=up, 1=down,
/// 2=north(-Z), 3=south(+Z), 4=east(+X), 5=west(-X).
/// `face_tints` carries the per-face biome tint RGB; alpha carries the baked
/// per-corner AO in `face_ao`.
/// `cull[i] == true` skips that face entirely (hidden by a neighbour);
/// same-block containment culling is always applied during emission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxelBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub face_uvs: [FaceUv; 6],
    pub face_tints: [[u8; 4]; 6],
    /// Per-face, per-corner AO values (255 = unoccluded) in vertex order.
    pub face_ao: [[u8; 4]; 6],
    /// Per-face, per-corner baked block light (0–255; 255 = fully lit).
    pub face_light: [[u8; 4]; 6],
    /// Per-face, per-corner baked sky light (0–255; 255 = fully sky-lit).
    pub face_sky: [[u8; 4]; 6],
    pub cull: [bool; 6],
}

/// The neutral tint (no multiplication).
pub const NO_TINT: [u8; 4] = [255, 255, 255, 255];

impl VoxelBox {
    /// A box spanning the whole cell at `origin` (world units).
    pub fn full_cell(origin: [f32; 3], face_uvs: [FaceUv; 6]) -> Self {
        Self {
            min: origin,
            max: [origin[0] + 1.0, origin[1] + 1.0, origin[2] + 1.0],
            face_uvs,
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        }
    }

    /// Set the tint of one face.
    pub fn with_face_tint(mut self, face: usize, tint: [u8; 4]) -> Self {
        self.face_tints[face] = tint;
        self
    }
}

/// Face axis / sign / tangent tables.
const FACE_NORMAL_AXIS: [usize; 6] = [1, 1, 2, 2, 0, 0];
const FACE_NORMAL_SIGN: [i32; 6] = [1, -1, -1, 1, 1, -1];
const FACE_TANGENT_AXES: [(usize, usize); 6] = [(0, 2), (0, 2), (0, 1), (0, 1), (2, 1), (2, 1)];

fn face_plane(axis: usize, sign: i32, r#box: &VoxelBox) -> f32 {
    if sign > 0 {
        r#box.max[axis]
    } else {
        r#box.min[axis]
    }
}

/// True when `outer` fully contains face `face` of `inner`: the face plane
/// lies within `outer`'s span on the face's normal axis and the face's
/// tangent span lies within `outer`'s tangent span.
///
/// Both boxes must be in the same coordinate frame (absolute world units).
fn box_contains_face(outer: &VoxelBox, face: usize, inner: &VoxelBox) -> bool {
    let axis = FACE_NORMAL_AXIS[face];
    let sign = FACE_NORMAL_SIGN[face];
    let plane = face_plane(axis, sign, inner);
    if plane < outer.min[axis] - 1e-6 || plane > outer.max[axis] + 1e-6 {
        return false;
    }
    let (t0, t1) = FACE_TANGENT_AXES[face];
    let (lo0, lo1) = (inner.min[t0], inner.min[t1]);
    let (hi0, hi1) = (inner.max[t0], inner.max[t1]);
    outer.min[t0] <= lo0 + 1e-6
        && outer.min[t1] <= lo1 + 1e-6
        && outer.max[t0] >= hi0 - 1e-6
        && outer.max[t1] >= hi1 - 1e-6
}

/// True when face `face` of `r#box` lies on the block cell's outer boundary
/// plane in the face's normal direction (only then can a neighbour hide it).
pub(crate) fn face_on_cell_boundary(r#box: &VoxelBox, face: usize, cell_origin: [f32; 3]) -> bool {
    let axis = FACE_NORMAL_AXIS[face];
    let sign = FACE_NORMAL_SIGN[face];
    if sign > 0 {
        (r#box.max[axis] - (cell_origin[axis] + 1.0)).abs() < 1e-6
    } else {
        (r#box.min[axis] - cell_origin[axis]).abs() < 1e-6
    }
}

/// True when any of the neighbour's boxes fully hides face `face` of `me`.
/// Both must be absolute world coordinates.
pub(crate) fn neighbor_hides_face(neighbor: &[VoxelBox], face: usize, me: &VoxelBox) -> bool {
    neighbor.iter().any(|nb| box_contains_face(nb, face, me))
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

/// Emit all boxes of one block (absolute world units), applying:
/// - per-face culling flags (set by the mesher from neighbour queries),
/// - same-block containment culling (a face fully inside another box of the
///   same block is never visible).
pub(crate) fn emit_boxes(mesh: &mut Mesh, boxes: &[VoxelBox]) {
    for (index, r#box) in boxes.iter().enumerate() {
        for (face, (normal, corners)) in faces_def(r#box).into_iter().enumerate() {
            if r#box.cull[face] {
                continue;
            }
            if boxes
                .iter()
                .enumerate()
                .any(|(i, other)| i != index && box_contains_face(other, face, r#box))
            {
                continue;
            }
            let face_uv = r#box.face_uvs[face];
            let uvs = [
                [face_uv.u0, face_uv.v0],
                [face_uv.u1, face_uv.v0],
                [face_uv.u1, face_uv.v1],
                [face_uv.u0, face_uv.v1],
            ];
            let tint = r#box.face_tints[face];
            let ao = r#box.face_ao[face];
            let make = |i: usize| Vertex {
                position: corners[i],
                uv: uvs[i],
                // RGB = biome tint, alpha = baked AO.
                tint: [tint[0], tint[1], tint[2], ao[i]],
                light: [r#box.face_light[face][i], r#box.face_sky[face][i], 0, 0],
            };
            let verts = [make(0), make(1), make(2), make(3)];
            quad(mesh, verts, normal);
        }
    }
}

/// Emit a double-sided quad (two opposing triangles sets) — used for plant
/// crosses which are visible from both sides.
pub(crate) fn emit_double_sided_quad(
    mesh: &mut Mesh,
    corners: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
    tint: [u8; 4],
) {
    let verts = [
        Vertex {
            position: corners[0],
            uv: uvs[0],
            tint,
            light: [255, 0, 0, 0],
        },
        Vertex {
            position: corners[1],
            uv: uvs[1],
            tint,
            light: [255, 0, 0, 0],
        },
        Vertex {
            position: corners[2],
            uv: uvs[2],
            tint,
            light: [255, 0, 0, 0],
        },
        Vertex {
            position: corners[3],
            uv: uvs[3],
            tint,
            light: [255, 0, 0, 0],
        },
    ];
    quad(mesh, verts, [0.0, 1.0, 0.0]);
    // Reverse winding for the back side.
    let rev = [verts[0], verts[3], verts[2], verts[1]];
    quad(mesh, rev, [0.0, -1.0, 0.0]);
}

/// World-space corners of one face in the same order used by emission.
pub(crate) fn face_corners(r#box: &VoxelBox, face: usize) -> [[f32; 3]; 4] {
    faces_def(r#box)[face].1
}

/// (normal axis, normal sign, tangent axis 0, tangent axis 1) for a face.
pub(crate) fn face_axes(face: usize) -> (usize, i32, usize, usize) {
    (
        FACE_NORMAL_AXIS[face],
        FACE_NORMAL_SIGN[face],
        FACE_TANGENT_AXES[face].0,
        FACE_TANGENT_AXES[face].1,
    )
}

fn faces_def(r#box: &VoxelBox) -> [([f32; 3], [[f32; 3]; 4]); 6] {
    let (mn0, mn1, mn2) = (r#box.min[0], r#box.min[1], r#box.min[2]);
    let (mx0, mx1, mx2) = (r#box.max[0], r#box.max[1], r#box.max[2]);
    [
        // up (+Y): v=0 edge toward -Z, u toward +X
        (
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
            [-1.0, 0.0, 0.0],
            [
                [mn0, mx1, mn2],
                [mn0, mx1, mx2],
                [mn0, mn1, mx2],
                [mn0, mn1, mn2],
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn red_uv() -> FaceUv {
        FaceUv {
            u0: 0.0,
            v0: 0.0,
            u1: 0.5,
            v1: 0.5,
        }
    }

    fn unit_box(origin: [f32; 3]) -> VoxelBox {
        VoxelBox::full_cell(origin, [red_uv(); 6])
    }

    fn uv_box() -> VoxelBox {
        let uv = FaceUv {
            u0: 0.1,
            v0: 0.2,
            u1: 0.6,
            v1: 0.7,
        };
        VoxelBox::full_cell([0.0, 0.0, 0.0], [uv; 6])
    }

    #[test]
    fn all_six_faces_have_four_distinct_coplanar_corners() {
        let r#box = uv_box();
        for face in 0..6 {
            let (axis, sign, t0, t1) = face_axes(face);
            let corners = face_corners(&r#box, face);
            let mut unique = corners.to_vec();
            unique.sort_by(|a, b| a.partial_cmp(b).unwrap());
            unique.dedup();
            assert_eq!(unique.len(), 4, "face {face} must have 4 distinct corners");
            let plane = if sign > 0 { 1.0 } else { 0.0 };
            for c in corners {
                assert!((c[axis] - plane).abs() < 1e-6, "face {face} corner {c:?}");
                for t in [t0, t1] {
                    assert!(
                        (c[t] - 0.0).abs() < 1e-6 || (c[t] - 1.0).abs() < 1e-6,
                        "face {face} corner off tangent: {c:?}"
                    );
                }
            }
            for t in [t0, t1] {
                assert!(corners.iter().any(|c| (c[t] - 0.0).abs() < 1e-6));
                assert!(corners.iter().any(|c| (c[t] - 1.0).abs() < 1e-6));
            }
        }
    }

    #[test]
    fn all_six_faces_wind_outward_with_correct_uvs() {
        let r#box = uv_box();
        let mut mesh = Mesh::new();
        emit_boxes(&mut mesh, &[r#box]);
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.index_count(), 36);
        let expected_uv = [[0.1, 0.2], [0.6, 0.2], [0.6, 0.7], [0.1, 0.7]];
        for face in 0..6 {
            let (axis, sign, _, _) = face_axes(face);
            let mut normal = [0.0; 3];
            normal[axis] = sign as f32;
            let base = face * 4;
            for i in 0..4 {
                assert_eq!(
                    mesh.vertices[base + i].uv,
                    expected_uv[i],
                    "face {face} UV {i}"
                );
            }
            for tri in 0..2 {
                let idx = &mesh.indices[face * 6 + tri * 3..face * 6 + tri * 3 + 3];
                let p = [
                    Vec3::from(mesh.vertices[idx[0] as usize].position),
                    Vec3::from(mesh.vertices[idx[1] as usize].position),
                    Vec3::from(mesh.vertices[idx[2] as usize].position),
                ];
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                assert!(
                    n.length_squared() > 1e-8,
                    "face {face} tri {tri} degenerate"
                );
                assert!(
                    n.normalize().dot(Vec3::from(normal)) > 0.99,
                    "face {face} tri {tri} winds inward"
                );
            }
        }
    }

    #[test]
    fn face_geometry_is_translation_invariant_at_section_boundaries() {
        let interior = uv_box();
        let boundary = uv_box();
        let boundary_origin = Vec3::new(15.0, 15.0, 15.0);
        let mut boundary_box = boundary;
        for i in 0..3 {
            boundary_box.min[i] += boundary_origin[i];
            boundary_box.max[i] += boundary_origin[i];
        }
        for face in 0..6 {
            let a = face_corners(&interior, face);
            let b = face_corners(&boundary_box, face);
            for i in 0..4 {
                assert!(
                    (Vec3::from(b[i]) - Vec3::from(a[i]) - boundary_origin).length() < 1e-6,
                    "face {face} corner {i} is not translation-invariant"
                );
            }
        }
    }

    #[test]
    fn cube_emits_outward_normals() {
        let mut mesh = Mesh::new();
        emit_boxes(&mut mesh, &[unit_box([0.0, 0.0, 0.0])]);
        assert_eq!(mesh.index_count(), 36);
        for face in 0..6 {
            let a = mesh.indices[face * 6] as usize;
            let b = mesh.indices[face * 6 + 1] as usize;
            let c = mesh.indices[face * 6 + 2] as usize;
            let v0 = Vec3::from(mesh.vertices[a].position);
            let v1 = Vec3::from(mesh.vertices[b].position);
            let v2 = Vec3::from(mesh.vertices[c].position);
            let n = (v1 - v0).cross(v2 - v0);
            let want = match face {
                0 => Vec3::Y,
                1 => Vec3::NEG_Y,
                2 => Vec3::NEG_Z,
                3 => Vec3::Z,
                4 => Vec3::X,
                _ => Vec3::NEG_X,
            };
            assert!(
                n.dot(want) > 0.0,
                "face {face}: normal {n:?} not outward toward {want:?}"
            );
        }
    }

    #[test]
    fn a_face_covered_by_another_box_of_the_same_block_is_culled() {
        // A slab-like pair: lower half and upper half sharing the y=0.5 plane.
        let lower = VoxelBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.5, 1.0],
            face_uvs: [red_uv(); 6],
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        };
        let upper = VoxelBox {
            min: [0.0, 0.5, 0.0],
            max: [1.0, 1.0, 1.0],
            face_uvs: [red_uv(); 6],
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        };
        let mut mesh = Mesh::new();
        emit_boxes(&mut mesh, &[lower, upper]);
        // 12 faces minus the 2 faces that are internal to the pair.
        assert_eq!(mesh.index_count(), 60);
    }

    #[test]
    fn neighbour_only_hides_the_face_it_actually_covers() {
        // Our block at (0,0,0); a slab directly above (touching our top plane)
        // does hide our top face.
        let ours = unit_box([0.0, 0.0, 0.0]);
        let slab_above = VoxelBox {
            min: [0.0, 1.0, 0.0],
            max: [1.0, 1.5, 1.0],
            face_uvs: [red_uv(); 6],
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        };
        assert!(neighbor_hides_face(&[slab_above], 0, &ours));

        // A neighbour that does not reach our plane (it starts above it) does
        // not hide the face.
        let floating = VoxelBox {
            min: [0.0, 1.5, 0.0],
            max: [1.0, 2.0, 1.0],
            face_uvs: [red_uv(); 6],
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        };
        assert!(!neighbor_hides_face(&[floating], 0, &ours));

        // A neighbour covering only half the face area (in x) does not hide
        // the whole face either.
        let half = VoxelBox {
            min: [0.0, 1.0, 0.0],
            max: [0.5, 2.0, 1.0],
            face_uvs: [red_uv(); 6],
            face_tints: [NO_TINT; 6],
            face_ao: [[255; 4]; 6],
            face_light: [[255; 4]; 6],
            face_sky: [[255; 4]; 6],
            cull: [false; 6],
        };
        assert!(!neighbor_hides_face(&[half], 0, &ours));
    }

    #[test]
    fn neighbour_below_hides_only_the_facing_face() {
        let ours = unit_box([0.0, 0.0, 0.0]);
        let below = unit_box([0.0, -1.0, 0.0]);
        assert!(neighbor_hides_face(&[below], 1, &ours)); // down face hidden
        assert!(!neighbor_hides_face(&[below], 0, &ours)); // up face visible
    }

    #[test]
    fn cell_boundary_detection_uses_absolute_coordinates() {
        let b = unit_box([4.0, 8.0, -2.0]);
        assert!(face_on_cell_boundary(&b, 0, [4.0, 8.0, -2.0])); // up
        assert!(face_on_cell_boundary(&b, 1, [4.0, 8.0, -2.0])); // down
        assert!(face_on_cell_boundary(&b, 2, [4.0, 8.0, -2.0])); // north
        assert!(face_on_cell_boundary(&b, 3, [4.0, 8.0, -2.0])); // south
        assert!(face_on_cell_boundary(&b, 4, [4.0, 8.0, -2.0])); // east
        assert!(face_on_cell_boundary(&b, 5, [4.0, 8.0, -2.0])); // west
    }

    #[test]
    fn empty_mesh_aabb_is_none() {
        assert!(Mesh::new().aabb().is_none());
    }
}
