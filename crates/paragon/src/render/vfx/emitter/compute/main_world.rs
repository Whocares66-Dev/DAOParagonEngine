//! Prepare particle updates and preserve core's slot order and distance fade.

use super::{
    Ready,
    abi::{GpuFrame, GpuInput},
    mesh::mesh_room,
};
use crate::render::frame_space::vanilla_gamma_enabled;
use crate::render::vfx::emitter::{EmitterSim, fill::vertex_colour};
use crate::vector::{ToCore, ToGlam};
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use paragon_core::rendering::emitter::{
    blueprint::Emitter,
    fade::{DistanceFade, EmitterBounds, EmitterBox},
    fill::{LEAST_BOX_PAD, QuadBudget, evaluate_age_map},
    particle::life_share,
    sim::{Frame, update_runs},
};
use std::{collections::HashMap, sync::atomic::Ordering};

pub(super) const SEED_PARTICLE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Slot {
    source: u32,
    age: f32,
    inv_life: f32,
}

/// Keep the same swap-removal order as core's sprite update. Births occupy the new tail.
fn advance_slots(slots: &mut Vec<Slot>, dt: f32) {
    let mut i = 0;
    while let Some(slot) = slots.get_mut(i) {
        if slot.age >= 0.0 {
            slot.age += dt;
        }
        if slot.age < 0.0 || (slot.inv_life >= 0.0 && slot.age * slot.inv_life >= 1.0) {
            slots.swap_remove(i);
        } else {
            i += 1;
        }
    }
}

#[derive(Default)]
pub(super) struct EmitterState {
    slots: Vec<Slot>,
    fade: DistanceFade,
    bounds: EmitterBounds,
}

#[derive(Default)]
pub(super) struct Update {
    pub(super) frame: GpuFrame,
    pub(super) inputs: Vec<GpuInput>,
}

#[derive(Resource, Default)]
pub(crate) struct GpuVfx {
    pub(super) ready: Ready,
    pub(super) emitters: HashMap<AssetId<Mesh>, EmitterState>,
    pub(super) updates: HashMap<AssetId<Mesh>, Update>,
}

impl GpuVfx {
    pub(crate) fn begin_frame(&mut self, meshes: &Assets<Mesh>) -> bool {
        let ready = self.ready.0.load(Ordering::Acquire);
        self.emitters.retain(|mesh, _| ready && meshes.contains(*mesh));
        self.updates.retain(|mesh, update| {
            update.inputs.clear();
            self.emitters.contains_key(mesh)
        });
        ready
    }

