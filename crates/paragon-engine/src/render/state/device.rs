//! Device state and per-draw overrides.

use bevy::prelude::AlphaMode;
use bevy::render::render_resource::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction, Face, StencilFaceState, StencilOperation,
    StencilState,
};
use paragon_assets::RenderState;

// `sta::DeviceState`, the render states' order in the engine (0x004F93B0).
const Z_ENABLE: usize = 0;
const Z_WRITE_ENABLE: usize = 3;
const SRC_BLEND: usize = 5;
const DEST_BLEND: usize = 6;
const CULL_MODE: usize = 7;
const Z_FUNC: usize = 8;
const ALPHA_BLEND_ENABLE: usize = 11;
const ALPHA_TEST_ENABLE: usize = 4;
const ALPHA_REF: usize = 9;
const ALPHA_FUNC: usize = 10;
const STENCIL_ENABLE: usize = 19;
const STENCIL_FAIL: usize = 20;
const STENCIL_ZFAIL: usize = 21;
const STENCIL_PASS: usize = 22;
const STENCIL_FUNC: usize = 23;
const STENCIL_REF: usize = 24;
const STENCIL_MASK: usize = 25;
const STENCIL_WRITE_MASK: usize = 26;
const COLOR_WRITE_MASK: usize = 32;
const SLOPE_SCALE_DEPTH_BIAS: usize = 35;
const TWO_SIDED_STENCIL_MODE: usize = 36;
const CCW_STENCIL_FAIL: usize = 37;
const CCW_STENCIL_ZFAIL: usize = 38;
const CCW_STENCIL_PASS: usize = 39;
const CCW_STENCIL_FUNC: usize = 40;
const DEPTH_BIAS: usize = 46;
const BLEND_OP: usize = 33;
const SEPARATE_ALPHA_BLEND_ENABLE: usize = 47;
const SRC_BLEND_ALPHA: usize = 48;
const DEST_BLEND_ALPHA: usize = 49;
const BLEND_OP_ALPHA: usize = 50;

/// SRCBLENDALPHA in a scene that keeps its alpha: BLEND_ONE (`ApplyState`, 0x004FC28F).
#[cfg(any(feature = "gui", test))] // the portrait's scene (ui/portrait.rs) is the one that keeps its alpha
const KEPT_ALPHA_SRC_BLEND: u32 = 9;
/// DESTBLENDALPHA in a scene that keeps its alpha: BLEND_ONE (`ApplyState`, 0x004FC29F).
#[cfg(any(feature = "gui", test))] // the portrait's scene (ui/portrait.rs) is the one that keeps its alpha
const KEPT_ALPHA_DEST_BLEND: u32 = 9;
/// BLENDOPALPHA in a scene that keeps its alpha: BLENDOP_MAX (`ApplyState`, 0x004FC27F).
#[cfg(any(feature = "gui", test))] // the portrait's scene (ui/portrait.rs) is the one that keeps its alpha
const KEPT_ALPHA_BLEND_OP: u32 = 50;

/// ALPHATESTENABLE's test: the pixel passes where its alpha, in 0 to 255, compares to the reference by the function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlphaTest {
    /// The engine's code of the function (`sta::DeviceValue`, 26 never to 33 always: CMP_GREATER is 30).
    pub function: u32,
    /// ALPHAREF, 0 to 255.
    pub reference: u32,
}

impl AlphaTest {
    /// The test as a shader's uniform reads it: x the function's code (26 to 33), y the reference over 255, z 1.
    pub fn uniform(test: Option<Self>) -> bevy::math::Vec4 {
        test.map_or(bevy::math::Vec4::ZERO, |t| {
            bevy::math::Vec4::new(t.function as f32, t.reference as f32 / 255.0, 1.0, 0.0)
        })
    }

    /// Whether a pixel of `alpha` (0 to 1, as 8 bits) passes: what the shaders do with the uniform.
    #[cfg(test)]
    pub fn passes(self, alpha: f32) -> bool {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        match self.function {
            26 => false,
            27 => a < self.reference,
            28 => a == self.reference,
            29 => a <= self.reference,
            30 => a > self.reference,
            31 => a != self.reference,
            32 => a >= self.reference,
            _ => true,
        }
    }
}

