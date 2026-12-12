//! The SpeedTree materials: [`DaoTree`], its uniform block, its parts and vertex attributes.

use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::scene_fog::{FogScene, SCENE_FOG};
use crate::render::material::static_mesh::DYNAMIC_LIGHTS;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParamItem;
use bevy::pbr::MeshPipelineKey;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, BufferId, CompareFunction,
    RenderPipelineDescriptor, ShaderType,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::shader::{ShaderDefVal, ShaderRef};

/// Per-instance SpeedTree tint and wind parameters stored in [`TREE_INSTANCES`], indexed by the
/// high 16 bits of each tree mesh's `MeshTag` (`row = tag >> 16`). Row `0` is reserved as the
/// sentinel fallback to `DaoTreeParams::color_multiplier` and still wind.
pub const TREE_INSTANCES: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("9c4f8a12-7e3b-4d61-a215-6b8e0f4c3d92");

/// One row of [`TREE_INSTANCES`], laid out as `shaders/dao_tree.wesl`'s `TreeInstance`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeInstance {
    /// Decoded `g_vColorMultiplier`: linear RGB and shadow blend weight `w`.
    pub color_multiplier: Vec4,
    /// `x`: wind table layer (`0..5`), `y`: wind matrix offset (`0..6`),
    /// `z`: `leaf_scalars.x` (rock) bits, `w`: `leaf_scalars.y` (rustle) bits.
    pub wind: UVec4,
}

impl Default for TreeInstance {
    fn default() -> Self {
        Self {
            color_multiplier: Vec4::ONE,
            wind: UVec4::ZERO,
        }
    }
}

impl TreeInstance {
    const BYTES: usize = 32;

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0u8; Self::BYTES];
        for (dst, c) in bytes[..16]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.color_multiplier.to_array())
        {
            *dst = c.to_ne_bytes();
        }
        for (dst, w) in bytes[16..].as_chunks_mut::<4>().0.iter_mut().zip(self.wind.to_array()) {
            *dst = w.to_ne_bytes();
        }
        bytes
    }
}

/// Shared per-instance buffer backing all [`DaoTree`] meshes in the active level so trees and grass
/// with distinct per-instance `EnvTreeColorTint` values share one [`DaoTree`] material per
/// `(model, part)` and GPU-instance cleanly across prepass, shadow, and main passes.
#[derive(Resource)]
pub struct TreeInstances {
    bytes: Vec<u8>,
    len: u32,
    dedup: HashMap<([u32; 4], u32, u32, [u32; 2]), u16>,
    dirty: bool,
    revision: u64,
}

impl Default for TreeInstances {
    fn default() -> Self {
        const MIN_ROWS: usize = 64;
        let mut bytes = vec![0u8; MIN_ROWS * TreeInstance::BYTES];
        bytes[..TreeInstance::BYTES].copy_from_slice(&TreeInstance::default().to_bytes());
        Self {
            bytes,
            len: 1,
            dedup: HashMap::default(),
            dirty: true,
            revision: 0,
        }
    }
}

