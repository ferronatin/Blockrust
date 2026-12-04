use glam::{Mat4, Vec2, Vec3};

/// Orbit camera like Blockbench's main preview (OrbitControls): rotates
/// around a target, pans in the view plane and zooms along the view axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    pub target: Vec3,
    /// Horizontal angle in radians.
    pub yaw: f32,
    /// Vertical angle in radians, clamped to just below ±90°.
    pub pitch: f32,
    pub distance: f32,
    /// Vertical field of view in degrees (Blockbench default: 45).
    pub fov: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        // Blockbench's default view: from the front-left, slightly above.
        OrbitCamera {
            target: Vec3::new(0.0, 8.0, 0.0),
            yaw: (-45f32).to_radians(),
            pitch: 25f32.to_radians(),
            distance: 56.0,
            fov: 45.0,
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Vec3 {
        let dir = Vec3::new(
            self.pitch.cos() * self.yaw.sin(),
            self.pitch.sin(),
            self.pitch.cos() * self.yaw.cos(),
        );
        self.target + dir * self.distance
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye(), self.target, Vec3::Y)
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.002).clamp(0.01, 1.0);
        glam::camera::rh::proj::directx::perspective(
            self.fov.to_radians(),
            aspect.max(0.01),
            near,
            4000.0,
        )
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    /// Rotates by a mouse delta in pixels.
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw -= delta.x * 0.008;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.55, 1.55);
    }

    /// Moves the target so the scene follows the mouse.
    pub fn pan(&mut self, delta: Vec2, viewport_height: f32) {
        let view = self.view();
        let right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
        let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
        let units_per_px =
            2.0 * self.distance * (self.fov.to_radians() / 2.0).tan() / viewport_height.max(1.0);
        self.target += (-right * delta.x + up * delta.y) * units_per_px;
    }

    /// Zooms in for positive `steps` (scroll up).
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.9f32.powf(steps)).clamp(0.5, 2000.0);
    }

    /// Frames an axis-aligned box.
    pub fn frame(&mut self, min: Vec3, max: Vec3) {
        self.target = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(1.0);
        self.distance = radius / (self.fov.to_radians() / 2.0).sin() * 1.1;
    }

    /// World-space ray through a point given in normalised device coordinates.
    pub fn ray(&self, ndc: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let inv = self.view_proj(aspect).inverse();
        let near = inv.project_point3(Vec3::new(ndc.x, ndc.y, 0.0));
        let far = inv.project_point3(Vec3::new(ndc.x, ndc.y, 1.0));
        (near, (far - near).normalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_ray_hits_target() {
        let cam = OrbitCamera::default();
        let (origin, dir) = cam.ray(Vec2::ZERO, 1.5);
        let to_target = (cam.target - origin).normalize();
        assert!(dir.dot(to_target) > 0.9999);
    }

    #[test]
    fn pitch_is_clamped() {
        let mut cam = OrbitCamera::default();
        cam.orbit(Vec2::new(0.0, 10_000.0));
        assert!(cam.pitch <= 1.55);
    }
}
