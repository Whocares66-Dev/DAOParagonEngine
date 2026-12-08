//! A pass's render state (a `.sta`, DAOLib #295) as Bevy's pipeline settings: [`Draw`] is the one hashable key every
//! family's material holds (from `MaterialObject.state`) and [`apply`] the one place `specialize` sets it.
//!
//! The engine draws a pass under DefaultState.sta's values with the pass's named ones over them, restoring the defaults
//! for what the next state does not name (`MaterialState` and its manager, 0x004F93B0 to 0x004FC2C0; `ApplyState`
//! 0x004FBFF0 step 7), so a pass never inherits from the one before. Core reads that (`sta::Effective`; the shim gives
//! it as [`RenderState`]); this maps the engine's own codes (`sta::DeviceValue`, 0x004F98B0, and `sta::SamplerValue`,
//! 0x004F9F10) to wgpu's. The engine takes the anisotropy level from its options (0x004F9EB8). Paragon requests
//! 16x when a pass selects TEXFILT_ANISOTROPIC.
//!
//! An alpha test is not a pipeline setting in wgpu: [`Draw::alpha_test`] reaches each shader's uniform instead.
//!
//! A texture's sampler is [`Sampler`]: the family states name most by `SamplerName` (3,339 of the install's 4,510
//! entries), which the shim places at the unit the pass's pixel shader binds the texture to (`TextureSampler`), and in
//! Bevy a sampler belongs to the `Image`, so the level's loader keys its pictures by it.

use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSamplerBorderColor, ImageSamplerDescriptor};
use bevy::prelude::AlphaMode;
use bevy::render::render_resource::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, ColorWrites, CompareFunction, DepthBiasState, Face,
    RenderPipelineDescriptor,
};
use bevy::shader::ShaderDefVal;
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
const COLOR_WRITE_MASK: usize = 32;
const SLOPE_SCALE_DEPTH_BIAS: usize = 35;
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
        }
    }
}

/// Who fades a model, and so which render state the fade overrides its first pass with (`MaterialStateOverride`'s mode,
/// 0x004F4D20; the callers' `AddState` calls). Every mode blends SRCALPHA over INVSRCALPHA and is entered only from
/// idle; the exact-0 skip is the instance's own rule (`MaterialObjectInstance::Render`, 0x004F5840), not the mode's.
// The tile mode has no caller yet: a tile is not faded. The trees' pipeline holds no `Draw` and takes the tree mode's
// blend and depth write on its own (material.rs's DaoTree).
#[allow(dead_code)]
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
    pub fn depth_write(self, pass: bool) -> bool {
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
    /// `material_instance::render`): no colour and no depth written, the rest as it was.
    pub fn skipped(self) -> Self {
        Self {
            color_write_mask: 0,
            depth_write: false,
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

    /// The `AlphaMode` Bevy chooses the render phase by: blended where the state blends, else opaque. A test is the
    /// shader's, not an `AlphaMode::Mask`.
    pub fn alpha_mode(&self) -> AlphaMode {
        if self.blend.is_some() {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }
}

/// Sets a specialised pipeline to a pass's state: the faces culled, the depth write, compare and bias, the blend and
/// the colour write mask. Bevy's depth is reverse-Z, so the bias pushes the other way: the slope scale is negated, and
/// the constant (INFERRED, #169: DEPTHBIAS is a fraction of the 24-bit range of Direct3D 9's buffer) likewise.
pub fn apply(descriptor: &mut RenderPipelineDescriptor, draw: &Draw) {
    let frame_def = hdr_frame_shader_def(!crate::render::frame_space::vanilla_gamma_enabled());
    descriptor.vertex.shader_defs.push(frame_def.clone());
    descriptor.primitive.cull_mode = draw.cull;
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(draw.depth_write && draw.depth_test);
        depth.depth_compare = Some(if draw.depth_test {
            draw.depth_compare
        } else {
            CompareFunction::Always
        });
        // A state with no bias leaves the pipeline's own (a shadow pass's, Bevy's).
        if draw.depth_bias != 0 || draw.slope_bias != 0 {
            depth.bias = DepthBiasState {
                constant: (-f32::from_bits(draw.depth_bias) * 16_777_216.0) as i32,
                slope_scale: -f32::from_bits(draw.slope_bias),
                clamp: 0.0,
            };
        }
    }
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(frame_def);
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = draw.blend;
            target.write_mask = ColorWrites::from_bits_truncate(draw.color_write_mask);
        }
    }
}