    /// Core continues to supply the lifetime, visibility, and render attributes. The shader
    /// integrates camera-facing sprites whose movement can be reproduced without scene queries.
    pub(crate) fn draw(
        &mut self,
        sim: &EmitterSim,
        emitter: &Emitter,
        frame: &Frame,
        lod_reach: f32,
        tangents: bool,
        target: (&mut Assets<Mesh>, &mut QuadBudget),
    ) -> Option<Aabb> {
        let (meshes, budget) = target;
        let mesh_id = sim.mesh.id();
        let state = self.emitters.entry(mesh_id).or_default();
        let particles = sim.particles();
        let updating = update_runs(emitter.update_only_when_visible, frame.seen, frame.opacity);
        let mut gpu_frame = GpuFrame::new(emitter, sim, frame);
        let step_on_gpu = updating
            && !self
                .updates
                .get(&mesh_id)
                .is_some_and(|update| !update.inputs.is_empty())
            && frame.step.is_finite()
            && frame.step >= 0.0
            && emitter.orientation_behavior == 0
            && !emitter.is_physics_emitter
            && (emitter.particle_inheritance == 0 || emitter.inherit_velocity_instead_of_pos)
            && frame.target.is_none()
            && sim.live().movement_spread == [0.0; 2]
            && gpu_frame.can_rotate_billboards();
        if step_on_gpu {
            advance_slots(&mut state.slots, frame.step);
        } else {
            state.slots.clear();
        }

        let splats = sim
            .splats()
            .iter()
            .flat_map(|splat| splat.vertices.iter().map(|&(position, _)| position));
        let splat_bounds = splats.fold(state.bounds.splats, EmitterBox::grown);
        if splat_bounds != state.bounds.splats {
            state.bounds.splats = splat_bounds;
            state.bounds.bounds = splat_bounds;
            state.bounds.boxed = true;
        }
        state
            .bounds
            .update_emitters(&mut state.fade, frame.real_seconds, frame.eye.at, lod_reach);
        let fills = frame.opacity > 0.0 && (!updating || frame.emit) && !particles.is_empty();
        let granted = if fills {
            budget
                .allocate(usize::from(tangents), particles.len() as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let shown = if !state.fade.hidden && (frame.seen || !emitter.update_only_when_visible) {
            granted
        } else {
            0
        };

        gpu_frame.counts.x = particles.len() as u32;
        gpu_frame.counts.y = shown;
        if shown > 0 {
            gpu_frame.counts.z = mesh_room(meshes, mesh_id, shown)?;
        }

        let live = sim.live();
        let opacity = frame.opacity * state.fade.amount;
        let scale = if tangents { 1.0 } else { frame.scale * frame.scale };
        let mut sort_bounds = EmitterBox::EMPTY;
        let mut fade_bounds = state.bounds.splats;
        let mut pad = LEAST_BOX_PAD;
        let fade_scale = if tangents { 1.0 } else { frame.scale };
        let color_multiplier = Vec4::from_array(live.colour);
        let hdr = !vanilla_gamma_enabled();
        if particles.is_empty() {
            state.slots.clear();
            if let Some(update) = self.updates.get_mut(&mesh_id) {
                update.inputs.clear();
            }
            return None;
        }
        // One update per mesh per submission. Extraction swaps the maps back and forth so
        // each side can fill an existing input vector while the other side owns its frame.
        let update = self.updates.entry(mesh_id).or_default();
        let inputs = &mut update.inputs;
        inputs.clear();
        inputs.reserve(particles.len());
        for (index, p) in particles.iter().enumerate() {
            let source = state
                .slots
                .get(index)
                .filter(|old| old.age == p.age && old.inv_life == p.inv_life);
            let mut input = GpuInput {
                seed: p.into(),
                source: UVec4::splat(source.map_or(SEED_PARTICLE, |slot| slot.source)),
                ..default()
            };
            if index < granted as usize {
                let (color, x, y) = evaluate_age_map(&emitter.age_map, life_share(p));
                let (x, y) = (x * live.scale_x * p.size, y * live.scale_y * p.size);
                fade_bounds = fade_bounds.grown(p.position);
                let (fade_x, fade_y) = (x * fade_scale, y * fade_scale);
                let larger = if fade_y < fade_x { fade_x } else { fade_y };
                if larger.partial_cmp(&pad) != Some(std::cmp::Ordering::Less) {
                    pad = larger;
                }
                input.across = p.axes.a.glam().extend(x * scale);
                input.along = p.axes.b.glam().extend(y * scale);
                input.normal = p.axes.normal.glam().extend(f32::from(tangents));
                input.color = Vec4::from_array(color) * color_multiplier;
                input.color.w *= opacity;
                input.color = vertex_colour(input.color.map(|channel| channel.clamp(0.0, 1.0)), hdr);

                // Component-wise extents of an oriented rectangle, without building its vertices.
                let extent = (p.axes.a * (x * scale)).glam().abs() + (p.axes.b * (y * scale)).glam().abs();
                let center = p.position.glam();
                sort_bounds = sort_bounds
                    .grown((center - extent).core())
                    .grown((center + extent).core());
            }
            inputs.push(input);
        }
        if fills {
            state.bounds.bounds = fade_bounds.padded(pad);
            state.bounds.boxed = true;
        }
        state.slots.clear();
        state.slots.extend(particles.iter().enumerate().map(|(i, p)| Slot {
            source: i as u32,
            age: p.age,
            inv_life: p.inv_life,
        }));
        update.frame = gpu_frame;
        (shown > 0).then(|| Aabb::from_min_max(sort_bounds.min.glam(), sort_bounds.max.glam()))
    }
}

#[cfg(test)]
#[path = "main_world_tests.rs"]
mod tests;
