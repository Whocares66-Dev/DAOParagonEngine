//! Transfer the current effects and curve into the render world.

use super::{FramePlan, SEMANTICS};
use crate::render::frame::ColourCurves;
use crate::render::frame_space::srgb_to_linear_rgb;
use bevy::prelude::*;
use bevy::render::Extract;
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep, PlannedValue};

pub(super) fn extract_plan(
    mut plan: ResMut<FramePlan>,
    effects: Extract<Option<Res<FrameEffects>>>,
    curves: Extract<Option<Res<ColourCurves>>>,
    mut active: Local<bool>,
) {
    let (Some(effects), Some(curves)) = (effects.as_ref(), curves.as_ref()) else {
        if *active {
            *active = false;
            *plan = FramePlan::default();
        }
        return;
    };
    if *active && !effects.is_changed() && !curves.is_changed() && !plan.is_added() {
        return;
    }
    *active = true;
    *plan = FramePlan::of(effects, curves);
    linearize_bloom_brightness(&mut plan);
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
