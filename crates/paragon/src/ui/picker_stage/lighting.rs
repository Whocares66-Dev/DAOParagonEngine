//! Stage lights and atmosphere on the clones, plus the party entry tint.

use super::{PickerClone, pose::PickerPose};
use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use bevy::prelude::*;

/// The stage's lights on the figures' character materials: the three figure lights of the stage level's `_lc` layout
/// (oth999d_0_lc, affect domain 1: char_001 to char_003) and its layout's ambient, as the engine's light list gives a
/// figure in that area. The rest (no sun in a room level; the probe near black) is as `gui_portrait::light` leaves it.
/// And the entry's tint (core's `refresh_tint`, `PartyPickerEntry::RefreshTint` 0x00765830, and its twin 0x00765950, to
/// `SetTint` 0x00765470: the model's `SetTintColor` 0x00A5D730 and `SetColorAlpha` 0x00A5D780, `Object::SetTintColor`
/// 0x00546920 and `SetTintAlpha` 0x00546970, `ApplyTintColor` 0x005452C0, each mesh node's
/// `ObjectNodeMesh::SetTintColor` 0x0055A970): the material's mml_vTintColor, which the character shaders divide the
/// colour by (rgb) and fade (alpha). The tint reaches the wielded models too (core's `set_tint`): a weapon's static
/// materials take it as the body's character materials do.
pub(super) fn lighting(
    sets: Query<&crate::world::level::stage_set::StageSet>,
    figures: Query<(Entity, Option<&PickerPose>), With<PickerClone>>,
    children: Query<&Children>,
    materials: Query<&MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    static_materials: Query<&MeshMaterial3d<crate::render::material::static_mesh::DaoStatic>>,
    mut statics: ResMut<Assets<crate::render::material::static_mesh::DaoStatic>>,
) {
    let Ok(set) = sets.single() else { return };
    if figures.is_empty() {
        return;
    }
    let vanilla_gamma = vanilla_gamma_enabled();
    // StageSet supplies ambient and fills through uniform_rgb, and fog through area_look.
    // Both paths use frame_space at load time, so only the authored entry tint needs decoding here.
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    let (fog_colour, fog_cap, fog_enabled) = set.fog.map_or((Vec4::ZERO, 0.0, 0.0), |(colour, intensity, cap)| {
        (colour.extend(intensity * intensity), 1.0 - cap, 1.0)
    });
    for (figure, pose) in &figures {
        let state = pose.map_or(0, |p| p.state);
        // RefreshTint replaces both RGB and alpha. Convert the authored RGB once for the whole clone.
        let tint = entry_tint(state, vanilla_gamma);
        for part in children.iter_descendants(figure) {
            if let Ok(handle) = materials.get(part)
                && let Some(mut material) = characters.get_mut(&handle.0)
            {
                crate::ui::portrait::light(&mut material.params, &lights);
                material.params.ambient = set.ambient.extend(material.params.ambient.w);
                material.params.tint = tint;
                material.params.fog_colour = fog_colour;
                material.params.fog.x = fog_cap;
                material.params.fog.y = fog_enabled;
            }
            if let Ok(handle) = static_materials.get(part)
                && let Some(material) = statics.get(&handle.0)
                && (material.params.tint != tint
                    || material.params.fog_colour != fog_colour
                    || material.params.fog.x != fog_cap
                    || material.params.fog.y != fog_enabled)
                && let Some(mut material) = statics.get_mut(&handle.0)
            {
                material.params.tint = tint;
                material.params.fog_colour = fog_colour;
                material.params.fog.x = fog_cap;
                material.params.fog.y = fog_enabled;
            }
        }
    }
}

fn entry_tint(state: i32, vanilla_gamma: bool) -> Vec4 {
    use paragon_core::game::party::picker_entry::refresh_tint;
    use paragon_core::rendering::scene_object::ObjectTint;

    let mut authored = refresh_tint(
        &mut ObjectTint {
            rgb: [0.0; 3],
            alpha: 0.0,
        },
        state,
    );
    paragon_core::physics::object_node::set_tint_color(&mut authored);
    tint_in_frame(authored, vanilla_gamma)
}

fn tint_in_frame([r, g, b, alpha]: [f32; 4], vanilla_gamma: bool) -> Vec4 {
    let rgb = Vec3::new(r, g, b);
    if vanilla_gamma { rgb } else { srgb_to_linear_rgb(rgb) }.extend(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_tint_decodes_rgb_and_preserves_alpha_in_hdr() {
        let authored = [-0.0, 0.5, 1.5, 0.85];
        let vanilla = tint_in_frame(authored, true);
        assert_eq!(vanilla.to_array().map(f32::to_bits), authored.map(f32::to_bits));

        let hdr = tint_in_frame(authored, false);
        assert_eq!(hdr.truncate(), srgb_to_linear_rgb(vanilla.truncate()));
        assert_eq!(hdr.w.to_bits(), vanilla.w.to_bits());
        assert_ne!(hdr.truncate(), vanilla.truncate());
    }
}
