//! static.mat's family: [`DaoStatic`], its uniform block and the per-draw instance rows.

use crate::render::state::Draw;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParamItem;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, BufferId, ShaderType,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::shader::ShaderRef;
use std::ops::Range;

/// A point light given to an object (g_vLightParams).
#[derive(Clone, Copy, Debug, Default)]
pub struct PointLight {
    /// In Bevy's world space.
    pub position: Vec3,
    pub reach: f32,
    pub colour: Vec3,
}

/// CPU parameters of [`DaoStatic`], uploaded via [`DaoStaticUniform`] with precomputed `tint_factors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DaoStaticParams {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub tint: Vec4,
    pub falloff: Vec4,
    /// x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, z PBR mask active, w the PBR normal map's
    /// [`NormalLayout`](paragon_core::rendering::material_instance::NormalLayout) (g_vCameraPosition.w, the split
    /// blend, is read from the scene's fog row).
    pub misc: Vec4,
    /// x the game's [`StaticVariant`], y mml_fReliefAspect or [`authored_height`], z [`StaticModel`], w PBR mode (0 off,
    /// 1 baked, 2 native diffuse).
    pub variant: Vec4,
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// The pass state's alpha test (`state::AlphaTest::uniform`): x the function's code, y the reference over 255, z 1
    /// where there is one.
    pub alpha_test: Vec4,
}

/// What a surface with an authored height map has in the place of mml_fReliefAspect: the map's lowest and highest height,
/// packed a byte each into a number below 0, which no aspect is.
///
/// It needs no aspect, because the shader works out how the texture is stretched. The surface keeps its [`StaticVariant`],
/// because Prop1.psh and Static1.psh light differently.
pub fn authored_height(range: Vec2) -> f32 {
    let [low, high] = (range * 255.0).round().to_array();
    -(1.0 + low + 256.0 * high)
}

/// The GPU uniform block of [`DaoStatic`], laid out as `shaders/dao_static.wesl`'s `DaoStatic`.
/// Keeps authored `tint` for Static3 lerp and appends CPU-precomputed `tint_factors` so
/// `tint_divide` runs with zero shader `pow` calls.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoStaticUniform {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub tint: Vec4,
    pub falloff: Vec4,
    pub misc: Vec4,
    pub variant: Vec4,
    pub fog_scene: UVec4,
    pub alpha_test: Vec4,
    pub tint_factors: Vec4,
}

impl From<&DaoStaticParams> for DaoStaticUniform {
    fn from(params: &DaoStaticParams) -> Self {
        Self {
            ambient: params.ambient,
            sun_direction: params.sun_direction,
            sun_color: params.sun_color,
            tint: params.tint,
            falloff: params.falloff,
            misc: params.misc,
            variant: params.variant,
            fog_scene: params.fog_scene,
            alpha_test: params.alpha_test,
            tint_factors: crate::render::frame_space::tint_divide_factors(params.tint),
        }
    }
}

impl Default for DaoStaticParams {
    /// static.mat's defaults: the lightmap whole, no tint, falloff "0 0 1.5 1.5", opaque, a
    /// reflection multiplier of 1.
    fn default() -> Self {
        Self {
            ambient: Vec4::ZERO,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            tint: Vec4::ZERO,
            falloff: Vec4::new(0.0, 0.0, 1.5, 1.5),
            misc: Vec4::new(1.0, 1.0, 0.0, 0.0),
            variant: Vec4::ZERO,
            fog_scene: crate::render::material::scene_fog::FogScene::None.uniform(),
            alpha_test: Vec4::ZERO,
        }
    }
}

/// What the game sets per draw on a static mesh's material, apart from the material itself: the shader constants of the
/// object drawn, not of its material object (`MaterialObjectInstance::Render` takes the drawn node, +0xE4, DAOLib
/// SCENE.md section 7; the game-side parameter provider 0x004F8A10 reads the drawn object from it). A material here is
/// one per material object, lightmap atlas, ambient and probe cube, so that the meshes of one object batch; each mesh's
/// lightmap place, lamps, room probe's irradiance and per-instance glow/room darkness tint are a row of a storage
/// buffer, found by its `MeshTag` (`shaders/dao_static.wesl`'s `StaticInstance`). Dynamic effect lights live in the
/// shared [`DYNAMIC_LIGHTS`] buffer evaluated per-pixel across static meshes, terrain, and trees.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticInstance {
    /// mml_vLightmapOffsetAndScale: u and v offset, u and v scale.
    pub lightmap_offset_scale: Vec4,
    /// The room probe's irradiance: the red, green and blue matrices' rows (g_mLightParams).
    pub irradiance: [Vec4; 12],
    /// Offset, count, moving Object selector, and number of static lamps for a moving Object.
    pub light_slice: UVec4,
    /// Per-instance glow RGB + room/placeable darkness alpha, composed with authored `material.tint`.
    pub tint: Vec4,
}

impl Default for StaticInstance {
    fn default() -> Self {
        Self {
            lightmap_offset_scale: Vec4::new(0.0, 0.0, 1.0, 1.0),
            irradiance: [Vec4::ZERO; 12],
            light_slice: UVec4::ZERO,
            tint: Vec4::ZERO,
        }
    }
}

impl StaticInstance {
    const BYTES: usize = 240;
    const LIGHT_SLICE_OFFSET: usize = 208;
    const TINT_OFFSET: usize = 224;

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        let (vectors, rest) = bytes.split_at_mut(Self::LIGHT_SLICE_OFFSET);
        for (field, vector) in vectors
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip(std::iter::once(self.lightmap_offset_scale).chain(self.irradiance))
        {
            field.copy_from_slice(&vec4_bytes(vector));
        }
        let (slice, tint) = rest.split_at_mut(16);
        for (dst, value) in slice.as_chunks_mut::<4>().0.iter_mut().zip(self.light_slice.to_array()) {
            dst.copy_from_slice(&value.to_ne_bytes());
        }
        tint.copy_from_slice(&vec4_bytes(crate::render::frame_space::tint_divide_factors(self.tint)));
        bytes
    }
}

/// The shared GPU representation of a point light.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLight {
    pub pos_reach: Vec4,
    pub color: Vec4,
}

impl From<PointLight> for SceneLight {
    fn from(light: PointLight) -> Self {
        Self {
            pos_reach: light.position.extend(light.reach),
            color: light.colour.extend(0.0),
        }
    }
}

impl SceneLight {
    const BYTES: usize = 32;

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        bytes[..16].copy_from_slice(&vec4_bytes(self.pos_reach));
        bytes[16..].copy_from_slice(&vec4_bytes(self.color));
        bytes
    }
}

fn vec4_bytes(value: Vec4) -> [u8; 16] {
    let mut bytes = [0; 16];
    for (dst, component) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(value.to_array()) {
        dst.copy_from_slice(&component.to_ne_bytes());
    }
    bytes
}

/// One row per static mesh, addressed by its mesh tag.
pub const STATIC_INSTANCES: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("6c1d6d0a-2f5e-4d5b-9d0b-3a2d5c1e7f10");
/// The scene's point lights, shared by every static mesh.
pub const SCENE_LIGHTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("8b384e5e-be17-4fc0-88a2-5e3bea303748");
/// The flat list of indices into the scene light buffer.
pub const STATIC_LIGHT_INDICES: Handle<ShaderBuffer> =
    bevy::asset::uuid_handle!("a61d239f-0810-4450-9a1a-cc9aa27e1041");
