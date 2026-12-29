//! VFX.mat's families: a particle emitter's sprites and an effect model's meshes.

use crate::render::material::scene_fog::{FogScene, SCENE_FOG};
use crate::render::material::static_mesh::DYNAMIC_LIGHTS;
use crate::render::state::Draw;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, ShaderType,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::{ShaderDefVal, ShaderRef};
use std::sync::OnceLock;

/// Keep DAO's authored-space blend factors and portrait alpha, with room above white.
pub(in crate::render) const AUTHORED_FORMAT: bevy::render::render_resource::TextureFormat =
    bevy::render::render_resource::TextureFormat::Rgba16Float;

/// The linear scene can use the same format. The shader variant also identifies
/// authored draws in the sorted phase, even after their material is gone.
pub(in crate::render) const VFX_AUTHORED: &str = "VFX_AUTHORED";

/// Shader specialization def enabling `DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse`
/// (`VFXChunkyDD.vsh` / `VFXChunkyDD.psh`) inside `shaders/dao_vfx_mesh.wesl`.
pub(in crate::render) const VFX_CHUNKY_DD: &str = "VFX_CHUNKY_DD";

/// Pipeline specialization key for [`DaoVfxMesh`]: pass render state plus whether this material uses
/// `VFXChunkyDD` (`DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DaoVfxMeshKey {
    pub draw: Draw,
    pub chunky_dd: bool,
}

fn disable_universal_soft_particles(descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor) {
    if let Some(fragment) = descriptor.fragment.as_mut() {
        let def = ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true);
        if !fragment.shader_defs.contains(&def) {
            fragment.shader_defs.push(def);
        }
    }
}

fn specialize_effect(descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor, draw: &Draw) {
    crate::render::state::apply(descriptor, draw);
    if draw.alpha_mode() != AlphaMode::Opaque {
        super::apply_authored_target(descriptor);
    }
    if universal_soft_particles_enabled_for_draw(draw, soft_particles_env_enabled()) {
        crate::render::wearers::bind(descriptor);
    } else {
        disable_universal_soft_particles(descriptor);
    }
}

fn specialize_vfx_mesh(descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor, key: DaoVfxMeshKey) {
    specialize_effect(descriptor, &key.draw);
    if key.chunky_dd {
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment.shader_defs.push(VFX_CHUNKY_DD.into());
        }
        // Solid 3D crystal/crust geometry sits directly inside a character mesh and must not soft-fade at its base.
        disable_universal_soft_particles(descriptor);
    }
}

/// Parses `PARAGON_SOFT_PARTICLES` (default enabled; `0`/`off`/`false`/`vanilla` disables).
pub(crate) fn parse_soft_particles_env(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "off" | "false" | "vanilla")
    )
}

fn soft_particles_env_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_soft_particles_env(std::env::var("PARAGON_SOFT_PARTICLES").ok().as_deref()))
}

/// Whether universal soft-particle depth fading should apply to a [`DaoVfx`] pipeline with `draw`.
///
/// Requires depth testing without depth writes, alpha/additive blending, and no polygon depth bias
/// (which ground-hugging decal/splat states use to sit flush on floors).
pub(crate) fn universal_soft_particles_enabled_for_draw(draw: &Draw, env_enabled: bool) -> bool {
    env_enabled
        && draw.depth_test
        && !draw.depth_write
        && draw.blend.is_some()
        && draw.depth_bias == 0
        && draw.slope_bias == 0
}

/// A particle vertex's frame attributes: the particle's frame (a share of its contact sheet's frames)
/// and the alternate decal's weight (vfx.rs, `shaders/dao_vfx.wesl`).
pub const ATTRIBUTE_VFX_FRAME: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Vfx_Frame",
    988_540_931,
    bevy::render::render_resource::VertexFormat::Float32x2,
);

/// The particle's axis B, used by `shaders/dao_distortion.wesl` (emitter `fill.rs`).
pub const ATTRIBUTE_VFX_BINORMAL: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Vfx_Binormal",
    988_540_932,
    bevy::render::render_resource::VertexFormat::Float32x3,
);

