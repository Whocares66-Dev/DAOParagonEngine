//! Transfer the current effects and curve into the render world.

use super::{Family, FramePlan, SEMANTICS};
use crate::render::enhancements::{BloomMode, DofMode, GraphicsEnhancements};
use crate::render::frame::ColourCurves;
use crate::render::frame_space::srgb_to_linear_rgb;
use bevy::prelude::*;
use bevy::render::Extract;
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep, PlannedValue};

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