pub(super) fn hdr_frame_shader_def(hdr: bool) -> ShaderDefVal {
    ShaderDefVal::Bool("DAO_HDR_FRAME".into(), hdr)
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use bevy::asset::Assets;
    use bevy::render::render_resource::FragmentState;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

    #[test]
    fn material_pipeline_supplies_the_frame_definition_to_both_stages() {
        let mut pipeline = RenderPipelineDescriptor {
            fragment: Some(FragmentState::default()),
            ..Default::default()
        };
        apply(&mut pipeline, &Draw::opaque());
        let expected = hdr_frame_shader_def(!crate::render::frame_space::vanilla_gamma_enabled());
        assert_eq!(pipeline.vertex.shader_defs, std::slice::from_ref(&expected));
        assert_eq!(pipeline.fragment.unwrap().shader_defs, [expected]);
    }

    #[test]
    fn fog_and_headroom_specialize_for_both_frame_spaces() {
        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let library = Shader::from_wesl(
            include_str!("shaders/dao_common.wesl"),
            "embedded://paragon/render/shaders/dao_common.wesl",
        );
        cache.set_shader(shaders.add(library.clone()).id(), library);
        let caller = Shader::from_wesl(
            r#"
import paragon::render::shaders::dao_common::{apply_fog, tint_divide};
@fragment
fn fragment(@location(0) colour: vec3<f32>, @location(1) to_eye: vec3<f32>) -> @location(0) vec4<f32> {
    let lit = tint_divide(colour, vec4<f32>(0.0));
    return vec4<f32>(apply_fog(lit, to_eye, vec4<f32>(0.6, 0.6, 0.6, 1.0), vec4<f32>(0.0, 1.0, 0.0, 0.0)), 1.0);
}
"#,
            "shaders/frame_space_test.wesl",
        );
        let id = shaders.add(caller.clone()).id();
        cache.set_shader(id, caller);
        for hdr in [false, true] {
            let wgsl = cache.get(0, id, &[hdr_frame_shader_def(hdr)]).unwrap();
            assert_eq!(wgsl.contains("fog_t * fog_t"), hdr);
            assert_eq!(wgsl.contains("kept * (colour - fog_colour.rgb)"), !hdr);
            assert_eq!(wgsl.contains("return max(colour, vec3<f32>(0.0))"), hdr);
            assert_eq!(wgsl.contains("saturate(colour / divisor)"), !hdr);
            let module =
                naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap();
        }

        let wall = 0.015;
        let fog = 0.60;
        let blend = |kept: f32| {
            let amount = 1.0 - kept;
            wall + amount * amount * (fog - wall)
        };
        assert_eq!(blend(1.0), wall);
        assert_eq!(blend(0.0), fog);
        assert!((blend(0.85) - 0.028_162_5).abs() < 1e-7);
    }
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
        depth_bias: get(DEPTH_BIAS).unwrap_or(0),
        slope_bias: get(SLOPE_SCALE_DEPTH_BIAS).unwrap_or(0),
        alpha_test: (get(ALPHA_TEST_ENABLE).unwrap_or(0) != 0).then(|| AlphaTest {
            function: get(ALPHA_FUNC).unwrap_or(33),
            reference: get(ALPHA_REF).unwrap_or(0) & 255,
        }),
    }
}

// `sta::SamplerType`, a stage's sampler states in the engine's order (0x004F9DE0).
const SAMP_ADDRESS_U: usize = 0;
const SAMP_ADDRESS_V: usize = 1;
const SAMP_ADDRESS_W: usize = 2;
const SAMP_MAG_FILTER: usize = 3;
const SAMP_MIN_FILTER: usize = 4;
const SAMP_MIP_FILTER: usize = 5;
const SAMP_BORDER_COLOR: usize = 11;

// `sta::SamplerValue`, the engine's codes of the sampler values (0x004F9F10).
const TEXADD_WRAP: u32 = 0;
const TEXADD_MIRROR: u32 = 1;
const TEXADD_CLAMP: u32 = 2;
const TEXADD_BORDER: u32 = 3;
const TEXADD_MIRROR_ONCE: u32 = 4;
const TEXFILT_NONE: u32 = 5;
const TEXFILT_POINT: u32 = 6;
const TEXFILT_LINEAR: u32 = 7;
const TEXFILT_ANISOTROPIC: u32 = 8;

/// BORDERCOLOR's opaque white and opaque black, as Direct3D 9's ARGB words: the shadow maps' 4294967295 in every lit
/// family's state; Sky.sta's smpCelestialBody is 0, transparent black.
const BORDER_OPAQUE_WHITE: u32 = 0xFFFF_FFFF;
const BORDER_OPAQUE_BLACK: u32 = 0xFF00_0000;

/// A texture's sampler as its pass sets it, in the engine's codes: the addressing in U, V and W, the three filters and
/// the border colour. A type nothing sets keeps what the device's state cache was reset to (`D3DStateCache::Reset`,
/// 0x0086F550: every sampler wrapped, point-filtered, no mip filter, border colour 0), though DefaultState.sta, under
/// every pass, sets the addressing and filters of all 16 stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sampler {
    address: [u32; 3],
    mag: u32,
    min: u32,
    mip: u32,
    border: u32,
}

