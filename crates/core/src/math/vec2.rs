//! [`Vec2`]: a vector on the ground. The exe has no two-component vector: this is its `Vector3` or `Math::Vector4f` where
//! the z is 0 or never read, and each operation is that layout's with z 0.

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use super::Vec3;

/// The x and y of one of the exe's vectors. Equality is `Vector3::Equals`'s (0x004D4EB0) float compares.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    /// The x and y of `Vector3::Zero` (0x00465770).
    pub const ZERO: Self = Self::new(0.0, 0.0);
    /// The x and y of `Vector3::UnitX` (0x00451960).
    pub const X: Self = Self::new(1.0, 0.0);
    /// The x and y of `Vector3::UnitY` (0x004EDE20).
    pub const Y: Self = Self::new(0.0, 1.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The two floats (x, y) as a file or a save holds them.
    pub const fn from_array([x, y]: [f32; 2]) -> Self {
        Self { x, y }
    }

    /// The two floats (x, y), as a file or a save holds them.
    pub const fn to_array(self) -> [f32; 2] {
        [self.x, self.y]
    }

    /// The exe's vector this is the x and y of, with the z given (a copy with z 0 is `Vector3::AngleBetweenRadians`'s at
    /// 0x004D4C40).
    pub const fn extend(self, z: f32) -> Vec3 {
        Vec3::new(self.x, self.y, z)
    }

    /// `Vector3::Dot3` (0x008D8B60) with both z 0: y*y' + x*x'.
    pub fn dot(self, o: Self) -> f32 {
        self.extend(0.0).dot(o.extend(0.0))
    }

    /// The z of `Vector3::Cross` (0x00451AF0) of the two with z 0: o.y*x - o.x*y, as `Vector3::SignedAngleBetweenRadians`
    /// takes it for the side one vector is on of another (0x004D4CD5 to 0x004D4CE4). Over 0 where `o` is counterclockwise.
    pub fn cross(self, o: Self) -> f32 {
        self.extend(0.0).cross(o.extend(0.0)).z
    }

    /// `Vector3::Normalized` (0x00451A30) of the vector with z 0, as `Vector3::AngleBetweenRadians` normalises its copies
    /// (0x004D4C5B): the unit vector, (1, 0) for one whose squared length is 1e-6 or less.
    pub fn normalized(self) -> Self {
        self.extend(0.0).normalized().xy()
    }

    /// `Vector3::LengthSquared2D` (0x004EADB0): y*y + x*x (`FADDP` at 0x004EADD7), plus the square of a zero z
    /// (0x004EADD9), stored as a float.
    pub fn length_squared(self) -> f32 {
        let (x, y) = (f64::from(self.x), f64::from(self.y));
        (y * y + x * x) as f32
    }

    /// `Vector3::Magnitude` (0x00451990) with z 0: the square root of y*y + x*x, as `Vector3::Elevation` takes the length
    /// on the ground (0x004EE5A0).
    pub fn length(self) -> f32 {
        self.extend(0.0).length()
    }

    /// `Math::Vector4f::DistanceSquaredXY` (0x004EADF0): the difference in single precision (`SUBPS` at 0x004EAE05), then
    /// dx*dx + dy*dy (`FADDP` at 0x004EAE1B) plus the square of a zero (0x004EAE1D).
    pub fn distance_squared(self, o: Self) -> f32 {
        let d = self - o;
        let (x, y) = (f64::from(d.x), f64::from(d.y));
        (x * x + y * y) as f32
    }

    /// `Math::Vector4f::Distance` (0x004519D0) with both z equal: the square root of [`Self::distance_squared`]'s sum.
    pub fn distance(self, o: Self) -> f32 {
        self.extend(0.0).distance(o.extend(0.0))
    }

    /// `Geometry::WithinRadius2D` (0x004EB340): whether a circle of radius `ra` about `self` and one of `rb` about `b` meet
    /// on the ground, edges touching included. The difference is taken in single precision (`SUBPS`, 0x004EB355); dy² + dx²
    /// is summed on the x87 stack, where the squares are exact, plus 0² (`FLDZ`, 0x004EB377), and stored as a float
    /// (0x004EB37F); the radii's sum and its square are left unrounded on the stack (0x004EB365 to 0x004EB389). In when the
    /// stored sum is at most that square (`FCOMPP`, `TEST AH, 0x41`, `JP` at 0x004EB38B to 0x004EB392); a NaN is out.
    pub fn within_radius(self, ra: f32, b: Self, rb: f32) -> bool {
        let (dx, dy) = (f64::from(self.x - b.x), f64::from(self.y - b.y));
        let squared = (dy * dy + dx * dx) as f32;
        let reach = f64::from(ra) + f64::from(rb);
        f64::from(squared) <= reach * reach
    }
}

