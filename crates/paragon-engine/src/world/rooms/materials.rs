//! Room-owned materials and their darkness fades.

use super::{RoomMember, RoomNode, RoomVisibility};
use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::LevelLights;
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::rooms::room_shown;

/// A member whose materials are its room's own copies.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(super) struct RoomCloned;

/// The clones of a room's materials that carry its darkness.
enum RoomMaterial {
    Static(AssetId<DaoStatic>),
    Character(AssetId<DaoCharacter>),
    Standard(AssetId<StandardMaterial>, LinearRgba, LinearRgba),
}

#[derive(Default)]
struct RoomMaterials {
    copies: Vec<RoomMaterial>,
    applied: Option<f32>,
}

/// A room's own copies of the materials its meshes use (a material is shared by rooms, a darkness is a room's), and
/// the darkness last given them.
#[derive(Resource, Default)]
pub(crate) struct RoomLook {
    copies: HashMap<(i32, UntypedAssetId), UntypedHandle>,
    by_room: HashMap<i32, RoomMaterials>,
    level: String,
}

impl RoomLook {
    /// Drops all room-cloned material handles so a level teardown releases its material assets even when reloading the
    /// same level name.
    pub(crate) fn clear(&mut self) {
        self.copies.clear();
        self.by_room.clear();
        self.level.clear();
    }
}