/// What an emitter's sprites fade against where they meet the scene ([`DaoVfxParams::depth_alpha`]'s `z`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SoftFade {
    /// Whatever is behind them.
    #[default]
    Scene,
    /// The scene and, over a shorter ramp, their wearer ([`crate::render::wearers`]): crusts, and emitters born on their
    /// owner's shapes. They sit on limbs and blades, so in a view that cannot tell the wearer they do not fade at all.
    Worn,
    /// Nothing: they lie flat on the ground (`facing 2`, splats).
    Never,
}

impl SoftFade {
    pub(crate) fn shader_code(self) -> f32 {
        match self {
            Self::Scene => 0.0,
            Self::Worn => 1.0,
            Self::Never => 2.0,
        }
    }
}

/// The uniform block of [`DaoVfx`], laid out as `shaders/dao_vfx.wesl`'s `DaoVfx`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxParams {
    /// RGBA tint applied by the material family.
    pub user_colour: Vec4,
    /// Atlas columns, rows, frame count, and contact-sheet enable flag.
    pub contact_sheet: Vec4,
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// Unused x (formerly fog floor), sprite family (0 blend, 1 additive, 2 unfogged), volume-texture flag,
    /// and alpha-test flag. Kept in this order to preserve the shader's uniform ABI.
    pub misc: Vec4,
    /// Soft-particle depth fade (`_DBA` families: `vfx0_dba.psh` / `sm2_vfx0_dba.psh`, #225):
    /// `x` is `mml_fDepthAlphaBias` in metres (default `1.0`), `y` is `1.0` when DBA is active
    /// and `0.0` otherwise, `z` is what the universal soft-particle fade leaves out ([`SoftFade`]), and
    /// `w` is unused.
    pub depth_alpha: Vec4,
}

impl Default for DaoVfxParams {
    /// VFX.mat's defaults: a multiplier of 1, no contact sheet, no fog, soft-particle DBA off.
    fn default() -> Self {
        Self {
            user_colour: Vec4::ONE,
            contact_sheet: Vec4::new(1.0, 1.0, 1.0, 0.0),
            fog_scene: FogScene::None.uniform(),
            misc: Vec4::ZERO,
            depth_alpha: Vec4::new(1.0, 0.0, 0.0, 0.0),
        }
    }
}

/// VFX.mat's sprite families (`shaders/dao_vfx.wesl` says which shaders): a particle emitter's
/// quads, built each frame in the level's space, drawn under their pass's render state (the families' states: no
/// culling, depth tested and not written, SRCALPHA over INVSRCALPHA or ONE), sorted with the transparent geometry. One
/// the game's effects are their own light.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoVfx {
    pub params: DaoVfxParams,
    pub decal: Handle<Image>,
    /// The VolTex families' decal (smpDecalVolume), sampled at (u, v, the particle's frame); a
    /// stand-in for the others, as `decal` is for these.
    pub volume: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

