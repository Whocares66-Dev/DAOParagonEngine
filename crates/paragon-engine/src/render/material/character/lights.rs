//! Collect character point lights into shared storage buffers indexed by a stable per-material slot.

use super::{DaoCharacter, DaoCharacterParams};
use crate::render::material::static_mesh::PointLight;
use bevy::asset::AssetId;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::BufferId;
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};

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
            // `color.w = 0.0` selects base authored accumulation (portraits, stage rigs, top-3 static fills).
            color: light.colour.extend(0.0),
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

const SLICE_BYTES: usize = 16;
const INITIAL_LIGHT_ROWS: usize = 4096;
const INITIAL_SLICE_SLOTS: usize = 2048;

fn slice_bytes(start: u32, count: u32) -> [u8; SLICE_BYTES] {
    let mut bytes = [0; SLICE_BYTES];
    bytes[0..4].copy_from_slice(&start.to_ne_bytes());
    bytes[4..8].copy_from_slice(&count.to_ne_bytes());
    bytes
}

impl DaoCharacterParams {
    /// Gives the figure all of its pre-encoded point lights, preserving `color.w`
    /// (`0.0` = base authored accumulation, `1.0` = direct linear HDR accumulation).
    pub fn set_character_lights(&mut self, lights: &[CharacterLightData]) {
        let inline_count = lights.len().min(self.light_position_reach.len());
        self.light_position_reach.fill(Vec4::ZERO);
        self.light_color.fill(Vec4::ZERO);
        for (i, &light) in lights[..inline_count].iter().enumerate() {
            self.light_position_reach[i] = light.pos_reach;
            self.light_color[i] = light.color;
        }
        self.extra_lights.clear();
        self.extra_lights.extend_from_slice(&lights[inline_count..]);
        self.misc.z = lights.len() as f32;
    }

    /// Gives the figure all of its point lights as base authored lights (`color.w = 0.0`).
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

/// Per-material `(offset, count, 0, 0)` slice table indexed by `DaoCharacterUniform.light_slice.x`.
/// Slot `0` is permanently `(0, 0, 0, 0)` for unassigned materials.
pub const CHARACTER_LIGHT_SLICES: Handle<ShaderBuffer> =
    bevy::asset::uuid_handle!("6e8b9a43-5c21-4d7e-9c10-2b3f8d71a4e5");

#[derive(Resource)]
pub struct CharacterLights {
    rows: Vec<[u8; CharacterLightData::BYTES]>,
    slices: Vec<[u8; SLICE_BYTES]>,
    slots: HashMap<AssetId<DaoCharacter>, u32>,
    free_slots: Vec<u32>,
    pending_assignments: Vec<(AssetId<DaoCharacter>, u32)>,
    dirty: bool,
    revision: u64,
}

impl Default for CharacterLights {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            slices: vec![[0; SLICE_BYTES]],
            slots: HashMap::default(),
            free_slots: Vec::new(),
            pending_assignments: Vec::new(),
            dirty: true,
            revision: 0,
        }
    }
}

impl CharacterLights {
    /// Marks character point-light data as changed after an untracked material light update.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn alloc_slot(&mut self, id: AssetId<DaoCharacter>) -> u32 {
        let slot = self.free_slots.pop().unwrap_or_else(|| {
            let next = u32::try_from(self.slices.len()).expect("character light slot fits u32");
            self.slices.push([0; SLICE_BYTES]);
            next
        });
        self.slots.insert(id, slot);
        slot
    }

    fn reclaim_removed(&mut self, materials: &Assets<DaoCharacter>) {
        self.slots.retain(|id, slot| {
            if materials.contains(*id) {
                true
            } else {
                let idx = *slot as usize;
                if let Some(entry) = self.slices.get_mut(idx) {
                    *entry = [0; SLICE_BYTES];
                }
                self.free_slots.push(*slot);
                self.dirty = true;
                false
            }
        });
    }

    fn assign_missing_slots(&mut self, materials: &mut Assets<DaoCharacter>) {
        self.reclaim_removed(materials);
        self.pending_assignments.clear();
        for (id, material) in materials.iter() {
            let slot = if let Some(existing) = self.slots.get(&id).copied() {
                existing
            } else {
                let assigned = self.alloc_slot(id);
                self.dirty = true;
                assigned
            };
            if material.params.light_slice != UVec4::new(slot, 0, 0, 0) {
                self.pending_assignments.push((id, slot));
            }
        }
        for (id, slot) in self.pending_assignments.drain(..) {
            if let Some(mut material) = materials.get_mut(id) {
                material.params.light_slice = UVec4::new(slot, 0, 0, 0);
            }
        }
    }
}

/// Assigns each new [`DaoCharacter`] material a permanent slot in [`CHARACTER_LIGHT_SLICES`]
/// before `AssetEventSystems` extracts material uniforms, so subsequent light count changes never
/// mutate material uniforms or desync from the storage buffer by a frame.
pub(in crate::render::material) fn assign_character_light_slots(
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut lights: ResMut<CharacterLights>,
) {
    if !materials.is_changed() {
        return;
    }
    lights.assign_missing_slots(&mut materials);
}

