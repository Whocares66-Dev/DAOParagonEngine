//! Collect character point lights and per-frame face head/emotion data into shared storage buffers indexed by a
//! stable per-material slot.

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

/// Per-material slot layout matching `struct CharacterSlot` in `dao_character.wesl`:
/// `[0..16]` = `light_slice: vec4<u32>`, `[16..32]` = `head: vec4<f32>`, `[32..64]` = `emotions: [vec4<f32>; 2]`,
/// `[64..96]` = `rmp: [vec4<f32>; 2]`, `[96..288]` = `irradiance: [vec4<f32>; 12]`.
const SLOT_BYTES: usize = 96 + size_of::<[Vec4; 12]>();
const INITIAL_LIGHT_ROWS: usize = 4096;
const INITIAL_SLICE_SLOTS: usize = 2048;

#[derive(Clone, Copy, Default, PartialEq)]
struct FaceSlotState {
    head: Vec4,
    emotions: [Vec4; 2],
}

impl FaceSlotState {
    fn write_into(self, dst: &mut [u8; SLOT_BYTES]) {
        for (chunk, value) in dst[16..64].as_chunks_mut::<4>().0.iter_mut().zip(
            self.head
                .to_array()
                .into_iter()
                .chain(self.emotions[0].to_array())
                .chain(self.emotions[1].to_array()),
        ) {
            *chunk = value.to_ne_bytes();
        }
    }
}

fn write_rmp_into(rmp: [Vec4; 2], dst: &mut [u8; SLOT_BYTES]) {
    for (chunk, value) in dst[64..96]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rmp[0].to_array().into_iter().chain(rmp[1].to_array()))
    {
        *chunk = value.to_ne_bytes();
    }
}

fn write_irradiance_into(irradiance: &[Vec4; 12], dst: &mut [u8; SLOT_BYTES]) {
    for (row, value) in dst[96..].as_chunks_mut::<16>().0.iter_mut().zip(irradiance) {
        row.copy_from_slice(value.to_array().map(f32::to_ne_bytes).as_flattened());
    }
}

fn write_slice_header(dst: &mut [u8; SLOT_BYTES], start: u32, count: u32) {
    dst[0..4].copy_from_slice(&start.to_ne_bytes());
    dst[4..8].copy_from_slice(&count.to_ne_bytes());
    dst[8..16].fill(0);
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

/// Per-material slot table (`struct CharacterSlot`: light slice + face head & emotions) indexed by
/// `DaoCharacterUniform.light_slice.x`. Slot `0` is permanently zeroed for unassigned materials.
pub const CHARACTER_LIGHT_SLICES: Handle<ShaderBuffer> =
    bevy::asset::uuid_handle!("6e8b9a43-5c21-4d7e-9c10-2b3f8d71a4e5");

/// Maximum number of disjoint byte ranges uploaded individually before collapsing to a single bounding span.
const MAX_DISJOINT_UPLOADS: usize = 32;

/// Clamps, sorts, and merges overlapping or adjacent byte ranges in place. If more than `max_runs` disjoint runs
/// remain, collapses them to a single bounding span so bulk rebuilds do not issue excessive `queue.write_buffer` calls.
fn coalesce_byte_ranges(ranges: &mut Vec<std::ops::Range<usize>>, max_len: usize, max_runs: usize) {
    ranges.retain_mut(|r| {
        r.start = r.start.min(max_len);
        r.end = r.end.min(max_len);
        r.start < r.end
    });
    if ranges.len() <= 1 {
        return;
    }
    ranges.sort_unstable_by_key(|r| (r.start, r.end));
    let mut write = 0;
    for read in 1..ranges.len() {
        let next = ranges[read].clone();
        if next.start <= ranges[write].end {
            ranges[write].end = ranges[write].end.max(next.end);
        } else {
            write += 1;
            ranges[write] = next;
        }
    }
    ranges.truncate(write + 1);
    if ranges.len() > max_runs {
        let start = ranges[0].start;
        let end = ranges[ranges.len() - 1].end;
        ranges.clear();
        ranges.push(start..end);
    }
}

#[derive(Resource)]
pub struct CharacterLights {
    rows: Vec<[u8; CharacterLightData::BYTES]>,
    slices: Vec<[u8; SLOT_BYTES]>,
    /// Per-slot `(start_row, active_count, reserved_capacity)` inside `rows` for in-place incremental updates.
    slot_ranges: Vec<(u32, u32, u32)>,
    slots: HashMap<AssetId<DaoCharacter>, u32>,
    faces: HashMap<AssetId<DaoCharacter>, FaceSlotState>,
    remotes: HashMap<AssetId<DaoCharacter>, [Vec4; 2]>,
    free_slots: Vec<u32>,
    pending_assignments: Vec<(AssetId<DaoCharacter>, u32)>,
    dirty_materials: Vec<AssetId<DaoCharacter>>,
    dirty_rows: Vec<std::ops::Range<usize>>,
    dirty_slices: Vec<std::ops::Range<usize>>,
    last_rows_upload: Vec<std::ops::Range<usize>>,
    last_slices_upload: Vec<std::ops::Range<usize>>,
    full_rebuild: bool,
    slot_dirty: bool,
    rows_revision: u64,
    slices_revision: u64,
}

impl Default for CharacterLights {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            slices: vec![[0; SLOT_BYTES]],
            slot_ranges: vec![(0, 0, 0)],
            slots: HashMap::default(),
            faces: HashMap::default(),
            remotes: HashMap::default(),
            free_slots: Vec::new(),
            pending_assignments: Vec::new(),
            dirty_materials: Vec::new(),
            dirty_rows: Vec::new(),
            dirty_slices: Vec::new(),
            last_rows_upload: Vec::new(),
            last_slices_upload: Vec::new(),
            full_rebuild: true,
            slot_dirty: false,
            rows_revision: 0,
            slices_revision: 0,
        }
    }
}