/// All active dynamic point lights (spells, flaming weapons, VFX), shared by static meshes, terrain, and trees.
pub const DYNAMIC_LIGHTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("d4f6a218-9c3b-4e7a-8b12-5f3c8e901a4d");

/// Keep a stable GPU buffer size between power-of-two growth steps.
struct StorageRows<const STRIDE: usize> {
    bytes: Vec<u8>,
    len: u32,
    dirty: bool,
}

impl<const STRIDE: usize> StorageRows<STRIDE> {
    fn new(min_rows: usize) -> Self {
        Self {
            bytes: vec![0; min_rows * STRIDE],
            len: 0,
            dirty: true,
        }
    }

    fn append(&mut self, rows: impl ExactSizeIterator<Item = [u8; STRIDE]>) -> u32 {
        let start = self.len;
        let count = u32::try_from(rows.len()).expect("storage row count fits u32");
        if count == 0 {
            return start;
        }
        self.len = start.checked_add(count).expect("storage row offset fits u32");
        let needed = (self.len as usize).next_power_of_two() * STRIDE;
        if self.bytes.len() < needed {
            self.bytes.resize(needed, 0);
        }
        let occupied = &mut self.bytes[start as usize * STRIDE..self.len as usize * STRIDE];
        for (dst, row) in occupied.as_chunks_mut::<STRIDE>().0.iter_mut().zip(rows) {
            dst.copy_from_slice(&row);
        }
        self.dirty = true;
        start
    }

    fn write_at(&mut self, start: u32, rows: impl ExactSizeIterator<Item = [u8; STRIDE]>) {
        let count = u32::try_from(rows.len()).expect("storage row count fits u32");
        if count == 0 {
            return;
        }
        let end = start.checked_add(count).expect("storage row offset fits u32");
        assert!(end <= self.len, "storage row write out of range");
        let dst = &mut self.bytes[start as usize * STRIDE..end as usize * STRIDE];
        for (slot, row) in dst.as_chunks_mut::<STRIDE>().0.iter_mut().zip(rows) {
            slot.copy_from_slice(&row);
        }
        self.dirty = true;
    }

    fn reset(&mut self, min_rows: usize) {
        self.bytes.resize(min_rows * STRIDE, 0);
        self.bytes.fill(0);
        self.len = 0;
        self.dirty = true;
    }

    fn upload(&mut self, buffers: &mut Assets<ShaderBuffer>, handle: &Handle<ShaderBuffer>) {
        if !self.dirty {
            return;
        }
        if let Some(mut existing) = buffers.get_mut(handle.id()) {
            existing.clear();
            existing.extend_from_slice(&self.bytes);
        } else if let Err(e) = buffers.insert(
            handle.id(),
            ShaderBuffer::new(self.bytes.clone(), RenderAssetUsages::default()),
        ) {
            error!("static lighting buffer {}: {e}", handle.id());
            return;
        }
        self.dirty = false;
    }

    fn upload_changed(
        &mut self,
        updates: &mut RowUpdates,
        buffers: &mut Assets<ShaderBuffer>,
        handle: &Handle<ShaderBuffer>,
    ) {
        // Bevy clones tracked assets on extraction. Keep same-size recovery data current in place
        // and write directly to the prepared GPU buffer during ExtractSchedule.
        if let Some(existing) = buffers.get_mut_untracked(handle.id())
            && existing.buffer_size() == self.bytes.len() as u64
        {
            let range = updates.dirty_range.take().unwrap_or(0..self.bytes.len());
            if let Some(dst) = existing.cast_slice_mut::<u8>()
                && dst.len() == self.bytes.len()
            {
                dst[range.clone()].copy_from_slice(&self.bytes[range.clone()]);
            } else {
                existing.clear();
                existing.extend_from_slice(&self.bytes);
            }
            updates.last_upload = Some(range);
            self.dirty = false;
        } else {
            self.upload(buffers, handle);
            if self.dirty {
                return;
            }
            updates.dirty_range = None;
            updates.last_upload = None;
        }
        updates.revision = updates.revision.wrapping_add(1);
    }

    fn upload_range(
        &self,
        updates: &RowUpdates,
        id: BufferId,
        size: u64,
        last: Option<(BufferId, u64)>,
    ) -> Option<Range<usize>> {
        if last == Some((id, updates.revision)) || size != self.bytes.len() as u64 {
            return None;
        }
        if let Some((last_id, revision)) = last
            && last_id == id
            && revision.wrapping_add(1) == updates.revision
            && let Some(range) = &updates.last_upload
        {
            return Some(range.clone());
        }
        Some(0..self.len as usize * STRIDE)
    }

    fn write_changed(
        &self,
        updates: &RowUpdates,
        gpu: &GpuShaderBuffer,
        queue: &RenderQueue,
        last: &mut Option<(BufferId, u64)>,
    ) {
        let id = gpu.buffer.id();
        if let Some(range) = self.upload_range(updates, id, gpu.buffer.size(), *last) {
            if !range.is_empty() {
                queue.write_buffer(&gpu.buffer, range.start as u64, &self.bytes[range]);
            }
            *last = Some((id, updates.revision));
        }
    }
}

struct RowUpdates {
    dirty_range: Option<Range<usize>>,
    last_upload: Option<Range<usize>>,
    revision: u64,
}

impl RowUpdates {
    fn new(row_bytes: usize) -> Self {
        Self {
            dirty_range: Some(0..row_bytes),
            last_upload: None,
            revision: 0,
        }
    }

    fn mark_dirty(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.dirty_range = Some(match self.dirty_range.take() {
            Some(existing) => existing.start.min(range.start)..existing.end.max(range.end),
            None => range,
        });
    }
}

#[derive(Resource)]
pub struct SceneLights {
    rows: StorageRows<{ SceneLight::BYTES }>,
    updates: RowUpdates,
    generation: u64,
}

impl Default for SceneLights {
    fn default() -> Self {
        Self {
            rows: StorageRows::new(1),
            updates: RowUpdates::new(SceneLight::BYTES),
            generation: 0,
        }
    }
}

impl SceneLights {
    /// Appends a scene's lamps in their source order and returns the first GPU index.
    pub fn append(&mut self, lights: impl ExactSizeIterator<Item = PointLight>) -> u32 {
        let start = self.rows.append(lights.map(|light| SceneLight::from(light).to_bytes()));
        if self.rows.len > start {
            self.updates
                .mark_dirty(start as usize * SceneLight::BYTES..self.rows.len as usize * SceneLight::BYTES);
        }
        start
    }

    fn write_at(&mut self, start: u32, lights: impl ExactSizeIterator<Item = PointLight>) {
        let count = u32::try_from(lights.len()).expect("scene light count fits u32");
        if count == 0 {
            return;
        }
        self.rows
            .write_at(start, lights.map(|light| SceneLight::from(light).to_bytes()));
        self.updates
            .mark_dirty(start as usize * SceneLight::BYTES..(start + count) as usize * SceneLight::BYTES);
    }

    pub fn set_color(&mut self, index: u32, color: Vec4) {
        assert!(index < self.rows.len, "scene light index out of range");
        let offset = index as usize * SceneLight::BYTES + 16;
        let dst = &mut self.rows.bytes[offset..offset + 16];
        let bytes = vec4_bytes(color);
        if dst != bytes {
            dst.copy_from_slice(&bytes);
            self.rows.dirty = true;
            self.updates.mark_dirty(offset..offset + 16);
        }
    }

    pub fn reset(&mut self) {
        self.rows.reset(1);
        self.updates.dirty_range = Some(0..self.rows.bytes.len());
        self.generation = self.generation.wrapping_add(1);
    }
}

