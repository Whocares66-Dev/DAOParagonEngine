//! Room-owned materials and their darkness fades.

use super::{RoomMember, RoomNode, RoomVisibility};
use crate::render::glow::compose_tint;
use crate::render::material::{character::DaoCharacter, static_mesh::StaticInstances};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::LevelLights;
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::rooms::room_shown;

/// Tracks a room member whose shared `DaoCharacter` or `StandardMaterial` was bound to a room-owned copy.
/// Stores the bound handle ID (so graphics-detail family switches re-enroll immediately) and the original shared
/// handle (so lit rooms restore material sharing).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(super) struct RoomBound {
    bound: UntypedAssetId,
    original: Vanilla,
}

/// The clones of a room's non-static materials that carry its darkness (`DaoStatic` writes per-instance tint directly
/// into `StaticInstances` with zero material cloning).
enum RoomMaterial {
    Character(AssetId<DaoCharacter>, Vec4),
    Standard(AssetId<StandardMaterial>, LinearRgba, LinearRgba),
}

#[derive(Default)]
struct RoomMaterials {
    copies: Vec<RoomMaterial>,
    applied: Option<f32>,
}

/// A room's own copies of non-static materials its meshes use (a material is shared by rooms, a darkness is a room's),
/// and the darkness last given to each room's static and cloned meshes.
#[derive(Resource, Default)]
pub(crate) struct RoomLook {
    copies: HashMap<(i32, UntypedAssetId), UntypedHandle>,
    by_room: HashMap<i32, RoomMaterials>,
    applied_dark: HashMap<i32, f32>,
    level: String,
}

impl RoomLook {
    /// Drops all room-cloned material handles so a level teardown releases its material assets even when reloading the
    /// same level name.
    pub(crate) fn clear(&mut self) {
        self.copies.clear();
        self.by_room.clear();
        self.applied_dark.clear();
        self.level.clear();
    }
}