impl CharacterLights {
    /// Marks all character point-light data for a full rebuild.
    #[allow(dead_code)]
    pub(crate) fn mark_dirty(&mut self) {
        self.full_rebuild = true;
    }

    /// Marks a single character material's point-light data as changed after an untracked light update,
    /// allowing [`sync_character_lights`] to update its light rows in place without rescanning all materials.
    pub(crate) fn mark_material_dirty(&mut self, id: AssetId<DaoCharacter>) {
        if !self.full_rebuild {
            self.dirty_materials.push(id);
        }
    }

    /// The CPU copy lives on the material, so a full rebuild or a new slot also picks up the latest sample.
    pub(crate) fn update_irradiance(&mut self, id: AssetId<DaoCharacter>, irradiance: &[Vec4; 12]) {
        if let Some(&slot) = self.slots.get(&id) {
            write_irradiance_into(irradiance, &mut self.slices[slot as usize]);
            let start = slot as usize * SLOT_BYTES;
            self.dirty_slices.push(start..start + SLOT_BYTES);
            self.slot_dirty = true;
        }
    }

    /// Updates a face material's head bone position and expression weights directly in its storage slot.
    pub(super) fn update_face(&mut self, id: AssetId<DaoCharacter>, head: Option<Vec4>, emotions: [Vec4; 2]) {
        let entry = self.faces.entry(id).or_default();
        let next = FaceSlotState {
            head: head.unwrap_or(entry.head),
            emotions,
        };
        if *entry == next {
            return;
        }
        *entry = next;
        if let Some(&slot) = self.slots.get(&id)
            && let Some(row) = self.slices.get_mut(slot as usize)
        {
            next.write_into(row);
            let start = slot as usize * SLOT_BYTES;
            self.dirty_slices.push(start..start + SLOT_BYTES);
        }
        self.slot_dirty = true;
    }

    /// Updates a character material's remote-material parameters (`mml_vRMPSettings`) directly in its storage slot
    /// without mutating `Assets<DaoCharacter>` or triggering bindless slab rebuilds.
    pub(crate) fn update_remote(&mut self, id: AssetId<DaoCharacter>, rmp: [Vec4; 2]) {
        if self.remotes.get(&id).copied() == Some(rmp) {
            return;
        }
        if rmp[1].x <= 0.0 {
            if self.remotes.remove(&id).is_none() {
                return;
            }
        } else {
            self.remotes.insert(id, rmp);
        }
        if let Some(&slot) = self.slots.get(&id)
            && let Some(row) = self.slices.get_mut(slot as usize)
        {
            write_rmp_into(rmp, row);
            let start = slot as usize * SLOT_BYTES;
            self.dirty_slices.push(start..start + SLOT_BYTES);
        }
        self.slot_dirty = true;
    }

    fn alloc_slot(&mut self, id: AssetId<DaoCharacter>) -> u32 {
        let slot = self.free_slots.pop().unwrap_or_else(|| {
            let next = u32::try_from(self.slices.len()).expect("character light slot fits u32");
            self.slices.push([0; SLOT_BYTES]);
            self.slot_ranges.push((0, 0, 0));
            next
        });
        if let Some(row) = self.slices.get_mut(slot as usize) {
            if let Some(face) = self.faces.get(&id).copied() {
                face.write_into(row);
            }
            if let Some(rmp) = self.remotes.get(&id).copied() {
                write_rmp_into(rmp, row);
            }
        }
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
                    *entry = [0; SLOT_BYTES];
                }
                if let Some(range) = self.slot_ranges.get_mut(idx) {
                    *range = (0, 0, 0);
                }
                self.faces.remove(id);
                self.remotes.remove(id);
                self.free_slots.push(*slot);
                self.full_rebuild = true;
                false
            }
        });
    }

    /// Scans `materials` immutably first and only mutably dereferences `ResMut<Assets<DaoCharacter>>` when at least
    /// one material actually needs its slot index written, avoiding a self-sustaining `materials.is_changed()` loop.
    fn assign_missing_slots(&mut self, materials: &mut ResMut<Assets<DaoCharacter>>) {
        let read = &**materials;
        self.reclaim_removed(read);
        self.pending_assignments.clear();
        for (id, material) in read.iter() {
            let slot = if let Some(existing) = self.slots.get(&id).copied() {
                existing
            } else {
                let assigned = self.alloc_slot(id);
                self.full_rebuild = true;
                assigned
            };
            if material.params.light_slice.x != slot {
                self.pending_assignments.push((id, slot));
            }
        }
        if !self.pending_assignments.is_empty() {
            for (id, slot) in self.pending_assignments.drain(..) {
                if let Some(mut material) = materials.get_mut(id) {
                    material.params.light_slice.x = slot;
                }
            }
        }
    }
}

