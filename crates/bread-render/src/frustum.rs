//! View-frustum culling against axis-aligned boxes.
//!
//! Planes are extracted from a view·projection matrix (Gribb–Hartmann).
//! The convention: a plane is `normal · p + d = 0`; points with
//! `normal · p + d >= 0` are on the inside half-space. Frusta built from
//! `PerspectiveCamera::view_projection()` (wgpu NDC z ∈ [0, 1]) are supported.

use glam::{Mat4, Vec3, Vec4};

/// Axis-aligned bounding box in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        debug_assert!(min.cmple(max).all());
        Self { min, max }
    }

    pub fn from_center_half_extents(center: Vec3, half_extents: Vec3) -> Self {
        Self::new(center - half_extents, center + half_extents)
    }
}

/// One half-space bound of the frustum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: Vec3,
    pub d: f32,
}

impl Plane {
    fn from_vec4(v: Vec4) -> Self {
        let len = Vec3::new(v.x, v.y, v.z).length();
        // Guard degenerate rows (shouldn't happen for real projections).
        let inv = if len > 0.0 { 1.0 / len } else { 1.0 };
        Self {
            normal: Vec3::new(v.x, v.y, v.z) * inv,
            d: v.w * inv,
        }
    }

    /// Signed distance of `p` from the plane (positive = inside half-space).
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        self.normal.dot(p) + self.d
    }
}

/// Six half-space bounds enclosing the visible volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    // left, right, bottom, top, near, far
    pub planes: [Plane; 6],
}

impl Frustum {
    /// Extract the frustum from a combined view·projection matrix.
    ///
    /// Assumes the projection maps into wgpu/Vulkan clip space (z ∈ [0, 1]);
    /// works identically for GL-style z ∈ [-1, 1] projections since both use
    /// standard "clip.w = -view_z" perspective.
    pub fn from_view_projection(m: Mat4) -> Self {
        // Row vectors of the matrix.
        let r0 = m.row(0);
        let r1 = m.row(1);
        let r2 = m.row(2);
        let r3 = m.row(3);

        // Gribb–Hartmann for [0,1] depth clip space.
        let left = Plane::from_vec4(r3 + r0);
        let right = Plane::from_vec4(r3 - r0);
        let bottom = Plane::from_vec4(r3 + r1);
        let top = Plane::from_vec4(r3 - r1);
        let near = Plane::from_vec4(r2);
        let far = Plane::from_vec4(r3 - r2);

        Self {
            planes: [left, right, bottom, top, near, far],
        }
    }

    /// True when `aabb` may be visible (conservative: false negatives forbidden).
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        for plane in &self.planes {
            // Positive vertex: the corner furthest along the normal.
            let pv = Vec3::new(
                if plane.normal.x >= 0.0 {
                    aabb.max.x
                } else {
                    aabb.min.x
                },
                if plane.normal.y >= 0.0 {
                    aabb.max.y
                } else {
                    aabb.min.y
                },
                if plane.normal.z >= 0.0 {
                    aabb.max.z
                } else {
                    aabb.min.z
                },
            );
            if plane.signed_distance(pv) < 0.0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::PerspectiveCamera;

    fn frustum_looking_down_neg_z() -> Frustum {
        let cam = PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 0.1, 100.0).unwrap();
        Frustum::from_view_projection(cam.view_projection())
    }

    #[test]
    fn aabb_in_front_is_visible() {
        let f = frustum_looking_down_neg_z();
        let box_in_front = Aabb::new(Vec3::new(-1.0, -1.0, -10.0), Vec3::new(1.0, 1.0, -8.0));
        assert!(f.intersects_aabb(&box_in_front));
    }

    #[test]
    fn aabb_behind_camera_is_culled() {
        let f = frustum_looking_down_neg_z();
        let box_behind = Aabb::new(Vec3::new(-1.0, -1.0, 2.0), Vec3::new(1.0, 1.0, 4.0));
        assert!(!f.intersects_aabb(&box_behind));
    }

    #[test]
    fn aabb_far_to_the_side_is_culled() {
        let f = frustum_looking_down_neg_z();
        // 50 units to the +X side, 5 units deep — far outside a 1 rad fov.
        let box_side = Aabb::new(Vec3::new(50.0, -1.0, -6.0), Vec3::new(52.0, 1.0, -4.0));
        assert!(!f.intersects_aabb(&box_side));
    }

    #[test]
    fn aabb_above_and_below_is_culled() {
        let f = frustum_looking_down_neg_z();
        let above = Aabb::new(Vec3::new(-1.0, 40.0, -6.0), Vec3::new(1.0, 42.0, -4.0));
        let below = Aabb::new(Vec3::new(-1.0, -42.0, -6.0), Vec3::new(1.0, -40.0, -4.0));
        assert!(!f.intersects_aabb(&above));
        assert!(!f.intersects_aabb(&below));
    }

    #[test]
    fn aabb_straddling_near_plane_is_visible() {
        let f = frustum_looking_down_neg_z();
        let straddling = Aabb::new(Vec3::new(-0.5, -0.5, -2.0), Vec3::new(0.5, 0.5, 1.0));
        assert!(f.intersects_aabb(&straddling));
    }

    #[test]
    fn aabb_beyond_far_plane_is_culled() {
        let f = frustum_looking_down_neg_z();
        let distant = Aabb::new(Vec3::new(-1.0, -1.0, -200.0), Vec3::new(1.0, 1.0, -150.0));
        assert!(!f.intersects_aabb(&distant));
    }
}