/// DS_STENCILENABLE's face operations and masks (`D3DGraphicsDriver.cpp`, 0x004F93B0).
///
/// Direct3D 9 applies `DS_STENCIL*` to clockwise triangles and, when `DS_TWOSIDEDSTENCILMODE` is set,
/// `DS_CCW_STENCIL*` to counter-clockwise triangles. WebGPU's default `FrontFace::Ccw` matches `CULL_CCW` as
/// `Face::Front` and `CULL_CW` as `Face::Back`, so two-sided mode maps `DS_CCW_STENCIL*` to `front` and `DS_STENCIL*`
/// to `back`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stencil {
    pub front: StencilFaceState,
    pub back: StencilFaceState,
    pub read_mask: u32,
    pub write_mask: u32,
    pub reference: u32,
}

impl Stencil {
    pub fn state(self) -> StencilState {
        StencilState {
            front: self.front,
            back: self.back,
            read_mask: self.read_mask,
            write_mask: self.write_mask,
        }
    }
}

/// Precomputed draw-group depth biases (`order_bias`) for a material object at rest and under each fade attribute
/// (`dadefaultsub.sub.xml`: `Occluder`, `FadeoutGeometry` / `FadeoutGeometry2`, `PreEmitterFadeoutGeometry`,
/// `TransparentGeometry`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroupOrders {
    pub base: f32,
    pub cutoff: f32,
    pub fadeout: f32,
    pub pre_emitter: f32,
    pub lod_fade: f32,
}

impl GroupOrders {
    /// Returns the draw-group bias while faded by `mode`, preserving any multi-pass offset (`original_order - base`,
    /// e.g. `HairAlpha.mat` passes 2..4).
    pub fn faded_order(self, original_order: f32, mode: FadeMode, pre_emitter: bool) -> f32 {
        let pass_offset = original_order - self.base;
        let group = match mode {
            FadeMode::Cutoff => self.cutoff,
            FadeMode::Model if pre_emitter => self.pre_emitter,
            FadeMode::Model => self.fadeout,
            FadeMode::Tile { .. } | FadeMode::Tree => self.lod_fade,
        };
        group + pass_offset
    }
}

/// What a pass's state says to a pipeline: the key a material's pipeline is specialised on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Draw {
    /// ZENABLE (1, or 2 for a W buffer, which Bevy has not): off, nothing is tested or written.
    pub depth_test: bool,
    /// ZWRITEENABLE, effective only with the test on.
    pub depth_write: bool,
    pub depth_compare: CompareFunction,
    /// CULL_CW culls what Bevy's `Face::Back` does and CULL_CCW `Face::Front`: the Z-up root is a rotation (determinant
    /// +1) and indices are not reversed on load, and Direct3D and WebGPU both judge winding as seen on screen
    /// (HairAlphaPass3.sta says "Cull front-facing polys" over CULL_CCW). CULL_NONE is `None`.
    pub cull: Option<Face>,
    /// ALPHABLENDENABLE: the blend, with the alpha's own factors only where SEPARATEALPHABLENDENABLE is on (else the
    /// alpha takes the colour's, as Direct3D 9 does).
    pub blend: Option<BlendState>,
    /// COLORWRITEMASK, the low four bits red, green, blue, alpha.
    pub color_write_mask: u32,
    /// DEPTHBIAS, as the float's bits, and SLOPESCALEDEPTHBIAS: the same, both turned round for reverse-Z in [`apply`].
    pub depth_bias: u32,
    pub slope_bias: u32,
    /// ALPHATESTENABLE with ALPHAFUNC and ALPHAREF.
    pub alpha_test: Option<AlphaTest>,
    /// DS_STENCILENABLE with face ops, masks and reference.
    pub stencil: Option<Stencil>,
}

#[cfg(test)]
impl Draw {
    /// Fixture: a pass's own state, opaque and depth-written.
    pub(crate) fn opaque() -> Self {
        Self {
            depth_test: true,
            depth_write: true,
            depth_compare: CompareFunction::LessEqual,
            cull: Some(Face::Back),
            blend: None,
            color_write_mask: 0xF,
            depth_bias: 0,
            slope_bias: 0,
            alpha_test: None,
            stencil: None,
        }
    }
}