fn upload_storage_rows<const N: usize>(
    buffers: &mut Assets<ShaderBuffer>,
    handle: &Handle<ShaderBuffer>,
    rows: &[[u8; N]],
    min_capacity_rows: usize,
    dirty_ranges: Option<&mut Vec<std::ops::Range<usize>>>,
    out_ranges: &mut Vec<std::ops::Range<usize>>,
) -> bool {
    let required_bytes = (rows.len() * N) as u64;
    let min_bytes = (min_capacity_rows * N) as u64;
    let existing_size = buffers.get(handle).map(ShaderBuffer::buffer_size);
    match existing_size {
        Some(existing_size) if required_bytes <= existing_size => {
            let src = rows.as_flattened();
            let Some(existing) = buffers.get_mut_untracked(handle.id()) else {
                return false;
            };
            if let Some(dst) = existing.cast_slice_mut::<u8>()
                && dst.len() >= src.len()
            {
                if let Some(dirty) = dirty_ranges {
                    coalesce_byte_ranges(dirty, src.len(), MAX_DISJOINT_UPLOADS);
                    let mut wrote = false;
                    out_ranges.clear();
                    for range in dirty.drain(..) {
                        if dst[range.clone()] != src[range.clone()] {
                            dst[range.clone()].copy_from_slice(&src[range.clone()]);
                            out_ranges.push(range);
                            wrote = true;
                        }
                    }
                    return wrote;
                }
                if dst[..src.len()] == *src {
                    return false;
                }
                dst[..src.len()].copy_from_slice(src);
                out_ranges.clear();
                out_ranges.push(0..src.len());
                return true;
            }
            if let Some(dirty) = dirty_ranges {
                dirty.clear();
            }
            let capacity = existing.buffer_size();
            existing.clear();
            existing.extend_from_slice(rows);
            existing.resize(capacity);
            out_ranges.clear();
            out_ranges.push(0..src.len());
            true
        }
        Some(existing_size) => {
            if let Some(dirty) = dirty_ranges {
                dirty.clear();
            }
            let capacity = existing_size
                .max(min_bytes)
                .max((rows.len().next_power_of_two() * N) as u64);
            let mut buffer = buffers.get_mut(handle).expect("character light buffer exists");
            buffer.clear();
            buffer.extend_from_slice(rows);
            buffer.resize(capacity);
            out_ranges.clear();
            out_ranges.push(0..rows.len() * N);
            true
        }
        None => {
            if let Some(dirty) = dirty_ranges {
                dirty.clear();
            }
            let capacity = min_bytes.max((rows.len().next_power_of_two() * N) as u64);
            let mut buffer = ShaderBuffer::with_size(capacity, default());
            buffer.extend_from_slice(rows);
            buffer.resize(capacity);
            buffers
                .insert(handle.id(), buffer)
                .expect("character light buffer uses a UUID handle");
            out_ranges.clear();
            out_ranges.push(0..rows.len() * N);
            true
        }
    }
}

pub(in crate::render::material) fn sync_character_lights(
    materials: ResMut<Assets<DaoCharacter>>,
    lights: ResMut<CharacterLights>,
    buffers: ResMut<Assets<ShaderBuffer>>,
) {
    sync_character_lights_inner(materials, lights, buffers, true);
}

