//! A pass's render state (a `.sta`, DAOLib #295) as Bevy's pipeline and sampler settings.
//!
//! The engine draws a pass under DefaultState.sta's values with the pass's named ones over them, restoring the defaults
//! for what the next state does not name (`MaterialState` and its manager, 0x004F93B0 to 0x004FC2C0; `ApplyState`
//! 0x004FBFF0 step 7), so a pass never inherits from the one before. Core reads that (`sta::Effective`; the shim gives
//! it as [`RenderState`]); this maps the engine's own codes (`sta::DeviceValue`, 0x004F98B0, and `sta::SamplerValue`,
//! 0x004F9F10) to what a Bevy material's `specialize` and sampler take. The anisotropy is never a material's: the engine
//! refuses SAMP_MAXANISOTROPY from a file (0x004F9EB8), the options give it.
//!
//! Sampler states are not here: the family states name them by `SamplerName` (3,339 of the install's 4,510 entries), which
//! [`RenderState`] leaves out, and in Bevy a sampler belongs to the `Image`.

use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction, Face};
use daolib_sys::RenderState;

// `sta::DeviceState`, the render states' order in the engine (0x004F93B0).
const Z_ENABLE: usize = 0;
const Z_WRITE_ENABLE: usize = 3;
const SRC_BLEND: usize = 5;
const DEST_BLEND: usize = 6;
const CULL_MODE: usize = 7;
const Z_FUNC: usize = 8;
const ALPHA_BLEND_ENABLE: usize = 11;
const COLOR_WRITE_MASK: usize = 32;
const BLEND_OP: usize = 33;
const SEPARATE_ALPHA_BLEND_ENABLE: usize = 47;
const SRC_BLEND_ALPHA: usize = 48;
const DEST_BLEND_ALPHA: usize = 49;
const BLEND_OP_ALPHA: usize = 50;

/// What a pass's state says to a pipeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// ZENABLE (1, or 2 for a W buffer, which Bevy has not): off, nothing is tested or written.
    pub depth_test: bool,
    /// ZWRITEENABLE, effective only with the test on.
    pub depth_write: bool,
    pub depth_compare: CompareFunction,
    /// CULL_CW culls what Bevy's `Face::Back` does and CULL_CCW `Face::Front`: the Z-up root is a rotation (determinant +1)
    /// and indices are not reversed on load, and Direct3D and WebGPU both judge winding as seen on screen (HairAlphaPass3.sta
    /// says "Cull front-facing polys" over CULL_CCW). CULL_NONE is `None`.
    pub cull: Option<Face>,
    /// ALPHABLENDENABLE: the blend, with the alpha's own factors only where SEPARATEALPHABLENDENABLE is on (else the alpha
    /// takes the colour's, as Direct3D 9 does).
    pub blend: Option<BlendState>,
    /// COLORWRITEMASK, the low four bits red, green, blue, alpha.
    pub color_write_mask: u32,
}

fn blend_factor(code: u32) -> BlendFactor {
    match code {
        8 => BlendFactor::Zero,
        9 => BlendFactor::One,
        10 => BlendFactor::Src,
        11 => BlendFactor::OneMinusSrc,
        12 => BlendFactor::SrcAlpha,
        13 => BlendFactor::OneMinusSrcAlpha,
        14 => BlendFactor::DstAlpha,
        15 => BlendFactor::OneMinusDstAlpha,
        16 => BlendFactor::Dst,
        17 => BlendFactor::OneMinusDst,
        18 => BlendFactor::SrcAlphaSaturated,
        21 => BlendFactor::Constant,
        22 => BlendFactor::OneMinusConstant,
        // The engine's two unnamed codes (19, 20) and anything else: the Direct3D default, ONE.
        _ => BlendFactor::One,
    }
}

fn blend_operation(code: u32) -> BlendOperation {
    match code {
        47 => BlendOperation::Subtract,
        48 => BlendOperation::ReverseSubtract,
        49 => BlendOperation::Min,
        50 => BlendOperation::Max,
        _ => BlendOperation::Add,
    }
}

/// The depth compare, turned round: Bevy's depth is reverse-Z (1 at the near plane, 0 at the far, cleared to 0; its own
/// pipeline tests `GreaterEqual`), where Direct3D's grows with distance, so the game's "nearer" is Bevy's "greater".
fn compare(code: u32) -> CompareFunction {
    match code {
        26 => CompareFunction::Never,
        27 => CompareFunction::Greater,
        28 => CompareFunction::Equal,
        29 => CompareFunction::GreaterEqual,
        30 => CompareFunction::Less,
        31 => CompareFunction::NotEqual,
        32 => CompareFunction::LessEqual,
        33 => CompareFunction::Always,
        _ => CompareFunction::GreaterEqual,
    }
}