impl TreeInstances {
    /// Clears per-level instance rows while preserving row `0` (sentinel) and backing capacity so
    /// subsequent level loads reuse the GPU buffer without unnecessary reallocations.
    pub fn reset(&mut self) {
        self.dedup.clear();
        let occupied = (self.len as usize) * TreeInstance::BYTES;
        if occupied <= self.bytes.len() {
            self.bytes[..occupied].fill(0);
        }
        self.bytes[..TreeInstance::BYTES].copy_from_slice(&TreeInstance::default().to_bytes());
        self.len = 1;
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Registers a placed tree's authored `EnvTreeColorTint`, packed `wind_tag`, and leaf angle
    /// scalars `[rock, rustle]` (returning the high-16-bit `MeshTag` mask `(row << 16)` to OR
    /// with `lod_tag`).
    pub fn add(&mut self, authored_tint: Vec4, wind_packed: u32, leaf_scalars: [f32; 2]) -> u32 {
        let tint_key = authored_tint.to_array().map(f32::to_bits);
        let wind_layer = (wind_packed >> 16) & 7;
        let wind_offset = (wind_packed >> 19) & 7;
        let leaf_bits = leaf_scalars.map(f32::to_bits);
        if let Some(&row) = self.dedup.get(&(tint_key, wind_layer, wind_offset, leaf_bits)) {
            return (row as u32) << 16;
        }
        if self.len > u32::from(u16::MAX) {
            return u32::from(u16::MAX) << 16;
        }
        let row_idx = self.len;
        self.len += 1;
        let needed = (self.len as usize).next_power_of_two() * TreeInstance::BYTES;
        if self.bytes.len() < needed {
            self.bytes.resize(needed, 0);
        }
        let row = TreeInstance {
            color_multiplier: srgb_to_linear_rgb(authored_tint.truncate()).extend(authored_tint.w),
            wind: UVec4::new(wind_layer, wind_offset, leaf_bits[0], leaf_bits[1]),
        };
        let offset = row_idx as usize * TreeInstance::BYTES;
        self.bytes[offset..offset + TreeInstance::BYTES].copy_from_slice(&row.to_bytes());
        let row_u16 = row_idx as u16;
        self.dedup
            .insert((tint_key, wind_layer, wind_offset, leaf_bits), row_u16);
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        (row_idx) << 16
    }

    /// Number of active rows including sentinel row `0`.
    pub fn len(&self) -> u32 {
        self.len
    }

    /// Whether only the sentinel row is present.
    pub fn is_empty(&self) -> bool {
        self.len <= 1
    }

    fn upload(&mut self, buffers: &mut Assets<ShaderBuffer>) {
        if !self.dirty {
            return;
        }
        if let Some(existing) = buffers.get_mut_untracked(TREE_INSTANCES.id())
            && let Some(data) = existing.cast_slice_mut::<u8>()
            && data.len() == self.bytes.len()
        {
            data.copy_from_slice(&self.bytes);
            self.dirty = false;
            return;
        }
        if let Some(mut existing) = buffers.get_mut(TREE_INSTANCES.id()) {
            existing.clear();
            existing.extend_from_slice(&self.bytes);
        } else if let Err(e) = buffers.insert(
            TREE_INSTANCES.id(),
            ShaderBuffer::new(self.bytes.clone(), RenderAssetUsages::default()),
        ) {
            error!("tree instances buffer {}: {e}", TREE_INSTANCES.id());
            return;
        }
        self.dirty = false;
    }
}

/// Ensures [`TREE_INSTANCES`] exists and commits any growth resize BEFORE `AssetEventSystems`
/// flushes so `prepare_erased_assets::<MeshMaterial3d<DaoTree>>` always sees the full buffer.
pub(in crate::render::material) fn sync_tree_instances(
    mut instances: ResMut<TreeInstances>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if !buffers.contains(TREE_INSTANCES.id()) {
        instances.dirty = true;
    }
    instances.upload(&mut buffers);
}

/// Writes updated [`TreeInstances`] rows into the prepared GPU buffer in place when the level's
/// instance table changed or the GPU buffer was recreated.
pub(in crate::render::material) fn write_tree_instances(
    instances: Extract<Res<TreeInstances>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, u64)>>,
) {
    let Some(gpu) = buffers.get(TREE_INSTANCES.id()) else {
        return;
    };
    let current = (gpu.buffer.id(), instances.revision);
    let active_bytes = (instances.len as usize) * TreeInstance::BYTES;
    if *last != Some(current) && (active_bytes as u64) <= gpu.buffer.size() {
        queue.write_buffer(&gpu.buffer, 0, &instances.bytes[..active_bytes]);
        *last = Some(current);
    }
}

/// The uniform block of [`DaoTree`], laid out as `shaders/dao_tree.wesl`'s `DaoTree`.
#[derive(ShaderType, Clone, Debug)]
pub struct DaoTreeParams {
    /// g_vColorMultiplier: the colour added to the sun's (the shaders' c14, c12 and c5), and in w the weight of the
    /// shadow's blend. The authored EnvTreeColorTint is decoded when building the uniform.
    pub color_multiplier: Vec4,
    /// g_vLightDir as the way the light travels, in Bevy's space; w > 0 for a sun.
    pub sun_direction: Vec4,
    /// g_vLightDiffuse.
    pub sun_color: Vec4,
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// x the part, as [`TreePart`]; y above 0 where the part is cut by the alpha test (its reference is each
    /// instance's, by its MeshTag: trees.rs's tree_levels); w g_fAlphaMultiplier, 1 but for a cut-away tree's
    /// parts while the roofs fade.
    pub variant: Vec4,
    /// Whether the selected part shader samples the sun shadow maps.
    pub receives_sun_shadow: u32,
    /// The 360° billboard's width and height (the tree's units), its number of images and their cross-fade
    /// (token 75005, spt_billboards0.vsh's v2.x).
    pub billboard_size: Vec4,
    /// The billboards' lighting scalars (spt_billboards0.psh's v6.x and v6.y; tools/spt_bake)
    pub billboard_light: Vec4,
    /// g_vLeafAngleScalars (spt_leafcards.vsh c59): x the leaf rock, y the leaf rustle scalar (SLeaf token 21000,
    /// 21001).
    pub leaf_scalars: Vec4,
    /// Each image's corners in the billboard atlas (g_v360TexCoords): right top and left top,
    /// then left bottom and right bottom, (u, v) each; [`BILLBOARD_IMAGES`] at most.
    pub billboard: [Vec4; 2 * BILLBOARD_IMAGES],
}