fn sync_character_lights_inner(
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut lights: ResMut<CharacterLights>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    check_materials_changed: bool,
) {
    let both_exist = buffers.get(&CHARACTER_LIGHTS).is_some() && buffers.get(&CHARACTER_LIGHT_SLICES).is_some();
    let materials_changed = check_materials_changed && materials.is_changed();
    let has_dirty_materials = !lights.dirty_materials.is_empty();
    if !materials_changed && !lights.full_rebuild && !has_dirty_materials && !lights.slot_dirty && both_exist {
        return;
    }

    // Fast incremental path: only specific existing materials had their point lights updated (e.g. torch flicker)
    // and/or faces updated, with no asset additions/removals or full rebuild requested.
    if !materials_changed && !lights.full_rebuild && both_exist {
        if has_dirty_materials {
            let mut needs_rebuild = false;
            // Reclaim abandoned ranges before asking Bevy to grow the storage buffer.
            let capacity = buffers.get(&CHARACTER_LIGHTS).unwrap().buffer_size() as usize / CharacterLightData::BYTES;
            let compact_limit = lights.slots.len().max(1024).saturating_mul(16).min(capacity);
            let mut idx = 0;
            while idx < lights.dirty_materials.len() {
                let id = lights.dirty_materials[idx];
                idx += 1;
                let Some(&slot) = lights.slots.get(&id) else {
                    needs_rebuild = true;
                    break;
                };
                let Some(material) = materials.get(id) else {
                    needs_rebuild = true;
                    break;
                };
                let new_count = material.params.misc.z as usize;
                let slot_idx = slot as usize;
                let (start, old_count, cap) = lights.slot_ranges[slot_idx];
                if new_count <= cap as usize {
                    let start_usize = start as usize;
                    for (offset, light) in material.params.lights().enumerate() {
                        let bytes = light.to_bytes();
                        let row_idx = start_usize + offset;
                        if lights.rows[row_idx] != bytes {
                            lights.rows[row_idx] = bytes;
                            let byte_at = row_idx * CharacterLightData::BYTES;
                            lights.dirty_rows.push(byte_at..byte_at + CharacterLightData::BYTES);
                        }
                    }
                    if new_count as u32 != old_count {
                        lights.slot_ranges[slot_idx].1 = new_count as u32;
                        let row = &mut lights.slices[slot_idx];
                        if new_count > 0 {
                            write_slice_header(row, start, new_count as u32);
                        } else {
                            write_slice_header(row, 0, 0);
                        }
                        let byte_at = slot_idx * SLOT_BYTES;
                        lights.dirty_slices.push(byte_at..byte_at + SLOT_BYTES);
                    }
                } else {
                    let new_start = lights.rows.len();
                    if new_start + new_count > compact_limit {
                        needs_rebuild = true;
                        break;
                    }
                    lights
                        .rows
                        .extend(material.params.lights().map(CharacterLightData::to_bytes));
                    let new_start_u32 = u32::try_from(new_start).expect("character light offset fits u32");
                    let new_count_u32 = u32::try_from(new_count).expect("character light count fits u32");
                    lights.slot_ranges[slot_idx] = (new_start_u32, new_count_u32, new_count_u32);
                    write_slice_header(&mut lights.slices[slot_idx], new_start_u32, new_count_u32);
                    lights.dirty_rows.push(
                        new_start * CharacterLightData::BYTES..(new_start + new_count) * CharacterLightData::BYTES,
                    );
                    let byte_at = slot_idx * SLOT_BYTES;
                    lights.dirty_slices.push(byte_at..byte_at + SLOT_BYTES);
                }
            }
            lights.dirty_materials.clear();
            if needs_rebuild {
                lights.full_rebuild = true;
            }
        }

        if !lights.full_rebuild {
            lights.slot_dirty = false;
            let CharacterLights {
                rows,
                slices,
                dirty_rows,
                dirty_slices,
                last_rows_upload,
                last_slices_upload,
                rows_revision,
                slices_revision,
                ..
            } = &mut *lights;
            if !dirty_rows.is_empty()
                && upload_storage_rows(
                    &mut buffers,
                    &CHARACTER_LIGHTS,
                    rows,
                    INITIAL_LIGHT_ROWS,
                    Some(dirty_rows),
                    last_rows_upload,
                )
            {
                *rows_revision = rows_revision.wrapping_add(1);
            }
            if !dirty_slices.is_empty()
                && upload_storage_rows(
                    &mut buffers,
                    &CHARACTER_LIGHT_SLICES,
                    slices,
                    INITIAL_SLICE_SLOTS,
                    Some(dirty_slices),
                    last_slices_upload,
                )
            {
                *slices_revision = slices_revision.wrapping_add(1);
            }
            return;
        }
    }

    lights.assign_missing_slots(&mut materials);
    lights.full_rebuild = false;
    lights.slot_dirty = false;
    lights.dirty_materials.clear();
    lights.dirty_rows.clear();
    lights.dirty_slices.clear();

    let CharacterLights {
        rows,
        slices,
        slot_ranges,
        slots,
        faces,
        remotes,
        rows_revision,
        slices_revision,
        last_rows_upload,
        last_slices_upload,
        ..
    } = &mut *lights;
    rows.clear();
    slices.fill([0; SLOT_BYTES]);
    slot_ranges.resize(slices.len(), (0, 0, 0));
    slot_ranges.fill((0, 0, 0));
    for (id, material) in materials.iter() {
        let Some(&slot) = slots.get(&id) else {
            continue;
        };
        let start = rows.len();
        rows.extend(material.params.lights().map(CharacterLightData::to_bytes));
        let count = rows.len() - start;
        let slot_idx = slot as usize;
        let row = &mut slices[slot_idx];
        if count > 0 {
            let start_u32 = u32::try_from(start).expect("character light offset fits u32");
            let count_u32 = u32::try_from(count).expect("character light count fits u32");
            write_slice_header(row, start_u32, count_u32);
            slot_ranges[slot_idx] = (start_u32, count_u32, count_u32);
        }
        write_irradiance_into(&material.params.irradiance, row);
        if let Some(face) = faces.get(&id).copied() {
            face.write_into(row);
        }
        if let Some(rmp) = remotes
            .get(&id)
            .copied()
            .or_else(|| (material.params.rmp[1].x > 0.0).then_some(material.params.rmp))
        {
            write_rmp_into(rmp, row);
        }
    }

    // Runtime-sized storage bindings need room for at least one row, even in an unlit scene.
    if rows.is_empty() {
        rows.push([0; CharacterLightData::BYTES]);
    }
    if slices.is_empty() {
        slices.push([0; SLOT_BYTES]);
        slot_ranges.push((0, 0, 0));
    }
    if upload_storage_rows(
        &mut buffers,
        &CHARACTER_LIGHTS,
        rows,
        INITIAL_LIGHT_ROWS,
        None,
        last_rows_upload,
    ) {
        *rows_revision = rows_revision.wrapping_add(1);
    }
    if upload_storage_rows(
        &mut buffers,
        &CHARACTER_LIGHT_SLICES,
        slices,
        INITIAL_SLICE_SLOTS,
        None,
        last_slices_upload,
    ) {
        *slices_revision = slices_revision.wrapping_add(1);
    }
}

