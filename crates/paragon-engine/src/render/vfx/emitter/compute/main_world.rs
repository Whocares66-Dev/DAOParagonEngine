//! Prepare visible sprite quad inputs from CPU-simulated particles and track distance fade.

use super::{
    Ready,
    abi::{GpuFrame, GpuInput},
    mesh::mesh_room,
};
use crate::render::frame_space::sanitize_authored_scalar;
use crate::render::vfx::emitter::EmitterSim;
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

#[derive(Default)]
pub(super) struct EmitterState {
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

    /// Packs CPU-simulated render attributes for only the visible (`shown`) quads so the GPU
    /// compute shader expands them directly into Bevy's packed mesh vertex buffer.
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

        let live = sim.live();
        let mut fade_bounds = state.bounds.splats;
        let mut pad = LEAST_BOX_PAD;
        let fade_scale = if tangents { 1.0 } else { frame.scale };

        if shown == 0 {
            if fills {
                for p in &particles[..granted as usize] {
                    let (_, x, y) = evaluate_age_map(&emitter.age_map, life_share(p));
                    let (x, y) = (x * live.scale_x * p.size, y * live.scale_y * p.size);
                    fade_bounds = fade_bounds.grown(p.position);
                    let (fade_x, fade_y) = (x * fade_scale, y * fade_scale);
                    let larger = if fade_y < fade_x { fade_x } else { fade_y };
                    if larger.partial_cmp(&pad) != Some(std::cmp::Ordering::Less) {
                        pad = larger;
                    }
                }
                state.bounds.bounds = fade_bounds.padded(pad);
                state.bounds.boxed = true;
            }
            if let Some(update) = self.updates.get_mut(&mesh_id) {
                update.inputs.clear();
            }
            return None;
        }

        let mesh_quads = mesh_room(meshes, mesh_id, shown)?;
        let opacity = frame.opacity * state.fade.amount;
        let scale = if tangents { 1.0 } else { frame.scale * frame.scale };
        let mut sort_bounds = EmitterBox::EMPTY;
        let color_multiplier = Vec4::from_array(live.colour);

        // One update per mesh per submission. Extraction swaps the maps back and forth so
        // each side can fill an existing input vector while the other side owns its frame.
        let update = self.updates.entry(mesh_id).or_default();
        let inputs = &mut update.inputs;
        inputs.clear();
        inputs.reserve(shown as usize);
        for p in &particles[..shown as usize] {
            let (color, x, y) = evaluate_age_map(&emitter.age_map, life_share(p));
            let (x, y) = (x * live.scale_x * p.size, y * live.scale_y * p.size);
            fade_bounds = fade_bounds.grown(p.position);
            let (fade_x, fade_y) = (x * fade_scale, y * fade_scale);
            let larger = if fade_y < fade_x { fade_x } else { fade_y };
            if larger.partial_cmp(&pad) != Some(std::cmp::Ordering::Less) {
                pad = larger;
            }
            let mut color = Vec4::from_array(color) * color_multiplier;
            color.w *= opacity;
            let color = color.map(|channel| sanitize_authored_scalar(channel).clamp(0.0, 1.0));

            let center = p.position.glam();
            inputs.push(GpuInput {
                position_frame: center.extend(p.frame),
                across: p.axes.a.glam().extend(x * scale),
                along: p.axes.b.glam().extend(y * scale),
                normal: p.axes.normal.glam().extend(f32::from(tangents)),
                color,
            });

            // Component-wise extents of an oriented rectangle, without building its vertices.
            let extent = (p.axes.a * (x * scale)).glam().abs() + (p.axes.b * (y * scale)).glam().abs();
            sort_bounds = sort_bounds
                .grown((center - extent).core())
                .grown((center + extent).core());
        }
        state.bounds.bounds = fade_bounds.padded(pad);
        state.bounds.boxed = true;
        update.frame = GpuFrame {
            counts: UVec4::new(shown, mesh_quads, 0, 0),
        };
        Some(Aabb::from_min_max(sort_bounds.min.glam(), sort_bounds.max.glam()))
    }
}

#[cfg(test)]
#[path = "main_world_tests.rs"]
mod tests;