fn upload_storage_rows<const N: usize>(
    buffers: &mut Assets<ShaderBuffer>,
    handle: &Handle<ShaderBuffer>,
    rows: &[[u8; N]],
    min_capacity_rows: usize,
) -> bool {
    let required_bytes = (rows.len() * N) as u64;
    let min_bytes = (min_capacity_rows * N) as u64;
    let existing = buffers.get(handle);
    let existing_state = existing.map(|buffer| {
        let same = buffer.cast_slice::<[u8; N]>().and_then(|data| data.get(..rows.len())) == Some(rows);
        (same, buffer.buffer_size())
    });
    match existing_state {
        Some((true, _)) => false,
        Some((false, existing_size)) => {
            if required_bytes <= existing_size
                && let Some(existing) = buffers.get_mut_untracked(handle.id())
            {
                let src = rows.as_flattened();
                if let Some(dst) = existing.cast_slice_mut::<u8>()
                    && dst.len() >= src.len()
                {
                    dst[..src.len()].copy_from_slice(src);
                } else {
                    let capacity = existing.buffer_size();
                    existing.clear();
                    existing.extend_from_slice(rows);
                    existing.resize(capacity);
                }
            } else {
                let capacity = existing_size
                    .max(min_bytes)
                    .max((rows.len().next_power_of_two() * N) as u64);
                let mut buffer = buffers.get_mut(handle).expect("character light buffer exists");
                buffer.clear();
                buffer.extend_from_slice(rows);
                buffer.resize(capacity);
            }
            true
        }
        None => {
            let capacity = min_bytes.max((rows.len().next_power_of_two() * N) as u64);
            let mut buffer = ShaderBuffer::with_size(capacity, default());
            buffer.extend_from_slice(rows);
            buffer.resize(capacity);
            buffers
                .insert(handle.id(), buffer)
                .expect("character light buffer uses a UUID handle");
            true
        }
    }
}

pub(in crate::render::material) fn sync_character_lights(
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut lights: ResMut<CharacterLights>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let both_exist = buffers.get(&CHARACTER_LIGHTS).is_some() && buffers.get(&CHARACTER_LIGHT_SLICES).is_some();
    if !materials.is_changed() && !lights.dirty && both_exist {
        return;
    }
    lights.assign_missing_slots(&mut materials);
    lights.dirty = false;

    let CharacterLights {
        rows,
        slices,
        slots,
        revision,
        ..
    } = &mut *lights;
    rows.clear();
    slices.fill([0; SLICE_BYTES]);
    for (id, material) in materials.iter() {
        let Some(&slot) = slots.get(&id) else {
            continue;
        };
        let start = rows.len();
        rows.extend(material.params.lights().map(CharacterLightData::to_bytes));
        let count = rows.len() - start;
        slices[slot as usize] = if count == 0 {
            [0; SLICE_BYTES]
        } else {
            slice_bytes(
                u32::try_from(start).expect("character light offset fits u32"),
                u32::try_from(count).expect("character light count fits u32"),
            )
        };
    }

    // Runtime-sized storage bindings need room for at least one row, even in an unlit scene.
    if rows.is_empty() {
        rows.push([0; CharacterLightData::BYTES]);
    }
    if slices.is_empty() {
        slices.push([0; SLICE_BYTES]);
    }
    let lights_changed = upload_storage_rows(&mut buffers, &CHARACTER_LIGHTS, rows, INITIAL_LIGHT_ROWS);
    let slices_changed = upload_storage_rows(&mut buffers, &CHARACTER_LIGHT_SLICES, slices, INITIAL_SLICE_SLOTS);
    if lights_changed || slices_changed {
        *revision = revision.wrapping_add(1);
    }
}

/// Separate system identity for flushing same-frame `LightApplySet` updates after `AssetEventSystems`
/// without creating a `SystemTypeSet` ordering cycle with the pre-`AssetEventSystems` upload.
pub(in crate::render::material) fn flush_character_lights_after_lights(
    materials: ResMut<Assets<DaoCharacter>>,
    lights: ResMut<CharacterLights>,
    buffers: ResMut<Assets<ShaderBuffer>>,
) {
    sync_character_lights(materials, lights, buffers);
}

pub(in crate::render::material) fn write_character_lights(
    lights: Extract<Res<CharacterLights>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<(BufferId, BufferId, u64)>>,
) {
    let (Some(gpu_lights), Some(gpu_slices)) = (
        buffers.get(CHARACTER_LIGHTS.id()),
        buffers.get(CHARACTER_LIGHT_SLICES.id()),
    ) else {
        return;
    };
    let current = (gpu_lights.buffer.id(), gpu_slices.buffer.id(), lights.revision);
    if *last == Some(current) {
        return;
    }
    let lights_src = lights.rows.as_flattened();
    let slices_src = lights.slices.as_flattened();
    if !lights_src.is_empty()
        && !slices_src.is_empty()
        && (lights_src.len() as u64) <= gpu_lights.buffer.size()
        && (slices_src.len() as u64) <= gpu_slices.buffer.size()
    {
        queue.write_buffer(&gpu_lights.buffer, 0, lights_src);
        queue.write_buffer(&gpu_slices.buffer, 0, slices_src);
        *last = Some(current);
    }
}

