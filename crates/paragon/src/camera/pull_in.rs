//! The pull-in (#151): the camera pulled toward the pivot where the close view's capsule touches, and the release. The rule
//! (with the exe's reading) is `paragon_core::camera::CameraRig`'s update; what is here is the physics scene answering it.

use paragon_core::camera::Sweeps;
use paragon_core::math::Vec3;

impl Sweeps for crate::movement::ground::Ground {
    fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
        crate::movement::ground::Ground::camera_sweep(self, from.to_array(), to.to_array(), radius, mask)
            .map(Vec3::from_array)
    }

    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
        crate::movement::ground::Ground::ray_clear(self, from.to_array(), to.to_array(), mask)
    }

    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
        crate::movement::ground::Ground::sphere_clear(self, at.to_array(), radius, mask)
    }
}