fn vanilla_id(vanilla: &Vanilla) -> Option<UntypedAssetId> {
    match vanilla {
        Vanilla::Character(h) => Some(h.id().untyped()),
        Vanilla::Standard(h) => Some(h.id().untyped()),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn apply_rooms(
    mut commands: Commands,
    vis: Res<RoomVisibility>,
    mut look: ResMut<RoomLook>,
    lights: Option<ResMut<LevelLights>>,
    mut instances: Option<ResMut<StaticInstances>>,
    mut nodes: Query<(&RoomNode, &mut Visibility)>,
    mut members: Query<(Entity, &RoomMember, &mut PathMaterials, Option<&RoomBound>)>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut standards: ResMut<Assets<StandardMaterial>>,
) {
    if look.level != vis.level {
        look.level.clone_from(&vis.level);
        look.copies.clear();
        look.by_room.clear();
        look.applied_dark.clear();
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

    let mut any_room_changed = false;
    for &room in vis.dark.keys() {
        let d = vis.dark_of(room);
        let prev = look.bypass_change_detection().applied_dark.get(&room).copied();
        if prev != Some(d) {
            look.bypass_change_detection().applied_dark.insert(room, d);
            any_room_changed = true;
        }
    }

    // Apply per-instance darkness directly to `DaoStatic` rows (zero cloning), and lazily bind/restore `DaoCharacter`
    // and `StandardMaterial` room copies only while a room is visibly dimmed (`0 < d < 1`).
    for (entity, member, mut materials, bound) in &mut members {
        let room = member.0;
        let d = vis.dark_of(room);
        if matches!(materials.vanilla, Vanilla::Static(_))
            && let Some(tag) = materials.instance
        {
            if (any_room_changed || materials.is_changed())
                && let Some(instances) = instances.as_deref_mut()
            {
                instances.set_tint_alpha(tag, d);
            }
            if bound.is_some() {
                commands.entity(entity).remove::<RoomBound>();
            }
            continue;
        }

        let current_id = vanilla_id(&materials.vanilla);
        let is_bound = bound.is_some_and(|b| current_id == Some(b.bound));
        if d <= 0.0 {
            if let Some(bound) = bound
                && is_bound
            {
                materials.vanilla = bound.original.clone();
                commands.entity(entity).remove::<RoomBound>();
            }
            continue;
        }
        if !room_shown(d) {
            // RoomNode is Visibility::Hidden when d == 1.0: do not clone materials for unseen rooms.
            continue;
        }
        if is_bound {
            continue;
        }
        let original = materials.vanilla.clone();
        let copy = match &original {
            Vanilla::Character(h) => character_copy(&mut look, &mut characters, room, h).map(Vanilla::Character),
            Vanilla::Standard(h) => standard_copy(&mut look, &mut standards, room, h).map(Vanilla::Standard),
            _ => None,
        };
        if let Some(copy) = copy {
            let bound_id = vanilla_id(&copy).expect("room copy has asset id");
            materials.vanilla = copy;
            commands.entity(entity).insert(RoomBound {
                bound: bound_id,
                original,
            });
            if let Some(room_materials) = look.bypass_change_detection().by_room.get_mut(&room) {
                room_materials.applied = None;
            }
        }
    }

    // Each room's darkness, to its non-static copies.
    for (&room, materials) in &mut look.bypass_change_detection().by_room {
        let d = vis.dark_of(room);
        if materials.applied == Some(d) {
            continue;
        }
        materials.applied = Some(d);
        for copy in &materials.copies {
            match *copy {
                RoomMaterial::Character(id, authored_tint) => {
                    let tint = compose_tint(authored_tint, Vec3::ZERO, d);
                    let tint_bits = tint.to_array().map(f32::to_bits);
                    if characters
                        .get(id)
                        .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                        && let Some(mut m) = characters.get_mut(id)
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
                    let Some(original) = standards.get(id) else { continue };
                    let base_changed = original.base_color != base_color;
                    let emissive_changed = original.emissive != emissive;
                    if (base_changed || emissive_changed)
                        && let Some(mut m) = standards.get_mut(id)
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

fn character_copy(
    look: &mut ResMut<RoomLook>,
    characters: &mut ResMut<Assets<DaoCharacter>>,
    room: i32,
    from: &Handle<DaoCharacter>,
) -> Option<Handle<DaoCharacter>> {
    let id = from.id();
    let key = (room, id.untyped());
    if let Some(found) = look.copies.get(&key) {
        return Some(found.clone().typed());
    }
    let original = characters.get(id)?.clone();
    let authored_tint = original.params.tint;
    let handle = characters.add(original);
    look.copies.insert(key, handle.clone().untyped());
    look.by_room
        .entry(room)
        .or_default()
        .copies
        .push(RoomMaterial::Character(handle.id(), authored_tint));
    Some(handle)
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
    use crate::render::material::static_mesh::{DaoStatic, StaticInstance};
    use bevy::asset::{AssetEvent, AssetPlugin};
    use bevy::ecs::message::Messages;
    use paragon_core::world::rooms::SineFade;

    #[test]
    fn a_new_room_member_is_dimmed_without_dirtying_existing_materials() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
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
    fn static_room_members_use_instance_tint_without_cloning_and_hidden_rooms_skip_cloning() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<StaticInstances>()
            .init_resource::<RoomLook>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [
                    (1, SineFade::settled(0.5)),
                    (2, SineFade::settled(1.0)), // NeverSeen -> hidden, must not clone
                ]
                .into_iter()
                .collect(),
                ..default()
            }))
            .add_systems(Update, apply_rooms);

        let tag = app
            .world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        let static_handle = Handle::<DaoStatic>::default();
        let static_entity = app
            .world_mut()
            .spawn((
                RoomMember(1),
                PathMaterials {
                    vanilla: Vanilla::Static(static_handle.clone()),
                    instance: Some(tag),
                },
            ))
            .id();
        let hidden_std = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::linear_rgb(0.8, 0.4, 0.2),
                ..default()
            });
        let hidden_entity = app
            .world_mut()
            .spawn((
                RoomMember(2),
                PathMaterials {
                    vanilla: Vanilla::Standard(hidden_std.clone()),
                    instance: None,
                },
            ))
            .id();

        app.update();
        assert!(
            matches!(&app.world().get::<PathMaterials>(static_entity).unwrap().vanilla, Vanilla::Static(h) if *h == static_handle),
            "DaoStatic room member must keep its shared material handle"
        );
        let row = app.world().resource::<StaticInstances>().row_bytes(tag);
        let alpha = f32::from_ne_bytes(row[236..240].try_into().unwrap());
        assert_eq!(alpha, 0.5);
        assert!(
            matches!(&app.world().get::<PathMaterials>(hidden_entity).unwrap().vanilla, Vanilla::Standard(h) if *h == hidden_std),
            "hidden room (darkness == 1.0) must not clone StandardMaterial"
        );
        assert!(app.world().get::<RoomBound>(hidden_entity).is_none());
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
