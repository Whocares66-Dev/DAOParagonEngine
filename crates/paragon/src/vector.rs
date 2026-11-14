//! Core's vectors and Bevy's. The rules (paragon-core) have their own `Vec2`, `Vec3` and `Quat`, which hold only the exe's
//! operations; Bevy has glam's. This is the one place the two meet: app code that calls a rule converts here, with
//! [`ToCore::core`] on glam's value going in and [`ToGlam::glam`] on core's coming out. The components are the same floats
//! in the same order (the game's space on both sides: `coords` turns a point between the game's space and Bevy's), so
//! nothing is computed and nothing is lost.

use bevy::math::{Quat, Vec2, Vec3};
use paragon_core::math as rules;

/// glam's value as the rules' type.
pub trait ToCore {
    type Core;
    fn core(self) -> Self::Core;
}

/// The rules' value as glam's type.
pub trait ToGlam {
    type Glam;
    fn glam(self) -> Self::Glam;
}

impl ToCore for Vec2 {
    type Core = rules::Vec2;
    fn core(self) -> rules::Vec2 {
        rules::Vec2::new(self.x, self.y)
    }
}

impl ToGlam for rules::Vec2 {
    type Glam = Vec2;
    fn glam(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

impl ToCore for Vec3 {
    type Core = rules::Vec3;
    fn core(self) -> rules::Vec3 {
        rules::Vec3::new(self.x, self.y, self.z)
    }
}

impl ToGlam for rules::Vec3 {
    type Glam = Vec3;
    fn glam(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

impl ToCore for Quat {
    type Core = rules::Quat;
    fn core(self) -> rules::Quat {
        rules::Quat::from_xyzw(self.x, self.y, self.z, self.w)
    }
}

impl ToGlam for rules::Quat {
    type Glam = Quat;
    fn glam(self) -> Quat {
        Quat::from_xyzw(self.x, self.y, self.z, self.w)
    }
}

/// Bevy's affine transform as the rules' matrix (the exe's rows applied to a column): its three axes are the columns,
/// its translation each row's fourth float, the last row (0, 0, 0, 1).
impl ToCore for bevy::math::Affine3A {
    type Core = rules::Mat4;
    fn core(self) -> rules::Mat4 {
        let (x, y, z, t) = (
            self.matrix3.x_axis,
            self.matrix3.y_axis,
            self.matrix3.z_axis,
            self.translation,
        );
        rules::Mat4 {
            rows: [
                [x.x, y.x, z.x, t.x],
                [x.y, y.y, z.y, t.y],
                [x.z, y.z, z.z, t.z],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }
}

/// A value that may be absent converts when it is there.
impl<T: ToCore> ToCore for Option<T> {
    type Core = Option<T::Core>;
    fn core(self) -> Option<T::Core> {
        self.map(ToCore::core)
    }
}

impl<T: ToGlam> ToGlam for Option<T> {
    type Glam = Option<T::Glam>;
    fn glam(self) -> Option<T::Glam> {
        self.map(ToGlam::glam)
    }
}

/// A list converts by its elements (a path's points).
impl<T: ToCore> ToCore for Vec<T> {
    type Core = Vec<T::Core>;
    fn core(self) -> Vec<T::Core> {
        self.into_iter().map(ToCore::core).collect()
    }
}

impl<T: ToGlam> ToGlam for Vec<T> {
    type Glam = Vec<T::Glam>;
    fn glam(self) -> Vec<T::Glam> {
        self.into_iter().map(ToGlam::glam).collect()
    }
}

/// So does a fixed run of them (a triangle's corners).
impl<T: ToCore, const N: usize> ToCore for [T; N] {
    type Core = [T::Core; N];
    fn core(self) -> [T::Core; N] {
        self.map(ToCore::core)
    }
}

impl<T: ToGlam, const N: usize> ToGlam for [T; N] {
    type Glam = [T::Glam; N];
    fn glam(self) -> [T::Glam; N] {
        self.map(ToGlam::glam)
    }
}

/// Bevy's rotation of a creature whose orientation vector (the object's +0x130, the movement controller's) is `orientation`:
/// about z by its bearing, `Vector3::ToAngle` (0x004EE570), as the model's turn takes it (slot +0x80, 0x00A5CBE0). The one
/// place the walker's orientation becomes a `Transform`'s.
pub fn yaw_rotation(orientation: rules::Vec3) -> Quat {
    Quat::from_rotation_z(yaw_radians(orientation))
}

/// The bearing of an orientation vector as Bevy's turn about z, radians: `Vector3::ToAngle` (0x004EE570) made radians by the
/// exe's double ([`rules::angle::degrees_to_radians`]). For the app's root motion, which still holds its facing as Bevy's yaw.
pub fn yaw_radians(orientation: rules::Vec3) -> f32 {
    rules::angle::degrees_to_radians(orientation.to_angle())
}

/// The orientation vector of a `Transform`'s turn about z: `Vector3::FromAngle` (0x004EAE30) of its bearing, on the ground
/// and unit, as `CCObject::SetFacing` (0x00699EB0) writes one.
pub fn orientation_of(rotation: Quat) -> rules::Vec3 {
    rules::Vec3::from_angle(rotation.to_euler(bevy::math::EulerRot::ZYX).0.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_value_crosses_and_comes_back_the_same() {
        let v = Vec3::new(1.5, -2.0, 0.25);
        assert_eq!(v.core(), rules::Vec3::new(1.5, -2.0, 0.25));
        assert_eq!(v.core().glam(), v);
        let p = Vec2::new(3.0, -4.5);
        assert_eq!(p.core().glam(), p);
        let q = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);
        assert_eq!(q.core(), rules::Quat::from_xyzw(0.1, 0.2, 0.3, 0.9));
        assert_eq!(q.core().glam(), q);
        assert_eq!(Some(v).core().glam(), Some(v));
        assert_eq!(None::<Vec3>.core(), None);
        assert_eq!(vec![v, v].core().glam(), vec![v, v]);
        assert_eq!([p, p].core().glam(), [p, p]);
    }

    /// The matrix moves a point and turns a direction as Bevy's transform does.
    #[test]
    fn an_affine_transform_crosses_as_the_same_map() {
        let a = bevy::math::Affine3A::from_scale_rotation_translation(
            Vec3::new(2.0, 3.0, 4.0),
            Quat::from_rotation_z(0.7) * Quat::from_rotation_x(-0.4),
            Vec3::new(10.0, -20.0, 30.0),
        );
        let p = Vec3::new(0.5, -1.5, 2.5);
        assert!((a.core().transform_point(p.core()).glam() - a.transform_point3(p)).length() < 1e-4);
        assert!((a.core().transform_vector(p.core()).glam() - a.transform_vector3(p)).length() < 1e-4);
        assert_eq!(a.core().translation().glam(), Vec3::from(a.translation));
    }
}