/// The pipeline settings of a pass's state. A value nothing sets (DefaultState.sta sets them all) is Direct3D's own
/// default: depth tested and written, less-equal, counter-clockwise culled, no blend.
pub fn draw(state: &RenderState) -> Draw {
    let get = |at: usize| state.device[at];
    let component = |src: usize, dst: usize, op: usize| BlendComponent {
        src_factor: blend_factor(get(src).unwrap_or(9)),
        dst_factor: blend_factor(get(dst).unwrap_or(8)),
        operation: blend_operation(get(op).unwrap_or(46)),
    };
    let colour = component(SRC_BLEND, DEST_BLEND, BLEND_OP);
    let alpha = if get(SEPARATE_ALPHA_BLEND_ENABLE).unwrap_or(0) != 0 {
        component(SRC_BLEND_ALPHA, DEST_BLEND_ALPHA, BLEND_OP_ALPHA)
    } else {
        colour
    };
    Draw {
        depth_test: get(Z_ENABLE).unwrap_or(1) != 0,
        depth_write: get(Z_WRITE_ENABLE).unwrap_or(1) != 0,
        depth_compare: compare(get(Z_FUNC).unwrap_or(29)),
        cull: match get(CULL_MODE).unwrap_or(25) {
            23 => None,
            24 => Some(Face::Back),
            _ => Some(Face::Front),
        },
        blend: (get(ALPHA_BLEND_ENABLE).unwrap_or(0) != 0).then_some(BlendState { color: colour, alpha }),
        color_write_mask: get(COLOR_WRITE_MASK).unwrap_or(15) & 15,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::{SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};

    fn state(set: &[(usize, u32)]) -> RenderState {
        let mut state = RenderState {
            device: [None; STATE_COUNT],
            samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
        };
        for &(at, value) in set {
            state.device[at] = Some(value);
        }
        state
    }

    /// Clouds.sta as DAOLib's note quotes it: SRCALPHA over INVSRCALPHA, no culling, depth tested and not written.
    #[test]
    fn a_blended_state_maps_to_the_blend_and_the_depth_settings() {
        let d = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (CULL_MODE, 23),
            (Z_WRITE_ENABLE, 0),
            (Z_FUNC, 29),
        ]));
        let blend = d.blend.expect("blended");
        assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
        assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
        assert_eq!(
            blend.alpha, blend.color,
            "the alpha takes the colour's factors without the separate flag"
        );
        assert_eq!(
            (d.cull, d.depth_write, d.depth_compare),
            (None, false, CompareFunction::GreaterEqual)
        );
    }

    /// With SEPARATEALPHABLENDENABLE the alpha has its own factors; with ALPHABLENDENABLE off there is no blend.
    #[test]
    fn the_alpha_has_its_own_factors_only_when_separate() {
        let d = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (SEPARATE_ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND_ALPHA, 9),
            (DEST_BLEND_ALPHA, 8),
            (BLEND_OP_ALPHA, 50),
        ]));
        let blend = d.blend.unwrap();
        assert_eq!(blend.alpha.src_factor, BlendFactor::One);
        assert_eq!(blend.alpha.dst_factor, BlendFactor::Zero);
        assert_eq!(blend.alpha.operation, BlendOperation::Max);
        assert!(draw(&state(&[(SRC_BLEND, 12)])).blend.is_none());
    }

    /// A state naming nothing is Direct3D's default: tested, written, less-equal, counter-clockwise culled, all colours.
    #[test]
    fn nothing_set_is_direct3ds_default() {
        let d = draw(&state(&[]));
        assert_eq!(
            (d.depth_test, d.depth_write, d.depth_compare, d.cull, d.color_write_mask),
            (true, true, CompareFunction::GreaterEqual, Some(Face::Front), 15)
        );
    }

    /// The compare is turned for reverse-Z: the game's LESSEQUAL (nearer or as near) is Bevy's GREATEREQUAL, and the others
    /// likewise; the symmetric ones stay.
    #[test]
    fn the_depth_compare_is_turned_for_reverse_z() {
        let of = |code| draw(&state(&[(Z_FUNC, code)])).depth_compare;
        assert_eq!(of(27), CompareFunction::Greater);
        assert_eq!(of(29), CompareFunction::GreaterEqual);
        assert_eq!(of(30), CompareFunction::Less);
        assert_eq!(of(32), CompareFunction::LessEqual);
        assert_eq!(
            (of(26), of(28), of(31), of(33)),
            (
                CompareFunction::Never,
                CompareFunction::Equal,
                CompareFunction::NotEqual,
                CompareFunction::Always
            )
        );
    }

    /// CULL_CW removes Bevy's back faces and CULL_CCW its front faces.
    #[test]
    fn the_cull_maps_to_the_face() {
        let of = |code| draw(&state(&[(CULL_MODE, code)])).cull;
        assert_eq!((of(23), of(24), of(25)), (None, Some(Face::Back), Some(Face::Front)));
    }
}