pub(super) fn apply_rooms(
    mut commands: Commands,
    vis: Res<RoomVisibility>,
    mut look: ResMut<RoomLook>,
    lights: Option<ResMut<LevelLights>>,
    mut nodes: Query<(&RoomNode, &mut Visibility)>,
    mut members: Query<(Entity, &RoomMember, &mut PathMaterials), Without<RoomCloned>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut standards: ResMut<Assets<StandardMaterial>>,
) {
    if look.level != vis.level {
        look.level.clone_from(&vis.level);
        look.copies.clear();
        look.by_room.clear();
    }
    // Show(darkness != 1) of each room (`CRoom::ApplyDarknessLevel` 0x005D2800 from `CRoom::UpdateDarkness`
    // 0x005D2DF0): both the room's drawable hierarchy and its dynamic layout lights (`CRoom::Show` 0x005D2360).
    for (node, mut visibility) in &mut nodes {
        let wanted = if room_shown(vis.dark_of(node.0)) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    if let Some(mut lights) = lights
        && lights
            .bypass_change_detection()
            .scene
            .manager
            .sync_room_shown(|room| room_shown(vis.dark_of(room)))
    {
        lights.set_changed();
    }
    // A room's meshes get its own copies of their materials once it is dim.
    for (entity, member, mut materials) in &mut members {
        if vis.dark_of(member.0) <= 0.0 {
            continue;
        }
        let room = member.0;
        let copy = match &materials.vanilla {
            Vanilla::Static(h) => copy_of(&mut look, &mut statics, room, h).map(Vanilla::Static),
            Vanilla::Character(h) => copy_of(&mut look, &mut characters, room, h).map(Vanilla::Character),
            Vanilla::Standard(h) => standard_copy(&mut look, &mut standards, room, h).map(Vanilla::Standard),
            _ => None,
        };
        if let Some(copy) = copy {
            materials.vanilla = copy;
        }
        commands.entity(entity).insert(RoomCloned);
        if let Some(materials) = look.bypass_change_detection().by_room.get_mut(&room) {
            materials.applied = None;
        }
    }
    // Each room's darkness, to its copies.
    for (&room, materials) in &mut look.bypass_change_detection().by_room {
        let d = vis.dark_of(room);
        if materials.applied == Some(d) {
            continue;
        }
        materials.applied = Some(d);
        let tint = Vec4::new(0.0, 0.0, 0.0, d);
        let tint_bits = tint.to_array().map(f32::to_bits);
        for copy in &materials.copies {
            match copy {
                RoomMaterial::Static(id) => {
                    if statics
                        .get(*id)
                        .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                        && let Some(mut m) = statics.get_mut(*id)
                    {
                        m.params.tint = tint;
                    }
                }
                RoomMaterial::Character(id) => {
                    if characters
                        .get(*id)
                        .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                        && let Some(mut m) = characters.get_mut(*id)
                    {
                        m.params.tint = tint;
                    }
                }
                RoomMaterial::Standard(id, base, emissive) => {
                    let k = 1.0 - d;
                    let base_color =
                        Color::LinearRgba(LinearRgba::new(base.red * k, base.green * k, base.blue * k, base.alpha));
                    let emissive =
                        LinearRgba::new(emissive.red * k, emissive.green * k, emissive.blue * k, emissive.alpha);
                    let Some(original) = standards.get(*id) else { continue };
                    let base_changed = original.base_color != base_color;
                    let emissive_changed = original.emissive != emissive;
                    if (base_changed || emissive_changed)
                        && let Some(mut m) = standards.get_mut(*id)
                    {
                        if base_changed {
                            m.base_color = base_color;
                        }
                        if emissive_changed {
                            m.emissive = emissive;
                        }
                    }
                }
            }
        }
    }
}

/// A room's own copy of a loaded material, made once.
fn copy_of<A: Asset + Clone>(
    look: &mut ResMut<RoomLook>,
    assets: &mut ResMut<Assets<A>>,
    room: i32,
    from: &Handle<A>,
) -> Option<Handle<A>>
where
    AssetId<A>: Into<RoomMaterial>,
{
    let key = (room, from.id().untyped());
    if let Some(found) = look.copies.get(&key) {
        return Some(found.clone().typed());
    }
    let original = assets.get(from.id())?.clone();
    let handle = assets.add(original);
    look.copies.insert(key, handle.clone().untyped());
    look.by_room.entry(room).or_default().copies.push(handle.id().into());
    Some(handle)
}

impl From<AssetId<DaoStatic>> for RoomMaterial {
    fn from(id: AssetId<DaoStatic>) -> Self {
        Self::Static(id)
    }
}

impl From<AssetId<DaoCharacter>> for RoomMaterial {
    fn from(id: AssetId<DaoCharacter>) -> Self {
        Self::Character(id)
    }
}

fn standard_copy(
    look: &mut ResMut<RoomLook>,
    standards: &mut ResMut<Assets<StandardMaterial>>,
    room: i32,
    from: &Handle<StandardMaterial>,
) -> Option<Handle<StandardMaterial>> {
    let id = from.id();
    let key = (room, id.untyped());
    if let Some(found) = look.copies.get(&key) {
        return Some(found.clone().typed());
    }
    let original = standards.get(id)?.clone();
    let base = original.base_color.to_linear();
    let emissive = original.emissive;
    let handle = standards.add(original);
    look.copies.insert(key, handle.clone().untyped());
    look.by_room
        .entry(room)
        .or_default()
        .copies
        .push(RoomMaterial::Standard(handle.id(), base, emissive));
    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::{AssetEvent, AssetPlugin};
    use bevy::ecs::message::Messages;
    use paragon_core::world::rooms::SineFade;

    #[test]
    fn a_new_room_member_is_dimmed_without_dirtying_existing_materials() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<RoomLook>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [(1, SineFade::settled(0.5))].into_iter().collect(),
                ..default()
            }))
            .add_systems(Update, apply_rooms);
        let spawn_member = |world: &mut World| {
            let handle = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::linear_rgb(0.8, 0.4, 0.2),
                ..default()
            });
            world
                .spawn((
                    RoomMember(1),
                    PathMaterials {
                        vanilla: Vanilla::Standard(handle),
                        instance: None,
                    },
                ))
                .id()
        };
        let dimmed_material = |world: &World, member| {
            let Vanilla::Standard(handle) = &world.get::<PathMaterials>(member).unwrap().vanilla else {
                panic!("expected a standard material");
            };
            let asset = world.resource::<Assets<StandardMaterial>>().get(handle).unwrap();
            assert_eq!(asset.base_color, Color::linear_rgb(0.4, 0.2, 0.1));
            handle.id()
        };

        let first = spawn_member(app.world_mut());
        app.update();
        let first_id = dimmed_material(app.world(), first);
        let mut events = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .get_cursor_current();

        let second = spawn_member(app.world_mut());
        app.update();
        assert_ne!(dimmed_material(app.world(), second), first_id);
        assert!(
            events
                .read(app.world().resource::<Messages<AssetEvent<StandardMaterial>>>())
                .all(|event| !matches!(event, AssetEvent::Modified { id } if *id == first_id))
        );
    }

    #[test]
    fn apply_rooms_hides_and_restores_room_dynamic_lights_without_touching_static_lamps() {
        use crate::render::lights::light_level_meshes;
        use crate::render::material::static_mesh::DynamicLights;
        use crate::world::level::LevelRoot;
        use crate::world::level::lights::{LevelLamp, LevelLights};
        use paragon_core::rendering::lights::manager::{Flicker, ListKind};
        use paragon_core::rendering::lights::node::Body;

        let lamp = |at: Vec3, is_static: bool, room: Option<i32>| LevelLamp {
            at,
            colour: Vec3::ONE,
            radius: 10.0,
            version: 0,
            is_static,
            room,
            flicker: Flicker::default(),
        };
        // Room 1 has a dynamic level lamp; room 2 has dynamic and static level lamps plus dynamic and static figure
        // lamps whose reach crosses into room 1.
        let level_lights = LevelLights::of_lamps(
            vec![
                lamp(Vec3::new(1.0, 0.0, 0.0), false, Some(1)),
                lamp(Vec3::new(2.0, 0.0, 0.0), false, Some(2)),
                lamp(Vec3::new(3.0, 0.0, 0.0), true, Some(2)),
            ],
            vec![
                lamp(Vec3::new(4.0, 0.0, 0.0), false, Some(2)),
                lamp(Vec3::new(5.0, 0.0, 0.0), true, Some(2)),
            ],
            3,
        );
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<RoomLook>()
            .init_resource::<DynamicLights>()
            .insert_resource(level_lights)
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [(1, SineFade::settled(0.0)), (2, SineFade::settled(1.0))]
                    .into_iter()
                    .collect(),
                ..default()
            }))
            .add_systems(Update, (apply_rooms, (|| Vec::new()).pipe(light_level_meshes)).chain());
        app.world_mut().spawn((LevelRoot, GlobalTransform::default()));

        // Frame 1: room 2 is never seen (darkness 1.0) -> only room 1's dynamic lamp is collected; room 2's static
        // lamp remains shown while its dynamic level and figure lamps are hidden.
        app.update();
        let collected = app.world().resource::<DynamicLights>().lights();
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].pos_reach.truncate(), Vec3::new(1.0, 0.0, 0.0));
        {
            let lights = app.world().resource::<LevelLights>();
            let in_room_2 = Body {
                centre: paragon_core::math::Vec3::new(2.0, 0.0, 0.0),
                radius: 0.5,
                room: Some(2),
            };
            let reaching: Vec<_> = lights.scene.figure_points(&in_room_2, None).collect();
            assert_eq!(
                reaching.len(),
                1,
                "only room 2's static figure lamp reaches when hidden"
            );
            assert!(reaching[0].1.point().unwrap().is_static);
            let lvl_static = lights.scene.manager.list(ListKind::LevelStatic)[0];
            assert!(lights.scene.manager.light(lvl_static).unwrap().shown);
            let fig_dyn = lights.scene.manager.list(ListKind::FigureDynamic)[0];
            assert!(!lights.scene.manager.light(fig_dyn).unwrap().shown);
        }

        // Unchanged frame must not dirty LevelLights.
        let tick = app.world().resource_ref::<LevelLights>().last_changed();
        app.update();
        assert_eq!(app.world().resource_ref::<LevelLights>().last_changed(), tick);

        // Room 2 becomes seen-before (darkness 0.7 -> CRoom::Show(true)): its dynamic level and figure lamps return.
        app.world_mut()
            .resource_mut::<RoomVisibility>()
            .0
            .dark
            .insert(2, SineFade::settled(0.7));
        app.update();
        assert_eq!(app.world().resource::<DynamicLights>().lights().len(), 2);
        let lights = app.world().resource::<LevelLights>();
        let fig_dyn = lights.scene.manager.list(ListKind::FigureDynamic)[0];
        assert!(lights.scene.manager.light(fig_dyn).unwrap().shown);
        let in_room_2 = Body {
            centre: paragon_core::math::Vec3::new(2.0, 0.0, 0.0),
            radius: 0.5,
            room: Some(2),
        };
        assert_eq!(lights.scene.figure_points(&in_room_2, None).count(), 2);
    }
}