const MIN_INSTANCE_ROWS: usize = 64;

#[derive(Clone, Copy, Default)]
struct SlotLightAlloc {
    indices: Option<(u32, u32)>,
    scene_lights: Option<(u32, u32, u64)>,
}

fn take_fitting_range(free: &mut Vec<(u32, u32)>, count: u32) -> Option<(u32, u32)> {
    let best = free
        .iter()
        .enumerate()
        .filter(|&(_, &(_, cap))| cap >= count)
        .min_by_key(|&(_, &(_, cap))| cap)
        .map(|(index, _)| index)?;
    Some(free.swap_remove(best))
}

/// Static draw rows and their slices of the shared light index buffer.
#[derive(Resource)]
pub struct StaticInstances {
    rows: StorageRows<{ StaticInstance::BYTES }>,
    indices: StorageRows<4>,
    rebound_indices: HashMap<Vec<u32>, u32>,
    free_slots: Vec<u32>,
    slot_allocs: Vec<SlotLightAlloc>,
    free_index_ranges: Vec<(u32, u32)>,
    free_scene_ranges: Vec<(u32, u32)>,
    scene_generation: u64,
    live_entities: HashMap<Entity, u32>,
    updates: RowUpdates,
}

impl Default for StaticInstances {
    fn default() -> Self {
        let mut instances = Self {
            rows: StorageRows::new(MIN_INSTANCE_ROWS),
            indices: StorageRows::new(1),
            rebound_indices: default(),
            free_slots: Vec::new(),
            slot_allocs: Vec::new(),
            free_index_ranges: Vec::new(),
            free_scene_ranges: Vec::new(),
            scene_generation: 0,
            live_entities: HashMap::default(),
            updates: RowUpdates::new(StaticInstance::BYTES),
        };
        instances.add_indexed(StaticInstance::default(), std::iter::empty());
        instances
    }
}

impl StaticInstances {
    /// Gives a mesh a draw row referencing existing scene lights, returning its mesh tag.
    pub fn add_indexed(
        &mut self,
        row: StaticInstance,
        light_indices: impl IntoIterator<Item = u32, IntoIter: ExactSizeIterator>,
    ) -> u32 {
        self.add_indexed_inner(row, light_indices, None)
    }

    fn add_indexed_inner(
        &mut self,
        mut row: StaticInstance,
        light_indices: impl IntoIterator<Item = u32, IntoIter: ExactSizeIterator>,
        scene_alloc: Option<(u32, u32, u64)>,
    ) -> u32 {
        let light_indices = light_indices.into_iter();
        let count = u32::try_from(light_indices.len()).expect("light slice count fits u32");
        let (offset, index_alloc) = if count == 0 {
            (self.indices.len, None)
        } else if let Some((reused_offset, cap)) = take_fitting_range(&mut self.free_index_ranges, count) {
            self.indices
                .write_at(reused_offset, light_indices.map(u32::to_ne_bytes));
            (reused_offset, Some((reused_offset, cap)))
        } else {
            let appended = self.indices.append(light_indices.map(u32::to_ne_bytes));
            (appended, Some((appended, count)))
        };
        row.light_slice = UVec4::new(offset, count, 0, 0);
        let bytes = row.to_bytes();
        let alloc = SlotLightAlloc {
            indices: index_alloc,
            scene_lights: scene_alloc,
        };
        let tag = if let Some(reused) = self.free_slots.pop() {
            let start = reused as usize * StaticInstance::BYTES;
            self.rows.bytes[start..start + StaticInstance::BYTES].copy_from_slice(&bytes);
            self.rows.dirty = true;
            self.slot_allocs[reused as usize] = alloc;
            reused
        } else {
            let tag = self.rows.append(std::iter::once(bytes));
            self.slot_allocs.push(alloc);
            tag
        };
        let start = tag as usize * StaticInstance::BYTES;
        self.updates.mark_dirty(start..start + StaticInstance::BYTES);
        tag
    }

    /// Tracks which entity currently owns a `StaticInstance` slot so its row can be reclaimed on despawn or rebind.
    fn track_entity(&mut self, entity: Entity, tag: Option<u32>) {
        match tag.filter(|&t| t != 0) {
            Some(tag) => {
                if let Some(prev) = self.live_entities.insert(entity, tag)
                    && prev != tag
                {
                    self.free_slot(prev);
                }
            }
            None => {
                self.release_entity(entity);
            }
        }
    }

    fn release_entity(&mut self, entity: Entity) {
        if let Some(tag) = self.live_entities.remove(&entity) {
            self.free_slot(tag);
        }
    }

    fn free_slot(&mut self, tag: u32) {
        if tag != 0 && tag < self.rows.len {
            if let Some(alloc) = self.slot_allocs.get_mut(tag as usize) {
                if let Some(range) = alloc.indices.take() {
                    self.free_index_ranges.push(range);
                }
                if let Some((offset, cap, generation)) = alloc.scene_lights.take()
                    && generation == self.scene_generation
                {
                    self.free_scene_ranges.push((offset, cap));
                }
            }
            self.free_slots.push(tag);
        }
    }

    /// Gives a mesh its own lights, reusing a freed range in `scene_lights` when one fits or appending otherwise.
    pub fn add(&mut self, row: StaticInstance, lights: &[PointLight], scene_lights: &mut SceneLights) -> u32 {
        let count = u32::try_from(lights.len()).expect("scene light count fits u32");
        if self.scene_generation != scene_lights.generation {
            self.free_scene_ranges.clear();
            self.scene_generation = scene_lights.generation;
        }
        if count == 0 {
            let end = scene_lights.rows.len;
            return self.add_indexed_inner(row, end..end, None);
        }
        let (start, cap) = if let Some((offset, cap)) = take_fitting_range(&mut self.free_scene_ranges, count)
            && offset.saturating_add(cap) <= scene_lights.rows.len
        {
            scene_lights.write_at(offset, lights.iter().copied());
            (offset, cap)
        } else {
            let offset = scene_lights.append(lights.iter().copied());
            (offset, count)
        };
        self.add_indexed_inner(row, start..start + count, Some((start, cap, scene_lights.generation)))
    }

    /// Replace a room mesh's lamp slice without moving its lightmap or probe row. Meshes
    /// choosing the same lamps (including on a later option change) share the index slice.
    pub(crate) fn set_level_lamps(&mut self, tag: u32, indices: Vec<u32>) {
        if let Some(alloc) = self.slot_allocs.get_mut(tag as usize)
            && let Some(range) = alloc.indices.take()
        {
            self.free_index_ranges.push(range);
        }
        let count = indices.len() as u32;
        let offset = *self
            .rebound_indices
            .entry(indices)
            .or_insert_with_key(|lamps| self.indices.append(lamps.iter().map(|i| i.to_ne_bytes())));
        let start = tag as usize * StaticInstance::BYTES + StaticInstance::LIGHT_SLICE_OFFSET;
        let range = start..start + 8;
        self.rows.bytes[start..start + 4].copy_from_slice(&offset.to_ne_bytes());
        self.rows.bytes[start + 4..range.end].copy_from_slice(&count.to_ne_bytes());
        self.rows.dirty = true;
        self.updates.mark_dirty(range);
    }

