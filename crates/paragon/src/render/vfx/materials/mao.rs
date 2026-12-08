//! Resolve a material object's selected pass and merged parameters.

use super::set_variation_tint;
use bevy::{math::Vec4, platform::collections::HashMap};

pub(super) struct LoadedMao {
    pub(super) mao: paragon_assets::Mao,
    pub(super) semantic: String,
    pub(super) pixel: String,
    pub(super) vertex: String,
    pub(super) state: String,
    pub(super) values: HashMap<String, String>,
}

impl LoadedMao {
    pub(super) fn texture(&self, slot: &str) -> Option<String> {
        self.mao
            .textures()
            .into_iter()
            .find(|t| t.slot.eq_ignore_ascii_case(slot))
            .map(|t| t.resource)
    }

    pub(super) fn float(&self, name: &str, default: f32) -> f32 {
        self.values
            .get(&name.to_ascii_lowercase())
            .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
            .unwrap_or(default)
    }

    pub(super) fn user_colour(&self, tint: Option<Vec4>, use_variation_tint: bool) -> Vec4 {
        let own = self
            .values
            .get("mml_vusercolormultiplier")
            .and_then(|v| crate::render::material::vector(v));
        set_variation_tint(tint, use_variation_tint, own).unwrap_or(Vec4::ONE)
    }
}

/// Reads `<object>.mao` and resolves its material definition pass, shader family names, and merged parameter values.
pub(super) fn load_mao_pass(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    object: &str,
) -> Result<LoadedMao, String> {
    let mao = install
        .read(&format!("{object}.mao"))
        .and_then(|b| paragon_assets::Mao::parse(&b))
        .map_err(|e| format!("{object}.mao: {e}"))?;
    let semantic = mao.semantic();
    let pass = definitions
        .pass(&mao.material(), &semantic)
        .map_err(|e| format!("{object}.mao's pass: {e}"))?;
    let values = crate::render::material::parameter_values(&pass.parameters, &mao.parameters(), &[]);
    Ok(LoadedMao {
        mao,
        semantic,
        pixel: paragon_core::rendering::material_instance::family_shader(&pass.pixel_shader.to_ascii_lowercase())
            .to_owned(),
        vertex: pass.vertex_shader.to_ascii_lowercase(),
        state: pass.state.clone(),
        values,
    })
}