/// The most images of a tree's 360° billboard the material holds (the game's have 1, 4 or 8).
pub const BILLBOARD_IMAGES: usize = 16;

/// Which of a tree's parts a [`DaoTree`] draws, and so which of the SpeedTree shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreePart {
    /// SPT_Branch.mat: spt_branch.vsh/psh, the bark with its normal map.
    Branch = 0,
    /// SPT_Fronds.mat: spt_fronds.vsh/psh, the composite map lit per vertex, cut by its alpha.
    Frond = 1,
    /// SPT_LeafCards.mat: spt_leafcards.vsh/psh, cards turned to the eye.
    Leaf = 2,
    /// SPT_Billboards.mat: spt_billboards0.vsh/psh, the far picture, turned about Z to the eye.
    Billboard = 3,
    /// SPT_LeafMesh.mat: spt_leafmeshes.vsh/psh, the leaves that are meshes, rocked by the wind.
    LeafMesh = 4,
}

/// The shadow lookup in the selected SpeedTree pixel shaders. The low and SM2 branch
/// and frond listings sample only their surface textures.
pub(crate) fn shadow_techniques(definitions: &paragon_assets::Materials, install: &paragon_assets::Index) -> [bool; 5] {
    [
        "SPT_Branch.mat",
        "SPT_Fronds.mat",
        "SPT_LeafCards.mat",
        "SPT_Billboards0.mat",
        "SPT_LeafMesh.mat",
    ]
    .map(|name| {
        definitions
            .pass_loaded(name, "", 0, Some(&|file| install.has(file)))
            .is_ok_and(|pass| {
                pass.parameters
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case("mml_tShadowPartition1") && p.sampler.is_some())
            })
    })
}

impl Default for DaoTreeParams {
    fn default() -> Self {
        Self {
            color_multiplier: Vec4::ONE,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            fog_scene: FogScene::None.uniform(),
            variant: Vec4::new(0.0, 0.0, 0.0, 1.0),
            receives_sun_shadow: 1,
            billboard_size: Vec4::ZERO,
            billboard_light: Vec4::ZERO,
            leaf_scalars: Vec4::ZERO,
            billboard: [Vec4::ZERO; 2 * BILLBOARD_IMAGES],
        }
    }
}

/// The SpeedTree materials (SPT_Branch.mat, SPT_Fronds.mat, SPT_LeafCards.mat, the billboards'), their vertex
/// shaders' placing and pixel shaders' lighting ported (`shaders/dao_tree.wesl`). Diffuse maps are decoded as
/// sRGB; normal maps remain linear.
#[derive(Asset, TypePath, Clone, Debug, Default)]
pub struct DaoTree {
    pub params: DaoTreeParams,
    /// smpDiffuseMap: the bark, or the level's composite map for fronds and leaves.
    pub diffuse: Handle<Image>,
    /// smpNormalMap: the bark's, or the billboards' atlas of normals.
    pub normal_map: Handle<Image>,
    /// The area's wind: five winds' matrices and leaf angles over a minute (trees.rs's wind table).
    pub wind: Handle<Image>,
}

impl From<&DaoTree> for DaoTreeParams {
    fn from(tree: &DaoTree) -> Self {
        let mut params = tree.params.clone();
        let tint = params.color_multiplier;
        params.color_multiplier = srgb_to_linear_rgb(tint.truncate()).extend(tint.w);
        params
    }
}

