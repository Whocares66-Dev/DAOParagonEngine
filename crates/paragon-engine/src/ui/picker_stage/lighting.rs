//! Stage lights and atmosphere on the clones, plus the party entry tint.

use super::{PickerClone, pose::PickerPose};
use crate::render::frame_space::srgb_to_linear_rgb;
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
    mut fogs: ResMut<crate::render::material::scene_fog::SceneFogs>,
) {
    use crate::render::material::scene_fog::FogScene;

    let Ok(set) = sets.single() else { return };
    if figures.is_empty() {
        return;
    }
    // StageSet supplies ambient and fills through uniform_rgb, and fog through area_look.
    // Both paths decode into linear light at load time, so only the authored entry tint needs decoding here.
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    // The stage's fog is its scene's row; the clones' materials name that row.
    if fogs.bypass_change_detection().set(FogScene::PickerStage, set.fog) {
        fogs.set_changed();
    }
    let fog_scene = FogScene::PickerStage.uniform();
    for (figure, pose) in &figures {
        let state = pose.map_or(0, |p| p.state);
        // RefreshTint replaces both RGB and alpha. Convert the authored RGB once for the whole clone.
        let tint = entry_tint(state);
        for part in children.iter_descendants(figure) {
            if let Ok(handle) = materials.get(part)
                && let Some(existing) = characters.get(&handle.0)
            {
                let mut next = existing.params.clone();
                crate::ui::portrait::light(&mut next, &lights);
                next.ambient = set.ambient.extend(next.ambient.w);
                next.tint = tint;
                next.fog_scene = fog_scene;
                if next != existing.params
                    && let Some(mut material) = characters.get_mut(&handle.0)
                {
                    material.params = next;
                }
            }
            if let Ok(handle) = static_materials.get(part)
                && let Some(material) = statics.get(&handle.0)
                && (material.params.tint != tint || material.params.fog_scene != fog_scene)
                && let Some(mut material) = statics.get_mut(&handle.0)
            {
                material.params.tint = tint;
                material.params.fog_scene = fog_scene;
            }
        }
    }
}

fn entry_tint(state: i32) -> Vec4 {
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
    tint_in_frame(authored)
}

fn tint_in_frame([r, g, b, alpha]: [f32; 4]) -> Vec4 {
    srgb_to_linear_rgb(Vec3::new(r, g, b)).extend(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_tint_decodes_rgb_and_preserves_alpha_in_hdr() {
        let authored = [-0.0, 0.5, 1.5, 0.85];
        let hdr = tint_in_frame(authored);
        assert_eq!(hdr.truncate(), srgb_to_linear_rgb(Vec3::new(-0.0, 0.5, 1.5)));
        assert_eq!(hdr.w.to_bits(), authored[3].to_bits());
    }
}