#[derive(AsBindGroup)]
pub struct DaoVfxBindings {
    #[uniform(0)]
    params: DaoVfxParams,
    #[texture(1)]
    #[sampler(2)]
    decal: Handle<Image>,
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    volume: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

delegate_draw_bindings!(DaoVfx, DaoVfxBindings, |m| DaoVfxBindings {
    params: m.params,
    decal: m.decal.clone(),
    volume: m.volume.clone(),
    scene_fog: SCENE_FOG,
});

draw_state!(DaoVfx);

impl Material for DaoVfx {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vfx.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vfx.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    /// No prepass nor shadow: a particle writes no depth and casts no shadow (the families'
    /// states), and its vertex is its own (the prepass's shader would want Bevy's).
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The particle's vertex (place, uv, frame, colour), and the pass's state (the shader's colour is not
    /// premultiplied).
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            ATTRIBUTE_VFX_FRAME.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        specialize_effect(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoVfxMesh`], laid out as `shaders/dao_vfx_mesh.wesl`'s `DaoVfxMesh`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxMeshParams {
    /// RGBA tint applied by the material family.
    pub user_colour: Vec4,
    /// aur_vExternalColor: the object's colour, a VFX mesh node's own (its MaterialColor, driven by its clips:
    /// vfx/playing.rs `drive_material_colour`), a mesh particle's from its age map, 1 for a plain mesh node.
    pub external_colour: Vec4,
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// x unused (formerly fog floor), y `mml_fOpacityMultiplier`, z/w Fresnel fade start/end (`VFXChunky0`) or
    /// `mml_vFalloffParams.zw` (`VFXChunkyDD`).
    pub misc: Vec4,
    /// x `mml_fInvertAlphaFresnel` (`VFXChunky0`) or `mml_fSpecularReflectionMult` (`VFXChunkyDD`),
    /// y mesh family ([`DaoVfxMesh::FAMILY_CHUNKY`]..=[`DaoVfxMesh::FAMILY_CHUNKY_DD`]),
    /// z alpha-test flag, w alpha-test reference (`ALPHAREF / 255`). Reticles keep their original pass state.
    pub family: Vec4,
    /// `mml_vUVScrollSpeed` (xy scroll per second for `VFXChunky0_scroll.vsh`, zw unused).
    pub uv_scroll: Vec4,
    /// `VFXChunkyDD`: `g_vLightParams[4]` authored ambient RGB (w unused).
    pub ambient: Vec4,
    /// `VFXChunkyDD`: `g_vLightParams[2]` sun travel direction in Bevy world space (`w > 0` when present).
    pub sun_direction: Vec4,
    /// `VFXChunkyDD`: `g_vLightParams[3]` authored sun colour RGB (w unused).
    pub sun_color: Vec4,
    /// `VFXChunkyDD`: precomputed authored `tint_divide` factors from `mml_vTintColor` (`Vec4::ONE` when untinted).
    pub tint_factors: Vec4,
    /// `VFXChunkyDD`: up to 3 figure-domain static point lights (`xyz` Bevy world position, `w` reach).
    pub light_pos_reach: [Vec4; 3],
    /// `VFXChunkyDD`: authored RGB colours for `light_pos_reach`.
    pub light_color: [Vec4; 3],
}

impl Default for DaoVfxMeshParams {
    fn default() -> Self {
        Self {
            user_colour: Vec4::ONE,
            external_colour: Vec4::ONE,
            fog_scene: FogScene::None.uniform(),
            misc: Vec4::new(0.0, 1.0, 0.0, 1.0),
            family: Vec4::ZERO,
            uv_scroll: Vec4::ZERO,
            ambient: Vec4::ZERO,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            tint_factors: Vec4::ONE,
            light_pos_reach: [Vec4::ZERO; 3],
            light_color: [Vec4::ZERO; 3],
        }
    }
}

/// An effect model's mesh node (`mshh`) drawn by its material's family: `VFX.mat`'s Chunky semantics (`VFXChunky0.vsh`
/// / `VFXChunky0_scroll.vsh` with `VFXChunky0.psh`), `DistortionMaskDiffuse.mat`'s `VFXChunkyDistortionDiffuse`
/// (`VFXChunkyDD.vsh` with `VFXChunkyDD.psh`, e.g. Shale's crystals), or `GeneralGui.mat`'s (`Reticle.vsh` with
/// `Reticle.psh` or `ReticleTint.psh`, the selection rings). `shaders/dao_vfx_mesh.wesl` names the listings.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoVfxMesh {
    pub params: DaoVfxMeshParams,
    pub decal: Handle<Image>,
    /// `mml_tSpecularMask` (`VFXChunkyDD`; blank stand-in for other families).
    pub specular_mask: Handle<Image>,
    /// `mml_tEmissiveMask` (`VFXChunkyDD`; blank stand-in for other families).
    pub emissive_mask: Handle<Image>,
    /// `aur_cmLightProbe0` (`VFXChunkyDD`; black cube stand-in for other families).
    pub reflection: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

#[cfg(test)]
impl Default for DaoVfxMesh {
    fn default() -> Self {
        Self {
            params: DaoVfxMeshParams::default(),
            decal: Handle::default(),
            specular_mask: Handle::default(),
            emissive_mask: Handle::default(),
            reflection: Handle::default(),
            state: Draw::opaque(),
        }
    }
}

#[derive(AsBindGroup)]
pub struct DaoVfxMeshBindings {
    #[uniform(0)]
    params: DaoVfxMeshParams,
    #[texture(1)]
    #[sampler(2)]
    decal: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    specular_mask: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    emissive_mask: Handle<Image>,
    #[texture(7, dimension = "cube")]
    #[sampler(8)]
    reflection: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
    #[storage(41, read_only, visibility(fragment))]
    dynamic_lights: Handle<ShaderBuffer>,
}

delegate_draw_bindings!(
    DaoVfxMesh,
    DaoVfxMeshBindings,
    DaoVfxMeshKey,
    |m| DaoVfxMeshKey {
        draw: m.state,
        chunky_dd: m.is_chunky_dd(),
    },
    |m| DaoVfxMeshBindings {
        params: m.params,
        decal: m.decal.clone(),
        specular_mask: m.specular_mask.clone(),
        emissive_mask: m.emissive_mask.clone(),
        reflection: m.reflection.clone(),
        scene_fog: SCENE_FOG,
        dynamic_lights: DYNAMIC_LIGHTS,
    }
);

impl DaoVfxMesh {
    pub const FAMILY_CHUNKY: f32 = 0.0;
    pub const FAMILY_RETICLE: f32 = 1.0;
    pub const FAMILY_RETICLE_TINT: f32 = 2.0;
    pub const FAMILY_CHUNKY_DD: f32 = 3.0;

    /// A selection ring (`Reticle.psh`, `ReticleTint.psh`: `GeneralGui.mat`, the `3dGUI` group): drawn in the opaque
    /// pass between the world and the figures (`draw_order.rs`), under its own blend and no depth test.
    pub fn is_ring(&self) -> bool {
        self.params.family.y > 0.5 && self.params.family.y < 2.5
    }

    /// `DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse` (`VFXChunkyDD.vsh`/`.psh`).
    pub fn is_chunky_dd(&self) -> bool {
        self.params.family.y >= Self::FAMILY_CHUNKY_DD - 0.5
    }
}

impl Material for DaoVfxMesh {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vfx_mesh.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vfx_mesh.wesl".into()
    }

    /// A ring is queued in the opaque phase (its blend is the pipeline's, from the state), where draw_order.rs puts the
    /// `3dGUI` group after the world and before the figures; the other meshes sort with the transparent geometry.
    fn alpha_mode(&self) -> AlphaMode {
        if self.is_ring() {
            AlphaMode::Opaque
        } else {
            self.state.alpha_mode()
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The mesh's place, normal and uv; the pass's state and shader family defs.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        specialize_vfx_mesh(descriptor, key.bind_group_data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::render_resource::BlendState;

    #[test]
    fn parse_soft_particles_env_defaults_on_and_respects_disable_values() {
        assert!(parse_soft_particles_env(None));
        assert!(parse_soft_particles_env(Some("1")));
        assert!(parse_soft_particles_env(Some("on")));
        assert!(parse_soft_particles_env(Some("true")));
        assert!(!parse_soft_particles_env(Some("0")));
        assert!(!parse_soft_particles_env(Some("off")));
        assert!(!parse_soft_particles_env(Some("FALSE")));
        assert!(!parse_soft_particles_env(Some("vanilla")));
    }

    #[test]
    fn universal_soft_particles_guards_non_particle_draw_states() {
        let sprite = Draw {
            depth_test: true,
            depth_write: false,
            blend: Some(BlendState::ALPHA_BLENDING),
            depth_bias: 0,
            slope_bias: 0,
            ..Draw::opaque()
        };
        assert!(universal_soft_particles_enabled_for_draw(&sprite, true));
        assert!(!universal_soft_particles_enabled_for_draw(&sprite, false));

        // Opaque or depth-writing states are skipped.
        assert!(!universal_soft_particles_enabled_for_draw(&Draw::opaque(), true));
        assert!(!universal_soft_particles_enabled_for_draw(
            &Draw {
                depth_write: true,
                ..sprite
            },
            true
        ));
        // No-depth-test overlays and depth-biased floor decals are skipped.
        assert!(!universal_soft_particles_enabled_for_draw(
            &Draw {
                depth_test: false,
                ..sprite
            },
            true
        ));
        assert!(!universal_soft_particles_enabled_for_draw(
            &Draw {
                depth_bias: (-0.0001_f32).to_bits(),
                ..sprite
            },
            true
        ));
        assert!(!universal_soft_particles_enabled_for_draw(
            &Draw {
                slope_bias: (-1.0_f32).to_bits(),
                ..sprite
            },
            true
        ));
    }

    #[test]
    fn specialization_preserves_portrait_alpha_write_masks_and_sample_count() {
        use bevy::render::render_resource::{
            BlendOperation, ColorWrites, FragmentState, RenderPipelineDescriptor, TextureFormat,
        };
        let scene = TextureFormat::Bgra8UnormSrgb;
        let portrait = Draw {
            blend: Some(BlendState::ALPHA_BLENDING),
            depth_write: false,
            color_write_mask: 13,
            ..Draw::opaque()
        }
        .apply_state(true);
        for (draw, format) in [(portrait, AUTHORED_FORMAT), (Draw::opaque(), scene)] {
            let mut descriptor = RenderPipelineDescriptor {
                fragment: Some(FragmentState {
                    targets: vec![Some(scene.into())],
                    ..default()
                }),
                ..default()
            };
            descriptor.multisample.count = 4;
            specialize_effect(&mut descriptor, &draw);
            let fragment = descriptor.fragment.as_ref().unwrap();
            assert_eq!(fragment.shader_defs.contains(&VFX_AUTHORED.into()), draw == portrait);
            let target = fragment.targets[0].as_ref().unwrap();
            assert_eq!(target.format, format);
            assert_eq!(target.blend, draw.blend);
            assert_eq!(
                target.write_mask,
                ColorWrites::from_bits_truncate(draw.color_write_mask)
            );
            assert_eq!(descriptor.multisample.count, 4);
        }
        assert_eq!(portrait.blend.unwrap().alpha.operation, BlendOperation::Max);
    }

    #[test]
    fn specialize_effect_enables_soft_depth_fade_for_chunky_vfx_and_disables_for_reticles() {
        use bevy::render::render_resource::{FragmentState, RenderPipelineDescriptor, TextureFormat};

        let make = |draw: &Draw| {
            let mut descriptor = RenderPipelineDescriptor {
                fragment: Some(FragmentState {
                    targets: vec![Some(TextureFormat::Rgba16Float.into())],
                    ..default()
                }),
                ..default()
            };
            specialize_effect(&mut descriptor, draw);
            descriptor
                .fragment
                .unwrap()
                .shader_defs
                .contains(&ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true))
        };

        let chunky_addv = Draw {
            depth_test: true,
            depth_write: false,
            blend: Some(BlendState::ALPHA_BLENDING),
            ..Draw::opaque()
        };
        let reticle = Draw {
            depth_test: false,
            depth_write: true,
            blend: Some(BlendState::ALPHA_BLENDING),
            ..Draw::opaque()
        };

        assert!(!make(&chunky_addv));
        assert!(make(&reticle));
        assert!(make(&Draw::opaque()));
    }

    #[test]
    fn chunky_dd_is_not_a_ring_and_specializes_with_vfx_chunky_dd_and_no_soft_fade() {
        use bevy::render::render_resource::{FragmentState, RenderPipelineDescriptor, TextureFormat};

        for (family, ring, chunky_dd) in [
            (DaoVfxMesh::FAMILY_CHUNKY, false, false),
            (DaoVfxMesh::FAMILY_RETICLE, true, false),
            (DaoVfxMesh::FAMILY_RETICLE_TINT, true, false),
            (DaoVfxMesh::FAMILY_CHUNKY_DD, false, true),
        ] {
            let mat = DaoVfxMesh {
                params: DaoVfxMeshParams {
                    family: Vec4::Y * family,
                    ..DaoVfxMeshParams::default()
                },
                ..DaoVfxMesh::default()
            };
            assert_eq!(mat.is_ring(), ring, "family={family}");
            assert_eq!(mat.is_chunky_dd(), chunky_dd, "family={family}");
        }

        let blended = Draw {
            depth_test: true,
            depth_write: false,
            blend: Some(BlendState::ALPHA_BLENDING),
            ..Draw::opaque()
        };
        for chunky_dd in [false, true] {
            let mut descriptor = RenderPipelineDescriptor {
                fragment: Some(FragmentState {
                    targets: vec![Some(TextureFormat::Rgba16Float.into())],
                    ..default()
                }),
                ..default()
            };
            specialize_vfx_mesh(
                &mut descriptor,
                DaoVfxMeshKey {
                    draw: blended,
                    chunky_dd,
                },
            );
            let defs = &descriptor.fragment.as_ref().unwrap().shader_defs;
            assert_eq!(defs.contains(&VFX_CHUNKY_DD.into()), chunky_dd);
            assert_eq!(
                defs.contains(&ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true)),
                chunky_dd
            );
        }
    }
}

#[cfg(test)]
mod composite_tests;
