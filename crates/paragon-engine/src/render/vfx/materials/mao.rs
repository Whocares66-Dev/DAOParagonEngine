//! Resolve a material object's selected pass and merged parameters.

use super::set_variation_tint;
use bevy::{math::Vec4, platform::collections::HashMap};

pub(super) struct LoadedMao {
    pub(super) mao: std::sync::Arc<paragon_assets::Mao>,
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
            .or_else(|| self.values.get(&slot.to_ascii_lowercase()).cloned())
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

/// [`load_mao_pass_at`] for the material definition's pass 0.
pub(super) fn load_mao_pass(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    object: &str,
) -> Result<LoadedMao, String> {
    load_mao_pass_at(install, definitions, object, 0)
}

/// The material object `object` names (`MaterialObjectManager::GetObject` 0x004F78E0, core's `get_object`: its own,
/// else `Default_Miss01`'s) and its material definition's pass `index`, shader family names, and merged parameters.
pub(super) fn load_mao_pass_at(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    object: &str,
    index: u32,
) -> Result<LoadedMao, String> {
    let mao = paragon_core::rendering::material_instance::get_object(&mut EffectObjects(install), object)
        .ok_or_else(|| format!("{object}.mao: no material object"))?;
    let semantic = mao.semantic();
    let pass = definitions
        .pass_at(&mao.material(), &semantic, index)
        .map_err(|e| format!("{object}.mao's pass {index}: {e}"))?;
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

/// The effects' material objects, each read as it is asked for: the effect library keeps what it makes of them.
struct EffectObjects<'a>(&'a paragon_assets::Index);

impl paragon_core::rendering::material_instance::MaterialObjectManager for EffectObjects<'_> {
    type Object = std::sync::Arc<paragon_assets::Mao>;

    fn find(&self, _: &str) -> Option<Self::Object> {
        None
    }

    /// Part of `MaterialObjectManager::Load` (0x004F72D0): the resource core's `material_object_resource` finds
    /// (".mao.xml" before ".mao"), parsed.
    fn load(&mut self, name: &str) -> Option<Self::Object> {
        let file = paragon_core::rendering::material_instance::material_object_resource(name, |n| self.0.has(n))?;
        let bytes = self.0.read(&file).ok()?;
        paragon_assets::Mao::parse(&bytes).ok().map(std::sync::Arc::new)
    }

    fn register(&mut self, _: &str, _: Self::Object) {}
}