#[cfg(test)]
mod light_tests {
    use super::super::DaoCharacterUniform;
    use super::*;
    use crate::render::state::Draw;
    use bevy::render::render_resource::ShaderType;

    fn read_slice(buffers: &Assets<ShaderBuffer>, slot: u32) -> [u32; 4] {
        let entries = buffers
            .get(&CHARACTER_LIGHT_SLICES)
            .unwrap()
            .cast_slice::<[u8; SLICE_BYTES]>()
            .unwrap();
        let chunks = entries[slot as usize].as_chunks::<4>().0;
        std::array::from_fn(|i| u32::from_ne_bytes(chunks[i]))
    }

    #[test]
    fn packs_unbounded_and_legacy_character_lights_with_stable_slots() {
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(
                PostUpdate,
                (assign_character_light_slots, sync_character_lights).chain(),
            );

        app.update();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        assert!(
            buffers.get(&CHARACTER_LIGHTS).unwrap().buffer_size()
                >= (INITIAL_LIGHT_ROWS * CharacterLightData::BYTES) as u64
        );
        assert!(
            buffers.get(&CHARACTER_LIGHT_SLICES).unwrap().buffer_size() >= (INITIAL_SLICE_SLOTS * SLICE_BYTES) as u64
        );
        assert_eq!(read_slice(buffers, 0), [0, 0, 0, 0]);
        assert_eq!(size_of::<CharacterLightData>(), 32);
        assert_eq!(std::mem::offset_of!(CharacterLightData, color), 16);
        // The fog is the scenes' table's (scene_fog.rs): the uniform holds only its row, one uvec4 where two vec4s were.
        assert_eq!(DaoCharacterUniform::min_size().get(), 832);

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
            origin: None,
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
            orders: default(),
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
        let many_slot = materials.get(&many).unwrap().params.light_slice.x;
        let few_slot = materials.get(&few).unwrap().params.light_slice.x;
        assert_ne!(many_slot, 0);
        assert_ne!(few_slot, 0);
        assert_ne!(many_slot, few_slot);

        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let many_slice = read_slice(buffers, many_slot);
        let few_slice = read_slice(buffers, few_slot);
        assert_eq!(many_slice[1], 128);
        assert_eq!(few_slice[1], 4);
        assert_ne!(many_slice[0], few_slice[0]);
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
        for (row, light) in rows[many_slice[0] as usize..][..128].iter().zip(&inputs) {
            assert_eq!(row[..4], light.position.extend(light.reach).to_array());
            assert_eq!(row[4..], light.colour.extend(0.0).to_array());
        }
        assert_eq!(
            rows[few_slice[0] as usize..][..4],
            [[5.0, 0.0, 0.0, 10.0, 1.0, 1.0, 1.0, 1.0]; 4]
        );

        // `set_character_lights` preserves `color.w` (0.0 base authored vs 1.0 linear extra)
        // across inline and overflow slots in the GPU buffer.
        let mixed: Vec<_> = (0..6)
            .map(|i| CharacterLightData {
                pos_reach: Vec4::new(i as f32, 1.0, 2.0, 8.0),
                color: Vec4::new(0.5, 0.25, 0.1, if i < 3 { 0.0 } else { 1.0 }),
            })
            .collect();
        app.world_mut()
            .resource_mut::<Assets<DaoCharacter>>()
            .get_mut(&many)
            .unwrap()
            .params
            .set_character_lights(&mixed);
        app.update();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let mixed_slice = read_slice(buffers, many_slot);
        assert_eq!(mixed_slice[1], 6);
        let bytes = buffers
            .get(&CHARACTER_LIGHTS)
            .unwrap()
            .cast_slice::<[u8; 32]>()
            .unwrap();
        let row_at = |i: usize| {
            let chunks = bytes[i].as_chunks::<4>().0;
            std::array::from_fn::<_, 8, _>(|component| f32::from_ne_bytes(chunks[component]))
        };
        for (idx, expected) in mixed.iter().enumerate() {
            let row = row_at(mixed_slice[0] as usize + idx);
            assert_eq!(row[..4], expected.pos_reach.to_array());
            assert_eq!(row[4..], expected.color.to_array());
        }

        // Changing light counts on `many` updates the GPU slice table without mutating `few`'s
        // material uniform slot, preventing 1-frame uniform/buffer desync flicker.
        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        materials.get_mut(&many).unwrap().params.set_lights(&[]);
        app.update();
        let materials = app.world().resource::<Assets<DaoCharacter>>();
        assert_eq!(
            materials.get(&many).unwrap().params.light_slice,
            UVec4::new(many_slot, 0, 0, 0)
        );
        assert_eq!(
            materials.get(&few).unwrap().params.light_slice,
            UVec4::new(few_slot, 0, 0, 0)
        );
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        assert_eq!(read_slice(buffers, many_slot), [0, 0, 0, 0]);
        assert_eq!(read_slice(buffers, few_slot), [0, 4, 0, 0]);
    }
}