/// Who fades a model, and so which render state the fade overrides its first pass with (`MaterialStateOverride`'s mode,
/// 0x004F4D20; the callers' `AddState` calls). Every mode blends SRCALPHA over INVSRCALPHA and is entered only from
/// idle; the exact-0 skip is the instance's own rule (`MaterialObjectInstance::Render`, 0x004F5840), not the mode's.
// The trees' pipeline holds no `Draw` and takes the tree mode's blend and depth write on its own (material.rs's
// DaoTree).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FadeMode {
    /// Mode 0: the roof cutoff (`EclipseUmbraScene::ApplyCutoffToMesh`, 0x00466930; states 0x004669C5-0x004669F6): the
    /// depth write is left as the pass has it.
    Cutoff,
    /// Mode 2: SpeedTree materials (`SpeedTreeModel::CreateMaterials`, 0x0052D870: on the leaf cards', the leaf
    /// meshes', the fronds' and the branches' alike, 0x0052DBFA-0x0052DCF9): depth write off.
    Tree,
    /// Mode 4: a creature's or a model's opacity (`AnimBase::ApplyModelOpacity`, 0x00A61280; states
    /// 0x00A613B1-0x00A613CB), the near fade's and a corpse's: depth write left as it is.
    Model,
    /// Mode 5: a chunk tile's model (`ChunkTile::SetModelOpacity`, 0x005CC7D0; 0x005CC8BC-0x005CC906): depth test on,
    /// depth write off, and a depth bias of -0.00001 if its flag is set, else 0.
    Tile { biased: bool },
}

impl FadeMode {
    /// The blend every mode installs (ALPHABLENDENABLE 1, SRCBLEND SRCALPHA, DESTBLEND INVSRCALPHA): the alpha by the
    /// same factors, as Direct3D 9 blends it without SEPARATEALPHABLENDENABLE.
    pub fn blend() -> BlendState {
        let factor = BlendComponent {
            src_factor: BlendFactor::SrcAlpha,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        };
        BlendState {
            color: factor,
            alpha: factor,
        }
    }

    /// The depth write while faded by the mode, of a pass that writes it or not: the tree's and the tile's off
    /// (ZWRITEENABLE 0), the others the pass's.
    pub const fn depth_write(self, pass: bool) -> bool {
        match self {
            Self::Cutoff | Self::Model => pass,
            Self::Tree | Self::Tile { .. } => false,
        }
    }
}

impl Draw {
    /// The state the pass is drawn under while a model is faded by `mode`: the pass's own, with the blend, and the
    /// depth state the mode sets (see [`FadeMode`]). Modes 1 and 3 have no user.
    pub fn faded(self, mode: FadeMode) -> Self {
        let faded = Self {
            blend: Some(FadeMode::blend()),
            depth_write: mode.depth_write(self.depth_write),
            ..self
        };
        match mode {
            FadeMode::Cutoff | FadeMode::Model | FadeMode::Tree => faded,
            FadeMode::Tile { biased } => Self {
                depth_test: true,
                depth_bias: if biased { (-0.00001f32).to_bits() } else { 0 },
                ..faded
            },
        }
    }

    /// The state of a pass not drawn (`MaterialObjectInstance::Render` 0x004F5840 returning before its passes, core's
    /// `material_instance::render`): no colour, depth or stencil written, the rest as it was.
    pub fn skipped(self) -> Self {
        Self {
            color_write_mask: 0,
            depth_write: false,
            stencil: None,
            ..self
        }
    }

    /// `Graphics::MaterialStateManager::ApplyState` (0x004FBFF0), its last step: in a scene whose alpha is kept, the
    /// pass's alpha is blended on its own, ONE and ONE by MAX, whatever the pass's state says (SEPARATEALPHABLENDENABLE
    /// 1, BLENDOPALPHA, SRCBLENDALPHA, DESTBLENDALPHA at 0x004FC267-0x004FC2A5, set after the state's values and the
    /// defaults), so the target's alpha is the larger of the pixel's and the one already there. The flag is the scene's
    /// (`ISceneInstance` +0x8C), which `DrawScene` (0x00537E20) gives the manager (+0x5F0) while the scene draws and
    /// takes back after; `PortraitRenderer::Setup` sets it on the portrait's scene (0x007F41A4). Only a pass that
    /// blends changes: with ALPHABLENDENABLE off Direct3D 9 blends nothing, alpha included.
    ///
    /// The rest of the function is the module's (see its doc): the state's values over the defaults are
    /// `sta::Effective`'s, and the samplers are the `Image`'s. Left out: the skip of a state already applied
    /// (0x004FC066-0x004FC0A6, which the flag turns off, 0x004FC04E-0x004FC058) and the record of which values differ
    /// from the defaults (+0x94, +0x5E8) only save device calls, and a pipeline here holds its whole `Draw`; and the
    /// four values are not put back when the scene ends, so the engine's next scene blends its alpha the same way until
    /// a state names them, which only the frame buffer's alpha, never read, would show.
    #[cfg(any(feature = "gui", test))] // its one caller with the flag set, and the only one it changes, is ui/portrait.rs
    pub fn apply_state(self, keeps_alpha: bool) -> Self {
        let blend = match self.blend {
            Some(blend) if keeps_alpha => Some(BlendState {
                alpha: BlendComponent {
                    src_factor: blend_factor(KEPT_ALPHA_SRC_BLEND),
                    dst_factor: blend_factor(KEPT_ALPHA_DEST_BLEND),
                    operation: blend_operation(KEPT_ALPHA_BLEND_OP),
                },
                ..blend
            }),
            blend => blend,
        };
        Self { blend, ..self }
    }