#[derive(AsBindGroup)]
pub struct DaoTreeBindings {
    #[uniform(0)]
    params: DaoTreeParams,
    #[texture(1)]
    #[sampler(2)]
    diffuse: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    normal_map: Handle<Image>,
    #[texture(5, dimension = "2d_array", sample_type = "float", filterable = false)]
    wind: Handle<Image>,
    #[storage(6, read_only, visibility(vertex))]
    instances: Handle<ShaderBuffer>,
    #[storage(17, read_only, visibility(fragment))]
    dynamic_lights: Handle<ShaderBuffer>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

impl AsBindGroup for DaoTree {
    type Data = DaoTreeKey;
    type Param = <DaoTreeBindings as AsBindGroup>::Param;

    fn label() -> &'static str {
        "DaoTree"
    }

    fn bind_group_data(&self) -> DaoTreeKey {
        DaoTreeKey::from(self)
    }

    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        render_device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        DaoTreeBindings {
            params: DaoTreeParams::from(self),
            diffuse: self.diffuse.clone(),
            normal_map: self.normal_map.clone(),
            wind: self.wind.clone(),
            instances: TREE_INSTANCES,
            dynamic_lights: DYNAMIC_LIGHTS,
            scene_fog: SCENE_FOG,
        }
        .build_bind_group(layout, render_device, param, force_no_bindless, output)
    }

    fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
        DaoTreeBindings::bind_group_layout_entries(render_device, force_no_bindless)
    }
}

/// A tree vertex's wind (the exe's TEXCOORD0 of branches and fronds, TEXCOORD3 of leaf cards): the two wind matrices'
/// indices and weights.
pub const ATTRIBUTE_TREE_WIND: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Wind",
    988_540_941,
    bevy::render::render_resource::VertexFormat::Float32x4,
);

/// A leaf card vertex's TEXCOORD2: the card's two angle offsets (radians), its leaf angle index, its dimming.
pub const ATTRIBUTE_TREE_LEAF: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Leaf",
    988_540_942,
    bevy::render::render_resource::VertexFormat::Float32x4,
);

/// A leaf mesh vertex's frame (the leaf's binormal and normal at corner 0, with its tangent in the tangent attribute)
/// and the leaf's centre (spt_leafmeshes.vsh's v3/v2/v4 rows and v5, 0x0052C8E0).
pub const ATTRIBUTE_TREE_B: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_B",
    988_540_943,
    bevy::render::render_resource::VertexFormat::Float32x3,
);
pub const ATTRIBUTE_TREE_N: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_N",
    988_540_944,
    bevy::render::render_resource::VertexFormat::Float32x3,
);
pub const ATTRIBUTE_TREE_CENTRE: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Centre",
    988_540_945,
    bevy::render::render_resource::VertexFormat::Float32x3,
);

impl Material for DaoTree {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_tree.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_tree.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_tree.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_tree.wesl".into()
    }

    /// Cut out, not blended: the SpeedTree states test the alpha. Blended while the roofs' fade dims a cut-away
    /// tree's parts (`variant.w` below 1, g_fAlphaMultiplier: trees.rs's tree_cut_fade), under the tree mode's state.
    fn alpha_mode(&self) -> AlphaMode {
        if self.params.variant.w < 1.0 {
            AlphaMode::Blend
        } else if self.params.variant.y > 0.0 {
            AlphaMode::Mask(self.params.variant.y)
        } else if self.params.variant.x == TreePart::Billboard as u8 as f32 && self.params.variant.z > 0.0 {
            AlphaMode::Mask(self.params.variant.z)
        } else {
            AlphaMode::Opaque
        }
    }

    /// The vertex layout the shader reads, and no culling for fronds and leaves, which are seen
    /// from both sides. A branch is culled as the game's are.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = if key.bind_group_data.leaf_mesh {
            descriptor.vertex.shader_defs.push("LEAF_MESH".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("LEAF_MESH".into());
            }
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(4),
                ATTRIBUTE_TREE_WIND.at_shader_location(5),
                ATTRIBUTE_TREE_LEAF.at_shader_location(6),
                ATTRIBUTE_TREE_B.at_shader_location(7),
                ATTRIBUTE_TREE_N.at_shader_location(8),
                ATTRIBUTE_TREE_CENTRE.at_shader_location(9),
            ])?
        } else {
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
                Mesh::ATTRIBUTE_UV_1.at_shader_location(3),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(4),
                ATTRIBUTE_TREE_WIND.at_shader_location(5),
                ATTRIBUTE_TREE_LEAF.at_shader_location(6),
            ])?
        };
        descriptor.vertex.buffers = vec![vertex_layout];
        if key.bind_group_data.two_sided {
            descriptor.primitive.cull_mode = None;
        }
        // The faded draw (`DrawFadedInstances` 0x00534CF0) turns on the override `SpeedTreeModel::CreateMaterials`
        // (0x0052D870) gave each of the four materials: mode 2's blend over the pass and no depth write.
        if key.bind_group_data.faded {
            let mode = crate::render::state::FadeMode::Tree;
            if let Some(depth) = descriptor.depth_stencil.as_mut() {
                depth.depth_write_enabled = Some(mode.depth_write(depth.depth_write_enabled.unwrap_or(true)));
            }
            if let Some(fragment) = descriptor.fragment.as_mut() {
                for target in fragment.targets.iter_mut().flatten() {
                    target.blend = Some(crate::render::state::FadeMode::blend());
                }
            }
        } else if key.bind_group_data.alpha_tested && descriptor.multisample.count > 1 {
            apply_foliage_alpha_to_coverage(descriptor);
        } else {
            apply_prepass_early_z(descriptor, key.mesh_key);
        }
        Ok(())
    }
}