impl Sampler {
    /// DefaultState.sta's stages 0 to 9: linear in min, mag and mip, wrapped in U, V and W. What a pass binds a texture
    /// its pixel shader does not sample with (Paragon's ports bind each family's textures whatever the shader at the
    /// detail level samples), and what a picture of no pass is read with.
    pub const LINEAR_WRAP: Self = Self {
        address: [TEXADD_WRAP; 3],
        mag: TEXFILT_LINEAR,
        min: TEXFILT_LINEAR,
        mip: TEXFILT_LINEAR,
        border: 0,
    };

    /// Linear and clamped: what every lit family's state gives smpLightmap (DAMshOpqe1S.sta and its kin,
    /// DATerrain.sta), for the lightmaps Bevy's own `Lightmap` reads, which no pass of the game's draws.
    pub const LINEAR_CLAMP: Self = Self {
        address: [TEXADD_CLAMP; 3],
        ..Self::LINEAR_WRAP
    };

    /// The sampler a pass gives one of its textures (the shim's `TextureSampler`: the unit's states as the pass's state
    /// sets them), each type it leaves unset at the device's reset value (0x0086F550).
    pub fn of(states: &[Option<u32>; paragon_assets::SAMPLER_STATE_COUNT]) -> Self {
        let axis = |at: usize| states[at].unwrap_or(TEXADD_WRAP);
        Self {
            address: [axis(SAMP_ADDRESS_U), axis(SAMP_ADDRESS_V), axis(SAMP_ADDRESS_W)],
            mag: states[SAMP_MAG_FILTER].unwrap_or(TEXFILT_POINT),
            min: states[SAMP_MIN_FILTER].unwrap_or(TEXFILT_POINT),
            mip: states[SAMP_MIP_FILTER].unwrap_or(TEXFILT_NONE),
            border: states[SAMP_BORDER_COLOR].unwrap_or(0),
        }
    }

    /// The sampler as Bevy's `Image` holds it. wgpu requires linear min, mag and mip filters for anisotropy.
    /// A mip filter of TEXFILT_NONE still restricts sampling to the largest mip.
    pub fn descriptor(self) -> ImageSamplerDescriptor {
        let [u, v, w] = self.address.map(address_mode);
        let bordered = self.address.contains(&TEXADD_BORDER);
        let mut descriptor = ImageSamplerDescriptor {
            address_mode_u: u,
            address_mode_v: v,
            address_mode_w: w,
            mag_filter: filter(self.mag),
            min_filter: filter(self.min),
            mipmap_filter: filter(self.mip),
            lod_max_clamp: if self.mip == TEXFILT_NONE {
                0.0
            } else {
                ImageSamplerDescriptor::default().lod_max_clamp
            },
            border_color: bordered.then(|| border_colour(self.border)),
            ..ImageSamplerDescriptor::default()
        };
        if [self.mag, self.min, self.mip].contains(&TEXFILT_ANISOTROPIC) {
            descriptor.set_anisotropic_filter(16);
        }
        descriptor
    }
}

/// SAMP_ADDRESSU, V and W. TEXADD_MIRRORONCE (mirrored once about 0, then clamped) has no wgpu mode and no shipped
/// state names it (states.erf's 178 files): within -1 to 1, where it differs from the clamp, it mirrors as MirrorRepeat
/// does.
fn address_mode(code: u32) -> ImageAddressMode {
    match code {
        TEXADD_MIRROR | TEXADD_MIRROR_ONCE => ImageAddressMode::MirrorRepeat,
        TEXADD_CLAMP => ImageAddressMode::ClampToEdge,
        TEXADD_BORDER => ImageAddressMode::ClampToBorder,
        _ => ImageAddressMode::Repeat,
    }
}

/// SAMP_MAGFILTER, MINFILTER and MIPFILTER: TEXFILT_POINT and TEXFILT_NONE nearest, the other filter modes
/// (LINEAR, PYRAMIDALQUAD, GAUSSIANQUAD) linear. NONE is no filter only as a mip filter
/// ([`Sampler::descriptor`] clamps the level); as a min or mag filter (BSSRDFBlur.sta's stage 0) Direct3D 9 takes it as
/// point.
fn filter(code: u32) -> ImageFilterMode {
    match code {
        TEXFILT_NONE | TEXFILT_POINT => ImageFilterMode::Nearest,
        _ => ImageFilterMode::Linear,
    }
}

/// SAMP_BORDERCOLOR, an ARGB word, as one of the colours wgpu borders with: the install names 0xFFFFFFFF and 0 only.
fn border_colour(argb: u32) -> ImageSamplerBorderColor {
    match argb {
        BORDER_OPAQUE_WHITE => ImageSamplerBorderColor::OpaqueWhite,
        BORDER_OPAQUE_BLACK => ImageSamplerBorderColor::OpaqueBlack,
        _ => ImageSamplerBorderColor::TransparentBlack,
    }
}