    /// The `AlphaMode` Bevy chooses the render phase by: blended where the state blends or does not write depth/color
    /// (keeping non-depth-writing passes out of `DepthPrepass`), else opaque. A shader-specific alpha test overrides
    /// `Material::alpha_mode` with `AlphaMode::Mask` when it provides a discarding prepass fragment shader.
    pub fn alpha_mode(&self) -> AlphaMode {
        if self.blend.is_some() || !self.depth_write || self.color_write_mask == 0 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }
}

// The tile override disables depth writes even on a depth-writing pass.
const _: () = assert!(!FadeMode::Tile { biased: false }.depth_write(true));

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

/// The stencil compare, straight (not reversed like depth: stencil values are not reverse-Z).
fn stencil_compare(code: u32) -> CompareFunction {
    match code {
        26 => CompareFunction::Never,
        27 => CompareFunction::Less,
        28 => CompareFunction::Equal,
        29 => CompareFunction::LessEqual,
        30 => CompareFunction::Greater,
        31 => CompareFunction::NotEqual,
        32 => CompareFunction::GreaterEqual,
        _ => CompareFunction::Always,
    }
}

fn stencil_operation(code: u32) -> StencilOperation {
    match code {
        38 => StencilOperation::Keep,
        39 => StencilOperation::Zero,
        40 => StencilOperation::Replace,
        41 => StencilOperation::IncrementClamp,
        42 => StencilOperation::DecrementClamp,
        43 => StencilOperation::Invert,
        44 => StencilOperation::IncrementWrap,
        45 => StencilOperation::DecrementWrap,
        _ => StencilOperation::Keep,
    }
}

/// The pipeline settings of a pass's state. A value nothing sets (DefaultState.sta sets them all) is Direct3D's own
/// default: depth tested and written, less-equal, counter-clockwise culled, no blend, no stencil.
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
    let stencil_face = |func: usize, fail: usize, zfail: usize, pass: usize| StencilFaceState {
        compare: stencil_compare(get(func).unwrap_or(33)),
        fail_op: stencil_operation(get(fail).unwrap_or(38)),
        depth_fail_op: stencil_operation(get(zfail).unwrap_or(38)),
        pass_op: stencil_operation(get(pass).unwrap_or(38)),
    };
    let stencil = (get(STENCIL_ENABLE).unwrap_or(0) != 0).then(|| {
        let cw = stencil_face(STENCIL_FUNC, STENCIL_FAIL, STENCIL_ZFAIL, STENCIL_PASS);
        let (front, back) = if get(TWO_SIDED_STENCIL_MODE).unwrap_or(0) != 0 {
            let ccw = stencil_face(CCW_STENCIL_FUNC, CCW_STENCIL_FAIL, CCW_STENCIL_ZFAIL, CCW_STENCIL_PASS);
            (ccw, cw)
        } else {
            (cw, cw)
        };
        Stencil {
            front,
            back,
            read_mask: get(STENCIL_MASK).unwrap_or(0xFF) & 0xFF,
            write_mask: get(STENCIL_WRITE_MASK).unwrap_or(0xFF) & 0xFF,
            reference: get(STENCIL_REF).unwrap_or(0) & 0xFF,
        }
    });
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
        depth_bias: get(DEPTH_BIAS).unwrap_or(0),
        slope_bias: get(SLOPE_SCALE_DEPTH_BIAS).unwrap_or(0),
        alpha_test: (get(ALPHA_TEST_ENABLE).unwrap_or(0) != 0).then(|| AlphaTest {
            function: get(ALPHA_FUNC).unwrap_or(33),
            reference: get(ALPHA_REF).unwrap_or(0) & 255,
        }),
        stencil,
    }
}

#[cfg(test)]
mod tests;
