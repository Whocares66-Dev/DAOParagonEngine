//! Area and cutscene fog parameters for VFX materials.

use super::VfxMaterial;
use crate::render::material::effects::{DaoVfx, DaoVfxParams};
use crate::render::render_path::{AreaLook, FogOverride};
use crate::render::vfx::asset::EffectLibrary;
use bevy::prelude::*;

pub(super) fn fog_values(look: &AreaLook) -> (Vec4, f32) {
    fog_parameters(look.fog)
}

fn fog_parameters(fog: Option<(Vec3, f32, f32)>) -> (Vec4, f32) {
    if let Some((colour, intensity, cap)) = fog {
        (colour.extend(intensity * intensity), 1.0 - cap)
    } else {
        (Vec4::ZERO, 0.0)
    }
}

/// The level's fog in a VFX material: mml_vFogParams as the level's shaders take it.
pub(super) fn fog_into(params: &mut DaoVfxParams, look: &AreaLook) {
    let (colour, cap) = fog_values(look);
    params.fog_colour = colour;
    params.misc.x = cap;
}

/// A new area's fog in every VFX material read.
pub(crate) fn fog_to_materials(
    look: Res<AreaLook>,
    over: Res<FogOverride>,
    library: Res<EffectLibrary>,
    mut materials: ResMut<Assets<DaoVfx>>,
) {
    if !look.is_changed() && !over.is_changed() {
        return;
    }
    // The area and the cutscene supply fog in the frame's working space.
    let (colour, cap) = fog_parameters(look.fog_now(&over));
    let colour_bits = colour.to_array().map(f32::to_bits);
    for material in library.materials.values().flatten() {
        let VfxMaterial::Sprite(handle) = material else {
            continue;
        };
        // AssetMut emits a modification only when mutably dereferenced.
        if let Some(mut m) = materials.get_mut(handle)
            && (m.params.fog_colour.to_array().map(f32::to_bits) != colour_bits
                || m.params.misc.x.to_bits() != cap.to_bits())
        {
            m.params.fog_colour = colour;
            m.params.misc.x = cap;
        }
    }
}
