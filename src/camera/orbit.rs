use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct CameraUniforms {
    pub eye_pos: [f32; 3],
    pub fov_y_rad: f32,
    pub forward: [f32; 3],
    pub aspect: f32,
    pub right: [f32; 3],
    pub _pad0: f32,
    pub up: [f32; 3],
    pub _pad1: f32,
    pub sun_dir: [f32; 3],
    pub sphere_radius: f32,
}

pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub desired_target: Vec3,
    pub desired_yaw: f32,
    pub desired_pitch: f32,
    pub desired_distance: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub fov_y_rad: f32,
    pub orbit_sensitivity: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self::new()
    }
}

impl OrbitCamera {
    pub fn new() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.6,
            pitch: 0.25,
            distance: 3.4,
            desired_target: Vec3::ZERO,
            desired_yaw: 0.6,
            desired_pitch: 0.25,
            desired_distance: 3.4,
            min_distance: 1.35,
            max_distance: 14.0,
            fov_y_rad: 45.0_f32.to_radians(),
            orbit_sensitivity: 0.006,
        }
    }

    pub fn set_desired_pose(&mut self, target: Vec3, yaw: f32, pitch: f32, distance: f32) {
        self.desired_target = target;
        self.desired_yaw = yaw;
        self.desired_pitch = pitch.clamp(-1.45, 1.45);
        self.desired_distance = distance.clamp(self.min_distance, self.max_distance);
    }

    pub fn reset_default_pose(&mut self) {
        self.set_desired_pose(Vec3::ZERO, 0.6, 0.25, 3.4);
    }

    pub fn track_desired_target(&mut self, target: Vec3) {
        let delta = target - self.desired_target;
        self.desired_target = target;
        self.target += delta;
    }

    pub fn step_transition(&mut self, dt_sec: f32) -> bool {
        let alpha = (1.0 - (-dt_sec * 8.5).exp()).clamp(0.0, 1.0);

        self.target = self.target.lerp(self.desired_target, alpha);
        self.yaw += (self.desired_yaw - self.yaw) * alpha;
        self.pitch += (self.desired_pitch - self.pitch) * alpha;
        self.distance += (self.desired_distance - self.distance) * alpha;

        let target_err = (self.target - self.desired_target).length_squared();
        let yaw_err = (self.yaw - self.desired_yaw).abs();
        let pitch_err = (self.pitch - self.desired_pitch).abs();
        let dist_err = (self.distance - self.desired_distance).abs();

        let settled = target_err < 1e-6 && yaw_err < 1e-4 && pitch_err < 1e-4 && dist_err < 1e-4;
        if settled {
            self.target = self.desired_target;
            self.yaw = self.desired_yaw;
            self.pitch = self.desired_pitch;
            self.distance = self.desired_distance;
        }
        !settled
    }

    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        self.target
            + Vec3::new(
                self.distance * cos_p * self.yaw.cos(),
                self.distance * self.pitch.sin(),
                self.distance * cos_p * self.yaw.sin(),
            )
    }

    pub fn orbit_by(&mut self, delta_x_px: f32, delta_y_px: f32) {
        let dyaw = -delta_x_px * self.orbit_sensitivity;
        let dpitch = delta_y_px * self.orbit_sensitivity;
        self.yaw += dyaw;
        self.desired_yaw += dyaw;
        self.pitch = (self.pitch + dpitch).clamp(-1.45, 1.45);
        self.desired_pitch = (self.desired_pitch + dpitch).clamp(-1.45, 1.45);
    }

    pub fn zoom_by(&mut self, scroll_delta: f32) {
        let factor = (-scroll_delta * 0.12).exp();
        self.distance = (self.distance * factor).clamp(self.min_distance, self.max_distance);
        self.desired_distance =
            (self.desired_distance * factor).clamp(self.min_distance, self.max_distance);
    }

    pub fn basis(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let world_up = Vec3::Y;
        let right = {
            let r = forward.cross(world_up).normalize_or_zero();
            if r.length_squared() < 1e-5 { Vec3::X } else { r }
        };
        let up = right.cross(forward).normalize_or_zero();
        (eye, forward, right, up)
    }

    pub fn ray_from_pixel(
        &self,
        px_x: f32,
        px_y: f32,
        viewport_w: f32,
        viewport_h: f32,
        aspect: f32,
    ) -> (Vec3, Vec3) {
        let (ro, forward, right, up) = self.basis();
        let u = (px_x / viewport_w.max(1.0)) * 2.0 - 1.0;
        let v = 1.0 - (px_y / viewport_h.max(1.0)) * 2.0;
        let tan_half_fov = (self.fov_y_rad * 0.5).tan();

        let rd = (forward + right * (u * aspect * tan_half_fov) + up * (v * tan_half_fov))
            .normalize_or_zero();
        (ro, rd)
    }

    /// Projects `world_pos` to `(screen_x_px, screen_y_px, projected_radius_px)` matching `fs_scene`.
    pub fn project_sphere_to_screen(
        &self,
        world_pos: Vec3,
        world_radius: f32,
        viewport_w: f32,
        viewport_h: f32,
        aspect: f32,
    ) -> Option<(f32, f32, f32)> {
        let (eye, forward, right, up) = self.basis();
        let rel = world_pos - eye;
        let cam_z = rel.dot(forward);
        if cam_z <= world_radius.max(0.05) {
            return None;
        }
        let cam_x = rel.dot(right);
        let cam_y = rel.dot(up);

        let tan_half_fov = (self.fov_y_rad * 0.5).tan().max(1e-4);
        let ndc_x = cam_x / (cam_z * aspect * tan_half_fov);
        let ndc_y = cam_y / (cam_z * tan_half_fov);

        let sx = (ndc_x * 0.5 + 0.5) * viewport_w;
        let sy = (0.5 - ndc_y * 0.5) * viewport_h;
        let screen_r = ((world_radius / (cam_z * tan_half_fov)) * 0.5 * viewport_h).max(2.0);
        Some((sx, sy, screen_r))
    }

    pub fn to_uniforms(&self, aspect: f32, sun_dir: Vec3, sphere_radius: f32) -> CameraUniforms {
        let (eye, forward, right, up) = self.basis();
        CameraUniforms {
            eye_pos: eye.to_array(),
            fov_y_rad: self.fov_y_rad,
            forward: forward.to_array(),
            aspect,
            right: right.to_array(),
            _pad0: 0.0,
            up: up.to_array(),
            _pad1: 0.0,
            sun_dir: sun_dir.normalize().to_array(),
            sphere_radius,
        }
    }
}