/// The difference by component in single precision: `SUBPS` (`Math::Vector4f::DistanceSquaredXY` at 0x004EAE05).
impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

/// The sum by component in single precision: `ADDPS` (`Renderer::ShadowMaps::Partition::BuildFrustum` at 0x00451F1D).
impl Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

/// `Math::Vector4f::ScaledXYZ` (0x00462010): each component times the float (`MULPS` at 0x00462050).
impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

/// Each component's sign changed (`FCHS`, as `Quaternion::Conjugate` 0x004CBCB0 at 0x004CBCB6).
impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, s: f32) {
        *self = *self * s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each operation is the exe's three-component one with z 0: the same bits.
    #[test]
    fn each_operation_is_vector3s_with_z_zero() {
        let (a, b) = (Vec2::new(3.0e-1, 1.0e4), Vec2::new(-7.5, 2.25));
        let (a3, b3) = (a.extend(0.0), b.extend(0.0));
        assert_eq!(a.dot(b).to_bits(), a3.dot(b3).to_bits());
        assert_eq!(a.length().to_bits(), a3.length().to_bits());
        assert_eq!(a.distance(b).to_bits(), a3.distance(b3).to_bits());
        assert_eq!(a.distance_squared(b).to_bits(), a3.distance_squared(b3).to_bits());
        assert_eq!((a + b).extend(0.0), a3 + b3);
        assert_eq!((a - b).extend(0.0), a3 - b3);
        assert_eq!((a * 3.0).extend(0.0), a3 * 3.0);
        assert_eq!((-a).extend(0.0), -a3);
    }

    /// 0x00451A30 and 0x00451AF0 on the ground: no direction is (1, 0), and the cross is over 0 counterclockwise.
    #[test]
    fn normalized_and_cross_are_vector3s_on_the_ground() {
        assert_eq!(Vec2::ZERO.normalized(), Vec2::X);
        assert_eq!(Vec2::new(0.0, 5e-4).normalized(), Vec2::X);
        assert_eq!(Vec2::new(3.0, 4.0).normalized(), Vec2::new(0.6, 0.8));
        assert_eq!(Vec2::X.cross(Vec2::Y), 1.0);
        assert_eq!(Vec2::Y.cross(Vec2::X), -1.0);
        assert_eq!(Vec2::new(2.0, 3.0).cross(Vec2::new(4.0, 6.0)), 0.0);
    }

    /// 0x004EADB0 and 0x004EADF0: the sums of two squares, and 0 for no length (nothing is guarded).
    #[test]
    fn lengths_and_distances_on_the_ground() {
        assert_eq!(Vec2::new(3.0, 4.0).length_squared(), 25.0);
        assert_eq!(Vec2::new(3.0, 4.0).length(), 5.0);
        assert_eq!(Vec2::ZERO.length(), 0.0);
        assert_eq!(Vec2::new(1.0, 1.0).distance(Vec2::new(4.0, 5.0)), 5.0);
        assert_eq!(Vec2::new(1.0, 1.0).distance_squared(Vec2::new(4.0, 5.0)), 25.0);
        assert_eq!(Vec2::from_array([1.0, 2.0]).to_array(), [1.0, 2.0]);
        assert_eq!(Vec3::new(1.0, 2.0, 3.0).xy(), Vec2::new(1.0, 2.0));
    }

    /// 0x004EB340: circles meet when the distance is at most the radii's sum, touching included, and a NaN never meets.
    #[test]
    fn circles_meet_at_or_inside_the_sum_of_their_radii() {
        let (a, b) = (Vec2::ZERO, Vec2::new(3.0, 4.0));
        assert!(a.within_radius(2.0, b, 3.0), "touching");
        assert!(a.within_radius(4.0, b, 3.0));
        assert!(!a.within_radius(2.0, b, 2.5));
        assert_eq!(a.within_radius(2.0, b, 3.0), b.within_radius(3.0, a, 2.0));
        assert!(!Vec2::new(f32::NAN, 0.0).within_radius(1.0e9, b, 1.0e9));
    }
}
