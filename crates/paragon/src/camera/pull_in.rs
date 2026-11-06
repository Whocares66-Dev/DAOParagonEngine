//! The pull-in (#151): the camera pulled toward the pivot where the close view's capsule touches, and the release. The rule
//! (with the exe's reading) is `paragon_core::camera::Camera::pull_in`; what is here is the physics scene answering it.

use paragon_core::camera::Sweeps;

impl Sweeps for crate::movement::ground::Ground {
    fn camera_sweep(&self, from: [f32; 3], to: [f32; 3], radius: f32, mask: u32) -> Option<[f32; 3]> {
        crate::movement::ground::Ground::camera_sweep(self, from, to, radius, mask)
    }

    fn ray_clear(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> bool {
        crate::movement::ground::Ground::ray_clear(self, from, to, mask)
    }

    fn sphere_clear(&self, at: [f32; 3], radius: f32, mask: u32) -> bool {
        crate::movement::ground::Ground::sphere_clear(self, at, radius, mask)
    }
}