/// Enables hardware Alpha-to-Coverage (A2C) for alpha-tested foliage when MSAA is active (`sample_count > 1`).
///
/// - On the MSAA depth prepass (`PREPASS_PIPELINE`, 0 color targets): tightens discard to the solid leaf interior
///   (`FOLIAGE_A2C_PREPASS`) so GTAO/SunShafts/Hi-Z see opaque leaf cores while leaving the 1-px edge fringe clear.
/// - On the MSAA main pass (with color target 0): enables `alpha_to_coverage_enabled` and `FOLIAGE_A2C`, turning
///   4× MSAA into smooth 5-level subpixel coverage across leaf, frond, and grass edges with zero extra passes.
/// - Shadow maps always run at `sample_count == 1`, so they keep the standard binary cutout threshold.
fn apply_foliage_alpha_to_coverage(descriptor: &mut RenderPipelineDescriptor) {
    let is_prepass = descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
    if is_prepass {
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment
                .shader_defs
                .push(ShaderDefVal::Bool("FOLIAGE_A2C_PREPASS".into(), true));
        }
        return;
    }
    let has_color_target = descriptor
        .fragment
        .as_ref()
        .is_some_and(|fragment| fragment.targets.iter().any(Option::is_some));
    if !has_color_target {
        return;
    }
    descriptor.multisample.alpha_to_coverage_enabled = true;
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment
            .shader_defs
            .push(ShaderDefVal::Bool("FOLIAGE_A2C".into(), true));
    }
}

/// When the main pass runs with a depth prepass (`DEPTH_PREPASS`), non-faded `DaoTree` meshes have already run
/// `tree_prepass_discard` with the identical invariant vertex shader in the prepass. Comparing `Equal` without depth
/// writes and eliding `discard` via `PREPASS_ALPHA_TESTED` restores hardware Early-Z / TBDR HSR across dense foliage.
fn apply_prepass_early_z(descriptor: &mut RenderPipelineDescriptor, mesh_key: MeshPipelineKey) {
    if !mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS) {
        return;
    }
    let is_prepass = descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
    if is_prepass {
        return;
    }
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_compare = Some(CompareFunction::Equal);
        depth.depth_write_enabled = Some(false);
    }
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment
            .shader_defs
            .push(ShaderDefVal::Bool("PREPASS_ALPHA_TESTED".into(), true));
    }
}

/// What [`DaoTree`]'s pipeline is keyed by: whether its part is seen from both sides, leaf mesh layout, faded state,
/// and alpha-tested cutout status.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct DaoTreeKey {
    two_sided: bool,
    leaf_mesh: bool,
    faded: bool,
    alpha_tested: bool,
}

