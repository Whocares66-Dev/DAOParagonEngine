//! VFX.mat's families: a particle emitter's sprites and an effect model's meshes.

use crate::render::state::Draw;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// A particle vertex's TEXCOORD0.zw: the particle's frame (a share of its contact sheet's frames)
/// and the alternate decal's weight (vfx.rs, `shaders/dao_vfx.wesl`).
pub const ATTRIBUTE_VFX_FRAME: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Vfx_Frame",
    988_540_931,
    bevy::render::render_resource::VertexFormat::Float32x2,
);

/// A particle vertex's BINORMAL: the 68-byte vertex's +0x2C, the particle's axis B as `SetParticleVertexTangent`
/// (0x005506B0) copies it (vfx emitter fill.rs, `shaders/dao_distortion.wesl`).
pub const ATTRIBUTE_VFX_BINORMAL: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Vfx_Binormal",
    988_540_932,
    bevy::render::render_resource::VertexFormat::Float32x3,
);

/// The uniform block of [`DaoVfx`], laid out as `shaders/dao_vfx.wesl`'s `DaoVfx`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxParams {
    /// mml_vUserColorMultiplier.
    pub user_colour: Vec4,
    /// mml_vContactSheetParams (columns, rows, columns times rows), w 1 for a contact sheet.
    pub contact_sheet: Vec4,
    /// mml_vFogParams[0]: rgb, and w the intensity squared (0 where the level has no fog).
    pub fog_colour: Vec4,
    /// x one less the fog's cap (mml_vFogParams[1].x); y the family: 0 vfx0.psh, 1 vfx0_addv.psh, 2 SM2_VFX0.psh (no
    /// fog); z 1 for a volume texture's (vfx0_volumetexture.psh, vfx0_vt_addv.psh); w 1 where alpha is tested above 0
    /// (the VolTex families' states).
    pub misc: Vec4,
}

impl Default for DaoVfxParams {
    /// VFX.mat's defaults: a multiplier of 1, no contact sheet, no fog.
    fn default() -> Self {
        Self {
            user_colour: Vec4::ONE,
            contact_sheet: Vec4::new(1.0, 1.0, 1.0, 0.0),
            fog_colour: Vec4::ZERO,
            misc: Vec4::ZERO,
        }
    }
}

/// VFX.mat's sprite families (`shaders/dao_vfx.wesl` says which shaders): a particle emitter's
/// quads, built each frame in the level's space, drawn under their pass's render state (the families' states: no
/// culling, depth tested and not written, SRCALPHA over INVSRCALPHA or ONE), sorted with the transparent geometry. One
/// the game's effects are their own light.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVfx {
    #[uniform(0)]
    pub params: DaoVfxParams,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// The VolTex families' decal (smpDecalVolume), sampled at (u, v, the particle's frame); a
    /// stand-in for the others, as `decal` is for these.
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    pub volume: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

draw_state!(DaoVfx);

impl Material for DaoVfx {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx.wesl".into()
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
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoVfxMesh`], laid out as `shaders/dao_vfx_mesh.wesl`'s `DaoVfxMesh`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxMeshParams {
    /// mml_vUserColorMultiplier.
    pub user_colour: Vec4,
    /// aur_vExternalColor: the object's colour, a VFX mesh node's own (its MaterialColor, driven by its clips:
    /// vfx/playing.rs `drive_material_colour`), a mesh particle's from its age map, 1 for a plain mesh node.
    pub external_colour: Vec4,
    /// mml_vFogParams[0]: rgb, and w the intensity squared (0 where the level has no fog).
    pub fog_colour: Vec4,
    /// x one less the fog's cap (mml_vFogParams[1].x); y mml_fOpacityMultiplier; z mml_fStartAlphaFresnel;
    /// w mml_fEndAlphaFresnel.
    pub misc: Vec4,
    /// x mml_fInvertAlphaFresnel; y the family: 0 VFXChunky0.psh, 1 Reticle.psh (the texture alone), 2
    /// ReticleTint.psh (the texture times the multiplier); z 1 where alpha is tested above 0 (Reticle.sta).
    pub family: Vec4,
}

/// An effect model's mesh node (`mshh`) drawn by its material's family: VFX.mat's Chunky semantics (VFXChunky0.vsh
/// and VFXChunky0.psh) or GeneralGui.mat's (Reticle.vsh with Reticle.psh or ReticleTint.psh, the selection rings).
/// `shaders/dao_vfx_mesh.wesl` names the listings. Drawn under its pass's render state (Chunky.sta, ChunkyBlend.sta,
/// ChunkyAddv.sta; GeneralGui.mat's Reticle.sta with no depth test and CULL_CW, as the game's capture of the selection
/// rings' draws shows it: ZENABLE 0, ALPHATESTENABLE 1, ALPHAREF 0).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVfxMesh {
    #[uniform(0)]
    pub params: DaoVfxMeshParams,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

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
        "embedded://paragon/render/shaders/dao_vfx_mesh.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx_mesh.wesl".into()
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
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}