    /// Give this draw the lamps and probe selected for its moving Object, preserving lightmap and per-instance tint.
    pub(crate) fn set_object_lighting(
        &mut self,
        tag: u32,
        (offset, count): (u32, u32),
        static_count: u32,
        irradiance: &[Vec4; 12],
    ) {
        let start = tag as usize * StaticInstance::BYTES + 16;
        let payload = StaticInstance {
            irradiance: *irradiance,
            light_slice: UVec4::new(offset, count, 1, static_count),
            ..default()
        }
        .to_bytes();
        let range = start..tag as usize * StaticInstance::BYTES + StaticInstance::TINT_OFFSET;
        let bytes = &mut self.rows.bytes[range.clone()];
        if bytes != &payload[16..StaticInstance::TINT_OFFSET] {
            bytes.copy_from_slice(&payload[16..StaticInstance::TINT_OFFSET]);
            self.rows.dirty = true;
            self.updates.mark_dirty(range);
        }
    }

    /// Sets per-instance glow RGB (bytes `224..236`, uploaded as precomputed `tint_divide` factors) without
    /// cloning `DaoStatic` or touching room darkness alpha.
    pub(crate) fn set_tint_rgb(&mut self, tag: u32, rgb: Vec3) {
        if tag == 0 || tag >= self.rows.len {
            return;
        }
        let mut clamped = [rgb.x, rgb.y, rgb.z, 0.0];
        paragon_core::physics::object_node::set_tint_color(&mut clamped);
        let factors =
            crate::render::frame_space::tint_divide_rgb_factors(Vec3::new(clamped[0], clamped[1], clamped[2]));
        let start = tag as usize * StaticInstance::BYTES + StaticInstance::TINT_OFFSET;
        let mut bytes = [0u8; 12];
        for (dst, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(factors.to_array()) {
            *dst = v.to_ne_bytes();
        }
        let range = start..start + 12;
        if self.rows.bytes[range.clone()] != bytes {
            self.rows.bytes[range.clone()].copy_from_slice(&bytes);
            self.rows.dirty = true;
            self.updates.mark_dirty(range);
        }
    }

    /// Sets per-instance room/placeable darkness alpha (bytes `236..240`, uploaded as precomputed `tint_divide`
    /// alpha factor) without cloning `DaoStatic` or touching glow RGB.
    pub(crate) fn set_tint_alpha(&mut self, tag: u32, alpha: f32) {
        if tag == 0 || tag >= self.rows.len {
            return;
        }
        let mut clamped = [0.0, 0.0, 0.0, alpha];
        paragon_core::physics::object_node::set_tint_color(&mut clamped);
        let factor = crate::render::frame_space::tint_divide_alpha_factor(clamped[3]);
        let start = tag as usize * StaticInstance::BYTES + StaticInstance::TINT_OFFSET + 12;
        let bytes = factor.to_ne_bytes();
        let range = start..start + 4;
        if self.rows.bytes[range.clone()] != bytes {
            self.rows.bytes[range.clone()].copy_from_slice(&bytes);
            self.rows.dirty = true;
            self.updates.mark_dirty(range);
        }
    }

    #[cfg(test)]
    pub(crate) fn row_bytes(&self, tag: u32) -> &[u8] {
        let start = tag as usize * StaticInstance::BYTES;
        &self.rows.bytes[start..start + StaticInstance::BYTES]
    }

    /// Start a new level after the old level's meshes have been despawned.
    pub fn reset(&mut self) {
        self.rows.reset(MIN_INSTANCE_ROWS);
        self.indices.reset(1);
        self.rebound_indices.clear();
        self.free_slots.clear();
        self.slot_allocs.clear();
        self.free_index_ranges.clear();
        self.free_scene_ranges.clear();
        self.live_entities.clear();
        self.updates.dirty_range = Some(0..self.rows.bytes.len());
        self.add_indexed(StaticInstance::default(), std::iter::empty());
    }
}

/// Minimum capacity (number of `SceneLight` entries) in [`DynamicLights`] before growth.
/// Sized like `CharacterLights::INITIAL_LIGHT_ROWS` so per-frame `LightApplySet` updates stay
/// in-place without resizing `DYNAMIC_LIGHTS` after `AssetEventSystems`.
const MIN_DYNAMIC_LIGHTS: usize = 1024;
/// Byte offset of the `lights` array in the WGSL `DynamicLights` buffer (`count: vec4<u32>`).
const DYNAMIC_LIGHTS_HEADER: usize = 16;

/// The global dynamic lights used by the environment shaders, followed by the chosen lamp slices
/// of moving Objects drawn with static materials.
#[derive(Resource)]
pub struct DynamicLights {
    bytes: Vec<u8>,
    lights: Vec<SceneLight>,
    level_count: usize,
    dirty: bool,
    resized: bool,
    revision: u64,
}

impl Default for DynamicLights {
    fn default() -> Self {
        Self {
            bytes: vec![0; DYNAMIC_LIGHTS_HEADER + MIN_DYNAMIC_LIGHTS * SceneLight::BYTES],
            lights: Vec::new(),
            level_count: 0,
            dirty: true,
            resized: true,
            revision: 0,
        }
    }
}

impl DynamicLights {
    /// Replace the global dynamic lights, followed by the selected point lights of moving Objects.
    pub fn set(&mut self, level: &[SceneLight], figures: &[SceneLight]) {
        let (old_level, old_figures) = self.lights.split_at(self.level_count);
        if old_level == level && old_figures == figures {
            return;
        }
        self.lights.clear();
        self.lights.extend_from_slice(level);
        self.lights.extend_from_slice(figures);
        self.level_count = level.len();
        let slots = self.lights.len().max(MIN_DYNAMIC_LIGHTS).next_power_of_two();
        let needed = DYNAMIC_LIGHTS_HEADER + slots * SceneLight::BYTES;
        if self.bytes.len() < needed {
            self.bytes.resize(needed, 0);
            self.resized = true;
        }
        let count = u32::try_from(self.level_count).expect("dynamic light count fits u32");
        self.bytes[..4].copy_from_slice(&count.to_ne_bytes());
        self.bytes[4..DYNAMIC_LIGHTS_HEADER].fill(0);
        for (i, &light) in self.lights.iter().enumerate() {
            let start = DYNAMIC_LIGHTS_HEADER + i * SceneLight::BYTES;
            self.bytes[start..start + SceneLight::BYTES].copy_from_slice(&light.to_bytes());
        }
        self.dirty = true;
    }

    #[cfg(test)]
    pub(crate) fn lights(&self) -> &[SceneLight] {
        &self.lights
    }

