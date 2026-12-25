//! Character.mat's family: [`DaoCharacter`], its uniform block, the remote material's parameters, a face's maps
//! and head bone.

use crate::render::state::Draw;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, ShaderType,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

mod face;
mod lights;
mod remote;

pub(super) use face::face_heads;
pub use face::{FaceHead, FaceMaps};
pub use lights::{CHARACTER_LIGHT_SLICES, CHARACTER_LIGHTS, CharacterLightData, CharacterLights};
pub(super) use lights::{flush_character_lights_after_lights, sync_character_lights, write_character_lights};
pub use remote::provide_remote_material_params;

/// The tint and the owner's colour with no remote material, or no owner (0x004F8FC7, 0x004F8FFA): white.
pub const REMOTE_NO_COLOUR: Vec4 = Vec4::ONE;
/// The alpha with no remote material (0x004F9017): none.
pub const REMOTE_NO_ALPHA: f32 = 0.0;
/// The fresnel falloff with no remote material (0x004F901F).
pub const REMOTE_NO_FALLOFF: f32 = 1.0;
/// The inverted fresnel's value when set (0x004F905F); clear is 0 (0x004F9063).
pub const REMOTE_INVERTED: f32 = 1.0;
/// The second vector's w, always (0x004F91EC).
pub const REMOTE_SECOND_W: f32 = 1.0;

