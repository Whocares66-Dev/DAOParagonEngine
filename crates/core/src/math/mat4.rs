//! [`Mat4`]: the exe's `Math::Matrix4x4f`, sixteen floats by rows, applied to a column vector (a point's translation is
//! each row's fourth float).

use super::{Quat, Vec3};

/// Sixteen floats, four rows of four, as `Math::Matrix4x4f` lays them out: `rows[r][c]` is the float at +4(4r + c).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub rows: [[f32; 4]; 4],
}

impl Mat4 {
    /// `Math::Matrix4x4f::GetIdentity` (0x004D38E0): the static at 0x00C2BFB0, zeroed then 1 on its diagonal.
    pub const IDENTITY: Self = Self {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    /// `Math::Matrix4x4f::FromQuaternionTranslationScale` (0x004D3E30): the quaternion's rotation, each column times its
    /// own scale (x's column by `scale.x`, and so on), the translation in each row's fourth float, the last row
    /// (0, 0, 0, 1). The diagonal is written with w² (x² + w² - y² - z², not 1 - 2(y² + z²)), so a quaternion that is not
    /// unit scales the matrix by its squared length; it is not normalised.
    pub fn from_quaternion_translation_scale(q: Quat, translation: Vec3, scale: Vec3) -> Self {
        let Quat { x, y, z, w } = q;
        let (yy, zz) = (y * y, z * z);
        let xy = x * 2.0 * y;
        let w2 = w * 2.0;
        let zx = z * x * 2.0;
        let ww_xx = w * w - x * x;
        let yz = (y + y) * z;
        Self {
            rows: [
                [
                    scale.x * (((x * x + w * w) - yy) - zz),
                    (xy - z * w2) * scale.y,
                    (zx + y * w2) * scale.z,
                    translation.x,
                ],
                [
                    (z * w2 + xy) * scale.x,
                    ((ww_xx + yy) - zz) * scale.y,
                    (yz - x * w2) * scale.z,
                    translation.y,
                ],
                [
                    (zx - y * w2) * scale.x,
                    (x * w2 + yz) * scale.y,
                    (zz + (ww_xx - yy)) * scale.z,
                    translation.z,
                ],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    /// `Math::Matrix4x4f::FromQuaternionTranslation` (0x004D3D00): [`Self::from_quaternion_translation_scale`]'s matrix
    /// with no scale, the same products.
    pub fn from_quaternion_translation(q: Quat, translation: Vec3) -> Self {
        Self::from_quaternion_translation_scale(q, translation, Vec3::new(1.0, 1.0, 1.0))
    }

    /// `Math::Matrix4x4f::MultiplyVector4` (0x004D3730): the matrix times the column (x, y, z, w), each row's products
    /// summed y's first, then x's, z's and w's.
    pub fn multiply_vector4(&self, [x, y, z, w]: [f32; 4]) -> [f32; 4] {
        self.rows.map(|[mx, my, mz, mw]| my * y + mx * x + mz * z + mw * w)
    }

    /// A point through the matrix, as `ObjectNodeEmitter::Birth` places a spawn volume's sample (0x0053F980):
    /// [`Self::multiply_vector4`] of (p, 1), then `Math::Vector4f::NormalizeW` (0x004D4650), which divides all four by the
    /// w unless the w is 0 ([`crate::rendering::light::normalize_w`]).
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        let [x, y, z, _] = crate::rendering::light::normalize_w(self.multiply_vector4([p.x, p.y, p.z, 1.0]));
        Vec3::new(x, y, z)
    }

    /// A direction through the matrix, as `ObjectNodeEmitter::Birth` turns unit z where no direction is given
    /// (0x0053FA72-0x0053FA95): [`Self::multiply_vector4`] of (v, 0), its x, y and z; not normalised, so a scaled matrix
    /// lengthens it.
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        let [x, y, z, _] = self.multiply_vector4([v.x, v.y, v.z, 0.0]);
        Vec3::new(x, y, z)
    }

    /// The translation: each of the first three rows' fourth float, where `FromQuaternionTranslation` (0x004D3D00) stores
    /// it (+0xC, +0x1C, +0x2C).
    pub fn translation(&self) -> Vec3 {
        let [[.., x], [.., y], [.., z], _] = self.rows;
        Vec3::new(x, y, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004D38E0 and 0x004D3730: the identity leaves the four floats as they are.
    #[test]
    fn the_identity_changes_nothing() {
        assert_eq!(
            Mat4::IDENTITY.multiply_vector4([1.0, -2.0, 3.0, 4.0]),
            [1.0, -2.0, 3.0, 4.0]
        );
        assert_eq!(Mat4::IDENTITY.translation(), Vec3::ZERO);
    }

    /// 0x004D3730: rows times a column. A matrix whose first row is (1, 2, 3, 4) gives x' = x + 2y + 3z + 4w.
    #[test]
    fn multiply_vector4_is_rows_times_a_column() {
        let m = Mat4 {
            rows: [
                [1.0, 2.0, 3.0, 4.0],
                [0.0, 1.0, 0.0, 0.0],
                [5.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        };
        assert_eq!(
            m.multiply_vector4([1.0, 10.0, 100.0, 1000.0]),
            [4321.0, 10.0, 5.0, 1000.0]
        );
    }

    /// 0x004D3E30: the translation sits in each row's fourth float and moves a point but not a direction; each column
    /// carries its own scale.
    #[test]
    fn a_built_matrix_scales_turns_then_moves() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let m = Mat4::from_quaternion_translation_scale(quarter, Vec3::new(10.0, 20.0, 30.0), Vec3::new(2.0, 3.0, 4.0));
        assert_eq!(m.translation(), Vec3::new(10.0, 20.0, 30.0));
        // +x, scaled by 2, turned onto +y, then moved.
        assert!((m.transform_point(Vec3::X) - Vec3::new(10.0, 22.0, 30.0)).length() < 1e-5);
        assert!((m.transform_vector(Vec3::X) - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5);
        assert!((m.transform_vector(Vec3::Y) - Vec3::new(-3.0, 0.0, 0.0)).length() < 1e-5);
        assert!((m.transform_vector(Vec3::Z) - Vec3::new(0.0, 0.0, 4.0)).length() < 1e-5);
        let unscaled = Mat4::from_quaternion_translation(quarter, Vec3::ZERO);
        for v in [Vec3::X, Vec3::Y, Vec3::new(0.3, -2.0, 1.5)] {
            assert!(
                (unscaled.transform_vector(v) - quarter.rotate(v)).length() < 1e-5,
                "the quaternion's own turn"
            );
        }
    }

    /// 0x004D3E30 does not normalise its quaternion: one of length 2 gives a matrix four times as large.
    #[test]
    fn a_quaternion_that_is_not_unit_scales_the_matrix() {
        let doubled = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
        let m = Mat4::from_quaternion_translation(doubled, Vec3::ZERO);
        assert_eq!(m.transform_vector(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(4.0, 8.0, 12.0));
    }

    /// 0x004D4650: the point's four floats are divided by its w, except a w of 0, which divides by 1; a NaN w is
    /// divided by (the unordered compare at 0x004D4668 takes the `JNZ` at 0x004D4673), so the point is NaN.
    #[test]
    fn a_point_is_divided_by_its_w_unless_that_is_zero() {
        let mut m = Mat4::IDENTITY;
        m.rows[3] = [0.0, 0.0, 0.0, 2.0];
        assert_eq!(m.transform_point(Vec3::new(2.0, 4.0, 6.0)), Vec3::new(1.0, 2.0, 3.0));
        m.rows[3] = [0.0, 0.0, 0.0, 0.0];
        assert_eq!(m.transform_point(Vec3::new(2.0, 4.0, 6.0)), Vec3::new(2.0, 4.0, 6.0));
        m.rows[3] = [0.0, 0.0, 0.0, f32::NAN];
        let p = m.transform_point(Vec3::new(2.0, 4.0, 6.0));
        assert!(p.x.is_nan() && p.y.is_nan() && p.z.is_nan(), "{p:?}");
    }
}
