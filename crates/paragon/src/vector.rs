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
}
