//! Angles by glam's own arithmetic, so the evade's and the aim's angles are the same to the bit.

/// glam's `acos_approx` (from DirectXMath's `XMScalarAcos`): a 7th-degree minimax approximation, the input clamped to [-1, 1].
#[allow(clippy::approx_constant)]
pub(crate) fn acos_approx(v: f32) -> f32 {
    let nonnegative = v >= 0.0;
    let x = v.abs();
    let mut omx = 1.0 - x;
    if omx < 0.0 {
        omx = 0.0;
    }
    let root = omx.sqrt();
    let mut result =
        ((((((-0.001_262_491_1 * x + 0.006_670_09) * x - 0.017_088_126) * x + 0.030_891_88) * x - 0.050_174_303) * x
            + 0.088_978_99)
            * x
            - 0.214_598_8)
            * x
            + 1.570_796_3;
    result *= root;
    if nonnegative {
        result
    } else {
        std::f32::consts::PI - result
    }
}