#[cfg(test)]
mod sampler_tests {
    use super::*;

    fn states(set: &[(usize, u32)]) -> [Option<u32>; paragon_assets::SAMPLER_STATE_COUNT] {
        let mut states = [None; paragon_assets::SAMPLER_STATE_COUNT];
        for &(at, value) in set {
            states[at] = Some(value);
        }
        states
    }

    /// DAMshOpqe1S.sta's smpFresnelMask: POINT in min and mag, mip filter NONE, CLAMP in U and V; W, which it leaves,
    /// wrapped as the reset leaves it (0x0086F550).
    #[test]
    fn damshopqe1s_fresnel_mask_is_point_unmipped_and_clamped() {
        let fresnel = Sampler::of(&states(&[
            (SAMP_MIN_FILTER, TEXFILT_POINT),
            (SAMP_MAG_FILTER, TEXFILT_POINT),
            (SAMP_MIP_FILTER, TEXFILT_NONE),
            (SAMP_ADDRESS_U, TEXADD_CLAMP),
            (SAMP_ADDRESS_V, TEXADD_CLAMP),
        ]));
        let d = fresnel.descriptor();
        assert_eq!(
            (d.mag_filter, d.min_filter),
            (ImageFilterMode::Nearest, ImageFilterMode::Nearest)
        );
        assert_eq!(
            d.lod_max_clamp, 0.0,
            "a mip filter of NONE reads the largest picture alone"
        );
        assert_eq!(d.address_mode_u, ImageAddressMode::ClampToEdge);
        assert_eq!(d.address_mode_v, ImageAddressMode::ClampToEdge);
        assert_eq!(d.address_mode_w, ImageAddressMode::Repeat);
        assert_eq!(d.border_color, None);
        assert_eq!(d.anisotropy_clamp, 1);
    }

    /// D3DStateCache::Reset (0x0086F550): a sampler no state sets is wrapped, point-filtered, with no mip filter.
    #[test]
    fn d3d_state_cache_reset_0x0086f550_leaves_a_sampler_point_unmipped_and_wrapped() {
        let d = Sampler::of(&states(&[])).descriptor();
        assert_eq!(
            (d.mag_filter, d.min_filter),
            (ImageFilterMode::Nearest, ImageFilterMode::Nearest)
        );
        assert_eq!(d.lod_max_clamp, 0.0);
        let modes = [d.address_mode_u, d.address_mode_v, d.address_mode_w];
        assert_eq!(modes, [ImageAddressMode::Repeat; 3]);
    }

    /// Sky.sta's smpCelestialBody: BORDER in U and V with border colour 0, transparent black, so the moon's picture
    /// ends at its edge; the shadow maps' BORDER is opaque white.
    #[test]
    fn sky_celestial_body_borders_transparent_and_the_shadow_maps_white() {
        let celestial_body = Sampler::of(&states(&[
            (SAMP_ADDRESS_U, TEXADD_BORDER),
            (SAMP_ADDRESS_V, TEXADD_BORDER),
            (SAMP_BORDER_COLOR, 0),
            (SAMP_MIN_FILTER, TEXFILT_LINEAR),
            (SAMP_MAG_FILTER, TEXFILT_LINEAR),
            (SAMP_MIP_FILTER, TEXFILT_LINEAR),
        ]));
        let moon = celestial_body.descriptor();
        assert_eq!(
            (moon.address_mode_u, moon.address_mode_v),
            (ImageAddressMode::ClampToBorder, ImageAddressMode::ClampToBorder)
        );
        assert_eq!(moon.border_color, Some(ImageSamplerBorderColor::TransparentBlack));
        let shadow = Sampler::of(&states(&[
            (SAMP_ADDRESS_U, TEXADD_BORDER),
            (SAMP_BORDER_COLOR, BORDER_OPAQUE_WHITE),
        ]));
        let white = Some(ImageSamplerBorderColor::OpaqueWhite);
        assert_eq!(shadow.descriptor().border_color, white);
    }

    /// DefaultState.sta's stages are linear and mipmapped.
    #[test]
    fn the_default_stages_are_linear_without_anisotropy() {
        for sampler in [Sampler::LINEAR_WRAP, Sampler::LINEAR_CLAMP] {
            let d = sampler.descriptor();
            let filters = [d.mag_filter, d.min_filter, d.mipmap_filter];
            assert_eq!(filters, [ImageFilterMode::Linear; 3]);
            assert!(d.lod_max_clamp > 0.0);
            assert_eq!(d.anisotropy_clamp, 1);
        }
        let wrap = Sampler::LINEAR_WRAP.descriptor();
        assert_eq!(wrap.address_mode_u, ImageAddressMode::Repeat);
        let clamp = Sampler::LINEAR_CLAMP.descriptor();
        assert_eq!(clamp.address_mode_u, ImageAddressMode::ClampToEdge);
    }

