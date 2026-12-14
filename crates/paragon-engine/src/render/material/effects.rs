//! VFX.mat's families: a particle emitter's sprites and an effect model's meshes.

use crate::render::material::scene_fog::{FogScene, SCENE_FOG};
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

/// The DAO back buffer is UNORM. Its blend factors, separate portrait alpha and write
/// masks are installed unchanged. Only opaque depth writers stay on the linear target.
pub(in crate::render) const AUTHORED_FORMAT: bevy::render::render_resource::TextureFormat =
    bevy::render::render_resource::TextureFormat::Rgba8Unorm;

fn specialize_effect(descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor, draw: &Draw) {
    crate::render::state::apply(descriptor, draw);
    if let Some(fragment) = descriptor.fragment.as_mut() {
        if draw.alpha_mode() == AlphaMode::Opaque {
            fragment.shader_defs.push("VFX_OPAQUE".into());
        } else {
            for target in fragment.targets.iter_mut().flatten() {
                target.format = AUTHORED_FORMAT;
            }
        }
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
    /// and `0.0` otherwise, `z` is `1.0` to suppress universal soft-particle fading (ground-draped
    /// splats and world-flat `facing 2` emitters), and `w` is unused.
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
        if !universal_soft_particles_enabled_for_draw(&key.bind_group_data, soft_particles_env_enabled())
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment
                .shader_defs
                .push(ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true));
        }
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
    /// Unused x (formerly fog floor), opacity multiplier, and Fresnel fade start/end.
    pub misc: Vec4,
    /// Fresnel inversion, mesh family (0 Chunky, 1 Reticle, 2 ReticleTint), alpha-test flag,
    /// and an unused component. Reticles keep their original pass state.
    pub family: Vec4,
}

/// An effect model's mesh node (`mshh`) drawn by its material's family: VFX.mat's Chunky semantics (VFXChunky0.vsh
/// and VFXChunky0.psh) or GeneralGui.mat's (Reticle.vsh with Reticle.psh or ReticleTint.psh, the selection rings).
/// `shaders/dao_vfx_mesh.wesl` names the listings. Drawn under its pass's render state (Chunky.sta, ChunkyBlend.sta,
/// ChunkyAddv.sta; GeneralGui.mat's Reticle.sta with no depth test and CULL_CW, as the game's capture of the selection
/// rings' draws shows it: ZENABLE 0, ALPHATESTENABLE 1, ALPHAREF 0).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoVfxMesh {
    pub params: DaoVfxMeshParams,
    pub decal: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

