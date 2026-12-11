//! Transfer the current effects and curve into the render world.

use super::{Blend, Family, FramePlan, SEMANTICS};
use crate::render::enhancements::{BloomMode, DofMode, GraphicsEnhancements};
use crate::render::frame::ColourCurves;
use crate::render::frame_space::srgb_to_linear_rgb;
use bevy::prelude::*;
use bevy::render::Extract;
use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep, PlannedValue};
use std::collections::HashSet;
use std::sync::Arc;

pub(super) fn extract_plan(
    mut plan: ResMut<FramePlan>,
    effects: Extract<Option<Res<FrameEffects>>>,
    curves: Extract<Option<Res<ColourCurves>>>,
    enhancements: Extract<Option<Res<GraphicsEnhancements>>>,
    mut active: Local<bool>,
    mut last_modes: Local<Option<(BloomMode, DofMode)>>,
) {
    let (Some(effects), Some(curves)) = (effects.as_ref(), curves.as_ref()) else {
        if *active {
            *active = false;
            *last_modes = None;
            *plan = FramePlan::default();
        }
        return;
    };
    let modes = enhancements
        .as_ref()
        .map_or((BloomMode::Vanilla, DofMode::Vanilla), |e| (e.bloom, e.dof));
    if *active && !effects.is_changed() && !curves.is_changed() && *last_modes == Some(modes) && !plan.is_added() {
        return;
    }
    *active = true;
    *last_modes = Some(modes);
    *plan = FramePlan::of(effects, curves);
    strip_replaced_effects(&mut plan, modes.0, modes.1);
    linearize_bloom_brightness(&mut plan);
}

pub(super) fn strip_replaced_effects(plan: &mut FramePlan, bloom: BloomMode, dof: DofMode) {
    let replace_bloom = bloom != BloomMode::Vanilla;
    let replace_dof = dof != DofMode::Vanilla;
    if !replace_bloom && !replace_dof {
        return;
    }
    plan.steps.retain(|step| {
        let PlannedStep::Draw(draw) = step else {
            return true;
        };
        let semantic = &SEMANTICS[draw.semantic];
        if replace_bloom
            && matches!(
                semantic.entry,
                "bloom_mask" | "bloom_hblur" | "bloom_vblur" | "bloom_comp"
            )
        {
            return false;
        }
        if replace_dof && semantic.family == Family::Dof {
            return false;
        }
        true
    });
    prune_dead_copies_and_targets(plan);
}

fn prune_dead_copies_and_targets(plan: &mut FramePlan) {
    let mut needed: HashSet<Arc<str>> = HashSet::new();
    let mut keep = vec![false; plan.steps.len()];
    for (index, step) in plan.steps.iter().enumerate().rev() {
        match step {
            PlannedStep::Draw(draw) => {
                keep[index] = true;
                if let Surface::Target(dest) = &draw.into {
                    if SEMANTICS[draw.semantic].blend == Blend::None {
                        needed.remove(dest);
                    } else {
                        needed.insert(dest.clone());
                    }
                }
                for input in &draw.inputs {
                    if let Texture::Target(src) = input {
                        needed.insert(src.clone());
                    }
                }
            }
            PlannedStep::Copy { source, destination } => {
                if let Surface::Target(dest) = destination
                    && needed.remove(dest)
                {
                    keep[index] = true;
                    if let Surface::Target(src) = source {
                        needed.insert(src.clone());
                    }
                }
            }
        }
    }
    let mut keep_iter = keep.into_iter();
    plan.steps.retain(|_| keep_iter.next().unwrap_or(false));

    let mut referenced: HashSet<Arc<str>> = HashSet::new();
    for step in &plan.steps {
        match step {
            PlannedStep::Copy { source, destination } => {
                if let Surface::Target(name) = source {
                    referenced.insert(name.clone());
                }
                if let Surface::Target(name) = destination {
                    referenced.insert(name.clone());
                }
            }
            PlannedStep::Draw(draw) => {
                if let Surface::Target(name) = &draw.into {
                    referenced.insert(name.clone());
                }
                for input in &draw.inputs {
                    if let Texture::Target(name) = input {
                        referenced.insert(name.clone());
                    }
                }
                for value in &draw.values {
                    if let PlannedValue::TargetWidth(name) | PlannedValue::TargetHeight(name) = value {
                        referenced.insert(name.clone());
                    }
                }
            }
        }
    }
    plan.targets.retain(|target| referenced.contains(&target.name));
}

pub(super) fn linearize_bloom_brightness(plan: &mut FramePlan) {
    for step in &mut plan.steps {
        if let PlannedStep::Draw(draw) = step
            && SEMANTICS[draw.semantic].entry == "bloom_mask"
            && let Some(PlannedValue::Literal(brightness)) = draw.values.first_mut()
        {
            // fBrightness is a signed sRGB luma offset. Decode its magnitude as a linear threshold.
            *brightness = srgb_to_linear_rgb(Vec3::splat(brightness.abs()))
                .x
                .copysign(*brightness);
        }
    }
}