/// Separate system identity for flushing same-frame `LightApplySet` and `face_heads` updates after `AssetEventSystems`
/// without creating a `SystemTypeSet` ordering cycle with the pre-`AssetEventSystems` upload.
///
/// Only checks explicit `lights.full_rebuild`/`dirty_materials`/`face_dirty` flags rather than `materials.is_changed()`,
/// because `AssetEventSystems::track_assets` drains `AssetEvent<DaoCharacter>` by mutably borrowing
/// `Assets<DaoCharacter>`, which would otherwise re-trigger a full rebuild of every character material in the same frame
/// after `sync_character_lights` already synced it.
pub(in crate::render::material) fn flush_character_lights_after_lights(
    materials: ResMut<Assets<DaoCharacter>>,
    lights: ResMut<CharacterLights>,
    buffers: ResMut<Assets<ShaderBuffer>>,
) {
    sync_character_lights_inner(materials, lights, buffers, false);
}

fn write_incremental_ranges(
    queue: &RenderQueue,
    buffer: &bevy::render::render_resource::Buffer,
    src: &[u8],
    revision: u64,
    last_upload: &[std::ops::Range<usize>],
    last: Option<(BufferId, u64)>,
) {
    if let Some((last_id, last_rev)) = last
        && last_id == buffer.id()
        && last_rev.wrapping_add(1) == revision
        && !last_upload.is_empty()
        && last_upload.iter().all(|r| r.end <= src.len())
    {
        for range in last_upload {
            if !range.is_empty() {
                queue.write_buffer(buffer, range.start as u64, &src[range.clone()]);
            }
        }
        return;
    }
    if !src.is_empty() {
        queue.write_buffer(buffer, 0, src);
    }
}

pub(in crate::render::material) fn write_character_lights(
    lights: Extract<Res<CharacterLights>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut last_rows: Local<Option<(BufferId, u64)>>,
    mut last_slices: Local<Option<(BufferId, u64)>>,
) {
    let (Some(rows), Some(slices)) = (
        buffers.get(CHARACTER_LIGHTS.id()),
        buffers.get(CHARACTER_LIGHT_SLICES.id()),
    ) else {
        return;
    };
    let row_bytes = lights.rows.as_flattened();
    let slice_bytes = lights.slices.as_flattened();
    // A late resize reaches PrepareAssets after extraction. Keep the previous pair
    // intact until both allocations fit, including when compaction moved old rows.
    if row_bytes.len() as u64 > rows.buffer.size() || slice_bytes.len() as u64 > slices.buffer.size() {
        return;
    }
    for (gpu, bytes, revision, ranges, last) in [
        (
            rows,
            row_bytes,
            lights.rows_revision,
            &lights.last_rows_upload,
            &mut *last_rows,
        ),
        (
            slices,
            slice_bytes,
            lights.slices_revision,
            &lights.last_slices_upload,
            &mut *last_slices,
        ),
    ] {
        let current = (gpu.buffer.id(), revision);
        if *last != Some(current) {
            write_incremental_ranges(&queue, &gpu.buffer, bytes, revision, ranges, *last);
            *last = Some(current);
        }
    }
}

#[cfg(test)]
mod light_tests {
    use super::super::DaoCharacterUniform;
    use super::super::base_character;
    use super::*;
    use bevy::render::render_resource::ShaderType;

    fn read_slice(buffers: &Assets<ShaderBuffer>, slot: u32) -> [u32; 4] {
        let entries = buffers
            .get(&CHARACTER_LIGHT_SLICES)
            .unwrap()
            .cast_slice::<[u8; SLOT_BYTES]>()
            .unwrap();
        let chunks = entries[slot as usize][0..16].as_chunks::<4>().0;
        std::array::from_fn(|i| u32::from_ne_bytes(chunks[i]))
    }