#[derive(AsBindGroup)]
pub struct DaoVfxMeshBindings {
    #[uniform(0)]
    params: DaoVfxMeshParams,
    #[texture(1)]
    #[sampler(2)]
    decal: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

delegate_draw_bindings!(DaoVfxMesh, DaoVfxMeshBindings, |m| DaoVfxMeshBindings {
    params: m.params,
    decal: m.decal.clone(),
    scene_fog: SCENE_FOG,
});

draw_state!(DaoVfxMesh);

impl DaoVfxMesh {
    /// A selection ring (Reticle.psh, ReticleTint.psh: GeneralGui.mat, the `3dGUI` group): drawn in the opaque pass
    /// between the world and the figures (draw_order.rs), under its own blend and no depth test.
    pub fn is_ring(&self) -> bool {
        self.params.family.y > 0.5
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

    /// The mesh's place, normal and uv; the pass's state.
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
        specialize_effect(descriptor, &key.bind_group_data);
        Ok(())
    }
}

// Kept here because the emitter module declaration is outside the compute integration scope.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "The scoped compute plugin is registered by the later VfxPlugin integration"
    )
)]
#[path = "../vfx/emitter/compute.rs"]
pub mod compute;

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::render_resource::BlendState;

    /// Reference implementation of `dao_vfx.wesl::universal_soft_particle_fade` for unit testing.
    fn universal_soft_particle_fade(depth_delta: f32, bias: f32) -> f32 {
        let t = (depth_delta / bias.max(1e-4)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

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
    fn universal_soft_particle_fade_ramps_smoothly_from_seam_to_full_alpha() {
        const BIAS: f32 = 0.35;
        assert_eq!(universal_soft_particle_fade(-0.1, BIAS), 0.0);
        assert_eq!(universal_soft_particle_fade(0.0, BIAS), 0.0);
        let mid = universal_soft_particle_fade(BIAS * 0.5, BIAS);
        assert!((mid - 0.5).abs() < 1e-6);
        let quarter = universal_soft_particle_fade(BIAS * 0.25, BIAS);
        assert!(quarter > 0.0 && quarter < 0.25);
        assert_eq!(universal_soft_particle_fade(BIAS, BIAS), 1.0);
        assert_eq!(universal_soft_particle_fade(BIAS * 4.0, BIAS), 1.0);
    }

    #[test]
    fn specialization_preserves_portrait_alpha_write_masks_and_sample_count() {
        use bevy::render::render_resource::{
            BlendOperation, ColorWrites, FragmentState, RenderPipelineDescriptor, TextureFormat,
        };
        let hdr = TextureFormat::Rgba16Float;
        let portrait = Draw {
            blend: Some(BlendState::ALPHA_BLENDING),
            depth_write: false,
            color_write_mask: 13,
            ..Draw::opaque()
        }
        .apply_state(true);
        for (draw, format) in [(portrait, AUTHORED_FORMAT), (Draw::opaque(), hdr)] {
            let mut descriptor = RenderPipelineDescriptor {
                fragment: Some(FragmentState {
                    targets: vec![Some(hdr.into())],
                    ..default()
                }),
                ..default()
            };
            descriptor.multisample.count = 4;
            specialize_effect(&mut descriptor, &draw);
            let target = descriptor.fragment.as_ref().unwrap().targets[0].as_ref().unwrap();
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

    // Reference the two actual blend factors and UNORM conversion at each draw.
    fn composite(scene: Vec3, layers: &[(Vec3, f32, bevy::render::render_resource::BlendFactor)]) -> Vec3 {
        use crate::render::frame_space::{WORKING_GAMMA, srgb_to_linear_rgb};
        use bevy::render::render_resource::BlendFactor;
        let unorm = |v: Vec3| (v.clamp(Vec3::ZERO, Vec3::ONE) * 255.).round() / 255.;
        let before = unorm(scene.map(|c| c.max(0.).powf(WORKING_GAMMA.recip())));
        let mut dst = before;
        for &(src, a, factor) in layers {
            let keep = match factor {
                BlendFactor::One => 1.,
                BlendFactor::OneMinusSrcAlpha => 1. - a,
                _ => panic!("unexpected DAO blend"),
            };
            dst = unorm(src * a + dst * keep);
        }
        if dst == before { scene } else { srgb_to_linear_rgb(dst) }
    }

    #[test]
    fn authored_layers_match_dx9_over_rock_daylight_smoke_and_hdr() {
        use crate::render::frame_space::{WORKING_GAMMA, srgb_to_linear_rgb};
        use bevy::render::render_resource::BlendFactor::{One, OneMinusSrcAlpha};
        let show = |rgb: Vec3| rgb.map(|v| v.powf(WORKING_GAMMA.recip())) * 255.;
        let ground = |v| srgb_to_linear_rgb(Vec3::splat(v / 255.));
        let tint = Vec3::new(76., 127., 255.) / 255.;
        for (background, mask, expected) in [
            (10., 118., [27., 40., 73.]),
            (180., 118., [153., 166., 199.]),
            (10., 22., [13., 16., 23.]),
        ] {
            let plane = (tint, mask / 255. * 0.3, OneMinusSrcAlpha);
            let actual = show(composite(ground(background), &[plane; 2]));
            assert!(actual.abs_diff_eq(Vec3::from_array(expected), 1.1), "{actual}");
        }
        let shield = (Vec3::splat(74. / 255.), 0.13, One);
        for background in [0., 180.] {
            let red = show(composite(ground(background), &[shield])).x;
            assert!((red - background - 9.62).abs() < 0.51);
        }
        let smoke = (Vec3::ZERO, 0.5, OneMinusSrcAlpha);
        assert!(show(composite(Vec3::ONE, &[smoke])).abs_diff_eq(Vec3::splat(128.), 0.01));
        assert!(show(composite(Vec3::ONE, &[shield, smoke])).abs_diff_eq(Vec3::splat(128.), 0.01));
        assert!(show(composite(Vec3::ONE, &[smoke, shield])).abs_diff_eq(Vec3::splat(138.), 0.01));
        assert_eq!(composite(ground(240.), &[shield; 3]), Vec3::ONE);
        let hdr = Vec3::new(4., 0.01234, 1.5);
        assert_eq!(composite(hdr, &[]), hdr);
        assert_eq!(composite(hdr, &[(tint, 0., OneMinusSrcAlpha)]), hdr);
    }
}