    fn upload(&mut self, buffers: &mut Assets<ShaderBuffer>) {
        let written = DYNAMIC_LIGHTS_HEADER + self.lights.len() * SceneLight::BYTES;
        if !self.resized
            && let Some(existing) = buffers.get_mut_untracked(DYNAMIC_LIGHTS.id())
            && existing.buffer_size() == self.bytes.len() as u64
        {
            if let Some(dst) = existing.cast_slice_mut::<u8>()
                && dst.len() == self.bytes.len()
            {
                dst[..written].copy_from_slice(&self.bytes[..written]);
            } else {
                existing.clear();
                existing.extend_from_slice(&self.bytes);
            }
            self.dirty = false;
            self.revision = self.revision.wrapping_add(1);
            return;
        }
        if let Some(mut existing) = buffers.get_mut(DYNAMIC_LIGHTS.id()) {
            existing.clear();
            existing.extend_from_slice(&self.bytes);
        } else if let Err(e) = buffers.insert(
            DYNAMIC_LIGHTS.id(),
            ShaderBuffer::new(self.bytes.clone(), RenderAssetUsages::default()),
        ) {
            error!("dynamic lighting buffer {}: {e}", DYNAMIC_LIGHTS.id());
            return;
        }
        self.dirty = false;
        self.resized = false;
        self.revision = self.revision.wrapping_add(1);
    }
}

pub(super) fn reclaim_static_instances(
    mut instances: ResMut<StaticInstances>,
    changed: Query<
        (Entity, &crate::render::render_path::PathMaterials),
        Changed<crate::render::render_path::PathMaterials>,
    >,
    mut removed_tags: RemovedComponents<bevy::mesh::MeshTag>,
    mut removed_paths: RemovedComponents<crate::render::render_path::PathMaterials>,
) {
    if changed.is_empty() && removed_tags.is_empty() && removed_paths.is_empty() {
        return;
    }
    let instances = instances.bypass_change_detection();
    for (entity, materials) in &changed {
        instances.track_entity(entity, materials.instance);
    }
    for entity in removed_tags.read().chain(removed_paths.read()) {
        instances.release_entity(entity);
    }
}

pub(super) fn upload_static_lighting(
    mut instances: ResMut<StaticInstances>,
    mut scene_lights: ResMut<SceneLights>,
    mut dynamic_lights: ResMut<DynamicLights>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if instances.rows.dirty {
        let StaticInstances { rows, updates, .. } = &mut *instances;
        rows.upload_changed(updates, &mut buffers, &STATIC_INSTANCES);
    }
    if instances.indices.dirty {
        instances.indices.upload(&mut buffers, &STATIC_LIGHT_INDICES);
    }
    if scene_lights.rows.dirty {
        let SceneLights { rows, updates, .. } = &mut *scene_lights;
        rows.upload_changed(updates, &mut buffers, &SCENE_LIGHTS);
    }
    if dynamic_lights.dirty {
        dynamic_lights.upload(&mut buffers);
    }
}

/// Separate system identity for flushing same-frame `LightApplySet` updates after `AssetEventSystems`
/// without creating a `SystemTypeSet` ordering cycle with the pre-`AssetEventSystems` upload.
pub(super) fn flush_static_lighting_after_lights(
    instances: ResMut<StaticInstances>,
    scene_lights: ResMut<SceneLights>,
    dynamic_lights: ResMut<DynamicLights>,
    buffers: ResMut<Assets<ShaderBuffer>>,
) {
    upload_static_lighting(instances, scene_lights, dynamic_lights, buffers);
}

pub(super) fn write_static_instances(
    instances: Extract<Res<StaticInstances>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, u64)>>,
) {
    if let Some(gpu) = buffers.get(STATIC_INSTANCES.id()) {
        instances.rows.write_changed(&instances.updates, gpu, &queue, &mut last);
    }
}

pub(super) fn write_scene_lights(
    lights: Extract<Res<SceneLights>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, u64)>>,
) {
    if let Some(gpu) = buffers.get(SCENE_LIGHTS.id()) {
        lights.rows.write_changed(&lights.updates, gpu, &queue, &mut last);
    }
}

pub(super) fn write_dynamic_lights(
    lights: Extract<Res<DynamicLights>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, u64)>>,
) {
    let Some(gpu) = buffers.get(DYNAMIC_LIGHTS.id()) else {
        return;
    };
    let current = (gpu.buffer.id(), lights.revision);
    if *last != Some(current) && gpu.buffer.size() == lights.bytes.len() as u64 {
        let len = DYNAMIC_LIGHTS_HEADER + lights.lights.len() * SceneLight::BYTES;
        queue.write_buffer(&gpu.buffer, 0, &lights.bytes[..len]);
        *last = Some(current);
    }
}