    fn read_face(buffers: &Assets<ShaderBuffer>, slot: u32) -> (Vec4, [Vec4; 2]) {
        let entries = buffers
            .get(&CHARACTER_LIGHT_SLICES)
            .unwrap()
            .cast_slice::<[u8; SLOT_BYTES]>()
            .unwrap();
        let chunks = entries[slot as usize][16..64].as_chunks::<4>().0;
        let f = |i| f32::from_ne_bytes(chunks[i]);
        (
            Vec4::new(f(0), f(1), f(2), f(3)),
            [Vec4::new(f(4), f(5), f(6), f(7)), Vec4::new(f(8), f(9), f(10), f(11))],
        )
    }

    fn read_rmp(buffers: &Assets<ShaderBuffer>, slot: u32) -> [Vec4; 2] {
        let entries = buffers
            .get(&CHARACTER_LIGHT_SLICES)
            .unwrap()
            .cast_slice::<[u8; SLOT_BYTES]>()
            .unwrap();
        let chunks = entries[slot as usize][64..96].as_chunks::<4>().0;
        let f = |i| f32::from_ne_bytes(chunks[i]);
        [Vec4::new(f(0), f(1), f(2), f(3)), Vec4::new(f(4), f(5), f(6), f(7))]
    }

    #[test]
    fn probe_changes_update_only_the_assigned_slot_and_survive_rebuild() {
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(PostUpdate, sync_character_lights);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<DaoCharacter>>()
            .add(base_character());
        app.update();
        let slot = app.world().resource::<CharacterLights>().slots[&handle.id()] as usize;
        let probe = std::array::from_fn(|i| Vec4::new(i as f32, -1.0, 0.25, 0.5));
        app.world_mut()
            .resource_mut::<Assets<DaoCharacter>>()
            .bypass_change_detection()
            .get_mut_untracked(&handle)
            .unwrap()
            .params
            .irradiance = probe;
        app.world_mut()
            .resource_mut::<CharacterLights>()
            .update_irradiance(handle.id(), &probe);
        app.update();

        let lights = app.world().resource::<CharacterLights>();
        assert_eq!(lights.last_slices_upload.len(), 1);
        assert_eq!(lights.last_slices_upload[0], slot * SLOT_BYTES..(slot + 1) * SLOT_BYTES);
        let check = |app: &App| {
            let buffers = app.world().resource::<Assets<ShaderBuffer>>();
            let rows = buffers
                .get(&CHARACTER_LIGHT_SLICES)
                .unwrap()
                .cast_slice::<[u8; SLOT_BYTES]>()
                .unwrap();
            assert_eq!(rows[0], [0; SLOT_BYTES]);
            let values = rows[slot][96..]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_ne_bytes(*b));
            assert!(values.eq(probe.into_iter().flat_map(|v| v.to_array())));
        };
        check(&app);
        app.world_mut().resource_mut::<CharacterLights>().mark_dirty();
        app.update();
        check(&app);
    }

    #[test]
    fn face_heads_updates_bound_private_material_slot() {
        use super::super::{FaceHead, face_heads};
        use crate::render::render_path::{PathMaterials, Vanilla};

        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(
                PostUpdate,
                (sync_character_lights, face_heads, flush_character_lights_after_lights).chain(),
            );
        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        let original = materials.add(base_character());
        let cloned = materials.get(&original).unwrap().clone();
        let bound = materials.add(cloned.clone());
        let pending = materials.add(cloned);
        let at = Vec3::new(2.0, 3.0, 4.0);
        let head = app.world_mut().spawn(GlobalTransform::from_translation(at)).id();
        // A pending override can precede the deferred MeshMaterial3d replacement.
        app.world_mut().spawn((
            FaceHead {
                head,
                material: original.clone(),
            },
            ViewVisibility::VISIBLE,
            MeshMaterial3d(bound.clone()),
            PathMaterials::new(Vanilla::Character(pending.clone()), None),
        ));
        app.update();
        let lights = app.world().resource::<CharacterLights>();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        for handle in [original, bound, pending] {
            assert_eq!(read_face(buffers, lights.slots[&handle.id()]).0, at.extend(1.0));
        }
    }

    #[test]
    fn packs_unbounded_and_legacy_character_lights_with_stable_slots() {
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(PostUpdate, sync_character_lights);

        app.update();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        assert!(
            buffers.get(&CHARACTER_LIGHTS).unwrap().buffer_size()
                >= (INITIAL_LIGHT_ROWS * CharacterLightData::BYTES) as u64
        );
        assert!(
            buffers.get(&CHARACTER_LIGHT_SLICES).unwrap().buffer_size() >= (INITIAL_SLICE_SLOTS * SLOT_BYTES) as u64
        );
        assert_eq!(read_slice(buffers, 0), [0, 0, 0, 0]);
        assert_eq!(size_of::<CharacterLightData>(), 32);
        assert_eq!(std::mem::offset_of!(CharacterLightData, color), 16);
        // The fog is the scenes' table's (scene_fog.rs) and face head/emotions, rmp and irradiance live in CharacterSlot.
        assert_eq!(DaoCharacterUniform::min_size().get(), 560);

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
            ..base_character()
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

        // Idle frame after slot assignment must NOT mark Assets<DaoCharacter> changed again.
        let tick_after_assign = app
            .world()
            .get_resource_ref::<Assets<DaoCharacter>>()
            .unwrap()
            .last_changed();
        app.update();
        assert_eq!(
            app.world()
                .get_resource_ref::<Assets<DaoCharacter>>()
                .unwrap()
                .last_changed(),
            tick_after_assign
        );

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

        // Face head/emotion updates write straight to the slot storage buffer without marking Assets<DaoCharacter> changed.
        let head = Vec4::new(1.0, 2.0, 3.0, 1.0);
        let emotions = [Vec4::new(0.1, 0.2, 0.3, 0.4), Vec4::new(0.5, 0.6, 0.7, 0.8)];
        app.world_mut()
            .resource_mut::<CharacterLights>()
            .update_face(few.id(), Some(head), emotions);
        app.update();
        assert_eq!(
            app.world()
                .get_resource_ref::<Assets<DaoCharacter>>()
                .unwrap()
                .last_changed(),
            tick_after_assign
        );
        assert_eq!(
            read_face(app.world().resource::<Assets<ShaderBuffer>>(), few_slot),
            (head, emotions)
        );

        // Remote-material parameter updates also write straight to CharacterSlot without marking Assets<DaoCharacter> changed.
        let rmp = [Vec4::new(0.2, 0.5, 1.0, 1.0), Vec4::new(0.45, 2.0, 0.0, 1.0)];
        app.world_mut()
            .resource_mut::<CharacterLights>()
            .update_remote(few.id(), rmp);
        app.update();
        assert_eq!(
            app.world()
                .get_resource_ref::<Assets<DaoCharacter>>()
                .unwrap()
                .last_changed(),
            tick_after_assign
        );
        assert_eq!(read_rmp(app.world().resource::<Assets<ShaderBuffer>>(), few_slot), rmp);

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
        assert_eq!(read_face(buffers, few_slot), (head, emotions));
    }

    #[test]
    fn sparse_disjoint_face_updates_upload_only_touched_slots_and_coalesce_adjacent_runs() {
        let mut ranges = vec![9600..9696, 96..192, 192..288, 96..192, 20_000..25_000];
        coalesce_byte_ranges(&mut ranges, 12_000, MAX_DISJOINT_UPLOADS);
        assert_eq!(ranges, vec![96..288, 9600..9696]);

        // Exceeding `max_runs` collapses to one bounding span.
        let mut many: Vec<_> = (0..40).map(|i| (i * 200)..(i * 200 + 96)).collect();
        coalesce_byte_ranges(&mut many, 100_000, MAX_DISJOINT_UPLOADS);
        assert_eq!(many, vec![0..(39 * 200 + 96)]);

        // End-to-end: updating two distant face slots emits two single-slot upload ranges rather than one huge span.
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(PostUpdate, sync_character_lights);

        let blank = base_character();
        let handles: Vec<_> = {
            let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
            (0..64).map(|_| materials.add(blank.clone())).collect()
        };
        app.update();

        let (first_id, last_id) = (handles[0].id(), handles[63].id());
        let (first_slot, last_slot) = {
            let lights = app.world().resource::<CharacterLights>();
            (lights.slots[&first_id] as usize, lights.slots[&last_id] as usize)
        };
        {
            let mut lights = app.world_mut().resource_mut::<CharacterLights>();
            lights.update_face(first_id, Some(Vec4::new(1.0, 2.0, 3.0, 1.0)), [Vec4::ZERO; 2]);
            lights.update_face(last_id, Some(Vec4::new(4.0, 5.0, 6.0, 1.0)), [Vec4::ZERO; 2]);
        }
        app.update();

        let lights = app.world().resource::<CharacterLights>();
        let mut expected = vec![
            first_slot * SLOT_BYTES..(first_slot + 1) * SLOT_BYTES,
            last_slot * SLOT_BYTES..(last_slot + 1) * SLOT_BYTES,
        ];
        expected.sort_unstable_by_key(|r| r.start);
        assert_eq!(lights.last_slices_upload, expected);
    }
}