    #[test]
    fn anisotropic_stages_use_all_linear_filters_and_a_16x_clamp() {
        for stage in [SAMP_MIN_FILTER, SAMP_MAG_FILTER, SAMP_MIP_FILTER] {
            let d = Sampler::of(&states(&[
                (SAMP_MIN_FILTER, TEXFILT_POINT),
                (SAMP_MAG_FILTER, TEXFILT_POINT),
                (SAMP_MIP_FILTER, TEXFILT_POINT),
                (stage, TEXFILT_ANISOTROPIC),
            ]))
            .descriptor();
            assert_eq!(d.anisotropy_clamp, 16);
            assert_eq!(
                [d.mag_filter, d.min_filter, d.mipmap_filter],
                [ImageFilterMode::Linear; 3]
            );
            assert!(d.lod_max_clamp > 0.0);
        }
    }

    #[test]
    fn an_anisotropic_stage_with_no_mip_filter_keeps_the_base_level_clamp() {
        let anisotropic = Sampler::of(&states(&[(SAMP_MIN_FILTER, TEXFILT_ANISOTROPIC)]));
        let d = anisotropic.descriptor();
        assert_eq!(d.anisotropy_clamp, 16);
        assert_eq!(
            [d.mag_filter, d.min_filter, d.mipmap_filter],
            [ImageFilterMode::Linear; 3]
        );
        assert_eq!(d.lod_max_clamp, 0.0);
    }

