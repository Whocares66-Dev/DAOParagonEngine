//! Character.mat's family: [`DaoCharacter`], its uniform block, the remote material's parameters, a face's maps
//! and head bone.

use crate::render::material::static_mesh::PointLight;
use crate::render::material::{DefaultTextures, TakesDynamicLight};
use crate::render::state::Draw;
use bevy::asset::{AssetId, RenderAssetUsages};
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, ShaderType,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

/// A face's surface, with the head bone its shader shadows about (Face0.psh's v_HeadBonePositionAndIndex).
#[derive(Component)]
pub struct FaceHead {
    pub head: Entity,
    pub material: Handle<DaoCharacter>,
}

/// Gives each face material its head bone's place, in Bevy's space, as the frame draws it.
pub(super) fn face_heads(
    faces: Query<(Entity, &FaceHead)>,
    places: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    players: Query<&crate::creature::face::FaceRig>,
    mut materials: ResMut<Assets<DaoCharacter>>,
) {
    let mut changed = false;
    for (entity, face) in &faces {
        let Some(mut material) = materials.bypass_change_detection().get_mut(&face.material) else {
            continue;
        };
        // The weights the face player of the figure this face belongs to last gave its material (`ApplyPose`
        // 0x0084F550).
        let weights = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find_map(|e| players.get(e).ok())
            .map_or([0.0; 8], crate::creature::face::FaceRig::emotions);
        let emotions = [
            Vec4::new(weights[0], weights[1], weights[2], weights[3]),
            Vec4::new(weights[4], weights[5], weights[6], weights[7]),
        ];
        if material.params.emotions != emotions {
            material.params.emotions = emotions;
            changed = true;
        }
        let Ok(place) = places.get(face.head) else { continue };
        let head = place.translation().extend(1.0);
        if material.params.head != head {
            material.params.head = head;
            changed = true;
        }
    }
    if changed {
        materials.set_changed();
    }
}