#[cfg(test)]
mod growth_tests {
    use super::super::base_character;
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::{
        MainWorld,
        render_resource::{BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode, PollType},
        renderer::{RenderDevice, initialize_renderer},
        settings::Backends,
    };

    fn full_table() -> (MainWorld, Vec<Handle<DaoCharacter>>) {
        let mut world = MainWorld::default();
        world.init_resource::<Assets<ShaderBuffer>>();
        world.init_resource::<CharacterLights>();
        world.init_resource::<Assets<DaoCharacter>>();
        let mut materials = world.resource_mut::<Assets<DaoCharacter>>();
        let mut material = base_character();
        material.params.set_character_lights(
            &[CharacterLightData {
                pos_reach: Vec4::ONE,
                color: Vec4::ONE,
            }; 8],
        );
        let handles = (0..512).map(|_| materials.add(material.clone())).collect();
        world.run_system_once(sync_character_lights).unwrap();
        assert_eq!(world.resource::<CharacterLights>().rows.len(), INITIAL_LIGHT_ROWS);
        (world, handles)
    }

    fn resize_slot(world: &mut World, handle: &Handle<DaoCharacter>, count: usize) {
        world
            .resource_mut::<Assets<DaoCharacter>>()
            .bypass_change_detection()
            .get_mut_untracked(handle.id())
            .unwrap()
            .params
            .set_character_lights(&vec![
                CharacterLightData {
                    pos_reach: Vec4::X,
                    color: Vec4::Y
                };
                count
            ]);
        world.resource_mut::<CharacterLights>().mark_material_dirty(handle.id());
        world.run_system_once(flush_character_lights_after_lights).unwrap();
    }