    /// TEXADD_MIRROR (PPQuadNoBlendMirror.sta) mirrors.
    #[test]
    fn texadd_mirror_mirrors() {
        let d = Sampler::of(&states(&[(SAMP_ADDRESS_U, TEXADD_MIRROR)])).descriptor();
        assert_eq!(d.address_mode_u, ImageAddressMode::MirrorRepeat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_assets::{SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};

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

    /// The compare is turned for reverse-Z: the game's LESSEQUAL (nearer or as near) is Bevy's GREATEREQUAL, and the
    /// others likewise; the symmetric ones stay.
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

    /// ALPHATESTENABLE, ALPHAFUNC and ALPHAREF: Static1_Punch's state tests GREATER than 127; a pixel passes by the
    /// function.
    #[test]
    fn the_alpha_test_is_read_and_compares() {
        let d = draw(&state(&[(ALPHA_TEST_ENABLE, 1), (ALPHA_FUNC, 30), (ALPHA_REF, 127)]));
        let test = d.alpha_test.expect("tested");
        assert!(test.passes(128.0 / 255.0) && !test.passes(127.0 / 255.0));
        assert!(draw(&state(&[(ALPHA_FUNC, 30)])).alpha_test.is_none());
        let at_least = AlphaTest {
            function: 32,
            reference: 8,
        };
        assert!(at_least.passes(8.0 / 255.0) && !at_least.passes(7.0 / 255.0));
        assert_eq!(AlphaTest::uniform(None), bevy::math::Vec4::ZERO);
    }

    /// A fade installs the blend and the mode's depth state on the pass's own: the roof and a model leave the depth
    /// write as it is, a tree and a tile switch it off, a tile also tests depth and biases when flagged.
    #[test]
    fn a_fade_overrides_by_its_mode() {
        let opaque = draw(&state(&[(Z_WRITE_ENABLE, 1), (Z_ENABLE, 1)]));
        for mode in [FadeMode::Cutoff, FadeMode::Model] {
            let d = opaque.faded(mode);
            assert!(d.blend.is_some() && d.depth_write, "{mode:?}");
        }
        assert!(!opaque.faded(FadeMode::Tree).depth_write);
        let tile = opaque.faded(FadeMode::Tile { biased: true });
        assert!(!tile.depth_write && tile.depth_test);
        assert_eq!(f32::from_bits(tile.depth_bias), -0.00001);
        assert_eq!(opaque.faded(FadeMode::Tile { biased: false }).depth_bias, 0);
        let written = draw(&state(&[(Z_WRITE_ENABLE, 1)])).faded(FadeMode::Cutoff);
        assert!(
            written.depth_write,
            "a pass that writes depth keeps writing it under the roof's fade"
        );
    }

    /// CreateMaterials (0x0052D870) gives mode 2 ALPHABLENDENABLE 1, SRCBLEND SRCALPHA, DESTBLEND INVSRCALPHA
    /// (0x0052DC0F-0x0052DC25), and no separate alpha blend: the alpha blends by the same factors, added.
    #[test]
    fn create_materials_0x0052d870_mode_2_blends_srcalpha_over_invsrcalpha() {
        let blend = FadeMode::blend();
        assert_eq!((blend.color, blend.alpha), (OVER, OVER));
        let unblended = draw(&state(&[(ALPHA_BLEND_ENABLE, 0), (SRC_BLEND, 9), (DEST_BLEND, 8)]));
        assert_eq!(unblended.faded(FadeMode::Tree).blend, Some(blend));
        let other = draw(&state(&[(ALPHA_BLEND_ENABLE, 1), (SRC_BLEND, 9), (DEST_BLEND, 9)]));
        assert_eq!(other.faded(FadeMode::Tree).blend, Some(blend));
    }

    /// Mode 2's ZWRITEENABLE 0 (0x0052DC30): a pass that writes depth does not while faded; the depth test, its
    /// compare, the cull and the alpha test are the pass's (the override names no other state).
    #[test]
    fn create_materials_0x0052d870_mode_2_turns_the_depth_write_off_and_leaves_the_rest() {
        assert!(!FadeMode::Tree.depth_write(true) && !FadeMode::Tree.depth_write(false));
        let pass = draw(&state(&[
            (Z_ENABLE, 1),
            (Z_WRITE_ENABLE, 1),
            (Z_FUNC, 32),
            (CULL_MODE, 23),
            (ALPHA_TEST_ENABLE, 1),
            (ALPHA_FUNC, 30),
            (ALPHA_REF, 84),
        ]));
        let faded = pass.faded(FadeMode::Tree);
        assert!(!faded.depth_write);
        assert_eq!(
            Draw {
                depth_write: pass.depth_write,
                blend: pass.blend,
                ..faded
            },
            pass
        );
    }

    /// The phase follows the blend.
    #[test]
    fn the_alpha_mode_follows_the_blend() {
        assert!(matches!(
            draw(&state(&[(ALPHA_BLEND_ENABLE, 1)])).alpha_mode(),
            AlphaMode::Blend
        ));
        assert!(matches!(draw(&state(&[])).alpha_mode(), AlphaMode::Opaque));
    }

    /// ParseDeviceStateName (0x004F93B0) gives the other 33 names the indices 1, 2, 12 to 31, 34, 36 to 45
    /// (DS_FILLMODE, DS_SHADEMODE, the fog, stencil, clip and multisample states, DS_SCISSORTESTENABLE, the CCW stencil
    /// states, the further colour write masks, DS_BLENDFACTOR, DS_SRGBWRITEENABLE): a state set there is none of the
    /// ones a pass's pipeline is read from.
    #[test]
    fn parse_device_state_name_0x004f93b0_keeps_the_other_names_off_the_indices_read() {
        let others: Vec<(usize, u32)> = [1, 2]
            .into_iter()
            .chain(12..=31)
            .chain([34])
            .chain(36..=45)
            .map(|at| (at, 1))
            .collect();
        assert_eq!(others.len(), 33);
        assert_eq!(draw(&state(&others)), draw(&state(&[])));
    }

    /// ParseDeviceStateName (0x004F93B0) puts DS_ZENABLE at 0, DS_ZWRITEENABLE 3, DS_ALPHATESTENABLE 4, DS_SRCBLEND 5,
    /// DS_DESTBLEND 6, DS_CULLMODE 7, DS_ZFUNC 8, DS_ALPHAREF 9, DS_ALPHAFUNC 10, DS_ALPHABLENDENABLE 11,
    /// DS_COLORWRITEMASK 32, DS_BLENDOP 33, DS_SLOPESCALEDEPTHBIAS 35, DS_DEPTHBIAS 46, DS_SEPARATEALPHABLENDENABLE 47,
    /// DS_SRCBLENDALPHA 48, DS_DESTBLENDALPHA 49, DS_BLENDOPALPHA 50: a state DAOLib fills at those indices is read as
    /// those states.
    #[test]
    fn parse_device_state_name_0x004f93b0_reads_the_states_at_the_engines_indices() {
        let d = draw(&state(&[
            (0, 0),
            (3, 0),
            (4, 1),
            (5, 12),
            (6, 13),
            (7, 23),
            (8, 30),
            (9, 127),
            (10, 30),
            (11, 1),
            (32, 1),
            (33, 47),
            (35, 2.0f32.to_bits()),
            (46, 0.5f32.to_bits()),
            (47, 1),
            (48, 9),
            (49, 8),
            (50, 50),
        ]));
        assert!(!d.depth_test, "DS_ZENABLE is 0");
        assert!(!d.depth_write, "DS_ZWRITEENABLE is 3");
        assert_eq!(d.cull, None, "DS_CULLMODE is 7");
        assert_eq!(d.depth_compare, CompareFunction::Less, "DS_ZFUNC is 8");
        let blend = d.blend.expect("DS_ALPHABLENDENABLE is 11");
        assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha, "DS_SRCBLEND is 5");
        assert_eq!(
            blend.color.dst_factor,
            BlendFactor::OneMinusSrcAlpha,
            "DS_DESTBLEND is 6"
        );
        assert_eq!(
            d.alpha_test,
            Some(AlphaTest {
                function: 30,
                reference: 127
            }),
            "DS_ALPHATESTENABLE 4, DS_ALPHAREF 9, DS_ALPHAFUNC 10"
        );
        assert_eq!(d.color_write_mask, 1, "DS_COLORWRITEMASK is 32");
        assert_eq!(f32::from_bits(d.slope_bias), 2.0, "DS_SLOPESCALEDEPTHBIAS is 35");
        assert_eq!(f32::from_bits(d.depth_bias), 0.5, "DS_DEPTHBIAS is 46");
        assert_eq!(blend.color.operation, BlendOperation::Subtract, "DS_BLENDOP is 33");
        assert_eq!(
            (blend.alpha.src_factor, blend.alpha.dst_factor, blend.alpha.operation),
            (BlendFactor::One, BlendFactor::Zero, BlendOperation::Max),
            "DS_SEPARATEALPHABLENDENABLE 47, DS_SRCBLENDALPHA 48, DS_DESTBLENDALPHA 49, DS_BLENDOPALPHA 50"
        );
    }

    /// ParseDeviceStateName (0x004F93B0) names 51 states, 0 to 0x32 (DS_BLENDOPALPHA the last).
    #[test]
    fn parse_device_state_name_0x004f93b0_names_51_device_states() {
        assert_eq!(STATE_COUNT, 51);
        assert_eq!(BLEND_OP_ALPHA, STATE_COUNT - 1);
    }

    /// The alpha a scene that keeps its alpha blends by (0x004FC267-0x004FC2A5): ONE and ONE by MAX.
    const KEPT: BlendComponent = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Max,
    };