macro_rules! character_params {
    ($($(#[$doc:meta])* $field:ident: $ty:ty,)+) => {
        /// Character parameters and CPU-side point light inputs.
        #[derive(Clone, Debug)]
        pub struct DaoCharacterParams {
            $($(#[$doc])* pub $field: $ty,)+
            /// CPU inputs for callers that assign the original light registers directly.
            pub light_position_reach: [Vec4; 4],
            pub light_color: [Vec4; 4],
            pub(crate) extra_lights: Vec<CharacterLightData>,
            pub(crate) light_slice: UVec4,
        }

        /// The uniform block of `DaoCharacter` in `shaders/dao_character.wesl`.
        #[derive(ShaderType)]
        struct DaoCharacterUniform {
            $($field: $ty,)+
            light_slice: UVec4,
        }

        impl From<&DaoCharacterParams> for DaoCharacterUniform {
            fn from(params: &DaoCharacterParams) -> Self {
                Self {
                    $($field: params.$field,)+
                    light_slice: params.light_slice,
                }
            }
        }
    };
}

character_params! {
    ambient: Vec4,
    sun_direction: Vec4,
    sun_color: Vec4,
    tint: Vec4,
    falloff: Vec4,
    /// x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, w g_vCameraPosition.w.
    /// CPU callers also use z for the number of directly assigned light rows.
    misc: Vec4,
    /// x: 0 Ch1ArmTnt, 1 Ch1NoTnt, 2 a colour baked and lit as Ch1NoTnt; 3 HairAlpha's hair cards (Hair0.psh); 4
    /// Face.mat's skin, its colour baked and lit by Face0.psh; 5 Ch1 (LerpedTint), its four mask channels lerping to
    /// their tints; 6 Eye.mat's eyeball (Eye0.psh); 7 Eye.mat's lashes (Eyelash0.psh); 8 HairAlpha.mat's lower hair
    /// (Hair2.psh). y 1 where cut out below half the texture's alpha; for hair cards (3), 0 for the solid cores
    /// (HairAlpha.mat's passes 1 and 2) and 1 for the blended edges (passes 3 and 4).
    variant: Vec4,
    irradiance: [Vec4; 12],
    /// mml_vTintMaskColours: the opacities, then a diffuse and a specular colour per mask channel.
    tint_mask: [Vec4; 10],
    fog_colour: Vec4,
    fog: Vec4,
    /// mml_vHairParameters (variant 3): x the white highlight's strength, y and z the two
    /// highlights' exponents (the first's times 8), w the noise texture's scale.
    hair: Vec4,
    /// The dynamic light, as [`DaoStaticParams::dynamic_light`].
    dynamic_light: [Vec4; 2],
    /// Face0.psh (variant 4): xyz the head bone's place in Bevy's space, w 1 where it is known
    /// (v_HeadBonePositionAndIndex), set each frame by `FaceHead`'s system.
    head: Vec4,
    /// g_vScatterData.
    scatter: Vec4,
    /// x g_fRimPower, y g_fBaseMultiplier.
    face: Vec4,
    /// mml_fEmotionsMapWeight, the eight weights a face animation writes (face.rs): against the two emotion masks
    /// (variant 4), how much of the emotions' normal map, the face's creases, is added to its own.
    emotions: [Vec4; 2],
    /// g_vSpecularExponents (variant 4): the face's roughness by region, the emotion masks' eight channels, then the
    /// tint mask's red (the lips) and the rest.
    specular_exponents: [Vec4; 3],
    /// mml_vRMPSettings, the remote material of an effect on the figure (vfx.rs): (tint x the effect's tint, the
    /// effect's tint.w), then (alpha, fresnel falloff, inverted fresnel, 1). Alpha 0 is none.
    rmp: [Vec4; 2],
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
    /// times two without the model-space mirroring of the Ch1, Ch2 and Cloth families.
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
            fog_colour: Vec4::ZERO,
            fog: Vec4::ZERO,
            hair: Vec4::new(1.0, 1.0, 1.0, 1.0),
            dynamic_light: [Vec4::ZERO; 2],
            head: Vec4::ZERO,
            // Face.mat's values as the unmodified game's draw gave them (elgara-agent's capture,
            // 2026-10-19).
            scatter: Vec4::new(1.0, 0.2, 0.2, 0.2),
            // g_fRimPower and g_fBaseMultiplier, which the pass of Face0 and Face2 gives (Face.mat: 2.00 and its own).
            face: Vec4::ZERO,
            emotions: [Vec4::ZERO; 2],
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

/// `Graphics::ProvideRemoteMaterialParams` 0x004F8F50: mml_vRMPSettings for the drawn figure's remote material (the
/// drawn node's +0x154, +0x2F8). The first vector is the material's tint times its owner's colour (the owner's +0x2D4;
/// white without an owner, 0x004F9030), but its w is the owner colour's w, not the tint's (0x004F914D). The second is
/// (alpha +0x34, fresnel falloff +0x2C, inverted fresnel +0x30 as 1 or 0, 1). With no remote material it is
/// (1, 1, 1, 1), (0, 1, 0, 1): the owner is reached only through the remote material's +0x38, behind the null test at
/// 0x004F9029, so an owner colour given with no remote material is ignored.
pub fn provide_remote_material_params(
    remote: Option<&paragon_assets::RemoteMaterial>,
    owner_colour: Option<Vec4>,
) -> [Vec4; 2] {
    let (tint, owner, alpha, falloff, inverted) = match remote {
        Some(r) => (
            Vec4::from_array(r.tint),
            owner_colour.unwrap_or(REMOTE_NO_COLOUR),
            r.alpha,
            r.falloff,
            if r.invert { REMOTE_INVERTED } else { 0.0 },
        ),
        None => (
            REMOTE_NO_COLOUR,
            REMOTE_NO_COLOUR,
            REMOTE_NO_ALPHA,
            REMOTE_NO_FALLOFF,
            0.0,
        ),
    };
    [
        (tint.truncate() * owner.truncate()).extend(owner.w),
        Vec4::new(alpha, falloff, inverted, REMOTE_SECOND_W),
    ]
}

/// A point light in the shared GPU buffer, with the same layout as a static scene light.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterLightData {
    pub pos_reach: Vec4,
    pub color: Vec4,
}

impl From<PointLight> for CharacterLightData {
    fn from(light: PointLight) -> Self {
        Self {
            pos_reach: light.position.extend(light.reach),
            color: light.colour.extend(1.0),
        }
    }
}

impl CharacterLightData {
    const BYTES: usize = 32;

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        for (dst, component) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.pos_reach.to_array().into_iter().chain(self.color.to_array()))
        {
            *dst = component.to_ne_bytes();
        }
        bytes
    }
}

impl DaoCharacterParams {
    /// Gives the figure all of its point lights.
    pub fn set_lights(&mut self, lights: &[PointLight]) {
        let inline_count = lights.len().min(self.light_position_reach.len());
        self.light_position_reach.fill(Vec4::ZERO);
        self.light_color.fill(Vec4::ZERO);
        for (i, light) in lights[..inline_count]
            .iter()
            .copied()
            .map(CharacterLightData::from)
            .enumerate()
        {
            self.light_position_reach[i] = light.pos_reach;
            self.light_color[i] = light.color;
        }
        self.extra_lights.clear();
        self.extra_lights
            .extend(lights[inline_count..].iter().copied().map(CharacterLightData::from));
        self.misc.z = lights.len() as f32;
    }

    fn lights(&self) -> impl Iterator<Item = CharacterLightData> + '_ {
        let count = self.misc.z as usize;
        self.light_position_reach
            .into_iter()
            .zip(self.light_color)
            .map(|(pos_reach, color)| CharacterLightData { pos_reach, color })
            .chain(self.extra_lights.iter().copied())
            .take(count)
    }
}

/// The point light rows for all character materials.
pub const CHARACTER_LIGHTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("ec62122b-39a2-44b8-aab8-6b9d2eec99c2");

#[derive(Resource, Default)]
pub(super) struct CharacterLights {
    rows: Vec<[u8; CharacterLightData::BYTES]>,
    changed_slices: Vec<(AssetId<DaoCharacter>, UVec4)>,
}

pub(super) fn sync_character_lights(
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut lights: ResMut<CharacterLights>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let existing = buffers.get(&CHARACTER_LIGHTS);
    if !materials.is_changed() && existing.is_some() {
        return;
    }

    let CharacterLights { rows, changed_slices } = &mut *lights;
    rows.clear();
    for (id, material) in materials.iter() {
        let start = rows.len();
        rows.extend(material.params.lights().map(CharacterLightData::to_bytes));
        let count = rows.len() - start;
        let light_slice = if count == 0 {
            UVec4::ZERO
        } else {
            UVec4::new(
                u32::try_from(start).expect("character light offset fits u32"),
                u32::try_from(count).expect("character light count fits u32"),
                0,
                0,
            )
        };
        if material.params.light_slice != light_slice {
            changed_slices.push((id, light_slice));
        }
    }

    // A runtime-sized storage binding needs room for at least one row, even in an unlit scene.
    if rows.is_empty() {
        rows.push([0; CharacterLightData::BYTES]);
    }
    if let Some(buffer) = existing {
        if buffer
            .cast_slice::<[u8; CharacterLightData::BYTES]>()
            .and_then(|data| data.get(..rows.len()))
            != Some(rows.as_slice())
        {
            let capacity = buffer
                .buffer_size()
                .max((rows.len().next_power_of_two() * CharacterLightData::BYTES) as u64);
            let mut buffer = buffers
                .get_mut(&CHARACTER_LIGHTS)
                .expect("character light buffer exists");
            buffer.clear();
            buffer.extend_from_slice(rows);
            buffer.resize(capacity);
        }
    } else {
        buffers
            .insert(
                CHARACTER_LIGHTS.id(),
                ShaderBuffer::new(rows.clone(), RenderAssetUsages::default()),
            )
            .expect("character light buffer uses a UUID handle");
    }

    for (id, light_slice) in changed_slices.drain(..) {
        if let Some(mut material) = materials.get_mut(id) {
            material.params.light_slice = light_slice;
        }
    }
}

// Keep the material's construction API and derive its bindings from the same field list.
macro_rules! character_material {
    ($($(#[$attribute:meta])+ $field:ident: $ty:ty,)+) => {
        /// Character.mat's shader family, on a skinned mesh in the game's gamma space.
        #[derive(Asset, TypePath, Clone, Debug)]
        pub struct DaoCharacter {
            pub params: DaoCharacterParams,
            $(pub $field: $ty,)+
            /// Its pass's blend, culling, depth and alpha-test state.
            pub state: Draw,
            /// Its draw group's depth bias and, for hair cards, pass order.
            pub order: f32,
            /// HairAlpha's second pass draws after the opaque phase despite having no blend.
            pub after_opaque: bool,
        }

        #[derive(AsBindGroup)]
        pub struct DaoCharacterBindings {
            #[uniform(0)]
            params: DaoCharacterUniform,
            $($(#[$attribute])+ $field: $ty,)+
            #[storage(31, read_only, visibility(fragment))]
            lights: Handle<ShaderBuffer>,
        }

        impl AsBindGroup for DaoCharacter {
            type Data = Draw;
            type Param = <DaoCharacterBindings as AsBindGroup>::Param;

            fn label() -> &'static str {
                "DaoCharacter"
            }

            fn bind_group_data(&self) -> Draw {
                self.state
            }

            fn build_bind_group(
                &self,
                layout: &BindGroupLayout,
                render_device: &RenderDevice,
                param: &mut SystemParamItem<'_, '_, Self::Param>,
                force_no_bindless: bool,
                output: &mut BindGroupBuilder,
            ) -> Result<(), AsBindGroupError> {
                DaoCharacterBindings {
                    params: (&self.params).into(),
                    $($field: self.$field.clone(),)+
                    lights: CHARACTER_LIGHTS,
                }
                .build_bind_group(layout, render_device, param, force_no_bindless, output)
            }

            fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
                DaoCharacterBindings::bind_group_layout_entries(render_device, force_no_bindless)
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
    /// (An eye's cornea normal map, Eye0.psh's smpCorneaNormalMap, s6: an eye has no specular mask.)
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
    /// regions for the emotion weights and its creases (variant 4); black, black and flat for the rest.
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
    /// the brows' and stubble's cover and their normal map (variant 4); flat, black and flat for the rest.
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

/// A face's own maps, as [`DaoCharacter`] binds them: the emotions' two masks and normal map, the age's normal map,
/// the brows' and stubble's cover and normal map.
pub struct FaceMaps {
    pub mask0: Handle<Image>,
    pub mask1: Handle<Image>,
    pub normal: Handle<Image>,
    pub age_normal: Handle<Image>,
    pub brow_stubble: Handle<Image>,
    pub brow_stubble_normal: Handle<Image>,
}

impl FaceMaps {
    /// Face.mat's defaults, for a surface with none of its own: no region, no crease, no age, no facial hair.
    pub fn none(defaults: &DefaultTextures) -> Self {
        Self {
            mask0: defaults.black.clone(),
            mask1: defaults.black.clone(),
            normal: defaults.flat_normal.clone(),
            age_normal: defaults.flat_normal.clone(),
            brow_stubble: defaults.black.clone(),
            brow_stubble_normal: defaults.flat_normal.clone(),
        }
    }
}

impl Material for DaoCharacter {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_character.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.after_opaque {
            AlphaMode::Blend
        } else {
            self.state.alpha_mode()
        }
    }

    fn depth_bias(&self) -> f32 {
        self.order
    }

    state_pipeline!(specialize);
}

impl TakesDynamicLight for DaoCharacter {
    fn dynamic_light(&self) -> [Vec4; 2] {
        self.params.dynamic_light
    }

    fn set_dynamic_light(&mut self, light: [Vec4; 2]) {
        self.params.dynamic_light = light;
    }
}

#[cfg(test)]
mod light_tests {
    use super::*;

    #[test]
    fn packs_unbounded_and_legacy_character_lights() {
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(PostUpdate, sync_character_lights);

        app.update();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        assert_eq!(buffers.get(&CHARACTER_LIGHTS).unwrap().buffer_size(), 32);
        assert_eq!(size_of::<CharacterLightData>(), 32);
        assert_eq!(std::mem::offset_of!(CharacterLightData, color), 16);
        assert_eq!(DaoCharacterUniform::min_size().get(), 848);

        let inputs: Vec<_> = (0..128)
            .map(|i| PointLight {
                position: Vec3::new(i as f32, 2.0, 3.0),
                reach: 10.0,
                colour: Vec3::splat(i as f32 + 0.5),
            })
            .collect();
        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        let mut params = DaoCharacterParams::default();
        params.set_lights(&inputs);
        let material = DaoCharacter {
            params,
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            after_opaque: false,
        };
        let mut legacy = material.clone();
        legacy.params.misc.z = 4.0;
        legacy.params.light_position_reach = [Vec4::new(5.0, 0.0, 0.0, 10.0); 4];
        legacy.params.light_color = [Vec4::ONE; 4];
        let many = materials.add(material);
        let few = materials.add(legacy);

        app.update();
        let materials = app.world().resource::<Assets<DaoCharacter>>();
        let many_slice = materials.get(&many).unwrap().params.light_slice;
        let few_slice = materials.get(&few).unwrap().params.light_slice;
        assert_eq!(many_slice.y, 128);
        assert_eq!(few_slice.y, 4);
        assert_ne!(many_slice.x, few_slice.x);
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let bytes = buffers
            .get(&CHARACTER_LIGHTS)
            .unwrap()
            .cast_slice::<[u8; 32]>()
            .unwrap();
        let row_at = |i: usize| {
            let chunks = bytes[i].as_chunks::<4>().0;
            std::array::from_fn::<_, 8, _>(|component| f32::from_ne_bytes(chunks[component]))
        };
        let rows = (0..bytes.len()).map(row_at).collect::<Vec<_>>();
        for (row, light) in rows[many_slice.x as usize..][..128].iter().zip(&inputs) {
            assert_eq!(row[..4], light.position.extend(light.reach).to_array());
            assert_eq!(row[4..], light.colour.extend(1.0).to_array());
        }
        assert_eq!(
            rows[few_slice.x as usize..][..4],
            [[5.0, 0.0, 0.0, 10.0, 1.0, 1.0, 1.0, 1.0]; 4]
        );

        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        materials.get_mut(&many).unwrap().params.set_lights(&[]);
        app.update();
        let materials = app.world().resource::<Assets<DaoCharacter>>();
        assert_eq!(materials.get(&many).unwrap().params.light_slice, UVec4::ZERO);
        assert_eq!(materials.get(&few).unwrap().params.light_slice, UVec4::new(0, 4, 0, 0));
    }
}

#[cfg(test)]
mod remote_material_tests {
    use super::*;
    use paragon_assets::RemoteMaterial;

    fn remote(tint: [f32; 4], falloff: f32, invert: bool, alpha: f32) -> RemoteMaterial {
        RemoteMaterial {
            tint,
            falloff,
            invert,
            alpha,
        }
    }

    /// No remote material: (1, 1, 1, 1), then (0, 1, 0, 1).
    #[test]
    fn no_remote_material_gives_white_and_no_alpha() {
        let [first, second] = provide_remote_material_params(None, None);
        assert_eq!(first, REMOTE_NO_COLOUR);
        assert_eq!(
            second,
            Vec4::new(REMOTE_NO_ALPHA, REMOTE_NO_FALLOFF, 0.0, REMOTE_SECOND_W)
        );
        assert_eq!(second, Vec4::new(0.0, 1.0, 0.0, 1.0));
    }

    /// The owner's colour is read only through the remote material: with none, a colour given is ignored.
    #[test]
    fn no_remote_material_ignores_an_owner_colour() {
        assert_eq!(
            provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.1))),
            provide_remote_material_params(None, None)
        );
    }

    /// The tint's x, y and z, each times the owner colour's.
    #[test]
    fn the_tint_is_multiplied_by_the_owner_colour() {
        let r = remote([0.5, 2.0, 0.25, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(2.0, 0.5, 4.0, 0.3)));
        assert_eq!(first.truncate(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// The first vector's w is the owner colour's; the tint's own w is never used.
    #[test]
    fn the_first_w_is_the_owner_colours_not_the_tints() {
        let r = remote([0.5, 0.5, 0.5, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(1.0, 1.0, 1.0, 0.3)));
        assert_eq!(first.w, 0.3);
    }

    /// No owner: its colour is white, so the tint's x, y and z with w 1, whatever the tint's w.
    #[test]
    fn no_owner_is_white() {
        let r = remote([0.2, 0.4, 0.6, 0.0], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), None);
        assert_eq!(first, Vec4::new(0.2, 0.4, 0.6, 1.0));
    }

    /// The second vector: alpha, falloff, the inverted fresnel as 1 or 0, then 1.
    #[test]
    fn the_second_is_alpha_falloff_inverted_and_one() {
        let [_, plain] = provide_remote_material_params(Some(&remote([1.0; 4], 3.0, false, 0.5)), None);
        assert_eq!(plain, Vec4::new(0.5, 3.0, 0.0, REMOTE_SECOND_W));
        let [_, inverted] = provide_remote_material_params(Some(&remote([1.0; 4], 2.5, true, 0.25)), None);
        assert_eq!(inverted, Vec4::new(0.25, 2.5, REMOTE_INVERTED, REMOTE_SECOND_W));
    }

    /// A character material starts with the pair the provider uploads with no remote material.
    #[test]
    fn a_character_material_starts_with_no_remote_material() {
        assert_eq!(
            DaoCharacterParams::default().rmp,
            provide_remote_material_params(None, None)
        );
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: boolean 4, the shaders' switch for the remote
    /// material block, is the drawn object's byte +0x2FC (0x004F8C3E), clear until a remote material is laid
    /// (0x0054645C). Here the switch is the alpha in the second vector's x, which `dao_character.wesl`'s `remote` takes
    /// as off at 0 or less: a material that never had a remote material, and one whose remote material is taken off,
    /// have it off.
    #[test]
    fn the_remote_block_is_off_with_no_remote_material() {
        assert!(DaoCharacterParams::default().rmp[1].x <= 0.0);
        assert!(provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.75)))[1].x <= 0.0);
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: with a remote material laid the object's +0x2FC is 1
    /// (0x0054645C) and boolean 4 carries it (0x004F8C4B), so the block runs. Here the laid material's alpha reaches
    /// the switch as it is, with or without an owner colour, whatever the tint, falloff and inversion.
    #[test]
    fn the_remote_block_is_on_with_a_remote_material_laid() {
        let r = remote([0.0, 0.0, 0.0, 0.0], 0.0, false, 0.5);
        assert!(provide_remote_material_params(Some(&r), None)[1].x > 0.0);
        assert!(provide_remote_material_params(Some(&r), Some(Vec4::ZERO))[1].x > 0.0);
        let faint = remote([1.0; 4], 3.0, true, 0.01);
        assert_eq!(provide_remote_material_params(Some(&faint), None)[1].x, 0.01);
    }
}