    #[test]
    fn late_light_growth_compacts_before_reallocating() {
        let (mut world, handles) = full_table();
        resize_slot(&mut world, &handles[1], 7);
        resize_slot(&mut world, &handles[0], 9);
        assert_eq!(
            world
                .resource::<Assets<ShaderBuffer>>()
                .get(&CHARACTER_LIGHTS)
                .unwrap()
                .buffer_size(),
            (INITIAL_LIGHT_ROWS * CharacterLightData::BYTES) as u64
        );
    }

    fn gpu_buffer(device: &RenderDevice, size: usize) -> GpuShaderBuffer {
        let buffer_usage = BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC;
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: size as u64,
            usage: buffer_usage,
            mapped_at_creation: false,
        });
        GpuShaderBuffer {
            buffer,
            label: "character light test".into(),
            buffer_usage,
            had_data: true,
        }
    }

    fn published_count(render: &App, device: &RenderDevice) -> usize {
        let buffers = render.world().resource::<RenderAssets<GpuShaderBuffer>>();
        let rows = buffers.get(CHARACTER_LIGHTS.id()).unwrap();
        let slices = &buffers.get(CHARACTER_LIGHT_SLICES.id()).unwrap().buffer;
        let size = slices.size();
        let queue = render.world().resource::<RenderQueue>();
        let readback = device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(slices, 0, &readback, 0, size);
        let submission = queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |result| send.send(result).unwrap());
        device
            .poll(PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .unwrap();
        receive.recv().unwrap().unwrap();
        let capacity = rows.buffer.size() as usize / CharacterLightData::BYTES;
        slice
            .get_mapped_range()
            .unwrap()
            .as_chunks::<SLOT_BYTES>()
            .0
            .iter()
            .map(|slot| {
                let start = u32::from_ne_bytes(slot[..4].try_into().unwrap()) as usize;
                let count = u32::from_ne_bytes(slot[4..8].try_into().unwrap()) as usize;
                assert!(
                    count == 0 || start + count <= capacity,
                    "{start} + {count} exceeds {capacity} GPU rows"
                );
                count
            })
            .sum()
    }

    #[test]
    #[ignore = "requires a graphics adapter for buffer readback"]
    fn late_light_growth_never_publishes_unavailable_rows() {
        let (world, handles) = full_table();
        let gpu = bevy::tasks::block_on(initialize_renderer(Backends::all(), None, &default()));
        let device = gpu.0;
        let mut buffers = RenderAssets::<GpuShaderBuffer>::default();
        let bytes = INITIAL_LIGHT_ROWS * CharacterLightData::BYTES;
        buffers.insert(CHARACTER_LIGHTS.id(), gpu_buffer(&device, bytes));
        buffers.insert(
            CHARACTER_LIGHT_SLICES.id(),
            gpu_buffer(&device, (handles.len() + 1) * SLOT_BYTES),
        );
        let mut render = App::new();
        render
            .insert_resource(world)
            .insert_resource(gpu.1)
            .insert_resource(buffers)
            .add_systems(Update, write_character_lights);
        render.update();
        assert_eq!(published_count(&render, &device), INITIAL_LIGHT_ROWS);
        resize_slot(&mut render.world_mut().resource_mut::<MainWorld>(), &handles[0], 9);
        render.update();
        assert_eq!(published_count(&render, &device), INITIAL_LIGHT_ROWS);
        render
            .world_mut()
            .resource_mut::<RenderAssets<GpuShaderBuffer>>()
            .insert(CHARACTER_LIGHTS.id(), gpu_buffer(&device, bytes * 2));
        render.update();
        assert_eq!(published_count(&render, &device), INITIAL_LIGHT_ROWS + 1);
    }
}