// Keep the material's construction API and derive the bindings from the same field list.
macro_rules! static_material {
    ($($(#[$binding:meta])* $field:ident: $ty:ty),+ $(,)?) => {
        /// static.mat's "Default" semantic, Static1.vsh and Static1.psh and their variants.
        #[derive(Asset, TypePath, Clone, Debug)]
        pub struct DaoStatic {
            pub(crate) origin: Option<std::sync::Arc<crate::world::level::live_material::Origin<Self>>>,
            $(pub $field: $ty,)+
            pub state: Draw,
            pub order: f32,
            pub orders: crate::render::state::GroupOrders,
        }

        #[derive(AsBindGroup)]
        #[data(0, DaoStaticUniform, binding_array(10))]
        #[bindless(index_table(range(0..21)))]
        pub struct DaoStaticBindings {
            $($(#[$binding])* $field: $ty,)+
            #[storage(16, read_only, visibility(fragment), binding_array(16))]
            scene_lights: Handle<ShaderBuffer>,
            #[storage(17, read_only, visibility(fragment), binding_array(17))]
            light_indices: Handle<ShaderBuffer>,
            #[storage(18, read_only, visibility(fragment), binding_array(18))]
            dynamic_lights: Handle<ShaderBuffer>,
            #[storage(19, read_only, visibility(fragment), binding_array(19))]
            scene_fog: Handle<ShaderBuffer>,
        }

        impl bevy::render::render_resource::AsBindGroupShaderType<DaoStaticUniform> for DaoStaticBindings {
            fn as_bind_group_shader_type(
                &self,
                _images: &bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>,
            ) -> DaoStaticUniform {
                DaoStaticUniform::from(&self.params)
            }
        }

        impl AsBindGroup for DaoStatic {
            type Data = crate::render::material::FadeDrawKey;
            type Param = <DaoStaticBindings as AsBindGroup>::Param;

            fn label() -> &'static str {
                "DaoStatic"
            }

            fn bind_group_data(&self) -> crate::render::material::FadeDrawKey {
                crate::render::material::FadeDrawKey::new(
                    self.state,
                    self.order,
                    self.params.variant.w > 0.5 || self.params.misc.w > 0.5,
                    self.params.variant.y < 0.0,
                )
            }

            fn bindless_slot_count() -> Option<bevy::render::render_resource::BindlessSlabResourceLimit> {
                DaoStaticBindings::bindless_slot_count()
            }

            fn bindless_supported(render_device: &RenderDevice) -> bool {
                !super::bindless::force_individual(render_device)
                    && DaoStaticBindings::bindless_supported(render_device)
            }

            fn bindless_descriptor() -> Option<bevy::render::render_resource::BindlessDescriptor> {
                DaoStaticBindings::bindless_descriptor()
            }

            fn build_bind_group(
                &self,
                layout: &BindGroupLayout,
                render_device: &RenderDevice,
                param: &mut SystemParamItem<'_, '_, Self::Param>,
                force_no_bindless: bool,
                output: &mut BindGroupBuilder,
            ) -> Result<(), AsBindGroupError> {
                DaoStaticBindings {
                    $($field: self.$field.clone(),)+
                    scene_lights: SCENE_LIGHTS,
                    light_indices: STATIC_LIGHT_INDICES,
                    dynamic_lights: DYNAMIC_LIGHTS,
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
                DaoStaticBindings::bind_group_layout_entries(
                    render_device,
                    force_no_bindless || super::bindless::force_individual(render_device),
                )
            }
        }
    };
}

static_material! {
    params: DaoStaticParams,
    #[storage(15, read_only, visibility(fragment), binding_array(15))]
    instances: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    decal: Handle<Image>,
    /// Holds the native highlight for masked PBR props, whose lighting has no lightmap.
    #[texture(3)]
    #[sampler(4)]
    lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    normal_map: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    specular_mask: Handle<Image>,
    /// Holds the native highlight for masked PBR opaque scenery, which has no emissive contribution.
    #[texture(9)]
    #[sampler(10)]
    emissive_mask: Handle<Image>,
    #[texture(11, dimension = "cube")]
    #[sampler(12)]
    reflection: Handle<Image>,
    /// Also holds replacement base color on alpha and punch variants.
    #[texture(13)]
    #[sampler(14)]
    relief_map: Handle<Image>,
    #[texture(20)]
    pbr_mask: Handle<Image>,
}

draw_state!(DaoStatic);

impl DaoStatic {
    /// Returns the Bevy `AlphaMode` that routes this static pass through the right render phases:
    /// blended or non-depth-writing passes skip `DepthPrepass`; punch-through (`Static1_Punch` /
    /// `Prop1_Punch`) and alpha-tested passes use `AlphaMode::Mask` so the prepass runs
    /// `dao_static_prepass.wesl` and discards transparent pixels instead of writing solid quad depth.
    pub(crate) fn effective_alpha_mode(&self) -> AlphaMode {
        if self.state.blend.is_some() || !self.state.depth_write || self.state.color_write_mask == 0 {
            AlphaMode::Blend
        } else if self.state.alpha_test.is_some() || matches!(self.params.variant.x as u8, 2 | 6) {
            AlphaMode::Mask(0.3)
        } else {
            AlphaMode::Opaque
        }
    }
}

impl Material for DaoStatic {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_static.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_static_prepass.wesl".into()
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
mod static_instance_tests {
    use super::*;

    #[test]
    fn static_bindless_slots_match_in_both_passes() {
        fn slots(source: &str) -> Vec<&str> {
            let (_, fields) = source.split_once("struct DaoStaticBindings {").unwrap();
            let (fields, _) = fields.split_once("};").unwrap();
            fields
                .lines()
                .filter_map(|line| line.split_once(':').map(|(slot, _)| slot.trim()))
                .collect()
        }

        let main = slots(include_str!("../shaders/dao_static.wesl"));
        let prepass = slots(include_str!("../shaders/dao_static_prepass.wesl"));
        assert_eq!(main, prepass);
        assert_eq!(main.len(), 21);
        assert_eq!(main[20], "pbr_mask_texture");
    }

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn only_the_next_revision_of_the_same_allocation_is_incremental() {
        let mut rows = StorageRows::<4>::new(8);
        let id = BufferId::new();
        let mut updates = RowUpdates::new(4);
        assert_eq!(rows.upload_range(&updates, id, 32, None), Some(0..0));
        rows.append([[1; 4]; 3].into_iter());
        updates.revision = 7;
        updates.last_upload = Some(4..8);
        assert_eq!(rows.upload_range(&updates, id, 32, Some((id, 6))), Some(4..8));
        assert_eq!(rows.upload_range(&updates, id, 32, Some((id, 7))), None);
        assert_eq!(rows.upload_range(&updates, id, 12, Some((id, 6))), None);
        assert_eq!(rows.upload_range(&updates, id, 32, Some((id, 5))), Some(0..12));
        assert_eq!(
            rows.upload_range(&updates, BufferId::new(), 32, Some((id, 6))),
            Some(0..12)
        );
        updates.revision = 0;
        assert_eq!(rows.upload_range(&updates, id, 32, Some((id, u64::MAX))), Some(4..8));
    }

    #[test]
    fn reset_marks_the_entire_allocation_without_restarting_revisions() {
        let mut instances = StaticInstances::default();
        let mut lights = SceneLights::default();
        assert_eq!(instances.updates.dirty_range, Some(0..StaticInstance::BYTES));
        assert_eq!(lights.updates.dirty_range, Some(0..SceneLight::BYTES));
        let mut buffers = Assets::default();
        lights.append([PointLight::default(); 3].into_iter());
        lights
            .rows
            .upload_changed(&mut lights.updates, &mut buffers, &SCENE_LIGHTS);
        instances
            .rows
            .upload_changed(&mut instances.updates, &mut buffers, &STATIC_INSTANCES);
        lights.reset();
        instances.reset();
        assert_eq!(lights.rows.len, 0);
        assert_eq!(lights.updates.dirty_range, Some(0..SceneLight::BYTES));
        assert_eq!(instances.rows.len, 1);
        assert_eq!(
            instances.updates.dirty_range,
            Some(0..MIN_INSTANCE_ROWS * StaticInstance::BYTES)
        );
        assert_eq!((lights.updates.revision, instances.updates.revision), (1, 1));
    }

    #[test]
    fn rust_and_wgsl_storage_layouts_match() {
        use std::mem::{offset_of, size_of};

        let shader = include_str!("../shaders/dao_static.wesl");
        let (_, structs) = shader.split_once("struct StaticInstance").unwrap();
        let (structs, _) = structs.split_once("@if(BINDLESS)").unwrap();
        let module = naga::front::wgsl::parse_str(&format!("struct StaticInstance{structs}")).unwrap();
        let check_layout = |name, expected_size, expected_fields: &[(&str, u32)]| {
            let (_, ty) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some(name))
                .unwrap();
            let naga::TypeInner::Struct { members, span } = &ty.inner else {
                panic!("{name} must be a struct");
            };
            assert_eq!(*span as usize, expected_size);
            assert_eq!(
                members
                    .iter()
                    .map(|field| (field.name.as_deref().unwrap(), field.offset))
                    .collect::<Vec<_>>(),
                expected_fields
            );
        };
        check_layout(
            "StaticInstance",
            240,
            &[
                ("lightmap_offset_scale", 0),
                ("irradiance", 16),
                ("light_slice", 208),
                ("tint_factors", 224),
            ],
        );
        check_layout("SceneLight", 32, &[("pos_reach", 0), ("color", 16)]);
        check_layout("DynamicLights", 48, &[("count", 0), ("lights", 16)]);
        assert_eq!(size_of::<StaticInstance>(), 240);
        assert_eq!(offset_of!(StaticInstance, irradiance), 16);
        assert_eq!(offset_of!(StaticInstance, light_slice), 208);
        assert_eq!(offset_of!(StaticInstance, tint), 224);
        assert_eq!(size_of::<SceneLight>(), 32);
        assert_eq!(offset_of!(SceneLight, color), 16);

        let mut row = StaticInstance {
            lightmap_offset_scale: Vec4::new(0.25, 0.5, 0.125, 0.0625),
            light_slice: UVec4::new(0x0102_0304, 513, 0, 0),
            tint: Vec4::new(0.2, 0.4, 0.6, 0.5),
            ..default()
        };
        row.irradiance[11] = Vec4::splat(7.0);
        let bytes = row.to_bytes();
        assert_eq!(&bytes[..16], &vec4_bytes(row.lightmap_offset_scale));
        assert_eq!(&bytes[192..208], &vec4_bytes(row.irradiance[11]));
        assert_eq!(word(&bytes, 208), 0x0102_0304);
        assert_eq!(word(&bytes, 212), 513);
        assert_eq!(
            &bytes[224..240],
            &vec4_bytes(crate::render::frame_space::tint_divide_factors(row.tint))
        );
    }

    #[test]
    fn dao_static_uniform_layout_matches_main_and_prepass_shaders() {
        fn parse_fields(shader: &str) -> (usize, Vec<(String, u32)>) {
            let (_, body) = shader.split_once("struct DaoStatic {").unwrap();
            let (body, _) = body.split_once("};").unwrap();
            let module = naga::front::wgsl::parse_str(&format!("struct DaoStatic {{{body}}};")).unwrap();
            let (_, ty) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some("DaoStatic"))
                .unwrap();
            let naga::TypeInner::Struct { members, span } = &ty.inner else {
                panic!("DaoStatic must be a struct");
            };
            (
                *span as usize,
                members.iter().map(|m| (m.name.clone().unwrap(), m.offset)).collect(),
            )
        }

        let main = parse_fields(include_str!("../shaders/dao_static.wesl"));
        let prepass = parse_fields(include_str!("../shaders/dao_static_prepass.wesl"));
        assert_eq!(main, prepass);
        assert_eq!(u64::try_from(prepass.0).unwrap(), DaoStaticUniform::min_size().get());
    }

    #[test]
    fn indexed_and_ad_hoc_draws_keep_every_light() {
        let count = 513;
        let point = |i| PointLight {
            position: Vec3::splat(i as f32),
            reach: 10.0,
            colour: Vec3::ONE,
        };
        let mut scene = SceneLights::default();
        let first = scene.append((0..count).map(point));
        let mut instances = StaticInstances::default();
        let shared = instances.add_indexed(StaticInstance::default(), (first..first + count).rev());
        let reused = instances.add_indexed(StaticInstance::default(), first..first + 4);
        let dark = instances.add_indexed(StaticInstance::default(), []);
        let lights: Vec<_> = (0..count).map(point).collect();
        let ad_hoc = instances.add(StaticInstance::default(), &lights, &mut scene);

        for (tag, offset, expected) in [
            (shared, 0, count),
            (reused, count, 4),
            (dark, count + 4, 0),
            (ad_hoc, count + 4, count),
        ] {
            let slice = tag as usize * StaticInstance::BYTES + 208;
            assert_eq!(word(&instances.rows.bytes, slice), offset);
            assert_eq!(word(&instances.rows.bytes, slice + 4), expected);
        }
        for i in 0..count {
            assert_eq!(word(&instances.indices.bytes, i as usize * 4), first + count - i - 1);
            assert_eq!(
                word(&instances.indices.bytes, (count + 4 + i) as usize * 4),
                first + count + i
            );
            let row = (first + count + i) as usize * SceneLight::BYTES;
            assert_eq!(word(&scene.rows.bytes, row), (i as f32).to_bits());
        }
        assert_eq!(scene.rows.len, 2 * count);
        assert_eq!(instances.rows.bytes.len(), MIN_INSTANCE_ROWS * StaticInstance::BYTES);
        assert_eq!(instances.indices.bytes.len() / 4, 2048);
        assert_eq!(scene.rows.bytes.len() / SceneLight::BYTES, 2048);
    }

    #[test]
    fn flickering_one_light_only_updates_the_scene_buffer() {
        let mut app = App::new();
        app.init_resource::<Assets<ShaderBuffer>>()
            .init_resource::<StaticInstances>()
            .init_resource::<SceneLights>()
            .init_resource::<DynamicLights>()
            .add_systems(Update, upload_static_lighting);
        let lights = [PointLight {
            position: Vec3::X,
            reach: 5.0,
            colour: Vec3::ONE,
        }; 3];
        let first = app.world_mut().resource_mut::<SceneLights>().append(lights.into_iter());
        let mut instances = app.world_mut().resource_mut::<StaticInstances>();
        instances.add_indexed(StaticInstance::default(), [first, first + 1]);
        instances.add_indexed(StaticInstance::default(), [first + 1, first + 2]);
        app.update();

        let before = |app: &App, handle: Handle<ShaderBuffer>| {
            app.world()
                .resource::<Assets<ShaderBuffer>>()
                .get(handle.id())
                .unwrap()
                .cast_slice::<u8>()
                .unwrap()
                .to_vec()
        };
        let instances_changed = |app: &App| {
            app.world()
                .get_resource_ref::<StaticInstances>()
                .unwrap()
                .last_changed()
        };
        let instances_tick = instances_changed(&app);
        let rows_before = before(&app, STATIC_INSTANCES);
        let indices_before = before(&app, STATIC_LIGHT_INDICES);
        let mut scene_before = before(&app, SCENE_LIGHTS);
        let color = Vec4::new(0.25, 0.5, 0.75, 1.0);
        let bytes = (first + 1) as usize * SceneLight::BYTES + 16;
        scene_before[bytes..bytes + 16].copy_from_slice(&vec4_bytes(color));

        app.world_mut()
            .resource_mut::<SceneLights>()
            .set_color(first + 1, color);
        app.update();

        assert_eq!(instances_changed(&app), instances_tick);
        assert_eq!(before(&app, STATIC_INSTANCES), rows_before);
        assert_eq!(before(&app, STATIC_LIGHT_INDICES), indices_before);
        assert_eq!(before(&app, SCENE_LIGHTS), scene_before);
        let lights_res = app.world().resource::<SceneLights>();
        assert_eq!(lights_res.updates.last_upload, Some(bytes..bytes + 16));
        let revision = lights_res.updates.revision;
        app.world_mut()
            .resource_mut::<SceneLights>()
            .set_color(first + 1, color);
        app.update();
        assert_eq!(app.world().resource::<SceneLights>().updates.revision, revision);
    }

    #[test]
    fn updating_dynamic_lights_only_updates_the_dynamic_buffer() {
        let mut app = App::new();
        app.init_resource::<Assets<ShaderBuffer>>()
            .init_resource::<StaticInstances>()
            .init_resource::<SceneLights>()
            .init_resource::<DynamicLights>()
            .add_systems(Update, upload_static_lighting);
        app.world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        app.update();

        let bytes_of = |app: &App, handle: Handle<ShaderBuffer>| {
            app.world()
                .resource::<Assets<ShaderBuffer>>()
                .get(handle.id())
                .unwrap()
                .cast_slice::<u8>()
                .unwrap()
                .to_vec()
        };
        let scene_before = bytes_of(&app, SCENE_LIGHTS);
        let indices_before = bytes_of(&app, STATIC_LIGHT_INDICES);
        let rows_before = bytes_of(&app, STATIC_INSTANCES);
        let light = SceneLight {
            pos_reach: Vec4::new(1.0, 2.0, 3.0, 9.0),
            color: Vec4::new(0.4, 0.6, 1.2, 1.0),
        };

        app.world_mut().resource_mut::<DynamicLights>().set(&[light], &[]);
        app.update();

        assert_eq!(bytes_of(&app, STATIC_INSTANCES), rows_before);
        assert_eq!(bytes_of(&app, STATIC_LIGHT_INDICES), indices_before);
        assert_eq!(bytes_of(&app, SCENE_LIGHTS), scene_before);
        let uploaded = bytes_of(&app, DYNAMIC_LIGHTS);
        assert_eq!(word(&uploaded, 0), 1);
        assert_eq!(&uploaded[16..32], &vec4_bytes(light.pos_reach));
        assert_eq!(&uploaded[32..48], &vec4_bytes(light.color));
        let revision = app.world().resource::<DynamicLights>().revision;
        app.world_mut().resource_mut::<DynamicLights>().set(&[light], &[]);
        app.update();
        assert_eq!(app.world().resource::<DynamicLights>().revision, revision);
    }

    #[test]
    fn static_alpha_mode_routes_punch_alpha_test_and_blended_passes_for_prepass() {
        let base = || DaoStatic {
            origin: None,
            params: DaoStaticParams::default(),
            instances: STATIC_INSTANCES,
            decal: Handle::default(),
            lightmap: Handle::default(),
            normal_map: Handle::default(),
            specular_mask: Handle::default(),
            emissive_mask: Handle::default(),
            reflection: Handle::default(),
            relief_map: Handle::default(),
            pbr_mask: Handle::default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
        };

        // Standard opaque static mesh stays Opaque (fast depth-only prepass).
        assert_eq!(base().effective_alpha_mode(), AlphaMode::Opaque);

        // Static1_Punch (2) and Prop1_Punch (6) must use Mask so DepthPrepass discards transparent texels.
        for variant in [2.0, 6.0] {
            let mut punch = base();
            punch.params.variant.x = variant;
            assert_eq!(punch.effective_alpha_mode(), AlphaMode::Mask(0.3));
        }

        // Unblended *_Alpha variants (1, 5, 9) without alpha_test have no shader discard and stay Opaque.
        for variant in [1.0, 5.0, 9.0] {
            let mut alpha_variant = base();
            alpha_variant.params.variant.x = variant;
            assert_eq!(alpha_variant.effective_alpha_mode(), AlphaMode::Opaque);
        }

        // Explicit .sta ALPHATESTENABLE without blending uses Mask so DepthPrepass discards.
        let mut tested = base();
        tested.state.alpha_test = Some(crate::render::state::AlphaTest {
            function: 30,
            reference: 128,
        });
        assert_eq!(tested.effective_alpha_mode(), AlphaMode::Mask(0.3));

        // Blended or non-depth-writing passes skip DepthPrepass via AlphaMode::Blend.
        let mut blended = base();
        blended.state.blend = Some(bevy::render::render_resource::BlendState::ALPHA_BLENDING);
        blended.params.variant.x = 2.0;
        assert_eq!(blended.effective_alpha_mode(), AlphaMode::Blend);

        let mut no_depth = base();
        no_depth.state.depth_write = false;
        assert_eq!(no_depth.effective_alpha_mode(), AlphaMode::Blend);

        let mut no_color = base();
        no_color.state.color_write_mask = 0;
        assert_eq!(no_color.effective_alpha_mode(), AlphaMode::Blend);
    }

    #[test]
    fn static_lighting_buffer_resize_flushes_before_asset_events_on_same_frame() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<ShaderBuffer>()
            .init_resource::<StaticInstances>()
            .init_resource::<SceneLights>()
            .init_resource::<DynamicLights>()
            .add_systems(PreStartup, upload_static_lighting)
            .add_systems(
                PostUpdate,
                upload_static_lighting.before(bevy::asset::AssetEventSystems),
            );

        app.update();
        assert_eq!(
            app.world()
                .resource::<Assets<ShaderBuffer>>()
                .get(STATIC_INSTANCES.id())
                .unwrap()
                .buffer_size(),
            (MIN_INSTANCE_ROWS * StaticInstance::BYTES) as u64
        );

        // Simulate a level load in `Last` resetting and growing beyond `MIN_INSTANCE_ROWS`.
        {
            let mut instances = app.world_mut().resource_mut::<StaticInstances>();
            instances.reset();
            for _ in 0..(MIN_INSTANCE_ROWS + 20) {
                instances.add_indexed(StaticInstance::default(), [0u32]);
            }
        }
        let mut events_seen: Vec<AssetEvent<ShaderBuffer>> = Vec::new();
        app.update();
        let mut reader = app
            .world()
            .resource::<Messages<AssetEvent<ShaderBuffer>>>()
            .get_cursor();
        events_seen.extend(
            reader
                .read(app.world().resource::<Messages<AssetEvent<ShaderBuffer>>>())
                .copied(),
        );
        assert!(
            events_seen
                .iter()
                .any(|e| matches!(e, AssetEvent::Modified { id } if *id == STATIC_INSTANCES.id())),
            "resized STATIC_INSTANCES must emit AssetEvent::Modified on the very first frame before RenderApp draws"
        );
        assert!(
            app.world()
                .resource::<Assets<ShaderBuffer>>()
                .get(STATIC_INSTANCES.id())
                .unwrap()
                .buffer_size()
                >= ((MIN_INSTANCE_ROWS + 21) * StaticInstance::BYTES) as u64
        );
    }

    #[test]
    fn slot_reuse_reuses_light_index_and_scene_light_ranges_without_growth() {
        let point = |x: f32| PointLight {
            position: Vec3::new(x, 0.0, 0.0),
            reach: 8.0,
            colour: Vec3::ONE,
        };
        let mut scene = SceneLights::default();
        let mut instances = StaticInstances::default();

        // Keep one live slot to verify reuse never overwrites another slot's lights.
        let keeper = instances.add(StaticInstance::default(), &[point(100.0), point(101.0)], &mut scene);
        let transient = instances.add(
            StaticInstance::default(),
            &[point(1.0), point(2.0), point(3.0), point(4.0)],
            &mut scene,
        );
        let indexed_transient = instances.add_indexed(StaticInstance::default(), [0u32, 1, 0]);

        let rows_peak = instances.rows.len;
        let indices_peak = instances.indices.len;
        let scene_peak = scene.rows.len;

        // Repeatedly free and reuse with smaller and equal light counts: no backing table grows.
        let mut cur_ad_hoc = transient;
        let mut cur_indexed = indexed_transient;
        for step in 0..8 {
            instances.free_slot(cur_ad_hoc);
            instances.free_slot(cur_indexed);
            let lights = if step % 2 == 0 {
                vec![point(10.0 + step as f32), point(20.0 + step as f32)]
            } else {
                vec![
                    point(30.0 + step as f32),
                    point(40.0 + step as f32),
                    point(50.0 + step as f32),
                    point(60.0 + step as f32),
                ]
            };
            cur_ad_hoc = instances.add(StaticInstance::default(), &lights, &mut scene);
            cur_indexed = instances.add_indexed(StaticInstance::default(), [1u32, 0, 1]);
            assert_eq!(instances.rows.len, rows_peak, "step {step}: instance rows grew");
            assert_eq!(instances.indices.len, indices_peak, "step {step}: light indices grew");
            assert_eq!(scene.rows.len, scene_peak, "step {step}: scene lights grew");
        }

        // Verify the keeper's lights are untouched and the final reused ad-hoc slot holds its latest lights.
        let keeper_slice = keeper as usize * StaticInstance::BYTES + StaticInstance::LIGHT_SLICE_OFFSET;
        let keeper_off = word(&instances.rows.bytes, keeper_slice);
        let keeper_cnt = word(&instances.rows.bytes, keeper_slice + 4);
        assert_eq!(keeper_cnt, 2);
        let keeper_light0 = word(&instances.indices.bytes, keeper_off as usize * 4);
        assert_eq!(
            word(&scene.rows.bytes, keeper_light0 as usize * SceneLight::BYTES),
            100.0_f32.to_bits()
        );

        let reused_slice = cur_ad_hoc as usize * StaticInstance::BYTES + StaticInstance::LIGHT_SLICE_OFFSET;
        let reused_off = word(&instances.rows.bytes, reused_slice);
        let reused_cnt = word(&instances.rows.bytes, reused_slice + 4);
        assert_eq!(reused_cnt, 4);
        let reused_light0 = word(&instances.indices.bytes, reused_off as usize * 4);
        assert_eq!(
            word(&scene.rows.bytes, reused_light0 as usize * SceneLight::BYTES),
            37.0_f32.to_bits()
        );

        // Resetting SceneLights invalidates cached scene ranges so subsequent ad-hoc adds append safely.
        instances.free_slot(cur_ad_hoc);
        scene.reset();
        let after_reset = instances.add(StaticInstance::default(), &[point(99.0)], &mut scene);
        assert_eq!(scene.rows.len, 1);
        let slice = after_reset as usize * StaticInstance::BYTES + StaticInstance::LIGHT_SLICE_OFFSET;
        let idx = word(
            &instances.indices.bytes,
            word(&instances.rows.bytes, slice) as usize * 4,
        );
        assert_eq!(idx, 0);
        assert_eq!(word(&scene.rows.bytes, 0), 99.0_f32.to_bits());
    }
}