macro_rules! character_params {
    ($($(#[$doc:meta])* $field:ident: $ty:ty,)+) => {
        /// Character parameters and CPU-side point light / remote-material inputs.
        #[derive(Clone, Debug, PartialEq)]
        pub struct DaoCharacterParams {
            pub ambient: Vec4,
            pub sun_direction: Vec4,
            pub sun_color: Vec4,
            /// Authored per-material tint (`mml_vTintColor`); uploaded as CPU-precomputed
            /// `tint_factors` in [`DaoCharacterUniform`].
            pub tint: Vec4,
            $($(#[$doc])* pub $field: $ty,)+
            /// CPU inputs for callers that assign the original light registers directly.
            pub light_position_reach: [Vec4; 4],
            pub light_color: [Vec4; 4],
            pub(crate) extra_lights: Vec<CharacterLightData>,
            /// mml_vRMPSettings, the remote material of an effect on the figure (vfx/remote.rs): (tint x the effect's
            /// tint, the effect's tint.w), then (alpha, fresnel falloff, inverted fresnel, 1). Alpha 0 is none.
            /// Uploaded per-material via `CharacterSlot` (`CHARACTER_LIGHT_SLICES`) so pulsing effects do not dirty
            /// `Assets<DaoCharacter>` or rebuild bindless slabs.
            pub rmp: [Vec4; 2],
            /// Probe matrices sampled at the animated figure, uploaded through its shared light slot.
            pub irradiance: [Vec4; 12],
            pub(crate) light_slice: UVec4,
        }

        /// The uniform block of `DaoCharacter` in `shaders/dao_character.wesl`.
        #[derive(Clone, ShaderType)]
        pub struct DaoCharacterUniform {
            ambient: Vec4,
            sun_direction: Vec4,
            sun_color: Vec4,
            tint_factors: Vec4,
            $($field: $ty,)+
            light_slice: UVec4,
        }

        impl From<&DaoCharacterParams> for DaoCharacterUniform {
            fn from(params: &DaoCharacterParams) -> Self {
                Self {
                    ambient: params.ambient,
                    sun_direction: params.sun_direction,
                    sun_color: params.sun_color,
                    tint_factors: crate::render::frame_space::tint_divide_factors(params.tint),
                    $($field: params.$field,)+
                    light_slice: params.light_slice,
                }
            }
        }
    };
}

character_params! {
    falloff: Vec4,
    /// x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, w the PBR normal map's
    /// [`NormalLayout`](paragon_core::rendering::material_instance::NormalLayout) (g_vCameraPosition.w, the split
    /// blend, is read from the scene's fog row). CPU callers also use z for the number of directly assigned light rows.
    misc: Vec4,
    /// x: 0 Ch1ArmTnt, 1 Ch1NoTnt, 2 a colour baked and lit as Ch1NoTnt; 3 HairAlpha's hair cards (Hair0.psh); 4
    /// Face.mat's skin, its colour baked and lit by Face0.psh; 5 Ch1 (LerpedTint), its four mask channels lerping to
    /// their tints; 6 Eye.mat's eyeball (Eye0.psh); 7 Eye.mat's lashes (Eyelash0.psh); 8 HairAlpha.mat's lower hair
    /// (Hair2.psh). y 1 where cut out below half the texture's alpha; for hair cards (3), 0 for the solid cores
    /// (HairAlpha.mat's passes 1 and 2) and 1 for the blended edges (passes 3 and 4).
    variant: Vec4,
    /// mml_vTintMaskColours: the opacities, then a diffuse and a specular colour per mask channel.
    tint_mask: [Vec4; 10],
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    fog_scene: UVec4,
    /// mml_vHairParameters (variant 3): x the white highlight's strength, y and z the two
    /// highlights' exponents (the first's times 8), w the noise texture's scale.
    hair: Vec4,
    /// g_vScatterData.
    scatter: Vec4,
    /// x g_fRimPower, y g_fBaseMultiplier.
    face: Vec4,
    /// g_vSpecularExponents (variant 4): the face's roughness by region, the emotion masks' eight channels, then the
    /// tint mask's red (the lips) and the rest.
    specular_exponents: [Vec4; 3],
    /// mml_vEyeSpecularParameters (variant 6): the cornea's power and mask, the sclera's power and mask.
    eye: Vec4,
    /// g_vFacialHairWeights (variant 4): against the brow and stubble texture, the brows' weights (where the second
    /// emotion mask covers) and the stubble's (elsewhere); how much of the brow and stubble normal map is added.
    facial_hair: [Vec4; 2],
    /// mml_fAgeBlendWeight[3] to [5] (variant 4): the age normal map's weight, [3] and [4] against the two emotion
    /// masks and [5].w everywhere.
    age_normal: [Vec4; 3],
    /// x 1 for the Ch2 family (Char2.vsh with a Ch2 pixel shader, Character.mat's L2 and L3 semantics) and for
    /// Face2.psh (Face.mat's LOD2 and LOD3, variant 4): lit by the vertex's normal, no normal map. y 1 where a cloth
    /// (variant 9) has a heraldry map (bound in the noise slot). z 1 for Weapon1.psh, whose gore is read at the UV
    /// times two without the model-space mirroring of the Ch1, Ch2 and Cloth families. w 1 for authored PBR, or 2
    /// if the age normal binding provides the authored PBR material mask.
    family: Vec4,
    /// The pass state's alpha test (`state::AlphaTest::uniform`): x the function's code, y the reference over 255, z 1
    /// where tested.
    alpha_test: Vec4,
}

impl Default for DaoCharacterParams {
    /// Character.mat's defaults: no tint (the tint array's opacities 0, its colours 1), opaque, a
    /// reflection multiplier of 1.
    fn default() -> Self {
        let mut tint_mask = [Vec4::ONE; 10];
        tint_mask[0] = Vec4::ZERO;
        tint_mask[1] = Vec4::ZERO;
        Self {
            ambient: Vec4::ZERO,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            tint: Vec4::ZERO,
            falloff: Vec4::new(0.0, 0.0, 1.5, 1.5),
            misc: Vec4::new(1.0, 1.0, 0.0, 0.0),
            light_position_reach: [Vec4::ZERO; 4],
            light_color: [Vec4::ZERO; 4],
            extra_lights: Vec::new(),
            light_slice: UVec4::ZERO,
            variant: Vec4::ZERO,
            irradiance: [Vec4::ZERO; 12],
            tint_mask,
            fog_scene: crate::render::material::scene_fog::FogScene::None.uniform(),
            hair: Vec4::new(1.0, 1.0, 1.0, 1.0),
            // Face.mat's values as the unmodified game's draw gave them (elgara-agent's capture,
            // 2026-10-19).
            scatter: Vec4::new(1.0, 0.2, 0.2, 0.2),
            // g_fRimPower and g_fBaseMultiplier, which the pass of Face0 and Face2 gives (Face.mat: 2.00 and its own).
            face: Vec4::ZERO,
            // Face.mat's default (face.mat.xml, CommonFace).
            specular_exponents: [
                Vec4::new(0.17, 0.17, 0.15, 0.15),
                Vec4::new(0.10, 0.10, 0.20, 0.10),
                Vec4::new(0.10, 0.15, 0.0, 0.0),
            ],
            // The provider's values with no remote material (0x004F8F50).
            rmp: provide_remote_material_params(None, None),
            // Eye.mat's default.
            eye: Vec4::new(30.0, 0.75, 75.0, 0.75),
            // Face.mat's defaults: none.
            facial_hair: [Vec4::ZERO; 2],
            age_normal: [Vec4::ZERO; 3],
            family: Vec4::ZERO,
            alpha_test: Vec4::ZERO,
        }
    }
}

// The binding derive reads a texture handle through this conversion without taking ownership of it.
struct CharacterTexture<'a>(&'a Handle<Image>);

impl<'a> From<&'a CharacterTexture<'_>> for Option<&'a Handle<Image>> {
    fn from(texture: &'a CharacterTexture<'_>) -> Self {
        Some(texture.0)
    }
}

// Keep the material's construction API and derive its bindings from the same field list.
macro_rules! character_material {
    ($($(#[$attribute:meta])+ $field:ident: $ty:ty,)+) => {
        /// Character.mat's shader family, on a skinned mesh in the game's gamma space.
        #[derive(Asset, TypePath, Clone, Debug)]
        pub struct DaoCharacter {
            pub(crate) origin: Option<std::sync::Arc<crate::world::level::live_material::Origin<Self>>>,
            pub params: DaoCharacterParams,
            $(pub $field: $ty,)+
            /// Its pass's blend, culling, depth and alpha-test state.
            pub state: Draw,
            /// Its draw group's depth bias and, for hair cards, pass order.
            pub order: f32,
            /// Its draw-group depth biases at rest and under each fade attribute.
            pub orders: crate::render::state::GroupOrders,
            /// HairAlpha's second pass draws after the opaque phase despite having no blend.
            pub after_opaque: bool,
        }

        impl DaoCharacter {
            /// Every texture the material binds, in its bindings' order.
            pub(crate) fn textures(&self) -> impl Iterator<Item = &Handle<Image>> {
                [$(&self.$field,)+].into_iter()
            }
        }

        #[derive(AsBindGroup)]
        #[data(0, DaoCharacterUniform, binding_array(10))]
        #[bindless(index_table(range(0..34)))]
        pub struct DaoCharacterBindings {
            params: DaoCharacterUniform,
            $($(#[$attribute])+ $field: $ty,)+
            #[storage(31, read_only, visibility(fragment), binding_array(31))]
            lights: Handle<ShaderBuffer>,
            #[storage(32, read_only, visibility(fragment), binding_array(32))]
            light_slices: Handle<ShaderBuffer>,
            #[storage(33, read_only, visibility(fragment), binding_array(33))]
            scene_fog: Handle<ShaderBuffer>,
        }

        impl bevy::render::render_resource::AsBindGroupShaderType<DaoCharacterUniform> for DaoCharacterBindings {
            fn as_bind_group_shader_type(
                &self,
                _images: &bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>,
            ) -> DaoCharacterUniform {
                self.params.clone()
            }
        }

        #[derive(AsBindGroup)]
        #[data(0, DaoCharacterUniform, binding_array(10))]
        #[bindless(index_table(range(0..34)))]
        struct BorrowedCharacterBindings<'a> {
            params: DaoCharacterUniform,
            $($(#[$attribute])+ $field: CharacterTexture<'a>,)+
            #[storage(31, read_only, visibility(fragment), binding_array(31))]
            lights: Handle<ShaderBuffer>,
            #[storage(32, read_only, visibility(fragment), binding_array(32))]
            light_slices: Handle<ShaderBuffer>,
            #[storage(33, read_only, visibility(fragment), binding_array(33))]
            scene_fog: Handle<ShaderBuffer>,
        }

        impl bevy::render::render_resource::AsBindGroupShaderType<DaoCharacterUniform> for BorrowedCharacterBindings<'_> {
            fn as_bind_group_shader_type(
                &self,
                _images: &bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>,
            ) -> DaoCharacterUniform {
                self.params.clone()
            }
        }

        impl AsBindGroup for DaoCharacter {
            type Data = crate::render::material::FadeDrawKey;
            type Param = <DaoCharacterBindings as AsBindGroup>::Param;

            fn label() -> &'static str {
                "DaoCharacter"
            }

            fn bind_group_data(&self) -> crate::render::material::FadeDrawKey {
                crate::render::material::FadeDrawKey::new(
                    self.state,
                    self.order,
                    self.params.family.w > 0.5 || self.params.misc.w > 0.5,
                    false,
                )
            }

            fn bindless_slot_count() -> Option<bevy::render::render_resource::BindlessSlabResourceLimit> {
                DaoCharacterBindings::bindless_slot_count()
            }

            fn bindless_supported(render_device: &RenderDevice) -> bool {
                !super::bindless::force_individual(render_device)
                    && DaoCharacterBindings::bindless_supported(render_device)
            }

            fn bindless_descriptor() -> Option<bevy::render::render_resource::BindlessDescriptor> {
                DaoCharacterBindings::bindless_descriptor()
            }

            fn build_bind_group(
                &self,
                layout: &BindGroupLayout,
                render_device: &RenderDevice,
                param: &mut SystemParamItem<'_, '_, Self::Param>,
                force_no_bindless: bool,
                output: &mut BindGroupBuilder,
            ) -> Result<(), AsBindGroupError> {
                BorrowedCharacterBindings {
                    params: (&self.params).into(),
                    $($field: CharacterTexture(&self.$field),)+
                    lights: CHARACTER_LIGHTS,
                    light_slices: CHARACTER_LIGHT_SLICES,
                    scene_fog: crate::render::material::scene_fog::SCENE_FOG,
                }
                .build_bind_group(
                    layout,
                    render_device,
                    param,
                    force_no_bindless || super::bindless::force_individual(render_device),
                    output,
                )
            }

            fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
                DaoCharacterBindings::bind_group_layout_entries(
                    render_device,
                    force_no_bindless || super::bindless::force_individual(render_device),
                )
            }
        }
    };
}

character_material! {
    #[texture(1)]
    #[sampler(2)]
    decal: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    tint_mask: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    normal_map: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    /// Also holds the eye's cornea normal map or a PBR material's linear occlusion/roughness/metallic map.
    specular_mask: Handle<Image>,
    /// A hair card's noise texture (mml_tTintNoise); unused by the other variants.
    #[texture(9)]
    #[sampler(10)]
    noise: Handle<Image>,
    /// The figure's room probe's reflection cube (smpCubemap0).
    #[texture(11, dimension = "cube")]
    #[sampler(12)]
    reflection: Handle<Image>,
    /// The emissive mask (smpEmissiveMask, s4) the `em` variants and Weapon1 add to the lit colour as light
    /// (`variant.w` 1); black where a material has none.
    #[texture(13)]
    #[sampler(14)]
    emissive: Handle<Image>,
    /// Face0.psh's smpEmotionsMask0 and smpEmotionsMask1 (s11, s14) and smpEmotionsNormalMap (s12): a face's
    /// regions for the emotion weights and its creases (variant 4). PBR passes can use the original specular and
    /// diffuse for tier palettes or native reflectance. ArmourSkinTint also uses the original normal on exposed skin. Alpha PBR
    /// passes keep the original diffuse in the decal binding and use `emotions_mask1` for the authored base color.
    /// All six face maps share `emotions_mask0`'s sampler (binding 16) so the fragment stage stays within Metal's
    /// 16-sampler hardware limit.
    #[texture(15)]
    #[sampler(16)]
    emotions_mask0: Handle<Image>,
    #[texture(17)]
    emotions_mask1: Handle<Image>,
    #[texture(19)]
    emotions_normal: Handle<Image>,
    /// Face0.psh's smpAgeNormalMap (s9), smpBrowStubble (s3) and smpBrowStubbleNormalMap (s4): the age's normal map,
    /// the brows' and stubble's cover and their normal map (variant 4). PBR variants can bind the material mask
    /// in the age normal slot, with exposed skin in red, DAO's replacement palette weight in green and a
    /// floor for the native material's diffuse and highlight in blue. For ArmourSkinTint, alpha is the
    /// uncoated fraction of the surface (1 for an RGB-only mask).
    #[texture(21)]
    age_normal: Handle<Image>,
    #[texture(23)]
    brow_stubble: Handle<Image>,
    #[texture(25)]
    brow_stubble_normal: Handle<Image>,
    /// smpGore (s8), the 3D map of the blood the creature's gore level reads (`creature/gore.rs`): gore_default.dds as
    /// stored.
    #[texture(27, dimension = "3d")]
    #[sampler(28)]
    gore: Handle<Image>,
    /// smpRemoteMaterialDecal (s11): the texture an effect's remote material lays on the figure (`mml_tRMPDecal`, laid
    /// by `vfx/remote.rs`): the model's decal as stored, which the lerp's colour is the tint times and its weight the
    /// alpha of. White where none is laid.
    #[texture(29)]
    #[sampler(30)]
    remote_decal: Handle<Image>,
}
impl DaoCharacter {
    /// Routes character passes into the matching Bevy render phases:
    /// - `after_opaque` (`HairAlpha.mat` pass 2), blended passes (`HairAlpha.mat` passes 3 & 4,
    ///   blended eyelashes, faded models), non-depth-writing passes, and skipped passes use
    ///   `AlphaMode::Blend` so they skip `DepthPrepass` and draw in `Transparent3d`.
    /// - `HairAlpha.mat` pass 1 (`color_write_mask == 0 && depth_write`, `ALPHAREF 255`),
    ///   unblended eyelashes, `variant.y > 0.5` cutouts, and `.sta` alpha-tested passes use
    ///   `AlphaMode::Mask` so `AlphaMask3dPrepass` runs `dao_character_prepass.wesl` and discards
    ///   transparent pixels instead of writing solid quad depth.
    /// - All other passes use `AlphaMode::Opaque` (`Opaque3dPrepass` + `CharacterOpaque3d`).
    pub(crate) fn effective_alpha_mode(&self) -> AlphaMode {
        let variant = self.params.variant.x;
        let is_hair_card = variant > 2.5 && variant < 3.5;
        let is_eyelash = variant > 6.5 && variant < 7.5;
        let shader_discards = is_hair_card
            || is_eyelash
            || self.params.variant.y > 0.5
            || (self.params.variant.z > 0.5 && self.state.alpha_test.is_some());
        if self.after_opaque
            || self.state.blend.is_some()
            || !self.state.depth_write
            || !self.state.depth_test
            || (self.state.color_write_mask == 0 && !shader_discards)
        {
            AlphaMode::Blend
        } else if shader_discards || self.state.alpha_test.is_some() {
            AlphaMode::Mask(0.5)
        } else {
            AlphaMode::Opaque
        }
    }
}

impl Material for DaoCharacter {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_character.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_character_prepass.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.effective_alpha_mode()
    }

    fn depth_bias(&self) -> f32 {
        self.order
    }

    state_pipeline!(specialize_cutout_fade);
}

#[cfg(test)]
pub(crate) fn base_character() -> DaoCharacter {
    DaoCharacter {
        params: DaoCharacterParams::default(),
        decal: Handle::default(),
        tint_mask: Handle::default(),
        normal_map: Handle::default(),
        specular_mask: Handle::default(),
        noise: Handle::default(),
        reflection: Handle::default(),
        emissive: Handle::default(),
        emotions_mask0: Handle::default(),
        emotions_mask1: Handle::default(),
        emotions_normal: Handle::default(),
        age_normal: Handle::default(),
        brow_stubble: Handle::default(),
        brow_stubble_normal: Handle::default(),
        gore: Handle::default(),
        remote_decal: Handle::default(),
        state: Draw::opaque(),
        order: 0.0,
        orders: default(),
        after_opaque: false,
        origin: default(),
    }
}

#[cfg(test)]
mod prepass_tests {
    use super::*;
    use crate::render::state::AlphaTest;
    use bevy::render::render_resource::BlendState;

    #[test]
    fn character_prepass_is_enabled_and_routes_hair_cutouts_and_blends() {
        assert!(DaoCharacter::enable_prepass());
        assert!(matches!(
            DaoCharacter::prepass_fragment_shader(),
            ShaderRef::Path(path) if path.path().ends_with("dao_character_prepass.wesl")
        ));

        // Opaque skin/armor/eye/Hair2 stay Opaque for fast depth-only skinned prepass.
        assert_eq!(base_character().alpha_mode(), AlphaMode::Opaque);
        for variant in [4.0, 6.0, 8.0] {
            let mut m = base_character();
            m.params.variant.x = variant;
            assert_eq!(m.alpha_mode(), AlphaMode::Opaque, "variant {variant}");
        }

        // HairAlpha.mat pass 1: depth-only write (color_write_mask == 0, depth_write == true) with
        // ALPHAREF 255 must route to Mask so AlphaMask3dPrepass runs dao_character_prepass.wesl.
        let mut hair_pass1 = base_character();
        hair_pass1.params.variant.x = 3.0;
        hair_pass1.state.color_write_mask = 0;
        hair_pass1.state.alpha_test = Some(AlphaTest {
            function: 32,
            reference: 255,
        });
        assert_eq!(hair_pass1.alpha_mode(), AlphaMode::Mask(0.5));

        // HairAlpha.mat pass 2 (after_opaque, depth_write == false) and passes 3-4 (blended) skip prepass.
        let mut hair_pass2 = hair_pass1.clone();
        hair_pass2.after_opaque = true;
        hair_pass2.state.color_write_mask = 0xF;
        hair_pass2.state.depth_write = false;
        assert_eq!(hair_pass2.alpha_mode(), AlphaMode::Blend);

        let mut hair_pass3 = base_character();
        hair_pass3.params.variant.x = 3.0;
        hair_pass3.state.blend = Some(BlendState::ALPHA_BLENDING);
        assert_eq!(hair_pass3.alpha_mode(), AlphaMode::Blend);

        // Baked 0.5 alpha cutout (variant.y) and Ch1Alph alpha-tested armor route to Mask.
        let mut cutout = base_character();
        cutout.params.variant.y = 1.0;
        assert_eq!(cutout.alpha_mode(), AlphaMode::Mask(0.5));

        let mut ch1_alph = base_character();
        ch1_alph.params.variant.z = 1.0;
        ch1_alph.state.alpha_test = Some(AlphaTest {
            function: 32,
            reference: 8,
        });
        assert_eq!(ch1_alph.alpha_mode(), AlphaMode::Mask(0.5));

        // Skipped draw state (color_write_mask == 0 && !depth_write) skips prepass.
        let mut skipped = base_character();
        skipped.state = skipped.state.skipped();
        assert_eq!(skipped.alpha_mode(), AlphaMode::Blend);

        // Post-emitter faded characters (`FadeoutGeometry` / `FadeoutGeometry2`, order > 0) blend in the
        // authored γ=2.2 target (`VFX_AUTHORED`), whereas opaque passes, regular HairAlpha passes (< 0),
        // and PreEmitterFadeoutGeometry corpses (< 0) stay linear.
        assert!(!base_character().bind_group_data().authored);
        hair_pass3.order = -1_099_998.0;
        assert!(!hair_pass3.bind_group_data().authored);
        let mut pre_emitter_corpse = base_character();
        pre_emitter_corpse.state = pre_emitter_corpse.state.faded(crate::render::state::FadeMode::Model);
        pre_emitter_corpse.order = -100_000.0;
        assert!(!pre_emitter_corpse.bind_group_data().authored);
        let mut stealthed = base_character();
        stealthed.state = stealthed.state.faded(crate::render::state::FadeMode::Model);
        stealthed.order = 100_000.0;
        assert!(stealthed.bind_group_data().authored);
        let mut stealthed_hair = hair_pass3.clone();
        stealthed_hair.order = 200_002.0;
        assert!(stealthed_hair.bind_group_data().authored);
    }

    #[test]
    fn dao_character_uniform_layout_matches_main_and_prepass_shaders() {
        fn parse_fields(shader: &str) -> (usize, Vec<(String, u32)>) {
            let (_, body) = shader.split_once("struct DaoCharacter {").unwrap();
            let (body, _) = body.split_once("};").unwrap();
            let module = naga::front::wgsl::parse_str(&format!("struct DaoCharacter {{{body}}};")).unwrap();
            let (_, ty) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some("DaoCharacter"))
                .unwrap();
            let naga::TypeInner::Struct { members, span } = &ty.inner else {
                panic!("DaoCharacter must be a struct");
            };
            (
                *span as usize,
                members.iter().map(|m| (m.name.clone().unwrap(), m.offset)).collect(),
            )
        }

        let main = parse_fields(include_str!("../shaders/dao_character.wesl"));
        let prepass = parse_fields(include_str!("../shaders/dao_character_prepass.wesl"));
        assert_eq!(main, prepass);
        assert_eq!(u64::try_from(prepass.0).unwrap(), DaoCharacterUniform::min_size().get());
    }
}