    /// SRCALPHA over INVSRCALPHA, ADD.
    const OVER: BlendComponent = BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOperation::Add,
    };

    fn over() -> Draw {
        draw(&state(&[(ALPHA_BLEND_ENABLE, 1), (SRC_BLEND, 12), (DEST_BLEND, 13)]))
    }

    /// A pass is drawn under its state's values and the defaults for the rest: a state naming only CULL_NONE tests and
    /// writes depth, less-equal, and does not blend. A state naming nothing is Direct3D's default: tested, written,
    /// less-equal, counter-clockwise culled, all colours.
    #[test]
    fn a_state_naming_only_the_cull_takes_the_defaults_for_the_rest() {
        let d = draw(&state(&[(CULL_MODE, 23)]));
        assert_eq!(d.cull, None);
        let nothing = draw(&state(&[]));
        assert_eq!(nothing.cull, Some(Face::Front));
        assert_eq!(Draw { cull: None, ..nothing }, d);
        assert_eq!(
            (
                d.depth_test,
                d.depth_write,
                d.depth_compare,
                d.blend,
                d.color_write_mask
            ),
            (true, true, CompareFunction::GreaterEqual, None, 15)
        );
        assert_eq!((d.depth_bias, d.slope_bias, d.alpha_test), (0, 0, None));
    }

    /// A pass never inherits from the one before: after a blended pass with no depth write, a state naming only the
    /// cull is drawn as if nothing came before it, kept alpha or not.
    #[test]
    fn a_pass_does_not_inherit_from_the_pass_before() {
        let alone = draw(&state(&[(CULL_MODE, 24)])).apply_state(true);
        let before = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (Z_WRITE_ENABLE, 0),
            (CULL_MODE, 23),
        ]))
        .apply_state(true);
        assert_eq!(before.blend.expect("blended").alpha, KEPT);
        let after = draw(&state(&[(CULL_MODE, 24)])).apply_state(true);
        assert_eq!(after, alone);
        assert_eq!(
            (after.blend, after.depth_write, after.cull),
            (None, true, Some(Face::Back))
        );
    }

    /// In a scene that keeps its alpha a blended pass's alpha is ONE and ONE by MAX, in place of the alpha factors its
    /// state gives, separate or not.
    #[test]
    fn a_scene_that_keeps_its_alpha_blends_the_alpha_one_and_one_by_max() {
        let separate = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (SEPARATE_ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND_ALPHA, 8),
            (DEST_BLEND_ALPHA, 13),
            (BLEND_OP_ALPHA, 47),
        ]));
        for pass in [over(), separate] {
            assert_eq!(pass.apply_state(true).blend.expect("blended").alpha, KEPT);
        }
    }

    /// The kept alpha leaves the colour's blend, and everything but the blend, as the state has it.
    #[test]
    fn a_scene_that_keeps_its_alpha_keeps_the_colour_blend() {
        let pass = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (BLEND_OP, 47),
            (Z_WRITE_ENABLE, 0),
            (CULL_MODE, 23),
        ]));
        let kept = pass.apply_state(true);
        assert_eq!(
            kept.blend.expect("blended").color,
            BlendComponent {
                operation: BlendOperation::Subtract,
                ..OVER
            }
        );
        assert_eq!(
            Draw {
                blend: pass.blend,
                ..kept
            },
            pass
        );
    }

    /// The kept alpha does not turn blending on: with ALPHABLENDENABLE off the pass is as its state has it.
    #[test]
    fn a_scene_that_keeps_its_alpha_leaves_an_unblended_pass_unblended() {
        let pass = draw(&state(&[(ALPHA_BLEND_ENABLE, 0), (SRC_BLEND, 12), (DEST_BLEND, 13)]));
        let kept = pass.apply_state(true);
        assert_eq!(kept.blend, None);
        assert_eq!(kept, pass);
        assert!(matches!(kept.alpha_mode(), AlphaMode::Opaque));
    }

    /// Without the flag the pass is drawn as its state has it: the alpha takes the colour's factors, or its own where
    /// SEPARATEALPHABLENDENABLE is on.
    #[test]
    fn a_scene_that_does_not_keep_its_alpha_draws_the_state_as_it_is() {
        let shared = over();
        assert_eq!(shared.apply_state(false), shared);
        assert_eq!(shared.apply_state(false).blend.unwrap().alpha, OVER);
        let separate = draw(&state(&[
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (SEPARATE_ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND_ALPHA, 9),
            (DEST_BLEND_ALPHA, 8),
        ]));
        let alpha = separate.apply_state(false).blend.unwrap().alpha;
        assert_eq!(
            (alpha.src_factor, alpha.dst_factor, alpha.operation),
            (BlendFactor::One, BlendFactor::Zero, BlendOperation::Add)
        );
    }

    /// The kept alpha is the last thing set, after a fade's override of the pass's state: colour SRCALPHA over
    /// INVSRCALPHA, alpha ONE and ONE by MAX.
    #[test]
    fn the_kept_alpha_overrides_a_fade() {
        let opaque = draw(&state(&[(Z_ENABLE, 1), (Z_WRITE_ENABLE, 1)]));
        let blend = opaque
            .faded(FadeMode::Model)
            .apply_state(true)
            .blend
            .expect("faded blends");
        assert_eq!((blend.color, blend.alpha), (OVER, KEPT));
    }

    /// The kept alpha reaches the pipeline: the target's blend has the state's colour and the MAX alpha.
    #[test]
    fn the_kept_alpha_keeps_the_pass_in_the_blended_phase() {
        let kept = over().apply_state(true);
        assert!(matches!(kept.alpha_mode(), AlphaMode::Blend));
        assert_eq!(kept.apply_state(true), kept);
    }

    /// SetState (0x004FC2C0) on the state already set changes nothing (0x004FBB33-0x004FBB71, 0x004FC066-0x004FC0A6),
    /// and set after any other state it comes to the same values: the same state draws the same, twice running or
    /// after a pass that names other things.
    #[test]
    fn set_state_0x004fc2c0_the_same_state_draws_the_same_whatever_came_before() {
        let set = [
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 12),
            (DEST_BLEND, 13),
            (CULL_MODE, 23),
        ];
        for keeps_alpha in [false, true] {
            let first = draw(&state(&set)).apply_state(keeps_alpha);
            assert_eq!(draw(&state(&set)).apply_state(keeps_alpha), first);
            let other = draw(&state(&[(Z_ENABLE, 0), (CULL_MODE, 24), (COLOR_WRITE_MASK, 0)])).apply_state(keeps_alpha);
            assert_ne!(other, first);
            assert_eq!(draw(&state(&set)).apply_state(keeps_alpha), first);
        }
    }

    /// SetState (0x004FC2C0) ends with ApplyState's kept-alpha step (0x004FC25E-0x004FC2A5), after BeginState and the
    /// restore of the defaults: a state set after one that names its own alpha blend keeps its own colour blend and
    /// blends its alpha ONE and ONE by MAX, and without the flag takes nothing of the alpha blend named before it.
    #[test]
    fn set_state_0x004fc2c0_ends_with_the_kept_alpha_whatever_the_pass_before_named() {
        let before = [
            (ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND, 9),
            (DEST_BLEND, 8),
            (SEPARATE_ALPHA_BLEND_ENABLE, 1),
            (SRC_BLEND_ALPHA, 8),
            (DEST_BLEND_ALPHA, 9),
            (BLEND_OP_ALPHA, 47),
        ];
        let _kept_before = draw(&state(&before)).apply_state(true);
        let kept = over().apply_state(true).blend.expect("blended");
        assert_eq!((kept.color, kept.alpha), (OVER, KEPT));
        let _plain_before = draw(&state(&before)).apply_state(false);
        let plain = over().apply_state(false).blend.expect("blended");
        assert_eq!((plain.color, plain.alpha), (OVER, OVER));
    }

    /// CULL_CW removes Bevy's back faces and CULL_CCW its front faces.
    #[test]
    fn the_cull_maps_to_the_face() {
        let of = |code| draw(&state(&[(CULL_MODE, code)])).cull;
        assert_eq!((of(23), of(24), of(25)), (None, Some(Face::Back), Some(Face::Front)));
    }
}
