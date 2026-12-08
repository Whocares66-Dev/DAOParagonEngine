//! Uniform packing is independent of render-pass dispatch.

use super::{FramePipelines, FramePlan, FrameTargets, SEMANTICS, SLOTS};
use bevy::prelude::{Vec3, Vec4};
use bevy::render::render_resource::{Extent3d, ShaderType};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use paragon_core::rendering::frame_effects::PlannedDraw;
use paragon_core::rendering::frame_effects::{PlannedStep, PlannedValue};
use std::sync::Arc;

/// A pass's uniform: its floats, as the shaders' `pass.v` holds them.
#[derive(Clone, Copy, Default, ShaderType)]
pub(super) struct PassValues {
    v: [Vec4; SLOTS / 4],
}

impl PassValues {
    pub(super) fn pack(
        draw: &PlannedDraw,
        main: Extent3d,
        curve_white: Vec3,
        size_of: impl Fn(&Arc<str>) -> (u32, u32),
    ) -> Self {
        let mut floats = [0.0; SLOTS];
        for (slot, value) in floats.iter_mut().zip(&draw.values) {
            *slot = match value {
                PlannedValue::Literal(v) => *v,
                PlannedValue::Width => main.width as f32,
                PlannedValue::Height => main.height as f32,
                PlannedValue::TargetWidth(name) => size_of(name).0 as f32,
                PlannedValue::TargetHeight(name) => size_of(name).1 as f32,
            };
        }
        if let Some(vertex) = SEMANTICS[draw.semantic].vertex {
            vertex(&mut floats);
        }
        if SEMANTICS[draw.semantic].entry == "grade" {
            floats[20..23].copy_from_slice(&curve_white.to_array());
        }
        Self {
            v: std::array::from_fn(|i| Vec4::from_slice(&floats[i * 4..i * 4 + 4])),
        }
    }
}

impl FramePipelines {
    pub(super) fn prepare_values(
        &mut self,
        plan: &FramePlan,
        targets: &FrameTargets,
        main: Extent3d,
        device: &RenderDevice,
        queue: &RenderQueue,
    ) {
        let size_of = |name: &Arc<str>| targets.1.get(name).copied().unwrap_or((0, 0));
        self.values.clear();
        self.offsets.clear();
        for step in &plan.steps {
            let PlannedStep::Draw(draw) = step else {
                self.offsets.push(0);
                continue;
            };
            let values = PassValues::pack(draw, main, plan.curve.white, size_of);
            let offset = self.values.push(&values);
            self.offsets.push(offset);
        }
        self.values.write_buffer(device, queue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::grade::matrix;
    use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};

    fn draw(semantic: usize, values: Vec<PlannedValue>) -> PlannedDraw {
        PlannedDraw {
            semantic,
            into: Surface::BackBuffer,
            inputs: [Texture::None, Texture::None],
            values,
        }
    }

    #[test]
    fn dimensions_and_literal_values_keep_their_slots_and_zero_padding() {
        let draw = draw(
            0,
            vec![
                PlannedValue::Literal(0.25),
                PlannedValue::Width,
                PlannedValue::Height,
                PlannedValue::TargetWidth("half".into()),
                PlannedValue::TargetHeight("half".into()),
                PlannedValue::TargetWidth("missing".into()),
            ],
        );
        let values = PassValues::pack(
            &draw,
            Extent3d {
                width: 800,
                height: 600,
                depth_or_array_layers: 1,
            },
            Vec3::ONE,
            |name| {
                if name.as_ref() == "half" { (400, 300) } else { (0, 0) }
            },
        );
        assert_eq!(values.v[0], Vec4::new(0.25, 800.0, 600.0, 400.0));
        assert_eq!(values.v[1], Vec4::new(300.0, 0.0, 0.0, 0.0));
        assert!(values.v[2..].iter().all(|v| *v == Vec4::ZERO));
    }

    #[test]
    fn grade_packs_the_loaded_curve_white_after_the_hsl_rows() {
        let semantic = SEMANTICS.iter().position(|s| s.entry == "grade").unwrap();
        let draw = draw(semantic, [0.0, 1.0, 1.0, 1.0].map(PlannedValue::Literal).to_vec());
        let white = Vec3::new(0.52, 0.54, 0.40);
        let values = PassValues::pack(&draw, Extent3d::default(), white, |_| (0, 0));
        assert_eq!(values.v[5], white.extend(0.0));
    }

    #[test]
    fn matrix_packing_preserves_fade_values_and_appends_shader_rows() {
        let semantic = SEMANTICS
            .iter()
            .position(|s| s.name == "HSLMatrixFade")
            .expect("matrix fade");
        let draw = draw(
            semantic,
            [0.0, 1.0, 1.0, 1.0, 0.25, 2.0, -1.0, 3.0]
                .map(PlannedValue::Literal)
                .to_vec(),
        );
        let values = PassValues::pack(&draw, Extent3d::default(), Vec3::ONE, |_| (0, 0));
        assert_eq!(values.v[1], Vec4::new(0.25, 2.0, -1.0, 3.0));
        for (actual, expected) in values.v[2..5].iter().zip(matrix(0.0, 1.0, 1.0, 1.0)) {
            assert!((*actual - expected).abs().max_element() < 1e-5);
        }
        assert_eq!(values.v[5], Vec4::ZERO);
    }
}