impl From<&DaoTree> for DaoTreeKey {
    fn from(material: &DaoTree) -> Self {
        let is_billboard = material.params.variant.x == TreePart::Billboard as u8 as f32;
        Self {
            two_sided: material.params.variant.x != TreePart::Branch as u8 as f32,
            leaf_mesh: material.params.variant.x == TreePart::LeafMesh as u8 as f32,
            faded: material.params.variant.w < 1.0,
            alpha_tested: material.params.variant.y > 0.0 || (is_billboard && material.params.variant.z > 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DaoTree, DaoTreeKey, DaoTreeParams, TreePart};
    use crate::render::frame_space::srgb_to_linear_rgb;
    use crate::render::material::scene_fog::FogScene;
    use bevy::prelude::*;

    #[test]
    fn tree_uniform_decodes_the_tint_and_preserves_frame_space_lighting() {
        let tint = Vec4::new(0.5, 0.25, 2.0, -0.0);
        let rgb = srgb_to_linear_rgb(tint.truncate());
        let tree = DaoTree {
            params: DaoTreeParams {
                color_multiplier: tint,
                sun_color: rgb.extend(1.0),
                fog_scene: FogScene::Level.uniform(),
                ..default()
            },
            ..default()
        };
        let uniforms = DaoTreeParams::from(&tree);
        assert_eq!(
            uniforms.color_multiplier.to_array().map(f32::to_bits),
            rgb.extend(tint.w).to_array().map(f32::to_bits)
        );
        assert_eq!(uniforms.sun_color, tree.params.sun_color);
        assert_eq!(uniforms.fog_scene, tree.params.fog_scene);
    }

    /// A material of `part` drawn at g_fAlphaMultiplier `alpha_multiplier`.
    fn tree(part: TreePart, alpha_multiplier: f32) -> DaoTree {
        let mut material = DaoTree::default();
        material.params.variant.x = part as u8 as f32;
        material.params.variant.w = alpha_multiplier;
        material
    }

    const FOUR: [TreePart; 4] = [TreePart::Branch, TreePart::Frond, TreePart::Leaf, TreePart::LeafMesh];

    /// CreateMaterials (0x0052D870) gives all four materials the same mode-2 override: in the faded draw each part,
    /// the branch too, is blended and its pipeline keyed as faded.
    #[test]
    fn create_materials_0x0052d870_all_four_materials_take_the_same_override() {
        for part in FOUR {
            let faded = tree(part, 0.5);
            assert!(DaoTreeKey::from(&faded).faded, "{part:?}");
            assert!(matches!(faded.alpha_mode(), AlphaMode::Blend), "{part:?}");
        }
    }

    /// Outside the faded draw the override is off: the branch is opaque and not keyed as faded, the fronds and leaves
    /// cut by their alpha test, none blended.
    #[test]
    fn create_materials_0x0052d870_outside_the_faded_draw_each_part_has_its_own_state() {
        for part in FOUR {
            let own = tree(part, 1.0);
            assert!(!DaoTreeKey::from(&own).faded, "{part:?}");
            assert!(!matches!(own.alpha_mode(), AlphaMode::Blend), "{part:?}");
        }
        assert!(matches!(tree(TreePart::Branch, 1.0).alpha_mode(), AlphaMode::Opaque));
    }

    /// The override changes the blend and the depth write, not the cull: a faded branch is still culled, a faded frond
    /// still two-sided.
    #[test]
    fn create_materials_0x0052d870_the_override_leaves_the_cull() {
        assert!(!DaoTreeKey::from(&tree(TreePart::Branch, 0.5)).two_sided);
        assert!(DaoTreeKey::from(&tree(TreePart::Frond, 0.5)).two_sided);
    }

    #[test]
    fn tree_prepass_is_enabled_and_routes_cutout_parts_to_alpha_mask() {
        use bevy::shader::ShaderRef;

        assert!(DaoTree::enable_prepass());
        assert!(matches!(
            DaoTree::prepass_vertex_shader(),
            ShaderRef::Path(path) if path.path().ends_with("dao_tree.wesl")
        ));
        assert!(matches!(
            DaoTree::prepass_fragment_shader(),
            ShaderRef::Path(path) if path.path().ends_with("dao_tree.wesl")
        ));

        assert_eq!(tree(TreePart::Branch, 1.0).alpha_mode(), AlphaMode::Opaque);

        for part in [TreePart::Frond, TreePart::Leaf, TreePart::LeafMesh] {
            let mut m = tree(part, 1.0);
            m.params.variant.y = 84.0 / 255.0;
            assert_eq!(m.alpha_mode(), AlphaMode::Mask(84.0 / 255.0), "{part:?}");
        }

        let mut billboard = tree(TreePart::Billboard, 1.0);
        billboard.params.variant.z = 84.0 / 255.0;
        assert_eq!(billboard.alpha_mode(), AlphaMode::Mask(84.0 / 255.0));
    }

    #[test]
    fn tree_instances_decodes_tints_unpacks_wind_deduplicates_and_uploads_cleanly() {
        use super::{TREE_INSTANCES, TreeInstance, TreeInstances, sync_tree_instances};
        use bevy::render::storage::ShaderBuffer;

        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<ShaderBuffer>()
            .init_resource::<TreeInstances>()
            .add_systems(PostUpdate, sync_tree_instances);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<ShaderBuffer>>>()
            .clear();

        let tint = Vec4::new(0.5, 0.25, 0.75, 0.8);
        let wind_packed = (3u32 << 16) | (5u32 << 19);
        let leaf_scalars = [0.4f32, 1.5f32];
        let (tag_a, tag_b, tag_c) = {
            let mut instances = app.world_mut().resource_mut::<TreeInstances>();
            let a = instances.add(tint, wind_packed, leaf_scalars);
            let b = instances.add(tint, wind_packed, leaf_scalars);
            let c = instances.add(Vec4::new(0.2, 0.3, 0.4, 1.0), wind_packed, leaf_scalars);
            (a, b, c)
        };
        assert_eq!(tag_a, 1 << 16);
        assert_eq!(
            tag_b, tag_a,
            "identical (tint, wind, leaf_scalars) tuples reuse one row"
        );
        assert_eq!(tag_c, 2 << 16);

        // In-place upload within initial 64-row capacity emits no AssetEvent::Modified.
        app.update();
        let modified = app
            .world()
            .resource::<Messages<AssetEvent<ShaderBuffer>>>()
            .iter_current_update_messages()
            .filter(|e| matches!(e, AssetEvent::Modified { id } if *id == TREE_INSTANCES.id()))
            .count();
        assert_eq!(modified, 0);

        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let raw = buffers.get(&TREE_INSTANCES).unwrap().cast_slice::<u8>().unwrap();
        let row1 = &raw[TreeInstance::BYTES..2 * TreeInstance::BYTES];
        let expected_rgb = srgb_to_linear_rgb(tint.truncate());
        let actual_color: Vec<f32> = row1[..16]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_ne_bytes(*c))
            .collect();
        assert_eq!(actual_color, vec![expected_rgb.x, expected_rgb.y, expected_rgb.z, 0.8]);
        let actual_wind: Vec<u32> = row1[16..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_ne_bytes(*c))
            .collect();
        assert_eq!(
            actual_wind,
            vec![3, 5, leaf_scalars[0].to_bits(), leaf_scalars[1].to_bits()]
        );

        // Growing past 64 rows resizes the ShaderBuffer and emits AssetEvent::Modified.
        {
            let mut instances = app.world_mut().resource_mut::<TreeInstances>();
            for i in 0..80u32 {
                instances.add(Vec4::new(i as f32 * 0.01, 0.5, 0.5, 1.0), 0, [0.0, 0.0]);
            }
        }
        app.update();
        let resized = app
            .world()
            .resource::<Messages<AssetEvent<ShaderBuffer>>>()
            .iter_current_update_messages()
            .any(|e| matches!(e, AssetEvent::Modified { id } if *id == TREE_INSTANCES.id()));
        assert!(resized, "growth beyond initial capacity must notify RenderApp");
    }

    #[test]
    fn prepass_early_z_enables_equal_depth_and_elides_discard_only_on_main_pass_with_depth_prepass() {
        use super::apply_prepass_early_z;
        use bevy::pbr::MeshPipelineKey;
        use bevy::render::render_resource::{
            CompareFunction, DepthBiasState, DepthStencilState, FragmentState, MultisampleState, PrimitiveState,
            RenderPipelineDescriptor, StencilState, TextureFormat, VertexState,
        };
        use bevy::shader::{Shader, ShaderDefVal};

        let make_desc = |prepass: bool| {
            let mut vertex_defs = Vec::new();
            if prepass {
                vertex_defs.push(ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true));
            }
            RenderPipelineDescriptor {
                label: None,
                layout: Vec::new(),
                immediate_size: 0,
                vertex: VertexState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: vertex_defs,
                    entry_point: None,
                    buffers: Vec::new(),
                    constants: default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: Some(DepthStencilState {
                    format: TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::GreaterEqual),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState::default(),
                fragment: Some(FragmentState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: Vec::new(),
                    entry_point: None,
                    targets: Vec::new(),
                    constants: default(),
                }),
                zero_initialize_workgroup_memory: false,
            }
        };

        // Main pass with DEPTH_PREPASS gets CompareFunction::Equal, no depth write, and PREPASS_ALPHA_TESTED.
        let mut main_prepass = make_desc(false);
        apply_prepass_early_z(&mut main_prepass, MeshPipelineKey::DEPTH_PREPASS);
        let ds = main_prepass.depth_stencil.as_ref().unwrap();
        assert_eq!(ds.depth_compare, Some(CompareFunction::Equal));
        assert_eq!(ds.depth_write_enabled, Some(false));
        assert!(
            main_prepass
                .fragment
                .as_ref()
                .unwrap()
                .shader_defs
                .iter()
                .any(|d| matches!(d, ShaderDefVal::Bool(name, true) if name == "PREPASS_ALPHA_TESTED"))
        );

        // Prepass pipeline itself must remain unchanged (keeps depth writes and alpha-test discard).
        let mut prepass_pipe = make_desc(true);
        apply_prepass_early_z(&mut prepass_pipe, MeshPipelineKey::DEPTH_PREPASS);
        let ds = prepass_pipe.depth_stencil.as_ref().unwrap();
        assert_eq!(ds.depth_compare, Some(CompareFunction::GreaterEqual));
        assert_eq!(ds.depth_write_enabled, Some(true));
        assert!(prepass_pipe.fragment.as_ref().unwrap().shader_defs.is_empty());

        // Camera without DEPTH_PREPASS remains unchanged.
        let mut no_prepass = make_desc(false);
        apply_prepass_early_z(&mut no_prepass, MeshPipelineKey::empty());
        let ds = no_prepass.depth_stencil.as_ref().unwrap();
        assert_eq!(ds.depth_compare, Some(CompareFunction::GreaterEqual));
        assert_eq!(ds.depth_write_enabled, Some(true));
        assert!(no_prepass.fragment.as_ref().unwrap().shader_defs.is_empty());
    }

