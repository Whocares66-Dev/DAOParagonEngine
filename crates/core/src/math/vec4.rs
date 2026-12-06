//! The exe's four-lane vector, `Math::Vector4f`, where a rule keeps its w: a point (w 1), a direction (w 0) or a place
//! still to be put over its w.

/// A four-lane vector as the engine keeps it (x, y, z, w).
pub type Vec4 = [f32; 4];

/// `Math::Vector4f::NormalizeW` (0x004D4650): the vector over its w, every lane, so a w that is not 0 comes out 1; a w
/// of 0 (a direction) leaves the vector as it is.
pub fn normalize_w(v: Vec4) -> Vec4 {
    let w = if v[3] == 0.0 { 1.0 } else { v[3] };
    v.map(|lane| lane / w)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `NormalizeW` (0x004D4650): a place is put over its w, w then 1; a direction (w 0) is left as it is.
    #[test]
    fn a_place_is_put_over_its_w_and_a_direction_is_left() {
        assert_eq!(normalize_w([2.0, 4.0, -6.0, 2.0]), [1.0, 2.0, -3.0, 1.0]);
        assert_eq!(normalize_w([1.0, -2.0, 3.0, -0.5]), [-2.0, 4.0, -6.0, 1.0]);
        assert_eq!(normalize_w([2.0, 4.0, 6.0, 0.0]), [2.0, 4.0, 6.0, 0.0]);
    }
}
