use glam::{Mat4, Vec2, Vec3};

/// A 2D/orthographic camera modeled after Three.js `OrthographicCamera`.
///
/// Supports translation via `position`, Z-axis rotation via `rotation_z` (in radians),
/// and scaling/flipping via `scale` (e.g., `scale.x = -1.0` flips horizontally).
#[derive(Clone, Debug, PartialEq)]
pub struct OrthographicCamera {
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    near: f32,
    far: f32,
}

impl OrthographicCamera {
    /// Creates a new orthographic camera with frustum bounds `(left, right, top, bottom, near, far)`.
    pub fn new(left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) -> Self {
        Self {
            position: Vec3::ZERO,
            rotation_z: 0.0,
            scale: Vec2::ONE,
            left,
            right,
            top,
            bottom,
            near,
            far,
        }
    }

    /// Updates the horizontal and vertical frustum bounds `(left, right, top, bottom)`.
    pub fn set_bounds(&mut self, left: f32, right: f32, top: f32, bottom: f32) {
        self.left = left;
        self.right = right;
        self.top = top;
        self.bottom = bottom;
    }

    /// Updates all frustum bounds including `near` and `far`.
    pub fn set_frustum(
        &mut self,
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        near: f32,
        far: f32,
    ) {
        self.left = left;
        self.right = right;
        self.top = top;
        self.bottom = bottom;
        self.near = near;
        self.far = far;
    }

    pub fn left(&self) -> f32 {
        self.left
    }

    pub fn right(&self) -> f32 {
        self.right
    }

    pub fn top(&self) -> f32 {
        self.top
    }

    pub fn bottom(&self) -> f32 {
        self.bottom
    }

    pub fn near(&self) -> f32 {
        self.near
    }

    pub fn far(&self) -> f32 {
        self.far
    }

    /// Computes the WebGPU-compatible right-handed orthographic projection matrix (`Z in [0, 1]`).
    pub fn projection_matrix(&self) -> Mat4 {
        glam::camera::rh::proj::directx::orthographic(
            self.left,
            self.right,
            self.bottom,
            self.top,
            self.near,
            self.far,
        )
    }

    /// Computes the camera view matrix incorporating `position`, `rotation_z`, and `scale`.
    pub fn view_matrix(&self) -> Mat4 {
        let inv_scale = Vec3::new(
            if self.scale.x.abs() > f32::EPSILON {
                1.0 / self.scale.x
            } else {
                0.0
            },
            if self.scale.y.abs() > f32::EPSILON {
                1.0 / self.scale.y
            } else {
                0.0
            },
            1.0,
        );
        Mat4::from_scale(inv_scale)
            * Mat4::from_rotation_z(-self.rotation_z)
            * Mat4::from_translation(-self.position)
    }

    /// Computes the combined `projection * view` matrix.
    pub fn view_projection_matrix(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    #[test]
    fn orthographic_projection_maps_bounds_to_ndc() {
        let cam = OrthographicCamera::new(-100.0, 100.0, 50.0, -50.0, -10.0, 10.0);
        let vp = cam.view_projection_matrix();

        let center = vp * Vec4::new(0.0, 0.0, 0.0, 1.0);
        assert!((center.x - 0.0).abs() < 1e-5);
        assert!((center.y - 0.0).abs() < 1e-5);
        assert!((center.z - 0.5).abs() < 1e-5);

        let top_right = vp * Vec4::new(100.0, 50.0, -10.0, 1.0);
        assert!((top_right.x - 1.0).abs() < 1e-5);
        assert!((top_right.y - 1.0).abs() < 1e-5);
        assert!((top_right.z - 1.0).abs() < 1e-5);

        let bottom_left = vp * Vec4::new(-100.0, -50.0, 10.0, 1.0);
        assert!((bottom_left.x - (-1.0)).abs() < 1e-5);
        assert!((bottom_left.y - (-1.0)).abs() < 1e-5);
        assert!((bottom_left.z - 0.0).abs() < 1e-5);
    }

    #[test]
    fn camera_translation_rotation_and_flip() {
        let mut cam = OrthographicCamera::new(-10.0, 10.0, 10.0, -10.0, -1.0, 1.0);
        cam.position = Vec3::new(5.0, 0.0, 0.0);
        let p = cam.view_matrix() * Vec4::new(5.0, 0.0, 0.0, 1.0);
        assert!((p.x - 0.0).abs() < 1e-5);

        cam.position = Vec3::ZERO;
        cam.scale = Vec2::new(-1.0, 1.0);
        let flipped = cam.view_matrix() * Vec4::new(3.0, 2.0, 0.0, 1.0);
        assert!((flipped.x - (-3.0)).abs() < 1e-5);
        assert!((flipped.y - 2.0).abs() < 1e-5);

        cam.scale = Vec2::ONE;
        cam.rotation_z = std::f32::consts::FRAC_PI_2;
        let rotated = cam.view_matrix() * Vec4::new(0.0, 4.0, 0.0, 1.0);
        assert!((rotated.x - 4.0).abs() < 1e-5);
        assert!(rotated.y.abs() < 1e-5);
    }

    #[test]
    fn set_bounds_updates_projection() {
        let mut cam = OrthographicCamera::new(-1.0, 1.0, 1.0, -1.0, -1.0, 1.0);
        cam.set_bounds(0.0, 800.0, 600.0, 0.0);
        let p = cam.projection_matrix() * Vec4::new(800.0, 600.0, 0.0, 1.0);
        assert!((p.x - 1.0).abs() < 1e-5);
        assert!((p.y - 1.0).abs() < 1e-5);
    }
}