    #[test]
    fn foliage_alpha_to_coverage_sets_a2c_on_msaa_main_pass_and_tight_prepass_only() {
        use super::apply_foliage_alpha_to_coverage;
        use bevy::render::render_resource::{
            ColorTargetState, ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, FragmentState,
            MultisampleState, PrimitiveState, RenderPipelineDescriptor, StencilState, TextureFormat, VertexState,
        };
        use bevy::shader::{Shader, ShaderDefVal};

        let make_msaa_desc = |prepass: bool, with_color: bool| {
            let vertex_defs = if prepass {
                vec![ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true)]
            } else {
                Vec::new()
            };
            let targets = if with_color {
                vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })]
            } else {
                Vec::new()
            };
            RenderPipelineDescriptor {
                label: None,
                layout: Vec::new(),
                immediate_size: 0,
                vertex: VertexState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: vertex_defs,
                    entry_point: None,
                    buffers: Vec::new(),
                    constants: default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: Some(DepthStencilState {
                    format: TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::GreaterEqual),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState { count: 4, ..default() },
                fragment: Some(FragmentState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: Vec::new(),
                    entry_point: None,
                    targets,
                    constants: default(),
                }),
                zero_initialize_workgroup_memory: false,
            }
        };

        let mut main_msaa = make_msaa_desc(false, true);
        apply_foliage_alpha_to_coverage(&mut main_msaa);
        assert!(main_msaa.multisample.alpha_to_coverage_enabled);
        assert!(
            main_msaa
                .fragment
                .as_ref()
                .unwrap()
                .shader_defs
                .iter()
                .any(|d| matches!(d, ShaderDefVal::Bool(name, true) if name == "FOLIAGE_A2C"))
        );

        let mut prepass_msaa = make_msaa_desc(true, false);
        apply_foliage_alpha_to_coverage(&mut prepass_msaa);
        assert!(
            !prepass_msaa.multisample.alpha_to_coverage_enabled,
            "depth-only prepass must never enable alpha_to_coverage without color targets"
        );
        assert!(
            prepass_msaa
                .fragment
                .as_ref()
                .unwrap()
                .shader_defs
                .iter()
                .any(|d| matches!(d, ShaderDefVal::Bool(name, true) if name == "FOLIAGE_A2C_PREPASS"))
        );
    }
}
