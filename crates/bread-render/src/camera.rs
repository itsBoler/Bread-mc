//! First-person style perspective camera.
//!
//! Conventions (Vulkan clip space, right-handed, wgpu-compatible):
//! - Camera looks along **-Z** when `yaw = 0` and `pitch = 0`.
//! - `yaw` rotates around **+Y** (counter-clockwise looking down).
//! - `pitch` is clamped to just shy of ±90° to avoid the poles.
//! - Projection maps view-space z ∈ (near, far) → NDC z ∈ [0, 1].
//!
//! FOV/eye-height defaults are placeholders, NOT Bedrock references; the
//! Bedrock camera investigation is a Phase 3+ evidence-tracked task and any
//! constants lifted from it must carry an evidence class.

use glam::{Mat4, Vec3};

use crate::error::RenderError;

/// Generic placeholder FOV until the Bedrock reference render study lands.
/// **INFERRED — not verified against Bedrock.**
pub const PLACEHOLDER_FOV_Y_RADIANS: f32 = 70.0_f32.to_radians();

const PITCH_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - 1e-3;

/// Validated perspective camera parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerspectiveCamera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_radians: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

impl PerspectiveCamera {
    /// Create a camera, validating projection parameters.
    pub fn new(
        eye: Vec3,
        yaw: f32,
        pitch: f32,
        fov_y_radians: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Result<Self, RenderError> {
        if !aspect.is_finite() || aspect <= 0.0 {
            return Err(RenderError::InvalidAspect(aspect));
        }
        if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
            return Err(RenderError::InvalidPlanes { near, far });
        }
        if !fov_y_radians.is_finite()
            || fov_y_radians <= 0.0
            || fov_y_radians >= std::f32::consts::PI
        {
            return Err(RenderError::InvalidAspect(fov_y_radians));
        }
        Ok(Self {
            eye,
            yaw,
            pitch: pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT),
            fov_y_radians,
            aspect,
            near,
            far,
        })
    }

    /// Position the camera at `eye` looking at `target` (yaw/pitch derived).
    pub fn look_at(
        eye: Vec3,
        target: Vec3,
        fov_y_radians: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Result<Self, RenderError> {
        let dir = target - eye;
        let len = dir.length();
        if len < 1e-6 {
            return Err(RenderError::DegenerateViewDirection);
        }
        let d = dir / len;
        let pitch = d.y.clamp(-1.0, 1.0).asin();
        let yaw = (-d.x).atan2(-d.z);
        Self::new(eye, yaw, pitch, fov_y_radians, aspect, near, far)
    }

    /// Unit forward direction (view direction).
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // yaw=0,pitch=0 → (0, 0, -1)
        Vec3::new(-sy * cp, sp, -cy * cp)
    }

    /// Set pitch, clamped to just shy of the poles.
    pub fn set_pitch(&mut self, pitch: f32) {
        self.pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Right-handed look-at view matrix.
    pub fn view_matrix(&self) -> Mat4 {
        let dir = self.forward();
        Mat4::look_to_rh(self.eye, dir, Vec3::Y)
    }

    /// wgpu/Vulkan-style perspective projection (NDC z ∈ [0, 1]).
    pub fn projection_matrix(&self) -> Mat4 {
        Mat4::perspective_rh(self.fov_y_radians, self.aspect, self.near, self.far)
    }

    /// Combined view·projection matrix.
    pub fn view_projection(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn cam() -> PerspectiveCamera {
        PerspectiveCamera::new(
            Vec3::new(0.0, 70.0, 0.0),
            0.3,
            0.2,
            1.1,
            16.0 / 9.0,
            0.1,
            1000.0,
        )
        .unwrap()
    }

    #[test]
    fn forward_at_zero_yaw_pitch_is_negative_z() {
        let c = PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 0.1, 100.0).unwrap();
        let f = c.forward();
        assert!(f.abs_diff_eq(Vec3::new(0.0, 0.0, -1.0), 1e-6));
        assert!((f.length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn pitch_is_clamped_below_poles() {
        let mut c = cam();
        c.set_pitch(10.0);
        assert!(c.pitch < FRAC_PI_2);
        c.set_pitch(-10.0);
        assert!(c.pitch > -FRAC_PI_2);
    }

    #[test]
    fn point_in_front_projects_inside_ndc() {
        let c = PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 0.1, 100.0).unwrap();
        let vp = c.view_projection();
        let ndc = vp.project_point3(Vec3::new(0.0, 0.0, -50.0));
        assert!(ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0);
        assert!((0.0..=1.0).contains(&ndc.z));
    }

    #[test]
    fn point_behind_camera_does_not_project_inside() {
        let c = PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 0.1, 100.0).unwrap();
        let vp = c.view_projection();
        let ndc = vp.project_point3(Vec3::new(0.0, 0.0, 5.0));
        assert!(!(0.0..=1.0).contains(&ndc.z));
    }

    #[test]
    fn eye_maps_to_view_origin() {
        let c = cam();
        let origin = c.view_matrix().transform_point3(c.eye);
        assert!(origin.abs_diff_eq(Vec3::ZERO, 1e-4));
    }

    #[test]
    fn look_at_aims_forward_at_target() {
        let eye = Vec3::new(2.6, 2.0, 2.6);
        let target = Vec3::new(0.0, 0.3, 0.0);
        let c = PerspectiveCamera::look_at(eye, target, 1.0, 1.6, 0.1, 100.0).unwrap();
        let forward = c.forward();
        let want = (target - eye).normalize();
        assert!(forward.abs_diff_eq(want, 1e-5));
    }

    #[test]
    fn projection_rejects_bad_params() {
        assert!(PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 0.0, 0.1, 100.0).is_err());
        assert!(PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 0.0, 100.0).is_err());
        assert!(PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0, 1.0, 1.0, 100.0, 0.1).is_err());
    }
}
