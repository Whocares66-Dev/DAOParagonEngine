//! The tests' emitter frames: a node's frame or an inheritance frame from a scale, a turn and a place, whichever the
//! call takes.

use super::sim::{NodeFrame, Pose};
use crate::math::{Mat4, Quat, Vec3};

/// A frame the tests can place: [`NodeFrame`] (its matrix by `FromQuaternionTranslationScale` 0x004D3E30) or [`Pose`]
/// (which has no scale).
pub trait Placed {
    fn placed(scale: Vec3, rotation: Quat, translation: Vec3) -> Self;
}

impl Placed for NodeFrame {
    fn placed(scale: Vec3, rotation: Quat, translation: Vec3) -> Self {
        Self {
            matrix: Mat4::from_quaternion_translation_scale(rotation, translation, scale),
            orientation: rotation,
        }
    }
}

impl Placed for Pose {
    fn placed(_scale: Vec3, rotation: Quat, translation: Vec3) -> Self {
        Self {
            position: translation,
            orientation: rotation,
        }
    }
}

const UNSCALED: Vec3 = Vec3::new(1.0, 1.0, 1.0);

pub fn from_translation<T: Placed>(translation: Vec3) -> T {
    T::placed(UNSCALED, Quat::IDENTITY, translation)
}

pub fn from_rotation_z<T: Placed>(angle: f32) -> T {
    T::placed(UNSCALED, Quat::from_rotation_z(angle), Vec3::ZERO)
}

pub fn from_rotation_translation<T: Placed>(rotation: Quat, translation: Vec3) -> T {
    T::placed(UNSCALED, rotation, translation)
}

pub fn from_scale<T: Placed>(scale: Vec3) -> T {
    T::placed(scale, Quat::IDENTITY, Vec3::ZERO)
}

pub fn from_scale_rotation_translation<T: Placed>(scale: Vec3, rotation: Quat, translation: Vec3) -> T {
    T::placed(scale, rotation, translation)
}

/// A vector's components, for a test's tolerance: the tests' own arithmetic, in a trait a test module brings in, so
/// the vector types themselves hold nothing but the exe's operations.
#[allow(clippy::wrong_self_convention)]
pub trait Components {
    fn abs(self) -> Self;
    fn max_element(self) -> f32;
    fn is_nan(self) -> bool;
}

impl Components for Vec3 {
    fn abs(self) -> Self {
        Self::new(self.x.abs(), self.y.abs(), self.z.abs())
    }
    fn max_element(self) -> f32 {
        self.x.max(self.y).max(self.z)
    }
    fn is_nan(self) -> bool {
        self.x.is_nan() || self.y.is_nan() || self.z.is_nan()
    }
}
