//! Stage atmosphere for the rooms and figures, plus the party entry lights and tint.

use super::{PickerClone, pose::PickerPose};
use crate::render::material::{
    character::DaoCharacter,
    scene_fog::FogScene,
    static_mesh::DaoStatic,
    terrain::{DaoTerrain, DaoVista},
    water::{DaoFlowingWater, DaoWater},
};
use crate::render::render_path::{PathMaterials, Vanilla};
use bevy::prelude::*;

/// Room loading shares the level material cache. Once the stage hierarchy is complete,
/// give each distinct fogged material a stage copy, retaining the mesh's instance and lamps.
fn bind_room_fog(
    In(root): In<Entity>,
    mut commands: Commands,
    children: Query<&Children>,
    mut paths: Query<&mut PathMaterials>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut terrains: ResMut<Assets<DaoTerrain>>,
    mut vistas: ResMut<Assets<DaoVista>>,
    mut waters: ResMut<Assets<DaoWater>>,
    mut flows: ResMut<Assets<DaoFlowingWater>>,
) {
    use std::collections::{HashMap, hash_map::Entry};

    let mut copies = HashMap::new();
    for part in children.iter_descendants(root) {
        let Ok(mut path) = paths.get_mut(part) else { continue };
        macro_rules! stage_copy {
            ($assets:ident, $handle:ident, $family:ident) => {{
                let Some(material) = $assets.get($handle) else {
                    continue;
                };
                // Water and characters authored without fog keep the disabled row.
                if material.params.fog_scene != FogScene::Level.uniform() {
                    continue;
                }
                match copies.entry($handle.id().untyped()) {
                    Entry::Occupied(entry) => Vanilla::clone(entry.get()),
                    Entry::Vacant(entry) => {
                        let mut own = material.clone();
                        own.params.fog_scene = FogScene::PickerStage.uniform();
                        entry.insert(Vanilla::$family($assets.add(own))).clone()
                    }
                }
            }};
        }
        path.vanilla = match &path.vanilla {
            Vanilla::Static(h) => stage_copy!(statics, h, Static),
            Vanilla::Character(h) => stage_copy!(characters, h, Character),
            Vanilla::Terrain(h) => stage_copy!(terrains, h, Terrain),
            Vanilla::Vista(h) => stage_copy!(vistas, h, Vista),
            Vanilla::Water(h) => stage_copy!(waters, h, Water),
            Vanilla::FlowingWater(h) => stage_copy!(flows, h, FlowingWater),
            _ => continue,
        };
        // Let apply_materials bind the replacement even on the room's spawn frame.
        commands
            .entity(part)
            .remove::<crate::render::render_path::AppliedMaterial>();
    }
}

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
    mut commands: Commands,
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    sets: Query<(Entity, Ref<crate::world::level::stage_set::StageSet>)>,
    figures: Query<(Entity, &PickerClone, Option<&PickerPose>)>,
    children: Query<&Children>,
    materials: Query<&MeshMaterial3d<DaoCharacter>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    static_materials: Query<&MeshMaterial3d<DaoStatic>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut fogs: ResMut<crate::render::material::scene_fog::SceneFogs>,
) {
    let Ok((root, set)) = sets.single() else { return };
    if set.is_added() {
        commands.run_system_cached_with(bind_room_fog, root);
    }
    if fogs.bypass_change_detection().set(FogScene::PickerStage, set.fog) {
        fogs.set_changed();
    }
    if figures.is_empty() {
        return;
    }
    let hovered = tree
        .as_deref()
        .and_then(|t| t.lock().picker.as_ref().and_then(|p| p.over.as_ref().map(|o| o.0)));
    // StageSet supplies ambient, fills, and fog in sanitized authored RGB (matching the shader ABI).
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    let fog_scene = FogScene::PickerStage.uniform();
    for (figure, clone, pose) in &figures {
        let state = pose.map_or(0, |p| p.state);
        // `RedrawMouseOverTint` (0x007658E0) applies the warm-gold highlight `[120/255, 100/255, 50/255]` at alpha 0
        // to hovered entries (or clears to black/0 for unavailable/suspended companions); otherwise `RefreshTint` sets
        // both RGB and alpha from entry state.
        let tint = entry_tint(state, hovered == Some(clone.0));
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

fn entry_tint(state: i32, hovered: bool) -> Vec4 {
    use paragon_core::game::party::picker_entry::{redraw_mouse_over_tint, refresh_tint};
    use paragon_core::rendering::scene_object::ObjectTint;

    let mut tint = ObjectTint {
        rgb: [0.0; 3],
        alpha: 0.0,
    };
    let mut authored = if hovered {
        redraw_mouse_over_tint(&mut tint, state)
    } else {
        refresh_tint(&mut tint, state)
    };
    paragon_core::physics::object_node::set_tint_color(&mut authored);
    Vec4::from_array(authored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_room_static_uses_picker_fog_row() {
        use crate::render::material::{
            character::base_character,
            scene_fog::{SceneFogRow, SceneFogs},
            static_mesh::DaoStaticParams,
        };
        use crate::render::render_path::{apply_materials, insert_rendered_mesh};
        use crate::world::level::stage_set::StageSet;

        let mut app = App::new();
        app.init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoTerrain>>()
            .init_resource::<Assets<DaoVista>>()
            .init_resource::<Assets<DaoWater>>()
            .init_resource::<Assets<DaoFlowingWater>>()
            .init_resource::<SceneFogs>()
            .add_systems(Update, lighting)
            .add_systems(PostUpdate, apply_materials);
        let world = app.world_mut();
        let fog = Some((Vec3::X, 0.3, 0.4));
        let stage = world.spawn(StageSet { fog, ..default() }).id();
        world.spawn(PickerClone(1));
        let room = world.spawn(ChildOf(stage)).id();
        let level = world.spawn_empty().id();
        let shared = world.resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            origin: None,
            params: DaoStaticParams {
                fog_scene: FogScene::Level.uniform(),
                ..default()
            },
            instances: default(),
            decal: default(),
            lightmap: default(),
            normal_map: default(),
            specular_mask: default(),
            emissive_mask: default(),
            reflection: default(),
            relief_map: default(),
            pbr_mask: default(),
            state: crate::render::state::Draw::opaque(),
            order: 0.0,
            orders: default(),
        });
        let no_fog = world.resource_mut::<Assets<DaoCharacter>>().add(base_character());
        let figure = world
            .spawn((
                ChildOf(room),
                PathMaterials::new(Vanilla::Character(no_fog.clone()), None),
            ))
            .id();
        let [backdrop, second, ordinary] = [room, room, level].map(|parent| {
            let mut commands = world.commands();
            let mut mesh = commands.spawn(ChildOf(parent));
            insert_rendered_mesh(
                &mut mesh,
                Mesh3d::default(),
                PathMaterials::new(Vanilla::Static(shared.clone()), Some(7)),
                false,
            );
            mesh.id()
        });
        world.flush();
        for colour in [Vec3::Y, Vec3::Z] {
            app.world_mut()
                .resource_mut::<SceneFogs>()
                .set(FogScene::Level, Some((colour, 0.2, 0.5)));
            app.update();
            let world = app.world();
            let row = |mesh| {
                let bound = &world.get::<MeshMaterial3d<DaoStatic>>(mesh).unwrap().0;
                let path = world.get::<PathMaterials>(mesh).unwrap();
                assert_eq!(path.instance, Some(7));
                assert!(matches!(&path.vanilla, Vanilla::Static(h) if h == bound));
                world
                    .resource::<Assets<DaoStatic>>()
                    .get(bound)
                    .unwrap()
                    .params
                    .fog_scene
            };
            assert_eq!(row(ordinary), FogScene::Level.uniform());
            assert_eq!(row(backdrop), FogScene::PickerStage.uniform());
            assert_eq!(
                world.get::<MeshMaterial3d<DaoStatic>>(backdrop).unwrap().0,
                world.get::<MeshMaterial3d<DaoStatic>>(second).unwrap().0
            );
            assert_eq!(world.get::<MeshMaterial3d<DaoCharacter>>(figure).unwrap().0, no_fog);
            assert_eq!(
                world.resource::<SceneFogs>().row(FogScene::PickerStage),
                SceneFogRow::of(fog)
            );
        }
    }

    #[test]
    fn entry_tint_stays_authored_srgb_for_tint_divide() {
        use paragon_core::game::party::picker_entry::PICKER_MOUSE_OVER_TINT_COLOUR;

        let tint = entry_tint(0, false);
        assert!(tint.x.is_finite() && tint.y.is_finite() && tint.z.is_finite() && tint.w.is_finite());

        // Unavailable follower (state 3) dims with alpha 0.85, cleared to black/0.0 when hovered (0x007658E0).
        let dimmed = entry_tint(3, false);
        let hovered_unavailable = entry_tint(3, true);
        assert!(
            (dimmed.w - 0.85).abs() < 1e-5,
            "expected unavailable dim, got {dimmed:?}"
        );
        assert_eq!(hovered_unavailable, Vec4::ZERO);

        // Active / available / locked followers receive the warm-gold hover tint [120/255, 100/255, 50/255] at alpha 0.
        let expected_gold = Vec4::new(
            PICKER_MOUSE_OVER_TINT_COLOUR[0],
            PICKER_MOUSE_OVER_TINT_COLOUR[1],
            PICKER_MOUSE_OVER_TINT_COLOUR[2],
            0.0,
        );
        for state in [1, 2, 7] {
            assert_eq!(entry_tint(state, true), expected_gold, "state {state}");
            assert_eq!(entry_tint(state, false), Vec4::ZERO, "state {state} unhovered");
        }
    }
}
